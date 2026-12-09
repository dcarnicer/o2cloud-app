use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

pub struct ListingCache {
    inner: Mutex<Inner>,
    path: Option<PathBuf>,
    save_lock: Mutex<()>,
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

    /// Forget every listing. Called after anything that can affect the
    /// account, such as login or logout.
    pub fn clear(&self) {
        self.inner.lock().unwrap().entries.clear();
        self.save();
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
