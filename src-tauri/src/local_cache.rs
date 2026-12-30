//! What the app keeps on disk in its cache folder (`transfer::app_cache_dir`),
//! how much it takes, and how none of it grows without bound (from PR #4):
//!
//! - `listings.json`: the last folder listings, within `cache.rs`'s limits;
//!   `video-durations.json`, the length of each video (`viewer.rs`);
//!   `photos-details.json`, the name and size of each item of the Photos
//!   library (`photo_cache.rs`).
//! - `music/`: the songs' covers and qualities, within `song_notes.rs`'s
//!   limits.
//! - `viewer/`: a PDF on its way to the viewer, gone as soon as it is read.
//! - `transfers/<job>`: the parts of an upload or a download, gone when it
//!   ends; left behind when the app closed halfway, for the job to go on
//!   from them.
//! - `photos/<job>`: an item of Photos exported to be uploaded, the same.
//! - `zips/<folder>`: a folder zipped to be uploaded (`commands::zip_key`),
//!   until its job is gone.
//! - `manifests/`, `library/`: what a library sync or a manifest indexing
//!   downloads or writes, which nothing reads after it.
//!
//! On start and with «Vaciar caché», what no job of the queue needs goes:
//! the parts, photos and zips of a job still in the queue stay, whatever
//! its state (queued, running, paused, waiting for its disk or for its
//! service's session, failed to retry) and its service; on start, all the
//! parts and photos stay if the queue saved couldn't be read and was set
//! aside. `manifests/` and `library/` go when no sync or indexing runs.
//! Beside the app's folder, the web view keeps its own cache (thumbnails,
//! previews), which the system limits: only measured.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::{self, AppState};
use crate::queue::{Job, JobSpec};
use crate::transfer;

/// Bytes on disk, by what they are (Ajustes › Caché).
#[derive(Serialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CacheUsage {
    /// Folder listings, to show them at once (`listings.json`), the
    /// length of each video (`video-durations.json`) and the name and size
    /// of each item of the Photos library (`photos-details.json`).
    pub listings: u64,
    /// The songs' covers and qualities (`music/`).
    pub music: u64,
    /// Parts of uploads and downloads (`transfers/`).
    pub transfers: u64,
    /// Items of Photos exported to be uploaded (`photos/`).
    pub photos: u64,
    /// Folders zipped to be uploaded (`zips/`).
    pub zips: u64,
    /// What library syncs and manifest indexing left (`library/`,
    /// `manifests/`).
    pub library: u64,
    /// Of the parts, photos and zips, what jobs of the queue need: it stays.
    pub pending: u64,
    /// The web view's own cache, beside the app's folder.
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

/// Remove a file or a folder; the bytes freed.
fn remove(path: &Path) -> u64 {
    let size = dir_size(path);
    let removed = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) => Err(error),
    };
    if removed.is_ok() { size } else { 0 }
}

/// Remove what is in `root` that `kept` doesn't keep; the bytes freed.
/// `kept` is made once `root` was read: a job is in the queue before it
/// makes anything here, so what a job made since is never seen, let alone
/// removed.
fn prune<K: Fn(&str) -> bool>(root: &Path, kept: impl FnOnce() -> K) -> u64 {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    remove_unkept(entries, kept())
}

/// `prune`, asking `kept` right before each removal: for `zips/`, whose
/// names are folders', not jobs' (one queued again uses its folder's zip).
fn prune_each(root: &Path, kept: impl Fn(&str) -> bool) -> u64 {
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let entries: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    remove_unkept(entries, kept)
}

/// Remove each of `entries` that `kept` doesn't keep, asked as each comes
/// up; the bytes freed.
fn remove_unkept(entries: Vec<PathBuf>, kept: impl Fn(&str) -> bool) -> u64 {
    entries
        .into_iter()
        .filter(|path| {
            !path
                .file_name()
                .is_some_and(|name| kept(&name.to_string_lossy()))
        })
        .map(|path| remove(&path))
        .sum()
}

/// The names in `transfers/` and `photos/` of what `jobs` need: a job's
/// ID (a folder upload's files are in it), and the ID as a Photos export
/// names its folder.
fn job_names(jobs: &[Job]) -> HashSet<String> {
    jobs.iter()
        .flat_map(|job| [job.id.clone(), commands::safe_component(&job.id)])
        .collect()
}

/// The names in `zips/` of the folders `jobs` upload as a zip.
fn zip_names(jobs: &[Job]) -> HashSet<String> {
    jobs.iter()
        .filter_map(|job| match &job.spec {
            JobSpec::UploadPath {
                path, zip: true, ..
            } => Some(commands::zip_key(Path::new(path))),
            _ => None,
        })
        .collect()
}

/// Clean the cache folder `root` of what none of the queue's `jobs` (asked
/// for once each folder was read) needs: the parts and Photos exports only
/// if `parts`; `manifests/` and `library/` too if no sync or indexing
/// runs: `library_idle` holds them off (`Some`) while those two are
/// cleaned, and only then. The bytes freed.
fn prune_cache<G>(
    root: &Path,
    jobs: impl Fn() -> Vec<Job>,
    parts: bool,
    library_idle: impl FnOnce() -> Option<G>,
) -> u64 {
    let mut freed = 0;
    let parts_folders: &[&str] = if parts { &["transfers", "photos"] } else { &[] };
    for folder in parts_folders {
        freed += prune(&root.join(folder), || {
            let names = job_names(&jobs());
            move |name: &str| names.contains(name)
        });
    }
    // The queue as it is right before each zip goes: a folder queued again
    // meanwhile keeps its zip.
    freed += prune_each(&root.join("zips"), |name: &str| {
        zip_names(&jobs()).contains(name)
    });
    // A PDF the viewer was reading when the app closed.
    freed += prune(&root.join("viewer"), || |_: &str| false);
    if let Some(_idle) = library_idle() {
        for folder in ["manifests", "library"] {
            freed += prune(&root.join(folder), || |_: &str| false);
        }
    }
    freed
}

/// What is in the cache folder `root`, by kind, and how much of it the
/// queue's `jobs` need; `webview`, the web view's cache.
fn usage_of(root: &Path, jobs: &[Job], webview: u64) -> CacheUsage {
    let in_use = |folder: &str, names: &HashSet<String>| -> u64 {
        names
            .iter()
            .map(|name| dir_size(&root.join(folder).join(name)))
            .sum()
    };
    let jobs_names = job_names(jobs);
    let pending = in_use("transfers", &jobs_names)
        + in_use("photos", &jobs_names)
        + in_use("zips", &zip_names(jobs));
    CacheUsage {
        listings: dir_size(&root.join("listings.json"))
            + dir_size(&root.join("video-durations.json"))
            + dir_size(&root.join(crate::photo_cache::FILE)),
        music: dir_size(&root.join(crate::song_notes::FOLDER)),
        transfers: dir_size(&root.join("transfers")),
        photos: dir_size(&root.join("photos")),
        zips: dir_size(&root.join("zips")),
        library: dir_size(&root.join("library")) + dir_size(&root.join("manifests")),
        pending,
        webview,
    }
}

fn queue_jobs(app: &AppHandle) -> Vec<Job> {
    app.state::<AppState>().queue.view().jobs
}

fn usage(app: &AppHandle) -> Result<CacheUsage, String> {
    let root = transfer::app_cache_dir(app)?;
    // The web view keeps its cache beside the app's folder (macOS's
    // WebKit, Windows's EBWebView).
    let webview = root
        .parent()
        .map(|parent| dir_size(parent).saturating_sub(dir_size(&root)))
        .unwrap_or(0);
    Ok(usage_of(&root, &queue_jobs(app), webview))
}

/// On start, away from the window: what no job of the queue needs any
/// more goes (the app may have closed halfway through a transfer). Not
/// the parts nor the Photos exports if the queue saved couldn't be read
/// (`Queue::set_aside`): its jobs may be had again from the file set
/// aside. Its zips go, as before the cache was cleaned at all: a zip is
/// made again from its folder.
pub fn prune_on_start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(root) = transfer::app_cache_dir(&app) else {
            return;
        };
        let state = app.state::<AppState>();
        state.song_notes.prune();
        let parts = !state.queue.set_aside();
        prune_cache(&root, || queue_jobs(&app), parts, || state.library_idle());
    });
}

/// How much the app keeps on disk, by kind (Ajustes › Caché).
#[tauri::command]
pub async fn cache_usage(app: AppHandle) -> Result<CacheUsage, String> {
    tauri::async_runtime::spawn_blocking(move || usage(&app))
        .await
        .map_err(|error| error.to_string())?
}

/// «Vaciar caché»: the listings and the reads kept, and on disk what no
/// job of the queue needs. What is left after.
#[tauri::command]
pub async fn clear_cache(app: AppHandle, state: State<'_, AppState>) -> Result<CacheUsage, String> {
    state.forget_listings();
    state.photo_details.clear();
    state.song_notes.clear();
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = transfer::app_cache_dir(&app)?;
        let state = app.state::<AppState>();
        prune_cache(&root, || queue_jobs(&app), true, || state.library_idle());
        usage(&app)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::{DownloadArgs, JobState};
    use crate::service::Service;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("o2cloud-cache-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
    }

    fn upload(id: &str, path: &str, zip: bool) -> Job {
        Job::new(
            id.into(),
            JobSpec::UploadPath {
                path: path.into(),
                folder_id: Some(7),
                folder_path: "/Viajes".into(),
                on_conflict: None,
                known_sha256: None,
                zip,
                sync: None,
            },
            "Lisboa".into(),
            0,
            Some(Service::O2),
        )
    }

    fn photo(id: &str, service: Service) -> Job {
        Job::new(
            id.into(),
            JobSpec::UploadPhoto {
                asset_id: "asset-1".into(),
                folder_id: None,
                folder_path: "/".into(),
                auto: false,
            },
            "IMG_0001.HEIC".into(),
            0,
            Some(service),
        )
    }

    /// No library sync nor indexing runs: held off while cleaning.
    fn no_sync() -> Option<()> {
        Some(())
    }

    /// One runs: its folders are left alone.
    fn a_sync() -> Option<()> {
        None
    }

    fn download(id: &str) -> Job {
        let args: DownloadArgs = serde_json::from_value(serde_json::json!({
            "id": 12, "name": "Película.mkv", "dest": "/tmp/Película.mkv", "chunked": true,
        }))
        .unwrap();
        Job::new(
            id.into(),
            JobSpec::Download { args },
            "Película.mkv".into(),
            0,
            None,
        )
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

    /// Whatever a job still in the queue needs stays, in either service and
    /// whatever its state; what a job no longer there left goes.
    #[test]
    fn keeps_what_any_job_of_the_queue_needs() {
        let root = scratch("queue");
        // A folder upload queued (O2), half-sent: its files' parts.
        let queued = upload("job-queued", "/Users/x/Viajes", false);
        write(&root.join("transfers/job-queued/file-1/part.001"), 10);
        // A download running when the app closed.
        let mut running = download("job-running");
        running.state = JobState::Running;
        write(&root.join("transfers/job-running/part.003"), 10);
        // A Photos item of Movistar Cloud's, set aside for a session of its
        // service, its original exported.
        let mut waiting = photo("job-movistar", Service::Movistar);
        waiting.state = JobState::Waiting;
        waiting.waits_for = Some(Service::Movistar);
        write(&root.join("photos/job-movistar/IMG_0001.HEIC"), 10);
        // A folder zipped, waiting for its disk; and a failed one to retry.
        let mut zipped = upload("job-zip", "/Volumes/Disco/Fotos 2024", true);
        zipped.state = JobState::Waiting;
        write(
            &root.join(format!(
                "zips/{}/Fotos 2024.zip",
                commands::zip_key(Path::new("/Volumes/Disco/Fotos 2024"))
            )),
            10,
        );
        let mut failed = upload("job-failed", "/Users/x/Recetas", true);
        failed.state = JobState::Failed;
        write(
            &root.join(format!(
                "zips/{}/Recetas.zip",
                commands::zip_key(Path::new("/Users/x/Recetas"))
            )),
            10,
        );
        // What jobs gone from the queue left, and what syncs left.
        write(&root.join("transfers/job-gone/part.001"), 3);
        write(&root.join("transfers/stray.part"), 1);
        write(&root.join("photos/job-gone/IMG_0002.HEIC"), 3);
        write(
            &root.join(format!(
                "zips/{}/Trabajo.zip",
                commands::zip_key(Path::new("/Users/x/Trabajo"))
            )),
            3,
        );
        write(&root.join("manifests/123.json"), 2);
        write(&root.join("library/o2cloud-library-snapshot.json"), 2);
        write(&root.join("listings.json"), 4);
        let jobs = vec![queued, running, waiting, zipped, failed];

        let before = usage_of(&root, &jobs, 0);
        assert_eq!(before.pending, 50);
        assert_eq!(
            (before.transfers, before.photos, before.zips, before.library),
            (24, 13, 23, 4)
        );

        // A sync running: its folders stay.
        assert_eq!(prune_cache(&root, || jobs.clone(), true, a_sync), 10);
        assert!(root.join("library/o2cloud-library-snapshot.json").exists());
        assert!(root.join("manifests/123.json").exists());
        assert_eq!(prune_cache(&root, || jobs.clone(), true, no_sync), 4);

        let after = usage_of(&root, &jobs, 0);
        assert_eq!(after.pending, 50);
        assert_eq!(
            (after.transfers, after.photos, after.zips, after.library),
            (20, 10, 20, 0)
        );
        assert!(root.join("transfers/job-queued/file-1/part.001").exists());
        assert!(root.join("transfers/job-running/part.003").exists());
        assert!(root.join("photos/job-movistar/IMG_0001.HEIC").exists());
        assert!(!root.join("transfers/job-gone").exists());
        assert!(!root.join("transfers/stray.part").exists());
        assert!(!root.join("photos/job-gone").exists());
        // The listings are cache.rs's: not touched here.
        assert!(root.join("listings.json").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A Photos export's folder is the job's ID made safe for a path.
    #[test]
    fn a_photo_export_is_its_jobs_by_its_safe_name() {
        let root = scratch("photos");
        write(&root.join("photos/t-17_abc/IMG.HEIC"), 5);
        write(&root.join("photos/t-17/IMG.HEIC"), 5);
        let jobs = vec![photo("t-17.abc", Service::O2)];
        assert_eq!(prune_cache(&root, || jobs.clone(), true, no_sync), 5);
        assert!(root.join("photos/t-17_abc/IMG.HEIC").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// The jobs are asked for once a folder was read: a job added while it
    /// is cleaned (its things made after the reading) loses nothing.
    #[test]
    fn asks_for_the_jobs_after_reading_each_folder() {
        let root = scratch("order");
        write(&root.join("transfers/old/part.001"), 2);
        let asked = std::cell::Cell::new(0);
        let freed = prune_cache(
            &root,
            || {
                asked.set(asked.get() + 1);
                // A job added now, whose parts appear right after.
                write(&root.join("transfers/new/part.001"), 2);
                vec![]
            },
            true,
            a_sync,
        );
        assert_eq!(freed, 2);
        assert!(asked.get() >= 1);
        assert!(root.join("transfers/new/part.001").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A folder queued again as a zip while the zips are gone through keeps
    /// its zip, though no job had it when the cleaning started.
    #[test]
    fn asks_for_the_jobs_again_before_each_zip_goes() {
        let root = scratch("zips");
        let zip = |dir: &str| {
            root.join("zips")
                .join(commands::zip_key(Path::new(dir)))
                .join("z.zip")
        };
        write(&zip("/Users/x/Viajes"), 2);
        write(&zip("/Users/x/Recetas"), 2);
        let jobs = vec![
            upload("job-1", "/Users/x/Viajes", true),
            upload("job-2", "/Users/x/Recetas", true),
        ];
        let present = || {
            ["/Users/x/Viajes", "/Users/x/Recetas"]
                .iter()
                .filter(|dir| zip(dir).exists())
                .count()
        };
        // None queued until the first zip has gone; then both folders are.
        let freed = prune_cache(
            &root,
            || if present() == 2 { vec![] } else { jobs.clone() },
            true,
            a_sync,
        );
        assert_eq!(freed, 2);
        assert_eq!(present(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// With the queue saved set aside, unread, on start: the parts and
    /// Photos exports of the jobs in it stay; zips and the library's go.
    #[test]
    fn keeps_the_parts_of_a_queue_set_aside() {
        let root = scratch("aside");
        write(&root.join("transfers/job-1/part.001"), 2);
        write(&root.join("photos/job-2/IMG.HEIC"), 2);
        write(&root.join("zips/0123456789abcdef/Viajes.zip"), 2);
        write(&root.join("library/o2cloud-library-snapshot.json"), 2);
        assert_eq!(prune_cache(&root, Vec::new, false, no_sync), 4);
        assert!(root.join("transfers/job-1/part.001").exists());
        assert!(root.join("photos/job-2/IMG.HEIC").exists());
        assert!(!root.join("zips/0123456789abcdef").exists());
        assert!(!root.join("library/o2cloud-library-snapshot.json").exists());
        // Read, the queue says what they are: those of no job go.
        assert_eq!(prune_cache(&root, Vec::new, true, no_sync), 4);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Syncs and indexing are held off only while their own folders are
    /// cleaned: not while the parts, exports and zips are gone through.
    #[test]
    fn holds_off_the_library_only_for_its_folders() {
        let root = scratch("library");
        write(&root.join("transfers/old/part.001"), 2);
        write(&root.join("photos/old/IMG.HEIC"), 2);
        write(&root.join("zips/0123456789abcdef/Viajes.zip"), 2);
        write(&root.join("library/o2cloud-library-snapshot.json"), 2);
        write(&root.join("manifests/123.json"), 2);
        let log = std::cell::RefCell::new(Vec::new());
        /// Logs when it lets syncs start again.
        struct Held<'a>(&'a std::cell::RefCell<Vec<&'static str>>);
        impl Drop for Held<'_> {
            fn drop(&mut self) {
                self.0.borrow_mut().push("released");
            }
        }
        let freed = prune_cache(
            &root,
            || {
                log.borrow_mut().push("jobs");
                vec![]
            },
            true,
            || {
                log.borrow_mut().push("held");
                Some(Held(&log))
            },
        );
        assert_eq!(freed, 10);
        let log = log.into_inner();
        let held = log.iter().position(|step| *step == "held").unwrap();
        assert_eq!(log[held..], ["held", "released"], "{log:?}");
        assert!(log[..held].iter().all(|step| *step == "jobs"), "{log:?}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_empty_or_missing_cache_is_nothing() {
        let root = scratch("empty");
        assert_eq!(prune_cache(&root, Vec::new, true, no_sync), 0);
        assert_eq!(
            usage_of(&root.join("missing"), &[], 0),
            CacheUsage::default()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
