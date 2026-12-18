//! The name and size of each item of the Photos library, kept between runs
//! (`photos-details.json` in the app's cache folder), so «Subir desde
//! Fotos» can read the whole library again in seconds.
//!
//! PhotoKit lists a page of assets cheaply (identifier, dates, type,
//! dimensions), but an item's file name and size come from its resources,
//! which take a while each: some 1-2 minutes for 50,000 items. They only
//! change when the item does, and then its `modificationDate` changes too.
//! So a page is listed without them (`o2_photos_page_json`), the ones kept
//! for the same identifier and modification date are used as they are, and
//! only the rest are read (`o2_photos_details_json`).
//!
//! Not the account's: the same for every session, so a login or a logout
//! keeps it; «Vaciar caché» removes it. Items no longer in the library go
//! when a walk of the whole library sees all the others (`note_page`).
// Only macOS has a Photos library to list.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::photos::PhotoAsset;

/// Its file, in the app's cache folder.
pub const FILE: &str = "photos-details.json";

/// The file's version: another one is read as nothing kept.
const VERSION: u32 = 1;

/// How often, at most, what was learnt is written while a walk goes on
/// (the last page of a walk writes it at once).
const SAVE_EVERY: Duration = Duration::from_secs(10);

/// An item as a page lists it, without its resources.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CheapAsset {
    pub id: String,
    /// `modificationDate` in Unix ms; 0 when PhotoKit has none.
    #[serde(default)]
    pub modified: i64,
    #[serde(default)]
    pub date: Option<i64>,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// What an item's resources say, as `o2_photos_details_json` reads them.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct AssetDetails {
    pub id: String,
    #[serde(default)]
    pub modified: i64,
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub original_name: Option<String>,
}

/// One item kept, by its identifier.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Kept {
    #[serde(rename = "m")]
    modified: i64,
    #[serde(rename = "n")]
    name: String,
    #[serde(rename = "s")]
    size: u64,
    #[serde(rename = "o", default, skip_serializing_if = "Option::is_none")]
    original_name: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    assets: HashMap<String, Kept>,
}

#[derive(Default)]
struct Inner {
    /// Read from the file the first time it is needed.
    loaded: bool,
    assets: HashMap<String, Kept>,
    /// Learnt since the last write.
    dirty: bool,
    last_saved: Option<Instant>,
    /// The identifiers the walk of the whole library under way has listed.
    walk: HashSet<String>,
}

pub struct PhotoDetails {
    path: Option<PathBuf>,
    inner: Mutex<Inner>,
}

impl Default for PhotoDetails {
    fn default() -> Self {
        Self::new(None)
    }
}

impl PhotoDetails {
    /// Kept in `path` (nowhere with None); read when first needed.
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        if !inner.loaded {
            inner.loaded = true;
            inner.assets = self
                .path
                .as_ref()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|raw| serde_json::from_slice::<Stored>(&raw).ok())
                .filter(|stored| stored.version == VERSION)
                .map(|stored| stored.assets)
                .unwrap_or_default();
        }
        inner
    }

    /// The identifiers of `page` whose name and size have to be read: not
    /// kept, or kept from before the item last changed.
    pub fn missing(&self, page: &[CheapAsset]) -> Vec<String> {
        let inner = self.lock();
        page.iter()
            .filter(|asset| {
                inner
                    .assets
                    .get(&asset.id)
                    .is_none_or(|kept| kept.modified != asset.modified)
            })
            .map(|asset| asset.id.clone())
            .collect()
    }

    /// Keep what was read.
    pub fn learn(&self, details: Vec<AssetDetails>) {
        if details.is_empty() {
            return;
        }
        let mut inner = self.lock();
        for detail in details {
            inner.assets.insert(
                detail.id,
                Kept {
                    modified: detail.modified,
                    name: detail.name,
                    size: detail.size,
                    original_name: detail.original_name,
                },
            );
        }
        inner.dirty = true;
    }

    /// `page` as assets, with the names and sizes kept. One with none kept
    /// (it left the library between the page and the read) is left out.
    pub fn assets(&self, page: Vec<CheapAsset>) -> Vec<PhotoAsset> {
        let inner = self.lock();
        page.into_iter()
            .filter_map(|asset| {
                let kept = inner.assets.get(&asset.id)?;
                Some(PhotoAsset {
                    name: kept.name.clone(),
                    size: kept.size,
                    original_name: kept.original_name.clone(),
                    id: asset.id,
                    date: asset.date,
                    duration: asset.duration,
                    media_type: asset.media_type,
                    width: asset.width,
                    height: asset.height,
                })
            })
            .collect()
    }

    /// A page of a walk through the whole library (no filter) was listed:
    /// one from the start begins another walk. When the walk has seen as
    /// many items as the library has, what is kept of any other item is of
    /// one that left the library, and goes.
    pub fn note_page(&self, whole_library: bool, offset: u32, ids: &[String], total: u64, last: bool) {
        if !whole_library {
            return;
        }
        let mut inner = self.lock();
        if offset == 0 {
            inner.walk.clear();
        }
        inner.walk.extend(ids.iter().cloned());
        if last && inner.walk.len() as u64 >= total {
            let walk = std::mem::take(&mut inner.walk);
            let before = inner.assets.len();
            inner.assets.retain(|id, _| walk.contains(id));
            if inner.assets.len() != before {
                inner.dirty = true;
            }
        }
    }

    /// Write what was learnt, when it is time: at the end of a walk
    /// (`last`), or every `SAVE_EVERY` while one goes on.
    pub fn save_if_due(&self, last: bool) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let raw = {
            let mut inner = self.lock();
            let due = inner.dirty
                && (last
                    || inner
                        .last_saved
                        .is_none_or(|at| at.elapsed() >= SAVE_EVERY));
            if !due {
                return;
            }
            inner.dirty = false;
            inner.last_saved = Some(Instant::now());
            let stored = Stored {
                version: VERSION,
                assets: inner.assets.clone(),
            };
            match serde_json::to_vec(&stored) {
                Ok(raw) => raw,
                Err(_) => return,
            }
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, raw).is_err() || std::fs::rename(&temporary, path).is_err() {
            let _ = std::fs::remove_file(&temporary);
            // Written again with the next page.
            self.lock().dirty = true;
        }
    }

    /// Forget all of it, on disk too («Vaciar caché»).
    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.assets.clear();
        inner.walk.clear();
        inner.dirty = false;
        if let Some(path) = self.path.as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().assets.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "o2cloud-photo-cache-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cheap(id: &str, modified: i64) -> CheapAsset {
        CheapAsset {
            id: id.into(),
            modified,
            date: Some(1_764_000_000_000),
            duration: 0.0,
            media_type: "photo".into(),
            width: 4032,
            height: 3024,
        }
    }

    fn details(id: &str, modified: i64, name: &str, size: u64) -> AssetDetails {
        AssetDetails {
            id: id.into(),
            modified,
            name: name.into(),
            size,
            original_name: None,
        }
    }

    #[test]
    fn only_new_or_changed_items_are_read() {
        let kept = PhotoDetails::default();
        let page = vec![cheap("a", 1), cheap("b", 1)];
        assert_eq!(kept.missing(&page), vec!["a", "b"]);
        kept.learn(vec![details("a", 1, "IMG_0001.HEIC", 10), details("b", 1, "IMG_0002.HEIC", 20)]);
        assert!(kept.missing(&page).is_empty());

        // «b» was edited: its modification date moved on.
        let later = vec![cheap("a", 1), cheap("b", 2), cheap("c", 1)];
        assert_eq!(kept.missing(&later), vec!["b", "c"]);
        kept.learn(vec![details("b", 2, "FullSizeRender.jpeg", 25), details("c", 1, "IMG_0003.MOV", 30)]);

        let assets = kept.assets(later);
        let names: Vec<_> = assets.iter().map(|a| (a.name.as_str(), a.size)).collect();
        assert_eq!(names, vec![("IMG_0001.HEIC", 10), ("FullSizeRender.jpeg", 25), ("IMG_0003.MOV", 30)]);
        // The page's own fields are the page's.
        assert_eq!(assets[0].width, 4032);
        assert_eq!(assets[0].date, Some(1_764_000_000_000));
    }

    #[test]
    fn an_item_without_details_is_left_out() {
        let kept = PhotoDetails::default();
        kept.learn(vec![details("a", 1, "IMG_0001.HEIC", 10)]);
        let assets = kept.assets(vec![cheap("a", 1), cheap("gone", 1)]);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].id, "a");
    }

    #[test]
    fn kept_between_runs_and_cleared() {
        let dir = scratch("runs");
        let path = dir.join("photos-details.json");
        let kept = PhotoDetails::new(Some(path.clone()));
        kept.learn(vec![details("a", 1, "IMG_0001.HEIC", 10)]);
        kept.save_if_due(false);
        assert!(path.exists());

        let again = PhotoDetails::new(Some(path.clone()));
        assert!(again.missing(&[cheap("a", 1)]).is_empty());
        assert_eq!(again.missing(&[cheap("a", 2)]), vec!["a"]);

        again.clear();
        assert!(!path.exists());
        assert_eq!(PhotoDetails::new(Some(path)).missing(&[cheap("a", 1)]), vec!["a"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn writes_wait_while_a_walk_goes_on() {
        let dir = scratch("due");
        let path = dir.join("photos-details.json");
        let kept = PhotoDetails::new(Some(path.clone()));
        kept.learn(vec![details("a", 1, "IMG_0001.HEIC", 10)]);
        kept.save_if_due(false);
        std::fs::remove_file(&path).unwrap();

        // Within `SAVE_EVERY` of the last write, only the walk's end writes.
        kept.learn(vec![details("b", 1, "IMG_0002.HEIC", 20)]);
        kept.save_if_due(false);
        assert!(!path.exists());
        kept.save_if_due(true);
        assert!(path.exists());
        assert_eq!(PhotoDetails::new(Some(path)).len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_or_other_version_file_is_nothing_kept() {
        let dir = scratch("damaged");
        let path = dir.join("photos-details.json");
        std::fs::write(&path, "{no es json").unwrap();
        assert_eq!(PhotoDetails::new(Some(path.clone())).len(), 0);
        std::fs::write(&path, r#"{"version":99,"assets":{"a":{"m":1,"n":"x","s":1}}}"#).unwrap();
        assert_eq!(PhotoDetails::new(Some(path)).len(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_whole_walk_forgets_items_that_left_the_library() {
        let kept = PhotoDetails::default();
        kept.learn(vec![
            details("a", 1, "IMG_0001.HEIC", 10),
            details("b", 1, "IMG_0002.HEIC", 20),
            details("gone", 1, "IMG_0003.HEIC", 30),
        ]);
        // A filtered list (videos, an album…) never prunes.
        kept.note_page(false, 0, &["a".into()], 1, true);
        assert_eq!(kept.len(), 3);
        // A walk that didn't see the whole library doesn't either.
        kept.note_page(true, 0, &["a".into()], 2, true);
        assert_eq!(kept.len(), 3);
        // The whole library in two pages: «gone» isn't in it.
        kept.note_page(true, 0, &["a".into()], 2, false);
        kept.note_page(true, 1, &["b".into()], 2, true);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept.missing(&[cheap("gone", 1)]), vec!["gone"]);
    }
}
