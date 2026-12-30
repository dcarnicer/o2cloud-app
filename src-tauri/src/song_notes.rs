//! What the app has read of each song, kept for the next time: its cover
//! (made small) and its quality, for the iPhone's Música.
//!
//! O2 says neither (`song_pictures`, `audio_meta`): each comes from the
//! song's file, a few pieces of it over the network. Neither changes while
//! the file is the same one, so each is read once: in the app's cache
//! folder, `music/songs.json` has what is known of each song and
//! `music/covers/<file ID>.jpg` the pictures, for the account of the last
//! session only. A logout and «Vaciar caché» remove them.
//!
//! A song without a cover inside takes its folder's: the `cover.jpg` or
//! `folder.jpg` that rips and shops leave beside the songs.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tokio::sync::Semaphore;

use crate::audio_meta::{self, TrackQuality};
use crate::commands::{self, AppState};
use crate::queue::phones_fit;
use crate::service::{self, Service};
use crate::song_pictures;
use crate::types::RemoteFile;

/// Its folder, in the app's cache folder.
pub const FOLDER: &str = "music";
/// The file's version: another one is read as nothing kept.
const VERSION: u32 = 1;
/// A cover's sides at most: the big player's, on the sharpest screen.
const SIDE: u32 = 640;
/// The covers kept, at most: some 1,500.
const COVERS_MAX: u64 = 120 * 1024 * 1024;
/// A song without a cover is looked at again after this long: its folder
/// may have one by then.
const NO_COVER_FOR: Duration = Duration::from_secs(7 * 24 * 3600);
/// How often, at most, what was learnt is written.
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// Songs read at once: a list that goes by isn't a flood of requests.
static READS: Semaphore = Semaphore::const_new(3);
const READ_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum Cover {
    /// The picture kept under this file's ID: the song's own, or the one of
    /// the picture in its folder.
    #[serde(rename = "f")]
    Of(u64),
    /// None, when it was looked for (Unix seconds).
    #[serde(rename = "n")]
    None(u64),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
struct Note {
    #[serde(rename = "q", default, skip_serializing_if = "Option::is_none")]
    quality: Option<TrackQuality>,
    #[serde(rename = "c", default, skip_serializing_if = "Option::is_none")]
    cover: Option<Cover>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    service: Option<Service>,
    phone: Option<String>,
    songs: BTreeMap<u64, Note>,
}

#[derive(Default)]
struct Inner {
    /// Read from the file the first time it is needed.
    loaded: bool,
    stored: Stored,
    last_saved: Option<Instant>,
}

/// See the module. Without a folder (a test), nothing outlives it.
#[derive(Default)]
pub struct SongNotes {
    dir: Option<PathBuf>,
    inner: Mutex<Inner>,
}

/// Whose songs: the session's service and phone.
type Account<'a> = (Service, Option<&'a str>);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl SongNotes {
    /// Kept in `dir` (nowhere with None); read when first needed.
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            inner: Mutex::default(),
        }
    }

    fn index(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join("songs.json"))
    }

    fn picture(&self, id: u64) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        Some(dir.join("covers").join(format!("{id}.jpg")))
    }

    /// What is kept, of `account`: another's goes.
    fn of(&self, account: Account) -> std::sync::MutexGuard<'_, Inner> {
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        if !inner.loaded {
            inner.loaded = true;
            inner.stored = self
                .index()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|raw| serde_json::from_slice::<Stored>(&raw).ok())
                .filter(|stored| stored.version == VERSION)
                .unwrap_or_default();
        }
        let stored = &mut inner.stored;
        let same = stored.service == Some(account.0) && phones_fit(stored.phone.as_deref(), account.1);
        if !same {
            if stored.service.is_some() {
                self.remove_files();
            }
            *stored = Stored {
                version: VERSION,
                service: Some(account.0),
                ..Stored::default()
            };
        }
        if stored.phone.is_none() {
            stored.phone = account.1.map(String::from);
        }
        inner
    }

    fn note(&self, account: Account, id: u64, change: impl FnOnce(&mut Note)) {
        let mut inner = self.of(account);
        change(inner.stored.songs.entry(id).or_default());
        if inner.last_saved.is_none_or(|at| at.elapsed() >= SAVE_EVERY) {
            self.write(&mut inner);
        }
    }

    fn write(&self, inner: &mut Inner) {
        inner.last_saved = Some(Instant::now());
        let (Some(path), Ok(raw)) = (self.index(), serde_json::to_vec(&inner.stored)) else {
            return;
        };
        let _ = path.parent().map(std::fs::create_dir_all);
        let temporary = path.with_extension("json.tmp");
        if std::fs::write(&temporary, raw).is_ok() && std::fs::rename(&temporary, &path).is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
    }

    /// Write what was learnt since the last time.
    fn save(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        if inner.loaded {
            self.write(&mut inner);
        }
    }

    fn quality(&self, account: Account, id: u64) -> Option<TrackQuality> {
        self.of(account).stored.songs.get(&id)?.quality.clone()
    }

    /// `None`, not looked at yet (or too long ago); `Some(None)`, it has no
    /// cover; else the cover.
    fn cover(&self, account: Account, id: u64) -> Option<Option<Vec<u8>>> {
        let cover = self.of(account).stored.songs.get(&id)?.cover?;
        match cover {
            // One whose picture went is looked at again.
            Cover::Of(picture) => std::fs::read(self.picture(picture)?).ok().map(Some),
            Cover::None(at) => (now().saturating_sub(at) < NO_COVER_FOR.as_secs()).then_some(None),
        }
    }

    /// Keep `jpeg` as the picture of the file `picture`, the cover of `song`.
    fn keep_cover(&self, account: Account, song: u64, picture: u64, jpeg: &[u8]) {
        let written = self.picture(picture).is_some_and(|path| {
            let _ = path.parent().map(std::fs::create_dir_all);
            std::fs::write(&path, jpeg).is_ok()
        });
        if written {
            self.note(account, song, |note| note.cover = Some(Cover::Of(picture)));
        }
    }

    fn remove_files(&self) {
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Forget them all, on disk too.
    pub fn clear(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|error| error.into_inner());
        *inner = Inner {
            loaded: true,
            ..Inner::default()
        };
        self.remove_files();
    }

    /// On start: the covers over `COVERS_MAX` go, the oldest first.
    pub fn prune(&self) {
        self.prune_to(COVERS_MAX);
    }

    fn prune_to(&self, max: u64) {
        let Some(entries) = self
            .dir
            .as_ref()
            .and_then(|dir| std::fs::read_dir(dir.join("covers")).ok())
        else {
            return;
        };
        let mut covers: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                Some((meta.modified().ok()?, meta.len(), entry.path()))
            })
            .collect();
        covers.sort();
        let mut total: u64 = covers.iter().map(|(_, size, _)| size).sum();
        for (_, size, path) in covers {
            if total <= max {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total -= size;
            }
        }
    }
}

// ---------- Its folder's picture ----------

/// The names a cover goes by beside its songs, the likeliest first.
const COVER_NAMES: &[&str] = &[
    "cover", "folder", "front", "portada", "caratula", "carátula", "album", "albumart", "artwork",
];

/// The picture among a folder's `files` that is its songs' cover, by name:
/// `cover.jpg`, or `Front (1).png`, never just any photo there.
fn folder_cover(files: &[RemoteFile]) -> Option<&RemoteFile> {
    files
        .iter()
        .filter_map(|file| {
            let name = file.name.to_lowercase();
            let (stem, extension) = name.rsplit_once('.')?;
            if !matches!(extension, "jpg" | "jpeg" | "png" | "webp") {
                return None;
            }
            let stem = stem.trim_start_matches(|c: char| c.is_ascii_digit() || " -_.".contains(c));
            let rank = COVER_NAMES.iter().position(|cover| {
                stem.strip_prefix(cover)
                    .is_some_and(|rest| !rest.starts_with(char::is_alphabetic))
            })?;
            // `cover.jpg` before `cover-back.jpg`.
            Some((rank, stem.len(), file))
        })
        .min_by_key(|(rank, len, _)| (*rank, *len))
        .map(|(_, _, file)| file)
}

// ---------- What the page asks ----------

/// A song as the page has it (`Track`).
#[derive(Debug, Clone, Deserialize)]
pub struct Song {
    id: u64,
    url: String,
    #[serde(default)]
    path: Option<String>,
}

/// The first cover there is among `songs` (an album's first ones: they have
/// the same), as a JPEG; empty if they have none. What isn't known is read
/// from their files, and then from the folder of the first.
#[tauri::command]
pub async fn song_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    songs: Vec<Song>,
) -> Result<tauri::ipc::Response, String> {
    let phone = state.phone();
    let account = (state.service().unwrap_or_default(), phone.as_deref());
    let notes = &state.song_notes;
    let mut unknown = Vec::new();
    for song in &songs {
        match notes.cover(account, song.id) {
            Some(Some(jpeg)) => return Ok(tauri::ipc::Response::new(jpeg)),
            Some(None) => {}
            None => unknown.push(song),
        }
    }
    if unknown.is_empty() {
        return Ok(tauri::ipc::Response::new(Vec::new()));
    }
    let read = async {
        let _turn = READS.acquire().await.map_err(|error| error.to_string())?;
        for song in &unknown {
            if !service::is_cloud_url(&song.url) {
                return Err("Enlace de canción no válido".to_string());
            }
            let found = song_pictures::embedded(&song.url).await?;
            if let Some(jpeg) = made_small(found).await {
                notes.keep_cover(account, song.id, song.id, &jpeg);
                return Ok(jpeg);
            }
        }
        let folder = commands::folder_of(songs[0].path.as_deref().unwrap_or("/"));
        // The root is everyone's: a `cover.jpg` there is of nothing.
        if folder != "/"
            && let Some((id, jpeg)) = picture_beside(&app, &state, folder).await?
        {
            for song in &unknown {
                notes.keep_cover(account, song.id, id, &jpeg);
            }
            return Ok(jpeg);
        }
        for song in &unknown {
            notes.note(account, song.id, |note| note.cover = Some(Cover::None(now())));
        }
        Ok(Vec::new())
    };
    let jpeg = tokio::time::timeout(READ_TIMEOUT, read)
        .await
        .map_err(|_| "La lectura de la portada tardó demasiado".to_string())??;
    notes.save();
    Ok(tauri::ipc::Response::new(jpeg))
}

async fn made_small(picture: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let picture = picture?;
    tauri::async_runtime::spawn_blocking(move || song_pictures::small(&picture, SIDE))
        .await
        .ok()
        .flatten()
}

/// The cover left in `folder` beside its songs, small, and its ID.
async fn picture_beside(
    app: &AppHandle,
    state: &AppState,
    folder: &str,
) -> Result<Option<(u64, Vec<u8>)>, String> {
    let cli_path = state.cli.path_or_err()?;
    let files = commands::folder_files(app, &cli_path, folder).await?;
    let Some(id) = folder_cover(&files).map(|file| file.id) else {
        return Ok(None);
    };
    if let Some(kept) = state.song_notes.picture(id).and_then(|path| std::fs::read(path).ok()) {
        return Ok(Some((id, kept)));
    }
    let found = commands::thumbnails_of(app, &cli_path, &[id]).await?;
    let Some(link) = found.into_iter().find_map(|t| t.preview.or(t.thumbnail)) else {
        return Ok(None);
    };
    let picture = song_pictures::download(&link).await?;
    Ok(made_small(Some(picture)).await.map(|jpeg| (id, jpeg)))
}

/// `track_quality`, answered from what is kept if this song's was read.
#[tauri::command]
pub async fn song_quality(
    state: State<'_, AppState>,
    song: Song,
    duration: Option<f64>,
) -> Result<TrackQuality, String> {
    let phone = state.phone();
    let account = (state.service().unwrap_or_default(), phone.as_deref());
    if let Some(quality) = state.song_notes.quality(account, song.id) {
        return Ok(quality);
    }
    if !service::is_cloud_url(&song.url) {
        return Err("Enlace de canción no válido".into());
    }
    let _turn = READS.acquire().await.map_err(|error| error.to_string())?;
    let quality =
        tokio::time::timeout(READ_TIMEOUT, audio_meta::fetch_quality(&song.url, duration))
            .await
            .map_err(|_| "La lectura de la calidad tardó demasiado".to_string())??;
    state
        .song_notes
        .note(account, song.id, |note| note.quality = Some(quality.clone()));
    Ok(quality)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("o2cloud-songs-{name}-{}", uuid::Uuid::new_v4()))
    }

    fn quality(kbps: u32) -> TrackQuality {
        TrackQuality {
            format: Some("MP3".into()),
            bitrate_kbps: Some(kbps),
            ..Default::default()
        }
    }

    const ME: Account = (Service::O2, Some("+34600000000"));

    #[test]
    fn what_is_read_of_a_song_is_kept_for_its_account() {
        let dir = scratch("kept");
        let notes = SongNotes::new(Some(dir.clone()));
        assert_eq!(notes.quality(ME, 1), None);
        assert_eq!(notes.cover(ME, 1), None);
        notes.note(ME, 1, |note| note.quality = Some(quality(320)));
        notes.keep_cover(ME, 1, 1, b"la portada");
        // Two songs with the picture of their folder.
        notes.keep_cover(ME, 2, 90, b"la de la carpeta");
        notes.keep_cover(ME, 3, 90, b"la de la carpeta");
        notes.note(ME, 4, |note| note.cover = Some(Cover::None(now())));
        notes.note(ME, 5, |note| {
            note.cover = Some(Cover::None(now() - NO_COVER_FOR.as_secs() - 1))
        });
        notes.save();

        let again = SongNotes::new(Some(dir.clone()));
        assert_eq!(again.quality(ME, 1), Some(quality(320)));
        assert_eq!(again.cover(ME, 1), Some(Some(b"la portada".to_vec())));
        assert_eq!(again.cover(ME, 3), Some(Some(b"la de la carpeta".to_vec())));
        assert_eq!(again.cover(ME, 4), Some(None));
        assert_eq!(again.cover(ME, 5), None, "looked for again after a week");
        // Before a `status` says whose session it is.
        assert_eq!(again.quality((Service::O2, None), 1), Some(quality(320)));

        // Its picture went (the system empties caches): read again.
        std::fs::remove_file(dir.join("covers/1.jpg")).unwrap();
        assert_eq!(again.cover(ME, 1), None);

        // Another account: nothing of the first one is left.
        let other = (Service::O2, Some("+34611111111"));
        assert_eq!(again.quality(other, 1), None);
        assert!(!dir.join("covers/90.jpg").exists());
        assert_eq!(again.quality(ME, 1), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cleared_and_kept_within_bounds() {
        let dir = scratch("bounds");
        let notes = SongNotes::new(Some(dir.clone()));
        for id in 1..=4u64 {
            notes.keep_cover(ME, id, id, &[7; 100]);
            let file = std::fs::File::options()
                .write(true)
                .open(dir.join(format!("covers/{id}.jpg")))
                .unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(1000 * id)).unwrap();
        }
        notes.prune_to(250);
        let left: Vec<bool> = (1..=4).map(|id| notes.cover(ME, id).is_some()).collect();
        assert_eq!(left, [false, false, true, true]);
        notes.clear();
        assert!(!dir.exists());
        assert_eq!(notes.cover(ME, 4), None);
        // A damaged file is nothing kept.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("songs.json"), "{no es json").unwrap();
        assert_eq!(SongNotes::new(Some(dir.clone())).quality(ME, 1), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folders_cover_goes_by_its_name() {
        let pick = |names: &[&str]| {
            let files: Vec<RemoteFile> = names
                .iter()
                .enumerate()
                .map(|(at, name)| RemoteFile {
                    id: at as u64,
                    name: (*name).into(),
                    size: None,
                    date: None,
                    added: None,
                    path: None,
                })
                .collect();
            folder_cover(&files).map(|file| file.name.clone())
        };
        assert_eq!(pick(&["01 Marea.mp3", "Cover.JPG", "folder.jpg"]).as_deref(), Some("Cover.JPG"));
        assert_eq!(pick(&["cover-back.jpg", "cover.jpg"]).as_deref(), Some("cover.jpg"));
        assert_eq!(pick(&["00 - Front (1).png", "back.png"]).as_deref(), Some("00 - Front (1).png"));
        assert_eq!(pick(&["Portada.jpeg"]).as_deref(), Some("Portada.jpeg"));
        // A photo that happens to be there is nobody's cover.
        assert_eq!(pick(&["IMG_1234.jpg", "covering.jpg", "cover.txt", "cover", "albumes.png"]), None);
    }
}
