use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

use crate::types::{CliInfo, CliRelease};

const RELEASES_API: &str =
    "https://api.github.com/repos/danielperez9430/o2cloud-cli/releases/latest";
const USER_AGENT: &str = "o2cloud-desktop/0.1";

/// The oldest CLI the app supports: always the latest release, bundled
/// with the app. 2.0 prints one JSON shape for every command (schema 2:
/// `items`, `summary`, `error`; `ids` always a list), which the app reads
/// with `Run`, and its `--json-lines` events are `start`, `item`,
/// `progress`, `waiting`, `retry`, `phase` and `end`. 2.0.1 finds a file
/// uploaded moments ago after a share was made. 1.9.1 fixes a Windows stack overflow and a run that waited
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
pub const MIN_VERSION: &str = "2.2.1";

/// The CLI's major version the app is written for. A new major version can
/// change behaviour the app relies on, so Settings doesn't offer it until the
/// app is updated for it.
pub const SUPPORTED_MAJOR: u64 = 2;

/// Returned when O2 no longer accepts the stored session. The frontend opens
/// the app's login window when it sees this.
pub const SESSION_EXPIRED: &str = "La sesión de O2 ha caducado. Vuelve a iniciar sesión.";

/// How long a session O2 accepted is taken as still good, before asking
/// again (`status`) ahead of a command. If it ends meanwhile, the command
/// itself says so (the CLI's login window, which the runner stops).
pub const SESSION_TRUSTED_FOR: Duration = Duration::from_secs(45);

/// When O2 last accepted the session; none once it ended.
static SESSION_SEEN: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Note whether the session is active, as `status` or a command said.
pub fn note_session(active: bool) {
    *SESSION_SEEN.lock().unwrap() = active.then(std::time::Instant::now);
}

/// Whether O2 accepted the session in the last `SESSION_TRUSTED_FOR`.
pub fn session_recently_active() -> bool {
    trusted(*SESSION_SEEN.lock().unwrap(), std::time::Instant::now())
}

fn trusted(seen: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    seen.is_some_and(|seen| now.saturating_duration_since(seen) < SESSION_TRUSTED_FOR)
}

/// Any authenticated command opens the CLI's own login window when the session
/// has expired. That window crashes on macOS 27 when it loses key, and the app
/// has its own login flow, so the CLI is stopped as soon as it announces one.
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

pub struct CliManager {
    path: RwLock<PathBuf>,
    version: RwLock<String>,
    source: RwLock<String>,
}

impl CliManager {
    pub fn discover(app: &AppHandle) -> Self {
        match discover_cli(app) {
            Ok((path, version, source)) => Self {
                path: RwLock::new(path),
                version: RwLock::new(version),
                source: RwLock::new(source),
            },
            Err(_) => Self {
                path: RwLock::new(PathBuf::new()),
                version: RwLock::new("0.0.0".into()),
                source: RwLock::new("none".into()),
            },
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
                "El CLI de O2 Cloud instalado ({version}) es anterior a la versión mínima {MIN_VERSION}. Actualízalo desde Ajustes."
            ));
        }
        Ok(path)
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
    let mut command = std::process::Command::new(path);
    command.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // This runs while the app starts; don't flash a console window.
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    parse_version(&String::from_utf8_lossy(&output.stdout))
}

fn parse_version(raw: &str) -> Option<String> {
    raw.lines()
        .find_map(|line| line.trim().strip_prefix("o2cloud "))
        .map(|v| v.trim().to_string())
}

/// A CLI found: its path, version and source (`env`, `managed`, `bundled`
/// or `system`).
type FoundCli = (PathBuf, String, String);

fn discover_cli(app: &AppHandle) -> Result<FoundCli, String> {
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();

    if let Ok(path) = std::env::var("O2CLOUD_CLI") {
        let path = PathBuf::from(path);
        candidates.push((path, "env".into()));
    }

    if let Some(path) = managed_current_path(app) {
        candidates.push((path, "managed".into()));
    }

    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = resource_dir
            .join("bin")
            .join(bundled_dir())
            .join(exe_name());
        candidates.push((bundled, "bundled".into()));
    }

    if let Ok(path) = which::which("o2cloud") {
        candidates.push((path, "system".into()));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push((home.join(".local/bin").join(exe_name()), "system".into()));
        candidates.push((home.join(".cargo/bin").join(exe_name()), "system".into()));
    }

    let found: Vec<FoundCli> = candidates
        .into_iter()
        .filter(|(path, _)| path.is_file())
        .filter_map(|(path, source)| version_of(&path).map(|version| (path, version, source)))
        .collect();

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

impl CliOutput {
    pub fn text(&self) -> &str {
        if self.stdout.trim().is_empty() {
            &self.stderr
        } else {
            &self.stdout
        }
    }
}

async fn collect_stream<R: AsyncRead + Unpin>(
    reader: R,
    app: AppHandle,
    stream: &'static str,
    mut login_window: Option<tokio::sync::oneshot::Sender<()>>,
    progress: Option<Arc<AtomicU64>>,
    waiting: Option<WaitingSlot>,
    events: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> String {
    let mut lines = BufReader::new(reader).lines();
    let mut collected = String::new();
    while let Ok(Some(line)) = lines.next_line().await {
        // `--json-lines` for a whole folder: every event goes to the caller,
        // and none is kept (a whole account is hundreds of thousands).
        if let Some(events) = &events {
            let _ = events.send(line);
            continue;
        }
        // `--json-lines`: the bytes the CLI has sent of the file so far.
        if let Some(bytes) = progress.as_ref().and_then(|_| progress_bytes(&line)) {
            if let Some(sink) = &progress {
                sink.fetch_max(bytes, Ordering::Relaxed);
            }
            // Several a second: not worth a log line each.
            continue;
        }
        // `--json-lines`: the CLI is waiting for O2, not stalled (see
        // `Waiting`).
        if let Some(slot) = waiting.as_ref()
            && let Some(what) = waiting_event(&line)
        {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(what);
        }
        if stream == "stderr"
            && opens_login_window(&line)
            && let Some(tx) = login_window.take()
        {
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
    /// a replacement must wait for (`reason: "validating"`).
    Validating,
    /// O2 didn't answer once the whole file or part was sent (a `502`/`504`,
    /// or the connection died waiting), and may have stored it all the
    /// same: CLI 1.8.1 looks for it in its folder for up to `patience`
    /// (`reason: "unanswered"`, `patience_s`) before failing.
    Unanswered { patience: Duration },
}

/// Where `run_events` leaves the last `waiting` event, for the caller to
/// take.
pub type WaitingSlot = Arc<Mutex<Option<Waiting>>>;

/// How long the CLI waits for an unanswered upload at most (2 min plus 4
/// per GB, up to 20): for an event without `patience_s`.
const UNANSWERED_PATIENCE_MAX: Duration = Duration::from_secs(20 * 60);

/// The `waiting` event `line` is, if it is one.
pub(crate) fn waiting_event(line: &str) -> Option<Waiting> {
    if !line.starts_with('{') {
        return None;
    }
    let event: serde_json::Value = serde_json::from_str(line).ok()?;
    if event["event"] != "waiting" {
        return None;
    }
    Some(if event["reason"] == "unanswered" {
        Waiting::Unanswered {
            patience: event["patience_s"]
                .as_u64()
                .map(Duration::from_secs)
                .unwrap_or(UNANSWERED_PATIENCE_MAX),
        }
    } else {
        Waiting::Validating
    })
}

/// The `bytes` of a `--json-lines` `progress` event, if `line` is one.
fn progress_bytes(line: &str) -> Option<u64> {
    // The CLI writes the keys in alphabetical order: `event` isn't first.
    if !line.starts_with('{') || !line.contains("\"event\":\"progress\"") {
        return None;
    }
    let event: serde_json::Value = serde_json::from_str(line).ok()?;
    if event["event"] != "progress" {
        return None;
    }
    event["bytes"].as_u64()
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

/// The CLI's exit code for "something with that name is already there".
pub const EXIT_CONFLICT: i32 = 5;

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
    run_inner(app, path, args, &[], None, None, None, |_| {
        ControlFlow::Continue(())
    })
    .await
}

/// Like `run`, with extra environment variables. Used for secrets such as the
/// login cookies, which would otherwise show up in the process list.
pub async fn run_with_env(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
) -> Result<CliOutput, String> {
    run_watched_with_env(app, path, args, env, |_| ControlFlow::Continue(())).await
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

/// Like `run`, calling `watch` with the CLI's process ID every
/// `WATCH_INTERVAL` while it runs, to sample how far a transfer has got.
/// If `watch` breaks, the CLI is stopped and the reason is the error.
pub async fn run_watched(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliOutput, String> {
    run_watched_with_env(app, path, args, &[], watch).await
}

async fn run_watched_with_env(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliOutput, String> {
    let exit = run_inner(app, path, args, env, None, None, None, watch).await?;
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

/// Run a CLI command with `--json-lines`: `progress` events go to
/// `progress` (bytes sent so far), `waiting` events to `waiting`, `watch`
/// is called as in `run_watched`, and the exit code is returned with the
/// output for the caller to read (the events are in `stdout`).
pub async fn run_events(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    progress: Arc<AtomicU64>,
    waiting: WaitingSlot,
    watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    run_inner(
        app,
        path,
        args,
        &[],
        Some(progress),
        Some(waiting),
        None,
        watch,
    )
    .await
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
    run_inner(app, path, args, &[], None, None, Some(events), watch).await
}

/// The CLI processes running now. Quitting the app stops them (see
/// `stop_children`): the transfer queue starts its job again on the next
/// launch, and a CLI left running too would send the same file twice.
static CHILDREN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// Notes a CLI process while it runs, however its run ends.
struct RunningChild(Option<u32>);

impl RunningChild {
    fn new(pid: Option<u32>) -> Self {
        if let Some(pid) = pid {
            CHILDREN.lock().unwrap_or_else(|e| e.into_inner()).push(pid);
        }
        Self(pid)
    }
}

impl Drop for RunningChild {
    fn drop(&mut self) {
        if let Some(pid) = self.0 {
            CHILDREN
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|p| *p != pid);
        }
    }
}

/// How long a CLI asked to stop has to end its run before it's killed.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// Stop a CLI run: asked first (SIGTERM; CLI 2.0 then ends its output as
/// `cancelled`, exit 130, and leaves what it was writing as it does on
/// Ctrl-C), killed if it hasn't ended within `STOP_GRACE`. Windows has no
/// such signal: killed there.
async fn stop(child: &mut tokio::process::Child) {
    stop_within(child, STOP_GRACE).await;
}

async fn stop_within(child: &mut tokio::process::Child, grace: Duration) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: a plain signal to a process this app started and still
        // waits for, so its PID can't have been reused.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        if tokio::time::timeout(grace, child.wait()).await.is_ok() {
            return;
        }
    }
    #[cfg(not(unix))]
    let _ = grace;
    let _ = child.kill().await;
}

/// Stop every CLI process still running (the app is quitting).
pub fn stop_children() {
    let pids = std::mem::take(&mut *CHILDREN.lock().unwrap_or_else(|e| e.into_inner()));
    for pid in pids {
        #[cfg(unix)]
        // SAFETY: a plain signal to a process this app started.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .status();
        }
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

/// `args` with the speed limit of what they do, if there is one: uploads
/// (`upload`), downloads (`download`, `download-dir`).
fn with_speed_limit(args: &[String], limits: (u64, u64)) -> Vec<String> {
    let rate = match args.first().map(String::as_str) {
        Some("upload" | "upload-zip") => limits.0,
        Some("download" | "download-dir") => limits.1,
        _ => 0,
    };
    let mut args = args.to_vec();
    if rate > 0 {
        args.extend(["--bwlimit".to_string(), format!("{rate}B")]);
    }
    args
}

#[allow(clippy::too_many_arguments)]
async fn run_inner(
    app: &AppHandle,
    path: &Path,
    args: &[String],
    env: &[(&str, &str)],
    progress: Option<Arc<AtomicU64>>,
    waiting: Option<WaitingSlot>,
    events: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    mut watch: impl FnMut(u32) -> ControlFlow<String>,
) -> Result<CliExit, String> {
    let limits = *SPEED_LIMITS.lock().unwrap_or_else(|e| e.into_inner());
    let mut cmd = tokio::process::Command::new(path);
    cmd.args(with_speed_limit(args, limits))
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // tokio's Command has this method on Windows without the std trait.
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar {}: {e}", path.display()))?;
    let stdout = child.stdout.take().ok_or("sin stdout")?;
    let stderr = child.stderr.take().ok_or("sin stderr")?;

    let (login_tx, mut login_rx) = tokio::sync::oneshot::channel();
    let out_task = tokio::spawn(collect_stream(
        stdout,
        app.clone(),
        "stdout",
        None,
        progress,
        waiting,
        events,
    ));
    let err_task = tokio::spawn(collect_stream(
        stderr,
        app.clone(),
        "stderr",
        Some(login_tx),
        None,
        None,
        None,
    ));

    let pid = child.id();
    let _running = RunningChild::new(pid);
    let mut ticks = tokio::time::interval(WATCH_INTERVAL);
    ticks.tick().await; // the first tick is immediate
    let mut watch_login = true;
    let status = loop {
        tokio::select! {
            status = child.wait() => break status.map_err(|e| e.to_string())?,
            result = &mut login_rx, if watch_login => {
                if result.is_ok() {
                    // The CLI was about to open its login window, which crashes
                    // on macOS and would wait for input behind the app's back.
                    let _ = child.kill().await;
                    let _ = drain_stream(out_task).await;
                    let _ = drain_stream(err_task).await;
                    note_session(false);
                    return Err(SESSION_EXPIRED.into());
                }
                // The stderr stream ended normally: stop watching it.
                watch_login = false;
            }
            _ = ticks.tick() => {
                if let Some(pid) = pid
                    && let ControlFlow::Break(reason) = watch(pid)
                {
                    stop(&mut child).await;
                    return Err(reason);
                }
            }
        }
    };
    // If the CLI announced a login window and exited before the select could
    // stop it, treat the command as an expired session anyway.
    if matches!(login_rx.try_recv(), Ok(())) {
        note_session(false);
        return Err(SESSION_EXPIRED.into());
    }
    let stdout = drain_stream(out_task).await?;
    let stderr = drain_stream(err_task).await?;
    Ok(CliExit {
        // Killed by a signal: no code, so an error.
        code: status.code().unwrap_or(-1),
        output: CliOutput { stdout, stderr },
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

/// What went wrong with one item (`action` `failed` or `conflict`): its
/// error's message, with O2's code (`MED-1050`…) if the message lacks it.
pub fn item_error(item: &serde_json::Value) -> String {
    let error = &item["error"];
    let message = error["message"]
        .as_str()
        .or(error.as_str())
        .unwrap_or("error");
    match error["sapi_code"].as_str() {
        Some(code) if !message.contains(code) => format!("{message} ({code})"),
        _ => message.to_string(),
    }
}

/// The JSON schema the app reads (CLI 2.x, `docs/SCHEMA.md`).
pub const SCHEMA: u64 = 2;

/// An error as the CLI reports it: the run's (`error`, last) or an item's.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
pub struct RunError {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
    /// The process's exit status; only on the run's error.
    #[serde(default)]
    pub exit_code: Option<i32>,
    /// The HTTP status and SAPI code O2 answered, when there was one.
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub sapi_code: Option<String>,
}

impl RunError {
    /// Whether the session ended: the app opens its login window then.
    pub fn session_ended(&self) -> bool {
        matches!(self.code.as_str(), "session_expired" | "not_logged_in")
    }

    /// What the app shows for it.
    pub fn to_message(&self) -> String {
        if self.session_ended() {
            note_session(false);
            SESSION_EXPIRED.to_string()
        } else {
            self.message.clone()
        }
    }
}

/// What a `--json` run printed: one object, the same for every command:
/// `{"schema":2,"command","run","items":[…],"summary":{…},"error"?}`.
#[derive(Debug, Default, Deserialize)]
pub struct Run {
    #[serde(default)]
    pub schema: u64,
    #[serde(default)]
    pub items: Vec<serde_json::Value>,
    #[serde(default)]
    pub summary: serde_json::Value,
    #[serde(default)]
    pub error: Option<RunError>,
}

impl Run {
    /// The items of `kind` (`file`, `folder`, `link`…), read as `T`.
    pub fn items_of<T: for<'de> Deserialize<'de>>(&self, kind: &str) -> Result<Vec<T>, String> {
        self.items
            .iter()
            .filter(|item| item["kind"] == kind)
            .map(|item| {
                T::deserialize(item).map_err(|e| format!("JSON inválido del CLI ({kind}): {e}"))
            })
            .collect()
    }

    /// Every item, read as `T`.
    pub fn all_items<T: for<'de> Deserialize<'de>>(&self) -> Result<Vec<T>, String> {
        self.items
            .iter()
            .map(|item| T::deserialize(item).map_err(|e| format!("JSON inválido del CLI: {e}")))
            .collect()
    }

    /// The summary, read as `T`.
    pub fn summary_as<T: for<'de> Deserialize<'de>>(&self) -> Result<T, String> {
        T::deserialize(&self.summary).map_err(|e| format!("JSON inválido del CLI (summary): {e}"))
    }
}

/// Parse what a `--json` command printed: one schema-2 object. Progress
/// and human messages stay on stderr. The run's own error, if any, is
/// left in `error` for the caller (see `run_json`).
pub fn parse_run(output: &CliOutput) -> Result<Run, String> {
    let raw = output.stdout.trim();
    // What the CLI printed isn't repeated in the error: it can hold
    // signed links to files.
    let json_start = raw
        .find('{')
        .ok_or_else(|| error_detail(&output.stderr).to_string())?;
    let run: Run = serde_json::from_str(&raw[json_start..])
        .map_err(|e| format!("JSON inválido del CLI: {e}"))?;
    if run.schema != SCHEMA {
        return Err(format!(
            "El CLI respondió con el esquema {} y la app necesita el CLI 2.0 o posterior; actualízalo desde Ajustes.",
            run.schema
        ));
    }
    Ok(run)
}

/// Run a `--json` command, failing with its error if it had one.
/// How long an account-wide read (`labels`, `media <kind>`) is kept:
/// going back to Personas or into a Música album doesn't ask O2 again.
/// Anything that changes the account forgets them (`forget_cached_runs`).
const CACHED_RUN_FOR: Duration = Duration::from_secs(90);

/// What those reads printed, by their arguments, and when.
static CACHED_RUNS: std::sync::LazyLock<
    Mutex<std::collections::HashMap<Vec<String>, (std::time::Instant, String)>>,
> = std::sync::LazyLock::new(Default::default);

/// Forget every kept read: something in the account changed.
pub fn forget_cached_runs() {
    CACHED_RUNS.lock().unwrap().clear();
}

/// `run_json`, answered from a read kept less than `CACHED_RUN_FOR` ago.
pub async fn run_json_cached(app: &AppHandle, path: &Path, args: &[String]) -> Result<Run, String> {
    let kept = CACHED_RUNS
        .lock()
        .unwrap()
        .get(args)
        .filter(|(at, _)| at.elapsed() < CACHED_RUN_FOR)
        .map(|(_, stdout)| stdout.clone());
    if let Some(stdout) = kept {
        return parse_run(&CliOutput {
            stdout,
            stderr: String::new(),
        });
    }
    let output = self::run(app, path, args).await?;
    let run = parse_run(&output)?;
    if let Some(error) = &run.error {
        return Err(error.to_message());
    }
    CACHED_RUNS
        .lock()
        .unwrap()
        .insert(args.to_vec(), (std::time::Instant::now(), output.stdout));
    Ok(run)
}

pub async fn run_json(app: &AppHandle, path: &Path, args: &[String]) -> Result<Run, String> {
    let run = parse_run(&self::run(app, path, args).await?)?;
    match &run.error {
        Some(error) => Err(error.to_message()),
        None => Ok(run),
    }
}

fn asset_name_for_platform() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("o2cloud-aarch64-apple-darwin.tar.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("o2cloud-x86_64-apple-darwin.tar.gz")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("o2cloud-x86_64-pc-windows-msvc.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("o2cloud-x86_64-unknown-linux-gnu.tar.gz")
    } else {
        None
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

pub async fn check_update(current: &str) -> Result<CliRelease, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(RELEASES_API)
        .send()
        .await
        .map_err(|e| format!("No se pudo consultar GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub respondió HTTP {}", resp.status()));
    }
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().unwrap_or_default();
    let latest = clean_version(tag);
    let asset_name = asset_name_for_platform();
    let asset = asset_name.and_then(|name| {
        json["assets"]
            .as_array()?
            .iter()
            .find(|a| a["name"].as_str() == Some(name))
            .cloned()
    });
    let asset_url = asset
        .as_ref()
        .and_then(|a| a["browser_download_url"].as_str())
        .map(|s| s.to_string());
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

pub async fn download_and_install(
    app: &AppHandle,
    version: &str,
    url: &str,
) -> Result<CliInfo, String> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Descarga fallida: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Descarga fallida: HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;

    let cli_root = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("cli");
    let target_dir = cli_root.join("versions").join(version);
    std::fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;

    let temp_dir = cli_root.join("tmp");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

    let archive_name = url.rsplit('/').next().unwrap_or("download");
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
        return Err(format!(
            "La versión descargada ({installed_version}) es anterior a la mínima ({MIN_VERSION})"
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

    #[test]
    fn trusts_a_session_only_while_recent_and_not_ended() {
        let now = std::time::Instant::now();
        assert!(trusted(Some(now), now));
        assert!(trusted(Some(now), now + SESSION_TRUSTED_FOR - Duration::from_secs(1)));
        assert!(!trusted(Some(now), now + SESSION_TRUSTED_FOR));
        // Ended (a command said so, or logout): asked again next time.
        assert!(!trusted(None, now));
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
        let found = [cli("managed", "2.2.2"), cli("bundled", "2.2.3")];
        assert_eq!(chosen(&found), some("bundled 2.2.3"));
        // Nor the other way round; a tie keeps the managed one.
        let found = [cli("managed", "2.2.4"), cli("bundled", "2.2.3")];
        assert_eq!(chosen(&found), some("managed 2.2.4"));
        let found = [cli("managed", "2.2.3"), cli("bundled", "2.2.3")];
        assert_eq!(chosen(&found), some("managed 2.2.3"));
        // O2CLOUD_CLI is an explicit choice, if supported.
        let found = [cli("env", "2.2.2"), cli("bundled", "2.2.3")];
        assert_eq!(chosen(&found), some("env 2.2.2"));
        let found = [cli("env", "1.9.1"), cli("bundled", "2.2.3")];
        assert_eq!(chosen(&found), some("bundled 2.2.3"));
        // Unsupported ones (too old, another major) are skipped.
        let found = [cli("managed", "3.0.0"), cli("bundled", "2.2.3")];
        assert_eq!(chosen(&found), some("bundled 2.2.3"));
        // The system's only when the app has none.
        let found = [cli("bundled", "2.2.3"), cli("system", "2.2.4")];
        assert_eq!(chosen(&found), some("bundled 2.2.3"));
        let found = [cli("system", "2.2.2")];
        assert_eq!(chosen(&found), some("system 2.2.2"));
        // An old one only if nothing is supported, to say what to update.
        let found = [cli("managed", "1.4.3"), cli("system", "0.12.0")];
        assert_eq!(chosen(&found), some("managed 1.4.3"));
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

    #[test]
    fn spots_the_cli_login_window_announcement() {
        assert!(opens_login_window(
            "→ Opening login window... (without one, run `o2cloud login --jsessionid ...` instead)"
        ));
        assert!(opens_login_window(
            "→ Opening login window (enter your phone number there)..."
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
        // A folder sent as a .zip is an upload too.
        assert_eq!(
            with_speed_limit(&args(&["upload-zip", "/d", "--json-lines"]), limits),
            args(&["upload-zip", "/d", "--json-lines", "--bwlimit", "2000000B"])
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
        // Listings and the rest go as they are, as does no limit.
        assert_eq!(
            with_speed_limit(&args(&["ls", "--json"]), limits),
            args(&["ls", "--json"])
        );
        assert_eq!(
            with_speed_limit(&args(&["upload", "/a"]), (0, 0)),
            args(&["upload", "/a"])
        );
    }

    #[test]
    fn uses_one_universal_cli_on_macos() {
        #[cfg(target_os = "macos")]
        assert_eq!(bundled_dir(), "macos");
    }

    /// A shell that loops until stopped; `on_term` is its SIGTERM trap.
    #[cfg(unix)]
    fn looping_shell(on_term: &str) -> tokio::process::Child {
        tokio::process::Command::new("/bin/sh")
            .args([
                "-c",
                &format!("trap '{on_term}' TERM; while :; do sleep 0.05; done"),
            ])
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_stopped_cli_ends_its_run_itself() {
        // As CLI 2.0 does on SIGTERM: ends its output, exit 130.
        let mut child = looping_shell("exit 130");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let started = std::time::Instant::now();
        stop_within(&mut child, Duration::from_secs(10)).await;
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(child.wait().await.unwrap().code(), Some(130));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_cli_that_does_not_stop_is_killed() {
        let mut child = looping_shell("");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let started = std::time::Instant::now();
        stop_within(&mut child, Duration::from_millis(300)).await;
        assert!(started.elapsed() >= Duration::from_millis(300));
        // Killed: no exit code.
        assert_eq!(child.wait().await.unwrap().code(), None);
    }

    #[test]
    fn requires_cli_2() {
        assert!(!version_supported("0.15.4"));
        assert!(!version_supported("not-a-version"));
        // 1.x prints schema 1, which the app no longer reads.
        assert!(!version_supported("1.9.1"));
        // 2.1.0 names, merges and edits people (`labels rename|merge|…`)
        // and says where a person's face is; 2.2.0 lists links to files;
        // 2.2.1 reads O2's answers with a fixed serde_json (RUSTSEC-2026-0650).
        assert!(!version_supported("2.1.0"));
        assert!(!version_supported("2.2.0"));
        assert!(version_supported("2.2.1"));
        assert!(version_supported("2.3.0"));
        // A new major version may change what the app relies on.
        assert!(!version_supported("3.0.0"));
    }

    #[test]
    fn offers_updates_within_the_major_version() {
        assert!(update_offered("2.0.1", "2.0.2"));
        assert!(update_offered("1.9.1", "2.1.0"));
        assert!(!update_offered("2.0.1", "2.0.1"));
        assert!(!update_offered("2.3.0", "3.0.0"));
        assert!(update_offered("unknown", "2.0.1"));
    }

    #[test]
    fn reads_progress_events() {
        assert_eq!(
            progress_bytes(r#"{"event":"progress","local":"a.jpg","bytes":1024,"size":2048}"#),
            Some(1024)
        );
        // As the CLI writes it, keys in alphabetical order.
        assert_eq!(
            progress_bytes(r#"{"bytes":8126464,"event":"progress","name":"a","size":9}"#),
            Some(8126464)
        );
        assert_eq!(progress_bytes(r#"{"event":"file","bytes":1}"#), None);
        assert_eq!(progress_bytes("→ Uploading a.jpg"), None);
    }

    #[test]
    fn recognizes_waiting_events() {
        assert_eq!(
            waiting_event(
                r#"{"event":"waiting","name":"a.jpg","reason":"validating","code":"MED-1017"}"#
            ),
            Some(Waiting::Validating)
        );
        // As the CLI writes it, keys in alphabetical order.
        assert_eq!(
            waiting_event(
                r#"{"code":"MED-1017","event":"waiting","name":"a","reason":"validating"}"#
            ),
            Some(Waiting::Validating)
        );
        assert_eq!(
            waiting_event(r#"{ "event": "waiting", "name": "a.jpg", "reason": "validating" }"#),
            Some(Waiting::Validating)
        );
        // 1.8.1: O2 didn't answer once a part was sent.
        assert_eq!(
            waiting_event(
                r#"{"event":"waiting","name":"big.bin.003","patience_s":1080,"reason":"unanswered"}"#
            ),
            Some(Waiting::Unanswered {
                patience: Duration::from_secs(1080)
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
    }

    #[test]
    fn reads_json_after_progress_text() {
        let output = CliOutput {
            stdout: "warning: something\n{\"schema\":2,\"command\":\"mkdir\",\"run\":\"r\",\"items\":[{\"kind\":\"folder\",\"action\":\"created\",\"ids\":[42],\"name\":\"a\",\"path\":\"/a\"}],\"summary\":{\"created\":1}}\n".into(),
            stderr: "→ Creating folder…\n".into(),
        };
        let run = parse_run(&output).unwrap();
        assert_eq!(run.items[0]["ids"][0], 42);
        assert_eq!(run.summary["created"], 1);
        assert!(run.error.is_none());
    }

    #[test]
    fn a_run_of_another_schema_is_refused() {
        let output = CliOutput {
            stdout: r#"{"id":42,"created":true}"#.into(),
            stderr: String::new(),
        };
        assert!(parse_run(&output).unwrap_err().contains("2.0"));
    }

    #[test]
    fn no_json_is_the_error_on_stderr() {
        let output = CliOutput {
            stdout: String::new(),
            stderr: "→ Listing…\nError: Not found: /x\n".into(),
        };
        assert_eq!(parse_run(&output).unwrap_err(), "Not found: /x");
    }

    #[test]
    fn a_failed_run_ends_with_its_error() {
        let output = CliOutput {
            stdout: r#"{"schema":2,"command":"ls","run":"r","items":[],"summary":{},"error":{"code":"session_expired","message":"Session expired","retryable":false,"exit_code":4,"status":null,"sapi_code":null}}"#.into(),
            stderr: String::new(),
        };
        let error = parse_run(&output).unwrap().error.unwrap();
        assert!(error.session_ended());
        assert_eq!(error.to_message(), SESSION_EXPIRED);
        assert_eq!(error.exit_code, Some(4));
    }

    #[test]
    fn an_items_error_has_its_code() {
        let item: serde_json::Value = serde_json::json!({"action":"failed","error":{"code":"api_error","message":"Upload failed","sapi_code":"MED-1050"}});
        assert_eq!(item_error(&item), "Upload failed (MED-1050)");
        let item = serde_json::json!({"error":{"message":"Upload failed: MED-1050","sapi_code":"MED-1050"}});
        assert_eq!(item_error(&item), "Upload failed: MED-1050");
        assert_eq!(
            item_error(&serde_json::json!({"error":{"message":"x"}})),
            "x"
        );
        assert_eq!(item_error(&serde_json::json!({})), "error");
    }

    #[test]
    fn items_of_a_kind() {
        let run = Run {
            schema: 2,
            items: vec![
                serde_json::json!({"kind":"folder","ids":[1],"name":"a"}),
                serde_json::json!({"kind":"file","ids":[2],"name":"b"}),
            ],
            ..Default::default()
        };
        #[derive(Deserialize)]
        struct Named {
            name: String,
        }
        let files: Vec<Named> = run.items_of("file").unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "b");
        assert_eq!(run.all_items::<Named>().unwrap().len(), 2);
    }
}
