use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::commands::{join_path, normalize_path};
use crate::library::parent_path;
use crate::service::Service;
use crate::types::{LsResponse, RemoteFile, RemoteFolder};

/// How long a listing is reused without asking the CLI again.
const TTL: Duration = Duration::from_secs(300);
/// How long the last listings survive on disk, so the app opens with data.
const MAX_DISK_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Keep the disk cache small: the root listing alone can be several MB.
const MAX_DISK_ENTRIES: usize = 8;
const MAX_DISK_BYTES: usize = 32 * 1024 * 1024;
/// How long after the listings change they are saved. A batch of uploads
/// changes them twice for each file, and the root's listing alone can be
/// several MB: all that changed meanwhile is one write, away from the async
/// workers. What changed in the last few seconds is lost if the app closes
/// before: it is only a cache.
const SAVE_DELAY: Duration = Duration::from_secs(5);
/// How long an account-wide read (`labels`, `media <kind>`) is answered
/// from what it printed: going back to Personas, or into a Música album,
/// doesn't ask the service again.
pub const READ_TTL: Duration = Duration::from_secs(90);
/// At most this many reads are kept (each moment, place or person opened
/// is one): the oldest go first.
const MAX_READS: usize = 32;

#[derive(Debug, Clone)]
pub struct CachedListing {
    pub listing: LsResponse,
    /// True when this came from disk and should be refreshed in the background.
    pub stale: bool,
}

/// A listing, of one service's account: its folder IDs and paths mean
/// nothing (or something else) in the other's, so it is only used for its
/// own service. Saved with it; a `listings.json` from before 1.1, without
/// it, is O2 Cloud's.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredEntry {
    fetched_at_ms: u64,
    listing: LsResponse,
    #[serde(default)]
    service: Service,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, StoredEntry>,
    /// How many times the account changed, as the cache was told: whatever
    /// makes the listings stale or gone, or changes them in place. A
    /// listing asked for before the last time may say what was before, and
    /// isn't kept as fresh (`ListingCache::keep`).
    changes: u64,
    /// `changes` as of the last time listings went or were changed in
    /// place, and not only made stale: a listing asked for before that
    /// isn't kept at all.
    edited: u64,
    /// When the listings were last made stale (`mark_all_stale`): saved
    /// beside them (`stale_path`), so that doing it doesn't write them all
    /// again.
    stale_at_ms: u64,
    unsaved: Unsaved,
    /// A save is on its way for what isn't on disk yet, and what else
    /// changes until it writes (`ListingCache::save_in`).
    save_due: bool,
}

/// What of the cache isn't on disk yet.
#[derive(Default)]
struct Unsaved {
    /// The listings (`listings.json`).
    listings: bool,
    /// When they were made stale (`stale_path`).
    stale: bool,
}

impl Inner {
    /// The account changed, and listings went or were changed in place for
    /// it (`edited`).
    fn note_edit(&mut self) {
        self.changes += 1;
        self.edited = self.changes;
    }

    /// Keep `listing`, of `service`'s account, as fetched at `fetched_at_ms`.
    fn put(&mut self, key: String, listing: LsResponse, service: Service, fetched_at_ms: u64) {
        self.entries.insert(
            key,
            StoredEntry {
                fetched_at_ms,
                listing,
                service,
            },
        );
    }

    /// `put` for the folder `id`: by its ID and by its path
    /// (`ListingCache::put_folder`).
    fn put_folder(&mut self, id: u64, listing: LsResponse, service: Service, fetched_at_ms: u64) {
        let path = normalize_path(&listing.path);
        if !listing.path.trim().is_empty() && path != "/" {
            self.put(format!("path:{path}"), listing.clone(), service, fetched_at_ms);
        }
        self.put(format!("id:{id}"), listing, service, fetched_at_ms);
    }

    /// The path of the folder `id` of `service`'s account, as the listings
    /// kept say it: its own listing's, or its parent's and its name.
    fn folder_path(&self, id: u64, service: Service) -> Option<String> {
        let own = self
            .entries
            .get(&format!("id:{id}"))
            .filter(|entry| entry.service == service && !entry.listing.path.trim().is_empty())
            .map(|entry| normalize_path(&entry.listing.path))
            .filter(|path| path != "/");
        own.or_else(|| {
            self.entries
                .iter()
                .filter(|(_, entry)| entry.service == service)
                .find_map(|(key, entry)| {
                    let folder = entry.listing.folders.iter().find(|f| f.id == id)?;
                    Some(join_path(&listing_path(key, entry)?, &folder.name))
                })
        })
    }

    /// Take the files and folders out of `service`'s listings; the folders'
    /// own listings go, and those of the folders in them.
    fn remove(&mut self, file_ids: &HashSet<u64>, folder_ids: &HashSet<u64>, service: Service) {
        let paths: Vec<(u64, Option<String>)> = folder_ids
            .iter()
            .map(|&id| (id, self.folder_path(id, service)))
            .collect();
        for entry in self
            .entries
            .values_mut()
            .filter(|entry| entry.service == service)
        {
            entry
                .listing
                .folders
                .retain(|folder| !folder_ids.contains(&folder.id));
            entry
                .listing
                .files
                .retain(|file| !file_ids.contains(&file.id));
        }
        for (id, path) in paths {
            self.forget_folder(id, path.as_deref(), service);
        }
    }

    /// Forget the listing of the folder `id` of `service`'s account (at
    /// `path`, if known: by its path too), and those of the folders in it.
    fn forget_folder(&mut self, id: u64, path: Option<&str>, service: Service) {
        let own = format!("id:{id}");
        self.entries.retain(|key, entry| {
            let gone = *key == own
                || path.is_some_and(|folder| {
                    listing_path(key, entry).is_some_and(|listed| within(&listed, folder))
                });
            entry.service != service || !gone
        });
    }
}

/// The path of the folder a kept listing is of: its own (`listing.path`),
/// or for one kept by path, its key's.
fn listing_path(key: &str, entry: &StoredEntry) -> Option<String> {
    if !entry.listing.path.trim().is_empty() {
        return Some(normalize_path(&entry.listing.path));
    }
    key.strip_prefix("path:").map(normalize_path)
}

/// Whether `path` is the folder `folder` or in it (never the root's).
fn within(path: &str, folder: &str) -> bool {
    folder != "/" && (path == folder || path.starts_with(&format!("{folder}/")))
}

/// The folder listings (kept on disk too) and the account-wide reads
/// (`ReadCache`, in memory only). What makes a listing stale or gone
/// (`mark_all_stale`, `remove_entries`, `clear`: something in the account
/// changed) forgets the reads too.
pub struct ListingCache {
    /// Shared with the thread that saves them (`save_in`), as `save_lock`.
    inner: Arc<Mutex<Inner>>,
    path: Option<PathBuf>,
    save_lock: Arc<Mutex<()>>,
    reads: ReadCache,
}

impl Default for ListingCache {
    fn default() -> Self {
        Self::load(None)
    }
}

impl ListingCache {
    pub fn load(path: Option<PathBuf>) -> Self {
        let stored = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|raw| serde_json::from_str::<HashMap<String, StoredEntry>>(&raw).ok());
        // None beside the listings 1.2.0 saved, which wrote them all again
        // to make them stale: those are as they say.
        let stale_at_ms = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(stale_path(path)).ok())
            .and_then(|raw| raw.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let cache = Self {
            inner: Arc::new(Mutex::new(Inner::default())),
            path,
            save_lock: Arc::new(Mutex::new(())),
            reads: ReadCache::default(),
        };
        let Some(stored) = stored else {
            return cache;
        };
        let now = now_ms();
        {
            let mut inner = cache.inner.lock().unwrap();
            for (key, mut entry) in stored {
                if now.saturating_sub(entry.fetched_at_ms) < MAX_DISK_AGE.as_millis() as u64 {
                    // Made stale after it was listed, whenever it was saved
                    // (within the same millisecond, taken to be so).
                    if entry.fetched_at_ms <= stale_at_ms {
                        let stale_at = now.saturating_sub(TTL.as_millis() as u64);
                        entry.fetched_at_ms = entry.fetched_at_ms.min(stale_at);
                    }
                    inner.entries.insert(key, entry);
                }
            }
        }
        cache
    }

    /// The listing of `key` in `service`'s account, if there is one: one of
    /// the other service's isn't (whatever its key).
    pub fn get(&self, key: &str, service: Service) -> Option<CachedListing> {
        let mut inner = self.inner.lock().unwrap();
        let entry = inner.entries.get(key)?;
        if entry.service != service {
            return None;
        }
        let age = now_ms().saturating_sub(entry.fetched_at_ms);
        if age >= MAX_DISK_AGE.as_millis() as u64 {
            inner.entries.remove(key);
            drop(inner);
            self.save();
            return None;
        }
        let listing = entry.listing.clone();
        let stale = age >= TTL.as_millis() as u64;
        Some(CachedListing { listing, stale })
    }

    /// Keep `listing`, of `service`'s account, whatever the account did
    /// meanwhile: the tests' way (what the app lists, it keeps with `keep`).
    #[cfg(test)]
    pub fn put(&self, key: String, listing: LsResponse, service: Service) {
        self.inner
            .lock()
            .unwrap()
            .put(key, listing, service, now_ms());
        self.save();
    }

    /// Keep the listing of the folder `id`, of `service`'s account, by its
    /// ID and by its path (`listing.path`). The app browses folders by ID,
    /// but opens some by path («Mostrar en su carpeta», a folder of the
    /// path bar): both find what the folder had when last listed, not an
    /// older listing kept apart under its path (the empty one a new folder
    /// started with, before anything was uploaded to it). The root's
    /// listing (`path:/`, which has the files with no folder too) is never
    /// a folder's.
    pub fn put_folder(&self, id: u64, listing: LsResponse, service: Service) {
        self.inner
            .lock()
            .unwrap()
            .put_folder(id, listing, service, now_ms());
        self.save();
    }

    /// How many times the account has changed so far, as the cache was
    /// told: noted when a listing is asked for, for `keep`.
    pub fn changes(&self) -> u64 {
        self.inner.lock().unwrap().changes
    }

    /// Keep the `listing` the CLI has just printed, of `service`'s account,
    /// under `key` (or, listed by the folder's ID, as `put_folder` does).
    /// It was asked for when the account had changed `started` times
    /// (`changes`); if it has changed since, the listing may say what was
    /// before, and isn't kept as fresh. It is kept stale, as one of those
    /// there were, if they were only made stale (`mark_all_stale`), though
    /// never in place of one listed since; and not at all if some went or
    /// were changed in place (a delete, a move, a rename, a folder made, a
    /// login), which this one would undo.
    pub fn keep(
        &self,
        folder_id: Option<u64>,
        key: String,
        listing: LsResponse,
        service: Service,
        started: u64,
    ) {
        let mut inner = self.inner.lock().unwrap();
        if started < inner.edited {
            return;
        }
        let ttl = TTL.as_millis() as u64;
        let mut fetched_at_ms = now_ms();
        if started < inner.changes {
            // What is there and fresh was listed after the change.
            let listed_since = inner.entries.get(&key).is_some_and(|entry| {
                entry.service == service && fetched_at_ms.saturating_sub(entry.fetched_at_ms) < ttl
            });
            if listed_since {
                return;
            }
            fetched_at_ms = fetched_at_ms.saturating_sub(ttl);
        }
        match folder_id {
            Some(id) => inner.put_folder(id, listing, service, fetched_at_ms),
            None => inner.put(key, listing, service, fetched_at_ms),
        }
        drop(inner);
        self.save();
    }

    /// Keep every saved listing but mark it stale, so the UI can show it at
    /// once while a background refresh runs. Uploads change folder counts in
    /// many places, but deleting the cache would make the next root open wait
    /// for the whole-account `ls` again. A listing older than that keeps its
    /// age: marking it stale doesn't make it last longer (`MAX_DISK_AGE`).
    /// On disk the listings stay as they are: only when they were made
    /// stale is saved, beside them (`stale_path`).
    pub fn mark_all_stale(&self) {
        self.reads.clear();
        let mut inner = self.inner.lock().unwrap();
        let now = now_ms();
        let stale_at = now.saturating_sub(TTL.as_millis() as u64);
        for entry in inner.entries.values_mut() {
            entry.fetched_at_ms = entry.fetched_at_ms.min(stale_at);
        }
        inner.changes += 1;
        inner.stale_at_ms = now;
        inner.unsaved.stale = true;
        drop(inner);
        self.save_in(SAVE_DELAY);
    }

    /// Update a cached listing of `service`'s account in place: what the
    /// account has more now (a folder made in it), which a listing of it on
    /// its way may not have (`keep`). Returns whether it was found.
    pub fn update(&self, key: &str, service: Service, update: impl FnOnce(&mut LsResponse)) -> bool {
        let mut inner = self.inner.lock().unwrap();
        inner.note_edit();
        let Some(entry) = inner
            .entries
            .get_mut(key)
            .filter(|entry| entry.service == service)
        else {
            return false;
        };
        let age = now_ms().saturating_sub(entry.fetched_at_ms);
        if age >= MAX_DISK_AGE.as_millis() as u64 {
            inner.entries.remove(key);
            drop(inner);
            self.save();
            return false;
        }
        update(&mut entry.listing);
        drop(inner);
        self.save();
        true
    }

    /// Remove deleted entries from every cached listing, instead of clearing
    /// the whole cache. A deleted folder's own cached listing is dropped; the
    /// listings of folders that contained it are updated in place. Only in
    /// `service`'s listings: the IDs are that account's.
    pub fn remove_entries(
        &self,
        file_ids: &HashSet<u64>,
        folder_ids: &HashSet<u64>,
        service: Service,
    ) {
        self.reads.clear();
        let mut inner = self.inner.lock().unwrap();
        inner.note_edit();
        inner.remove(file_ids, folder_ids, service);
        drop(inner);
        self.save();
    }

    /// Files and folders of `service`'s account moved into the folder `to`
    /// (`None`, the root): gone from where they were (as `remove_entries`),
    /// and in `to`'s listings as they were listed. If `to` is another
    /// folder and not all of them were in a listing kept, its listings go
    /// instead (listed again when opened: a folder's `ls` is quick, the
    /// root's isn't).
    pub fn move_entries(
        &self,
        file_ids: &HashSet<u64>,
        folder_ids: &HashSet<u64>,
        to: Option<u64>,
        service: Service,
    ) {
        self.reads.clear();
        let mut inner = self.inner.lock().unwrap();
        inner.note_edit();
        let mut folders: Vec<RemoteFolder> = Vec::new();
        let mut files: Vec<RemoteFile> = Vec::new();
        for entry in inner.entries.values().filter(|entry| entry.service == service) {
            for folder in &entry.listing.folders {
                if folder_ids.contains(&folder.id) && !folders.iter().any(|f| f.id == folder.id) {
                    folders.push(folder.clone());
                }
            }
            for file in &entry.listing.files {
                if file_ids.contains(&file.id) && !files.iter().any(|f| f.id == file.id) {
                    files.push(file.clone());
                }
            }
        }
        let all_known = folders.len() == folder_ids.len() && files.len() == file_ids.len();
        let to_path = match to {
            None => Some("/".to_string()),
            Some(id) => inner.folder_path(id, service),
        };
        inner.remove(file_ids, folder_ids, service);

        let is_to = |key: &str, entry: &StoredEntry| match to {
            None => key == "path:/",
            Some(id) => {
                key == format!("id:{id}")
                    || (to_path.is_some() && listing_path(key, entry) == to_path)
            }
        };
        if to.is_some() && !all_known {
            inner
                .entries
                .retain(|key, entry| entry.service != service || !is_to(key, entry));
        } else {
            for (key, entry) in inner.entries.iter_mut() {
                if entry.service != service || !is_to(key, entry) {
                    continue;
                }
                for folder in &folders {
                    if !entry.listing.folders.iter().any(|f| f.id == folder.id) {
                        entry.listing.folders.push(folder.clone());
                    }
                }
                for file in &files {
                    if !entry.listing.files.iter().any(|f| f.id == file.id) {
                        let mut file = file.clone();
                        file.path = to_path.as_deref().map(|to| join_path(to, &file.name));
                        entry.listing.files.push(file);
                    }
                }
            }
        }
        drop(inner);
        self.save();
    }

    /// The folder `id` of `service`'s account is now called `name`: so it
    /// is in the listings that have it. What was listed of it and of the
    /// folders in it goes, their paths being others now: listed again when
    /// opened.
    pub fn rename_folder(&self, id: u64, name: &str, service: Service) {
        let mut inner = self.inner.lock().unwrap();
        inner.note_edit();
        let old_path = inner.folder_path(id, service);
        for entry in inner
            .entries
            .values_mut()
            .filter(|entry| entry.service == service)
        {
            for folder in entry.listing.folders.iter_mut().filter(|f| f.id == id) {
                folder.name = name.to_string();
            }
        }
        inner.forget_folder(id, old_path.as_deref(), service);
        drop(inner);
        self.save();
    }

    /// The file `id` of `service`'s account is now called `name`: so it is
    /// in the listings that have it.
    pub fn rename_file(&self, id: u64, name: &str, service: Service) {
        let mut inner = self.inner.lock().unwrap();
        inner.note_edit();
        for entry in inner
            .entries
            .values_mut()
            .filter(|entry| entry.service == service)
        {
            for file in entry.listing.files.iter_mut().filter(|f| f.id == id) {
                file.name = name.to_string();
                if let Some(path) = &file.path {
                    file.path = Some(join_path(&parent_path(path), name));
                }
            }
        }
        drop(inner);
        self.save();
    }

    /// Forget the listings of the folder `id` of `service`'s account, by
    /// its ID and by its path (not those of the folders in it): something
    /// went into it that no listing kept has (a copy, with its new ID).
    /// Listed again when opened.
    pub fn forget_listing_of(&self, id: u64, service: Service) {
        let mut inner = self.inner.lock().unwrap();
        inner.note_edit();
        let path = inner.folder_path(id, service);
        inner.entries.retain(|key, entry| {
            entry.service != service
                || !(*key == format!("id:{id}")
                    || (path.is_some() && listing_path(key, entry) == path))
        });
        drop(inner);
        self.save();
    }

    /// Forget every listing. Called after anything that can affect the
    /// account, such as login or logout. On disk at once, not a while
    /// later as the other changes: another account may log in next, and
    /// «Vaciar caché» measures what is left right after.
    pub fn clear(&self) {
        self.reads.clear();
        let mut inner = self.inner.lock().unwrap();
        inner.entries.clear();
        inner.note_edit();
        inner.unsaved.listings = true;
        drop(inner);
        self.save_now();
    }

    /// What the account-wide read `args` printed in `service`'s account,
    /// less than `READ_TTL` ago; else when the read starts, for
    /// `keep_read` (`ReadCache::cleared`).
    pub fn read(&self, service: Service, args: &[String]) -> Result<String, u64> {
        self.reads.get(service, args, Instant::now())
    }

    /// Keep what the read `args` printed in `service`'s account, unless the
    /// reads were forgotten since it started (`read`'s `Err`): it may say
    /// what was before the change.
    pub fn keep_read(&self, service: Service, args: &[String], stdout: String, started: u64) {
        self.reads.put(service, args, stdout, started, Instant::now());
    }

    /// Forget the account-wide reads, and only them: something changed in
    /// the account that the folder listings already show, or don't have
    /// (a folder made, the trash emptied, «Recargar» in Personas).
    pub fn forget_reads(&self) {
        self.reads.clear();
    }

    /// The listings changed: saved `SAVE_DELAY` from now (`save_in`).
    fn save(&self) {
        self.inner.lock().unwrap().unsaved.listings = true;
        self.save_in(SAVE_DELAY);
    }

    /// Have what isn't on disk yet written `delay` from now, on a thread of
    /// its own (never on the async worker that changed it), unless a save
    /// is on its way already: that one writes what there is by then.
    fn save_in(&self, delay: Duration) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if std::mem::replace(&mut self.inner.lock().unwrap().save_due, true) {
            return;
        }
        let inner = Arc::downgrade(&self.inner);
        let save_lock = Arc::clone(&self.save_lock);
        let spawned = std::thread::Builder::new()
            .name("listings".into())
            .spawn(move || {
                std::thread::sleep(delay);
                // Unless the cache went meanwhile (a test's: the app keeps
                // its own while it runs).
                if let Some(inner) = inner.upgrade() {
                    // What changes from here on has another save.
                    inner.lock().unwrap().save_due = false;
                    Self::write(&inner, &save_lock, &path);
                }
            });
        if spawned.is_err() {
            self.inner.lock().unwrap().save_due = false;
        }
    }

    /// Write now what isn't on disk yet.
    fn save_now(&self) {
        if let Some(path) = &self.path {
            Self::write(&self.inner, &self.save_lock, path);
        }
    }

    /// Write what isn't on disk yet: when the listings were made stale, if
    /// they were (beside them, `stale_path`), and the listings themselves
    /// (`path`: the last few, within the limits) only if any changed. Each
    /// by way of a temporary file (`replace`), one write at a time.
    fn write(inner: &Mutex<Inner>, save_lock: &Mutex<()>, path: &Path) {
        let _guard = save_lock.lock().unwrap();
        let now = now_ms();
        let (unsaved, stale_at_ms, mut entries) = {
            let mut inner = inner.lock().unwrap();
            let unsaved = std::mem::take(&mut inner.unsaved);
            let entries: Vec<(String, StoredEntry)> = inner
                .entries
                .iter()
                // None to copy if the listings aren't written.
                .filter(|_| unsaved.listings)
                .filter(|(_, entry)| {
                    now.saturating_sub(entry.fetched_at_ms) < MAX_DISK_AGE.as_millis() as u64
                })
                .map(|(key, entry)| (key.clone(), entry.clone()))
                .collect();
            (unsaved, inner.stale_at_ms, entries)
        };
        if !unsaved.stale && !unsaved.listings {
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if unsaved.stale {
            replace(
                &stale_path(path),
                &path.with_extension("stale.tmp"),
                stale_at_ms.to_string().as_bytes(),
            );
        }
        if !unsaved.listings {
            return;
        }
        entries.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.fetched_at_ms));

        let mut kept = HashMap::new();
        let mut bytes = 0usize;
        for (key, entry) in entries {
            if kept.len() >= MAX_DISK_ENTRIES {
                break;
            }
            let Ok(encoded) = serde_json::to_vec(&entry) else {
                continue;
            };
            if !kept.is_empty() && bytes + encoded.len() > MAX_DISK_BYTES {
                break;
            }
            bytes += encoded.len();
            kept.insert(key, entry);
        }

        let Ok(raw) = serde_json::to_vec(&kept) else {
            return;
        };
        replace(path, &path.with_extension("tmp"), &raw);
    }
}

/// Beside the listings saved at `path` (`listings.stale`): when they were
/// last made stale, in ms. One listed by then is stale when loaded,
/// whatever its own time says there.
fn stale_path(path: &Path) -> PathBuf {
    path.with_extension("stale")
}

/// Write `raw` to `path` by way of `tmp`, so that a reader never sees half
/// of it, and a write the app closes in the middle of leaves it as it was.
fn replace(path: &Path, tmp: &Path, raw: &[u8]) {
    if std::fs::write(tmp, raw).is_ok() {
        // On Windows a rename does not replace an existing file.
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::rename(tmp, path);
    }
}

/// What account-wide reads (`labels`, `media <kind>`) printed, by service
/// and arguments, and when: the moments, places and people, a label's
/// photos, the songs and the documents. Kept `READ_TTL`, at most
/// `MAX_READS`; never on disk (the CLI's output has signed links).
#[derive(Default)]
struct ReadCache {
    reads: Mutex<Reads>,
}

#[derive(Default)]
struct Reads {
    /// By the service's word for it (`Service::id`) and the arguments.
    kept: HashMap<(&'static str, Vec<String>), (Instant, String)>,
    /// How many times they were forgotten: a read that started before
    /// isn't kept.
    cleared: u64,
}

impl ReadCache {
    /// The read, or (`Err`) how many times the reads were forgotten so far.
    fn get(&self, service: Service, args: &[String], now: Instant) -> Result<String, u64> {
        let reads = self.reads.lock().unwrap();
        reads
            .kept
            .get(&(service.id(), args.to_vec()))
            .filter(|(at, _)| now.saturating_duration_since(*at) < READ_TTL)
            .map(|(_, stdout)| stdout.clone())
            .ok_or(reads.cleared)
    }

    fn put(&self, service: Service, args: &[String], stdout: String, started: u64, now: Instant) {
        let key = (service.id(), args.to_vec());
        let mut reads = self.reads.lock().unwrap();
        if reads.cleared != started {
            return;
        }
        let reads = &mut reads.kept;
        reads.retain(|_, (at, _)| now.saturating_duration_since(*at) < READ_TTL);
        while !reads.contains_key(&key) && reads.len() >= MAX_READS {
            let Some(oldest) = reads
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            reads.remove(&oldest);
        }
        reads.insert(key, (now, stdout));
    }

    fn clear(&self) {
        let mut reads = self.reads.lock().unwrap();
        reads.kept.clear();
        reads.cleared += 1;
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{RemoteFile, RemoteFolder};

    fn listing(path: &str) -> LsResponse {
        LsResponse {
            path: path.into(),
            folders: Vec::new(),
            files: Vec::new(),
        }
    }

    #[test]
    fn marks_cached_listings_stale_without_dropping_them() {
        let cache = ListingCache::default();
        cache.put("path:/".into(), listing("/"), Service::O2);

        cache.mark_all_stale();

        let cached = cache.get("path:/", Service::O2).expect("listing should be kept");
        assert!(cached.stale);
        assert_eq!(cached.listing.path, "/");
    }

    /// The root's `ls` can take a minute: an upload that ended meanwhile
    /// made the listings stale, and the one that came back after it (it
    /// may not have the new file) was kept as fresh, for five minutes.
    /// Kept stale now, as the others.
    #[test]
    fn a_listing_asked_for_before_the_account_changed_is_not_kept_as_fresh() {
        let cache = ListingCache::default();
        let keep = |started: u64, folders: Vec<RemoteFolder>| {
            let listed = with("/", folders, vec![]);
            cache.keep(None, "path:/".into(), listed, Service::O2, started);
        };
        let stale = |key: &str| cache.get(key, Service::O2).expect(key).stale;

        // Nothing changed while it was listed: fresh.
        keep(cache.changes(), vec![folder(1, "Documentos")]);
        assert!(!stale("path:/"));

        // An upload ends while it is listed again: kept (the next time the
        // root opens it doesn't wait for another `ls`), but stale, as the
        // one there was.
        let started = cache.changes();
        cache.mark_all_stale();
        keep(started, vec![folder(1, "Documentos"), folder(2, "Fotos")]);
        assert!(stale("path:/"));
        assert_eq!(names(&cache, "path:/"), ["Documentos/", "Fotos/"]);
        // Asked for after it: fresh. One asked for before it that comes
        // back later still isn't kept in its place.
        keep(cache.changes(), vec![folder(1, "Documentos"), folder(2, "Fotos")]);
        assert!(!stale("path:/"));
        keep(started, vec![folder(1, "Documentos")]);
        assert!(!stale("path:/"));
        assert_eq!(names(&cache, "path:/"), ["Documentos/", "Fotos/"]);

        // «Fotos» is deleted while the root is listed: the listing on its
        // way has it still, and isn't kept in place of the one without it.
        let started = cache.changes();
        cache.remove_entries(&HashSet::new(), &HashSet::from([2]), Service::O2);
        keep(started, vec![folder(1, "Documentos"), folder(2, "Fotos")]);
        assert_eq!(names(&cache, "path:/"), ["Documentos/"]);
        assert!(!stale("path:/"));

        // A folder listed by its ID, by its path too: both stale.
        let started = cache.changes();
        cache.mark_all_stale();
        let listed = with("/Documentos", vec![], vec![file(10, "/Documentos/a.bin")]);
        cache.keep(Some(1), "id:1".into(), listed, Service::O2, started);
        assert!(stale("id:1") && stale("path:/Documentos"));
        assert_eq!(names(&cache, "path:/Documentos"), ["a.bin"]);
    }

    /// What takes listings away or changes them in place says how the
    /// account is now: a listing asked for before it would undo that, and
    /// isn't kept (after a login it may be another account's).
    #[test]
    fn a_listing_asked_for_before_listings_went_or_changed_is_not_kept() {
        let (none, one) = (HashSet::new(), HashSet::from([1]));
        let changes: [(&str, &dyn Fn(&ListingCache)); 7] = [
            ("a folder made", &|c| {
                c.update("path:/", Service::O2, |l| l.folders.push(folder(2, "Fotos")));
            }),
            ("a delete", &|c| c.remove_entries(&one, &none, Service::O2)),
            ("a move", &|c| c.move_entries(&one, &none, None, Service::O2)),
            ("a folder renamed", &|c| c.rename_folder(1, "Otra", Service::O2)),
            ("a file renamed", &|c| c.rename_file(1, "b.bin", Service::O2)),
            ("a copy", &|c| c.forget_listing_of(1, Service::O2)),
            ("a login", &|c| c.clear()),
        ];
        for (what, change) in changes {
            let cache = ListingCache::default();
            let started = cache.changes();
            change(&cache);
            let listed = with("/Documentos", vec![], vec![]);
            cache.keep(Some(5), "id:5".into(), listed, Service::O2, started);
            assert!(cache.get("id:5", Service::O2).is_none(), "{what}");
            assert!(cache.get("path:/Documentos", Service::O2).is_none(), "{what}");
            cache.keep(None, "path:/".into(), listing("/"), Service::O2, started);
            assert!(cache.get("path:/", Service::O2).is_none(), "{what}");
            // One asked for after it is.
            cache.keep(None, "path:/".into(), listing("/"), Service::O2, cache.changes());
            assert!(!cache.get("path:/", Service::O2).expect(what).stale, "{what}");
        }

        // Forgetting the reads alone («Recargar» in Personas) changes no
        // listing: one on its way is kept, fresh.
        let cache = ListingCache::default();
        let started = cache.changes();
        cache.forget_reads();
        cache.keep(None, "path:/".into(), listing("/"), Service::O2, started);
        assert!(!cache.get("path:/", Service::O2).expect("kept").stale);
    }

    #[test]
    fn updates_a_cached_listing_in_place() {
        let cache = ListingCache::default();
        cache.put("path:/".into(), listing("/"), Service::O2);

        let found = cache.update("path:/", Service::O2, |listing| {
            listing.folders.push(RemoteFolder {
                id: 7,
                name: "Pruebas".into(),
                files: 0,
                size: 0,
            });
        });

        assert!(found);
        let updated = cache.get("path:/", Service::O2).expect("cached listing").listing;
        assert_eq!(updated.folders.len(), 1);
        assert_eq!(updated.folders[0].name, "Pruebas");
    }

    #[test]
    fn update_reports_a_missing_listing() {
        let cache = ListingCache::default();
        assert!(!cache.update("path:/", Service::O2, |_| {}));
    }

    #[test]
    fn removes_deleted_entries_without_clearing_other_folders() {
        let cache = ListingCache::default();
        let mut root = listing("/");
        root.folders.push(RemoteFolder {
            id: 1,
            name: "Prueba".into(),
            files: 0,
            size: 0,
        });
        root.files.push(RemoteFile {
            id: 10,
            name: "nota.txt".into(),
            size: Some(4),
            date: None,
            added: None,
            path: None,
        });
        cache.put("path:/".into(), root, Service::O2);
        cache.put("id:1".into(), listing("/Prueba"), Service::O2);
        cache.put("path:/Otra".into(), listing("/Otra"), Service::O2);

        cache.remove_entries(&HashSet::from([10]), &HashSet::from([1]), Service::O2);

        let root = cache.get("path:/", Service::O2).expect("root listing").listing;
        assert!(root.folders.is_empty());
        assert!(root.files.is_empty());
        assert!(cache.get("id:1", Service::O2).is_none());
        assert!(cache.get("path:/Otra", Service::O2).is_some());
    }

    #[test]
    fn persists_and_reloads_a_listing() {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-listings-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cache = ListingCache::load(Some(path.clone()));
        cache.put("path:/".into(), listing("/"), Service::O2);
        cache.save_now();

        // The second save must also reach disk; Windows cannot rename over
        // an existing file.
        let mut updated = listing("/");
        updated.folders.push(RemoteFolder {
            id: 9,
            name: "Guardada".into(),
            files: 0,
            size: 0,
        });
        cache.put("path:/".into(), updated, Service::O2);
        cache.save_now();

        let loaded = ListingCache::load(Some(path.clone()));
        let cached = loaded.get("path:/", Service::O2).expect("persisted listing");
        assert_eq!(cached.listing.path, "/");
        assert_eq!(cached.listing.folders[0].name, "Guardada");
        assert!(!cached.stale);

        let _ = std::fs::remove_file(path);
    }

    /// A scratch `listings.json`, and what is saved beside it.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-listings-{name}-{}.json",
            uuid::Uuid::new_v4()
        ));
        let stale = stale_path(&path);
        (path, stale)
    }

    /// Each file of a batch of uploads changes the cache twice (its folder
    /// listed, then every listing made stale), and each change wrote every
    /// listing saved, on the async worker that made it.
    #[test]
    fn the_changes_of_a_batch_are_saved_once_a_while_later() {
        let (path, stale) = scratch("batch");
        let cache = ListingCache::load(Some(path.clone()));
        let listed = |id| with("/Documentos", vec![], vec![file(id, "/Documentos/a.bin")]);
        // The file the folder has, as saved.
        let saved = || {
            let loaded = ListingCache::load(Some(path.clone()));
            loaded.get("id:5", Service::O2).map(|kept| kept.listing.files[0].id)
        };

        // A change is written a while later (here, a short one), by a
        // thread of its own.
        cache.inner.lock().unwrap().put_folder(5, listed(9), Service::O2, now_ms());
        cache.inner.lock().unwrap().unsaved.listings = true;
        cache.save_in(Duration::from_millis(20));
        let waiting = Instant::now();
        while saved() != Some(9) && waiting.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(saved(), Some(9));

        // Three files uploaded: nothing written by the changes themselves,
        // and one save on its way for them all.
        for id in 10..13 {
            cache.keep(Some(5), "id:5".into(), listed(id), Service::O2, cache.changes());
            cache.mark_all_stale();
        }
        assert_eq!(saved(), Some(9));
        assert!(!stale.exists());
        assert!(cache.inner.lock().unwrap().save_due);
        // What it writes when its time comes: all there is by then.
        cache.save_now();
        assert_eq!(saved(), Some(12));
        assert!(stale.exists());
        let unsaved = std::mem::take(&mut cache.inner.lock().unwrap().unsaved);
        assert!(!unsaved.listings && !unsaved.stale);

        // Forgetting them all isn't left for later: gone from disk at once.
        cache.put("path:/".into(), listing("/"), Service::O2);
        cache.clear();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");

        // Never half a file: written whole elsewhere, then put in place.
        assert!(!path.with_extension("tmp").exists());
        assert!(!path.with_extension("stale.tmp").exists());
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(stale);
    }

    /// Making the listings stale changes no listing: they aren't written
    /// again for it (the root's alone can be several MB), only when it was
    /// done, beside them. Those listed before are stale when loaded.
    #[test]
    fn making_the_listings_stale_does_not_write_them_again() {
        let (path, stale) = scratch("stale");
        let cache = ListingCache::load(Some(path.clone()));
        cache.put("path:/".into(), listing("/"), Service::O2);
        cache.save_now();
        let saved = std::fs::read(&path).unwrap();
        assert!(!stale.exists());

        // An upload ends.
        cache.mark_all_stale();
        cache.save_now();
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        let mark = std::fs::read_to_string(&stale).unwrap();
        let at: u64 = mark.parse().unwrap();
        assert!(at <= now_ms() && at + 60_000 > now_ms());
        // Stale the next time the app opens, though saved as fresh.
        let stale_when_loaded = |key: &str| {
            let loaded = ListingCache::load(Some(path.clone()));
            loaded.get(key, Service::O2).expect(key).stale
        };
        assert!(stale_when_loaded("path:/"));

        // With nothing beside them (as 1.2.0 left them: it wrote the
        // listings again to make them stale), or with something else
        // there, the listings are as they say.
        std::fs::remove_file(&stale).unwrap();
        assert!(!stale_when_loaded("path:/"));
        std::fs::write(&stale, "{not a time").unwrap();
        assert!(!stale_when_loaded("path:/"));
        std::fs::write(&stale, &mark).unwrap();

        // One listed after it (a millisecond after, at least) is fresh, the
        // other still stale.
        std::thread::sleep(Duration::from_millis(2));
        cache.put_folder(5, listing("/Documentos"), Service::O2);
        cache.save_now();
        assert!(stale_when_loaded("path:/"));
        assert!(!stale_when_loaded("id:5"));
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(stale);
    }

    /// The listings the app 0.5.6 (CLI 1.9.1) saved keep loading after the
    /// move to CLI 2.x: the file holds the app's own `LsResponse`, not the
    /// CLI's output. One the app can't read is dropped: it's only a cache.
    #[test]
    fn loads_the_listings_the_app_0_5_6_saved() {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-listings-056-{}.json",
            uuid::Uuid::new_v4()
        ));
        let saved = format!(
            r#"{{"path:/":{{"fetched_at_ms":{},"listing":{{"path":"/","folders":[{{"id":2,"name":"Fotos","files":6,"size":4986236800}},{{"id":8,"name":""}}],"files":[{{"id":111,"name":"IMG_0001.jpg","size":3100000,"date":"2026-10-05T11:00:00Z","added":"2026-11-30T08:15:00Z","path":"/IMG_0001.jpg"}},{{"id":112,"name":"notas.txt","size":1024,"date":null,"path":"/notas.txt"}}]}}}},"id:2":{{"fetched_at_ms":{},"listing":{{"path":"/Fotos","folders":[],"files":[]}}}}}}"#,
            now_ms() - 60_000,
            now_ms() - 10 * TTL.as_millis() as u64,
        );
        std::fs::write(&path, saved).unwrap();

        let cache = ListingCache::load(Some(path.clone()));
        let root = cache.get("path:/", Service::O2).expect("the saved root listing");
        assert!(!root.stale);
        assert_eq!(root.listing.folders[0].files, 6);
        assert_eq!(root.listing.folders[1].name, crate::types::UNNAMED_FOLDER);
        assert_eq!(root.listing.files[0].id, 111);
        assert_eq!(root.listing.files[1].added, None);
        // Older than the TTL: shown, and listed again in the background.
        assert!(cache.get("id:2", Service::O2).expect("the saved folder").stale);
        // Saved without a service, before 1.1: O2 Cloud's, never shown for
        // a Movistar Cloud session.
        assert!(cache.get("path:/", Service::Movistar).is_none());
        assert!(cache.get("id:2", Service::Movistar).is_none());

        // Not what the app saves: an empty cache, no error.
        std::fs::write(&path, r#"{"schema":2,"command":"ls","items":[]}"#).unwrap();
        assert!(
            ListingCache::load(Some(path.clone()))
                .get("path:/", Service::O2)
                .is_none()
        );
        std::fs::write(&path, "{not json").unwrap();
        assert!(
            ListingCache::load(Some(path.clone()))
                .get("path:/", Service::O2)
                .is_none()
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn keeps_each_listing_for_its_own_service() {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-listings-services-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cache = ListingCache::load(Some(path.clone()));
        let mut movistar = listing("/");
        movistar.folders.push(RemoteFolder {
            id: 7,
            name: "Viajes".into(),
            files: 1,
            size: 1,
        });
        movistar.files.push(RemoteFile {
            id: 10,
            name: "nota.txt".into(),
            size: Some(4),
            date: None,
            added: None,
            path: None,
        });
        cache.put("path:/".into(), movistar, Service::Movistar);
        cache.put("id:7".into(), listing("/Viajes"), Service::Movistar);
        // Another service's: not there, not changed.
        assert!(cache.get("path:/", Service::O2).is_none());
        assert!(!cache.update("path:/", Service::O2, |l| l.files.clear()));
        cache.remove_entries(&HashSet::from([10]), &HashSet::from([7]), Service::O2);
        let root = cache.get("path:/", Service::Movistar).unwrap().listing;
        assert_eq!((root.folders.len(), root.files.len()), (1, 1));
        assert!(cache.get("id:7", Service::Movistar).is_some());

        // Saved with its service, and read back so.
        cache.save_now();
        let loaded = ListingCache::load(Some(path.clone()));
        assert!(loaded.get("path:/", Service::O2).is_none());
        assert_eq!(
            loaded.get("path:/", Service::Movistar).unwrap().listing.folders[0].name,
            "Viajes"
        );
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains(r#""service":"movistar""#), "{raw}");

        // Its own service's IDs go.
        loaded.remove_entries(&HashSet::from([10]), &HashSet::from([7]), Service::Movistar);
        let root = loaded.get("path:/", Service::Movistar).unwrap().listing;
        assert!(root.folders.is_empty() && root.files.is_empty());
        assert!(loaded.get("id:7", Service::Movistar).is_none());
        let _ = std::fs::remove_file(path);
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn keeps_a_read_for_its_service_and_arguments_for_a_while() {
        let reads = ReadCache::default();
        let now = Instant::now();
        let get = |service, args: &[String], at| reads.get(service, args, at).ok();
        let people = args(&["labels", "--kind", "people", "--json"]);
        reads.put(Service::O2, &people, "personas".into(), 0, now);
        assert_eq!(get(Service::O2, &people, now).as_deref(), Some("personas"));
        let almost = now + READ_TTL - Duration::from_millis(1);
        assert_eq!(get(Service::O2, &people, almost).as_deref(), Some("personas"));
        // Asked again after 90 s.
        assert_eq!(READ_TTL, Duration::from_secs(90));
        assert!(get(Service::O2, &people, now + READ_TTL).is_none());
        // Never the other service's account's, nor another read's.
        assert!(get(Service::Movistar, &people, now).is_none());
        let places = args(&["labels", "--kind", "places", "--json"]);
        assert!(get(Service::O2, &places, now).is_none());
        reads.put(Service::Movistar, &people, "otras".into(), 0, now);
        assert_eq!(get(Service::O2, &people, now).as_deref(), Some("personas"));
        assert_eq!(get(Service::Movistar, &people, now).as_deref(), Some("otras"));
        reads.clear();
        assert!(get(Service::O2, &people, now).is_none());
        assert!(get(Service::Movistar, &people, now).is_none());
    }

    #[test]
    fn keeps_no_read_that_started_before_they_were_forgotten() {
        let reads = ReadCache::default();
        let now = Instant::now();
        let songs = args(&["media", "music", "--json"]);
        // A read starts; an upload ends meanwhile; the read comes back.
        let started = reads.get(Service::O2, &songs, now).unwrap_err();
        reads.clear();
        reads.put(Service::O2, &songs, "antes".into(), started, now);
        let again = reads.get(Service::O2, &songs, now).unwrap_err();
        assert_ne!(again, started);
        reads.put(Service::O2, &songs, "ahora".into(), again, now);
        assert_eq!(reads.get(Service::O2, &songs, now).as_deref(), Ok("ahora"));
    }

    #[test]
    fn keeps_a_bounded_number_of_reads() {
        let reads = ReadCache::default();
        let now = Instant::now();
        let get = |args: &[String], at| reads.get(Service::O2, args, at).ok();
        let kept = || reads.reads.lock().unwrap().kept.len();
        let label = |id: usize| args(&["labels", &id.to_string(), "--json"]);
        for id in 0..MAX_READS + 5 {
            let at = now + Duration::from_millis(id as u64);
            reads.put(Service::O2, &label(id), id.to_string(), 0, at);
        }
        let later = now + Duration::from_secs(1);
        assert_eq!(kept(), MAX_READS);
        // The oldest went first.
        assert!(get(&label(4), later).is_none());
        assert_eq!(get(&label(5), later).as_deref(), Some("5"));
        // The same read again takes no other's place.
        reads.put(Service::O2, &label(5), "5 again".into(), 0, later);
        assert_eq!(get(&label(6), later).as_deref(), Some("6"));
        // Expired reads go when another is kept: all but the one kept again.
        let expired = later + READ_TTL - Duration::from_millis(1);
        reads.put(Service::O2, &label(99), "99".into(), 0, expired);
        assert_eq!(kept(), 2);
        assert_eq!(get(&label(5), expired).as_deref(), Some("5 again"));
    }

    #[test]
    fn whatever_changes_the_listings_forgets_the_reads() {
        let songs = args(&["media", "music", "--json"]);
        let keep = |cache: &ListingCache| {
            let started = cache.read(Service::O2, &songs).unwrap_err();
            cache.keep_read(Service::O2, &songs, "canciones".into(), started);
            assert!(cache.read(Service::O2, &songs).is_ok());
        };
        let kept = |cache: &ListingCache| cache.read(Service::O2, &songs).is_ok();
        let cache = ListingCache::default();
        // An upload, a rename, a move, a copy, a restore.
        keep(&cache);
        cache.mark_all_stale();
        assert!(!kept(&cache));
        // A delete.
        keep(&cache);
        cache.remove_entries(&HashSet::from([1]), &HashSet::new(), Service::O2);
        assert!(!kept(&cache));
        // A login, a logout, a change of service, faces turned on or off.
        keep(&cache);
        cache.clear();
        assert!(!kept(&cache));
        // A folder made, the trash emptied, «Recargar».
        keep(&cache);
        cache.forget_reads();
        assert!(!kept(&cache));
        // Never on disk.
        let path = std::env::temp_dir().join(format!(
            "o2cloud-listings-reads-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cache = ListingCache::load(Some(path.clone()));
        keep(&cache);
        cache.put("path:/".into(), listing("/"), Service::O2);
        cache.save_now();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("canciones"));
        assert!(!kept(&ListingCache::load(Some(path.clone()))));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn stale_disk_entries_are_marked_for_refreshing() {
        let cache = ListingCache::default();
        cache.inner.lock().unwrap().entries.insert(
            "path:/".into(),
            StoredEntry {
                fetched_at_ms: now_ms().saturating_sub(TTL.as_millis() as u64 + 1),
                listing: listing("/"),
                service: Service::O2,
            },
        );

        let cached = cache.get("path:/", Service::O2).expect("stale listing");
        assert!(cached.stale);
    }

    fn folder(id: u64, name: &str) -> RemoteFolder {
        RemoteFolder {
            id,
            name: name.into(),
            files: 0,
            size: 0,
        }
    }

    fn file(id: u64, path: &str) -> RemoteFile {
        RemoteFile {
            id,
            name: path.rsplit('/').next().unwrap().into(),
            size: Some(4),
            date: None,
            added: None,
            path: Some(path.into()),
        }
    }

    fn with(path: &str, folders: Vec<RemoteFolder>, files: Vec<RemoteFile>) -> LsResponse {
        LsResponse {
            path: path.into(),
            folders,
            files,
        }
    }

    /// What a kept listing has: its folders («name/»), then its files.
    fn names(cache: &ListingCache, key: &str) -> Vec<String> {
        let listing = cache.get(key, Service::O2).expect(key).listing;
        let folders = listing.folders.into_iter().map(|f| format!("{}/", f.name));
        folders
            .chain(listing.files.into_iter().map(|f| f.name))
            .collect()
    }

    /// «Mostrar en su carpeta» opens a folder by its path: it found the
    /// listing a new folder started with (empty, then with the subfolder
    /// made in it), kept apart from the one by ID the app browses with,
    /// and never listed again. Listed by ID, the folder is kept by its
    /// path too.
    #[test]
    fn a_folder_listed_by_id_is_kept_by_its_path_too() {
        let cache = ListingCache::default();
        // «Nueva carpeta» «Viaje», and «destino» in it (`create_folder`).
        cache.put_folder(5, with("/Viaje", vec![], vec![]), Service::O2);
        for key in ["path:/Viaje", "id:5"] {
            cache.update(key, Service::O2, |l| l.folders.push(folder(6, "destino")));
        }
        // An upload to it, then the folder opened (by its ID).
        cache.mark_all_stale();
        let listed = with(
            "/Viaje",
            vec![folder(6, "destino")],
            vec![file(10, "/Viaje/prueba-a.txt")],
        );
        cache.put_folder(5, listed, Service::O2);

        let by_path = cache.get("path:/Viaje", Service::O2).expect("by its path");
        assert!(!by_path.stale);
        assert_eq!(names(&cache, "path:/Viaje"), ["destino/", "prueba-a.txt"]);
        assert_eq!(names(&cache, "id:5"), ["destino/", "prueba-a.txt"]);

        // The root's listing (`path:/`) is never a folder's; nor is one
        // without a path kept by any.
        let root = with("/", vec![folder(5, "Viaje")], vec![]);
        cache.put("path:/".into(), root, Service::O2);
        cache.put_folder(1, with("/", vec![], vec![]), Service::O2);
        cache.put_folder(2, with("", vec![], vec![]), Service::O2);
        assert_eq!(names(&cache, "path:/"), ["Viaje/"]);
        assert!(cache.get("path:", Service::O2).is_none());
        assert!(cache.get("id:2", Service::O2).is_some());
    }

    /// After an upload, a move, a copy or a rename every listing kept is
    /// stale, and the window asks again for the one it shows (and only
    /// that one): its fresh listing replaces the saved one, and the others
    /// stay stale until they are shown. Asking again is a listing afresh
    /// (`keep` with what `changes` said when it was asked for), not one
    /// asked for before the change that comes back after it.
    #[test]
    fn a_listing_asked_for_again_is_fresh_and_the_others_stay_stale() {
        let cache = ListingCache::default();
        cache.put_folder(1, with("/Casa", vec![], vec![file(10, "/Casa/a.pdf")]), Service::O2);
        cache.put_folder(2, with("/Coche", vec![], vec![file(20, "/Coche/b.pdf")]), Service::O2);
        let stale = |key: &str| cache.get(key, Service::O2).expect(key).stale;
        assert!(!stale("id:1") && !stale("id:2"));

        // A file is uploaded to «Casa»: both are saved copies now.
        cache.mark_all_stale();
        assert!(stale("id:1") && stale("id:2"));
        assert_eq!(names(&cache, "id:1"), ["a.pdf"]);

        // «Casa» is shown and listed again, with the new file.
        let started = cache.changes();
        let listed = with(
            "/Casa",
            vec![],
            vec![file(10, "/Casa/a.pdf"), file(11, "/Casa/nuevo.pdf")],
        );
        cache.keep(Some(1), "id:1".into(), listed, Service::O2, started);
        assert!(!stale("id:1") && !stale("path:/Casa"));
        assert_eq!(names(&cache, "id:1"), ["a.pdf", "nuevo.pdf"]);
        // «Coche» is still the saved one, until it is shown.
        assert!(stale("id:2"));

        // Another change while «Coche» is listed: what comes back isn't
        // kept as fresh (it may not have the change), and «Casa» is stale.
        let started = cache.changes();
        cache.mark_all_stale();
        let listed = with("/Coche", vec![], vec![file(20, "/Coche/b.pdf")]);
        cache.keep(Some(2), "id:2".into(), listed, Service::O2, started);
        assert!(stale("id:2") && stale("id:1"));
    }

    /// Every upload, rename, move or copy marks the listings stale: one
    /// older than that stays as old, and goes after `MAX_DISK_AGE` as any.
    #[test]
    fn marking_stale_does_not_make_an_old_listing_last_longer() {
        let cache = ListingCache::default();
        let old = now_ms() - MAX_DISK_AGE.as_millis() as u64 + 60_000;
        cache.inner.lock().unwrap().entries.insert(
            "path:/Viaje".into(),
            StoredEntry {
                fetched_at_ms: old,
                listing: listing("/Viaje"),
                service: Service::O2,
            },
        );
        cache.put("path:/".into(), listing("/"), Service::O2);

        cache.mark_all_stale();

        let inner = cache.inner.lock().unwrap();
        assert_eq!(inner.entries["path:/Viaje"].fetched_at_ms, old);
        let root = inner.entries["path:/"].fetched_at_ms;
        assert!(root <= now_ms() - TTL.as_millis() as u64);
        drop(inner);
        assert!(cache.get("path:/", Service::O2).unwrap().stale);
    }

    /// «Mover a…» lists the folders from the listings kept: a folder
    /// renamed in the app shows its new name there at once.
    #[test]
    fn a_renamed_folder_has_its_new_name_and_its_listings_go() {
        let cache = ListingCache::default();
        let root = with("/", vec![folder(5, "Viaje")], vec![]);
        cache.put("path:/".into(), root, Service::O2);
        let viaje = with(
            "/Viaje",
            vec![folder(6, "destino"), folder(9, "destino-b")],
            vec![],
        );
        cache.put_folder(5, viaje, Service::O2);
        let destino = with("/Viaje/destino", vec![folder(7, "dentro")], vec![]);
        cache.put_folder(6, destino, Service::O2);
        let dentro = listing("/Viaje/destino/dentro");
        cache.put("path:/Viaje/destino/dentro".into(), dentro, Service::O2);
        cache.put_folder(9, with("/Viaje/destino-b", vec![], vec![]), Service::O2);
        // The other service's account, with the same IDs: not touched.
        let other = with("/Otra", vec![folder(6, "destino")], vec![]);
        cache.put("path:/Otra".into(), other, Service::Movistar);

        cache.rename_folder(6, "carpeta-renombrada", Service::O2);

        assert_eq!(names(&cache, "id:5"), ["carpeta-renombrada/", "destino-b/"]);
        assert_eq!(names(&cache, "path:/Viaje"), ["carpeta-renombrada/", "destino-b/"]);
        for gone in ["id:6", "path:/Viaje/destino", "path:/Viaje/destino/dentro"] {
            assert!(cache.get(gone, Service::O2).is_none(), "{gone}");
        }
        // A folder whose name starts the same isn't in it.
        assert!(cache.get("id:9", Service::O2).is_some());
        assert!(cache.get("path:/Viaje/destino-b", Service::O2).is_some());
        let kept = cache.get("path:/Otra", Service::Movistar).unwrap().listing;
        assert_eq!(kept.folders[0].name, "destino");

        // Its path found from its parent's listing, without one of its own.
        let inside = listing("/Viaje/destino-b/x");
        cache.put("path:/Viaje/destino-b/x".into(), inside, Service::O2);
        cache.inner.lock().unwrap().entries.remove("id:9");
        cache.rename_folder(9, "otra", Service::O2);
        assert!(cache.get("path:/Viaje/destino-b", Service::O2).is_none());
        assert!(cache.get("path:/Viaje/destino-b/x", Service::O2).is_none());
        assert_eq!(names(&cache, "id:5"), ["carpeta-renombrada/", "otra/"]);
    }

    #[test]
    fn a_renamed_file_has_its_new_name() {
        let cache = ListingCache::default();
        let files = vec![file(10, "/Viaje/prueba-a.txt"), file(11, "/Viaje/prueba-b.txt")];
        cache.put_folder(5, with("/Viaje", vec![], files), Service::O2);

        cache.rename_file(10, "prueba-c.txt", Service::O2);

        let listing = cache.get("path:/Viaje", Service::O2).unwrap().listing;
        assert_eq!(listing.files[0].name, "prueba-c.txt");
        assert_eq!(listing.files[0].path.as_deref(), Some("/Viaje/prueba-c.txt"));
        assert_eq!(listing.files[1].name, "prueba-b.txt");
    }

    #[test]
    fn moved_entries_go_where_they_were_moved() {
        let cache = ListingCache::default();
        let root = with(
            "/",
            vec![folder(5, "Viaje"), folder(8, "destino")],
            vec![file(12, "/prueba-r.txt")],
        );
        cache.put("path:/".into(), root, Service::O2);
        let viaje = with(
            "/Viaje",
            vec![folder(6, "fotos")],
            vec![file(10, "/Viaje/prueba-a.txt")],
        );
        cache.put_folder(5, viaje, Service::O2);
        cache.put_folder(6, with("/Viaje/fotos", vec![], vec![]), Service::O2);
        cache.put_folder(8, with("/destino", vec![], vec![]), Service::O2);

        // «fotos» and «prueba-a.txt» into «destino».
        let (files, folders) = (HashSet::from([10]), HashSet::from([6]));
        cache.move_entries(&files, &folders, Some(8), Service::O2);

        assert!(names(&cache, "id:5").is_empty());
        assert!(names(&cache, "path:/Viaje").is_empty());
        assert_eq!(names(&cache, "id:8"), ["fotos/", "prueba-a.txt"]);
        assert_eq!(names(&cache, "path:/destino"), ["fotos/", "prueba-a.txt"]);
        let moved = cache.get("id:8", Service::O2).unwrap().listing.files[0].clone();
        assert_eq!(moved.path.as_deref(), Some("/destino/prueba-a.txt"));
        // Its own listing had its old path.
        assert!(cache.get("id:6", Service::O2).is_none());
        assert!(cache.get("path:/Viaje/fotos", Service::O2).is_none());

        // To the root: in its listing (its `ls` is the whole account's).
        cache.move_entries(&files, &HashSet::new(), None, Service::O2);
        assert_eq!(
            names(&cache, "path:/"),
            ["Viaje/", "destino/", "prueba-r.txt", "prueba-a.txt"]
        );
        assert_eq!(names(&cache, "id:8"), ["fotos/"]);

        // Something no listing kept had (moved from a search): where it went
        // is listed again.
        cache.move_entries(&HashSet::from([99]), &HashSet::new(), Some(8), Service::O2);
        assert!(cache.get("id:8", Service::O2).is_none());
        assert!(cache.get("path:/destino", Service::O2).is_none());
        assert!(cache.get("id:5", Service::O2).is_some());
    }

    #[test]
    fn a_deleted_folder_takes_its_listings_by_path_and_those_in_it() {
        let cache = ListingCache::default();
        let root = with("/", vec![folder(5, "Viaje")], vec![]);
        cache.put("path:/".into(), root, Service::O2);
        let viaje = with("/Viaje", vec![folder(6, "destino")], vec![]);
        cache.put("path:/Viaje".into(), viaje, Service::O2);
        let destino = listing("/Viaje/destino");
        cache.put("path:/Viaje/destino".into(), destino, Service::O2);
        cache.put("path:/Viaje-b".into(), listing("/Viaje-b"), Service::O2);

        cache.remove_entries(&HashSet::new(), &HashSet::from([5]), Service::O2);

        assert!(names(&cache, "path:/").is_empty());
        assert!(cache.get("path:/Viaje", Service::O2).is_none());
        assert!(cache.get("path:/Viaje/destino", Service::O2).is_none());
        assert!(cache.get("path:/Viaje-b", Service::O2).is_some());
    }

    /// A copy has an ID no listing has: the folder it went to is listed
    /// again, not the folders in it.
    #[test]
    fn forgets_the_listings_of_a_folder_copied_to() {
        let cache = ListingCache::default();
        let root = with("/", vec![folder(8, "destino")], vec![]);
        cache.put("path:/".into(), root, Service::O2);
        let destino = with("/destino", vec![folder(9, "dentro")], vec![]);
        cache.put_folder(8, destino, Service::O2);
        cache.put_folder(9, with("/destino/dentro", vec![], vec![]), Service::O2);

        cache.forget_listing_of(8, Service::O2);

        assert!(cache.get("id:8", Service::O2).is_none());
        assert!(cache.get("path:/destino", Service::O2).is_none());
        assert!(cache.get("id:9", Service::O2).is_some());
        assert_eq!(names(&cache, "path:/"), ["destino/"]);
    }
}
