//! Shared upload library.
//!
//! Each device keeps a merged local copy and uploads an immutable snapshot of
//! the files it uploaded to `/.o2cloud-gui/library/` in O2. Every device
//! merges all snapshots, so a SHA-256 can be recognised anywhere in the
//! account without re-uploading the content. The `-gui` suffix leaves the
//! plain `.o2cloud` name free for the official app.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::cli;
use crate::cli_schema::Envelope;
use crate::service::Service;
use crate::transfer;
use crate::types::{LsResponse, MkdirOutput, RemoteFile, UploadItem, UploadOutput};

/// Hidden folder in the O2 account. The app hides it from its listings.
pub const LIBRARY_FOLDER: &str = "/.o2cloud-gui/library";
/// Snapshot files are `library-<device>-<timestamp>-<random>.json`.
const SNAPSHOT_PREFIX: &str = "library-";
const SNAPSHOT_VERSION: u32 = 1;
/// O2's listings lag behind uploads; don't distrust a copy this recently
/// recorded just because a fresh account listing does not show it yet.
const PRUNE_GRACE_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct LibrarySource {
    pub name: String,
    #[serde(default)]
    pub captured_at: Option<i64>,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryCopy {
    pub folder_id: Option<u64>,
    pub folder_path: String,
    pub remote_id: Option<u64>,
    pub remote_name: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub recorded_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub sources: Vec<LibrarySource>,
    #[serde(default)]
    pub copies: Vec<LibraryCopy>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LibrarySnapshot {
    pub version: u32,
    pub device_id: String,
    pub created_at: i64,
    #[serde(default)]
    pub entries: Vec<LibraryEntry>,
    /// Files in O2 known to come from Photos though no entry says so (one
    /// that was skipped for being there already, or sent without a hash).
    /// Added after 1.2.0, which ignores it: the version stays 1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos_ids: Vec<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotState {
    pub id: u64,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct NewUpload {
    pub sha256: String,
    pub size: u64,
    pub name: String,
    pub captured_at: Option<i64>,
    pub source: String,
    pub folder_id: Option<u64>,
    pub folder_path: String,
    pub remote_id: Option<u64>,
    pub remote_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryCopyView {
    pub folder_id: Option<u64>,
    pub folder_path: String,
    pub remote_id: Option<u64>,
    pub remote_name: String,
    pub display_name: String,
}

impl LibraryCopyView {
    pub fn from_copy(copy: &LibraryCopy) -> Self {
        Self {
            folder_id: copy.folder_id,
            folder_path: copy.folder_path.clone(),
            remote_id: copy.remote_id,
            remote_name: copy.remote_name.clone(),
            display_name: display_name(&copy.remote_name),
        }
    }

    pub fn from_remote_file(file: &RemoteFile) -> Option<Self> {
        let path = file.path.as_deref()?;
        Some(Self {
            folder_id: None,
            folder_path: parent_path(path),
            remote_id: Some(file.id),
            remote_name: file.name.clone(),
            display_name: display_name(&file.name),
        })
    }
}

fn display_name(name: &str) -> String {
    name.strip_suffix(".o2manifest.json")
        .or_else(|| name.strip_suffix(".o2split.json"))
        .unwrap_or(name)
        .to_string()
}

#[derive(Debug, Clone, Serialize)]
pub struct LibraryStats {
    pub files: u64,
    pub bytes: u64,
    pub copies: u64,
    pub devices: u64,
    pub last_sync: Option<i64>,
    pub pending_snapshot: bool,
    pub device_id: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredLibrary {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    entries: Vec<LibraryEntry>,
    #[serde(default)]
    snapshots: HashMap<String, SnapshotState>,
    #[serde(default)]
    folder_id: Option<u64>,
    #[serde(default)]
    last_sync: Option<i64>,
    #[serde(default)]
    pending_snapshot: bool,
    #[serde(default)]
    photos_own: Vec<u64>,
    #[serde(default)]
    photos_shared: Vec<u64>,
    /// The phone of the account it is (see `UploadLibrary::phone`); a file
    /// from before it says none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phone: Option<String>,
}

/// IDs of files in O2 known to come from Photos, independent of the entries
/// by SHA-256 (there is none for a file skipped for being there already, or
/// one sent without a hash, nor after «Olvidar biblioteca»).
#[derive(Debug, Default)]
struct PhotosIds {
    /// Marked by this device: in each snapshot it publishes.
    own: HashSet<u64>,
    /// Those of other devices' snapshots.
    shared: HashSet<u64>,
}

/// What of a library no snapshot of its device has yet (`pending_snapshot`
/// says there is some). Not saved: a library read with a snapshot pending
/// needs a whole one.
#[derive(Debug, Default)]
struct Unpublished {
    /// What `add_uploads` added since the last snapshot was made, in order:
    /// a snapshot of these alone (a delta) is enough, unless `all`.
    uploads: Vec<NewUpload>,
    /// More than those: a snapshot failed to go up, or the app closed
    /// before one did. The next has to be this device's whole one.
    all: bool,
}

pub struct UploadLibrary {
    path: PathBuf,
    device_id: String,
    entries: HashMap<String, LibraryEntry>,
    /// `name\0size\0captured_at` -> SHA-256 values.
    fingerprints: HashMap<String, Vec<String>>,
    snapshots: HashMap<String, SnapshotState>,
    folder_id: Option<u64>,
    last_sync: Option<i64>,
    pending_snapshot: bool,
    unpublished: Unpublished,
    photos: PhotosIds,
    /// The service whose account this library is (its file says it too).
    service: Service,
    /// The phone of the account, when known: two accounts can be of one
    /// service, and each has its own file (`library_file_of`), so one's
    /// hashes, copies and snapshot folder are never used nor published in
    /// the other. None: a library from before this field, which takes the
    /// phone of the first session of its service (`adopt_phone`) so a
    /// single-account user keeps their library.
    phone: Option<String>,
}

/// Where the library of `service`'s account is kept: O2 Cloud's in
/// `library.json`, as before Movistar Cloud; another service's in
/// `library-<service>.json`. Each account has its own hashes, copies and
/// snapshot folder (an ID in that account), so one service's library never
/// says a file is in the other, nor uploads a snapshot there.
pub fn library_file(service: Service) -> String {
    match service {
        Service::O2 => "library.json".into(),
        other => format!("library-{}.json", other.id()),
    }
}

/// Where the library of `service`'s account of `phone` is kept when
/// `library_file(service)` is another phone's: beside it, by phone.
pub fn library_file_of(service: Service, phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_alphanumeric).collect();
    match service {
        Service::O2 => format!("library-o2-{digits}.json"),
        other => format!("library-{}-{digits}.json", other.id()),
    }
}

impl UploadLibrary {
    /// The library of `service`'s account (whichever phone its file says).
    pub fn load(app: &AppHandle, service: Service) -> Self {
        Self::load_for(app, service, None)
    }

    /// The library of `service`'s account of `phone` (None: not known): the
    /// service's own file when it is that phone's, or nobody's yet (then it
    /// becomes `phone`'s); another phone's file is left alone, and this
    /// phone's has its own.
    pub fn load_for(app: &AppHandle, service: Service, phone: Option<&str>) -> Self {
        let dir = app.path().app_config_dir().ok();
        let place = |name: String| {
            dir.as_ref()
                .map(|dir| dir.join(&name))
                .unwrap_or_else(|| std::env::temp_dir().join(format!("o2cloud-{name}")))
        };
        let base = Self::load_from(place(library_file(service)), service);
        match phone {
            Some(phone) if !base.is_for(service, Some(phone)) => Self::load_from_for(
                place(library_file_of(service, phone)),
                service,
                Some(phone.to_string()),
            ),
            _ => {
                let mut base = base;
                base.adopt_phone(phone);
                base
            }
        }
    }

    /// Whether this library can be `service`'s account's of `phone`: the
    /// service the same, and the phones not two known, different ones.
    pub fn is_for(&self, service: Service, phone: Option<&str>) -> bool {
        self.service == service && crate::queue::phones_fit(self.phone.as_deref(), phone)
    }

    /// The phone of the account, when known.
    #[cfg(test)]
    pub fn phone(&self) -> Option<&str> {
        self.phone.as_deref()
    }

    /// A library of no phone yet is the account of the session's: it keeps
    /// it from now on. Saved when that changes anything.
    pub fn adopt_phone(&mut self, phone: Option<&str>) {
        if self.phone.is_none()
            && let Some(phone) = phone
        {
            self.phone = Some(phone.to_string());
            let _ = self.save();
        }
    }

    /// The library of `service`'s account kept at `path`.
    pub fn load_from(path: PathBuf, service: Service) -> Self {
        Self::load_from_for(path, service, None)
    }

    /// `load_from`, for the account of `phone` when its file says none.
    pub fn load_from_for(path: PathBuf, service: Service, phone: Option<String>) -> Self {
        let stored: StoredLibrary = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let device_id = if stored.device_id.trim().is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            stored.device_id
        };
        let mut library = Self {
            path,
            device_id,
            entries: stored
                .entries
                .into_iter()
                .map(|entry| (entry.sha256.clone(), entry))
                .collect(),
            fingerprints: HashMap::new(),
            snapshots: stored.snapshots,
            folder_id: stored.folder_id,
            last_sync: stored.last_sync,
            pending_snapshot: stored.pending_snapshot,
            unpublished: Unpublished {
                uploads: Vec::new(),
                all: stored.pending_snapshot,
            },
            photos: PhotosIds {
                own: stored.photos_own.into_iter().collect(),
                shared: stored.photos_shared.into_iter().collect(),
            },
            service,
            phone: stored.phone.or(phone),
        };
        library.rebuild_indexes();
        library
    }

    /// The service whose account this library is.
    pub fn service(&self) -> Service {
        self.service
    }

    #[cfg(test)]
    fn with_device(mut self, device_id: &str) -> Self {
        self.device_id = device_id.into();
        self
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn folder_id(&self) -> Option<u64> {
        self.folder_id
    }

    pub fn set_folder_id(&mut self, folder_id: u64) {
        self.folder_id = Some(folder_id);
    }

    pub fn last_sync(&self) -> Option<i64> {
        self.last_sync
    }

    pub fn mark_synced(&mut self) {
        self.last_sync = Some(now_ms());
    }

    pub fn pending_snapshot(&self) -> bool {
        self.pending_snapshot
    }

    /// A snapshot failed to go up, or is left for a later sync to publish:
    /// the next one is this device's whole.
    pub fn mark_snapshot_pending(&mut self) {
        self.pending_snapshot = true;
        self.unpublished.all = true;
    }

    /// The uploads added since this device's last snapshot as a snapshot of
    /// their own (a delta), if they are all there is to publish; and how
    /// many they are, for `mark_snapshot_done` once a snapshot made now
    /// (that one, or the whole `own_snapshot`) has gone up.
    pub fn unpublished(&self) -> (Option<LibrarySnapshot>, usize) {
        let waiting = &self.unpublished;
        let delta = (!waiting.all).then(|| self.snapshot_from_uploads(&waiting.uploads));
        (delta, waiting.uploads.len())
    }

    /// A snapshot went up with the first `uploads` of those that waited
    /// when it was made (`unpublished`); `whole`, with everything else of
    /// this device too. What `add_uploads` added while it went up still
    /// waits for the next one.
    pub fn mark_snapshot_done(&mut self, uploads: usize, whole: bool) {
        let waiting = &mut self.unpublished;
        waiting.uploads.drain(..uploads.min(waiting.uploads.len()));
        if whole {
            waiting.all = false;
        }
        self.pending_snapshot = waiting.all || !waiting.uploads.is_empty();
    }

    /// Drop every hash and snapshot reference. The device ID is kept so this
    /// device can publish a fresh snapshot later.
    pub fn forget(&mut self) {
        self.entries.clear();
        self.fingerprints.clear();
        self.snapshots.clear();
        self.folder_id = None;
        self.last_sync = None;
        self.pending_snapshot = false;
        self.unpublished = Unpublished::default();
        // What this device marked stays (it is not a hash, and is in the
        // snapshots it published); the others' come back with theirs.
        self.photos.shared.clear();
    }

    pub fn snapshots(&self) -> &HashMap<String, SnapshotState> {
        &self.snapshots
    }

    pub fn stats(&self) -> LibraryStats {
        let devices: HashSet<&str> = self
            .entries
            .values()
            .flat_map(|entry| entry.copies.iter().map(|copy| copy.device_id.as_str()))
            .filter(|device| !device.is_empty())
            .collect();
        LibraryStats {
            files: self.entries.len() as u64,
            bytes: self.entries.values().map(|entry| entry.size).sum(),
            copies: self
                .entries
                .values()
                .map(|entry| entry.copies.len() as u64)
                .sum(),
            devices: devices.len() as u64,
            last_sync: self.last_sync,
            pending_snapshot: self.pending_snapshot,
            device_id: self.device_id.clone(),
        }
    }

    /// The copies in the root of what was uploaded from Photos (from any
    /// device sharing the library): their IDs, and the names of those
    /// recorded without one. Cámara shows them with what the phone syncs.
    pub fn photos_in_root(&self) -> (HashSet<u64>, HashSet<String>) {
        let mut ids: HashSet<u64> = self.photos.own.union(&self.photos.shared).copied().collect();
        let mut names = HashSet::new();
        for entry in self.entries.values() {
            if !entry.sources.iter().any(|source| source.source == "photos") {
                continue;
            }
            for copy in entry.copies.iter().filter(|copy| copy.folder_path == "/") {
                match copy.remote_id {
                    Some(id) => {
                        ids.insert(id);
                    }
                    None => {
                        names.insert(crate::transfer::name_key(&copy.remote_name));
                    }
                }
            }
        }
        (ids, names)
    }

    pub fn lookup_hash(&self, sha256: &str) -> Option<&LibraryEntry> {
        self.entries.get(sha256)
    }

    /// The SHA-256 of the file `remote_id` of O2, if this app knows it.
    pub fn hash_of(&self, remote_id: u64) -> Option<String> {
        self.entries
            .values()
            .find(|entry| entry.copies.iter().any(|copy| copy.remote_id == Some(remote_id)))
            .map(|entry| entry.sha256.clone())
    }

    /// Whether a copy of `remote_name` is already recorded in this folder.
    pub fn has_copy(&self, folder_path: &str, remote_name: &str) -> bool {
        self.entries.values().any(|entry| {
            entry
                .copies
                .iter()
                .any(|copy| copy.folder_path == folder_path && copy.remote_name == remote_name)
        })
    }

    /// Whether any recorded file has this size. A content duplicate always
    /// has the same size, so this cheap check avoids hashing unique files.
    pub fn has_size(&self, size: u64) -> bool {
        self.entries.values().any(|entry| entry.size == size)
    }

    pub fn lookup_fingerprint(
        &self,
        name: &str,
        size: u64,
        captured_at: Option<i64>,
    ) -> Vec<&LibraryEntry> {
        self.fingerprints
            .get(&fingerprint(name, size, captured_at))
            .map(|hashes| {
                hashes
                    .iter()
                    .filter_map(|hash| self.entries.get(hash))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Add the files a batch just uploaded and rebuild the lookup indexes.
    /// They wait for this device's next snapshot (`unpublished`).
    pub fn add_uploads(&mut self, uploads: Vec<NewUpload>) {
        self.unpublished.uploads.extend(uploads.iter().cloned());
        for upload in uploads {
            let entry = self
                .entries
                .entry(upload.sha256.clone())
                .or_insert_with(|| LibraryEntry {
                    sha256: upload.sha256.clone(),
                    size: upload.size,
                    sources: Vec::new(),
                    copies: Vec::new(),
                });
            entry.size = upload.size;
            let source = LibrarySource {
                name: upload.name,
                captured_at: upload.captured_at,
                source: upload.source,
            };
            if !entry.sources.contains(&source) {
                entry.sources.push(source);
            }
            let copy = LibraryCopy {
                folder_id: upload.folder_id,
                folder_path: upload.folder_path,
                remote_id: upload.remote_id,
                remote_name: upload.remote_name,
                device_id: self.device_id.clone(),
                recorded_at: now_ms(),
            };
            let duplicate =
                entry
                    .copies
                    .iter()
                    .any(|existing| match (existing.remote_id, copy.remote_id) {
                        (Some(left), Some(right)) => left == right,
                        _ => {
                            existing.folder_path == copy.folder_path
                                && existing.remote_name == copy.remote_name
                        }
                    });
            if !duplicate {
                entry.copies.push(copy);
            }
        }
        self.pending_snapshot = true;
        self.rebuild_indexes();
    }

    /// Mark files in O2 (their IDs) as coming from Photos, for what is
    /// skipped as already there: no hash to record them by. They wait for
    /// this device's next snapshot, like the uploads.
    pub fn add_photos_ids(&mut self, ids: Vec<u64>) {
        let before = self.photos.own.len();
        self.photos.own.extend(ids);
        if self.photos.own.len() != before {
            self.pending_snapshot = true;
            self.unpublished.all = true;
        }
    }

    /// Merge a snapshot downloaded from O2. Returns true when something was
    /// new, so the caller can decide whether to save the local state.
    pub fn merge_snapshot(&mut self, snapshot: LibrarySnapshot) -> bool {
        let mut changed = false;
        for id in snapshot.photos_ids {
            changed |= self.photos.shared.insert(id);
        }
        for entry in snapshot.entries {
            if entry.sha256.trim().is_empty() {
                continue;
            }
            let target = self
                .entries
                .entry(entry.sha256.clone())
                .or_insert_with(|| LibraryEntry {
                    sha256: entry.sha256.clone(),
                    size: entry.size,
                    sources: Vec::new(),
                    copies: Vec::new(),
                });
            if target.size != entry.size {
                // Same content hash with a different size means a corrupt
                // snapshot; keep the existing entry.
                continue;
            }
            for source in entry.sources {
                if !target.sources.contains(&source) {
                    target.sources.push(source);
                    changed = true;
                }
            }
            for copy in entry.copies {
                let duplicate = target.copies.iter().any(|existing| {
                    match (existing.remote_id, copy.remote_id) {
                        (Some(left), Some(right)) => left == right,
                        _ => {
                            existing.folder_path == copy.folder_path
                                && existing.remote_name == copy.remote_name
                        }
                    }
                });
                if !duplicate {
                    target.copies.push(copy);
                    changed = true;
                }
            }
        }
        if changed {
            self.rebuild_indexes();
        }
        changed
    }

    pub fn remember_snapshot(&mut self, name: String, state: SnapshotState) {
        self.snapshots.insert(name, state);
    }

    pub fn forget_snapshot(&mut self, name: &str) {
        self.snapshots.remove(name);
    }

    /// Drop copies that no longer exist in a fresh `ls -a` listing. Entries
    /// with no remaining copy are removed. Returns true when something
    /// changed.
    pub fn prune_missing(
        &mut self,
        remote_ids: &HashSet<u64>,
        remote_paths: &HashSet<String>,
    ) -> bool {
        let before_photos = self.photos.own.len() + self.photos.shared.len();
        self.photos.own.retain(|id| remote_ids.contains(id));
        self.photos.shared.retain(|id| remote_ids.contains(id));
        let before_entries = self.entries.len();
        let before_copies: usize = self.entries.values().map(|entry| entry.copies.len()).sum();
        self.entries.retain(|_, entry| {
            entry.copies.retain(|copy| {
                if copy.recorded_at > 0 && now_ms() - copy.recorded_at < PRUNE_GRACE_MS {
                    return true;
                }
                if let Some(id) = copy.remote_id {
                    remote_ids.contains(&id)
                } else {
                    remote_paths.contains(&join_path(&copy.folder_path, &copy.remote_name))
                }
            });
            !entry.copies.is_empty()
        });
        let after_copies: usize = self.entries.values().map(|entry| entry.copies.len()).sum();
        let changed = before_entries != self.entries.len()
            || before_copies != after_copies
            || before_photos != self.photos.own.len() + self.photos.shared.len();
        if changed {
            self.rebuild_indexes();
        }
        changed
    }

    /// What this device marked as from Photos, in every snapshot it makes.
    fn own_photos_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.photos.own.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// The snapshot this device owns: entries with at least one copy made here.
    pub fn own_snapshot(&self) -> LibrarySnapshot {
        let entries = self
            .entries
            .values()
            .filter(|entry| {
                entry
                    .copies
                    .iter()
                    .any(|copy| copy.device_id == self.device_id)
            })
            .cloned()
            .collect();
        LibrarySnapshot {
            version: SNAPSHOT_VERSION,
            device_id: self.device_id.clone(),
            created_at: now_ms(),
            entries,
            photos_ids: self.own_photos_ids(),
        }
    }

    /// Snapshot containing only the entries from one upload batch. Devices
    /// merge snapshots, so a small delta is enough until compaction.
    pub fn snapshot_from_uploads(&self, uploads: &[NewUpload]) -> LibrarySnapshot {
        let mut entries: HashMap<String, LibraryEntry> = HashMap::new();
        for upload in uploads {
            if upload.sha256.trim().is_empty() {
                continue;
            }
            let entry = entries
                .entry(upload.sha256.clone())
                .or_insert_with(|| LibraryEntry {
                    sha256: upload.sha256.clone(),
                    size: upload.size,
                    sources: Vec::new(),
                    copies: Vec::new(),
                });
            entry.size = upload.size;
            let source = LibrarySource {
                name: upload.name.clone(),
                captured_at: upload.captured_at,
                source: upload.source.clone(),
            };
            if !entry.sources.contains(&source) {
                entry.sources.push(source);
            }
            let copy = LibraryCopy {
                folder_id: upload.folder_id,
                folder_path: upload.folder_path.clone(),
                remote_id: upload.remote_id,
                remote_name: upload.remote_name.clone(),
                device_id: self.device_id.clone(),
                recorded_at: now_ms(),
            };
            let duplicate =
                entry
                    .copies
                    .iter()
                    .any(|existing| match (existing.remote_id, copy.remote_id) {
                        (Some(left), Some(right)) => left == right,
                        _ => {
                            existing.folder_path == copy.folder_path
                                && existing.remote_name == copy.remote_name
                        }
                    });
            if !duplicate {
                entry.copies.push(copy);
            }
        }
        LibrarySnapshot {
            version: SNAPSHOT_VERSION,
            device_id: self.device_id.clone(),
            created_at: now_ms(),
            entries: entries.into_values().collect(),
            photos_ids: self.own_photos_ids(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let stored = StoredLibrary {
            version: SNAPSHOT_VERSION,
            device_id: self.device_id.clone(),
            entries: self.entries.values().cloned().collect(),
            snapshots: self.snapshots.clone(),
            folder_id: self.folder_id,
            last_sync: self.last_sync,
            pending_snapshot: self.pending_snapshot,
            photos_own: self.photos.own.iter().copied().collect(),
            photos_shared: self.photos.shared.iter().copied().collect(),
            phone: self.phone.clone(),
        };
        let raw = serde_json::to_vec_pretty(&stored).map_err(|error| error.to_string())?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let temporary = self.path.with_extension("json.tmp");
        std::fs::write(&temporary, raw).map_err(|error| error.to_string())?;
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(&self.path);
        }
        std::fs::rename(&temporary, &self.path).map_err(|error| error.to_string())
    }

    fn rebuild_indexes(&mut self) {
        self.fingerprints.clear();
        for entry in self.entries.values() {
            for source in &entry.sources {
                let key = fingerprint(&source.name, entry.size, source.captured_at);
                let hashes = self.fingerprints.entry(key).or_default();
                if !hashes.contains(&entry.sha256) {
                    hashes.push(entry.sha256.clone());
                }
            }
        }
    }
}

pub fn fingerprint(name: &str, size: u64, captured_at: Option<i64>) -> String {
    match captured_at {
        Some(date) => format!("{name}\u{0}{size}\u{0}{date}"),
        None => format!("{name}\u{0}{size}"),
    }
}

pub fn is_internal_name(name: &str) -> bool {
    name == ".o2cloud-gui" || name.starts_with(".o2cloud-gui")
}

pub fn is_internal_path(path: &str) -> bool {
    path.trim_start_matches('/').starts_with(".o2cloud-gui")
}

pub fn join_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{}/{}", parent.trim_end_matches('/'), name)
    }
}

pub fn parent_path(path: &str) -> String {
    match path.rsplit_once('/') {
        Some(("", _)) => "/".into(),
        Some((parent, _)) if !parent.is_empty() => parent.into(),
        _ => "/".into(),
    }
}

/// Ensure `/.o2cloud-gui/library` exists and return its folder ID.
pub async fn ensure_folder(app: &AppHandle, cli_path: &Path) -> Result<u64, String> {
    let args = vec![
        "mkdir".to_string(),
        "-p".to_string(),
        "--json".to_string(),
        LIBRARY_FOLDER.to_string(),
    ];
    let created = MkdirOutput::from_envelope(cli::run_envelope_ok(app, cli_path, &args).await?)?;
    Ok(created.id)
}

pub async fn list_snapshots(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: u64,
) -> Result<Vec<RemoteFile>, String> {
    let args = vec![
        "ls".to_string(),
        "--json".to_string(),
        crate::target::folder(folder_id),
    ];
    let listing = LsResponse::from_envelope(cli::run_envelope_ok(app, cli_path, &args).await?);
    Ok(listing
        .files
        .into_iter()
        .filter(|file| file.name.starts_with(SNAPSHOT_PREFIX) && file.name.ends_with(".json"))
        .collect())
}

/// Download the snapshot `file` and read it: none for one that came but
/// isn't a snapshot this app reads (`read_snapshot`), which a sync passes
/// over. An error only when it couldn't be downloaded.
pub async fn download_snapshot(
    app: &AppHandle,
    cli_path: &Path,
    file: &RemoteFile,
) -> Result<Option<LibrarySnapshot>, String> {
    let directory = transfer::app_cache_dir(app)?.join("library");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let destination = directory.join(safe_component(&file.name));
    let _ = std::fs::remove_file(&destination);
    download_quietly(app, cli_path, file.id, &destination).await?;
    Ok(std::fs::read_to_string(&destination)
        .ok()
        .and_then(|raw| read_snapshot(&raw)))
}

/// Download the file `id` to `destination`, with no row nor progress of it.
/// The error is the CLI's, if it failed (`SESSION_EXPIRED` for an ended
/// session).
pub async fn download_quietly(
    app: &AppHandle,
    cli_path: &Path,
    id: u64,
    destination: &Path,
) -> Result<(), String> {
    let args = vec![
        "download".to_string(),
        crate::target::file(id),
        "-o".to_string(),
        destination.to_string_lossy().to_string(),
        "--json".to_string(),
    ];
    cli::run_envelope_ok::<serde_json::Value, serde_json::Value>(app, cli_path, &args)
        .await
        .map(|_| ())
}

/// A downloaded snapshot, if it is one: not a corrupt file, nor a snapshot
/// of a version this app doesn't know.
fn read_snapshot(raw: &str) -> Option<LibrarySnapshot> {
    let snapshot: LibrarySnapshot = serde_json::from_str(raw).ok()?;
    (snapshot.version == SNAPSHOT_VERSION).then_some(snapshot)
}

/// Upload a snapshot to the library folder. Returns its remote name and ID
/// (when the CLI reports one).
pub async fn upload_snapshot(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: u64,
    snapshot: &LibrarySnapshot,
) -> Result<(String, Option<u64>, u64), String> {
    let directory = transfer::app_cache_dir(app)?.join("library");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let stamp = now_ms();
    let random = uuid::Uuid::new_v4().simple().to_string();
    let name = format!(
        "{SNAPSHOT_PREFIX}{}-{stamp}-{}.json",
        safe_component(snapshot.device_id.trim()),
        &random[..8]
    );
    let path = directory.join(&name);
    let raw = serde_json::to_vec_pretty(snapshot).map_err(|error| error.to_string())?;
    let size = raw.len() as u64;
    std::fs::write(&path, raw).map_err(|error| error.to_string())?;
    let args = snapshot_upload_args(&path, folder_id);
    let envelope: Envelope<UploadItem> = cli::run_envelope_ok(app, cli_path, &args).await?;
    Ok((name, Some(uploaded_id(envelope)?), size))
}

/// The CLI arguments to upload a snapshot. Its name is new each time; the
/// conflict policy goes anyway, so an `on_conflict` in the user's
/// config.toml of the CLI can't change what this does.
fn snapshot_upload_args(path: &Path, folder_id: u64) -> Vec<String> {
    vec![
        "upload".to_string(),
        path.to_string_lossy().to_string(),
        "--folder".to_string(),
        crate::target::folder(folder_id),
        "--on-conflict".to_string(),
        "fail".to_string(),
        "--json".to_string(),
    ]
}

/// The new file's ID, from what `upload --json` said of it.
fn uploaded_id(envelope: Envelope<UploadItem>) -> Result<u64, String> {
    envelope
        .items
        .into_iter()
        .next()
        .map(UploadOutput::from)
        .ok_or_else(|| "El CLI no informó del archivo subido.".to_string())?
        .single_id()
}

/// Take the snapshot file `id` to the trash: as any file by ID
/// (`commands::rm_file`), never a folder of that ID instead.
pub async fn delete_snapshot(app: &AppHandle, cli_path: &Path, id: u64) -> Result<(), String> {
    crate::commands::rm_file(app, cli_path, id).await
}

/// Remove the snapshots downloaded for merging and the ones prepared here.
pub fn clear_cached_snapshots(app: &AppHandle) -> Result<(), String> {
    let directory = transfer::app_cache_dir(app)?.join("library");
    match std::fs::remove_dir_all(&directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// All snapshot files belonging to this device.
pub fn own_snapshot_files<'a>(files: &'a [RemoteFile], device_id: &str) -> Vec<&'a RemoteFile> {
    let prefix = format!("{SNAPSHOT_PREFIX}{}-", safe_component(device_id.trim()));
    files
        .iter()
        .filter(|file| file.name.starts_with(&prefix))
        .collect()
}

/// Whether `name` is a snapshot named by this device, with exactly the shape
/// `upload_snapshot` gives them: `library-<device>-<timestamp>-<8 hex>.json`.
/// Stricter than the prefix `own_snapshot_files` uses, so a foreign snapshot
/// whose device ID starts like this one's, or any other file with a similar
/// name, is never taken for one of this device's when clearing the trash.
pub fn is_own_snapshot_name(name: &str, device_id: &str) -> bool {
    let prefix = format!("{SNAPSHOT_PREFIX}{}-", safe_component(device_id.trim()));
    let Some(rest) = name
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix(".json"))
    else {
        return false;
    };
    let Some((stamp, random)) = rest.split_once('-') else {
        return false;
    };
    !stamp.is_empty()
        && stamp.bytes().all(|byte| byte.is_ascii_digit())
        && random.len() == 8
        && random.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn safe_component(value: &str) -> String {
    let component: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric()
                || character == '-'
                || character == '_'
                || character == '.'
            {
                character
            } else {
                '_'
            }
        })
        .collect();
    if component.is_empty() {
        "device".into()
    } else {
        component
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_each_phones_library_apart_within_a_service() {
        assert_eq!(library_file_of(Service::O2, "+34 600000002"), "library-o2-34600000002.json");
        assert_eq!(
            library_file_of(Service::Movistar, "600000002"),
            "library-movistar-600000002.json"
        );
    }

    #[test]
    fn a_library_is_for_the_phone_it_took_and_any_when_it_has_none() {
        let dir = std::env::temp_dir().join(format!("o2cloud-phone-lib-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.json");
        // A library from before the phone: it reads, with none.
        std::fs::write(&path, r#"{"version":1,"device_id":"d","entries":[]}"#).unwrap();
        let mut library = UploadLibrary::load_from(path.clone(), Service::O2);
        assert_eq!(library.phone(), None);
        assert!(library.is_for(Service::O2, Some("600000001")));
        assert!(library.is_for(Service::O2, None));
        assert!(!library.is_for(Service::Movistar, None));
        // It takes the first phone it sees, and keeps it in its file.
        library.adopt_phone(Some("600000001"));
        assert_eq!(library.phone(), Some("600000001"));
        library.adopt_phone(Some("600000002"));
        assert_eq!(library.phone(), Some("600000001"));
        assert!(library.is_for(Service::O2, Some("600000001")));
        assert!(!library.is_for(Service::O2, Some("600000002")));
        assert!(library.is_for(Service::O2, None));
        let again = UploadLibrary::load_from(path.clone(), Service::O2);
        assert_eq!(again.phone(), Some("600000001"));
        // One of no phone, loaded for one, is that phone's.
        let other = dir.join("library-o2-600000002.json");
        let fresh = UploadLibrary::load_from_for(other, Service::O2, Some("600000002".into()));
        assert_eq!(fresh.phone(), Some("600000002"));
        assert!(!fresh.is_for(Service::O2, Some("600000001")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keeps_each_services_library_apart() {
        // O2 Cloud's where it always was; Movistar Cloud's beside it.
        assert_eq!(library_file(Service::O2), "library.json");
        assert_eq!(library_file(Service::Movistar), "library-movistar.json");
    }

    #[test]
    fn reads_the_snapshot_upload() {
        let args = snapshot_upload_args(Path::new("/c/library-d-1-ab.json"), 7);
        assert_eq!(
            args,
            [
                "upload",
                "/c/library-d-1-ab.json",
                "--folder",
                "folder:7",
                "--on-conflict",
                "fail",
                "--json"
            ]
        );
        // `upload --json` of CLI 2.2.0: one object, the file's ID in `ids`.
        let stdout = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/cli2/transfers/upload-one.json"),
        )
        .unwrap();
        let envelope = crate::cli_schema::parse_envelope(&stdout).unwrap();
        assert_eq!(uploaded_id(envelope), Ok(101));
        let none = crate::cli_schema::parse_envelope(
            r#"{"schema":2,"command":"upload","run":"r","items":[],"summary":{}}"#,
        )
        .unwrap();
        assert!(uploaded_id(none).is_err());
    }

    #[test]
    fn own_snapshot_names_have_exactly_the_devices_shape() {
        assert!(is_own_snapshot_name(
            "library-device-a-1700000000000-a1b2c3d4.json",
            "device-a"
        ));
        assert!(is_own_snapshot_name(
            "library-device-a-1-ABCDEF12.json",
            "device-a"
        ));
        // Device IDs go through `safe_component`, as when uploading one.
        assert!(is_own_snapshot_name(
            "library-device_a-1700000000000-a1b2c3d4.json",
            "device/a"
        ));
        // Another device whose ID starts with this one's, another name, a
        // shorter random part, a non-numeric stamp or no `.json` suffix.
        for name in [
            "library-device-a-extra-1700000000000-a1b2c3d4.json",
            "library-device-b-1700000000000-a1b2c3d4.json",
            "library-device-a-1700000000000-a1b2c3d4.json.bak",
            "library-device-a-1700000000000-short.json",
            "library-device-a-1700000000000-a1b2c3d4",
            "library-device-a-abc-a1b2c3d4.json",
            "library-device-a-1700000000000-zzzzzzzz.json",
            "library-notes.json",
            "Viejo",
        ] {
            assert!(!is_own_snapshot_name(name, "device-a"), "{name}");
        }
    }

    #[test]
    fn display_names_strip_both_manifest_suffixes() {
        assert_eq!(display_name("movie.mkv.o2manifest.json"), "movie.mkv");
        assert_eq!(display_name("movie.mkv.o2split.json"), "movie.mkv");
        assert_eq!(display_name("movie.mkv"), "movie.mkv");
    }

    fn entry(hash: &str, name: &str, date: Option<i64>, folder: &str, id: u64) -> LibraryEntry {
        LibraryEntry {
            sha256: hash.into(),
            size: 10,
            sources: vec![LibrarySource {
                name: name.into(),
                captured_at: date,
                source: "photos".into(),
            }],
            copies: vec![LibraryCopy {
                folder_id: None,
                folder_path: folder.into(),
                remote_id: Some(id),
                remote_name: name.into(),
                device_id: "device-a".into(),
                recorded_at: 1,
            }],
        }
    }

    #[test]
    fn knows_what_in_the_root_came_from_photos() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-photos-test.json"),
            device_id: "device-a".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        let mut from_file = entry("c", "DSC_1.JPG", None, "/", 3);
        from_file.sources[0].source = "file".into();
        let mut no_id = entry("d", "IMG_0003.MOV", None, "/", 0);
        no_id.copies[0].remote_id = None;
        for entry in [
            entry("a", "IMG_1.MOV", None, "/", 1),
            entry("b", "IMG_2.HEIC", None, "/Fotos", 2),
            from_file,
            no_id,
        ] {
            library.entries.insert(entry.sha256.clone(), entry);
        }
        let (ids, names) = library.photos_in_root();
        // Only from Photos, and only what is in the root.
        assert_eq!(ids, HashSet::from([1]));
        assert_eq!(names, HashSet::from(["IMG_0003.MOV".to_string()]));
    }

    fn photos_library(device: &str) -> UploadLibrary {
        UploadLibrary::load_from(
            std::env::temp_dir().join(format!("o2cloud-library-test-{}.json", uuid::Uuid::new_v4())),
            Service::O2,
        )
        .with_device(device)
    }

    #[test]
    fn a_file_marked_as_from_photos_is_in_camera_without_an_entry() {
        let mut library = photos_library("device-a");
        library.add_photos_ids(vec![7, 8]);
        assert!(library.pending_snapshot());
        assert_eq!(library.photos_in_root().0, HashSet::from([7, 8]));
        // It is published with the device's snapshots, and a later device
        // that merges it has it too.
        let snapshot = library.own_snapshot();
        assert_eq!(snapshot.photos_ids, [7, 8]);
        let mut other = photos_library("device-b");
        assert!(other.merge_snapshot(snapshot));
        assert_eq!(other.photos_in_root().0, HashSet::from([7, 8]));
        // Gone from O2: no longer known.
        assert!(other.prune_missing(&HashSet::from([7]), &HashSet::new()));
        assert_eq!(other.photos_in_root().0, HashSet::from([7]));
        // «Olvidar biblioteca» keeps what this device marked.
        library.forget();
        assert_eq!(library.photos_in_root().0, HashSet::from([7, 8]));
    }

    #[test]
    fn the_photos_marks_are_read_from_a_file_and_a_snapshot_without_them() {
        // The shape up to 1.2.0.
        let raw = r#"{"version":1,"device_id":"device-a","created_at":1,"entries":[]}"#;
        assert!(read_snapshot(raw).unwrap().photos_ids.is_empty());
        let path = std::env::temp_dir().join(format!("o2cloud-library-test-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, r#"{"version":1,"device_id":"device-a","entries":[]}"#).unwrap();
        let mut library = UploadLibrary::load_from(path.clone(), Service::O2);
        assert!(library.photos_in_root().0.is_empty());
        // A snapshot without the marks doesn't write the field, and one with
        // it is read by a reader that doesn't know it (1.2.0's shape).
        assert!(!serde_json::to_string(&library.own_snapshot()).unwrap().contains("photos_ids"));
        library.add_photos_ids(vec![5]);
        library.save().unwrap();
        let reopened = UploadLibrary::load_from(path.clone(), Service::O2);
        assert_eq!(reopened.photos_in_root().0, HashSet::from([5]));
        #[derive(Deserialize)]
        struct Of120 {
            version: u32,
            #[serde(default)]
            entries: Vec<LibraryEntry>,
        }
        let json = serde_json::to_string(&library.own_snapshot()).unwrap();
        assert!(json.contains("photos_ids"));
        let old: Of120 = serde_json::from_str(&json).unwrap();
        assert_eq!((old.version, old.entries.len()), (1, 0));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn finds_entries_by_size() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-a".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        library
            .entries
            .insert("hash".into(), entry("hash", "a.jpg", None, "/", 1));
        assert!(library.has_size(10));
        assert!(!library.has_size(11));
    }

    #[test]
    fn fingerprints_match_photos_by_name_size_and_date() {
        assert_eq!(
            fingerprint("IMG_1.MOV", 10, Some(123)),
            "IMG_1.MOV\u{0}10\u{0}123"
        );
        assert_eq!(fingerprint("IMG_1.MOV", 10, None), "IMG_1.MOV\u{0}10");
    }

    #[test]
    fn merging_snapshots_keeps_all_copies_and_sources() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-b".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        let first = entry("abc", "IMG_1.MOV", Some(123), "/A", 1);
        let mut second = entry("abc", "IMG_1.MOV", Some(123), "/B", 2);
        second.sources[0].name = "COPY.MOV".into();
        library.merge_snapshot(LibrarySnapshot {
            version: SNAPSHOT_VERSION,
            device_id: "device-a".into(),
            created_at: 1,
            entries: vec![first, second],
            photos_ids: Vec::new(),
        });
        let merged = library.entries.get("abc").unwrap();
        assert_eq!(merged.copies.len(), 2);
        assert_eq!(merged.sources.len(), 2);
        assert_eq!(
            library.lookup_fingerprint("IMG_1.MOV", 10, Some(123)).len(),
            1
        );
        assert_eq!(
            library.lookup_fingerprint("COPY.MOV", 10, Some(123)).len(),
            1
        );
    }

    #[test]
    fn reads_only_the_snapshots_it_knows() {
        let raw = r#"{"version":1,"device_id":"device-a","created_at":1,"entries":[]}"#;
        assert_eq!(read_snapshot(raw).unwrap().device_id, "device-a");
        // Cut short, or not a snapshot at all.
        assert!(read_snapshot(&raw[..20]).is_none());
        assert!(read_snapshot("<html>").is_none());
        // Of a later version of the app.
        assert!(read_snapshot(&raw.replace(r#""version":1"#, r#""version":2"#)).is_none());
    }

    #[test]
    fn forgetting_clears_hashes_snapshots_and_sync_state() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-b".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        library.merge_snapshot(LibrarySnapshot {
            version: SNAPSHOT_VERSION,
            device_id: "device-a".into(),
            created_at: 1,
            entries: vec![entry("abc", "IMG_1.MOV", Some(123), "/A", 1)],
            photos_ids: Vec::new(),
        });
        library.remember_snapshot(
            "library-device-a-1.json".into(),
            SnapshotState { id: 1, size: 10 },
        );
        library.set_folder_id(9);
        library.mark_synced();
        library.mark_snapshot_pending();

        library.forget();

        assert!(library.entries.is_empty());
        assert!(library.fingerprints.is_empty());
        assert!(library.snapshots.is_empty());
        assert!(library.folder_id.is_none());
        assert!(library.last_sync.is_none());
        assert!(!library.pending_snapshot());
        assert_eq!(library.device_id, "device-b");
        assert_eq!(library.stats().files, 0);
    }

    #[test]
    fn upload_batch_snapshot_contains_only_that_batch() {
        let library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-b".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };

        let snapshot = library.snapshot_from_uploads(&[NewUpload {
            sha256: "abc".into(),
            size: 10,
            name: "IMG_1.MOV".into(),
            captured_at: Some(123),
            source: "photos".into(),
            folder_id: Some(7),
            folder_path: "/A".into(),
            remote_id: Some(1),
            remote_name: "IMG_1.MOV".into(),
        }]);

        assert_eq!(snapshot.device_id, "device-b");
        assert_eq!(snapshot.entries.len(), 1);
        let entry = &snapshot.entries[0];
        assert_eq!(entry.sha256, "abc");
        assert_eq!(entry.copies.len(), 1);
        assert_eq!(entry.copies[0].device_id, "device-b");
        assert_eq!(entry.copies[0].folder_path, "/A");
        assert_eq!(entry.sources[0].source, "photos");
    }

    fn upload(hash: &str, id: u64) -> NewUpload {
        NewUpload {
            sha256: hash.into(),
            size: 10,
            name: format!("{hash}.jpg"),
            captured_at: None,
            source: "file".into(),
            folder_id: Some(7),
            folder_path: "/A".into(),
            remote_id: Some(id),
            remote_name: format!("{hash}.jpg"),
        }
    }

    /// The hashes in a snapshot, in order.
    fn hashes(snapshot: &LibrarySnapshot) -> Vec<&str> {
        let mut hashes: Vec<&str> = snapshot.entries.iter().map(|e| e.sha256.as_str()).collect();
        hashes.sort_unstable();
        hashes
    }

    #[test]
    fn uploads_recorded_while_a_snapshot_goes_up_wait_for_the_next() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-b".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        // Two uploads end before the first's snapshot is made: they are in
        // the library at once, and one delta carries both.
        library.add_uploads(vec![upload("aa", 1)]);
        library.add_uploads(vec![upload("bb", 2)]);
        assert!(library.lookup_hash("aa").is_some() && library.lookup_hash("bb").is_some());
        assert!(library.pending_snapshot());
        let (delta, waiting) = library.unpublished();
        assert_eq!(hashes(&delta.unwrap()), ["aa", "bb"]);
        // A third ends while that snapshot goes up: still pending once it
        // has, for a delta with just the third.
        library.add_uploads(vec![upload("cc", 3)]);
        library.mark_snapshot_done(waiting, false);
        assert!(library.pending_snapshot());
        let (delta, waiting) = library.unpublished();
        assert_eq!(hashes(&delta.unwrap()), ["cc"]);
        library.mark_snapshot_done(waiting, false);
        assert!(!library.pending_snapshot());
        // Whoever comes to publish next finds nothing left to.
        assert!(library.unpublished().0.unwrap().entries.is_empty());
    }

    #[test]
    fn a_whole_snapshot_follows_one_that_did_not_go_up() {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-library-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        let mut library = UploadLibrary::load_from(path.clone(), Service::O2);
        library.add_uploads(vec![upload("aa", 1)]);
        // Its snapshot failed to go up; then another upload ends. A delta
        // of that one alone would leave the first unpublished.
        library.mark_snapshot_pending();
        library.add_uploads(vec![upload("bb", 2)]);
        let (delta, waiting) = library.unpublished();
        assert!(delta.is_none());
        assert_eq!(hashes(&library.own_snapshot()), ["aa", "bb"]);
        // A delta that went up doesn't settle it; the whole one does.
        library.mark_snapshot_done(0, false);
        assert!(library.pending_snapshot());
        library.mark_snapshot_done(waiting, true);
        assert!(!library.pending_snapshot());
        assert!(library.unpublished().0.is_some());
        // The app closed with a snapshot pending: read again, all of it is
        // to publish, not only what is recorded from then on.
        library.add_uploads(vec![upload("cc", 3)]);
        library.save().unwrap();
        let mut reopened = UploadLibrary::load_from(path.clone(), Service::O2);
        assert!(reopened.pending_snapshot());
        reopened.add_uploads(vec![upload("dd", 4)]);
        assert!(reopened.unpublished().0.is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn pruning_removes_copies_that_are_no_longer_in_o2() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-b".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        library.merge_snapshot(LibrarySnapshot {
            version: SNAPSHOT_VERSION,
            device_id: "device-a".into(),
            created_at: 1,
            entries: vec![entry("abc", "IMG_1.MOV", Some(123), "/A", 1)],
            photos_ids: Vec::new(),
        });
        let ids = HashSet::from([2]);
        let paths = HashSet::new();
        assert!(library.prune_missing(&ids, &paths));
        assert!(library.entries.is_empty());
    }

    #[test]
    fn pruning_keeps_recent_and_future_dated_copies() {
        let mut library = UploadLibrary {
            path: PathBuf::from("/tmp/o2cloud-library-test.json"),
            device_id: "device-b".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        let mut recent = entry("recent", "recent.mov", None, "/A", 1);
        recent.copies[0].recorded_at = now_ms();
        let mut future = entry("future", "future.mov", None, "/B", 2);
        future.copies[0].recorded_at = now_ms() + 60_000;
        library.merge_snapshot(LibrarySnapshot {
            version: SNAPSHOT_VERSION,
            device_id: "device-a".into(),
            created_at: 1,
            entries: vec![recent, future],
            photos_ids: Vec::new(),
        });

        // Neither copy is in O2, but both are inside the grace window.
        assert!(!library.prune_missing(&HashSet::new(), &HashSet::new()));
        assert_eq!(library.entries.len(), 2);
    }

    #[test]
    fn local_state_is_written_atomically_and_contains_the_new_entry() {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-library-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        let mut library = UploadLibrary {
            path: path.clone(),
            device_id: "device-test".into(),
            entries: HashMap::new(),
            fingerprints: HashMap::new(),
            snapshots: HashMap::new(),
            folder_id: None,
            last_sync: None,
            pending_snapshot: false,
            unpublished: Unpublished::default(),
            photos: PhotosIds::default(),
            service: Service::O2,
            phone: None,
        };
        library.add_uploads(vec![NewUpload {
            sha256: "abc".into(),
            size: 10,
            name: "IMG_1.MOV".into(),
            captured_at: Some(123),
            source: "photos".into(),
            folder_id: Some(1),
            folder_path: "/A".into(),
            remote_id: Some(2),
            remote_name: "IMG_1.MOV".into(),
        }]);
        library.save().unwrap();
        let stored: StoredLibrary =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(stored.entries.len(), 1);
        assert_eq!(stored.entries[0].sha256, "abc");
        assert!(stored.pending_snapshot);
        assert_eq!(stored.device_id, "device-test");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn internal_paths_are_hidden_from_listings() {
        assert!(is_internal_name(".o2cloud-gui"));
        assert!(is_internal_name(".o2cloud-gui-extra"));
        assert!(!is_internal_name(".o2cloud"));
        assert!(!is_internal_name("Vídeos"));
        assert!(is_internal_path("/.o2cloud-gui/library/x.json"));
        assert!(is_internal_path(".o2cloud-gui/library/x.json"));
        assert!(!is_internal_path("/.o2cloud/library/x.json"));
        assert!(!is_internal_path("/Vídeos/x.json"));
    }
}
