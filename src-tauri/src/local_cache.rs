//! What the app keeps on disk to go faster, how much it takes, and its
//! limits: nothing here grows without bound.
//!
//! - `listings.json`: the last folder listings (its own limits, `cache.rs`).
//! - `transfers/`, `photos/`: a transfer's parts and exported photos, by its
//!   job; a job's go when it ends. Those of no job in the queue (the app
//!   was closed halfway) go on start and with «Vaciar».
//! - `zips/`: folders zipped to upload (`prune_zip_cache`).
//! - `manifests/`: manifests read to index the library: at most
//!   `MANIFESTS_MAX_AGE` old and `MANIFESTS_MAX_BYTES` in all.
//! - The web view's own cache (thumbnails): the system limits it; only its
//!   size is told.

use std::path::Path;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::AppState;
use crate::transfer;

const MANIFESTS_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const MANIFESTS_MAX_BYTES: u64 = 100 * 1024 * 1024;

/// Bytes on disk, by what they are.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct CacheUsage {
    pub listings: u64,
    /// Transfers' parts, exported photos and zips.
    pub temporary: u64,
    pub manifests: u64,
    /// The web view's cache, which the system limits.
    pub webview: u64,
}

/// The size of a file, or of a folder and all in it (links not followed).
pub fn dir_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| dir_size(&entry.path())).sum())
        .unwrap_or(0)
}

/// Remove what is in `root` and belongs to no job in `keep` (an entry is a
/// job's when its name starts with the job's ID). The bytes freed.
pub fn prune_unused(root: &Path, keep: &[String]) -> u64 {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut freed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if keep.iter().any(|id| !id.is_empty() && name.starts_with(id.as_str())) {
            continue;
        }
        freed += remove(&entry.path());
    }
    freed
}

/// Keep `root` within `max_age` and `max_bytes`: older files go, then the
/// oldest until the rest fit. The bytes freed.
pub fn prune_by_age_and_size(root: &Path, max_age: Duration, max_bytes: u64) -> u64 {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut kept: Vec<(SystemTime, u64, std::path::PathBuf)> = Vec::new();
    let mut freed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(now);
        if now.duration_since(modified).unwrap_or_default() > max_age {
            freed += remove(&path);
        } else {
            kept.push((modified, dir_size(&path), path));
        }
    }
    kept.sort_by_key(|(modified, _, _)| *modified);
    let mut total: u64 = kept.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in kept {
        if total <= max_bytes {
            break;
        }
        freed += remove(&path);
        total -= size;
    }
    freed
}

fn remove(path: &Path) -> u64 {
    let size = dir_size(path);
    let removed = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    if removed.is_ok() { size } else { 0 }
}

/// The IDs of the queue's jobs, as the names of their folders begin.
fn job_ids(app: &AppHandle) -> Vec<String> {
    app.state::<AppState>()
        .queue
        .view()
        .jobs
        .iter()
        .map(|job| job.id.clone())
        .collect()
}

/// On start: what no job will use any more, and old manifests.
pub fn prune_on_start(app: &AppHandle) {
    let Ok(root) = transfer::app_cache_dir(app) else {
        return;
    };
    let keep = job_ids(app);
    prune_unused(&root.join("transfers"), &keep);
    prune_unused(&root.join("photos"), &keep);
    prune_by_age_and_size(&root.join("manifests"), MANIFESTS_MAX_AGE, MANIFESTS_MAX_BYTES);
}

fn usage(app: &AppHandle) -> Result<CacheUsage, String> {
    let root = transfer::app_cache_dir(app)?;
    let temporary = ["transfers", "photos", "zips"]
        .iter()
        .map(|dir| dir_size(&root.join(dir)))
        .sum();
    // The web view keeps its cache beside the app's own folder.
    let webview = root
        .parent()
        .map(|parent| dir_size(parent).saturating_sub(dir_size(&root)))
        .unwrap_or(0);
    Ok(CacheUsage {
        listings: dir_size(&root.join("listings.json")),
        temporary,
        manifests: dir_size(&root.join("manifests")),
        webview,
    })
}

/// How much the app's cache takes (Ajustes).
#[tauri::command]
pub async fn cache_usage(app: AppHandle) -> Result<CacheUsage, String> {
    tauri::async_runtime::spawn_blocking(move || usage(&app))
        .await
        .map_err(|error| error.to_string())?
}

/// Empty the cache: listings, manifests, and what no transfer in the
/// queue uses. Returns what is left (the web view's, and a pending
/// transfer's).
#[tauri::command]
pub async fn clear_cache(app: AppHandle, state: State<'_, AppState>) -> Result<CacheUsage, String> {
    state.forget_listings();
    let app_for_disk = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = transfer::app_cache_dir(&app_for_disk)?;
        let keep = job_ids(&app_for_disk);
        prune_unused(&root.join("transfers"), &keep);
        prune_unused(&root.join("photos"), &keep);
        crate::commands::prune_zip_cache(&app_for_disk);
        remove(&root.join("manifests"));
        usage(&app_for_disk)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("o2-cache-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn measures_a_folder_and_all_in_it() {
        let root = scratch("size");
        write(&root.join("a"), 10);
        write(&root.join("b/c"), 20);
        write(&root.join("b/d/e"), 5);
        assert_eq!(dir_size(&root), 35);
        assert_eq!(dir_size(&root.join("a")), 10);
        assert_eq!(dir_size(&root.join("missing")), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keeps_what_a_job_in_the_queue_uses() {
        let root = scratch("unused");
        // A job's folder, a folder upload's file of it (`<id>_…`), and two
        // left by jobs that are gone.
        write(&root.join("job-1/part.001"), 4);
        write(&root.join("job-1_photo/x.heic"), 3);
        write(&root.join("gone-2/part.001"), 7);
        write(&root.join("gone-3"), 2);
        let freed = prune_unused(&root, &["job-1".to_string()]);
        assert_eq!(freed, 9);
        assert!(root.join("job-1/part.001").exists());
        assert!(root.join("job-1_photo/x.heic").exists());
        assert!(!root.join("gone-2").exists());
        assert!(!root.join("gone-3").exists());
        // An empty ID keeps nothing.
        assert_eq!(prune_unused(&root, &[String::new()]), 7);
        assert_eq!(prune_unused(&scratch("none").join("missing"), &[]), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keeps_manifests_within_their_age_and_size() {
        let root = scratch("manifests");
        let old = root.join("old.json");
        write(&old, 5);
        let a_while_ago = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(a_while_ago)
            .unwrap();
        for (index, name) in ["first.json", "second.json", "third.json"].iter().enumerate() {
            let path = root.join(name);
            write(&path, 10);
            let when = SystemTime::now() - Duration::from_secs(60 * (3 - index as u64));
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
        }
        // Too old goes; then the oldest until the rest fit in 20 bytes.
        let freed = prune_by_age_and_size(&root, Duration::from_secs(30 * 24 * 60 * 60), 20);
        assert_eq!(freed, 15);
        assert!(!old.exists());
        assert!(!root.join("first.json").exists());
        assert!(root.join("second.json").exists());
        assert!(root.join("third.json").exists());
        // Within both: nothing goes.
        assert_eq!(prune_by_age_and_size(&root, Duration::from_secs(3600), 100), 0);
        std::fs::remove_dir_all(root).unwrap();
    }
}
