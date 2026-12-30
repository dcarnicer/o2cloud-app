//! The login on the phone: the service's web login, in a web view that
//! remembers Telefónica's sign-in (`login_ios.m`; on Android, `Login.kt`). A
//! web session ends soon without use, and the system stops the app when it
//! isn't on screen, so most openings need a new one: while the sign-in lasts
//! it comes by itself; if not, the login is shown.
//!
//! Each login is noted with whether it had to be shown, to learn how long
//! the sign-in lasts.
//!
//! What to do at each moment is decided apart from the web view (`Progress`),
//! so that it is tested on any system.

#[cfg(mobile)]
use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::service::Service;

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn cumulo_login_start(url: *const c_char, host: *const c_char);
    fn cumulo_login_show(title: *const c_char);
    fn cumulo_login_poll() -> *mut c_char;
    fn cumulo_login_free(text: *mut c_char);
    fn cumulo_login_keep();
    fn cumulo_login_end();
    fn cumulo_login_forget();
}
#[cfg(target_os = "android")]
use crate::phone_android::{
    cumulo_login_end, cumulo_login_forget, cumulo_login_free, cumulo_login_keep, cumulo_login_poll,
    cumulo_login_show, cumulo_login_start,
};

#[cfg(mobile)]
const POLL: Duration = Duration::from_millis(300);
/// A page of Telefónica's still for this long is waiting for the user.
const STILL: Duration = Duration::from_millis(1500);
/// The most a login stays hidden.
const HIDDEN_MAX: Duration = Duration::from_secs(12);
/// How many polls on the page of a refused login mean it was refused: one
/// that works may pass by it.
const REFUSED_AFTER: usize = 10;
/// A quiet login that would have to be shown. The window knows it by these
/// words (`src-ios/errors.ts`).
pub const ASKS: &str = "O2 pide que inicies sesión otra vez.";
/// The most logins kept in the log.
const LOG_MAX: usize = 200;

#[derive(Debug, Default, Deserialize)]
struct Snapshot {
    #[serde(default)]
    closed: bool,
    #[serde(default)]
    loading: bool,
    #[serde(default)]
    url: String,
    #[serde(default)]
    failure: Option<String>,
    #[serde(default)]
    cookies: Vec<Cookie>,
}

#[derive(Debug, Deserialize)]
struct Cookie {
    name: String,
    domain: String,
    value: String,
}

/// A login that worked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Login {
    /// When, in Unix seconds.
    pub at: u64,
    /// Whether it had to be shown (the phone number and the SMS), rather
    /// than coming by itself.
    pub shown: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// This install's web device ID: the same for all its logins.
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    logins: Vec<Login>,
}

impl Kept {
    fn read(file: &Path) -> Self {
        std::fs::read(file)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Kept only to look at: failing to write it doesn't fail the login.
    fn write(&self, file: &Path) {
        if let Ok(json) = serde_json::to_vec(self) {
            let _ = std::fs::write(file, json);
        }
    }

    fn note(&mut self, login: Login) {
        self.logins.push(login);
        let extra = self.logins.len().saturating_sub(LOG_MAX);
        self.logins.drain(..extra);
    }
}

/// What to do now with a login under way.
#[derive(Debug, PartialEq)]
enum Step {
    Wait,
    /// Show it: it asks for something.
    Show,
    /// The session's cookies (`JSESSIONID`, `validationKey`).
    Done(String, String),
    Fail(String),
}

/// A login under way, as its web view has gone so far.
struct Progress {
    service: Service,
    quiet: bool,
    started: Instant,
    shown: bool,
    /// The page that may be asking for something, and since when.
    still: Option<(String, Instant)>,
    refused: usize,
}

impl Progress {
    fn new(service: Service, quiet: bool, started: Instant) -> Self {
        Self {
            service,
            quiet,
            started,
            shown: false,
            still: None,
            refused: 0,
        }
    }

    /// What to do, with the web view as `now` says at the moment `at`.
    fn step(&mut self, now: Snapshot, at: Instant) -> Step {
        if now.closed {
            return Step::Fail("Has cerrado la ventana de inicio de sesión.".into());
        }
        let cookie = |name| {
            self.service.cookie(
                now.cookies
                    .iter()
                    .map(|c| (c.name.as_str(), Some(c.domain.as_str()), c.value.as_str())),
                name,
            )
        };
        if let (Some(jsessionid), Some(validationkey)) =
            (cookie("JSESSIONID"), cookie("validationKey"))
        {
            return Step::Done(jsessionid, validationkey);
        }
        if let Some(why) = now.failure.filter(|_| !self.shown) {
            return Step::Fail(format!("No se pudo abrir el inicio de sesión: {why}"));
        }
        // As in `wait_for_cookies`: a login that works may pass by here.
        if now.url.starts_with(self.service.login_error_url()) {
            self.refused += 1;
            if self.refused >= REFUSED_AFTER {
                return Step::Fail(format!(
                    "{} ha rechazado el inicio de sesión. Inténtalo de nuevo.",
                    self.service.name()
                ));
            }
        } else {
            self.refused = 0;
        }
        if self.shown {
            return Step::Wait;
        }
        let host = self.service.base_url().trim_start_matches("https://");
        let waits = waits_for_user(&now.url, now.loading, host);
        match &self.still {
            Some((url, _)) if waits && *url == now.url => {}
            _ => self.still = waits.then(|| (now.url, at)),
        }
        let asks = self
            .still
            .as_ref()
            .is_some_and(|(_, since)| at.duration_since(*since) >= STILL);
        if !asks && at.duration_since(self.started) < HIDDEN_MAX {
            return Step::Wait;
        }
        if self.quiet {
            return Step::Fail(ASKS.into());
        }
        self.shown = true;
        Step::Show
    }
}

/// A debug build's login against the fake O2 of `scripts/ios-sim`: where it
/// is, as the CLI's switch says (`O2CLOUD_TEST_SERVER`; only this machine's).
#[cfg(all(mobile, debug_assertions))]
fn test_server() -> Option<String> {
    std::env::var("O2CLOUD_TEST_SERVER")
        .ok()
        .filter(|server| server.starts_with("http://127.0.0.1:"))
}

/// `now` as if the fake O2 at `server` were `service` (and its
/// `/telefonica/` pages, Telefónica's), so that what is tested is what runs.
#[cfg(any(test, debug_assertions))]
fn as_real(mut now: Snapshot, server: &str, service: Service) -> Snapshot {
    if let Some(path) = now.url.strip_prefix(server) {
        let site = if path.starts_with("/telefonica/") {
            "https://apiseg.telefonica.es"
        } else {
            service.base_url()
        };
        now.url = format!("{site}{path}");
    }
    let host = service.base_url().trim_start_matches("https://");
    for cookie in &mut now.cookies {
        if cookie.domain == "127.0.0.1" {
            cookie.domain = host.into();
        }
    }
    now
}

/// Whether the page at `url` may be asking for something: one of
/// Telefónica's (not the service's own `host`), loaded.
fn waits_for_user(url: &str, loading: bool, host: &str) -> bool {
    !loading
        && url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .is_some_and(|at| !at.is_empty() && at != host)
}

#[cfg(mobile)]
mod device {
    use std::path::PathBuf;

    use tauri::{AppHandle, Manager};

    use super::*;

    fn kept_file(app: &AppHandle) -> Result<PathBuf, String> {
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir.join("ios-logins.json"))
    }

    fn poll() -> Snapshot {
        // SAFETY: a string of `strdup`'s, copied and freed here.
        let json = unsafe {
            let text = cumulo_login_poll();
            if text.is_null() {
                return Snapshot::default();
            }
            let json = CStr::from_ptr(text).to_string_lossy().into_owned();
            cumulo_login_free(text);
            json
        };
        serde_json::from_str(&json).unwrap_or_default()
    }

    /// The web view goes however the login ends, also if it is given up.
    struct Open;

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: may be called at any time.
            unsafe { cumulo_login_end() }
        }
    }

    /// Log in to `service`, and give the cookies of its session. `quiet`:
    /// only if it comes by itself; what would be shown is `ASKS` instead.
    pub async fn cookies(
        app: &AppHandle,
        service: Service,
        quiet: bool,
    ) -> Result<(String, String), String> {
        let file = kept_file(app)?;
        let mut kept = Kept::read(&file);
        let device = kept
            .device
            .get_or_insert_with(|| format!("web-{}", uuid::Uuid::new_v4().simple()))
            .clone();
        kept.write(&file);
        crate::ios_app::no_backup(&file);

        let c = |text: &str| CString::new(text).map_err(|e| e.to_string());
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut url = service.authorize_url(&device);
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut host = service.base_url().trim_start_matches("https://");
        #[cfg(debug_assertions)]
        let test = test_server();
        #[cfg(debug_assertions)]
        if let Some(server) = &test {
            url = url.replace(service.base_url(), server);
            host = "127.0.0.1";
        }
        let (url, host) = (c(&url)?, c(host)?);
        let title = c(service.name())?;
        // SAFETY: the strings are copied before it returns.
        unsafe { cumulo_login_start(url.as_ptr(), host.as_ptr()) };
        let _open = Open;

        let mut progress = Progress::new(service, quiet, Instant::now());
        loop {
            tokio::time::sleep(POLL).await;
            let now = poll();
            #[cfg(debug_assertions)]
            let now = match &test {
                Some(server) => as_real(now, server, service),
                None => now,
            };
            match progress.step(now, Instant::now()) {
                Step::Wait => {}
                // SAFETY: the string is copied before it returns.
                Step::Show => unsafe { cumulo_login_show(title.as_ptr()) },
                Step::Fail(why) => return Err(why),
                Step::Done(jsessionid, validationkey) => {
                    let at = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs());
                    kept.note(Login {
                        at,
                        shown: progress.shown,
                    });
                    kept.write(&file);
                    // SAFETY: may be called at any time.
                    unsafe { cumulo_login_keep() };
                    return Ok((jsessionid, validationkey));
                }
            }
        }
    }

    /// Forget Telefónica's sign-in, as the user logs out: the next login asks.
    pub fn forget() {
        // SAFETY: may be called at any time.
        unsafe { cumulo_login_forget() }
    }

    /// The logins made on this iPhone, the oldest first.
    #[tauri::command]
    pub fn ios_logins(app: AppHandle) -> Vec<Login> {
        kept_file(&app).map_or_else(|_| Vec::new(), |file| Kept::read(&file).logins)
    }
}

#[cfg(mobile)]
pub use device::*;

#[cfg(test)]
mod tests {
    use super::*;

    const O2: &str = "https://cloud.o2online.es";
    const ASKING: &str = "https://apiseg.telefonica.es/login?paso=1";

    /// The simulator's run goes through the same decisions as a real login.
    #[test]
    fn the_fake_o2_counts_as_the_real_one() {
        const SERVER: &str = "http://127.0.0.1:8788";
        let page = |path: &str| Snapshot {
            url: format!("{SERVER}{path}"),
            ..Snapshot::default()
        };
        let asking = as_real(page("/telefonica/login"), SERVER, Service::O2);
        assert_eq!(asking.url, "https://apiseg.telefonica.es/telefonica/login");
        let mut inside = page("/ui/");
        for name in ["JSESSIONID", "validationKey"] {
            inside.cookies.push(Cookie {
                name: name.into(),
                domain: "127.0.0.1".into(),
                value: name.to_lowercase(),
            });
        }
        let inside = as_real(inside, SERVER, Service::O2);
        assert_eq!(inside.url, format!("{O2}/ui/"));
        let start = Instant::now();
        assert_eq!(
            Progress::new(Service::O2, true, start).step(inside, start),
            Step::Done("jsessionid".into(), "validationkey".into())
        );
    }

    fn page(url: &str) -> Snapshot {
        Snapshot {
            url: url.into(),
            ..Snapshot::default()
        }
    }

    fn cookie(name: &str, domain: &str) -> Cookie {
        Cookie {
            name: name.into(),
            domain: domain.into(),
            value: format!("{name} de {domain}"),
        }
    }

    fn begun(quiet: bool) -> (Progress, impl Fn(u64) -> Instant) {
        let start = Instant::now();
        (Progress::new(Service::O2, quiet, start), move |ms| {
            start + Duration::from_millis(ms)
        })
    }

    /// The sign-in is remembered: the redirects end in the cookies, with
    /// nothing shown.
    #[test]
    fn a_login_that_comes_by_itself_is_never_shown() {
        let (mut login, at) = begun(false);
        let mut loading = page(ASKING);
        loading.loading = true;
        assert_eq!(login.step(page(""), at(300)), Step::Wait);
        assert_eq!(login.step(loading, at(4000)), Step::Wait);
        // Telefónica's pages set one of the two on their way.
        let mut half = page(O2);
        half.cookies = vec![
            cookie("JSESSIONID", "t3.o2online.es"),
            cookie("JSESSIONID", "apiseg.telefonica.es"),
        ];
        assert_eq!(login.step(half, at(4300)), Step::Wait);
        let mut done = page(O2);
        done.cookies = vec![
            cookie("JSESSIONID", "t3.o2online.es"),
            cookie("JSESSIONID", "cloud.o2online.es"),
            cookie("validationKey", "cloud.o2online.es"),
        ];
        assert_eq!(
            login.step(done, at(4600)),
            Step::Done(
                "JSESSIONID de cloud.o2online.es".into(),
                "validationKey de cloud.o2online.es".into()
            )
        );
        assert!(!login.shown);
    }

    #[test]
    fn a_page_of_telefonica_that_stays_is_shown_once() {
        let (mut login, at) = begun(false);
        assert_eq!(login.step(page(ASKING), at(300)), Step::Wait);
        assert_eq!(login.step(page(ASKING), at(1500)), Step::Wait);
        // Another page: counted again.
        let other = "https://apiseg.telefonica.es/login?paso=2";
        assert_eq!(login.step(page(other), at(1700)), Step::Wait);
        assert_eq!(login.step(page(other), at(3100)), Step::Wait);
        assert_eq!(login.step(page(other), at(3200)), Step::Show);
        assert_eq!(login.step(page(other), at(60_000)), Step::Wait);
        // Once shown, a page that fails is the user's to load again.
        let mut failed = page(other);
        failed.failure = Some("sin conexión".into());
        assert_eq!(login.step(failed, at(61_000)), Step::Wait);
    }

    #[test]
    fn one_that_takes_too_long_is_shown_wherever_it_is() {
        let (mut login, at) = begun(false);
        assert_eq!(login.step(page(O2), at(11_900)), Step::Wait);
        assert_eq!(login.step(page(O2), at(12_000)), Step::Show);
    }

    #[test]
    fn a_quiet_one_is_given_up_instead_of_shown() {
        let (mut login, at) = begun(true);
        assert_eq!(login.step(page(ASKING), at(300)), Step::Wait);
        assert_eq!(login.step(page(ASKING), at(1800)), Step::Fail(ASKS.into()));
        assert!(!login.shown);
    }

    #[test]
    fn says_why_it_failed() {
        let (mut login, at) = begun(false);
        let mut offline = page("");
        offline.failure = Some("La conexión a Internet parece estar desactivada.".into());
        assert!(
            matches!(login.step(offline, at(300)), Step::Fail(why) if why.contains("conexión a Internet"))
        );

        let (mut login, at) = begun(false);
        let mut closed = page(ASKING);
        closed.closed = true;
        assert!(
            matches!(login.step(closed, at(300)), Step::Fail(why) if why.contains("Has cerrado"))
        );

        // Passing by the page of a refused login isn't being refused.
        let refused = format!("{O2}/ui/html/oauth.html?error=x");
        let (mut login, at) = begun(false);
        for n in 1..REFUSED_AFTER as u64 {
            assert_eq!(login.step(page(&refused), at(n * 300)), Step::Wait);
        }
        assert_eq!(login.step(page(O2), at(3000)), Step::Wait);
        assert_eq!(login.step(page(&refused), at(3300)), Step::Wait);
        for n in 1..REFUSED_AFTER as u64 - 1 {
            assert_eq!(login.step(page(&refused), at(3300 + n * 300)), Step::Wait);
        }
        assert!(
            matches!(login.step(page(&refused), at(6300)), Step::Fail(why) if why.contains("ha rechazado"))
        );
    }

    #[test]
    fn only_a_loaded_page_of_another_host_waits_for_the_user() {
        let host = "cloud.o2online.es";
        assert!(waits_for_user(
            "https://apiseg.telefonica.es/x",
            false,
            host
        ));
        assert!(!waits_for_user(
            "https://apiseg.telefonica.es/x",
            true,
            host
        ));
        assert!(!waits_for_user("https://cloud.o2online.es/x", false, host));
        assert!(!waits_for_user("about:blank", false, host));
        assert!(!waits_for_user("https://", false, host));
        assert!(!waits_for_user("", false, host));
    }

    #[test]
    fn the_log_keeps_the_last_logins_and_the_device() {
        let file =
            std::env::temp_dir().join(format!("cumulo-logins-{}.json", uuid::Uuid::new_v4()));
        assert!(Kept::read(&file).logins.is_empty());
        let mut kept = Kept {
            device: Some("web-1".into()),
            ..Kept::default()
        };
        for at in 0..LOG_MAX as u64 + 5 {
            kept.note(Login {
                at,
                shown: at % 2 == 0,
            });
        }
        kept.write(&file);
        let again = Kept::read(&file);
        assert_eq!(again.device.as_deref(), Some("web-1"));
        assert_eq!(again.logins.len(), LOG_MAX);
        assert_eq!(again.logins.first().unwrap().at, 5);
        // A damaged one is none.
        std::fs::write(&file, "{no es json").unwrap();
        assert!(Kept::read(&file).logins.is_empty());
        let _ = std::fs::remove_file(file);
    }
}
