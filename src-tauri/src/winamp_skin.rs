//! The skin of the Winamp view: a classic Winamp 2 `.wsz` (a zip of
//! bitmaps) chosen by the user. A copy is kept in the app's config folder
//! (`winamp/skin.wsz`) so that it is still there at the next start, even if
//! the original is moved or deleted; without one, Webamp's own default skin
//! shows. The page gets the bytes and makes a blob URL of them.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

/// A skin bigger than this is refused (classic skins weigh tens or hundreds
/// of kilobytes; this leaves room for big ones).
pub const MAX_SKIN_BYTES: u64 = 16 * 1024 * 1024;
const SKIN_DIR: &str = "winamp";
const SKIN_FILE: &str = "skin.wsz";

/// Whether `bytes` look like a skin: a zip archive, within the size limit.
pub fn check_skin(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_SKIN_BYTES {
        return Err("La skin es demasiado grande (más de 16 MB).".into());
    }
    if !bytes.starts_with(b"PK\x03\x04") {
        return Err("Ese archivo no es una skin de Winamp (.wsz).".into());
    }
    Ok(())
}

fn skin_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join(SKIN_DIR);
    Ok(dir.join(SKIN_FILE))
}

/// Read and check the skin at `source` and keep a copy at `kept`.
pub fn keep_skin(source: &Path, kept: &Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(source)
        .map_err(|_| "No se pudo leer la skin.".to_string())?
        .len();
    if size > MAX_SKIN_BYTES {
        return Err("La skin es demasiado grande (más de 16 MB).".into());
    }
    let bytes = std::fs::read(source).map_err(|_| "No se pudo leer la skin.".to_string())?;
    check_skin(&bytes)?;
    if let Some(dir) = kept.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Written beside it and renamed: a half-written copy never replaces the
    // one there was.
    let partial = kept.with_extension("wsz.partial");
    std::fs::write(&partial, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&partial, kept).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The skin kept, if there is one and it still looks like a skin.
pub fn read_kept(kept: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(kept).ok()?;
    check_skin(&bytes).ok()?;
    Some(bytes)
}

/// The skin chosen before, as bytes; none (an empty buffer) for Webamp's
/// default skin.
#[tauri::command]
pub fn winamp_skin_get(app: AppHandle) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(read_kept(&skin_path(&app)?).unwrap_or_default()))
}

/// Use the `.wsz` at `path` from now on: checked, copied to the config
/// folder and returned as bytes.
#[tauri::command]
pub fn winamp_skin_set(app: AppHandle, path: String) -> Result<tauri::ipc::Response, String> {
    let bytes = keep_skin(Path::new(&path), &skin_path(&app)?)?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Back to Webamp's default skin.
#[tauri::command]
pub fn winamp_skin_clear(app: AppHandle) -> Result<(), String> {
    match std::fs::remove_file(skin_path(&app)?) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cumulo-skin-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_zips_within_the_limit_are_skins() {
        assert!(check_skin(b"PK\x03\x04rest").is_ok());
        assert!(check_skin(b"not a zip").is_err());
        assert!(check_skin(b"").is_err());
        let mut big = b"PK\x03\x04".to_vec();
        big.resize(MAX_SKIN_BYTES as usize + 1, 0);
        assert!(check_skin(&big).is_err());
    }

    #[test]
    fn keeps_a_copy_that_outlives_the_original() {
        let dir = temp_dir("keep");
        let source = dir.join("Original.wsz");
        std::fs::write(&source, b"PK\x03\x04skin").unwrap();
        let kept = dir.join("config").join("winamp").join("skin.wsz");
        assert_eq!(keep_skin(&source, &kept).unwrap(), b"PK\x03\x04skin");
        std::fs::remove_file(&source).unwrap();
        assert_eq!(read_kept(&kept).as_deref(), Some(&b"PK\x03\x04skin"[..]));
        assert!(!kept.with_extension("wsz.partial").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bad_file_leaves_the_kept_skin_alone() {
        let dir = temp_dir("bad");
        let kept = dir.join("skin.wsz");
        std::fs::write(&kept, b"PK\x03\x04old").unwrap();
        let bad = dir.join("bad.wsz");
        std::fs::write(&bad, b"text").unwrap();
        assert!(keep_skin(&bad, &kept).is_err());
        assert!(keep_skin(&dir.join("missing.wsz"), &kept).is_err());
        assert_eq!(read_kept(&kept).as_deref(), Some(&b"PK\x03\x04old"[..]));
        std::fs::write(&kept, b"garbage").unwrap();
        assert_eq!(read_kept(&kept), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
