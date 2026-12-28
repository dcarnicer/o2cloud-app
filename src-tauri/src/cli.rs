use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

use crate::cli_schema::{self, Capabilities, Envelope, Event, WaitingEvent};
use crate::service::Service;
use crate::types::{CliInfo, CliRelease};

/// The CLI's releases, newest first: one page is plenty to find the newest
/// of the major version the app supports (see `newest_supported_release`).
/// Not `/releases/latest`: the CLI keeps a 1.x branch, and a fix released
/// there after a 2.x becomes GitHub's «latest», which Settings would never
/// offer.
const RELEASES_API: &str =
    "https://api.github.com/repos/danielperez9430/o2cloud-cli/releases?per_page=30";
const USER_AGENT: &str = "o2cloud-desktop/0.1";

/// The oldest CLI the app supports: always the latest release, bundled
/// with the app. 2.9.1 updates `zbus`: on Linux, another program on the
/// same D-Bus could cut the CLI off from the keychain (RUSTSEC-2026-0724).
/// 2.9.0 has `upload-zip` send a large folder in several zips; the app
/// makes its own zips and does the same (`zipper::volumes`). 2.8.0 is 2.7.1
/// with its Linux downloads renamed (`asset_name`). 2.7.1 sends a file of up
/// to 4 GiB whole (2.7.0, of up to 4000 MiB): `transfer::goes_in_parts` goes
/// by it. It also counts as there what it sent to a folder in the last
/// minutes though O2 doesn't list it yet, so a retry doesn't leave a second
/// copy. 2.7.0 copies a folder with
/// everything in it (`cp -r`, on the server, which «Copiar a…» uses for
/// folders) and downloads a label (`download-dir --label`).
/// 2.6.0 lets the mobile-app login (the app login that renews itself, now
/// also offered in Cúmulo with the CLI's window) sign in to Movistar Cloud
/// too, so a Movistar session can renew itself as O2's does; and the CLI's
/// own login window no longer aborts on macOS when it loses focus (the app
/// still has its own window for the web login, `commands::LOGIN_WINDOW`).
/// 2.5.0 takes typed IDs (`file:<id>`, `folder:<id>`,
/// `link:<id>`), which name only that kind and never fall back to a name:
/// the app addresses everything by them. 2.4.2 refuses a `.tmp`
/// name before uploading, and says what Movistar Cloud's MED-1048 and a
/// stalled Movistar upload mean; 2.4.1 explains MED-1000 and COM-1011.
/// 2.4.0 no longer sends the URL a redirect came from (the session's
/// `validationkey` in it) as `Referer`, nor follows one to plain HTTP: the
/// reason to ship it. It also has a folder's `rm -r` that fails partway say
/// what went to the trash (`trashed`, `partial_failure`) and calls a dropped
/// connection a network failure (exit 7) where it said an API one. 2.3.2 has `status` fail on a session it can't
/// read (a locked keychain, a damaged file) instead of saying there is none,
/// and needs `--yes` for `rm -r` without a terminal; 2.3.1 names Movistar
/// Cloud in its messages. 2.3.0 adds Movistar Cloud, experimental (`--service
/// movistar` at login; the session remembers its service, which `status` and
/// `login --json` give as `service`), offered by the login dialog, and
/// `faces` (face recognition on or off), which Ajustes uses. 2.2.1 reads
/// O2's answers with a serde_json that a JSON nested deep enough no longer
/// overflows (RUSTSEC-2026-0650). 2.2.0 is the first the app reads: 2.0 gave every command
/// one JSON output, schema 2 (`cli_schema`), and keeps the session where a
/// 1.x can't read it, so no 1.x is used any more (V2_PLAN.md); 2.1 and 2.2
/// edit labels and list links to files. It has everything 1.x brought:
/// 1.9.1 fixes a Windows stack overflow and a run that waited
/// for another to release the session lock; 1.9.0 gives `added` (when a file
/// was added to the account, which a rename or move doesn't change) in
/// `ls`/`find --json`, shown and sorted by the folder view, and has
/// `upload-dir --update` say what it changed (the app already shows its own
/// dry run and counts). 1.8.2 matches local names with the cloud's however their
/// accents are encoded (NFD on a macOS disk, NFC in O2; o2cloud-cli#84),
/// which «Sincronizar carpeta» relies on, and no longer garbles a file
/// renamed to a name with accents or «ñ». 1.8.1 waits for an upload O2 didn't answer (a `504` once a
/// part was sent) to show up in its folder, with a `waiting` event the
/// upload watchdog gives time to (see `Waiting::Unanswered`). 1.7.1 deletes
/// one by one what O2's «empty» leaves in the trash, saying what is still
/// there (exit 6). 1.7.0 has `trash` (list, restore, delete for good, empty),
/// which the Papelera view uses. 1.6.2–1.6.4 warn about names O2 changes and files there
/// more than once (the app ignores the warnings). 1.6.1 says a part there twice whose
/// copies aren't all this file's is that, not another version to
/// overwrite (which would replace every part). 1.6.0 resumes a file in parts with a
/// part there twice (from the oldest copy, trashing the others) instead of
/// refusing it, which the persistent queue's resumes rely on, and lists a
/// folder O2 keeps with no name instead of failing on the whole account.
/// 1.5.1 gives up a dead connection
/// itself (2 min) and waits for O2's answer to a sent part (10 min), which
/// the upload watchdog relies on. 1.5.0 is required for the previews in
/// folder views (`thumbnails <id>...`) and Música's albums (song tags in
/// `media music`). 1.2.0 brought Momentos, Lugares, Música, Documentos and
/// the slideshow (`labels` with covers, locations and thumbnails, `media`,
/// signed URLs), and lists a file as soon as it's uploaded. 1.0.0 brought `--json-lines`
/// (upload progress and SHA-256 from the CLI itself), `--on-conflict`
/// (a file of another size is asked about, not uploaded as `name (1)`), and
/// its exit codes and JSON errors. It also has everything earlier versions
/// brought: linear `ls` and the file-list cache (0.11, 0.12), the by-ID/path
/// fast path (0.10), and the download-integrity, SAPI, fresh-ID and native
/// split fixes (0.9). Older versions are detected but not used; Settings
/// offers the update.
pub const MIN_VERSION: &str = "2.9.1";

/// The CLI's major version the app is written for. A new major version can
/// change behaviour the app relies on, so Settings doesn't offer it until the
/// app is updated for it.
pub const SUPPORTED_MAJOR: u64 = 2;

/// Whether Settings installs newer CLIs from GitHub. Not on macOS: there the
/// CLI keeps the session in the login keychain, which trusts programs by
/// their signature. The bundled CLI is signed in CI with the app's
/// certificate under a fixed identifier, so one «Permitir siempre» holds
/// across app updates; a CLI from GitHub keeps its author's ad-hoc
/// signature, and macOS would ask for the user's password once for each.
/// On macOS the CLI is updated with the app (which bundles every new CLI),
/// and a CLI Settings installed before isn't used.
pub const MANAGED_UPDATES: bool = !cfg!(target_os = "macos");

/// The CLI's environment variables for its app login: the OAuth client id
/// and secret the user supplies. They are only ever passed in the
/// environment of that run, never in argv (where the process list and the
/// CLI's own errors would show them), and never inherited from the app's
/// environment.
pub const OAUTH_CLIENT_ID_ENV: &str = "O2CLOUD_OAUTH_CLIENT_ID";
pub const OAUTH_CLIENT_SECRET_ENV: &str = "O2CLOUD_OAUTH_CLIENT_SECRET";

/// A command that runs the CLI at `path`. Every run of the CLI starts here:
/// `run_inner`, `version_of`, `capabilities_of` and the live tests.
///
/// The session is where the CLI keeps it: from 2.0, its secrets in the
/// system's keychain (macOS Keychain, Windows Credential Manager, the Secret
/// Service on Linux) and the rest in `auth.json`; a 1.x session moves there
/// on the first run, after which a 0.5.x app (CLI 1.x) can't read it. The
/// app doesn't set `O2CLOUD_KEYCHAIN`, so one the user set (`0`: all in
/// `auth.json`, e.g. on a machine without a keychain) still applies.
///
/// The service (O2 Cloud or Movistar Cloud, CLI 2.3) is the session's: the
/// app says it with `--service` at the login, and the runs the front asks
/// for take it from the session. The runs of a queued job or a library sync
/// say the service they are for (`for_service`), so the CLI refuses a
/// session of the other one instead of sending that account's folder IDs
/// there. An `O2CLOUD_SERVICE` in the environment the app was started from
/// would make every run ask for another service than the session's (and so
/// refuse it), so it isn't passed on. (`service` in the CLI's `config.toml`
/// would do the same; the docs say so.)
///
/// The app login's OAuth client is removed from every inherited
/// environment too: `run_login_app` sets it only for that login's run.
pub fn command(path: impl AsRef<Path>) -> std::process::Command {
    let mut command = std::process::Command::new(path.as_ref());
    command.env_remove("O2CLOUD_SERVICE");
    command.env_remove(OAUTH_CLIENT_ID_ENV);
    command.env_remove(OAUTH_CLIENT_SECRET_ENV);
    command
}

/// `text` with every occurrence of `secret` replaced by `<redacted>`: the
/// app's last guard so a credential never reaches a message or a log.
pub fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "<redacted>")
}

/// The values of the secret environment variables in `env`: they are
/// redacted from the CLI's stderr, its log lines and the app's errors.
/// (stdout is left alone: it is parsed as JSON; callers redact its errors.)
fn env_secret_values(env: &[(&str, &str)]) -> Vec<String> {
    const SECRET_KEYS: [&str; 3] = [
        OAUTH_CLIENT_SECRET_ENV,
        "O2CLOUD_VALIDATIONKEY",
        "O2CLOUD_JSESSIONID",
    ];
    env.iter()
        .filter(|(key, _)| SECRET_KEYS.contains(key))
        .map(|(_, value)| (*value).to_string())
        .filter(|value| !value.is_empty())
        .collect()
}

/// `command`, without a console window on Windows: for the quick runs
/// outside `run_inner`, some of them while the app starts.
fn hidden_command(path: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = command(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

/// Returned when O2 no longer accepts the stored session. The frontend opens
/// the app's login window when it sees this.
pub const SESSION_EXPIRED: &str = "La sesión de O2 ha caducado. Vuelve a iniciar sesión.";

/// A CLI run said the session ended (`session_expired`, `not_logged_in`,
/// `auth_failed`, or the CLI going for its login window) since the last
/// login or `status` that found it active. For a session that renews itself
/// (the CLI's app login), whose `status` says `expired` until a command
/// renews it, this is the renewal failing: from then on it counts as ended
/// (`commands::session_status`) until a login, or a `status` that finds it
/// active again.
static SESSION_ENDED: AtomicBool = AtomicBool::new(false);

/// A run said the session ended (see `SESSION_ENDED`).
pub fn note_session_ended() {
    #[cfg(test)]
    ENDED_NOTES.with(|notes| notes.set(notes.get() + 1));
    SESSION_ENDED.store(true, Ordering::SeqCst);
    forget_session_trust();
}

/// How long a session the service accepted is taken as still good: the
/// commands in that time don't each ask `status` first
/// (`commands::ensure_session`). Should it end meanwhile, the command
/// itself says so (exit 4, or the CLI going for its login window, which
/// the runner stops), and that forgets it at once.
pub const SESSION_TRUSTED_FOR: Duration = Duration::from_secs(45);

/// The service whose session a `status` last found usable, and when: only
/// work for that service's account is spared the next `status`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SessionTrust {
    seen: Option<(Service, std::time::Instant)>,
}

impl SessionTrust {
    fn trust(&mut self, service: Service, now: std::time::Instant) {
        self.seen = Some((service, now));
    }

    fn forget(&mut self) {
        self.seen = None;
    }

    /// Whether `service`'s session was found usable less than
    /// `SESSION_TRUSTED_FOR` before `now`. Never the other service's.
    fn trusts(&self, service: Service, now: std::time::Instant) -> bool {
        self.seen.is_some_and(|(seen, at)| {
            seen == service && now.saturating_duration_since(at) < SESSION_TRUSTED_FOR
        })
    }
}

#[cfg(not(test))]
static SESSION_TRUST: Mutex<SessionTrust> = Mutex::new(SessionTrust { seen: None });

#[cfg(test)]
thread_local! {
    /// Each test's own: the tests that run at once note sessions too.
    static SESSION_TRUST: std::cell::RefCell<SessionTrust> =
        std::cell::RefCell::new(SessionTrust::default());
}

fn with_session_trust<T>(f: impl FnOnce(&mut SessionTrust) -> T) -> T {
    #[cfg(not(test))]
    return f(&mut SESSION_TRUST.lock().unwrap());
    #[cfg(test)]
    return SESSION_TRUST.with(|trust| f(&mut trust.borrow_mut()));
}

/// A `status` found `service`'s session usable.
pub fn trust_session(service: Service) {
    with_session_trust(|trust| trust.trust(service, std::time::Instant::now()));
}

/// The session must be asked about again before the next command: a login
/// or a logout, the service changed, or a run found it ended or another
/// service's.
pub fn forget_session_trust() {
    with_session_trust(SessionTrust::forget);
}

/// Whether work for `service`'s account can go ahead without a `status`.
pub fn session_trusted(service: Service) -> bool {
    with_session_trust(|trust| trust.trusts(service, std::time::Instant::now()))
}

#[cfg(test)]
thread_local! {
    /// How many times this test's thread noted the session as ended: the
    /// flag itself is shared by the tests that run at once.
    pub static ENDED_NOTES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Whether one did since the session was last found active.
pub fn session_ended_since_active() -> bool {
    SESSION_ENDED.load(Ordering::SeqCst)
}

/// A login, or a `status` that found the session active.
pub fn note_session_active() {
    SESSION_ENDED.store(false, Ordering::SeqCst);
}

/// The exit code of a run that failed on the network, or with server
/// errors O2 kept giving (`network`, `server_error`): it may never have
/// reached the account, so it says nothing of the session.
const NETWORK_FAILED: i32 = 7;

/// Whether a run of `args` talks to the service with the session. Not the
/// commands that read nothing of the account (`fix` looks at local files,
/// `debug-report` gathers the CLI's own logs, `capabilities` and
/// `--version` say what the CLI is), nor `logout`, which ends it.
fn talks_to_service(args: &[String]) -> bool {
    !matches!(
        subcommand(args),
        None | Some("capabilities" | "--version" | "version" | "fix" | "debug-report" | "logout")
    )
}

/// Whether a run that ended with this exit code (none: a signal) shows the
/// service answered it. One killed, stalled or dropped (`Err` before an
/// exit), or that failed on the network, didn't reach it.
fn service_answered(code: Option<i32>) -> bool {
    code.is_some_and(|code| code != NETWORK_FAILED)
}

/// When the CLI's runs last used the session: when the last one that
/// talked to the service ended (`talks_to_service`), and how many such runs
/// are going now. Any run counts, the front's, the queue's and the
/// library's, `status` included; one that didn't reach the service
/// (`service_answered`) doesn't. The app keeps a web session alive by it
/// (`keep_alive`).
///
/// In wall-clock time (`SystemTime`), not `Instant`: on macOS an `Instant`
/// doesn't advance while the Mac sleeps, so after a night asleep a run from
/// before would look minutes old, and the app would wait up to
/// `keep_alive::KEEP_ALIVE_AFTER` more before asking O2, whose clock ran all
/// the while, whether the session is still there. With the wall clock the
/// first check after waking sees the hours gone, and asks.
#[derive(Debug, Default, Clone, Copy)]
pub struct CliActivity {
    last: Option<std::time::SystemTime>,
    running: usize,
}

impl CliActivity {
    fn started(&mut self) {
        self.running += 1;
    }

    /// A run ended at `now`; `used` if the service answered it.
    fn ended(&mut self, now: std::time::SystemTime, used: bool) {
        self.running = self.running.saturating_sub(1);
        if used {
            self.last = Some(now);
        }
    }

    /// When the session was last used: `now` while a run is going (an
    /// upload of hours uses it all along), else when the last one ended;
    /// the epoch if none has since the app started.
    fn last_used(&self, now: std::time::SystemTime) -> std::time::SystemTime {
        if self.running > 0 {
            now
        } else {
            self.last.unwrap_or(std::time::UNIX_EPOCH)
        }
    }
}

static CLI_ACTIVITY: Mutex<CliActivity> = Mutex::new(CliActivity {
    last: None,
    running: 0,
});

fn with_activity<T>(f: impl FnOnce(&mut CliActivity) -> T) -> T {
    f(&mut CLI_ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()))
}

/// When a CLI run last used the session (see `CliActivity`).
///
/// `now` is the instant the caller compares it with: read apart, a run that
/// went on between the two readings would be "used after now".
pub fn session_last_used(now: std::time::SystemTime) -> std::time::SystemTime {
    with_activity(|activity| activity.last_used(now))
}

/// A run of the CLI that talks to the service, noted in `CLI_ACTIVITY`
/// while it lasts and when it ends, however it ends (a kill, the login
/// window, an error): as having used the session only if it ended with an
/// exit that proves the service answered (`service_answered`).
struct ServiceRun {
    answered: bool,
}

impl ServiceRun {
    /// A run of `args` that has started, if it talks to the service.
    fn start(args: &[String]) -> Option<Self> {
        if !talks_to_service(args) {
            return None;
        }
        with_activity(CliActivity::started);
        Some(Self { answered: false })
    }
}

impl Drop for ServiceRun {
    fn drop(&mut self) {
        with_activity(|activity| activity.ended(std::time::SystemTime::now(), self.answered));
    }
}

/// What the app runs for one service's account: a queued job (its folder
/// IDs are that account's) or a library sync (its snapshots are). See
/// `for_service`.
struct RunFor {
    service: Service,
    /// The session turned out to be another service's: a run of the CLI
    /// refused it (`CliError::other_service`), or a `status` said so.
    other_service: AtomicBool,
}

tokio::task_local! {
    static RUN_FOR: Arc<RunFor>;
}

/// Run `work` for `service`'s account. Every CLI run in it (in this task:
/// what it spawns is on its own) says `--service <service>`, so the CLI
/// refuses a session of the other service (CLI 2.3.0's `service::adopt`:
/// `auth_failed`, exit 4, the session left as it is) rather than use it,
/// whenever the session changed (the app's login dialog, or `o2cloud
/// --service … login` in a terminal). Such a refusal ends the work as an
/// ended session does (`SESSION_EXPIRED`, which every step already stops
/// at) without counting as one; the second value says it happened.
pub async fn for_service<F: std::future::Future>(service: Service, work: F) -> (F::Output, bool) {
    let scope = Arc::new(RunFor {
        service,
        other_service: AtomicBool::new(false),
    });
    let output = RUN_FOR.scope(scope.clone(), work).await;
    let other_service = scope.other_service.load(Ordering::SeqCst);
    // Work within another (a library sync within a job): that one is
    // stopped by it too.
    if other_service {
        note_other_service();
    }
    (output, other_service)
}

/// The service the work running now is for (see `for_service`), if any.
pub fn run_service() -> Option<Service> {
    RUN_FOR.try_with(|run| run.service).ok()
}

/// Run `work`, which work for `service` (its `run_service`, taken before
/// spawning) runs on a task of its own, for that same service: a
/// task-local isn't inherited, so without this the task's CLI runs would
/// say no `--service`. With no service, as it is. The second value says
/// the session turned out to be another service's: the work that spawned
/// it notes it for itself once joined (`note_other_service`).
pub async fn spawned_for<F: std::future::Future>(
    service: Option<Service>,
    work: F,
) -> (F::Output, bool) {
    match service {
        Some(service) => for_service(service, work).await,
        None => (work.await, false),
    }
}

/// The session is another service's than the work running now is for:
/// noted for it. Whether there is such work.
pub fn note_other_service() -> bool {
    // Whichever service it was trusted for, it is asked about again.
    forget_session_trust();
    RUN_FOR
        .try_with(|run| run.other_service.store(true, Ordering::SeqCst))
        .is_ok()
}

/// The command of `args`, past the global options the app puts first
/// (`--service <id>`, `--profile <name>`).
fn subcommand(args: &[String]) -> Option<&str> {
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        match arg {
            "--service" | "--profile" => {
                args.next();
            }
            arg if arg.starts_with("--service=") || arg.starts_with("--profile=") => {}
            arg => return Some(arg),
        }
    }
    None
}

/// `args` for `service`'s account (see `for_service`): with `--service`
/// first, except for the commands that don't run for an account's files:
/// `status` says whose the session is (with another service it would fail,
/// `auth_failed`, since CLI 2.3.2), a login chooses its own (`login_args`
/// always says it), and the rest don't read the session. `logout` goes
/// without it, so it ends the session there is, whatever its service (since
/// CLI 2.4.0, `--service` would leave another service's session alone).
fn with_service(args: Vec<String>, service: Option<Service>) -> Vec<String> {
    let Some(service) = service else {
        return args;
    };
    match subcommand(&args) {
        None | Some("status" | "login" | "logout" | "capabilities" | "--version" | "version") => {
            args
        }
        Some(_) if args.iter().any(|arg| arg == "--service") => args,
        Some(_) => ["--service".to_string(), service.id().to_string()]
            .into_iter()
            .chain(args)
            .collect(),
    }
}

/// A fallback for the login window the CLI opens for an expired session: it
/// crashes on macOS before CLI 2.6.0, and the app has its own login flow, so
/// the CLI is stopped as soon as it announces one. Since CLI 2.6.0 (2.9.1
/// is bundled) a run without a terminal fails with exit 4 instead of opening it
/// (`CliError::ends_session`), and `run_inner` clears `O2CLOUD_LOGIN_WINDOW`
/// so nothing forces it; this marker still catches an older CLI, or a window
/// announced some other way.
const LOGIN_WINDOW_MARKER: &str = "Opening login window";

pub fn version_supported(version: &str) -> bool {
    let (Ok(version), Ok(minimum)) = (
        semver::Version::parse(version),
        semver::Version::parse(MIN_VERSION),
    ) else {
        return false;
    };
    version >= minimum && version.major == SUPPORTED_MAJOR
}

/// Why the app doesn't use a CLI of `version` (see `version_supported`).
fn unsupported_version(what: &str, version: &str) -> String {
    match semver::Version::parse(version) {
        Ok(v) if v.major > SUPPORTED_MAJOR => format!(
            "{what} ({version}) es de una versión que esta app todavía no admite: usa la \
             {SUPPORTED_MAJOR}.x, desde la {MIN_VERSION}."
        ),
        _ => format!("{what} ({version}) es anterior a la versión mínima {MIN_VERSION}."),
    }
}

pub struct CliManager {
    path: RwLock<PathBuf>,
    version: RwLock<String>,
    source: RwLock<String>,
    /// What the CLI in use can do, read once (see `capabilities`): with the
    /// path and version it was read from.
    capabilities: tokio::sync::Mutex<Option<(PathBuf, String, Capabilities)>>,
}

impl CliManager {
    pub fn discover(app: &AppHandle) -> Self {
        let (path, version, source) =
            discover_cli(app).unwrap_or_else(|_| (PathBuf::new(), "0.0.0".into(), "none".into()));
        Self {
            path: RwLock::new(path),
            version: RwLock::new(version),
            source: RwLock::new(source),
            capabilities: tokio::sync::Mutex::new(None),
        }
    }

    pub fn is_available(&self) -> bool {
        !self.path.read().unwrap().as_os_str().is_empty()
    }

    pub fn path_or_err(&self) -> Result<PathBuf, String> {
        if !self.is_available() {
            return Err("El CLI de O2 Cloud no está instalado. Instálalo desde Ajustes.".into());
        }
        let path = self.path();
        let version = self.version();
        if !version_supported(&version) {
            return Err(format!(
                "{} Actualízalo desde Ajustes.",
                unsupported_version("El CLI de O2 Cloud instalado", &version)
            ));
        }
        Ok(path)
    }

    /// What the CLI in use says it can do (`o2cloud capabilities --json`),
    /// checked to write schema 2. Read once per CLI, the first time it is
    /// asked for (not while the app starts), off the async runtime and
    /// without a console window; again only once Settings installs another.
    pub async fn capabilities(&self) -> Result<Capabilities, String> {
        let path = self.path_or_err()?;
        let version = self.version();
        // Held while reading: two callers at once read it once.
        let mut cached = self.capabilities.lock().await;
        if let Some((read_path, read_version, capabilities)) = cached.as_ref()
            && *read_path == path
            && *read_version == version
        {
            return Ok(capabilities.clone());
        }
        let capabilities = read_capabilities(&path).await?;
        *cached = Some((path, version, capabilities.clone()));
        Ok(capabilities)
    }

    pub fn info(&self) -> CliInfo {
        let path = self.path();
        let version = self.version();
        let available = !path.as_os_str().is_empty();
        CliInfo {
            path: path.to_string_lossy().to_string(),
            version: version.clone(),
            source: self.source.read().unwrap().clone(),
            available,
            supported: available && version_supported(&version),
            minimum_version: MIN_VERSION.into(),
            managed_updates: MANAGED_UPDATES,
        }
    }

    pub fn path(&self) -> PathBuf {
        self.path.read().unwrap().clone()
    }

    pub fn version(&self) -> String {
        self.version.read().unwrap().clone()
    }

    pub fn set(&self, path: PathBuf, version: String, source: String) {
        *self.path.write().unwrap() = path;
        *self.version.write().unwrap() = version;
        *self.source.write().unwrap() = source;
    }
}

pub fn exe_name() -> &'static str {
    if cfg!(windows) {
        "o2cloud.exe"
    } else {
        "o2cloud"
    }
}

fn bundled_dir() -> String {
    if cfg!(target_os = "macos") {
        // One universal CLI (arm64 + x86_64): Intel-only components in a
        // universal app make macOS warn that Intel support ends in macOS 28.
        "macos".into()
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x86_64".into()
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64".into()
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-aarch64".into()
    } else {
        "unknown".into()
    }
}

fn managed_current_path(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?.join("cli");
    let file = dir.join("current.json");
    let raw = std::fs::read_to_string(file).ok()?;
    #[derive(Deserialize)]
    struct Current {
        path: String,
    }
    let current: Current = serde_json::from_str(&raw).ok()?;
    let path = PathBuf::from(current.path);
    if path.is_file() { Some(path) } else { None }
}

fn version_of(path: &Path) -> Option<String> {
    // This runs while the app starts; don't flash a console window.
    let output = hidden_command(path).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_version(&String::from_utf8_lossy(&output.stdout))
}

/// What the CLI at `path` says it can do, checked to write schema 2 (see
/// `CliManager::capabilities`, which keeps it).
#[cfg(target_os = "ios")]
pub async fn read_capabilities(_path: &Path) -> Result<Capabilities, String> {
    use tokio::io::AsyncReadExt;
    let args = ["capabilities", "--json"].map(String::from).to_vec();
    let (mut run, mut output) = crate::embedded::start(args)?;
    let mut stdout = String::new();
    output
        .read_to_string(&mut stdout)
        .await
        .map_err(|e| e.to_string())?;
    capabilities_from(&CliExit {
        code: run.wait().await.unwrap_or(-1),
        output: CliOutput {
            stdout,
            stderr: String::new(),
        },
    })
}

/// What the CLI at `path` says it can do, checked to write schema 2 (see
/// `CliManager::capabilities`, which keeps it).
#[cfg(not(target_os = "ios"))]
pub async fn read_capabilities(path: &Path) -> Result<Capabilities, String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || capabilities_of(&path))
        .await
        .map_err(|e| e.to_string())?
}

fn capabilities_of(path: &Path) -> Result<Capabilities, String> {
    let output = hidden_command(path)
        .args(["capabilities", "--json"])
        .output()
        .map_err(|e| format!("No se pudo ejecutar {}: {e}", path.display()))?;
    capabilities_from(&CliExit {
        code: output.status.code().unwrap_or(-1),
        output: CliOutput {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        },
    })
}

/// What a `capabilities --json` run said, if it says schema 2.
fn capabilities_from(exit: &CliExit) -> Result<Capabilities, String> {
    let capabilities = envelope_of::<serde_json::Value, Capabilities>(exit)?
        .into_result()?
        .summary;
    if capabilities.schema != cli_schema::SCHEMA {
        return Err(format!(
            "El CLI de O2 Cloud ({}) dice que escribe el esquema {} y la app lee el {}: hace \
             falta la versión {MIN_VERSION} o una 2.x posterior. Actualízalo desde Ajustes.",
            capabilities.version,
            capabilities.schema,
            cli_schema::SCHEMA
        ));
    }
    Ok(capabilities)
}

fn parse_version(raw: &str) -> Option<String> {
    raw.lines()
        .find_map(|line| line.trim().strip_prefix("o2cloud "))
        .map(|v| v.trim().to_string())
}

/// A CLI found: its path, version and source (`env`, `managed`, `bundled`
/// or `system`).
type FoundCli = (PathBuf, String, String);

/// The CLIs of `candidates` that exist and answer `--version`.
fn probe(candidates: Vec<(PathBuf, String)>) -> Vec<FoundCli> {
    candidates
        .into_iter()
        .filter(|(path, _)| path.is_file())
        .filter_map(|(path, source)| version_of(&path).map(|version| (path, version, source)))
        .collect()
}

/// Where a CLI the user installed may be.
fn system_candidates() -> Vec<(PathBuf, String)> {
    let mut candidates = Vec::new();
    if let Ok(path) = which::which("o2cloud") {
        candidates.push((path, "system".into()));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push((home.join(".local/bin").join(exe_name()), "system".into()));
        candidates.push((home.join(".cargo/bin").join(exe_name()), "system".into()));
    }
    candidates
}

/// iOS: the one inside the app. Its path is only a name.
#[cfg(target_os = "ios")]
fn discover_cli(_app: &AppHandle) -> Result<FoundCli, String> {
    Ok((
        PathBuf::from("o2cloud"),
        o2cloud_cli::VERSION.into(),
        "bundled".into(),
    ))
}

#[cfg(not(target_os = "ios"))]
fn discover_cli(app: &AppHandle) -> Result<FoundCli, String> {
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();

    if let Ok(path) = std::env::var("O2CLOUD_CLI") {
        let path = PathBuf::from(path);
        candidates.push((path, "env".into()));
    }

    if MANAGED_UPDATES && let Some(path) = managed_current_path(app) {
        candidates.push((path, "managed".into()));
    }

    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = resource_dir
            .join("bin")
            .join(bundled_dir())
            .join(exe_name());
        candidates.push((bundled, "bundled".into()));
    }

    // What the app controls (or the user chose with `O2CLOUD_CLI`) is run
    // first. A CLI found on the system (PATH, ~/.local/bin, ~/.cargo/bin) is
    // run only if none of those works: the app doesn't execute whatever
    // `o2cloud` lies around at every start, and starts faster.
    let mut found = probe(candidates);
    if !found.iter().any(|c| version_supported(&c.1)) {
        found.extend(probe(system_candidates()));
    }

    choose_cli(&found).ok_or_else(|| "No se ha encontrado el CLI de O2 Cloud. Instálalo con `cargo install o2cloud-cli` o descarga un binario desde GitHub.".into())
}

/// Which of the CLIs found (path, version, source; in the order they were
/// looked for) to use. `O2CLOUD_CLI` is an explicit choice and wins if
/// supported. Then the newest of the app's own: one updated from Settings
/// once must not hide a newer one bundled with a later version of the app
/// (0.2.2 kept running a managed 1.2.1 over its bundled 1.4.1), nor the
/// other way round; on a tie, the managed one. The system's is used only
/// if the app has none. An older CLI is used only if none meets the
/// minimum, so the app can still show which version needs updating.
fn choose_cli(found: &[FoundCli]) -> Option<FoundCli> {
    let supported = |c: &&FoundCli| version_supported(&c.1);
    let version = |c: &FoundCli| semver::Version::parse(&c.1).ok();
    let newest_own = found
        .iter()
        .filter(supported)
        .filter(|c| c.2 == "managed" || c.2 == "bundled")
        .fold(None, |best: Option<&FoundCli>, c| match best {
            Some(b) if version(b) >= version(c) => Some(b),
            _ => Some(c),
        });
    found
        .iter()
        .find(|c| c.2 == "env" && supported(c))
        .or(newest_own)
        .or_else(|| found.iter().find(supported))
        .or_else(|| found.first())
        .cloned()
}

#[derive(Serialize, Clone)]
struct LogLine {
    stream: String,
    line: String,
}

pub struct CliOutput {
    pub stdout: String,
    pub stderr: String,
}

/// The next line of a run's output, without its end, or `None` once there
/// is no more. Read as bytes (`raw` is the buffer, kept between lines): a
/// line that isn't UTF-8 (a file name from a disk in another encoding) is
/// read all the same, with `�` for what isn't. `lines()` ends at such a
/// line: the rest was never read, the envelope after it included, and a
/// CLI with more to say than the pipe holds waited on it.
async fn next_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    raw: &mut Vec<u8>,
) -> Option<String> {
    raw.clear();
    match reader.read_until(b'\n', raw).await {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            if raw.last() == Some(&b'\n') {
                raw.pop();
                if raw.last() == Some(&b'\r') {
                    raw.pop();
                }
            }
            Some(String::from_utf8_lossy(raw).into_owned())
        }
    }
}

async fn collect_stream<R: AsyncRead + Unpin>(
    reader: R,
    app: AppHandle,
    stream: &'static str,
    mut login_window: Option<tokio::sync::oneshot::Sender<()>>,
    watched: Option<Arc<Watched>>,
    events: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    secrets: Arc<Vec<String>>,
) -> String {
    let mut reader = BufReader::new(reader);
    let mut raw = Vec::new();
    let mut collected = String::new();
    while let Some(mut line) = next_line(&mut reader, &mut raw).await {
        // Noted before redacting: a secret can't be part of the CLI's
        // announcement, but the announcement is matched on its own text.
        let login_window_announcement = stream == "stderr" && opens_login_window(&line);
        // The CLI's messages never carry session secrets, and the app's
        // app-login credentials are kept out of its logs too.
        if stream == "stderr" && !secrets.is_empty() {
            for secret in secrets.iter() {
                line = redact_secret(&line, secret);
            }
        }
        // `--json-lines` for a whole folder: every event goes to the caller,
        // and none is kept (a whole account is hundreds of thousands).
        if let Some(events) = &events {
            let _ = events.send(line);
            continue;
        }
        // `--json-lines` of one file: what its watcher looks at (progress,
        // waits, signs of life). Progress lines aren't kept: several a
        // second.
        if let Some(watched) = &watched
            && !watched.read(&line)
        {
            continue;
        }
        if login_window_announcement && let Some(tx) = login_window.take() {
            let _ = tx.send(());
        }
        collected.push_str(&line);
        collected.push('\n');
        // Only the CLI's messages reach the page's log: its JSON output
        // holds signed links (and a line per field).
        if stream == "stderr" {
            let _ = app.emit(
                "cli-log",
                LogLine {
                    stream: stream.to_string(),
                    line,
                },
            );
        }
    }
    collected
}

/// What a `--json-lines` `waiting` event says the CLI is waiting for. Data
/// doesn't move meanwhile, and that is not a stalled transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    /// O2 is still checking a copy uploaded moments ago (`MED-1017`), which
    /// a replacement must wait for (`reason: "validating"`, or `retry`
    /// events of that reason). In 2.x an overwrite sets the old copy aside
    /// before sending the new one, so this can come before the upload too.
    Validating,
    /// O2 didn't answer once the whole file or part was sent (a `502`/`504`,
    /// or the connection died waiting), and may have stored it all the
    /// same: the CLI looks for it in its folder for up to `patience`
    /// (`reason: "unanswered"`, `patience_s`) before failing.
    Unanswered { patience: Duration },
}

impl Waiting {
    /// What a `waiting` event waits for. Another reason a later CLI adds
    /// is taken as a short wait, as `validating` is.
    pub(crate) fn of(event: &WaitingEvent) -> Self {
        if event.reason == "unanswered" {
            Waiting::Unanswered {
                patience: event
                    .patience_s
                    .map(Duration::from_secs)
                    .unwrap_or(UNANSWERED_PATIENCE_MAX),
            }
        } else {
            Waiting::Validating
        }
    }
}

/// How long the CLI waits for an unanswered upload at most (2 min plus 4
/// per GB, up to 20): for an event without `patience_s`.
const UNANSWERED_PATIENCE_MAX: Duration = Duration::from_secs(20 * 60);

/// What a `--json-lines` run of one file has said so far that its watcher
/// looks at (see `run_events`): kept up to date by the reader of its
/// output, line by line.
#[derive(Debug, Default)]
pub struct Watched {
    /// The `bytes` of the latest `progress` event: how much of the file the
    /// CLI has moved. It can go back: a piece sent again after a busy
    /// answer is counted again from its start.
    bytes: AtomicU64,
    /// How far the latest `progress` went past the one before (0 when it
    /// went back): what the CLI moved between two of them, at least 250 ms
    /// apart (see `transfer::all_sent`).
    step: AtomicU64,
    /// The `size` of the latest `progress`: the whole file's.
    size: AtomicU64,
    /// Events other than `progress` read so far: each says the CLI is
    /// alive and doing something (a retry, a wait, the file done).
    events: AtomicU64,
    /// The latest wait the CLI announced, until taken.
    waiting: Mutex<Option<Waiting>>,
}

impl Watched {
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    pub fn step(&self) -> u64 {
        self.step.load(Ordering::Relaxed)
    }

    pub fn size(&self) -> u64 {
        self.size.load(Ordering::Relaxed)
    }

    pub fn events(&self) -> u64 {
        self.events.load(Ordering::Relaxed)
    }

    pub fn take_waiting(&self) -> Option<Waiting> {
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Take one line of the run's stdout. Whether to keep it with the
    /// output: all but `progress` lines.
    pub(crate) fn read(&self, line: &str) -> bool {
        let Ok(event) = cli_schema::parse_event::<serde_json::Value, serde_json::Value>(line)
        else {
            return true;
        };
        if let Event::Progress(progress) = &event {
            let before = self.bytes.swap(progress.bytes, Ordering::Relaxed);
            self.step
                .store(progress.bytes.saturating_sub(before), Ordering::Relaxed);
            self.size.store(progress.size, Ordering::Relaxed);
            return false;
        }
        self.events.fetch_add(1, Ordering::Relaxed);
        let wait = match &event {
            Event::Waiting(waiting) => Waiting::of(waiting),
            // Several of these come before the first `waiting` (an
            // overwrite renames the old copy aside before the upload).
            Event::Retry(retry) if retry.reason == "validating" => Waiting::Validating,
            _ => return true,
        };
        let mut slot = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        // An unanswered wait not yet taken keeps its patience.
        if !(wait == Waiting::Validating && matches!(*slot, Some(Waiting::Unanswered { .. }))) {
            *slot = Some(wait);
        }
        true
    }
}

/// The wait a `--json-lines` line announces, if it is a `waiting` event.
#[cfg(test)]
pub(crate) fn waiting_event(line: &str) -> Option<Waiting> {
    match cli_schema::parse_event::<serde_json::Value, serde_json::Value>(line) {
        Ok(Event::Waiting(waiting)) => Some(Waiting::of(&waiting)),
        _ => None,
    }
}

/// The `bytes` of a `--json-lines` `progress` event, if `line` is one.
#[cfg(test)]
fn progress_bytes(line: &str) -> Option<u64> {
    match cli_schema::parse_event::<serde_json::Value, serde_json::Value>(line) {
        Ok(Event::Progress(progress)) => Some(progress.bytes),
        _ => None,
    }
}

/// `progress_bytes`, for the transfer module's live test.
#[cfg(test)]
pub fn progress_bytes_for_tests(line: &str) -> Option<u64> {
    progress_bytes(line)
}

/// What a CLI run ended with, when the caller looks at the exit code itself
/// (see `run_events`).
pub struct CliExit {
    pub code: i32,
    pub output: CliOutput,
}

fn opens_login_window(line: &str) -> bool {
    line.trim_start_matches(['→', ' '])
        .starts_with(LOGIN_WINDOW_MARKER)
}

/// Run the CLI and capture its output. Stdout/stderr lines are forwarded to
/// the frontend as `cli-log` events.
pub async fn run(app: &AppHandle, path: &Path, args: &[String]) -> Result<CliOutput, String> {
    run_watched_with_env(app, path, args, &[], |_| ControlFlow::Continue(())).await
}

/// Like `run`, returning the exit code with the output instead of failing
/// on one that isn't 0: for commands whose JSON still says what happened
/// when some of it failed (exit 6). An ended session is still an error.
pub async fn run_exit(app: &AppHandle, path: &Path, args: &[String]) -> Result<CliExit, String> {
    run_inner(app, path, args, &[], false, None, None, |_| {
        ControlFlow::Continue(())
    })
    .await
}

/// `run_exit`, calling `watch` as `run_watched` does: for a transfer whose
/// output the caller reads itself, whatever its exit code.
pub async fn run_exit_watched(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    run_inner(app, path, args, &[], false, None, None, watch).await
}

/// Like `run_exit`, with extra environment variables. Used for secrets such
/// as the login cookies, which would otherwise show up in the process list.
/// The CLI's own login window isn't allowed: the app has its own (see
/// `run_login_app` for the one login that needs the CLI's).
pub async fn run_with_env(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
) -> Result<CliExit, String> {
    run_inner(app, path, args, env, false, None, None, |_| {
        ControlFlow::Continue(())
    })
    .await
}

/// Like `run_with_env`, for the CLI's app login (`--service` in `args`):
/// the OAuth client id and secret go in the environment (never argv) and
/// the CLI opens its own login window for the phone number and SMS. Since
/// CLI 2.6.0 that window no longer crashes on macOS when it loses focus,
/// and explicit `login` opens it without a terminal (the app clears
/// `O2CLOUD_LOGIN_WINDOW`, which is only for automatic re-logins).
pub async fn run_login_app(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
) -> Result<CliExit, String> {
    run_inner(app, path, args, env, true, None, None, |_| {
        ControlFlow::Continue(())
    })
    .await
}

/// How often `run_watched` samples a running CLI.
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

/// After the CLI exits, its stdout/stderr should close at once. A descendant
/// holding the pipes must not leave the app waiting forever.
const STREAM_DRAIN_TIMEOUT: Duration = Duration::from_secs(10);

async fn drain_stream(mut task: tokio::task::JoinHandle<String>) -> Result<String, String> {
    match tokio::time::timeout(STREAM_DRAIN_TIMEOUT, &mut task).await {
        Ok(result) => result.map_err(|error| error.to_string()),
        Err(_) => {
            task.abort();
            Err("El CLI dejó una salida abierta; se ha cancelado la espera.".into())
        }
    }
}

async fn run_watched_with_env(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliOutput, String> {
    let exit = run_inner(app, path, args, env, false, None, None, watch).await?;
    if exit.code != 0 {
        let detail = if exit.output.stderr.trim().is_empty() {
            exit.output.stdout
        } else {
            exit.output.stderr
        };
        return Err(error_detail(&detail).to_string());
    }
    Ok(exit.output)
}

/// Run a CLI command with `--json-lines` for one file: what it says as it
/// goes is kept in `watched` (its progress, its waits, how many events),
/// `watch` is called as in `run_watched`, and the exit code is returned
/// with the output for the caller to read (the events but `progress` are
/// in `stdout`).
pub async fn run_events(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    watched: Arc<Watched>,
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    run_inner(app, path, args, &[], false, Some(watched), None, watch).await
}

/// Run a CLI command with `--json-lines`, sending each line of its stdout
/// to `events` as it comes instead of keeping it, and calling `watch` as in
/// `run_watched`. The exit code is returned with stderr; stdout comes back
/// empty.
pub async fn run_lines(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    events: tokio::sync::mpsc::UnboundedSender<String>,
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    run_inner(app, path, args, &[], false, None, Some(events), watch).await
}

/// How long a CLI asked to stop (SIGTERM; Ctrl+C on Windows, see `ctrl_c`)
/// has to end before it is killed. A 2.x CLI ends its output with
/// `cancelled` and exits (130) within 2 s; a killed one (SIGKILL) leaves no
/// `end` and no exit code.
pub const STOP_GRACE: Duration = Duration::from_secs(3);

/// The CLI processes not ended yet, by PID. Quitting the app stops them
/// (see `stop_children`): the transfer queue starts its job again on the
/// next launch, and a CLI left running too would send the same file twice.
/// A PID leaves as soon as its process is reaped, so no signal can reach
/// another process that got its number afterwards.
static CHILDREN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// Of those, the ones asked to stop because their run was dropped (a queue
/// job paused or removed), with when, until they are reaped (see
/// `stopped_runs_ended`).
static STOPPING: std::sync::Mutex<Vec<(u32, std::time::Instant)>> =
    std::sync::Mutex::new(Vec::new());

/// How long after its kill (`STOP_GRACE` after it was asked to stop) a CLI
/// may take to be reaped, as `stopped_runs_ended` waits for it: a killed
/// process ends at once, unless the system is very busy.
const REAP_MARGIN: Duration = Duration::from_secs(2);

/// Set by `stop_children`: the app is quitting, and no CLI run starts any
/// more (one started then would outlive the app).
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The process `pid` was reaped.
fn forget_child(pid: u32) {
    CHILDREN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|p| *p != pid);
    STOPPING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(p, _)| *p != pid);
}

#[cfg(unix)]
fn signal(pid: u32, signal: libc::c_int) {
    // SAFETY: a plain signal to a process this app started and hasn't
    // reaped (its PID is still its own).
    unsafe {
        libc::kill(pid as libc::pid_t, signal);
    }
}

/// Windows: the app's exe started only to send a CLI Ctrl+C, Windows' way to
/// ask a console program to stop as SIGTERM does elsewhere: a 2.x CLI then
/// ends its output with `cancelled` and exits 130 (Ctrl+Break kills it
/// outright, with no `end`). Each CLI has a console of its own, without a
/// window (CREATE_NO_WINDOW), and the event can only be sent from a process
/// attached to it. Not the app: attaching would drop its Ctrl handlers, the
/// "ignore Ctrl+C" it would need meanwhile passes to any CLI started then,
/// and a process has one console at a time. So a copy of the app's exe run
/// as `<exe> --cumulo-ctrl-c <pid>` does it and ends (`main` checks first of
/// all, before anything of the app starts), see `ctrl_c`.
#[cfg(windows)]
pub(crate) mod signaler {
    use std::ffi::OsString;
    use std::time::Duration;
    use windows_sys::Win32::System::Console::{
        AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
    };

    /// The argument that makes the app's exe the signaler; no other program
    /// would pass it.
    pub const FLAG: &str = "--cumulo-ctrl-c";

    /// The signaler's exit codes: the event was sent, or the step that
    /// failed.
    pub const SENT: i32 = 0;
    pub const NOT_ATTACHED: i32 = 2;
    pub const NOT_IGNORED: i32 = 3;
    pub const NOT_SENT: i32 = 4;

    /// How long the signaler stays on the CLI's console after sending: the
    /// console runs each process's handler on a thread of its own, this
    /// one's too (which ignores it). The CLI's ends long before.
    const LINGER: Duration = Duration::from_millis(300);

    /// The CLI's PID if the program's arguments (its own path first) are
    /// exactly `<exe> --cumulo-ctrl-c <pid>`, the PID in digits and not 0.
    /// Anything else is the app's.
    pub fn pid(args: impl IntoIterator<Item = OsString>) -> Option<u32> {
        let mut args = args.into_iter().skip(1);
        let (Some(flag), Some(number), None) = (args.next(), args.next(), args.next()) else {
            return None;
        };
        let number = number.to_str()?;
        if flag.to_str() != Some(FLAG)
            || number.is_empty()
            || !number.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        number.parse().ok().filter(|pid| *pid != 0)
    }

    /// If this process is the signaler, send the Ctrl+C: its exit code.
    pub fn run() -> Option<i32> {
        pid(std::env::args_os()).map(send)
    }

    /// Send Ctrl+C to the console of the process `pid`: `SENT`, or the step
    /// that failed.
    fn send(pid: u32) -> i32 {
        // SAFETY: plain Win32 calls on this process's own console, in a
        // process that does nothing else.
        unsafe {
            // A debug build's own console, or one it was started with; a
            // release build (a GUI app) has none, and this does nothing.
            FreeConsole();
            if AttachConsole(pid) == 0 {
                return NOT_ATTACHED;
            }
            // The event reaches every process on the console, this one too.
            if SetConsoleCtrlHandler(None, 1) == 0 {
                FreeConsole();
                return NOT_IGNORED;
            }
            if GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) == 0 {
                FreeConsole();
                return NOT_SENT;
            }
            std::thread::sleep(LINGER);
            FreeConsole();
        }
        SENT
    }

    /// Heed Ctrl+C, should the app have been started ignoring it (by a
    /// process that made it a group of its own, say): its CLIs would inherit
    /// that, and ignore the signaler's.
    pub fn heed_ctrl_c() {
        // SAFETY: a plain Win32 call; it needs no console.
        unsafe {
            SetConsoleCtrlHandler(None, 0);
        }
    }
}

/// How long the signaler may take before it is given up on (and killed):
/// it is done in about 0.3 s.
#[cfg(windows)]
const SIGNALER_LIMIT: Duration = Duration::from_secs(2);

/// Ask the CLI `pid` to stop with Ctrl+C, sent by the app's exe as the
/// `signaler`: whether it was sent. Blocks while the signaler runs.
#[cfg(windows)]
fn ctrl_c(pid: u32) -> bool {
    use std::os::windows::process::CommandExt;
    let Some(exe) = signaler_exe() else {
        return false;
    };
    let Ok(mut signaler) = std::process::Command::new(exe)
        .args([signaler::FLAG, &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
    else {
        return false;
    };
    let deadline = std::time::Instant::now() + SIGNALER_LIMIT;
    loop {
        match signaler.try_wait() {
            Ok(Some(status)) => return status.code() == Some(signaler::SENT),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = signaler.kill();
                let _ = signaler.wait();
                return false;
            }
        }
    }
}

/// `ctrl_c`, from async code: off the runtime's threads.
#[cfg(windows)]
async fn ask_to_stop(pid: u32) -> bool {
    tokio::task::spawn_blocking(move || ctrl_c(pid))
        .await
        .unwrap_or(false)
}

/// The signaler's exe: the app's own. A unit test runs in the test binary,
/// so there it is the app's, which cargo builds for the integration tests
/// into the profile's directory (`target/<profile>/`), some levels above
/// the test binary: `deps/` in Cargo's old layout, `build/<package>/<hash>/…`
/// in the newer one.
#[cfg(windows)]
fn signaler_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(test)]
    let exe = exe
        .ancestors()
        .skip(1)
        .map(|dir| dir.join("o2cloud-app.exe"))
        .find(|app| app.is_file())?;
    Some(exe)
}

/// Kill the process `pid` and the ones it started: Windows' SIGKILL.
#[cfg(windows)]
fn taskkill(pid: u32) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status();
}

/// Windows: every CLI process goes into one job that kills its members
/// when it closes. The job's only handle is this process's, so the CLIs
/// die with the app even if it is killed or crashes (`stop_children` only
/// runs on a normal quit); the queue starts their jobs again on the next
/// launch. macOS and Linux have no such tie, so there only a normal quit
/// stops them.
#[cfg(windows)]
mod job {
    use std::os::windows::io::RawHandle;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// The job's handle (an integer so the cell is `Sync`); never closed,
    /// so it closes when the app's process ends. 0: it couldn't be made.
    static JOB: OnceLock<usize> = OnceLock::new();

    fn create() -> usize {
        // SAFETY: plain Win32 calls; `info` is zeroed, as the API expects,
        // and outlives the call that reads it.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if set == 0 {
                return 0;
            }
            job as usize
        }
    }

    /// Put the process into the job. Best effort: without it the CLI still
    /// stops on a normal quit.
    pub fn assign(process: RawHandle) {
        let job = *JOB.get_or_init(create);
        if job != 0 {
            // SAFETY: both handles are valid; the process one is the
            // child's, held by its `tokio::process::Child`.
            unsafe {
                AssignProcessToJobObject(job as HANDLE, process as HANDLE);
            }
        }
    }
}

/// A CLI process while its run lasts, noted in `CHILDREN`. A run dropped
/// before its process ended (its queue job was paused or removed) asks it
/// to stop as a user's cancel does: SIGTERM, so a 2.x CLI ends its output
/// with `cancelled`, and a kill if it hasn't ended within `STOP_GRACE`.
struct Running {
    child: Option<tokio::process::Child>,
    pid: Option<u32>,
}

impl Running {
    /// Start `cmd`, unless the app is quitting, and note its process in
    /// `CHILDREN`: all while holding that list. `stop_children` sets
    /// `QUITTING` before it takes the list to see what to stop, so a CLI
    /// either starts in time to be on it or doesn't start at all.
    fn spawn(cmd: &mut tokio::process::Command, path: &Path) -> Result<Self, String> {
        let mut children = CHILDREN.lock().unwrap_or_else(|e| e.into_inner());
        if QUITTING.load(Ordering::SeqCst) {
            return Err("La app se está cerrando.".into());
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo ejecutar {}: {e}", path.display()))?;
        #[cfg(windows)]
        if let Some(handle) = child.raw_handle() {
            job::assign(handle);
        }
        let pid = child.id();
        children.extend(pid);
        Ok(Self {
            child: Some(child),
            pid,
        })
    }

    fn child(&mut self) -> &mut tokio::process::Child {
        self.child
            .as_mut()
            .expect("the process is there until its run ends")
    }

    /// Its process ended, and was reaped.
    fn ended(&mut self) {
        self.child = None;
        if let Some(pid) = self.pid {
            forget_child(pid);
        }
    }

    /// Kill it now (SIGKILL: no `end`), and wait for it.
    async fn kill(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill().await;
        }
        self.ended();
    }

    /// Ask it to stop (SIGTERM; Ctrl+C on Windows), kill it if it hasn't
    /// ended within `STOP_GRACE`, and wait for it.
    async fn stop(&mut self) {
        #[cfg(unix)]
        if let (Some(child), Some(pid)) = (self.child.as_mut(), self.pid) {
            signal(pid, libc::SIGTERM);
            if tokio::time::timeout(STOP_GRACE, child.wait()).await.is_ok() {
                self.ended();
                return;
            }
        }
        // The grace counts from the asking, as on Unix: the signaler's own
        // time is part of it. Killed at once if it couldn't be asked.
        #[cfg(windows)]
        if let (Some(child), Some(pid)) = (self.child.as_mut(), self.pid) {
            let deadline = tokio::time::Instant::now() + STOP_GRACE;
            if ask_to_stop(pid).await
                && tokio::time::timeout_at(deadline, child.wait())
                    .await
                    .is_ok()
            {
                self.ended();
                return;
            }
        }
        self.kill().await;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        #[cfg(unix)]
        if let (Some(pid), Ok(runtime)) = (self.pid, tokio::runtime::Handle::try_current()) {
            signal(pid, libc::SIGTERM);
            STOPPING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((pid, std::time::Instant::now()));
            runtime.spawn(async move {
                if tokio::time::timeout(STOP_GRACE, child.wait())
                    .await
                    .is_err()
                {
                    let _ = child.kill().await;
                }
                forget_child(pid);
            });
            return;
        }
        // The same with Ctrl+C, which the signaler sends off the runtime's
        // threads (it takes a moment): the kill comes `STOP_GRACE` after the
        // asking, as `stopped_runs_ended` expects, or at once if it couldn't
        // be asked.
        #[cfg(windows)]
        if let (Some(pid), Ok(runtime)) = (self.pid, tokio::runtime::Handle::try_current()) {
            let asked = std::time::Instant::now();
            STOPPING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((pid, asked));
            runtime.spawn(async move {
                let deadline = tokio::time::Instant::from_std(asked) + STOP_GRACE;
                if !ask_to_stop(pid).await
                    || tokio::time::timeout_at(deadline, child.wait())
                        .await
                        .is_err()
                {
                    let _ = child.kill().await;
                }
                forget_child(pid);
            });
            return;
        }
        // No runtime to wait on: killed at once.
        let _ = child.start_kill();
        if let Some(pid) = self.pid {
            forget_child(pid);
        }
    }
}

/// Wait until the CLI processes asked to stop when their runs were dropped
/// have ended and been reaped: before what a stopped job sent is cleaned
/// up, or a paused job starts again (two runs at once would send the same
/// file twice). One deaf to SIGTERM is killed `STOP_GRACE` after it was
/// asked to stop, so the wait for each lasts until `REAP_MARGIN` after
/// that, never ending between its kill and its end; one still there then
/// (stuck in the system) is waited for no longer.
pub async fn stopped_runs_ended() {
    let limit = STOP_GRACE + REAP_MARGIN;
    while STOPPING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|(_, asked)| asked.elapsed() < limit)
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Stop every CLI process still running: the app is quitting. Each is
/// asked to stop (SIGTERM; Ctrl+C on Windows: a 2.x CLI ends its output
/// with `cancelled`, exit 130) and killed if it hasn't ended within
/// `STOP_GRACE`; no new run starts from now on.
pub fn stop_children() {
    QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
    let pids = CHILDREN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    #[cfg(unix)]
    for &pid in &pids {
        signal(pid, libc::SIGTERM);
    }
    // All at once: each signaler takes a moment, and several CLIs may run
    // (one per lane, or two uploads).
    #[cfg(windows)]
    std::thread::scope(|scope| {
        for &pid in &pids {
            scope.spawn(move || ctrl_c(pid));
        }
    });
    // Their runs note each one that ends (the async runtime still runs).
    let alive = || -> Vec<u32> {
        CHILDREN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .copied()
            .filter(|pid| pids.contains(pid))
            .collect()
    };
    let deadline = std::time::Instant::now() + STOP_GRACE;
    while !alive().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    for pid in alive() {
        #[cfg(unix)]
        signal(pid, libc::SIGKILL);
        #[cfg(windows)]
        taskkill(pid);
    }
}

/// The speed limits from Settings, in bytes a second (0: none), for
/// uploads and for downloads.
static SPEED_LIMITS: std::sync::Mutex<(u64, u64)> = std::sync::Mutex::new((0, 0));

/// The slowest limit the CLI takes (16 KiB a second): slower could pass
/// for a dead connection.
pub const MIN_SPEED_LIMIT: u64 = 16 * 1024;

/// Use these limits from the next CLI run on (none or 0: no limit).
pub fn set_speed_limits(upload: Option<u64>, download: Option<u64>) {
    let limit = |rate: Option<u64>| match rate.unwrap_or(0) {
        0 => 0,
        rate => rate.max(MIN_SPEED_LIMIT),
    };
    *SPEED_LIMITS.lock().unwrap_or_else(|e| e.into_inner()) = (limit(upload), limit(download));
}

/// Whether uploads have a speed limit. Each run keeps to it by itself
/// (`--bwlimit`): two at once would go at twice the limit.
pub(crate) fn uploads_limited() -> bool {
    SPEED_LIMITS.lock().unwrap_or_else(|e| e.into_inner()).0 > 0
}

/// `args` with the speed limit of what they do: uploads (`upload`,
/// `upload-zip`, `upload-dir`), downloads (`download`, `download-dir`). A
/// transfer always says it, `--bwlimit 0` for none: the CLI's «no limit»
/// (its `throttle::parse_rate`), which wins over a `bwlimit` in the user's
/// own config.toml of the CLI, as the app's Settings should.
fn with_speed_limit(args: &[String], limits: (u64, u64)) -> Vec<String> {
    let rate = match args.first().map(String::as_str) {
        Some("upload" | "upload-zip" | "upload-dir") => limits.0,
        Some("download" | "download-dir") => limits.1,
        _ => return args.to_vec(),
    };
    let mut args = args.to_vec();
    args.push("--bwlimit".to_string());
    args.push(match rate {
        0 => "0".to_string(),
        rate => format!("{rate}B"),
    });
    args
}

#[cfg(not(target_os = "ios"))]
async fn run_inner(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
    allow_cli_login_window: bool,
    watched: Option<Arc<Watched>>,
    events: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    mut watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    if QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("La app se está cerrando.".into());
    }
    let limits = *SPEED_LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    // A login that fails says the cookies weren't taken, nothing of the
    // session there was: it isn't noted as ended (see `SESSION_ENDED`).
    let login = subcommand(args) == Some("login");
    let mut cmd = tokio::process::Command::from(command(path));
    cmd.args(with_service(with_speed_limit(args, limits), run_service()))
        .envs(env.iter().copied())
        // The web login is the app's own flow (a Tauri webview, see
        // `commands::login_cookies`), and an expired session must never
        // leave the CLI's native login window waiting behind the app's back:
        // before CLI 2.6.0 it crashed on macOS, and without a terminal the
        // CLI declines to open it (exit 4, a `session_expired` the app turns
        // into its own login). Clearing the variable makes sure an inherited
        // `O2CLOUD_LOGIN_WINDOW=1` can't force that window open. The app
        // login (`run_login_app`) is the one run that wants the CLI's own
        // window and isn't watched for this announcement.
        .env_remove("O2CLOUD_LOGIN_WINDOW")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Until `Running` takes it, and if the runtime goes before it ends.
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // tokio's Command has this method on Windows without the std trait.
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    // Not if the app has begun quitting meanwhile (see `Running::spawn`).
    let mut running = Running::spawn(&mut cmd, path)?;
    // Noted as using the session until it ends (see `CliActivity`).
    let mut service_run = ServiceRun::start(args);
    let stdout = running.child().stdout.take().ok_or("sin stdout")?;
    let stderr = running.child().stderr.take().ok_or("sin stderr")?;

    let secrets = Arc::new(env_secret_values(env));
    let (login_tx, mut login_rx) = tokio::sync::oneshot::channel();
    let out_task = tokio::spawn(collect_stream(
        stdout,
        app.clone(),
        "stdout",
        None,
        watched,
        events,
        secrets.clone(),
    ));
    let err_task = tokio::spawn(collect_stream(
        stderr,
        app.clone(),
        "stderr",
        (!allow_cli_login_window).then_some(login_tx),
        None,
        None,
        secrets,
    ));

    let pid = running.pid;
    let mut ticks = tokio::time::interval(WATCH_INTERVAL);
    ticks.tick().await; // the first tick is immediate
    let mut watch_login = true;
    let status = loop {
        tokio::select! {
            status = running.child().wait() => {
                running.ended();
                break status.map_err(|e| e.to_string())?;
            }
            result = &mut login_rx, if watch_login => {
                if result.is_ok() {
                    // The CLI was about to open its login window, which crashes
                    // on macOS and would wait for input behind the app's back.
                    running.kill().await;
                    let _ = drain_stream(out_task).await;
                    let _ = drain_stream(err_task).await;
                    if !login {
                        note_session_ended();
                    }
                    return Err(SESSION_EXPIRED.into());
                }
                // The stderr stream ended normally: stop watching it.
                watch_login = false;
            }
            _ = ticks.tick() => {
                if let Some(pid) = pid
                    && let ControlFlow::Break(reason) = watch(pid)
                {
                    // Stalled: asked to stop, so its log says so, and
                    // killed if it doesn't.
                    running.stop().await;
                    return Err(reason);
                }
            }
        }
    };
    // If the CLI announced a login window and exited before the select could
    // stop it, treat the command as an expired session anyway.
    if matches!(login_rx.try_recv(), Ok(())) {
        if !login {
            note_session_ended();
        }
        return Err(SESSION_EXPIRED.into());
    }
    if service_answered(status.code())
        && let Some(run) = service_run.as_mut()
    {
        run.answered = true;
    }
    let stdout = drain_stream(out_task).await?;
    let stderr = drain_stream(err_task).await?;
    Ok(CliExit {
        // Killed by a signal: no code, so an error.
        code: status.code().unwrap_or(-1),
        output: CliOutput { stdout, stderr },
    })
}

/// `run_inner` on iOS: the CLI runs inside the app (`embedded`). Dropping it
/// stops the run. What the CLI says on stderr goes to the app's own, and
/// the process `watch` is told of is the app's.
#[cfg(target_os = "ios")]
#[allow(clippy::too_many_arguments)]
async fn run_inner(
    app: &AppHandle,
    _path: &Path,
    args: &[String],
    env: &[(&str, &str)],
    _allow_cli_login_window: bool,
    watched: Option<Arc<Watched>>,
    events: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    mut watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    if QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("La app se está cerrando.".into());
    }
    let limits = *SPEED_LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    let line = with_service(with_speed_limit(args, limits), run_service());
    let (mut run, output) = crate::embedded::start(crate::embedded::with_login(line, env))?;
    let mut service_run = ServiceRun::start(args);
    let out_task = tokio::spawn(collect_stream(
        output,
        app.clone(),
        "stdout",
        None,
        watched,
        events,
        Arc::new(Vec::new()),
    ));
    let mut ticks = tokio::time::interval(WATCH_INTERVAL);
    ticks.tick().await; // the first tick is immediate
    let code = loop {
        tokio::select! {
            code = run.wait() => break code,
            _ = ticks.tick() => {
                if let ControlFlow::Break(reason) = watch(std::process::id()) {
                    // Stalled: dropping the run stops it.
                    return Err(reason);
                }
            }
        }
    };
    if service_answered(code)
        && let Some(run) = service_run.as_mut()
    {
        run.answered = true;
    }
    Ok(CliExit {
        code: code.unwrap_or(-1),
        output: CliOutput {
            stdout: drain_stream(out_task).await?,
            stderr: String::new(),
        },
    })
}

/// The CLI ends a failure with `Error: …`, after progress lines such as
/// `→ Uploading …`. Keep the error, so it is what the app shows first.
pub fn error_detail(output: &str) -> &str {
    let output = output.trim();
    match output.rfind("\nError: ") {
        Some(start) => &output[start + "\nError: ".len()..],
        None => output.strip_prefix("Error: ").unwrap_or(output),
    }
}

/// The envelope a finished `--json` run printed (`cli_schema::Envelope`),
/// with its `error` if the run failed and the items it got through before
/// (exit 6: some files failed). An error here means there is no envelope
/// to read: the CLI's message on stderr if it exited with an error code,
/// else why its stdout isn't one (another schema, or not JSON).
pub fn envelope_of<I, S>(exit: &CliExit) -> Result<Envelope<I, S>, String>
where
    I: serde::de::DeserializeOwned,
    S: serde::de::DeserializeOwned + Default,
{
    let failed = || match error_detail(&exit.output.stderr) {
        "" => format!(
            "El CLI terminó con el código {} sin decir por qué.",
            exit.code
        ),
        detail => detail.to_string(),
    };
    match cli_schema::parse_envelope::<I, S>(&exit.output.stdout) {
        // The CLI always says why a run failed: one that didn't is not to
        // be trusted (cut short, or not the CLI).
        Ok(envelope) if exit.code != 0 && envelope.error.is_none() => Err(failed()),
        Ok(envelope) => Ok(envelope),
        Err(_) if exit.code != 0 && !exit.output.stderr.trim().is_empty() => Err(failed()),
        Err(error) => Err(error),
    }
}

/// Run a `--json` command and read its envelope, whether the run failed or
/// not: its `error` is for the caller to look at, with the items it got
/// through (`Envelope::into_result` turns it into the app's error, and an
/// ended session into `SESSION_EXPIRED`). An error here is a run with no
/// envelope to read (see `envelope_of`), or the CLI's login window.
pub async fn run_envelope<I, S>(
    app: &AppHandle,
    path: &Path,
    args: &[String],
) -> Result<Envelope<I, S>, String>
where
    I: serde::de::DeserializeOwned,
    S: serde::de::DeserializeOwned + Default,
{
    envelope_of(&run_exit(app, path, args).await?)
}

/// `run_envelope`, for commands where a failed run leaves nothing to use:
/// its error is this one's (`SESSION_EXPIRED` for an ended session).
pub async fn run_envelope_ok<I, S>(
    app: &AppHandle,
    path: &Path,
    args: &[String],
) -> Result<Envelope<I, S>, String>
where
    I: serde::de::DeserializeOwned,
    S: serde::de::DeserializeOwned + Default,
{
    run_envelope(app, path, args).await?.into_result()
}

fn asset_name_for_platform() -> Option<&'static str> {
    asset_name(std::env::consts::OS, std::env::consts::ARCH)
}

/// The CLI's download for a system, as its releases name it since 2.8.0
/// (Linux's was `o2cloud-x86_64-unknown-linux-gnu.tar.gz`). The same ones
/// `release.yml` bundles. Not Linux's `-headless`: they have no keychain
/// and no login window.
fn asset_name(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("o2cloud-aarch64-apple-darwin.tar.gz"),
        ("macos", "x86_64") => Some("o2cloud-x86_64-apple-darwin.tar.gz"),
        ("windows", "x86_64") => Some("o2cloud-x86_64-pc-windows-msvc.zip"),
        ("linux", "x86_64") => Some("o2cloud-x86_64-linux-desktop.tar.gz"),
        _ => None,
    }
}

fn clean_version(tag: &str) -> String {
    tag.trim_start_matches('v').to_string()
}

/// Whether Settings offers `latest` over `current`: newer, and of the major
/// version the app supports (or newer at all if `current` isn't parseable).
fn update_offered(current: &str, latest: &str) -> bool {
    match (
        semver::Version::parse(current),
        semver::Version::parse(latest),
    ) {
        (Ok(a), Ok(b)) => b > a && b.major == SUPPORTED_MAJOR,
        (Err(_), Ok(b)) => b.major == SUPPORTED_MAJOR,
        _ => false,
    }
}

/// Of the releases GitHub lists, the one Settings offers: the newest by
/// version that is published (not a draft nor a prerelease, nor a
/// pre-release version) and that the app supports (`version_supported`:
/// its major version, from `MIN_VERSION` on). None if there is none.
fn newest_supported_release(releases: &[serde_json::Value]) -> Option<&serde_json::Value> {
    releases
        .iter()
        .filter(|release| {
            !release["draft"].as_bool().unwrap_or(false)
                && !release["prerelease"].as_bool().unwrap_or(false)
        })
        .filter_map(|release| {
            let tag = clean_version(release["tag_name"].as_str()?);
            let version = semver::Version::parse(&tag).ok()?;
            (version.pre.is_empty() && version_supported(&tag)).then_some((version, release))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, release)| release)
}

/// Where the CLI's releases keep their files. What Settings installs, and
/// then runs, is only ever fetched from under it.
const RELEASE_DOWNLOADS: &str = "https://github.com/danielperez9430/o2cloud-cli/releases/download/";

/// The file of a CLI release with the SHA-256 of each of its archives, a
/// line each as `sha256sum` writes them. The hashes the release workflow
/// pins for the bundled CLI are its too.
const RELEASE_CHECKSUMS: &str = "SHA256SUMS";

/// The version a release's tag names (`v2.6.0`, `2.6.0`), if it is a plain
/// `MAJOR.MINOR.PATCH`: the only tags a CLI is installed from. Digits and
/// dots, it is safe in a URL and as a folder's name (`version_dir`).
fn release_version(tag: &str) -> Option<String> {
    let version = semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then(|| version.to_string())
}

/// Where the file `name` of `release` (one of GitHub's list) is, if the
/// release has it and GitHub gives for it the URL the CLI's own releases
/// have: `RELEASE_DOWNLOADS`, the tag, the name. A release that lists it
/// anywhere else has none: nothing is fetched from another host, another
/// repository or over plain HTTP, whatever the answer says.
fn release_file_url(release: &serde_json::Value, name: &str) -> Option<String> {
    let tag = release["tag_name"].as_str()?;
    release_version(tag)?;
    let url = format!("{RELEASE_DOWNLOADS}{tag}/{name}");
    release["assets"]
        .as_array()?
        .iter()
        .any(|asset| {
            asset["name"].as_str() == Some(name)
                && asset["browser_download_url"].as_str() == Some(url.as_str())
        })
        .then_some(url)
}

/// The SHA-256 that `sums` (a release's `SHA256SUMS`) gives for the file
/// `name`, in lower case.
fn published_sha256(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        // `<hash>  <name>`, or `<hash> *<name>` for one read as binary.
        let (hash, file) = line.split_once([' ', '\t'])?;
        let file = file.trim_start_matches([' ', '\t']);
        let file = file.strip_prefix('*').unwrap_or(file);
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Check `bytes`, the archive `name` of a release as it was downloaded,
/// against the SHA-256 the release publishes for it (`sums`). Before any of
/// it is unpacked, copied or run.
fn check_download(bytes: &[u8], sums: &str, name: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let expected = published_sha256(sums, name).ok_or_else(|| {
        format!(
            "El {RELEASE_CHECKSUMS} de la versión no trae el SHA-256 de {name}; no se ha instalado."
        )
    })?;
    let actual = hex::encode(Sha256::digest(bytes));
    if actual != expected {
        return Err(format!(
            "El SHA-256 de la descarga ({actual}) no es el que publica la versión ({expected}); \
             no se ha instalado."
        ));
    }
    Ok(())
}

/// The folder of the CLI of `version` that Settings installs, under
/// `cli_root` (`<app data>/cli`): `versions/<version>`. Only for a plain
/// version (`release_version`), so what is joined is always one name.
fn version_dir(cli_root: &Path, version: &str) -> Option<PathBuf> {
    (release_version(version).as_deref() == Some(version))
        .then(|| cli_root.join("versions").join(version))
}

/// Of the CLI's releases as GitHub lists them now (`RELEASES_API`), the one
/// Settings offers (`newest_supported_release`); null if there is none.
async fn offered_release(client: &reqwest::Client) -> Result<serde_json::Value, String> {
    let resp = client
        .get(RELEASES_API)
        .send()
        .await
        .map_err(|e| format!("No se pudo consultar GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub respondió HTTP {}", resp.status()));
    }
    let releases: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    Ok(releases
        .as_array()
        .and_then(|releases| newest_supported_release(releases))
        .cloned()
        .unwrap_or_default())
}

pub async fn check_update(current: &str) -> Result<CliRelease, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    let json = offered_release(&client).await?;
    let tag = json["tag_name"].as_str().unwrap_or_default();
    let latest = clean_version(tag);
    let asset_name = asset_name_for_platform();
    // Only where `download_and_install` would fetch it from.
    let asset_url = asset_name.and_then(|name| release_file_url(&json, name));
    let notes = json["body"].as_str().map(|s| s.to_string());

    let update_available = update_offered(current, &latest);

    Ok(CliRelease {
        current: current.to_string(),
        latest: if latest.is_empty() {
            None
        } else {
            Some(latest)
        },
        update_available,
        asset_name: asset_name.map(|s| s.to_string()),
        asset_url,
        notes,
    })
}

/// A file of a CLI release, from `url` (one of `release_file_url`'s).
async fn fetch_release_file(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Descarga fallida: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Descarga fallida: HTTP {}", resp.status()));
    }
    Ok(resp.bytes().await.map_err(|e| e.to_string())?.to_vec())
}

/// Install the CLI release Settings offers over `current`, the version in
/// use. Which one, and from where, is GitHub's answer now, read as
/// `check_update` reads it: the page says neither, so nothing it could be
/// made to ask for is downloaded and run. The archive is this platform's of
/// that release, from the CLI's own releases (`release_file_url`), and is
/// checked against the release's `SHA256SUMS` before it is unpacked. That
/// file comes from the same release: it catches an archive damaged or
/// swapped on the way, not a release whose files were replaced at GitHub.
pub async fn download_and_install(app: &AppHandle, current: &str) -> Result<CliInfo, String> {
    if !MANAGED_UPDATES {
        return Err(
            "En macOS el CLI se actualiza con la app: va firmado con su certificado para \
             que el llavero no pida la contraseña con cada versión."
                .into(),
        );
    }
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .https_only(true)
        .build()
        .map_err(|e| e.to_string())?;
    let release = offered_release(&client).await?;
    let version = release["tag_name"]
        .as_str()
        .and_then(release_version)
        .filter(|version| update_offered(current, version))
        .ok_or("No hay ninguna versión nueva del CLI que instalar.")?;
    let version = version.as_str();
    let archive_name =
        asset_name_for_platform().ok_or("No hay CLI publicado para este sistema.")?;
    let url = release_file_url(&release, archive_name).ok_or_else(|| {
        format!("La versión {version} no trae {archive_name} entre los archivos del CLI.")
    })?;
    let sums_url = release_file_url(&release, RELEASE_CHECKSUMS).ok_or_else(|| {
        format!(
            "La versión {version} no publica {RELEASE_CHECKSUMS}: no se instala sin poder \
             comprobar la descarga."
        )
    })?;
    let sums = fetch_release_file(&client, &sums_url).await?;
    let bytes = fetch_release_file(&client, &url).await?;
    check_download(&bytes, &String::from_utf8_lossy(&sums), archive_name)?;

    let cli_root = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("cli");
    let target_dir = version_dir(&cli_root, version)
        .ok_or_else(|| format!("{version} no es una versión del CLI."))?;
    std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;

    let temp_dir = cli_root.join("tmp");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

    let archive_path = temp_dir.join(archive_name);
    std::fs::write(&archive_path, &bytes).map_err(|e| e.to_string())?;

    let extracted = if archive_name.ends_with(".zip") {
        extract_zip(&archive_path, &temp_dir)?
    } else {
        extract_tar_gz(&archive_path, &temp_dir)?
    };

    let target = target_dir.join(exe_name());
    std::fs::copy(&extracted, &target).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(target_os = "macos")]
    {
        // A binary downloaded by the app normally has no quarantine attribute,
        // but clear it defensively if a previous copy did.
        let _ = std::process::Command::new("xattr")
            .args(["-d", "com.apple.quarantine"])
            .arg(&target)
            .output();
    }

    let installed_version = version_of(&target)
        .ok_or_else(|| "El binario descargado no responde a --version".to_string())?;
    if !version_supported(&installed_version) {
        return Err(unsupported_version(
            "La versión descargada",
            &installed_version,
        ));
    }
    if installed_version != version {
        return Err(format!(
            "La versión instalada ({installed_version}) no coincide con la esperada ({version})"
        ));
    }

    // The caller tests it and only then makes it current (`write_current`).
    let _ = std::fs::remove_dir_all(&temp_dir);
    Ok(CliInfo {
        path: target.to_string_lossy().to_string(),
        version: installed_version,
        source: "managed".into(),
        available: true,
        supported: true,
        minimum_version: MIN_VERSION.into(),
        managed_updates: MANAGED_UPDATES,
    })
}

#[derive(Serialize, Deserialize)]
struct CliCurrent {
    version: String,
    path: String,
}

pub fn write_current(app: &AppHandle, path: &Path, version: &str) -> Result<(), String> {
    let cli_root = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("cli");
    std::fs::create_dir_all(&cli_root).map_err(|e| e.to_string())?;
    let current = CliCurrent {
        version: version.to_string(),
        path: path.to_string_lossy().to_string(),
    };
    std::fs::write(
        cli_root.join("current.json"),
        serde_json::to_vec_pretty(&current).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<PathBuf, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    tar.unpack(dest)
        .map_err(|e| format!("Error al extraer tar.gz: {e}"))?;
    find_binary(dest).ok_or_else(|| "El archivo no contiene el binario o2cloud".into())
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<PathBuf, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("ZIP inválido: {e}"))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out = dest.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
        }
    }
    find_binary(dest).ok_or_else(|| "El archivo no contiene el binario o2cloud".into())
}

fn find_binary(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join(exe_name());
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_binary(&path) {
                return Some(found);
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(exe_name()) {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn runs_for_a_service_say_it_to_the_cli() {
        let movistar = Some(Service::Movistar);
        // A job's commands, and those of a library sync, for its service.
        assert_eq!(
            with_service(strings(&["ls", "--json", "12"]), movistar),
            ["--service", "movistar", "ls", "--json", "12"]
        );
        assert_eq!(
            with_service(
                with_speed_limit(&strings(&["upload", "/a", "--folder", "3"]), (0, 0)),
                Some(Service::O2)
            ),
            [
                "--service",
                "o2",
                "upload",
                "/a",
                "--folder",
                "3",
                "--bwlimit",
                "0"
            ]
        );
        // Not `status` (whose session it is), a login (its own), nor what
        // doesn't read the session; nor twice.
        for args in [
            &["status", "--json"][..],
            &["--service", "o2", "login", "--json"],
            &["logout", "--json"],
            &["capabilities", "--json"],
            &["--version"],
            &["--service", "o2", "ls", "--json"],
        ] {
            assert_eq!(with_service(strings(args), movistar), strings(args));
        }
        // The front's own runs: the session's, with no flag.
        assert_eq!(
            with_service(strings(&["ls", "--json"]), None),
            ["ls", "--json"]
        );
        assert_eq!(subcommand(&Service::O2.login_args()), Some("login"));
        assert_eq!(
            subcommand(&strings(&["--profile=x", "--service", "o2", "rm", "--", "login"])),
            Some("rm")
        );
    }

    #[test]
    fn trusts_a_session_for_its_own_service_and_a_while() {
        assert_eq!(SESSION_TRUSTED_FOR, Duration::from_secs(45));
        let now = std::time::Instant::now();
        let mut trust = SessionTrust::default();
        assert!(!trust.trusts(Service::O2, now));
        trust.trust(Service::O2, now);
        assert!(trust.trusts(Service::O2, now));
        let almost = now + SESSION_TRUSTED_FOR - Duration::from_millis(1);
        assert!(trust.trusts(Service::O2, almost));
        // Then `status` is asked again.
        assert!(!trust.trusts(Service::O2, now + SESSION_TRUSTED_FOR));
        // Never for the other service's work.
        assert!(!trust.trusts(Service::Movistar, now));
        trust.trust(Service::Movistar, now);
        assert!(trust.trusts(Service::Movistar, now) && !trust.trusts(Service::O2, now));
        trust.forget();
        assert!(!trust.trusts(Service::Movistar, now));
    }

    #[test]
    fn only_an_exit_that_shows_the_service_answered_is_a_use() {
        assert!(service_answered(Some(0)));
        // An error the service gave: it answered.
        assert!(service_answered(Some(4)) && service_answered(Some(1)));
        // The network failed, or a signal ended it (a kill, a stall).
        assert!(!service_answered(Some(NETWORK_FAILED)));
        assert!(!service_answered(None));
    }

    #[test]
    fn notes_when_a_run_last_used_the_session() {
        let start = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let later = |secs| start + Duration::from_secs(secs);
        let mut activity = CliActivity::default();
        // None since the app started: as long ago as can be.
        assert_eq!(activity.last_used(start), std::time::UNIX_EPOCH);
        // While a run goes (an upload of hours), the session is in use.
        activity.started();
        assert_eq!(activity.last_used(later(3600)), later(3600));
        activity.ended(later(3600), true);
        assert_eq!(activity.last_used(later(5000)), later(3600));
        // One that failed on the network is no use of it, while another
        // still going is.
        activity.started();
        activity.started();
        activity.ended(later(5000), false);
        assert_eq!(activity.last_used(later(5100)), later(5100));
        activity.ended(later(5200), false);
        assert_eq!(activity.last_used(later(6000)), later(3600));
        // With a run going, read at the instant the caller compares with,
        // it is never after it: no `status` is sent over a run.
        activity.started();
        let known = Some(crate::keep_alive::KnownSession {
            logged_in: true,
            renews_silently: false,
        });
        assert!(!crate::keep_alive::status_due(
            later(9000),
            activity.last_used(later(9000)),
            known,
            false
        ));
        activity.ended(later(9001), true);

        // What talks to the service: every command on the account, `status`
        // and `login` too; not what only looks at the CLI or local files.
        for args in [
            &["status", "--json"][..],
            &["--service", "o2", "login", "--json"],
            &["--service", "movistar", "ls", "--json", "folder:5"],
            &["upload", "/a", "--folder", "folder:3", "--json-lines"],
            &["du", "--json"],
        ] {
            assert!(talks_to_service(&strings(args)), "{args:?}");
        }
        for args in [
            &["capabilities", "--json"][..],
            &["--version"],
            &["fix", "/a", "--json"],
            &["debug-report", "-o", "/tmp/x.zip", "--json"],
            &["logout", "--json"],
            &[],
        ] {
            assert!(!talks_to_service(&strings(args)), "{args:?}");
        }
    }

    #[tokio::test]
    async fn an_ended_session_or_another_services_is_not_trusted() {
        trust_session(Service::O2);
        assert!(session_trusted(Service::O2) && !session_trusted(Service::Movistar));
        // A run said the session ended (exit 4).
        let expired = cli_schema::CliError {
            code: "session_expired".into(),
            message: "Session expired".into(),
            exit_code: Some(4),
            ..Default::default()
        };
        assert!(expired.session_ended());
        assert!(!session_trusted(Service::O2));
        // The CLI went for its login window (`run_inner`).
        trust_session(Service::O2);
        note_session_ended();
        assert!(!session_trusted(Service::O2));
        // A job's run found the session to be another service's.
        trust_session(Service::Movistar);
        let (_, other) = for_service(Service::Movistar, async { note_other_service() }).await;
        assert!(other && !session_trusted(Service::Movistar));
        // A login, a logout, a change of service (`commands`).
        trust_session(Service::O2);
        forget_session_trust();
        assert!(!session_trusted(Service::O2));
    }

    #[tokio::test]
    async fn work_for_a_service_hears_of_another_services_session() {
        assert_eq!(run_service(), None);
        assert!(!note_other_service());
        let (inside, other) = for_service(Service::Movistar, async { run_service() }).await;
        assert_eq!((inside, other), (Some(Service::Movistar), false));
        // A refusal inside is said, and reaches the work it is in (a library
        // sync inside a job).
        let ((inner, noted), outer) = for_service(Service::O2, async {
            for_service(Service::O2, async { note_other_service() }).await
        })
        .await;
        assert!(inner && noted && outer);
        // What a run refused for the service says: not an ended session.
        let notes = ENDED_NOTES.with(std::cell::Cell::get);
        let refused = cli_schema::CliError {
            code: "auth_failed".into(),
            message: "Authentication failed: the session is for O2 Cloud, and this run is for \
                      Movistar Cloud: log in to Movistar Cloud with `o2cloud --service movistar \
                      login` (with --profile, each account keeps its own session)"
                .into(),
            exit_code: Some(4),
            ..Default::default()
        };
        let (said, other) =
            for_service(Service::Movistar, async { refused.message_for_app() }).await;
        assert_eq!(said, SESSION_EXPIRED);
        assert!(other);
        assert_eq!(ENDED_NOTES.with(std::cell::Cell::get), notes);
    }

    #[tokio::test]
    async fn only_a_task_spawned_for_the_works_service_is_for_it() {
        let ((seen, other), outer) = for_service(Service::Movistar, async {
            let service = run_service();
            // Spawned as it is, a task is for no service: `spawned_for` is
            // what makes it the work's.
            let bare = tokio::spawn(async { run_service() });
            assert_eq!(bare.await.unwrap(), None);
            let task = tokio::spawn(async move {
                spawned_for(service, async {
                    // What its CLI runs say, and a refusal of the session.
                    let args = with_service(vec!["rm".into(), "5".into()], run_service());
                    (args, note_other_service())
                })
                .await
            });
            let ((args, noted), other) = task.await.unwrap();
            // Told to the work that spawned it.
            if other {
                note_other_service();
            }
            ((args, noted), other)
        })
        .await;
        assert_eq!(seen.0, strings(&["--service", "movistar", "rm", "5"]));
        assert!(seen.1 && other && outer);
        // Spawned without one, as it is.
        let task = tokio::spawn(spawned_for(None, async { run_service() }));
        assert_eq!(task.await.unwrap(), (None, false));
    }

    #[test]
    fn uses_the_newest_of_the_apps_own_clis() {
        let cli = |source: &str, version: &str| {
            (
                PathBuf::from(format!("/{source}/{version}/o2cloud")),
                version.to_string(),
                source.to_string(),
            )
        };
        let chosen = |found: &[FoundCli]| {
            choose_cli(found).map(|(_, version, source)| format!("{source} {version}"))
        };
        let some = |s: &str| Some(s.to_string());

        // A CLI updated from Settings once doesn't hide a newer bundled one.
        let found = [cli("managed", "2.9.1"), cli("bundled", "2.9.2")];
        assert_eq!(chosen(&found), some("bundled 2.9.2"));
        // Nor the other way round; a tie keeps the managed one.
        let found = [cli("managed", "2.9.2"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("managed 2.9.2"));
        let found = [cli("managed", "2.9.1"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("managed 2.9.1"));
        // O2CLOUD_CLI is an explicit choice, if supported.
        let found = [cli("env", "2.9.1"), cli("bundled", "2.9.2")];
        assert_eq!(chosen(&found), some("env 2.9.1"));
        let found = [cli("env", "2.9.0"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("bundled 2.9.1"));
        let found = [cli("env", "1.9.1"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("bundled 2.9.1"));
        // Unsupported ones (too old, another major) are skipped: a 1.x
        // left managed from an older app, a 2.9.0 (older than the bundled
        // one), or a 3.x.
        let found = [cli("managed", "1.9.1"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("bundled 2.9.1"));
        let found = [cli("managed", "2.9.0"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("bundled 2.9.1"));
        let found = [cli("managed", "3.0.0"), cli("bundled", "2.9.1")];
        assert_eq!(chosen(&found), some("bundled 2.9.1"));
        // The system's only when the app has none.
        let found = [cli("bundled", "2.9.1"), cli("system", "2.10.0")];
        assert_eq!(chosen(&found), some("bundled 2.9.1"));
        let found = [cli("system", "2.9.1")];
        assert_eq!(chosen(&found), some("system 2.9.1"));
        // An old one only if nothing is supported, to say what to update.
        let found = [cli("managed", "1.9.1"), cli("system", "0.12.0")];
        assert_eq!(chosen(&found), some("managed 1.9.1"));
        assert_eq!(chosen(&[]), None);
    }

    #[test]
    fn keeps_the_cli_error_without_its_progress_lines() {
        let output =
            "→ Uploading /a/b.jpg (2.1 MB)...\nError: HTTP request failed: error sending request\n";
        assert_eq!(
            error_detail(output),
            "HTTP request failed: error sending request"
        );
        assert_eq!(
            error_detail("Error: Not found: media 7"),
            "Not found: media 7"
        );
        assert_eq!(error_detail("✗ Not logged in.\n"), "✗ Not logged in.");
    }

    #[tokio::test]
    async fn reads_past_a_line_that_is_not_utf8() {
        // A file name in Latin-1 among the CLI's messages: read, and the
        // lines after it too (`\r\n` or `\n`, and a last one with no end).
        let output: &[u8] = b"\xe2\x86\x92 Uploading a.bin\r\nError: cannot read 'a\xf1o.txt'\n\n{\"schema\":2}";
        let mut reader = BufReader::new(output);
        let mut raw = Vec::new();
        let mut lines = Vec::new();
        while let Some(line) = next_line(&mut reader, &mut raw).await {
            lines.push(line);
        }
        assert_eq!(
            lines,
            [
                "→ Uploading a.bin",
                "Error: cannot read 'a\u{fffd}o.txt'",
                "",
                "{\"schema\":2}"
            ]
        );
    }

    /// Only the candidates given are run: a missing file isn't, and one that
    /// answers `--version` is found with the source it came with.
    #[cfg(unix)]
    #[test]
    fn probes_only_the_candidates_it_is_given() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake-cli");
        std::fs::write(&fake, "#!/bin/sh\necho 'o2cloud 9.9.9'\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let found = probe(vec![
            (dir.join("missing"), "bundled".into()),
            (fake.clone(), "managed".into()),
        ]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, vec![(fake, "9.9.9".to_string(), "managed".to_string())]);
    }

    #[test]
    fn spots_the_cli_login_window_announcement() {
        assert!(opens_login_window(
            "→ Opening login window... (without one, run `o2cloud login --jsessionid ...` instead)"
        ));
        assert!(opens_login_window(
            "→ Opening login window (enter your phone number there)..."
        ));
        // The app login's window: `run_login_app` lets it open, other runs
        // never see it (they clear `O2CLOUD_LOGIN_WINDOW`, and no terminal).
        assert!(opens_login_window(
            "→ Opening login window (app login: the session renews itself without SMS; \
             enter your phone number there)..."
        ));
        assert!(!opens_login_window("→ Uploading /a/b.jpg (2.1 MB)..."));
        assert!(!opens_login_window(
            "→ Uploading /tmp/Opening login window.txt (2.1 MB)..."
        ));
    }

    #[test]
    fn limits_the_speed_of_transfers_only() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let limits = (2_000_000, 500_000);
        assert_eq!(
            with_speed_limit(&args(&["upload", "/a", "--json-lines"]), limits),
            args(&["upload", "/a", "--json-lines", "--bwlimit", "2000000B"])
        );
        // A folder sent as a .zip is an upload too, and so is a sync.
        assert_eq!(
            with_speed_limit(&args(&["upload-zip", "/d", "--json-lines"]), limits),
            args(&["upload-zip", "/d", "--json-lines", "--bwlimit", "2000000B"])
        );
        assert_eq!(
            with_speed_limit(&args(&["upload-dir", "/d", "--update"]), limits),
            args(&["upload-dir", "/d", "--update", "--bwlimit", "2000000B"])
        );
        assert_eq!(
            with_speed_limit(&args(&["download", "7", "-o", "/b"]), limits),
            args(&["download", "7", "-o", "/b", "--bwlimit", "500000B"])
        );
        assert_eq!(
            with_speed_limit(&args(&["download-dir", "7", "-o", "/b"]), limits)
                .last()
                .unwrap(),
            "500000B"
        );
        // Listings and the rest go as they are.
        assert_eq!(
            with_speed_limit(&args(&["ls", "--json"]), limits),
            args(&["ls", "--json"])
        );
        // No limit is said too (`0`), so a `bwlimit` in the CLI's own
        // config.toml doesn't slow the app's transfers.
        assert_eq!(
            with_speed_limit(&args(&["upload", "/a"]), (0, 0)),
            args(&["upload", "/a", "--bwlimit", "0"])
        );
        assert_eq!(
            with_speed_limit(&args(&["download-dir", "7"]), (5_000_000, 0)),
            args(&["download-dir", "7", "--bwlimit", "0"])
        );
    }

    /// The tests that start a shell in the CLI's place, one at a time: they
    /// share `CHILDREN` and `STOPPING`, and time how long stopping takes.
    #[cfg(any(unix, windows))]
    static SHELLS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// As the CLI does: SIGTERM ends it (exit 130).
    #[cfg(unix)]
    const ENDS: &str = "trap 'exit 130' TERM; while :; do sleep 0.1; done";

    /// Deaf to SIGTERM: only a kill ends it.
    #[cfg(unix)]
    const DEAF: &str = "trap '' TERM; while :; do sleep 0.1; done";

    /// A shell running `script` in the CLI's place, started as a run's CLI
    /// is.
    #[cfg(unix)]
    async fn shell(script: &str) -> Running {
        let running = Running::spawn(
            tokio::process::Command::new("/bin/sh")
                .args(["-c", script])
                .kill_on_drop(true),
            Path::new("/bin/sh"),
        )
        .unwrap();
        // Time for the shell to set its trap.
        tokio::time::sleep(Duration::from_millis(300)).await;
        running
    }

    #[cfg(any(unix, windows))]
    fn noted(pid: u32) -> bool {
        CHILDREN.lock().unwrap().contains(&pid)
    }

    /// A run dropped before its process ended (a queue job paused or
    /// removed) asks it to stop with SIGTERM, and kills it if it doesn't
    /// end within `STOP_GRACE`; its PID is forgotten once it's reaped. A
    /// shell stands in for the CLI.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_run_ends_its_process() {
        let _one_at_a_time = SHELLS.lock().await;
        let running = shell(ENDS).await;
        let pid = running.pid.unwrap();
        assert!(noted(pid));
        let started = std::time::Instant::now();
        drop(running);
        stopped_runs_ended().await;
        assert!(!noted(pid));
        assert!(started.elapsed() < STOP_GRACE, "{:?}", started.elapsed());
        // The watchdog's stop, the same way.
        let mut running = shell(ENDS).await;
        let pid = running.pid.unwrap();
        running.stop().await;
        assert!(running.child.is_none() && !noted(pid));
        // Deaf to SIGTERM: killed once the grace is over.
        let running = shell(DEAF).await;
        let pid = running.pid.unwrap();
        let started = std::time::Instant::now();
        drop(running);
        stopped_runs_ended().await;
        assert!(!noted(pid));
        assert!(started.elapsed() >= STOP_GRACE, "{:?}", started.elapsed());
    }

    /// Windows: `ping` in the CLI's place, started as a run's CLI is
    /// (CREATE_NO_WINDOW): Ctrl+C ends it, as it ends the CLI. `deaf`, in a
    /// process group of its own, which has Ctrl+C off: only a kill ends it.
    #[cfg(windows)]
    async fn console(deaf: bool) -> Running {
        // As the app does as it starts (`run`): the test may have been
        // started ignoring Ctrl+C, and `ping` would inherit that.
        signaler::heed_ctrl_c();
        let mut flags = 0x0800_0000; // CREATE_NO_WINDOW
        if deaf {
            flags |= 0x0000_0200; // CREATE_NEW_PROCESS_GROUP
        }
        let running = Running::spawn(
            tokio::process::Command::new("ping")
                .args(["-n", "60", "127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .creation_flags(flags)
                .kill_on_drop(true),
            Path::new("ping"),
        )
        .unwrap();
        // Time for it to start.
        tokio::time::sleep(Duration::from_millis(300)).await;
        running
    }

    /// Windows: a stopped run's CLI is asked to stop with Ctrl+C, which the
    /// app's binary sends as the signaler, and killed if it doesn't end
    /// within `STOP_GRACE`; its PID is forgotten once it's reaped.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_stopped_run_ends_its_process_with_ctrl_c() {
        let _one_at_a_time = SHELLS.lock().await;
        // Ctrl+C ends it by itself.
        let mut running = console(false).await;
        let pid = running.pid.unwrap();
        assert!(ask_to_stop(pid).await, "the signaler didn't send Ctrl+C");
        let ended = tokio::time::timeout(STOP_GRACE, running.child().wait()).await;
        assert!(ended.is_ok(), "Ctrl+C didn't end it");
        running.ended();
        assert!(!noted(pid));
        // A run dropped (a queue job paused or removed).
        let running = console(false).await;
        let pid = running.pid.unwrap();
        assert!(noted(pid));
        let started = std::time::Instant::now();
        drop(running);
        stopped_runs_ended().await;
        assert!(!noted(pid));
        assert!(started.elapsed() < STOP_GRACE, "{:?}", started.elapsed());
        // The watchdog's stop, the same way.
        let mut running = console(false).await;
        let pid = running.pid.unwrap();
        let started = std::time::Instant::now();
        running.stop().await;
        assert!(running.child.is_none() && !noted(pid));
        assert!(started.elapsed() < STOP_GRACE, "{:?}", started.elapsed());
        // Deaf to Ctrl+C: killed once the grace is over (so the Ctrl+C was
        // sent: had it not been, the kill would have come at once).
        let running = console(true).await;
        let pid = running.pid.unwrap();
        let started = std::time::Instant::now();
        drop(running);
        stopped_runs_ended().await;
        assert!(!noted(pid));
        assert!(started.elapsed() >= STOP_GRACE, "{:?}", started.elapsed());
    }

    #[cfg(windows)]
    fn signaler_pid(args: &[&str]) -> Option<u32> {
        signaler::pid(args.iter().map(std::ffi::OsString::from))
    }

    /// Only `<exe> --cumulo-ctrl-c <pid>` makes the app's exe the signaler.
    #[cfg(windows)]
    #[test]
    fn the_signaler_takes_only_its_own_arguments() {
        let exe = r"C:\Program Files\Cúmulo\o2cloud-app.exe";
        assert_eq!(signaler_pid(&[exe, "--cumulo-ctrl-c", "1234"]), Some(1234));
        assert_eq!(
            signaler_pid(&[exe, "--cumulo-ctrl-c", "4294967295"]),
            Some(u32::MAX)
        );
    }

    /// Anything else is the app's: more arguments, no PID, one that isn't
    /// digits or doesn't fit, PID 0, another flag, or not Unicode.
    #[cfg(windows)]
    #[test]
    fn the_app_starts_for_any_other_arguments() {
        let exe = "o2cloud-app.exe";
        for args in [
            &[][..],
            &[exe],
            &[exe, "--cumulo-ctrl-c"],
            &[exe, "--cumulo-ctrl-c", "1234", "5678"],
            &[exe, "--cumulo-ctrl-c", "1234", ""],
            &[exe, "--cumulo-ctrl-c", "0"],
            &[exe, "--cumulo-ctrl-c", "12a"],
            &[exe, "--cumulo-ctrl-c", "-5"],
            &[exe, "--cumulo-ctrl-c", "+5"],
            &[exe, "--cumulo-ctrl-c", " 5"],
            &[exe, "--cumulo-ctrl-c", ""],
            &[exe, "--cumulo-ctrl-c", "4294967296"],
            &[exe, "--ctrl-c", "1234"],
            &[exe, "--CUMULO-CTRL-C", "1234"],
            &[exe, "1234", "--cumulo-ctrl-c"],
        ] {
            assert_eq!(signaler_pid(args), None, "{args:?}");
        }
        use std::os::windows::ffi::OsStringExt;
        let odd = std::ffi::OsString::from_wide(&[0xD800]);
        let flag = std::ffi::OsString::from("--cumulo-ctrl-c");
        assert_eq!(signaler::pid([exe.into(), flag, odd.clone()]), None);
        assert_eq!(signaler::pid([exe.into(), odd, "1234".into()]), None);
    }

    /// A real upload asked to stop as the app asks on Windows (`ctrl_c`, the
    /// app's binary as the signaler): the CLI ends its output with
    /// `cancelled` and exits 130. It starts uploading the file, so give it a
    /// folder for tests, and remove that after. Run with
    /// `O2CLOUD_LIVE_CLI=<o2cloud.exe> O2CLOUD_LIVE_UPLOAD=<a file of 1 GB or
    /// so> O2CLOUD_LIVE_FOLDER=<folder ID> cargo test live_ctrl_c -- --ignored
    /// --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_ctrl_c_cancels_an_upload() {
        use std::io::BufRead;
        use std::os::windows::process::CommandExt;
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let file = std::env::var("O2CLOUD_LIVE_UPLOAD").expect("O2CLOUD_LIVE_UPLOAD");
        let folder = std::env::var("O2CLOUD_LIVE_FOLDER").expect("O2CLOUD_LIVE_FOLDER");
        let folder = crate::target::folder(folder.parse().expect("a folder ID"));
        // As the app does as it starts (`run`).
        signaler::heed_ctrl_c();
        // As `run_inner` runs an upload (`transfer::upload_args`).
        let args = strings(&[
            "upload",
            &file,
            "--json-lines",
            "--on-conflict",
            "fail",
            "--folder",
            &folder,
        ]);
        let mut child = command(&cli)
            .args(with_service(
                with_speed_limit(&args, (0, 0)),
                Some(Service::O2),
            ))
            .env_remove("O2CLOUD_LOGIN_WINDOW")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
            {
                let _ = sender.send(line);
            }
        });
        // Well under way.
        let mut progress = 0;
        while progress < 20 {
            match lines.recv_timeout(Duration::from_secs(60)) {
                Ok(line) if line.contains(r#""event":"progress""#) => progress += 1,
                Ok(_) => {}
                Err(_) => {
                    let _ = child.kill();
                    panic!("the upload didn't get under way");
                }
            }
        }
        let asked = std::time::Instant::now();
        let sent = ctrl_c(child.id());
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if asked.elapsed() >= STOP_GRACE {
                let _ = child.kill();
                panic!("still running {STOP_GRACE:?} after Ctrl+C (sent: {sent})");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let took = asked.elapsed();
        let end = lines
            .iter()
            .filter(|line| line.contains(r#""event":"end""#))
            .last();
        println!(
            "sent: {sent}; ended {took:?} after; exit {:?}; {end:?}",
            status.code()
        );
        assert!(sent, "the signaler didn't send Ctrl+C");
        assert_eq!(status.code(), Some(130));
        let end = end.expect("no end event");
        assert!(end.contains(r#""code":"cancelled""#), "{end}");
    }

    /// Waiting for the stopped runs doesn't end before a CLI deaf to
    /// SIGTERM is killed (`STOP_GRACE` after it was asked to stop) and
    /// reaped: not even one asked to stop while the wait was on, whose
    /// kill comes after the grace of the wait's start.
    #[cfg(unix)]
    #[tokio::test]
    async fn waiting_for_stopped_runs_outlasts_their_kill() {
        let _one_at_a_time = SHELLS.lock().await;
        let first = shell(DEAF).await;
        let second = shell(DEAF).await;
        let pids = [first.pid.unwrap(), second.pid.unwrap()];
        let started = std::time::Instant::now();
        drop(first);
        let later = Duration::from_millis(500);
        tokio::join!(stopped_runs_ended(), async move {
            tokio::time::sleep(later).await;
            drop(second);
        });
        assert!(
            !noted(pids[0]) && !noted(pids[1]),
            "a stopped CLI still runs"
        );
        assert!(
            started.elapsed() >= STOP_GRACE + later,
            "{:?}",
            started.elapsed()
        );
    }

    /// Quitting sets `QUITTING`, then takes `CHILDREN` to see what to stop
    /// (`stop_children`): no CLI starts while the list is held, or it would
    /// be on neither side and outlive the app. A run waits, starts once the
    /// list is free and is on it from the start.
    #[cfg(unix)]
    #[tokio::test]
    async fn no_cli_starts_while_the_running_ones_are_looked_at() {
        let _one_at_a_time = SHELLS.lock().await;
        let marker = std::env::temp_dir().join(format!("o2-cli-started-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let mut cmd = tokio::process::Command::new("/bin/sh");
        cmd.args(["-c", &format!(r#"touch "$0"; {ENDS}"#)])
            .arg(&marker)
            .kill_on_drop(true);
        // As `stop_children` holds it.
        let looking = CHILDREN.lock().unwrap();
        let starting =
            tokio::task::spawn_blocking(move || Running::spawn(&mut cmd, Path::new("/bin/sh")));
        std::thread::sleep(Duration::from_millis(500));
        let started_meanwhile = marker.exists();
        drop(looking);
        let mut running = starting.await.unwrap().unwrap();
        let pid = running.pid.unwrap();
        let on_the_list = noted(pid);
        running.stop().await;
        let _ = std::fs::remove_file(&marker);
        assert!(!started_meanwhile, "a CLI started while the list was held");
        assert!(on_the_list);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn uses_one_universal_cli_on_macos() {
        assert_eq!(bundled_dir(), "macos");
    }

    #[test]
    fn requires_cli_2_6_0() {
        assert!(!version_supported("0.12.0"));
        assert!(!version_supported("not-a-version"));
        // 1.x writes schema 1, and can't read a session a 2.x moved.
        assert!(!version_supported("1.9.0"));
        assert!(!version_supported("1.9.1"));
        // Always the latest CLI, the one bundled: 2.0 brought schema 2,
        // 2.1 label editing, 2.2 links to files, 2.2.1 the serde_json fix,
        // 2.3 Movistar Cloud (`--service`, `service` in `status`) and `faces`,
        // 2.4 the `Referer` fix and `rm -r`'s `trashed`, 2.5 typed IDs (a
        // 2.4 would take `file:12` for a name).
        assert!(!version_supported("2.0.0"));
        assert!(!version_supported("2.0.1"));
        assert!(!version_supported("2.1.0"));
        assert!(!version_supported("2.2.0"));
        assert!(!version_supported("2.2.1"));
        assert!(!version_supported("2.3.0"));
        assert!(!version_supported("2.3.2"));
        assert!(!version_supported("2.4.0"));
        assert!(!version_supported("2.4.2"));
        assert!(!version_supported("2.5.0"));
        assert!(!version_supported("2.6.0"));
        assert!(!version_supported("2.7.0"));
        assert!(!version_supported("2.7.1"));
        assert!(!version_supported("2.8.0"));
        assert!(!version_supported("2.9.0"));
        assert!(!version_supported("2.9.1-rc.1"));
        assert!(version_supported("2.9.1"));
        assert!(version_supported("2.9.2"));
        assert!(version_supported("2.10.0"));
        // A new major version may change what the app relies on.
        assert!(!version_supported("3.0.0"));
    }

    #[test]
    fn says_why_a_cli_is_not_used() {
        let old = unsupported_version("El CLI", "2.8.0");
        assert_eq!(old, "El CLI (2.8.0) es anterior a la versión mínima 2.9.1.");
        assert!(unsupported_version("El CLI", "1.9.1").contains("anterior"));
        let newer = unsupported_version("El CLI", "3.0.0");
        assert!(newer.contains("todavía no admite"), "{newer}");
        assert!(newer.contains("2.x"), "{newer}");
    }

    #[test]
    fn offers_updates_within_the_major_version() {
        assert!(update_offered("2.8.0", "2.9.1"));
        // From a 1.x left over, to the 2.x the app reads.
        assert!(update_offered("1.9.1", "2.9.1"));
        assert!(!update_offered("2.9.1", "2.9.1"));
        assert!(!update_offered("2.9.1", "3.0.0"));
        assert!(!update_offered("1.9.1", "1.9.2"));
        assert!(update_offered("unknown", "2.9.1"));
    }

    #[test]
    fn offers_the_newest_2_x_whatever_github_calls_latest() {
        // As `/releases` lists them, newest first: a 1.x fix published after
        // the 2.x (GitHub's «latest» then), a beta, a 3.0, a draft.
        let release = |tag: &str, draft: bool, prerelease: bool| {
            serde_json::json!({
                "tag_name": tag,
                "draft": draft,
                "prerelease": prerelease,
                "assets": [{"name": "o2cloud-universal-apple-darwin.tar.gz",
                            "browser_download_url": format!("https://example.invalid/{tag}")}],
                "body": format!("notes {tag}"),
            })
        };
        let releases = [
            release("v1.9.2", false, false),
            release("v2.11.0", true, false),
            release("v3.0.0", false, false),
            release("v2.10.0-beta.1", false, true),
            release("v2.10.0-rc.1", false, false),
            release("v2.9.2", false, false),
            release("v2.9.1", false, false),
            release("v2.8.0", false, false),
            release("v1.9.1", false, false),
        ];
        let chosen = newest_supported_release(&releases).expect("a 2.x");
        assert_eq!(chosen["tag_name"], "v2.9.2");
        assert_eq!(chosen["body"], "notes v2.9.2");
        // Listed in another order, the same one.
        let mut shuffled = releases.clone();
        shuffled.reverse();
        assert_eq!(
            newest_supported_release(&shuffled).unwrap()["tag_name"],
            "v2.9.2"
        );
        // None of the supported major version (or none at all): none.
        assert!(newest_supported_release(&releases[..5]).is_none());
        assert!(newest_supported_release(&[]).is_none());
    }

    #[test]
    fn installs_only_from_the_clis_own_releases() {
        // A release as GitHub lists it, with what it says of each file.
        let release = |tag: &str, url_of: &dyn Fn(&str) -> String| {
            let asset = |name: &str| {
                serde_json::json!({"name": name, "browser_download_url": url_of(name)})
            };
            serde_json::json!({
                "tag_name": tag,
                "assets": [
                    asset("o2cloud-x86_64-pc-windows-msvc.zip"),
                    asset("o2cloud-x86_64-linux-desktop.tar.gz"),
                    asset("SHA256SUMS"),
                ],
            })
        };
        let base = "https://github.com/danielperez9430/o2cloud-cli/releases/download";
        let linux = "o2cloud-x86_64-linux-desktop.tar.gz";
        let own = release("v2.6.0", &|name| format!("{base}/v2.6.0/{name}"));
        assert_eq!(
            release_file_url(&own, linux),
            Some(format!("{base}/v2.6.0/{linux}"))
        );
        assert_eq!(
            release_file_url(&own, RELEASE_CHECKSUMS),
            Some(format!("{base}/v2.6.0/SHA256SUMS"))
        );
        // Not a file of the release.
        assert_eq!(release_file_url(&own, "o2cloud.tar.gz"), None);
        assert_eq!(release_file_url(&serde_json::Value::Null, linux), None);
        // Listed somewhere else: another host, another repository, plain
        // HTTP, another release's file, a path that climbs out.
        for url in [
            "https://example.invalid/v2.6.0/{name}",
            "https://github.com.example.invalid/danielperez9430/o2cloud-cli/releases/download/v2.6.0/{name}",
            "https://github.com/otro/o2cloud-cli/releases/download/v2.6.0/{name}",
            "http://github.com/danielperez9430/o2cloud-cli/releases/download/v2.6.0/{name}",
            "https://github.com/danielperez9430/o2cloud-cli/releases/download/v2.5.0/{name}",
            "https://github.com/danielperez9430/o2cloud-cli/releases/download/v2.6.0/../../../../otro/{name}",
            "https://github.com/danielperez9430/o2cloud-cli/releases/download/v2.6.0/{name}?x=1",
        ] {
            let elsewhere = release("v2.6.0", &|name| url.replace("{name}", name));
            assert_eq!(release_file_url(&elsewhere, linux), None, "{url}");
        }
        // A tag that isn't a plain version gives no URL, and no folder.
        for tag in [
            "../../../x",
            "v2.6.0/../..",
            "/tmp/x",
            "C:\\x",
            "2.6",
            "v2.6.0-rc.1",
            "2.6.0+build",
            "vv2.6.0",
            " 2.6.0",
            "2.6.0\n",
            "latest",
            "",
        ] {
            assert_eq!(release_version(tag), None, "{tag:?}");
            let odd = release(tag, &|name| format!("{base}/{tag}/{name}"));
            assert_eq!(release_file_url(&odd, linux), None, "{tag:?}");
            assert_eq!(version_dir(Path::new("/data/cli"), tag), None, "{tag:?}");
        }
        // The version is its folder's whole name, under `versions`.
        assert_eq!(release_version("v2.6.0").as_deref(), Some("2.6.0"));
        assert_eq!(release_version("2.10.3").as_deref(), Some("2.10.3"));
        assert_eq!(
            version_dir(Path::new("/data/cli"), "2.6.0"),
            Some(PathBuf::from("/data/cli/versions/2.6.0"))
        );
        // The tag is not the folder's name: only the version it names.
        assert_eq!(version_dir(Path::new("/data/cli"), "v2.6.0"), None);
    }

    #[test]
    fn settings_installs_the_same_files_the_releases_bundle() {
        // A CLI release may name its files another way (2.8.0 did for
        // Linux): Settings and the workflow have to follow it together.
        let workflow = include_str!("../../.github/workflows/release.yml");
        for (os, arch) in [
            ("macos", "aarch64"),
            ("macos", "x86_64"),
            ("windows", "x86_64"),
            ("linux", "x86_64"),
        ] {
            let name = asset_name(os, arch).unwrap();
            assert!(workflow.contains(&format!("/{name}\"")), "{name}");
        }
        assert_eq!(asset_name("linux", "aarch64"), None);
        // And the version bundled is the one required.
        let pins: Vec<&str> = workflow
            .lines()
            .filter_map(|line| line.trim().strip_prefix("CLI_VERSION: "))
            .collect();
        assert_eq!(pins, [MIN_VERSION; 3]);
    }

    #[test]
    fn checks_a_cli_download_against_the_releases_checksums() {
        use sha2::{Digest, Sha256};
        let archive = b"the archive, as the release has it";
        let hash = hex::encode(Sha256::digest(archive));
        let name = "o2cloud-x86_64-linux-desktop.tar.gz";
        // As `sha256sum` writes SHA256SUMS: a line for each archive.
        let sums = format!(
            "{}  o2cloud-x86_64-pc-windows-msvc.zip\n{hash}  {name}\n",
            "0".repeat(64)
        );
        assert_eq!(published_sha256(&sums, name), Some(hash.clone()));
        assert_eq!(check_download(archive, &sums, name), Ok(()));
        // Read as binary, in capitals, with Windows line ends: the same.
        let binary = format!("{} *{name}\r\n", hash.to_uppercase());
        assert_eq!(check_download(archive, &binary, name), Ok(()));
        // Other bytes under that name: refused, with both hashes said.
        let err = check_download(b"another archive", &sums, name).unwrap_err();
        assert!(err.contains(&hash) && err.contains("no se ha instalado"), "{err}");
        // Nothing to check it against: refused too.
        for sums in [
            String::new(),
            format!("{hash}  otro.tar.gz\n"),
            format!("{hash}  {name}.sig\n"),
            format!("{}  {name}\n", &hash[..63]),
            format!("{}  {name}\n", "z".repeat(64)),
            format!("{hash}{name}\n"),
        ] {
            let err = check_download(archive, &sums, name).unwrap_err();
            assert!(err.contains("SHA256SUMS"), "{sums:?}: {err}");
        }
    }

    #[test]
    fn no_cli_run_decides_where_the_session_is_kept() {
        // The CLI's own choice (the keychain) or the user's
        // `O2CLOUD_KEYCHAIN`, never one the app imposes.
        let sets_keychain = |command: &std::process::Command| {
            command.get_envs().any(|(k, _)| k == "O2CLOUD_KEYCHAIN")
        };
        assert!(!sets_keychain(&command("/usr/local/bin/o2cloud")));
        // The quick ones without a console, and `run_inner`'s (tokio's).
        assert!(!sets_keychain(&hidden_command(Path::new("o2cloud"))));
        let tokio = tokio::process::Command::from(command("o2cloud"));
        assert!(!sets_keychain(tokio.as_std()));
    }

    #[test]
    fn every_run_takes_the_service_from_the_session() {
        // No `O2CLOUD_SERVICE` of the environment reaches the CLI: the
        // service is said at the login (`--service`) and kept by the session.
        let unsets_service = |command: &std::process::Command| {
            command
                .get_envs()
                .any(|(k, v)| k == "O2CLOUD_SERVICE" && v.is_none())
        };
        assert!(unsets_service(&command("o2cloud")));
        assert!(unsets_service(&hidden_command(Path::new("o2cloud"))));
        let tokio = tokio::process::Command::from(command("o2cloud"));
        assert!(unsets_service(tokio.as_std()));
    }

    #[test]
    fn no_cli_run_inherits_the_app_login_client() {
        // The OAuth client of the app login is passed only by
        // `run_login_app` (in its env), never inherited by any other run:
        // web login passes its cookies and an inherited client would make
        // the CLI choose the app login instead.
        let unsets_oauth = |command: &std::process::Command| {
            [OAUTH_CLIENT_ID_ENV, OAUTH_CLIENT_SECRET_ENV]
                .iter()
                .all(|key| {
                    command
                        .get_envs()
                        .any(|(k, v)| k == *key && v.is_none())
                })
        };
        assert!(unsets_oauth(&command("o2cloud")));
        assert!(unsets_oauth(&hidden_command(Path::new("o2cloud"))));
        let tokio = tokio::process::Command::from(command("o2cloud"));
        assert!(unsets_oauth(tokio.as_std()));
    }

    #[test]
    fn redacts_secrets_from_the_environment_and_output() {
        let env = [
            (OAUTH_CLIENT_ID_ENV, "client-id-123"),
            (OAUTH_CLIENT_SECRET_ENV, "valor-de-prueba"),
            ("O2CLOUD_VALIDATIONKEY", "otro-valor"),
            ("O2CLOUD_JSESSIONID", ""),
            ("O2CLOUD_SERVICE", "o2"),
        ];
        assert_eq!(
            env_secret_values(&env),
            ["valor-de-prueba", "otro-valor"]
        );
        assert!(env_secret_values(&[]).is_empty());
        assert_eq!(
            redact_secret("failed with valor-de-prueba", "valor-de-prueba"),
            "failed with <redacted>"
        );
        assert_eq!(
            redact_secret("valor-de-prueba and valor-de-prueba", "valor-de-prueba"),
            "<redacted> and <redacted>"
        );
        // Nothing to redact, or no secret: the text is untouched.
        assert_eq!(redact_secret("plain", ""), "plain");
        assert_eq!(redact_secret("", "valor-de-prueba"), "");
    }

    fn exit(code: i32, stdout: &str, stderr: &str) -> CliExit {
        CliExit {
            code,
            output: CliOutput {
                stdout: stdout.into(),
                stderr: stderr.into(),
            },
        }
    }

    #[test]
    fn reads_the_envelope_of_a_run_that_failed() {
        // Exit 6: the items, then the error; both for the caller.
        let stdout = r#"{"schema":2,"command":"trash rm","run":"r","items":[{"kind":"file","action":"purged","ids":[1]},{"kind":"file","action":"failed","ids":[2],"error":{"code":"api_error","message":"no","retryable":false,"status":400,"sapi_code":"MED-1000"}}],"summary":{"purged":1,"failed":1,"verified":true},"error":{"code":"partial_failure","message":"1 of 2 failed","retryable":true,"exit_code":6,"run":"r","status":null,"sapi_code":null}}"#;
        let envelope: Envelope<cli_schema::Item> =
            envelope_of(&exit(6, stdout, "Error: 1 of 2 failed [run r]\n")).unwrap();
        assert_eq!(envelope.items.len(), 2);
        assert_eq!(envelope.error.as_ref().unwrap().exit_code, Some(6));
        let item_error = envelope.items[1].error.as_ref().unwrap();
        assert_eq!(item_error.sapi_code.as_deref(), Some("MED-1000"));
        assert_eq!(envelope.into_result().unwrap_err(), "1 of 2 failed");

        // No envelope (it couldn't start): what it said on stderr.
        let error = envelope_of::<serde_json::Value, serde_json::Value>(&exit(
            1,
            "",
            "→ Something\nError: Configuration error: bad config.toml\n",
        ))
        .unwrap_err();
        assert_eq!(error, "Configuration error: bad config.toml");
        // An error code with nothing said about it isn't a result.
        let quiet = r#"{"schema":2,"command":"ls","run":"r","items":[],"summary":{}}"#;
        let error =
            envelope_of::<serde_json::Value, serde_json::Value>(&exit(-1, quiet, "")).unwrap_err();
        assert!(error.contains("-1"), "{error}");
        // A 1.x's output that worked is another schema.
        let error = envelope_of::<serde_json::Value, serde_json::Value>(&exit(
            0,
            r#"{"used":1,"quota":2}"#,
            "",
        ))
        .unwrap_err();
        assert!(error.contains("esquema 2"), "{error}");
    }

    #[test]
    fn reads_capabilities_of_schema_2_only() {
        let stdout = r#"{"schema":2,"command":"capabilities","run":null,"items":[],"summary":{"version":"2.2.0","schema":2,"formats":["human","json","jsonl"],"commands":["login","status","quota","capabilities"],"features":["streaming","cancel","login_app","login_web","keychain"]}}"#;
        let capabilities = capabilities_from(&exit(0, stdout, "")).unwrap();
        assert_eq!(capabilities.version, "2.2.0");
        assert!(capabilities.has_feature("login_app"));
        assert!(capabilities.has_command("capabilities"));
        // As CLI 2.2.0 writes it (tests/fixtures/cli2).
        let stdout = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli2/capabilities.json"),
        )
        .unwrap();
        let capabilities = capabilities_from(&exit(0, &stdout, "")).unwrap();
        assert_eq!(
            (capabilities.version.as_str(), capabilities.schema),
            ("2.2.0", 2)
        );
        assert!(capabilities.has_command("du") && capabilities.has_command("trash empty"));
        // The session envelope of a failed run is the app's SESSION_EXPIRED.
        let stdout = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/cli2/error-session-expired.json"),
        )
        .unwrap();
        let error = envelope_of::<serde_json::Value, serde_json::Value>(&exit(4, &stdout, ""))
            .unwrap()
            .into_result()
            .unwrap_err();
        assert_eq!(error, SESSION_EXPIRED);

        // A schema the app doesn't read, said in the summary…
        let stdout = r#"{"schema":2,"command":"capabilities","run":null,"items":[],"summary":{"version":"2.9.0","schema":3,"features":[]}}"#;
        let error = capabilities_from(&exit(0, stdout, "")).unwrap_err();
        assert!(error.contains("esquema 3"), "{error}");
        // …or in the envelope.
        let stdout = r#"{"schema":3,"command":"capabilities","run":null,"items":[],"summary":{"version":"3.0.0","schema":3}}"#;
        let error = capabilities_from(&exit(0, stdout, "")).unwrap_err();
        assert!(error.contains("esquema 3"), "{error}");
        // A CLI without the command (1.x): its own words.
        let error = capabilities_from(&exit(
            2,
            "",
            "error: unrecognized subcommand 'capabilities'\n",
        ))
        .unwrap_err();
        assert!(error.contains("unrecognized subcommand"), "{error}");
    }

    fn transfer_fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2/transfers")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// The lines of a fixture through the reader of a run's output, as
    /// `collect_stream` takes them: what it keeps, and the `Watched`.
    fn watch_fixture(name: &str) -> (Watched, Vec<String>) {
        let watched = Watched::default();
        let kept = transfer_fixture(name)
            .lines()
            .filter(|line| watched.read(line))
            .map(str::to_string)
            .collect();
        (watched, kept)
    }

    #[test]
    fn reads_progress_events() {
        // CLI 2.2.0: an upload's progress, keyed by `local` (how many lines
        // and their bytes vary from run to run: not compared).
        let text = transfer_fixture("upload-one-progress.jsonl");
        let progress: Vec<u64> = text.lines().filter_map(progress_bytes).collect();
        assert!(!progress.is_empty());
        assert!(progress.iter().all(|&bytes| bytes <= 600_000));
        // Progress lines aren't kept; the rest are, and count as events.
        let (watched, kept) = watch_fixture("upload-one-progress.jsonl");
        assert_eq!(watched.bytes(), *progress.last().unwrap());
        assert!(kept.iter().all(|line| progress_bytes(line).is_none()));
        assert_eq!(kept.len() as u64, watched.events());
        assert!(kept.first().unwrap().starts_with(r#"{"event":"start""#));
        assert!(kept.last().unwrap().starts_with(r#"{"event":"end""#));
        assert_eq!(watched.take_waiting(), None);
        // Not progress, or not an event at all.
        assert_eq!(progress_bytes(r#"{"event":"item","bytes":1}"#), None);
        assert_eq!(progress_bytes("→ Uploading a.jpg"), None);
        let other = Watched::default();
        assert!(other.read("→ Uploading a.jpg"));
        assert_eq!(other.events(), 0);
    }

    #[test]
    fn a_progress_that_goes_back_is_still_movement() {
        // A piece sent again after a busy answer counts from its start.
        let watched = Watched::default();
        watched.read(r#"{"event":"progress","local":"/a","bytes":900,"size":1000}"#);
        watched.read(r#"{"event":"progress","local":"/a","bytes":100,"size":1000}"#);
        assert_eq!(watched.bytes(), 100);
    }

    #[test]
    fn recognizes_waiting_events() {
        // CLI 2.2.0's, as written: validating has `sapi_code` and no
        // patience; unanswered says how long the CLI looks.
        assert_eq!(
            waiting_event(
                r#"{"event":"waiting","name":"a.txt","reason":"validating","sapi_code":"MED-1017","patience_s":null}"#
            ),
            Some(Waiting::Validating)
        );
        assert_eq!(
            waiting_event(
                r#"{"event":"waiting","name":"big.mov","reason":"unanswered","patience_s":120}"#
            ),
            Some(Waiting::Unanswered {
                patience: Duration::from_secs(120)
            })
        );
        assert_eq!(
            waiting_event(r#"{"event":"waiting","name":"a","reason":"unanswered"}"#),
            Some(Waiting::Unanswered {
                patience: UNANSWERED_PATIENCE_MAX
            })
        );
        assert_eq!(waiting_event(r#"{"event":"progress","bytes":1}"#), None);
        assert_eq!(waiting_event("→ Uploading a.jpg"), None);

        let (watched, _) = watch_fixture("upload-unanswered-found.jsonl");
        assert_eq!(
            watched.take_waiting(),
            Some(Waiting::Unanswered {
                patience: Duration::from_secs(120)
            })
        );
        assert_eq!(watched.take_waiting(), None, "taken once");
    }

    #[test]
    fn an_overwrite_waits_for_o2_before_the_upload() {
        // 2.2.0 renames the old copy aside first: `retry` (validating) × 8,
        // a `waiting`, another retry, then the upload. Each is a sign of
        // life, and the wait is said as soon as the first retry comes.
        let watched = Watched::default();
        let text = transfer_fixture("upload-overwrite-validating.jsonl");
        let mut lines = text.lines();
        watched.read(lines.next().unwrap()); // start
        watched.read(lines.next().unwrap()); // the first retry
        assert_eq!(watched.take_waiting(), Some(Waiting::Validating));
        let before = watched.events();
        for line in lines {
            watched.read(line);
        }
        assert!(watched.events() >= before + 10, "{}", watched.events());
        assert_eq!(watched.take_waiting(), Some(Waiting::Validating));
        // An unanswered wait not yet taken isn't lost to a validating one.
        let watched = Watched::default();
        watched
            .read(r#"{"event":"waiting","name":"b.003","reason":"unanswered","patience_s":600}"#);
        watched.read(r#"{"event":"retry","reason":"validating","attempt":1,"wait_ms":1500,"status":null,"sapi_code":"MED-1017"}"#);
        assert_eq!(
            watched.take_waiting(),
            Some(Waiting::Unanswered {
                patience: Duration::from_secs(600)
            })
        );
        // Other retries are signs of life, not waits.
        let (watched, _) = watch_fixture("upload-retry-busy.jsonl");
        assert_eq!(watched.take_waiting(), None);
        assert_eq!(watched.events(), 4);
    }

    #[test]
    fn reads_the_envelope_after_other_text() {
        let stdout = "warning: something\n{\"schema\":2,\"command\":\"mkdir\",\"run\":\"r\",\"items\":[{\"kind\":\"folder\",\"action\":\"created\",\"ids\":[42]}],\"summary\":{\"created\":1}}\n";
        let envelope: Envelope<cli_schema::Item> =
            envelope_of(&exit(0, stdout, "→ Creating folder…\n")).unwrap();
        assert_eq!(envelope.items[0].id(), Some(42));
    }
}
