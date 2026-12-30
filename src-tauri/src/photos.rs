//! Photos library access (PhotoKit on macOS and the iPhone, MediaStore on
//! Android) for uploading originals straight from Fotos. The actual calls
//! live in `photos.m` and `phone_android.rs`; this module turns them into
//! async Tauri commands and progress events. `cfg(photos)` (build.rs): where
//! there is such a library.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
#[cfg(photos)]
use tauri::Emitter;

#[cfg(photos)]
use crate::types::TransferProgress;

/// An item in the Photos library, as listed by PhotoKit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoAsset {
    /// PhotoKit's `localIdentifier`, used to fetch the asset again.
    pub id: String,
    /// Original filename, such as `IMG_1234.MOV`.
    pub name: String,
    /// Original size in bytes, or 0 when PhotoKit does not expose it.
    #[serde(default)]
    pub size: u64,
    /// Creation date in Unix milliseconds.
    #[serde(default)]
    pub date: Option<i64>,
    /// Video duration in seconds; 0 for photos.
    #[serde(default)]
    pub duration: f64,
    /// "video" or "photo".
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// The unedited original's filename, when the file to upload is the
    /// edited version (see `name_after_original`). Not sent to the front.
    /// Only macOS's Photos has edited items.
    #[serde(default, skip_serializing)]
    #[cfg_attr(not(photos), allow(dead_code))]
    pub original_name: Option<String>,
}

impl PhotoAsset {
    /// The name to upload under: an edited photo or video's file is
    /// PhotoKit's render, always named `FullSizeRender.<ext>`, so every
    /// edited item would get the same name in O2 and collide with the
    /// first one. Use the original's name with the render's extension
    /// (`IMG_1234.HEIC` edited → `IMG_1234.jpeg`), as Photos does when it
    /// exports an edited item.
    #[cfg_attr(not(photos), allow(dead_code))]
    fn name_after_original(&mut self) {
        self.name = upload_name(&self.name, self.original_name.as_deref());
    }
}

/// `PhotoExtra::kind` of a Live Photo's video.
pub const PAIRED_VIDEO: i32 = 1;

/// A secondary file of an asset, uploaded next to its primary one: the
/// video of a Live Photo, or the RAW of a RAW+JPEG pair (PhotoKit's
/// `PairedVideo`/`FullSizePairedVideo` and `AlternatePhoto` resources).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhotoExtra {
    /// 1 = the Live Photo's video, 2 = the RAW (see `o2_photos_export`).
    pub kind: i32,
    /// The resource's filename, as for `PhotoAsset::name`.
    pub name: String,
    #[serde(default)]
    pub size: u64,
    /// The unedited video's filename when this is an edited one's render.
    #[serde(default)]
    pub original_name: Option<String>,
}

impl PhotoExtra {
    /// This file as an asset of its own, to name, compare and export like
    /// the primary one: same id and date, its own name and size.
    pub fn as_asset(&self, of: &PhotoAsset) -> PhotoAsset {
        PhotoAsset {
            name: upload_name(&self.name, self.original_name.as_deref()),
            size: self.size,
            original_name: None,
            ..of.clone()
        }
    }
}

/// The name a Photos file goes up under: its own plus the capture date and
/// time (UTC, so any machine makes the same name), before the extension:
/// `IMG_0001.JPG` taken at 2026-12-01 10:15:30 UTC → `IMG_0001_2026-12-01_101530.JPG`.
/// A camera repeats its numbers (a new card, a reset counter, two phones),
/// and everything from Photos goes to one flat folder: with the bare name,
/// a second, different photo found the first one's name taken. The name is
/// still only a hint: a file is the same one when its size and SHA-256 (and
/// capture date) are. Without a date the name stays as it is.
///
/// Android's cameras already name theirs by the moment
/// (`PXL_20261201_101530123.jpg`): there, those stay as they are too.
pub fn dated_name(name: &str, date_ms: Option<i64>) -> String {
    if cfg!(target_os = "android") && says_its_moment(name) {
        return name.to_string();
    }
    let Some(ms) = date_ms.filter(|ms| *ms > 0) else {
        return name.to_string();
    };
    let secs = ms.div_euclid(1000);
    let (year, month, day) = crate::zipper::civil_from_days(secs.div_euclid(86_400));
    let rest = secs.rem_euclid(86_400);
    let stamp = format!(
        "{year:04}-{month:02}-{day:02}_{:02}{:02}{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    );
    let (stem, ext) = split_name(name);
    // Already carrying it (an item exported before, named by its date).
    if stem.ends_with(&stamp) {
        return name.to_string();
    }
    match ext {
        Some(ext) => format!("{stem}_{stamp}.{ext}"),
        None => format!("{stem}_{stamp}"),
    }
}

/// Whether `name` carries a date and a time to the second, as Android's
/// cameras write them: `20261201_101530`, with any separator or none.
fn says_its_moment(name: &str) -> bool {
    let digits = |text: &str, most: usize| {
        text.bytes()
            .take(most)
            .take_while(u8::is_ascii_digit)
            .count()
    };
    name.match_indices("20").any(|(at, _)| {
        let from = &name[at..];
        let first = !name[..at].ends_with(|c: char| c.is_ascii_digit());
        if !first || digits(from, 8) < 8 {
            return false;
        }
        let day = &from[..8];
        let time = from[8..].trim_start_matches(['_', '-', ' ']);
        (1..=12).contains(&day[4..6].parse().unwrap_or(0))
            && (1..=31).contains(&day[6..8].parse().unwrap_or(0))
            && digits(time, 6) == 6
            && time[..2] < *"24"
            && time[2..4] < *"60"
            && time[4..6] < *"60"
    })
}

/// `name_after_original`, as a pure function.
fn upload_name(render: &str, original: Option<&str>) -> String {
    let Some(original) = original.map(str::trim).filter(|o| !o.is_empty()) else {
        return render.to_string();
    };
    let (original_stem, original_ext) = split_name(original);
    // Nothing to name it after (or only an extension, like `.HEIC`).
    if original_stem.is_empty() || original_stem.starts_with('.') {
        return render.to_string();
    }
    let (_, render_ext) = split_name(render);
    match render_ext.or(original_ext) {
        Some(ext) => format!("{original_stem}.{ext}"),
        None => original_stem.to_string(),
    }
}

/// A file name's stem and extension (none for `.hidden` or `name.`).
fn split_name(name: &str) -> (&str, Option<&str>) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => (&name[..dot], Some(&name[dot + 1..])),
        _ => (name, None),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoList {
    pub assets: Vec<PhotoAsset>,
    /// Matching assets in the Photos library; when `truncated`, there was at
    /// least one more after this page.
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoAlbum {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoAlbums {
    #[serde(default)]
    pub albums: Vec<PhotoAlbum>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoThumbnail {
    pub data: String,
}

pub fn available() -> bool {
    cfg!(photos)
}

#[cfg(photos)]
fn status_name(status: i32) -> &'static str {
    match status {
        0 => "not_determined",
        1 => "restricted",
        2 => "denied",
        3 => "authorized",
        4 => "limited",
        _ => "unknown",
    }
}

pub fn authorization_status() -> String {
    #[cfg(photos)]
    {
        let status = unsafe { ffi::o2_photos_authorization_status() };
        status_name(status).to_string()
    }
    #[cfg(not(photos))]
    {
        "unavailable".to_string()
    }
}

pub async fn request_access() -> Result<String, String> {
    #[cfg(photos)]
    {
        let status = tokio::task::spawn_blocking(|| unsafe { ffi::o2_photos_request_access() })
            .await
            .map_err(|err| err.to_string())?;
        Ok(status_name(status).to_string())
    }
    #[cfg(not(photos))]
    {
        Err("Subir desde Fotos solo está disponible en macOS.".into())
    }
}

/// PHAssetMediaType: 1 = image, 2 = video, anything else = all.
#[cfg_attr(not(photos), allow(dead_code))]
fn media_type_code(media_type: &str) -> i32 {
    match media_type {
        "photo" => 1,
        "video" => 2,
        _ => 0,
    }
}

/// A page of the library's items (with `media_type` and the filters), newest
/// first. Without `min_size`, names and sizes come from `details` when kept
/// there (`photo_cache`): only new or changed items are read.
#[allow(clippy::too_many_arguments)]
pub async fn list(
    details: std::sync::Arc<crate::photo_cache::PhotoDetails>,
    media_type: &str,
    min_size: u64,
    album_id: Option<String>,
    favorites_only: bool,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    offset: u32,
    limit: u32,
) -> Result<PhotoList, String> {
    #[cfg(photos)]
    {
        let media_type = media_type_code(media_type);
        let album = album_id
            .filter(|id| !id.is_empty())
            .map(|id| {
                std::ffi::CString::new(id).map_err(|_| "Álbum de Fotos inválido.".to_string())
            })
            .transpose()?;
        let whole_library = media_type == 0
            && album.is_none()
            && !favorites_only
            && start_ms.is_none()
            && end_ms.is_none();
        if min_size == 0 {
            let page_album = album.clone();
            let listed = async {
                let raw = tokio::task::spawn_blocking(move || unsafe {
                    take_string(ffi::o2_photos_page_json(
                        media_type,
                        limit,
                        offset,
                        page_album.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()),
                        if favorites_only { 1 } else { 0 },
                        start_ms.unwrap_or(0),
                        end_ms.unwrap_or(0),
                    ))
                })
                .await
                .map_err(|err| err.to_string())??;
                let page: CheapPage = parse_payload(&raw)?;
                if page.fallback {
                    return Ok(None);
                }
                cached_page(details, page, whole_library, offset).await.map(Some)
            };
            // Whatever goes wrong this way, the page is still listed the
            // way it was before the cache (below), which says its own error.
            match listed.await {
                Ok(Some(list)) => return Ok(list),
                Ok(None) => {}
                Err(error) => eprintln!("Fotos: lista sin la caché de nombres y tamaños: {error}"),
            }
        }
        let raw = tokio::task::spawn_blocking(move || unsafe {
            take_string(ffi::o2_photos_list_json(
                media_type,
                min_size,
                limit,
                offset,
                album.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()),
                if favorites_only { 1 } else { 0 },
                start_ms.unwrap_or(0),
                end_ms.unwrap_or(0),
            ))
        })
        .await
        .map_err(|err| err.to_string())??;
        let mut list: PhotoList = parse_payload(&raw)?;
        list.assets.iter_mut().for_each(PhotoAsset::name_after_original);
        Ok(list)
    }
    #[cfg(not(photos))]
    {
        let _ = (
            details,
            media_type,
            min_size,
            album_id,
            favorites_only,
            start_ms,
            end_ms,
            offset,
            limit,
        );
        Err("Subir desde Fotos solo está disponible en macOS.".into())
    }
}

/// A page as `o2_photos_page_json` lists it: without names nor sizes, or
/// `fallback` when this macOS can't filter in the fetch.
#[cfg(photos)]
#[derive(Deserialize)]
struct CheapPage {
    #[serde(default)]
    fallback: bool,
    #[serde(default)]
    assets: Vec<crate::photo_cache::CheapAsset>,
    #[serde(default)]
    total: u64,
    #[serde(default)]
    truncated: bool,
}

#[cfg(photos)]
#[derive(Deserialize)]
struct DetailsRead {
    details: Vec<crate::photo_cache::AssetDetails>,
}

/// `page` with the names and sizes kept in `details`, reading those of the
/// items it doesn't have (or has from before they changed).
#[cfg(photos)]
async fn cached_page(
    details: std::sync::Arc<crate::photo_cache::PhotoDetails>,
    page: CheapPage,
    whole_library: bool,
    offset: u32,
) -> Result<PhotoList, String> {
    let missing = details.missing(&page.assets);
    if !missing.is_empty() {
        let ids = serde_json::to_string(&missing).map_err(|err| err.to_string())?;
        let ids = std::ffi::CString::new(ids).map_err(|_| "Elemento de Fotos inválido.".to_string())?;
        let raw = tokio::task::spawn_blocking(move || unsafe {
            take_string(ffi::o2_photos_details_json(ids.as_ptr()))
        })
        .await
        .map_err(|err| err.to_string())??;
        let read: DetailsRead = parse_payload(&raw)?;
        details.learn(read.details);
    }
    let last = !page.truncated;
    let ids: Vec<String> = page.assets.iter().map(|asset| asset.id.clone()).collect();
    details.note_page(whole_library, offset, &ids, page.total, last);
    let mut assets = details.assets(page.assets);
    assets.iter_mut().for_each(PhotoAsset::name_after_original);
    let saver = details.clone();
    tokio::task::spawn_blocking(move || saver.save_if_due(last));
    Ok(PhotoList {
        assets,
        total: page.total,
        truncated: page.truncated,
    })
}

/// Every photo and video of the library, the newest first, without what is
/// slow to read of them (`named`).
#[cfg(mobile)]
pub async fn library() -> Result<Vec<crate::photo_cache::CheapAsset>, String> {
    let raw = tokio::task::spawn_blocking(|| unsafe {
        take_string(ffi::o2_photos_page_json(0, u32::MAX, 0, std::ptr::null(), 0, 0, 0))
    })
    .await
    .map_err(|err| err.to_string())??;
    let page: CheapPage = parse_payload(&raw)?;
    if page.fallback {
        return Err("Fotos no ha dado la lista de fotos.".into());
    }
    Ok(page.assets)
}

/// `assets` with their names and sizes, less those no longer there.
#[cfg(mobile)]
pub async fn named(
    details: std::sync::Arc<crate::photo_cache::PhotoDetails>,
    assets: Vec<crate::photo_cache::CheapAsset>,
) -> Result<Vec<PhotoAsset>, String> {
    let page = CheapPage {
        fallback: false,
        total: assets.len() as u64,
        assets,
        truncated: true,
    };
    cached_page(details, page, false, 0).await.map(|list| list.assets)
}

pub async fn albums() -> Result<PhotoAlbums, String> {
    #[cfg(photos)]
    {
        let raw =
            tokio::task::spawn_blocking(|| unsafe { take_string(ffi::o2_photos_albums_json()) })
                .await
                .map_err(|err| err.to_string())??;
        parse_payload(&raw)
    }
    #[cfg(not(photos))]
    {
        Err("Subir desde Fotos solo está disponible en macOS.".into())
    }
}

pub async fn thumbnail(identifier: &str, size: u32) -> Result<PhotoThumbnail, String> {
    #[cfg(photos)]
    {
        let identifier = std::ffi::CString::new(identifier)
            .map_err(|_| "Identificador de Fotos inválido.".to_string())?;
        let size = size.clamp(16, 256) as i32;
        let raw = tokio::task::spawn_blocking(move || unsafe {
            take_string(ffi::o2_photos_thumbnail_json(identifier.as_ptr(), size))
        })
        .await
        .map_err(|err| err.to_string())??;
        parse_payload(&raw)
    }
    #[cfg(not(photos))]
    {
        let _ = (identifier, size);
        Err("Subir desde Fotos solo está disponible en macOS.".into())
    }
}

pub fn cancel_export(transfer_id: &str) -> bool {
    #[cfg(photos)]
    {
        let Ok(key) = std::ffi::CString::new(transfer_id) else {
            return false;
        };
        unsafe { ffi::o2_photos_cancel_export(key.as_ptr()) != 0 }
    }
    #[cfg(not(photos))]
    {
        let _ = transfer_id;
        false
    }
}

pub async fn asset(identifier: &str) -> Result<PhotoAsset, String> {
    #[cfg(photos)]
    {
        let identifier = std::ffi::CString::new(identifier)
            .map_err(|_| "Identificador de Fotos inválido.".to_string())?;
        let raw = tokio::task::spawn_blocking(move || unsafe {
            take_string(ffi::o2_photos_asset_json(identifier.as_ptr()))
        })
        .await
        .map_err(|err| err.to_string())??;
        let mut asset: PhotoAsset = parse_payload(&raw)?;
        asset.name_after_original();
        Ok(asset)
    }
    #[cfg(not(photos))]
    {
        let _ = identifier;
        Err("Subir desde Fotos solo está disponible en macOS.".into())
    }
}

/// A photo or video chosen on the iPhone, as the window shows it.
#[cfg(any(mobile, test))]
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Chosen {
    pub asset_id: String,
    /// The name it goes up under, less the date `dated_name` adds.
    pub name: String,
    /// 0 when PhotoKit doesn't say.
    pub size: u64,
    /// `image` or `video`.
    pub kind: &'static str,
    /// When it was made, in Unix milliseconds, as `PhotoAsset::date`.
    pub date: Option<i64>,
}

/// An item as `o2_photos_details_json` reads it.
#[cfg(any(mobile, test))]
#[derive(Deserialize)]
struct ChosenRead {
    id: String,
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    original_name: Option<String>,
    #[serde(default)]
    media_type: String,
    #[serde(default)]
    date: Option<i64>,
}

/// The items `ids` as `read` found them, in the order they were chosen, and
/// how many of them it didn't: with limited access, the picker shows the
/// whole library and PhotoKit only gives what the user let the app see.
#[cfg(any(mobile, test))]
fn chosen_of(ids: &[String], read: Vec<ChosenRead>) -> (Vec<Chosen>, usize) {
    let mut read: std::collections::HashMap<String, ChosenRead> =
        read.into_iter().map(|one| (one.id.clone(), one)).collect();
    let found: Vec<Chosen> = ids
        .iter()
        .filter_map(|id| read.remove(id))
        .map(|one| Chosen {
            name: upload_name(&one.name, one.original_name.as_deref()),
            size: one.size,
            kind: if one.media_type == "video" { "video" } else { "image" },
            date: one.date,
            asset_id: one.id,
        })
        .collect();
    let missing = ids.len() - found.len();
    (found, missing)
}

/// The items `ids`, which the user has just chosen: see `chosen_of`.
#[cfg(mobile)]
pub async fn chosen(ids: Vec<String>) -> Result<(Vec<Chosen>, usize), String> {
    #[derive(Deserialize)]
    struct Read {
        details: Vec<ChosenRead>,
    }
    let asked = serde_json::to_string(&ids).map_err(|err| err.to_string())?;
    let asked = std::ffi::CString::new(asked).map_err(|err| err.to_string())?;
    let raw = tokio::task::spawn_blocking(move || unsafe {
        take_string(ffi::o2_photos_details_json(asked.as_ptr()))
    })
    .await
    .map_err(|err| err.to_string())??;
    Ok(chosen_of(&ids, parse_payload::<Read>(&raw)?.details))
}

/// The secondary files of an asset (none for most): a Live Photo's video and
/// the RAW of a RAW+JPEG pair.
pub async fn extras(identifier: &str) -> Result<Vec<PhotoExtra>, String> {
    #[cfg(photos)]
    {
        let identifier = std::ffi::CString::new(identifier)
            .map_err(|_| "Identificador de Fotos inválido.".to_string())?;
        let raw = tokio::task::spawn_blocking(move || unsafe {
            take_string(ffi::o2_photos_extras_json(identifier.as_ptr()))
        })
        .await
        .map_err(|err| err.to_string())??;
        #[derive(Deserialize)]
        struct Extras {
            #[serde(default)]
            extras: Vec<PhotoExtra>,
        }
        Ok(parse_payload::<Extras>(&raw)?.extras)
    }
    #[cfg(not(photos))]
    {
        let _ = identifier;
        Ok(Vec::new())
    }
}

/// A filename that is safe to use inside the app's cache directory.
pub fn safe_file_name(name: &str) -> String {
    let base = name
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .replace(['/', '\\'], "_");
    if base.is_empty() || base == "." || base == ".." {
        return "archivo".into();
    }
    // Most filesystems stop at 255 bytes; leave room for a suffix. Count
    // bytes, not chars: a 200-char emoji name would still be too long.
    let mut safe = String::new();
    for character in base.chars() {
        if safe.len() + character.len_utf8() > 200 {
            break;
        }
        safe.push(character);
    }
    safe
}

/// Export a file of `asset` to `destination`: its original (`kind` 0) or one
/// of its secondary files (`PhotoExtra::kind`), reporting progress as an
/// upload in the transfers popover. Blocking PhotoKit work runs on a worker
/// thread.
pub async fn export(
    app: AppHandle,
    transfer_id: String,
    asset: PhotoAsset,
    kind: i32,
    destination: PathBuf,
) -> Result<(), String> {
    #[cfg(photos)]
    {
        let identifier = std::ffi::CString::new(asset.id.clone())
            .map_err(|_| "Identificador de Fotos inválido.".to_string())?;
        let destination = std::ffi::CString::new(destination.to_string_lossy().as_bytes())
            .map_err(|_| "Ruta temporal inválida.".to_string())?;
        let request_key = std::ffi::CString::new(transfer_id.clone())
            .map_err(|_| "Identificador de transferencia inválido.".to_string())?;
        let context = ExportContext {
            app,
            transfer_id,
            name: asset.name,
            total: asset.size,
            last_emit: std::sync::Mutex::new(
                std::time::Instant::now() - std::time::Duration::from_secs(1),
            ),
        };

        tokio::task::spawn_blocking(move || {
            let mut context = context;
            let error = unsafe {
                ffi::o2_photos_export(
                    identifier.as_ptr(),
                    kind,
                    destination.as_ptr(),
                    request_key.as_ptr(),
                    &mut context as *mut ExportContext as *mut std::os::raw::c_void,
                    Some(export_progress),
                )
            };
            if error.is_null() {
                Ok(())
            } else {
                let message = unsafe { std::ffi::CStr::from_ptr(error) }
                    .to_string_lossy()
                    .into_owned();
                unsafe { ffi::o2_photos_free(error) };
                // `O2PhotosNoConnection` in photos.m, only on iOS.
                Err(if message == "no-connection" {
                    crate::commands::NO_CONNECTION.into()
                } else {
                    message
                })
            }
        })
        .await
        .map_err(|err| err.to_string())?
    }
    #[cfg(not(photos))]
    {
        let _ = (app, transfer_id, asset, kind, destination);
        Err("Subir desde Fotos solo está disponible en macOS.".into())
    }
}

#[cfg(photos)]
struct ExportContext {
    app: AppHandle,
    transfer_id: String,
    name: String,
    total: u64,
    /// PhotoKit calls the data handler very often; the UI only needs a few
    /// updates per second.
    last_emit: std::sync::Mutex<std::time::Instant>,
}

#[cfg(photos)]
extern "C" fn export_progress(context: *mut std::os::raw::c_void, written: u64, total: u64) {
    if context.is_null() {
        return;
    }
    let context = unsafe { &*(context as *const ExportContext) };
    let total = if total > 0 { total } else { context.total };

    if total == 0 || written < total {
        let now = std::time::Instant::now();
        let Ok(mut last_emit) = context.last_emit.lock() else {
            return;
        };
        if now.duration_since(*last_emit) < std::time::Duration::from_millis(250) {
            return;
        }
        *last_emit = now;
    }

    let message = if total > 0 && written >= total {
        "Descargado de Fotos; preparando la subida…"
    } else {
        "Descargando de Fotos…"
    };
    let _ = context.app.emit(
        "transfer-progress",
        TransferProgress {
            id: context.transfer_id.clone(),
            kind: "upload".into(),
            name: context.name.clone(),
            phase: "export".into(),
            current: 0,
            total: 1,
            bytes_done: written,
            bytes_total: total,
            message: message.to_string(),
        },
    );
}

/// Android's, with the same shapes.
#[cfg(target_os = "android")]
use crate::phone_android::photos as ffi;

#[cfg(target_vendor = "apple")]
mod ffi {
    use std::os::raw::{c_char, c_int, c_void};

    pub type ProgressCallback = extern "C" fn(*mut c_void, u64, u64);

    unsafe extern "C" {
        pub fn o2_photos_authorization_status() -> c_int;
        pub fn o2_photos_request_access() -> c_int;
        pub fn o2_photos_albums_json() -> *mut c_char;
        pub fn o2_photos_thumbnail_json(identifier: *const c_char, size: c_int) -> *mut c_char;
        pub fn o2_photos_list_json(
            media_type: c_int,
            min_size: u64,
            limit: u32,
            offset: u32,
            album_id: *const c_char,
            favorites_only: c_int,
            start_ms: i64,
            end_ms: i64,
        ) -> *mut c_char;
        pub fn o2_photos_page_json(
            media_type: c_int,
            limit: u32,
            offset: u32,
            album_id: *const c_char,
            favorites_only: c_int,
            start_ms: i64,
            end_ms: i64,
        ) -> *mut c_char;
        pub fn o2_photos_details_json(ids_json: *const c_char) -> *mut c_char;
        pub fn o2_photos_asset_json(identifier: *const c_char) -> *mut c_char;
        pub fn o2_photos_extras_json(identifier: *const c_char) -> *mut c_char;
        pub fn o2_photos_export(
            identifier: *const c_char,
            kind: c_int,
            destination: *const c_char,
            request_key: *const c_char,
            context: *mut c_void,
            progress: Option<ProgressCallback>,
        ) -> *mut c_char;
        pub fn o2_photos_cancel_export(request_key: *const c_char) -> c_int;
        pub fn o2_photos_free(value: *mut c_char);
    }
}

#[cfg(photos)]
fn take_string(pointer: *mut std::os::raw::c_char) -> Result<String, String> {
    if pointer.is_null() {
        return Err("Fotos no ha devuelto datos.".into());
    }
    let text = unsafe { std::ffi::CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned();
    unsafe { ffi::o2_photos_free(pointer) };
    if text.is_empty() {
        return Err("Fotos ha devuelto una respuesta vacía.".into());
    }
    Ok(text)
}

#[cfg(photos)]
fn parse_payload<T: for<'de> Deserialize<'de>>(raw: &str) -> Result<T, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| format!("Respuesta inválida de Fotos: {err}"))?;
    if let Some(error) = value.get("error").and_then(|value| value.as_str()) {
        return Err(error.to_string());
    }
    serde_json::from_value(value).map_err(|err| format!("Respuesta inválida de Fotos: {err}"))
}

#[cfg(test)]
mod tests {
    use super::{dated_name, safe_file_name, upload_name, PhotoAsset, PhotoExtra};
    #[cfg(photos)]
    use super::{PhotoList, parse_payload};

    #[cfg(photos)]
    unsafe extern "C" {
        fn o2_photos_page_bounds(
            total: u64,
            offset: u32,
            limit: u32,
            start: *mut u64,
            count: *mut u64,
            truncated: *mut i32,
        );
        fn o2_photos_date_filter_bounds(
            start_ms: i64,
            end_ms: i64,
            start_seconds: *mut f64,
            end_seconds: *mut f64,
        );
    }

    #[test]
    fn photo_media_types_map_to_photokit_codes() {
        assert_eq!(super::media_type_code("photo"), 1);
        assert_eq!(super::media_type_code("video"), 2);
        assert_eq!(super::media_type_code("all"), 0);
        assert_eq!(super::media_type_code("otro"), 0);
    }

    #[cfg(photos)]
    #[test]
    fn photo_date_bounds_keep_the_rounded_millisecond_filter() {
        let bounds = |start_ms: i64, end_ms: i64| {
            let (mut start, mut end) = (0.0f64, 0.0f64);
            unsafe {
                o2_photos_date_filter_bounds(start_ms, end_ms, &mut start, &mut end);
            }
            (start, end)
        };
        let (start, end) = bounds(1_700_000_000_000, 1_700_000_001_000);
        assert!((start - 1_699_999_999.9995).abs() < 1e-9);
        assert!((end - 1_700_000_001.0005).abs() < 1e-9);
        // Same result as the loop's `llround(t * 1000)` check (positive
        // timestamps) just inside and outside the bounds.
        let start_ms = 1_700_000_000_000_i64;
        let end_ms = 1_700_000_001_000_i64;
        for (offset_ms, expected) in [
            (-0.6, false),
            (-0.4, true),
            (0.0, true),
            (999.9, true),
            (1000.4, true),
            (1000.6, false),
        ] {
            let t = (start_ms as f64 + offset_ms) / 1000.0;
            let in_range = t >= start && t < end;
            assert_eq!(in_range, expected, "offset {offset_ms} ms");
            let rounded = (t * 1000.0).round() as i64;
            assert_eq!(rounded >= start_ms && rounded <= end_ms, expected);
        }
    }

    #[cfg(photos)]
    #[test]
    fn photo_pages_are_sliced_from_the_fetch_count() {
        fn page(total: u64, offset: u32, limit: u32) -> (u64, u64, bool) {
            let (mut start, mut count, mut truncated) = (0u64, 0u64, 0i32);
            unsafe {
                o2_photos_page_bounds(
                    total,
                    offset,
                    limit,
                    &mut start,
                    &mut count,
                    &mut truncated,
                );
            }
            (start, count, truncated != 0)
        }

        // 52,017 items: only the requested 300 build dictionaries.
        assert_eq!(page(52_017, 0, 300), (0, 300, true));
        assert_eq!(page(52_017, 300, 300), (300, 300, true));
        assert_eq!(page(52_017, 51_900, 300), (51_900, 117, false));
        // An offset at or past the end gives an empty, non-truncated page.
        assert_eq!(page(52_017, 52_017, 300), (52_017, 0, false));
        assert_eq!(page(52_017, 60_000, 300), (52_017, 0, false));
        // A page longer than the library.
        assert_eq!(page(120, 0, 300), (0, 120, false));
        assert_eq!(page(120, 100, 300), (100, 20, false));
        // An empty library.
        assert_eq!(page(0, 0, 300), (0, 0, false));
    }

    #[cfg(photos)]
    #[test]
    fn photo_payloads_are_parsed_and_errors_are_surfaced() {
        let list: PhotoList = parse_payload(
            r#"{"assets":[{"id":"L0/1","name":"IMG_0001.MOV","size":433430,"date":1700000000000,"duration":2.5,"media_type":"video","width":1920,"height":1080}],"total":1,"truncated":false}"#,
        )
        .unwrap();
        assert_eq!(list.total, 1);
        assert!(!list.truncated);
        assert_eq!(list.assets[0].name, "IMG_0001.MOV");
        assert_eq!(list.assets[0].size, 433_430);
        assert_eq!(list.assets[0].date, Some(1_700_000_000_000));

        let list: PhotoList =
            parse_payload(r#"{"assets":[{"id":"L0/2","name":"a.jpg","date":null}]}"#).unwrap();
        assert_eq!(list.assets[0].date, None);

        let error: Result<PhotoList, String> = parse_payload(r#"{"error":"Sin acceso"}"#);
        assert_eq!(error.unwrap_err(), "Sin acceso");
    }

    #[test]
    fn edited_items_take_the_original_name() {
        // Photos' render of an edited item, named after the original.
        assert_eq!(upload_name("FullSizeRender.jpeg", Some("IMG_1234.HEIC")), "IMG_1234.jpeg");
        assert_eq!(upload_name("FullSizeRender.heic", Some("IMG_0042.HEIC")), "IMG_0042.heic");
        assert_eq!(upload_name("FullSizeRender.mov", Some("IMG_0007.MOV")), "IMG_0007.mov");
        // Distinct edited photos no longer share a name.
        assert_ne!(
            upload_name("FullSizeRender.jpeg", Some("IMG_0001.HEIC")),
            upload_name("FullSizeRender.jpeg", Some("IMG_0002.HEIC"))
        );
        // Not edited, or no original to name it after: as it was.
        assert_eq!(upload_name("IMG_1234.HEIC", None), "IMG_1234.HEIC");
        assert_eq!(upload_name("FullSizeRender.jpeg", Some("  ")), "FullSizeRender.jpeg");
        assert_eq!(upload_name("FullSizeRender.jpeg", Some(".HEIC")), "FullSizeRender.jpeg");
        // A render without an extension keeps the original's.
        assert_eq!(upload_name("FullSizeRender", Some("IMG_9.HEIC")), "IMG_9.HEIC");
        assert_eq!(upload_name("FullSizeRender", Some("Escaneo")), "Escaneo");
        // Only the last dot separates the extension.
        assert_eq!(upload_name("FullSizeRender.jpeg", Some("viaje.2024.HEIC")), "viaje.2024.jpeg");
    }

    #[cfg(photos)]
    #[test]
    fn listed_edited_items_are_named_after_the_original() {
        let mut list: PhotoList = parse_payload(
            r#"{"assets":[{"id":"L0/1","name":"FullSizeRender.jpeg","original_name":"IMG_0001.HEIC"},{"id":"L0/2","name":"IMG_0002.HEIC","original_name":null}]}"#,
        )
        .unwrap();
        list.assets.iter_mut().for_each(super::PhotoAsset::name_after_original);
        assert_eq!(list.assets[0].name, "IMG_0001.jpeg");
        assert_eq!(list.assets[1].name, "IMG_0002.HEIC");
        // The front never sees the original's name.
        let sent = serde_json::to_value(&list.assets[0]).unwrap();
        assert!(sent.get("original_name").is_none());
    }

    #[test]
    fn extras_are_named_and_sized_as_their_own_files() {
        let asset = PhotoAsset {
            id: "L0/1".into(),
            name: "IMG_0001.HEIC".into(),
            size: 100,
            date: Some(1_700_000_000_000),
            duration: 0.0,
            media_type: "photo".into(),
            width: 1,
            height: 1,
            original_name: None,
        };
        let video = PhotoExtra {
            kind: 1,
            name: "IMG_0001.MOV".into(),
            size: 500,
            original_name: None,
        };
        let as_asset = video.as_asset(&asset);
        assert_eq!(as_asset.name, "IMG_0001.MOV");
        assert_eq!(as_asset.size, 500);
        // Same item: the id and the capture date are the photo's.
        assert_eq!(as_asset.id, asset.id);
        assert_eq!(as_asset.date, asset.date);
        // An edited Live Photo's video render takes the original's name.
        let render = PhotoExtra {
            kind: 1,
            name: "FullSizeRender.mov".into(),
            size: 1,
            original_name: Some("IMG_0001.MOV".into()),
        };
        assert_eq!(render.as_asset(&asset).name, "IMG_0001.mov");
    }

    #[cfg(photos)]
    #[test]
    fn extras_payloads_are_parsed() {
        #[derive(serde::Deserialize)]
        struct Extras {
            extras: Vec<PhotoExtra>,
        }
        let list: Extras = parse_payload(
            r#"{"extras":[{"kind":1,"name":"IMG_0001.MOV","size":9,"original_name":null},{"kind":2,"name":"IMG_0001.DNG","size":20}]}"#,
        )
        .unwrap();
        assert_eq!(list.extras.len(), 2);
        assert_eq!(list.extras[1].kind, 2);
        assert_eq!(list.extras[1].original_name, None);
    }

    #[test]
    fn photos_with_the_same_name_get_their_capture_date() {
        // 2023-11-14 22:13:20 UTC.
        let at = Some(1_700_000_000_000);
        assert_eq!(dated_name("IMG_0001.JPG", at), "IMG_0001_2023-11-14_221320.JPG");
        // Two photos with one name and different dates no longer collide;
        // the same photo always gets the same name.
        assert_ne!(
            dated_name("IMG_0001.JPG", at),
            dated_name("IMG_0001.JPG", Some(1_700_000_001_000))
        );
        assert_eq!(dated_name("IMG_0001.JPG", at), dated_name("IMG_0001.JPG", at));
        // The Live Photo's video and the photo keep matching stems.
        assert_eq!(dated_name("IMG_0001.MOV", at), "IMG_0001_2023-11-14_221320.MOV");
        // Only the last dot is the extension; none is fine too.
        assert_eq!(dated_name("a.b.png", at), "a.b_2023-11-14_221320.png");
        assert_eq!(dated_name("Escaneo", at), "Escaneo_2023-11-14_221320");
        // Milliseconds don't matter; no date, or an unusable one, no change.
        assert_eq!(dated_name("IMG_0001.JPG", Some(1_700_000_000_999)), dated_name("IMG_0001.JPG", at));
        assert_eq!(dated_name("IMG_0001.JPG", None), "IMG_0001.JPG");
        assert_eq!(dated_name("IMG_0001.JPG", Some(0)), "IMG_0001.JPG");
        // Not added twice.
        let once = dated_name("IMG_0001.JPG", at);
        assert_eq!(dated_name(&once, at), once);
    }

    #[test]
    fn photos_chosen_with_limited_access_say_how_many_cant_be_read() {
        let read = r#"[
            {"id":"b","modified":1,"name":"FullSizeRender.jpeg","size":5,
             "original_name":"IMG_0002.HEIC","media_type":"photo","date":1685614830000},
            {"id":"a","name":"IMG_0001.MOV","size":0,"original_name":null,"media_type":"video","date":null}]"#;
        let ids = ["a", "out", "b"].map(String::from);
        let (found, missing) = super::chosen_of(&ids, serde_json::from_str(read).unwrap());
        // In the order they were chosen, whatever PhotoKit's.
        assert_eq!(
            serde_json::to_value(&found).unwrap(),
            serde_json::json!([
                {"asset_id":"a","name":"IMG_0001.MOV","size":0,"kind":"video","date":null},
                {"asset_id":"b","name":"IMG_0002.jpeg","size":5,"kind":"image","date":1685614830000i64},
            ])
        );
        assert_eq!(missing, 1);
        assert_eq!(super::chosen_of(&[], Vec::new()), (Vec::new(), 0));
    }

    #[test]
    fn a_cameras_own_moment_is_told_from_a_number() {
        for name in [
            "PXL_20261201_101530123.jpg",
            "IMG_20261201_101530.jpg",
            "20261201_101530.jpg",
            "VID_20261201_101530123~2.mp4",
            "Screenshot_20261201-101530.png",
        ] {
            assert!(super::says_its_moment(name), "{name}");
        }
        // Without the time (two of one day share it), a camera's number, and
        // digits that aren't a date.
        for name in [
            "IMG-20261201-WA0003.jpg",
            "IMG_0001.JPG",
            "IMG_2026.JPG",
            "20261201.jpg",
            "20269901_101530.jpg",
            "20261201_991530.jpg",
            "120261201_101530.jpg",
            "",
        ] {
            assert!(!super::says_its_moment(name), "{name}");
        }
    }

    #[test]
    fn photo_names_stay_inside_the_cache_directory() {
        assert_eq!(safe_file_name("IMG_1234.MOV"), "IMG_1234.MOV");
        assert_eq!(safe_file_name("../IMG_1234.MOV"), "IMG_1234.MOV");
        assert_eq!(safe_file_name("a/b\\c.mov"), "c.mov");
        assert_eq!(safe_file_name("  "), "archivo");
        assert_eq!(safe_file_name(".."), "archivo");
    }

    #[test]
    fn long_photo_names_are_cut_to_a_safe_length() {
        let name = "x".repeat(400);
        assert_eq!(safe_file_name(&name).chars().count(), 200);
        let name = "é".repeat(300);
        assert!(safe_file_name(&name).len() <= 200);
    }
}
