use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::service::Service;
use crate::types::LsResponse;

/// How long a listing is reused without asking the CLI again.
const TTL: Duration = Duration::from_secs(300);
/// How long the last listings survive on disk, so the app opens with data.
const MAX_DISK_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Keep the disk cache small: the root listing alone can be several MB.
const MAX_DISK_ENTRIES: usize = 8;
const MAX_DISK_BYTES: usize = 32 * 1024 * 1024;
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
}

/// The folder listings (kept on disk too) and the account-wide reads
/// (`ReadCache`, in memory only). What makes a listing stale or gone
/// (`mark_all_stale`, `remove_entries`, `clear`: something in the account
/// changed) forgets the reads too.
pub struct ListingCache {
    inner: Mutex<Inner>,
    path: Option<PathBuf>,
    save_lock: Mutex<()>,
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
        let cache = Self {
            inner: Mutex::new(Inner::default()),
            path,
            save_lock: Mutex::new(()),
            reads: ReadCache::default(),
        };
        let Some(stored) = stored else {
            return cache;
        };
        let now = now_ms();
        {
            let mut inner = cache.inner.lock().unwrap();
            for (key, entry) in stored {
                if now.saturating_sub(entry.fetched_at_ms) < MAX_DISK_AGE.as_millis() as u64 {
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

    /// Keep `listing`, of `service`'s account.
    pub fn put(&self, key: String, listing: LsResponse, service: Service) {
        self.inner.lock().unwrap().entries.insert(
            key,
            StoredEntry {
                fetched_at_ms: now_ms(),
                listing,
                service,
            },
        );
        self.save();
    }

    /// Keep every saved listing but mark it stale, so the UI can show it at
    /// once while a background refresh runs. Uploads change folder counts in
    /// many places, but deleting the cache would make the next root open wait
    /// for the whole-account `ls` again.
    pub fn mark_all_stale(&self) {
        self.reads.clear();
        let mut inner = self.inner.lock().unwrap();
        let stale_at = now_ms().saturating_sub(TTL.as_millis() as u64);
        for entry in inner.entries.values_mut() {
            entry.fetched_at_ms = stale_at;
        }
        drop(inner);
        self.save();
    }

    /// Update a cached listing of `service`'s account in place. Returns
    /// whether it was found.
    pub fn update(&self, key: &str, service: Service, update: impl FnOnce(&mut LsResponse)) -> bool {
        let mut inner = self.inner.lock().unwrap();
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
        for entry in inner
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
        for id in folder_ids {
            let key = format!("id:{id}");
            if inner
                .entries
                .get(&key)
                .is_some_and(|entry| entry.service == service)
            {
                inner.entries.remove(&key);
            }
        }
        drop(inner);
        self.save();
    }

    /// The IDs of the folders `service`'s listings show (in them, or as
    /// the folder listed by ID), stale ones too: a file can have a folder's
    /// ID, and `rm <id>` takes the folder (see `commands::rm_left`).
    pub fn folder_ids(&self, service: Service) -> HashSet<u64> {
        let inner = self.inner.lock().unwrap();
        let mut ids = HashSet::new();
        for (key, entry) in inner
            .entries
            .iter()
            .filter(|(_, entry)| entry.service == service)
        {
            ids.extend(
                key.strip_prefix("id:")
                    .and_then(|id| id.parse::<u64>().ok()),
            );
            ids.extend(entry.listing.folders.iter().map(|folder| folder.id));
        }
        ids
    }

    /// Forget every listing. Called after anything that can affect the
    /// account, such as login or logout.
    pub fn clear(&self) {
        self.reads.clear();
        self.inner.lock().unwrap().entries.clear();
        self.save();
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

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let _guard = self.save_lock.lock().unwrap();
        let now = now_ms();
        let mut entries: Vec<(String, StoredEntry)> = self
            .inner
            .lock()
            .unwrap()
            .entries
            .iter()
            .filter(|(_, entry)| {
                now.saturating_sub(entry.fetched_at_ms) < MAX_DISK_AGE.as_millis() as u64
            })
            .map(|(key, entry)| (key.clone(), entry.clone()))
            .collect();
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
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, raw).is_ok() {
            // On Windows a rename does not replace an existing file.
            #[cfg(windows)]
            {
                let _ = std::fs::remove_file(path);
            }
            let _ = std::fs::rename(&tmp, path);
        }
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
    fn knows_the_folder_ids_its_listings_show() {
        let cache = ListingCache::default();
        let mut root = listing("/");
        root.folders.push(RemoteFolder {
            id: 150,
            name: "Vacía".into(),
            files: 0,
            size: 0,
        });
        root.files.push(RemoteFile {
            id: 151,
            name: "foto.jpg".into(),
            size: Some(4),
            date: None,
            added: None,
            path: None,
        });
        cache.put("path:/".into(), root, Service::O2);
        cache.put("id:7".into(), listing("/Viajes"), Service::O2);
        let mut other = listing("/");
        other.folders.push(RemoteFolder {
            id: 9,
            name: "Otra".into(),
            files: 0,
            size: 0,
        });
        cache.put("path:/Otra".into(), other, Service::Movistar);
        cache.put("id:8".into(), listing("/Otra"), Service::Movistar);
        // Its own service's folders, listed or listed by ID; no file.
        assert_eq!(cache.folder_ids(Service::O2), HashSet::from([150, 7]));
        cache.mark_all_stale();
        assert_eq!(cache.folder_ids(Service::O2), HashSet::from([150, 7]));
        cache.clear();
        assert!(cache.folder_ids(Service::O2).is_empty());
    }

    #[test]
    fn persists_and_reloads_a_listing() {
        let path = std::env::temp_dir().join(format!(
            "o2cloud-listings-test-{}.json",
            uuid::Uuid::new_v4()
        ));
        let cache = ListingCache::load(Some(path.clone()));
        cache.put("path:/".into(), listing("/"), Service::O2);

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

        let loaded = ListingCache::load(Some(path.clone()));
        let cached = loaded.get("path:/", Service::O2).expect("persisted listing");
        assert_eq!(cached.listing.path, "/");
        assert_eq!(cached.listing.folders[0].name, "Guardada");
        assert!(!cached.stale);

        let _ = std::fs::remove_file(path);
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
}
