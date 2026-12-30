use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;
use walkdir::WalkDir;

use crate::cache::{CachedListing, ListingCache};
use crate::camera;
use crate::cli::{self, CliManager, SESSION_EXPIRED};
use crate::cli_schema::{Action, CliError, Envelope, Item, Kind};
use crate::home;
use crate::library::{self, NewUpload, UploadLibrary};
use crate::photos;
use crate::same_photo;
use crate::service::{self, Service};
use crate::transfer::{self, ExistingFiles, UploadOutcome};
use crate::types::{
    AccountItem, AppSettings, CliInfo, CliRelease, CliStorage, FaceBox, FacesState, ListedItem,
    ListingSummary, Location, LogicalFile, LogicalListing, LsResponse, MkdirOutput, RemoteFile,
    RemoteFolder, SessionStatus, Slide, SongTags, StatusSummary, StorageSpace, Track,
    TransferProgress, VirtualFolder,
};
use crate::viewer::{VideoDuration, VideoLengths};
use crate::zipper;
use sha2::Digest;

/// Each `rm` lists the whole account before deleting; a few at a time keeps
/// a chunked file's delete short without flooding O2.
const PARALLEL_DELETES: usize = 3;

/// The whole-account listing (`ls -a --json`), reused for a few minutes,
/// for the service whose account it lists (never for the other's).
#[derive(Default)]
struct AllFilesCache {
    at: Option<Instant>,
    files: Vec<RemoteFile>,
    service: Option<Service>,
}

impl AllFilesCache {
    /// The files, if listed less than `ttl` ago from `service`'s account.
    fn fresh(&self, service: Option<Service>, ttl: Duration) -> Option<Vec<RemoteFile>> {
        let at = self.at?;
        (service.is_some() && self.service == service && at.elapsed() < ttl)
            .then(|| self.files.clone())
    }
}

pub struct AppState {
    pub cli: CliManager,
    pub settings: RwLock<AppSettings>,
    pub library: RwLock<UploadLibrary>,
    listings: ListingCache,
    /// How long each video of the account lasts, kept between launches.
    video_lengths: VideoLengths,
    /// Uploads and downloads, saved and run in order (see `queue`).
    pub queue: crate::queue::Queue,
    /// One library sync at a time.
    library_sync_lock: Mutex<()>,
    all_files: RwLock<AllFilesCache>,
    /// The IDs of the files in the root folder itself (see `CameraFilter`),
    /// when they were listed, and from which service's account.
    root_folder_files: RwLock<Option<(Instant, HashSet<u64>, Service)>>,
    /// The service of the session, as the last `status` said (`None` until
    /// one has: the app has just started, or nobody has logged in). The
    /// upload library is this service's (see `note_service`).
    service: RwLock<Option<Service>>,
    /// The phone of that session, as the last `status` said (the last one
    /// said, when a later one says none: a logged-out session still is that
    /// account's). Two accounts can be of one service: the queue and the
    /// library go by (service, phone), see `note_service`.
    phone: RwLock<Option<String>>,
    /// The session the last `status` found, and the logins and logouts
    /// under way: what keeping a web session alive goes by (`keep_alive`).
    pub session_watch: crate::keep_alive::SessionWatch,
    /// ListenBrainz: the user token in the keychain, the offline listen
    /// queue and the background sender (`listenbrainz`).
    pub listenbrainz: Arc<crate::listenbrainz::ListenBrainz>,
    /// The name and size of each item of the Photos library, kept between
    /// launches (`photo_cache`). Not the account's: a login keeps it.
    pub photo_details: Arc<crate::photo_cache::PhotoDetails>,
    /// The cover and the quality read of each song (`song_notes`).
    pub song_notes: crate::song_notes::SongNotes,
}

impl AppState {
    pub fn new(app: &AppHandle) -> Self {
        let cli = CliManager::discover(app);
        let settings = load_settings(app);
        cli::set_speed_limits(settings.upload_limit, settings.download_limit);
        let listings = transfer::app_cache_dir(app)
            .ok()
            .map(|dir| dir.join("listings.json"));
        Self {
            cli,
            settings: RwLock::new(settings),
            // O2 Cloud's until a `status` says the session is another's.
            library: RwLock::new(UploadLibrary::load(app, Service::O2)),
            listings: ListingCache::load(listings),
            video_lengths: VideoLengths::load(
                transfer::app_cache_dir(app)
                    .ok()
                    .map(|dir| dir.join("video-durations.json")),
            ),
            queue: crate::queue::Queue::load(app),
            library_sync_lock: Mutex::new(()),
            all_files: RwLock::new(AllFilesCache::default()),
            root_folder_files: RwLock::new(None),
            // The iPhone app is only O2 Cloud's: knowing it from the start,
            // the listings kept are shown with no network too.
            service: RwLock::new(cfg!(target_os = "ios").then_some(Service::O2)),
            phone: RwLock::new(None),
            session_watch: crate::keep_alive::SessionWatch::default(),
            listenbrainz: crate::listenbrainz::ListenBrainz::new(app),
            photo_details: Arc::new(crate::photo_cache::PhotoDetails::new(
                transfer::app_cache_dir(app)
                    .ok()
                    .map(|dir| dir.join(crate::photo_cache::FILE)),
            )),
            song_notes: crate::song_notes::SongNotes::new(
                transfer::app_cache_dir(app)
                    .ok()
                    .map(|dir| dir.join(crate::song_notes::FOLDER)),
            ),
        }
    }

    /// The service of the session, as the last `status` said.
    pub fn service(&self) -> Option<Service> {
        *self.service.read().unwrap()
    }

    /// The phone of the session, as the last `status` said.
    pub fn phone(&self) -> Option<String> {
        self.phone.read().unwrap().clone()
    }

    /// The service the work running now is for: a queued job's or a
    /// library sync's (`cli::for_service`), else the session's. What it
    /// lists is that account's, and is kept as such.
    pub(crate) fn work_service(&self) -> Option<Service> {
        cli::run_service().or_else(|| self.service())
    }

    /// Something in the account changed: a file or folder made, renamed,
    /// moved, copied, deleted or restored, an upload done, people changed.
    /// The listings kept stay, stale (the window shows them and asks again);
    /// the whole account's listing, the root's files and the account-wide
    /// reads (`labels`, `media`) go. What changes the account calls this
    /// (or forgets more).
    pub(crate) fn account_changed(&self) {
        // Forgets the reads too.
        self.listings.mark_all_stale();
        self.all_files.write().unwrap().at = None;
        *self.root_folder_files.write().unwrap() = None;
    }

    /// Forget what the app keeps of the account's listings: after a login
    /// or a logout (it may be another account, of another service, next),
    /// and with «Vaciar caché».
    pub(crate) fn forget_listings(&self) {
        self.listings.clear();
        self.video_lengths.clear();
        *self.all_files.write().unwrap() = AllFilesCache::default();
        *self.root_folder_files.write().unwrap() = None;
    }

    /// While kept, no library sync nor manifest indexing starts; None if
    /// one runs (local_cache: their files are theirs meanwhile).
    pub(crate) fn library_idle(&self) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        self.library_sync_lock.try_lock().ok()
    }
}

/// The event that tells the window the session's service changed (a login
/// to the other one, here or in a terminal): it loads again, so nothing of
/// the other account stays on screen nor is acted on by path.
pub const SERVICE_CHANGED: &str = "service-changed";

/// What the front is told when what it asked for found the session to be
/// another service's than the one it was for (the window loads again).
const OTHER_SERVICE_NOW: &str =
    "La sesión ha pasado a ser de otro servicio. Vuelve a intentarlo cuando se haya recargado.";

/// A `status` said the session is for `service`.
///
/// The queue follows it every time (`Queue::set_session`): the jobs of
/// another service wait for a session of theirs (one running is stopped as
/// a pause stops it, keeping what it sent), and those waiting for this one
/// go back to their place. When it isn't the service the app had (a login
/// to the other one, or the first `status` since the app started with a
/// Movistar Cloud session), nothing listed from the other account stays,
/// the upload library becomes this service's (`use_library_of`), and the
/// window is told to load again.
///
/// An account is a service and a phone: two phones can have an account each
/// on one service. A `status` of another phone of the same service is
/// treated as a change of service is: the queue's jobs of the other phone
/// wait, the library follows (its own file) and the window loads again.
/// A `status` that says no phone changes nothing about it.
fn note_service(app: &AppHandle, service: Service, phone: Option<String>) {
    service::set_current(service);
    let state = app.state::<AppState>();
    // The app's idea of the service first, then the queue's: a lane that
    // starts a job of the new service as the queue learns it must find the
    // app agreeing (`run_job` checks it), or it would set it aside.
    let before = state.service.write().unwrap().replace(service);
    let before_phone = state.phone();
    let phone = phone.or_else(|| before_phone.clone().filter(|_| before == Some(service)));
    *state.phone.write().unwrap() = phone.clone();
    if state.queue.session() != Some(service) || state.queue.session_phone() != phone {
        state.queue.set_session(app, service, phone.clone());
    }
    let other_phone = before == Some(service)
        && !crate::queue::phones_fit(before_phone.as_deref(), phone.as_deref());
    if before == Some(service) && !other_phone {
        // The same account (or its phone just became known): the library
        // takes the phone if it has none yet.
        use_library_of(app, service, phone);
        return;
    }
    // What was trusted was of the other service's session (the `status`
    // that said this one trusts it again, if it is usable).
    cli::forget_session_trust();
    state.listings.forget_reads();
    *state.all_files.write().unwrap() = AllFilesCache::default();
    *state.root_folder_files.write().unwrap() = None;
    if before.is_some() {
        state.listings.clear();
    }
    use_library_of(app, service, phone);
    if before.is_some() {
        let _ = app.emit(SERVICE_CHANGED, service);
    }
}

/// Make the upload library `service`'s, under the library lock: never in
/// the middle of a sync or a recording, which end with the library of the
/// service they began with. Now if no sync runs; else once it ends, if the
/// session is still that service's.
fn use_library_of(app: &AppHandle, service: Service, phone: Option<String>) {
    let state = app.state::<AppState>();
    {
        let mut library = state.library.write().unwrap();
        if library.is_for(service, phone.as_deref()) {
            library.adopt_phone(phone.as_deref());
            return;
        }
    }
    if let Ok(_guard) = state.library_sync_lock.try_lock() {
        *state.library.write().unwrap() = UploadLibrary::load_for(app, service, phone.as_deref());
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let _guard = state.library_sync_lock.lock().await;
        if state.service() == Some(service)
            && state.phone() == phone
            && !state
                .library
                .read()
                .unwrap()
                .is_for(service, phone.as_deref())
        {
            *state.library.write().unwrap() =
                UploadLibrary::load_for(&app, service, phone.as_deref());
        }
    });
}

/// The session is another service's than the work running now is for: a
/// queued job stops at it and waits for its service (`cli::for_service`
/// notes it); the front's own request is told so.
fn session_of_another_service() -> String {
    if cli::note_other_service() {
        SESSION_EXPIRED.into()
    } else {
        OTHER_SERVICE_NOW.into()
    }
}

/// Run the front's `work` on the upload library for its service: every CLI
/// run in it is for that service's account, so a session of the other one
/// (not loaded yet, or a login meanwhile) is refused and said so, never
/// used with this library's IDs.
async fn for_library_service<T>(
    state: &AppState,
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let service = state.library.read().unwrap().service();
    let session_is_other = state.service().is_some_and(|session| session != service)
        || !state
            .library
            .read()
            .unwrap()
            .is_for(service, state.phone().as_deref());
    if session_is_other {
        return Err(session_of_another_service());
    }
    let (result, other_service) = cli::for_service(service, work).await;
    if other_service {
        Err(session_of_another_service())
    } else {
        result
    }
}

/// Run the front's `work`, which changes the account its window shows, for
/// that account: `window`, the service the window says it shows (its
/// `currentService`), not whatever the session has become since. A session
/// the app knows to be the other service's (a login to it, here or in a
/// terminal, before the window loaded again) is refused at once and said
/// so; else every CLI run in it says `--service` (`cli::for_service`), so
/// the CLI refuses a session that became the other's meanwhile, said the
/// same way. This account's IDs are never sent to the other one.
pub(crate) async fn for_window_service<T>(
    state: &AppState,
    window: Service,
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    for_service_of(window, state.service(), work).await
}

/// `for_window_service`, with `session` the service of the session as the
/// last `status` said (None before one has).
async fn for_service_of<T>(
    window: Service,
    session: Option<Service>,
    work: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    if session.is_some_and(|session| session != window) {
        return Err(session_of_another_service());
    }
    let (result, other_service) = cli::for_service(window, work).await;
    if other_service {
        Err(session_of_another_service())
    } else {
        result
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

fn load_settings(app: &AppHandle) -> AppSettings {
    let Ok(path) = settings_path(app) else {
        return AppSettings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Spaces are not trimmed: a folder's name may begin or end with one, and
/// trimming the path would name another folder.
pub(crate) fn normalize_path(path: &str) -> String {
    if path.is_empty() || path == "/" {
        "/".into()
    } else if path.starts_with('/') {
        match path.trim_end_matches('/') {
            "" => "/".into(),
            trimmed => trimmed.to_string(),
        }
    } else {
        format!("/{}", path.trim_end_matches('/'))
    }
}

pub(crate) fn join_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), name)
    }
}

#[tauri::command]
pub fn get_cli_info(state: State<'_, AppState>) -> Result<CliInfo, String> {
    Ok(state.cli.info())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings.read().unwrap().clone()
}

/// The windows as the theme chosen in Ajustes: their title bar, and the
/// system's look as the page sees it. App-wide; None, the system's.
pub fn apply_theme(app: &AppHandle, settings: &AppSettings) {
    app.set_theme(settings.window_theme());
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.normalize_theme();
    for limit in [settings.upload_limit, settings.download_limit]
        .into_iter()
        .flatten()
    {
        if limit > 0 && limit < cli::MIN_SPEED_LIMIT {
            return Err(
                "El límite de velocidad más bajo es 0,02 MB/s (16 KiB/s); 0 o vacío es sin límite."
                    .into(),
            );
        }
    }
    let raw = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(settings_path(&app)?, raw).map_err(|e| e.to_string())?;
    cli::set_speed_limits(settings.upload_limit, settings.download_limit);
    apply_theme(&app, &settings);
    *state.settings.write().unwrap() = settings.clone();
    Ok(settings)
}

async fn fetch_session_status(app: &AppHandle, path: &Path) -> Result<SessionStatus, String> {
    let changes = app.state::<AppState>().session_watch.changes();
    let exit = run_session_status(app, path).await?;
    take_session_status(app, exit, changes)
}

/// Run `status --json`: what `fetch_session_status` reads
/// (`take_session_status`).
pub(crate) async fn run_session_status(
    app: &AppHandle,
    path: &Path,
) -> Result<cli::CliExit, String> {
    let args = vec!["status".to_string(), "--json".to_string()];
    cli::run_exit(app, path, &args).await
}

/// What a `status --json` run said of the session, noted: the session
/// active again, its service, whether to trust it (`note_session_trust`)
/// and what keeping it alive goes by (`AppState::session_watch`). A session
/// the CLI can't read is no longer known there, so the keychain isn't asked
/// again to keep it alive, and one that ended is known as not logged in.
///
/// `changes` is what `SessionWatch::changes` said before the run: if a
/// login or a logout began or ended since, the status is of a session that
/// may be gone, and is returned without noting anything.
pub(crate) fn take_session_status(
    app: &AppHandle,
    exit: cli::CliExit,
    changes: u64,
) -> Result<SessionStatus, String> {
    let state = app.state::<AppState>();
    let stale = state.session_watch.changes() != changes;
    let status = match cli::envelope_of::<AccountItem, StatusSummary>(&exit)
        .and_then(Envelope::into_result)
    {
        Ok(status) => status,
        Err(error) => {
            if !stale {
                if error == SESSION_EXPIRED {
                    state.session_watch.ended();
                } else if crate::cli_schema::unreadable_session(&error) {
                    state.session_watch.forget();
                }
            }
            return Err(error);
        }
    };
    let status = session_status(
        status,
        exit.output.stdout,
        cli::session_ended_since_active(),
    );
    if stale {
        return Ok(status);
    }
    if status.session.as_deref() == Some("active") {
        cli::note_session_active();
    }
    if let Some(service) = status.service {
        note_service(app, service, status.phone.clone());
    }
    note_session_trust(&status);
    state.session_watch.note(&status);
    // What removed jobs left in this account can go to its trash now.
    if status.logged_in {
        retry_cleanups(app);
    }
    Ok(status)
}

/// A session a `status` found usable, and whose it is known: the next
/// commands for that service's account go ahead without asking again
/// (`ensure_session`). Any other answer is asked again next time.
fn note_session_trust(status: &SessionStatus) {
    match status.service {
        Some(service) if status.logged_in => cli::trust_session(service),
        _ => cli::forget_session_trust(),
    }
}

/// What `status --json` says: one `account` item, and the storage in its
/// summary while the session is active.
///
/// A session the app can use is an active one, or an expired one that
/// renews itself (`renews_silently`: the CLI's app login, which keeps a
/// refresh token): `status` checks without renewing, and the next command
/// renews it silently, so the app runs it as usual instead of asking for a
/// login. It counts as ended only once a run has said so since
/// (`renewal_failed`: the CLI says `session_expired` when the renewal is
/// refused, and leaves the session, and what `status` says, as they were).
fn session_status(
    status: Envelope<AccountItem, StatusSummary>,
    raw: String,
    renewal_failed: bool,
) -> SessionStatus {
    let account = status.items.into_iter().next().unwrap_or_default();
    let usable = match account.session.as_deref() {
        Some("active") => true,
        Some("expired") => account.renews_silently && !renewal_failed,
        _ => false,
    };
    SessionStatus {
        logged_in: account.logged_in && usable,
        raw,
        phone: account.phone,
        since: account.since,
        session: account.session,
        renews_silently: account.renews_silently,
        login: account.login,
        stored: account.stored,
        profile: account.profile,
        storage: status.summary.storage.map(StorageSpace::from),
        service: account.service.as_deref().and_then(Service::from_id),
        services: Vec::new(),
        app_login: false,
    }
}

/// The services a CLI that can do `capabilities` logs in to: O2 Cloud, and
/// Movistar Cloud with the `services` feature (2.3).
pub(crate) fn services_of(capabilities: &crate::cli_schema::Capabilities) -> Vec<Service> {
    if capabilities.has_feature("services") {
        vec![Service::O2, Service::Movistar]
    } else {
        vec![Service::O2]
    }
}

/// What the front is told of what the CLI can do for logging in: its
/// services and whether it has the app login (`login_app`, the session that
/// renews itself without SMS).
pub(crate) fn apply_capabilities(
    status: &mut SessionStatus,
    capabilities: &crate::cli_schema::Capabilities,
) {
    status.services = services_of(capabilities);
    status.app_login = capabilities.has_feature("login_app");
}

#[tauri::command]
pub async fn get_session_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SessionStatus, String> {
    let path = state.cli.path_or_err()?;
    // Read the first time (the app has just started, or Settings installed
    // another CLI): a CLI that doesn't write schema 2 is refused here, before
    // the front lists anything with it.
    let capabilities = state.cli.capabilities().await?;
    let mut status = fetch_session_status(&app, &path).await?;
    apply_capabilities(&mut status, &capabilities);
    Ok(status)
}

/// Whether the CLI at `cli_path` has a session the app can use: one O2
/// accepts, or an expired one that renews itself, which the command renews
/// (`session_status`). `status` checks without renewing it; a web session's
/// command with an expired session says so (exit 4), and a CLI that went for
/// its login window instead is stopped by `cli::run`.
async fn session_active(app: &AppHandle, cli_path: &Path) -> Result<bool, String> {
    Ok(fetch_session_status(app, cli_path).await?.logged_in)
}

/// Refuse a CLI command when the session has ended (and won't renew
/// itself), before the CLI can try to open its own login window and wait
/// there. Work for one service's account (a queued job, a library sync:
/// `cli::for_service`) with a session of the other stops here too, and
/// waits for its service: the `status` has also told the queue, which
/// stops the jobs of the other service.
///
/// A session a `status` found usable moments ago, for the service this
/// work is for, isn't asked about again (`cli::SESSION_TRUSTED_FOR`).
pub(crate) async fn ensure_session(app: &AppHandle, cli_path: &Path) -> Result<(), String> {
    let state = app.state::<AppState>();
    if state.work_service().is_some_and(cli::session_trusted) {
        return Ok(());
    }
    checked_session(app, cli_path).await.map(|_| ())
}

/// `status`, with what `ensure_session` refuses refused: the session of
/// another service than the work's, or one that has ended.
async fn checked_session(app: &AppHandle, cli_path: &Path) -> Result<SessionStatus, String> {
    let status = fetch_session_status(app, cli_path).await?;
    if let (Some(run), Some(session)) = (cli::run_service(), status.service)
        && run != session
    {
        return Err(session_of_another_service());
    }
    if status.logged_in {
        Ok(status)
    } else {
        Err(refused_session(
            status.session.as_deref(),
            cfg!(target_os = "ios"),
        ))
    }
}

/// The account of the session: its service and its phone, if O2 says it.
#[cfg(target_os = "ios")]
pub(crate) async fn session_account(
    app: &AppHandle,
) -> Result<(Service, Option<String>), String> {
    let state = app.state::<AppState>();
    let cli_path = state.cli.path_or_err()?;
    ensure_session(app, &cli_path).await?;
    if state.phone().is_none() {
        checked_session(app, &cli_path).await?;
    }
    Ok((state.service().unwrap_or_default(), state.phone()))
}

/// The iPhone's, when there is no connection to do something with. Told by
/// these words apart from other errors: an upload then waits for one instead
/// of failing (`Outcome::unreachable`).
pub(crate) const NO_CONNECTION: &str =
    "No se ha podido conectar con O2 Cloud. Comprueba la conexión a Internet.";

/// Why no command runs with a session that `status` found as `session`.
///
/// Without a network `status` can't tell (`unknown`), and the iPhone is
/// often without one: there it is said as what it is, or the app would open
/// O2's login instead of showing what it has kept. The desktop still takes
/// it as ended: its queue pauses for that, and any other error would fail
/// its jobs one after another.
fn refused_session(session: Option<&str>, ios: bool) -> String {
    if ios && session == Some("unknown") {
        NO_CONNECTION.into()
    } else {
        SESSION_EXPIRED.into()
    }
}

/// How a login is made: the app's own web window (phone and SMS, a web
/// session that ends when unused), or the CLI's app login (the phone and
/// SMS once, then a session that renews itself without SMS for about 60
/// days, with the OAuth client id and secret the user supplies).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LoginMethod {
    Web,
    App,
}

impl LoginMethod {
    fn parse(asked: Option<&str>) -> Result<Self, String> {
        match asked.map(str::trim) {
            None | Some("" | "web") => Ok(Self::Web),
            Some("app") => Ok(Self::App),
            Some(other) => Err(format!(
                "La app no conoce esta forma de inicio de sesión «{other}»."
            )),
        }
    }
}

/// The OAuth client the user writes for the CLI's app login. It lives only
/// for that run, in the CLI's environment; its secret is never in argv, a
/// message or a log (`Debug` hides it and `redact` takes it out of errors).
struct AppCredentials {
    id: String,
    secret: String,
}

impl std::fmt::Debug for AppCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppCredentials")
            .field("id", &self.id)
            .field("secret", &"<redacted>")
            .finish()
    }
}

impl AppCredentials {
    fn parse(client_id: Option<&str>, client_secret: Option<&str>) -> Result<Self, String> {
        let id = client_id.unwrap_or("").trim();
        let secret = client_secret.unwrap_or("").trim();
        if id.is_empty() || secret.is_empty() {
            return Err("Escribe el client id y el client secret del login de app.".into());
        }
        if id.chars().any(char::is_control) || secret.chars().any(char::is_control) {
            return Err(
                "El client id o el client secret tienen caracteres que no se pueden usar.".into(),
            );
        }
        Ok(Self {
            id: id.to_string(),
            secret: secret.to_string(),
        })
    }

    /// The environment the CLI reads its OAuth client from; never argv,
    /// which the process list and the CLI's error messages could show.
    fn env(&self) -> [(&'static str, &str); 2] {
        [
            (cli::OAUTH_CLIENT_ID_ENV, self.id.as_str()),
            (cli::OAUTH_CLIENT_SECRET_ENV, self.secret.as_str()),
        ]
    }

    fn redact(&self, text: &str) -> String {
        cli::redact_secret(text, &self.secret)
    }
}

/// Log in to `service` (`o2`, `movistar`; O2 Cloud if not said). `method`
/// `web` (or none) uses the app's own login window and hands its cookies to
/// the CLI for that service; `app` uses the CLI's app login with the
/// `client_id` and `client_secret` the user wrote, which the CLI keeps in
/// the system's keychain with the session. Then the queue goes on if it
/// stopped for the session, unless `resume_queue` says not (the app is
/// updating itself): here, since a login to the other service loads the
/// window again before it could.
///
/// `quiet` (the iPhone's): only if it comes by itself, with nothing shown.
#[tauri::command]
pub async fn login(
    app: AppHandle,
    state: State<'_, AppState>,
    service: Option<String>,
    method: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    resume_queue: Option<bool>,
    quiet: Option<bool>,
) -> Result<SessionStatus, String> {
    // No `status` to keep the session alive meanwhile (`keep_alive`).
    let _change = state.session_watch.change();
    let path = state.cli.path_or_err()?;
    let capabilities = state.cli.capabilities().await?;
    let services = services_of(&capabilities);
    let service = login_service(service.as_deref(), &services)?;
    let method = LoginMethod::parse(method.as_deref())?;
    let credentials = match method {
        LoginMethod::Web => None,
        LoginMethod::App => {
            if !capabilities.has_feature("login_app") {
                return Err(
                    "Este CLI no puede iniciar sesión con el login de app: hace falta una \
                     versión con ventana de inicio de sesión."
                        .into(),
                );
            }
            Some(AppCredentials::parse(
                client_id.as_deref(),
                client_secret.as_deref(),
            )?)
        }
    };
    let logged_in = match &credentials {
        Some(credentials) => {
            // The session is about to be another: nothing goes ahead on what
            // was trusted of the one there was, during the login nor after it.
            cli::forget_session_trust();
            let env = credentials.env();
            let result = cli::run_login_app(&app, &path, &service.login_args(), &env)
                .await
                .and_then(|exit| app_login_result(&exit, credentials))
                .map_err(|error| credentials.redact(&error));
            cli::forget_session_trust();
            result
        }
        None => {
            let (jsessionid, validationkey) =
                login_cookies(&app, service, quiet.unwrap_or(false)).await?;
            let env = [
                ("O2CLOUD_JSESSIONID", jsessionid.as_str()),
                ("O2CLOUD_VALIDATIONKEY", validationkey.as_str()),
            ];
            cli::forget_session_trust();
            let result = cli::run_with_env(&app, &path, &service.login_args(), &env)
                .await
                .and_then(|exit| login_result(&exit));
            cli::forget_session_trust();
            result
        }
    };
    if let Err(error) = logged_in {
        return Err(login_error_for(method, service, error));
    }
    cli::note_session_active();
    state.forget_listings();
    let mut status = fetch_session_status(&app, &path).await?;
    apply_capabilities(&mut status, &capabilities);
    if status.logged_in
        && resume_queue.unwrap_or(true)
        && state
            .queue
            .view()
            .paused
            .is_some_and(crate::queue::Paused::ends_on_login)
    {
        state.queue.resume(&app);
    }
    #[cfg(target_os = "ios")]
    crate::ios_backup::look_again();
    Ok(status)
}

/// What `login --json` ended with. Its error is the login's own (the
/// cookies weren't taken), not the end of the session there was: one that
/// renews itself still does, so it isn't noted as ended
/// (`CliError::message_for_login`).
fn login_result(exit: &cli::CliExit) -> Result<(), String> {
    match cli::envelope_of::<Item, serde_json::Value>(exit)?.error {
        Some(error) => Err(error.message_for_login()),
        None => Ok(()),
    }
}

/// `login_result` for the app login, with the client secret taken out of
/// any error the CLI may have echoed, and the CLI's own window failures
/// said as such instead of as refused credentials.
fn app_login_result(exit: &cli::CliExit, credentials: &AppCredentials) -> Result<(), String> {
    let envelope = cli::envelope_of::<Item, serde_json::Value>(exit)?;
    let error = match envelope.error {
        None => return Ok(()),
        Some(error)
            if error.code == "auth_failed" && error.message.contains("Login cancelled by user") =>
        {
            "Se ha cancelado el inicio de sesión.".to_string()
        }
        Some(error) if error.code == "login_window" => format!(
            "No se ha podido abrir la ventana de inicio de sesión de app: {}",
            error.message
        ),
        Some(error) => error.message_for_login(),
    };
    Err(credentials.redact(&error))
}

/// The service the front asks to log in to, if this CLI can.
fn login_service(asked: Option<&str>, services: &[Service]) -> Result<Service, String> {
    let service = match asked {
        None => Service::O2,
        Some(id) => {
            Service::from_id(id).ok_or_else(|| format!("La app no conoce el servicio «{id}»."))?
        }
    };
    if services.contains(&service) {
        Ok(service)
    } else {
        Err(format!(
            "Este CLI no puede iniciar sesión en {}: hace falta la versión {} o posterior.",
            service.name(),
            cli::MIN_VERSION
        ))
    }
}

/// Why `login` failed, as the app says it. The service rejecting the cookies
/// is an `auth_failed` from the CLI (and, should it announce its own login
/// window instead, the runner stops it: that window crashes on macOS); both
/// come here as `SESSION_EXPIRED`, which for a login means the cookies
/// didn't work.
fn login_error(service: Service, error: String) -> String {
    if error == SESSION_EXPIRED {
        format!(
            "{} no ha aceptado el inicio de sesión. Vuelve a intentarlo.",
            service.name()
        )
    } else {
        error
    }
}

/// Why the app login failed, as the app says it. A refused login is an
/// `auth_failed` (or the token exchange's own fault) from the CLI; the
/// message names the fields to check and never the credentials themselves.
fn app_login_error(service: Service, error: String) -> String {
    if error == SESSION_EXPIRED {
        format!(
            "{} no ha aceptado el inicio de sesión de app. Revisa el client id y el \
             client secret y vuelve a intentarlo.",
            service.name()
        )
    } else {
        error
    }
}

fn login_error_for(method: LoginMethod, service: Service, error: String) -> String {
    match method {
        LoginMethod::Web => login_error(service, error),
        LoginMethod::App => app_login_error(service, error),
    }
}

/// The app's own login window. The CLI's winit login window crashed on macOS
/// when it lost key while the OAuth page was open (seen on macOS 27; fixed in
/// CLI 2.6.0), which made clicking outside it end the login; this one is a
/// Tauri window.
const LOGIN_WINDOW: &str = "o2cloud-login";

/// The login window's size (logical points), what the service's page needs.
const LOGIN_SIZE: (f64, f64) = (480.0, 700.0);

/// A rectangle on the desktop, in logical points (a screen left of the main
/// one has negative x).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Where a window of `size` goes to be centred over `parent`, kept inside
/// `screen` (the parent's) when it is known: the top left corner.
fn centred_over(parent: Area, screen: Option<Area>, size: (f64, f64)) -> (f64, f64) {
    let (width, height) = size;
    let mut x = parent.x + (parent.width - width) / 2.0;
    let mut y = parent.y + (parent.height - height) / 2.0;
    if let Some(screen) = screen {
        // A screen smaller than the window: its top left corner.
        x = x.min(screen.x + screen.width - width).max(screen.x);
        y = y.min(screen.y + screen.height - height).max(screen.y);
    }
    (x, y)
}

/// The login window's place over the app window `main` (see `centred_over`),
/// or None if the window can't tell where it is.
fn login_position(main: &tauri::WebviewWindow) -> Option<(f64, f64)> {
    // Each converted with its own scale: the window's and its screen's.
    let scale = main.scale_factor().ok()?;
    let at = main.outer_position().ok()?.to_logical::<f64>(scale);
    let size = main.outer_size().ok()?.to_logical::<f64>(scale);
    let parent = Area {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
    };
    let screen = main.current_monitor().ok().flatten().map(|monitor| {
        let scale = monitor.scale_factor();
        let at = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        Area {
            x: at.x,
            y: at.y,
            width: size.width,
            height: size.height,
        }
    });
    Some(centred_over(parent, screen, LOGIN_SIZE))
}

fn login_device_id() -> String {
    format!("web-{}", uuid::Uuid::new_v4().simple())
}

/// Open `service`'s login page and wait until it has stored the session
/// cookies. The redirect at the end of OAuth sets `JSESSIONID` and
/// `validationKey` on the service's host; the CLI validates and saves them,
/// so its private API handling stays in one place.
#[cfg(not(target_os = "ios"))]
async fn login_cookies(
    app: &AppHandle,
    service: Service,
    _quiet: bool,
) -> Result<(String, String), String> {
    let device_id = login_device_id();
    let url = tauri::Url::parse(&service.authorize_url(&device_id)).map_err(|e| e.to_string())?;

    if let Some(existing) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = existing.destroy();
    }
    let mut builder = WebviewWindowBuilder::new(app, LOGIN_WINDOW, WebviewUrl::External(url))
        // The service's own login page: the title names it, not the app.
        .title(format!("Iniciar sesión en {}", service.name()))
        .inner_size(LOGIN_SIZE.0, LOGIN_SIZE.1)
        .incognito(true);
    // Keep the login window above the app window: clicking the app while the
    // login is open must not hide it behind the main window. And over it, on
    // its screen: `center()` puts it in the middle of the main screen, and
    // where each screen has its own Spaces a child window on another screen
    // than its parent isn't drawn at all (it opened unseen with Cúmulo on a
    // second screen).
    if let Some(main) = app.get_webview_window("main") {
        builder = match login_position(&main) {
            Some((x, y)) => builder.position(x, y),
            None => builder.center(),
        };
        builder = builder.parent(&main).map_err(|e| e.to_string())?;
    } else {
        builder = builder.center();
    }
    let window = builder
        .build()
        .map_err(|e| format!("No se pudo abrir la ventana de inicio de sesión: {e}"))?;
    // In front and with the keyboard, for the phone number: the app itself
    // may be behind other windows (it asks for a login as it starts).
    let _ = window.set_focus();

    let result = wait_for_cookies(app, &window, service).await;
    if let Some(window) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = window.destroy();
    }
    result
}

/// iOS: in a web view that remembers Telefónica's sign-in (`ios_login`).
#[cfg(target_os = "ios")]
async fn login_cookies(
    app: &AppHandle,
    service: Service,
    quiet: bool,
) -> Result<(String, String), String> {
    crate::ios_login::cookies(app, service, quiet).await
}

/// The session cookie `name` of `service`'s host (see `Service::cookie`).
fn cloud_cookie(
    service: Service,
    cookies: &[tauri::webview::Cookie<'static>],
    name: &str,
) -> Option<String> {
    service.cookie(
        cookies
            .iter()
            .map(|cookie| (cookie.name(), cookie.domain(), cookie.value())),
        name,
    )
}

async fn wait_for_cookies(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
    service: Service,
) -> Result<(String, String), String> {
    let mut error_page_polls = 0;
    loop {
        if app.get_webview_window(LOGIN_WINDOW).is_none() {
            return Err("Has cerrado la ventana de inicio de sesión.".into());
        }

        let cookie_window = window.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(cookie_window.cookies().map_err(|e| e.to_string()));
        })
        .map_err(|e| e.to_string())?;
        let cookies = rx.await.map_err(|_| {
            "La ventana de inicio de sesión se cerró inesperadamente.".to_string()
        })??;

        if let (Some(jsessionid), Some(validationkey)) = (
            cloud_cookie(service, &cookies, "JSESSIONID"),
            cloud_cookie(service, &cookies, "validationKey"),
        ) {
            return Ok((jsessionid, validationkey));
        }

        // A rejected login lands on the OAuth error page and never sets the
        // cookies. Give the cookie store a few polls first: a successful
        // login can also pass through this page on its way to the website.
        let on_error_page = window
            .url()
            .map(|url| url.as_str().starts_with(service.login_error_url()))
            .unwrap_or(false);
        if on_error_page {
            error_page_polls += 1;
            if error_page_polls >= 8 {
                return Err(format!(
                    "{} ha rechazado el inicio de sesión. Inténtalo de nuevo.",
                    service.name()
                ));
            }
        } else {
            error_page_polls = 0;
        }

        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

#[tauri::command]
pub async fn logout(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    // No `status` to keep the session alive meanwhile (`keep_alive`).
    let _change = state.session_watch.change();
    let path = state.cli.path_or_err()?;
    let args = ["logout".to_string(), "--json".to_string()];
    cli::forget_session_trust();
    let logged_out = cli::run_envelope_ok::<Item, serde_json::Value>(&app, &path, &args).await;
    cli::forget_session_trust();
    logged_out?;
    // Else the next login would come by itself, for the same account.
    #[cfg(target_os = "ios")]
    crate::ios_login::forget();
    state.session_watch.forget();
    state.forget_listings();
    state.song_notes.clear();
    // A queue paused because the CLI couldn't read the session goes on:
    // with none now, its next job waits for a login instead.
    if state
        .queue
        .view()
        .paused
        .is_some_and(crate::queue::Paused::ends_on_logout)
    {
        state.queue.resume(&app);
    }
    Ok(())
}

/// Face recognition, which groups the photos by person (Personas): whether
/// it is on, as `o2cloud faces --json` says (CLI 2.3).
#[tauri::command]
pub async fn get_faces(app: AppHandle, state: State<'_, AppState>) -> Result<FacesState, String> {
    let path = state.cli.path_or_err()?;
    run_faces(&app, &path, faces_args(None, false)?).await
}

/// Turn face recognition on or off. Off deletes, in the service, the people
/// it found and the names given to them, so the front asks first and says
/// so with `confirmed`: without it nothing is run.
#[tauri::command]
pub async fn set_faces(
    app: AppHandle,
    state: State<'_, AppState>,
    on: bool,
    confirmed: Option<bool>,
    service: Service,
) -> Result<FacesState, String> {
    let args = faces_args(Some(on), confirmed.unwrap_or(false))?;
    let path = state.cli.path_or_err()?;
    let faces = for_window_service(&state, service, run_faces(&app, &path, args)).await?;
    // Personas lists other people now (none, once off).
    state.listings.clear();
    Ok(faces)
}

/// `faces` (`None`), `faces on` or `faces off`. The CLI asks before turning
/// it off, and without a terminal refuses unless `-y` says the user agreed:
/// the app passes `-y` only when the user did, in its own confirmation.
fn faces_args(change: Option<bool>, confirmed: bool) -> Result<Vec<String>, String> {
    let args: &[&str] = match change {
        None => &["faces", "--json"],
        Some(true) => &["faces", "on", "--json"],
        Some(false) if confirmed => &["faces", "off", "-y", "--json"],
        Some(false) => {
            return Err(
                "Desactivar el reconocimiento de caras borra las personas que encontró \
                        y sus nombres: la app tiene que preguntarlo antes."
                    .into(),
            );
        }
    };
    Ok(args.iter().map(|a| a.to_string()).collect())
}

async fn run_faces(app: &AppHandle, path: &Path, args: Vec<String>) -> Result<FacesState, String> {
    let envelope: Envelope<serde_json::Value, FacesState> =
        cli::run_envelope_ok(app, path, &args).await?;
    Ok(envelope.summary)
}

/// List a folder, by ID or else by path. Unless `fresh`, a recent listing
/// of the same folder is reused (see `ListingCache`).
async fn fetch_listing(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: Option<u64>,
    path: Option<&str>,
    fresh: bool,
) -> Result<CachedListing, String> {
    let mut args = vec!["ls".to_string(), "--json".to_string()];
    let key = if let Some(id) = folder_id {
        args.push(crate::target::folder(id));
        format!("id:{id}")
    } else {
        let path = normalize_path(path.unwrap_or("/"));
        if path != "/" {
            args.push(path.clone());
        }
        format!("path:{path}")
    };

    let state = app.state::<AppState>();
    if !fresh
        && let Some(service) = state.work_service()
        && let Some(listing) = state.listings.get(&key, service)
    {
        return Ok(listing);
    }
    // With an expired session `ls` opens the CLI's own login window, which
    // crashes on macOS. Refuse before spawning it; the frontend then asks for
    // a new login with the app's window.
    ensure_session(app, cli_path).await?;
    let service = state.work_service();
    let started = state.listings.changes();
    let listing = run_ls(app, cli_path, &args).await?;
    keep_listing(&state, folder_id, key, &listing, service, started);
    Ok(CachedListing {
        listing,
        stale: false,
    })
}

/// Keep `listing` (of the folder `folder_id`, if listed by ID: by its path
/// too, `ListingCache::put_folder`), made with a session of `service`,
/// unless the session has changed service since: a listing on its way when
/// the other account logged in isn't kept as this one's. Nor is it kept as
/// fresh if the account changed while it was listed (`started`, the
/// changes there were when it was asked for: `ListingCache::keep`): it may
/// say what was before.
fn keep_listing(
    state: &AppState,
    folder_id: Option<u64>,
    key: String,
    listing: &LsResponse,
    service: Option<Service>,
    started: u64,
) {
    if let Some(service) = service
        && state.service() == Some(service)
    {
        state
            .listings
            .keep(folder_id, key, listing.clone(), service, started);
    }
}

/// Run `ls` with `args` (`--json` among them) and read what it listed as
/// the app keeps a listing.
async fn run_ls(app: &AppHandle, cli_path: &Path, args: &[String]) -> Result<LsResponse, String> {
    let envelope: Envelope<ListedItem, ListingSummary> =
        cli::run_envelope_ok(app, cli_path, args).await?;
    Ok(LsResponse::from_envelope(envelope))
}

/// `cli::run_envelope_ok` for an account-wide read (`labels`, `media
/// <kind>`): answered from what the same read printed less than
/// `cache::READ_TTL` ago, in the same service's account. What comes back
/// is kept only if the session is still that service's, and nothing
/// changed in the account meanwhile.
async fn read_kept<I, S>(
    app: &AppHandle,
    cli_path: &Path,
    args: &[String],
) -> Result<Envelope<I, S>, String>
where
    I: serde::de::DeserializeOwned,
    S: serde::de::DeserializeOwned + Default,
{
    let state = app.state::<AppState>();
    let Some(service) = state.work_service() else {
        return cli::run_envelope_ok(app, cli_path, args).await;
    };
    let started = match state.listings.read(service, args) {
        Ok(stdout) => return crate::cli_schema::parse_envelope(&stdout),
        Err(started) => started,
    };
    let exit = cli::run_exit(app, cli_path, args).await?;
    let envelope = cli::envelope_of::<I, S>(&exit)?.into_result()?;
    if state.service() == Some(service) {
        state
            .listings
            .keep_read(service, args, exit.output.stdout, started);
    }
    Ok(envelope)
}

/// How long a library sync is reused before checking O2 for new snapshots.
const LIBRARY_SYNC_TTL_MS: i64 = 120_000;
/// The whole-account listing takes 5.6 s the first time and 0.3 s after that
/// with CLI 0.12 on a 46k-file account.
const ALL_FILES_TTL: Duration = Duration::from_secs(300);
/// A folder view must not wait forever if the CLI or its pipes hang.
const LISTING_TIMEOUT: Duration = Duration::from_secs(90);
/// Said when the whole account's listing takes longer than that.
const ACCOUNT_TIMEOUT: &str = "O2 está tardando demasiado en listar la cuenta. Vuelve a intentarlo.";
/// After this many own snapshots, publish a full one and drop the deltas.
const SNAPSHOT_COMPACT_AFTER: usize = 8;
/// Leave this much free beyond the original's size when Photos must download it.
const PHOTOS_FREE_SPACE_MARGIN: u64 = 128 * 1024 * 1024;

/// iOS makes room for what the user asks for, emptying what it can get
/// again: what is free now isn't what fits.
#[cfg(target_os = "ios")]
fn free_disk_space(_path: &Path) -> Option<u64> {
    crate::ios_app::free_space()
}

#[cfg(all(unix, not(target_os = "ios")))]
fn free_disk_space(path: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } == 0 {
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    } else {
        None
    }
}

#[cfg(not(unix))]
fn free_disk_space(_path: &Path) -> Option<u64> {
    None
}

/// Whether the copies of Photos items of these `sizes`, which go up at the
/// same time, fit on the disk together, each with its margin (`PhotosRun`
/// checks its own alone).
pub(crate) fn photos_fit(app: &AppHandle, sizes: impl Iterator<Item = u64>) -> bool {
    let free = transfer::app_cache_dir(app)
        .ok()
        .and_then(|dir| free_disk_space(&dir));
    copies_fit(free, sizes)
}

fn copies_fit(free: Option<u64>, sizes: impl Iterator<Item = u64>) -> bool {
    let needed = sizes.fold(0u64, |sum, size| {
        sum.saturating_add(size).saturating_add(PHOTOS_FREE_SPACE_MARGIN)
    });
    free.is_none_or(|free| free >= needed)
}

async fn fetch_all_files(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    fresh: bool,
) -> Result<Vec<RemoteFile>, String> {
    if !fresh
        && let Some(files) = state
            .all_files
            .read()
            .unwrap()
            .fresh(state.work_service(), ALL_FILES_TTL)
    {
        return Ok(files);
    }
    let args = vec!["ls".to_string(), "-a".to_string(), "--json".to_string()];
    // Same as `fetch_listing`: never let `ls` open the CLI login window.
    ensure_session(app, cli_path).await?;
    let service = state.work_service();
    let started = state.listings.changes();
    let files: Vec<RemoteFile> = run_ls(app, cli_path, &args)
        .await?
        .files
        .into_iter()
        .filter(is_account_file)
        .collect();
    // Not if the session changed service meanwhile: it is the other's. Nor
    // if the account changed (`ListingCache::changes`): it may list what
    // was before. Looked at with the lock held: what changes the account
    // counts it first and forgets these files after, so none slips in.
    let mut kept = state.all_files.write().unwrap();
    if service.is_some() && state.service() == service && state.listings.changes() == started {
        *kept = AllFilesCache {
            at: Some(Instant::now()),
            files: files.clone(),
            service,
        };
    }
    drop(kept);
    Ok(files)
}

/// A file of the account's own, not of this app's upload library.
fn is_account_file(file: &RemoteFile) -> bool {
    let path = file.path.as_deref().unwrap_or("");
    !library::is_internal_path(path) && !library::is_internal_name(&file.name)
}

/// Whether the library was synced lately, and is `service`'s (if said).
fn library_is_fresh(state: &AppState, service: Option<Service>) -> bool {
    let library = state.library.read().unwrap();
    service.is_none_or(|service| library.is_for(service, state.phone().as_deref()))
        && !library.pending_snapshot()
        && library
            .last_sync()
            .is_some_and(|last| library::now_ms() - last < LIBRARY_SYNC_TTL_MS)
}

/// Whether the upload library is `service`'s (the account the work running
/// now is for): what it says of a file is only that account's.
fn library_is_for(state: &AppState, service: Option<Service>) -> bool {
    service.is_none_or(|service| {
        state
            .library
            .read()
            .unwrap()
            .is_for(service, state.phone().as_deref())
    })
}

/// Sync the upload library with its snapshots in the account, for the work
/// running now (a job's account, else the session's). Under the library
/// lock, for the service whose library it is, every CLI run saying so: a
/// session of the other service is refused, never merged into this one.
/// Work for another service than the library's (the session changed under
/// it, and the library follows once this ends) stops here.
///
/// A snapshot that couldn't be downloaded doesn't fail it: the rest is
/// merged, the error is what it returns, and the next call syncs again.
async fn ensure_library_synced(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    force: bool,
) -> Result<Option<String>, String> {
    let service = state.work_service();
    if !force && library_is_fresh(state, service) {
        return Ok(None);
    }
    let _guard = state.library_sync_lock.lock().await;
    let library = state.library.read().unwrap().service();
    if service.is_some_and(|service| service != library) {
        // Not this work's library (yet: it follows the session once the
        // sync holding the lock ends). Nothing of it is used.
        return Err(OTHER_SERVICE_NOW.into());
    }
    if !force && library_is_fresh(state, service) {
        return Ok(None);
    }
    cli::for_service(library, sync_library_inner(app, state, cli_path))
        .await
        .0
}

/// The sync itself. What it returns when it went through is why a snapshot
/// couldn't be downloaded, if one couldn't.
async fn sync_library_inner(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
) -> Result<Option<String>, String> {
    let folder_id = library::ensure_folder(app, cli_path).await?;
    let remote_files = library::list_snapshots(app, cli_path, folder_id).await?;
    let known = state.library.read().unwrap().snapshots().clone();
    let mut downloaded = Vec::new();
    let mut failed = None;

    for file in &remote_files {
        let size = file.size.unwrap_or(0);
        if known
            .get(&file.name)
            .is_some_and(|state| state.id == file.id && state.size == size)
        {
            continue;
        }
        match library::download_snapshot(app, cli_path, file).await {
            Ok(Some(snapshot)) => downloaded.push((
                file.name.clone(),
                library::SnapshotState { id: file.id, size },
                snapshot,
            )),
            // A corrupt snapshot must not stop the rest of the library
            // from loading.
            Ok(None) => {}
            // An ended session stops the sync, as it does its other steps.
            Err(error) if error == SESSION_EXPIRED => return Err(error),
            // One that can't be had just now doesn't stop the rest either,
            // but the sync isn't done without it.
            Err(error) => {
                failed.get_or_insert(error);
            }
        }
    }

    {
        let mut library = state.library.write().unwrap();
        let remote_names: HashSet<String> =
            remote_files.iter().map(|file| file.name.clone()).collect();
        merge_synced(&mut library, downloaded, &remote_names, folder_id, failed.is_none());
        library.save()?;
    }

    if state.library.read().unwrap().pending_snapshot() {
        upload_own_snapshot(app, state, cli_path, folder_id, false).await?;
    }
    Ok(failed)
}

/// Take into `library` what a sync found: the snapshots it `downloaded`,
/// and of those the library knew, only the ones still in the account
/// (`remote_names`). The sync counts as done if it is `complete`; with a
/// snapshot that couldn't be downloaded it doesn't, so the next one asks for
/// it again rather than take the library as fresh without it.
fn merge_synced(
    library: &mut UploadLibrary,
    downloaded: Vec<(String, library::SnapshotState, library::LibrarySnapshot)>,
    remote_names: &HashSet<String>,
    folder_id: u64,
    complete: bool,
) {
    for (name, snapshot_state, snapshot) in downloaded {
        library.merge_snapshot(snapshot);
        library.remember_snapshot(name, snapshot_state);
    }
    // Snapshots removed by compaction (or from another device) must not
    // stay in the local bookkeeping forever.
    let stale: Vec<String> = library
        .snapshots()
        .keys()
        .filter(|name| !remote_names.contains(*name))
        .cloned()
        .collect();
    for name in stale {
        library.forget_snapshot(&name);
    }
    library.set_folder_id(folder_id);
    if complete {
        library.mark_synced();
    }
}

/// Publish a snapshot of this device's part of the library: of the uploads
/// recorded since its last one alone (a delta) when they are all there is
/// to publish and it needn't be `whole`; else of all of it, and its older
/// snapshots go. If a previous snapshot failed, a delta would leave the
/// earlier entries unpublished.
async fn upload_own_snapshot(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    folder_id: u64,
    whole: bool,
) -> Result<(), String> {
    // `waiting` uploads are in either: those recorded while it goes up
    // aren't, and stay for the next one.
    let (full, delta, waiting, device_id) = {
        let library = state.library.read().unwrap();
        let (delta, waiting) = library.unpublished();
        (
            library.own_snapshot(),
            delta.filter(|_| !whole),
            waiting,
            library.device_id().to_string(),
        )
    };
    let is_delta = delta.is_some();
    let mut snapshot = delta.unwrap_or_else(|| full.clone());
    if snapshot.entries.is_empty() && snapshot.photos_ids.is_empty() {
        let mut library = state.library.write().unwrap();
        library.set_folder_id(folder_id);
        library.mark_snapshot_done(waiting, !is_delta);
        library.save()?;
        return Ok(());
    }

    // One listing decides both whether the deltas need compacting and which
    // old snapshots to delete if they do.
    let remote_files = library::list_snapshots(app, cli_path, folder_id)
        .await
        .unwrap_or_default();
    let own = library::own_snapshot_files(&remote_files, &device_id);
    let compact = !is_delta || own.len() >= SNAPSHOT_COMPACT_AFTER;
    if compact {
        snapshot = full;
    }

    let (name, reported_id, size) =
        match library::upload_snapshot(app, cli_path, folder_id, &snapshot).await {
            Ok(uploaded) => uploaded,
            Err(error) => {
                let mut library = state.library.write().unwrap();
                library.mark_snapshot_pending();
                let _ = library.save();
                return Err(error);
            }
        };

    let old: Vec<(u64, String)> = if compact {
        own.iter()
            .map(|file| (file.id, file.name.clone()))
            .collect()
    } else {
        Vec::new()
    };
    for (id, _) in &old {
        if *id != reported_id.unwrap_or(0) {
            let _ = library::delete_snapshot(app, cli_path, *id).await;
        }
    }

    let saved = {
        let mut library = state.library.write().unwrap();
        record_uploaded_snapshot(
            &mut library,
            folder_id,
            name,
            reported_id,
            size,
            &old,
            waiting,
            compact,
        );
        library.save()
    };
    if compact {
        // The old snapshots are already in O2's trash (`rm` above), and the
        // new snapshot and the local book are saved: delete them for good,
        // best-effort. Anything left there waits for the next compaction.
        purge_own_trashed_snapshots(app, cli_path, &device_id, reported_id).await;
    }
    saved
}

/// Record in `library` a snapshot that just went up: remember it, forget the
/// own snapshots it replaces (when compacting) and mark what waited as
/// published.
#[allow(clippy::too_many_arguments)]
fn record_uploaded_snapshot(
    library: &mut UploadLibrary,
    folder_id: u64,
    name: String,
    reported_id: Option<u64>,
    size: u64,
    old: &[(u64, String)],
    waiting: usize,
    compact: bool,
) {
    library.set_folder_id(folder_id);
    library.remember_snapshot(
        name,
        library::SnapshotState {
            id: reported_id.unwrap_or(0),
            size,
        },
    );
    for (_, old_name) in old {
        library.forget_snapshot(old_name);
    }
    library.mark_snapshot_done(waiting, compact);
}

/// Record `uploads` in the library of `service` (the account the files
/// went to: the job's, whatever the session is by then), and publish their
/// snapshot once the upload has returned (`publish_library_uploads`); a
/// failure is told to the page as `library-warning`.
///
/// They are added and saved here, before anything is waited for: a long
/// library task (a sync, a reconcile, indexing manifests) holds the lock
/// for minutes, and every upload that ended meanwhile would be lost by
/// quitting then. Only publishing the snapshot waits its turn.
fn record_library_in_background(
    app: &AppHandle,
    cli_path: &Path,
    uploads: Vec<NewUpload>,
    photos_ids: Vec<u64>,
    service: Service,
    phone: Option<String>,
) {
    if uploads.is_empty() && photos_ids.is_empty() {
        return;
    }
    let warn = |app: &AppHandle, error: String| {
        let _ = app.emit(
            "library-warning",
            format!(
                "Los archivos se han subido, pero no se ha podido actualizar la biblioteca: {error}"
            ),
        );
    };
    // The write guard keeps this apart from `use_library_of`'s swap, and
    // `add_uploads_for` puts them in the library of the job's service
    // whichever is current.
    let added = {
        let state = app.state::<AppState>();
        let mut library = state.library.write().unwrap();
        add_uploads_for(&mut library, service, phone.as_deref(), uploads, photos_ids, || {
            UploadLibrary::load_for(app, service, phone.as_deref())
        })
    };
    match added {
        Ok(true) => {}
        // In its own library's file, for that library's next sync.
        Ok(false) => return,
        Err(error) => {
            warn(app, error);
            return;
        }
    }
    let app = app.clone();
    let cli_path = cli_path.to_path_buf();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let (published, other_service) = cli::for_service(
            service,
            publish_library_uploads(&app, &state, &cli_path, service, phone.as_deref()),
        )
        .await;
        // The session changed service before the snapshot went up: it goes
        // with that library's next sync (`pending_snapshot`), not a warning.
        if let Err(error) = published
            && !other_service
        {
            warn(&app, error);
        }
    });
}

/// Add `uploads`, to `service`'s account, to that service's library: the
/// `current` one if it is that service's, else the one `other` loads (from
/// its own file), whose snapshot is then left for its next sync to publish
/// (with a session of that service). Never into another service's library.
/// Whether they went into `current`.
fn add_uploads_for(
    current: &mut UploadLibrary,
    service: Service,
    phone: Option<&str>,
    uploads: Vec<NewUpload>,
    photos_ids: Vec<u64>,
    other: impl FnOnce() -> UploadLibrary,
) -> Result<bool, String> {
    if current.is_for(service, phone) {
        current.add_uploads(uploads);
        current.add_photos_ids(photos_ids);
        current.save()?;
        return Ok(true);
    }
    let mut library = other();
    library.add_uploads(uploads);
    library.add_photos_ids(photos_ids);
    library.mark_snapshot_pending();
    library.save()?;
    Ok(false)
}

/// Publish the snapshot of the uploads `record_library_in_background` added
/// to the library of `service`, which was the current one then.
async fn publish_library_uploads(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    service: Service,
    phone: Option<&str>,
) -> Result<(), String> {
    // One snapshot writer at a time, in the order they came: another sync
    // must not delete the file this upload is about to remember.
    let _guard = state.library_sync_lock.lock().await;
    // The library changed service while this waited for the lock: the
    // entries are saved in their own file; leave its snapshot for its next
    // sync rather than publish it into this account.
    if !state.library.read().unwrap().is_for(service, phone) {
        let mut library = UploadLibrary::load_for(app, service, phone);
        library.mark_snapshot_pending();
        library.save()?;
        return Ok(());
    }
    // Gone up already, with the snapshot of whoever had the lock before
    // (another recording, or a sync): it took all that waited.
    if !state.library.read().unwrap().pending_snapshot() {
        return Ok(());
    }
    let folder_id = {
        let library = state.library.read().unwrap();
        library.folder_id()
    };
    let folder_id = match folder_id {
        Some(folder_id) => folder_id,
        None => library::ensure_folder(app, cli_path).await?,
    };
    upload_own_snapshot(app, state, cli_path, folder_id, false).await
}

struct RemoteIndex {
    ids: HashSet<u64>,
    paths: HashSet<String>,
    sizes: HashSet<u64>,
    by_name_size: HashMap<(String, u64), Vec<RemoteFile>>,
}

impl RemoteIndex {
    fn new(files: &[RemoteFile]) -> Self {
        let mut index = Self {
            ids: HashSet::new(),
            paths: HashSet::new(),
            sizes: HashSet::new(),
            by_name_size: HashMap::new(),
        };
        for file in files {
            let size = file.size.unwrap_or(0);
            index.ids.insert(file.id);
            if let Some(path) = &file.path {
                index.paths.insert(path.clone());
            }
            index.sizes.insert(size);
            index
                .by_name_size
                .entry((file.name.clone(), size))
                .or_default()
                .push(file.clone());
        }
        index.add_whole_files(files);
        index
    }

    /// A file stored in parts is in the account's listing only as its
    /// parts. Index it whole too (`transfer::whole_files`): otherwise a
    /// 6.5 GB video in two parts looks not uploaded.
    fn add_whole_files(&mut self, files: &[RemoteFile]) {
        for file in transfer::whole_files(files) {
            let size = file.size.unwrap_or(0);
            self.paths.extend(file.path.clone());
            self.sizes.insert(size);
            self.by_name_size
                .entry((file.name.clone(), size))
                .or_default()
                .push(file);
        }
    }

    fn has_size(&self, size: u64) -> bool {
        self.sizes.contains(&size)
    }
}

fn push_copy(copies: &mut Vec<library::LibraryCopyView>, copy: library::LibraryCopyView) {
    let duplicate = copies
        .iter()
        .any(|existing| match (existing.remote_id, copy.remote_id) {
            (Some(left), Some(right)) => left == right,
            _ => {
                existing.folder_path == copy.folder_path && existing.remote_name == copy.remote_name
            }
        });
    if !duplicate {
        copies.push(copy);
    }
}

fn copies_from_index(index: &RemoteIndex, name: &str, size: u64) -> Vec<library::LibraryCopyView> {
    let mut copies = Vec::new();
    if let Some(files) = index.by_name_size.get(&(name.to_string(), size)) {
        for file in files {
            if let Some(copy) = library::LibraryCopyView::from_remote_file(file) {
                push_copy(&mut copies, copy);
            }
        }
    }
    copies
}

/// Drop from the library the copies `index` (the account's files) no
/// longer has. Only with the files of the library's own service: `index`
/// must have been listed for it (`cli::for_service`), and the library still
/// be that service's.
fn prune_library(state: &AppState, index: &RemoteIndex) -> Result<(), String> {
    let mut library = state.library.write().unwrap();
    if cli::run_service() != Some(library.service())
        || !library.is_for(library.service(), state.phone().as_deref())
    {
        return Err(session_of_another_service());
    }
    if library.prune_missing(&index.ids, &index.paths) {
        library.save()?;
    }
    Ok(())
}

#[derive(Serialize)]
pub struct PhotoLibraryMatch {
    pub asset_id: String,
    pub sha256: Option<String>,
    pub copies: Vec<library::LibraryCopyView>,
    pub in_target: bool,
}

#[derive(Serialize)]
pub struct PathCheck {
    pub path: String,
    pub sha256: Option<String>,
    pub copies: Vec<library::LibraryCopyView>,
    pub in_target: bool,
    pub is_file: bool,
}

#[tauri::command]
pub fn library_status(state: State<'_, AppState>) -> library::LibraryStats {
    state.library.read().unwrap().stats()
}

#[tauri::command]
pub async fn library_sync(
    app: AppHandle,
    state: State<'_, AppState>,
    force: Option<bool>,
) -> Result<library::LibraryStats, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    for_library_service(&state, async {
        // Asked for by the user (or the Photos view): told if it's not whole.
        if let Some(error) =
            ensure_library_synced(&app, &state, &cli_path, force.unwrap_or(false)).await?
        {
            return Err(format!(
                "No se ha podido descargar parte de la biblioteca de subidas: {error}"
            ));
        }
        Ok(state.library.read().unwrap().stats())
    })
    .await
}

/// Drop from the library the copies its account no longer has, and publish
/// that. The account's files are listed for the library's service, so they
/// are never the other service's, and the library is pruned under its lock,
/// so it can't become the other's in between.
#[tauri::command]
pub async fn library_reconcile(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<library::LibraryStats, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    for_library_service(&state, async {
        ensure_library_synced(&app, &state, &cli_path, true).await?;
        let files = fetch_all_files(&app, &state, &cli_path, true).await?;
        let index = RemoteIndex::new(&files);
        let _guard = state.library_sync_lock.lock().await;
        if !library_is_for(&state, cli::run_service()) {
            return Err(session_of_another_service());
        }
        prune_library(&state, &index)?;
        // Publish the cleaned state so other devices don't keep merging
        // copies that no longer exist.
        let folder_id = {
            let library = state.library.read().unwrap();
            library.folder_id()
        };
        if let Some(folder_id) = folder_id {
            upload_own_snapshot(&app, &state, &cli_path, folder_id, true).await?;
        }
        Ok(state.library.read().unwrap().stats())
    })
    .await
}

/// Forget this device's library: delete its snapshots from O2 and clear the
/// local hashes. Snapshots from other devices stay and are merged again on
/// the next sync.
#[tauri::command]
pub async fn library_forget(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<library::LibraryStats, String> {
    let cli_path = state.cli.path_or_err()?;
    let _guard = state.library_sync_lock.lock().await;
    let (folder_id, device_id) = {
        let library = state.library.read().unwrap();
        (library.folder_id(), library.device_id().to_string())
    };

    if let Some(folder_id) = folder_id {
        // Its snapshots, in its own service's account.
        for_library_service(&state, async {
            ensure_session(&app, &cli_path).await?;
            let remote = library::list_snapshots(&app, &cli_path, folder_id).await?;
            let own = library::own_snapshot_files(&remote, &device_id);
            let had_own = !own.is_empty();
            for file in own {
                library::delete_snapshot(&app, &cli_path, file.id).await?;
            }
            if had_own {
                // They went to the trash above: delete them for good too,
                // best-effort, as compaction does.
                purge_own_trashed_snapshots(&app, &cli_path, &device_id, None).await;
            }
            Ok(())
        })
        .await?;
    }

    library::clear_cached_snapshots(&app)?;
    let mut library = state.library.write().unwrap();
    library.forget();
    library.save()?;
    Ok(library.stats())
}

/// The identity fields shared by `.o2manifest.json` and `.o2split.json`.
#[derive(Deserialize)]
struct ManifestIdentity {
    name: String,
    size: u64,
    sha256: String,
}

fn manifest_identity(raw: &str) -> Option<ManifestIdentity> {
    let manifest: ManifestIdentity = serde_json::from_str(raw).ok()?;
    if manifest.name.trim().is_empty() || manifest.sha256.trim().is_empty() {
        return None;
    }
    Some(manifest)
}

/// Read `.o2manifest.json` and `.o2split.json` files and record their
/// whole-file SHA-256 in the shared library, so uploads made before the
/// library existed can match.
#[tauri::command]
pub async fn library_index_manifests(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<library::LibraryStats, String> {
    for_library_service(&state, index_manifests(&app, &state)).await
}

/// `library_index_manifests`, for the library's service (its files are
/// listed for it), under the library lock.
async fn index_manifests(
    app: &AppHandle,
    state: &AppState,
) -> Result<library::LibraryStats, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(app, &cli_path).await?;
    let _guard = state.library_sync_lock.lock().await;
    if !library_is_for(state, cli::run_service()) {
        return Err(session_of_another_service());
    }
    let files = fetch_all_files(app, state, &cli_path, true).await?;
    let cache_root = transfer::app_cache_dir(app)?.join("manifests");
    std::fs::create_dir_all(&cache_root).map_err(|error| error.to_string())?;

    let mut uploads = Vec::new();
    let mut seen = HashSet::new();
    for file in &files {
        let Some(logical_name) = file
            .name
            .strip_suffix(".o2manifest.json")
            .or_else(|| file.name.strip_suffix(".o2split.json"))
        else {
            continue;
        };
        if logical_name.is_empty() {
            continue;
        }
        let folder_path = file
            .path
            .as_deref()
            .and_then(|path| Path::new(path).parent())
            .map(|path| normalize_path(&path.to_string_lossy()))
            .unwrap_or_else(|| "/".into());
        if !seen.insert((folder_path.clone(), logical_name.to_string())) {
            continue;
        }
        if state
            .library
            .read()
            .unwrap()
            .has_copy(&folder_path, logical_name)
        {
            continue;
        }

        let destination = cache_root.join(format!("{}.json", file.id));
        let args = vec![
            "download".to_string(),
            crate::target::file(file.id),
            "-o".to_string(),
            destination.to_string_lossy().to_string(),
        ];
        if cli::run(app, &cli_path, &args).await.is_err() {
            continue;
        }
        let raw = match std::fs::read_to_string(&destination) {
            Ok(raw) => raw,
            Err(_) => continue,
        };
        let _ = std::fs::remove_file(&destination);
        let Some(manifest) = manifest_identity(&raw) else {
            continue;
        };
        uploads.push(NewUpload {
            sha256: manifest.sha256,
            size: manifest.size,
            name: manifest.name.clone(),
            captured_at: None,
            source: "manifest".into(),
            folder_id: None,
            folder_path,
            remote_id: Some(file.id),
            remote_name: manifest.name,
        });
    }

    if !uploads.is_empty() {
        {
            let mut library = state.library.write().unwrap();
            library.add_uploads(uploads);
            library.save()?;
        }
        let folder_id = {
            let library = state.library.read().unwrap();
            library.folder_id()
        };
        let folder_id = match folder_id {
            Some(folder_id) => folder_id,
            None => library::ensure_folder(app, &cli_path).await?,
        };
        upload_own_snapshot(app, state, &cli_path, folder_id, true).await?;
    }

    Ok(state.library.read().unwrap().stats())
}

#[tauri::command]
pub async fn library_match_photos(
    app: AppHandle,
    state: State<'_, AppState>,
    assets: Vec<photos::PhotoAsset>,
    folder_id: Option<u64>,
    folder_path: String,
) -> Result<Vec<PhotoLibraryMatch>, String> {
    if assets.is_empty() {
        return Ok(Vec::new());
    }
    for_library_service(
        &state,
        match_photos(&app, &state, assets, folder_id, folder_path),
    )
    .await
}

/// `library_match_photos`, for the library's service: the account's files
/// it compares with (and prunes the library by) are that service's.
async fn match_photos(
    app: &AppHandle,
    state: &AppState,
    assets: Vec<photos::PhotoAsset>,
    folder_id: Option<u64>,
    folder_path: String,
) -> Result<Vec<PhotoLibraryMatch>, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(app, &cli_path).await?;
    ensure_library_synced(app, state, &cli_path, false).await?;
    let files = fetch_all_files(app, state, &cli_path, false).await?;
    let index = RemoteIndex::new(&files);
    prune_library(state, &index)?;
    let account = same_photo::Account::new(&files);

    let target = normalize_path(&folder_path);
    let mut matches = Vec::new();
    for asset in assets {
        let mut copies = Vec::new();
        let mut sha256 = None;
        {
            let library = state.library.read().unwrap();
            for entry in library.lookup_fingerprint(&asset.name, asset.size, asset.date) {
                sha256 = Some(entry.sha256.clone());
                for copy in &entry.copies {
                    push_copy(&mut copies, library::LibraryCopyView::from_copy(copy));
                }
            }
        }
        for copy in copies_from_index(&index, &asset.name, asset.size) {
            push_copy(&mut copies, copy);
        }
        // What O2's own phone app sent, or this one with the date in its
        // name, or a renamed one.
        for file in account.same(&shot_of(&asset)) {
            if let Some(copy) = library::LibraryCopyView::from_remote_file(file) {
                push_copy(&mut copies, copy);
            }
        }
        if copies.is_empty() {
            continue;
        }
        let in_target = copies.iter().any(|copy| {
            copy.folder_path == target || folder_id.is_some_and(|id| copy.folder_id == Some(id))
        });
        matches.push(PhotoLibraryMatch {
            asset_id: asset.id,
            sha256,
            copies,
            in_target,
        });
    }
    Ok(matches)
}

/// `asset` as it is looked for in the account.
fn shot_of(asset: &photos::PhotoAsset) -> same_photo::Shot<'_> {
    same_photo::Shot {
        name: &asset.name,
        size: asset.size,
        date: asset.date,
    }
}

/// Which of `assets` the account already has, in any folder: what the
/// iPhone's automatic copy doesn't send (`ios_backup`). An edited one whose
/// other version is there counts (`Account::version`), unless it is in
/// `twins`: the phone has another item of the same moment, and either may be
/// the one that is there.
///
/// The account is listed now: what O2's app sent a minute ago counts.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub(crate) async fn photos_there(
    app: &AppHandle,
    state: &AppState,
    assets: &[photos::PhotoAsset],
    twins: &HashSet<String>,
) -> Result<HashSet<String>, String> {
    for_library_service(state, async {
        let cli_path = state.cli.path_or_err()?;
        ensure_session(app, &cli_path).await?;
        // Without it, what this app sent is still known by its name.
        let _ = ensure_library_synced(app, state, &cli_path, false).await;
        let files = fetch_all_files(app, state, &cli_path, true).await?;
        prune_library(state, &RemoteIndex::new(&files))?;
        let account = same_photo::Account::new(&files);
        let library = state.library.read().unwrap();
        Ok(assets
            .iter()
            .filter(|asset| {
                let shot = shot_of(asset);
                library
                    .lookup_fingerprint(&asset.name, asset.size, asset.date)
                    .iter()
                    .any(|entry| asset.size > 0 && !entry.copies.is_empty())
                    || !account.same(&shot).is_empty()
                    || !twins.contains(&asset.id) && account.version(&shot).is_some()
            })
            .map(|asset| asset.id.clone())
            .collect())
    })
    .await
}

/// Progress for the duplicate check, shown in the transfers popover while a
/// selection is being hashed before uploading. Without `id` (an older
/// frontend) it does nothing.
fn emit_check_progress(
    app: &AppHandle,
    id: Option<&str>,
    current: u64,
    total: u64,
    message: String,
) {
    let Some(id) = id else {
        return;
    };
    let _ = app.emit(
        "transfer-progress",
        TransferProgress {
            id: id.to_string(),
            kind: "library".into(),
            name: "Comprobando duplicados".into(),
            phase: "hash".into(),
            current,
            total,
            bytes_done: 0,
            bytes_total: 0,
            message,
        },
    );
}

#[tauri::command]
pub async fn library_check_paths(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    folder_id: Option<u64>,
    folder_path: String,
    progress_id: Option<String>,
) -> Result<Vec<PathCheck>, String> {
    let progress = progress_id.as_deref();
    let total_paths = paths.len() as u64;
    // Folder uploads and non-media files use the normal target-folder check.
    // The whole-account listing is only worth it when media is present; the
    // opt-in non-media hash lookup uses the shared library instead.
    let hash_non_media = state.settings.read().unwrap().hash_non_media;
    let mut file_flags = Vec::with_capacity(paths.len());
    let mut has_media_file = false;
    let mut has_file = false;
    for raw_path in &paths {
        let metadata = std::fs::metadata(raw_path).ok();
        let is_file = metadata.as_ref().is_some_and(|meta| meta.is_file());
        if is_file {
            has_file = true;
            let name = Path::new(raw_path)
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            if camera::media_kind(&name).is_some() {
                has_media_file = true;
            }
        }
        file_flags.push(is_file);
    }
    if !has_file || (!has_media_file && !hash_non_media) {
        return Ok(paths
            .into_iter()
            .zip(file_flags)
            .map(|(path, is_file)| PathCheck {
                path,
                sha256: None,
                copies: Vec::new(),
                in_target: false,
                is_file,
            })
            .collect());
    }

    let cli_path = state.cli.path_or_err()?;
    emit_check_progress(&app, progress, 0, total_paths, "Buscando en O2…".into());
    ensure_session(&app, &cli_path).await?;
    // The library and the account's files, of the library's service.
    let index = for_library_service(&state, async {
        ensure_library_synced(&app, &state, &cli_path, false).await?;
        if !has_media_file {
            return Ok(None);
        }
        let files = fetch_all_files(&app, &state, &cli_path, false).await?;
        let index = RemoteIndex::new(&files);
        prune_library(&state, &index)?;
        Ok(Some(index))
    })
    .await?;

    let target = normalize_path(&folder_path);
    let mut checks = Vec::new();
    for (index_in_batch, raw_path) in paths.into_iter().enumerate() {
        let current = index_in_batch as u64 + 1;
        let path = PathBuf::from(&raw_path);
        let metadata = std::fs::metadata(&path).ok();
        let is_file = metadata.as_ref().is_some_and(|meta| meta.is_file());
        if !is_file {
            checks.push(PathCheck {
                path: raw_path,
                sha256: None,
                copies: Vec::new(),
                in_target: false,
                is_file: false,
            });
            continue;
        }
        let size = metadata.map(|meta| meta.len()).unwrap_or(0);
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        emit_check_progress(
            &app,
            progress,
            current,
            total_paths,
            format!("Comprobando {name} ({current}/{total_paths})…"),
        );
        let mut copies = Vec::new();
        {
            let library = state.library.read().unwrap();
            for entry in library.lookup_fingerprint(&name, size, None) {
                for copy in &entry.copies {
                    push_copy(&mut copies, library::LibraryCopyView::from_copy(copy));
                }
            }
        }
        if let Some(index) = &index {
            for copy in copies_from_index(index, &name, size) {
                push_copy(&mut copies, copy);
            }
        }

        let mut sha256 = None;
        let same_size_exists = index.as_ref().is_some_and(|index| index.has_size(size))
            || state.library.read().unwrap().has_size(size);
        if copies.is_empty()
            && transfer::should_hash_before_upload(size, same_size_exists)
            && (camera::media_kind(&name).is_some() || hash_non_media)
        {
            // Photos and videos are always hashed when their name+size is new.
            // With the opt-in, do the same for any other file type so renamed
            // copies in the shared library are found before uploading.
            let mut last = Instant::now();
            if let Ok(hash) = transfer::sha256_file_with_progress(&path, |done| {
                if done < size && last.elapsed() < Duration::from_millis(500) {
                    return;
                }
                last = Instant::now();
                let percent = done * 100 / size.max(1);
                emit_check_progress(
                    &app,
                    progress,
                    current,
                    total_paths,
                    format!("Comprobando {name} ({current}/{total_paths})… {percent}%"),
                );
            })
            .await
            {
                if let Some(entry) = state.library.read().unwrap().lookup_hash(&hash) {
                    for copy in &entry.copies {
                        push_copy(&mut copies, library::LibraryCopyView::from_copy(copy));
                    }
                }
                sha256 = Some(hash);
            }
        }
        let in_target = copies.iter().any(|copy| {
            copy.folder_path == target || folder_id.is_some_and(|id| copy.folder_id == Some(id))
        });
        checks.push(PathCheck {
            path: raw_path,
            sha256,
            copies,
            in_target,
            is_file: true,
        });
    }
    Ok(checks)
}

fn year_folders(files: &[LogicalFile]) -> Vec<VirtualFolder> {
    use std::collections::BTreeMap;
    let mut counts: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for file in files {
        let year = camera::year_of(file.date.as_deref());
        let entry = counts.entry(year).or_default();
        entry.0 += 1;
        entry.1 += file.size;
    }

    let mut years: Vec<(String, u64, u64)> = counts
        .into_iter()
        .map(|(year, (count, size))| (year, count, size))
        .collect();
    // Newest first, "Sin fecha" at the end.
    years.sort_by(|a, b| {
        if a.0 == "Sin fecha" {
            std::cmp::Ordering::Greater
        } else if b.0 == "Sin fecha" {
            std::cmp::Ordering::Less
        } else {
            b.0.cmp(&a.0)
        }
    });

    let mut folders = Vec::with_capacity(years.len() + 1);
    folders.push(VirtualFolder {
        key: "camera/all".into(),
        name: "Todo".into(),
        files: files.len() as u64,
        size: files.iter().map(|f| f.size).sum(),
        kind: "all".into(),
        thumbnail: None,
        location: None,
        date: None,
        artist: None,
        albums: None,
        artists: None,
        face: None,
        preview: None,
    });
    for (year, count, size) in years {
        let key = if year == "Sin fecha" {
            "camera/unknown".to_string()
        } else {
            format!("camera/{year}")
        };
        folders.push(VirtualFolder {
            key,
            name: year,
            files: count,
            size,
            kind: "year".into(),
            thumbnail: None,
            location: None,
            date: None,
            artist: None,
            albums: None,
            artists: None,
            face: None,
            preview: None,
        });
    }
    folders
}

/// The account's music or documents (`kind`), wherever they are, as
/// files of their own. Música also has its albums and its folders.
async fn media_files(
    app: &AppHandle,
    cli_path: &Path,
    kind: &str,
) -> Result<LogicalListing, String> {
    if !matches!(kind, "music" | "documents") {
        return Err(format!("Vista desconocida: {kind}"));
    }
    if kind == "documents" {
        let args = vec!["media".to_string(), kind.to_string(), "--json".to_string()];
        let media: Envelope<Item, serde_json::Value> = read_kept(app, cli_path, &args).await?;
        let files = media.items.into_iter().filter_map(RemoteFile::from_item);
        return Ok(located_listing(files.collect()));
    }
    let songs = shown_songs(cli_songs(app, cli_path).await?);
    Ok(music_listing(songs))
}

/// Música's listing: every song (with its tags, for its table and the
/// player), its albums, artists, genres and folders.
fn music_listing(songs: Vec<CliSong>) -> LogicalListing {
    let tracks = tracks_of(songs.clone());
    let mut folders = music_albums(&songs);
    folders.extend(music_artists(&songs));
    folders.extend(music_genres(&songs));
    let files: Vec<RemoteFile> = songs.into_iter().map(|song| song.file).collect();
    folders.extend(music_folders(&files));
    let mut listing = media_listing(files);
    listing.virtual_folders = folders;
    listing.tracks = tracks;
    listing
}

/// Only the services' own HTTPS links (O2 Cloud's, Movistar Cloud's) reach
/// the page.
fn o2_link(url: Option<String>) -> Option<String> {
    url.filter(|u| service::is_cloud_url(u))
}

/// A file as `o2cloud media <kind> --json` lists it (schema 2): what the
/// player needs, and a song's tags (none for other kinds).
#[derive(Deserialize)]
struct MediaItem {
    #[serde(flatten)]
    item: Item,
    /// A signed O2 URL that streams it.
    #[serde(default)]
    url: Option<String>,
    /// Seconds.
    #[serde(default)]
    duration: Option<f64>,
    /// A signed O2 URL of its picture (a song's cover, if O2 has one).
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(flatten)]
    tags: SongTags,
}

/// A song: the file, its tags, and what the player needs.
#[derive(Clone)]
struct CliSong {
    file: RemoteFile,
    tags: SongTags,
    url: Option<String>,
    duration: Option<f64>,
    /// Its cover, an O2 link.
    thumbnail: Option<String>,
}

impl CliSong {
    /// One of `media music`'s files; `None` for one with no ID.
    fn from_media(media: MediaItem) -> Option<Self> {
        Some(Self {
            file: RemoteFile::from_item(media.item)?,
            tags: media.tags,
            url: media.url,
            duration: media.duration,
            thumbnail: o2_link(media.thumbnail),
        })
    }
}

/// The account's songs (`o2cloud media music --json`).
async fn cli_songs(app: &AppHandle, cli_path: &Path) -> Result<Vec<CliSong>, String> {
    let args = vec![
        "media".to_string(),
        "music".to_string(),
        "--json".to_string(),
    ];
    let music: Envelope<MediaItem, serde_json::Value> = read_kept(app, cli_path, &args).await?;
    Ok(music
        .items
        .into_iter()
        .filter_map(CliSong::from_media)
        .collect())
}

/// The songs to show: not those in hidden folders, as `shown_media`.
fn shown_songs(songs: Vec<CliSong>) -> Vec<CliSong> {
    songs
        .into_iter()
        .filter(|song| is_shown(&song.file))
        .collect()
}

/// Between an album's artist and its name in its key.
const ALBUM_SEP: char = '\u{1f}';
/// A compilation's artist in its key.
const VARIOUS_ARTISTS: &str = "varios artistas";

/// Each song's album, as its key: `<artist>\u{1f}<album>`, in lower case.
/// An album is its songs with that album tag and artist, in any folder, so
/// two «Greatest Hits» stay apart. In a folder, an album's songs by several
/// artists with no track number twice are a compilation, by its album
/// alone (`varios artistas\u{1f}<album>`); songs with no artist go with the
/// album's only artist there. Songs with no album are one, «Sin álbum»
/// (`\u{1f}`). Tags have no control characters, so keys can't mix.
fn album_keys(songs: &[CliSong]) -> Vec<String> {
    let fold = |tag: &Option<String>| tag.as_deref().unwrap_or("").to_lowercase();
    let folder = |song: &CliSong| folder_of(song.file.path.as_deref().unwrap_or("/")).to_string();
    // Each album name in each folder: its artists, and whether two of them
    // have the same track number (then they are two albums, not one).
    #[derive(Default)]
    struct Shelf {
        artists: HashSet<String>,
        tracks: HashMap<u32, String>,
        two_albums: bool,
    }
    let mut shelves: HashMap<(String, String), Shelf> = HashMap::new();
    for song in songs {
        let (album, artist) = (fold(&song.tags.album), fold(&song.tags.artist));
        if album.is_empty() || artist.is_empty() {
            continue;
        }
        let shelf = shelves.entry((album, folder(song))).or_default();
        if let Some(track) = song.tags.track {
            let first = shelf.tracks.entry(track).or_insert_with(|| artist.clone());
            shelf.two_albums |= *first != artist;
        }
        shelf.artists.insert(artist);
    }
    songs
        .iter()
        .map(|song| {
            let album = fold(&song.tags.album);
            if album.is_empty() {
                return ALBUM_SEP.to_string();
            }
            let artist = match shelves.get(&(album.clone(), folder(song))) {
                Some(shelf) if shelf.artists.len() > 1 && !shelf.two_albums => {
                    VARIOUS_ARTISTS.to_string()
                }
                Some(shelf) if shelf.artists.len() == 1 => {
                    shelf.artists.iter().next().cloned().unwrap_or_default()
                }
                _ => fold(&song.tags.artist),
            };
            format!("{artist}{ALBUM_SEP}{album}")
        })
        .collect()
}

/// Música by album (see `album_keys`): one entry per album, named as its
/// first song spells it, with how many songs, their size and its artist.
/// By name, «Sin álbum» last. Each opens as `media:music-album:<key>`.
fn music_albums(songs: &[CliSong]) -> Vec<VirtualFolder> {
    use std::collections::BTreeMap;
    struct Album<'a> {
        key: &'a str,
        name: Option<&'a str>,
        artist: Option<&'a str>,
        /// The first cover O2 has of its songs.
        cover: Option<&'a str>,
        files: u64,
        size: u64,
    }
    let keys = album_keys(songs);
    let mut albums: BTreeMap<(bool, &str, &str), Album> = BTreeMap::new();
    for (song, key) in songs.iter().zip(&keys) {
        let (artist, album) = key.split_once(ALBUM_SEP).unwrap_or(("", key));
        let entry = albums
            .entry((album.is_empty(), album, artist))
            .or_insert(Album {
                key,
                name: None,
                artist: None,
                cover: None,
                files: 0,
                size: 0,
            });
        entry.files += 1;
        entry.size += song.file.size.unwrap_or(0);
        entry.name = entry.name.or(song.tags.album.as_deref());
        entry.artist = entry.artist.or(song.tags.artist.as_deref());
        entry.cover = entry.cover.or(song.thumbnail.as_deref());
    }
    albums
        .into_iter()
        .map(|((no_album, _, artist), album)| VirtualFolder {
            key: format!("media:music-album:{}", album.key),
            name: album.name.unwrap_or("Sin álbum").to_string(),
            files: album.files,
            size: album.size,
            kind: "music-album".into(),
            // «Sin álbum» is no album: no cover of one of its songs.
            thumbnail: album.cover.filter(|_| !no_album).map(String::from),
            location: None,
            date: None,
            artist: if no_album {
                None
            } else if artist == VARIOUS_ARTISTS {
                Some("Varios artistas".into())
            } else {
                album.artist.map(String::from)
            },
            albums: None,
            artists: None,
            face: None,
            preview: None,
        })
        .collect()
}

/// A tag as a key: in lower case, empty when there is none.
fn tag_key(tag: &Option<String>) -> String {
    tag.as_deref().unwrap_or("").to_lowercase()
}

/// Música by artist: one entry per artist tag (in any case), named as its
/// first song spells it, with how many songs, their size, its albums and a
/// cover. «Sin artista» last. Each opens as `media:music-artist:<key>`.
fn music_artists(songs: &[CliSong]) -> Vec<VirtualFolder> {
    use std::collections::BTreeMap;
    struct Artist<'a> {
        key: String,
        name: Option<&'a str>,
        cover: Option<&'a str>,
        albums: HashSet<String>,
        files: u64,
        size: u64,
        no_artist: bool,
    }
    let albums_of_song = album_keys(songs);
    let mut artists: BTreeMap<(bool, String), Artist> = BTreeMap::new();
    for (song, album_key) in songs.iter().zip(&albums_of_song) {
        let key = tag_key(&song.tags.artist);
        let no_artist = key.is_empty();
        let entry = artists
            .entry((no_artist, key.clone()))
            .or_insert(Artist {
                key,
                name: None,
                cover: None,
                albums: HashSet::new(),
                files: 0,
                size: 0,
                no_artist,
            });
        entry.files += 1;
        entry.size += song.file.size.unwrap_or(0);
        entry.name = entry.name.or(song.tags.artist.as_deref());
        entry.cover = entry.cover.or(song.thumbnail.as_deref());
        if song.tags.album.is_some() {
            entry.albums.insert(album_key.clone());
        }
    }
    artists
        .into_values()
        .map(|artist| VirtualFolder {
            key: format!("media:music-artist:{}", artist.key),
            name: artist.name.unwrap_or("Sin artista").to_string(),
            files: artist.files,
            size: artist.size,
            kind: "music-artist".into(),
            // «Sin artista» is nobody: no cover of one of its songs.
            thumbnail: artist.cover.filter(|_| !artist.no_artist).map(String::from),
            location: None,
            date: None,
            artist: None,
            albums: Some(artist.albums.len() as u64),
            artists: None,
            face: None,
            preview: None,
        })
        .collect()
}

/// Música by genre: one entry per genre tag (in any case), named as its
/// first song spells it, with how many songs, their size, its artists and a
/// cover. «Sin género» last. Each opens as `media:music-genre:<key>`.
fn music_genres(songs: &[CliSong]) -> Vec<VirtualFolder> {
    use std::collections::BTreeMap;
    struct Genre<'a> {
        key: String,
        name: Option<&'a str>,
        cover: Option<&'a str>,
        artists: HashSet<String>,
        files: u64,
        size: u64,
        no_genre: bool,
    }
    let mut genres: BTreeMap<(bool, String), Genre> = BTreeMap::new();
    for song in songs {
        let key = tag_key(&song.tags.genre);
        let no_genre = key.is_empty();
        let entry = genres
            .entry((no_genre, key.clone()))
            .or_insert(Genre {
                key,
                name: None,
                cover: None,
                artists: HashSet::new(),
                files: 0,
                size: 0,
                no_genre,
            });
        entry.files += 1;
        entry.size += song.file.size.unwrap_or(0);
        entry.name = entry.name.or(song.tags.genre.as_deref());
        entry.cover = entry.cover.or(song.thumbnail.as_deref());
        let artist = tag_key(&song.tags.artist);
        if !artist.is_empty() {
            entry.artists.insert(artist);
        }
    }
    genres
        .into_values()
        .map(|genre| VirtualFolder {
            key: format!("media:music-genre:{}", genre.key),
            name: genre.name.unwrap_or("Sin género").to_string(),
            files: genre.files,
            size: genre.size,
            kind: "music-genre".into(),
            // «Sin género» is no genre: no cover of one of its songs.
            thumbnail: genre.cover.filter(|_| !genre.no_genre).map(String::from),
            location: None,
            date: None,
            artist: None,
            albums: None,
            artists: Some(genre.artists.len() as u64),
            face: None,
            preview: None,
        })
        .collect()
}

/// The songs of one of Música's albums (`key`, as `album_keys` makes it).
async fn music_album_files(
    app: &AppHandle,
    cli_path: &Path,
    key: &str,
) -> Result<LogicalListing, String> {
    let songs = shown_songs(cli_songs(app, cli_path).await?);
    Ok(album_listing(songs, key))
}

/// `music_album_files`' listing: by track number, then by name; those
/// without a number last. With the songs' tags, for its table.
fn album_listing(songs: Vec<CliSong>, key: &str) -> LogicalListing {
    let album_tracks: Vec<Track> = tracks_of(songs.clone())
        .into_iter()
        .filter(|track| track.album_key == key)
        .collect();
    let keys = album_keys(&songs);
    let mut tracks = HashMap::new();
    let in_album: Vec<RemoteFile> = songs
        .into_iter()
        .zip(keys)
        .filter(|(_, song_key)| song_key == key)
        .map(|(song, _)| {
            if let Some(track) = song.tags.track {
                tracks.insert(song.file.id, track);
            }
            song.file
        })
        .collect();
    let mut listing = media_listing(in_album);
    // Already by name: the sort keeps that order for the same number.
    listing.files.sort_by_key(|file| {
        file.normal_id
            .and_then(|id| tracks.get(&id).copied())
            .unwrap_or(u32::MAX)
    });
    listing.tracks = album_tracks;
    listing
}

/// The songs of one of Música's artists (`key`, as `music_artists` makes it).
async fn music_artist_files(
    app: &AppHandle,
    cli_path: &Path,
    key: &str,
) -> Result<LogicalListing, String> {
    let songs = shown_songs(cli_songs(app, cli_path).await?);
    Ok(artist_listing(songs, key))
}

/// `music_artist_files`' listing: by album (those with none last), then by
/// track number, then by name. With the songs' tags, for its table.
fn artist_listing(songs: Vec<CliSong>, key: &str) -> LogicalListing {
    let tracks: Vec<Track> = tracks_of(songs.clone())
        .into_iter()
        .filter(|track| tag_key(&track.tags.artist) == key)
        .collect();
    let mut chosen: Vec<CliSong> = songs
        .into_iter()
        .filter(|song| tag_key(&song.tags.artist) == key)
        .collect();
    chosen.sort_by(|a, b| {
        let album = |song: &CliSong| tag_key(&song.tags.album);
        let (album_a, album_b) = (album(a), album(b));
        album_a
            .is_empty()
            .cmp(&album_b.is_empty())
            .then_with(|| album_a.cmp(&album_b))
            .then_with(|| {
                a.tags
                    .track
                    .unwrap_or(u32::MAX)
                    .cmp(&b.tags.track.unwrap_or(u32::MAX))
            })
            .then_with(|| a.file.name.to_lowercase().cmp(&b.file.name.to_lowercase()))
    });
    let files = chosen.into_iter().map(|song| song.file).collect();
    let mut listing = media_listing(files);
    listing.tracks = tracks;
    listing
}

/// The songs of one of Música's genres (`key`, as `music_genres` makes it).
async fn music_genre_files(
    app: &AppHandle,
    cli_path: &Path,
    key: &str,
) -> Result<LogicalListing, String> {
    let songs = shown_songs(cli_songs(app, cli_path).await?);
    Ok(genre_listing(songs, key))
}

/// `music_genre_files`' listing: by artist (those with none last), then by
/// album (none last), then by track number and name. With the songs' tags.
fn genre_listing(songs: Vec<CliSong>, key: &str) -> LogicalListing {
    let tracks: Vec<Track> = tracks_of(songs.clone())
        .into_iter()
        .filter(|track| tag_key(&track.tags.genre) == key)
        .collect();
    let mut chosen: Vec<CliSong> = songs
        .into_iter()
        .filter(|song| tag_key(&song.tags.genre) == key)
        .collect();
    chosen.sort_by(|a, b| {
        let artist = |song: &CliSong| tag_key(&song.tags.artist);
        let album = |song: &CliSong| tag_key(&song.tags.album);
        let (artist_a, artist_b) = (artist(a), artist(b));
        let (album_a, album_b) = (album(a), album(b));
        artist_a
            .is_empty()
            .cmp(&artist_b.is_empty())
            .then_with(|| artist_a.cmp(&artist_b))
            .then_with(|| album_a.is_empty().cmp(&album_b.is_empty()))
            .then_with(|| album_a.cmp(&album_b))
            .then_with(|| {
                a.tags
                    .track
                    .unwrap_or(u32::MAX)
                    .cmp(&b.tags.track.unwrap_or(u32::MAX))
            })
            .then_with(|| a.file.name.to_lowercase().cmp(&b.file.name.to_lowercase()))
    });
    let files = chosen.into_iter().map(|song| song.file).collect();
    let mut listing = media_listing(files);
    listing.tracks = tracks;
    listing
}

/// The files in the folder at `path`, as last listed if they are kept.
pub(crate) async fn folder_files(
    app: &AppHandle,
    cli_path: &Path,
    path: &str,
) -> Result<Vec<RemoteFile>, String> {
    let kept = fetch_listing(app, cli_path, None, Some(path), false).await?;
    Ok(kept.listing.files)
}

/// The songs in one of Música's folders (`folder`, as `/a/b`; `/` for the
/// root), not in its subfolders.
async fn music_folder_files(
    app: &AppHandle,
    cli_path: &Path,
    folder: &str,
) -> Result<LogicalListing, String> {
    let songs = cli_songs(app, cli_path).await?;
    Ok(music_folder_listing(songs, folder))
}

/// `music_folder_files`' listing, with the songs' tags.
fn music_folder_listing(songs: Vec<CliSong>, folder: &str) -> LogicalListing {
    let in_folder = |path: Option<&str>| folder_of(path.unwrap_or("/")) == folder;
    let tracks = tracks_of(songs.clone())
        .into_iter()
        .filter(|track| in_folder(track.path.as_deref()))
        .collect();
    let files = songs
        .into_iter()
        .map(|song| song.file)
        .filter(|f| in_folder(f.path.as_deref()))
        .collect();
    let mut listing = media_listing(files);
    listing.tracks = tracks;
    listing
}

/// The folder a file is in, from its path: `/a/b/x.mp3` → `/a/b`,
/// `/x.mp3` → `/`.
pub(crate) fn folder_of(path: &str) -> &str {
    match path.rfind('/') {
        None | Some(0) => "/",
        Some(at) => &path[..at],
    }
}

/// Música by folder: one entry per folder holding songs, with how many and
/// their size. Each opens as `media:music-folder:<folder>`.
fn music_folders(files: &[RemoteFile]) -> Vec<VirtualFolder> {
    use std::collections::BTreeMap;
    let mut folders: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for file in files {
        let folder = folder_of(file.path.as_deref().unwrap_or("/"));
        let entry = folders.entry(folder).or_default();
        entry.0 += 1;
        entry.1 += file.size.unwrap_or(0);
    }
    folders
        .into_iter()
        .map(|(folder, (files, size))| VirtualFolder {
            key: format!("media:music-folder:{folder}"),
            name: if folder == "/" {
                format!("{} (raíz)", service::current().name())
            } else {
                folder.trim_start_matches('/').to_string()
            },
            files,
            size,
            kind: "music-folder".into(),
            thumbnail: None,
            location: None,
            date: None,
            artist: None,
            albums: None,
            artists: None,
            face: None,
            preview: None,
        })
        .collect()
}

/// `media_files`' listing: what's in hidden folders (such as this app's
/// own `.o2cloud-gui`) is left out, as the folder views do.
fn media_listing(files: Vec<RemoteFile>) -> LogicalListing {
    let (files, warnings) = transfer::group_logical_files(shown_media(files));
    LogicalListing {
        path: "/".into(),
        folders: Vec::new(),
        files,
        warnings,
        virtual_folders: Vec::new(),
        stale: false,
        tracks: Vec::new(),
    }
}

/// As `media_listing`, each file with the folder it is in (Documentos'
/// «Ubicación»): grouped folder by folder, as a search's.
fn located_listing(files: Vec<RemoteFile>) -> LogicalListing {
    let (files, warnings) = located_files(files);
    let mut listing = media_listing(Vec::new());
    listing.files = files;
    listing.warnings = warnings;
    listing.files.sort_by_key(|file| file.name.to_lowercase());
    listing
}

/// Files from all over the account as a view that gathers them shows them
/// (Documentos, Recientes, Inicio): grouped folder by folder (a file in
/// parts, one), each with the folder it is in; none in a hidden folder.
fn located_files(files: Vec<RemoteFile>) -> (Vec<LogicalFile>, Vec<String>) {
    grouped_by_folder(shown_media(files))
}

/// `files` grouped folder by folder, so that files of different folders
/// never make one, each with the folder it is in.
fn grouped_by_folder(files: Vec<RemoteFile>) -> (Vec<LogicalFile>, Vec<String>) {
    let mut by_folder: std::collections::BTreeMap<String, Vec<RemoteFile>> = Default::default();
    for file in files {
        let folder = folder_of(file.path.as_deref().unwrap_or("/")).to_string();
        by_folder.entry(folder).or_default().push(file);
    }
    let mut located = Vec::new();
    let mut warnings = Vec::new();
    for (folder, files) in by_folder {
        let (logical, said) = transfer::group_logical_files(files);
        warnings.extend(said);
        located.extend(logical.into_iter().map(|file| LogicalFile {
            folder_path: Some(folder.clone()),
            ..file
        }));
    }
    (located, warnings)
}

/// Recientes: the files added to the account last, newest first, each with
/// the folder it is in (`home::recent`).
fn recent_listing(files: Vec<RemoteFile>) -> LogicalListing {
    // What a file in parts says of itself is in its row; the account's
    // other files' notices aren't this view's.
    let (files, _) = located_files(files);
    let mut listing = media_listing(Vec::new());
    listing.files = home::recent(files, home::RECENT_FILES);
    listing
}

/// Inicio's files: the ones added last (Recientes' first ones) and what
/// takes the space, by kind. The space counts a hidden folder's files too:
/// they take it all the same.
fn home_overview_of(files: Vec<RemoteFile>) -> home::HomeOverview {
    let (all, _) = grouped_by_folder(files.into_iter().filter(|f| !f.name.is_empty()).collect());
    let kinds = home::space_by_kind(&all);
    let shown = all
        .into_iter()
        .filter(|file| {
            let folder = file.folder_path.as_deref().unwrap_or("/");
            !folder.split('/').any(|dir| dir.starts_with('.'))
        })
        .collect();
    home::HomeOverview {
        recent: home::recent(shown, home::HOME_RECENT_FILES),
        kinds,
    }
}

/// Inicio's files (`home_overview_of`), from the whole account's listing,
/// kept as for Cámara and Recientes.
#[tauri::command]
pub async fn home_overview(
    app: AppHandle,
    state: State<'_, AppState>,
    fresh: Option<bool>,
) -> Result<home::HomeOverview, String> {
    let cli_path = state.cli.path_or_err()?;
    let files = tokio::time::timeout(
        LISTING_TIMEOUT,
        fetch_all_files(&app, &state, &cli_path, fresh.unwrap_or(false)),
    )
    .await
    .map_err(|_| ACCOUNT_TIMEOUT.to_string())??;
    Ok(home_overview_of(files))
}

/// Inicio's folders: how many the account has of the most O2 allows, the
/// trash's too (`du -d 0`, which lists the whole account: Inicio asks once
/// `home_overview` has, so the CLI's own cache of it is fresh). None from a
/// CLI that doesn't say.
#[tauri::command]
pub async fn home_folders(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<home::FolderLimit>, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args: Vec<String> = ["du", "-d", "0", "--json"].map(String::from).into();
    let du: Envelope<serde_json::Value, home::DuSummary> = tokio::time::timeout(
        LISTING_TIMEOUT,
        cli::run_envelope_ok(&app, &cli_path, &args),
    )
    .await
    .map_err(|_| ACCOUNT_TIMEOUT.to_string())??;
    Ok(du.summary.folder_limit)
}

/// Inicio's folders by size: what each top-level folder holds, biggest
/// first (`du --json`, depth 1), with the account's totals. The hidden
/// folders of the CLI's own (the library) are left out by `folder_usage`.
#[tauri::command]
pub async fn home_du(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<home::FolderUsage, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args: Vec<String> = ["du", "-d", "1", "--json"].map(String::from).into();
    let du: Envelope<home::DuItem, home::DuSummary> = tokio::time::timeout(
        LISTING_TIMEOUT,
        cli::run_envelope_ok(&app, &cli_path, &args),
    )
    .await
    .map_err(|_| ACCOUNT_TIMEOUT.to_string())??;
    Ok(home::folder_usage(du.items, du.summary))
}

/// The media files to show: not those in hidden folders.
fn shown_media(files: Vec<RemoteFile>) -> Vec<RemoteFile> {
    files.into_iter().filter(is_shown).collect()
}

fn is_shown(file: &RemoteFile) -> bool {
    !file.name.is_empty() && !in_hidden_folder(file.path.as_deref())
}

/// True for a file in a hidden folder, by its path (its own name doesn't
/// count).
fn in_hidden_folder(path: Option<&str>) -> bool {
    path.unwrap_or("")
        .split('/')
        .rev()
        .skip(1)
        .any(|dir| dir.starts_with('.'))
}

/// The account's music for the player, by name, with their tags and
/// albums. Hidden folders are left out, as in the list.
#[tauri::command]
pub async fn music_tracks(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<Track>, String> {
    let cli_path = state.cli.path_or_err()?;
    Ok(tracks_of(cli_songs(&app, &cli_path).await?))
}

/// What a song's own headers say (format, codec, bit depth, sampling rate,
/// bitrate). The backend reads a few bytes of the signed link with HTTP
/// ranges: the page's CSP doesn't let it fetch them itself. Only the
/// services' own HTTPS links are read.
#[tauri::command]
pub async fn track_quality(
    url: String,
    duration: Option<f64>,
) -> Result<crate::audio_meta::TrackQuality, String> {
    if !service::is_cloud_url(&url) {
        return Err("Enlace de canción no válido".into());
    }
    tokio::time::timeout(
        std::time::Duration::from_secs(15),
        crate::audio_meta::fetch_quality(&url, duration),
    )
    .await
    .map_err(|_| "La lectura de la calidad tardó demasiado".to_string())?
}

fn tracks_of(songs: Vec<CliSong>) -> Vec<Track> {
    // Each song's album, made from the same songs as in the list.
    let listed = shown_songs(songs.clone());
    let albums: HashMap<u64, String> = listed
        .iter()
        .map(|song| song.file.id)
        .zip(album_keys(&listed))
        .collect();
    songs
        .into_iter()
        .filter_map(|song| {
            // Only the services' own HTTPS URLs reach the page.
            let url = song.url.filter(|url| service::is_cloud_url(url))?;
            if in_hidden_folder(song.file.path.as_deref()) {
                return None;
            }
            Some(Track {
                id: song.file.id,
                album_key: albums.get(&song.file.id).cloned().unwrap_or_default(),
                name: song.file.name,
                path: song.file.path,
                duration: song.duration,
                url,
                tags: song.tags,
                thumbnail: song.thumbnail,
            })
        })
        .collect()
}

/// The photos of the moment or place `id`, for its slideshow, in the
/// order they were taken. Videos are left out.
#[tauri::command]
pub async fn label_slides(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<Slide>, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Etiqueta no válida".into());
    }
    let cli_path = state.cli.path_or_err()?;
    let args = vec!["labels".to_string(), id, "--json".to_string()];
    let label: Envelope<SlideFile, serde_json::Value> = read_kept(&app, &cli_path, &args).await?;
    Ok(slides_of(label.items))
}

/// A photo or video of a label (`o2cloud labels <id> --json`, schema 2),
/// with its large thumbnail.
#[derive(Deserialize)]
struct SlideFile {
    #[serde(flatten)]
    item: Item,
    #[serde(default)]
    preview: Option<String>,
}

fn slides_of(files: Vec<SlideFile>) -> Vec<Slide> {
    files
        .into_iter()
        .filter(|f| f.item.kind == Some(Kind::File))
        .filter(|f| f.item.media_type.as_deref() != Some("video"))
        .filter_map(|f| {
            Some(Slide {
                id: f.item.id()?,
                name: f.item.name.unwrap_or_default(),
                date: f.item.date,
                // Only the services' own HTTPS URLs reach the page.
                preview: f.preview.filter(|u| service::is_cloud_url(u))?,
            })
        })
        .collect()
}

/// A label as `o2cloud labels --json` describes it (schema 2; its kind,
/// `label_kind`, is the one asked for).
#[derive(Deserialize)]
struct CliLabel {
    #[serde(flatten)]
    item: Item,
    /// How many photos and videos it has.
    #[serde(default)]
    count: Option<u64>,
    #[serde(default)]
    thumbnail: Option<String>,
    /// The cover, large (about 1440 px; CLI 2.1).
    #[serde(default)]
    preview: Option<String>,
    /// Where a person's face is in the cover (CLI 2.1).
    #[serde(default)]
    face: Option<FaceBox>,
    #[serde(default)]
    location: Option<Location>,
}

/// The moments, places or people (`kind`) O2 has grouped photos into, as
/// virtual folders: `label:<id>` opens one.
async fn label_folders(
    app: &AppHandle,
    cli_path: &Path,
    kind: &str,
) -> Result<LogicalListing, String> {
    let args = vec![
        "labels".to_string(),
        "--kind".to_string(),
        kind.to_string(),
        "--json".to_string(),
    ];
    let labels: Envelope<CliLabel, serde_json::Value> = read_kept(app, cli_path, &args).await?;
    Ok(label_listing(kind, labels.items))
}

/// `label_folders`' listing from the CLI's labels.
fn label_listing(kind: &str, labels: Vec<CliLabel>) -> LogicalListing {
    // Why Personas is empty (face recognition off, or still going through
    // the photos) the front says, from `get_faces`, with a way to turn it on.
    // O2 keeps a moment, a place or a person after its photos are gone:
    // empty, with no cover and nothing to open, so it isn't shown (from
    // danielperez9430's PR #4). An empty album is the user's own: it stays.
    let grouped_by_o2 = matches!(kind, "moments" | "places" | "people");
    let virtual_folders = labels
        .into_iter()
        .filter(|label| label.item.kind == Some(Kind::Label))
        .filter(|label| !(grouped_by_o2 && label.count == Some(0)))
        .filter_map(|label| {
            let id = label.item.id()?;
            let name = label.item.name.unwrap_or_else(|| id.to_string());
            Some(VirtualFolder {
                key: format!("label:{id}"),
                name,
                files: label.count.unwrap_or(0),
                size: 0,
                kind: format!("label-{kind}"),
                // The page shows a moment's day next to its name.
                date: label.item.date.filter(|_| kind == "moments"),
                // Only the services' own HTTPS URLs reach the page.
                thumbnail: o2_link(label.thumbnail),
                location: label.location,
                artist: None,
                albums: None,
                artists: None,
                // A face is only of use with the picture it is in, and
                // only a sensible box (fractions of it) is drawn.
                face: label
                    .face
                    .filter(|_| kind == "people")
                    .filter(face_in_picture),
                preview: o2_link(label.preview),
            })
        })
        .map(|mut folder| {
            if folder.preview.is_none() {
                folder.face = None;
            }
            folder
        })
        .collect();
    LogicalListing {
        path: "/".into(),
        folders: Vec::new(),
        files: Vec::new(),
        warnings: Vec::new(),
        virtual_folders,
        stale: false,
        tracks: Vec::new(),
    }
}

/// A face box inside its picture, with some size: what the page can cut.
fn face_in_picture(face: &FaceBox) -> bool {
    let inside = |at: f64, size: f64| {
        at.is_finite() && size.is_finite() && at >= 0.0 && size > 0.0 && at + size <= 1.0 + 1e-6
    };
    inside(face.x, face.w) && inside(face.y, face.h)
}

/// The photos and videos of the label `id`, as files of their own (they
/// stay where they are in O2's folders).
async fn label_files(app: &AppHandle, cli_path: &Path, id: &str) -> Result<LogicalListing, String> {
    let args = vec!["labels".to_string(), id.to_string(), "--json".to_string()];
    let label: Envelope<Item, serde_json::Value> = read_kept(app, cli_path, &args).await?;
    let named = label_files_of(label.items);
    let (files, warnings) = transfer::group_logical_files(named);
    Ok(LogicalListing {
        path: "/".into(),
        folders: Vec::new(),
        files,
        warnings,
        virtual_folders: Vec::new(),
        stale: false,
        tracks: Vec::new(),
    })
}

/// What the grid reads of `media videos --json`: each video's ID and how
/// long it is. Every video with an ID is there, so that the page knows
/// which it has been told of; those O2 says no length for (none, or zero)
/// have none, and leave no time on their badge.
fn video_durations_of(items: Vec<MediaItem>) -> Vec<VideoDuration> {
    items
        .into_iter()
        .filter_map(|media| {
            Some(VideoDuration {
                id: media.item.id()?,
                duration: media.duration.filter(|d| d.is_finite() && *d > 0.0),
            })
        })
        .collect()
}

/// The length of every video of the account (`o2cloud media videos
/// --json`), for the badge of a video in the grid: `ls` doesn't say it.
/// With `cached_only`, what was kept from the last time (here or in an
/// earlier launch, for this account), without asking the service; else
/// `media videos` itself (the whole account's, kept 90 s as the other
/// reads), which is kept for the next time.
#[tauri::command]
pub async fn video_durations(
    app: AppHandle,
    state: State<'_, AppState>,
    cached_only: Option<bool>,
) -> Result<Vec<VideoDuration>, String> {
    if cached_only == Some(true) {
        let kept = state
            .service()
            .and_then(|service| state.video_lengths.get(service, state.phone().as_deref()));
        return Ok(kept.unwrap_or_default());
    }
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec![
        "media".to_string(),
        "videos".to_string(),
        "--json".to_string(),
    ];
    let service = state.work_service();
    let videos: Envelope<MediaItem, serde_json::Value> = read_kept(&app, &cli_path, &args).await?;
    let durations = video_durations_of(videos.items);
    // Only if the session is still the one that listed them.
    if let Some(service) = service.filter(|service| state.service() == Some(*service)) {
        state
            .video_lengths
            .set(service, state.phone(), &durations);
        let app = app.clone();
        let _ = tokio::task::spawn_blocking(move || app.state::<AppState>().video_lengths.save()).await;
    }
    Ok(durations)
}

/// A video's link, to play it in the viewer.
#[derive(Serialize, Debug, PartialEq)]
pub struct VideoLink {
    pub id: u64,
    pub url: String,
}

/// The videos' links `media videos --json` gives: absolute, signed by the
/// service for a while, and served in ranges, so the viewer streams a video
/// and nothing is written to disk. Only those on `service`'s own HTTPS
/// host reach the page: the session's, whose account the videos are.
fn video_links_of(items: Vec<MediaItem>, service: Service) -> Vec<VideoLink> {
    items
        .into_iter()
        .filter_map(|media| {
            let url = media.url.filter(|url| service.owns_url(url))?;
            Some(VideoLink {
                id: media.item.id()?,
                url,
            })
        })
        .collect()
}

/// The links to play the account's videos (`o2cloud media videos --json`;
/// `thumbnails` gives a video's picture, not the video), for the service
/// whose session `status` says it is. It is the read the lengths come from
/// (`video_durations`): one `media videos` serves both within 90 s, unless
/// `fresh` (a link that stopped opening) asks for it again.
#[tauri::command]
pub async fn video_links(
    app: AppHandle,
    state: State<'_, AppState>,
    fresh: Option<bool>,
) -> Result<Vec<VideoLink>, String> {
    let cli_path = state.cli.path_or_err()?;
    let status = fetch_session_status(&app, &cli_path).await?;
    if !status.logged_in {
        return Err(SESSION_EXPIRED.into());
    }
    if fresh == Some(true) {
        state.listings.forget_reads();
    }
    let args = vec![
        "media".to_string(),
        "videos".to_string(),
        "--json".to_string(),
    ];
    let videos: Envelope<MediaItem, serde_json::Value> = read_kept(&app, &cli_path, &args).await?;
    // A CLI before 2.3 says no service: its session is O2 Cloud's.
    Ok(video_links_of(
        videos.items,
        status.service.unwrap_or_default(),
    ))
}

/// A label's files (`labels <id> --json`), those with a name.
fn label_files_of(items: Vec<Item>) -> Vec<RemoteFile> {
    items
        .into_iter()
        .filter_map(RemoteFile::from_item)
        .filter(|f| !f.name.is_empty())
        .collect()
}

#[tauri::command]
pub async fn list_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: Option<u64>,
    path: Option<String>,
    virtual_path: Option<String>,
    fresh: Option<bool>,
) -> Result<LogicalListing, String> {
    let cli_path = state.cli.path_or_err()?;
    let settings = state.settings.read().unwrap().clone();

    // What O2 groups by itself (moments, places, people): asked for to the
    // CLI's `labels`, not taken from the folder listing. Like folders, never
    // with a session that would open the CLI's login window.
    if virtual_path
        .as_deref()
        .is_some_and(|v| v.starts_with("label") || v.starts_with("media:"))
    {
        ensure_session(&app, &cli_path).await?;
        // «Recargar»: asked to the service again, not answered from what
        // was kept.
        if fresh == Some(true) {
            state.listings.forget_reads();
        }
    }
    if let Some(kind) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("labels:"))
    {
        return label_folders(&app, &cli_path, kind).await;
    }
    if let Some(id) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("label:"))
    {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Etiqueta no válida".into());
        }
        return label_files(&app, &cli_path, id).await;
    }
    if let Some(folder) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("media:music-folder:"))
    {
        return music_folder_files(&app, &cli_path, folder).await;
    }
    if let Some(key) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("media:music-album:"))
    {
        return music_album_files(&app, &cli_path, key).await;
    }
    if let Some(key) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("media:music-artist:"))
    {
        return music_artist_files(&app, &cli_path, key).await;
    }
    if let Some(key) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("media:music-genre:"))
    {
        return music_genre_files(&app, &cli_path, key).await;
    }
    if let Some(kind) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("media:"))
    {
        return media_files(&app, &cli_path, kind).await;
    }
    // Recientes: from the whole account's listing, kept as for Cámara.
    if virtual_path.as_deref() == Some("recent") {
        let files = tokio::time::timeout(
            LISTING_TIMEOUT,
            fetch_all_files(&app, &state, &cli_path, fresh.unwrap_or(false)),
        )
        .await
        .map_err(|_| ACCOUNT_TIMEOUT.to_string())??;
        return Ok(recent_listing(files));
    }

    // Virtual views always work on the root listing; nothing is moved in O2.
    let (base_folder, base_path) = if virtual_path.is_some() {
        (None, Some("/".to_string()))
    } else {
        (folder_id, path.clone())
    };
    let fetched = tokio::time::timeout(
        LISTING_TIMEOUT,
        fetch_listing(
            &app,
            &cli_path,
            base_folder,
            base_path.as_deref(),
            fresh.unwrap_or(false),
        ),
    )
    .await
    .map_err(|_| {
        "O2 está tardando demasiado en listar la carpeta. Vuelve a intentarlo.".to_string()
    })??;
    let CachedListing { mut listing, stale } = fetched;
    // The shared upload library lives in a hidden folder in O2; keep it out
    // of the Finder-style listing and the virtual camera view.
    listing
        .folders
        .retain(|folder| !library::is_internal_name(&folder.name));
    listing
        .files
        .retain(|file| !library::is_internal_name(&file.name));
    let (mut files, mut warnings) = transfer::group_logical_files(listing.files);
    let mut virtual_folders = Vec::new();

    let in_camera = virtual_path
        .as_deref()
        .is_some_and(|key| key == "camera" || key.starts_with("camera/"));
    let at_root = base_folder.is_none()
        && base_path
            .as_deref()
            .map(normalize_path)
            .as_deref()
            .map(|p| p == "/")
            .unwrap_or(true);
    let filter = if in_camera || (virtual_path.is_none() && at_root && settings.group_camera) {
        camera_filter(&app, &cli_path, &state, fresh.unwrap_or(false)).await
    } else {
        None
    };
    let is_camera = |file: &LogicalFile| match &filter {
        Some(filter) => filter.is_camera(file),
        None => camera::is_camera_capture(file),
    };

    match virtual_path.as_deref() {
        Some("camera") => {
            // Its years (the list) and all its photos and videos (the
            // grid, by month): the page shows one or the other.
            files.retain(is_camera);
            virtual_folders = year_folders(&files);
        }
        Some(key) if key.starts_with("camera/") => {
            files.retain(is_camera);
            let selected = key.trim_start_matches("camera/");
            if selected != "all" {
                let year = if selected == "unknown" {
                    "Sin fecha".to_string()
                } else {
                    selected.to_string()
                };
                files.retain(|f| camera::year_of(f.date.as_deref()) == year);
            }
        }
        _ => {
            if at_root && settings.group_camera {
                let (camera_files, other): (Vec<_>, Vec<_>) =
                    files.into_iter().partition(|file| is_camera(file));
                if !camera_files.is_empty() {
                    virtual_folders.push(VirtualFolder {
                        key: "camera".into(),
                        name: "Cámara".into(),
                        files: camera_files.len() as u64,
                        size: camera_files.iter().map(|f| f.size).sum(),
                        kind: "camera".into(),
                        thumbnail: None,
                        location: None,
                        date: None,
                        artist: None,
                        albums: None,
                        artists: None,
                        face: None,
                        preview: None,
                    });
                }
                files = other;
            }
        }
    }

    if virtual_path.is_some() {
        warnings.clear();
    }

    Ok(LogicalListing {
        path: if listing.path.is_empty() {
            path.unwrap_or_else(|| "/".into())
        } else {
            listing.path
        },
        folders: if virtual_path.is_some() {
            Vec::new()
        } else {
            listing.folders
        },
        files,
        warnings,
        virtual_folders,
        stale,
        tracks: Vec::new(),
    })
}

/// The path the folder has now, or why it can't be told: a folder renamed
/// or moved since a path was saved has another one, and one that was deleted
/// or trashed has none.
fn live_parent_path(listed: Result<String, String>) -> Result<String, String> {
    match listed {
        Ok(path) if !path.is_empty() => Ok(normalize_path(&path)),
        Ok(_) => Err("No se pudo comprobar dónde está ahora la carpeta de destino.".into()),
        Err(err) if err == SESSION_EXPIRED => Err(err),
        Err(err) => Err(format!(
            "La carpeta de destino ya no está en O2 (borrada, en la papelera o no se puede \
             leer); no se crea nada dentro para no recrear su ruta anterior.\n{err}"
        )),
    }
}

/// Create `name` in the folder `parent_id` (at `saved_path` when it was
/// saved, which may be stale), or find it if it already exists. The flag
/// says whether it was created (so it is known to be empty); the path is the
/// parent's as it is now.
///
/// `mkdir -p` makes any missing ancestor, so with a parent ID its current
/// path is asked for first: a renamed parent gets the folder under its new
/// path, and a deleted one fails instead of coming back as an empty tree.
/// Without an ID (the account's root) the path is all there is.
async fn create_folder_inner(
    app: &AppHandle,
    cli_path: &Path,
    parent_id: Option<u64>,
    saved_path: &str,
    name: &str,
) -> Result<(RemoteFolder, bool, String), String> {
    let parent_path = match parent_id {
        Some(id) => live_parent_path(
            fetch_listing(app, cli_path, Some(id), None, true)
                .await
                .map(|cached| cached.listing.path),
        )?,
        None => normalize_path(saved_path),
    };
    let target = join_path(&parent_path, name);
    // `-p` reports an existing folder (with its id) instead of failing.
    let args = vec![
        "mkdir".to_string(),
        "-p".to_string(),
        "--json".to_string(),
        target,
    ];
    let created = run_cli(app, cli_path, &args)
        .await
        .map_err(|err| explain_folder_limit(&err))
        .and_then(MkdirOutput::from_envelope)?;
    let folder = RemoteFolder {
        id: created.id,
        name: name.to_string(),
        files: 0,
        size: 0,
    };
    Ok((folder, created.created, parent_path))
}

/// Run a `--json` command and read its envelope; a failed run is its error
/// as `cli_error_text` says it. For actions whose errors the app explains
/// (`explain_folder_limit`, `explain_organize_error`).
async fn run_cli<I, S>(
    app: &AppHandle,
    cli_path: &Path,
    args: &[String],
) -> Result<Envelope<I, S>, String>
where
    I: serde::de::DeserializeOwned,
    S: serde::de::DeserializeOwned + Default,
{
    action_ok(cli::run_envelope(app, cli_path, args).await?)
}

/// The envelope of a run that worked, or its error (`cli_error_text`).
fn action_ok<I, S>(envelope: Envelope<I, S>) -> Result<Envelope<I, S>, String> {
    match &envelope.error {
        Some(error) => Err(cli_error_text(error)),
        None => Ok(envelope),
    }
}

/// The CLI's error as the app reports it (`CliError::message_for_app`),
/// with O2's code after it when the CLI's words don't carry it: the
/// explanations in Spanish look for it.
pub(crate) fn cli_error_text(error: &CliError) -> String {
    let text = error.message_for_app();
    match error.sapi_code.as_deref() {
        Some(code) if !error.session_ended() && !text.contains(code) => format!("{text} ({code})"),
        _ => text,
    }
}

/// O2 refusing a new folder because the account has as many as it allows
/// (`FOL-1035`): about 10,000, and those in the trash count until they're
/// deleted for good (checked on 2026-12-01: 957 folders taken to the trash
/// freed none; emptying it did). Said in Spanish, with what to do; the
/// CLI's words (with its own hint since 1.7.0) stay below.
pub(crate) fn explain_folder_limit(err: &str) -> String {
    if err.contains("FOL-1035") {
        format!(
            "O2 no deja crear más carpetas: la cuenta ha llegado a su máximo (unas 10.000, \
             y cuentan también las de la papelera). Para hacer hueco, borra carpetas que no \
             necesites y vacía la papelera (Papelera, en la barra lateral), o sube como .zip \
             las carpetas con muchas subcarpetas.\n{err}"
        )
    } else {
        err.to_string()
    }
}

#[derive(Serialize)]
pub struct CreatedFolder {
    pub folder: RemoteFolder,
    /// False when the folder already existed, so it may not be empty.
    pub created: bool,
}

#[tauri::command]
pub async fn create_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    parent_id: Option<u64>,
    parent_path: String,
    name: String,
    service: Service,
) -> Result<CreatedFolder, String> {
    let cli_path = state.cli.path_or_err()?;
    let (folder, created, parent_path) = for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        create_folder_inner(&app, &cli_path, parent_id, &parent_path, &name).await
    })
    .await?;
    // Música's folders, and what the other reads say, as they are now.
    state.listings.forget_reads();

    // A folder created by this command is empty, so opening it does not need
    // another whole-account `ls` (up to a minute on a large account).
    // In the window's account, where it was made.
    // By its ID and its path, as any folder listed (`put_folder`).
    if created {
        let empty = LsResponse {
            path: join_path(&parent_path, &name),
            folders: Vec::new(),
            files: Vec::new(),
        };
        state.listings.put_folder(folder.id, empty, service);
    }

    // Update the parent's cached listing instead of clearing every listing:
    // a new folder only changes the folder it was created in.
    let mut parent_keys = vec![format!("path:{parent_path}")];
    if let Some(id) = parent_id {
        parent_keys.push(format!("id:{id}"));
    }
    for key in parent_keys {
        state.listings.update(&key, service, |listing| {
            if !listing
                .folders
                .iter()
                .any(|existing| existing.id == folder.id)
            {
                listing.folders.push(folder.clone());
            }
        });
    }

    Ok(CreatedFolder { folder, created })
}

#[derive(Serialize, Default)]
pub struct UploadSummary {
    pub uploaded: u64,
    /// Already in O2 with the same name and size, so not uploaded again.
    pub skipped: u64,
    /// Left out of a folder because O2 never takes them (`o2_refuses`).
    pub left_out: u64,
    /// Symbolic links in a folder (uploaded as it is, or as a .zip), which
    /// aren't followed: what they point at didn't go up.
    pub links: u64,
    pub failed: Vec<String>,
    /// Files O2 already has with the same name and another size (`local`,
    /// `name`, `size`, `modified`, and the cloud's copy in `cloud`, the
    /// CLI's `existing`): not uploaded, for the user to choose to
    /// overwrite or skip.
    pub conflicts: Vec<crate::types::UploadConflict>,
    /// The name O2 gave a file kept next to the version it had.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_as: Option<String>,
    /// The uploads succeeded but the shared library could not be updated.
    pub library_warning: Option<String>,
}

impl UploadSummary {
    /// Count a failed upload of `local` (shown as `label`): a conflict if
    /// that's what it was, with the path to upload again if asked.
    fn fail(&mut self, label: &str, local: Option<&str>, err: &str) {
        match (transfer::conflict_of(err), local) {
            (Some(mut conflict), Some(local)) => {
                conflict.local = local.to_string();
                self.conflicts.push(conflict);
            }
            (Some(conflict), None) => self.failed.push(format!(
                "{label}: {}",
                transfer::conflict_message(&conflict)
            )),
            (None, _) => self.failed.push(format!("{label}: {err}")),
        }
    }

    /// `fail` for a file inside an uploaded folder: its conflict says the
    /// folder it was going to, where uploading it again must take it.
    fn fail_in(&mut self, label: &str, err: &str, folder_id: Option<u64>, folder_path: &str) {
        let conflicts = self.conflicts.len();
        self.fail(label, Some(label), err);
        if let Some(conflict) = self.conflicts.get_mut(conflicts) {
            conflict.folder_id = folder_id;
            conflict.folder_path = Some(folder_path.to_string());
        }
    }

    fn add(&mut self, outcome: &UploadOutcome) {
        match outcome {
            UploadOutcome::Uploaded => self.uploaded += 1,
            UploadOutcome::Skipped => self.skipped += 1,
        }
    }
}

fn is_hidden(entry: &walkdir::DirEntry) -> bool {
    if entry
        .file_name()
        .to_str()
        .is_some_and(|s| s.starts_with('.'))
    {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        if let Ok(metadata) = entry.metadata() {
            let attributes = metadata.file_attributes();
            if attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0 {
                return true;
            }
        }
    }
    false
}

/// What O2 never takes, so a folder upload leaves it out (counted, not
/// failed) instead of sending each file to be rejected: FrontPage's
/// `_vti_cnf` folders, whose files are a few lines of metadata named like
/// the page or image they're about (O2 checks that an image is one:
/// MED-1050), and `.tmp` files (MED-1000, whatever is in them; since CLI
/// 2.4.2 `upload` refuses them before sending, whatever their size, and
/// `upload-dir` fails them, which holds back a sync's `--delete`).
fn o2_refuses(name: &std::ffi::OsStr, is_dir: bool) -> bool {
    if is_dir {
        name.eq_ignore_ascii_case(FRONTPAGE_METADATA)
    } else {
        Path::new(name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tmp"))
    }
}

const FRONTPAGE_METADATA: &str = "_vti_cnf";

/// What a folder upload walks into: not what's hidden, nor a folder O2
/// never takes below the one chosen (it isn't even created in O2). Files
/// O2 never takes are passed over as they come.
fn walked_into(entry: &walkdir::DirEntry) -> bool {
    !is_hidden(entry)
        && !(entry.depth() > 0 && entry.file_type().is_dir() && o2_refuses(entry.file_name(), true))
}

/// The most folders an O2 account can have, the root aside, counting those
/// in the trash until it's emptied (`FOL-1035`). Measured by the CLI's
/// maintainer (2026-12-01): the 10,001st was refused.
const MAX_FOLDERS: usize = 10_000;

/// A remote path as the folder upload compares names (see
/// `transfer::name_key`): each step with its accents composed.
pub(crate) fn path_key(path: &str) -> String {
    path.split('/')
        .filter(|step| !step.is_empty())
        .map(transfer::name_key)
        .collect::<Vec<_>>()
        .join("/")
}

/// How many of the folders a folder upload goes through it would create:
/// `root` itself, as `root_name` in `target_path`, and `dirs` below it,
/// those not in `existing` (from `path_key`).
fn folders_to_create(
    root: &Path,
    target_path: &str,
    root_name: &str,
    dirs: &[&PathBuf],
    existing: &HashSet<String>,
) -> usize {
    let top = join_path(target_path, root_name);
    let mut count = usize::from(!existing.contains(&path_key(&top)));
    for dir in dirs {
        let Ok(rel) = dir.strip_prefix(root) else {
            continue;
        };
        let mut remote = top.clone();
        for step in rel.iter() {
            remote = join_path(&remote, &step.to_string_lossy());
        }
        if !existing.contains(&path_key(&remote)) {
            count += 1;
        }
    }
    count
}

/// Why an upload that needs `new` folders doesn't fit, if it doesn't: the
/// account has `live` and the trash `trashed`.
fn folder_room_problem(live: usize, trashed: usize, new: usize) -> Option<String> {
    if live + trashed + new <= MAX_FOLDERS {
        return None;
    }
    let trash = if trashed > 0 {
        format!(
            " y {} en la papelera (cuentan hasta que se vacía)",
            plural_es(trashed, "carpeta", "carpetas")
        )
    } else {
        String::new()
    };
    // The limit is on all the account has: fewer at a time doesn't help.
    let advice = if new > MAX_FOLDERS {
        "no cabe ni en una cuenta vacía. Súbela como .zip (Subir › Carpeta como .zip…), que no \
         gasta carpetas."
    } else {
        "se pararía a medias. Súbela como .zip (Subir › Carpeta como .zip…), que no gasta \
         carpetas, o haz hueco borrando carpetas y vaciando la papelera."
    };
    Some(format!(
        "No cabe: esta subida necesita {} nuevas en O2, pero la cuenta ya tiene {}{trash}, y O2 \
         no deja pasar de {} (FOL-1035) en toda la cuenta, sea en una subida o en varias: \
         {advice}",
        plural_es(new, "carpeta", "carpetas"),
        plural_es(live, "carpeta", "carpetas"),
        thousands(MAX_FOLDERS),
    ))
}

/// «archivo» after 1 and «archivos» after any other count: «1 de 1
/// archivo», «Carpeta completada (2 archivos)».
pub(crate) fn files_noun(count: u64) -> &'static str {
    if count == 1 { "archivo" } else { "archivos" }
}

/// `count` and the word, with Spanish thousands («9.884 carpetas»).
fn plural_es(count: usize, one: &str, many: &str) -> String {
    format!("{} {}", thousands(count), if count == 1 { one } else { many })
}

fn thousands(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

/// Refuse a folder upload that needs more folders than the account has
/// room for, as `upload-dir` does since CLI 1.7.1 (the app uploads a folder
/// its own way). The count is `du`'s, the one Inicio shows (live folders and
/// the trash's). Only a clear overflow refuses: the folders inside trashed
/// ones count too and `du` may not know them (`at_least`), but a non-empty
/// trash must not block uploads; if O2 cuts one short, FOL-1035 is handled
/// where it happens. If the account can't be counted the upload goes ahead.
async fn check_folder_room(
    app: &AppHandle,
    cli_path: &Path,
    root: &Path,
    target_path: &str,
    root_name: &str,
    dirs: &[&PathBuf],
) -> Result<(), String> {
    // Every folder of the account: `find ""` lists them all, with their
    // paths, in one call (and every file, which isn't needed here).
    let args = vec!["find".to_string(), String::new(), "--json".to_string()];
    let account = match cli::run_envelope_ok(app, cli_path, &args).await {
        Ok(found) => FindOutput::from_envelope(found),
        Err(err) if err == SESSION_EXPIRED => return Err(err),
        Err(_) => return Ok(()),
    };
    let existing: HashSet<String> = account
        .folders
        .iter()
        .map(|folder| path_key(&folder.path))
        .collect();
    let new = folders_to_create(root, target_path, root_name, dirs, &existing);
    if new == 0 {
        return Ok(());
    }
    let args: Vec<String> = ["du", "-d", "0", "--json"].map(String::from).into();
    let du: Envelope<serde_json::Value, home::DuSummary> =
        match cli::run_envelope_ok(app, cli_path, &args).await {
            Ok(du) => du,
            Err(err) if err == SESSION_EXPIRED => return Err(err),
            Err(_) => return Ok(()),
        };
    let Some(limit) = du.summary.folder_limit else {
        return Ok(());
    };
    match folder_room_problem_of(&limit, new) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// `folder_room_problem` for the count `du` gives.
fn folder_room_problem_of(limit: &home::FolderLimit, new: usize) -> Option<String> {
    let used = limit.used as usize;
    let trashed = (limit.trash.unwrap_or(0) as usize).min(used);
    folder_room_problem(used - trashed, trashed, new)
}

/// What a folder upload from `root` will find in it.
#[derive(Debug, Default)]
struct FolderScan {
    /// Files it sends.
    files: u64,
    /// Files it leaves out because O2 never takes them (`o2_refuses`),
    /// there or in a folder below.
    left_out: u64,
    /// Symbolic links it passes over: it follows none.
    links: u64,
    /// The folders below `root` it walks into.
    folders: u64,
    /// Their paths.
    dirs: Vec<PathBuf>,
    /// Those of them with a file to send, there or below.
    with_files: HashSet<PathBuf>,
}

fn scan_folder(root: &Path) -> FolderScan {
    let refused_below = |path: &Path| {
        path.strip_prefix(root)
            .ok()
            .is_some_and(|rel| rel.iter().any(|dir| o2_refuses(dir, true)))
    };
    let mut scan = FolderScan::default();
    for entry in WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !is_hidden(e))
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if entry.file_type().is_dir() {
            if !refused_below(path) {
                scan.folders += 1;
                scan.dirs.push(path.to_path_buf());
            }
        } else if entry.file_type().is_file() {
            let in_refused = path.parent().is_some_and(refused_below);
            if in_refused || o2_refuses(entry.file_name(), false) {
                scan.left_out += 1;
                continue;
            }
            scan.files += 1;
            for dir in path.ancestors().skip(1) {
                if dir == root || !scan.with_files.insert(dir.to_path_buf()) {
                    break;
                }
            }
        } else if entry.file_type().is_symlink() {
            scan.links += 1;
        }
    }
    scan
}

/// The files a folder upload from `root` sends, and those it leaves out.
#[cfg(test)]
fn count_folder_files(root: &Path) -> (u64, u64) {
    let scan = scan_folder(root);
    (scan.files, scan.left_out)
}

/// What a folder upload says of the files it left out, on a line of its
/// own (the row shows the first line; this one on hover).
fn left_out_note(left_out: u64) -> String {
    let (files, them) = if left_out == 1 {
        ("1 archivo".to_string(), "lo")
    } else {
        (format!("{left_out} archivos"), "los")
    };
    let cloud = crate::service::of_work().short();
    format!(
        "No se han subido {files} que {cloud} no acepta: temporales .tmp y metadatos de \
         FrontPage (carpetas {FRONTPAGE_METADATA}). {cloud} {them} rechaza siempre."
    )
}

/// What a folder upload (or a folder's .zip) says of the symbolic links it
/// didn't follow, on a line of its own as `left_out_note`.
fn links_note(links: u64) -> String {
    if links == 1 {
        "No se ha seguido 1 enlace simbólico: aquello a lo que apunta no se ha subido.".into()
    } else {
        format!(
            "No se han seguido {links} enlaces simbólicos: aquello a lo que apuntan no se ha subido."
        )
    }
}

/// A remote folder being uploaded into. `existing` is filled the first
/// time a file goes into it; a folder this upload created starts empty.
/// `logical` groups completed chunks under their logical file name, so a
/// Photos item can be skipped before exporting it from iCloud.
struct UploadTarget {
    id: Option<u64>,
    path: String,
    existing: Option<ExistingFiles>,
    logical: Option<ExistingFiles>,
    /// What listed, for the IDs of what is there (`ids_of`).
    files: Vec<RemoteFile>,
    /// Its subfolders, to go into one that is there under the same name
    /// (`name_key`) instead of making a twin.
    folders: Option<Vec<RemoteFolder>>,
}

impl UploadTarget {
    /// A folder this upload is going into: what's in it is asked for when
    /// needed.
    fn existing_folder(id: Option<u64>, path: String) -> Self {
        Self {
            id,
            path,
            existing: None,
            logical: None,
            files: Vec::new(),
            folders: None,
        }
    }

    /// A folder this upload made, or one found there (`created` false).
    fn made(id: u64, path: String, created: bool) -> Self {
        Self {
            id: Some(id),
            path,
            existing: created.then(ExistingFiles::new),
            logical: created.then(ExistingFiles::new),
            files: Vec::new(),
            folders: created.then(Vec::new),
        }
    }

    /// The subfolder named `name` (however its accents are encoded), if
    /// there is one.
    ///
    /// An error if its subfolders can't be listed: a folder that may be
    /// there isn't made again (a twin), and the listing is asked for again.
    async fn folder_named(
        &mut self,
        app: &AppHandle,
        cli_path: &Path,
        name: &str,
    ) -> Result<Option<RemoteFolder>, String> {
        if self.folders.is_none() {
            self.load(app, cli_path).await;
        }
        let Some(folders) = self.folders.as_ref() else {
            return Err(format!(
                "No se pudo leer «{}» para saber si «{name}» ya está dentro, y no se crea \
                 para no duplicarla.",
                self.path
            ));
        };
        let key = transfer::name_key(name);
        Ok(folders
            .iter()
            .find(|folder| transfer::name_key(&folder.name) == key)
            .cloned())
    }

    async fn existing(&mut self, app: &AppHandle, cli_path: &Path) -> &ExistingFiles {
        if self.existing.is_none() {
            self.load(app, cli_path).await;
        }
        self.existing.as_ref().unwrap()
    }

    async fn load(&mut self, app: &AppHandle, cli_path: &Path) {
        // A stale disk listing can miss files uploaded elsewhere; ask O2
        // before deciding whether a file is already in the target folder.
        let mut listing = fetch_listing(app, cli_path, self.id, Some(&self.path), false).await;
        if listing.as_ref().is_ok_and(|listing| listing.stale) {
            listing = fetch_listing(app, cli_path, self.id, Some(&self.path), true).await;
        }
        // Without a listing no file is skipped (O2 keeps one copy), so the
        // upload still goes; but its subfolders stay unknown (None), not
        // none: an empty guess would make a twin of any that is there.
        let (files, folders) = match listing {
            Ok(listing) => (listing.listing.files, Some(listing.listing.folders)),
            Err(_) => (Vec::new(), None),
        };
        self.logical = Some(transfer::logical_files_existing(&files));
        self.existing = Some(transfer::existing_files(&files));
        self.files = files;
        self.folders = folders;
    }

    /// The IDs of the file there with that name and size.
    fn ids_of(&self, name: &str, size: u64) -> Vec<u64> {
        transfer::existing_ids(&self.files, name, size)
    }

    fn has_logical(&self, name: &str, size: u64) -> bool {
        self.logical
            .as_ref()
            .is_some_and(|existing| transfer::already_uploaded(existing, name, size))
    }
}

/// Uploads change folder counts in many places, but clearing the whole
/// listing cache makes the next root open pay for the whole-account `ls`
/// again. Keep the saved listings and mark them stale: the UI shows them at
/// once and refreshes in the background.
fn invalidate_after_upload(state: &AppState) {
    state.account_changed();
}

/// How long the root folder's file IDs are taken as they were.
const ROOT_FOLDER_FILES_TTL: Duration = Duration::from_secs(5 * 60);

/// What goes in Cámara: everything that comes from a photo sync, together
/// (the user's rule, 2026-12-02). The root's listing has the files the
/// phone app syncs, which have no folder, and the files in the root folder
/// itself; of these, only what was uploaded from Photos. Any photo or video,
/// whatever its name: on 2026-12-01 two `@…_story_….jpg` the phone synced
/// and the `.mp4` uploaded from Photos were left out by the name rules.
struct CameraFilter {
    /// Files in the root folder itself (`ls / --folder-only`).
    in_root_folder: HashSet<u64>,
    /// Of those, uploaded from Photos (`UploadLibrary::photos_in_root`).
    photos_ids: HashSet<u64>,
    photos_names: HashSet<String>,
}

impl CameraFilter {
    fn is_camera(&self, file: &LogicalFile) -> bool {
        if camera::media_kind(&file.name).is_none() {
            return false;
        }
        let ids = || file.normal_id.into_iter().chain(file.parts.iter().map(|part| part.id));
        !ids().any(|id| self.in_root_folder.contains(&id))
            || ids().any(|id| self.photos_ids.contains(&id))
            || self.photos_names.contains(&transfer::name_key(&file.name))
    }
}

/// The `CameraFilter` for the root's listing, or none if the root folder
/// can't be listed (Cámara then goes by names, as before).
async fn camera_filter(
    app: &AppHandle,
    cli_path: &Path,
    state: &AppState,
    fresh: bool,
) -> Option<CameraFilter> {
    let service = state.work_service()?;
    let cached = state
        .root_folder_files
        .read()
        .unwrap()
        .as_ref()
        .filter(|(at, _, of)| !fresh && *of == service && at.elapsed() < ROOT_FOLDER_FILES_TTL)
        .map(|(_, ids, _)| ids.clone());
    let in_root_folder = match cached {
        Some(ids) => ids,
        None => {
            let args = vec![
                "ls".to_string(),
                "/".to_string(),
                "--folder-only".to_string(),
                "--json".to_string(),
            ];
            let started = state.listings.changes();
            let listing = run_ls(app, cli_path, &args).await.ok()?;
            let ids: HashSet<u64> = listing.files.iter().map(|file| file.id).collect();
            // Not kept if the session changed service meanwhile, nor if
            // the account changed (as `fetch_all_files`).
            let mut kept = state.root_folder_files.write().unwrap();
            if state.service() == Some(service) && state.listings.changes() == started {
                *kept = Some((Instant::now(), ids.clone(), service));
            }
            drop(kept);
            ids
        }
    };
    // What came from Photos, by the library of this account only.
    let (photos_ids, photos_names) = if library_is_for(state, Some(service)) {
        state.library.read().unwrap().photos_in_root()
    } else {
        Default::default()
    };
    Some(CameraFilter {
        in_root_folder,
        photos_ids,
        photos_names,
    })
}

fn new_upload_from_receipt(
    receipt: &transfer::UploadReceipt,
    name: String,
    captured_at: Option<i64>,
    source: &str,
    folder_id: Option<u64>,
    folder_path: String,
) -> Option<NewUpload> {
    if !matches!(receipt.outcome, UploadOutcome::Uploaded) {
        return None;
    }
    Some(NewUpload {
        sha256: receipt.sha256.clone()?,
        size: receipt.size,
        name,
        captured_at,
        source: source.to_string(),
        folder_id,
        folder_path,
        remote_id: receipt.remote_id,
        remote_name: receipt.remote_name.clone(),
    })
}

/// A directory of temporary files, removed when this goes out of scope (the
/// task that made it aborted included).
struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What an upload sent that the library has to know: the files (by hash)
/// and the IDs of those it found already in O2 to be from Photos. It is
/// recorded when this goes out of scope, whichever way the upload ends: it
/// returns, fails, or the task is aborted (pause, removal, quitting). Files
/// that already went up are in O2 whether or not the upload finished, and
/// the listings are stale either way.
struct SentFiles {
    uploads: Vec<NewUpload>,
    photos_ids: Vec<u64>,
    record: Option<Box<dyn FnOnce(Vec<NewUpload>, Vec<u64>) + Send>>,
}

impl SentFiles {
    fn new(app: &AppHandle, cli_path: &Path, service: Service) -> Self {
        let (app, cli_path) = (app.clone(), cli_path.to_path_buf());
        // The account the job runs in: a job only starts with its phone's
        // session (`run_job`).
        let phone = app.state::<AppState>().phone();
        Self::recording(move |uploads, photos_ids| {
            record_library_in_background(
                &app,
                &cli_path,
                uploads,
                photos_ids,
                service,
                phone.clone(),
            );
            invalidate_after_upload(&app.state::<AppState>());
        })
    }

    fn recording(record: impl FnOnce(Vec<NewUpload>, Vec<u64>) + Send + 'static) -> Self {
        Self {
            uploads: Vec::new(),
            photos_ids: Vec::new(),
            record: Some(Box::new(record)),
        }
    }
}

impl Drop for SentFiles {
    fn drop(&mut self) {
        if let Some(record) = self.record.take() {
            record(
                std::mem::take(&mut self.uploads),
                std::mem::take(&mut self.photos_ids),
            );
        }
    }
}

/// Where the library has a copy of the file `sha256`, in the account the
/// work running now is for: another service's library says nothing of it.
fn library_copy_folder(state: &AppState, sha256: &str) -> Option<String> {
    let library = state.library.read().unwrap();
    if !state
        .work_service()
        .is_none_or(|service| library.is_for(service, state.phone().as_deref()))
    {
        return None;
    }
    library
        .lookup_hash(sha256)
        .and_then(|entry| entry.copies.first().map(|copy| copy.folder_path.clone()))
}

/// The service of the queued job running now (`run_job` runs it with
/// `cli::for_service`), or else the session's: the account its uploads went
/// to, whose library records them.
fn job_service(state: &AppState) -> Service {
    state.work_service().unwrap_or_default()
}

/// Upload local files and folders into one O2 folder, in order. A queue
/// job does it with its one path (see `run_job`).
#[allow(clippy::too_many_arguments)]
async fn upload_paths(
    app: &AppHandle,
    state: &AppState,
    paths: Vec<String>,
    folder_id: Option<u64>,
    folder_path: String,
    transfer_ids: Vec<String>,
    known_hashes: Option<Vec<Option<String>>>,
    skip_known: Option<bool>,
    on_conflict: Option<String>,
    partial: &mut PartialTracker<'_>,
) -> Result<UploadSummary, String> {
    // What the user chose for files O2 has with another size: asked about
    // (reported in the summary) unless they said to overwrite or skip.
    let on_conflict = match on_conflict.as_deref() {
        Some("overwrite") => transfer::OnConflict::Overwrite,
        Some("skip") => transfer::OnConflict::Skip,
        Some("duplicate") => transfer::OnConflict::Duplicate,
        _ => transfer::OnConflict::Ask,
    };
    let cli_path = state.cli.path_or_err()?;
    ensure_session(app, &cli_path).await?;
    let mut summary = UploadSummary::default();
    let mut sent = SentFiles::new(app, &cli_path, job_service(state));
    let skip_known = skip_known.unwrap_or(false);
    let skip_empty = state.settings.read().unwrap().skip_empty_folders;

    let mut target = UploadTarget::existing_folder(folder_id, normalize_path(&folder_path));

    for (index, raw_path) in paths.into_iter().enumerate() {
        let known_sha256 = known_hashes
            .as_ref()
            .and_then(|hashes| hashes.get(index))
            .and_then(|hash| hash.as_deref());
        let transfer_id = transfer_ids
            .get(index)
            .cloned()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let path = PathBuf::from(&raw_path);
        let display_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| raw_path.clone());
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(err) => {
                transfer::emit_failed(app, &transfer_id, "upload", &display_name, &err.to_string());
                summary.failed.push(format!("{raw_path}: {err}"));
                continue;
            }
        };

        if meta.is_file() {
            if skip_known
                && let Some(hash) = known_sha256
                && let Some(folder) = library_copy_folder(state, hash)
            {
                let size = meta.len();
                let _ = app.emit(
                    "transfer-progress",
                    TransferProgress {
                        id: transfer_id.clone(),
                        kind: "upload".into(),
                        name: display_name.clone(),
                        phase: "done".into(),
                        current: 1,
                        total: 1,
                        bytes_done: size,
                        bytes_total: size,
                        message: format!("Ya estaba en O2 en {folder}; no se vuelve a subir"),
                    },
                );
                summary.skipped += 1;
                continue;
            }
            if on_conflict == transfer::OnConflict::Duplicate {
                let noted = partial.copy_before.clone();
                match transfer::upload_copy(
                    app,
                    &cli_path,
                    &path,
                    folder_id,
                    &transfer_id,
                    known_sha256,
                    noted,
                    |before| partial.note_copy(before),
                )
                .await
                {
                    Ok(receipt) => {
                        summary.add(&receipt.outcome);
                        if receipt.remote_name != display_name {
                            summary.kept_as = Some(receipt.remote_name.clone());
                        }
                        if let Some(upload) = new_upload_from_receipt(
                            &receipt,
                            display_name,
                            None,
                            "file",
                            folder_id,
                            target.path.clone(),
                        ) {
                            sent.uploads.push(upload);
                        }
                    }
                    Err(err) if err == SESSION_EXPIRED => return Err(err),
                    Err(err) => summary.fail(&raw_path, None, &err),
                }
                continue;
            }
            partial
                .before_upload(&display_name, meta.len(), folder_id, &target.path)
                .await;
            let existing = target.existing(app, &cli_path).await;
            match transfer::upload_one(
                app,
                &cli_path,
                &path,
                folder_id,
                transfer::APP_CHUNK_SIZE,
                &transfer_id,
                existing,
                known_sha256,
                on_conflict,
            )
            .await
            {
                Ok(receipt) => {
                    partial.done();
                    summary.add(&receipt.outcome);
                    if let Some(upload) = new_upload_from_receipt(
                        &receipt,
                        display_name,
                        None,
                        "file",
                        folder_id,
                        target.path.clone(),
                    ) {
                        sent.uploads.push(upload);
                    }
                }
                // The queue puts the job back and waits for a login.
                Err(err) if err == SESSION_EXPIRED => return Err(err),
                Err(err) => summary.fail(&raw_path, Some(&raw_path), &err),
            }
            continue;
        }

        if !meta.is_dir() {
            let err = "no es un archivo ni una carpeta";
            transfer::emit_failed(app, &transfer_id, "upload", &display_name, err);
            summary.failed.push(format!("{raw_path}: {err}"));
            continue;
        }

        // A whole folder would go up again next to itself.
        if on_conflict == transfer::OnConflict::Duplicate {
            let err = "«Conservar las dos» es solo para un archivo; no se ha subido nada.";
            transfer::emit_failed(app, &transfer_id, "upload", &display_name, err);
            summary.failed.push(format!("{raw_path}: {err}"));
            continue;
        }

        let root_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("carpeta")
            .to_string();
        let folder_transfer_id = transfer_id;
        // A big tree takes a while to walk: off the async runtime's threads.
        let scan_root = path.clone();
        let scan = tokio::task::spawn_blocking(move || scan_folder(&scan_root))
            .await
            .map_err(|err| format!("No se pudo leer la carpeta: {err}"))?;
        let (files_in_folder, left_out) = (scan.files, scan.left_out);
        summary.left_out += left_out;
        // The walk below passes over them; said at the end, with those.
        let links = scan.links;
        summary.links += links;
        // Folders with nothing to upload aren't created, if so set: they'd
        // only use up O2's limit of about 10,000.
        let empty_folders = if skip_empty {
            scan.folders - scan.with_files.len() as u64
        } else {
            0
        };
        let mut folder_done = 0u64;
        // Files not sent because O2 wouldn't create their folder (the
        // first refusal is kept to say why): not a disk that dropped out.
        let mut no_folder = 0u64;
        let mut folder_error: Option<String> = None;
        let folder_progress = |done: u64, phase: &str, message: String| {
            let _ = app.emit(
                "transfer-progress",
                TransferProgress {
                    id: folder_transfer_id.clone(),
                    kind: "upload".into(),
                    name: root_name.clone(),
                    phase: phase.into(),
                    current: done,
                    total: files_in_folder,
                    bytes_done: 0,
                    bytes_total: 0,
                    message,
                },
            );
        };
        folder_progress(0, "scan", format!("0 de {files_in_folder} {}", files_noun(files_in_folder)));
        // Folders it would make: O2 refuses the 10,001st, and an upload
        // that needs more than there is room for would stop half done.
        let to_make: Vec<&PathBuf> = scan
            .dirs
            .iter()
            .filter(|dir| !skip_empty || scan.with_files.contains(*dir))
            .collect();
        if let Err(err) =
            check_folder_room(app, &cli_path, &path, &target.path, &root_name, &to_make).await
        {
            // The queue puts the job back and waits for a login.
            if err == SESSION_EXPIRED {
                return Err(err);
            }
            folder_progress(0, "error", err.clone());
            summary.failed.push(format!("{raw_path}: {err}"));
            continue;
        }
        let failed_before = summary.failed.len();
        let found = match target.folder_named(app, &cli_path, &root_name).await {
            Ok(Some(folder)) => Ok((folder, false, target.path.clone())),
            Ok(None) => {
                create_folder_inner(app, &cli_path, target.id, &target.path, &root_name).await
            }
            Err(err) => Err(err),
        };
        let (root_folder, created, root_parent_path) = match found {
            Ok(found) => found,
            Err(err) => {
                folder_progress(0, "error", err.clone());
                summary.failed.push(format!("{raw_path}: {err}"));
                continue;
            }
        };

        let mut remote: HashMap<PathBuf, UploadTarget> = HashMap::new();
        remote.insert(
            path.clone(),
            UploadTarget::made(
                root_folder.id,
                join_path(&root_parent_path, &root_folder.name),
                created,
            ),
        );

        for entry in WalkDir::new(&path)
            .min_depth(1)
            .into_iter()
            .filter_entry(walked_into)
        {
            let entry = match entry {
                Ok(entry) => entry,
                Err(err) => {
                    // A row of its own: the files it hides are counted below.
                    transfer::emit_failed(
                        app,
                        &format!("{folder_transfer_id}/{}", uuid::Uuid::new_v4()),
                        "upload",
                        &raw_path,
                        &format!("No se pudo leer: {err}"),
                    );
                    summary.failed.push(format!("{raw_path}: {err}"));
                    continue;
                }
            };
            let local = entry.path().to_path_buf();
            let Some(parent) = local.parent() else {
                continue;
            };
            let Some(parent_target) = remote.get_mut(parent) else {
                // Its folder wasn't created in O2 (it failed, or had
                // nothing to upload), so neither is what goes in it. What O2
                // never takes is already in `left_out`.
                if entry.file_type().is_file() && !o2_refuses(entry.file_name(), false) {
                    no_folder += 1;
                }
                continue;
            };

            if entry.file_type().is_dir() {
                if skip_empty && !scan.with_files.contains(entry.path()) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                let saved_path = parent_target.path.clone();
                // One there with that name (accents either way) is the one.
                let found = match parent_target.folder_named(app, &cli_path, &name).await {
                    Ok(Some(folder)) => Ok((folder, false, saved_path)),
                    Ok(None) => {
                        // No id: this run made or found the parent a moment ago, so its path
                        // is current and needs no fresh `ls`.
                        create_folder_inner(app, &cli_path, None, &saved_path, &name).await
                    }
                    Err(err) => Err(err),
                };
                match found {
                    Ok((folder, created, parent_path)) => {
                        remote.insert(
                            local,
                            UploadTarget::made(
                                folder.id,
                                join_path(&parent_path, &folder.name),
                                created,
                            ),
                        );
                    }
                    Err(err) => {
                        folder_error.get_or_insert_with(|| err.clone());
                        summary.failed.push(format!("{}: {err}", local.display()))
                    }
                }
            } else if entry.file_type().is_file() {
                // Counted in `left_out`.
                if o2_refuses(entry.file_name(), false) {
                    continue;
                }
                // Named after the folder's, so the frontend shows it under it.
                let transfer_id = format!("{folder_transfer_id}/{}", uuid::Uuid::new_v4());
                let parent_id = parent_target.id;
                let parent_path = parent_target.path.clone();
                let file_name = entry.file_name().to_string_lossy().to_string();
                let file_size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                partial
                    .before_upload(&file_name, file_size, parent_id, &parent_path)
                    .await;
                let existing = parent_target.existing(app, &cli_path).await;
                match transfer::upload_one(
                    app,
                    &cli_path,
                    &local,
                    parent_id,
                    transfer::APP_CHUNK_SIZE,
                    &transfer_id,
                    existing,
                    None,
                    on_conflict,
                )
                .await
                {
                    Ok(receipt) => {
                        partial.done();
                        summary.add(&receipt.outcome);
                        if let Some(upload) = new_upload_from_receipt(
                            &receipt,
                            local
                                .file_name()
                                .map(|name| name.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            None,
                            "file",
                            parent_id,
                            parent_path.clone(),
                        ) {
                            sent.uploads.push(upload);
                        }
                    }
                    Err(err) if err == SESSION_EXPIRED => return Err(err),
                    Err(err) => {
                        let label = local.display().to_string();
                        summary.fail_in(&label, &err, parent_id, &parent_path)
                    }
                }
                folder_done += 1;
                folder_progress(
                    folder_done,
                    "upload",
                    format!("{folder_done} de {files_in_folder} {}", files_noun(files_in_folder)),
                );
            }
        }

        // A folder the disk couldn't give whole (it dropped out for a
        // moment) stops yielding its files: those never tried count as not
        // uploaded, so the folder doesn't look done and a retry sends them.
        let not_tried = files_in_folder.saturating_sub(folder_done + no_folder);
        if not_tried > 0 {
            summary.failed.push(format!(
                "{raw_path}: {not_tried} {} sin subir: no se pudo leer la carpeta entera",
                files_noun(not_tried)
            ));
        }
        let folder_failed = summary.failed.len() - failed_before;
        let omitted = left_out + links;
        let (phase, mut message) = if folder_failed == 0 && omitted > 0 {
            (
                "done",
                format!(
                    "Carpeta completada ({folder_done} {}; {omitted} {})",
                    files_noun(folder_done),
                    if omitted == 1 { "omitido" } else { "omitidos" }
                ),
            )
        } else if folder_failed == 0 {
            (
                "done",
                format!("Carpeta completada ({folder_done} {})", files_noun(folder_done)),
            )
        } else if not_tried > 0 {
            (
                "error",
                format!(
                    "{not_tried} de {files_in_folder} archivos sin subir: no se pudo leer la carpeta \
                     entera (¿se desconectó el disco?). «Reintentar» los sube."
                ),
            )
        } else if no_folder > 0 {
            (
                "error",
                format!(
                    "{no_folder} de {files_in_folder} archivos sin subir: O2 no ha dejado crear \
                     sus carpetas.\n{}",
                    folder_error.as_deref().unwrap_or_default()
                ),
            )
        } else {
            (
                "error",
                format!("{folder_failed} de {files_in_folder} archivos han fallado"),
            )
        };
        if left_out > 0 {
            message = format!("{message}\n{}", left_out_note(left_out));
        }
        if links > 0 {
            message = format!("{message}\n{}", links_note(links));
        }
        if empty_folders > 0 {
            message = format!(
                "{message}\nNo se han creado {empty_folders} carpetas sin nada que subir \
                 (Ajustes › «No crear carpetas vacías»)."
            );
        }
        folder_progress(folder_done, phase, message);
    }

    // `sent` records them, and the list shows the new files without waiting.
    Ok(summary)
}

#[derive(Serialize)]
pub struct PhotosAccess {
    pub available: bool,
    pub status: String,
}

#[tauri::command]
pub fn photos_access_status() -> PhotosAccess {
    PhotosAccess {
        available: photos::available(),
        status: photos::authorization_status(),
    }
}

#[tauri::command]
pub async fn photos_request_access() -> Result<PhotosAccess, String> {
    let status = photos::request_access().await?;
    Ok(PhotosAccess {
        available: photos::available(),
        status,
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn photos_list(
    state: State<'_, AppState>,
    media_type: Option<String>,
    min_size: Option<u64>,
    album_id: Option<String>,
    favorites_only: Option<bool>,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<photos::PhotoList, String> {
    photos::list(
        state.photo_details.clone(),
        media_type.as_deref().unwrap_or("video"),
        min_size.unwrap_or(0),
        album_id,
        favorites_only.unwrap_or(false),
        start_ms,
        end_ms,
        offset.unwrap_or(0),
        limit.unwrap_or(10_000),
    )
    .await
}

#[tauri::command]
pub async fn photos_albums() -> Result<photos::PhotoAlbums, String> {
    photos::albums().await
}

#[tauri::command]
pub async fn photos_thumbnail(
    asset_id: String,
    size: Option<u32>,
) -> Result<photos::PhotoThumbnail, String> {
    photos::thumbnail(&asset_id, size.unwrap_or(64)).await
}

#[tauri::command]
pub fn photos_cancel_export(transfer_id: String) -> bool {
    photos::cancel_export(&transfer_id)
}

pub(crate) fn safe_component(value: &str) -> String {
    let component: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    if component.is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        component
    }
}

/// Whether the library says `sha256` (so `size` bytes) from a photo
/// captured at `date` is already in the folder `folder_path` of the work's
/// account. The identity of a Photos file is its size, SHA-256 and capture
/// date, not its name: another photo with the same name is another file.
fn library_has_photo_in(
    state: &AppState,
    sha256: &str,
    size: u64,
    date: Option<i64>,
    folder_path: &str,
) -> bool {
    let library = state.library.read().unwrap();
    if !state
        .work_service()
        .is_none_or(|service| library.service() == service)
    {
        return false;
    }
    library.lookup_hash(sha256).is_some_and(|entry| {
        entry.size == size
            && (date.is_none() || entry.sources.iter().any(|s| s.captured_at == date))
            && entry
                .copies
                .iter()
                .any(|copy| copy.folder_path == folder_path)
    })
}

/// The same, before exporting the file (its hash isn't known yet): the
/// library recorded a file with this original name, size and capture date
/// in the folder. Only with a date: a bare name and size say too little.
fn library_has_fingerprint_in(
    state: &AppState,
    name: &str,
    size: u64,
    date: Option<i64>,
    folder_path: &str,
) -> bool {
    if date.is_none() || size == 0 {
        return false;
    }
    let library = state.library.read().unwrap();
    if !state
        .work_service()
        .is_none_or(|service| library.service() == service)
    {
        return false;
    }
    library
        .lookup_fingerprint(name, size, date)
        .iter()
        .any(|entry| {
            entry
                .copies
                .iter()
                .any(|copy| copy.folder_path == folder_path)
        })
}

/// One Photos upload job (see `upload_photos`): where it goes and what it
/// has done so far.
struct PhotosRun<'a, 'p> {
    app: &'a AppHandle,
    state: &'a AppState,
    cli_path: PathBuf,
    folder_id: Option<u64>,
    skip_known: bool,
    /// The iPhone's automatic copy: what the account has in any folder
    /// isn't sent.
    auto: bool,
    cache_root: PathBuf,
    target: UploadTarget,
    /// What an item is compared with (`account`).
    account: Option<same_photo::Account>,
    /// The last file skipped was found as something else sent it: O2's own
    /// app, not this one.
    foreign: bool,
    summary: UploadSummary,
    sent: SentFiles,
    partial: &'a mut PartialTracker<'p>,
}

/// How many files of the same size are downloaded to compare one photo with.
const ALIKE_AT_MOST: usize = 4;

impl PhotosRun<'_, '_> {
    /// The photos and videos a file may be already among: those of the folder
    /// it goes to or, for the automatic copy, of the whole account.
    async fn account(&mut self) -> &same_photo::Account {
        if self.account.is_none() {
            let (app, state) = (self.app, self.state);
            self.target.existing(app, &self.cli_path).await;
            let everywhere = if self.auto {
                fetch_all_files(app, state, &self.cli_path, false).await.ok()
            } else {
                None
            };
            let files = everywhere.as_deref().unwrap_or(&self.target.files);
            self.account = Some(same_photo::Account::new(files));
        }
        self.account.as_ref().unwrap()
    }

    /// The copies of `file` there surely are (`Account::same`), if any.
    async fn same(&mut self, file: &photos::PhotoAsset) -> Vec<RemoteFile> {
        self.account()
            .await
            .same(&shot_of(file))
            .into_iter()
            .cloned()
            .collect()
    }

    /// `name` isn't sent: it is in O2, in the folder `elsewhere` if not in
    /// the one it was going to.
    fn skip(&mut self, transfer_id: &str, name: &str, size: u64, elsewhere: Option<&str>) {
        let message = match elsewhere.filter(|folder| *folder != self.target.path) {
            Some(folder) => format!("Ya estaba en O2 en {folder}; no se vuelve a subir"),
            None => "Ya estaba en O2; no se vuelve a subir".to_string(),
        };
        let _ = self.app.emit(
            "transfer-progress",
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.into(),
                phase: "done".into(),
                current: 1,
                total: 1,
                bytes_done: size,
                bytes_total: size,
                message,
            },
        );
        self.summary.skipped += 1;
    }

    /// `skip`, for the copies of it found in O2. Those in the root came from
    /// Photos for Cámara, whatever put them there.
    fn skip_for(&mut self, transfer_id: &str, name: &str, size: u64, copies: &[RemoteFile]) {
        let folder = |file: &RemoteFile| folder_of(file.path.as_deref().unwrap_or("/")).to_string();
        self.foreign = true;
        self.sent
            .photos_ids
            .extend(copies.iter().filter(|file| folder(file) == "/").map(|file| file.id));
        self.skip(transfer_id, name, size, copies.first().map(folder).as_deref());
    }

    /// The file in O2 with the content of the one at `path` (`sha256`), among
    /// those of its size that have nothing else in common with it
    /// (`Account::alike`). O2 doesn't say a file's hash: what this app didn't
    /// send is downloaded to know it. One that can't be isn't the same.
    async fn same_inside(
        &mut self,
        file: &photos::PhotoAsset,
        sha256: &str,
        temp_root: &Path,
    ) -> Option<RemoteFile> {
        let alike: Vec<RemoteFile> = self
            .account()
            .await
            .alike(&shot_of(file))
            .into_iter()
            .take(ALIKE_AT_MOST)
            .cloned()
            .collect();
        for other in alike {
            let known = library_is_for(self.state, self.state.work_service())
                .then(|| self.state.library.read().unwrap().hash_of(other.id))
                .flatten();
            let hash = match known {
                Some(hash) => Some(hash),
                None => {
                    let copy = temp_root.join(format!("o2-{}", other.id));
                    let hash = match library::download_quietly(
                        self.app,
                        &self.cli_path,
                        other.id,
                        &copy,
                    )
                    .await
                    {
                        Ok(()) => transfer::sha256_file(&copy).await.ok(),
                        Err(_) => None,
                    };
                    let _ = tokio::fs::remove_file(&copy).await;
                    hash
                }
            };
            if hash.is_some_and(|hash| hash == sha256) {
                return Some(other);
            }
        }
        None
    }

    /// Upload one file of a Photos item: `file` is its primary file or one
    /// of the secondary ones (`kind`, see `photos::PhotoExtra`), with the
    /// name PhotoKit gives it. It goes up as `photos::dated_name` of that.
    /// Only a lost session is an error here; the rest goes in the summary.
    async fn upload(
        &mut self,
        transfer_id: &str,
        file: &photos::PhotoAsset,
        kind: i32,
        name: String,
    ) -> Result<(), String> {
        let (app, state) = (self.app, self.state);
        let transfer_id = transfer_id.to_string();

        if file.size > 0 {
            let already_uploaded = {
                let existing = self.target.existing(app, &self.cli_path).await;
                transfer::already_uploaded(existing, &name, file.size)
            };
            if already_uploaded
                || self.target.has_logical(&name, file.size)
                // Uploaded before, under the name it had then.
                || library_has_fingerprint_in(
                    state,
                    &file.name,
                    file.size,
                    file.date,
                    &self.target.path,
                )
            {
                // It is there, so it came from Photos for Cámara whether or
                // not the library recorded the upload that put it there.
                if self.target.path == "/" {
                    self.sent
                        .photos_ids
                        .extend(self.target.ids_of(&name, file.size));
                }
                self.skip(&transfer_id, &name, file.size, None);
                return Ok(());
            }
            // Sent by O2's own app, or with another name.
            let copies = self.same(file).await;
            if !copies.is_empty() {
                self.skip_for(&transfer_id, &name, file.size, &copies);
                return Ok(());
            }
        }

        if file.size > 0 {
            let needed = file.size.saturating_add(PHOTOS_FREE_SPACE_MARGIN);
            if let Some(free) = free_disk_space(self.cache_root.parent().unwrap_or(&self.cache_root))
                && free < needed
            {
                let message = format!(
                    "Espacio libre insuficiente: se necesitan {} MB y quedan {} MB",
                    needed / (1024 * 1024),
                    free / (1024 * 1024)
                );
                transfer::emit_failed(app, &transfer_id, "upload", &name, &message);
                self.summary.failed.push(format!("{name}: {message}"));
                return Ok(());
            }
        }

        let temp_root = self.cache_root.join(safe_component(&transfer_id));
        if let Err(err) = tokio::fs::create_dir_all(&temp_root).await {
            transfer::emit_failed(app, &transfer_id, "upload", &name, &err.to_string());
            self.summary.failed.push(format!("{name}: {err}"));
            return Ok(());
        }
        // Gone with this file whichever way it ends: a job removed (or
        // paused) while it uploads aborts the task before any removal below.
        let _temp = RemoveOnDrop(temp_root.clone());
        let destination = temp_root.join(&name);

        if let Err(err) = photos::export(
            app.clone(),
            transfer_id.clone(),
            photos::PhotoAsset {
                name: name.clone(),
                ..file.clone()
            },
            kind,
            destination.clone(),
        )
        .await
        {
            // iCloud, out of reach. With no way to O2 either, it isn't the
            // photo's fault: it waits for one, as the rest do.
            let err = if err == NO_CONNECTION {
                checked_session(app, &self.cli_path).await?;
                "No se ha podido traer de iCloud. Comprueba la conexión a Internet.".to_string()
            } else {
                err
            };
            transfer::emit_failed(app, &transfer_id, "upload", &name, &err);
            self.summary.failed.push(format!("{name}: {err}"));
            let _ = tokio::fs::remove_dir_all(&temp_root).await;
            return Ok(());
        }

        // Hashing is only worth it before the upload for files that read
        // quickly; for a large video the chunked upload computes the same
        // SHA-256 while splitting it anyway.
        let exported_size = std::fs::metadata(&destination)
            .map(|meta| meta.len())
            .unwrap_or(file.size);
        let same_size_exists = library_is_for(state, state.work_service())
            && state.library.read().unwrap().has_size(exported_size);
        let sha256 = if transfer::should_hash_before_upload(exported_size, same_size_exists) {
            transfer::sha256_file(&destination).await.ok()
        } else {
            None
        };
        // The same size, SHA-256 and capture date already in this folder:
        // the same file, whatever it was called.
        let in_folder = sha256.as_deref().is_some_and(|hash| {
            library_has_photo_in(state, hash, exported_size, file.date, &self.target.path)
        });
        let elsewhere = if self.skip_known && !in_folder {
            sha256
                .as_deref()
                .and_then(|hash| library_copy_folder(state, hash))
        } else {
            None
        };
        if in_folder || elsewhere.is_some() {
            self.skip(&transfer_id, &name, file.size, elsewhere.as_deref());
            let _ = tokio::fs::remove_dir_all(&temp_root).await;
            return Ok(());
        }
        // What it weighs is known for sure now, which Photos may not have
        // said, or not right.
        let exported = photos::PhotoAsset {
            size: exported_size,
            ..file.clone()
        };
        if exported_size != file.size {
            let copies = self.same(&exported).await;
            if !copies.is_empty() {
                self.skip_for(&transfer_id, &name, exported_size, &copies);
                let _ = tokio::fs::remove_dir_all(&temp_root).await;
                return Ok(());
            }
        }
        if let Some(hash) = &sha256
            && let Some(copy) = self.same_inside(&exported, hash, &temp_root).await
        {
            // Noted as this photo, so that it isn't downloaded to compare
            // it again.
            let path = copy.path.as_deref().unwrap_or("/");
            self.sent.uploads.push(NewUpload {
                sha256: hash.clone(),
                size: exported_size,
                name: file.name.clone(),
                captured_at: file.date,
                source: "photos".into(),
                folder_id: None,
                folder_path: folder_of(path).to_string(),
                remote_id: Some(copy.id),
                remote_name: copy.name.clone(),
            });
            self.skip_for(&transfer_id, &name, exported_size, std::slice::from_ref(&copy));
            let _ = tokio::fs::remove_dir_all(&temp_root).await;
            return Ok(());
        }

        self.partial
            .before_upload(&name, exported_size, self.folder_id, &self.target.path)
            .await;
        let existing = self.target.existing(app, &self.cli_path).await;
        match transfer::upload_one(
            app,
            &self.cli_path,
            &destination,
            self.folder_id,
            transfer::APP_CHUNK_SIZE,
            &transfer_id,
            existing,
            sha256.as_deref(),
            // Exported to a temporary file: reported, not offered again.
            transfer::OnConflict::Ask,
        )
        .await
        {
            Ok(receipt) => {
                self.partial.done();
                self.summary.add(&receipt.outcome);
                // Recorded with the name Photos has for it, which is what a
                // later look for the same item finds it by.
                match new_upload_from_receipt(
                    &receipt,
                    file.name.clone(),
                    file.date,
                    "photos",
                    self.folder_id,
                    self.target.path.clone(),
                ) {
                    Some(upload) => self.sent.uploads.push(upload),
                    // No hash to record it by (or O2 had it): still from
                    // Photos, by the ID of its copy.
                    None if self.target.path == "/" => {
                        self.sent.photos_ids.extend(receipt.remote_id)
                    }
                    None => {}
                }
            }
            Err(err) if err == SESSION_EXPIRED => {
                let _ = tokio::fs::remove_dir_all(&temp_root).await;
                return Err(err);
            }
            Err(err) => self.summary.fail(&name, None, &err),
        }
        let _ = tokio::fs::remove_dir_all(&temp_root).await;
        Ok(())
    }
}

/// How the iPhone's automatic copy uploads (`ios_backup`).
#[derive(Clone, Copy)]
struct Auto {
    /// The videos of the Live Photos too.
    live_videos: bool,
}

impl Auto {
    fn chosen(app: &AppHandle) -> Self {
        #[cfg(target_os = "ios")]
        let live_videos = crate::ios_backup::live_videos(app);
        #[cfg(not(target_os = "ios"))]
        let live_videos = {
            let _ = app;
            false
        };
        Self { live_videos }
    }
}

/// Export selected Photos originals (including iCloud-only ones) to the
/// app cache and upload them through the same queue and chunking as local
/// files. Each goes up as `photos::dated_name` (the original name plus the
/// capture date), so two different photos with one name both go up; one
/// that is already in the folder, whoever sent it (`same_photo`), is
/// skipped, before downloading it from iCloud when that can be told.
/// An item can have more than one file: a Live Photo's video and the RAW of
/// a RAW+JPEG pair go up too, next to the photo, with the same date.
///
/// `auto` is the iPhone's automatic copy: nothing the account has in any
/// folder goes up, and a Live Photo's video only as the user chose.
#[allow(clippy::too_many_arguments)]
async fn upload_photos(
    app: &AppHandle,
    state: &AppState,
    asset_ids: Vec<String>,
    folder_id: Option<u64>,
    folder_path: String,
    transfer_ids: Vec<String>,
    auto: Option<Auto>,
    partial: &mut PartialTracker<'_>,
) -> Result<UploadSummary, String> {
    if !photos::available() {
        return Err("Subir desde Fotos solo está disponible en macOS.".into());
    }
    let cli_path = state.cli.path_or_err()?;
    // Exporting an iCloud original can take a long time; don't start it if
    // the O2 session is already gone.
    ensure_session(app, &cli_path).await?;
    // Use the latest shared snapshots, but never block an upload when the
    // library cannot be reached.
    let _ = ensure_library_synced(app, state, &cli_path, false).await;
    let mut run = PhotosRun {
        app,
        state,
        cli_path: cli_path.clone(),
        folder_id,
        skip_known: auto.is_some(),
        auto: auto.is_some(),
        cache_root: transfer::app_cache_dir(app)?.join("photos"),
        target: UploadTarget::existing_folder(folder_id, normalize_path(&folder_path)),
        account: None,
        foreign: false,
        summary: UploadSummary {
            uploaded: 0,
            skipped: 0,
            left_out: 0,
            links: 0,
            failed: Vec::new(),
            conflicts: Vec::new(),
            kept_as: None,
            library_warning: None,
        },
        sent: SentFiles::new(app, &cli_path, job_service(state)),
        partial,
    };

    for (index, asset_id) in asset_ids.into_iter().enumerate() {
        let transfer_id = transfer_ids
            .get(index)
            .cloned()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let asset = match photos::asset(&asset_id).await {
            Ok(asset) => asset,
            Err(err) => {
                transfer::emit_failed(app, &transfer_id, "upload", &asset_id, &err);
                run.summary.failed.push(format!("{asset_id}: {err}"));
                continue;
            }
        };
        // The primary file first, then the Live Photo's video and the RAW.
        let mut files = vec![(0, asset.clone())];
        match photos::extras(&asset_id).await {
            Ok(extras) => files.extend(extras.iter().map(|e| (e.kind, e.as_asset(&asset)))),
            Err(err) => run
                .summary
                .failed
                .push(format!("{}: no se han podido leer sus archivos asociados: {err}", asset.name)),
        }
        let mut used = HashSet::new();
        run.foreign = false;
        for (kind, file) in files {
            // A Live Photo O2's app sent went without its video: it isn't
            // sent now, on its own.
            if kind == photos::PAIRED_VIDEO
                && auto.is_some_and(|auto| !auto.live_videos || run.foreign)
            {
                continue;
            }
            let mut name = photos::safe_file_name(&photos::dated_name(&file.name, file.date));
            // Two files of one item with one name (a RAW named like its
            // JPEG): the later one is told apart by what it is.
            if !used.insert(transfer::name_key(&name)) {
                let marker = if kind == 2 { "_raw" } else { "_video" };
                name = match name.rsplit_once('.') {
                    Some((stem, ext)) => format!("{stem}{marker}.{ext}"),
                    None => format!("{name}{marker}"),
                };
                used.insert(transfer::name_key(&name));
            }
            run.upload(&transfer_id, &file, kind, name).await?;
        }
    }

    // `run.sent` records them when it goes out of scope, and the list shows
    // the new files without waiting.
    let PhotosRun { summary, .. } = run;
    Ok(summary)
}

/// Download one file, as a queue job (see `run_job`).
async fn download_file(
    app: &AppHandle,
    state: &AppState,
    args: &crate::queue::DownloadArgs,
    transfer_id: &str,
) -> Result<(), String> {
    let crate::queue::DownloadArgs {
        id,
        name,
        dest,
        chunked,
        cli_split,
        manifest_id,
        parts,
        size,
        folder_id,
        folder_path,
        overwrite,
    } = args.clone();
    let cli_path = state.cli.path_or_err()?;
    ensure_session(app, &cli_path).await?;
    let mut dest = PathBuf::from(dest);
    // O2 accepts names that Windows rejects. Keep the chosen folder, but
    // make the file name safe for this platform.
    let Some(file_name) = dest.file_name().and_then(|name| name.to_str()) else {
        return Err("La ruta de destino no tiene nombre de archivo".into());
    };
    let safe_name = transfer::download_file_name(file_name);
    if safe_name != file_name {
        dest.set_file_name(safe_name);
    }
    let transfer_id = transfer_id.to_string();
    // The save dialog asks before replacing, and the name there is the
    // user's; downloads into a chosen folder go under the remote name, which
    // mustn't take them out of it, and never replace anything.
    let into_folder = !overwrite.unwrap_or(false);
    let result = if into_folder && !transfer::download_keeps_to_folder(&dest, &name) {
        Err(format!(
            "El nombre «{name}» llevaría la descarga fuera de la carpeta elegida; no se ha descargado."
        ))
    } else if into_folder && transfer::already_downloaded(&dest, size) {
        // Put in place by a run the queue didn't get to record (the app
        // closing, a pause), or there from before: nothing to fetch.
        transfer::emit(
            app,
            TransferProgress {
                id: transfer_id.clone(),
                kind: "download".into(),
                name: name.clone(),
                phase: "done".into(),
                current: 1,
                total: 1,
                bytes_done: size.unwrap_or(0),
                bytes_total: size.unwrap_or(0),
                message: "Ya estaba descargado".into(),
            },
        );
        Ok(())
    } else if into_folder && dest.exists() {
        Err(format!("{} ya existe en esa carpeta", dest.display()))
    } else if cli_split.unwrap_or(false) {
        let target = transfer::split_target(folder_id, folder_path.as_deref(), &name);
        let parts = parts.unwrap_or_default();
        transfer::download_cli_split(
            app,
            &cli_path,
            &target,
            manifest_id,
            &parts,
            &name,
            size,
            &dest,
            &transfer_id,
        )
        .await
    } else if chunked {
        match manifest_id {
            Some(manifest_id) => {
                transfer::download_chunked(
                    app,
                    &cli_path,
                    folder_id,
                    manifest_id,
                    &parts.unwrap_or_default(),
                    &name,
                    &dest,
                    &transfer_id,
                )
                .await
            }
            None => Err("Este archivo no tiene manifiesto".to_string()),
        }
    } else {
        transfer::download_normal(app, &cli_path, id, size, &dest, &transfer_id, &name).await
    };
    // Not for a session that ended or that the CLI can't read: the job goes
    // back to wait (`stopped_job`), and its row isn't a failed one.
    if let Err(err) = &result
        && err != SESSION_EXPIRED
        && !crate::cli_schema::unreadable_session(err)
    {
        transfer::emit_failed(app, &transfer_id, "download", &name, err);
    }
    result
}

/// The thumbnail and preview of one file, from `o2cloud thumbnails`, as the
/// front reads them.
#[derive(Debug, Serialize, PartialEq)]
pub struct FileThumbnail {
    pub id: u64,
    /// O2's kind: "picture", "video", "file"…
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub thumbnail: Option<String>,
    pub preview: Option<String>,
}

/// A file as `o2cloud thumbnails --json` gives it (schema 2): in the order
/// asked for, without those O2 didn't return.
#[derive(Deserialize)]
struct ThumbnailItem {
    #[serde(flatten)]
    item: Item,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    preview: Option<String>,
}

/// What the front reads of `thumbnails`' items; one with no ID is left out.
fn file_thumbnails_of(items: Vec<ThumbnailItem>) -> Vec<FileThumbnail> {
    items
        .into_iter()
        .filter_map(|t| {
            Some(FileThumbnail {
                id: t.item.id()?,
                kind: t.item.media_type,
                thumbnail: t.thumbnail,
                preview: t.preview,
            })
        })
        .collect()
}

/// How many files one `thumbnails` call asks for: the rows on screen.
const THUMBNAILS_PER_CALL: usize = 200;

/// Signed links to the thumbnails and previews of the files `ids` (photos,
/// videos and PDFs have them). Files without one come with `null`; files
/// O2 doesn't return (still processing, gone) are left out.
#[tauri::command]
pub async fn file_thumbnails(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<Vec<FileThumbnail>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    thumbnails_of(&app, &state.cli.path_or_err()?, &ids).await
}

pub(crate) async fn thumbnails_of(
    app: &AppHandle,
    cli_path: &Path,
    ids: &[u64],
) -> Result<Vec<FileThumbnail>, String> {
    let mut args = vec!["thumbnails".to_string()];
    args.extend(ids.iter().take(THUMBNAILS_PER_CALL).map(u64::to_string));
    args.push("--json".into());
    let thumbnails: Envelope<ThumbnailItem, serde_json::Value> =
        cli::run_envelope_ok(app, cli_path, &args).await?;
    Ok(only_o2_links(file_thumbnails_of(thumbnails.items)))
}

/// Only the services' own HTTPS links reach the page, as for the slideshow.
fn only_o2_links(thumbnails: Vec<FileThumbnail>) -> Vec<FileThumbnail> {
    let o2 = |url: Option<String>| url.filter(|u| service::is_cloud_url(u));
    thumbnails
        .into_iter()
        .map(|t| FileThumbnail {
            thumbnail: o2(t.thumbnail),
            preview: o2(t.preview),
            ..t
        })
        .collect()
}

// ---------- The transfer queue's jobs ----------

/// Whether `file` belongs to `name` stored in parts: one of the CLI's
/// (`name.001`…) or the app's (`name.o2part.001`…), or their manifest.
/// Names are compared as O2 keeps them (`transfer::name_key`): a local
/// name with an emoji is listed without it.
fn part_of(file: &str, name: &str) -> bool {
    let key = transfer::name_key(name);
    let file = transfer::name_key(file);
    file == format!("{key}.o2split.json")
        || file == format!("{key}.o2manifest.json")
        || transfer::cli_part_name(&file).is_some_and(|(base, _)| base == key)
        || transfer::split_part_name(&file).is_some_and(|(base, _)| base == key)
}

/// Notes, for the queue, the file of a job that goes up in parts and the
/// parts of its name its folder already had: what to take to the trash if
/// the job is removed half-way (see `queue_remove`).
pub(crate) struct PartialTracker<'a> {
    app: &'a AppHandle,
    cli_path: &'a Path,
    job_id: &'a str,
    /// The files it began to send in parts and didn't finish, each with
    /// what its folder had before (a resumed upload keeps its first note).
    noted: Vec<crate::queue::PartialUpload>,
    /// The file in parts going up now: its name and folder.
    current: Option<(String, Option<u64>)>,
    /// `Job::copy_before`.
    copy_before: Option<Vec<u64>>,
}

impl<'a> PartialTracker<'a> {
    fn new(
        app: &'a AppHandle,
        cli_path: &'a Path,
        job_id: &'a str,
        noted: Vec<crate::queue::PartialUpload>,
    ) -> Self {
        Self {
            app,
            cli_path,
            job_id,
            noted,
            current: None,
            copy_before: None,
        }
    }

    /// Before keeping both: see `Job::copy_before`.
    fn note_copy(&mut self, before: &[u64]) {
        self.copy_before = Some(before.to_vec());
        let queue = &self.app.state::<AppState>().queue;
        queue.set_copy_before(self.app, self.job_id, before.to_vec());
    }

    /// Before uploading `name` (`size` bytes) to `folder_id`.
    async fn before_upload(
        &mut self,
        name: &str,
        size: u64,
        folder_id: Option<u64>,
        folder_path: &str,
    ) {
        self.current = None;
        // Up to 4 GiB it may go whole or in parts (`transfer::goes_in_parts`):
        // noted all the same, as a whole file is never taken for its parts.
        if transfer::goes_whole(size) {
            return;
        }
        if self
            .noted
            .iter()
            .any(|noted| noted.name == name && noted.folder_id == folder_id)
        {
            self.current = Some((name.to_string(), folder_id));
            return;
        }
        // Without knowing what was there before, nothing can safely go to
        // the trash later: then nothing is noted.
        let Ok(files) = transfer::current_folder_files(self.app, self.cli_path, folder_id).await
        else {
            return;
        };
        self.current = Some((name.to_string(), folder_id));
        self.noted.push(crate::queue::PartialUpload {
            name: name.to_string(),
            folder_id,
            folder_path: folder_path.to_string(),
            before: files
                .iter()
                .filter(|file| part_of(&file.name, name))
                .map(|file| file.id)
                .collect(),
            size,
        });
        let queue = &self.app.state::<AppState>().queue;
        queue.set_partials(self.app, self.job_id, self.noted.clone());
    }

    /// The file went up whole: nothing of it to clean up.
    fn done(&mut self) {
        let Some((name, folder_id)) = self.current.take() else {
            return;
        };
        self.noted
            .retain(|noted| !(noted.name == name && noted.folder_id == folder_id));
        let queue = &self.app.state::<AppState>().queue;
        queue.set_partials(self.app, self.job_id, self.noted.clone());
    }
}

/// The parts of `partial`'s file that weren't there before its upload
/// started. None if the file is there whole after all, whoever finished
/// it (the stop came too late, or another job sent the rest): a manifest
/// of it that wasn't there before, or one copy of each part adding up to
/// its size.
fn parts_to_trash(files: &[RemoteFile], partial: &crate::queue::PartialUpload) -> Vec<u64> {
    let ours: Vec<&RemoteFile> = files
        .iter()
        .filter(|file| part_of(&file.name, &partial.name))
        .collect();
    let new = |file: &&&RemoteFile| !partial.before.contains(&file.id);
    if ours
        .iter()
        .filter(new)
        .any(|file| file.name.ends_with(".json"))
    {
        return Vec::new();
    }
    let mut parts: HashMap<&str, u64> = HashMap::new();
    for file in ours.iter().filter(|file| !file.name.ends_with(".json")) {
        let size = parts.entry(file.name.as_str()).or_default();
        *size = (*size).max(file.size.unwrap_or(0));
    }
    if partial.size > 0 && parts.values().sum::<u64>() >= partial.size {
        return Vec::new();
    }
    ours.iter().filter(new).map(|file| file.id).collect()
}

/// What `trash_partial` did with the parts of an upload.
#[derive(Debug, Default, PartialEq)]
struct PartsTrashed {
    /// How many went to the trash.
    trashed: usize,
    /// Why some stay although they could go: the CLI took something else of
    /// their ID (`taken_instead`).
    left: Vec<String>,
    /// Some may still be where they were, for another go to take: their
    /// folder couldn't be listed, or an `rm` didn't take them all (no
    /// session, no network, the service failing).
    pending: bool,
}

impl PartsTrashed {
    /// Nothing could be tried: all of them are still to go.
    fn pending() -> Self {
        Self {
            pending: true,
            ..Self::default()
        }
    }
}

/// Whether `error`, a folder's listing by its ID that failed
/// (`transfer::current_folder_files`), is the CLI saying there is no such
/// folder (`not_found`, in its words: `ls-folder-id-gone.json`): trashed
/// or deleted since, with what it had.
fn folder_gone(error: &str) -> bool {
    error.starts_with("Not found: there is no folder with the ID ")
}

/// Move to O2's trash what `partial`'s upload sent: its parts, each by its
/// file ID (`file:<id>`).
async fn trash_partial(
    app: &AppHandle,
    cli_path: &Path,
    partial: &crate::queue::PartialUpload,
) -> PartsTrashed {
    let files = match transfer::current_folder_files(app, cli_path, partial.folder_id).await {
        Ok(files) => files,
        // Its parts went with the folder: none left to take.
        Err(error) if folder_gone(&error) => return PartsTrashed::default(),
        Err(_) => return PartsTrashed::pending(),
    };
    let parts = parts_to_trash(&files, partial);
    trash_parts(&parts, |args| async move {
        cli::run_envelope(app, cli_path, &args).await
    })
    .await
}

/// `trash_partial`'s `rm`s, each run by `rm` (its arguments): in batches as
/// `rm_files` does, but one after another, in this task (`for_service`'s
/// `--service` is this task's only).
async fn trash_parts<R, F>(parts: &[u64], rm: R) -> PartsTrashed
where
    R: Fn(Vec<String>) -> F,
    F: std::future::Future<Output = RmRun>,
{
    let mut done = PartsTrashed::default();
    for batch in parts.chunks(RM_BATCH) {
        let left = rm_left(batch, rm(rm_args(batch)).await);
        done.trashed += batch.len() - left.failed.len();
        // Another go is no use for those something else was taken for.
        done.pending |= left.failed.len() > left.taken_instead.len();
        done.left.extend(left.taken_instead);
        if left.session_ended {
            // Nor were the batches after this one.
            done.pending = true;
            break;
        }
    }
    done
}

/// What taking jobs out of the queue did with the parts they had sent.
/// Those that stay for now (`kept`, `pending`) aren't forgotten: the queue
/// keeps them (`QueueView::cleanups`) for another go (`retry_cleanups`).
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Cleanup {
    /// Parts taken to O2's trash.
    trashed: usize,
    /// Uploads whose parts stay, because another job of the queue may carry
    /// on from them, or because they are in another service's account than
    /// the session's (`kept_in`).
    kept: usize,
    /// The service whose account keeps the parts of an upload (counted in
    /// `kept`) because the session is another's: only a session there can
    /// take them to its trash.
    #[serde(skip_serializing_if = "Option::is_none")]
    kept_in: Option<Service>,
    /// Uploads whose parts couldn't go to the trash now (`PartsTrashed`'s
    /// `pending`: no session, no network, the service failing).
    pending: usize,
    /// Why some parts stay although they could go: the CLI took something
    /// else of their ID (`trash_parts`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left: Vec<String>,
}

impl Cleanup {
    /// The parts of `count` uploads stay in `service`'s account.
    fn kept_in(&mut self, service: Service, count: usize) {
        self.kept += count;
        self.kept_in = Some(service);
    }

    /// Count what a go at one upload's parts did. Whether they are dealt
    /// with: nothing of them is left for another go.
    fn add(&mut self, done: PartsTrashed) -> bool {
        self.trashed += done.trashed;
        self.left.extend(done.left);
        self.pending += usize::from(done.pending);
        !done.pending
    }
}

/// Whether what a job of `job`'s service sent can go to the trash with the
/// session the app knows of: not with another service's (its IDs are of the
/// job's account). An unknown session is tried, the CLI refusing another
/// service's (`cli::for_service`).
///
/// Two accounts of one service are told apart by phone: a job whose phone
/// and the session's are two known, different ones is another account's too
/// (an unknown phone never contradicts).
fn parts_reachable(
    job: Service,
    job_phone: Option<&str>,
    session: Option<Service>,
    session_phone: Option<&str>,
) -> bool {
    session.is_none_or(|session| session == job)
        && crate::queue::phones_fit(job_phone, session_phone)
}

/// One go at what jobs taken out of the queue had sent in parts (`jobs`,
/// each with the `partials` still to deal with): to the trash of its
/// account (`trash`, which says too whether the session turned out to be
/// another service's), unless another job may resume from it (`in_use`).
/// With a session of another service, they stay where they are: that's
/// another account. What it did is counted in `cleanup`. Returns the files
/// dealt with, each by its job's ID: nothing of them is left for another go.
async fn clean_up<T, F>(
    jobs: &[crate::queue::Job],
    session: Option<Service>,
    session_phone: Option<&str>,
    in_use: impl Fn(&crate::queue::PartialUpload, &crate::queue::Job) -> bool,
    trash: T,
    cleanup: &mut Cleanup,
) -> Vec<(String, crate::queue::PartialUpload)>
where
    T: Fn(Service, crate::queue::PartialUpload) -> F,
    F: std::future::Future<Output = (PartsTrashed, bool)>,
{
    let mut dealt_with = Vec::new();
    for job in jobs {
        let service = job.service();
        for partial in &job.partials {
            if !parts_reachable(service, job.phone.as_deref(), session, session_phone) {
                cleanup.kept_in(service, 1);
            } else if in_use(partial, job) {
                cleanup.kept += 1;
            } else {
                let (done, other_service) = trash(service, partial.clone()).await;
                if other_service {
                    cleanup.kept_in(service, 1);
                } else if cleanup.add(done) {
                    dealt_with.push((job.id.clone(), partial.clone()));
                }
            }
        }
    }
    dealt_with
}

/// One clean-up at a time: two would list and trash the same parts.
static CLEANING_UP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `clean_up` for the removed jobs `jobs`, with the session and the queue
/// as they are now; what it dealt with is no longer kept by the queue
/// (`QueueView::cleaned`), and the rest stays there for another go.
async fn clean_up_after(app: &AppHandle, jobs: &[crate::queue::Job], cleanup: &mut Cleanup) {
    let _one = CLEANING_UP.lock().await;
    let state = app.state::<AppState>();
    let cli_path = state.cli.path_or_err().ok();
    let session_phone = state.phone();
    let dealt_with = clean_up(
        jobs,
        state.service(),
        session_phone.as_deref(),
        |partial, job| state.queue.view().partial_in_use(partial, job),
        |service, partial| {
            let cli_path = cli_path.clone();
            async move {
                match cli_path {
                    Some(cli_path) => {
                        cli::for_service(service, trash_partial(app, &cli_path, &partial)).await
                    }
                    None => (PartsTrashed::pending(), false),
                }
            }
        },
        cleanup,
    )
    .await;
    for (id, partial) in dealt_with {
        state.queue.cleaned(app, &id, &partial);
    }
}

/// Clean up what jobs just taken out of the queue had sent in parts
/// (`clean_up_after`). The queue noted it as it removed them
/// (`QueueView::remove`), so what can't go to the trash now isn't forgotten.
async fn clean_up_partial(app: &AppHandle, jobs: &[crate::queue::Job], cleanup: &mut Cleanup) {
    let jobs: Vec<crate::queue::Job> = jobs
        .iter()
        .filter(|job| !job.partials.is_empty())
        .cloned()
        .collect();
    if jobs.is_empty() {
        return;
    }
    if jobs
        .iter()
        .any(|job| job.state == crate::queue::JobState::Running)
    {
        // Let the stopped CLI exit first: asked to stop, it ends within
        // `STOP_GRACE` (killed if not).
        tokio::time::sleep(Duration::from_secs(1)).await;
        cli::stopped_runs_ended().await;
    }
    clean_up_after(app, &jobs, cleanup).await;
    // O2 may list a part that arrived just before the stop a little later.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(90)).await;
        clean_up_after(&app, &jobs, &mut Cleanup::default()).await;
    });
}

/// How long after a go at the clean-ups still pending that the service
/// failed (`Cleanup`'s `pending`) a `status` starts the next: one comes
/// within the minute while anything runs, and would find the same.
const CLEANUPS_RETRY_EVERY: Duration = Duration::from_secs(15 * 60);

/// `retry_cleanups`' goes: one at a time, and not too soon after one that
/// the service failed.
#[derive(Debug, Default)]
struct CleanupsRetry {
    running: bool,
    not_before: Option<Instant>,
}

impl CleanupsRetry {
    /// Whether a go may start at `now`; it runs then, until `end`.
    fn start(&mut self, now: Instant) -> bool {
        if self.running || self.not_before.is_some_and(|at| now < at) {
            return false;
        }
        self.running = true;
        true
    }

    /// The go ended at `now`; `failed`: something couldn't go to the trash.
    fn end(&mut self, now: Instant, failed: bool) {
        self.running = false;
        self.not_before = failed.then(|| now + CLEANUPS_RETRY_EVERY);
    }
}

static CLEANUPS_RETRY: std::sync::Mutex<CleanupsRetry> = std::sync::Mutex::new(CleanupsRetry {
    running: false,
    not_before: None,
});

/// A `status` found a session to use: what removed jobs left in its
/// service's account and couldn't go to the trash then
/// (`QueueView::cleanups`: there was no session, or another service's, or
/// the service failed) is gone through again, away from the caller. So is
/// what stayed for another job to carry on from, once that one is gone too.
fn retry_cleanups(app: &AppHandle) {
    let state = app.state::<AppState>();
    let session = state.service();
    let session_phone = state.phone();
    let jobs: Vec<crate::queue::Job> = state
        .queue
        .cleanups()
        .into_iter()
        .filter(|job| {
            parts_reachable(job.service(), job.phone.as_deref(), session, session_phone.as_deref())
        })
        .collect();
    if jobs.is_empty() || !CLEANUPS_RETRY.lock().unwrap().start(Instant::now()) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut cleanup = Cleanup::default();
        clean_up_after(&app, &jobs, &mut cleanup).await;
        let failed = cleanup.pending > 0;
        CLEANUPS_RETRY.lock().unwrap().end(Instant::now(), failed);
    });
}

/// Where the zip of `dir` is made and kept until it's uploaded: one folder
/// per local folder, so a retry, or the job asking to overwrite after a
/// conflict, finds it.
fn zip_work_dir(app: &AppHandle, dir: &Path) -> Result<PathBuf, String> {
    Ok(transfer::app_cache_dir(app)?.join("zips").join(zip_key(dir)))
}

/// The name of the folder in `zips/` where `dir`'s zip is made.
pub(crate) fn zip_key(dir: &Path) -> String {
    hex::encode(&sha2::Sha256::digest(dir.to_string_lossy().as_bytes())[..8])
}

/// Stops a zip being made when its job stops (the future is dropped), and
/// the requests that keep the session alive with it.
struct ZipRun {
    cancel: Arc<std::sync::atomic::AtomicBool>,
    keepalive: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl Drop for ZipRun {
    fn drop(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(keepalive) = self.keepalive.take() {
            keepalive.abort();
        }
    }
}

/// What `send_zips` needs of the app: what the cloud has, and making and
/// uploading each zip, with its row.
trait ZipRoute {
    /// Whether the folder of the cloud has the file `name` of `size` bytes.
    async fn has(&mut self, name: &str, size: u64) -> bool;
    /// The zip `index` (from 0) is next: those before it are up, or asked
    /// about.
    fn at(&self, index: usize);
    /// Make the zip of `volume` at `zip`.
    async fn make(&mut self, index: usize, volume: zipper::Volume, zip: &Path)
    -> Result<(), String>;
    /// Upload it. An error is the session's; the summary says the file's.
    async fn upload(&mut self, index: usize, zip: &Path) -> Result<UploadSummary, String>;
}

/// What `send_zips` did.
#[derive(Default)]
struct ZipsSent {
    summary: UploadSummary,
    /// Why a zip couldn't be made: the folder can't be read, no room.
    unmade: Option<String>,
}

/// Upload the zips of a folder to `folder_id`, each made in `work` and
/// deleted once up, before the next. It stops at the first that fails, which
/// is kept: the next run goes on from it, without those already up
/// (`SentVolumes`), unless their files changed or the cloud no longer has
/// them. One the cloud has in another version is asked about at the end, as
/// a folder's files are, and the rest go on.
async fn send_zips(
    work: &Path,
    volumes: Vec<zipper::Volume>,
    folder_id: Option<u64>,
    route: &mut impl ZipRoute,
) -> Result<ZipsSent, String> {
    let mut done = ZipsSent::default();
    let mut up = zipper::SentVolumes::read(work);
    for (index, volume) in volumes.into_iter().enumerate() {
        route.at(index);
        let zip = work.join(&volume.name);
        if let Some(size) = up.size_of(&volume, folder_id)
            && route.has(&volume.name, size).await
        {
            done.summary.skipped += 1;
            continue;
        }
        let (name, made_of) = (volume.name.clone(), volume.plan.fingerprint());
        // A zip kept from an earlier try (the job failed and is retried, or
        // asks to overwrite) is sent as it is only while it is still the
        // folder's: the folder may have changed since, days ago by now.
        let kept = zip.clone();
        let (volume, reuse) = tokio::task::spawn_blocking(move || {
            let reuse = zipper::made_from(&volume.plan, &kept);
            (volume, reuse)
        })
        .await
        .map_err(|e| e.to_string())?;
        if !reuse {
            zipper::clear(work);
            if let Err(err) = route.make(index, volume, &zip).await {
                done.unmade = Some(err);
                break;
            }
        }
        let size = std::fs::metadata(&zip).map_or(0, |meta| meta.len());
        let sent = route.upload(index, &zip).await?;
        let (failed, asked) = (!sent.failed.is_empty(), !sent.conflicts.is_empty());
        done.summary.uploaded += sent.uploaded;
        done.summary.skipped += sent.skipped;
        done.summary.conflicts.extend(sent.conflicts);
        // By the zip's name: where it is made says nothing to the user.
        let place = zip.to_string_lossy();
        done.summary.failed.extend(sent.failed.iter().map(|failed| {
            match failed.strip_prefix(place.as_ref()) {
                Some(why) => format!("{name}{why}"),
                None => failed.clone(),
            }
        }));
        if failed {
            break;
        }
        if !asked {
            // Not written down, it would be made again to find it there.
            let _ = up.add(work, name, made_of, folder_id, size);
            let _ = std::fs::remove_file(&zip);
        }
    }
    Ok(done)
}

/// The app's side of `send_zips`, for a job of the queue.
struct ZipJob<'a> {
    app: &'a AppHandle,
    state: &'a AppState,
    cli_path: &'a Path,
    job: &'a crate::queue::Job,
    /// The zips' names, in order.
    names: Vec<String>,
    target: UploadTarget,
    on_conflict: Option<String>,
    partial: PartialTracker<'a>,
}

impl ZipJob<'_> {
    /// Its row: the job's, or with several zips one under it, as a folder's
    /// files have.
    fn row(&self, index: usize) -> String {
        if self.names.len() > 1 {
            format!("{}/{}", self.job.id, index + 1)
        } else {
            self.job.id.clone()
        }
    }
}

impl ZipRoute for ZipJob<'_> {
    async fn has(&mut self, name: &str, size: u64) -> bool {
        let files = self.target.existing(self.app, self.cli_path).await;
        transfer::already_uploaded(files, name, size) || self.target.has_logical(name, size)
    }

    fn at(&self, index: usize) {
        let count = self.names.len();
        if count > 1 {
            transfer::emit(
                self.app,
                TransferProgress {
                    id: self.job.id.clone(),
                    kind: "upload".into(),
                    name: self.job.name.clone(),
                    phase: "upload".into(),
                    current: index as u64,
                    total: count as u64,
                    bytes_done: 0,
                    bytes_total: 0,
                    message: format!("{index} de {count} archivos"),
                },
            );
        }
    }

    async fn make(
        &mut self,
        index: usize,
        volume: zipper::Volume,
        zip: &Path,
    ) -> Result<(), String> {
        let (id, name, total) = (self.row(index), volume.name, volume.plan.total);
        let made = async {
            // The zip is made on this disk, about as big as its files.
            const MARGIN: u64 = 512 * 1024 * 1024;
            if let Some(free) = zip.parent().and_then(zipper::free_space)
                && free < total + MARGIN
            {
                return Err(format!(
                    "No hay sitio para preparar {name}: hacen falta unos {} libres en el disco \
                     de este equipo y hay {}.",
                    human_bytes(total + MARGIN),
                    human_bytes(free)
                ));
            }
            let run = ZipRun {
                cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                keepalive: Some({
                    let (app, cli_path) = (self.app.clone(), self.cli_path.to_path_buf());
                    tauri::async_runtime::spawn(async move {
                        loop {
                            tokio::time::sleep(transfer::SESSION_KEEPALIVE).await;
                            let args = ["quota".to_string(), "--json".to_string()];
                            let _ = cli::run(&app, &cli_path, &args).await;
                        }
                    })
                }),
            };
            let row = {
                let (app, id, name) = (self.app.clone(), id.clone(), name.clone());
                move |done: u64, message: &str| {
                    transfer::emit(
                        &app,
                        TransferProgress {
                            id: id.clone(),
                            kind: "upload".into(),
                            name: name.clone(),
                            // Not «upload»: nothing is on its way yet.
                            phase: "zip".into(),
                            current: 0,
                            total: 1,
                            bytes_done: done,
                            bytes_total: total,
                            message: message.into(),
                        },
                    )
                }
            };
            row(0, "Comprimiendo");
            let partial = zip.with_file_name(format!("{name}.partial"));
            let (out, cancel) = (partial.clone(), run.cancel.clone());
            let made = tokio::task::spawn_blocking(move || {
                let mut last = std::time::Instant::now();
                let made = zipper::build(
                    &volume.plan,
                    &out,
                    |done| {
                        if last.elapsed() >= zipper::PROGRESS_EVERY {
                            last = std::time::Instant::now();
                            row(done, "Comprimiendo");
                        }
                    },
                    &cancel,
                );
                if made.is_ok() {
                    row(total, "Comprimido");
                }
                made
            })
            .await
            .map_err(|e| e.to_string())?;
            drop(run);
            if made.is_err() {
                let _ = std::fs::remove_file(&partial);
                return made;
            }
            std::fs::rename(&partial, zip).map_err(|e| e.to_string())
        }
        .await;
        // With one zip the row is the job's, and says so by itself.
        if let Err(err) = &made
            && self.names.len() > 1
        {
            transfer::emit_failed(self.app, &id, "upload", &name, err);
        }
        made
    }

    async fn upload(&mut self, index: usize, zip: &Path) -> Result<UploadSummary, String> {
        let id = self.row(index);
        upload_paths(
            self.app,
            self.state,
            vec![zip.to_string_lossy().to_string()],
            self.target.id,
            self.target.path.clone(),
            vec![id],
            Some(vec![None]),
            Some(false),
            self.on_conflict.clone(),
            &mut self.partial,
        )
        .await
    }
}

/// «Conservar las dos» isn't for a folder sent as `.zip`: nothing of it goes.
fn refuse_zip_copy(on_conflict: Option<&str>) -> Result<(), String> {
    match on_conflict {
        Some("duplicate") => Err(transfer::NO_COPY.into()),
        _ => Ok(()),
    }
}

/// «Subir como .zip»: the app zips the folder (`zipper`) into its cache,
/// keeps the zip until it's in O2, and uploads it as any file. A large one
/// goes in several zips (`zipper::volumes`, `send_zips`). The zips come out
/// the same if made again, so a cut upload carries on even then.
#[allow(clippy::too_many_arguments)]
async fn upload_zip_job(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    job: &crate::queue::Job,
    dir: &Path,
    folder_id: Option<u64>,
    folder_path: String,
    on_conflict: Option<String>,
) -> Result<crate::queue::Outcome, String> {
    use crate::queue::Outcome;
    // The .zip is a file like any other further on: refused here, before
    // making it.
    refuse_zip_copy(on_conflict.as_deref())?;
    ensure_session(app, cli_path).await?;
    let name = transfer::zip_name(dir);
    let work = zip_work_dir(app, dir)?;
    let missing = || {
        (!dir.exists()).then(|| Outcome {
            missing: true,
            ..Outcome::default()
        })
    };
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    transfer::emit(
        app,
        TransferProgress {
            id: job.id.clone(),
            kind: "upload".into(),
            name: name.clone(),
            phase: "scan".into(),
            current: 0,
            total: 0,
            bytes_done: 0,
            bytes_total: 0,
            message: "Preparando el .zip…".into(),
        },
    );
    // One whose parts are on their way (sent by an app up to 1.6, which made
    // one zip of any folder), or kept whole from then, goes on as it is.
    let begun = job
        .partials
        .iter()
        .any(|partial| partial.name == name && partial.folder_id == folder_id);
    // The folder is read every time.
    let (source, whole, zip_name) = (dir.to_path_buf(), work.join(&name), name.clone());
    let planned = tokio::task::spawn_blocking(move || {
        zipper::plan(&source).map(|plan| {
            let links = plan.links;
            let max = if begun || zipper::made_from(&plan, &whole) {
                u64::MAX
            } else {
                transfer::CLI_MAX_WHOLE_SIZE
            };
            (zipper::volumes(plan, &zip_name, max, transfer::CLI_PART_SIZE), links)
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    let (volumes, links) = match planned {
        Ok(planned) => planned,
        Err(err) => return missing().ok_or(err),
    };
    let count = volumes.len();
    let mut route = ZipJob {
        app,
        state,
        cli_path,
        job,
        names: volumes.iter().map(|volume| volume.name.clone()).collect(),
        target: UploadTarget::existing_folder(folder_id, normalize_path(&folder_path)),
        on_conflict,
        partial: PartialTracker::new(app, cli_path, &job.id, job.partials.clone()),
    };
    let ZipsSent {
        mut summary,
        unmade,
    } = send_zips(&work, volumes, folder_id, &mut route).await?;
    if let Some(err) = unmade {
        if let Some(missing) = missing() {
            return Ok(missing);
        }
        if count == 1 {
            return Err(err);
        }
        summary.failed.push(err);
    }
    // A .zip of another size there: asked about as the folder, to be zipped
    // (the same zip) and sent again.
    for conflict in &mut summary.conflicts {
        conflict.local = dir.to_string_lossy().to_string();
        conflict.zip = true;
    }
    // The links the zip leaves out, for its row to say.
    summary.links = links;
    if summary.failed.is_empty() && summary.conflicts.is_empty() {
        let _ = std::fs::remove_dir_all(&work);
    }
    Ok(zips_outcome(summary, count))
}

/// How a job that sent a folder in `count` zips ends (`upload_outcome`):
/// with several, saying how many are up.
fn zips_outcome(summary: UploadSummary, count: usize) -> crate::queue::Outcome {
    let up = summary.uploaded + summary.skipped;
    let (failed, asked) = (summary.failed.len(), summary.conflicts.len());
    let mut outcome = upload_outcome(summary);
    if count < 2 {
        return outcome;
    }
    if failed > 0 {
        // None up yet: why it failed is all there is to say.
        if up > 0 {
            outcome.message = format!(
                "{up} de {count} .zip ya {} en {}; «Reintentar» sigue por el que ha fallado.\n{}",
                if up == 1 { "está" } else { "están" },
                crate::service::of_work().short(),
                outcome.message
            );
        }
    } else if asked == 0
        && let Some(rest) = outcome.message.strip_prefix("Subido")
    {
        outcome.message = format!("Subido en {count} .zip{rest}");
    }
    outcome
}

/// A size as the rows say it.
fn human_bytes(bytes: u64) -> String {
    const GB: f64 = 1e9;
    if bytes as f64 >= GB {
        format!("{:.1} GB", bytes as f64 / GB).replace('.', ",")
    } else {
        format!("{} MB", bytes / 1_000_000)
    }
}

/// The zip a job made, gone with the job (removed, or cleared): nothing
/// will upload it. Unless another job zips that folder too
/// (`local_work_shared`): the zip is the folder's, one for them all.
fn forget_zip(app: &AppHandle, job: &crate::queue::Job) {
    if let crate::queue::JobSpec::UploadPath {
        path, zip: true, ..
    } = &job.spec
        && !local_work_shared(&app.state::<AppState>().queue.view().jobs, job)
        && let Ok(work) = zip_work_dir(app, Path::new(path))
    {
        let _ = std::fs::remove_dir_all(work);
    }
}

/// Whether another job of `jobs`, not done, has on this disk what `gone`
/// (taken out of the queue) had there: the zip of the same local folder
/// (`zip_work_dir`), or what a download to the same file has received
/// (`transfer::partial_path`). It stays then: that job may be making,
/// sending or receiving it right now, or will carry on from it.
fn local_work_shared(jobs: &[crate::queue::Job], gone: &crate::queue::Job) -> bool {
    use crate::queue::{JobSpec, JobState};
    jobs.iter()
        .filter(|job| job.id != gone.id && job.state != JobState::Done)
        .any(|job| match (&job.spec, &gone.spec) {
            (
                JobSpec::UploadPath {
                    path, zip: true, ..
                },
                JobSpec::UploadPath {
                    path: gone,
                    zip: true,
                    ..
                },
            ) => path == gone,
            (JobSpec::Download { args }, JobSpec::Download { args: gone }) => args.dest == gone.dest,
            _ => false,
        })
}

/// Whether an upload that ended as `summary` waits for its disk: something
/// of it failed, and its path isn't `there` now (the disk went away
/// halfway). One that all went up is done, whatever became of its file
/// since: waiting, it would say it can't find it, and go again once back.
fn waits_for_disk(summary: &UploadSummary, there: bool) -> bool {
    !there && !summary.failed.is_empty()
}

fn upload_outcome(summary: UploadSummary) -> crate::queue::Outcome {
    let conflicts = summary.conflicts.len();
    let message = if let Some(first) = summary.failed.first() {
        first.clone()
    } else if conflicts > 0 {
        // Not up: the row says so, and asks.
        let which = if conflicts == 1 {
            "Hay otra versión en O2".to_string()
        } else {
            format!("{conflicts} tienen otra versión en O2")
        };
        if summary.uploaded > 0 {
            format!(
                "{} {}; {}: elige qué hacer",
                if summary.uploaded == 1 { "Subido" } else { "Subidos" },
                summary.uploaded,
                which.to_lowercase()
            )
        } else {
            format!("{which}: elige qué hacer")
        }
    } else if summary.left_out + summary.links > 0 {
        let omitted = summary.left_out + summary.links;
        let mut message = format!(
            "Subido; {omitted} {}",
            if omitted == 1 { "omitido" } else { "omitidos" }
        );
        if summary.left_out > 0 {
            message = format!("{message}\n{}", left_out_note(summary.left_out));
        }
        if summary.links > 0 {
            message = format!("{message}\n{}", links_note(summary.links));
        }
        message
    } else if let Some(name) = &summary.kept_as {
        format!("Subido como «{name}»")
    } else if summary.uploaded == 0 && summary.skipped > 0 {
        "Ya estaba en O2".to_string()
    } else {
        "Subido".to_string()
    };
    crate::queue::Outcome {
        ok: summary.failed.is_empty(),
        message,
        // Kept in the queue as JSON, as 0.5.x did.
        conflicts: summary
            .conflicts
            .iter()
            .filter_map(|conflict| serde_json::to_value(conflict).ok())
            .collect(),
        detail: serde_json::to_value(&summary).ok(),
        ..Default::default()
    }
}

/// Run one job of the transfer queue; its progress goes to its row.
///
/// Its folder IDs are its service's account's (`Job::service`), so it runs
/// for that service (`cli::for_service`): every CLI run says `--service`,
/// and the CLI refuses a session of the other service; every step's
/// `ensure_session` checks the service too. A session of another service
/// (known before it starts, or found on the way: a login to the other one,
/// here or in a terminal) doesn't fail it: it stops where it is, keeping
/// what it sent, and waits for a session of its own service
/// (`Outcome::other_service`).
pub(crate) async fn run_job(app: &AppHandle, job: &crate::queue::Job) -> crate::queue::Outcome {
    use crate::queue::Outcome;
    let state = app.state::<AppState>();
    let service = job.service();
    let waits = || Outcome {
        other_service: true,
        message: crate::queue::service_wait_message(service),
        ..Outcome::default()
    };
    if state.service().is_some_and(|session| session != service) {
        return waits();
    }
    // The same service, another phone: not this job's account either.
    if !crate::queue::phones_fit(job.phone.as_deref(), state.phone().as_deref()) {
        return waits();
    }
    let (outcome, other_service) = cli::for_service(service, run_job_steps(app, job)).await;
    if other_service {
        // What the session is now, for the queue: its jobs follow it.
        if let Ok(cli_path) = state.cli.path_or_err() {
            let _ = fetch_session_status(app, &cli_path).await;
        }
        return waits();
    }
    outcome
}

/// How long an upload iOS cut waits before it looks for its file in O2.
#[cfg(target_os = "ios")]
const AFTER_A_CUT: Duration = Duration::from_secs(15);

/// What `run_job` runs, for the job's service.
async fn run_job_steps(app: &AppHandle, job: &crate::queue::Job) -> crate::queue::Outcome {
    use crate::queue::{JobSpec, Outcome};
    let state = app.state::<AppState>();
    // iOS cuts an upload wherever it is, its last instant included: O2 may
    // have the file and not list it yet, and it would go up again.
    #[cfg(target_os = "ios")]
    if job.lane() == crate::queue::Lane::Upload
        && let Some(left) = state
            .queue
            .look(|view| view.stopped_ago(&job.spec, Instant::now()))
            .and_then(|ago| AFTER_A_CUT.checked_sub(ago))
    {
        tokio::time::sleep(left).await;
    }
    let result: Result<Outcome, String> = async {
        let cli_path = state.cli.path_or_err()?;
        match &job.spec {
            JobSpec::UploadPath {
                path,
                folder_id,
                sync: Some(sync),
                ..
            } => {
                ensure_session(app, &cli_path).await?;
                let local = Path::new(path);
                if !local.exists() {
                    return Ok(Outcome {
                        missing: true,
                        ..Outcome::default()
                    });
                }
                let result = crate::sync_dir::run(
                    app, &cli_path, local, *folder_id, sync, &job.id, &job.name,
                )
                .await;
                invalidate_after_upload(&state);
                // The disk went away meanwhile: wait for it.
                if !local.exists() {
                    return Ok(Outcome {
                        missing: true,
                        ..Outcome::default()
                    });
                }
                let result = result?;
                Ok(Outcome {
                    ok: result.failed.is_empty() && result.withheld.is_none(),
                    message: crate::sync_dir::outcome_message(&result),
                    detail: serde_json::to_value(&result).ok(),
                    ..Outcome::default()
                })
            }
            JobSpec::UploadPath {
                path,
                folder_id,
                folder_path,
                on_conflict,
                zip: true,
                ..
            } => {
                upload_zip_job(
                    app,
                    &state,
                    &cli_path,
                    job,
                    Path::new(path),
                    *folder_id,
                    folder_path.clone(),
                    on_conflict.clone(),
                )
                .await
            }
            JobSpec::UploadPath {
                path,
                folder_id,
                folder_path,
                on_conflict,
                known_sha256,
                zip: false,
                sync: None,
            } => {
                let mut partial =
                    PartialTracker::new(app, &cli_path, &job.id, job.partials.clone());
                partial.copy_before = job.copy_before.clone();
                let summary = upload_paths(
                    app,
                    &state,
                    vec![path.clone()],
                    *folder_id,
                    folder_path.clone(),
                    vec![job.id.clone()],
                    Some(vec![known_sha256.clone()]),
                    Some(false),
                    on_conflict.clone(),
                    &mut partial,
                )
                .await?;
                // The disk went away meanwhile: wait for it.
                if waits_for_disk(&summary, Path::new(path).exists()) {
                    return Ok(crate::queue::not_there());
                }
                Ok(upload_outcome(summary))
            }
            JobSpec::UploadPhoto {
                asset_id,
                folder_id,
                folder_path,
                auto,
            } => {
                let mut partial =
                    PartialTracker::new(app, &cli_path, &job.id, job.partials.clone());
                let summary = upload_photos(
                    app,
                    &state,
                    vec![asset_id.clone()],
                    *folder_id,
                    folder_path.clone(),
                    vec![job.id.clone()],
                    auto.then(|| Auto::chosen(app)),
                    &mut partial,
                )
                .await?;
                Ok(upload_outcome(summary))
            }
            JobSpec::Download { args } => {
                download_file(app, &state, args, &job.id).await?;
                Ok(Outcome {
                    ok: true,
                    message: "Descargado".into(),
                    ..Outcome::default()
                })
            }
            JobSpec::DownloadFolder {
                id,
                name,
                dest,
                update,
                delete,
                ext,
            } => {
                ensure_session(app, &cli_path).await?;
                let result = crate::download_dir::download_folder(
                    app,
                    &cli_path,
                    &crate::target::folder(*id),
                    name,
                    Path::new(dest),
                    &job.id,
                    &crate::download_dir::DownloadOptions {
                        update: *update,
                        delete: *delete,
                        ext: ext.clone(),
                    },
                )
                .await?;
                Ok(Outcome {
                    ok: result.failed.is_empty(),
                    message: result
                        .failed
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Descargada".into()),
                    detail: serde_json::to_value(&result).ok(),
                    ..Outcome::default()
                })
            }
            JobSpec::DownloadLabel { label, name, dest } => {
                ensure_session(app, &cli_path).await?;
                let result = crate::download_dir::download_label(
                    app,
                    &cli_path,
                    label,
                    name,
                    Path::new(dest),
                    &job.id,
                )
                .await?;
                Ok(Outcome {
                    ok: result.failed.is_empty(),
                    message: result
                        .failed
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Descargada".into()),
                    detail: serde_json::to_value(&result).ok(),
                    ..Outcome::default()
                })
            }
            JobSpec::MoveFolder { id, .. } => {
                ensure_session(app, &cli_path).await?;
                let result = crate::move_parts::run_job(app, &cli_path, job).await;
                // The folder is gone from where it was (when it all went),
                // and what it had shows in its new place after «Recargar».
                if result.as_ref().is_ok_and(|outcome| outcome.ok) {
                    state.listings.remove_entries(
                        &HashSet::new(),
                        &HashSet::from([*id]),
                        job.service(),
                    );
                }
                invalidate_after_upload(&state);
                result
            }
        }
    }
    .await;
    match result {
        Ok(outcome) => outcome,
        Err(err) => {
            let outcome = stopped_job(err, job.lane());
            if !outcome.session_expired && !outcome.session_unreadable && !outcome.unreachable {
                let kind = match job.lane() {
                    crate::queue::Lane::Upload => "upload",
                    crate::queue::Lane::Download => "download",
                    crate::queue::Lane::Move => "move",
                };
                transfer::emit_failed(app, &job.id, kind, &job.name, &outcome.message);
            }
            outcome
        }
    }
}

/// How a job that stopped on `err` ends. An ended session puts it back,
/// and the queue pauses until a login. One the CLI couldn't read (the
/// keychain refused it, its file is damaged) too: no command can run until
/// it reads it again, so the queue pauses, saying why, rather than fail
/// this job and every one after it. An upload with no connection on the
/// iPhone waits for one: only its lane does (`QueueView::uploads_held`), and
/// a job of another would be tried again at once, over and over. Anything
/// else fails it.
fn stopped_job(err: String, lane: crate::queue::Lane) -> crate::queue::Outcome {
    use crate::queue::{Lane, Outcome};
    if err == SESSION_EXPIRED {
        Outcome {
            session_expired: true,
            message: err,
            ..Outcome::default()
        }
    } else if err == NO_CONNECTION && lane == Lane::Upload {
        Outcome {
            unreachable: true,
            message: err,
            ..Outcome::default()
        }
    } else if crate::cli_schema::unreadable_session(&err) {
        Outcome {
            session_unreadable: true,
            message: err,
            ..Outcome::default()
        }
    } else {
        Outcome {
            message: err,
            ..Outcome::default()
        }
    }
}

/// A job the frontend adds: its row's ID, what it does, and what the row
/// shows.
#[derive(Deserialize)]
pub struct NewJob {
    id: String,
    spec: crate::queue::JobSpec,
    name: String,
    #[serde(default)]
    size: u64,
}

#[tauri::command]
pub fn queue_view(state: State<'_, AppState>) -> crate::queue::QueueView {
    state.queue.view()
}

/// Whether the jobs the page adds all have an ID as it makes them
/// (`transfer::plain_job_id`). An ID names more than a row: what its job
/// keeps while it runs is in a folder of that name (`transfers/<id>`),
/// removed when it ends.
fn check_job_ids(jobs: &[NewJob]) -> Result<(), String> {
    if jobs.iter().all(|job| transfer::plain_job_id(&job.id)) {
        Ok(())
    } else {
        Err("El identificador de una transferencia no es válido; no se ha añadido a la cola.".into())
    }
}

/// Add jobs at the end of the queue, in this order. `service` is the one
/// the window was loaded for, whose account its folder IDs are (else the
/// session's): with a session of another one by now, they wait for theirs.
/// With an ID that isn't one of the page's (`check_job_ids`), none is added.
#[tauri::command]
pub fn queue_add(
    app: AppHandle,
    state: State<'_, AppState>,
    jobs: Vec<NewJob>,
    service: Option<String>,
) -> Result<(), String> {
    check_job_ids(&jobs)?;
    let service = service
        .as_deref()
        .and_then(Service::from_id)
        .or_else(|| state.service());
    let jobs = jobs
        .into_iter()
        .map(|job| crate::queue::Job::new(job.id, job.spec, job.name, job.size, service))
        .collect();
    state.queue.add(&app, jobs);
    Ok(())
}

#[tauri::command]
pub fn queue_pause(app: AppHandle, state: State<'_, AppState>) {
    // A Photos item being exported stops exporting too.
    let exporting: Vec<String> = state
        .queue
        .view()
        .jobs
        .into_iter()
        .filter(|job| {
            job.state == crate::queue::JobState::Running
                && matches!(job.spec, crate::queue::JobSpec::UploadPhoto { .. })
        })
        .map(|job| job.id)
        .collect();
    state.queue.pause(&app);
    for id in exporting {
        photos::cancel_export(&id);
    }
}

#[tauri::command]
pub fn queue_resume(app: AppHandle, state: State<'_, AppState>) {
    state.queue.resume(&app);
}

#[tauri::command]
pub fn queue_retry(app: AppHandle, state: State<'_, AppState>, ids: Vec<String>) -> usize {
    state.queue.retry(&app, &ids)
}

/// Take the jobs that went well out of the queue. The failed ones stay
/// (`QueueView::clear_finished`): each is removed by `queue_remove`.
#[tauri::command]
pub async fn queue_clear_finished(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Cleanup, String> {
    let mut cleanup = Cleanup::default();
    let jobs = state.queue.clear_finished(&app);
    for job in &jobs {
        forget_zip(&app, job);
    }
    clean_up_partial(&app, &jobs, &mut cleanup).await;
    Ok(cleanup)
}

/// The user said what to do with the conflicts of job `id`.
#[tauri::command]
pub fn queue_conflicts_answered(app: AppHandle, state: State<'_, AppState>, id: String) {
    state.queue.conflicts_answered(&app, &id);
}

/// Take a job out of the queue; one running is stopped. If it had sent
/// part of a file in parts, those parts go to O2's trash: now, or as soon
/// as they can (`Cleanup`).
#[tauri::command]
pub async fn queue_remove(app: AppHandle, id: String) -> Result<Cleanup, String> {
    #[cfg(target_os = "ios")]
    not_wanted(&app, std::slice::from_ref(&id));
    Ok(remove_jobs(&app, &[id]).await)
}

/// `queue_remove`, for several at once: no other of them starts as one is
/// stopped, and what they need waiting for is waited for once.
#[tauri::command]
pub async fn queue_remove_many(app: AppHandle, ids: Vec<String>) -> Result<Cleanup, String> {
    #[cfg(target_os = "ios")]
    not_wanted(&app, &ids);
    Ok(remove_jobs(&app, &ids).await)
}

/// The user takes the jobs `ids` out: the automatic copy doesn't put its own
/// back.
#[cfg(target_os = "ios")]
fn not_wanted(app: &AppHandle, ids: &[String]) {
    let jobs: Vec<crate::queue::Job> = app.state::<AppState>().queue.look(|view| {
        let gone = view.jobs.iter().filter(|job| ids.contains(&job.id));
        gone.cloned().collect()
    });
    crate::ios_backup::removed(&jobs);
}

pub(crate) async fn remove_jobs(app: &AppHandle, ids: &[String]) -> Cleanup {
    let queue = &app.state::<AppState>().queue;
    let mut cleanup = Cleanup::default();
    // A Photos item being exported stops before its row goes, so it says
    // nothing more.
    for id in ids {
        photos::cancel_export(id);
    }
    let jobs = queue.remove(app, ids);
    // What a stopped download had received goes too. One that ended well
    // left nothing: what is there by now is another download's, to the same
    // file, as is what such a download still in the queue shares with it.
    let received: Vec<(&crate::queue::Job, PathBuf)> = jobs
        .iter()
        .filter(|job| job.state != crate::queue::JobState::Done)
        .filter_map(|job| match &job.spec {
            crate::queue::JobSpec::Download { args } => {
                Some((job, transfer::partial_path(Path::new(&args.dest))))
            }
            _ => None,
        })
        .collect();
    if !received.is_empty() {
        tokio::time::sleep(Duration::from_secs(1)).await;
        cli::stopped_runs_ended().await;
    }
    for (job, partial) in received {
        if !local_work_shared(&queue.view().jobs, job) {
            // And the CLI's mark of a download to resume, next to it.
            let _ = tokio::fs::remove_file(transfer::download_marker(&partial)).await;
            let _ = tokio::fs::remove_file(partial).await;
        }
    }
    for job in &jobs {
        forget_zip(app, job);
    }
    clean_up_partial(app, &jobs, &mut cleanup).await;
    cleanup
}

/// Move the folder `id` to O2's trash, with what it has (`rm folder:<id>
/// -r`), and read what the CLI says it did (`folder_trashed`). The error
/// is said in Spanish where the app knows it (`explain_delete_error`).
async fn rm_folder(app: &AppHandle, cli_path: &Path, id: u64) -> Result<(), String> {
    folder_trashed(
        id,
        cli::run_envelope(app, cli_path, &rm_folder_args(id)).await?,
    )
}

/// `rm folder:<id> -r -y --json`: that folder only, never a file of its ID;
/// `-y` because without a terminal the CLI won't ask (and refuses).
fn rm_folder_args(id: u64) -> Vec<String> {
    vec![
        "rm".to_string(),
        crate::target::folder(id),
        "-r".to_string(),
        "-y".to_string(),
        "--json".to_string(),
    ]
}

/// What `rm_folder`'s run did. The folder went only if the CLI says so: an
/// item `deleted`, of kind `folder`, of its ID. One that failed partway is
/// `failed`, with what went to the trash before in `trashed` (CLI 2.4.0;
/// the run ends `partial_failure`, exit 6): that is said, as what is in
/// the trash now. Any other error is the run's.
fn folder_trashed(id: u64, run: Envelope<RmItem, serde_json::Value>) -> Result<(), String> {
    let item = run.items.iter().find(|rm| rm.item.ids.contains(&id));
    match item {
        Some(rm) if rm.item.action == Some(Action::Deleted) && rm.item.kind == Some(Kind::Folder) => {
            Ok(())
        }
        Some(rm) if rm.item.action == Some(Action::Failed) => Err(partly_trashed(id, rm)),
        Some(rm) if rm.item.action == Some(Action::Deleted) => Err(format!(
            "La carpeta {id} sigue donde estaba: el CLI ha llevado a la papelera en su lugar {} \
             (restáuralo desde la Papelera si hace falta).",
            rm.item
                .path
                .as_deref()
                .map_or_else(|| "otra cosa de su mismo ID".to_string(), |p| format!("«{p}»"))
        )),
        _ => Err(match &run.error {
            Some(error) => explain_delete_error(&cli_error_text(error)),
            None => "El CLI no dijo que llevara la carpeta a la papelera.".into(),
        }),
    }
}

/// What a folder's `rm -r` that failed partway left (`folder_trashed`): it
/// is still there, with what didn't go; what did is in the trash. Then why
/// it failed, in Spanish where the app knows it.
fn partly_trashed(id: u64, rm: &RmItem) -> String {
    let folder = rm
        .item
        .path
        .as_deref()
        .map_or_else(|| format!("La carpeta {id}"), |path| format!("«{path}»"));
    let why = rm.item.error.as_ref().map_or_else(
        || "El CLI no dijo por qué.".to_string(),
        |error| explain_delete_error(&cli_error_text(error)),
    );
    let gone = rm.trashed.unwrap_or_default();
    let mut went = Vec::new();
    if gone.files > 0 {
        went.push(plural_es(gone.files, "archivo", "archivos"));
    }
    if gone.folders > 0 {
        went.push(plural_es(gone.folders, "carpeta", "carpetas"));
    }
    if went.is_empty() {
        format!("{folder} no ha ido a la papelera; sigue donde estaba.\n{why}")
    } else {
        format!(
            "{folder} no ha ido entera a la papelera: antes de fallar se llevó {} de lo que \
             tenía (están en la Papelera); la carpeta sigue donde estaba, con lo demás.\n{why}",
            went.join(" y ")
        )
    }
}

/// How many files one `rm` takes at most. The CLI lists the account's
/// folders once for all its targets, then takes them to the trash one by
/// one, going on past one that fails and saying which
/// (`rm-batch-partial.json`); a process per file listed them every time.
const RM_BATCH: usize = 200;

/// The batches the files `ids` go to the trash in, in their order (a file's
/// parts stay next to each other): as many as `PARALLEL_DELETES` while that
/// keeps them within `RM_BATCH`, so they run side by side as the one-file
/// `rm`s did; `RM_BATCH` each beyond that.
fn rm_batches(ids: &[u64]) -> Vec<Vec<u64>> {
    let size = ids.len().div_ceil(PARALLEL_DELETES).clamp(1, RM_BATCH);
    ids.chunks(size).map(<[u64]>::to_vec).collect()
}

/// `rm file:<id>… --json`, no `-r`: those files only (CLI 2.5.0), never a
/// folder of one of their IDs, which a plain number would be first.
fn rm_args(batch: &[u64]) -> Vec<String> {
    let mut args = vec!["rm".to_string()];
    args.extend(batch.iter().copied().map(crate::target::file));
    args.push("--json".into());
    args
}

/// An item of `rm --json`: a target that failed is named as it was given
/// (`target`, `file:<id>`), since the CLI couldn't tell what it was. A
/// folder's `rm -r` that failed partway says what went to the trash before
/// (`trashed`, CLI 2.4.0).
#[derive(Deserialize)]
struct RmItem {
    #[serde(flatten)]
    item: Item,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    trashed: Option<Trashed>,
}

/// What a folder's `rm -r` took to the trash before it failed.
#[derive(Deserialize, Debug, Default, Clone, Copy, PartialEq)]
struct Trashed {
    #[serde(default)]
    files: usize,
    #[serde(default)]
    folders: usize,
}

/// One `rm <ids…> --json`, read; or the CLI's words when it printed
/// nothing to read.
type RmRun = Result<Envelope<RmItem, serde_json::Value>, String>;

/// What one `rm <ids…>` didn't take to the trash.
#[derive(Debug, Default, PartialEq)]
struct RmLeft {
    /// The IDs that may still be where they were.
    failed: Vec<u64>,
    /// Why, each failure once: an item's error, or the run's for the IDs
    /// it stopped before.
    errors: Vec<String>,
    /// The session ended (or is another service's): the rest would fail
    /// the same way.
    session_ended: bool,
    /// Of `errors`, those of files something else of their ID went to the
    /// trash in place of (`taken_instead`).
    taken_instead: Vec<String>,
}

/// What `rm` did in place of trashing the file `id`: it trashed `folder`,
/// a folder of that ID. `file:<id>` names only the file (CLI 2.5.0), so
/// only a CLI that didn't keep to it would; it is said all the same.
fn taken_instead(id: u64, folder: &Item) -> String {
    let what = match folder.path.as_deref() {
        Some(path) => format!("la carpeta «{path}»"),
        None => "una carpeta".to_string(),
    };
    format!(
        "El archivo {id} sigue donde estaba: {what} tiene su mismo ID, y el CLI la ha llevado a \
         la papelera en su lugar (restáurala desde la Papelera si hace falta). Lleva el archivo \
         a la papelera desde la web de O2."
    )
}

/// Read one batch's run. An ID went to the trash only if the CLI says a
/// file of it did (an item `deleted`, of kind `file`, with it among its
/// `ids`); one it took for something else's ID (an item `deleted` of
/// another kind) is still there. The others failed, with their item's
/// error (`failed`, by `target`), or the run's when it stopped before them
/// (an ended session, exit 4, after the ones it did), or the CLI's words
/// when there was no output to read.
fn rm_left(batch: &[u64], run: RmRun) -> RmLeft {
    let run = match run {
        Ok(run) => run,
        Err(error) => {
            return RmLeft {
                failed: batch.to_vec(),
                session_ended: error == SESSION_EXPIRED,
                errors: vec![error],
                taken_instead: Vec::new(),
            };
        }
    };
    let trashed = |rm: &&RmItem| rm.item.action == Some(Action::Deleted);
    let deleted: HashSet<u64> = run
        .items
        .iter()
        .filter(trashed)
        .filter(|rm| rm.item.kind == Some(Kind::File))
        .flat_map(|rm| rm.item.ids.iter().copied())
        .collect();
    let mut why: HashMap<u64, String> = run
        .items
        .iter()
        .filter(|rm| rm.item.action == Some(Action::Failed))
        .filter_map(|rm| {
            let id = crate::target::file_id(rm.target.as_deref()?)?;
            let error = rm.item.error.as_ref().map(cli_error_text);
            Some((
                id,
                error.unwrap_or_else(|| "El CLI no dijo por qué.".into()),
            ))
        })
        .collect();
    let mut instead = Vec::new();
    for rm in run
        .items
        .iter()
        .filter(trashed)
        .filter(|rm| rm.item.kind != Some(Kind::File))
    {
        for &id in rm.item.ids.iter().filter(|id| batch.contains(id)) {
            let error = taken_instead(id, &rm.item);
            instead.push(error.clone());
            why.insert(id, error);
        }
    }
    // The run's own error, unless it only sums up the items' (exit 6).
    let stopped = run
        .error
        .as_ref()
        .filter(|error| !partial_failure(error))
        .map(cli_error_text);
    let mut left = RmLeft {
        session_ended: stopped.as_deref() == Some(SESSION_EXPIRED),
        taken_instead: instead,
        ..RmLeft::default()
    };
    let mut unsaid = false;
    for &id in batch.iter().filter(|id| !deleted.contains(id)) {
        left.failed.push(id);
        match why.get(&id) {
            Some(error) => left.errors.push(error.clone()),
            None => unsaid = true,
        }
    }
    if unsaid {
        left.errors.push(
            stopped
                .unwrap_or_else(|| "El CLI no llevó todo a la papelera sin decir por qué.".into()),
        );
    }
    left
}

/// Take the file `id` to the trash (`rm file:<id>`), as `rm_files` takes
/// each: done only if the CLI says that a file of that ID went.
pub(crate) async fn rm_file(app: &AppHandle, cli_path: &Path, id: u64) -> Result<(), String> {
    let left = rm_left(
        &[id],
        cli::run_envelope(app, cli_path, &rm_args(&[id])).await,
    );
    if left.failed.is_empty() {
        Ok(())
    } else {
        Err(left.errors.join("\n"))
    }
}

/// What `rm_files` didn't take to the trash.
#[derive(Debug, Default, PartialEq)]
struct RmDone {
    failed: HashSet<u64>,
    session_ended: bool,
}

/// Take the files `ids` to the trash in batches (`rm_batches`),
/// `PARALLEL_DELETES` at a time: `rm` runs one batch's `rm` (its
/// arguments) and reads it. Errors go to `errors`. Once the session has
/// ended no other batch starts: they count as failed, said once.
async fn rm_files<R, F>(ids: Vec<u64>, rm: R, errors: &mut Vec<String>) -> RmDone
where
    R: Fn(Vec<String>) -> F + Clone + Send + 'static,
    F: std::future::Future<Output = RmRun> + Send + 'static,
{
    let semaphore = Arc::new(Semaphore::new(PARALLEL_DELETES));
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut tasks = JoinSet::new();
    let mut running = HashMap::new();
    let mut done = RmDone::default();
    // Each batch runs, and is read, on a task of its own: for this work's
    // service too, so the CLI refusing a session of another one is heard
    // where its error is read, and told to this work.
    let service = cli::run_service();
    for batch in rm_batches(&ids) {
        let Ok(permit) = semaphore.clone().acquire_owned().await else {
            done.failed.extend(batch);
            continue;
        };
        if ended.load(std::sync::atomic::Ordering::SeqCst) {
            done.failed.extend(batch);
            continue;
        }
        let rm = rm.clone();
        let ended = ended.clone();
        let ids = batch.clone();
        let task = tasks.spawn(async move {
            let _permit = permit;
            let (left, other_service) = cli::spawned_for(service, async move {
                rm_left(&ids, rm(rm_args(&ids)).await)
            })
            .await;
            if left.session_ended {
                ended.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            (left, other_service)
        });
        running.insert(task.id(), batch);
    }
    while let Some(joined) = tasks.join_next_with_id().await {
        match joined {
            Ok((task, (left, other_service))) => {
                running.remove(&task);
                if other_service {
                    cli::note_other_service();
                }
                done.failed.extend(left.failed);
                done.session_ended |= left.session_ended;
                // The ended session is said once, not by each batch.
                for error in left.errors {
                    if error != SESSION_EXPIRED || !errors.contains(&error) {
                        errors.push(error);
                    }
                }
            }
            // A task that died: what it had may still be there.
            Err(error) => {
                done.failed
                    .extend(running.remove(&error.id()).unwrap_or_default());
                errors.push(error.to_string());
            }
        }
    }
    // Said even if every file of the run that met it went, or failed for a
    // reason of its own: what isn't tried after it is still there.
    if done.session_ended && !errors.iter().any(|error| error == SESSION_EXPIRED) {
        errors.push(SESSION_EXPIRED.into());
    }
    done
}

/// A file to move to the trash: its ID, or a chunked file's part IDs and
/// manifest.
#[derive(Deserialize)]
pub struct FileToDelete {
    ids: Vec<u64>,
    manifest_id: Option<u64>,
}

/// Move files and folders to the O2 trash. Files go in batches, a few
/// batches at a time (`rm_files`); a chunked file's manifest only after all
/// its parts, so if a part fails the file stays listed and the delete can
/// be retried. Folders go last, one by one.
#[tauri::command]
pub async fn delete_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    files: Vec<FileToDelete>,
    folders: Vec<u64>,
    service: Service,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    let file_ids: HashSet<u64> = files
        .iter()
        .flat_map(|file| file.ids.iter().copied().chain(file.manifest_id))
        .collect();
    let folder_ids: HashSet<u64> = folders.iter().copied().collect();
    let result = for_window_service(
        &state,
        service,
        delete_entries_inner(&app, &cli_path, files, folders),
    )
    .await;
    if result.is_ok() {
        // Keep the other cached folders: only the deleted entries changed.
        state
            .listings
            .remove_entries(&file_ids, &folder_ids, service);
    } else {
        // A partial delete: don't guess which entries survived.
        state.listings.clear();
    }
    state.all_files.write().unwrap().at = None;
    result
}

async fn delete_entries_inner(
    app: &AppHandle,
    cli_path: &Path,
    files: Vec<FileToDelete>,
    folders: Vec<u64>,
) -> Result<(), String> {
    // With an expired session, `rm` would open a login window and wait.
    ensure_session(app, cli_path).await?;

    let mut errors = Vec::new();
    // Each batch runs on a task of its own, for this work's service
    // (`rm_files`).
    let rm = {
        let app = app.clone();
        let cli_path = cli_path.to_path_buf();
        move |args: Vec<String>| {
            let app = app.clone();
            let cli_path = cli_path.clone();
            async move { cli::run_envelope(&app, &cli_path, &args).await }
        }
    };
    let files_done = delete_files(&files, rm, &mut errors).await;
    // Without a session the folders would fail the same way.
    if !files_done.session_ended {
        delete_folders(folders, |id| rm_folder(app, cli_path, id), &mut errors).await;
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// The folders of a delete to the trash, one by one: `rm` takes one
/// (`rm_folder`). Errors go to `errors`. Once the session has ended the
/// rest aren't tried: they would fail the same way.
async fn delete_folders<R, F>(folders: Vec<u64>, rm: R, errors: &mut Vec<String>)
where
    R: Fn(u64) -> F,
    F: std::future::Future<Output = Result<(), String>>,
{
    for id in folders {
        if let Err(err) = rm(id).await {
            let ended = err == SESSION_EXPIRED;
            errors.push(err);
            if ended {
                break;
            }
        }
    }
}

/// The files of a delete to the trash (`rm_files`): every part first, then
/// the manifest of each chunked file all of whose parts went.
async fn delete_files<R, F>(files: &[FileToDelete], rm: R, errors: &mut Vec<String>) -> RmDone
where
    R: Fn(Vec<String>) -> F + Clone + Send + 'static,
    F: std::future::Future<Output = RmRun> + Send + 'static,
{
    let ids = files.iter().flat_map(|f| f.ids.iter().copied()).collect();
    let mut done = rm_files(ids, rm.clone(), errors).await;
    if done.session_ended {
        return done;
    }
    let manifests = files
        .iter()
        .filter(|f| f.ids.iter().all(|id| !done.failed.contains(id)))
        .filter_map(|f| f.manifest_id)
        .collect();
    let last = rm_files(manifests, rm, errors).await;
    done.failed.extend(last.failed);
    done.session_ended = last.session_ended;
    done
}

/// `mv file:<id> <to>` each of the files `ids`, `PARALLEL_DELETES` at a
/// time. Errors go to `errors`, with the name of the item (`names`, by ID);
/// returns the IDs that failed, or `None` if a task died and the failures
/// aren't all known.
async fn each_parallel(
    app: &AppHandle,
    cli_path: &Path,
    ids: Vec<u64>,
    to: &str,
    names: &HashMap<u64, String>,
    errors: &mut Vec<String>,
) -> Option<HashSet<u64>> {
    let semaphore = Arc::new(Semaphore::new(PARALLEL_DELETES));
    let mut tasks = JoinSet::new();
    // Each on a task of its own: for this work's service too.
    let service = cli::run_service();
    for id in ids {
        let Ok(permit) = semaphore.clone().acquire_owned().await else {
            break;
        };
        let app = app.clone();
        let cli_path = cli_path.to_path_buf();
        let to = to.to_string();
        tasks.spawn(async move {
            let _permit = permit;
            (
                id,
                cli::spawned_for(service, mv_file(&app, &cli_path, id, &to)).await,
            )
        });
    }

    let mut failed = HashSet::new();
    let mut all_known = true;
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((id, (moved, other_service))) => {
                if other_service {
                    cli::note_other_service();
                }
                if let Err(err) = moved {
                    failed.insert(id);
                    errors.push(named_error(names.get(&id).map(String::as_str), err));
                }
            }
            Err(err) => {
                all_known = false;
                errors.push(err.to_string());
            }
        }
    }
    all_known.then_some(failed)
}

/// Move the file `id` into the folder `to` (`target::folder_or_root`).
/// Already there is fine (`skipped`).
async fn mv_file(app: &AppHandle, cli_path: &Path, id: u64, to: &str) -> Result<(), String> {
    run_cli::<Item, serde_json::Value>(app, cli_path, &mv_args(&crate::target::file(id), to))
        .await
        .map(|_| ())
        .map_err(|err| explain_organize_error(&err))
}

/// O2 refusing to move a folder because it believes the destination is
/// inside it («Cycling redundancy using the give parent id»), when it isn't:
/// a stale parent record on O2's side that lasts. Never a case for the move
/// in parts, and never retried.
const FOLDER_CYCLE: &str = "FOL-1010";

/// An error of one item of a move, with its name first when it is known:
/// «Viajes»: …
fn named_error(name: Option<&str>, err: String) -> String {
    match name {
        Some(name) => format!("«{name}»: {err}"),
        None => err,
    }
}

/// A CLI error about renaming, moving or sharing, said in Spanish when it
/// is one of the known ones; the CLI's words stay below. A folder O2 won't
/// move whole (FOL-1036) is moved in parts (`move_parts`): that error is
/// only the others' now (a rename, if O2 refuses those too).
pub(crate) fn explain_organize_error(err: &str) -> String {
    let what = if err.contains(crate::move_parts::TOO_MANY_ITEMS) {
        "O2 no hace esto de una vez con una carpeta de más de 1.000 elementos. Si era para \
         cambiarle el nombre: crea una carpeta con el nombre nuevo y mueve a ella lo que tiene \
         («Mover a…» lo hace por partes)."
    } else if err.contains("FOL-1035") {
        return explain_folder_limit(err);
    } else if err.contains(FOLDER_CYCLE) {
        "O2 no deja mover esta carpeta ahí: cree que el destino está dentro de ella \
         (FOL-1010), aunque no es así. Es un error de los datos de O2: su web falla igual. \
         Mientras lo arreglan, puedes mover el contenido de la carpeta a una carpeta nueva \
         dentro del destino. No borres la carpeta hasta que O2 lo arregle: podría llevarse \
         a la papelera el destino con todo lo que tiene."
    } else if err.contains("into itself") {
        "No se puede mover una carpeta dentro de sí misma."
    } else if err.contains("already has a folder named") {
        "Ya hay una carpeta con ese nombre allí."
    } else if err.contains("already has a file named") || err.contains("already exists there") {
        "Ya hay un archivo con ese nombre allí."
    } else if err.contains("refusing to move the root") || err.contains("root folder") {
        "La carpeta raíz de O2 no se puede mover, renombrar ni compartir."
    } else {
        return err.to_string();
    };
    format!("{what}\n{err}")
}

/// A folder O2 won't take to the trash at once (FOL-1036, more than 1,000
/// items), said in Spanish with what does work: what is left in it first,
/// in parts (the app sends files one by one), then the folder; the CLI's
/// words below. `rm -r` trashes subfolders and files before the folder
/// itself, so some may be in the trash already. For «Mover a la papelera»
/// and a sync's `--delete`.
pub(crate) fn explain_delete_error(err: &str) -> String {
    if err.contains(crate::move_parts::TOO_MANY_ITEMS) {
        format!(
            "O2 no deja llevar a la papelera de una vez una carpeta con más de 1.000 elementos. \
             Ábrela y lleva primero a la papelera lo que quede en ella, por partes (los archivos \
             van de uno en uno); después, la carpeta ya vacía.\n{err}"
        )
    } else {
        err.to_string()
    }
}

/// What a new name can't be, said in Spanish; O2's own limits (length,
/// characters) come from the CLI.
fn name_problem(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() {
        Some("Escribe un nombre.")
    } else if name.contains('/') || name.contains('\\') {
        Some("El nombre no puede llevar «/» ni «\\».")
    } else if name == "." || name == ".." {
        Some("Ese nombre no vale.")
    } else if name.starts_with('.') {
        Some("O2 no acepta nombres que empiezan por punto.")
    } else {
        None
    }
}

/// What `rename` and `share` take for an entry of the window: a folder
/// (`folder`) or a file by its typed ID, so a file whose ID a folder also
/// has is never taken for it; a file the CLI uploaded in parts by its path
/// from the root (`split_path`), so the CLI acts on every part.
fn entry_target(id: u64, folder: bool, split_path: Option<&str>) -> String {
    match split_path {
        _ if folder => crate::target::folder(id),
        Some(path) => crate::target::path(path),
        None => crate::target::file(id),
    }
}

/// `rename --json -- <target> <new name>`: the options, then `--`, then
/// what the user typed, so a name that starts with `-` is a name, not an
/// option the CLI would refuse or take (as `people::LabelChange::args`).
fn rename_args(target: String, new_name: &str) -> Vec<String> {
    vec![
        "rename".to_string(),
        "--json".to_string(),
        "--".to_string(),
        target,
        new_name.to_string(),
    ]
}

/// A file stored in parts, as the window knows it, for `rename_entry`: the
/// parts and the manifest that holds their names must change with it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameInParts {
    /// Its name now (the parts' base).
    pub name: String,
    /// The parts: `name.001`… (the CLI's) or `name.o2part.001`… (the app's).
    pub parts: Vec<crate::types::PartRef>,
    /// Its manifest (`name.o2split.json` / `name.o2manifest.json`), if it has
    /// one (the app's own format always does).
    pub manifest_id: Option<u64>,
    /// The folder they are in (`None`: the root).
    pub folder_id: Option<u64>,
    /// True for the CLI's own split (renamed by path), false for the app's
    /// `.o2part` chunks (renamed one by one).
    pub cli_split: bool,
}

/// `rename <target> <new_name> --json`.
async fn cli_rename(
    app: &AppHandle,
    cli_path: &Path,
    target: String,
    new_name: &str,
) -> Result<(), String> {
    let args = rename_args(target, new_name);
    run_cli::<Item, serde_json::Value>(app, cli_path, &args)
        .await
        .map(|_| ())
        .map_err(|err| explain_organize_error(&err))
}

/// Rename a file stored in parts so that it stays whole: a copy of its
/// manifest for the new name goes up first (it says the parts' names), then
/// the parts are renamed, then the old manifest goes to the trash. If a step
/// fails, what was done is undone as far as it can be, and nothing is left
/// half-renamed.
async fn rename_in_parts(
    app: &AppHandle,
    cli_path: &Path,
    in_parts: &RenameInParts,
    split_path: Option<&str>,
    new_name: &str,
) -> Result<(), String> {
    let old = in_parts.name.as_str();
    let cli_split = in_parts.cli_split;
    let renames: Vec<(u64, String, String)> = if cli_split {
        Vec::new()
    } else {
        // The app's chunks: each part's name is the file's plus `.o2part.NNN`.
        let mut renames = Vec::new();
        for part in &in_parts.parts {
            let renamed = transfer::renamed_part(&part.name, old, new_name)
                .ok_or_else(|| format!("«{}» no es una parte de «{old}»", part.name))?;
            renames.push((part.id, part.name.clone(), renamed));
        }
        if renames.is_empty() {
            return Err("No se han encontrado las partes del archivo".into());
        }
        renames
    };
    if cli_split && split_path.is_none() {
        return Err("Ábrelo desde su carpeta".into());
    }

    let suffix = if cli_split { ".o2split.json" } else { ".o2manifest.json" };
    let new_manifest = match in_parts.manifest_id {
        Some(manifest_id) => Some(
            transfer::upload_renamed_manifest(
                app,
                cli_path,
                manifest_id,
                in_parts.folder_id,
                &format!("{new_name}{suffix}"),
                new_name,
            )
            .await
            .map_err(|err| format!("No se ha podido preparar el manifiesto del nuevo nombre: {err}"))?,
        ),
        None => None,
    };

    let renamed: Result<(), String> = if cli_split {
        // The CLI renames every part of a file it split, by its path.
        let target = entry_target(0, false, split_path);
        cli_rename(app, cli_path, target, new_name).await
    } else {
        let mut done = 0;
        let mut failure = None;
        for (id, _, renamed) in &renames {
            if let Err(err) = cli_rename(app, cli_path, crate::target::file(*id), renamed).await {
                failure = Some(err);
                break;
            }
            done += 1;
        }
        match failure {
            None => Ok(()),
            Some(err) => {
                // Back to the names they had, as far as it goes.
                for (id, before, _) in renames.iter().take(done) {
                    let _ = cli_rename(app, cli_path, crate::target::file(*id), before).await;
                }
                Err(err)
            }
        }
    };
    if let Err(err) = renamed {
        if let Some(id) = new_manifest {
            let _ = rm_file(app, cli_path, id).await;
        }
        return Err(err);
    }

    if let Some(manifest_id) = in_parts.manifest_id
        && let Err(err) = rm_file(app, cli_path, manifest_id).await
    {
        return Err(format!(
            "«{old}» ya se llama «{new_name}», pero su manifiesto antiguo sigue en la carpeta \
             ({old}{suffix}): bórralo a mano.\n{err}"
        ));
    }
    Ok(())
}

/// Rename a file or folder (`o2cloud rename`). A file the CLI uploaded in
/// parts goes by its path (`entry_target`), so the CLI renames every part;
/// the app's own chunks are renamed one by one. Either way its manifest is
/// replaced by one for the new name (`rename_in_parts`): without it the
/// parts wouldn't be found again, to resume or to download.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn rename_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    folder: bool,
    split_path: Option<String>,
    new_name: String,
    service: Service,
    in_parts: Option<RenameInParts>,
) -> Result<(), String> {
    let new_name = new_name.trim().to_string();
    if let Some(problem) = name_problem(&new_name) {
        return Err(problem.into());
    }
    let cli_path = state.cli.path_or_err()?;
    let target = entry_target(id, folder, split_path.as_deref());
    // Only a file that has a manifest to bring along is taken apart; any
    // other goes as before.
    let in_parts = in_parts.filter(|parts| !folder && parts.manifest_id.is_some());
    let result = for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        match &in_parts {
            Some(in_parts) => {
                rename_in_parts(&app, &cli_path, in_parts, split_path.as_deref(), &new_name).await
            }
            None => cli_rename(&app, &cli_path, target, &new_name).await,
        }
    })
    .await;
    // With its new name in the listings kept (the folders of «Mover a…»
    // too); a folder's own listing, and those in it, have another path now
    // and go. A file in parts (a name in each part) as before.
    if result.is_ok() {
        if folder {
            state.listings.rename_folder(id, &new_name, service);
        } else if split_path.is_none() && in_parts.is_none() {
            state.listings.rename_file(id, &new_name, service);
        }
    }
    // Saved listings show it after «Recargar», as after an upload.
    invalidate_after_upload(&state);
    result
}

/// `mv <what> <to> --json`: `what` and the folder `to` as `target` names
/// them.
fn mv_args(what: &str, to: &str) -> Vec<String> {
    vec![
        "mv".to_string(),
        what.to_string(),
        to.to_string(),
        "--json".to_string(),
    ]
}

/// `mv` the folder `id` into `to` (`target::folder_or_root`): true if it
/// moved (or was there already), false if O2 won't move it whole
/// (FOL-1036, more than 1,000 items: see `move_parts`).
async fn mv_folder(app: &AppHandle, cli_path: &Path, id: u64, to: &str) -> Result<bool, String> {
    let args = mv_args(&crate::target::folder(id), to);
    let envelope = cli::run_envelope::<Item, serde_json::Value>(app, cli_path, &args).await?;
    folder_move_outcome(envelope.error.as_ref())
}

/// What the CLI's answer to moving a folder comes to: moved, to be moved in
/// parts (FOL-1036), or an error said in Spanish. FOL-1010 is an error, not
/// a case for the parts: the destination isn't inside the folder, so
/// splitting it would only fail later, or leave it half moved.
fn folder_move_outcome(error: Option<&CliError>) -> Result<bool, String> {
    match error {
        Some(error) if cli_error_text(error).contains(FOLDER_CYCLE) => {
            Err(explain_organize_error(&cli_error_text(error)))
        }
        Some(error) if crate::move_parts::too_many_items(error) => Ok(false),
        Some(error) => Err(explain_organize_error(&cli_error_text(error))),
        None => Ok(true),
    }
}

/// What moving folders one by one came to.
#[derive(Default, Debug, PartialEq)]
struct FolderMoves {
    /// Moved whole (or already there).
    moved: Vec<u64>,
    /// O2 won't move them whole (FOL-1036): for the queue.
    too_big: Vec<u64>,
    /// One error per folder that failed, named; the rest went on.
    failed: Vec<String>,
    /// Those folders.
    failed_ids: Vec<u64>,
}

/// Move each folder (`id`, name) with `mv`; one failing doesn't stop the
/// others, and its error says which it was.
async fn move_folders_each<F, Fut>(folders: Vec<(u64, Option<String>)>, mut mv: F) -> FolderMoves
where
    F: FnMut(u64) -> Fut,
    Fut: std::future::Future<Output = Result<bool, String>>,
{
    let mut done = FolderMoves::default();
    for (id, name) in folders {
        match mv(id).await {
            Ok(true) => done.moved.push(id),
            Ok(false) => done.too_big.push(id),
            Err(err) => {
                done.failed_ids.push(id);
                done.failed.push(named_error(name.as_deref(), err));
            }
        }
    }
    done
}

/// What `move_entries` did: the folders O2 wouldn't move whole, now moved
/// in parts by a job of the queue (none, the usual).
#[derive(Serialize, Default)]
pub struct MovedEntries {
    pub in_parts: Vec<crate::move_parts::InParts>,
    /// What O2 refused, one error per item (named); the rest was moved.
    pub failed: Vec<String>,
    /// Which of the `files` (by position) and `folders` those are: the
    /// rest was moved (or goes in parts, `in_parts`).
    pub failed_files: Vec<usize>,
    pub failed_folders: Vec<u64>,
}

/// Move files and folders into the folder `to` (its ID; `None`, the
/// root). Files go a few at a time; a chunked file's manifest after all
/// its parts, as `delete_entries` does. Folders go last, one by one; one O2
/// won't move whole (FOL-1036) goes to the queue, to be moved in parts.
/// One item O2 refuses (FOL-1010 for a folder, say) doesn't stop the rest:
/// what failed comes back in `failed`, each error with its item's name
/// (`file_names` and `folder_names`, in the order of `files` and `folders`).
/// Nothing is retried: such a refusal lasts.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn move_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    files: Vec<FileToDelete>,
    folders: Vec<u64>,
    to: Option<u64>,
    service: Service,
    file_names: Option<Vec<String>>,
    folder_names: Option<Vec<String>>,
) -> Result<MovedEntries, String> {
    let cli_path = state.cli.path_or_err()?;
    let mut errors = Vec::new();
    let mut failed_files: Vec<usize> = Vec::new();
    let mut failed_folders: Vec<u64> = Vec::new();
    let mut folder_ids: HashSet<u64> = folders.iter().copied().collect();
    let file_names = file_names.unwrap_or_default();
    let folder_names = folder_names.unwrap_or_default();
    // By ID, each part and manifest of a file in parts with its name.
    let mut id_names: HashMap<u64, String> = HashMap::new();
    for (file, name) in files.iter().zip(&file_names) {
        for id in file.ids.iter().copied().chain(file.manifest_id) {
            id_names.insert(id, name.clone());
        }
    }
    let result = for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        let to_id = to;
        let to = crate::target::folder_or_root(to);
        let mut moved = MovedEntries::default();
        let ids = files.iter().flat_map(|f| f.ids.iter().copied()).collect();
        let failed = each_parallel(&app, &cli_path, ids, &to, &id_names, &mut errors).await;
        let manifests = match &failed {
            Some(failed) => files
                .iter()
                .filter(|f| f.ids.iter().all(|id| !failed.contains(id)))
                .filter_map(|f| f.manifest_id)
                .collect(),
            None => Vec::new(),
        };
        let failed_manifests =
            each_parallel(&app, &cli_path, manifests, &to, &id_names, &mut errors).await;
        // A file fails when a part or its manifest did, or when it isn't
        // known which went (a task died).
        failed_files = match (&failed, &failed_manifests) {
            (Some(parts), Some(manifests)) => files
                .iter()
                .enumerate()
                .filter(|(_, f)| {
                    f.ids.iter().any(|id| parts.contains(id))
                        || f.manifest_id.is_some_and(|id| manifests.contains(&id))
                })
                .map(|(i, _)| i)
                .collect(),
            _ => (0..files.len()).collect(),
        };
        let named = folders
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, folder_names.get(i).cloned()))
            .collect();
        let by_folder = move_folders_each(named, |id| mv_folder(&app, &cli_path, id, &to)).await;
        failed_folders.extend(by_folder.failed_ids);
        errors.extend(by_folder.failed);
        for id in by_folder.too_big {
            // Still where it was until the job has moved all it has.
            match crate::move_parts::queue_move(&app, &cli_path, id, to_id).await {
                Ok(parts) => {
                    folder_ids.remove(&id);
                    moved.in_parts.push(parts);
                }
                Err(err) => {
                    failed_folders.push(id);
                    let name = folders
                        .iter()
                        .position(|f| *f == id)
                        .and_then(|i| folder_names.get(i));
                    errors.push(named_error(name.map(String::as_str), err));
                }
            }
        }
        Ok(moved)
    })
    .await;
    let mut moved = match result {
        Ok(moved) => moved,
        Err(error) => {
            // Refused before anything was tried, or stopped partway.
            if !errors.is_empty() {
                state.listings.clear();
                state.all_files.write().unwrap().at = None;
            }
            return Err(error);
        }
    };
    if errors.is_empty() {
        // Gone from where they were, and where they went in the listings
        // kept (the folders of «Mover a…» too); stale, as after an upload.
        let file_ids: HashSet<u64> = files
            .iter()
            .flat_map(|file| file.ids.iter().copied().chain(file.manifest_id))
            .collect();
        state
            .listings
            .move_entries(&file_ids, &folder_ids, to, service);
        invalidate_after_upload(&state);
    } else {
        state.listings.clear();
        state.all_files.write().unwrap().at = None;
    }
    moved.failed = errors;
    moved.failed_files = failed_files;
    moved.failed_folders = failed_folders;
    Ok(moved)
}

/// Something to copy: a file by its ID, or for a file the CLI uploaded in
/// parts its path (the CLI copies every part), or a folder (`folder`):
/// `cp -r` copies it with everything in it.
#[derive(Deserialize)]
pub struct CopyEntry {
    id: u64,
    #[serde(default)]
    pub folder: bool,
    split_path: Option<String>,
    name: String,
    /// Copied into its own folder, where its name is taken: the copy is
    /// named «nombre (copia)».
    #[serde(default)]
    same_folder: bool,
}

/// The name of a copy made in the file's own folder, where its name is
/// taken: «foto (copia).jpg».
fn copy_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} (copia).{ext}"),
        _ => format!("{name} (copia)"),
    }
}

/// The name of a folder copied into its own folder: «Viajes (copia)» (a
/// folder's name has no extension to keep out of the way).
fn folder_copy_name(name: &str) -> String {
    format!("{name} (copia)")
}

/// `cp [-r] <entry> <to> --json`, the copy named `copy_name` (or
/// `folder_copy_name`) in its own folder: as `--name=<name>`, one argument,
/// so a name that starts with `-` is its value, not another option.
fn copy_args(entry: &CopyEntry, to: &str) -> Vec<String> {
    let mut args = vec!["cp".to_string()];
    if entry.folder {
        args.push("-r".to_string());
    }
    args.push(entry_target(
        entry.id,
        entry.folder,
        entry.split_path.as_deref(),
    ));
    args.push(to.to_string());
    if entry.same_folder {
        let name = if entry.folder {
            folder_copy_name(&entry.name)
        } else {
            copy_name(&entry.name)
        };
        args.push(format!("--name={name}"));
    }
    args.push("--json".to_string());
    args
}

/// Copy files and folders into the folder `to` (its ID; `None`, the root)
/// on O2's side, with nothing downloaded (`o2cloud cp`, `cp -r` for a
/// folder), a few at a time. Into their own folder the copies are named
/// «nombre (copia)». A file in parts with the app's old format can't be
/// copied (its manifest holds the parts' IDs); files in parts in the CLI's
/// format are copied by their path.
#[tauri::command]
pub async fn copy_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    entries: Vec<CopyEntry>,
    to: Option<u64>,
    service: Service,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    let result = for_window_service(&state, service, copy_items(&app, &cli_path, entries, to)).await;
    // The copies have IDs no listing kept has: a folder they went to is
    // listed again when opened (the root, whose `ls` is the whole account's,
    // after «Recargar», as after an upload).
    if let Some(to) = to {
        state.listings.forget_listing_of(to, service);
    }
    invalidate_after_upload(&state);
    result
}

/// `copy_entries`' copies, a few at a time, each on a task of its own for
/// the service of the work running now.
async fn copy_items(
    app: &AppHandle,
    cli_path: &Path,
    entries: Vec<CopyEntry>,
    to: Option<u64>,
) -> Result<(), String> {
    ensure_session(app, cli_path).await?;
    let to = crate::target::folder_or_root(to);
    let semaphore = Arc::new(Semaphore::new(PARALLEL_DELETES));
    let mut tasks = JoinSet::new();
    let service = cli::run_service();
    for entry in entries {
        let Ok(permit) = semaphore.clone().acquire_owned().await else {
            break;
        };
        let app = app.clone();
        let cli_path = cli_path.to_path_buf();
        let args = copy_args(&entry, &to);
        tasks.spawn(async move {
            let _permit = permit;
            let (copied, other_service) = cli::spawned_for(
                service,
                run_cli::<Item, serde_json::Value>(&app, &cli_path, &args),
            )
            .await;
            let copied = copied
                .map(|_| ())
                .map_err(|err| format!("{}: {}", entry.name, explain_organize_error(&err)));
            (copied, other_service)
        });
    }
    let mut errors = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((copied, other_service)) => {
                if other_service {
                    cli::note_other_service();
                }
                if let Err(err) = copied {
                    errors.push(err);
                }
            }
            Err(err) => errors.push(err.to_string()),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// What `o2cloud find --json` gives: folders and raw files (parts and
/// manifests too) whose names have the text, wherever they are.
struct FindOutput {
    folders: Vec<FoundFolder>,
    files: Vec<RemoteFile>,
}

impl FindOutput {
    /// The folders and files `find` listed (schema 2); anything without an
    /// ID is left out.
    fn from_envelope(found: Envelope<Item, serde_json::Value>) -> Self {
        let mut output = Self {
            folders: Vec::new(),
            files: Vec::new(),
        };
        for item in found.items {
            match item.kind {
                Some(Kind::Folder) => output.folders.extend(item.id().map(|id| FoundFolder {
                    id,
                    name: item.name.unwrap_or_default(),
                    path: item.path.unwrap_or_default(),
                })),
                Some(Kind::File) => output.files.extend(RemoteFile::from_item(item)),
                _ => {}
            }
        }
        output
    }
}

#[derive(Serialize, Clone)]
pub struct FoundFolder {
    pub id: u64,
    pub name: String,
    pub path: String,
}

/// A file found, as the folder views show it (parts grouped), with the
/// folder it's in.
#[derive(Serialize)]
pub struct FoundFile {
    #[serde(flatten)]
    pub file: LogicalFile,
    pub folder_path: String,
}

#[derive(Serialize)]
pub struct SearchResult {
    pub folders: Vec<FoundFolder>,
    pub files: Vec<FoundFile>,
    /// True when there were more than `SEARCH_LIMIT` matches: only the first
    /// are shown.
    pub truncated: bool,
}

/// At most this many files and folders each, so a short word doesn't fill
/// the view with the whole account.
const SEARCH_LIMIT: usize = 2_000;

/// What a whole-account search asks the CLI's `find`: text and the filters
/// `find` takes (names, kinds, sizes, dates, folder, order). All are
/// optional but some text or a filter.
#[derive(Deserialize, Debug, Default, Clone, PartialEq)]
pub struct SearchFilters {
    /// Text the name contains, any case.
    #[serde(default)]
    pub query: String,
    /// A `*`/`?` pattern the whole name matches, any case.
    #[serde(default)]
    pub name: Option<String>,
    /// `folder`, `photo`, `video`, `music` or `document`.
    #[serde(default)]
    pub types: Vec<String>,
    /// Bytes with an optional K/M/G/T suffix, as `find --min-size` takes.
    #[serde(default)]
    pub min_size: Option<String>,
    #[serde(default)]
    pub max_size: Option<String>,
    /// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`.
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub added_after: Option<String>,
    #[serde(default)]
    pub added_before: Option<String>,
    /// Path or ID of a folder to search under.
    #[serde(default)]
    pub within: Option<String>,
    /// `name`, `size`, `date` or `added`.
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub reverse: bool,
}

const FIND_TYPES: [&str; 5] = ["folder", "photo", "video", "music", "document"];
const FIND_SORTS: [&str; 4] = ["name", "size", "date", "added"];

fn clean_search_value(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// A size as `find --min-size`/`--max-size` takes it, turned into bytes
/// (`500K`, `10M`, `1.5G`, or plain bytes). The CLI's own grammar, checked
/// here so the error is in Spanish and before a CLI run.
fn parse_find_size(text: &str) -> Option<u64> {
    let t = text.trim();
    let split = t
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(t.len());
    let (number, unit) = t.split_at(split);
    let value: f64 = number.parse().ok()?;
    let unit = unit.trim().to_ascii_lowercase();
    let factor = match unit.strip_suffix('b').unwrap_or(&unit) {
        "" => 1.0,
        "k" | "ki" => 1024.0,
        "m" | "mi" => 1024.0 * 1024.0,
        "g" | "gi" => 1024.0 * 1024.0 * 1024.0,
        "t" | "ti" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let bytes = (value * factor).round();
    (bytes.is_finite() && bytes >= 0.0 && bytes < u64::MAX as f64).then_some(bytes as u64)
}

fn size_filter(value: Option<String>, what: &str) -> Result<Option<String>, String> {
    let Some(text) = clean_search_value(value) else {
        return Ok(None);
    };
    parse_find_size(&text)
        .map(|bytes| Some(bytes.to_string()))
        .ok_or_else(|| format!("El tamaño {what} «{text}» no es válido: usa, por ejemplo, 500K o 10M."))
}

/// Whether `text` is a date as `find --after`/`--before` takes it:
/// `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, a real day of the calendar.
fn valid_find_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let digits = |s: &str, len: usize| s.len() == len && s.bytes().all(|b| b.is_ascii_digit());
    let (y, m, d) = match parts.as_slice() {
        [y] => (*y, "01", "01"),
        [y, m] => (*y, *m, "01"),
        [y, m, d] => (*y, *m, *d),
        _ => return false,
    };
    if !digits(y, 4) || !digits(m, 2) || !digits(d, 2) {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<i64>(), m.parse::<i64>(), d.parse::<i64>()) else {
        return false;
    };
    if y < 1970 || !(1..=12).contains(&m) || d < 1 {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    d <= days
}

fn date_filter(value: Option<String>, what: &str) -> Result<Option<String>, String> {
    let Some(text) = clean_search_value(value) else {
        return Ok(None);
    };
    if valid_find_date(&text) {
        Ok(Some(text))
    } else {
        Err(format!(
            "La fecha {what} «{text}» no es válida: usa 2024, 2024-05 o 2024-05-31."
        ))
    }
}

/// `find`'s arguments for `filters`: options first, then `--` and the
/// text, so text that starts with `-` is looked for, not taken for an
/// option (as `rename_args`). Without text, only the filters go.
/// `find` looks at each part of a file in parts on its own: a small last
/// part, none of them over 4 GB, and all of them documents by their names
/// (`clip.mp4.001`). So a size is asked for as any size, and photos,
/// videos and music with the documents too: `search_result` picks among
/// the whole files.
fn search_args(filters: &SearchFilters) -> Result<Vec<String>, String> {
    let query = filters.query.trim();
    let name = clean_search_value(filters.name.clone());
    let types: Vec<String> = filters
        .types
        .iter()
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if let Some(bad) = types.iter().find(|t| !FIND_TYPES.contains(&t.as_str())) {
        return Err(format!(
            "El tipo de archivo «{bad}» no es válido: usa folder, photo, video, music o document."
        ));
    }
    let min_size = size_filter(filters.min_size.clone(), "mínimo")?;
    let max_size = size_filter(filters.max_size.clone(), "máximo")?;
    let after = date_filter(filters.after.clone(), "desde")?;
    let before = date_filter(filters.before.clone(), "hasta")?;
    let added_after = date_filter(filters.added_after.clone(), "de añadido desde")?;
    let added_before = date_filter(filters.added_before.clone(), "de añadido hasta")?;
    let within = clean_search_value(filters.within.clone());
    let sort = clean_search_value(filters.sort.clone()).map(|s| s.to_ascii_lowercase());
    if let Some(bad) = sort.as_deref().filter(|s| !FIND_SORTS.contains(s)) {
        return Err(format!(
            "El orden «{bad}» no es válido: usa name, size, date o added."
        ));
    }
    let has_filter = name.is_some()
        || !types.is_empty()
        || min_size.is_some()
        || max_size.is_some()
        || after.is_some()
        || before.is_some()
        || added_after.is_some()
        || added_before.is_some()
        || within.is_some();
    if query.is_empty() && !has_filter {
        return Err("Escribe al menos 2 letras o elige algún filtro para buscar en toda la cuenta.".into());
    }
    if query.chars().count() < 2 && !has_filter {
        return Err("Escribe al menos 2 letras para buscar en toda la cuenta.".into());
    }
    let mut args: Vec<String> = vec!["find".into(), "--json".into()];
    if let Some(name) = name {
        args.push(format!("--name={name}"));
    }
    for kind in &types {
        args.push("--type".into());
        args.push(kind.clone());
    }
    if types.iter().any(|kind| kind != "folder") && !types.iter().any(|kind| kind == "document") {
        args.push("--type".into());
        args.push("document".into());
    }
    let any_size = (min_size.is_some() || max_size.is_some()).then(|| "0".to_string());
    for (flag, value) in [
        ("--min-size", any_size),
        ("--after", after),
        ("--before", before),
        ("--added-after", added_after),
        ("--added-before", added_before),
    ] {
        if let Some(value) = value {
            args.push(flag.into());
            args.push(value);
        }
    }
    if let Some(within) = within {
        args.push(format!("--in={within}"));
    }
    if let Some(sort) = sort {
        args.push("-s".into());
        args.push(sort);
    }
    if filters.reverse {
        args.push("-r".into());
    }
    if !query.is_empty() {
        args.push("--".into());
        args.push(query.to_string());
    }
    Ok(args)
}

/// Files and folders in the whole account `filters` asks for (`o2cloud
/// find`, case-insensitive). The app's hidden folder is left out, and files
/// in parts are grouped as in a folder view.
#[tauri::command]
pub async fn search_account(
    app: AppHandle,
    state: State<'_, AppState>,
    filters: SearchFilters,
) -> Result<SearchResult, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = search_args(&filters)?;
    let found = cli::run_envelope_ok(&app, &cli_path, &args).await?;
    Ok(search_result(FindOutput::from_envelope(found), &filters))
}

/// Whether the folder at `path` is hidden, or inside one.
fn hidden_dir(path: &str) -> bool {
    in_hidden_folder(Some(&format!("{}/x", path.trim_end_matches('/'))))
}

/// Whether the whole file `file` is of the kinds and sizes `filters` asks
/// for (see `search_args`).
fn asked_for(file: &LogicalFile, filters: &SearchFilters) -> bool {
    let kind = match crate::home::kind_of(&file.name) {
        "photos" => "photo",
        "videos" => "video",
        "music" => "music",
        _ => "document",
    };
    let size = |value: &Option<String>| value.as_deref().and_then(parse_find_size);
    let mut kinds = filters.types.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).peekable();
    (kinds.peek().is_none() || kinds.any(|asked| asked.eq_ignore_ascii_case(kind)))
        && size(&filters.min_size).is_none_or(|min| file.size >= min)
        && size(&filters.max_size).is_none_or(|max| file.size <= max)
}

/// `files` in the order `filters` asks for (by name, if none), before any
/// is left out for being too many: the largest are the account's. The ones
/// O2 gives no date go last either way, and equals go by name.
fn sort_found(files: &mut [FoundFile], filters: &SearchFilters) {
    use std::cmp::Ordering;
    let turned = |order: Ordering| if filters.reverse { order.reverse() } else { order };
    let by_date = |a: &Option<String>, b: &Option<String>| match (a, b) {
        // The CLI writes every date as `YYYY-MM-DDTHH:MM:SSZ`: as text, in order.
        (Some(a), Some(b)) => turned(a.cmp(b)),
        (a, b) => b.is_some().cmp(&a.is_some()),
    };
    files.sort_by_cached_key(|found| found.file.name.to_lowercase());
    match filters.sort.as_deref().map(str::trim) {
        Some("size") => files.sort_by(|a, b| turned(a.file.size.cmp(&b.file.size))),
        Some("date") => files.sort_by(|a, b| by_date(&a.file.date, &b.file.date)),
        Some("added") => files.sort_by(|a, b| by_date(&a.file.added, &b.file.added)),
        _ if filters.reverse => files.reverse(),
        _ => {}
    }
}

/// What `find` gave, as the search shows it: parts as the file they are,
/// and of the files, those `filters` asks for (`asked_for`), in its order.
fn search_result(found: FindOutput, filters: &SearchFilters) -> SearchResult {
    let mut folders: Vec<FoundFolder> = found
        .folders
        .into_iter()
        .filter(|folder| folder.path != "/" && !hidden_dir(&folder.path))
        .collect();
    folders.sort_by_key(|folder| folder.path.to_lowercase());
    // Parts and manifests group by the folder they're in.
    let mut by_folder: std::collections::BTreeMap<String, Vec<RemoteFile>> = Default::default();
    for file in found.files {
        let folder = file
            .path
            .as_deref()
            .and_then(|path| path.rsplit_once('/'))
            .map(|(folder, _)| if folder.is_empty() { "/" } else { folder })
            .unwrap_or("/")
            .to_string();
        if hidden_dir(&folder) {
            continue;
        }
        by_folder.entry(folder).or_default().push(file);
    }
    let mut files = Vec::new();
    for (folder_path, raw) in by_folder {
        let (logical, _) = transfer::group_logical_files(raw);
        let asked = logical.into_iter().filter(|file| asked_for(file, filters));
        files.extend(asked.map(|file| FoundFile {
            file,
            folder_path: folder_path.clone(),
        }));
    }
    sort_found(&mut files, filters);
    let truncated = folders.len() > SEARCH_LIMIT || files.len() > SEARCH_LIMIT;
    folders.truncate(SEARCH_LIMIT);
    files.truncate(SEARCH_LIMIT);
    SearchResult {
        folders,
        files,
        truncated,
    }
}

/// A public link (`o2cloud share --json`), as the front reads it.
#[derive(Serialize, Debug, PartialEq)]
pub struct SharedLink {
    pub id: u64,
    pub url: String,
    pub path: Option<String>,
    /// True for a folder's link; else one to files.
    pub folder: bool,
}

/// A link as `share`, `shares` and `unshare` give it (schema 2). A link to
/// a folder has `uses`, `folderid`, `path` and `name`; one to files (CLI
/// 2.2) has `name` (its first file's) and no folder.
#[derive(Deserialize)]
struct LinkItem {
    #[serde(flatten)]
    item: Item,
    #[serde(default)]
    url: Option<String>,
    /// `folder` or `file`.
    #[serde(default)]
    target_kind: Option<String>,
    /// How many times a folder's link was opened.
    #[serde(default)]
    uses: Option<u64>,
    /// How many files a link to files has.
    #[serde(default)]
    count: Option<u64>,
    /// A signed link to the picture of a link to files' first file.
    #[serde(default)]
    thumbnail: Option<String>,
    /// `unshare` of a folder (not of a link's ID): the folder whose link
    /// this was.
    #[serde(default, deserialize_with = "crate::types::null_as_default")]
    target_ids: Vec<u64>,
}

impl LinkItem {
    fn is_folder_link(&self) -> bool {
        self.target_kind.as_deref() == Some("folder")
    }
}

/// The link `share` made.
fn shared_link(shared: Envelope<LinkItem, serde_json::Value>) -> Result<SharedLink, String> {
    shared
        .items
        .into_iter()
        .filter(|link| link.item.kind == Some(Kind::Link))
        .find_map(|link| {
            Some(SharedLink {
                id: link.item.id()?,
                folder: link.is_folder_link(),
                url: link.url?,
                path: link.item.path,
            })
        })
        .ok_or_else(|| "El CLI no devolvió el enlace.".to_string())
}

/// Make a public link to a file or folder (`o2cloud share`). Anyone with
/// it can open what it points to. Named as in `rename_entry`
/// (`entry_target`).
#[tauri::command]
pub async fn share_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    folder: bool,
    split_path: Option<String>,
    service: Service,
) -> Result<SharedLink, String> {
    let cli_path = state.cli.path_or_err()?;
    let target = entry_target(id, folder, split_path.as_deref());
    let args = vec!["share".to_string(), target, "--json".to_string()];
    for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        run_cli(&app, &cli_path, &args)
            .await
            .and_then(shared_link)
            .map_err(|err| explain_organize_error(&err))
    })
    .await
}

/// A public link `o2cloud shares --json` lists, as the front reads it: a
/// folder's, or (CLI 2.2) one to files.
#[derive(Serialize, Debug, PartialEq)]
pub struct ListedLink {
    pub id: u64,
    pub url: String,
    /// A folder's link; else one to files.
    pub folder: bool,
    /// The folder's name, or a link to files' first file's; a file the CLI
    /// split in parts by its own name (`parts`).
    pub name: Option<String>,
    /// A folder's link: how many times it was opened, and the folder.
    pub uses: Option<u64>,
    pub folderid: Option<u64>,
    pub path: Option<String>,
    /// A link to files: how many it has, when it was made (ISO 8601), and
    /// its first file's picture (only the services' own links).
    pub count: Option<u64>,
    pub created: Option<String>,
    pub thumbnail: Option<String>,
    /// Its files are, by their names, the parts of one file the CLI split
    /// (`name.001`, `name.002`, …): sharing that file shares them all.
    pub parts: bool,
}

/// The links `shares` lists: the folders' (all the app listed with CLI
/// 1.x) and, since CLI 2.2, the ones to files.
fn listed_links(shares: Envelope<LinkItem, serde_json::Value>) -> Vec<ListedLink> {
    shares
        .items
        .into_iter()
        .filter(|link| link.item.kind == Some(Kind::Link))
        .filter_map(|link| {
            let folder = link.is_folder_link();
            let count = link.count;
            // `share` of a file in parts makes one link to all its parts,
            // which `shares` names by the first.
            let whole = (!folder && count.unwrap_or(1) > 1)
                .then(|| link.item.name.as_deref().and_then(transfer::cli_part_name))
                .flatten()
                .filter(|(_, number)| *number == 1)
                .map(|(base, _)| base);
            Some(ListedLink {
                id: link.item.id()?,
                url: link.url?,
                folder,
                parts: whole.is_some(),
                name: whole.or(link.item.name),
                uses: link.uses,
                folderid: link.item.folderid,
                path: link.item.path,
                count,
                created: link.item.created,
                thumbnail: o2_link(link.thumbnail),
            })
        })
        .collect()
}

#[tauri::command]
pub async fn list_shares(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<ListedLink>, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec!["shares".to_string(), "--json".to_string()];
    Ok(listed_links(
        cli::run_envelope_ok(&app, &cli_path, &args).await?,
    ))
}

/// What `unshare_link` says of a link that isn't there any more (the front
/// lists them again on it).
const LINK_GONE: &str = "Ese enlace ya no existe.";

/// Whether to send `unshare link:<link_id>`, from what `shares` listed just
/// before (`listed`), and the link's kind if so (`true`: a folder's). Only
/// a link of the kind the window showed (`folder`; either if not known)
/// with that ID is sent: one that is gone is `LINK_GONE`, even if a link
/// of the other kind has its ID, which `unshare link:<id>` would remove
/// instead (`unshared` would say so, but after).
///
/// `shares` fails whole when O2's list of links to files does: a folder's
/// link is sent all the same, as before CLI 2.5.0 (`unshared` checks it was
/// that one); a link to files isn't, and the error is said. So is an ended
/// session, one of another service, or one the CLI can't read: told by
/// their words, since `session_of_another_service()` would note one for the
/// work running now, which would end as that once the link was removed.
fn link_to_unshare(
    listed: Result<Vec<ListedLink>, String>,
    link_id: u64,
    folder: Option<bool>,
) -> Result<bool, String> {
    match listed {
        Ok(links) => links
            .iter()
            .find(|link| link.id == link_id && folder.is_none_or(|folder| link.folder == folder))
            .map(|link| link.folder)
            .ok_or_else(|| LINK_GONE.to_string()),
        Err(error)
            if folder == Some(true)
                && error != SESSION_EXPIRED
                && error != OTHER_SERVICE_NOW
                && !crate::cli_schema::unreadable_session(&error) =>
        {
            Ok(true)
        }
        Err(error) => Err(error),
    }
}

/// The links an `unshare` removed, named as the user knows them.
fn removed_links(links: &[&LinkItem]) -> String {
    let mut names: Vec<String> = Vec::new();
    for link in links {
        let id = link.item.ids.first().copied().unwrap_or_default();
        let name = match (link.is_folder_link(), link.item.path.as_deref()) {
            (true, Some(path)) => format!("el enlace de la carpeta «{path}»"),
            (true, None) => format!("el enlace {id}, a una carpeta"),
            (false, _) => format!("el enlace {id}, a archivos"),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(", ")
}

/// What `unshare link:<link_id>` did: removed that link (of the kind
/// `folder` says, if known), or an error that says what it did instead.
/// `link:<id>` is only a link's ID (CLI 2.5.0): one that is gone fails
/// (`not_found`, said as `LINK_GONE`), never a folder of that ID; and one
/// that both a link to files and a folder's link have is refused. A link
/// of the other kind than the window showed, if the one shown went and
/// another has its ID, is said as what it is.
fn unshared(
    run: Envelope<LinkItem, serde_json::Value>,
    link_id: u64,
    folder: Option<bool>,
) -> Result<(), String> {
    if let Some(error) = &run.error {
        if error.code == "not_found" {
            return Err(LINK_GONE.into());
        }
        let text = cli_error_text(error);
        if error
            .message
            .contains("is the ID of a link to files and of a link to a folder")
        {
            return Err(format!(
                "Ese número es el de un enlace a archivos y también el de un enlace a una \
                 carpeta, y el CLI no sabe cuál quitar: quítalo desde la web de {}.\n{text}",
                service::of_work().short()
            ));
        }
        return Err(explain_organize_error(&text));
    }
    let removed: Vec<&LinkItem> = run
        .items
        .iter()
        .filter(|link| {
            link.item.kind == Some(Kind::Link) && link.item.action == Some(Action::Unshared)
        })
        .collect();
    let asked = |link: &LinkItem| {
        link.item.ids == [link_id]
            && link.target_ids.is_empty()
            && folder.is_none_or(|folder| link.is_folder_link() == folder)
    };
    match removed.as_slice() {
        [link] if asked(link) => Ok(()),
        [] => Err(
            "El CLI no dijo qué enlace ha quitado: vuelve a abrir Enlaces compartidos para \
             comprobarlo."
                .into(),
        ),
        others => Err(format!(
            "Ese enlace ya no existía, y el CLI ha quitado en su lugar {}: quien lo tenga ya no \
             podrá abrirlo. Si hacía falta, vuelve a compartir lo que enlazaba.",
            removed_links(others)
        )),
    }
}

/// `unshare link:<link_id> --json`: that link only (CLI 2.5.0).
fn unshare_args(link_id: u64) -> Vec<String> {
    vec![
        "unshare".to_string(),
        crate::target::link(link_id),
        "--json".to_string(),
    ]
}

/// Remove a public link, a folder's or one to files (`folder`, as the
/// window showed it), by the link's ID (`o2cloud unshare link:<id>`). What
/// it pointed to stays. Only a link of that kind `shares` still lists is
/// sent (`link_to_unshare`), and `unshared` checks it was that link.
#[tauri::command]
pub async fn unshare_link(
    app: AppHandle,
    state: State<'_, AppState>,
    link_id: u64,
    folder: Option<bool>,
    service: Service,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        let shares = vec!["shares".to_string(), "--json".to_string()];
        let listed = cli::run_envelope_ok(&app, &cli_path, &shares)
            .await
            .map(listed_links);
        let folder = link_to_unshare(listed, link_id, folder)?;
        unshared(
            cli::run_envelope(&app, &cli_path, &unshare_args(link_id)).await?,
            link_id,
            Some(folder),
        )
    })
    .await
}

/// Something in O2's trash (`o2cloud trash --json`), as the front reads
/// it. What is inside a trashed folder isn't listed: it comes back with the
/// folder.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TrashItem {
    pub id: u64,
    /// `folder`, `file`, or `unknown` for one the CLI can't handle.
    pub kind: String,
    pub name: String,
    /// `picture`, `video`, `audio`, `file`; none for a folder.
    pub mediatype: Option<String>,
    pub size: Option<u64>,
    /// When it went to the trash, ISO 8601.
    pub deleted: Option<String>,
    /// When O2 deletes it for good.
    pub expires: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct TrashListing {
    pub items: Vec<TrashItem>,
    /// Bytes, from `quota`: what is inside trashed folders too.
    pub trash_size: u64,
    pub trash_expiry_minutes: Option<u64>,
    /// The listing stopped early.
    pub truncated: bool,
}

/// The `summary` of `trash --json` (schema 2).
#[derive(Deserialize, Default)]
struct TrashSummary {
    /// `null` when O2's space couldn't be read: 0 then.
    #[serde(default, deserialize_with = "crate::types::null_as_default")]
    trash_size: u64,
    #[serde(default)]
    trash_expiry_minutes: Option<u64>,
    #[serde(default)]
    truncated: bool,
}

/// The kind of something in the trash as the app names it, and takes it
/// back (`TrashRef`).
fn trash_kind(kind: Option<Kind>) -> String {
    match kind {
        Some(Kind::Folder) => "folder",
        Some(Kind::File) => "file",
        _ => "unknown",
    }
    .to_string()
}

/// What `trash --json` listed; anything without an ID is left out.
fn trash_listing(listed: Envelope<Item, TrashSummary>) -> TrashListing {
    TrashListing {
        items: listed
            .items
            .into_iter()
            .filter_map(|item| {
                Some(TrashItem {
                    id: item.id()?,
                    kind: trash_kind(item.kind),
                    name: item.name.unwrap_or_default(),
                    mediatype: item.media_type,
                    size: item.size,
                    deleted: item.deleted,
                    expires: item.expires,
                })
            })
            .collect(),
        trash_size: listed.summary.trash_size,
        trash_expiry_minutes: listed.summary.trash_expiry_minutes,
        truncated: listed.summary.truncated,
    }
}

/// An item of the trash as the CLI takes it, with its kind: a folder and a
/// file can share an ID.
#[derive(Deserialize, Clone, Debug)]
pub struct TrashRef {
    pub id: u64,
    pub kind: String,
}

fn trash_targets(items: &[TrashRef]) -> Result<Vec<String>, String> {
    if items.is_empty() {
        return Err("No hay nada elegido.".into());
    }
    items
        .iter()
        .map(|item| match item.kind.as_str() {
            "folder" | "file" => Ok(format!("{}:{}", item.kind, item.id)),
            _ => Err(format!(
                "La versión del CLI no sabe qué es el elemento {}.",
                item.id
            )),
        })
        .collect()
}

/// What `trash restore` and `trash rm` say: what went right, and the rest
/// with why.
#[derive(Serialize, Debug, Default)]
pub struct TrashOutcome {
    pub done: Vec<TrashDone>,
    pub failed: Vec<TrashFailed>,
    pub warnings: Vec<String>,
}

/// Something restored, or deleted for good.
#[derive(Serialize, Debug, PartialEq)]
pub struct TrashDone {
    pub id: Option<u64>,
    pub kind: String,
    pub name: String,
}

/// Something the trash didn't restore or delete (or, emptying it, still
/// has), with why.
#[derive(Serialize, Debug, PartialEq)]
pub struct TrashFailed {
    pub id: Option<u64>,
    pub kind: String,
    pub name: String,
    pub error: String,
}

impl TrashFailed {
    fn from_item(item: Item) -> Self {
        Self {
            id: item.id(),
            kind: trash_kind(item.kind),
            name: item.name.unwrap_or_default(),
            error: item
                .error
                .map(|error| cli_error_text(&error))
                .unwrap_or_default(),
        }
    }
}

/// The `summary` of `trash restore` (`trash rm` has no `warnings`).
#[derive(Deserialize, Default)]
struct TrashActionSummary {
    #[serde(default)]
    warnings: Vec<String>,
}

/// What is in O2's trash right now (`trash --json`), as the trash view and
/// the snapshot purge read it.
async fn fetch_trash_listing(app: &AppHandle, cli_path: &Path) -> Result<TrashListing, String> {
    let args = vec!["trash".to_string(), "--json".to_string()];
    Ok(trash_listing(
        cli::run_envelope_ok(app, cli_path, &args).await?,
    ))
}

/// What is in O2's trash.
#[tauri::command]
pub async fn trash_list(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TrashListing, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    fetch_trash_listing(&app, &cli_path).await
}

/// Bring items back where they were (a folder with all it had; O2 renames
/// it `name (1)` if its place has one of that name again).
#[tauri::command]
pub async fn trash_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<TrashRef>,
    service: Service,
) -> Result<TrashOutcome, String> {
    let cli_path = state.cli.path_or_err()?;
    let runs = trash_runs("restore", &["--json"], &items)?;
    let result = for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        trash_in_runs(&items, runs, |args| trash_run(&app, &cli_path, args)).await
    })
    .await;
    // They're back in their folders.
    invalidate_after_upload(&state);
    result
}

/// Delete items of the trash for good. The CLI only takes IDs the trash
/// lists right then, and none in use.
#[tauri::command]
pub async fn trash_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<TrashRef>,
    service: Service,
) -> Result<TrashOutcome, String> {
    let cli_path = state.cli.path_or_err()?;
    let runs = trash_runs("rm", &["-y", "--json"], &items)?;
    let outcome = for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        trash_in_runs(&items, runs, |args| trash_run(&app, &cli_path, args)).await
    })
    .await;
    state.listings.forget_reads();
    outcome
}

/// The runs of `trash restore` or `trash rm` (`action`, with `options`
/// after the items) that take `items`: at most `RM_BATCH` in each, as
/// `rm`'s. A whole selection in one run doesn't fit a command line once it
/// is of thousands (Windows takes 32,767 characters).
fn trash_runs(
    action: &str,
    options: &[&str],
    items: &[TrashRef],
) -> Result<Vec<Vec<String>>, String> {
    let runs = trash_targets(items)?
        .chunks(RM_BATCH)
        .map(|targets| {
            let mut args = vec!["trash".to_string(), action.to_string()];
            args.extend(targets.iter().cloned());
            args.extend(options.iter().map(|option| option.to_string()));
            args
        })
        .collect();
    Ok(runs)
}

/// Run `runs` (`trash_runs` of `items`) one after another, adding up what
/// each did: `run` runs one and reads it (`trash_run`). One that fails
/// whole (an ended session, an item no longer in the trash) is the last.
/// The first one's error is the command's, as when all went in one run;
/// after others, what they did is said, with the items of this one and of
/// those not run as not done, and why.
async fn trash_in_runs<R, F>(
    items: &[TrashRef],
    runs: Vec<Vec<String>>,
    run: R,
) -> Result<TrashOutcome, String>
where
    R: Fn(Vec<String>) -> F,
    F: std::future::Future<Output = Result<TrashOutcome, String>>,
{
    let mut outcome = TrashOutcome::default();
    for (n, args) in runs.into_iter().enumerate() {
        match run(args).await {
            Ok(done) => {
                outcome.done.extend(done.done);
                outcome.failed.extend(done.failed);
                outcome.warnings.extend(done.warnings);
            }
            Err(error) if n == 0 => return Err(error),
            Err(error) => {
                let left = items.iter().skip(n * RM_BATCH);
                outcome.failed.extend(left.map(|item| TrashFailed {
                    id: Some(item.id),
                    kind: item.kind.clone(),
                    name: String::new(),
                    error: error.clone(),
                }));
                break;
            }
        }
    }
    Ok(outcome)
}

/// One run of `trash restore` or `trash rm`.
async fn trash_run(
    app: &AppHandle,
    cli_path: &Path,
    args: Vec<String>,
) -> Result<TrashOutcome, String> {
    trash_outcome(cli::run_envelope(app, cli_path, &args).await?)
}

/// A partial failure (exit 6): some items failed, and the items say which.
fn partial_failure(error: &CliError) -> bool {
    error.code == "partial_failure" || error.exit_code == Some(6)
}

/// What `trash restore` or `trash rm` did, item by item (`restored` or
/// `purged`, `failed` with why). Some failing (exit 6) still says what was
/// done; any other error is the command's.
fn trash_outcome(run: Envelope<Item, TrashActionSummary>) -> Result<TrashOutcome, String> {
    if let Some(error) = &run.error
        && !partial_failure(error)
    {
        // Not in the trash (exit 3): nothing was done.
        return Err(if error.code == "not_found" {
            "Ya no está en la papelera: vuelve a abrirla para verla como está ahora.".into()
        } else {
            error.message_for_app()
        });
    }
    let mut outcome = TrashOutcome {
        warnings: run.summary.warnings,
        ..TrashOutcome::default()
    };
    for item in run.items {
        match item.action {
            Some(Action::Restored | Action::Purged) => outcome.done.push(TrashDone {
                id: item.id(),
                kind: trash_kind(item.kind),
                name: item.name.unwrap_or_default(),
            }),
            Some(Action::Failed) => outcome.failed.push(TrashFailed::from_item(item)),
            _ => {}
        }
    }
    Ok(outcome)
}

/// The most own snapshots one compaction deletes for good from the trash:
/// enough to clear what old compactions left, without one clean-up running
/// away; the next compaction carries on with the rest.
const SNAPSHOT_TRASH_PURGE_LIMIT: usize = 1000;

/// The own snapshots in a trash listing that can be deleted for good: files
/// only, named exactly as this device names its snapshots
/// (`is_own_snapshot_name`), and never `keep` (the snapshot just uploaded).
/// Anything else in the trash — a folder, a file of another name, another
/// device's snapshot — is left alone.
fn own_snapshot_trash_refs(
    items: &[TrashItem],
    device_id: &str,
    keep: Option<u64>,
    limit: usize,
) -> Vec<TrashRef> {
    let mut seen = HashSet::new();
    items
        .iter()
        .filter(|item| item.kind == "file")
        .filter(|item| Some(item.id) != keep)
        .filter(|item| library::is_own_snapshot_name(&item.name, device_id))
        .filter(|item| seen.insert(item.id))
        .take(limit)
        .map(|item| TrashRef {
            id: item.id,
            kind: "file".into(),
        })
        .collect()
}

/// Delete for good the own snapshots in `items` (a trash listing), in runs
/// of `trash rm file:<id>… -y --json` (`trash_runs`: `RM_BATCH` at a time):
/// `run` runs one and reads it (`trash_run`). Nothing of another kind or
/// name is ever named.
async fn purge_trashed_snapshots<R, F>(
    items: &[TrashItem],
    device_id: &str,
    keep: Option<u64>,
    run: R,
) -> Result<TrashOutcome, String>
where
    R: Fn(Vec<String>) -> F,
    F: std::future::Future<Output = Result<TrashOutcome, String>>,
{
    let refs = own_snapshot_trash_refs(items, device_id, keep, SNAPSHOT_TRASH_PURGE_LIMIT);
    if refs.is_empty() {
        return Ok(TrashOutcome::default());
    }
    let runs = trash_runs("rm", &["-y", "--json"], &refs)?;
    trash_in_runs(&refs, runs, run).await
}

/// Delete for good this device's old snapshots from O2's trash: those the
/// compaction just took there and any left by earlier ones. Best-effort: an
/// error listing or deleting leaves no trace, so compaction never fails nor
/// loses its book for what is still in the trash; the next compaction tries
/// again.
async fn purge_own_trashed_snapshots(
    app: &AppHandle,
    cli_path: &Path,
    device_id: &str,
    keep: Option<u64>,
) {
    let Ok(listing) = fetch_trash_listing(app, cli_path).await else {
        return;
    };
    let _ = purge_trashed_snapshots(&listing.items, device_id, keep, |args| {
        trash_run(app, cli_path, args)
    })
    .await;
}

/// What emptying the trash did (`trash empty --json`), as the front reads
/// it.
#[derive(Serialize, Debug, Default)]
pub struct TrashEmptied {
    pub folders: u64,
    pub files: u64,
    /// Bytes; `null` when the CLI couldn't read the space after.
    pub freed: Option<u64>,
    /// Items listed afterwards, including any moved to the trash meanwhile
    /// (those are left alone); `null` when it couldn't be listed again.
    pub left: Option<u64>,
    /// What O2's «empty» left of what was there, then deleted one by one
    /// (CLI 1.7.1).
    pub purged: Option<u64>,
    /// What is still there of what was, with why (exit 6).
    pub not_deleted: Vec<TrashFailed>,
}

/// The `summary` of `trash empty --json` (schema 2).
#[derive(Deserialize, Default)]
struct EmptySummary {
    #[serde(default)]
    folders: u64,
    #[serde(default)]
    files: u64,
    #[serde(default)]
    freed: Option<u64>,
    #[serde(default)]
    left: Option<u64>,
    #[serde(default)]
    purged: Option<u64>,
}

/// Delete everything in the trash for good. On 2026-12-01 O2's «empty»
/// took the 666 folders but left the 66 files (big parts, mostly); since
/// 1.7.1 the CLI deletes what it leaves one by one, as `trash rm` does, and
/// says what is still there (its `failed` items, exit 6).
#[tauri::command]
pub async fn trash_empty(
    app: AppHandle,
    state: State<'_, AppState>,
    service: Service,
) -> Result<TrashEmptied, String> {
    let cli_path = state.cli.path_or_err()?;
    let args = vec![
        "trash".to_string(),
        "empty".to_string(),
        "-y".to_string(),
        "--json".to_string(),
    ];
    let run = for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        trash_emptied(cli::run_envelope(&app, &cli_path, &args).await?)
    })
    .await;
    state.listings.forget_reads();
    run
}

/// What `trash empty` did: its counts, and what it couldn't delete (exit 6);
/// any other error is the command's.
fn trash_emptied(run: Envelope<Item, EmptySummary>) -> Result<TrashEmptied, String> {
    if let Some(error) = &run.error
        && !partial_failure(error)
    {
        return Err(error.message_for_app());
    }
    let summary = run.summary;
    Ok(TrashEmptied {
        folders: summary.folders,
        files: summary.files,
        freed: summary.freed,
        left: summary.left,
        purged: summary.purged,
        not_deleted: run
            .items
            .into_iter()
            .filter(|item| item.action == Some(Action::Failed))
            .map(TrashFailed::from_item)
            .collect(),
    })
}

#[tauri::command]
pub async fn get_quota(app: AppHandle, state: State<'_, AppState>) -> Result<StorageSpace, String> {
    let cli_path = state.cli.path_or_err()?;
    // `status` checks the session and says the space too: one command, not
    // two. Only if it couldn't say the space, `quota`.
    if let Some(storage) = checked_session(&app, &cli_path).await?.storage {
        return Ok(storage);
    }
    let args = vec!["quota".to_string(), "--json".to_string()];
    let quota: Envelope<serde_json::Value, CliStorage> =
        cli::run_envelope_ok(&app, &cli_path, &args).await?;
    Ok(quota.summary.into())
}

/// A local file (or folder) `o2cloud fix` finds O2 would refuse, or keep
/// under another name, as the front reads it.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct LocalProblem {
    pub path: String,
    /// `extension` (it isn't what its extension says), `mislabelled` (a JPEG
    /// whose colour profile O2 can't read, `MED-1000`; repairable), `damaged`
    /// (the same, not repairable safely) or `name` (quotes around it, a
    /// final dot: O2 keeps it under another name).
    pub problem: String,
    pub fixed: bool,
    /// Its path once renamed; none for a repair in place.
    pub rename_to: Option<String>,
    /// What its extension says and what it is («JPEG», «PNG»).
    pub named_as: Option<String>,
    pub is: Option<String>,
    /// Why it couldn't be renamed or repaired.
    pub error: Option<String>,
}

/// A local file as `fix --json` reports it (schema 2): its `local` path,
/// and `action` `found`, `fixed` or `failed` (with its `error`).
#[derive(Deserialize)]
struct FixItem {
    #[serde(flatten)]
    item: Item,
    #[serde(default)]
    problem: String,
    #[serde(default)]
    rename_to: Option<String>,
    #[serde(default)]
    named_as: Option<String>,
    #[serde(default)]
    is: Option<String>,
}

impl From<FixItem> for LocalProblem {
    fn from(fix: FixItem) -> Self {
        Self {
            path: fix.item.local.unwrap_or_default(),
            problem: fix.problem,
            fixed: fix.item.action == Some(Action::Fixed),
            rename_to: fix.rename_to,
            named_as: fix.named_as,
            is: fix.is,
            error: fix.item.error.map(|error| error.message),
        }
    }
}

/// Look in local files and folders for what O2 would refuse or keep under
/// another name (`o2cloud fix`: photos, videos, audio and PDFs whose
/// extension is wrong, JPEGs whose colour profile O2 can't read, names with
/// quotes around them or a final dot). With `apply`, rename and repair them
/// on the disk, keeping their dates; the user confirms first. No session
/// needed.
#[tauri::command]
pub async fn check_local_files(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    apply: bool,
) -> Result<Vec<LocalProblem>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let cli_path = state.cli.path_or_err()?;
    let mut args = vec!["fix".to_string()];
    args.extend(paths);
    if apply {
        args.push("--apply".into());
    }
    args.push("--json".into());
    local_problems(cli::run_envelope(&app, &cli_path, &args).await?)
}

/// What `fix --json` found: it lists the files also when some couldn't be
/// renamed or repaired (each `failed` with its `error`), and the run fails
/// then (exit 2); a failed run with nothing listed is its error.
fn local_problems(run: Envelope<FixItem, serde_json::Value>) -> Result<Vec<LocalProblem>, String> {
    match &run.error {
        Some(error) if run.items.is_empty() || error.session_ended() => {
            Err(error.message_for_app())
        }
        _ => Ok(run.items.into_iter().map(LocalProblem::from).collect()),
    }
}

/// What «Sincronizar carpeta» would do with the local folder `path` in the
/// O2 folder `folder_id`: the CLI's dry run of `upload-dir --update`, with
/// `--delete` if asked (see `sync_dir`). Nothing changes.
#[tauri::command]
pub async fn sync_plan(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    folder_id: Option<u64>,
    delete: bool,
    ext: Option<Vec<String>>,
) -> Result<crate::sync_dir::SyncPlan, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let ext = ext.unwrap_or_default();
    crate::sync_dir::plan(&app, &cli_path, Path::new(&path), folder_id, delete, &ext).await
}

/// What downloading a folder or a label into `dest` would do, without
/// changing anything (`download-dir --dry-run --json`): what would be
/// downloaded, updated and (with `delete`) moved aside. `folder_id` for a
/// folder, `label_id` for a label (its ID from `labels --json`).
#[tauri::command]
pub async fn download_plan(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: Option<u64>,
    label_id: Option<String>,
    dest: String,
    update: Option<bool>,
    delete: Option<bool>,
    ext: Option<Vec<String>>,
    service: Service,
) -> Result<crate::download_dir::DownloadPlan, String> {
    let cli_path = state.cli.path_or_err()?;
    let dest = PathBuf::from(dest);
    let options = crate::download_dir::DownloadOptions {
        update: update.unwrap_or(false),
        delete: delete.unwrap_or(false),
        ext: ext.unwrap_or_default(),
    };
    for_window_service(&state, service, async {
        ensure_session(&app, &cli_path).await?;
        match (folder_id, label_id) {
            (Some(id), None) => {
                crate::download_dir::plan_folder(
                    &app,
                    &cli_path,
                    &crate::target::folder(id),
                    &dest,
                    &options,
                )
                .await
            }
            (None, Some(label)) => {
                if label.is_empty() || !label.bytes().all(|b| b.is_ascii_digit()) {
                    return Err("Etiqueta no válida".into());
                }
                crate::download_dir::plan_label(&app, &cli_path, &label, &dest).await
            }
            _ => Err("Indica una carpeta o una etiqueta para descargar.".into()),
        }
    })
    .await
}

/// The CLI's report for a bug report (`o2cloud debug-report`), written to
/// `dest`: its version, the system, its settings without keys and the logs
/// of its last runs (the app's included), with file and folder names
/// replaced. Nothing is sent anywhere. No session needed.
#[tauri::command]
pub async fn cli_debug_report(
    app: AppHandle,
    state: State<'_, AppState>,
    dest: String,
) -> Result<String, String> {
    let cli_path = state.cli.path_or_err()?;
    // The CLI never writes over a file, and the save dialog has already
    // asked about replacing one: it writes next to it, then takes its place.
    let target = PathBuf::from(&dest);
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "o2cloud-informe.zip".into());
    let temp = target.with_file_name(format!(".{name}.{}.zip", uuid::Uuid::new_v4()));
    let args = vec![
        "debug-report".to_string(),
        "-o".to_string(),
        temp.to_string_lossy().to_string(),
        "--json".to_string(),
    ];
    let written = cli::run_envelope_ok::<Item, serde_json::Value>(&app, &cli_path, &args)
        .await
        .and_then(|_| std::fs::rename(&temp, &target).map_err(|e| e.to_string()));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written.map(|_| dest)
}

#[tauri::command]
pub async fn check_cli_update(state: State<'_, AppState>) -> Result<CliRelease, String> {
    let info = state.cli.info();
    cli::check_update(&info.version).await
}

/// Install the CLI release `check_cli_update` offers (Windows and Linux).
/// The page gives neither a version nor a URL: what is downloaded and run
/// is the backend's to find (`cli::download_and_install`).
#[tauri::command]
pub async fn install_cli_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CliInfo, String> {
    let info = cli::download_and_install(&app, &state.cli.version()).await?;
    let version = &info.version;
    let new_path = PathBuf::from(&info.path);

    // Try the new CLI against this account before switching to it: a bad
    // release must not leave the app unable to list files. Without an
    // active session the listing can't be tried (it would open the login
    // window); the next login exercises it.
    let rejected = |err: String| {
        format!("La versión {version} no ha pasado la prueba; se mantiene la anterior. {err}")
    };
    // It must write the schema the app reads.
    cli::read_capabilities(&new_path).await.map_err(rejected)?;
    if session_active(&app, &new_path).await.map_err(rejected)? {
        let test_args = vec!["ls".to_string(), "--json".to_string()];
        let listed = cli::run_envelope_ok::<serde_json::Value, serde_json::Value>(
            &app, &new_path, &test_args,
        );
        match listed.await {
            Ok(_) => {}
            // The session expired while testing. That says nothing about the
            // new CLI; the next login exercises it.
            Err(err) if err == SESSION_EXPIRED => {}
            Err(err) => return Err(rejected(err)),
        }
    }

    cli::write_current(&app, &new_path, &info.version)?;
    state
        .cli
        .set(new_path, info.version.clone(), info.source.clone());
    state.listings.clear();
    Ok(info)
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_zip_of_a_folder_is_never_kept_twice() {
        assert_eq!(refuse_zip_copy(Some("duplicate")), Err(transfer::NO_COPY.to_string()));
        for other in [None, Some("overwrite"), Some("skip")] {
            assert_eq!(refuse_zip_copy(other), Ok(()));
        }
    }

    #[test]
    fn a_conflict_inside_an_uploaded_folder_keeps_the_folder_it_was_going_to() {
        let conflict = crate::types::UploadConflict {
            name: "a.txt".into(),
            ..Default::default()
        };
        let err = format!(
            "{}{}",
            transfer::CONFLICT_PREFIX,
            serde_json::to_string(&conflict).unwrap()
        );
        let mut summary = UploadSummary::default();
        summary.fail_in("/disk/Trip/Day/a.txt", &err, Some(9), "/Copies/Trip/Day");
        let kept = &summary.conflicts[0];
        assert_eq!(kept.local, "/disk/Trip/Day/a.txt");
        assert_eq!(
            (kept.folder_id, kept.folder_path.as_deref()),
            (Some(9), Some("/Copies/Trip/Day"))
        );
        // Another kind of failure adds no conflict, and touches none.
        summary.fail_in("/disk/Trip/b.txt", "no", Some(7), "/Copies/Trip");
        assert_eq!(summary.conflicts[0].folder_id, Some(9));
        assert_eq!(summary.failed, ["/disk/Trip/b.txt: no"]);
    }

    #[test]
    fn a_file_in_parts_comes_from_the_window_as_it_lists_it() {
        let in_parts: RenameInParts = serde_json::from_str(
            r#"{"name":"a.bin","parts":[{"id":4,"name":"a.bin.o2part.001","size":2}],"manifestId":5,"folderId":null,"cliSplit":false}"#,
        )
        .unwrap();
        assert_eq!(in_parts.manifest_id, Some(5));
        assert_eq!(in_parts.folder_id, None);
        assert!(!in_parts.cli_split);
        assert_eq!(in_parts.parts[0].id, 4);
    }

    #[test]
    fn parts_of_a_name_are_found_without_the_characters_o2_drops() {
        // O2 lists the parts of `IMG_0001😀.mov` as `IMG_0001.mov.001`.
        let local = "IMG_0001\u{1F600}.mov";
        assert!(part_of("IMG_0001.mov.o2split.json", local));
        assert!(part_of("IMG_0001.mov.o2manifest.json", local));
        assert!(part_of("IMG_0001.mov.001", local));
        assert!(part_of("IMG_0001.mov.o2part.002", local));
        assert!(!part_of("IMG_0002.mov.001", local));
    }

    /// The items of a CLI 2.2.0 fixture.
    fn cli2_items<I: serde::de::DeserializeOwned>(name: &str) -> Vec<I> {
        cli2_envelope::<I, serde_json::Value>(name).items
    }

    /// A CLI 2.2.0 or 2.3.0 fixture, read as the app reads that command's output.
    fn cli2_envelope<I, S>(name: &str) -> Envelope<I, S>
    where
        I: serde::de::DeserializeOwned,
        S: serde::de::DeserializeOwned + Default,
    {
        crate::cli_schema::parse_envelope(&cli2_fixture(name))
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// Songs as `media music --json` lists them: `items` of schema 2.
    fn music_items(items: &str) -> Vec<CliSong> {
        let items: Vec<MediaItem> = serde_json::from_str(items).unwrap();
        items.into_iter().filter_map(CliSong::from_media).collect()
    }

    #[test]
    fn lists_labels_as_virtual_folders() {
        let listing = label_listing("moments", cli2_items("labels-moments.json"));
        let folders = &listing.virtual_folders;
        assert_eq!(folders[0].key, "label:205");
        assert_eq!(folders[0].name, "Hace un año");
        assert_eq!(folders[0].date.as_deref(), Some("2024-08-02T18:45:10Z"));
        assert_eq!(
            (folders[0].files, folders[0].kind.as_str()),
            (1, "label-moments")
        );
        // A person with no name goes by its ID; only a moment shows its day.
        let people = label_listing("people", cli2_items("labels-people.json"));
        let names: Vec<_> = people
            .virtual_folders
            .iter()
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(names, ["201", "Persona 1"]);
        assert!(people.virtual_folders.iter().all(|f| f.date.is_none()));
        assert!(people.warnings.is_empty());
        // The CLI's cover and location come through.
        let place = &label_listing("places", cli2_items("labels-places.json")).virtual_folders[0];
        assert_eq!((place.key.as_str(), place.files), ("label:203", 2));
        assert_eq!(
            place.thumbnail.as_deref(),
            Some("https://cloud.o2online.es/sapi/download/picture?action=get&k=thumb-101-s")
        );
        assert_eq!(
            place.location,
            Some(Location {
                lat: 42.24,
                lon: -8.72
            })
        );
        let album = &label_listing("albums", cli2_items("labels-albums.json")).virtual_folders[0];
        assert_eq!(
            (album.name.as_str(), album.kind.as_str()),
            ("Verano", "label-albums")
        );
        // Only the services' links reach the page: O2 Cloud's and Movistar
        // Cloud's.
        let labels: Vec<CliLabel> = serde_json::from_str(
            r#"[{"kind":"label","ids":[9],"name":"Vigo","label_kind":"place","count":3,"thumbnail":"https://evil.example/t"},
                {"kind":"label","ids":[10],"name":"Lugo","label_kind":"place","count":1,"thumbnail":"https://micloud.movistar.es/sapi/download/picture?k=t"}]"#,
        )
        .unwrap();
        let places = label_listing("places", labels).virtual_folders;
        assert_eq!(places[0].thumbnail, None);
        assert_eq!(
            places[1].thumbnail.as_deref(),
            Some("https://micloud.movistar.es/sapi/download/picture?k=t")
        );
        // No people yet: the front says why, from `faces` (no warning).
        let empty = label_listing("people", Vec::new());
        assert!(empty.warnings.is_empty());
    }

    #[test]
    fn leaves_out_what_o2_keeps_empty() {
        let labels = || -> Vec<CliLabel> {
            serde_json::from_str(
                r#"[{"kind":"label","ids":[10],"name":"Vigo","count":0},
                    {"kind":"label","ids":[11],"name":"Baiona","count":1},
                    {"kind":"label","ids":[12],"name":"Lugo"}]"#,
            )
            .unwrap()
        };
        let names = |listing: LogicalListing| -> Vec<String> {
            listing.virtual_folders.into_iter().map(|f| f.name).collect()
        };
        // Moments, places and people with no photos left don't show; one
        // whose count the CLI didn't say does.
        for kind in ["moments", "places", "people"] {
            assert_eq!(
                names(label_listing(kind, labels())),
                ["Baiona", "Lugo"],
                "{kind}"
            );
        }
        // An empty album stays: the user made it, and may fill it.
        assert_eq!(
            names(label_listing("albums", labels())),
            ["Vigo", "Baiona", "Lugo"]
        );
    }

    #[test]
    fn music_tracks_for_the_player() {
        let songs = music_items(
            r#"[{"kind":"file","ids":[1],"name":"a.mp3","path":"/Música/a.mp3","folderid":null,"duration":2.24,"url":"https://cloud.o2online.es/sapi/download/audio?k=1","size":9,"type":"audio","title":null,"artist":null,"album":null,"track":null,"genre":null},
                {"kind":"file","ids":[2],"name":"b.mp3","path":"/.o2cloud-gui/b.mp3","url":"https://cloud.o2online.es/x"},
                {"kind":"file","ids":[3],"name":"c.mp3","path":"/c.mp3","url":"https://evil.example/c.mp3"},
                {"kind":"file","ids":[4],"name":"d.mp3","path":"/d.mp3","url":null},
                {"kind":"file","ids":[5],"name":"e.mp3","path":"/Mix/e.mp3","duration":180,"url":"https://cloud.o2online.es/e","title":"E","artist":"A","album":"Mix","track":2,"genre":"Pop"},
                {"kind":"file","ids":[6],"name":"f.mp3","path":"/Mix/f.mp3","url":"https://evil.example/f","artist":"B","album":"Mix","track":1},
                {"kind":"file","ids":[],"name":"g.mp3","path":"/g.mp3","url":"https://cloud.o2online.es/g"}]"#,
        );
        let tracks = tracks_of(songs);
        assert_eq!(tracks.len(), 2);
        assert_eq!((tracks[0].id, tracks[0].duration), (1, Some(2.24)));
        // A song with no tags: «Sin álbum».
        assert!(tracks[0].tags.title.is_none());
        assert_eq!(tracks[0].album_key, "\u{1f}");
        // Tags come through, and the album is the list's: a compilation,
        // even though its other song can't be played here.
        let tagged = &tracks[1];
        assert_eq!(tagged.tags.title.as_deref(), Some("E"));
        assert_eq!(tagged.tags.track, Some(2));
        assert_eq!(tagged.duration, Some(180.0));
        assert_eq!(tagged.album_key, "varios artistas\u{1f}mix");
        let json = serde_json::to_value(tagged).unwrap();
        assert_eq!(json["artist"], "A");
        assert_eq!(json["album_key"], "varios artistas\u{1f}mix");
        // What the page reads of a song, as before 2.x.
        assert_eq!(json["id"], 5);
        assert_eq!(json["url"], "https://cloud.o2online.es/e");
        assert!(json.get("ids").is_none());
    }

    #[test]
    fn reads_music_as_cli_2_2_writes_it() {
        let music: Envelope<MediaItem, serde_json::Value> = cli2_envelope("media-music.json");
        let songs: Vec<CliSong> = music
            .items
            .into_iter()
            .filter_map(CliSong::from_media)
            .collect();
        assert_eq!(songs.len(), 3);
        assert_eq!(songs[0].file.id, 108);
        assert_eq!(songs[0].file.path.as_deref(), Some("/Música/Canción 1.mp3"));
        assert_eq!(songs[0].tags.album.as_deref(), Some("Álbum 1"));
        assert_eq!(songs[1].tags.genre, None);
        let albums = music_albums(&songs);
        let names: Vec<_> = albums.iter().map(|a| (a.name.as_str(), a.files)).collect();
        assert_eq!(names, [("Álbum 1", 2), ("Sin álbum", 1)]);
        let folders = music_folders(&songs.iter().map(|s| s.file.clone()).collect::<Vec<_>>());
        assert_eq!(folders[0].key, "media:music-folder:/Música");
        let tracks = tracks_of(songs);
        assert_eq!(tracks.len(), 3);
        assert_eq!(
            (tracks[0].id, tracks[0].duration, tracks[0].tags.track),
            (108, Some(215.0), Some(1))
        );
        assert_eq!(tracks[0].album_key, "grupo 1\u{1f}álbum 1");
        assert_eq!(tracks[2].album_key, "\u{1f}");
    }

    #[test]
    fn slides_and_media() {
        // An album: its photos, not its video.
        let slides = slides_of(cli2_items("label-files.json"));
        let shown: Vec<_> = slides.iter().map(|s| (s.id, s.name.as_str())).collect();
        assert_eq!(shown, [(101, "a.jpg"), (102, "b.jpg")]);
        assert_eq!(slides[0].date.as_deref(), Some("2024-07-14T10:30:00Z"));
        assert!(slides[0].preview.ends_with("k=thumb-101-l"));
        // No preview, or not O2's: left out.
        let files: Vec<SlideFile> = serde_json::from_str(
            r#"[{"kind":"file","ids":[3],"name":"c.jpg","type":"picture","preview":null},
                {"kind":"file","ids":[4],"name":"d.jpg","type":"picture","preview":"https://evil.example/p"}]"#,
        )
        .unwrap();
        assert!(slides_of(files).is_empty());

        // A label's files as files of their own.
        let files = label_files_of(cli2_items("label-files-person.json"));
        assert_eq!(files.iter().map(|f| f.id).collect::<Vec<_>>(), [101, 102]);
        assert_eq!(files[0].path.as_deref(), Some("/Fotos/a.jpg"));

        // Documents: hidden folders are left out, and a file in parts is
        // one, as in a folder.
        let media: Envelope<Item, serde_json::Value> = cli2_envelope("media-documents.json");
        let files = media
            .items
            .into_iter()
            .filter_map(RemoteFile::from_item)
            .collect();
        let listing = media_listing(files);
        let mut names: Vec<_> = listing.files.iter().map(|f| f.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["factura 2024.pdf", "notas.txt", "vacaciones.mov"]);
        let parts = listing.files.iter().find(|f| f.cli_split).unwrap();
        assert_eq!(parts.size, 4194304000 + 734003200);
        assert_eq!(
            parts.parts.iter().map(|p| p.id).collect::<Vec<_>>(),
            [106, 107]
        );
        // A file's own name is not a folder.
        let files: Vec<RemoteFile> = serde_json::from_str(
            r#"[{"id":1,"name":"song.mp3","size":10,"path":"/Música/song.mp3"},
                {"id":3,"name":".hidden.pdf","size":5,"path":"/.hidden.pdf"}]"#,
        )
        .unwrap();
        assert_eq!(media_listing(files).files.len(), 2);
    }

    #[test]
    fn documents_say_where_each_file_is() {
        let media: Envelope<Item, serde_json::Value> = cli2_envelope("media-documents.json");
        let files = media
            .items
            .into_iter()
            .filter_map(RemoteFile::from_item)
            .collect();
        let listing = located_listing(files);
        let shown: Vec<_> = listing
            .files
            .iter()
            .map(|f| (f.name.as_str(), f.folder_path.as_deref()))
            .collect();
        // By name, the hidden library left out, a file in parts whole.
        assert_eq!(
            shown,
            [
                ("factura 2024.pdf", Some("/Documentos")),
                ("notas.txt", Some("/")),
                ("vacaciones.mov", Some("/Fotos")),
            ]
        );
        let json = serde_json::to_value(&listing).unwrap();
        assert_eq!(json["files"][0]["folder_path"], "/Documentos");
        // A folder's own listing says nothing of it, as before.
        assert!(serde_json::to_value(media_listing(Vec::new())).unwrap().get("tracks").is_none());
        let plain = serde_json::to_value(&listing.files[0]).unwrap();
        assert_eq!(plain["name"], "factura 2024.pdf");
    }

    #[test]
    fn recent_files_are_the_newest_added_with_their_folder() {
        let all: Envelope<ListedItem, ListingSummary> = cli2_envelope("ls-all.json");
        let listing = recent_listing(LsResponse::from_envelope(all).files);
        let shown: Vec<_> = listing
            .files
            .iter()
            .map(|f| (f.name.as_str(), f.folder_path.as_deref(), f.added.as_deref()))
            .collect();
        // Newest added first, the same moment by name; the hidden library
        // left out; a file in parts once, when its first part was added.
        assert_eq!(
            shown[..4],
            [
                ("notas.txt", Some("/"), Some("2026-12-01T09:00:00Z")),
                ("IMG_0001.jpg", Some("/"), Some("2026-11-30T08:15:00Z")),
                ("vacaciones.mov", Some("/Fotos"), Some("2026-06-15T12:00:00Z")),
                ("Canción 1.mp3", Some("/Música"), Some("2026-03-01T10:00:00Z")),
            ]
        );
        assert_eq!(listing.files.len(), 11);
        assert_eq!(listing.files[10].name, "a.jpg");
        assert!(listing.files.iter().all(|f| f.name != "o2app-library-device-1.json"));
        assert!(listing.warnings.is_empty() && listing.folders.is_empty());
        let json = serde_json::to_value(&listing).unwrap();
        assert_eq!(json["files"][2]["folder_path"], "/Fotos");
    }

    #[test]
    fn home_says_what_takes_the_space_and_what_came_last() {
        let all: Envelope<ListedItem, ListingSummary> = cli2_envelope("ls-all.json");
        // As `fetch_all_files` keeps them: without the app's library.
        let mut files: Vec<RemoteFile> = LsResponse::from_envelope(all)
            .files
            .into_iter()
            .filter(is_account_file)
            .collect();
        assert_eq!(files.len(), 12);
        // The newest of all, in a hidden folder.
        files.push(RemoteFile {
            id: 900,
            name: "copia.zip".into(),
            size: Some(1000),
            date: None,
            added: Some("2026-12-05T10:00:00Z".into()),
            path: Some("/.copias/copia.zip".into()),
        });
        let home = home_overview_of(files);
        let kinds: Vec<_> = home
            .kinds
            .iter()
            .map(|k| (k.kind, k.bytes, k.files))
            .collect();
        // The file in parts once, with all its bytes; the hidden folder's
        // file takes space too.
        assert_eq!(
            kinds,
            [
                ("videos", 4_980_736_000, 2),
                ("music", 10_100_000, 3),
                ("photos", 8_600_800, 4),
                ("documents", 182_024, 3),
            ]
        );
        // Recientes' first ones, the hidden folder's left out.
        let recent: Vec<_> = home.recent.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            recent,
            [
                "notas.txt",
                "IMG_0001.jpg",
                "vacaciones.mov",
                "Canción 1.mp3",
                "Canción 2.mp3",
                "sin etiquetas.mp3",
                "video.mp4",
                "b.jpg",
            ]
        );
        assert_eq!(home.recent[2].folder_path.as_deref(), Some("/Fotos"));
    }

    #[test]
    fn people_come_with_their_face() {
        let people = label_listing("people", cli2_items("labels-people.json"));
        let first = &people.virtual_folders[0];
        assert_eq!(
            first.face,
            Some(FaceBox {
                x: 0.4,
                y: 0.2,
                w: 0.15,
                h: 0.225
            })
        );
        assert_eq!(
            first.preview.as_deref(),
            Some("https://cloud.o2online.es/sapi/download/picture?action=get&k=thumb-101-l")
        );
        let json = serde_json::to_value(first).unwrap();
        assert_eq!(json["face"]["w"], 0.15);
        // A moment has a large cover but no face.
        let moment = &label_listing("moments", cli2_items("labels-moments.json")).virtual_folders[0];
        assert!(moment.face.is_none());
        assert!(moment.preview.is_some());
        assert!(serde_json::to_value(moment).unwrap().get("face").is_none());
        // No face without its picture, nor one outside it; nor someone else's link.
        let labels: Vec<CliLabel> = serde_json::from_str(
            r#"[{"kind":"label","ids":[1],"name":"A","count":1,"face":{"x":0.1,"y":0.1,"w":0.2,"h":0.2},"preview":null},
                {"kind":"label","ids":[2],"name":"B","count":1,"face":{"x":0.9,"y":0.1,"w":0.3,"h":0.2},"preview":"https://cloud.o2online.es/p"},
                {"kind":"label","ids":[3],"name":"C","count":1,"face":{"x":0.1,"y":0.1,"w":0.2,"h":0.2},"preview":"https://evil.example/p"},
                {"kind":"label","ids":[4],"name":"D","count":1,"face":{"x":0.1,"y":0.1,"w":0.2,"h":0.2},"preview":"https://cloud.o2online.es/q"}]"#,
        )
        .unwrap();
        let folders = label_listing("people", labels).virtual_folders;
        let faces: Vec<_> = folders.iter().map(|f| (f.face.is_some(), f.preview.is_some())).collect();
        assert_eq!(faces, [(false, false), (false, true), (false, false), (true, true)]);
    }

    #[test]
    fn music_listing_has_the_tags_and_covers() {
        let songs = music_items(
            r#"[{"kind":"file","ids":[1],"name":"a.mp3","path":"/Mix/a.mp3","duration":200,"url":"https://cloud.o2online.es/a","thumbnail":"https://cloud.o2online.es/cover-a","title":"A","artist":"X","album":"Mix","track":2},
                {"kind":"file","ids":[2],"name":"b.mp3","path":"/Mix/b.mp3","duration":100,"url":"https://cloud.o2online.es/b","thumbnail":"https://evil.example/cover","title":"B","artist":"X","album":"Mix","track":1},
                {"kind":"file","ids":[3],"name":"c.mp3","path":"/Sueltas/c.mp3","duration":50,"url":"https://cloud.o2online.es/c","thumbnail":"https://cloud.o2online.es/cover-c"}]"#,
        );
        let listing = music_listing(songs.clone());
        // Every song's tags for the table (and the player).
        let tracks: Vec<_> = listing.tracks.iter().map(|t| (t.id, t.tags.title.as_deref())).collect();
        assert_eq!(tracks, [(1, Some("A")), (2, Some("B")), (3, None)]);
        assert_eq!(listing.tracks[0].thumbnail.as_deref(), Some("https://cloud.o2online.es/cover-a"));
        // Not someone else's link.
        assert_eq!(listing.tracks[1].thumbnail, None);
        // An album's cover is its first song's; «Sin álbum» has none.
        let albums: Vec<_> = listing
            .virtual_folders
            .iter()
            .filter(|f| f.kind == "music-album")
            .map(|f| (f.name.as_str(), f.thumbnail.as_deref()))
            .collect();
        assert_eq!(
            albums,
            [("Mix", Some("https://cloud.o2online.es/cover-a")), ("Sin álbum", None)]
        );
        // An album and a folder, with their own songs' tags.
        let album = album_listing(songs.clone(), "x\u{1f}mix");
        let order: Vec<_> = album.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(order, ["b.mp3", "a.mp3"]);
        assert_eq!(album.tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2]);
        let folder = music_folder_listing(songs, "/Sueltas");
        assert_eq!(folder.files.len(), 1);
        assert_eq!(folder.tracks.iter().map(|t| t.id).collect::<Vec<_>>(), [3]);
        let json = serde_json::to_value(&folder).unwrap();
        assert_eq!(json["tracks"][0]["thumbnail"], "https://cloud.o2online.es/cover-c");
    }

    #[test]
    fn video_lengths_for_the_grid() {
        let items: Vec<MediaItem> = serde_json::from_str(
            r#"[{"kind":"file","ids":[104],"name":"video.mp4","type":"video","duration":42.5},
                {"kind":"file","ids":[105],"name":"sin.mp4","type":"video","duration":null},
                {"kind":"file","ids":[106],"name":"cero.mp4","type":"video","duration":0},
                {"kind":"file","ids":[107],"name":"uno.mp4","type":"video","duration":1},
                {"kind":"file","ids":[108],"name":"corto.mp4","type":"video","duration":0.4},
                {"kind":"file","ids":[],"name":"sin-id.mp4","type":"video","duration":10}]"#,
        )
        .unwrap();
        // Every video with an ID is there (the page knows it was told of
        // it); a length of none or zero is none, and one shorter than a
        // second is kept (the page shows «0:01»).
        let at = |id: u64, duration: Option<f64>| VideoDuration { id, duration };
        assert_eq!(
            video_durations_of(items),
            [
                at(104, Some(42.5)),
                at(105, None),
                at(106, None),
                at(107, Some(1.0)),
                at(108, Some(0.4)),
            ]
        );
        // `media photos` lists its items in the same shape: no length.
        let photos: Envelope<MediaItem, serde_json::Value> = cli2_envelope("media-photos.json");
        assert!(video_durations_of(photos.items).iter().all(|v| v.duration.is_none()));
    }

    #[test]
    fn indexes_files_in_parts_whole() {
        // As in /Videos: IMG_0002.MOV in two of the app's parts.
        let files: Vec<RemoteFile> = serde_json::from_str(
            r#"[
            {"id":10,"name":"IMG_0002.MOV.o2manifest.json","size":569,"path":"/Videos/IMG_0002.MOV.o2manifest.json"},
            {"id":11,"name":"IMG_0002.MOV.o2part.001","size":3670016000,"path":"/Videos/IMG_0002.MOV.o2part.001"},
            {"id":12,"name":"IMG_0002.MOV.o2part.002","size":2914064220,"path":"/Videos/IMG_0002.MOV.o2part.002"},
            {"id":20,"name":"big.iso.001","size":4194303936,"path":"/isos/big.iso.001"},
            {"id":21,"name":"big.iso.002","size":40,"path":"/isos/big.iso.002"},
            {"id":30,"name":"IMG_0002.MOV.o2part.001","size":5,"path":"/otra/IMG_0002.MOV.o2part.001"},
            {"id":40,"name":"a.jpg","size":7,"path":"/a.jpg"}
            ]"#,
        )
        .unwrap();
        let index = RemoteIndex::new(&files);
        let copies = copies_from_index(&index, "IMG_0002.MOV", 6_584_080_220);
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].folder_path, "/Videos");
        assert_eq!(copies[0].remote_id, Some(10));
        assert!(index.has_size(6_584_080_220));
        // The CLI's parts (its part size, 4000 MiB less a few bytes), whole.
        assert_eq!(copies_from_index(&index, "big.iso", 4_194_303_976).len(), 1);
        // A lone part elsewhere (no manifest) is not taken for the file, and
        // parts of different folders aren't mixed.
        assert!(copies_from_index(&index, "IMG_0002.MOV", 5).is_empty());
        // Plain files as before.
        assert_eq!(copies_from_index(&index, "a.jpg", 7).len(), 1);
    }

    /// The whole account's listing through `RemoteIndex`: every file the
    /// app stored in parts is found whole. Run with
    /// `O2CLOUD_LIVE_CLI=<o2cloud> cargo test live_whole_files -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_whole_files() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let out = crate::cli::command(&cli)
            .args(["ls", "-a", "--json"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let listed = crate::cli_schema::parse_envelope(&String::from_utf8_lossy(&out.stdout));
        let files = LsResponse::from_envelope(listed.unwrap()).files;
        let index = RemoteIndex::new(&files);
        let manifests: Vec<&RemoteFile> = files
            .iter()
            .filter(|f| f.name.ends_with(".o2manifest.json"))
            .collect();
        println!("{} files, {} part manifests", files.len(), manifests.len());
        for manifest in manifests {
            let name = manifest.name.trim_end_matches(".o2manifest.json");
            let found: Vec<_> = index
                .by_name_size
                .iter()
                .filter(|((n, _), list)| n == name && list.iter().any(|f| f.id == manifest.id))
                .map(|((_, size), _)| *size)
                .collect();
            println!("  {name}: whole {found:?}");
            assert_eq!(found.len(), 1, "{name} isn't indexed whole");
        }
    }

    /// `o2cloud thumbnails` against the account, through the app's types:
    /// photos, videos and PDFs from `ls -a`, read as the app reads them.
    /// Run with `O2CLOUD_LIVE_CLI=<o2cloud 2.2+> cargo test live_thumbnails
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_thumbnails() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[String]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let listed = run(&["ls".into(), "-a".into(), "--json".into()]);
        let files =
            LsResponse::from_envelope(crate::cli_schema::parse_envelope(&listed).unwrap()).files;
        let pick = |ext: &[&str]| -> Vec<u64> {
            files
                .iter()
                .filter(|f| ext.iter().any(|e| f.name.to_lowercase().ends_with(e)))
                .take(5)
                .map(|f| f.id)
                .collect()
        };
        let (photos, videos, pdfs) = (
            pick(&[".jpg", ".jpeg", ".heic"]),
            pick(&[".mp4", ".mov"]),
            pick(&[".pdf"]),
        );
        let mut args = vec!["thumbnails".to_string()];
        args.extend(
            photos
                .iter()
                .chain(&videos)
                .chain(&pdfs)
                .map(u64::to_string),
        );
        args.push("--json".into());
        let started = std::time::Instant::now();
        let thumbnails: Envelope<ThumbnailItem, serde_json::Value> =
            crate::cli_schema::parse_envelope(&run(&args)).unwrap();
        let got = only_o2_links(file_thumbnails_of(thumbnails.items));
        println!(
            "asked {} ({} photos, {} videos, {} PDFs), got {} in {:?}",
            args.len() - 2,
            photos.len(),
            videos.len(),
            pdfs.len(),
            got.len(),
            started.elapsed()
        );
        for t in &got {
            println!(
                "  {} {:?} thumbnail={} preview={}",
                t.id,
                t.kind,
                t.thumbnail.is_some(),
                t.preview.is_some()
            );
        }
        let with = |ids: &[u64]| {
            got.iter()
                .filter(|t| ids.contains(&t.id) && t.thumbnail.is_some())
                .count()
        };
        assert!(with(&photos) > 0, "no photo came with a thumbnail");
        if !videos.is_empty() {
            assert!(with(&videos) > 0, "no video came with a thumbnail");
        }
    }

    #[test]
    fn reads_thumbnails_and_keeps_only_o2_links() {
        // `thumbnails 101 104 105 108 999`: in that order, without the ID
        // O2 doesn't know; a song has none.
        let thumbnails = only_o2_links(file_thumbnails_of(cli2_items("thumbnails.json")));
        let ids: Vec<u64> = thumbnails.iter().map(|t| t.id).collect();
        assert_eq!(ids, [101, 104, 105, 108]);
        assert_eq!(thumbnails[0].kind.as_deref(), Some("picture"));
        assert!(
            thumbnails[0]
                .thumbnail
                .as_deref()
                .unwrap()
                .ends_with("k=thumb-101-s")
        );
        assert!(
            thumbnails[1]
                .preview
                .as_deref()
                .unwrap()
                .ends_with("k=thumb-104-l")
        );
        assert_eq!(thumbnails[3].kind.as_deref(), Some("audio"));
        assert_eq!(
            (
                thumbnails[3].thumbnail.as_ref(),
                thumbnails[3].preview.as_ref()
            ),
            (None, None)
        );
        // Not O2's, or not HTTPS: dropped.
        let items: Vec<ThumbnailItem> = serde_json::from_str(
            r#"[{"kind":"file","ids":[3],"type":"video","thumbnail":"https://evil.example/t","preview":"http://cloud.o2online.es/p"}]"#,
        )
        .unwrap();
        let other = only_o2_links(file_thumbnails_of(items));
        assert_eq!(
            (other[0].thumbnail.as_ref(), other[0].preview.as_ref()),
            (None, None)
        );
        // What the page gets: `id` and O2's field names, as before 2.x.
        let json = serde_json::to_value(&thumbnails[0]).unwrap();
        assert_eq!(json["id"], 101);
        assert_eq!(json["type"], "picture");
        assert!(json.get("ids").is_none());
    }

    #[test]
    fn groups_music_by_folder() {
        assert_eq!(folder_of("/musica/Queen/a.mp3"), "/musica/Queen");
        assert_eq!(folder_of("/a.mp3"), "/");
        assert_eq!(folder_of("a.mp3"), "/");
        let files: Vec<RemoteFile> = serde_json::from_str(
            r#"[{"id":1,"name":"a.mp3","size":10,"path":"/musica/Queen/a.mp3"},
                {"id":2,"name":"b.mp3","size":20,"path":"/musica/Queen/b.mp3"},
                {"id":3,"name":"c.mp3","size":5,"path":"/musica/c.mp3"},
                {"id":4,"name":"d.mp3","path":"/d.mp3"},
                {"id":5,"name":"x.mp3","size":1,"path":"/.o2cloud-gui/x.mp3"}]"#,
        )
        .unwrap();
        let folders = music_folders(&shown_media(files));
        let summary: Vec<_> = folders
            .iter()
            .map(|f| (f.key.as_str(), f.name.as_str(), f.files, f.size))
            .collect();
        // By path; the root has a name of its own; hidden folders stay out.
        assert_eq!(
            summary,
            [
                ("media:music-folder:/", "O2 Cloud (raíz)", 1, 0),
                ("media:music-folder:/musica", "musica", 1, 5),
                ("media:music-folder:/musica/Queen", "musica/Queen", 2, 30),
            ]
        );
        assert!(folders.iter().all(|f| f.kind == "music-folder"));
    }

    #[test]
    fn groups_music_by_album() {
        let songs = music_items(
            r#"[
            {"kind":"file","ids":[1],"name":"b.mp3","size":10,"path":"/musica/Queen/GH/b.mp3","artist":"Queen","album":"Greatest Hits","track":2},
            {"kind":"file","ids":[2],"name":"c.mp3","size":10,"path":"/musica/Queen/GH/c.mp3","artist":"Queen","album":"Greatest hits","track":1},
            {"kind":"file","ids":[3],"name":"a.mp3","size":1,"path":"/musica/Queen/GH/a.mp3","album":"Greatest Hits"},
            {"kind":"file","ids":[4],"name":"abba.mp3","size":5,"path":"/musica/ABBA/GH/abba.mp3","artist":"ABBA","album":"Greatest Hits","track":1},
            {"kind":"file","ids":[5],"name":"x1.mp3","size":1,"path":"/x1.mp3","artist":"Bee Gees","album":"Best","track":1},
            {"kind":"file","ids":[6],"name":"x2.mp3","size":1,"path":"/x2.mp3","artist":"Cher","album":"Best","track":1},
            {"kind":"file","ids":[7],"name":"n1.mp3","size":3,"path":"/Now 50/CD1/n1.mp3","artist":"A","album":"Now 50","track":1},
            {"kind":"file","ids":[8],"name":"n2.mp3","size":3,"path":"/Now 50/CD1/n2.mp3","artist":"B","album":"Now 50","track":2},
            {"kind":"file","ids":[9],"name":"n3.mp3","size":3,"path":"/Now 50/CD2/n3.mp3","artist":"C","album":"Now 50","track":1},
            {"kind":"file","ids":[10],"name":"n4.mp3","size":3,"path":"/Now 50/CD2/n4.mp3","artist":"A","album":"Now 50","track":2},
            {"kind":"file","ids":[11],"name":"u.mp3","size":2,"path":"/u.mp3","title":null,"artist":null,"album":null,"track":null,"genre":null},
            {"kind":"file","ids":[12],"name":"v.mp3","size":2,"path":"/v.mp3","artist":"Queen","title":"V"},
            {"kind":"file","ids":[13],"name":"h.mp3","size":1,"path":"/.o2cloud-gui/h.mp3","artist":"Queen","album":"Greatest Hits","track":3}
            ]"#,
        );
        let songs = shown_songs(songs);
        let albums = music_albums(&songs);
        let summary: Vec<_> = albums
            .iter()
            .map(|a| {
                let artist = a.artist.as_deref().unwrap_or("-");
                format!("{} · {artist} · {} · {}", a.name, a.files, a.size)
            })
            .collect();
        // Two «Greatest Hits» stay apart, and so do two «Best» in one
        // folder (both have a track 1); a compilation is one, across its
        // folders; a song with no artist goes with its album's; songs with
        // no album are «Sin álbum», last; hidden folders stay out.
        assert_eq!(
            summary,
            [
                "Best · Bee Gees · 1 · 1",
                "Best · Cher · 1 · 1",
                "Greatest Hits · ABBA · 1 · 5",
                "Greatest Hits · Queen · 3 · 21",
                "Now 50 · Varios artistas · 4 · 12",
                "Sin álbum · - · 2 · 4",
            ]
        );
        let keys: Vec<_> = albums
            .iter()
            .map(|a| a.key.trim_start_matches("media:music-album:"))
            .collect();
        assert_eq!(
            keys,
            [
                "bee gees\u{1f}best",
                "cher\u{1f}best",
                "abba\u{1f}greatest hits",
                "queen\u{1f}greatest hits",
                "varios artistas\u{1f}now 50",
                "\u{1f}",
            ]
        );
        assert!(albums.iter().all(|a| a.kind == "music-album"));

        // An album opens by track number, then by name; those with none last.
        let names: Vec<_> = album_listing(songs, keys[3])
            .files
            .into_iter()
            .map(|f| f.name)
            .collect();
        assert_eq!(names, ["c.mp3", "b.mp3", "a.mp3"]);
    }

    #[test]
    fn groups_music_by_artist_and_genre() {
        let songs = shown_songs(music_items(
            r#"[
            {"kind":"file","ids":[1],"name":"b.mp3","size":10,"path":"/musica/Queen/GH/b.mp3","url":"https://cloud.o2online.es/1","artist":"Queen","album":"Greatest Hits","track":2,"genre":"Rock","thumbnail":"https://cloud.o2online.es/cover-1"},
            {"kind":"file","ids":[2],"name":"a.mp3","size":11,"path":"/musica/Queen/GH/a.mp3","url":"https://cloud.o2online.es/2","artist":"queen","album":"greatest hits","track":1,"genre":"rock"},
            {"kind":"file","ids":[3],"name":"solo.mp3","size":5,"path":"/musica/Queen/solo.mp3","url":"https://cloud.o2online.es/3","artist":"Queen","genre":"Pop"},
            {"kind":"file","ids":[4],"name":"duo.mp3","size":2,"path":"/musica/duo.mp3","url":"https://cloud.o2online.es/4","artist":"Dúo Imaginario","genre":"pop"},
            {"kind":"file","ids":[5],"name":"n1.mp3","size":1,"path":"/n1.mp3","url":"https://cloud.o2online.es/5","album":"Sueltas"},
            {"kind":"file","ids":[6],"name":"n2.mp3","size":1,"path":"/n2.mp3","url":"https://cloud.o2online.es/6","genre":"Rock"},
            {"kind":"file","ids":[7],"name":"h.mp3","size":1,"path":"/.oculto/h.mp3","url":"https://cloud.o2online.es/7","artist":"Queen","album":"Greatest Hits","track":3,"genre":"Rock"}
            ]"#,
        ));
        let artists = music_artists(&songs);
        let summary: Vec<_> = artists
            .iter()
            .map(|a| {
                format!(
                    "{} · {} · {} · {} · {:?}",
                    a.name, a.files, a.size, a.albums.unwrap_or(0), a.thumbnail
                )
            })
            .collect();
        // Case variants are one artist (named as the first song spells it),
        // «Sin artista» goes last, and only the albums with a tag count.
        assert_eq!(
            summary,
            [
                "Dúo Imaginario · 1 · 2 · 0 · None",
                "Queen · 3 · 26 · 1 · Some(\"https://cloud.o2online.es/cover-1\")",
                "Sin artista · 2 · 2 · 1 · None",
            ]
        );
        let keys: Vec<_> = artists
            .iter()
            .map(|a| a.key.trim_start_matches("media:music-artist:"))
            .collect();
        assert_eq!(keys, ["dúo imaginario", "queen", ""]);
        assert!(artists.iter().all(|a| a.kind == "music-artist"));
        assert!(artists.iter().all(|a| a.artists.is_none()));
        let json = serde_json::to_value(&artists[1]).unwrap();
        assert_eq!(json["albums"], 1);
        assert!(json.get("artists").is_none());

        let genres = music_genres(&songs);
        let summary: Vec<_> = genres
            .iter()
            .map(|g| {
                format!(
                    "{} · {} · {} · {} · {:?}",
                    g.name, g.files, g.size, g.artists.unwrap_or(0), g.thumbnail
                )
            })
            .collect();
        // Genres in any case are one, with their artists counted; «Sin
        // género» goes last.
        assert_eq!(
            summary,
            [
                "Pop · 2 · 7 · 2 · None",
                "Rock · 3 · 22 · 1 · Some(\"https://cloud.o2online.es/cover-1\")",
                "Sin género · 1 · 1 · 0 · None",
            ]
        );
        let keys: Vec<_> = genres
            .iter()
            .map(|g| g.key.trim_start_matches("media:music-genre:"))
            .collect();
        assert_eq!(keys, ["pop", "rock", ""]);
        assert!(genres.iter().all(|g| g.kind == "music-genre"));
        assert!(genres.iter().all(|g| g.albums.is_none()));

        // An artist opens with its songs by album, track and name.
        let names = |listing: LogicalListing| -> Vec<String> {
            listing.files.into_iter().map(|f| f.name).collect()
        };
        assert_eq!(
            names(artist_listing(songs.clone(), "queen")),
            ["a.mp3", "b.mp3", "solo.mp3"]
        );
        assert_eq!(
            artist_listing(songs.clone(), "queen")
                .tracks
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert_eq!(names(artist_listing(songs.clone(), "")), ["n1.mp3", "n2.mp3"]);
        // A genre opens with its songs by artist, album, track and name.
        assert_eq!(
            names(genre_listing(songs.clone(), "pop")),
            ["duo.mp3", "solo.mp3"]
        );
        assert_eq!(
            names(genre_listing(songs.clone(), "rock")),
            ["a.mp3", "b.mp3", "n2.mp3"]
        );
        assert_eq!(
            genre_listing(songs.clone(), "pop")
                .tracks
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            [3, 4]
        );
        assert!(genre_listing(songs.clone(), "no existe").files.is_empty());
        // The listing brings every grouping along.
        let listing = music_listing(songs);
        let kinds: HashSet<&str> = listing
            .virtual_folders
            .iter()
            .map(|f| f.kind.as_str())
            .collect();
        assert!(kinds.contains("music-artist") && kinds.contains("music-genre"));
    }

    #[test]
    fn albums_without_tags() {
        // No tags, so one «Sin álbum» with every song.
        let songs = music_items(
            r#"[{"kind":"file","ids":[1],"name":"a.mp3","size":1,"path":"/a.mp3"},
                {"kind":"file","ids":[2],"name":"b.mp3","size":2,"path":"/m/b.mp3"}]"#,
        );
        let albums = music_albums(&shown_songs(songs));
        assert_eq!(albums.len(), 1);
        assert_eq!((albums[0].name.as_str(), albums[0].files), ("Sin álbum", 2));
        // Several artists without track numbers in one folder: a compilation.
        let songs = music_items(
            r#"[{"kind":"file","ids":[1],"name":"a.mp3","path":"/a.mp3","artist":"A","album":"Mix"},
                {"kind":"file","ids":[2],"name":"b.mp3","path":"/b.mp3","artist":"B","album":"Mix"},
                {"kind":"file","ids":[3],"name":"c.mp3","path":"/c.mp3","album":"Mix"}]"#,
        );
        assert_eq!(album_keys(&songs), ["varios artistas\u{1f}mix"; 3]);
        // No artist at all: an album of its own, with none shown.
        let songs = music_items(
            r#"[{"kind":"file","ids":[1],"name":"a.mp3","path":"/a.mp3","album":"Mix"}]"#,
        );
        let albums = music_albums(&songs);
        assert_eq!(albums[0].key, "media:music-album:\u{1f}mix");
        assert_eq!(albums[0].artist, None);
    }

    /// The real CLI's `labels` and `media` output through the app's types.
    /// Run with `O2CLOUD_LIVE_CLI=<o2cloud 2.2+> cargo test live_labels --
    /// --ignored`.
    #[test]
    #[ignore]
    fn live_labels() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[&str]| {
            let out = crate::cli::command(&cli).args(args).output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        fn items<I: serde::de::DeserializeOwned>(stdout: &str) -> Vec<I> {
            crate::cli_schema::parse_envelope::<I, serde_json::Value>(stdout)
                .unwrap()
                .into_result()
                .unwrap()
                .items
        }
        for kind in ["moments", "places", "people"] {
            let labels: Vec<CliLabel> = items(&run(&["labels", "--kind", kind, "--json"]));
            let listing = label_listing(kind, labels);
            println!("{kind}: {} folders", listing.virtual_folders.len());
            if let Some(first) = listing.virtual_folders.first() {
                let id = first.key.trim_start_matches("label:");
                let label = label_files_of(items(&run(&["labels", id, "--json"])));
                let (files, _) = transfer::group_logical_files(label);
                println!(
                    "  first: {} photos listed, {} files shown",
                    first.files,
                    files.len()
                );
                assert_eq!(first.files as usize, files.len());
                assert!(files.iter().all(|f| f.normal_id.is_some()));
                let slides: Vec<SlideFile> = items(&run(&["labels", id, "--json"]));
                println!("  slides: {}", slides_of(slides).len());
            }
        }
        for kind in ["music", "documents"] {
            let media: Vec<Item> = items(&run(&["media", kind, "--json"]));
            let files = media
                .into_iter()
                .filter_map(RemoteFile::from_item)
                .collect();
            println!("{kind}: {} shown", media_listing(files).files.len());
        }
        let music: Vec<MediaItem> = items(&run(&["media", "music", "--json"]));
        let songs = shown_songs(music.into_iter().filter_map(CliSong::from_media).collect());
        let untagged = songs.iter().filter(|s| s.tags.album.is_none()).count();
        let albums = music_albums(&songs);
        println!(
            "music: {} albums; {} of {} songs with no album",
            albums.len(),
            untagged,
            songs.len()
        );
        assert_eq!(
            albums.iter().map(|a| a.files as usize).sum::<usize>(),
            songs.len()
        );
    }

    use super::*;

    #[test]
    fn folder_uploads_leave_out_what_o2_never_takes() {
        let root = std::env::temp_dir().join(format!("o2-left-out-{}", uuid::Uuid::new_v4()));
        let files = [
            "index.htm",
            "img/logo.gif",
            "img/_vti_cnf/logo.gif", // FrontPage metadata, named like the image
            "_VTI_CNF/index.htm",
            "Mis documentos/~WRL2370.tmp",
            "Mis documentos/carta.doc",
            "Mis documentos/mus30E5.TMP",
            "Mis documentos/.DS_Store", // hidden: neither sent nor counted
            "tmp/notas.txt",            // a folder named tmp is fine
            "notas.tmp.txt",
        ];
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "x").unwrap();
        }

        // What the upload walks into and sends…
        let mut sent: Vec<String> = WalkDir::new(&root)
            .min_depth(1)
            .into_iter()
            .filter_entry(walked_into)
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file() && !o2_refuses(e.file_name(), false))
            .map(|e| {
                e.path()
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        sent.sort();
        assert_eq!(
            sent,
            [
                "Mis documentos/carta.doc",
                "img/logo.gif",
                "index.htm",
                "notas.tmp.txt",
                "tmp/notas.txt"
            ]
        );
        // …is what it counts, and the rest is left out, never failed.
        assert_eq!(count_folder_files(&root), (5, 4));

        // A `_vti_cnf` chosen itself is uploaded: it's what was asked for.
        assert_eq!(count_folder_files(&root.join("img/_vti_cnf")), (1, 0));
        let chosen = WalkDir::new(root.join("img/_vti_cnf"))
            .min_depth(1)
            .into_iter()
            .filter_entry(walked_into)
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .count();
        assert_eq!(chosen, 1);

        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Folder as .zip, search, rename, share and move with the real CLI
    /// and account: `O2CLOUD_LIVE_CLI=/path/to/o2cloud cargo test
    /// live_organize -- --ignored --nocapture`. It needs no new folder: the
    /// .zip (the app's own) goes to the root and ends in O2's trash.
    #[test]
    #[ignore]
    fn live_organize() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[&str]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                cli::CliOutput {
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                },
            )
        };
        let tag = format!("o2app-live-zip-{}", std::process::id());
        let dir = std::env::temp_dir().join(&tag);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/a.txt"), "hola").unwrap();

        // The folder goes as one .zip, made by the app and sent as a file.
        let zip = format!("{tag}.zip");
        let zip_path = std::env::temp_dir().join(format!("o2app-zips-{}", std::process::id()));
        std::fs::create_dir_all(&zip_path).unwrap();
        let zip_path = zip_path.join(&zip);
        let plan = zipper::plan(&dir).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        zipper::build(&plan, &zip_path, |_| {}, &cancel).unwrap();
        let (code, out) = run(&["upload", zip_path.to_str().unwrap(), "--json-lines"]);
        let uploaded = transfer::upload_result(code, &out).expect(&out.stderr);
        let id = uploaded.id.expect("one file");
        // By its typed ID, as the app names it (CLI 2.5.0).
        let file = crate::target::file(id);
        let _ = std::fs::remove_dir_all(zip_path.parent().unwrap());

        let copy_id = std::cell::Cell::new(None::<u64>);
        let cleanup = || {
            // To the trash, and out of it: test files shouldn't linger there.
            let ids: Vec<u64> = std::iter::once(id).chain(copy_id.get()).collect();
            for id in &ids {
                let _ = run(&["rm", &crate::target::file(*id), "--json"]);
            }
            // O2 may take some seconds to list them there (until then,
            // exit 3: nothing is deleted).
            let targets: Vec<String> = ids.iter().map(|id| format!("file:{id}")).collect();
            let mut args = vec!["trash", "rm"];
            args.extend(targets.iter().map(String::as_str));
            args.extend(["-y", "--json"]);
            for _ in 0..10 {
                std::thread::sleep(Duration::from_secs(3));
                if run(&args).0 != 3 {
                    break;
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // Search finds it in the root (O2 may take a minute to list it).
            let mut found = None;
            for _ in 0..12 {
                let (code, out) = run(&["find", &tag, "--json"]);
                assert_eq!(code, 0, "{}", out.stderr);
                let found_now = crate::cli_schema::parse_envelope(&out.stdout).unwrap();
                let result =
                    search_result(FindOutput::from_envelope(found_now), &Default::default());
                found = result.files.into_iter().find(|f| f.file.name == zip);
                if found.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(10));
            }
            let found = found.expect("find lists the new .zip");
            assert_eq!(found.folder_path, "/");
            assert_eq!(found.file.normal_id, Some(id));

            // Rename, by its typed ID.
            let renamed = format!("{tag}-renombrado.zip");
            let (code, out) = run(&["rename", &file, &renamed, "--json"]);
            assert_eq!(code, 0, "{}", out.stdout);
            // To the name it has: skipped (`same`), not an error.
            let (code, out) = run(&["rename", &file, &renamed, "--json"]);
            assert_eq!(code, 0, "{}", out.stdout);
            let same: Envelope<Item, serde_json::Value> =
                crate::cli_schema::parse_envelope(&out.stdout).unwrap();
            assert_eq!(same.items[0].action, Some(Action::Skipped));

            // A copy, on O2's side, as «Copiar a…» makes one in the file's
            // own folder: under «nombre (copia)». Again, it's refused.
            let copy = copy_name(&renamed);
            let (code, out) = run(&["cp", &file, "/", "--name", &copy, "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            #[derive(Deserialize)]
            struct Copied {
                #[serde(flatten)]
                item: Item,
                #[serde(default)]
                source_ids: Vec<u64>,
            }
            let copied: Envelope<Copied, serde_json::Value> =
                crate::cli_schema::parse_envelope(&out.stdout).unwrap();
            let copied = &copied.items[0];
            copy_id.set(copied.item.id());
            assert_eq!(copied.item.name.as_deref(), Some(copy.as_str()));
            assert_eq!(copied.source_ids, [id]);
            let (code, out) = run(&["cp", &file, "/", "--name", &copy, "--json"]);
            assert_eq!(code, 5, "{}", out.stdout);
            let refused = crate::cli_schema::parse_envelope::<Item, serde_json::Value>(&out.stdout);
            let err = explain_organize_error(&action_ok(refused.unwrap()).unwrap_err());
            assert!(
                err.starts_with("Ya hay un archivo con ese nombre allí."),
                "{err}"
            );

            // A public link to the file.
            let (code, out) = run(&["share", &file, "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            let link =
                shared_link(crate::cli_schema::parse_envelope(&out.stdout).unwrap()).unwrap();
            assert!(link.url.starts_with("https://"), "{}", link.url);
            assert!(!link.folder);

            // Moving to where it is already is fine; the root is `/`.
            let (code, out) = run(&["mv", &file, "/", "--json"]);
            assert_eq!(code, 0, "{}", out.stdout);

            // The links read as the app expects; the file's (CLI 2.2) is
            // among them, as a link to files.
            let (code, out) = run(&["shares", "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            let links = listed_links(crate::cli_schema::parse_envelope(&out.stdout).unwrap());
            assert!(
                links
                    .iter()
                    .any(|listed| listed.id == link.id && !listed.folder)
            );
            // Removed by its typed ID, as the app does (CLI 2.5.0).
            let (code, out) = run(&["unshare", &crate::target::link(link.id), "--json"]);
            assert_eq!(code, 0, "{}", out.stdout);
        }));
        cleanup();
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    /// The folder-limit check against the real account: every folder, from
    /// one `find ""`, and a local copy of one of them with its names
    /// decomposed (NFD, as a macOS disk has them) and one folder more. Nothing
    /// is created. `O2CLOUD_LIVE_CLI=… cargo test live_folder_room -- --ignored`.
    #[test]
    #[ignore]
    fn live_folder_room() {
        use unicode_normalization::UnicodeNormalization;
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let started = Instant::now();
        let out = crate::cli::command(&cli)
            .args(["find", "", "--json"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success());
        let found = crate::cli_schema::parse_envelope(&String::from_utf8_lossy(&out.stdout));
        let account = FindOutput::from_envelope(found.unwrap());
        let live = account.folders.iter().filter(|f| f.path != "/").count();
        println!("{live} folders, listed in {:?}", started.elapsed());
        assert!(live > 0 && live <= MAX_FOLDERS);
        let existing: HashSet<String> = account.folders.iter().map(|f| path_key(&f.path)).collect();
        // A folder with a subfolder, best with an accent in its names.
        let paths: HashSet<&str> = account.folders.iter().map(|f| f.path.as_str()).collect();
        let parent_of = |path: &str| path.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).map(str::to_string);
        let pick = account
            .folders
            .iter()
            .filter(|f| f.path.matches('/').count() >= 2)
            .filter(|f| parent_of(&f.path).is_some_and(|p| p != "/" && paths.contains(p.as_str())))
            .max_by_key(|f| !f.path.is_ascii())
            .expect("a folder inside another");
        let top = parent_of(&pick.path).unwrap();
        let (top_parent, top_name) = top.rsplit_once('/').unwrap();
        let top_parent = if top_parent.is_empty() { "/" } else { top_parent };
        let nfd = |name: &str| name.nfd().collect::<String>();
        let root = std::env::temp_dir()
            .join(format!("o2-room-{}", std::process::id()))
            .join(nfd(top_name));
        let dirs = [root.join(nfd(&pick.name)), root.join("o2app-carpeta-nueva")];
        let refs: Vec<&PathBuf> = dirs.iter().collect();
        println!("{} with {} (NFD) and a new one", top, pick.name);
        assert_eq!(folders_to_create(&root, top_parent, &nfd(top_name), &refs, &existing), 1);
        assert_eq!(folder_room_problem(live, 0, 1), None);
        assert!(folder_room_problem(live, 0, MAX_FOLDERS - live + 1).is_some());
    }

    #[test]
    fn lists_the_trash_when_its_size_is_unknown() {
        // The CLI writes `trash_size: null` when O2's space call fails; the
        // listing is still there, with a size of 0.
        let text = cli2_fixture("trash-list.json")
            .replace(r#""trash_size":2650000"#, r#""trash_size":null"#);
        assert!(text.contains(r#""trash_size":null"#));
        let listing = trash_listing(crate::cli_schema::parse_envelope(&text).unwrap());
        assert_eq!(listing.items.len(), 3);
        assert_eq!(listing.trash_size, 0);
        assert_eq!(listing.trash_expiry_minutes, Some(43_200));
    }

    #[test]
    fn reads_the_trash_as_cli_2_2_writes_it() {
        // `trash --json`: a folder and two files, with ISO dates as before.
        let listing = trash_listing(cli2_envelope("trash-list.json"));
        let items: Vec<_> = listing
            .items
            .iter()
            .map(|item| (item.id, item.kind.as_str(), item.name.as_str()))
            .collect();
        assert_eq!(
            items,
            [
                (301, "folder", "Viejo"),
                (302, "file", "borrar.jpg"),
                (303, "file", "viejo.pdf")
            ]
        );
        assert_eq!(listing.items[0].mediatype, None);
        assert_eq!(listing.items[1].mediatype.as_deref(), Some("picture"));
        assert_eq!(listing.items[1].size, Some(1500000));
        assert_eq!(
            listing.items[1].deleted.as_deref(),
            Some("2026-12-03T17:20:00Z")
        );
        assert_eq!(
            listing.items[1].expires.as_deref(),
            Some("2027-01-02T17:20:00Z")
        );
        assert_eq!(listing.trash_size, 2650000);
        assert_eq!(listing.trash_expiry_minutes, Some(43_200));
        assert!(!listing.truncated);
        // What the page reads, with the names it had.
        let front = serde_json::to_value(&listing).unwrap();
        assert_eq!(
            front["items"][1],
            serde_json::json!({"id":302,"kind":"file","name":"borrar.jpg","mediatype":"picture","size":1500000,"deleted":"2026-12-03T17:20:00Z","expires":"2027-01-02T17:20:00Z"})
        );
        let empty = trash_listing(cli2_envelope("trash-list-empty.json"));
        assert!(empty.items.is_empty() && empty.trash_expiry_minutes.is_some());
        // A kind the app doesn't know can't be restored nor deleted.
        let odd = trash_listing(
            crate::cli_schema::parse_envelope(
                r#"{"schema":2,"command":"trash list","run":"r","items":[{"kind":"album","ids":[9],"name":"x"}],"summary":{}}"#,
            )
            .unwrap(),
        );
        assert_eq!(odd.items[0].kind, "unknown");

        // `restore`: what came back; with one refused, exit 6 and why.
        let restored = trash_outcome(cli2_envelope("trash-restore.json")).unwrap();
        assert_eq!((restored.done.len(), restored.failed.len()), (2, 0));
        assert_eq!(
            restored.done[0],
            TrashDone {
                id: Some(301),
                kind: "folder".into(),
                name: "Viejo".into()
            }
        );
        let partly = trash_outcome(cli2_envelope("trash-restore-partial.json")).unwrap();
        assert_eq!((partly.done.len(), partly.failed.len()), (1, 1));
        assert_eq!(partly.failed[0].name, "viejo.pdf");
        assert!(
            partly.failed[0].error.contains("MED-1005"),
            "{}",
            partly.failed[0].error
        );
        let front = serde_json::to_value(&partly).unwrap();
        assert_eq!(front["failed"][0]["name"], "viejo.pdf");
        assert!(front["failed"][0]["error"].is_string());
        assert_eq!(front["warnings"], serde_json::json!([]));
        // Not in the trash any more: nothing was done (exit 3).
        let gone = trash_outcome(cli2_envelope("trash-restore-not-found.json")).unwrap_err();
        assert!(gone.starts_with("Ya no está en la papelera"), "{gone}");

        // `rm`: deleted for good (`purged`); one failing is exit 6.
        let purged = trash_outcome(cli2_envelope("trash-rm.json")).unwrap();
        assert_eq!((purged.done.len(), purged.failed.len()), (2, 0));
        let partly = trash_outcome(cli2_envelope("trash-rm-partial.json")).unwrap();
        assert_eq!(partly.done[0].name, "borrar.jpg");
        assert_eq!(
            (
                partly.failed[0].kind.as_str(),
                partly.failed[0].name.as_str()
            ),
            ("folder", "Viejo")
        );
        assert!(partly.failed[0].error.contains("500"));
        // An ended session is the app's, whatever the command.
        let expired: Envelope<Item, TrashActionSummary> =
            cli2_envelope("error-session-expired.json");
        assert_eq!(trash_outcome(expired).unwrap_err(), SESSION_EXPIRED);

        // `empty`: its counts; what O2 left is said with why (exit 6).
        let emptied = trash_emptied(cli2_envelope("trash-empty.json")).unwrap();
        assert_eq!((emptied.folders, emptied.files), (1, 2));
        assert_eq!(
            (emptied.freed, emptied.left, emptied.purged),
            (Some(2650000), Some(0), Some(0))
        );
        assert!(emptied.not_deleted.is_empty());
        let already = trash_emptied(cli2_envelope("trash-empty-already.json")).unwrap();
        assert_eq!(
            (already.folders, already.files, already.freed),
            (0, 0, Some(0))
        );
        let stuck = trash_emptied(cli2_envelope("trash-empty-left.json")).unwrap();
        assert_eq!(stuck.left, Some(1));
        assert_eq!(stuck.not_deleted.len(), 1);
        assert_eq!(
            (stuck.not_deleted[0].id, stuck.not_deleted[0].name.as_str()),
            (Some(303), "viejo.pdf")
        );
        assert!(stuck.not_deleted[0].error.contains("MED-1017"));
        let front = serde_json::to_value(&stuck).unwrap();
        assert_eq!(front["not_deleted"][0]["kind"], "file");
        assert_eq!(front["freed"], 2400000);
        // What the CLI couldn't learn after is `null`.
        let unknown = trash_emptied(
            crate::cli_schema::parse_envelope(
                r#"{"schema":2,"command":"trash empty","run":"r","items":[],"summary":{"emptied":true,"folders":2,"files":1,"freed":null,"trash_size":5,"left":null,"purged":null,"failed":0,"verified":false}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            (unknown.freed, unknown.left, unknown.purged),
            (None, None, None)
        );
        let expired: Envelope<Item, EmptySummary> = cli2_envelope("error-session-expired.json");
        assert_eq!(trash_emptied(expired).unwrap_err(), SESSION_EXPIRED);

        // A folder and a file can share an ID: the CLI gets the kind too.
        let refs = [
            TrashRef {
                id: 7,
                kind: "folder".into(),
            },
            TrashRef {
                id: 7,
                kind: "file".into(),
            },
        ];
        assert_eq!(trash_targets(&refs).unwrap(), ["folder:7", "file:7"]);
        assert!(trash_targets(&[]).is_err());
        assert!(
            trash_targets(&[TrashRef {
                id: 1,
                kind: "unknown".into()
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn a_big_selection_of_the_trash_goes_in_several_runs() {
        let refs: Vec<TrashRef> = (1..=450)
            .map(|id| TrashRef {
                id,
                kind: if id % 2 == 0 { "folder" } else { "file" }.into(),
            })
            .collect();
        // `RM_BATCH` in each, with the command and its options.
        let runs = trash_runs("rm", &["-y", "--json"], &refs).unwrap();
        assert_eq!(
            runs.iter().map(Vec::len).collect::<Vec<_>>(),
            [204, 204, 54]
        );
        assert_eq!(runs[0][..3], ["trash", "rm", "file:1"]);
        assert_eq!(runs[2][51..], ["folder:450", "-y", "--json"]);
        // A few, in one, as before.
        assert_eq!(
            trash_runs("restore", &["--json"], &refs[..2]).unwrap(),
            [["trash", "restore", "file:1", "folder:2", "--json"]]
        );
        assert!(trash_runs("restore", &["--json"], &[]).is_err());

        // A fake trash: each run does all it is given, but the run number
        // `fails` (from 1), which fails whole.
        let ran = std::cell::Cell::new(0);
        let run = |fails: usize| {
            ran.set(0);
            let ran = &ran;
            move |args: Vec<String>| {
                ran.set(ran.get() + 1);
                let failed = ran.get() == fails;
                async move {
                    if failed {
                        return Err(SESSION_EXPIRED.to_string());
                    }
                    Ok(TrashOutcome {
                        done: args
                            .iter()
                            .filter_map(|arg| arg.split_once(':'))
                            .map(|(kind, id)| TrashDone {
                                id: id.parse().ok(),
                                kind: kind.into(),
                                name: String::new(),
                            })
                            .collect(),
                        warnings: vec!["aviso".into()],
                        ..TrashOutcome::default()
                    })
                }
            }
        };
        // What each run did adds up.
        let all = trash_in_runs(&refs, runs.clone(), run(0)).await.unwrap();
        assert_eq!((all.done.len(), all.failed.len()), (450, 0));
        assert_eq!((ran.get(), all.warnings.len()), (3, 3));
        // The second fails whole: the third isn't run, and what the first
        // did is said with the rest as not done, each with why.
        let partly = trash_in_runs(&refs, runs.clone(), run(2)).await.unwrap();
        assert_eq!(ran.get(), 2);
        assert_eq!((partly.done.len(), partly.failed.len()), (200, 250));
        assert_eq!(
            partly.failed[0],
            TrashFailed {
                id: Some(201),
                kind: "file".into(),
                name: String::new(),
                error: SESSION_EXPIRED.into(),
            }
        );
        assert_eq!(partly.failed[249].id, Some(450));
        // The first: nothing was done, and its error is the command's.
        let none = trash_in_runs(&refs, runs, run(1)).await;
        assert_eq!(none.unwrap_err(), SESSION_EXPIRED);
        assert_eq!(ran.get(), 1);
    }

    fn snapshot_file_name(device: &str, stamp: u64, random: &str) -> String {
        format!("library-{device}-{stamp}-{random}.json")
    }

    fn trash_item(kind: &str, id: u64, name: &str) -> TrashItem {
        TrashItem {
            id,
            kind: kind.into(),
            name: name.into(),
            mediatype: (kind == "file").then(|| "file".into()),
            size: (kind == "file").then_some(100),
            deleted: Some("2026-12-01T09:00:00Z".into()),
            expires: Some("2026-12-31T09:00:00Z".into()),
        }
    }

    #[test]
    fn only_this_devices_snapshot_files_in_the_trash_are_chosen() {
        let device = "device-a";
        let own = snapshot_file_name(device, 1_700_000_000_000, "a1b2c3d4");
        let own_later = snapshot_file_name(device, 1_700_000_000_001, "b2c3d4e5");
        // Start from the CLI fixture's trash (folder 301, files 302 and
        // 303) and add snapshots and look-alikes.
        let fixture = cli2_fixture("trash-list.json");
        let mut items =
            trash_listing(crate::cli_schema::parse_envelope(&fixture).unwrap()).items;
        items.extend([
            trash_item("file", 401, &own),
            // Another device, an ID that starts like this device's, a folder
            // with a snapshot name, a user file, a bad random suffix.
            trash_item(
                "file",
                402,
                &snapshot_file_name("device-b", 1_700_000_000_002, "c3d4e5f6"),
            ),
            trash_item(
                "file",
                403,
                &snapshot_file_name("device-a-extra", 1_700_000_000_003, "d4e5f6a7"),
            ),
            trash_item("folder", 404, &own_later),
            trash_item("file", 405, "library-notes.json"),
            trash_item(
                "file",
                406,
                &snapshot_file_name(device, 1_700_000_000_005, "xyz12345"),
            ),
            // A folder and a file can share an ID: only the file whose own
            // name matches is chosen, never the folder's name.
            trash_item(
                "folder",
                410,
                &snapshot_file_name(device, 1_700_000_000_006, "f6a7b8c9"),
            ),
            trash_item("file", 410, "a.jpg"),
            trash_item(
                "file",
                411,
                &snapshot_file_name(device, 1_700_000_000_007, "a7b8c9d0"),
            ),
        ]);
        let refs = own_snapshot_trash_refs(&items, device, None, 100);
        assert_eq!(
            refs.iter()
                .map(|item| (item.id, item.kind.as_str()))
                .collect::<Vec<_>>(),
            [(401, "file"), (411, "file")]
        );
        // The snapshot just uploaded is never selected, even if a listing
        // somehow has it; and the limit caps what one clean-up takes.
        let refs = own_snapshot_trash_refs(&items, device, Some(401), 100);
        assert_eq!(refs.iter().map(|item| item.id).collect::<Vec<_>>(), [411]);
        let refs = own_snapshot_trash_refs(&items, device, None, 1);
        assert_eq!(refs.iter().map(|item| item.id).collect::<Vec<_>>(), [401]);
    }

    #[tokio::test]
    async fn compaction_purges_own_snapshots_from_the_trash_in_typed_batches() {
        let device = "device-a";
        let mut items = vec![
            // Look-alikes that must be left alone, even if the ID is a
            // folder or another device's.
            trash_item(
                "folder",
                301,
                &snapshot_file_name(device, 1_700_000_000_999, "deadbeef"),
            ),
            trash_item("file", 302, "borrar.jpg"),
            trash_item(
                "file",
                303,
                &snapshot_file_name("device-b", 1_700_000_000_998, "deadbeef"),
            ),
        ];
        for i in 0..450u64 {
            items.push(trash_item(
                "file",
                1000 + i,
                &snapshot_file_name(device, 1_700_000_000_000 + i, &format!("{i:08x}")),
            ));
        }
        let runs = Arc::new(std::sync::Mutex::new(Vec::<Vec<String>>::new()));
        let seen = runs.clone();
        let run = move |args: Vec<String>| {
            seen.lock().unwrap().push(args.clone());
            let done = args
                .iter()
                .filter_map(|arg| arg.strip_prefix("file:"))
                .map(|id| TrashDone {
                    id: id.parse().ok(),
                    kind: "file".into(),
                    name: String::new(),
                })
                .collect();
            async move {
                Ok(TrashOutcome {
                    done,
                    ..TrashOutcome::default()
                })
            }
        };
        let outcome = purge_trashed_snapshots(&items, device, None, run)
            .await
            .unwrap();
        assert_eq!((outcome.done.len(), outcome.failed.len()), (450, 0));
        let runs = runs.lock().unwrap();
        // `RM_BATCH` (200) per run, all typed as files and never a foreign
        // or folder ID from the trash.
        assert_eq!(
            runs.iter().map(Vec::len).collect::<Vec<_>>(),
            [204, 204, 54]
        );
        for args in runs.iter() {
            assert_eq!(&args[..2], ["trash", "rm"]);
            assert_eq!(&args[args.len() - 2..], ["-y", "--json"]);
            assert!(
                args[2..args.len() - 2].iter().all(|arg| {
                    arg.strip_prefix("file:")
                        .and_then(|id| id.parse::<u64>().ok())
                        .is_some_and(|id| (1000..1450).contains(&id))
                }),
                "{args:?}"
            );
        }
        assert_eq!(runs[0][2], "file:1000");
        assert_eq!(runs[2][51], "file:1449");
    }

    #[tokio::test]
    async fn a_failed_purge_is_reported_and_does_not_touch_foreign_items() {
        let device = "device-a";
        let own = snapshot_file_name(device, 1_700_000_000_000, "a1b2c3d4");
        let items = [
            trash_item("folder", 301, "Viejo"),
            trash_item("file", 302, "borrar.jpg"),
            trash_item("file", 401, &own),
        ];
        let seen = Arc::new(std::sync::Mutex::new(Vec::<Vec<String>>::new()));
        let seen_run = seen.clone();
        let run = move |args: Vec<String>| {
            seen_run.lock().unwrap().push(args);
            async { Err(SESSION_EXPIRED.to_string()) }
        };
        let error = purge_trashed_snapshots(&items, device, None, run)
            .await
            .unwrap_err();
        assert_eq!(error, SESSION_EXPIRED);
        let runs = seen.lock().unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0], ["trash", "rm", "file:401", "-y", "--json"]);
        drop(runs);

        // A partial deletion is returned item by item (exit 6), not as a
        // whole error; the failed snapshot stays for the next clean-up.
        let items = [
            trash_item("file", 401, &own),
            trash_item(
                "file",
                402,
                &snapshot_file_name(device, 1_700_000_000_001, "b2c3d4e5"),
            ),
            trash_item("file", 302, "borrar.jpg"),
        ];
        let raw = r#"{"schema":2,"command":"trash rm","run":"r","items":[{"kind":"file","ids":[401],"name":"library-device-a-1700000000000-a1b2c3d4.json","action":"purged"},{"kind":"file","ids":[402],"name":"library-device-a-1700000000001-b2c3d4e5.json","action":"failed","error":{"code":"server_error","message":"API error: Delete for good failed (status 500 Internal Server Error)","retryable":true,"status":500}}],"summary":{"purged":1,"failed":1,"verified":true},"error":{"code":"partial_failure","message":"1 of 2 could not be deleted for good","exit_code":6}}"#;
        let seen = Arc::new(std::sync::Mutex::new(Vec::<Vec<String>>::new()));
        let seen_run = seen.clone();
        let run = move |args: Vec<String>| {
            seen_run.lock().unwrap().push(args);
            let outcome =
                trash_outcome(crate::cli_schema::parse_envelope(raw).unwrap()).unwrap();
            async move { Ok(outcome) }
        };
        let outcome = purge_trashed_snapshots(&items, device, None, run)
            .await
            .unwrap();
        assert_eq!((outcome.done.len(), outcome.failed.len()), (1, 1));
        assert_eq!(
            outcome.failed[0].name,
            "library-device-a-1700000000001-b2c3d4e5.json"
        );
        assert_eq!(
            seen.lock().unwrap()[0],
            [
                "trash",
                "rm",
                "file:401",
                "file:402",
                "-y",
                "--json"
            ]
        );
    }

    /// The trash with the real CLI and account: `O2CLOUD_LIVE_CLI=… cargo
    /// test live_trash -- --ignored --nocapture`. A small file goes to the
    /// trash, comes back, goes again and is deleted for good.
    #[test]
    #[ignore]
    fn live_trash() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[&str]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                cli::CliOutput {
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                },
            )
        };
        let name = format!("o2app-live-trash-{}.txt", std::process::id());
        let local = std::env::temp_dir().join(&name);
        std::fs::write(&local, "papelera").unwrap();
        let (code, out) = run(&["upload", local.to_str().unwrap(), "--json"]);
        assert_eq!(code, 0, "{}", out.stdout);
        let uploaded: Envelope<Item, serde_json::Value> =
            crate::cli_schema::parse_envelope(&out.stdout).unwrap();
        let id = uploaded.items[0].id().unwrap();
        let in_trash = |run: &dyn Fn(&[&str]) -> (i32, cli::CliOutput)| {
            let (code, out) = run(&["trash", "--json"]);
            assert_eq!(code, 0, "{}", out.stdout);
            let listing = trash_listing(crate::cli_schema::parse_envelope(&out.stdout).unwrap());
            listing.items.into_iter().find(|item| item.id == id)
        };

        let (code, out) = run(&["rm", &crate::target::file(id), "--json"]);
        assert_eq!(code, 0, "{}", out.stdout);
        let item = in_trash(&run).expect("the file is in the trash");
        assert_eq!(
            (item.kind.as_str(), item.name.as_str()),
            ("file", name.as_str())
        );
        assert!(item.expires.is_some());

        let target = format!("file:{id}");
        let (code, out) = run(&["trash", "restore", &target, "--json"]);
        assert_eq!(code, 0, "{}", out.stdout);
        let restored =
            trash_outcome(crate::cli_schema::parse_envelope(&out.stdout).unwrap()).unwrap();
        assert_eq!(restored.done.len(), 1, "{}", out.stdout);
        assert!(in_trash(&run).is_none());

        let (code, out) = run(&["rm", &crate::target::file(id), "--json"]);
        assert_eq!(code, 0, "{}", out.stdout);
        let (code, out) = run(&["trash", "rm", &target, "-y", "--json"]);
        assert_eq!(code, 0, "{}", out.stdout);
        let deleted =
            trash_outcome(crate::cli_schema::parse_envelope(&out.stdout).unwrap()).unwrap();
        assert_eq!(deleted.done.len(), 1, "{}", out.stdout);
        assert!(in_trash(&run).is_none());
        let _ = std::fs::remove_file(&local);
    }

    #[test]
    fn explains_renames_and_moves_in_spanish() {
        let first = |err: &str| {
            explain_organize_error(err)
                .lines()
                .next()
                .unwrap()
                .to_string()
        };
        // What CLI 1.6.4 says.
        assert_eq!(
            first("/Fotos already has a file named 'a.jpg'"),
            "Ya hay un archivo con ese nombre allí."
        );
        assert_eq!(
            first("a file named 'a.jpg' already exists there"),
            "Ya hay un archivo con ese nombre allí."
        );
        assert_eq!(
            first("/Fotos already has a folder named '2024'"),
            "Ya hay una carpeta con ese nombre allí."
        );
        assert_eq!(
            first("can't move /a/ into itself (/a/b)"),
            "No se puede mover una carpeta dentro de sí misma."
        );
        // A folder too big to move whole is moved in parts: FOL-1036 is
        // only the other operations' now.
        assert!(
            first("API error: Update folder failed (FOL-1036)").starts_with(
                "O2 no hace esto de una vez con una carpeta de más de 1.000 elementos"
            )
        );
        assert!(
            first("Create folder failed (FOL-1035)").starts_with("O2 no deja crear más carpetas")
        );
        // The CLI's words stay below; anything else is left as it is.
        assert!(explain_organize_error("x (FOL-1036)").ends_with("\nx (FOL-1036)"));
        assert_eq!(explain_organize_error(SESSION_EXPIRED), SESSION_EXPIRED);
    }

    #[test]
    fn explains_a_folder_too_big_to_delete_at_once() {
        // `rm -r` of a folder over 1,000 items, as `cli_error_text` gives it.
        let refused = CliError {
            code: "api_error".into(),
            message: "API error: Delete folder failed: Folder operation cannot be performed".into(),
            sapi_code: Some("FOL-1036".into()),
            ..CliError::default()
        };
        let err = explain_delete_error(&cli_error_text(&refused));
        assert!(
            err.starts_with(
                "O2 no deja llevar a la papelera de una vez una carpeta con más de 1.000 elementos. \
                 Ábrela y lleva primero a la papelera lo que quede en ella, por partes"
            ),
            "{err}"
        );
        assert!(err.ends_with(
            "\nAPI error: Delete folder failed: Folder operation cannot be performed (FOL-1036)"
        ));
        assert_eq!(explain_delete_error("Not found: 7"), "Not found: 7");
        // A sync's `--delete` refused the same way says it first.
        let outcome = crate::sync_dir::SyncOutcome {
            failed: vec![
                "a.txt: API error: Upload failed (status 400)".into(),
                "/Fotos/pics/oldsub: API error: Delete failed: (FOL-1036)".into(),
            ],
            ..Default::default()
        };
        let said = crate::sync_dir::outcome_message(&outcome);
        assert!(
            said.starts_with(
                "No se pudieron sincronizar 2 elementos\nO2 no deja llevar a la papelera de una vez"
            ),
            "{said}"
        );
        assert!(said.ends_with("\n/Fotos/pics/oldsub: API error: Delete failed: (FOL-1036)"));
    }

    #[test]
    fn checks_a_new_name() {
        assert_eq!(name_problem("  "), Some("Escribe un nombre."));
        assert!(name_problem("a/b").is_some());
        assert!(name_problem("a\\b").is_some());
        assert!(name_problem("..").is_some());
        assert!(name_problem(".oculto").is_some());
        assert_eq!(name_problem("Fotos 2024 (copia).jpg"), None);
    }

    #[test]
    fn search_results_skip_hidden_folders_and_say_where_files_are() {
        let file = |id: u64, name: &str, path: &str| RemoteFile {
            id,
            name: name.into(),
            size: Some(10),
            date: None,
            added: None,
            path: Some(path.into()),
        };
        let folder = |id: u64, path: &str| FoundFolder {
            id,
            name: path.rsplit('/').next().unwrap().into(),
            path: path.into(),
        };
        let found = FindOutput {
            folders: vec![
                folder(1, "/"),
                folder(2, "/Fotos/pueblo"),
                folder(3, "/.o2cloud-gui/pueblo"),
                folder(4, "/Backups/Pueblo"),
            ],
            files: vec![
                file(10, "pueblo.jpg", "/Fotos/pueblo.jpg"),
                file(11, "pueblo.jpg", "/pueblo.jpg"),
                file(12, "pueblo.json", "/.o2cloud-gui/library/pueblo.json"),
            ],
        };
        let result = search_result(found, &SearchFilters::default());
        let folders: Vec<_> = result.folders.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(folders, ["/Backups/Pueblo", "/Fotos/pueblo"]);
        let mut files: Vec<_> = result
            .files
            .iter()
            .map(|f| (f.file.normal_id, f.folder_path.as_str()))
            .collect();
        files.sort();
        assert_eq!(files, [(Some(10), "/Fotos"), (Some(11), "/")]);
        assert!(!result.truncated);
        // The app sees the folder next to the file's own fields.
        let json = serde_json::to_value(&result.files[0]).unwrap();
        assert!(json["folder_path"].is_string() && json["name"] == "pueblo.jpg");
    }

    #[test]
    fn explains_the_folder_limit_in_spanish() {
        // What CLI 1.6.4 said on 2026-12-01, with 9,884 folders in the account.
        let cli = "API error: Create folder failed: Maximum folder count reached for user \
                   (FOL-1035) [run b64f8422]";
        let explained = explain_folder_limit(cli);
        let (first, rest) = explained.split_once('\n').expect("two lines");
        assert!(
            first.starts_with("O2 no deja crear más carpetas: la cuenta ha llegado a su máximo"),
            "{first}"
        );
        assert!(first.contains("vacía la papelera"), "{first}");
        assert_eq!(rest, cli);
        // What `upload-dir` («Sincronizar carpeta») says since CLI 2.9.0,
        // before uploading anything.
        let cli = "Invalid argument: this needs 117 new folder(s), but the account has 9884 \
                   folder(s) and O2 Cloud allows 10000 in the whole account, however many \
                   uploads make them (FOL-1035): delete folders to make room. `o2cloud \
                   upload-zip` uploads the directory zipped, which takes no folders";
        assert_eq!(explain_folder_limit(cli).split_once('\n').expect("two lines"), (first, cli));
        // Anything else, the session included, is left as it is.
        for other in [SESSION_EXPIRED, "HTTP request failed: timed out"] {
            assert_eq!(explain_folder_limit(other), other);
        }
    }

    #[test]
    fn searches_as_cli_2_2_finds() {
        // The text after `--`: one that starts with `-` is looked for, not
        // taken for an option of the CLI's.
        let plain = |query: &str| SearchFilters {
            query: query.into(),
            ..Default::default()
        };
        assert_eq!(
            search_args(&plain("2024")),
            Ok(["find", "--json", "--", "2024"].map(String::from).to_vec())
        );
        assert_eq!(
            search_args(&plain("--help")),
            Ok(["find", "--json", "--", "--help"].map(String::from).to_vec())
        );
        // Every filter `find` takes, and the order: text at the end.
        let filters = SearchFilters {
            query: "IMG".into(),
            name: Some("*.heic".into()),
            types: vec!["photo".into(), "video".into()],
            min_size: Some("500K".into()),
            max_size: Some("2M".into()),
            after: Some("2024".into()),
            before: Some("2024-05-31".into()),
            added_after: Some("2026-01-01".into()),
            added_before: Some("2026-12".into()),
            within: Some("/Fotos".into()),
            sort: Some("size".into()),
            reverse: true,
        };
        assert_eq!(
            search_args(&filters),
            Ok([
                "find",
                "--json",
                "--name=*.heic",
                "--type",
                "photo",
                "--type",
                "video",
                "--type",
                "document",
                "--min-size",
                "0",
                "--after",
                "2024",
                "--before",
                "2024-05-31",
                "--added-after",
                "2026-01-01",
                "--added-before",
                "2026-12",
                "--in=/Fotos",
                "-s",
                "size",
                "-r",
                "--",
                "IMG",
            ]
            .map(String::from)
            .to_vec())
        );
        // Filters without text are a search too; nothing at all isn't.
        let typed = SearchFilters {
            types: vec!["photo".into()],
            ..Default::default()
        };
        assert_eq!(
            search_args(&typed),
            Ok(["find", "--json", "--type", "photo", "--type", "document"].map(String::from).to_vec())
        );
        for alone in ["folder", "document"] {
            let typed = SearchFilters {
                types: vec![alone.into()],
                ..Default::default()
            };
            assert_eq!(
                search_args(&typed),
                Ok(["find", "--json", "--type", alone].map(String::from).to_vec())
            );
        }
        assert_eq!(
            search_args(&SearchFilters::default()),
            Err("Escribe al menos 2 letras o elige algún filtro para buscar en toda la cuenta.".into())
        );
        assert_eq!(
            search_args(&plain("a")),
            Err("Escribe al menos 2 letras para buscar en toda la cuenta.".into())
        );
        // Bad sizes, dates, kinds and orders are said in Spanish before the CLI.
        let bad = |filters: SearchFilters| search_args(&filters).unwrap_err();
        assert!(bad(SearchFilters { query: "a".into(), min_size: Some("big".into()), ..Default::default() }).contains("«big» no es válido"));
        assert!(bad(SearchFilters { query: "a".into(), after: Some("2024-13".into()), ..Default::default() }).contains("«2024-13» no es válida"));
        assert!(bad(SearchFilters { query: "a".into(), types: vec!["zip".into()], ..Default::default() }).contains("«zip»"));
        assert!(bad(SearchFilters { query: "a".into(), sort: Some("owner".into()), ..Default::default() }).contains("«owner»"));
        // `find 2024`: a folder and a file, wherever they are.
        let found = FindOutput::from_envelope(cli2_envelope("find.json"));
        assert_eq!(found.folders.len(), 1);
        assert_eq!(
            (
                found.folders[0].id,
                found.folders[0].name.as_str(),
                found.folders[0].path.as_str()
            ),
            (3, "2024", "/Fotos/2024")
        );
        let result = search_result(found, &SearchFilters::default());
        assert_eq!(result.files[0].folder_path, "/Documentos");
        assert_eq!(result.files[0].file.normal_id, Some(105));
        let front = serde_json::to_value(&result).unwrap();
        assert_eq!(
            front["folders"][0],
            serde_json::json!({"id":3,"name":"2024","path":"/Fotos/2024"})
        );
        // `find ""`, as the folder limit counts them: every folder; the
        // app's hidden ones are left out of a search, and a file stored in
        // parts is one there.
        let all = FindOutput::from_envelope(cli2_envelope("find-all.json"));
        assert_eq!((all.folders.len(), all.files.len()), (6, 13));
        let existing: HashSet<String> = all.folders.iter().map(|f| path_key(&f.path)).collect();
        assert!(existing.contains(&path_key("/Música")));
        let result = search_result(all, &SearchFilters::default());
        assert_eq!(result.folders.len(), 4);
        assert!(
            result
                .files
                .iter()
                .any(|f| f.file.name == "vacaciones.mov" && f.file.cli_split)
        );
        assert!(
            !result
                .files
                .iter()
                .any(|f| f.file.name.starts_with("o2app-library"))
        );
        let none = search_result(
            FindOutput::from_envelope(cli2_envelope("find-none.json")),
            &SearchFilters::default(),
        );
        assert!(none.folders.is_empty() && none.files.is_empty());
    }

    #[test]
    fn a_search_takes_a_file_in_parts_for_the_whole_file_it_is() {
        const MB: u64 = 1024 * 1024;
        let file = |id: u64, name: &str, size: u64, date: Option<&str>| RemoteFile {
            id,
            name: name.into(),
            size: Some(size),
            date: date.map(Into::into),
            added: date.map(Into::into),
            path: Some(format!("/Viajes/{name}")),
        };
        let search = |filters: SearchFilters| -> Vec<String> {
            search_args(&filters).expect("filters `find` takes");
            let found = FindOutput {
                folders: Vec::new(),
                files: vec![
                    // 9 GB in parts, the last of 1 GB.
                    file(1, "clip.mp4.001", 4000 * MB, Some("2024-06-02T10:00:00Z")),
                    file(2, "clip.mp4.002", 4000 * MB, Some("2024-06-02T10:00:00Z")),
                    file(3, "clip.mp4.003", 1000 * MB, Some("2024-06-02T10:00:00Z")),
                    file(4, "corto.mp4", 50 * MB, Some("2024-06-03T10:00:00Z")),
                    file(5, "Bruto.mov", 4096 * MB, None),
                    file(6, "copia.zip", 2000 * MB, Some("2024-06-01T10:00:00Z")),
                ],
            };
            let result = search_result(found, &filters);
            result.files.into_iter().map(|found| found.file.name).collect()
        };
        let sized = |types: &[&str], min: Option<&str>, max: Option<&str>| SearchFilters {
            types: types.iter().map(|t| t.to_string()).collect(),
            min_size: min.map(Into::into),
            max_size: max.map(Into::into),
            ..Default::default()
        };
        // The whole file's size: over 4 GB, though none of its parts is;
        // and not among the small ones for its last part.
        assert_eq!(search(sized(&[], Some("5G"), None)), ["clip.mp4"]);
        assert_eq!(search(sized(&[], None, Some("1G"))), ["corto.mp4"]);
        assert_eq!(search(sized(&[], Some("2000M"), Some("4G"))), ["Bruto.mov", "copia.zip"]);
        // A video, not the documents its parts are.
        assert_eq!(search(sized(&["video"], None, None)), ["Bruto.mov", "clip.mp4", "corto.mp4"]);
        assert_eq!(search(sized(&["Video"], Some("1G"), None)), ["Bruto.mov", "clip.mp4"]);
        assert_eq!(search(sized(&["document"], None, None)), ["copia.zip"]);
        assert!(search(sized(&["music", "photo"], None, None)).is_empty());
        // In the order asked for; one with no date, last either way.
        let sorted = |sort: &str, reverse: bool| {
            search(SearchFilters {
                query: "o".into(),
                types: vec!["video".into(), "document".into()],
                sort: Some(sort.into()),
                reverse,
                ..Default::default()
            })
        };
        assert_eq!(sorted("size", true), ["clip.mp4", "Bruto.mov", "copia.zip", "corto.mp4"]);
        assert_eq!(sorted("size", false), ["corto.mp4", "copia.zip", "Bruto.mov", "clip.mp4"]);
        assert_eq!(sorted("date", true), ["corto.mp4", "clip.mp4", "copia.zip", "Bruto.mov"]);
        assert_eq!(sorted("added", false), ["copia.zip", "clip.mp4", "corto.mp4", "Bruto.mov"]);
        assert_eq!(sorted("name", true), ["corto.mp4", "copia.zip", "clip.mp4", "Bruto.mov"]);
    }

    #[test]
    fn a_search_leaves_out_the_last_of_the_order_asked_for() {
        let files = (0..SEARCH_LIMIT as u64 + 5)
            .map(|id| RemoteFile {
                id,
                name: format!("{id:05}.bin"),
                size: Some(id),
                date: None,
                added: None,
                path: Some(format!("/{id:05}.bin")),
            })
            .collect();
        let found = FindOutput { folders: Vec::new(), files };
        let largest = SearchFilters {
            sort: Some("size".into()),
            reverse: true,
            ..Default::default()
        };
        let result = search_result(found, &largest);
        assert!(result.truncated);
        assert_eq!(result.files.len(), SEARCH_LIMIT);
        assert_eq!(result.files[0].file.size, SEARCH_LIMIT as u64 + 4);
    }

    #[test]
    fn reads_links_as_cli_2_2_gives_them() {
        // `share`: a folder's link can be removed from the app; one to a
        // file (or a file in parts, by its path) is only shown.
        let folder = shared_link(cli2_envelope("share-folder.json")).unwrap();
        assert_eq!(
            folder,
            SharedLink {
                id: 1001,
                url: "https://cloud.o2online.es/share/fixture-folder-1001".into(),
                path: Some("/Fotos/2024".into()),
                folder: true,
            }
        );
        let file = shared_link(cli2_envelope("share-file.json")).unwrap();
        assert_eq!((file.id, file.folder), (1002, false));
        let parts = shared_link(cli2_envelope("share-parts.json")).unwrap();
        assert_eq!(parts.path.as_deref(), Some("/Fotos/vacaciones.mov"));
        assert!(!parts.folder);
        let front = serde_json::to_value(&folder).unwrap();
        assert_eq!(
            front,
            serde_json::json!({"id":1001,"url":"https://cloud.o2online.es/share/fixture-folder-1001","path":"/Fotos/2024","folder":true})
        );
        let none = crate::cli_schema::parse_envelope(
            r#"{"schema":2,"command":"share","run":"r","items":[],"summary":{}}"#,
        )
        .unwrap();
        assert!(shared_link(none).is_err());

        // `shares`: the folders' links and (2.2) the ones to files.
        let links = listed_links(cli2_envelope("shares.json"));
        assert_eq!(
            links,
            [
                ListedLink {
                    id: 401,
                    url: "https://cloud.o2online.es/share/fixture-folder-401".into(),
                    folder: true,
                    name: Some("Fotos".into()),
                    uses: Some(3),
                    folderid: Some(2),
                    path: Some("/Fotos".into()),
                    count: None,
                    created: None,
                    thumbnail: None,
                    parts: false,
                },
                ListedLink {
                    id: 402,
                    url: "https://cloud.o2online.es/share/fixture-files-402".into(),
                    folder: false,
                    name: Some("a.jpg".into()),
                    uses: None,
                    folderid: None,
                    path: None,
                    count: Some(1),
                    created: Some("2026-11-30T08:15:00Z".into()),
                    thumbnail: Some(
                        "https://cloud.o2online.es/sapi/download/picture?action=get&k=thumb-101-s"
                            .into()
                    ),
                    parts: false,
                },
                // A file in parts (`share-parts.json` made it): by its
                // name, not its first part's.
                ListedLink {
                    id: 403,
                    url: "https://cloud.o2online.es/share/fixture-files-403".into(),
                    folder: false,
                    name: Some("vacaciones.mov".into()),
                    uses: None,
                    folderid: None,
                    path: None,
                    count: Some(2),
                    created: Some("2026-12-01T09:00:00Z".into()),
                    thumbnail: None,
                    parts: true,
                },
            ]
        );
        let front = serde_json::to_value(&links[1]).unwrap();
        assert_eq!(
            front,
            serde_json::json!({
                "id": 402,
                "url": "https://cloud.o2online.es/share/fixture-files-402",
                "folder": false,
                "name": "a.jpg",
                "uses": null,
                "folderid": null,
                "path": null,
                "count": 1,
                "created": "2026-11-30T08:15:00Z",
                "thumbnail": "https://cloud.o2online.es/sapi/download/picture?action=get&k=thumb-101-s",
                "parts": false,
            })
        );
        assert!(listed_links(cli2_envelope("shares-empty.json")).is_empty());

        // A `.001` alone, or the first of files that aren't its parts, is
        // what it says; a picture from elsewhere doesn't reach the page.
        let raw = |name: &str, count: u64, thumbnail: &str| {
            crate::cli_schema::parse_envelope::<LinkItem, serde_json::Value>(&format!(
                r#"{{"schema":2,"command":"shares","run":"r","items":[{{"kind":"link","ids":[9],"url":"https://cloud.o2online.es/share/x","target_kind":"file","count":{count},"name":"{name}","thumbnail":"{thumbnail}"}}],"summary":{{}}}}"#
            ))
            .unwrap()
        };
        let one = &listed_links(raw("notas.001", 1, "https://evil.example/t.jpg"))[0];
        assert_eq!(
            (one.name.as_deref(), one.parts, one.thumbnail.as_deref()),
            (Some("notas.001"), false, None)
        );
        let second = &listed_links(raw("notas.002", 3, "http://cloud.o2online.es/t.jpg"))[0];
        assert_eq!(
            (
                second.name.as_deref(),
                second.parts,
                second.thumbnail.as_deref()
            ),
            (Some("notas.002"), false, None)
        );
        let own = &listed_links(raw("serie.mkv.001", 3, "https://micloud.movistar.es/t.jpg"))[0];
        assert_eq!((own.name.as_deref(), own.parts), (Some("serie.mkv"), true));
        assert_eq!(
            own.thumbnail.as_deref(),
            Some("https://micloud.movistar.es/t.jpg")
        );

        // `unshare`: done, or the CLI's words for a link that isn't there.
        let removed: Envelope<Item, serde_json::Value> = cli2_envelope("unshare-folder-link.json");
        assert_eq!(
            action_ok(removed).unwrap().items[0].action,
            Some(Action::Unshared)
        );
        let gone: Envelope<Item, serde_json::Value> = cli2_envelope("unshare-not-found.json");
        let err = explain_organize_error(&action_ok(gone).unwrap_err());
        assert!(err.starts_with("Not found: '999'"), "{err}");
    }

    #[tokio::test]
    async fn changes_the_account_the_window_shows() {
        // The session became Movistar Cloud's while the window showed O2
        // Cloud's: refused, nothing run, in the words the app has for it.
        let ran = std::cell::Cell::new(false);
        let refused = for_service_of(Service::O2, Some(Service::Movistar), async {
            ran.set(true);
            Ok(())
        })
        .await;
        assert_eq!(refused, Err(OTHER_SERVICE_NOW.to_string()));
        assert!(!ran.get());
        // The window's service, every CLI run in it saying `--service`, also
        // before any `status`.
        for session in [Some(Service::Movistar), None] {
            let seen =
                for_service_of(Service::Movistar, session, async { Ok(cli::run_service()) }).await;
            assert_eq!(seen, Ok(Some(Service::Movistar)));
        }
        // The CLI refusing a session that became the other's meanwhile
        // (`CliError::other_service`): said the same way.
        let refused = for_service_of(Service::O2, Some(Service::O2), async {
            cli::note_other_service();
            Err::<(), _>(SESSION_EXPIRED.to_string())
        })
        .await;
        assert_eq!(refused, Err(OTHER_SERVICE_NOW.to_string()));
    }

    #[tokio::test]
    async fn sends_only_a_link_shares_lists_of_the_kind_shown() {
        let listed = || Ok(listed_links(cli2_envelope("shares.json")));
        // Listed, of that kind (or of either, not known): sent, as what it is.
        assert_eq!(link_to_unshare(listed(), 401, Some(true)), Ok(true));
        assert_eq!(link_to_unshare(listed(), 402, Some(false)), Ok(false));
        assert_eq!(link_to_unshare(listed(), 402, None), Ok(false));
        // A link to files 401 that went: gone, though the folder link 401
        // is listed (`unshare link:401` would remove that one instead).
        assert_eq!(
            link_to_unshare(listed(), 401, Some(false)),
            Err(LINK_GONE.to_string())
        );
        assert_eq!(
            link_to_unshare(listed(), 402, Some(true)),
            Err(LINK_GONE.to_string())
        );
        assert_eq!(
            link_to_unshare(listed(), 999, None),
            Err(LINK_GONE.to_string())
        );
        // `shares` failed (O2's list of links to files): a folder's link is
        // sent all the same, `unshared` checking it; a link to files isn't.
        let failed = || Err("O2 no ha podido listar los enlaces a archivos.".to_string());
        assert_eq!(link_to_unshare(failed(), 401, Some(true)), Ok(true));
        assert_eq!(
            link_to_unshare(failed(), 402, Some(false)),
            failed().map(|_: Vec<ListedLink>| false)
        );
        assert!(link_to_unshare(failed(), 402, None).is_err());
        // Within the window's service, as `unshare_link` asks: the folder's
        // link is sent there too, and nothing while the session is in the
        // way (another service's is said there as an ended one).
        let (_, other_service) = cli::for_service(Service::O2, async {
            assert_eq!(link_to_unshare(failed(), 401, Some(true)), Ok(true));
            for session in [
                SESSION_EXPIRED.to_string(),
                OTHER_SERVICE_NOW.to_string(),
                crate::cli_schema::CliError {
                    code: "config".into(),
                    message: "the session is kept in the system's keychain, but the keychain \
                              refused it"
                        .into(),
                    ..Default::default()
                }
                .message_for_app(),
            ] {
                assert_eq!(
                    link_to_unshare(Err(session.clone()), 401, Some(true)),
                    Err(session)
                );
            }
        })
        .await;
        // None of it took the session for another service's: the work would
        // end as that, after the link was removed.
        assert!(!other_service);
    }

    #[test]
    fn removes_only_the_link_asked_for() {
        // By the link's typed ID (CLI 2.5.0): only ever a link, never the
        // folder of that ID; what `shares` lists is checked first
        // (`link_to_unshare`).
        assert_eq!(unshare_args(402), ["unshare", "link:402", "--json"]);

        // Done: that link, of that kind (or of either, unknown).
        assert_eq!(
            unshared(cli2_envelope("unshare-link-folder.json"), 401, Some(true)),
            Ok(())
        );
        assert_eq!(
            unshared(cli2_envelope("unshare-link-files.json"), 402, Some(false)),
            Ok(())
        );
        assert_eq!(
            unshared(cli2_envelope("unshare-link-files.json"), 402, None),
            Ok(())
        );
        // Beside the shared folder 402 (its link 404): only the link went.
        assert_eq!(
            unshared(
                cli2_envelope("unshare-link-beside-folder-id.json"),
                402,
                Some(false)
            ),
            Ok(())
        );
        // Gone meanwhile: not found, said as the front knows it (it drops
        // the row); the folder 402's link stays (2.3.0 removed it).
        assert_eq!(
            unshared(cli2_envelope("unshare-link-gone.json"), 402, Some(false)),
            Err(LINK_GONE.to_string())
        );
        // A folder link and a link to files with that ID: refused, nothing
        // removed, in the app's words with the CLI's below.
        let both = unshared(cli2_envelope("unshare-link-both.json"), 401, Some(true)).unwrap_err();
        assert!(
            both.starts_with(
                "Ese número es el de un enlace a archivos y también el de un enlace a una \
                 carpeta"
            ),
            "{both}"
        );
        assert!(both.contains("desde la web de O2.\n"), "{both}");
        assert!(
            both.ends_with("remove it from the O2 Cloud website"),
            "{both}"
        );
        // The link of the other kind with that ID, if the one shown went:
        // not the one asked for, and said what it was.
        let other =
            unshared(cli2_envelope("unshare-link-folder.json"), 401, Some(false)).unwrap_err();
        assert!(
            other.starts_with(
                "Ese enlace ya no existía, y el CLI ha quitado en su lugar el enlace 401, a una \
                 carpeta"
            ),
            "{other}"
        );
        // What a plain ID did with 2.3.0 (`unshare 402` once that link was
        // gone: the shared folder 402's link instead) would be said too.
        let instead = unshared(
            cli2_envelope("unshare-gone-link-folder-id.json"),
            402,
            Some(false),
        )
        .unwrap_err();
        assert!(
            instead.starts_with(
                "Ese enlace ya no existía, y el CLI ha quitado en su lugar el enlace de la \
                 carpeta «/Compartida»"
            ),
            "{instead}"
        );
        // Nothing said: not taken for done.
        let none = crate::cli_schema::parse_envelope(
            r#"{"schema":2,"command":"unshare","run":"r","items":[],"summary":{}}"#,
        )
        .unwrap();
        assert!(unshared(none, 401, Some(true)).is_err());
    }

    #[test]
    fn reads_what_actions_did_as_cli_2_2_says_it() {
        let action = |name: &str| action_ok::<Item, serde_json::Value>(cli2_envelope(name));
        // Done, or already so (`skipped`): both fine.
        for done in [
            "rm.json",
            "rm-folder.json",
            "rm-parts.json",
            "mv.json",
            "mv-same.json",
            "mv-folder.json",
            "mv-to-root.json",
            "rename.json",
            "rename-same.json",
            "rename-folder.json",
            "rename-parts.json",
            "cp.json",
            "cp-same-folder.json",
            "cp-parts.json",
            "debug-report.json",
            "logout.json",
        ] {
            assert!(action(done).is_ok(), "{done}");
        }
        let same = action("rename-same.json").unwrap();
        assert_eq!(same.items[0].action, Some(Action::Skipped));
        // A file in parts, by its path: one item with every part's ID.
        assert_eq!(action("rm-parts.json").unwrap().items[0].ids, [106, 107]);

        // `rm` of one target that isn't there: the run's error (exit 3).
        let err = action("rm-not-found.json").unwrap_err();
        assert!(
            err.starts_with("Not found: '/Fotos/no-existe.jpg'"),
            "{err}"
        );
        // Some failing (exit 6): an error too, as the app deletes one by one.
        let partly: Envelope<Item, serde_json::Value> = cli2_envelope("rm-partial.json");
        assert_eq!(partly.items[1].kind, None);
        assert_eq!(partly.items[1].action, Some(Action::Failed));
        assert_eq!(
            action_ok(partly).unwrap_err(),
            "1 of 2 could not be deleted"
        );
        // A copy where its name is taken (exit 5), said in Spanish.
        let err = explain_organize_error(&action("cp-conflict.json").unwrap_err());
        assert!(
            err.starts_with("Ya hay un archivo con ese nombre allí.\n"),
            "{err}"
        );
        // O2's folder limit, from `mkdir -p`.
        let err = explain_folder_limit(&action("mkdir-folder-limit.json").unwrap_err());
        assert!(err.starts_with("O2 no deja crear más carpetas"), "{err}");
        let made = action("mkdir.json")
            .and_then(MkdirOutput::from_envelope)
            .unwrap();
        assert_eq!((made.id, made.created), (1002, true));
        // An ended session is the app's; it isn't explained further.
        let err = action("error-session-expired.json").unwrap_err();
        assert_eq!(explain_organize_error(&err), SESSION_EXPIRED);
        assert_eq!(explain_folder_limit(&err), SESSION_EXPIRED);
        // O2's code, when the CLI's words don't carry it, for the
        // explanations to find.
        let bare = CliError {
            code: "api_error".into(),
            message: "API error: Update folder failed".into(),
            sapi_code: Some("FOL-1036".into()),
            ..CliError::default()
        };
        assert!(explain_organize_error(&cli_error_text(&bare)).starts_with("O2 no hace esto"));
        // Told apart by its code, as `move_entries` does to move a folder
        // in parts.
        assert!(crate::move_parts::too_many_items(&bare));
        assert!(!crate::move_parts::too_many_items(&CliError {
            message: "API error: Update folder failed (FOL-1036)".into(),
            ..CliError::default()
        }));
        let said = CliError {
            message: "Create folder failed (FOL-1035)".into(),
            sapi_code: Some("FOL-1035".into()),
            ..CliError::default()
        };
        assert_eq!(cli_error_text(&said), "Create folder failed (FOL-1035)");
    }

    fn area(x: f64, y: f64, width: f64, height: f64) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    /// The login window opens over the app window, wherever that is: on a
    /// screen left of the main one (negative x) too, not in the middle of
    /// the main screen, where a child of a window on another screen isn't
    /// drawn.
    #[test]
    fn the_login_window_opens_over_the_app_window() {
        let laptop = area(-1710.0, 0.0, 1710.0, 1107.0);
        let app = area(-1405.0, 366.0, 1100.0, 720.0);
        assert_eq!(centred_over(app, Some(laptop), LOGIN_SIZE), (-1095.0, 376.0));
        let main_screen = area(0.0, 0.0, 3440.0, 1440.0);
        let app = area(1722.0, 31.0, 1100.0, 720.0);
        assert_eq!(centred_over(app, Some(main_screen), LOGIN_SIZE), (2032.0, 41.0));
        // Not knowing the screen: just centred.
        assert_eq!(centred_over(app, None, LOGIN_SIZE), (2032.0, 41.0));
    }

    /// It stays on the app window's screen: an app window half off it, or
    /// smaller than the login window near an edge, leaves it inside.
    #[test]
    fn the_login_window_stays_on_the_app_windows_screen() {
        let screen = area(0.0, 25.0, 1440.0, 875.0);
        // Pushed down past the bottom and right past the edge.
        let low = area(1200.0, 700.0, 500.0, 300.0);
        assert_eq!(centred_over(low, Some(screen), LOGIN_SIZE), (960.0, 200.0));
        // Above the top: down to the screen's top.
        let high = area(100.0, -400.0, 600.0, 400.0);
        assert_eq!(centred_over(high, Some(screen), LOGIN_SIZE), (160.0, 25.0));
        // A screen shorter than the window: its top.
        let short = area(0.0, 0.0, 800.0, 600.0);
        assert_eq!(centred_over(short, Some(short), LOGIN_SIZE), (160.0, 0.0));
    }

    const FOLDER_CYCLE_ERROR: &str =
        "API error: Update folder failed: Cycling redundancy using the give parent id (FOL-1010)";

    #[test]
    fn explains_the_folder_cycle_error_of_o2() {
        let said = explain_organize_error(FOLDER_CYCLE_ERROR);
        assert!(
            said.starts_with(
                "O2 no deja mover esta carpeta ahí: cree que el destino está dentro de ella \
                 (FOL-1010), aunque no es así."
            ),
            "{said}"
        );
        assert!(said.contains("su web falla igual"), "{said}");
        assert!(said.contains("mover el contenido de la carpeta a una carpeta nueva"), "{said}");
        assert!(said.contains("No borres la carpeta hasta que O2 lo arregle"), "{said}");
        // The CLI's words stay below.
        assert!(said.ends_with(&format!("\n{FOLDER_CYCLE_ERROR}")), "{said}");
        assert_eq!(
            named_error(Some("Archivo 2019"), said.clone()),
            format!("«Archivo 2019»: {said}")
        );
    }

    #[test]
    fn the_folder_cycle_error_is_never_moved_in_parts() {
        let envelope: Envelope<Item, serde_json::Value> = cli2_envelope("mv-folder-cycle.json");
        let error = envelope.error.as_ref().expect("an error");
        assert_eq!(error.code, "api_error");
        assert_eq!(error.sapi_code.as_deref(), Some("FOL-1010"));
        // An error, said in Spanish: never `Ok(false)`, the move in parts.
        let said = folder_move_outcome(envelope.error.as_ref()).unwrap_err();
        assert!(said.starts_with("O2 no deja mover esta carpeta ahí"), "{said}");
        // Neither when only the code says it, nor when only the words do.
        let bare = CliError {
            code: "api_error".into(),
            message: "API error: Update folder failed".into(),
            sapi_code: Some("FOL-1010".into()),
            ..CliError::default()
        };
        assert!(folder_move_outcome(Some(&bare)).is_err());
        let words = CliError {
            message: FOLDER_CYCLE_ERROR.into(),
            ..CliError::default()
        };
        assert!(folder_move_outcome(Some(&words)).is_err());
        // FOL-1036 still goes in parts; nothing at all is a move.
        let big = CliError {
            sapi_code: Some("FOL-1036".into()),
            ..CliError::default()
        };
        assert_eq!(folder_move_outcome(Some(&big)), Ok(false));
        assert_eq!(folder_move_outcome(None), Ok(true));
    }

    #[tokio::test]
    async fn moving_folders_goes_on_after_one_fails_and_names_it() {
        let folders = vec![
            (1, Some("Viajes".to_string())),
            (2, Some("Archivo 2019".to_string())),
            (3, Some("Fotos antiguas".to_string())),
            (4, None),
        ];
        let mut tried = Vec::new();
        let done = move_folders_each(folders, |id| {
            tried.push(id);
            async move {
                match id {
                    2 => Err(explain_organize_error(FOLDER_CYCLE_ERROR)),
                    3 => Ok(false),
                    4 => Err("sin nombre".to_string()),
                    _ => Ok(true),
                }
            }
        })
        .await;
        assert_eq!(tried, [1, 2, 3, 4]);
        assert_eq!(done.moved, [1]);
        assert_eq!(done.too_big, [3]);
        assert_eq!(done.failed.len(), 2);
        assert!(
            done.failed[0].starts_with("«Archivo 2019»: O2 no deja mover esta carpeta ahí"),
            "{}",
            done.failed[0]
        );
        assert_eq!(done.failed[1], "sin nombre");
    }

    #[test]
    fn plays_videos_only_from_the_sessions_service() {
        let fixture: Envelope<MediaItem, serde_json::Value> = cli2_envelope("media-videos.json");
        assert_eq!(
            video_links_of(fixture.items, Service::O2),
            [VideoLink {
                id: 104,
                url: "https://cloud.o2online.es/sapi/download/video?action=get&k=dl-104".into(),
            }]
        );
        // The same link with a session of Movistar Cloud: the other
        // account's, not played.
        let fixture: Envelope<MediaItem, serde_json::Value> = cli2_envelope("media-videos.json");
        assert!(video_links_of(fixture.items, Service::Movistar).is_empty());

        let videos = |urls: &[(Option<u64>, &str)]| -> Vec<MediaItem> {
            urls.iter()
                .map(|(id, url)| {
                    serde_json::from_value(serde_json::json!({
                        "kind": "file",
                        "ids": id.map_or(vec![], |id| vec![id]),
                        "name": "v.mp4",
                        "url": url,
                    }))
                    .unwrap()
                })
                .collect()
        };
        let links = video_links_of(
            videos(&[
                (
                    Some(1),
                    "https://micloud.movistar.es/sapi/download/video?k=1",
                ),
                (Some(2), "https://cloud.o2online.es/sapi/download/video?k=2"),
                (
                    Some(3),
                    "http://micloud.movistar.es/sapi/download/video?k=3",
                ),
                (Some(4), "https://micloud.movistar.es.example.com/video?k=4"),
                (
                    Some(5),
                    "https://evil.example/https://micloud.movistar.es/v",
                ),
                (None, "https://micloud.movistar.es/sapi/download/video?k=6"),
            ]),
            Service::Movistar,
        );
        assert_eq!(
            links,
            [VideoLink {
                id: 1,
                url: "https://micloud.movistar.es/sapi/download/video?k=1".into(),
            }]
        );
        // Without a link (O2 still processing it): none.
        let none: Vec<MediaItem> =
            vec![serde_json::from_value(serde_json::json!({"kind": "file", "ids": [7]})).unwrap()];
        assert!(video_links_of(none, Service::O2).is_empty());
    }

    #[test]
    fn sends_files_to_the_trash_in_batches() {
        let sizes = |n: u64| -> Vec<usize> {
            rm_batches(&(1..=n).collect::<Vec<_>>())
                .iter()
                .map(Vec::len)
                .collect()
        };
        // Side by side while each stays within RM_BATCH, as the one-file
        // `rm`s did; then RM_BATCH each.
        assert_eq!(sizes(0), Vec::<usize>::new());
        assert_eq!(sizes(1), [1]);
        assert_eq!(sizes(4), [2, 2]);
        assert_eq!(sizes(30), [10, 10, 10]);
        assert_eq!(sizes(600), [200, 200, 200]);
        assert_eq!(sizes(601), [200, 200, 200, 1]);
        // In order: a file's parts stay together.
        assert_eq!(rm_batches(&[7, 8, 9, 10]), [vec![7, 8], vec![9, 10]]);
        // Files only, by their typed IDs (CLI 2.5.0): never a folder of
        // one of their IDs, which a plain number is first; and never `-r`.
        assert_eq!(
            rm_args(&[101, 102]),
            ["rm", "file:101", "file:102", "--json"]
        );
    }

    #[test]
    fn says_which_files_an_rm_left() {
        let read = |name: &str, batch: &[u64]| rm_left(batch, Ok(cli2_envelope(name)));
        // All went.
        assert_eq!(read("rm-batch.json", &[101, 102, 103]), RmLeft::default());
        // One not there (exit 6): only that one, with the CLI's words.
        let partly = read("rm-batch-partial.json", &[105, 100, 112]);
        assert_eq!(partly.failed, [100]);
        assert_eq!(
            partly.errors,
            ["Not found: '100'. Use a numeric ID, a folder path, or a file path."]
        );
        assert!(!partly.session_ended);
        // The session ending after the first (exit 4): the rest didn't go,
        // and the session is said once.
        let ended = read("rm-batch-session-expired.json", &[101, 102, 103]);
        assert_eq!(
            ended,
            RmLeft {
                failed: vec![102, 103],
                errors: vec![SESSION_EXPIRED.into()],
                session_ended: true,
                taken_instead: Vec::new(),
            }
        );
        // Nothing to read: the whole batch, with the CLI's words.
        let lost = rm_left(&[1, 2], Err("boom".into()));
        assert_eq!(
            (lost.failed, lost.errors),
            (vec![1, 2], vec!["boom".to_string()])
        );
        assert!(rm_left(&[1], Err(SESSION_EXPIRED.into())).session_ended);
        // An ID it didn't mention, though it said nothing failed: not taken
        // for gone.
        let silent = rm_left(&[101, 999], Ok(cli2_envelope("rm.json")));
        assert_eq!(silent.failed, [101, 999]);
        assert_eq!(silent.errors.len(), 1);

        // CLI 2.5.0, by typed IDs: the file 150 beside an empty folder 150
        // goes, and the folder stays; one not there is named `file:100`.
        assert_eq!(
            read("rm-file-ids.json", &[101, 150]),
            RmLeft::default()
        );
        let partly = read("rm-file-ids-partial.json", &[105, 100]);
        assert_eq!(partly.failed, [100]);
        assert_eq!(
            partly.errors,
            ["Not found: there is no file with the ID 100"]
        );
        assert!(partly.taken_instead.is_empty());
    }

    /// What `rm file:<id>… --json` prints, as `rm-file-ids*.json`: each ID
    /// deleted, but those in `missing` (not found, exit 6); an ended
    /// session (exit 4) before any if `expired`.
    fn rm_output(ids: &[u64], missing: &[u64], expired: bool) -> RmRun {
        let mut out = serde_json::json!({"schema": 2, "command": "rm", "run": "r", "items": [], "summary": {}});
        if expired {
            out["error"] = serde_json::json!({"code": "session_expired", "message": "Session expired", "exit_code": 4});
        } else {
            for id in ids {
                out["items"].as_array_mut().unwrap().push(if missing.contains(id) {
                    serde_json::json!({"kind": null, "action": "failed", "target": format!("file:{id}"),
                        "error": {"code": "not_found", "message": format!("Not found: there is no file with the ID {id}")}})
                } else {
                    serde_json::json!({"kind": "file", "action": "deleted", "ids": [id]})
                });
            }
            if ids.iter().any(|id| missing.contains(id)) {
                out["error"] = serde_json::json!({"code": "partial_failure", "message": "some", "exit_code": 6});
            }
        }
        crate::cli_schema::parse_envelope(&out.to_string())
    }

    /// The `rm` runs a fake O2 got, in order, each as its arguments.
    type Runs = Arc<std::sync::Mutex<Vec<String>>>;

    /// An `rm` for `delete_files`, of a fake O2, and the runs it got.
    /// `answer` gives each run's output, from its IDs and its number.
    fn fake_rm(
        answer: fn(&[u64], usize) -> RmRun,
    ) -> (
        Runs,
        impl Fn(Vec<String>) -> std::future::Ready<RmRun> + Clone + Send + 'static,
    ) {
        let runs = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = runs.clone();
        let rm = move |args: Vec<String>| {
            // Every file by its typed ID: a plain number would be a folder's.
            assert!(
                args[1..args.len() - 1].iter().all(|a| a.starts_with("file:")),
                "{args:?}"
            );
            let ids: Vec<u64> = args
                .iter()
                .filter_map(|a| a.strip_prefix("file:")?.parse().ok())
                .collect();
            let number = {
                let mut runs = seen.lock().unwrap();
                runs.push(args.join(" "));
                runs.len()
            };
            std::future::ready(answer(&ids, number))
        };
        (runs, rm)
    }

    fn to_delete(ids: &[u64], manifest_id: Option<u64>) -> FileToDelete {
        FileToDelete {
            ids: ids.to_vec(),
            manifest_id,
        }
    }

    #[tokio::test]
    async fn trashes_the_manifests_after_all_their_parts() {
        // Two files in the app's parts and a whole one; part 5 isn't there.
        let files = [
            to_delete(&[1, 2], Some(3)),
            to_delete(&[4], None),
            to_delete(&[5, 6], Some(7)),
        ];
        let (runs, rm) = fake_rm(|ids, _| rm_output(ids, &[5], false));
        let mut errors = Vec::new();
        let done = delete_files(&files, rm, &mut errors).await;
        // The parts in batches, side by side; then the manifest of the file
        // all of whose parts went: the other file stays listed, whole.
        let mut runs = runs.lock().unwrap().clone();
        let last = runs.pop().unwrap();
        runs.sort();
        assert_eq!(
            runs,
            [
                "rm file:1 file:2 --json",
                "rm file:4 file:5 --json",
                "rm file:6 --json"
            ]
        );
        assert_eq!(last, "rm file:3 --json");
        assert_eq!(done.failed, HashSet::from([5]));
        assert!(!done.session_ended);
        assert_eq!(errors, ["Not found: there is no file with the ID 5"]);
    }

    #[tokio::test]
    async fn stops_trashing_when_the_session_ends() {
        // 700 parts: four batches, three at a time; the session ends with
        // the first run.
        let ids: Vec<u64> = (1..=700).collect();
        let files = [to_delete(&ids, Some(701))];
        let (runs, rm) = fake_rm(|ids, _| rm_output(ids, &[], true));
        let mut errors = Vec::new();
        let done = delete_files(&files, rm, &mut errors).await;
        // The three running end the same way; the fourth and the manifest
        // never start.
        assert_eq!(runs.lock().unwrap().len(), 3);
        assert!(done.session_ended);
        assert_eq!(done.failed.len(), 700);
        // Said once.
        assert_eq!(errors, [SESSION_EXPIRED]);
    }

    #[tokio::test]
    async fn an_ended_session_is_said_though_every_file_sent_went() {
        // The session ends after the last file of each run (exit 4, as
        // `rm-batch-session-expired.json` with nothing left to go): the
        // manifest isn't tried, nor would the folders be, so it is said.
        let files = [to_delete(&[1, 2], Some(3))];
        let (runs, rm) = fake_rm(|ids, _| {
            let mut run = rm_output(ids, &[], false)?;
            run.error = Some(CliError {
                code: "session_expired".into(),
                message: "Session expired".into(),
                exit_code: Some(4),
                ..Default::default()
            });
            Ok(run)
        });
        let mut errors = Vec::new();
        let done = delete_files(&files, rm, &mut errors).await;
        assert!(done.session_ended && done.failed.is_empty());
        let runs = runs.lock().unwrap().clone();
        assert!(!runs.iter().any(|run| run.contains("file:3")), "{runs:?}");
        assert_eq!(errors, [SESSION_EXPIRED]);
    }

    #[tokio::test]
    async fn a_delete_hears_the_cli_refuse_another_services_session() {
        // The window shows Movistar Cloud's account and the session is O2
        // Cloud's by now: the CLI refuses each run (`ls-other-service.json`).
        let files = [to_delete(&[1, 2], Some(3))];
        let (_, rm) = fake_rm(|_, _| {
            // Each run, on a task of its own, is for the work's service.
            assert_eq!(cli::run_service(), Some(Service::Movistar));
            Ok(cli2_envelope("ls-other-service.json"))
        });
        let mut errors = Vec::new();
        let (done, other_service) =
            cli::for_service(Service::Movistar, delete_files(&files, rm, &mut errors)).await;
        // Read where the work hears it: it ends as another service's
        // session, not as an ended one.
        assert!(other_service);
        assert!(done.session_ended);
        assert_eq!(errors, [SESSION_EXPIRED]);
    }

    #[tokio::test]
    async fn stops_trashing_folders_when_the_session_ends() {
        let asked = std::cell::RefCell::new(Vec::new());
        let rm = |id: u64| {
            asked.borrow_mut().push(id);
            std::future::ready(match id {
                1 => Ok(()),
                2 => Err("La carpeta 2 sigue donde estaba.".to_string()),
                _ => Err(SESSION_EXPIRED.to_string()),
            })
        };
        let mut errors = Vec::new();
        delete_folders(vec![1, 2, 3, 4], rm, &mut errors).await;
        // One that fails for its own reason doesn't stop the rest; the
        // session ending does, said once.
        assert_eq!(*asked.borrow(), [1, 2, 3]);
        assert_eq!(errors, ["La carpeta 2 sigue donde estaba.", SESSION_EXPIRED]);
    }

    #[tokio::test]
    async fn a_batch_that_dies_counts_as_failed() {
        let (_, rm) = fake_rm(|ids, _| {
            assert!(!ids.contains(&3), "boom");
            rm_output(ids, &[], false)
        });
        let mut errors = Vec::new();
        let done = rm_files(vec![1, 2, 3], rm, &mut errors).await;
        // Its file may still be there: its manifest would stay.
        assert_eq!(done.failed, HashSet::from([3]));
        assert!(errors[0].contains("panic"), "{errors:?}");
    }

    #[test]
    fn a_folder_trashed_by_a_files_id_leaves_the_file() {
        // CLI 2.3.0 took 150 for the empty folder of that ID, not the file.
        let left = rm_left(&[101, 150], Ok(cli2_envelope("rm-batch-folder-id.json")));
        assert_eq!(left.failed, [150]);
        assert!(!left.session_ended);
        assert_eq!(left.errors.len(), 1);
        assert!(
            left.errors[0]
                .starts_with("El archivo 150 sigue donde estaba: la carpeta «/Fotos/Vacía»"),
            "{:?}",
            left.errors
        );
        assert_eq!(left.taken_instead, left.errors);
    }

    /// `rm_output`, but the IDs of `folders` taken for empty folders of
    /// theirs, as `rm-batch-folder-id.json`.
    fn rm_output_taking_folders(ids: &[u64], folders: &[u64]) -> RmRun {
        let items: Vec<serde_json::Value> = ids
            .iter()
            .map(|id| {
                let kind = if folders.contains(id) {
                    "folder"
                } else {
                    "file"
                };
                serde_json::json!({"kind": kind, "action": "deleted", "ids": [id]})
            })
            .collect();
        let out = serde_json::json!({"schema": 2, "command": "rm", "run": "r", "items": items, "summary": {}});
        crate::cli_schema::parse_envelope(&out.to_string())
    }

    #[tokio::test]
    async fn sends_every_file_by_its_typed_id() {
        // A file in the app's parts, another, and two whole ones: some of
        // their IDs a folder's too, which `file:<id>` leaves alone (no
        // longer kept back, as 1.1 did with the folders it had listed).
        // Were the CLI to take one for a folder all the same (part 5), it
        // is said, and that file's manifest stays.
        let files = [
            to_delete(&[1, 2], Some(3)),
            to_delete(&[4, 5], Some(6)),
            to_delete(&[8], None),
            to_delete(&[9], None),
        ];
        let (runs, rm) = fake_rm(|ids, _| rm_output_taking_folders(ids, &[5]));
        let mut errors = Vec::new();
        let done = delete_files(&files, rm, &mut errors).await;
        let mut runs = runs.lock().unwrap().clone();
        let last = runs.pop().unwrap();
        runs.sort();
        assert_eq!(
            runs,
            [
                "rm file:1 file:2 --json",
                "rm file:4 file:5 --json",
                "rm file:8 file:9 --json"
            ]
        );
        assert_eq!(last, "rm file:3 --json");
        assert_eq!(done.failed, HashSet::from([5]));
        assert_eq!(errors.len(), 1);
        assert!(
            errors[0].starts_with("El archivo 5 sigue donde estaba: una carpeta"),
            "{errors:?}"
        );
    }

    #[tokio::test]
    async fn trashes_an_uploads_parts_by_their_typed_ids() {
        let (runs, rm) = fake_rm(|ids, _| rm_output_taking_folders(ids, &[12]));
        let done = trash_parts(&[10, 11, 12, 13], rm).await;
        assert_eq!(
            *runs.lock().unwrap(),
            ["rm file:10 file:11 file:12 file:13 --json"]
        );
        // All sent; 12 taken for a folder (a CLI not keeping to its type).
        assert_eq!(done.trashed, 3);
        assert_eq!(done.left.len(), 1);
        assert!(
            done.left[0].starts_with("El archivo 12 sigue"),
            "{:?}",
            done.left
        );
        // Said, and not for another go: it would be taken again.
        assert!(!done.pending);
    }

    #[tokio::test]
    async fn parts_an_rm_didnt_take_are_for_another_go() {
        // The session ends with the first of three batches: the others
        // aren't tried, and every part is still where it was.
        let ids: Vec<u64> = (1..=450).collect();
        let (runs, rm) = fake_rm(|ids, _| rm_output(ids, &[], true));
        let done = trash_parts(&ids, rm).await;
        assert_eq!(runs.lock().unwrap().len(), 1);
        assert_eq!((done.trashed, done.pending), (0, true));
        // One the service didn't take, the other gone.
        let (_, rm) = fake_rm(|ids, _| rm_output(ids, &[11], false));
        let done = trash_parts(&[10, 11], rm).await;
        assert_eq!((done.trashed, done.pending), (1, true));
        // All gone, or none to take: nothing left of them.
        let (_, rm) = fake_rm(|ids, _| rm_output(ids, &[], false));
        assert!(!trash_parts(&[10, 11], rm.clone()).await.pending);
        assert_eq!(trash_parts(&[], rm).await, PartsTrashed::default());
        // A folder that couldn't be listed is for another go too; one that
        // is no more took its parts with it.
        let listing = |name: &str| {
            cli2_envelope::<Item, serde_json::Value>(name)
                .into_result()
                .map(|_| ())
                .unwrap_err()
        };
        assert!(folder_gone(&listing("ls-folder-id-gone.json")));
        assert!(!folder_gone(&listing("error-not-found.json")));
        assert!(!folder_gone(SESSION_EXPIRED));
        assert!(PartsTrashed::pending().pending);
    }

    /// A removed job of `service`'s account that had sent `names` in parts.
    fn removed_job(id: &str, service: Service, names: &[&str]) -> crate::queue::Job {
        let spec = serde_json::from_str(
            r#"{"kind":"upload_path","path":"/disk/Videos","folder_id":7,"folder_path":"/F"}"#,
        )
        .unwrap();
        let mut job = crate::queue::Job::new(id.into(), spec, id.into(), 0, Some(service));
        job.partials = names
            .iter()
            .map(|name| crate::queue::PartialUpload {
                name: name.to_string(),
                folder_id: Some(7),
                folder_path: "/F/Videos".into(),
                before: vec![],
                size: 10,
            })
            .collect();
        job
    }

    #[tokio::test]
    async fn parts_that_cant_go_to_the_trash_yet_are_kept_for_another_go() {
        let jobs = [
            removed_job("o2", Service::O2, &["a.bin", "b.bin", "c.bin"]),
            removed_job("movistar", Service::Movistar, &["d.bin"]),
        ];
        let trashed = |trashed: usize| PartsTrashed {
            trashed,
            ..PartsTrashed::default()
        };
        // No session (O2 Cloud's has ended): nothing can be listed.
        let mut cleanup = Cleanup::default();
        let dealt_with = clean_up(
            &jobs,
            Some(Service::O2),
            None,
            |_, _| false,
            |_, _| std::future::ready((PartsTrashed::pending(), false)),
            &mut cleanup,
        )
        .await;
        // None is dealt with, so the queue keeps them all; and the window
        // is told they are still there, not that there were none.
        assert!(dealt_with.is_empty());
        assert_eq!(
            serde_json::to_value(&cleanup).unwrap(),
            serde_json::json!({"trashed": 0, "kept": 1, "kept_in": "movistar", "pending": 3})
        );
        // A session again. Another job of the queue may carry on from
        // b.bin; the service fails for c.bin; a.bin's parts go.
        let mut cleanup = Cleanup::default();
        let dealt_with = clean_up(
            &jobs,
            Some(Service::O2),
            None,
            |partial, job| job.id == "o2" && partial.name == "b.bin",
            |service, partial| {
                assert_eq!(service, Service::O2, "never another account's");
                assert_ne!(partial.name, "b.bin", "left for the other job");
                std::future::ready(match partial.name.as_str() {
                    "a.bin" => (trashed(2), false),
                    _ => (PartsTrashed::pending(), false),
                })
            },
            &mut cleanup,
        )
        .await;
        assert_eq!(dealt_with.len(), 1);
        assert_eq!((dealt_with[0].0.as_str(), dealt_with[0].1.name.as_str()), ("o2", "a.bin"));
        assert_eq!(
            (cleanup.trashed, cleanup.kept, cleanup.pending, cleanup.kept_in),
            (2, 2, 1, Some(Service::Movistar))
        );
        // The session not known yet: tried for each service, and the CLI
        // refuses the one it isn't for. An upload with nothing left to
        // trash (it went up whole after all) is dealt with as well.
        let mut cleanup = Cleanup::default();
        let dealt_with = clean_up(
            &jobs,
            None,
            None,
            |_, _| false,
            |service, _| std::future::ready((trashed(0), service == Service::Movistar)),
            &mut cleanup,
        )
        .await;
        assert_eq!(dealt_with.len(), 3);
        assert!(dealt_with.iter().all(|(id, _)| id == "o2"));
        assert_eq!(
            (cleanup.trashed, cleanup.kept, cleanup.pending, cleanup.kept_in),
            (0, 1, 0, Some(Service::Movistar))
        );
    }

    #[test]
    fn a_status_retries_the_pending_clean_ups_one_go_at_a_time() {
        let mut retry = CleanupsRetry::default();
        let now = Instant::now();
        assert!(retry.start(now));
        // The next `status` comes while it runs.
        assert!(!retry.start(now));
        // All went: the next one goes through what there is by then.
        retry.end(now, false);
        assert!(retry.start(now));
        // The service failed: not at every `status` until it works.
        retry.end(now, true);
        assert!(!retry.start(now + Duration::from_secs(60)));
        assert!(retry.start(now + CLEANUPS_RETRY_EVERY));
    }

    #[test]
    fn says_what_a_folders_delete_took_to_the_trash() {
        // By its typed ID, with what it holds, confirmed (no terminal).
        assert_eq!(
            rm_folder_args(2),
            ["rm", "folder:2", "-r", "-y", "--json"]
        );
        let read = |name: &str| cli2_envelope::<RmItem, serde_json::Value>(name);
        assert_eq!(folder_trashed(2, read("rm-folder-id-recursive.json")), Ok(()));
        // CLI 2.4.0: O2 refused the folder itself once its 6 files and its
        // subfolder went (FOL-1036). What went is in the trash, and said.
        let partly = folder_trashed(2, read("rm-folder-partly-trashed.json")).unwrap_err();
        assert!(
            partly.starts_with(
                "«/Fotos» no ha ido entera a la papelera: antes de fallar se llevó 6 archivos y \
                 1 carpeta de lo que tenía (están en la Papelera); la carpeta sigue donde estaba, \
                 con lo demás.\nO2 no deja llevar a la papelera de una vez"
            ),
            "{partly}"
        );
        // Gone already: the CLI's not found, not taken for done.
        let gone = folder_trashed(150, read("rm-folder-id-gone.json")).unwrap_err();
        assert!(gone.contains("there is no folder with the ID 150"), "{gone}");
        // Its ID's item missing, or of another kind: not done either.
        assert!(folder_trashed(3, read("rm-folder-id-recursive.json")).is_err());
        let file = folder_trashed(150, read("rm-file-ids.json")).unwrap_err();
        assert!(
            file.starts_with("La carpeta 150 sigue donde estaba: el CLI ha llevado a la papelera en su lugar «/Fotos/foto.jpg»"),
            "{file}"
        );
        // Failed before anything went: said as that.
        let none = crate::cli_schema::parse_envelope::<RmItem, serde_json::Value>(
            r#"{"schema":2,"command":"rm","run":"r","items":[{"kind":"folder","action":"failed","ids":[9],"name":"F","path":"/F","trashed":{"files":0,"folders":0},"error":{"code":"api_error","message":"API error: Delete folder failed (FOL-1036)","sapi_code":"FOL-1036"}}],"summary":{},"error":{"code":"partial_failure","message":"x","exit_code":6}}"#,
        )
        .unwrap();
        let none = folder_trashed(9, none).unwrap_err();
        assert!(
            none.starts_with("«/F» no ha ido a la papelera; sigue donde estaba.\n"),
            "{none}"
        );
    }

    #[test]
    fn names_what_it_acts_on_by_its_typed_id() {
        // A folder and a file can have the same ID (CLI 2.5.0).
        assert_eq!(entry_target(12, true, None), "folder:12");
        assert_eq!(entry_target(12, false, None), "file:12");
        // A file the CLI stored in parts: by its path, so every part goes.
        assert_eq!(
            entry_target(106, false, Some("/Fotos/vacaciones.mov")),
            "/Fotos/vacaciones.mov"
        );
        assert_eq!(entry_target(7, true, Some("/Fotos")), "folder:7");
    }

    #[test]
    fn a_new_name_that_starts_with_a_dash_is_a_name() {
        // After `--`, whatever it starts with: `-n` and `--help` are
        // options of the CLI's.
        assert_eq!(
            rename_args("file:12".into(), "foto 2.jpg"),
            ["rename", "--json", "--", "file:12", "foto 2.jpg"]
        );
        assert_eq!(
            rename_args("folder:7".into(), "--help"),
            ["rename", "--json", "--", "folder:7", "--help"]
        );
    }

    #[test]
    fn reads_login_and_logout_as_cli_2_2_writes_them() {
        let login: Envelope<Item, serde_json::Value> = cli2_envelope("login.json");
        let login = login.into_result().unwrap();
        assert_eq!(login.items[0].action, Some(Action::LoggedIn));
        let logout: Envelope<Item, serde_json::Value> = cli2_envelope("logout.json");
        assert_eq!(
            logout.into_result().unwrap().items[0].action,
            Some(Action::LoggedOut)
        );
        // O2 rejecting the cookies (`auth_failed`), or the CLI going for its
        // own login window: the cookies didn't work.
        let rejected = CliError {
            code: "auth_failed".into(),
            message: "O2 Cloud rejected the session cookies".into(),
            exit_code: Some(4),
            ..CliError::default()
        };
        let said = login_error(Service::O2, rejected.message_for_app());
        assert!(
            said.starts_with("O2 Cloud no ha aceptado el inicio de sesión"),
            "{said}"
        );
        assert_eq!(login_error(Service::O2, SESSION_EXPIRED.into()), said);
        // Anything else is the CLI's.
        let server: Envelope<Item, serde_json::Value> = cli2_envelope("error-server.json");
        let err = login_error(Service::O2, server.into_result().unwrap_err());
        assert!(err.contains("503"), "{err}");
    }

    #[test]
    fn finds_the_folders_with_something_to_upload() {
        let root = std::env::temp_dir().join(format!("o2-empty-{}", uuid::Uuid::new_v4()));
        for dir in ["a", "b", "c/d", "e/_vti_cnf", "f", "g", ".h"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for file in [
            "a/1.jpg",
            "e/_vti_cnf/x.gif",
            "f/~WRL1.tmp",
            "g/.DS_Store",
            ".h/2.jpg",
            "3.txt",
        ] {
            std::fs::write(root.join(file), "x").unwrap();
        }
        let scan = scan_folder(&root);
        assert_eq!((scan.files, scan.left_out), (2, 2), "{scan:?}");
        // a, b, c, c/d, e, f, g: not the hidden one nor the FrontPage one.
        assert_eq!(scan.folders, 7);
        assert_eq!(scan.dirs.len(), 7);
        assert_eq!(scan.with_files, HashSet::from([root.join("a")]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn counts_the_links_a_folder_upload_passes_over() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("o2-links-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/1.jpg"), "x").unwrap();
        // To a file, to a folder, to nothing; and a hidden one.
        symlink(root.join("a/1.jpg"), root.join("2.jpg")).unwrap();
        symlink(root.join("a"), root.join("b")).unwrap();
        symlink(root.join("no-esta"), root.join("c")).unwrap();
        symlink(root.join("a/1.jpg"), root.join(".d")).unwrap();
        let scan = scan_folder(&root);
        // None is followed (the file isn't sent twice, nor «b» walked
        // into), and those in sight are counted.
        assert_eq!((scan.files, scan.left_out, scan.links), (1, 0, 3), "{scan:?}");
        assert_eq!(scan.dirs, [root.join("a")]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn counts_the_folders_an_upload_would_create() {
        let root = PathBuf::from("/Volumes/X/pueblo");
        let dirs: Vec<PathBuf> = ["2019", "2019/fiestas", "2020", "Terue\u{301}l"]
            .iter()
            .map(|dir| root.join(dir))
            .collect();
        let dirs: Vec<&PathBuf> = dirs.iter().collect();
        let existing = |paths: &[&str]| -> HashSet<String> {
            paths.iter().map(|path| path_key(path)).collect()
        };
        // Nothing there yet: the folder and its 4.
        assert_eq!(folders_to_create(&root, "/Fotos", "pueblo", &dirs, &existing(&["/", "/Fotos"])), 5);
        // Part of it there, with its accents composed (NFC) where the disk
        // has them decomposed: the same folder.
        let there = existing(&["/", "/Fotos", "/Fotos/pueblo", "/Fotos/pueblo/2019", "/Fotos/pueblo/Teruél"]);
        assert_eq!(folders_to_create(&root, "/Fotos", "pueblo", &dirs, &there), 2);
        // To the root.
        assert_eq!(folders_to_create(&root, "/", "pueblo", &[], &existing(&["/"])), 1);
        assert_eq!(folders_to_create(&root, "/", "pueblo", &[], &existing(&["/", "/pueblo"])), 0);
    }

    #[test]
    fn photos_go_together_only_if_their_copies_fit_on_the_disk() {
        const MIB: u64 = 1024 * 1024;
        let fit = |free: Option<u64>, sizes: &[u64]| copies_fit(free, sizes.iter().copied());
        // Each with its margin.
        assert!(fit(Some(276 * MIB), &[10 * MIB, 10 * MIB]));
        assert!(!fit(Some(275 * MIB), &[10 * MIB, 10 * MIB]));
        assert!(!fit(Some(u64::MAX - 1), &[u64::MAX, u64::MAX]));
        // Not known (no such thing on Windows): each checks its own.
        assert!(fit(None, &[10 * MIB, 10 * MIB]));
    }

    #[test]
    fn camera_has_what_comes_from_a_photo_sync() {
        let file = |id: u64, name: &str| LogicalFile {
            name: name.into(),
            size: 1,
            date: None,
            added: None,
            chunked: false,
            cli_split: false,
            manifest_id: None,
            normal_id: Some(id),
            parts: vec![],
            incomplete: false,
            folder_path: None,
        };
        // The root folder has 10–13; 10 and 13 were uploaded from Photos.
        let filter = CameraFilter {
            in_root_folder: HashSet::from([10, 11, 12, 13]),
            photos_ids: HashSet::from([10]),
            photos_names: HashSet::from([transfer::name_key("IMG_0003.MOV")]),
        };
        // Synced by the phone (no folder), whatever the name: the case of
        // 2026-12-01.
        assert!(filter.is_camera(&file(1, "@alguien_story_2026-12-01_17-14-58.jpg")));
        assert!(filter.is_camera(&file(2, "ScreenRecording_12-01-2026.mp4")));
        assert!(filter.is_camera(&file(3, "IMG_0004.HEIC")));
        // Uploaded from Photos into the root, by ID or (recorded without
        // one) by name.
        assert!(filter.is_camera(&file(10, "@alguien_story_2026-12-01_17-14-58.mp4")));
        assert!(filter.is_camera(&file(13, "IMG_0003.MOV")));
        // Put in the root folder some other way: not a photo sync.
        assert!(!filter.is_camera(&file(11, "[Grupo] Serie - 01 [1080p].mkv")));
        assert!(!filter.is_camera(&file(12, "DSC_0001.JPG")));
        // Only photos and videos.
        assert!(!filter.is_camera(&file(4, "notas.txt")));
    }

    #[test]
    fn reads_what_fix_finds() {
        // A PNG named .jpg, two names O2 changes, a mislabelled colour
        // profile and a damaged one.
        let found = local_problems(cli2_envelope("fix.json")).unwrap();
        let problems: Vec<_> = found.iter().map(|p| p.problem.as_str()).collect();
        assert_eq!(
            problems,
            ["name", "name", "damaged", "mislabelled", "extension"]
        );
        assert_eq!(found[0].path, "/fixture/local/Fotos/\"cita.txt\"");
        assert_eq!(
            found[0].rename_to.as_deref(),
            Some("/fixture/local/Fotos/cita.txt")
        );
        let png = &found[4];
        assert_eq!(
            png.rename_to.as_deref(),
            Some("/fixture/local/Fotos/captura.png")
        );
        assert_eq!(
            (png.named_as.as_deref(), png.is.as_deref()),
            (Some("JPEG"), Some("PNG"))
        );
        assert!(found.iter().all(|p| !p.fixed && p.error.is_none()));
        // `--apply`: fixed, but the damaged one, which stays found.
        let applied = local_problems(cli2_envelope("fix-apply.json")).unwrap();
        let fixed: Vec<_> = applied
            .iter()
            .map(|p| (p.problem.as_str(), p.fixed))
            .collect();
        assert_eq!(
            fixed,
            [
                ("name", true),
                ("name", true),
                ("damaged", false),
                ("mislabelled", true),
                ("extension", true)
            ]
        );
        assert_eq!(
            local_problems(cli2_envelope("fix-clean.json"))
                .unwrap()
                .len(),
            1
        );
        // Some couldn't be renamed: exit 2, with the list and why.
        let partly = local_problems(cli2_envelope("fix-apply-failed.json")).unwrap();
        assert_eq!(partly.len(), 1);
        assert!(!partly[0].fixed);
        assert_eq!(partly[0].error.as_deref(), Some("foto.png exists"));
        // Nothing listed: the error.
        let missing = local_problems(cli2_envelope("fix-not-found.json")).unwrap_err();
        assert_eq!(missing, "Not found: /fixture/local/no-existe");
        // What the page reads, with the names it had.
        let front = serde_json::to_value(&partly[0]).unwrap();
        assert_eq!(
            front,
            serde_json::json!({"path":"/fixture/local/Otra/foto.jpg","problem":"extension","fixed":false,"rename_to":"/fixture/local/Otra/foto.png","named_as":"JPEG","is":"PNG","error":"foto.png exists"})
        );
    }

    #[test]
    fn names_a_copy_in_its_own_folder() {
        assert_eq!(copy_name("foto.jpg"), "foto (copia).jpg");
        assert_eq!(copy_name("backup.tar.gz"), "backup.tar (copia).gz");
        assert_eq!(copy_name("LEEME"), "LEEME (copia)");
        assert_eq!(copy_name(".bashrc"), ".bashrc (copia)");
        // Said to `cp` in one argument with its option: a name that starts
        // with `-` isn't taken for another option.
        let entry = |name: &str, same_folder: bool| CopyEntry {
            id: 101,
            folder: false,
            split_path: None,
            name: name.into(),
            same_folder,
        };
        assert_eq!(
            copy_args(&entry("-notas.txt", true), "folder:2"),
            ["cp", "file:101", "folder:2", "--name=-notas (copia).txt", "--json"]
        );
        // Into another folder, with its own name.
        assert_eq!(
            copy_args(&entry("foto.jpg", false), "/"),
            ["cp", "file:101", "/", "--json"]
        );
        // A folder: `cp -r` with its typed ID, and «(copia)» into its own.
        let folder = |name: &str, same_folder: bool| CopyEntry {
            id: 3,
            folder: true,
            split_path: None,
            name: name.into(),
            same_folder,
        };
        assert_eq!(
            copy_args(&folder("Viajes", false), "folder:5"),
            ["cp", "-r", "folder:3", "folder:5", "--json"]
        );
        assert_eq!(
            copy_args(&folder("Viajes.2024", true), "folder:2"),
            [
                "cp",
                "-r",
                "folder:3",
                "folder:2",
                "--name=Viajes.2024 (copia)",
                "--json"
            ]
        );
    }

    /// A cloud folder of a test's, for `send_zips`: the zips are made for
    /// real, and an upload keeps what each has.
    #[derive(Default)]
    struct TestZips {
        /// Each zip there: its size and what is in it.
        cloud: std::collections::BTreeMap<String, (u64, Vec<String>)>,
        /// The zips made and those sent, in order.
        made: Vec<String>,
        sent: Vec<String>,
        /// The zip whose upload fails, whose session ends, with no room.
        fails: Option<&'static str>,
        expires: Option<&'static str>,
        no_room: Option<&'static str>,
        overwrite: bool,
        /// The most zips there were on the disk when one went up.
        most_on_disk: usize,
    }

    impl ZipRoute for TestZips {
        async fn has(&mut self, name: &str, size: u64) -> bool {
            self.cloud.get(name).is_some_and(|there| there.0 == size)
        }

        fn at(&self, _index: usize) {}

        async fn make(
            &mut self,
            _index: usize,
            volume: zipper::Volume,
            zip: &Path,
        ) -> Result<(), String> {
            if self.no_room == Some(volume.name.as_str()) {
                return Err("No hay sitio".into());
            }
            self.made.push(volume.name.clone());
            zipper::build(&volume.plan, zip, |_| {}, &std::sync::atomic::AtomicBool::new(false))
        }

        async fn upload(&mut self, _index: usize, zip: &Path) -> Result<UploadSummary, String> {
            let name = zip.file_name().unwrap().to_string_lossy().to_string();
            let on_disk = std::fs::read_dir(zip.parent().unwrap()).unwrap().flatten();
            let zips = on_disk.filter(|e| e.path().extension().is_some_and(|ext| ext == "zip"));
            self.most_on_disk = self.most_on_disk.max(zips.count());
            if self.expires == Some(name.as_str()) {
                return Err(SESSION_EXPIRED.into());
            }
            let mut summary = UploadSummary::default();
            if self.fails == Some(name.as_str()) {
                summary.failed.push(format!("{}: O2 no contesta", zip.display()));
                return Ok(summary);
            }
            let size = std::fs::metadata(zip).unwrap().len();
            match self.cloud.get(&name) {
                Some((there, _)) if *there == size => summary.skipped += 1,
                Some((there, _)) if !self.overwrite => {
                    summary.conflicts.push(crate::types::UploadConflict {
                        local: zip.display().to_string(),
                        folder_id: None,
                        folder_path: None,
                        zip: false,
                        name,
                        size,
                        modified: None,
                        cloud: crate::types::ExistingCopy {
                            size: *there,
                            ..Default::default()
                        },
                    });
                }
                _ => {
                    let archive = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
                    let has = archive.file_names().map(|n| n.unwrap().into_owned()).collect();
                    self.cloud.insert(name.clone(), (size, has));
                    self.sent.push(name);
                    summary.uploaded += 1;
                }
            }
            Ok(summary)
        }
    }

    /// A folder that goes in three zips of at most 3000 bytes, and where
    /// they are made.
    fn three_zips() -> (RemoveOnDrop, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("o2-zips-{}", uuid::Uuid::new_v4()));
        let (dir, work) = (root.join("Fotos"), root.join("work"));
        std::fs::create_dir_all(dir.join("vacía")).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        for name in ["a.jpg", "b.jpg", "c.jpg"] {
            std::fs::write(dir.join(name), vec![name.as_bytes()[0]; 2000]).unwrap();
        }
        (RemoveOnDrop(root), dir, work)
    }

    async fn send_three(dir: &Path, work: &Path, zips: &mut TestZips) -> Result<ZipsSent, String> {
        let plan = zipper::plan(dir).unwrap();
        send_zips(work, zipper::volumes(plan, "Fotos.zip", 3000, 3000), Some(7), zips).await
    }

    fn left_in(work: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(work).unwrap().flatten();
        let mut names: Vec<String> = entries
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn a_large_folder_goes_up_zip_by_zip() {
        let (_root, dir, work) = three_zips();
        let mut zips = TestZips::default();
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!((done.summary.uploaded, done.unmade), (3, None));
        assert_eq!(zips.sent, ["Fotos.001.zip", "Fotos.002.zip", "Fotos.003.zip"]);
        // Every file once, and the empty folder.
        let has: Vec<&str> = zips
            .cloud
            .values()
            .flat_map(|(_, has)| has.iter().map(String::as_str))
            .collect();
        assert_eq!(has, ["a.jpg", "b.jpg", "c.jpg", "vacía/"]);
        // The disk held one at a time, and holds none now.
        assert_eq!(zips.most_on_disk, 1);
        assert_eq!(left_in(&work), [zipper::SentVolumes::FILE]);
        let outcome = zips_outcome(done.summary, 3);
        assert_eq!((outcome.ok, outcome.message.as_str()), (true, "Subido en 3 .zip"));
    }

    #[tokio::test]
    async fn a_large_folder_goes_on_from_the_zip_that_failed() {
        let (_root, dir, work) = three_zips();
        let mut zips = TestZips {
            fails: Some("Fotos.002.zip"),
            ..TestZips::default()
        };
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        // It stopped there, with that zip kept and the reason by its name.
        assert_eq!(zips.made, ["Fotos.001.zip", "Fotos.002.zip"]);
        assert_eq!(left_in(&work), ["Fotos.002.zip", zipper::SentVolumes::FILE]);
        assert_eq!(done.summary.failed, ["Fotos.002.zip: O2 no contesta"]);
        let outcome = zips_outcome(done.summary, 3);
        assert!(!outcome.ok);
        assert_eq!(
            outcome.message,
            "1 de 3 .zip ya está en O2; «Reintentar» sigue por el que ha fallado.\n\
             Fotos.002.zip: O2 no contesta"
        );
        // The retry sends that very zip, and doesn't make the first again.
        zips.fails = None;
        zips.made.clear();
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!((done.summary.uploaded, done.summary.skipped), (2, 1));
        assert_eq!(zips.made, ["Fotos.003.zip"]);
        assert_eq!(zips.sent, ["Fotos.001.zip", "Fotos.002.zip", "Fotos.003.zip"]);
        assert_eq!(zips_outcome(done.summary, 3).message, "Subido en 3 .zip");

        // One gone from the cloud meanwhile is made and sent again.
        zips.cloud.remove("Fotos.001.zip");
        zips.made.clear();
        send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!(zips.made, ["Fotos.001.zip"]);
        assert_eq!(zips.cloud.len(), 3);
        // So is one whose files changed: another version, asked about.
        std::fs::write(dir.join("b.jpg"), vec![b'x'; 2100]).unwrap();
        zips.made.clear();
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!(zips.made, ["Fotos.002.zip"]);
        assert_eq!(done.summary.conflicts.len(), 1);
    }

    #[tokio::test]
    async fn a_large_folder_waits_for_a_session_or_room_where_it_was() {
        let (_root, dir, work) = three_zips();
        let mut zips = TestZips {
            expires: Some("Fotos.002.zip"),
            ..TestZips::default()
        };
        // The queue puts the job back and waits for a login.
        let ended = send_three(&dir, &work, &mut zips).await;
        assert!(ended.is_err_and(|err| err == SESSION_EXPIRED));
        assert_eq!(left_in(&work), ["Fotos.002.zip", zipper::SentVolumes::FILE]);
        zips.expires = None;
        zips.no_room = Some("Fotos.003.zip");
        zips.made.clear();
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!((done.summary.uploaded, done.summary.skipped), (1, 1));
        assert_eq!(done.unmade.as_deref(), Some("No hay sitio"));
        assert!(zips.made.is_empty());
        zips.no_room = None;
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!((done.summary.uploaded, done.summary.skipped), (1, 2));
        assert_eq!(zips.sent, ["Fotos.001.zip", "Fotos.002.zip", "Fotos.003.zip"]);
        assert_eq!(zips.most_on_disk, 1);
    }

    #[tokio::test]
    async fn a_large_folders_zips_there_in_another_version_are_asked_about_at_the_end() {
        let (_root, dir, work) = three_zips();
        let mut zips = TestZips::default();
        zips.cloud.insert("Fotos.001.zip".into(), (5, Vec::new()));
        zips.cloud.insert("Fotos.002.zip".into(), (6, Vec::new()));
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        // The rest went up meanwhile, still one at a time on the disk.
        assert_eq!((done.summary.uploaded, zips.most_on_disk), (1, 1));
        let asked: Vec<&str> = done.summary.conflicts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(asked, ["Fotos.001.zip", "Fotos.002.zip"]);
        assert_eq!(
            zips_outcome(done.summary, 3).message,
            "Subido 1; 2 tienen otra versión en o2: elige qué hacer"
        );
        // Overwritten: only those, not the one up.
        zips.overwrite = true;
        zips.made.clear();
        let done = send_three(&dir, &work, &mut zips).await.unwrap();
        assert_eq!((done.summary.uploaded, done.summary.skipped), (2, 1));
        assert_eq!(zips.made, ["Fotos.001.zip", "Fotos.002.zip"]);
        assert_eq!(zips.sent, ["Fotos.003.zip", "Fotos.001.zip", "Fotos.002.zip"]);
    }

    /// With O2's real sizes: 11.5 GiB (their files take no room, the zips
    /// do, one at a time: 5 GiB). `cargo test over_4_gib -- --ignored`.
    #[tokio::test]
    #[ignore = "writes 11.5 GiB, 5 at a time"]
    async fn a_folder_over_4_gib_goes_up_in_zips_under_it() {
        const GIB: u64 = 1 << 30;
        let (_root, dir, work) = three_zips();
        for (name, size) in [("d.mov", GIB), ("e.mov", 3 * GIB), ("f.mov", 5 * GIB), ("g.mov", 5 * GIB / 2)] {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            file.set_len(size).unwrap();
        }
        let zips_of = |dir: &Path| {
            let plan = zipper::plan(dir).unwrap();
            zipper::volumes(
                plan,
                "Fotos.zip",
                transfer::CLI_MAX_WHOLE_SIZE,
                transfer::CLI_PART_SIZE,
            )
        };
        let mut zips = TestZips::default();
        let done = send_zips(&work, zips_of(&dir), None, &mut zips).await.unwrap();
        assert_eq!((done.summary.uploaded, done.unmade, zips.most_on_disk), (4, None, 1));
        let there: Vec<_> = zips.cloud.iter().map(|(name, (size, has))| (name, size, has)).collect();
        println!("{there:#?}");
        let has = |n: usize| there[n].2.iter().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(has(0), ["a.jpg", "b.jpg", "c.jpg", "d.mov"]);
        assert_eq!((has(1), has(2)), (vec!["e.mov"], vec!["f.mov"]));
        assert_eq!(has(3), ["g.mov", "vacía/"]);
        // Only the file over the limit makes a zip that goes in parts.
        let whole: Vec<bool> = there.iter().map(|(_, size, _)| **size <= transfer::CLI_MAX_WHOLE_SIZE).collect();
        assert_eq!(whole, [true, true, false, true]);
    }

    #[test]
    fn says_how_a_folder_sent_in_zips_ended() {
        let summary = |uploaded, skipped, failed: &[&str], links| UploadSummary {
            uploaded,
            skipped,
            links,
            failed: failed.iter().map(|f| f.to_string()).collect(),
            ..UploadSummary::default()
        };
        let said = |summary, count| zips_outcome(summary, count).message;
        // One zip: as any file.
        assert_eq!(said(summary(1, 0, &[], 0), 1), "Subido");
        assert_eq!(said(summary(0, 1, &[], 0), 1), "Ya estaba en O2");
        assert_eq!(said(summary(0, 0, &["Fotos.zip: x"], 0), 1), "Fotos.zip: x");
        // Several.
        assert_eq!(said(summary(0, 3, &[], 0), 3), "Ya estaba en O2");
        assert_eq!(said(summary(0, 0, &["Fotos.001.zip: x"], 0), 3), "Fotos.001.zip: x");
        assert!(said(summary(1, 1, &["Fotos.003.zip: x"], 0), 3).starts_with("2 de 3 .zip ya están en O2;"));
        let links = said(summary(3, 0, &[], 2), 3);
        assert!(links.starts_with("Subido en 3 .zip; 2 omitidos\nNo se han seguido 2"), "{links}");
    }

    #[test]
    fn says_when_a_folder_upload_does_not_fit() {
        assert_eq!(folder_room_problem(8_280, 0, 1_720), None);
        let full = folder_room_problem(9_884, 0, 117).unwrap();
        assert!(
            full.starts_with("No cabe: esta subida necesita 117 carpetas nuevas en O2, pero la cuenta ya tiene 9.884 carpetas, y O2 no deja pasar de 10.000 (FOL-1035)"),
            "{full}"
        );
        let trash = folder_room_problem(8_927, 957, 117).unwrap();
        assert!(trash.contains("8.927 carpetas y 957 carpetas en la papelera"), "{trash}");
        assert!(trash.contains("o haz hueco borrando carpetas"), "{trash}");
        // Making room is no use for more than the most there can be.
        let never = folder_room_problem(4, 0, 34_803).unwrap();
        assert!(
            never.contains("no cabe ni en una cuenta vacía. Súbela como .zip") && !never.contains("haz hueco"),
            "{never}"
        );
        assert!(folder_room_problem(9_999, 0, 1).is_none());
        assert_eq!(thousands(1_000_000), "1.000.000");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn folder_room_follows_du_used_and_only_a_clear_overflow_refuses() {
        let limit = |used, trash, at_least| home::FolderLimit {
            used,
            max: 10_000,
            account: None,
            trash,
            at_least,
        };
        // A lower bound that fits goes ahead (a non-empty trash must not block).
        assert_eq!(folder_room_problem_of(&limit(6_001, Some(1), true), 300), None);
        assert_eq!(folder_room_problem_of(&limit(6_001, Some(1), false), 300), None);
        let full = folder_room_problem_of(&limit(9_900, Some(100), true), 117).unwrap();
        assert!(full.starts_with("No cabe: esta subida necesita 117 carpetas nuevas"), "{full}");
        assert!(full.contains("9.800 carpetas y 100 carpetas en la papelera"), "{full}");
        // No trash figure: all of it is the account's.
        assert_eq!(folder_room_problem_of(&limit(100, None, false), 1), None);
    }

    #[test]
    fn a_folder_is_made_under_its_parent_as_it_is_now() {
        // Renamed or moved: the path it has now, not the saved one.
        assert_eq!(live_parent_path(Ok("/A/Y/".into())), Ok("/A/Y".into()));
        assert_eq!(live_parent_path(Ok("/".into())), Ok("/".into()));
        // No path to go by, or a folder that isn't there (trashed, deleted):
        // nothing is made, so no ancestor comes back.
        assert!(live_parent_path(Ok(String::new())).is_err());
        let gone = live_parent_path(Err("Folder not found".into())).unwrap_err();
        assert!(gone.contains("ya no está en O2") && gone.ends_with("Folder not found"), "{gone}");
        // The queue still waits for a login.
        assert_eq!(live_parent_path(Err(SESSION_EXPIRED.into())), Err(SESSION_EXPIRED.into()));
    }

    #[test]
    fn a_path_keeps_the_spaces_of_its_names() {
        assert_eq!(normalize_path(""), "/");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path("//"), "/");
        assert_eq!(normalize_path("A/X"), "/A/X");
        assert_eq!(normalize_path("/A/X/"), "/A/X");
        // A folder named «X » is not «X».
        assert_eq!(normalize_path("/A/X /"), "/A/X ");
        assert_eq!(normalize_path(" A/X"), "/ A/X");
        assert_eq!(join_path(&normalize_path("/A/X "), "Vídeos"), "/A/X /Vídeos");
    }

    #[test]
    fn says_what_a_folder_upload_left_out() {
        let summary = |left_out, failed: Vec<String>| UploadSummary {
            uploaded: 3,
            skipped: 0,
            left_out,
            links: 0,
            failed,
            conflicts: Vec::new(),
            kept_as: None,
            library_warning: None,
        };
        let outcome = upload_outcome(summary(976, Vec::new()));
        assert!(outcome.ok, "left out isn't failed");
        assert_eq!(
            outcome.message,
            "Subido; 976 omitidos\nNo se han subido 976 archivos que O2 no acepta: temporales .tmp \
             y metadatos de FrontPage (carpetas _vti_cnf). O2 los rechaza siempre."
        );
        assert!(left_out_note(1).starts_with("No se han subido 1 archivo que O2 no acepta"));
        assert!(left_out_note(1).ends_with("O2 lo rechaza siempre."));
        // One is singular.
        assert!(upload_outcome(summary(1, Vec::new())).message.starts_with("Subido; 1 omitido\n"));
        assert_eq!(files_noun(1), "archivo");
        assert_eq!(files_noun(0), "archivos");
        assert_eq!(files_noun(2), "archivos");
        assert_eq!(upload_outcome(summary(0, Vec::new())).message, "Subido");
        let failed = upload_outcome(summary(2, vec!["a: boom".into()]));
        assert!(!failed.ok);
        assert_eq!(failed.message, "a: boom");
        // The links it didn't follow (a folder's, or its .zip's) are said
        // too, with the rest and on a line of their own.
        let links = upload_outcome(UploadSummary {
            links: 2,
            ..summary(0, Vec::new())
        });
        assert!(links.ok);
        assert_eq!(
            links.message,
            "Subido; 2 omitidos\nNo se han seguido 2 enlaces simbólicos: aquello a lo que apuntan \
             no se ha subido."
        );
        let both = upload_outcome(UploadSummary {
            links: 1,
            ..summary(2, Vec::new())
        });
        assert!(both.message.starts_with("Subido; 3 omitidos\nNo se han subido 2 archivos"), "{}", both.message);
        assert!(
            both.message.ends_with(
                "\nNo se ha seguido 1 enlace simbólico: aquello a lo que apunta no se ha subido."
            ),
            "{}",
            both.message
        );
        // All of it up: done, though its file has gone from the disk since.
        // Only one that failed with its disk away waits for it.
        assert!(!waits_for_disk(&summary(0, Vec::new()), false));
        assert!(waits_for_disk(&summary(0, vec!["a: boom".into()]), false));
        assert!(!waits_for_disk(&summary(0, vec!["a: boom".into()]), true));
    }

    #[test]
    fn trashes_only_the_parts_an_upload_sent() {
        let file = |id: u64, name: &str, size: u64| RemoteFile {
            id,
            name: name.into(),
            size: Some(size),
            date: None,
            added: None,
            path: None,
        };
        let partial = crate::queue::PartialUpload {
            name: "big.mkv".into(),
            folder_id: Some(1),
            folder_path: "/F".into(),
            // A part and a manifest that were there before it started.
            before: vec![10, 14],
            size: 100,
        };
        let files = vec![
            file(10, "big.mkv.001", 40),
            file(11, "big.mkv.001", 40),
            file(12, "big.mkv.002", 30),
            file(14, "big.mkv.o2split.json", 1),
            file(15, "other.mkv.001", 40),
            file(16, "big.mkv", 100),
        ];
        assert_eq!(parts_to_trash(&files, &partial), vec![11, 12]);
        // The rest arrived (another job sent it): the file is whole.
        let mut whole = files.clone();
        whole.push(file(17, "big.mkv.003", 30));
        assert_eq!(parts_to_trash(&whole, &partial), Vec::<u64>::new());
        // A new manifest: it went up whole, whatever is listed yet.
        let mut done = files.clone();
        done.push(file(18, "big.mkv.o2split.json", 1));
        assert_eq!(parts_to_trash(&done, &partial), Vec::<u64>::new());
        // Without a size to compare, only the manifest tells.
        let no_size = crate::queue::PartialUpload {
            size: 0,
            ..partial.clone()
        };
        assert_eq!(parts_to_trash(&whole, &no_size), vec![11, 12, 17]);
    }

    fn file(name: &str, date: Option<&str>, size: u64) -> LogicalFile {
        LogicalFile {
            name: name.into(),
            size,
            date: date.map(|s| s.to_string()),
            added: None,
            chunked: false,
            cli_split: false,
            manifest_id: None,
            normal_id: Some(1),
            parts: vec![],
            incomplete: false,
            folder_path: None,
        }
    }

    #[test]
    fn manifest_identity_accepts_both_manifest_formats() {
        let old = manifest_identity(
            r#"{"format":"o2cloud-chunks","version":1,"name":"movie.mkv","size":150,"sha256":"abc","chunk_size":100,"parts":[]}"#,
        )
        .unwrap();
        assert_eq!(old.name, "movie.mkv");
        assert_eq!(old.size, 150);
        assert_eq!(old.sha256, "abc");

        let cli = manifest_identity(
            r#"{"format":"o2cloud-cli-split","version":1,"name":"movie.mkv","size":150,"sha256":"def","parts":[]}"#,
        )
        .unwrap();
        assert_eq!(cli.sha256, "def");

        assert!(manifest_identity("{}").is_none());
        assert!(manifest_identity(r#"{"name":"x","size":1,"sha256":" "}"#).is_none());
    }

    #[test]
    fn camera_years_are_sorted_newest_first_with_unknown_last() {
        let files = vec![
            file("IMG_2026.jpg", Some("2026-01-01T00:00:00Z"), 10),
            file("IMG_2025.jpg", Some("2025-01-01T00:00:00Z"), 20),
            file("IMG_2025b.jpg", Some("2025-02-01T00:00:00Z"), 30),
            file("old.jpg", None, 5),
        ];
        let folders = year_folders(&files);
        assert_eq!(folders[0].key, "camera/all");
        assert_eq!(folders[0].files, 4);
        assert_eq!(folders[0].size, 65);
        let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["Todo", "2026", "2025", "Sin fecha"]);
        assert_eq!(folders[2].files, 2);
        assert_eq!(folders[2].size, 50);
        assert_eq!(folders[3].key, "camera/unknown");
    }

    #[test]
    fn picks_the_services_cookie_not_another_jsessionid() {
        let cookie = |name: &'static str, value: &'static str, domain: &'static str| {
            tauri::webview::Cookie::build((name, value))
                .domain(domain)
                .build()
        };
        let cookies = vec![
            cookie("JSESSIONID", "apiseg", "apiseg.telefonica.es"),
            cookie("JSESSIONID", "cloud", ".cloud.o2online.es"),
        ];
        assert_eq!(
            cloud_cookie(Service::O2, &cookies, "JSESSIONID").as_deref(),
            Some("cloud")
        );
        assert_eq!(cloud_cookie(Service::O2, &cookies, "validationKey"), None);
        // Movistar Cloud's login: its page (t3.movistar.es) and Telefónica's
        // set a JSESSIONID too; the CLI gets micloud.movistar.es's pair.
        let cookies = vec![
            cookie("JSESSIONID", "apiseg", "apiseg.telefonica.es"),
            cookie("JSESSIONID", "t3", ".movistar.es"),
            cookie("JSESSIONID", "micloud", "micloud.movistar.es"),
            cookie("validationKey", "key", "micloud.movistar.es"),
        ];
        assert_eq!(
            cloud_cookie(Service::Movistar, &cookies, "JSESSIONID").as_deref(),
            Some("micloud")
        );
        assert_eq!(
            cloud_cookie(Service::Movistar, &cookies, "validationKey").as_deref(),
            Some("key")
        );
        // Never O2 Cloud's cookies for Movistar Cloud, nor the other way.
        assert_eq!(cloud_cookie(Service::O2, &cookies, "validationKey"), None);
        let o2_only = vec![
            cookie("JSESSIONID", "cloud", "cloud.o2online.es"),
            cookie("validationKey", "key", "cloud.o2online.es"),
        ];
        assert_eq!(
            cloud_cookie(Service::Movistar, &o2_only, "JSESSIONID"),
            None
        );
    }

    #[test]
    fn parses_login_methods_and_validates_app_credentials() {
        assert_eq!(LoginMethod::parse(None), Ok(LoginMethod::Web));
        assert_eq!(LoginMethod::parse(Some("")), Ok(LoginMethod::Web));
        assert_eq!(LoginMethod::parse(Some(" web ")), Ok(LoginMethod::Web));
        assert_eq!(LoginMethod::parse(Some("app")), Ok(LoginMethod::App));
        let unknown = LoginMethod::parse(Some("telepathy")).unwrap_err();
        assert!(unknown.contains("no conoce"), "{unknown}");

        let credentials =
            AppCredentials::parse(Some("  client-id  "), Some("  valor-de-prueba  ")).unwrap();
        assert_eq!(credentials.id, "client-id");
        assert_eq!(credentials.secret, "valor-de-prueba");
        assert_eq!(
            credentials.env(),
            [
                (cli::OAUTH_CLIENT_ID_ENV, "client-id"),
                (cli::OAUTH_CLIENT_SECRET_ENV, "valor-de-prueba"),
            ]
        );
        // Its Debug never prints the secret.
        let debug = format!("{credentials:?}");
        assert!(debug.contains("<redacted>") && !debug.contains("valor-de-prueba"));
        // The CLI gets the credentials in the environment, never in argv:
        // no flag and no value in the args of either service.
        for service in [Service::O2, Service::Movistar] {
            let args = service.login_args();
            assert_eq!(args, ["--service", service.id(), "login", "--json"]);
            assert!(!args.iter().any(|arg| {
                arg.contains("valor-de-prueba")
                    || arg.contains("client-id")
                    || arg.contains("--oauth")
            }));
        }
        // Missing either field: said without echoing what was written.
        let missing = AppCredentials::parse(Some("client-id"), Some("   ")).unwrap_err();
        assert_eq!(
            missing,
            "Escribe el client id y el client secret del login de app."
        );
        assert!(!missing.contains("client-id"));
        let missing = AppCredentials::parse(None, Some("valor-de-prueba")).unwrap_err();
        assert!(!missing.contains("valor-de-prueba"));
        // Control characters (a pasted line break inside) are refused too.
        for (id, secret) in [
            ("client\nid", "valor-de-prueba"),
            ("client-id", "super\nvalor-de-prueba"),
        ] {
            let invalid = AppCredentials::parse(Some(id), Some(secret)).unwrap_err();
            assert!(invalid.contains("caracteres"), "{invalid}");
            assert!(
                !invalid.contains(secret) && !invalid.contains("valor-de-prueba") && !invalid.contains(id),
                "{invalid}"
            );
        }
    }

    #[test]
    fn app_login_errors_are_redacted_and_explained() {
        let credentials = AppCredentials::parse(Some("client-id"), Some("valor-de-prueba")).unwrap();
        // A successful app login: the account it logged in to renews itself.
        let stdout = r#"{"schema":2,"command":"login","run":"r","items":[{"kind":"account","action":"logged_in","logged_in":true,"phone":"+34600000000","since":"2026-12-09T10:00:00Z","renews_silently":true,"login":"app","stored":"keychain","profile":null,"service":"o2"}],"summary":{}}"#;
        let ok = cli::CliExit {
            code: 0,
            output: cli::CliOutput {
                stdout: stdout.into(),
                stderr: String::new(),
            },
        };
        assert_eq!(app_login_result(&ok, &credentials), Ok(()));
        let account: Envelope<AccountItem, serde_json::Value> =
            crate::cli_schema::parse_envelope(stdout).unwrap();
        let account = &account.into_result().unwrap().items[0];
        assert!(account.logged_in && account.renews_silently);
        assert_eq!(account.login.as_deref(), Some("app"));

        // An error that echoes the secret (a server answer, a CLI bug): the
        // app never returns or shows it.
        let echoed = format!(
            r#"{{"schema":2,"command":"login","run":"r","items":[],"summary":{{}},"error":{{"code":"server_error","message":"token exchange failed for {}","retryable":true,"exit_code":7,"run":"r","status":null,"sapi_code":null}}}}"#,
            credentials.secret
        );
        let failed = cli::CliExit {
            code: 7,
            output: cli::CliOutput {
                stdout: echoed,
                stderr: String::new(),
            },
        };
        let error = app_login_result(&failed, &credentials).unwrap_err();
        assert!(!error.contains("valor-de-prueba"), "{error}");
        assert!(error.contains("<redacted>"), "{error}");
        assert!(!login_error_for(LoginMethod::App, Service::O2, error.clone()).contains("valor-de-prueba"));

        // Refused login (auth_failed, exit 4): said in the app's words, with
        // the fields to check and without the credential.
        let refused = cli::CliExit {
            code: 4,
            output: cli::CliOutput {
                stdout: cli2_fixture("login-refused.json"),
                stderr: String::new(),
            },
        };
        let error = app_login_result(&refused, &credentials).unwrap_err();
        assert_eq!(error, SESSION_EXPIRED);
        let said = login_error_for(LoginMethod::App, Service::O2, error);
        assert_eq!(
            said,
            "O2 Cloud no ha aceptado el inicio de sesión de app. Revisa el client id y el \
             client secret y vuelve a intentarlo."
        );
        assert!(!said.contains("valor-de-prueba"));
        assert_eq!(
            login_error_for(LoginMethod::Web, Service::Movistar, SESSION_EXPIRED.into()),
            login_error(Service::Movistar, SESSION_EXPIRED.into())
        );

        // The user closed the CLI's window: cancelled, not refused.
        let cancelled = cli::CliExit {
            code: 4,
            output: cli::CliOutput {
                stdout: r#"{"schema":2,"command":"login","run":"r","items":[],"summary":{},"error":{"code":"auth_failed","message":"Authentication failed: Login cancelled by user","retryable":false,"exit_code":4,"run":"r","status":null,"sapi_code":null}}"#.into(),
                stderr: String::new(),
            },
        };
        let error = app_login_result(&cancelled, &credentials).unwrap_err();
        assert_eq!(error, "Se ha cancelado el inicio de sesión.");
        assert_eq!(
            login_error_for(LoginMethod::App, Service::O2, error),
            "Se ha cancelado el inicio de sesión."
        );
        // The CLI's window couldn't open: said as such, not as bad credentials.
        let no_window = cli::CliExit {
            code: 1,
            output: cli::CliOutput {
                stdout: r#"{"schema":2,"command":"login","run":"r","items":[],"summary":{},"error":{"code":"login_window","message":"WebView error: the login window can't open on this system","retryable":false,"exit_code":1,"run":"r","status":null,"sapi_code":null}}"#.into(),
                stderr: String::new(),
            },
        };
        let error = app_login_result(&no_window, &credentials).unwrap_err();
        assert!(
            error.starts_with("No se ha podido abrir la ventana de inicio de sesión de app:"),
            "{error}"
        );
        assert_eq!(
            login_error_for(LoginMethod::App, Service::O2, error.clone()),
            error
        );
    }

    #[test]
    fn offers_the_app_login_only_with_a_cli_that_has_it() {
        let mut status = SessionStatus::logged_out(String::new());
        let caps: crate::cli_schema::Capabilities =
            cli2_envelope::<serde_json::Value, _>("capabilities.json").summary;
        apply_capabilities(&mut status, &caps);
        assert_eq!(status.services, [Service::O2]);
        assert!(status.app_login);
        assert_eq!(serde_json::to_value(&status).unwrap()["app_login"], true);
        let caps: crate::cli_schema::Capabilities =
            cli2_envelope::<serde_json::Value, _>("capabilities-2.3.json").summary;
        apply_capabilities(&mut status, &caps);
        assert_eq!(status.services, [Service::O2, Service::Movistar]);
        assert!(status.app_login);
        let without = crate::cli_schema::Capabilities {
            features: vec!["services".into()],
            ..Default::default()
        };
        apply_capabilities(&mut status, &without);
        assert_eq!(status.services, [Service::O2, Service::Movistar]);
        assert!(!status.app_login);
    }

    #[test]
    fn logs_in_only_to_a_service_the_cli_has() {
        let both = [Service::O2, Service::Movistar];
        assert_eq!(login_service(None, &both), Ok(Service::O2));
        assert_eq!(login_service(Some("o2"), &both), Ok(Service::O2));
        assert_eq!(
            login_service(Some("movistar"), &both),
            Ok(Service::Movistar)
        );
        assert!(
            login_service(Some("vodafone"), &both)
                .unwrap_err()
                .contains("no conoce")
        );
        // A CLI without the `services` feature: O2 Cloud only.
        let caps: crate::cli_schema::Capabilities =
            cli2_envelope::<serde_json::Value, _>("capabilities.json").summary;
        assert_eq!(services_of(&caps), [Service::O2]);
        let err = login_service(Some("movistar"), &services_of(&caps)).unwrap_err();
        assert!(err.contains("Movistar Cloud"), "{err}");
        // CLI 2.3.0's: both.
        let caps: crate::cli_schema::Capabilities =
            cli2_envelope::<serde_json::Value, _>("capabilities-2.3.json").summary;
        assert_eq!(services_of(&caps), both);
        assert!(caps.has_command("faces"));
    }

    #[test]
    fn reads_status_and_login_with_the_service() {
        let status = |name: &str| session_status(cli2_envelope(name), cli2_fixture(name), false);
        // A session from before 2.3 says O2 Cloud's.
        let o2 = status("status-o2.json");
        assert!(o2.logged_in);
        assert_eq!(o2.service, Some(Service::O2));
        let movistar = status("status-movistar.json");
        assert!(movistar.logged_in);
        assert_eq!(movistar.service, Some(Service::Movistar));
        assert_eq!(movistar.storage.as_ref().unwrap().used, 5002269872);
        // Expired, it still says whose it was; logged out, none.
        let expired = status("status-movistar-expired.json");
        assert!(!expired.logged_in);
        assert_eq!(expired.service, Some(Service::Movistar));
        assert_eq!(status("status-logged-out.json").service, None);
        // 2.2's status, with no `service`: none said.
        assert_eq!(status("status.json").service, None);
        // A word the app doesn't know: none.
        let other = status_with_service("vodafone");
        assert!(other.logged_in);
        assert_eq!(other.service, None);
        // The front is told the service by name.
        let json = serde_json::to_value(&movistar).unwrap();
        assert_eq!(json["service"], "movistar");
        // `login --json`: the account it logged in to.
        for (name, service) in [("login-movistar.json", "movistar"), ("login-o2.json", "o2")] {
            let login: Envelope<AccountItem, serde_json::Value> = cli2_envelope(name);
            let account = &login.into_result().unwrap().items[0];
            assert!(account.logged_in);
            assert_eq!(account.service.as_deref(), Some(service));
        }
        assert_eq!(
            login_error(Service::Movistar, SESSION_EXPIRED.into()),
            "Movistar Cloud no ha aceptado el inicio de sesión. Vuelve a intentarlo."
        );
    }

    #[test]
    fn a_status_trusts_the_session_it_found_usable_for_its_service() {
        let status = |name: &str, renewal_failed: bool| {
            session_status(cli2_envelope(name), cli2_fixture(name), renewal_failed)
        };
        let trusted = || [Service::O2, Service::Movistar].map(cli::session_trusted);
        note_session_trust(&status("status-o2.json", false));
        assert_eq!(trusted(), [true, false]);
        // A session of the other service: only its work goes ahead.
        note_session_trust(&status("status-movistar.json", false));
        assert_eq!(trusted(), [false, true]);
        // Expired, or none: asked again next time.
        note_session_trust(&status("status-movistar-expired.json", false));
        assert_eq!(trusted(), [false, false]);
        note_session_trust(&status("status-o2.json", false));
        note_session_trust(&status("status-logged-out.json", false));
        assert_eq!(trusted(), [false, false]);
        // One that renews itself is usable, until its renewal fails.
        note_session_trust(&status("status-app-expired.json", false));
        assert_eq!(trusted(), [true, false]);
        note_session_trust(&status("status-app-expired.json", true));
        assert_eq!(trusted(), [false, false]);
        // A 2.2 `status`, which doesn't say whose: never trusted.
        note_session_trust(&status("status.json", false));
        assert_eq!(trusted(), [false, false]);
    }

    #[test]
    fn only_jobs_with_an_id_of_the_pages_are_added() {
        // As the page sends them (`addJobs`), each with its row's ID.
        let jobs = |ids: &[&str]| -> Vec<NewJob> {
            ids.iter()
                .map(|id| {
                    serde_json::from_value(serde_json::json!({
                        "id": id,
                        "spec": {"kind": "download_folder", "id": 7,
                                 "name": "Documentos", "dest": "/d"},
                        "name": "Documentos",
                    }))
                    .unwrap()
                })
                .collect()
        };
        let uuid = "3f2b8c1e-9a4d-4e6f-8b1a-2c3d4e5f6a7b";
        assert_eq!(
            check_job_ids(&jobs(&[uuid, "t-1765432100000-k3j5x9abc"])),
            Ok(())
        );
        assert_eq!(check_job_ids(&[]), Ok(()));
        // One that would name another folder to keep its files in, and to
        // remove: none of them is added.
        for id in ["../../Documentos", "a/b", "..", ""] {
            assert!(check_job_ids(&jobs(&[uuid, id])).is_err(), "{id:?}");
        }
    }

    #[test]
    fn a_job_stopped_by_a_session_it_cant_read_waits_and_isnt_failed() {
        use crate::queue::Lane;
        // The session's file damaged: the `status` of the job's first step.
        let damaged = cli2_envelope::<AccountItem, StatusSummary>("status-session-damaged.json")
            .into_result()
            .unwrap_err();
        // The keychain refusing it (CLI 2.2.0's words).
        let refused = crate::cli_schema::CliError {
            code: "config".into(),
            message: "the session is kept in the system's keychain, but the keychain \
                      refused it. Unlock the keychain, or log in again"
                .into(),
            ..Default::default()
        }
        .message_for_app();
        for err in [damaged, refused] {
            let outcome = stopped_job(err.clone(), Lane::Upload);
            assert!(outcome.session_unreadable && !outcome.session_expired, "{err}");
            assert!(!outcome.ok);
            assert_eq!(outcome.message, err);
        }
        // The iPhone's: nor is it failed with no connection, nor is its
        // session asked for again.
        let no_network = |ios| refused_session(Some("unknown"), ios);
        let offline = stopped_job(no_network(true), Lane::Upload);
        assert!(offline.unreachable && !offline.session_expired && !offline.ok);
        assert!(!stopped_job(no_network(false), Lane::Upload).unreachable);
        // A folder moved in parts has no such wait: it fails, saying why.
        let moving = stopped_job(no_network(true), Lane::Move);
        assert!(!moving.unreachable && !moving.session_expired && !moving.ok);
        assert_eq!(moving.message, NO_CONNECTION);
        let expired = stopped_job(SESSION_EXPIRED.into(), Lane::Move);
        assert!(expired.session_expired && !expired.session_unreadable);
        // Anything else fails it.
        let failed = stopped_job("No se ha podido leer el archivo local.".into(), Lane::Upload);
        assert!(!failed.session_expired && !failed.session_unreadable && !failed.ok);
    }

    #[test]
    fn uses_an_expired_session_that_renews_itself() {
        let status = |name: &str, renewal_failed: bool| {
            session_status(cli2_envelope(name), cli2_fixture(name), renewal_failed)
        };
        // The CLI's app login, expired: the next command renews it, so the
        // app runs it instead of asking for a login.
        let expired = status("status-app-expired.json", false);
        assert!(expired.logged_in);
        assert!(expired.renews_silently);
        assert_eq!(expired.session.as_deref(), Some("expired"));
        assert_eq!(expired.login.as_deref(), Some("app"));
        // After a run said it ended (the renewal refused): ended, the
        // login path as for any other session.
        assert!(!status("status-app-expired.json", true).logged_in);
        // Renewed, it is active whatever was said before.
        assert!(status("status-app-renewed.json", true).logged_in);
        // A web session that expired never renews itself.
        assert!(!status("status-expired.json", false).logged_in);
        assert!(!status("status-movistar-expired.json", false).logged_in);
        // Nor does a session `status` couldn't check.
        let unknown = cli2_fixture("status-app-expired.json").replace("\"expired\"", "\"unknown\"");
        let unknown = session_status(
            crate::cli_schema::parse_envelope(&unknown).unwrap(),
            unknown,
            false,
        );
        assert!(!unknown.logged_in);
        // The command renews it; a refused renewal is an ended session (the
        // app's SESSION_EXPIRED, and noted).
        let renewed: Envelope<serde_json::Value, FacesState> =
            cli2_envelope("faces-app-renewed.json");
        assert_eq!(renewed.into_result().unwrap().summary.state, "on");
        let refused: Envelope<serde_json::Value, FacesState> =
            cli2_envelope("faces-app-renewal-refused.json");
        assert_eq!(refused.into_result().unwrap_err(), SESSION_EXPIRED);
        assert!(cli::session_ended_since_active());
    }

    #[test]
    fn without_a_network_the_iphone_doesnt_ask_for_a_login() {
        let offline = refused_session(Some("unknown"), true);
        assert!(offline.contains("No se ha podido conectar"), "{offline}");
        assert_eq!(refused_session(Some("expired"), true), SESSION_EXPIRED);
        assert_eq!(refused_session(None, true), SESSION_EXPIRED);
        // The desktop's queue pauses for an ended session only.
        assert_eq!(refused_session(Some("unknown"), false), SESSION_EXPIRED);
    }

    fn status_with_service(service: &str) -> SessionStatus {
        let stdout = cli2_fixture("status-o2.json").replace("\"o2\"", &format!("\"{service}\""));
        session_status(
            crate::cli_schema::parse_envelope(&stdout).unwrap(),
            stdout,
            false,
        )
    }

    #[test]
    fn reads_face_recognition_as_cli_2_3_writes_it() {
        let faces = |name: &str| cli2_envelope::<serde_json::Value, FacesState>(name);
        let state = |name: &str| faces(name).into_result().unwrap().summary;
        for (name, expected) in [
            ("faces-on.json", "on"),
            ("faces-off.json", "off"),
            ("faces-turning-on.json", "turning_on"),
            ("faces-not-offered.json", "not_offered"),
            ("faces-not-listed.json", "not_offered"),
            // A state the CLI has no word for: the service's, as it is.
            ("faces-other-state.json", "deactivating"),
        ] {
            let said = state(name);
            assert_eq!(said.state, expected, "{name}");
            assert_eq!(said.changed, None, "{name}");
        }
        assert_eq!(state("faces-on.json").status, "active");
        let on = state("faces-turn-on.json");
        assert_eq!((on.state.as_str(), on.changed), ("turning_on", Some(true)));
        let already = state("faces-turn-on-already.json");
        assert_eq!(
            (already.state.as_str(), already.changed),
            ("on", Some(false))
        );
        let off = state("faces-turn-off.json");
        assert_eq!((off.state.as_str(), off.changed), ("off", Some(true)));
        // Refused: not offered, or off without -y. Errors the app shows.
        let refused = faces("faces-turn-on-not-offered.json")
            .into_result()
            .unwrap_err();
        assert!(refused.contains("not offered"), "{refused}");
        let unconfirmed = faces("faces-turn-off-unconfirmed.json")
            .into_result()
            .unwrap_err();
        assert!(unconfirmed.contains("--yes"), "{unconfirmed}");
        // An ended session is the app's: it asks for a login.
        let expired = faces("faces-session-expired.json")
            .into_result()
            .unwrap_err();
        assert_eq!(expired, SESSION_EXPIRED);
        // As the front gets it.
        assert_eq!(
            serde_json::to_value(&off).unwrap(),
            serde_json::json!({"state": "off", "status": "activatable", "changed": true})
        );
    }

    #[test]
    fn turns_face_recognition_off_only_when_confirmed() {
        let args = |change, confirmed| faces_args(change, confirmed).map(|a| a.join(" "));
        assert_eq!(args(None, false).unwrap(), "faces --json");
        assert_eq!(args(Some(true), false).unwrap(), "faces on --json");
        // Off deletes the people and their names: `-y` only once the user
        // said yes in the app's confirmation, and never without it.
        assert_eq!(args(Some(false), true).unwrap(), "faces off -y --json");
        let refused = args(Some(false), false).unwrap_err();
        assert!(refused.contains("borra las personas"), "{refused}");
        assert!(!args(Some(true), true).unwrap().contains("-y"));
    }

    fn ended_notes() -> u32 {
        cli::ENDED_NOTES.with(std::cell::Cell::get)
    }

    #[tokio::test]
    async fn a_run_refused_for_another_services_session_waits_for_its_own() {
        // CLI 2.3.0 with `--service` and a session of the other service, both
        // ways: refused, and read as that, not as an ended session.
        for name in ["ls-other-service.json", "ls-other-service-movistar.json"] {
            let envelope: Envelope<Item, serde_json::Value> = cli2_envelope(name);
            let error = envelope.error.clone().unwrap();
            assert!(error.other_service(), "{name}");
            let notes = ended_notes();
            // A job's run (`run_job`): its steps stop as at an ended
            // session, and it is told the session is another service's.
            let (said, other_service) =
                cli::for_service(Service::O2, async { envelope.into_result().map(|_| ()) }).await;
            assert_eq!(said, Err(SESSION_EXPIRED.into()));
            assert!(other_service, "{name}");
            // Not noted as ended: a session that renews itself would
            // otherwise ask for a login it doesn't need.
            assert_eq!(ended_notes(), notes, "{name}");
        }
        // An ended session is still one.
        let expired: Envelope<Item, serde_json::Value> = cli2_envelope("error-session-expired.json");
        let notes = ended_notes();
        let (said, other_service) =
            cli::for_service(Service::O2, async { expired.into_result().map(|_| ()) }).await;
        assert_eq!(said, Err(SESSION_EXPIRED.into()));
        assert!(!other_service);
        assert_eq!(ended_notes(), notes + 1);
        // `status` for the other service refuses that session too since
        // CLI 2.3.2 (it said there was none): read as the other service's.
        // The app never says `--service` to it (`cli::with_service`), so
        // that `status` tells whose the session is.
        let status: Envelope<AccountItem, StatusSummary> =
            cli2_envelope("status-other-service.json");
        let error = status.error.clone().unwrap();
        assert!(error.other_service() && !error.session_unreadable());
        assert_eq!(error.exit_code, Some(4));
    }

    #[test]
    fn a_failed_login_leaves_a_session_that_renews_itself() {
        // CLI 2.3.0: cookies the service refuses, with a session of the
        // CLI's app login stored, which stays.
        let exit = cli::CliExit {
            code: 4,
            output: cli::CliOutput {
                stdout: cli2_fixture("login-refused.json"),
                stderr: String::new(),
            },
        };
        let notes = ended_notes();
        let error = login_result(&exit).unwrap_err();
        assert_eq!(error, SESSION_EXPIRED);
        assert_eq!(
            login_error(Service::O2, error),
            "O2 Cloud no ha aceptado el inicio de sesión. Vuelve a intentarlo."
        );
        // Not noted: the session there was isn't over because a login
        // failed (`status` then still lets it renew itself).
        assert_eq!(ended_notes(), notes);
        // What any other command's error does note.
        let envelope: Envelope<Item, serde_json::Value> = cli2_envelope("login-refused.json");
        assert!(envelope.into_result().is_err());
        assert_eq!(ended_notes(), notes + 1);
        // A login that went well.
        let ok = cli::CliExit {
            code: 0,
            output: cli::CliOutput {
                stdout: cli2_fixture("login-movistar.json"),
                stderr: String::new(),
            },
        };
        assert_eq!(login_result(&ok), Ok(()));
    }

    fn uploaded(sha256: &str, name: &str) -> NewUpload {
        NewUpload {
            sha256: sha256.into(),
            size: 10,
            name: name.into(),
            captured_at: None,
            source: "file".into(),
            folder_id: Some(7),
            folder_path: "/Viajes".into(),
            remote_id: Some(70),
            remote_name: name.into(),
        }
    }

    #[tokio::test]
    async fn the_exported_original_goes_when_its_task_is_aborted() {
        let dir = std::env::temp_dir().join(format!("o2cloud-export-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("IMG_0001.HEIC"), b"original").unwrap();
        let guard = RemoveOnDrop(dir.clone());
        let task = tokio::spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        });
        tokio::task::yield_now().await;
        assert!(dir.exists());
        task.abort();
        let _ = task.await;
        assert!(!dir.exists());
    }

    #[tokio::test]
    async fn what_an_upload_sent_is_recorded_however_it_ends() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sent_to = |seen: &Arc<std::sync::Mutex<Vec<(usize, Vec<u64>)>>>| {
            let seen = seen.clone();
            SentFiles::recording(move |uploads, ids| seen.lock().unwrap().push((uploads.len(), ids)))
        };
        // It returns (an early return, `SESSION_EXPIRED`, is the same).
        {
            let mut sent = sent_to(&seen);
            sent.uploads.push(uploaded("aa", "a.jpg"));
            sent.photos_ids.push(9);
        }
        assert_eq!(*seen.lock().unwrap(), [(1, vec![9])]);
        // The task is aborted while it waits on the next file.
        let mut sent = sent_to(&seen);
        sent.uploads.push(uploaded("bb", "b.jpg"));
        let task = tokio::spawn(async move {
            let _sent = sent;
            std::future::pending::<()>().await;
        });
        tokio::task::yield_now().await;
        task.abort();
        let _ = task.await;
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert_eq!(seen.lock().unwrap()[1].0, 1);
    }

    #[test]
    fn records_uploads_in_the_library_of_the_jobs_service() {
        let dir = std::env::temp_dir().join(format!("o2cloud-libraries-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let o2_file = dir.join(library::library_file(Service::O2));
        let movistar_file = dir.join(library::library_file(Service::Movistar));
        // The session moved to Movistar Cloud while an O2 Cloud job
        // uploaded: the library loaded is Movistar Cloud's.
        let mut current = UploadLibrary::load_from(movistar_file.clone(), Service::Movistar);
        let into_current = add_uploads_for(&mut current, Service::O2, None, vec![uploaded("aa", "a.jpg")], Vec::new(), || {
            UploadLibrary::load_from(o2_file.clone(), Service::O2)
        })
        .unwrap();
        assert!(!into_current);
        assert!(current.lookup_hash("aa").is_none());
        assert!(!movistar_file.exists());
        // In O2 Cloud's, on disk, its snapshot left for its next sync.
        let o2 = UploadLibrary::load_from(o2_file.clone(), Service::O2);
        assert_eq!(o2.lookup_hash("aa").unwrap().copies[0].folder_path, "/Viajes");
        assert!(o2.pending_snapshot());
        // A Movistar Cloud job's go into the library loaded, Movistar's.
        let into_current = add_uploads_for(&mut current, Service::Movistar, None, vec![uploaded("bb", "b.jpg")], Vec::new(), || {
            panic!("the library loaded is this service's")
        })
        .unwrap();
        assert!(into_current);
        assert!(current.lookup_hash("bb").is_some());
        assert!(UploadLibrary::load_from(movistar_file, Service::Movistar)
            .lookup_hash("bb")
            .is_some());
        assert!(UploadLibrary::load_from(o2_file, Service::O2)
            .lookup_hash("bb")
            .is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sync_without_one_of_the_snapshots_is_not_done() {
        // Never saved: nothing is written there.
        let file = std::env::temp_dir().join(format!("o2cloud-sync-{}.json", uuid::Uuid::new_v4()));
        let mut library = UploadLibrary::load_from(file, Service::O2);
        let downloaded = |hash: &str| {
            vec![(
                format!("library-b-{hash}.json"),
                library::SnapshotState { id: 1, size: 2 },
                library::LibrarySnapshot {
                    version: 1,
                    device_id: "device-b".into(),
                    created_at: 1,
                    entries: vec![library::LibraryEntry {
                        sha256: hash.into(),
                        size: 10,
                        sources: Vec::new(),
                        copies: Vec::new(),
                    }],
                    photos_ids: Vec::new(),
                },
            )]
        };
        let remote = |names: &[&str]| -> HashSet<String> {
            names.iter().map(|name| name.to_string()).collect()
        };
        let both = remote(&["library-b-aa.json", "library-b-bb.json"]);
        // One of the two couldn't be downloaded: the other is merged, and
        // the library isn't taken as synced, so the next sync asks again.
        merge_synced(&mut library, downloaded("aa"), &both, 9, false);
        assert!(library.lookup_hash("aa").is_some());
        assert_eq!(library.folder_id(), Some(9));
        assert!(library.last_sync().is_none());
        // It came with the next one.
        merge_synced(&mut library, downloaded("bb"), &both, 9, true);
        assert!(library.lookup_hash("bb").is_some());
        assert!(library.last_sync().is_some());
        // A snapshot no longer in the account is no longer in the books.
        merge_synced(&mut library, Vec::new(), &remote(&["library-b-bb.json"]), 9, true);
        let kept: Vec<&String> = library.snapshots().keys().collect();
        assert_eq!(kept, ["library-b-bb.json"]);
    }

    #[test]
    fn compaction_records_the_new_snapshot_and_forgets_the_old_ones() {
        let file =
            std::env::temp_dir().join(format!("o2cloud-compact-{}.json", uuid::Uuid::new_v4()));
        let mut library = UploadLibrary::load_from(file.clone(), Service::O2);
        let old = [
            (101, "library-device-a-1-a1b2c3d4.json".to_string()),
            (102, "library-device-a-2-b2c3d4e5.json".to_string()),
        ];
        for (id, name) in &old {
            library.remember_snapshot(
                name.clone(),
                library::SnapshotState { id: *id, size: 10 },
            );
        }
        let new_name = "library-device-a-3-c3d4e5f6.json".to_string();
        record_uploaded_snapshot(
            &mut library,
            9,
            new_name.clone(),
            Some(103),
            30,
            &old,
            0,
            true,
        );
        let snapshots = library.snapshots();
        assert_eq!(snapshots.len(), 1);
        let state = &snapshots[&new_name];
        assert_eq!((state.id, state.size), (103, 30));
        assert_eq!(library.folder_id(), Some(9));
        assert!(!library.pending_snapshot());
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn parts_of_another_services_upload_stay_in_its_account() {
        // A job from before 1.1 is O2 Cloud's: with a Movistar Cloud session
        // its parts can't go to the trash (their IDs are O2 Cloud's).
        assert!(!parts_reachable(Service::O2, None, Some(Service::Movistar), None));
        assert!(!parts_reachable(Service::Movistar, None, Some(Service::O2), None));
        assert!(parts_reachable(Service::O2, None, Some(Service::O2), None));
        // Not known yet: tried, for its service (the CLI refuses another's).
        assert!(parts_reachable(Service::Movistar, None, None, None));
        // The same service, another phone: that is another account too.
        let (a, b) = (Some("600000001"), Some("600000002"));
        assert!(!parts_reachable(Service::O2, a, Some(Service::O2), b));
        assert!(parts_reachable(Service::O2, a, Some(Service::O2), a));
        assert!(parts_reachable(Service::O2, None, Some(Service::O2), b));
        assert!(parts_reachable(Service::O2, a, Some(Service::O2), None));
        // Said to the front with the account that keeps them.
        let mut cleanup = Cleanup::default();
        cleanup.kept_in(Service::O2, 2);
        assert_eq!(
            serde_json::to_value(&cleanup).unwrap(),
            serde_json::json!({"trashed": 0, "kept": 2, "kept_in": "o2", "pending": 0})
        );
        assert_eq!(
            serde_json::to_value(Cleanup::default()).unwrap(),
            serde_json::json!({"trashed": 0, "kept": 0, "pending": 0})
        );
    }

    #[test]
    fn a_removed_job_leaves_what_another_job_has_on_the_disk() {
        use crate::queue::{Job, JobSpec, JobState};
        let job = |id: &str, spec: &str, state: JobState| {
            let spec: JobSpec = serde_json::from_str(spec).unwrap();
            let mut job = Job::new(id.into(), spec, id.into(), 0, None);
            job.state = state;
            job
        };
        let zip = |id: &str, path: &str, to: u64, state: JobState| {
            job(
                id,
                &format!(
                    r#"{{"kind":"upload_path","path":"{path}","folder_id":{to},"folder_path":"/F","zip":true}}"#
                ),
                state,
            )
        };
        // A folder's zip is one, wherever it goes: removing (or clearing)
        // one of its jobs leaves it while another is making or sending it,
        // or may be retried.
        let gone = zip("a", "/disk/Documentos", 1, JobState::Done);
        for state in [JobState::Running, JobState::Queued, JobState::Waiting, JobState::Failed] {
            let other = zip("b", "/disk/Documentos", 2, state);
            assert!(local_work_shared(&[other], &gone), "{state:?}");
        }
        // Not for one that is done, for another folder's, for a plain
        // upload of that folder, nor for itself.
        assert!(!local_work_shared(
            &[
                zip("b", "/disk/Documentos", 2, JobState::Done),
                zip("c", "/disk/Fotos", 1, JobState::Queued),
                job(
                    "d",
                    r#"{"kind":"upload_path","path":"/disk/Documentos","folder_id":1,"folder_path":"/F"}"#,
                    JobState::Queued,
                ),
                gone.clone(),
            ],
            &gone
        ));
        // A download to the same file: what it has received is its own.
        let download = |id: &str, dest: &str, state: JobState| {
            job(
                id,
                &format!(
                    r#"{{"kind":"download","args":{{"id":1,"name":"a.bin","dest":"{dest}","chunked":false}}}}"#
                ),
                state,
            )
        };
        let gone = download("a", "/disk/a.bin", JobState::Failed);
        assert!(local_work_shared(
            &[download("b", "/disk/a.bin", JobState::Running)],
            &gone
        ));
        assert!(!local_work_shared(
            &[
                download("b", "/disk/a.bin", JobState::Done),
                download("c", "/disk/b.bin", JobState::Running),
            ],
            &gone
        ));
    }

    #[test]
    fn reuses_the_whole_account_listing_only_for_its_service() {
        let file = |id| RemoteFile {
            id,
            name: format!("{id}.jpg"),
            size: Some(1),
            date: None,
            added: None,
            path: None,
        };
        let cache = AllFilesCache {
            at: Some(Instant::now()),
            files: vec![file(1)],
            service: Some(Service::O2),
        };
        assert_eq!(cache.fresh(Some(Service::O2), ALL_FILES_TTL).unwrap()[0].id, 1);
        assert!(cache.fresh(Some(Service::Movistar), ALL_FILES_TTL).is_none());
        assert!(cache.fresh(None, ALL_FILES_TTL).is_none());
        assert!(cache.fresh(Some(Service::O2), Duration::ZERO).is_none());
        assert!(AllFilesCache::default().fresh(Some(Service::O2), ALL_FILES_TTL).is_none());
    }

    #[test]
    fn session_is_active_only_when_o2_accepts_it() {
        let status = |stdout: &str| {
            let envelope = crate::cli_schema::parse_envelope(stdout).unwrap();
            session_status(envelope, stdout.to_string(), false)
        };
        let active = status(
            r#"{"schema":2,"command":"status","run":null,"items":[{"kind":"account","logged_in":true,"phone":"+34600000000","since":"2026-10-30T00:00:00Z","renews_silently":true,"login":"app","stored":"file","profile":null,"session":"active"}],"summary":{"storage":{"quota":10995116277760,"used":1073741824,"free":10994042535936,"trash":5368709120,"nolimit":false}}}"#,
        );
        assert!(active.logged_in);
        assert_eq!(active.phone.as_deref(), Some("+34600000000"));
        assert_eq!(active.since.as_deref(), Some("2026-10-30T00:00:00Z"));
        assert!(active.renews_silently);
        assert_eq!(active.login.as_deref(), Some("app"));
        assert_eq!(active.stored.as_deref(), Some("file"));
        assert_eq!(active.profile, None);
        assert!(active.raw.contains("\"account\""));
        let storage = active.storage.unwrap();
        assert_eq!(storage.used, 1073741824);
        assert_eq!(storage.quota, 10995116277760);
        // The CLI's `trash` is what the front reads as `softdeleted`.
        assert_eq!(storage.softdeleted, 5368709120);
        let front = serde_json::to_value(&storage).unwrap();
        assert_eq!(front["softdeleted"], 5368709120u64);
        assert!(front.get("trash").is_none());

        let expired = status(
            r#"{"schema":2,"command":"status","run":null,"items":[{"kind":"account","logged_in":true,"phone":"+34600000000","since":null,"renews_silently":false,"login":"web","stored":"keychain","profile":"work","session":"expired"}],"summary":{"storage":null}}"#,
        );
        assert!(!expired.logged_in);
        assert_eq!(expired.session.as_deref(), Some("expired"));
        assert_eq!(expired.stored.as_deref(), Some("keychain"));
        assert_eq!(expired.profile.as_deref(), Some("work"));
        assert!(expired.storage.is_none());

        let not_logged = status(
            r#"{"schema":2,"command":"status","run":null,"items":[{"kind":"account","logged_in":false}],"summary":{}}"#,
        );
        assert!(!not_logged.logged_in);
        assert!(not_logged.storage.is_none());
        // No item at all: not logged in either.
        let empty = status(r#"{"schema":2,"command":"status","run":null,"items":[],"summary":{}}"#);
        assert!(!empty.logged_in);
    }

    #[test]
    fn reads_the_quota_summary() {
        let stdout = r#"{"schema":2,"command":"quota","run":null,"items":[],"summary":{"quota":10995116277760,"used":1073741824,"free":10994042535936,"trash":2048,"nolimit":false,"limits":{"trash_expiry_minutes":43200,"folder_move_items":null,"folder_delete_items":null,"max_upload_mb":4096}}}"#;
        let quota: Envelope<serde_json::Value, CliStorage> =
            crate::cli_schema::parse_envelope(stdout).unwrap();
        let quota = StorageSpace::from(quota.summary);
        assert_eq!((quota.quota, quota.used), (10995116277760, 1073741824));
        assert_eq!((quota.free, quota.softdeleted), (10994042535936, 2048));
        assert!(!quota.nolimit);
        // A plan with no limit; the front reads the same names as before.
        let stdout = r#"{"schema":2,"command":"quota","run":null,"items":[],"summary":{"quota":0,"used":5,"free":0,"trash":0,"nolimit":true,"limits":{}}}"#;
        let quota: Envelope<serde_json::Value, CliStorage> =
            crate::cli_schema::parse_envelope(stdout).unwrap();
        let front = serde_json::to_value(StorageSpace::from(quota.summary)).unwrap();
        assert_eq!(
            front,
            serde_json::json!({"quota":0,"used":5,"free":0,"softdeleted":0,"nolimit":true})
        );
    }

    /// What CLI 2.2.0 wrote (tests/fixtures/cli2, MANIFEST.md there).
    fn cli2_fixture(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[test]
    fn reads_status_and_quota_as_cli_2_2_writes_them() {
        let status = |name: &str| {
            let stdout = cli2_fixture(name);
            let envelope = crate::cli_schema::parse_envelope(&stdout).unwrap();
            session_status(envelope, stdout, false)
        };
        let active = status("status.json");
        assert!(active.logged_in);
        assert_eq!(active.login.as_deref(), Some("web"));
        assert_eq!(active.stored.as_deref(), Some("file"));
        let storage = active.storage.unwrap();
        assert_eq!((storage.used, storage.softdeleted), (5002269872, 2650000));
        // `status` exits 0 for an expired session or none: not an error.
        let expired = status("status-expired.json");
        assert!(!expired.logged_in);
        assert_eq!(expired.session.as_deref(), Some("expired"));
        assert!(expired.storage.is_none());
        let logged_out = status("status-logged-out.json");
        assert!(!logged_out.logged_in);
        assert!(logged_out.storage.is_none());

        let quota: Envelope<serde_json::Value, CliStorage> =
            crate::cli_schema::parse_envelope(&cli2_fixture("quota.json")).unwrap();
        let quota = StorageSpace::from(quota.summary);
        assert_eq!((quota.quota, quota.free), (1099511627776, 1094509357904));
        assert_eq!(quota.softdeleted, 2650000);
    }
}
