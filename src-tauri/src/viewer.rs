//! What the viewer reads beyond a file's thumbnail: a whole PDF (`viewer_pdf`)
//! and the length of each video, kept on disk (`VideoLengths`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::cli;
use crate::commands::{AppState, ensure_session};
use crate::queue::phones_fit;
use crate::service::Service;
use crate::transfer;

// ---------- A whole PDF ----------

/// The biggest PDF the viewer reads whole: the page gets it as one block of
/// memory (twice, as a `Blob`), so a very big one is left to «Descargar».
pub const PDF_MAX: u64 = 64 * 1024 * 1024;
/// How long the CLI has to bring a PDF (`PDF_MAX` at a slow line).
const PDF_TIMEOUT: Duration = Duration::from_secs(180);

fn too_big(size: u64) -> String {
    format!(
        "Este PDF pesa {} MB: es demasiado para leerlo aquí (hasta {} MB). Descárgalo para leerlo entero.",
        size.div_ceil(1024 * 1024),
        PDF_MAX / (1024 * 1024)
    )
}

/// `bytes` if they are a PDF the viewer takes: not bigger than `PDF_MAX`, and
/// starting as a PDF does (`%PDF-`, which may follow up to 1 KiB of other
/// bytes, as readers accept it). What O2 calls a PDF by its name may be
/// anything.
fn checked_pdf(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 > PDF_MAX {
        return Err(too_big(bytes.len() as u64));
    }
    let head = &bytes[..bytes.len().min(1024)];
    if !head.windows(5).any(|window| window == b"%PDF-") {
        return Err(
            "Este archivo no es un PDF válido: descárgalo para abrirlo con otro programa.".into(),
        );
    }
    Ok(bytes)
}

/// Read what the CLI downloaded to `path`, and remove it: a PDF is read
/// once and nothing of it is kept on disk.
fn take_pdf(path: &Path) -> Result<Vec<u8>, String> {
    let read = std::fs::metadata(path)
        .map_err(|error| error.to_string())
        .and_then(|meta| {
            if meta.len() > PDF_MAX {
                Err(too_big(meta.len()))
            } else {
                std::fs::read(path).map_err(|error| error.to_string())
            }
        });
    let _ = std::fs::remove_file(path);
    checked_pdf(read?)
}

/// A whole PDF, to show it in the viewer: downloaded by the CLI to the cache
/// folder, read, and removed. The page makes a `Blob` of the bytes it gets
/// and shows it with the web view's own PDF reader.
///
/// `size` is the file's, as the listing said: a PDF over `PDF_MAX` isn't
/// even asked for.
#[tauri::command]
pub async fn viewer_pdf(
    app: AppHandle,
    state: State<'_, AppState>,
    id: u64,
    size: Option<u64>,
) -> Result<tauri::ipc::Response, String> {
    if let Some(size) = size.filter(|size| *size > PDF_MAX) {
        return Err(too_big(size));
    }
    let cli_path = state.cli.path_or_err()?;
    ensure_session(&app, &cli_path).await?;
    let directory = transfer::app_cache_dir(&app)?.join("viewer");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let random = uuid::Uuid::new_v4().simple().to_string();
    let destination = directory.join(format!("{id}-{}.pdf", &random[..8]));
    let args = vec![
        "download".to_string(),
        crate::target::file(id),
        "-o".to_string(),
        destination.to_string_lossy().to_string(),
        "--json".to_string(),
    ];
    let run = tokio::time::timeout(
        PDF_TIMEOUT,
        cli::run_envelope_ok::<serde_json::Value, serde_json::Value>(&app, &cli_path, &args),
    )
    .await;
    let bytes = match run {
        Err(_) => {
            let _ = std::fs::remove_file(&destination);
            Err(
                "El PDF está tardando demasiado en llegar. Vuelve a intentarlo o descárgalo."
                    .to_string(),
            )
        }
        Ok(Err(error)) => {
            let _ = std::fs::remove_file(&destination);
            Err(error)
        }
        Ok(Ok(_)) => take_pdf(&destination),
    };
    Ok(tauri::ipc::Response::new(bytes?))
}

// ---------- The length of each video ----------

/// How long a video lasts, for the badge on its thumbnail in the photo grid.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct VideoDuration {
    pub id: u64,
    /// Seconds; none where the service says no (it is not asked again for
    /// it until a video the page doesn't know is shown).
    pub duration: Option<f64>,
}

/// What is kept of the lengths: one account's, as the last `media videos`
/// said, every video of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    service: Service,
    phone: Option<String>,
    videos: BTreeMap<u64, Option<f64>>,
}

/// The lengths of the account's videos, kept for the next time Cámara
/// opens. A video's length doesn't change, and `media videos` lists the
/// whole account: asked for once, and again only when a video that came
/// after it is shown. In memory and in `video-durations.json`, for the
/// account of the last session only (another service's or phone's isn't
/// used); `forget_listings` removes it with the listings.
pub struct VideoLengths {
    path: Option<PathBuf>,
    inner: Mutex<Option<Stored>>,
}

impl Default for VideoLengths {
    fn default() -> Self {
        Self::load(None)
    }
}

impl VideoLengths {
    pub fn load(path: Option<PathBuf>) -> Self {
        let stored = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|raw| serde_json::from_str::<Stored>(&raw).ok());
        Self {
            path,
            inner: Mutex::new(stored),
        }
    }

    /// The lengths kept for this account, if there are any.
    pub fn get(&self, service: Service, phone: Option<&str>) -> Option<Vec<VideoDuration>> {
        let inner = self.inner.lock().unwrap();
        let stored = inner.as_ref()?;
        if stored.service != service || !phones_fit(stored.phone.as_deref(), phone) {
            return None;
        }
        Some(
            stored
                .videos
                .iter()
                .map(|(id, duration)| VideoDuration {
                    id: *id,
                    duration: *duration,
                })
                .collect(),
        )
    }

    /// Keep `videos` as this account's (all of them, as `media videos` lists
    /// them), in place of what was kept.
    pub fn set(&self, service: Service, phone: Option<String>, videos: &[VideoDuration]) {
        *self.inner.lock().unwrap() = Some(Stored {
            service,
            phone,
            videos: videos.iter().map(|v| (v.id, v.duration)).collect(),
        });
    }

    /// Write what is kept to its file (nothing without one).
    pub fn save(&self) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let Some(raw) = self
            .inner
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|stored| serde_json::to_vec(stored).ok())
        else {
            return;
        };
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, raw).is_ok() && std::fs::rename(&temporary, path).is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
    }

    /// Forget them, on disk too.
    pub fn clear(&self) {
        *self.inner.lock().unwrap() = None;
        if let Some(path) = self.path.as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_starts_as_one_does() {
        assert!(checked_pdf(b"%PDF-1.7\n1 0 obj".to_vec()).is_ok());
        // Some writers put a few bytes before it.
        assert!(checked_pdf(b"\xEF\xBB\xBF%PDF-1.4".to_vec()).is_ok());
        let mut late = vec![b' '; 2000];
        late.extend_from_slice(b"%PDF-1.4");
        assert!(checked_pdf(late).is_err());
        assert!(checked_pdf(b"<html>no es un PDF</html>".to_vec()).is_err());
        assert!(checked_pdf(Vec::new()).is_err());
    }

    #[test]
    fn a_pdf_that_is_too_big_is_told_in_megabytes() {
        let message = too_big(PDF_MAX + 1);
        assert!(
            message.contains("65 MB") && message.contains("hasta 64 MB"),
            "{message}"
        );
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("o2cloud-viewer-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_downloaded_pdf_is_read_once_and_removed() {
        let dir = scratch("pdf");
        let file = dir.join("1.pdf");
        std::fs::write(&file, b"%PDF-1.4 hola").unwrap();
        assert_eq!(take_pdf(&file).unwrap(), b"%PDF-1.4 hola");
        assert!(!file.exists());
        // Not a PDF: refused, and removed all the same.
        std::fs::write(&file, b"<html>").unwrap();
        assert!(take_pdf(&file).is_err());
        assert!(!file.exists());
        // Nothing there: the error, not a panic.
        assert!(take_pdf(&file).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn lengths() -> Vec<VideoDuration> {
        vec![
            VideoDuration {
                id: 104,
                duration: Some(1.0),
            },
            VideoDuration {
                id: 105,
                duration: None,
            },
            VideoDuration {
                id: 106,
                duration: Some(0.4),
            },
        ]
    }

    /// Kept for the next launch, for the account that listed them only.
    #[test]
    fn the_lengths_are_kept_for_the_account_that_listed_them() {
        let dir = scratch("lengths");
        let path = dir.join("video-durations.json");
        let kept = VideoLengths::load(Some(path.clone()));
        assert!(kept.get(Service::O2, None).is_none());
        kept.set(Service::O2, Some("+34600000000".into()), &lengths());
        kept.save();

        let again = VideoLengths::load(Some(path.clone()));
        assert_eq!(
            again.get(Service::O2, Some("+34600000000")).unwrap(),
            lengths()
        );
        // A `status` that says no phone fits (as the queue's).
        assert_eq!(again.get(Service::O2, None).unwrap(), lengths());
        // Another service, or another phone: none of it.
        assert!(again.get(Service::Movistar, Some("+34600000000")).is_none());
        assert!(again.get(Service::O2, Some("+34611111111")).is_none());

        // What a later `media videos` says replaces it whole.
        again.set(Service::O2, Some("+34600000000".into()), &lengths()[..1]);
        assert_eq!(again.get(Service::O2, None).unwrap().len(), 1);

        again.clear();
        assert!(!path.exists());
        assert!(
            VideoLengths::load(Some(path))
                .get(Service::O2, None)
                .is_none()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_file_is_no_lengths() {
        let dir = scratch("damaged");
        let path = dir.join("video-durations.json");
        std::fs::write(&path, "{no es json").unwrap();
        assert!(
            VideoLengths::load(Some(path))
                .get(Service::O2, None)
                .is_none()
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
