//! Keeping a web session alive while the app is open.
//!
//! The app's login window always makes a web session, and O2 ends a web
//! session after a while with no requests. Since 1.2 the app runs the CLI
//! only when the user does something (a `status` is trusted for 45 s), so a
//! window left open sent nothing, and the next thing done asked for an SMS
//! code again. A `status` sends real requests with the session (the
//! account's role, then its storage): so while the app knows a web session
//! that is logged in and no CLI run has used it for `KEEP_ALIVE_AFTER`, it
//! sends one. A session that renews itself (the CLI's app login) needs
//! none. Nothing can be sent while the Mac sleeps or the app is closed.
//!
//! This runs here and not on a timer in the window: WKWebView slows a
//! hidden window's timers down.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use tauri::{AppHandle, Emitter, Manager};

use crate::cli::{self, SESSION_EXPIRED};
use crate::commands::{self, AppState};
use crate::types::SessionStatus;

/// How long a web session may go without a CLI run before the app sends a
/// `status` to keep it alive. O2 ends a web session after a while with no
/// requests: about 2 h in the CLI author's tests, but on 10 Dec 2026 one
/// ended in under 50 min with the app open and idle (one in constant use
/// lasted over 14 h). 20 min stays well inside the shortest seen, and is at
/// most 3 `status` an hour, of two light requests each, while nothing else
/// runs.
pub const KEEP_ALIVE_AFTER: Duration = Duration::from_secs(20 * 60);

/// How often the app looks whether a `status` is due.
const CHECK_EVERY: Duration = Duration::from_secs(60);

/// The event that tells the window a `status` sent to keep the session
/// alive found it ended, with that `SessionStatus`. The window shows it
/// ended (the sidebar, Ajustes) without the login dialog: the next thing
/// done asks for a login, as for any ended session.
pub const ENDED_EVENT: &str = "session-ended";

/// What the last `status` said of the session, as far as keeping it alive
/// goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownSession {
    /// The app can use it (`SessionStatus::logged_in`).
    pub logged_in: bool,
    /// It renews itself (the CLI's app login), and needs no keeping alive.
    pub renews_silently: bool,
}

impl KnownSession {
    pub fn of(status: &SessionStatus) -> Self {
        Self {
            logged_in: status.logged_in,
            renews_silently: status.renews_silently,
        }
    }
}

/// Whether to send a `status` now (`now`) to keep the session alive: the
/// app knows a web session that is logged in (`session`), no login or
/// logout is under way (`changing`), and no CLI run has used the session
/// since `KEEP_ALIVE_AFTER` before (`last_used`, see `cli::CliActivity`).
/// A clock set back since that run leaves the time gone unknown: asked
/// then, and the `status` sets it right.
pub fn status_due(
    now: SystemTime,
    last_used: SystemTime,
    session: Option<KnownSession>,
    changing: bool,
) -> bool {
    let Some(session) = session else {
        return false;
    };
    if changing || !session.logged_in || session.renews_silently {
        return false;
    }
    match now.duration_since(last_used) {
        Ok(idle) => idle >= KEEP_ALIVE_AFTER,
        Err(_) => true,
    }
}

/// What keeping the session alive goes by (`AppState::session_watch`): the
/// session the last `status` found, and the logins and logouts under way.
#[derive(Debug, Default)]
pub struct SessionWatch {
    known: Mutex<Option<KnownSession>>,
    /// Logins and logouts under way.
    changing: AtomicUsize,
    /// Logins and logouts begun or ended since the app started: a `status`
    /// sent to keep the session alive while one began or ended is of a
    /// session that may be gone, and isn't taken.
    changes: AtomicU64,
}

impl SessionWatch {
    /// A `status` said this of the session.
    pub fn note(&self, status: &SessionStatus) {
        *self.known.lock().unwrap_or_else(|e| e.into_inner()) = Some(KnownSession::of(status));
    }

    /// A `status` found the session ended (`SESSION_EXPIRED`): known as not
    /// logged in, so no more are sent to keep it alive until one finds it
    /// usable.
    pub fn ended(&self) {
        *self.known.lock().unwrap_or_else(|e| e.into_inner()) = Some(KnownSession {
            logged_in: false,
            renews_silently: false,
        });
    }

    /// No session known: after a logout, or a `status` that couldn't read
    /// it (until one can).
    pub fn forget(&self) {
        *self.known.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn known(&self) -> Option<KnownSession> {
        *self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A login or a logout, while the value lasts.
    pub fn change(&self) -> SessionChange<'_> {
        self.changing.fetch_add(1, Ordering::SeqCst);
        self.changes.fetch_add(1, Ordering::SeqCst);
        SessionChange(self)
    }

    fn changing(&self) -> bool {
        self.changing.load(Ordering::SeqCst) > 0
    }

    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }
}

/// A login or a logout under way (`SessionWatch::change`): no `status` is
/// sent to keep the session alive meanwhile, nor taken if it began before.
pub struct SessionChange<'a>(&'a SessionWatch);

impl Drop for SessionChange<'_> {
    fn drop(&mut self) {
        self.0.changes.fetch_add(1, Ordering::SeqCst);
        self.0.changing.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Keep a web session alive while the app is open: every `CHECK_EVERY`, a
/// `status` if one is due (`status_due`). One at a time: the next check
/// waits for it. The checks are on tokio's clock, which stands still while
/// the Mac sleeps, so the first after waking comes within `CHECK_EVERY`;
/// what it compares is the wall clock's (see `cli::CliActivity`).
pub async fn run(app: AppHandle) {
    let mut ticks = tokio::time::interval(CHECK_EVERY);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick is at once, while the app starts: nothing is known yet.
    ticks.tick().await;
    let mut retry = Retry::default();
    loop {
        ticks.tick().await;
        check(&app, &mut retry).await;
    }
}

/// How long to wait before the next `status` after those that failed (on
/// the network, or in any way): the checks to let go by, doubling up to
/// `KEEP_ALIVE_AFTER`. One that works starts over.
#[derive(Debug, Default)]
struct Retry {
    failures: u32,
    /// Due checks still to let go by before the next try.
    wait: u32,
}

impl Retry {
    /// Whether to send a `status` at this check, which is due.
    fn due(&mut self) -> bool {
        if self.wait == 0 {
            return true;
        }
        self.wait -= 1;
        false
    }

    fn failed(&mut self) {
        self.failures = (self.failures + 1).min(16);
        let checks = KEEP_ALIVE_AFTER.as_secs() / CHECK_EVERY.as_secs();
        self.wait = (1u64 << self.failures).min(checks) as u32 - 1;
    }

    fn worked(&mut self) {
        *self = Self::default();
    }
}

/// Send a `status` if one is due. It is the one the app always sends
/// (`commands::take_session_status`: the service, the trust, the session
/// known), so the window hears only if it found the session ended. Not
/// with a CLI the app can't use. One that fails on the network says
/// nothing, and is sent again at the next check (a run that failed on the
/// network isn't a use of the session).
async fn check(app: &AppHandle, retry: &mut Retry) {
    let state = app.state::<AppState>();
    let watch = &state.session_watch;
    let Ok(path) = state.cli.path_or_err() else {
        return;
    };
    let changes = watch.changes();
    // One reading of the clock for both: a run that went on between two
    // would be "used after now", which `status_due` takes for a clock set back.
    let now = SystemTime::now();
    if !status_due(
        now,
        cli::session_last_used(now),
        watch.known(),
        watch.changing(),
    ) {
        return;
    }
    // After a failure the next tries wait longer.
    if !retry.due() {
        return;
    }
    let Ok(exit) = commands::run_session_status(app, &path).await else {
        retry.failed();
        return;
    };
    // A login or a logout began meanwhile: this was of the session there
    // was, and they say what there is now.
    if watch.changes() != changes {
        return;
    }
    match commands::take_session_status(app, exit, changes) {
        Ok(status) if !status.logged_in => tell_ended(app, status).await,
        Ok(_) => retry.worked(),
        Err(error) if error == SESSION_EXPIRED => {
            // Known as ended (`take_session_status`): no more until a login.
            tell_ended(app, SessionStatus::logged_out(error)).await
        }
        // On the network, or anything else: nothing said, and the next
        // tries wait longer. A session the CLI can't read is no longer
        // known (`take_session_status`), so the keychain isn't asked every
        // minute.
        Err(_) => retry.failed(),
    }
}

/// Tell the window the session ended, with the services the CLI logs in to
/// (as `get_session_status` does), for the login dialog it opens next.
async fn tell_ended(app: &AppHandle, mut status: SessionStatus) {
    if let Ok(capabilities) = app.state::<AppState>().cli.capabilities().await {
        commands::apply_capabilities(&mut status, &capabilities);
    }
    let _ = app.emit(ENDED_EVENT, status);
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEB: KnownSession = KnownSession {
        logged_in: true,
        renews_silently: false,
    };

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs)
    }

    #[test]
    fn keeps_alive_a_web_session_idle_for_20_minutes() {
        assert_eq!(KEEP_ALIVE_AFTER, Duration::from_secs(20 * 60));
        let used = at(0);
        let minutes = |m: u64| at(m * 60);
        // Idle 19 min: not yet; 20: now, and after hours asleep at once.
        assert!(!status_due(minutes(19), used, Some(WEB), false));
        assert!(status_due(minutes(20), used, Some(WEB), false));
        assert!(status_due(minutes(8 * 60), used, Some(WEB), false));
        // A run just now (or still going, `cli::CliActivity`): no.
        assert!(!status_due(used, used, Some(WEB), false));
        // None since the app started (the epoch), with a session known.
        let never = SystemTime::UNIX_EPOCH;
        assert!(status_due(minutes(1), never, Some(WEB), false));
        // The clock set back past the last run: the time gone is unknown.
        assert!(status_due(at(0), at(600), Some(WEB), false));
    }

    #[test]
    fn never_for_a_session_that_renews_itself_none_or_a_login() {
        let idle = at(3 * 60 * 60);
        let used = at(0);
        // The CLI's app login renews itself.
        let renewing = KnownSession {
            renews_silently: true,
            ..WEB
        };
        assert!(!status_due(idle, used, Some(renewing), false));
        // No session known, or one that has ended (or never logged in).
        assert!(!status_due(idle, used, None, false));
        let ended = KnownSession {
            logged_in: false,
            ..WEB
        };
        assert!(!status_due(idle, used, Some(ended), false));
        // A login or a logout under way.
        assert!(!status_due(idle, used, Some(WEB), true));
    }

    #[test]
    fn a_login_or_logout_is_under_way_until_it_ends() {
        let watch = SessionWatch::default();
        assert!(!watch.changing());
        let before = watch.changes();
        {
            let _login = watch.change();
            assert!(watch.changing());
            // A logout that begins and ends during it: the login still is.
            let logout = watch.change();
            drop(logout);
            assert!(watch.changing());
        }
        assert!(!watch.changing());
        // A `status` sent before is told apart from one sent after.
        let after = watch.changes();
        assert_ne!(before, after);
        let _again = watch.change();
        assert_ne!(watch.changes(), after);
    }

    #[test]
    fn waits_longer_after_each_failure_up_to_the_keep_alive_time() {
        let mut retry = Retry::default();
        // Not tried before: at once.
        assert!(retry.due());
        let mut waits = Vec::new();
        for _ in 0..7 {
            retry.failed();
            let mut skipped = 0;
            while !retry.due() {
                skipped += 1;
            }
            waits.push(skipped);
        }
        // Checks are a minute apart: 1, 3, 7, 15 minutes let go by, then
        // the 20 of `KEEP_ALIVE_AFTER` less one.
        assert_eq!(waits, [1, 3, 7, 15, 19, 19, 19]);
        retry.failed();
        retry.worked();
        assert!(retry.due());
    }

    #[test]
    fn a_session_found_ended_is_no_longer_kept_alive() {
        let watch = SessionWatch::default();
        let mut status = SessionStatus::logged_out(String::new());
        status.logged_in = true;
        watch.note(&status);
        assert!(status_due(at(3600), at(0), watch.known(), false));
        watch.ended();
        assert!(!status_due(at(3600), at(0), watch.known(), false));
    }

    #[test]
    fn knows_the_session_a_status_said() {
        let watch = SessionWatch::default();
        assert_eq!(watch.known(), None);
        let mut status = SessionStatus::logged_out(String::new());
        status.logged_in = true;
        watch.note(&status);
        assert_eq!(watch.known(), Some(WEB));
        status.renews_silently = true;
        watch.note(&status);
        assert_eq!(watch.known().map(|known| known.renews_silently), Some(true));
        watch.forget();
        assert_eq!(watch.known(), None);
    }
}
