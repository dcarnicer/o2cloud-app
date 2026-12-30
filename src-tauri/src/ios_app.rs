//! What only the phone app does: show a file or hand it to another app
//! (`ios_app.m`; on Android, `phone_android.rs`), say when there is a newer
//! version (iOS doesn't let an app update itself, and on Android it doesn't
//! come from a store), and the facts Ajustes tells.

#[cfg(mobile)]
use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn cumulo_can_preview(path: *const c_char) -> bool;
    fn cumulo_present_file(path: *const c_char, share: bool) -> bool;
    fn cumulo_dress(view: *mut std::ffi::c_void);
    fn cumulo_audio_session();
    fn cumulo_readable_locked();
    fn cumulo_work_begin();
    fn cumulo_work_end();
    fn cumulo_free_space() -> i64;
    fn cumulo_no_backup(path: *const c_char);
    fn cumulo_open_url(url: *const c_char);
    fn cumulo_device() -> *mut c_char;
}
#[cfg(target_os = "android")]
use crate::phone_android::{
    cumulo_audio_session, cumulo_can_preview, cumulo_device, cumulo_free_space, cumulo_no_backup,
    cumulo_open_url, cumulo_present_file, cumulo_readable_locked, cumulo_work_begin,
    cumulo_work_end,
};

/// The app's own releases. Those of the iPhone are tagged `ios-v…`, and
/// Android's `android-v…`, apart from the desktop's.
const RELEASES_API: &str =
    "https://api.github.com/repos/dcarnicer/o2cloud-app/releases?per_page=100";
/// The only pages the app opens outside: its own.
const PAGES: &str = "https://github.com/dcarnicer/o2cloud-app";
const TAG: &str = if cfg!(target_os = "android") {
    "android-v"
} else {
    "ios-v"
};

/// What to do with a file once it is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// Look at it (Quick Look): a whole PDF, a document.
    Open,
    /// Offer it to other apps, «Guardar en Archivos» among them.
    Share,
    /// Leave it in Descargas: on Android, where sharing doesn't offer it.
    Save,
}

/// How a file is coming.
#[derive(Debug, Clone, Serialize)]
pub struct Received {
    bytes: u64,
    /// It was cut short, and is about to be tried again.
    again: bool,
}

/// `name` as a file's of its own on this device: O2 takes characters a path
/// can't have, and names longer than the 255 bytes the disk allows.
fn local_name(name: &str) -> String {
    const MAX: usize = 200;
    let clean: String = name
        .chars()
        .map(|c| {
            if c == '/' || c == ':' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.');
    if clean.is_empty() {
        return "archivo".into();
    }
    if clean.len() <= MAX {
        return clean.to_string();
    }
    // The extension says what it is: the rest is cut.
    let (stem, extension) = match clean.rsplit_once('.') {
        Some((stem, extension)) if extension.len() <= 12 => (stem, format!(".{extension}")),
        _ => (clean, String::new()),
    };
    let mut end = (MAX - extension.len()).min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &stem[..end])
}

/// Where the file `id` goes under `root`, and whether it is already there
/// whole. A folder of its own, so that it keeps its name.
fn local_file(root: &Path, id: u64, name: &str, size: u64) -> (PathBuf, bool) {
    let path = root.join(format!("{id}-{size}")).join(local_name(name));
    let whole = size > 0 && std::fs::metadata(&path).is_ok_and(|meta| meta.len() == size);
    (path, whole)
}

/// Leave in `root` only the folder of `path`: one file at a time is kept,
/// to share it after looking at it without downloading it again.
fn keep_only(root: &Path, path: &Path) {
    let kept = path.parent();
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if Some(entry.path().as_path()) != kept {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Why a file of `size` doesn't fit in `free` bytes (negative: unknown).
/// Some room is left: a full iPhone stops working well.
fn no_room(size: u64, free: i64) -> Option<String> {
    const SPARE: u64 = 200 * 1024 * 1024;
    let free = u64::try_from(free).ok()?;
    (size.saturating_add(SPARE) > free).then(|| {
        format!(
            "No cabe en el {}: ocupa {} MB y quedan {} MB libres.",
            crate::PHONE,
            size.div_ceil(1024 * 1024),
            free / (1024 * 1024)
        )
    })
}

/// A newer version of the app for the iPhone.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IosUpdate {
    version: String,
    url: String,
}

/// The newest of `releases` for the iPhone, if it is newer than `current`.
/// None of them is «latest», which is the desktop updater's, and the first
/// ones are prereleases.
fn newer_release(releases: &[serde_json::Value], current: &str) -> Option<IosUpdate> {
    let current = semver::Version::parse(current).ok()?;
    releases
        .iter()
        .filter(|release| !release["draft"].as_bool().unwrap_or(false))
        .filter_map(|release| {
            let tag = release["tag_name"].as_str()?;
            let version = semver::Version::parse(tag.strip_prefix(TAG)?).ok()?;
            let url = release["html_url"].as_str().filter(|url| own_page(url))?;
            Some((version, url.to_string()))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .filter(|(version, _)| *version > current)
        .map(|(version, url)| IosUpdate {
            version: version.to_string(),
            url,
        })
}

/// Whether `url` is one of the project's own pages.
fn own_page(url: &str) -> bool {
    url == PAGES
        || url
            .strip_prefix(PAGES)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(mobile)]
mod device {
    use std::sync::LazyLock;
    use std::time::Duration;

    use tauri::ipc::Channel;
    use tauri::{AppHandle, State};
    use tokio::sync::Notify;

    use super::*;
    use crate::commands::{self, AppState};
    use crate::transfer;

    /// How long to wait before each new try of a download cut short.
    const AGAIN: [Duration; 3] = [
        Duration::from_secs(1),
        Duration::from_secs(4),
        Duration::from_secs(10),
    ];

    /// Told when the file on its way isn't wanted any more.
    static CANCEL: LazyLock<Notify> = LazyLock::new(Notify::new);

    fn c(text: &str) -> Result<CString, String> {
        CString::new(text).map_err(|e| e.to_string())
    }

    /// What iOS does while a file comes; over when it is dropped, however
    /// the download ends.
    struct Working;

    impl Working {
        fn begin() -> Self {
            // SAFETY: may be called at any time.
            unsafe { cumulo_work_begin() };
            Self
        }
    }

    impl Drop for Working {
        fn drop(&mut self) {
            // SAFETY: as many times as `cumulo_work_begin`.
            unsafe { cumulo_work_end() }
        }
    }

    fn open_dir(app: &AppHandle) -> Result<PathBuf, String> {
        Ok(transfer::app_cache_dir(app)?.join("open"))
    }

    /// As the app starts: music may go on with the iPhone locked, and what
    /// was opened the last time goes.
    pub fn prepare(app: &AppHandle, window: &tauri::WebviewWindow) {
        // SAFETY: the web view, on the main thread, where `with_webview` runs.
        #[cfg(target_os = "ios")]
        let _ = window.with_webview(|view| unsafe { cumulo_dress(view.inner()) });
        // `MainActivity` dresses its own.
        #[cfg(target_os = "android")]
        let _ = window;
        // SAFETY: both may be called at any time.
        unsafe {
            cumulo_audio_session();
            cumulo_readable_locked();
        }
        if let Ok(root) = open_dir(app) {
            let _ = std::fs::remove_dir_all(root);
        }
    }

    /// What can be kept, with what iOS would make room for. `None`: unknown.
    pub fn free_space() -> Option<u64> {
        // SAFETY: may be called at any time.
        u64::try_from(unsafe { cumulo_free_space() }).ok()
    }

    /// Why `size` bytes already kept don't fit: they leave too little.
    pub fn problem_with_room(size: u64) -> Option<String> {
        let before = free_space()?.saturating_add(size);
        no_room(size, i64::try_from(before).ok()?)
    }

    pub fn no_backup(path: &Path) {
        if let Ok(path) = c(&path.to_string_lossy()) {
            // SAFETY: the string is copied before it returns.
            unsafe { cumulo_no_backup(path.as_ptr()) }
        }
    }

    /// Bring a whole file of O2 (`id`; not one in parts) and show it or
    /// share it. `progress` hears how it comes. What Quick Look can't show
    /// is shared.
    #[tauri::command]
    pub async fn ios_file(
        app: AppHandle,
        state: State<'_, AppState>,
        id: u64,
        name: String,
        size: u64,
        how: How,
        progress: Channel<Received>,
    ) -> Result<(), String> {
        let cancelled = CANCEL.notified();
        let root = open_dir(&app)?;
        let (path, whole) = local_file(&root, id, &name, size);
        if !whole {
            // SAFETY: may be called at any time.
            if let Some(problem) = no_room(size, unsafe { cumulo_free_space() }) {
                return Err(problem);
            }
            keep_only(&root, &path);
            let folder = path.parent().ok_or("Ruta no válida")?;
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            let part = folder.join("descarga.part");
            let cli_path = state.cli.path_or_err()?;
            let _working = Working::begin();
            let target = crate::target::file(id);
            let tell = |bytes, again| {
                let _ = progress.send(Received { bytes, again });
            };
            let download = async {
                commands::ensure_session(&app, &cli_path).await?;
                let mut waits = AGAIN.into_iter();
                loop {
                    let tried = transfer::download_once(&app, &cli_path, &target, &part, |bytes| {
                        tell(bytes, false)
                    });
                    match (tried.await, waits.len()) {
                        (Ok(()), _) => return Ok(()),
                        (Err((_, true)), 1..) => {
                            tell(0, true);
                            tokio::time::sleep(waits.next().unwrap_or_default()).await;
                        }
                        (Err((error, _)), _) => return Err(error),
                    }
                }
            };
            let done = tokio::select! {
                done = download => done,
                _ = cancelled => Err("Se ha cancelado.".to_string()),
            };
            if let Err(error) = done {
                let _ = std::fs::remove_dir_all(folder);
                return Err(error);
            }
            std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
        }
        if how == How::Save {
            #[cfg(target_os = "android")]
            return tokio::task::spawn_blocking(move || {
                crate::phone_android::save_to_downloads(&path)
            })
            .await
            .map_err(|e| e.to_string())?;
            #[cfg(not(target_os = "android"))]
            return Err("Aquí se guarda al compartir.".into());
        }
        let file = c(&path.to_string_lossy())?;
        // SAFETY: the string is copied before each returns.
        let shown = unsafe {
            let share = how == How::Share || !cumulo_can_preview(file.as_ptr());
            cumulo_present_file(file.as_ptr(), share)
        };
        if shown {
            Ok(())
        } else {
            Err("La app no está a la vista: vuelve a intentarlo.".into())
        }
    }

    /// The file on its way isn't wanted any more.
    #[tauri::command]
    pub fn ios_file_cancel() {
        CANCEL.notify_waiters();
    }

    /// This app, this iPhone and the CLI inside, for Ajustes and its
    /// «Copiar diagnóstico».
    #[derive(Serialize)]
    pub struct About {
        version: String,
        device: String,
        cli: String,
    }

    #[tauri::command]
    pub fn ios_about(app: AppHandle, state: State<'_, AppState>) -> About {
        // SAFETY: a string of `strdup`'s, copied and freed here.
        let device = unsafe {
            let text = cumulo_device();
            let device = CStr::from_ptr(text).to_string_lossy().into_owned();
            libc::free(text.cast());
            device
        };
        About {
            version: app.package_info().version.to_string(),
            device,
            cli: state.cli.info().version,
        }
    }

    /// Whether there is a newer version of the app, asked to GitHub.
    #[tauri::command]
    pub async fn ios_update(app: AppHandle) -> Result<Option<IosUpdate>, String> {
        let current = app.package_info().version.to_string();
        let failed =
            |e: reqwest::Error| format!("No se pudo consultar GitHub: {}", e.without_url());
        let releases: Vec<serde_json::Value> = reqwest::Client::builder()
            .user_agent(if cfg!(target_os = "android") {
                "cumulo-android"
            } else {
                "cumulo-ios"
            })
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .map_err(failed)?
            .get(RELEASES_API)
            .send()
            .await
            .and_then(|answer| answer.error_for_status())
            .map_err(failed)?
            .json()
            .await
            .map_err(failed)?;
        Ok(newer_release(&releases, &current))
    }

    /// Open one of the project's pages in the browser.
    #[tauri::command]
    pub fn ios_open_page(url: String) -> Result<(), String> {
        if !own_page(&url) {
            return Err("La app solo abre sus propias páginas.".into());
        }
        let url = c(&url)?;
        // SAFETY: the string is copied before it returns.
        unsafe { cumulo_open_url(url.as_ptr()) };
        Ok(())
    }
}

#[cfg(mobile)]
pub use device::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_name_the_disk_takes() {
        assert_eq!(local_name("Factura 12.pdf"), "Factura 12.pdf");
        assert_eq!(local_name("a/b:c.txt"), "a-b-c.txt");
        assert_eq!(local_name("../../fuera.txt"), "-..-fuera.txt");
        assert_eq!(local_name(".oculto"), "oculto");
        assert_eq!(local_name(" .. "), "archivo");
        assert_eq!(local_name(""), "archivo");
        // Cut between characters, with its extension.
        let long = local_name(&format!("{}.jpeg", "ñ".repeat(300)));
        assert!(long.len() <= 200 && long.ends_with("ñ.jpeg"), "{long}");
        assert!(local_name(&"x".repeat(400)).len() <= 200);
    }

    #[test]
    fn a_file_already_here_whole_is_not_downloaded_again() {
        let root = std::env::temp_dir().join(format!("cumulo-open-{}", uuid::Uuid::new_v4()));
        let (path, whole) = local_file(&root, 7, "a.txt", 4);
        assert!(!whole);
        assert!(path.starts_with(&root));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "hol").unwrap();
        assert!(!local_file(&root, 7, "a.txt", 4).1, "cut short");
        std::fs::write(&path, "hola").unwrap();
        assert!(local_file(&root, 7, "a.txt", 4).1);
        // Another file, or a size nobody said, isn't it.
        assert!(!local_file(&root, 8, "a.txt", 4).1);
        assert!(!local_file(&root, 7, "a.txt", 0).1);

        // Only the last one stays.
        let (other, _) = local_file(&root, 8, "b.txt", 1);
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "b").unwrap();
        keep_only(&root, &other);
        assert!(other.exists() && !path.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn says_when_it_does_not_fit() {
        const GB: u64 = 1 << 30;
        assert_eq!(no_room(GB, 2 * GB as i64), None);
        assert_eq!(no_room(GB, -1), None, "unknown");
        let text = no_room(3 * GB, GB as i64).unwrap();
        assert!(
            text.contains("3072 MB") && text.contains("1024 MB"),
            "{text}"
        );
        // Not to the last byte.
        assert!(no_room(GB, GB as i64).is_some());
    }

    fn release(tag: &str) -> serde_json::Value {
        json!({"tag_name": tag, "draft": false, "prerelease": true, "html_url": format!("{PAGES}/releases/tag/{tag}")})
    }

    #[test]
    fn only_the_iphone_releases_are_a_newer_version() {
        let releases = [
            release("v9.0.0"),
            release("ios-v0.2.0"),
            release("ios-v0.10.0"),
            release("ios-v0.9.0"),
        ];
        assert_eq!(
            newer_release(&releases, "0.1.0"),
            Some(IosUpdate {
                version: "0.10.0".into(),
                url: format!("{PAGES}/releases/tag/ios-v0.10.0"),
            })
        );
        assert_eq!(newer_release(&releases, "0.10.0"), None);
        assert_eq!(newer_release(&releases[..1], "0.1.0"), None);
        assert_eq!(newer_release(&[], "0.1.0"), None);

        let mut draft = release("ios-v2.0.0");
        draft["draft"] = json!(true);
        let mut elsewhere = release("ios-v3.0.0");
        elsewhere["html_url"] = json!("https://github.com/dcarnicer/o2cloud-app.example.com/x");
        assert_eq!(newer_release(&[draft, elsewhere], "0.1.0"), None);
    }

    #[test]
    fn only_its_own_pages_are_opened() {
        assert!(own_page(PAGES));
        assert!(own_page(&format!("{PAGES}/releases")));
        assert!(!own_page("https://github.com/dcarnicer/o2cloud-app-otra"));
        assert!(!own_page("https://example.com/"));
        assert!(!own_page("javascript:alert(1)"));
    }
}
