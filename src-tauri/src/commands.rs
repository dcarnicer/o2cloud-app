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
use crate::library::{self, NewUpload, UploadLibrary};
use crate::photos;
use crate::transfer::{self, ExistingFiles, UploadOutcome};
use crate::types::{
    AppSettings, CliInfo, CliRelease, Face, Location, LogicalFile, LogicalListing, LsResponse,
    MkdirOutput, RemoteFile, RemoteFolder, SessionStatus, Slide, SongTags, StatusOutput,
    StorageSpace, Track, TransferProgress, VirtualFolder,
};
use crate::zipper;
use sha2::Digest;

/// Each `rm` lists the whole account before deleting; a few at a time keeps
/// a chunked file's delete short without flooding O2.
const PARALLEL_DELETES: usize = 3;

/// The whole-account listing (`ls -a --json`), reused for a few minutes.
#[derive(Default)]
struct AllFilesCache {
    at: Option<Instant>,
    files: Vec<RemoteFile>,
}

pub struct AppState {
    pub cli: CliManager,
    pub settings: RwLock<AppSettings>,
    pub library: RwLock<UploadLibrary>,
    listings: ListingCache,
    /// Uploads and downloads, saved and run in order (see `queue`).
    pub queue: crate::queue::Queue,
    /// One library sync at a time.
    library_sync_lock: Mutex<()>,
    all_files: RwLock<AllFilesCache>,
    /// The IDs of the files in the root folder itself (see `CameraFilter`),
    /// and when they were listed.
    root_folder_files: RwLock<Option<(Instant, HashSet<u64>)>>,
}

impl AppState {
    /// Forget every listing kept, on disk and in memory («Vaciar caché»).
    pub fn forget_listings(&self) {
        self.listings.clear();
        self.forget_account_files();
    }

    /// Forget the whole account's listing kept in memory (Cámara, Inicio).
    pub fn forget_account_files(&self) {
        cli::forget_cached_runs();
        *self.all_files.write().unwrap() = AllFilesCache::default();
        *self.root_folder_files.write().unwrap() = None;
    }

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
            library: RwLock::new(UploadLibrary::load(app)),
            listings: ListingCache::load(listings),
            queue: crate::queue::Queue::load(app),
            library_sync_lock: Mutex::new(()),
            all_files: RwLock::new(AllFilesCache::default()),
            root_folder_files: RwLock::new(None),
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("settings.json"))
}

/// The window as the chosen theme: its title bar and what the page sees
/// as the system's (`prefers-color-scheme`).
pub fn apply_theme(app: &AppHandle, settings: &AppSettings) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(settings.window_theme());
        // The window's own colour, under the page while it loads: the
        // theme's, so a light theme doesn't start with a dark flash.
        let light = match settings.window_theme() {
            Some(theme) => theme == tauri::Theme::Light,
            None => window.theme().is_ok_and(|theme| theme == tauri::Theme::Light),
        };
        let background = if light {
            tauri::window::Color(0xf4, 0xf7, 0xfb, 0xff)
        } else {
            tauri::window::Color(0x0b, 0x12, 0x20, 0xff)
        };
        let _ = window.set_background_color(Some(background));
    }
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

fn normalize_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "/" {
        "/".into()
    } else if trimmed.starts_with('/') {
        trimmed.trim_end_matches('/').to_string()
    } else {
        format!("/{}", trimmed.trim_end_matches('/'))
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

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    if !["auto", "light", "dark"].contains(&settings.theme.as_str()) {
        settings.theme = "auto".into();
    }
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
    let args = vec!["status".to_string(), "--json".to_string()];
    let output = cli::run(app, path, &args).await?;
    let status = StatusOutput::from_run(&cli::parse_run(&output)?)?;
    let status = session_status(status, output.text().to_string());
    cli::note_session(status.logged_in);
    Ok(status)
}

fn session_status(status: StatusOutput, raw: String) -> SessionStatus {
    SessionStatus {
        logged_in: status.logged_in && status.session.as_deref() == Some("active"),
        raw,
        phone: status.phone,
        since: status.since,
        session: status.session,
        renews_silently: status.renews_silently,
        storage: status.storage,
        stored: status.stored,
    }
}

#[tauri::command]
pub async fn get_session_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SessionStatus, String> {
    let path = state.cli.path_or_err()?;
    fetch_session_status(&app, &path).await
}

/// Whether the CLI at `cli_path` has a session O2 accepts. `status` checks
/// without renewing it; any other command with an expired session tries to
/// open the CLI's login window, which `cli::run` stops.
async fn session_active(app: &AppHandle, cli_path: &Path) -> Result<bool, String> {
    Ok(fetch_session_status(app, cli_path).await?.logged_in)
}

/// Refuse a CLI command when the session is expired, before the CLI can try
/// to open its own login window and wait there.
pub(crate) async fn ensure_session(app: &AppHandle, cli_path: &Path) -> Result<(), String> {
    // Accepted moments ago: not asked again before every command.
    if cli::session_recently_active() || session_active(app, cli_path).await? {
        Ok(())
    } else {
        Err(SESSION_EXPIRED.into())
    }
}

#[tauri::command]
pub async fn login(app: AppHandle, state: State<'_, AppState>) -> Result<SessionStatus, String> {
    let path = state.cli.path_or_err()?;
    let (jsessionid, validationkey) = login_cookies(&app).await?;
    let args = vec!["login".to_string()];
    let env = [
        ("O2CLOUD_JSESSIONID", jsessionid.as_str()),
        ("O2CLOUD_VALIDATIONKEY", validationkey.as_str()),
    ];
    // If the CLI rejects the cookies it announces its own login window; the
    // runner stops it (that window crashes on macOS) and reports the expired
    // session. Here that means the cookies did not work.
    if let Err(error) = cli::run_with_env(&app, &path, &args, &env).await {
        if error == SESSION_EXPIRED {
            return Err("O2 Cloud no ha aceptado el inicio de sesión. Vuelve a intentarlo.".into());
        }
        return Err(error);
    }
    // Another account maybe: nothing of the last one is kept.
    state.forget_listings();
    fetch_session_status(&app, &path).await
}

/// The app's own login window. The CLI's winit login window crashes on macOS
/// when it loses key while the OAuth page is open (seen on macOS 27), which
/// made clicking outside it end the login; this one is a Tauri window.
const LOGIN_WINDOW: &str = "o2cloud-login";
const LOGIN_ERROR_URL: &str = "https://cloud.o2online.es/ui/html/oauth.html";

fn login_device_id() -> String {
    format!("web-{}", uuid::Uuid::new_v4().simple())
}

/// Open the O2 login page and wait until it has stored the session cookies.
/// The redirect at the end of OAuth sets `JSESSIONID` and `validationKey`;
/// the CLI validates and saves them, so its private API handling stays in one
/// place.
async fn login_cookies(app: &AppHandle) -> Result<(String, String), String> {
    let device_id = login_device_id();
    let url = tauri::Url::parse(&format!(
        "https://cloud.o2online.es/sapi/oauth/pkce/authorize?platform=web&deviceid={device_id}"
    ))
    .map_err(|e| e.to_string())?;

    if let Some(existing) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = existing.destroy();
    }
    let mut builder = WebviewWindowBuilder::new(app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("O2 Cloud — Iniciar sesión")
        .inner_size(480.0, 700.0)
        .center()
        .incognito(true);
    // Keep the login window above the app window: clicking the app while the
    // login is open must not hide it behind the main window.
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main).map_err(|e| e.to_string())?;
    }
    let window = builder
        .build()
        .map_err(|e| format!("No se pudo abrir la ventana de inicio de sesión: {e}"))?;

    let result = wait_for_cookies(app, &window).await;
    if let Some(window) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = window.destroy();
    }
    result
}

/// The O2 Cloud cookie `name`, preferring the `cloud.o2online.es` one. The
/// login pages on other Telefónica domains can set cookies with the same name,
/// and the CLI must receive the ones from the O2 Cloud host.
fn cloud_cookie(cookies: &[tauri::webview::Cookie<'static>], name: &str) -> Option<String> {
    let domain_is = |cookie: &&tauri::webview::Cookie<'static>, suffix: &str| {
        cookie
            .domain()
            .is_some_and(|domain| domain.trim_start_matches('.').eq_ignore_ascii_case(suffix))
    };
    let matching = || cookies.iter().filter(|cookie| cookie.name() == name);
    matching()
        .find(|cookie| domain_is(cookie, "cloud.o2online.es"))
        .or_else(|| {
            matching().find(|cookie| {
                cookie.domain().is_some_and(|domain| {
                    let domain = domain.trim_start_matches('.');
                    domain == "o2online.es" || domain.ends_with(".o2online.es")
                })
            })
        })
        .map(|cookie| cookie.value().to_string())
        .filter(|value| !value.is_empty())
}

async fn wait_for_cookies(
    app: &AppHandle,
    window: &tauri::WebviewWindow,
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
            cloud_cookie(&cookies, "JSESSIONID"),
            cloud_cookie(&cookies, "validationKey"),
        ) {
            return Ok((jsessionid, validationkey));
        }

        // A rejected login lands on the OAuth error page and never sets the
        // cookies. Give the cookie store a few polls first: a successful
        // login can also pass through this page on its way to O2's UI.
        let on_error_page = window
            .url()
            .map(|url| url.as_str().starts_with(LOGIN_ERROR_URL))
            .unwrap_or(false);
        if on_error_page {
            error_page_polls += 1;
            if error_page_polls >= 8 {
                return Err(
                    "O2 Cloud ha rechazado el inicio de sesión. Inténtalo de nuevo.".into(),
                );
            }
        } else {
            error_page_polls = 0;
        }

        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

#[tauri::command]
pub async fn logout(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let path = state.cli.path_or_err()?;
    cli::run(&app, &path, &vec!["logout".to_string()]).await?;
    cli::note_session(false);
    state.forget_listings();
    Ok(())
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
        args.push(id.to_string());
        format!("id:{id}")
    } else {
        let path = normalize_path(path.unwrap_or("/"));
        if path != "/" {
            args.push(path.clone());
        }
        format!("path:{path}")
    };

    let state = app.state::<AppState>();
    if !fresh && let Some(listing) = state.listings.get(&key) {
        return Ok(listing);
    }
    // With an expired session `ls` opens the CLI's own login window, which
    // crashes on macOS. Refuse before spawning it; the frontend then asks for
    // a new login with the app's window.
    ensure_session(app, cli_path).await?;
    let listing = LsResponse::from_run(&cli::run_json(app, cli_path, &args).await?)?;
    state.listings.put(key, listing.clone());
    Ok(CachedListing {
        listing,
        stale: false,
    })
}

/// How long a library sync is reused before checking O2 for new snapshots.
const LIBRARY_SYNC_TTL_MS: i64 = 120_000;
/// The whole-account listing takes 5.6 s the first time and 0.3 s after that
/// with CLI 0.12 on a 46k-file account.
const ALL_FILES_TTL: Duration = Duration::from_secs(300);
/// A folder view must not wait forever if the CLI or its pipes hang.
const LISTING_TIMEOUT: Duration = Duration::from_secs(90);
/// After this many own snapshots, publish a full one and drop the deltas.
const SNAPSHOT_COMPACT_AFTER: usize = 8;
/// Leave this much free beyond the original's size when Photos must download it.
const PHOTOS_FREE_SPACE_MARGIN: u64 = 128 * 1024 * 1024;

#[cfg(unix)]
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

async fn fetch_all_files(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    fresh: bool,
) -> Result<Vec<RemoteFile>, String> {
    if !fresh {
        let cache = state.all_files.read().unwrap();
        if let Some(at) = cache.at
            && at.elapsed() < ALL_FILES_TTL
        {
            return Ok(cache.files.clone());
        }
    }
    let args = vec!["ls".to_string(), "-a".to_string(), "--json".to_string()];
    // Same as `fetch_listing`: never let `ls` open the CLI login window.
    ensure_session(app, cli_path).await?;
    let files: Vec<RemoteFile> = cli::run_json(app, cli_path, &args)
        .await?
        .items_of("file")?;
    let files: Vec<RemoteFile> = files
        .into_iter()
        .filter(|file| {
            let path = file.path.as_deref().unwrap_or("");
            !library::is_internal_path(path) && !library::is_internal_name(&file.name)
        })
        .collect();
    *state.all_files.write().unwrap() = AllFilesCache {
        at: Some(Instant::now()),
        files: files.clone(),
    };
    Ok(files)
}

fn library_is_fresh(state: &AppState) -> bool {
    let library = state.library.read().unwrap();
    !library.pending_snapshot()
        && library
            .last_sync()
            .is_some_and(|last| library::now_ms() - last < LIBRARY_SYNC_TTL_MS)
}

async fn ensure_library_synced(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    force: bool,
) -> Result<(), String> {
    if !force && library_is_fresh(state) {
        return Ok(());
    }
    let _guard = state.library_sync_lock.lock().await;
    if !force && library_is_fresh(state) {
        return Ok(());
    }
    sync_library_inner(app, state, cli_path).await
}

async fn sync_library_inner(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
) -> Result<(), String> {
    let folder_id = library::ensure_folder(app, cli_path).await?;
    let remote_files = library::list_snapshots(app, cli_path, folder_id).await?;
    let known = state.library.read().unwrap().snapshots().clone();
    let mut downloaded = Vec::new();

    for file in &remote_files {
        let size = file.size.unwrap_or(0);
        if known
            .get(&file.name)
            .is_some_and(|state| state.id == file.id && state.size == size)
        {
            continue;
        }
        match library::download_snapshot(app, cli_path, file).await {
            Ok(snapshot) => downloaded.push((
                file.name.clone(),
                library::SnapshotState { id: file.id, size },
                snapshot,
            )),
            Err(_) => {
                // A corrupt or temporarily unavailable snapshot must not stop
                // the rest of the library from loading.
            }
        }
    }

    {
        let mut library = state.library.write().unwrap();
        for (name, snapshot_state, snapshot) in downloaded {
            library.merge_snapshot(snapshot);
            library.remember_snapshot(name, snapshot_state);
        }
        // Snapshots removed by compaction (or from another device) must not
        // stay in the local bookkeeping forever.
        let remote_names: HashSet<String> =
            remote_files.iter().map(|file| file.name.clone()).collect();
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
        library.mark_synced();
        library.save()?;
    }

    if state.library.read().unwrap().pending_snapshot() {
        upload_own_snapshot(app, state, cli_path, folder_id, None).await?;
    }
    Ok(())
}

async fn upload_own_snapshot(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    folder_id: u64,
    delta: Option<library::LibrarySnapshot>,
) -> Result<(), String> {
    let (full, device_id) = {
        let library = state.library.read().unwrap();
        (library.own_snapshot(), library.device_id().to_string())
    };
    let is_delta = delta.is_some();
    let mut snapshot = delta.unwrap_or_else(|| full.clone());
    if snapshot.entries.is_empty() {
        let mut library = state.library.write().unwrap();
        library.set_folder_id(folder_id);
        library.mark_snapshot_done();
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

    let mut library = state.library.write().unwrap();
    library.set_folder_id(folder_id);
    library.remember_snapshot(
        name,
        library::SnapshotState {
            id: reported_id.unwrap_or(0),
            size,
        },
    );
    for (_, old_name) in old {
        library.forget_snapshot(&old_name);
    }
    library.mark_snapshot_done();
    library.save()
}

/// One recording of the library at a time, in the order they came.
static LIBRARY_RECORDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `record_library_uploads` after the upload has returned; a failure is
/// told to the page as `library-warning`.
fn record_library_in_background(app: &AppHandle, cli_path: &Path, uploads: Vec<NewUpload>) {
    if uploads.is_empty() {
        return;
    }
    let app = app.clone();
    let cli_path = cli_path.to_path_buf();
    tauri::async_runtime::spawn(async move {
        let _turn = LIBRARY_RECORDING.lock().await;
        let state = app.state::<AppState>();
        if let Err(error) = record_library_uploads(&app, &state, &cli_path, uploads).await {
            let _ = app.emit(
                "library-warning",
                format!(
                    "Los archivos se han subido, pero no se ha podido actualizar la biblioteca: {error}"
                ),
            );
        }
    });
}

async fn record_library_uploads(
    app: &AppHandle,
    state: &AppState,
    cli_path: &Path,
    uploads: Vec<NewUpload>,
) -> Result<(), String> {
    if uploads.is_empty() {
        return Ok(());
    }
    // If a previous snapshot failed, publish a full one: a delta would leave
    // the earlier entries unpublished. Otherwise the batch is enough.
    let delta = {
        let library = state.library.read().unwrap();
        if library.pending_snapshot() {
            None
        } else {
            Some(library.snapshot_from_uploads(&uploads))
        }
    };
    {
        let mut library = state.library.write().unwrap();
        library.add_uploads(uploads);
        library.save()?;
    }
    // One snapshot writer at a time: another sync must not delete the file
    // this upload is about to remember.
    let _guard = state.library_sync_lock.lock().await;
    let folder_id = {
        let library = state.library.read().unwrap();
        library.folder_id()
    };
    let folder_id = match folder_id {
        Some(folder_id) => folder_id,
        None => library::ensure_folder(app, cli_path).await?,
    };
    upload_own_snapshot(app, state, cli_path, folder_id, delta).await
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

    /// A file stored in parts (the app's `name.o2part.NNN` + manifest, or
    /// the CLI's `name.001`…) is in the account's listing only as its
    /// parts. Index it whole too, by its own name and size, as a folder view
    /// shows it: otherwise a 6.5 GB video in two parts looks not uploaded.
    fn add_whole_files(&mut self, files: &[RemoteFile]) {
        let mut by_folder: HashMap<&str, Vec<RemoteFile>> = HashMap::new();
        for file in files {
            let name = file.name.as_str();
            let in_parts = name.ends_with(".o2manifest.json")
                || name.ends_with(".o2split.json")
                || transfer::split_part_name(name).is_some()
                || transfer::cli_part_name(name).is_some();
            if in_parts {
                let folder = folder_of(file.path.as_deref().unwrap_or("/"));
                by_folder.entry(folder).or_default().push(file.clone());
            }
        }
        for (folder, group) in by_folder {
            let (logical, _) = transfer::group_logical_files(group);
            for file in logical {
                if !file.chunked || file.incomplete || file.size == 0 {
                    continue;
                }
                let Some(id) = file
                    .manifest_id
                    .or(file.normal_id)
                    .or_else(|| file.parts.first().map(|p| p.id))
                else {
                    continue;
                };
                let path = join_path(folder, &file.name);
                self.paths.insert(path.clone());
                self.sizes.insert(file.size);
                self.by_name_size
                    .entry((file.name.clone(), file.size))
                    .or_default()
                    .push(RemoteFile {
                        id,
                        name: file.name,
                        size: Some(file.size),
                        date: file.date,
                        added: file.added,
                        path: Some(path),
                    });
            }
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

fn prune_library(state: &AppState, index: &RemoteIndex) -> Result<(), String> {
    let mut library = state.library.write().unwrap();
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
    ensure_library_synced(&app, &state, &cli_path, force.unwrap_or(false)).await?;
    Ok(state.library.read().unwrap().stats())
}

#[tauri::command]
pub async fn library_reconcile(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<library::LibraryStats, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    ensure_library_synced(&app, &state, &cli_path, true).await?;
    let files = fetch_all_files(&app, &state, &cli_path, true).await?;
    let index = RemoteIndex::new(&files);
    prune_library(&state, &index)?;

    // Publish the cleaned state so other devices don't keep merging copies
    // that no longer exist.
    let _guard = state.library_sync_lock.lock().await;
    let folder_id = {
        let library = state.library.read().unwrap();
        library.folder_id()
    };
    if let Some(folder_id) = folder_id {
        upload_own_snapshot(&app, &state, &cli_path, folder_id, None).await?;
    }
    Ok(state.library.read().unwrap().stats())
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
        ensure_session(&app, &cli_path).await?;
        let remote = library::list_snapshots(&app, &cli_path, folder_id).await?;
        for file in library::own_snapshot_files(&remote, &device_id) {
            library::delete_snapshot(&app, &cli_path, file.id).await?;
        }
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
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let _guard = state.library_sync_lock.lock().await;
    let files = fetch_all_files(&app, &state, &cli_path, true).await?;
    let cache_root = transfer::app_cache_dir(&app)?.join("manifests");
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
            file.id.to_string(),
            "-o".to_string(),
            destination.to_string_lossy().to_string(),
        ];
        if cli::run(&app, &cli_path, &args).await.is_err() {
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
            None => library::ensure_folder(&app, &cli_path).await?,
        };
        upload_own_snapshot(&app, &state, &cli_path, folder_id, None).await?;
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
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    ensure_library_synced(&app, &state, &cli_path, false).await?;
    let files = fetch_all_files(&app, &state, &cli_path, false).await?;
    let index = RemoteIndex::new(&files);
    prune_library(&state, &index)?;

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
    ensure_library_synced(&app, &state, &cli_path, false).await?;
    let index = if has_media_file {
        let files = fetch_all_files(&app, &state, &cli_path, false).await?;
        let index = RemoteIndex::new(&files);
        prune_library(&state, &index)?;
        Some(index)
    } else {
        None
    };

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
        face: None,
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
            face: None,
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
        let files: Vec<RemoteFile> = cli::run_json_cached(app, cli_path, &args)
            .await?
            .items_of("file")?;
        return Ok(media_listing(files));
    }
    let songs = shown_songs(cli_songs(app, cli_path).await?);
    let mut folders = music_albums(&songs);
    let files: Vec<RemoteFile> = songs.into_iter().map(|song| song.file).collect();
    folders.extend(music_folders(&files));
    let mut listing = media_listing(files);
    listing.virtual_folders = folders;
    Ok(listing)
}

/// A song as `o2cloud media music --json` lists it: the file, and its tags.
#[derive(serde::Deserialize)]
struct CliSong {
    #[serde(flatten)]
    file: RemoteFile,
    #[serde(flatten)]
    tags: SongTags,
}

async fn cli_songs(app: &AppHandle, cli_path: &Path) -> Result<Vec<CliSong>, String> {
    let args = vec![
        "media".to_string(),
        "music".to_string(),
        "--json".to_string(),
    ];
    cli::run_json_cached(app, cli_path, &args).await?.items_of("file")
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
                files: 0,
                size: 0,
            });
        entry.files += 1;
        entry.size += song.file.size.unwrap_or(0);
        entry.name = entry.name.or(song.tags.album.as_deref());
        entry.artist = entry.artist.or(song.tags.artist.as_deref());
    }
    albums
        .into_iter()
        .map(|((no_album, _, artist), album)| VirtualFolder {
            key: format!("media:music-album:{}", album.key),
            name: album.name.unwrap_or("Sin álbum").to_string(),
            files: album.files,
            size: album.size,
            kind: "music-album".into(),
            thumbnail: None,
            location: None,
            date: None,
            artist: if no_album {
                None
            } else if artist == VARIOUS_ARTISTS {
                Some("Varios artistas".into())
            } else {
                album.artist.map(String::from)
            },
            face: None,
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
/// without a number last.
fn album_listing(songs: Vec<CliSong>, key: &str) -> LogicalListing {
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
    listing
}

/// The songs in one of Música's folders (`folder`, as `/a/b`; `/` for the
/// root), not in its subfolders.
async fn music_folder_files(
    app: &AppHandle,
    cli_path: &Path,
    folder: &str,
) -> Result<LogicalListing, String> {
    let args = vec![
        "media".to_string(),
        "music".to_string(),
        "--json".to_string(),
    ];
    let files: Vec<RemoteFile> = cli::run_json_cached(app, cli_path, &args)
        .await?
        .items_of("file")?;
    let in_folder = files
        .into_iter()
        .filter(|f| folder_of(f.path.as_deref().unwrap_or("/")) == folder)
        .collect();
    Ok(media_listing(in_folder))
}

/// The folder a file is in, from its path: `/a/b/x.mp3` → `/a/b`,
/// `/x.mp3` → `/`.
fn folder_of(path: &str) -> &str {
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
                "O2 Cloud (raíz)".into()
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
            face: None,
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
    }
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
    let args = vec![
        "media".to_string(),
        "music".to_string(),
        "--json".to_string(),
    ];
    let songs = cli::run_json_cached(&app, &cli_path, &args).await?.items;
    Ok(tracks_of(songs))
}

fn tracks_of(songs: Vec<serde_json::Value>) -> Vec<Track> {
    // Each song's album, made from the same songs as in the list.
    let listed = shown_songs(
        songs
            .iter()
            .filter_map(|song| CliSong::deserialize(song).ok())
            .collect(),
    );
    let albums: HashMap<u64, String> = listed
        .iter()
        .map(|song| song.file.id)
        .zip(album_keys(&listed))
        .collect();
    songs
        .into_iter()
        .filter_map(|song| {
            let mut track: Track = serde_json::from_value(song).ok()?;
            let hidden = in_hidden_folder(track.path.as_deref());
            // Only O2's own HTTPS URLs reach the page.
            if hidden || !track.url.starts_with("https://cloud.o2online.es/") {
                return None;
            }
            track.album_key = albums.get(&track.id).cloned().unwrap_or_default();
            Some(track)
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
    let files = cli::run_json_cached(&app, &cli_path, &args)
        .await?
        .items_of("file")?;
    Ok(slides_of(SlideSource { files }))
}

#[derive(serde::Deserialize)]
struct SlideSource {
    #[serde(default)]
    files: Vec<SlideFile>,
}

#[derive(serde::Deserialize)]
struct SlideFile {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    date: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    preview: Option<String>,
}

fn slides_of(label: SlideSource) -> Vec<Slide> {
    label
        .files
        .into_iter()
        .filter(|f| f.kind.as_deref() != Some("video"))
        .filter_map(|f| {
            Some(Slide {
                id: f.id,
                name: f.name.unwrap_or_default(),
                date: f.date,
                // Only O2's own HTTPS URLs reach the page.
                preview: f
                    .preview
                    .filter(|u| u.starts_with("https://cloud.o2online.es/"))?,
            })
        })
        .collect()
}

/// A label as `o2cloud labels --json` describes it.
#[derive(serde::Deserialize)]
struct CliLabel {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
    id: u64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    count: u64,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    thumbnail: Option<String>,
    /// Its cover, larger (CLI 2.1).
    #[serde(default)]
    preview: Option<String>,
    /// A person's face in that cover (CLI 2.1).
    #[serde(default)]
    face: Option<CliFace>,
    #[serde(default)]
    location: Option<Location>,
}

#[derive(Deserialize)]
struct CliFace {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Only O2's own HTTPS URLs reach the page.
fn o2_url(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://cloud.o2online.es/"))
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
    let labels: Vec<CliLabel> = cli::run_json_cached(app, cli_path, &args)
        .await?
        .items_of("label")?;
    Ok(label_listing(kind, labels))
}

/// `label_folders`' listing from the CLI's labels.
fn label_listing(kind: &str, mut labels: Vec<CliLabel>) -> LogicalListing {
    // O2 keeps a place, a person or a moment after its photos are gone:
    // empty, with no cover and nothing to open.
    labels.retain(|label| label.count > 0);
    let mut warnings = Vec::new();
    if labels.is_empty() && kind == "people" {
        warnings.push(
            "O2 agrupa las caras solo si activas el reconocimiento facial en su web \
             (cloud.o2online.es), y tarda un tiempo en hacerlo."
                .to_string(),
        );
    }
    let virtual_folders = labels
        .into_iter()
        .map(|label| {
            let name = label.name.unwrap_or_else(|| label.id.to_string());
            VirtualFolder {
                key: format!("label:{}", label.id),
                name,
                files: label.count,
                size: 0,
                kind: format!("label-{kind}"),
                // The page shows a moment's day next to its name.
                date: label.date.filter(|_| kind == "moments"),
                thumbnail: o2_url(label.thumbnail),
                location: label.location,
                artist: None,
                face: label
                    .face
                    .zip(o2_url(label.preview))
                    .map(|(face, image)| Face {
                        image,
                        x: face.x,
                        y: face.y,
                        w: face.w,
                        h: face.h,
                    }),
            }
        })
        .collect();
    LogicalListing {
        path: "/".into(),
        folders: Vec::new(),
        files: Vec::new(),
        warnings,
        virtual_folders,
        stale: false,
    }
}

/// The photos and videos of the label `id`, as files of their own (they
/// stay where they are in O2's folders).
async fn label_files(app: &AppHandle, cli_path: &Path, id: &str) -> Result<LogicalListing, String> {
    let args = vec!["labels".to_string(), id.to_string(), "--json".to_string()];
    let files: Vec<RemoteFile> = cli::run_json_cached(app, cli_path, &args)
        .await?
        .items_of("file")?;
    let named = files.into_iter().filter(|f| !f.name.is_empty()).collect();
    let (files, warnings) = transfer::group_logical_files(named);
    Ok(LogicalListing {
        path: "/".into(),
        folders: Vec::new(),
        files,
        warnings,
        virtual_folders: Vec::new(),
        stale: false,
    })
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
        // «Recargar»: asked to O2 again, not answered from what was kept.
        if fresh == Some(true) {
            cli::forget_cached_runs();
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
    if let Some(kind) = virtual_path
        .as_deref()
        .and_then(|v| v.strip_prefix("media:"))
    {
        return media_files(&app, &cli_path, kind).await;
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
            files.retain(is_camera);
            virtual_folders = year_folders(&files);
            files.clear();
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
                        face: None,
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
    })
}

/// Create `name` in `parent_path`, or find it if it already exists. The
/// flag says whether it was created (so it is known to be empty).
async fn create_folder_inner(
    app: &AppHandle,
    cli_path: &Path,
    parent_path: &str,
    name: &str,
) -> Result<(RemoteFolder, bool), String> {
    let parent_path = normalize_path(parent_path);
    let target = join_path(&parent_path, name);
    // `-p` reports an existing folder (with its id) instead of failing.
    let args = vec![
        "mkdir".to_string(),
        "-p".to_string(),
        "--json".to_string(),
        target,
    ];
    let output = cli::run(app, cli_path, &args)
        .await
        .map_err(|err| explain_folder_limit(&err))?;
    let created = MkdirOutput::from_run(&cli::parse_run(&output)?)?;
    let folder = RemoteFolder {
        id: created.id,
        name: name.to_string(),
        files: 0,
        size: 0,
    };
    Ok((folder, created.created))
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
) -> Result<CreatedFolder, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let (folder, created) = create_folder_inner(&app, &cli_path, &parent_path, &name).await?;
    let parent_path = normalize_path(&parent_path);

    // A folder created by this command is empty, so opening it does not need
    // another whole-account `ls` (up to a minute on a large account).
    let folder_path = join_path(&parent_path, &name);
    if created {
        let empty = LsResponse {
            path: folder_path.clone(),
            folders: Vec::new(),
            files: Vec::new(),
        };
        state
            .listings
            .put(format!("id:{}", folder.id), empty.clone());
        state.listings.put(format!("path:{folder_path}"), empty);
    }

    // Update the parent's cached listing instead of clearing every listing:
    // a new folder only changes the folder it was created in.
    let mut parent_keys = vec![format!("path:{parent_path}")];
    if let Some(id) = parent_id {
        parent_keys.push(format!("id:{id}"));
    }
    for key in parent_keys {
        state.listings.update(&key, |listing| {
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

#[derive(Serialize)]
pub struct UploadSummary {
    pub uploaded: u64,
    /// Already in O2 with the same name and size, so not uploaded again.
    pub skipped: u64,
    /// Left out of a folder because O2 never takes them (`o2_refuses`).
    pub left_out: u64,
    pub failed: Vec<String>,
    /// Files O2 already has with the same name and another size, as the
    /// CLI described them (`local`, `name`, `size`, `modified`, `cloud`):
    /// not uploaded, for the user to choose to overwrite or skip.
    pub conflicts: Vec<serde_json::Value>,
    /// The uploads succeeded but the shared library could not be updated.
    pub library_warning: Option<String>,
}

impl UploadSummary {
    /// Count a failed upload of `local` (shown as `label`): a conflict if
    /// that's what it was, with the path to upload again if asked.
    fn fail(&mut self, label: &str, local: Option<&str>, err: &str) {
        match (transfer::conflict_of(err), local) {
            (Some(mut conflict), Some(local)) => {
                conflict["local"] = local.into();
                self.conflicts.push(conflict);
            }
            (Some(conflict), None) => self.failed.push(format!(
                "{label}: {}",
                transfer::conflict_message(&conflict)
            )),
            (None, _) => self.failed.push(format!("{label}: {err}")),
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
/// MED-1050), and `.tmp` files (MED-1000, whatever is in them).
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

/// Every folder of the account (`find ""` lists them all, with their paths,
/// in one call), without its files.
#[derive(Deserialize)]
struct AccountFolders {
    #[serde(default)]
    folders: Vec<FoundFolder>,
}

impl AccountFolders {
    fn from_run(run: &cli::Run) -> Result<Self, String> {
        Ok(Self {
            folders: run.items_of("folder")?,
        })
    }
}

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
    Some(format!(
        "No cabe: esta subida necesita {} nuevas en O2, pero la cuenta ya tiene {}{trash}, y O2 \
         no deja pasar de {} (FOL-1035): se pararía a medias. Súbela como .zip (Subir › \
         Carpeta como .zip…), sube menos carpetas a la vez, o haz hueco borrando carpetas y \
         vaciando la papelera.",
        plural_es(new, "carpeta", "carpetas"),
        plural_es(live, "carpeta", "carpetas"),
        thousands(MAX_FOLDERS),
    ))
}

/// `count` and the word, with Spanish thousands («9.884 carpetas»).
fn plural_es(count: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        thousands(count),
        if count == 1 { one } else { many }
    )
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
/// its own way). If the account can't be listed, the upload goes ahead.
async fn check_folder_room(
    app: &AppHandle,
    cli_path: &Path,
    root: &Path,
    target_path: &str,
    root_name: &str,
    dirs: &[&PathBuf],
) -> Result<(), String> {
    let args = vec!["find".to_string(), String::new(), "--json".to_string()];
    let account = match cli::run_json(app, cli_path, &args)
        .await
        .and_then(|run| AccountFolders::from_run(&run))
    {
        Ok(account) => account,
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
    let live = account.folders.iter().filter(|f| f.path != "/").count();
    // The trash only if it can make the difference.
    let trashed = if live + new > MAX_FOLDERS {
        0
    } else {
        let args = vec!["trash".to_string(), "--json".to_string()];
        cli::run_json(app, cli_path, &args)
            .await
            .and_then(|run| TrashListing::from_run(&run))
            .map(|listing| {
                listing
                    .items
                    .iter()
                    .filter(|item| item.kind == "folder")
                    .count()
            })
            .unwrap_or(0)
    };
    match folder_room_problem(live, trashed, new) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// What a folder upload from `root` will find in it.
#[derive(Debug, Default)]
struct FolderScan {
    /// Files it sends.
    files: u64,
    /// Files it leaves out because O2 never takes them (`o2_refuses`),
    /// there or in a folder below.
    left_out: u64,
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
    format!(
        "No se han subido {files} que O2 no acepta: temporales .tmp y metadatos de \
         FrontPage (carpetas {FRONTPAGE_METADATA}). O2 {them} rechaza siempre."
    )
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
            folders: created.then(Vec::new),
        }
    }

    /// The subfolder named `name` (however its accents are encoded), if
    /// there is one.
    async fn folder_named(
        &mut self,
        app: &AppHandle,
        cli_path: &Path,
        name: &str,
    ) -> Option<RemoteFolder> {
        if self.folders.is_none() {
            self.load(app, cli_path).await;
        }
        let key = transfer::name_key(name);
        self.folders
            .as_ref()?
            .iter()
            .find(|folder| transfer::name_key(&folder.name) == key)
            .cloned()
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
        // Without a listing nothing is skipped; the upload still goes.
        let (files, folders) = listing
            .map(|listing| (listing.listing.files, listing.listing.folders))
            .unwrap_or_default();
        self.logical = Some(transfer::logical_files_existing(&files));
        self.existing = Some(transfer::existing_files(&files));
        self.folders = Some(folders);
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
    state.listings.mark_all_stale();
    state.all_files.write().unwrap().at = None;
    *state.root_folder_files.write().unwrap() = None;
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
        let ids = || {
            file.normal_id
                .into_iter()
                .chain(file.parts.iter().map(|part| part.id))
        };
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
    let cached = state
        .root_folder_files
        .read()
        .unwrap()
        .as_ref()
        .filter(|(at, _)| !fresh && at.elapsed() < ROOT_FOLDER_FILES_TTL)
        .map(|(_, ids)| ids.clone());
    let in_root_folder = match cached {
        Some(ids) => ids,
        None => {
            let args = vec![
                "ls".to_string(),
                "/".to_string(),
                "--folder-only".to_string(),
                "--json".to_string(),
            ];
            let listing = cli::run_json(app, cli_path, &args)
                .await
                .and_then(|run| LsResponse::from_run(&run))
                .ok()?;
            let ids: HashSet<u64> = listing.files.iter().map(|file| file.id).collect();
            *state.root_folder_files.write().unwrap() = Some((Instant::now(), ids.clone()));
            ids
        }
    };
    let (photos_ids, photos_names) = state.library.read().unwrap().photos_in_root();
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

fn library_copy_folder(state: &AppState, sha256: &str) -> Option<String> {
    state
        .library
        .read()
        .unwrap()
        .lookup_hash(sha256)
        .and_then(|entry| entry.copies.first().map(|copy| copy.folder_path.clone()))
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
        _ => transfer::OnConflict::Ask,
    };
    let cli_path = state.cli.path_or_err()?;
    ensure_session(app, &cli_path).await?;
    let mut summary = UploadSummary {
        uploaded: 0,
        skipped: 0,
        left_out: 0,
        failed: Vec::new(),
        conflicts: Vec::new(),
        library_warning: None,
    };
    let mut library_uploads = Vec::new();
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
                        library_uploads.push(upload);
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

        let root_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("carpeta")
            .to_string();
        let folder_transfer_id = transfer_id;
        let scan = scan_folder(&path);
        let (files_in_folder, left_out) = (scan.files, scan.left_out);
        summary.left_out += left_out;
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
        folder_progress(0, "scan", format!("0 de {files_in_folder} archivos"));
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
            Some(folder) => Ok((folder, false)),
            None => create_folder_inner(app, &cli_path, &target.path, &root_name).await,
        };
        let (root_folder, created) = match found {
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
                join_path(&target.path, &root_folder.name),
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
                let parent_path = parent_target.path.clone();
                // One there with that name (accents either way) is the one.
                let found = match parent_target.folder_named(app, &cli_path, &name).await {
                    Some(folder) => Ok((folder, false)),
                    None => create_folder_inner(app, &cli_path, &parent_path, &name).await,
                };
                match found {
                    Ok((folder, created)) => {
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
                            parent_path,
                        ) {
                            library_uploads.push(upload);
                        }
                    }
                    Err(err) if err == SESSION_EXPIRED => return Err(err),
                    Err(err) => {
                        let label = local.display().to_string();
                        summary.fail(&label, Some(&label), &err)
                    }
                }
                folder_done += 1;
                folder_progress(
                    folder_done,
                    "upload",
                    format!("{folder_done} de {files_in_folder} archivos"),
                );
            }
        }

        // A folder the disk couldn't give whole (it dropped out for a
        // moment) stops yielding its files: those never tried count as not
        // uploaded, so the folder doesn't look done and a retry sends them.
        let not_tried = files_in_folder.saturating_sub(folder_done + no_folder);
        if not_tried > 0 {
            summary.failed.push(format!(
                "{raw_path}: {not_tried} archivos sin subir: no se pudo leer la carpeta entera"
            ));
        }
        let folder_failed = summary.failed.len() - failed_before;
        let (phase, mut message) = if folder_failed == 0 && left_out > 0 {
            (
                "done",
                format!("Carpeta completada ({folder_done} archivos; {left_out} omitidos)"),
            )
        } else if folder_failed == 0 {
            (
                "done",
                format!("Carpeta completada ({folder_done} archivos)"),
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
        if empty_folders > 0 {
            message = format!(
                "{message}\nNo se han creado {empty_folders} carpetas sin nada que subir \
                 (Ajustes › «No crear carpetas vacías»)."
            );
        }
        folder_progress(folder_done, phase, message);
    }

    // The list shows the new files without waiting for this.
    record_library_in_background(app, &cli_path, library_uploads);
    invalidate_after_upload(state);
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
pub async fn photos_list(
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

fn safe_component(value: &str) -> String {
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

/// Export selected Photos originals (including iCloud-only ones) to the
/// app cache and upload them through the same queue and chunking as local
/// files. Files already in the target folder with the same name and size
/// are skipped before downloading them from iCloud.
async fn upload_photos(
    app: &AppHandle,
    state: &AppState,
    asset_ids: Vec<String>,
    folder_id: Option<u64>,
    folder_path: String,
    transfer_ids: Vec<String>,
    skip_known: Option<bool>,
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
    let mut summary = UploadSummary {
        uploaded: 0,
        skipped: 0,
        left_out: 0,
        failed: Vec::new(),
        conflicts: Vec::new(),
        library_warning: None,
    };
    let mut library_uploads = Vec::new();
    let skip_known = skip_known.unwrap_or(false);
    let mut target = UploadTarget::existing_folder(folder_id, normalize_path(&folder_path));
    let cache_root = transfer::app_cache_dir(app)?.join("photos");

    for (index, asset_id) in asset_ids.into_iter().enumerate() {
        let transfer_id = transfer_ids
            .get(index)
            .cloned()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let asset = match photos::asset(&asset_id).await {
            Ok(asset) => asset,
            Err(err) => {
                transfer::emit_failed(app, &transfer_id, "upload", &asset_id, &err);
                summary.failed.push(format!("{asset_id}: {err}"));
                continue;
            }
        };
        let name = photos::safe_file_name(&asset.name);

        if asset.size > 0 {
            let already_uploaded = {
                let existing = target.existing(app, &cli_path).await;
                transfer::already_uploaded(existing, &name, asset.size)
            };
            if already_uploaded || target.has_logical(&name, asset.size) {
                let _ = app.emit(
                    "transfer-progress",
                    TransferProgress {
                        id: transfer_id.clone(),
                        kind: "upload".into(),
                        name: name.clone(),
                        phase: "done".into(),
                        current: 1,
                        total: 1,
                        bytes_done: asset.size,
                        bytes_total: asset.size,
                        message: "Ya estaba en O2; no se vuelve a subir".into(),
                    },
                );
                summary.skipped += 1;
                continue;
            }
        }

        if asset.size > 0 {
            let needed = asset.size.saturating_add(PHOTOS_FREE_SPACE_MARGIN);
            if let Some(free) = free_disk_space(cache_root.parent().unwrap_or(&cache_root))
                && free < needed
            {
                let message = format!(
                    "Espacio libre insuficiente: se necesitan {} MB y quedan {} MB",
                    needed / (1024 * 1024),
                    free / (1024 * 1024)
                );
                transfer::emit_failed(app, &transfer_id, "upload", &name, &message);
                summary.failed.push(format!("{name}: {message}"));
                continue;
            }
        }

        let temp_root = cache_root.join(safe_component(&transfer_id));
        if let Err(err) = tokio::fs::create_dir_all(&temp_root).await {
            transfer::emit_failed(app, &transfer_id, "upload", &name, &err.to_string());
            summary.failed.push(format!("{name}: {err}"));
            continue;
        }
        let destination = temp_root.join(&name);

        if let Err(err) = photos::export(
            app.clone(),
            transfer_id.clone(),
            asset.clone(),
            destination.clone(),
        )
        .await
        {
            transfer::emit_failed(app, &transfer_id, "upload", &name, &err);
            summary.failed.push(format!("{name}: {err}"));
            let _ = tokio::fs::remove_dir_all(&temp_root).await;
            continue;
        }

        // Hashing is only worth it before the upload for files that read
        // quickly; for a large video the chunked upload computes the same
        // SHA-256 while splitting it anyway.
        let exported_size = std::fs::metadata(&destination)
            .map(|meta| meta.len())
            .unwrap_or(asset.size);
        let same_size_exists = state.library.read().unwrap().has_size(exported_size);
        let sha256 = if transfer::should_hash_before_upload(exported_size, same_size_exists) {
            transfer::sha256_file(&destination).await.ok()
        } else {
            None
        };
        if skip_known
            && let Some(hash) = &sha256
            && let Some(folder) = library_copy_folder(state, hash)
        {
            let _ = app.emit(
                "transfer-progress",
                TransferProgress {
                    id: transfer_id.clone(),
                    kind: "upload".into(),
                    name: name.clone(),
                    phase: "done".into(),
                    current: 1,
                    total: 1,
                    bytes_done: asset.size,
                    bytes_total: asset.size,
                    message: format!("Ya estaba en O2 en {folder}; no se vuelve a subir"),
                },
            );
            summary.skipped += 1;
            let _ = tokio::fs::remove_dir_all(&temp_root).await;
            continue;
        }

        partial
            .before_upload(&name, exported_size, folder_id, &target.path)
            .await;
        let existing = target.existing(app, &cli_path).await;
        match transfer::upload_one(
            app,
            &cli_path,
            &destination,
            folder_id,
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
                partial.done();
                summary.add(&receipt.outcome);
                if let Some(upload) = new_upload_from_receipt(
                    &receipt,
                    asset.name.clone(),
                    asset.date,
                    "photos",
                    folder_id,
                    target.path.clone(),
                ) {
                    library_uploads.push(upload);
                }
            }
            Err(err) if err == SESSION_EXPIRED => {
                let _ = tokio::fs::remove_dir_all(&temp_root).await;
                return Err(err);
            }
            Err(err) => summary.fail(&name, None, &err),
        }
        let _ = tokio::fs::remove_dir_all(&temp_root).await;
    }

    // The list shows the new files without waiting for this.
    record_library_in_background(app, &cli_path, library_uploads);
    invalidate_after_upload(state);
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
    // The save dialog asks before replacing; downloads into a chosen folder
    // never replace anything.
    let result = if !overwrite.unwrap_or(false) && dest.exists() {
        Err(format!("{} ya existe en esa carpeta", dest.display()))
    } else if cli_split.unwrap_or(false) {
        let target = match folder_path {
            Some(folder) if !folder.trim().is_empty() => transfer::join_remote_path(&folder, &name),
            _ => name.clone(),
        };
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
    if let Err(err) = &result {
        transfer::emit_failed(app, &transfer_id, "download", &name, err);
    }
    result
}

/// The thumbnail and preview of one file, from `o2cloud thumbnails`.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct FileThumbnail {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
    pub id: u64,
    /// O2's kind: "picture", "video", "file"…
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub preview: Option<String>,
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
    let cli_path = state.cli.path_or_err()?;
    let mut args = vec!["thumbnails".to_string()];
    args.extend(ids.iter().take(THUMBNAILS_PER_CALL).map(u64::to_string));
    args.push("--json".into());
    let thumbnails: Vec<FileThumbnail> = cli::run_json(&app, &cli_path, &args)
        .await?
        .items_of("file")?;
    Ok(only_o2_links(thumbnails))
}

/// The account's videos' links, by file ID, to play one in the viewer.
/// They are signed and serve ranges: the video streams, nothing is saved.
#[tauri::command]
pub async fn video_urls(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<HashMap<u64, String>, String> {
    let cli_path = state.cli.path_or_err()?;
    let args = vec![
        "media".to_string(),
        "videos".to_string(),
        "--json".to_string(),
    ];
    let videos = cli::run_json_cached(&app, &cli_path, &args).await?.items;
    Ok(video_links(videos))
}

/// Each video's ID and link, only O2's own HTTPS ones.
fn video_links(videos: Vec<serde_json::Value>) -> HashMap<u64, String> {
    videos
        .iter()
        .filter_map(|video| {
            let id = video["ids"].get(0)?.as_u64()?;
            let url = video["url"].as_str()?;
            url.starts_with("https://cloud.o2online.es/")
                .then(|| (id, url.to_string()))
        })
        .collect()
}

/// Only O2's own HTTPS links reach the page, as for the slideshow.
fn only_o2_links(thumbnails: Vec<FileThumbnail>) -> Vec<FileThumbnail> {
    let o2 = |url: Option<String>| url.filter(|u| u.starts_with("https://cloud.o2online.es/"));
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
fn part_of(file: &str, name: &str) -> bool {
    file == format!("{name}.o2split.json")
        || file == format!("{name}.o2manifest.json")
        || transfer::cli_part_name(file).is_some_and(|(base, _)| base == name)
        || transfer::split_part_name(file).is_some_and(|(base, _)| base == name)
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
        }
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
        if size <= transfer::CLI_SPLIT_THRESHOLD.min(transfer::APP_CHUNK_SIZE) {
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

/// Move to O2's trash what `partial`'s upload sent. How many parts.
async fn trash_partial(
    app: &AppHandle,
    cli_path: &Path,
    partial: &crate::queue::PartialUpload,
) -> usize {
    let Ok(files) = transfer::current_folder_files(app, cli_path, partial.folder_id).await else {
        return 0;
    };
    let mut trashed = 0;
    for id in parts_to_trash(&files, partial) {
        if rm(app, cli_path, id, false).await.is_ok() {
            trashed += 1;
        }
    }
    trashed
}

/// What taking jobs out of the queue did with the parts they had sent.
#[derive(Serialize, Default)]
pub struct Cleanup {
    /// Parts taken to O2's trash.
    trashed: usize,
    /// Uploads whose parts stay, because another job of the queue may carry
    /// on from them.
    kept: usize,
}

/// Clean up what a job taken out of the queue had sent in parts: to the
/// trash, unless another job may resume from it.
async fn clean_up_partial(app: &AppHandle, job: &crate::queue::Job, cleanup: &mut Cleanup) {
    if job.partials.is_empty() {
        return;
    }
    let state = app.state::<AppState>();
    let Ok(cli_path) = state.cli.path_or_err() else {
        return;
    };
    if job.state == crate::queue::JobState::Running {
        // Let the stopped CLI exit first.
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    for partial in job.partials.clone() {
        if state.queue.view().partial_in_use(&partial, job) {
            cleanup.kept += 1;
            continue;
        }
        cleanup.trashed += trash_partial(app, &cli_path, &partial).await;
        // O2 may list a part that arrived just before the stop a little later.
        let app = app.clone();
        let job = job.clone();
        let cli_path = cli_path.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(90)).await;
            let in_use = app
                .state::<AppState>()
                .queue
                .view()
                .partial_in_use(&partial, &job);
            if !in_use {
                trash_partial(&app, &cli_path, &partial).await;
            }
        });
    }
}

/// Where the zip of `dir` is made and kept until it's uploaded: one folder
/// per local folder, so a retry, or the job asking to overwrite after a
/// conflict, finds it.
fn zip_work_dir(app: &AppHandle, dir: &Path) -> Result<PathBuf, String> {
    let key = hex::encode(&sha2::Sha256::digest(dir.to_string_lossy().as_bytes())[..8]);
    Ok(transfer::app_cache_dir(app)?.join("zips").join(key))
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

/// «Subir como .zip»: the app zips the folder (`zipper`) into its cache,
/// keeps the zip until it's in O2, and uploads it as any file: a big one
/// goes in parts and resumes after O2's 504s. The zip comes out the same
/// if made again, so a cut upload carries on even then.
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
    ensure_session(app, cli_path).await?;
    let name = transfer::zip_name(dir);
    let work = zip_work_dir(app, dir)?;
    let zip_path = work.join(&name);
    let missing = || {
        (!dir.exists()).then(|| Outcome {
            missing: true,
            ..Outcome::default()
        })
    };
    if !zip_path.exists() {
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let row = {
            let (app, id, name) = (app.clone(), job.id.clone(), name.clone());
            move |done: u64, total: u64, message: String| {
                transfer::emit(
                    &app,
                    TransferProgress {
                        id: id.clone(),
                        kind: "upload".into(),
                        name: name.clone(),
                        phase: "upload".into(),
                        current: 0,
                        total: 1,
                        bytes_done: done,
                        bytes_total: total,
                        message,
                    },
                )
            }
        };
        row(0, 0, "Preparando el .zip…".into());
        let source = dir.to_path_buf();
        let plan = match tokio::task::spawn_blocking(move || zipper::plan(&source))
            .await
            .map_err(|e| e.to_string())?
        {
            Ok(plan) => plan,
            Err(err) => return missing().ok_or(err),
        };
        // The zip is made on this disk, about as big as the folder.
        const MARGIN: u64 = 512 * 1024 * 1024;
        if let Some(free) = zipper::free_space(&work)
            && free < plan.total + MARGIN
        {
            return Err(format!(
                "No hay sitio para preparar el .zip: hacen falta unos {} libres en el disco del Mac \
                 y hay {}.",
                human_bytes(plan.total + MARGIN),
                human_bytes(free)
            ));
        }
        let run = ZipRun {
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            keepalive: Some({
                let (app, cli_path) = (app.clone(), cli_path.to_path_buf());
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(transfer::SESSION_KEEPALIVE).await;
                        let args = ["quota".to_string(), "--json".to_string()];
                        let _ = cli::run(&app, &cli_path, &args).await;
                    }
                })
            }),
        };
        let partial = work.join(format!("{name}.partial"));
        let cancel = run.cancel.clone();
        let total = plan.total;
        let made = tokio::task::spawn_blocking({
            let partial = partial.clone();
            move || {
                let mut last = std::time::Instant::now();
                zipper::build(
                    &plan,
                    &partial,
                    |done| {
                        if last.elapsed() >= zipper::PROGRESS_EVERY {
                            last = std::time::Instant::now();
                            row(
                                done,
                                total,
                                format!(
                                    "Comprimiendo… {} de {} (el .zip se prepara en el disco del Mac)",
                                    human_bytes(done),
                                    human_bytes(total)
                                ),
                            );
                        }
                    },
                    &cancel,
                )
            }
        })
        .await
        .map_err(|e| e.to_string())?;
        drop(run);
        if let Err(err) = made {
            let _ = std::fs::remove_file(&partial);
            return missing().ok_or(err);
        }
        std::fs::rename(&partial, &zip_path).map_err(|e| e.to_string())?;
    }

    let mut partial = PartialTracker::new(app, cli_path, &job.id, job.partials.clone());
    let mut summary = upload_paths(
        app,
        state,
        vec![zip_path.to_string_lossy().to_string()],
        folder_id,
        folder_path,
        vec![job.id.clone()],
        Some(vec![None]),
        Some(false),
        on_conflict,
        &mut partial,
    )
    .await?;
    // A .zip of another size there: asked about as the folder, to be zipped
    // (the same zip) and sent again.
    for conflict in &mut summary.conflicts {
        conflict["local"] = dir.to_string_lossy().to_string().into();
        conflict["zip"] = true.into();
    }
    if summary.failed.is_empty() && summary.conflicts.is_empty() {
        let _ = std::fs::remove_dir_all(&work);
    }
    Ok(upload_outcome(summary))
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

/// The zip a job made, gone with the job (removed, or cleared after
/// failing): nothing will upload it.
fn forget_zip(app: &AppHandle, job: &crate::queue::Job) {
    if let crate::queue::JobSpec::UploadPath {
        path, zip: true, ..
    } = &job.spec
        && let Ok(work) = zip_work_dir(app, Path::new(path))
    {
        let _ = std::fs::remove_dir_all(work);
    }
}

/// On start: zips no job of the queue will upload any more go.
pub fn prune_zip_cache(app: &AppHandle) {
    let Ok(root) = transfer::app_cache_dir(app).map(|dir| dir.join("zips")) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    let state = app.state::<AppState>();
    let wanted: HashSet<PathBuf> = state
        .queue
        .view()
        .jobs
        .iter()
        .filter_map(|job| match &job.spec {
            crate::queue::JobSpec::UploadPath {
                path, zip: true, ..
            } => zip_work_dir(app, Path::new(path)).ok(),
            _ => None,
        })
        .collect();
    for entry in entries.flatten() {
        if !wanted.contains(&entry.path()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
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
                "Subidos {}; {}: elige qué hacer",
                summary.uploaded,
                which.to_lowercase()
            )
        } else {
            format!("{which}: elige qué hacer")
        }
    } else if summary.left_out > 0 {
        format!(
            "Subido; {} omitidos\n{}",
            summary.left_out,
            left_out_note(summary.left_out)
        )
    } else if summary.uploaded == 0 && summary.skipped > 0 {
        "Ya estaba en O2".to_string()
    } else {
        "Subido".to_string()
    };
    crate::queue::Outcome {
        ok: summary.failed.is_empty(),
        message,
        conflicts: summary.conflicts.clone(),
        detail: serde_json::to_value(&summary).ok(),
        ..Default::default()
    }
}

/// Run one job of the transfer queue; its progress goes to its row.
pub(crate) async fn run_job(app: &AppHandle, job: &crate::queue::Job) -> crate::queue::Outcome {
    use crate::queue::{JobSpec, Outcome};
    let state = app.state::<AppState>();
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
                if !Path::new(path).exists() {
                    return Ok(Outcome {
                        missing: true,
                        ..Outcome::default()
                    });
                }
                Ok(upload_outcome(summary))
            }
            JobSpec::UploadPhoto {
                asset_id,
                folder_id,
                folder_path,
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
                    Some(false),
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
            JobSpec::DownloadFolder { id, name, dest } => {
                ensure_session(app, &cli_path).await?;
                let result = crate::download_dir::download_folder(
                    app,
                    &cli_path,
                    &id.to_string(),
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
        }
    }
    .await;
    match result {
        Ok(outcome) => outcome,
        // The queue puts it back and pauses until a login.
        Err(err) if err == SESSION_EXPIRED => Outcome {
            session_expired: true,
            message: err,
            ..Outcome::default()
        },
        Err(err) => {
            let kind = match job.lane() {
                crate::queue::Lane::Upload => "upload",
                crate::queue::Lane::Download => "download",
            };
            transfer::emit_failed(app, &job.id, kind, &job.name, &err);
            Outcome {
                message: err,
                ..Outcome::default()
            }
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

/// Add jobs at the end of the queue, in this order.
#[tauri::command]
pub fn queue_add(app: AppHandle, state: State<'_, AppState>, jobs: Vec<NewJob>) {
    let jobs = jobs
        .into_iter()
        .map(|job| crate::queue::Job {
            id: job.id,
            spec: job.spec,
            name: job.name,
            size: job.size,
            state: crate::queue::JobState::Queued,
            message: String::new(),
            partials: Vec::new(),
            conflicts: Vec::new(),
        })
        .collect();
    state.queue.add(&app, jobs);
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

/// Take the finished jobs out of the queue. A failed upload that had sent
/// part of a file in parts takes those parts to O2's trash.
#[tauri::command]
pub async fn queue_clear_finished(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Cleanup, String> {
    let mut cleanup = Cleanup::default();
    for job in state.queue.clear_finished(&app) {
        forget_zip(&app, &job);
        clean_up_partial(&app, &job, &mut cleanup).await;
    }
    Ok(cleanup)
}

/// The user said what to do with the conflicts of job `id`.
#[tauri::command]
pub fn queue_conflicts_answered(app: AppHandle, state: State<'_, AppState>, id: String) {
    state.queue.conflicts_answered(&app, &id);
}

/// Take a job out of the queue; one running is stopped. If it had sent
/// part of a file in parts, those parts go to O2's trash.
#[tauri::command]
pub async fn queue_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Cleanup, String> {
    let mut cleanup = Cleanup::default();
    // A Photos item being exported stops before its row goes, so it says
    // nothing more.
    photos::cancel_export(&id);
    let Some(job) = state.queue.remove(&app, &id) else {
        return Ok(cleanup);
    };
    // What a stopped download had received goes too.
    if let crate::queue::JobSpec::Download { args } = &job.spec {
        let partial = transfer::partial_path(Path::new(&args.dest));
        tokio::time::sleep(Duration::from_secs(1)).await;
        let _ = tokio::fs::remove_file(partial).await;
    }
    forget_zip(&app, &job);
    clean_up_partial(&app, &job, &mut cleanup).await;
    Ok(cleanup)
}

async fn rm(app: &AppHandle, cli_path: &Path, id: u64, recursive: bool) -> Result<(), String> {
    let mut args = vec!["rm".to_string(), id.to_string()];
    if recursive {
        args.push("-r".into());
        args.push("-y".into());
    }
    cli::run(app, cli_path, &args).await.map(|_| ())
}

/// A file to move to the trash: its ID, or a chunked file's part IDs and
/// manifest.
#[derive(Deserialize)]
pub struct FileToDelete {
    ids: Vec<u64>,
    manifest_id: Option<u64>,
}

/// Move files and folders to the O2 trash. Files go a few at a time; a
/// chunked file's manifest only after all its parts, so if a part fails the
/// file stays listed and the delete can be retried. Folders go last.
#[tauri::command]
pub async fn delete_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    files: Vec<FileToDelete>,
    folders: Vec<u64>,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    let file_ids: HashSet<u64> = files
        .iter()
        .flat_map(|file| file.ids.iter().copied().chain(file.manifest_id))
        .collect();
    let folder_ids: HashSet<u64> = folders.iter().copied().collect();
    let result = delete_entries_inner(&app, &cli_path, files, folders).await;
    if result.is_ok() {
        // Keep the other cached folders: only the deleted entries changed.
        state.listings.remove_entries(&file_ids, &folder_ids);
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
    let ids = files.iter().flat_map(|f| f.ids.iter().copied()).collect();
    let failed = rm_parallel(app, cli_path, ids, &mut errors).await;
    let manifests = match failed {
        Some(failed) => files
            .iter()
            .filter(|f| f.ids.iter().all(|id| !failed.contains(id)))
            .filter_map(|f| f.manifest_id)
            .collect(),
        // A task died without saying which part: keep every manifest.
        None => Vec::new(),
    };
    rm_parallel(app, cli_path, manifests, &mut errors).await;
    for id in folders {
        if let Err(err) = rm(app, cli_path, id, true).await {
            errors.push(err);
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// How many files one `rm` takes: it lists the folders once for all.
const RM_BATCH: usize = 200;

/// `rm` `ids`, `RM_BATCH` to a command (`rm 1 2 3 --json` goes on past
/// one that fails and says which). Errors go to `errors`; returns the IDs
/// that failed (all of a batch the CLI couldn't say about).
async fn rm_parallel(
    app: &AppHandle,
    cli_path: &Path,
    ids: Vec<u64>,
    errors: &mut Vec<String>,
) -> Option<HashSet<u64>> {
    let mut failed = HashSet::new();
    let mut batches = ids.chunks(RM_BATCH);
    for batch in batches.by_ref() {
        let mut args = vec!["rm".to_string()];
        args.extend(batch.iter().map(u64::to_string));
        args.push("--json".into());
        let outcome = match cli::run_exit(app, cli_path, &args).await {
            Ok(exit) => rm_failures(batch, &exit),
            Err(error) => Err(error),
        };
        match outcome {
            Ok(failures) => {
                for (id, error) in failures {
                    failed.insert(id);
                    errors.push(error);
                }
            }
            Err(error) => {
                failed.extend(batch);
                let ended = error == SESSION_EXPIRED;
                errors.push(error);
                // Without a session the rest would fail the same way.
                if ended {
                    break;
                }
            }
        }
    }
    for batch in batches {
        failed.extend(batch);
    }
    Some(failed)
}

/// What failed of an `rm <ids…> --json`, by ID with why; `Err` when the
/// whole batch failed (or the CLI couldn't say which).
fn rm_failures(batch: &[u64], exit: &cli::CliExit) -> Result<Vec<(u64, String)>, String> {
    if exit.code == 4 {
        return Err(SESSION_EXPIRED.into());
    }
    let Ok(run) = cli::parse_run(&exit.output) else {
        return if exit.code == 0 {
            Ok(Vec::new())
        } else {
            Err(cli::error_detail(&exit.output.stderr).to_string())
        };
    };
    let failures: Vec<(u64, String)> = run
        .items
        .iter()
        .filter(|item| item["action"] == "failed")
        .filter_map(|item| {
            let id = item["target"].as_str()?.parse().ok()?;
            batch.contains(&id).then(|| (id, cli::item_error(item)))
        })
        .collect();
    match &run.error {
        // Failed, and not because of the ones it names: all of them.
        Some(error) if failures.is_empty() => Err(error.to_message()),
        _ => Ok(failures),
    }
}

/// `rm` (with no `to`) or `mv … <to>` each of `ids`, `PARALLEL_DELETES`
/// at a time, as `rm_parallel` says.
async fn each_parallel(
    app: &AppHandle,
    cli_path: &Path,
    ids: Vec<u64>,
    to: Option<String>,
    errors: &mut Vec<String>,
) -> Option<HashSet<u64>> {
    let semaphore = Arc::new(Semaphore::new(PARALLEL_DELETES));
    let mut tasks = JoinSet::new();
    for id in ids {
        let Ok(permit) = semaphore.clone().acquire_owned().await else {
            break;
        };
        let app = app.clone();
        let cli_path = cli_path.to_path_buf();
        let to = to.clone();
        tasks.spawn(async move {
            let _permit = permit;
            let result = match to {
                Some(to) => mv(&app, &cli_path, id, &to).await,
                None => rm(&app, &cli_path, id, false).await,
            };
            (id, result)
        });
    }

    let mut failed = HashSet::new();
    let mut all_known = true;
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok((_, Ok(()))) => {}
            Ok((id, Err(err))) => {
                failed.insert(id);
                errors.push(err);
            }
            Err(err) => {
                all_known = false;
                errors.push(err.to_string());
            }
        }
    }
    all_known.then_some(failed)
}

async fn mv(app: &AppHandle, cli_path: &Path, id: u64, to: &str) -> Result<(), String> {
    let args = vec!["mv".to_string(), id.to_string(), to.to_string()];
    cli::run(app, cli_path, &args)
        .await
        .map(|_| ())
        .map_err(|err| explain_organize_error(&err))
}

/// A CLI error about renaming, moving or sharing, said in Spanish when it
/// is one of the known ones; the CLI's words stay below.
fn explain_organize_error(err: &str) -> String {
    let what = if err.contains("FOL-1036") {
        "O2 no deja mover ni borrar de una vez una carpeta con tantos elementos (hasta \
         1.000 entre archivos y subcarpetas): hazlo con sus subcarpetas por separado."
    } else if err.contains("FOL-1035") {
        return explain_folder_limit(err);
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

/// Rename a file or folder (`o2cloud rename`). A file the CLI uploaded in
/// parts goes by its path (`split_path`), so the CLI renames every part;
/// the app's own chunked files can't be renamed (their manifest holds the
/// parts' names).
#[tauri::command]
pub async fn rename_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    split_path: Option<String>,
    new_name: String,
) -> Result<(), String> {
    let new_name = new_name.trim().to_string();
    if let Some(problem) = name_problem(&new_name) {
        return Err(problem.into());
    }
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let target = split_path.unwrap_or_else(|| id.to_string());
    let args = vec!["rename".to_string(), target, new_name];
    let result = cli::run(&app, &cli_path, &args).await;
    // Saved listings show it after «Recargar», as after an upload.
    invalidate_after_upload(&state);
    result
        .map(|_| ())
        .map_err(|err| explain_organize_error(&err))
}

/// Move files and folders into the folder `to` (its ID; `None`, the
/// root). Files go a few at a time; a chunked file's manifest after all
/// its parts, as `delete_entries` does. Folders go last, one by one.
#[tauri::command]
pub async fn move_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    files: Vec<FileToDelete>,
    folders: Vec<u64>,
    to: Option<u64>,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let to = to.map_or_else(|| "/".to_string(), |id| id.to_string());
    let mut errors = Vec::new();
    let ids = files.iter().flat_map(|f| f.ids.iter().copied()).collect();
    let failed = each_parallel(&app, &cli_path, ids, Some(to.clone()), &mut errors).await;
    let manifests = match failed {
        Some(failed) => files
            .iter()
            .filter(|f| f.ids.iter().all(|id| !failed.contains(id)))
            .filter_map(|f| f.manifest_id)
            .collect(),
        None => Vec::new(),
    };
    each_parallel(&app, &cli_path, manifests, Some(to.clone()), &mut errors).await;
    let folder_ids: HashSet<u64> = folders.iter().copied().collect();
    for id in folders {
        if let Err(err) = mv(&app, &cli_path, id, &to).await {
            errors.push(err);
        }
    }
    if errors.is_empty() {
        // Gone from where they were; where they went shows them after
        // «Recargar», as after an upload.
        let file_ids: HashSet<u64> = files
            .iter()
            .flat_map(|file| file.ids.iter().copied().chain(file.manifest_id))
            .collect();
        state.listings.remove_entries(&file_ids, &folder_ids);
        invalidate_after_upload(&state);
    } else {
        state.listings.clear();
        state.all_files.write().unwrap().at = None;
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// A file to copy: its ID, or for a file the CLI uploaded in parts its path
/// (the CLI copies every part).
#[derive(Deserialize)]
pub struct FileToCopy {
    id: u64,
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

/// Copy files into the folder `to` (its ID; `None`, the root) on O2's side,
/// with nothing downloaded (`o2cloud cp`), a few at a time. Into their own
/// folder the copies are named «nombre (copia)». Folders
/// can't be copied, nor files in parts in the app's old format (their
/// manifest holds the parts' IDs).
#[tauri::command]
pub async fn copy_entries(
    app: AppHandle,
    state: State<'_, AppState>,
    files: Vec<FileToCopy>,
    to: Option<u64>,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let to = to.map_or_else(|| "/".to_string(), |id| id.to_string());
    let semaphore = Arc::new(Semaphore::new(PARALLEL_DELETES));
    let mut tasks = JoinSet::new();
    for file in files {
        let Ok(permit) = semaphore.clone().acquire_owned().await else {
            break;
        };
        let app = app.clone();
        let cli_path = cli_path.clone();
        let mut args = vec![
            "cp".to_string(),
            file.split_path.unwrap_or_else(|| file.id.to_string()),
            to.clone(),
        ];
        if file.same_folder {
            args.extend(["--name".to_string(), copy_name(&file.name)]);
        }
        args.push("--json".to_string());
        tasks.spawn(async move {
            let _permit = permit;
            cli::run(&app, &cli_path, &args)
                .await
                .map(|_| ())
                .map_err(|err| format!("{}: {}", file.name, explain_organize_error(&err)))
        });
    }
    let mut errors = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        match joined {
            Ok(Ok(())) => {}
            Ok(Err(err)) => errors.push(err),
            Err(err) => errors.push(err.to_string()),
        }
    }
    // Where they went shows them after «Recargar», as after an upload.
    invalidate_after_upload(&state);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// What `o2cloud find --json` gives: folders and raw files (parts and
/// manifests too) whose names have the text, wherever they are.
#[derive(Deserialize)]
struct FindOutput {
    #[serde(default)]
    folders: Vec<FoundFolder>,
    #[serde(default)]
    files: Vec<RemoteFile>,
}

impl FindOutput {
    fn from_run(run: &cli::Run) -> Result<Self, String> {
        Ok(Self {
            folders: run.items_of("folder")?,
            files: run.items_of("file")?,
        })
    }
}

#[derive(Deserialize, Serialize, Clone)]
pub struct FoundFolder {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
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

/// Files and folders in the whole account whose name has `query`
/// (`o2cloud find`, case-insensitive). The app's hidden folder is left out,
/// and files in parts are grouped as in a folder view.
#[tauri::command]
pub async fn search_account(
    app: AppHandle,
    state: State<'_, AppState>,
    query: String,
) -> Result<SearchResult, String> {
    let query = query.trim().to_string();
    if query.chars().count() < 2 {
        return Err("Escribe al menos 2 letras para buscar en toda la cuenta.".into());
    }
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec!["find".to_string(), query, "--json".to_string()];
    let found = FindOutput::from_run(&cli::run_json(&app, &cli_path, &args).await?)?;
    Ok(search_result(found))
}

/// Whether the folder at `path` is hidden, or inside one.
fn hidden_dir(path: &str) -> bool {
    in_hidden_folder(Some(&format!("{}/x", path.trim_end_matches('/'))))
}

fn search_result(found: FindOutput) -> SearchResult {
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
        files.extend(logical.into_iter().map(|file| FoundFile {
            file,
            folder_path: folder_path.clone(),
        }));
    }
    files.sort_by_key(|found| found.file.name.to_lowercase());
    let truncated = folders.len() > SEARCH_LIMIT || files.len() > SEARCH_LIMIT;
    folders.truncate(SEARCH_LIMIT);
    files.truncate(SEARCH_LIMIT);
    SearchResult {
        folders,
        files,
        truncated,
    }
}

/// What «Inicio» shows: the newest files in the account, what takes the
/// space by kind, and how many folders it has of the 10,000 O2 allows.
#[derive(Serialize)]
pub struct HomeOverview {
    pub recent: Vec<FoundFile>,
    pub kinds: Vec<SpaceByKind>,
    /// From `du` (CLI 2.0); none if it couldn't be read.
    pub folders: Option<FolderLimit>,
}

/// The bytes and files of one kind (`photos`, `videos`, `music`,
/// `documents`, `other`).
#[derive(Serialize, Debug, PartialEq)]
pub struct SpaceByKind {
    pub kind: &'static str,
    pub bytes: u64,
    pub files: u64,
}

/// `du`'s `folder_limit`: folders in the account (the trash's too) and
/// O2's maximum.
#[derive(Deserialize, Serialize, Debug, PartialEq)]
pub struct FolderLimit {
    pub used: u64,
    pub max: u64,
    /// Folders the trash lists; none if it couldn't be listed.
    #[serde(default)]
    pub trash: Option<u64>,
    /// The trash may hold more than it lists.
    #[serde(default)]
    pub at_least: bool,
}

/// How many recent files «Inicio» lists.
const RECENT_FILES: usize = 8;

const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx",
    "odp", "pages", "numbers", "key", "epub",
];
const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "aac", "ogg", "opus", "flac", "wav", "wma", "aiff", "aif", "alac",
];

/// A file's kind for «Qué ocupa espacio», by its name (an app part by the
/// file it's a part of).
fn space_kind(name: &str) -> &'static str {
    let name = name.split(".o2part.").next().unwrap_or(name);
    match crate::camera::media_kind(name) {
        Some("picture") => return "photos",
        Some("video") => return "videos",
        _ => {}
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        "music"
    } else if DOCUMENT_EXTENSIONS.contains(&ext.as_str()) {
        "documents"
    } else {
        "other"
    }
}

/// The space by kind, biggest first; kinds with nothing are left out.
fn space_by_kind(files: &[RemoteFile]) -> Vec<SpaceByKind> {
    let mut kinds: Vec<SpaceByKind> = ["photos", "videos", "music", "documents", "other"]
        .into_iter()
        .map(|kind| SpaceByKind {
            kind,
            bytes: 0,
            files: 0,
        })
        .collect();
    for file in files {
        // A manifest isn't a file of its own.
        if file.name.ends_with(".o2manifest.json") || file.name.ends_with(".o2split.json") {
            continue;
        }
        let kind = space_kind(&file.name);
        let entry = kinds.iter_mut().find(|k| k.kind == kind).unwrap();
        entry.bytes += file.size.unwrap_or(0);
        // A file in parts counts once: by its first part.
        if !file.name.contains(".o2part.") || file.name.ends_with(".o2part.001") {
            entry.files += 1;
        }
    }
    kinds.retain(|k| k.files > 0 || k.bytes > 0);
    kinds.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    kinds
}

/// The newest files by when they were added, grouped as in a folder.
fn recent_files(files: &[RemoteFile], limit: usize) -> Vec<FoundFile> {
    let mut newest: Vec<&RemoteFile> = files.iter().filter(|f| f.added.is_some()).collect();
    newest.sort_by(|a, b| b.added.cmp(&a.added));
    // Enough raw files for `limit` whole ones, a file in parts being many.
    let mut taken = Vec::new();
    let mut whole = 0;
    for file in newest {
        if whole >= limit && !file.name.contains(".o2part.") {
            break;
        }
        if !file.name.contains(".o2part.") && !file.name.ends_with(".o2manifest.json") {
            whole += 1;
        }
        taken.push(file.clone());
    }
    let found = search_result(FindOutput {
        folders: Vec::new(),
        files: taken,
    });
    let mut recent = found.files;
    recent.sort_by(|a, b| b.file.added.cmp(&a.file.added));
    recent.truncate(limit);
    recent
}

/// What «Inicio» shows, from the whole account's listing (cached as for
/// Cámara) and `du -d 0` for the folders.
#[tauri::command]
pub async fn home_overview(
    app: AppHandle,
    state: State<'_, AppState>,
    fresh: bool,
) -> Result<HomeOverview, String> {
    let cli_path = state.cli.path_or_err()?;
    let files = fetch_all_files(&app, &state, &cli_path, fresh).await?;
    let args = vec![
        "du".to_string(),
        "-d".to_string(),
        "0".to_string(),
        "--json".to_string(),
    ];
    let folders = match cli::run_json(&app, &cli_path, &args).await {
        Ok(run) => serde_json::from_value(run.summary["folder_limit"].clone()).ok(),
        Err(err) if err == SESSION_EXPIRED => return Err(err),
        Err(_) => None,
    };
    Ok(HomeOverview {
        recent: recent_files(&files, RECENT_FILES),
        kinds: space_by_kind(&files),
        folders,
    })
}

/// How many files «Recientes» lists.
const RECENT_VIEW_FILES: usize = 300;

/// «Recientes»: the files added to the account last, newest first, from
/// the whole account's listing.
#[tauri::command]
pub async fn recent_account_files(
    app: AppHandle,
    state: State<'_, AppState>,
    fresh: bool,
) -> Result<Vec<FoundFile>, String> {
    let cli_path = state.cli.path_or_err()?;
    let files = fetch_all_files(&app, &state, &cli_path, fresh).await?;
    Ok(recent_files(&files, RECENT_VIEW_FILES))
}

/// A public link (`o2cloud share --json`).
#[derive(Deserialize, Serialize)]
pub struct SharedLink {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
    pub id: u64,
    pub url: String,
    #[serde(default)]
    pub path: Option<String>,
    /// True for a folder's link, which `unshare` can remove.
    #[serde(default, skip_deserializing)]
    pub folder: bool,
}

impl SharedLink {
    /// The link item, `folder` when it points to one (`target_kind`).
    fn from_run(run: &cli::Run) -> Result<Self, String> {
        let item = run
            .items
            .iter()
            .find(|item| item["kind"] == "link")
            .ok_or("El CLI no devolvió el enlace.")?;
        let mut link = SharedLink::deserialize(item).map_err(|e| e.to_string())?;
        link.folder = item["target_kind"] == "folder";
        Ok(link)
    }
}

/// Make a public link to a file or folder (`o2cloud share`). Anyone with
/// it can open what it points to. A file the CLI uploaded in parts goes by
/// its path, as in `rename_entry`.
#[tauri::command]
pub async fn share_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    split_path: Option<String>,
) -> Result<SharedLink, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let target = split_path.unwrap_or_else(|| id.to_string());
    let args = vec!["share".to_string(), target, "--json".to_string()];
    cli::run_json(&app, &cli_path, &args)
        .await
        .and_then(|run| SharedLink::from_run(&run))
        .map_err(|err| explain_organize_error(&err))
}

/// A public link (`o2cloud shares --json`): to a folder, or (CLI 2.2) to
/// files.
#[derive(Deserialize, Serialize)]
pub struct FolderLink {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
    pub id: u64,
    pub url: String,
    #[serde(default)]
    pub uses: Option<u64>,
    #[serde(default)]
    pub folderid: Option<u64>,
    #[serde(default)]
    pub path: Option<String>,
    /// The folder's name, or a link to files' first file (`name` in the
    /// CLI's JSON).
    #[serde(default, alias = "name")]
    pub foldername: Option<String>,
    /// `folder` or `file`; none from a CLI before 2.2 (folders only).
    #[serde(default)]
    pub target_kind: Option<String>,
    /// How many files a link to files has.
    #[serde(default)]
    pub count: Option<u64>,
    /// When a link to files was made (ISO).
    #[serde(default)]
    pub created: Option<String>,
    /// Its first file's thumbnail, from O2 only.
    #[serde(default, deserialize_with = "o2_thumbnail")]
    pub thumbnail: Option<String>,
}

fn o2_thumbnail<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(o2_url(Option::<String>::deserialize(deserializer)?))
}

#[tauri::command]
pub async fn list_shares(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<FolderLink>, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec!["shares".to_string(), "--json".to_string()];
    cli::run_json(&app, &cli_path, &args)
        .await?
        .items_of("link")
}

/// Remove a folder's public link, by the link's ID (`o2cloud unshare`).
#[tauri::command]
pub async fn unshare_link(
    app: AppHandle,
    state: State<'_, AppState>,
    link_id: u64,
) -> Result<(), String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec!["unshare".to_string(), link_id.to_string()];
    cli::run(&app, &cli_path, &args)
        .await
        .map(|_| ())
        .map_err(|err| explain_organize_error(&err))
}

/// Something in O2's trash (`o2cloud trash --json`, CLI 1.7.0). What is
/// inside a trashed folder isn't listed: it comes back with the folder.
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct TrashItem {
    #[serde(
        rename(deserialize = "ids"),
        deserialize_with = "crate::types::first_id"
    )]
    pub id: u64,
    /// `folder`, `file`, or `unknown` for one the CLI can't handle.
    pub kind: String,
    #[serde(default)]
    pub name: String,
    /// `picture`, `video`, `audio`, `file`; none for a folder (`type` in
    /// the CLI's JSON).
    #[serde(default, rename(deserialize = "type"))]
    pub mediatype: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub deleted: Option<String>,
    /// When O2 deletes it for good.
    #[serde(default)]
    pub expires: Option<String>,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct TrashListing {
    #[serde(default)]
    pub items: Vec<TrashItem>,
    /// Bytes, from `quota`: what is inside trashed folders too.
    #[serde(default)]
    pub trash_size: u64,
    #[serde(default)]
    pub trash_expiry_minutes: Option<u64>,
    /// The listing stopped early.
    #[serde(default)]
    pub truncated: bool,
}

impl TrashListing {
    /// From `trash --json`: its items, and the summary's figures.
    fn from_run(run: &cli::Run) -> Result<Self, String> {
        let mut listing: TrashListing = run.summary_as()?;
        listing.items = run.all_items()?;
        Ok(listing)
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
    pub done: Vec<serde_json::Value>,
    /// `name` and `error` (its message) of each that failed.
    pub failed: Vec<serde_json::Value>,
    pub warnings: Vec<String>,
}

impl TrashOutcome {
    /// From `trash restore|rm --json`: each item `restored`/`purged`, or
    /// `failed` with its error; the summary's `warnings`.
    fn from_run(run: &cli::Run) -> Self {
        let (failed, done): (Vec<_>, Vec<_>) = run
            .items
            .iter()
            .cloned()
            .partition(|item| item["action"] == "failed");
        Self {
            done,
            failed: failed
                .into_iter()
                .map(|item| {
                    serde_json::json!({
                        "kind": item["kind"],
                        "id": item["ids"][0],
                        "name": item["name"],
                        "error": cli::item_error(&item),
                    })
                })
                .collect(),
            warnings: run.summary["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|w| {
                    w.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| w.to_string())
                })
                .collect(),
        }
    }
}

/// What is in O2's trash.
#[tauri::command]
pub async fn trash_list(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TrashListing, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec!["trash".to_string(), "--json".to_string()];
    TrashListing::from_run(&cli::run_json(&app, &cli_path, &args).await?)
}

/// Bring items back where they were (a folder with all it had; O2 renames
/// it `name (1)` if its place has one of that name again).
#[tauri::command]
pub async fn trash_restore(
    app: AppHandle,
    state: State<'_, AppState>,
    items: Vec<TrashRef>,
) -> Result<TrashOutcome, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let mut args = vec!["trash".to_string(), "restore".to_string()];
    args.extend(trash_targets(&items)?);
    args.push("--json".into());
    let result = trash_run(&app, &cli_path, &args).await;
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
) -> Result<TrashOutcome, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let mut args = vec!["trash".to_string(), "rm".to_string()];
    args.extend(trash_targets(&items)?);
    args.extend(["-y".to_string(), "--json".to_string()]);
    trash_run(&app, &cli_path, &args).await
}

/// `trash restore` or `trash rm`: some failing is exit 6, with the JSON
/// still saying which; anything else is an error.
async fn trash_run(
    app: &AppHandle,
    cli_path: &Path,
    args: &[String],
) -> Result<TrashOutcome, String> {
    let exit = cli::run_exit(app, cli_path, args).await?;
    if (exit.code == 0 || exit.code == 6)
        && let Ok(run) = cli::parse_run(&exit.output)
    {
        return Ok(TrashOutcome::from_run(&run));
    }
    if exit.code == 4 {
        return Err(SESSION_EXPIRED.into());
    }
    if exit.code == 3 {
        return Err(
            "Ya no está en la papelera: vuelve a abrirla para verla como está ahora.".into(),
        );
    }
    Err(cli::error_detail(&exit.output.stderr).to_string())
}

/// What emptying the trash did (`trash empty --json`): its summary, and
/// the items it couldn't delete.
#[derive(Deserialize, Serialize, Debug, Default)]
pub struct TrashEmptied {
    #[serde(default)]
    pub folders: u64,
    #[serde(default)]
    pub files: u64,
    /// Bytes; `null` when the CLI couldn't read the space after.
    #[serde(default)]
    pub freed: Option<u64>,
    /// Items listed afterwards, including any moved to the trash meanwhile
    /// (those are left alone); `null` when it couldn't be listed again.
    #[serde(default)]
    pub left: Option<u64>,
    /// What O2's «empty» left of what was there, then deleted one by one
    /// (CLI 1.7.1).
    #[serde(default)]
    pub purged: Option<u64>,
    /// What is still there of what was, with why (exit 6).
    #[serde(default, skip_deserializing)]
    pub not_deleted: Vec<NotDeleted>,
}

impl TrashEmptied {
    fn from_run(run: &cli::Run) -> Result<Self, String> {
        let mut emptied: TrashEmptied = run.summary_as()?;
        emptied.not_deleted = run
            .items
            .iter()
            .filter(|item| item["action"] == "failed")
            .map(|item| NotDeleted {
                id: item["ids"][0].as_u64().unwrap_or_default(),
                kind: item["kind"].as_str().unwrap_or_default().to_string(),
                name: item["name"].as_str().unwrap_or_default().to_string(),
                error: cli::item_error(item),
            })
            .collect();
        Ok(emptied)
    }
}

/// An item of the trash that emptying it didn't delete.
#[derive(Deserialize, Serialize, Debug, Default)]
pub struct NotDeleted {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub error: String,
}

/// Delete everything in the trash for good. On 2026-12-01 O2's «empty»
/// took the 666 folders but left the 66 files (big parts, mostly); since
/// 1.7.1 the CLI deletes what it leaves one by one, as `trash rm` does, and
/// says what is still there (`not_deleted`, exit 6).
#[tauri::command]
pub async fn trash_empty(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<TrashEmptied, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let args = vec![
        "trash".to_string(),
        "empty".to_string(),
        "-y".to_string(),
        "--json".to_string(),
    ];
    let exit = cli::run_exit(&app, &cli_path, &args).await?;
    trash_emptied(exit.code, &exit.output)
}

/// What `trash empty` ended with, from its exit code and output.
fn trash_emptied(code: i32, output: &cli::CliOutput) -> Result<TrashEmptied, String> {
    if (code == 0 || code == 6)
        && let Ok(emptied) = cli::parse_run(output).and_then(|run| TrashEmptied::from_run(&run))
    {
        return Ok(emptied);
    }
    if code == 4 {
        return Err(SESSION_EXPIRED.into());
    }
    Err(cli::error_detail(&output.stderr).to_string())
}

#[tauri::command]
pub async fn get_quota(app: AppHandle, state: State<'_, AppState>) -> Result<StorageSpace, String> {
    let cli_path = state.cli.path_or_err()?;
    // `status` checks the session and says the space too: one command.
    let status = fetch_session_status(&app, &cli_path).await?;
    if !status.logged_in {
        return Err(SESSION_EXPIRED.into());
    }
    if let Some(storage) = status.storage {
        return Ok(storage);
    }
    let args = vec!["quota".to_string(), "--json".to_string()];
    cli::run_json(&app, &cli_path, &args).await?.summary_as()
}

/// A local file (or folder) `o2cloud fix` finds O2 would refuse, or keep
/// under another name.
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct LocalProblem {
    /// The local path (`local` in the CLI's JSON).
    #[serde(rename(deserialize = "local"))]
    pub path: String,
    /// `extension` (it isn't what its extension says), `mislabelled` (a JPEG
    /// whose colour profile O2 can't read, `MED-1000`; repairable), `damaged`
    /// (the same, not repairable safely) or `name` (quotes around it, a
    /// final dot: O2 keeps it under another name).
    pub problem: String,
    /// Set from the item's `action` (`fixed`), see `local_problems`.
    #[serde(default, skip_deserializing)]
    pub fixed: bool,
    /// Its path once renamed; none for a repair in place.
    #[serde(default)]
    pub rename_to: Option<String>,
    /// What its extension says and what it is («JPEG», «PNG»).
    #[serde(default)]
    pub named_as: Option<String>,
    #[serde(default)]
    pub is: Option<String>,
    /// Why it couldn't be fixed (the message of the item's `error`).
    #[serde(default, skip_deserializing)]
    pub error: Option<String>,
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
    let exit = cli::run_exit(&app, &cli_path, &args).await?;
    local_problems(exit.code, &exit.output)
}

/// What `fix --json` found, from its output: it prints its list also when
/// some couldn't be renamed or repaired (each with its `error`), and exits
/// 2 then; without a list, the error.
fn local_problems(code: i32, output: &cli::CliOutput) -> Result<Vec<LocalProblem>, String> {
    if code != 4
        && let Ok(run) = cli::parse_run(output)
        // Some couldn't be fixed: `invalid` with them in the list.
        && run.error.as_ref().is_none_or(|e| {
            e.code == "invalid" && run.summary["failed"].as_u64().unwrap_or(0) > 0
        })
        && let Ok(mut problems) = run.all_items::<LocalProblem>()
    {
        for (problem, item) in problems.iter_mut().zip(&run.items) {
            problem.fixed = item["action"] == "fixed";
            problem.error = item["error"].is_object().then(|| cli::item_error(item));
        }
        return Ok(problems);
    }
    if code == 4 {
        return Err(SESSION_EXPIRED.into());
    }
    Err(cli::error_detail(&output.stderr).to_string())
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
) -> Result<crate::sync_dir::SyncPlan, String> {
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    crate::sync_dir::plan(&app, &cli_path, Path::new(&path), folder_id, delete).await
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
    ];
    let written = cli::run(&app, &cli_path, &args)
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

#[tauri::command]
pub async fn install_cli_update(
    app: AppHandle,
    state: State<'_, AppState>,
    version: String,
    url: String,
) -> Result<CliInfo, String> {
    let info = cli::download_and_install(&app, &version, &url).await?;
    let new_path = PathBuf::from(&info.path);

    // Try the new CLI against this account before switching to it: a bad
    // release must not leave the app unable to list files. Without an
    // active session the listing can't be tried (it would open the login
    // window); the next login exercises it.
    let rejected = |err: String| {
        format!("La versión {version} no ha pasado la prueba; se mantiene la anterior. {err}")
    };
    if session_active(&app, &new_path).await.map_err(rejected)? {
        let test_args = vec!["ls".to_string(), "--json".to_string()];
        match cli::run_json(&app, &new_path, &test_args)
            .await
            .and_then(|run| LsResponse::from_run(&run))
        {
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
    /// A `--json` run from the CLI's stdout.
    #[cfg(test)]
    fn run_of(stdout: &str) -> cli::Run {
        cli::parse_run(&cli::CliOutput {
            stdout: stdout.into(),
            stderr: String::new(),
        })
        .unwrap()
    }

    #[test]
    fn lists_labels_as_virtual_folders() {
        let labels: Vec<CliLabel> = serde_json::from_str(
            r#"[{"ids":[7],"name":"Un día como hoy, hace 1 año","kind":"moment","count":4,"date":"2026-11-26T03:41:00Z","items":[1,2,3,4]},
                {"ids":[8],"name":null,"count":2,"date":null}]"#,
        )
        .unwrap();
        let listing = label_listing("moments", labels);
        let folders = &listing.virtual_folders;
        assert_eq!(folders[0].key, "label:7");
        assert_eq!(folders[0].name, "Un día como hoy, hace 1 año");
        assert_eq!(folders[0].date.as_deref(), Some("2026-11-26T03:41:00Z"));
        assert_eq!(
            (folders[0].files, folders[0].kind.as_str()),
            (4, "label-moments")
        );
        assert_eq!(folders[1].name, "8");
        // The CLI's cover and location come through.
        let places: Vec<CliLabel> = serde_json::from_str(
            r#"[{"ids":[9],"name":"Vigo","count":3,"thumbnail":"https://cloud.o2online.es/t","location":{"lat":42.2,"lon":-8.7}}]"#,
        )
        .unwrap();
        let place = &label_listing("places", places).virtual_folders[0];
        assert_eq!(
            place.thumbnail.as_deref(),
            Some("https://cloud.o2online.es/t")
        );
        assert_eq!(
            place.location,
            Some(Location {
                lat: 42.2,
                lon: -8.7
            })
        );
        // A person's face, over its large cover; none without one, or
        // from a host that isn't O2's.
        let people: Vec<CliLabel> = serde_json::from_str(
            r#"[{"ids":[1],"count":2,"preview":"https://cloud.o2online.es/l","face":{"x":0.2,"y":0.1,"w":0.05,"h":0.08}},
                {"ids":[2],"count":2,"face":{"x":0.2,"y":0.1,"w":0.05,"h":0.08}},
                {"ids":[3],"count":2,"preview":"https://evil.example/l","face":{"x":0.2,"y":0.1,"w":0.05,"h":0.08}}]"#,
        )
        .unwrap();
        let shown = label_listing("people", people).virtual_folders;
        assert_eq!(
            shown[0].face,
            Some(Face {
                image: "https://cloud.o2online.es/l".into(),
                x: 0.2,
                y: 0.1,
                w: 0.05,
                h: 0.08
            })
        );
        assert_eq!(
            (shown[1].face.is_none(), shown[2].face.is_none()),
            (true, true)
        );
        // Empty ones (their photos deleted) don't show.
        let places: Vec<CliLabel> = serde_json::from_str(
            r#"[{"ids":[10],"name":"Vigo","count":0},{"ids":[11],"name":"Baiona","count":1}]"#,
        )
        .unwrap();
        let shown = label_listing("places", places).virtual_folders;
        assert_eq!(
            shown.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["Baiona"]
        );
        // No people yet: says why.
        let empty = label_listing("people", Vec::new());
        assert!(empty.warnings[0].contains("reconocimiento facial"));
    }

    #[test]
    fn says_which_files_rm_could_not_delete() {
        let exit = |code: i32, stdout: &str| cli::CliExit {
            code,
            output: cli::CliOutput {
                stdout: stdout.into(),
                stderr: "Error: boom".into(),
            },
        };
        // One deleted, one not: only that one failed, with why.
        let partial = exit(
            6,
            r#"{"schema":2,"command":"rm","run":"r","items":[{"kind":"file","action":"deleted","ids":[1]},{"kind":null,"action":"failed","target":"2","error":{"code":"not_found","message":"gone","retryable":false,"status":null,"sapi_code":null}}],"summary":{"deleted":1,"failed":1},"error":{"code":"partial_failure","message":"1 failed","retryable":false,"exit_code":6,"status":null,"sapi_code":null}}"#,
        );
        assert_eq!(rm_failures(&[1, 2], &partial).unwrap(), [(2, "gone".to_string())]);
        // All went.
        let done = exit(
            0,
            r#"{"schema":2,"command":"rm","run":"r","items":[{"kind":"file","action":"deleted","ids":[1]}],"summary":{"deleted":1,"failed":0}}"#,
        );
        assert!(rm_failures(&[1], &done).unwrap().is_empty());
        // Failed before any file: the whole batch, with the CLI's words.
        assert_eq!(rm_failures(&[1], &exit(1, "")).unwrap_err(), "boom");
        assert_eq!(rm_failures(&[1], &exit(4, "")).unwrap_err(), SESSION_EXPIRED);
        let refused = exit(
            1,
            r#"{"schema":2,"command":"rm","run":"r","items":[],"summary":{},"error":{"code":"api_error","message":"no","retryable":false,"exit_code":1,"status":500,"sapi_code":null}}"#,
        );
        assert_eq!(rm_failures(&[1], &refused).unwrap_err(), "no");
    }

    #[test]
    fn video_links_for_the_viewer() {
        let videos: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"ids":[1],"name":"a.mp4","url":"https://cloud.o2online.es/sapi/download/video?k=1"},
                {"ids":[2],"name":"b.mov","url":"https://evil.example/b.mov"},
                {"ids":[3],"name":"c.mp4","url":null},
                {"ids":[],"name":"d.mp4","url":"https://cloud.o2online.es/d"},
                {"name":"e.mp4","url":"https://cloud.o2online.es/e"}]"#,
        )
        .unwrap();
        let links = video_links(videos);
        assert_eq!(links.len(), 1);
        assert_eq!(links[&1], "https://cloud.o2online.es/sapi/download/video?k=1");
    }

    #[test]
    fn music_tracks_for_the_player() {
        let songs: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"ids":[1],"name":"a.mp3","path":"/Música/a.mp3","duration":2.24,"url":"https://cloud.o2online.es/sapi/download/audio?k=1","size":9},
                {"ids":[2],"name":"b.mp3","path":"/.o2cloud-gui/b.mp3","url":"https://cloud.o2online.es/x"},
                {"ids":[3],"name":"c.mp3","path":"/c.mp3","url":"https://evil.example/c.mp3"},
                {"ids":[4],"name":"d.mp3","path":"/d.mp3","url":null},
                {"ids":[5],"name":"e.mp3","path":"/Mix/e.mp3","duration":180,"url":"https://cloud.o2online.es/e","title":"E","artist":"A","album":"Mix","track":2,"genre":"Pop"},
                {"ids":[6],"name":"f.mp3","path":"/Mix/f.mp3","url":"https://evil.example/f","artist":"B","album":"Mix","track":1}]"#,
        )
        .unwrap();
        let tracks = tracks_of(songs);
        assert_eq!(tracks.len(), 2);
        assert_eq!((tracks[0].id, tracks[0].duration), (1, Some(2.24)));
        // An older CLI's song: no tags, «Sin álbum».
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
    }

    #[test]
    fn slides_and_media() {
        let label: SlideSource = serde_json::from_str(
            r#"{"files":[
                {"ids":[1],"name":"a.jpg","type":"picture","preview":"https://cloud.o2online.es/p?k=1"},
                {"ids":[2],"name":"b.mp4","type":"video","preview":"https://cloud.o2online.es/p?k=2"},
                {"ids":[3],"name":"c.jpg","type":"picture","preview":null},
                {"ids":[4],"name":"d.jpg","type":"picture","preview":"https://evil.example/p"}]}"#,
        )
        .unwrap();
        let slides = slides_of(label);
        assert_eq!(slides.iter().map(|s| s.id).collect::<Vec<_>>(), vec![1]);
        let files: Vec<RemoteFile> = serde_json::from_str(
            r#"[{"ids":[1],"name":"song.mp3","size":10,"path":"/Música/song.mp3"},
                {"ids":[2],"name":"x.json","size":5,"path":"/.o2cloud-gui/library/x.json"},
                {"ids":[3],"name":".hidden.pdf","size":5,"path":"/.hidden.pdf"}]"#,
        )
        .unwrap();
        let names: Vec<_> = media_listing(files)
            .files
            .into_iter()
            .map(|f| f.name)
            .collect();
        // Hidden folders are left out; a file's own name is not a folder.
        assert_eq!(names.len(), 2);
        assert!(!names.iter().any(|n| n == "x.json"));
    }

    #[test]
    fn indexes_files_in_parts_whole() {
        // As in /Videos: IMG_0002.MOV in two of the app's parts.
        let files: Vec<RemoteFile> = serde_json::from_str(
            r#"[
            {"ids":[10],"name":"IMG_0002.MOV.o2manifest.json","size":569,"path":"/Videos/IMG_0002.MOV.o2manifest.json"},
            {"ids":[11],"name":"IMG_0002.MOV.o2part.001","size":3670016000,"path":"/Videos/IMG_0002.MOV.o2part.001"},
            {"ids":[12],"name":"IMG_0002.MOV.o2part.002","size":2914064220,"path":"/Videos/IMG_0002.MOV.o2part.002"},
            {"ids":[20],"name":"big.iso.001","size":4194303936,"path":"/isos/big.iso.001"},
            {"ids":[21],"name":"big.iso.002","size":40,"path":"/isos/big.iso.002"},
            {"ids":[30],"name":"IMG_0002.MOV.o2part.001","size":5,"path":"/otra/IMG_0002.MOV.o2part.001"},
            {"ids":[40],"name":"a.jpg","size":7,"path":"/a.jpg"}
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
        let out = std::process::Command::new(&cli)
            .args(["ls", "-a", "--json"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let files: Vec<RemoteFile> = run_of(&String::from_utf8_lossy(&out.stdout))
            .items_of("file")
            .unwrap();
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
    /// Run with `O2CLOUD_LIVE_CLI=<o2cloud 1.5+> cargo test live_thumbnails
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_thumbnails() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[String]| {
            let out = std::process::Command::new(&cli)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            out.stdout
        };
        let files: Vec<RemoteFile> = run_of(&String::from_utf8_lossy(&run(&[
            "ls".into(),
            "-a".into(),
            "--json".into(),
        ])))
        .items_of("file")
        .unwrap();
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
        let got = only_o2_links(
            run_of(&String::from_utf8_lossy(&run(&args)))
                .items_of("file")
                .unwrap(),
        );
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
        let raw = r#"[
            {"ids":[1],"type":"picture","thumbnail":"https://cloud.o2online.es/sapi/download/picture?k=s","preview":"https://cloud.o2online.es/sapi/download/picture?k=b"},
            {"ids":[2],"type":"file","thumbnail":null,"preview":null},
            {"ids":[3],"type":"video","thumbnail":"https://evil.example/t","preview":"http://cloud.o2online.es/p"}
        ]"#;
        let thumbnails = only_o2_links(serde_json::from_str(raw).unwrap());
        assert_eq!(thumbnails.len(), 3);
        assert_eq!(thumbnails[0].kind.as_deref(), Some("picture"));
        assert!(thumbnails[0].thumbnail.as_deref().unwrap().ends_with("k=s"));
        assert_eq!(
            (
                thumbnails[1].thumbnail.as_ref(),
                thumbnails[1].preview.as_ref()
            ),
            (None, None)
        );
        // Not O2's, or not HTTPS: dropped.
        assert_eq!(
            (
                thumbnails[2].thumbnail.as_ref(),
                thumbnails[2].preview.as_ref()
            ),
            (None, None)
        );
        // What the page gets keeps O2's field name.
        let json = serde_json::to_value(&thumbnails[0]).unwrap();
        assert_eq!(json["type"], "picture");
    }

    #[test]
    fn groups_music_by_folder() {
        assert_eq!(folder_of("/musica/Queen/a.mp3"), "/musica/Queen");
        assert_eq!(folder_of("/a.mp3"), "/");
        assert_eq!(folder_of("a.mp3"), "/");
        let files: Vec<RemoteFile> = serde_json::from_str(
            r#"[{"ids":[1],"name":"a.mp3","size":10,"path":"/musica/Queen/a.mp3"},
                {"ids":[2],"name":"b.mp3","size":20,"path":"/musica/Queen/b.mp3"},
                {"ids":[3],"name":"c.mp3","size":5,"path":"/musica/c.mp3"},
                {"ids":[4],"name":"d.mp3","path":"/d.mp3"},
                {"ids":[5],"name":"x.mp3","size":1,"path":"/.o2cloud-gui/x.mp3"}]"#,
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
        let songs: Vec<CliSong> = serde_json::from_str(
            r#"[
            {"ids":[1],"name":"b.mp3","size":10,"path":"/musica/Queen/GH/b.mp3","artist":"Queen","album":"Greatest Hits","track":2},
            {"ids":[2],"name":"c.mp3","size":10,"path":"/musica/Queen/GH/c.mp3","artist":"Queen","album":"Greatest hits","track":1},
            {"ids":[3],"name":"a.mp3","size":1,"path":"/musica/Queen/GH/a.mp3","album":"Greatest Hits"},
            {"ids":[4],"name":"abba.mp3","size":5,"path":"/musica/ABBA/GH/abba.mp3","artist":"ABBA","album":"Greatest Hits","track":1},
            {"ids":[5],"name":"x1.mp3","size":1,"path":"/x1.mp3","artist":"Bee Gees","album":"Best","track":1},
            {"ids":[6],"name":"x2.mp3","size":1,"path":"/x2.mp3","artist":"Cher","album":"Best","track":1},
            {"ids":[7],"name":"n1.mp3","size":3,"path":"/Now 50/CD1/n1.mp3","artist":"A","album":"Now 50","track":1},
            {"ids":[8],"name":"n2.mp3","size":3,"path":"/Now 50/CD1/n2.mp3","artist":"B","album":"Now 50","track":2},
            {"ids":[9],"name":"n3.mp3","size":3,"path":"/Now 50/CD2/n3.mp3","artist":"C","album":"Now 50","track":1},
            {"ids":[10],"name":"n4.mp3","size":3,"path":"/Now 50/CD2/n4.mp3","artist":"A","album":"Now 50","track":2},
            {"ids":[11],"name":"u.mp3","size":2,"path":"/u.mp3","title":null,"artist":null,"album":null,"track":null,"genre":null},
            {"ids":[12],"name":"v.mp3","size":2,"path":"/v.mp3","artist":"Queen","title":"V"},
            {"ids":[13],"name":"h.mp3","size":1,"path":"/.o2cloud-gui/h.mp3","artist":"Queen","album":"Greatest Hits","track":3}
            ]"#,
        )
        .unwrap();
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
    fn albums_without_tags() {
        // An older CLI: no tags, so one «Sin álbum» with every song.
        let songs: Vec<CliSong> = serde_json::from_str(
            r#"[{"ids":[1],"name":"a.mp3","size":1,"path":"/a.mp3"},
                {"ids":[2],"name":"b.mp3","size":2,"path":"/m/b.mp3"}]"#,
        )
        .unwrap();
        let albums = music_albums(&shown_songs(songs));
        assert_eq!(albums.len(), 1);
        assert_eq!((albums[0].name.as_str(), albums[0].files), ("Sin álbum", 2));
        // Several artists without track numbers in one folder: a compilation.
        let songs: Vec<CliSong> = serde_json::from_str(
            r#"[{"ids":[1],"name":"a.mp3","path":"/a.mp3","artist":"A","album":"Mix"},
                {"ids":[2],"name":"b.mp3","path":"/b.mp3","artist":"B","album":"Mix"},
                {"ids":[3],"name":"c.mp3","path":"/c.mp3","album":"Mix"}]"#,
        )
        .unwrap();
        assert_eq!(album_keys(&songs), ["varios artistas\u{1f}mix"; 3]);
        // No artist at all: an album of its own, with none shown.
        let songs: Vec<CliSong> =
            serde_json::from_str(r#"[{"ids":[1],"name":"a.mp3","path":"/a.mp3","album":"Mix"}]"#)
                .unwrap();
        let albums = music_albums(&songs);
        assert_eq!(albums[0].key, "media:music-album:\u{1f}mix");
        assert_eq!(albums[0].artist, None);
    }

    /// The real CLI's `labels` output through the app's types. Run with
    /// `O2CLOUD_LIVE_CLI=<o2cloud 1.1+> cargo test live_labels -- --ignored`.
    #[test]
    #[ignore]
    fn live_labels() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[&str]| {
            let out = std::process::Command::new(&cli)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        };
        for kind in ["moments", "places", "people"] {
            let labels: Vec<CliLabel> = run_of(&run(&["labels", "--kind", kind, "--json"]))
                .items_of("label")
                .unwrap();
            let listing = label_listing(kind, labels);
            println!("{kind}: {} folders", listing.virtual_folders.len());
            if let Some(first) = listing.virtual_folders.first() {
                let id = first.key.trim_start_matches("label:");
                let label: Vec<RemoteFile> = run_of(&run(&["labels", id, "--json"]))
                    .items_of("file")
                    .unwrap();
                let (files, _) = transfer::group_logical_files(label);
                println!(
                    "  first: {} photos listed, {} files shown",
                    first.files,
                    files.len()
                );
                assert_eq!(first.files as usize, files.len());
                assert!(files.iter().all(|f| f.normal_id.is_some()));
                let files = run_of(&run(&["labels", id, "--json"]))
                    .items_of("file")
                    .unwrap();
                println!("  slides: {}", slides_of(SlideSource { files }).len());
            }
        }
        for kind in ["music", "documents"] {
            let files: Vec<RemoteFile> = run_of(&run(&["media", kind, "--json"]))
                .items_of("file")
                .unwrap();
            println!("{kind}: {} shown", media_listing(files).files.len());
        }
        let songs: Vec<CliSong> = run_of(&run(&["media", "music", "--json"]))
            .items_of("file")
            .unwrap();
        let songs = shown_songs(songs);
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
            let out = std::process::Command::new(&cli)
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
        let id = uploaded.single_id().expect("one file");
        let _ = std::fs::remove_dir_all(zip_path.parent().unwrap());

        let copy_id = std::cell::Cell::new(None::<u64>);
        let cleanup = || {
            // To the trash, and out of it: test files shouldn't linger there.
            let ids: Vec<u64> = std::iter::once(id).chain(copy_id.get()).collect();
            for id in &ids {
                let _ = run(&["rm", &id.to_string()]);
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
                let result =
                    search_result(FindOutput::from_run(&cli::parse_run(&out).unwrap()).unwrap());
                found = result.files.into_iter().find(|f| f.file.name == zip);
                if found.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(10));
            }
            let found = found.expect("find lists the new .zip");
            assert_eq!(found.folder_path, "/");
            assert_eq!(found.file.normal_id, Some(id));

            // Rename, by ID.
            let renamed = format!("{tag}-renombrado.zip");
            let (code, out) = run(&["rename", &id.to_string(), &renamed]);
            assert_eq!(code, 0, "{}", out.stderr);
            // A name already there is refused, said in Spanish.
            let (code, out) = run(&["rename", &id.to_string(), &renamed]);
            if code != 0 {
                let err = explain_organize_error(cli::error_detail(&out.stderr));
                println!("rename to its own name: {err}");
            }

            // A copy, on O2's side, as «Copiar a…» makes one in the file's
            // own folder: under «nombre (copia)». Again, it's refused.
            let copy = copy_name(&renamed);
            let (code, out) = run(&["cp", &id.to_string(), "/", "--name", &copy, "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            let copy_run = cli::parse_run(&out).unwrap();
            let copied = &copy_run.items[0];
            copy_id.set(copied["ids"][0].as_u64());
            assert_eq!(copied["action"], "copied");
            assert_eq!(copied["name"], copy.as_str());
            assert_eq!(copied["source_ids"][0].as_u64(), Some(id));
            let (code, out) = run(&["cp", &id.to_string(), "/", "--name", &copy, "--json"]);
            assert_eq!(code, 5, "{}", out.stdout);
            let err = explain_organize_error(cli::error_detail(&out.stderr));
            assert!(
                err.starts_with("Ya hay un archivo con ese nombre allí."),
                "{err}"
            );

            // A public link to the file.
            let (code, out) = run(&["share", &id.to_string(), "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            let link = SharedLink::from_run(&cli::parse_run(&out).unwrap()).unwrap();
            assert!(link.url.starts_with("https://"), "{}", link.url);
            assert!(!link.folder);

            // Moving to where it is already is fine; the root is `/`.
            let (code, out) = run(&["mv", &id.to_string(), "/"]);
            assert_eq!(code, 0, "{}", out.stderr);

            // The folders' links read as the app expects.
            let (code, out) = run(&["shares", "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            let _: Vec<FolderLink> = cli::parse_run(&out).unwrap().items_of("link").unwrap();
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
        let out = std::process::Command::new(&cli)
            .args(["find", "", "--json"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success());
        let output = cli::CliOutput {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::new(),
        };
        let account = AccountFolders::from_run(&cli::parse_run(&output).unwrap()).unwrap();
        let live = account.folders.iter().filter(|f| f.path != "/").count();
        println!("{live} folders, listed in {:?}", started.elapsed());
        assert!(live > 0 && live <= MAX_FOLDERS);
        let existing: HashSet<String> = account.folders.iter().map(|f| path_key(&f.path)).collect();
        // A folder with a subfolder, best with an accent in its names.
        let paths: HashSet<&str> = account.folders.iter().map(|f| f.path.as_str()).collect();
        let parent_of = |path: &str| {
            path.rsplit_once('/')
                .map(|(p, _)| if p.is_empty() { "/" } else { p })
                .map(str::to_string)
        };
        let pick = account
            .folders
            .iter()
            .filter(|f| f.path.matches('/').count() >= 2)
            .filter(|f| parent_of(&f.path).is_some_and(|p| p != "/" && paths.contains(p.as_str())))
            .max_by_key(|f| !f.path.is_ascii())
            .expect("a folder inside another");
        let top = parent_of(&pick.path).unwrap();
        let (top_parent, top_name) = top.rsplit_once('/').unwrap();
        let top_parent = if top_parent.is_empty() {
            "/"
        } else {
            top_parent
        };
        let nfd = |name: &str| name.nfd().collect::<String>();
        let root = std::env::temp_dir()
            .join(format!("o2-room-{}", std::process::id()))
            .join(nfd(top_name));
        let dirs = [root.join(nfd(&pick.name)), root.join("o2app-carpeta-nueva")];
        let refs: Vec<&PathBuf> = dirs.iter().collect();
        println!("{} with {} (NFD) and a new one", top, pick.name);
        assert_eq!(
            folders_to_create(&root, top_parent, &nfd(top_name), &refs, &existing),
            1
        );
        assert_eq!(folder_room_problem(live, 0, 1), None);
        assert!(folder_room_problem(live, 0, MAX_FOLDERS - live + 1).is_some());
    }

    #[test]
    fn reads_the_trash_as_cli_1_7_0_gives_it() {
        // `trash --json` on 2026-12-01 (one folder, one file).
        let listing: TrashListing = serde_json::from_str(
            r#"{"files":1,"folders":1,"items":[
                {"deleted":"2026-12-01T17:31:30Z","deleted_ms":1796146290052,"expires":"2027-01-30T17:31:30Z","expires_ms":1801330290052,"ids":[38019563],"kind":"folder","mediatype":null,"name":"Proyecto","origin":null,"size":null},
                {"deleted":"2026-12-01T17:27:06Z","ids":[1625906602],"kind":"file","mediatype":"file","name":"Proyecto.zip.001","size":4194304000}],
                "trash_expiry_minutes":86400,"trash_size":122579991208,"truncated":false}"#,
        )
        .unwrap();
        assert_eq!(listing.items.len(), 2);
        assert_eq!(listing.items[0].kind, "folder");
        assert_eq!(listing.items[1].size, Some(4_194_304_000));
        assert_eq!(listing.trash_expiry_minutes, Some(86_400));
        // `trash empty -y --json`, which left the files.
        let emptied: TrashEmptied = serde_json::from_str(
            r#"{"aborted":false,"emptied":true,"files":66,"folders":666,"freed":33137370191,"left":66,"trash_size":89442621017,"verified":true}"#,
        )
        .unwrap();
        assert_eq!(
            (emptied.folders, emptied.files, emptied.left),
            (666, 66, Some(66))
        );
        // 1.7.1: what O2's empty left is deleted one by one; what is still
        // there is exit 6, and said with why.
        let out = |stdout: &str| cli::CliOutput {
            stdout: stdout.into(),
            stderr: String::new(),
        };
        let purged = trash_emptied(
            0,
            &out(r#"{"schema":2,"command":"trash empty","run":"r","items":[],"summary":{"emptied":true,"files":66,"folders":666,"freed":33137370191,"left":0,"failed":0,"purged":66,"trash_size":89442621017,"verified":true}}"#),
        )
        .unwrap();
        assert_eq!((purged.purged, purged.not_deleted.len()), (Some(66), 0));
        let stuck = trash_emptied(
            6,
            &out(r#"{"schema":2,"command":"trash empty","run":"r","items":[{"kind":"file","action":"failed","ids":[7],"name":"a.001","error":{"code":"api_error","message":"in use","retryable":false,"status":null,"sapi_code":null}}],"summary":{"emptied":true,"files":2,"folders":0,"freed":1,"left":1,"failed":1,"purged":1,"trash_size":2,"verified":true},"error":{"code":"partial_failure","message":"1 not deleted","retryable":false,"exit_code":6,"status":null,"sapi_code":null}}"#),
        )
        .unwrap();
        assert_eq!(stuck.not_deleted[0].name, "a.001");
        assert_eq!(
            (stuck.not_deleted[0].id, stuck.not_deleted[0].kind.as_str()),
            (7, "file")
        );
        // What the CLI couldn't learn after is `null`.
        let unknown = trash_emptied(
            0,
            &out(r#"{"schema":2,"command":"trash empty","run":"r","items":[],"summary":{"emptied":true,"files":1,"folders":2,"freed":null,"left":null,"failed":0,"purged":null,"trash_size":5,"verified":false}}"#),
        )
        .unwrap();
        assert_eq!(
            (unknown.freed, unknown.left, unknown.purged),
            (None, None, None)
        );
        assert_eq!(stuck.not_deleted[0].error, "in use");
        let expired = cli::CliOutput {
            stdout: String::new(),
            stderr: "Error: Session expired".into(),
        };
        assert_eq!(trash_emptied(4, &expired).unwrap_err(), SESSION_EXPIRED);
        // `restore` and `rm` say what was done under their own word.
        let restored = TrashOutcome::from_run(&run_of(
            r#"{"schema":2,"command":"trash restore","run":"r","items":[{"kind":"file","action":"restored","ids":[1],"name":"a","folderid":3,"path":"/a"}],"summary":{"restored":1,"failed":0,"verified":true,"warnings":["x"]}}"#,
        ));
        let deleted = TrashOutcome::from_run(&run_of(
            r#"{"schema":2,"command":"trash rm","run":"r","items":[{"kind":"file","action":"purged","ids":[1],"name":"a"},{"kind":"file","action":"failed","ids":[2],"name":"b","error":{"code":"api_error","message":"e","retryable":false,"status":409,"sapi_code":"FOL-1036"}}],"summary":{"purged":1,"failed":1,"verified":true},"error":{"code":"partial_failure","message":"1 failed","retryable":false,"exit_code":6,"status":null,"sapi_code":null}}"#,
        ));
        assert_eq!(
            (restored.done.len(), restored.warnings.as_slice()),
            (1, &["x".to_string()][..])
        );
        assert_eq!((deleted.done.len(), deleted.failed.len()), (1, 1));
        assert_eq!(deleted.failed[0]["name"], "b");
        // Which one, so the page keeps it in the list.
        assert_eq!(
            (&deleted.failed[0]["kind"], &deleted.failed[0]["id"]),
            (&serde_json::json!("file"), &serde_json::json!(2))
        );
        assert_eq!(deleted.failed[0]["error"], "e (FOL-1036)");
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

    /// The trash with the real CLI and account: `O2CLOUD_LIVE_CLI=… cargo
    /// test live_trash -- --ignored --nocapture`. A small file goes to the
    /// trash, comes back, goes again and is deleted for good.
    #[test]
    #[ignore]
    fn live_trash() {
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[&str]| {
            let out = std::process::Command::new(&cli)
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
        assert_eq!(code, 0, "{}", out.stderr);
        let id = cli::parse_run(&out).unwrap().items[0]["ids"][0]
            .as_u64()
            .unwrap();
        let in_trash = |run: &dyn Fn(&[&str]) -> (i32, cli::CliOutput)| {
            let (code, out) = run(&["trash", "--json"]);
            assert_eq!(code, 0, "{}", out.stderr);
            let listing = TrashListing::from_run(&cli::parse_run(&out).unwrap()).unwrap();
            listing.items.into_iter().find(|item| item.id == id)
        };

        let (code, out) = run(&["rm", &id.to_string()]);
        assert_eq!(code, 0, "{}", out.stderr);
        let item = in_trash(&run).expect("the file is in the trash");
        assert_eq!(
            (item.kind.as_str(), item.name.as_str()),
            ("file", name.as_str())
        );
        assert!(item.expires.is_some());

        let target = format!("file:{id}");
        let (code, out) = run(&["trash", "restore", &target, "--json"]);
        assert_eq!(code, 0, "{}", out.stderr);
        let restored = TrashOutcome::from_run(&cli::parse_run(&out).unwrap());
        assert_eq!(restored.done.len(), 1, "{}", out.stdout);
        assert!(in_trash(&run).is_none());

        let (code, out) = run(&["rm", &id.to_string()]);
        assert_eq!(code, 0, "{}", out.stderr);
        let (code, out) = run(&["trash", "rm", &target, "-y", "--json"]);
        assert_eq!(code, 0, "{}", out.stderr);
        let deleted = TrashOutcome::from_run(&cli::parse_run(&out).unwrap());
        assert_eq!(deleted.done.len(), 1, "{}", out.stdout);
        assert!(in_trash(&run).is_none());
        let _ = std::fs::remove_file(&local);
    }

    fn remote(name: &str, path: &str, size: u64, added: Option<&str>) -> RemoteFile {
        RemoteFile {
            id: size,
            name: name.into(),
            size: Some(size),
            date: None,
            added: added.map(str::to_string),
            path: Some(path.into()),
        }
    }

    #[test]
    fn says_what_takes_the_space() {
        let files = [
            remote("a.jpg", "/a.jpg", 100, None),
            remote("b.HEIC", "/F/b.HEIC", 50, None),
            remote("c.mov", "/c.mov", 400, None),
            remote("d.mp3", "/M/d.mp3", 10, None),
            remote("e.pdf", "/e.pdf", 5, None),
            remote("f.zip", "/f.zip", 1, None),
            // A file the app sent in parts counts once, with all its bytes.
            remote("big.mkv.o2part.001", "/V/big.mkv.o2part.001", 300, None),
            remote("big.mkv.o2part.002", "/V/big.mkv.o2part.002", 200, None),
            remote(
                "big.mkv.o2manifest.json",
                "/V/big.mkv.o2manifest.json",
                2,
                None,
            ),
        ];
        let kinds = space_by_kind(&files);
        let got: Vec<(&str, u64, u64)> = kinds.iter().map(|k| (k.kind, k.bytes, k.files)).collect();
        assert_eq!(
            got,
            [
                ("videos", 900, 2),
                ("photos", 150, 2),
                ("music", 10, 1),
                ("documents", 5, 1),
                ("other", 1, 1)
            ]
        );
        // Nothing of a kind: left out.
        let only = space_by_kind(&[remote("a.jpg", "/a.jpg", 1, None)]);
        assert_eq!(only.len(), 1);
        assert!(space_by_kind(&[]).is_empty());
    }

    #[test]
    fn lists_the_newest_files_first() {
        let files = [
            remote("old.jpg", "/old.jpg", 1, Some("2024-01-01T00:00:00Z")),
            remote("new.pdf", "/Docs/new.pdf", 2, Some("2026-12-01T10:00:00Z")),
            remote("mid.txt", "/mid.txt", 3, Some("2025-06-01T00:00:00Z")),
            remote("unknown.txt", "/unknown.txt", 4, None),
            // In parts, as the app sends them: one file.
            remote(
                "v.mkv.o2part.001",
                "/V/v.mkv.o2part.001",
                5,
                Some("2026-11-30T00:00:00Z"),
            ),
            remote(
                "v.mkv.o2part.002",
                "/V/v.mkv.o2part.002",
                6,
                Some("2026-11-30T00:00:01Z"),
            ),
            remote(
                "v.mkv.o2manifest.json",
                "/V/v.mkv.o2manifest.json",
                7,
                Some("2026-11-30T00:00:02Z"),
            ),
        ];
        let recent = recent_files(&files, 3);
        let names: Vec<&str> = recent.iter().map(|f| f.file.name.as_str()).collect();
        assert_eq!(names, ["new.pdf", "v.mkv", "mid.txt"]);
        assert_eq!(recent[0].folder_path, "/Docs");
        assert!(
            recent_files(&files, 10)
                .iter()
                .all(|f| f.file.name != "unknown.txt")
        );
        // The app's hidden folder isn't shown.
        let hidden = [remote(
            "x.json",
            "/.o2cloud-gui/x.json",
            1,
            Some("2026-12-02T00:00:00Z"),
        )];
        assert!(recent_files(&hidden, 3).is_empty());
    }

    #[test]
    fn reads_a_shared_link() {
        let link = |target_kind: &str| {
            SharedLink::from_run(&run_of(&format!(
                r#"{{"schema":2,"command":"share","run":"r","items":[{{"kind":"link","action":"shared","ids":[5],"url":"https://cloud.o2online.es/s/x","path":"/F","target_kind":"{target_kind}","target_ids":[9]}}],"summary":{{}}}}"#
            )))
            .unwrap()
        };
        let folder = link("folder");
        assert_eq!(
            (folder.id, folder.url.as_str()),
            (5, "https://cloud.o2online.es/s/x")
        );
        assert!(folder.folder);
        assert!(!link("file").folder);
        // Without the link item: an error, not an empty link.
        let none = run_of(r#"{"schema":2,"command":"share","run":"r","items":[],"summary":{}}"#);
        assert!(SharedLink::from_run(&none).is_err());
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
        assert!(
            first("API error: Move failed: FOL-1036").starts_with("O2 no deja mover ni borrar")
        );
        assert!(
            first("Create folder failed (FOL-1035)").starts_with("O2 no deja crear más carpetas")
        );
        // The CLI's words stay below; anything else is left as it is.
        assert!(explain_organize_error("x (FOL-1036)").ends_with("\nx (FOL-1036)"));
        assert_eq!(explain_organize_error(SESSION_EXPIRED), SESSION_EXPIRED);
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
        let result = search_result(FindOutput {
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
        });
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
        // Anything else, the session included, is left as it is.
        for other in [SESSION_EXPIRED, "HTTP request failed: timed out"] {
            assert_eq!(explain_folder_limit(other), other);
        }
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
        assert_eq!(
            folders_to_create(
                &root,
                "/Fotos",
                "pueblo",
                &dirs,
                &existing(&["/", "/Fotos"])
            ),
            5
        );
        // Part of it there, with its accents composed (NFC) where the disk
        // has them decomposed: the same folder.
        let there = existing(&[
            "/",
            "/Fotos",
            "/Fotos/pueblo",
            "/Fotos/pueblo/2019",
            "/Fotos/pueblo/Teruél",
        ]);
        assert_eq!(
            folders_to_create(&root, "/Fotos", "pueblo", &dirs, &there),
            2
        );
        // To the root.
        assert_eq!(
            folders_to_create(&root, "/", "pueblo", &[], &existing(&["/"])),
            1
        );
        assert_eq!(
            folders_to_create(&root, "/", "pueblo", &[], &existing(&["/", "/pueblo"])),
            0
        );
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
        let out = |stdout: &str| cli::CliOutput {
            stdout: stdout.into(),
            stderr: String::new(),
        };
        let fix_run = |items: &str, summary: &str, error: Option<&str>| {
            let error = error
                .map(|e| format!(r#","error":{e}"#))
                .unwrap_or_default();
            format!(
                r#"{{"schema":2,"command":"fix","run":"r","items":[{items}],"summary":{summary}{error}}}"#
            )
        };
        // As CLI 2.0 gives it: a PNG named .jpg and a name in quotes.
        let found = local_problems(
            0,
            &out(&fix_run(
                r#"{"kind":"file","local":"/d/e/\"citado.txt\"","problem":"name","action":"found","rename_to":"/d/e/citado.txt","stored_as":"citado.txt"},
                   {"kind":"file","local":"/d/foto.jpg","problem":"extension","action":"found","is":"PNG","named_as":"JPEG","rename_to":"/d/foto.png"},
                   {"kind":"file","local":"/d/b.jpg","problem":"damaged","action":"found","chunks":3}"#,
                r#"{"checked":3,"found":3,"fixed":0,"failed":0}"#,
                None,
            )),
        )
        .unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].path, "/d/e/\"citado.txt\"");
        assert!(!found[0].fixed);
        assert_eq!(found[1].rename_to.as_deref(), Some("/d/foto.png"));
        assert_eq!(
            (found[1].named_as.as_deref(), found[1].is.as_deref()),
            (Some("JPEG"), Some("PNG"))
        );
        assert_eq!(found[2].problem, "damaged");
        assert_eq!(found[2].error, None);
        let none = fix_run("", r#"{"checked":1,"found":0,"fixed":0,"failed":0}"#, None);
        assert_eq!(local_problems(0, &out(&none)).unwrap().len(), 0);
        // Applied: one fixed, one not; exit 2, with the list.
        let partly = local_problems(
            2,
            &out(&fix_run(
                r#"{"kind":"file","local":"/d/b.jpg","problem":"mislabelled","action":"fixed"},
                   {"kind":"file","local":"/d/\"a.txt\"","problem":"name","action":"failed","rename_to":"/d/a.txt","error":{"code":"invalid","message":"a path given to fix isn't renamed","retryable":false,"status":null,"sapi_code":null}}"#,
                r#"{"checked":2,"found":2,"fixed":1,"failed":1}"#,
                Some(r#"{"code":"invalid","message":"1 file couldn't be fixed","retryable":false,"exit_code":2,"status":null,"sapi_code":null}"#),
            )),
        )
        .unwrap();
        assert!(partly[0].fixed);
        assert_eq!(
            partly[1].error.as_deref(),
            Some("a path given to fix isn't renamed")
        );
        assert!(!partly[1].fixed);
        // A mistake in the command line is `invalid` too, with no list: an
        // error, not «nothing found».
        let wrong = fix_run(
            "",
            "{}",
            Some(
                r#"{"code":"invalid","message":"unexpected argument '--x'","retryable":false,"exit_code":2,"status":null,"sapi_code":null}"#,
            ),
        );
        let wrong = cli::CliOutput {
            stdout: wrong,
            stderr: "Error: unexpected argument '--x'".into(),
        };
        assert_eq!(
            local_problems(2, &wrong).unwrap_err(),
            "unexpected argument '--x'"
        );
        let failed = cli::CliOutput {
            stdout: String::new(),
            stderr: "Error: no such file: x".into(),
        };
        assert_eq!(local_problems(2, &failed).unwrap_err(), "no such file: x");
    }

    #[test]
    fn names_a_copy_in_its_own_folder() {
        assert_eq!(copy_name("foto.jpg"), "foto (copia).jpg");
        assert_eq!(copy_name("backup.tar.gz"), "backup.tar (copia).gz");
        assert_eq!(copy_name("LEEME"), "LEEME (copia)");
        assert_eq!(copy_name(".bashrc"), ".bashrc (copia)");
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
        assert!(
            trash.contains("8.927 carpetas y 957 carpetas en la papelera"),
            "{trash}"
        );
        assert!(folder_room_problem(9_999, 0, 1).is_none());
        assert_eq!(thousands(1_000_000), "1.000.000");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn says_what_a_folder_upload_left_out() {
        let summary = |left_out, failed: Vec<String>| UploadSummary {
            uploaded: 3,
            skipped: 0,
            left_out,
            failed,
            conflicts: Vec::new(),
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
        assert_eq!(upload_outcome(summary(0, Vec::new())).message, "Subido");
        let failed = upload_outcome(summary(2, vec!["a: boom".into()]));
        assert!(!failed.ok);
        assert_eq!(failed.message, "a: boom");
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
    fn picks_the_o2_cloud_cookie_not_another_jsessionid() {
        let apiseg = tauri::webview::Cookie::build(("JSESSIONID", "apiseg"))
            .domain("apiseg.telefonica.es")
            .build();
        let cloud = tauri::webview::Cookie::build(("JSESSIONID", "cloud"))
            .domain(".cloud.o2online.es")
            .build();
        let cookies = vec![apiseg, cloud];
        assert_eq!(
            cloud_cookie(&cookies, "JSESSIONID").as_deref(),
            Some("cloud")
        );
        assert_eq!(cloud_cookie(&cookies, "validationKey"), None);
    }

    #[test]
    fn session_is_active_only_when_o2_accepts_it() {
        let active = StatusOutput::from_run(&run_of(
            r#"{"schema":2,"command":"status","run":"r","items":[{
                "kind": "account",
                "logged_in": true,
                "phone": "+34600000000",
                "since": "2026-10-30T00:00:00Z",
                "session": "active",
                "renews_silently": true,
                "login": "web",
                "stored": "keychain",
                "profile": null
            }],"summary":{"storage": {
                    "quota": 10995116277760,
                    "used": 1073741824,
                    "free": 10994042535936,
                    "trash": 0,
                    "nolimit": false
            }}}"#,
        ))
        .unwrap();
        let status = session_status(active, String::new());
        assert!(status.logged_in);
        assert_eq!(status.phone.as_deref(), Some("+34600000000"));
        let storage = status.storage.unwrap();
        assert_eq!(storage.used, 1073741824);
        assert_eq!(storage.quota, 10995116277760);
        assert_eq!(status.stored.as_deref(), Some("keychain"));

        let expired = StatusOutput::from_run(&run_of(
            r#"{"schema":2,"command":"status","run":"r","items":[{"kind":"account","logged_in": true, "session": "expired", "renews_silently": true}],"summary":{}}"#,
        ))
        .unwrap();
        assert!(!session_status(expired, String::new()).logged_in);

        let not_logged = StatusOutput::from_run(&run_of(
            r#"{"schema":2,"command":"status","run":"r","items":[{"kind":"account","logged_in":false}],"summary":{}}"#,
        ))
        .unwrap();
        assert!(!session_status(not_logged, String::new()).logged_in);
    }
}
