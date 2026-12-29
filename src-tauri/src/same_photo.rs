//! Whether a photo or video is already in the account, whoever uploaded it.
//!
//! The upload library knows what this app sent (by SHA-256, or by name, size
//! and capture date). What O2's own phone app sent, or the web, is known only
//! as O2 lists it: a name, a size and a date, with no hash. What a large
//! folder filled by O2's app shows:
//!
//! - It keeps the original names (`IMG_1234.HEIC`), and O2 adds ` (1)` when
//!   the name is taken.
//! - O2 gives a photo's date as its EXIF says it, the local time, but as if
//!   it were UTC: an hour or two off in Spain (`same_moment`).
//! - Among tens of thousands of files, hundreds have the same size to the
//!   byte as another, and neither name nor date in common: about as many as
//!   chance gives. The size alone says nothing; with the name or the date it
//!   says it all.
//! - An item edited after going up went up again, with the same name and
//!   date and another size (`Account::version`).
//!
//! So there are three answers: the same file (`same`), another version of the
//! same shot (`version`), and a file of the same size that only its content
//! can tell apart (`alike`).

use std::collections::HashMap;

use crate::camera;
use crate::transfer;
use crate::types::RemoteFile;

/// Up to this size, a file that has nothing but its size in common with one
/// in O2 is worth downloading that one to compare them. Larger ones don't
/// coincide by chance, but cameras that make all their files of one size do.
pub const ALIKE_MAX: u64 = 64 * 1024 * 1024;

/// How far apart two dates of one shot may be: one is rounded to seconds.
const SLACK: i64 = 2;
/// Time zones are whole quarters of an hour, up to 14 hours from UTC.
const QUARTER: i64 = 15 * 60;
const FARTHEST: i64 = 14 * 3600;

const RAW: &[&str] = &[
    "dng", "raw", "cr2", "cr3", "nef", "arw", "orf", "rw2", "srw", "pef", "raf",
];

/// What a file is, by its name. A RAW and its JPEG are one shot and two
/// files: neither stands for the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Picture,
    Raw,
    Video,
}

impl Kind {
    fn of(name: &str) -> Option<Self> {
        let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
        if RAW.contains(&extension.as_str()) {
            return Some(Self::Raw);
        }
        match camera::media_kind(name)? {
            "video" => Some(Self::Video),
            _ => Some(Self::Picture),
        }
    }
}

/// A photo or video of the Photos library, as it is looked for.
#[derive(Debug, Clone, Copy)]
pub struct Shot<'a> {
    /// Its original name, without the date this app adds.
    pub name: &'a str,
    /// Its size in bytes; 0 when Photos doesn't say.
    pub size: u64,
    /// When it was taken, in Unix milliseconds.
    pub date: Option<i64>,
}

/// A name without its extension, in lower case, and without the date this
/// app adds to it (`photos::dated_name`).
fn stem(name: &str) -> String {
    let key = transfer::name_key(name).to_lowercase();
    let stem = match key.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => key.as_str(),
    };
    without_stamp(stem).to_string()
}

/// `img_1234_2026-12-01_101530` → `img_1234`.
fn without_stamp(stem: &str) -> &str {
    const SHAPE: &[u8] = b"_0000-00-00_000000";
    let Some(at) = stem.len().checked_sub(SHAPE.len()).filter(|at| *at > 0) else {
        return stem;
    };
    let stamped = stem.as_bytes()[at..]
        .iter()
        .zip(SHAPE)
        .all(|(byte, shape)| match shape {
            b'0' => byte.is_ascii_digit(),
            _ => byte == shape,
        });
    if stamped { &stem[..at] } else { stem }
}

/// `img_1234 (1)` → `img_1234`: what O2 calls a file whose name was taken.
/// Only to compare files of one size: others may be pages of one scan.
fn without_number(stem: &str) -> &str {
    stem.strip_suffix(')')
        .and_then(|rest| rest.rsplit_once('('))
        .filter(|(base, number)| {
            !base.trim_end().is_empty()
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
        })
        .map_or(stem, |(base, _)| base.trim_end())
}

/// Whether a stem is one of the many a camera gives, by its digits: two
/// photos an app saved in one second may both be called `image`.
fn numbered(stem: &str) -> bool {
    stem.bytes().filter(u8::is_ascii_digit).count() >= 4
}

/// Whether two dates, in Unix seconds, are of one moment: the same, or one
/// of them the local time taken for UTC.
fn same_moment(a: i64, b: i64) -> bool {
    let apart = (a - b).abs();
    let off = apart % QUARTER;
    apart <= FARTHEST + SLACK && (off <= SLACK || QUARTER - off <= SLACK)
}

struct Entry {
    file: RemoteFile,
    kind: Kind,
    stem: String,
    /// Its date, in Unix seconds.
    at: Option<i64>,
}

/// The photos and videos of an account, or of one folder of it.
pub struct Account {
    entries: Vec<Entry>,
    by_size: HashMap<u64, Vec<usize>>,
    by_stem: HashMap<(String, Kind), Vec<usize>>,
}

impl Account {
    /// Of `files`, as O2 lists them; one stored in parts counts whole.
    pub fn new(files: &[RemoteFile]) -> Self {
        let mut account = Self {
            entries: Vec::new(),
            by_size: HashMap::new(),
            by_stem: HashMap::new(),
        };
        for file in files.iter().cloned().chain(transfer::whole_files(files)) {
            let Some(kind) = Kind::of(&file.name) else {
                continue;
            };
            let entry = Entry {
                kind,
                stem: stem(&file.name),
                at: file.date.as_deref().and_then(camera::parse_epoch),
                file,
            };
            let index = account.entries.len();
            if let Some(size) = entry.file.size.filter(|size| *size > 0) {
                account.by_size.entry(size).or_default().push(index);
            }
            account
                .by_stem
                .entry((entry.stem.clone(), kind))
                .or_default()
                .push(index);
            account.entries.push(entry);
        }
        account
    }

    /// Those of the shot's size and kind, and whether each is surely it: the
    /// name or the date is the same too.
    fn of_its_size(&self, shot: &Shot<'_>) -> impl Iterator<Item = (&Entry, bool)> {
        let kind = Kind::of(shot.name);
        let own = stem(shot.name);
        let at = shot.date.map(|ms| ms.div_euclid(1000));
        self.by_size
            .get(&shot.size)
            .into_iter()
            .flatten()
            .map(|index| &self.entries[*index])
            .filter(move |entry| Some(entry.kind) == kind)
            .map(move |entry| {
                let named = without_number(&entry.stem) == without_number(&own);
                let dated = matches!((entry.at, at), (Some(a), Some(b)) if same_moment(a, b));
                (entry, named || dated)
            })
    }

    /// The copies of the very same file: its size to the byte, and its name
    /// or its date.
    pub fn same(&self, shot: &Shot<'_>) -> Vec<&RemoteFile> {
        self.of_its_size(shot)
            .filter(|(_, sure)| *sure)
            .map(|(entry, _)| &entry.file)
            .collect()
    }

    /// Those with only the size in common, up to `ALIKE_MAX`: whether they
    /// are the same is for their content to say.
    pub fn alike(&self, shot: &Shot<'_>) -> Vec<&RemoteFile> {
        if shot.size > ALIKE_MAX {
            return Vec::new();
        }
        self.of_its_size(shot)
            .filter(|(_, sure)| !*sure)
            .map(|(entry, _)| &entry.file)
            .collect()
    }

    /// The same shot in another version (before or after an edit): the same
    /// name, kind and moment, whatever the size. Not for a shot the phone has
    /// twice: the copy may be edited on purpose, and nothing here tells it.
    pub fn version(&self, shot: &Shot<'_>) -> Option<&RemoteFile> {
        let at = shot.date?.div_euclid(1000);
        let stem = stem(shot.name);
        if !numbered(&stem) {
            return None;
        }
        self.by_stem
            .get(&(stem, Kind::of(shot.name)?))?
            .iter()
            .map(|index| &self.entries[*index])
            .find(|entry| entry.at.is_some_and(|other| same_moment(at, other)))
            .map(|entry| &entry.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-29 10:15:30 UTC, in milliseconds.
    const TAKEN: i64 = 1_798_539_330_000;

    fn file(id: u64, name: &str, size: u64, date: &str) -> RemoteFile {
        RemoteFile {
            id,
            name: name.into(),
            size: Some(size),
            date: (!date.is_empty()).then(|| date.into()),
            added: None,
            path: Some(format!("/{name}")),
        }
    }

    fn shot(name: &str, size: u64) -> Shot<'_> {
        Shot {
            name,
            size,
            date: Some(TAKEN),
        }
    }

    fn ids(files: Vec<&RemoteFile>) -> Vec<u64> {
        files.into_iter().map(|file| file.id).collect()
    }

    #[test]
    fn the_test_date_is_the_one_said() {
        assert_eq!(
            camera::parse_epoch("2026-12-29T10:15:30Z"),
            Some(TAKEN / 1000)
        );
    }

    #[test]
    fn what_the_phones_app_sent_is_known_by_its_name_and_size() {
        let account = Account::new(&[
            file(1, "IMG_1234.HEIC", 2_000_000, "2026-12-29T11:15:30Z"),
            file(2, "IMG_1235.HEIC", 2_000_001, "2026-12-29T11:15:31Z"),
        ]);
        assert_eq!(ids(account.same(&shot("IMG_1234.HEIC", 2_000_000))), [1]);
        assert!(account.same(&shot("IMG_1234.HEIC", 2_000_002)).is_empty());
    }

    #[test]
    fn the_name_may_have_another_case_a_number_or_this_apps_date() {
        for name in [
            "img_1234.heic",
            "IMG_1234 (1).HEIC",
            "IMG_1234(2).HEIC",
            "IMG_1234_2026-12-29_101530.HEIC",
            "IMG_1234.JPG",
        ] {
            // Without its date, which would do by itself.
            let account = Account::new(&[file(1, name, 2_000_000, "")]);
            assert_eq!(
                ids(account.same(&shot("IMG_1234.HEIC", 2_000_000))),
                [1],
                "{name}"
            );
        }
    }

    #[test]
    fn a_renamed_one_is_known_by_its_size_and_date_in_any_time_zone() {
        for date in [
            "2026-12-29T10:15:30Z",
            "2026-12-29T11:15:30Z",
            "2026-12-29T12:15:31Z",
            "2026-12-29T15:45:30Z",
            "2026-12-28T22:15:29Z",
        ] {
            let account = Account::new(&[file(1, "Playa.heic", 2_000_000, date)]);
            assert_eq!(
                ids(account.same(&shot("IMG_1234.HEIC", 2_000_000))),
                [1],
                "{date}"
            );
        }
        for date in [
            "2026-12-29T10:15:35Z",
            "2026-12-29T11:22:30Z",
            "2026-12-30T10:15:30Z",
            "",
        ] {
            let account = Account::new(&[file(1, "Playa.heic", 2_000_000, date)]);
            let looked_for = shot("IMG_1234.HEIC", 2_000_000);
            assert!(account.same(&looked_for).is_empty(), "{date}");
            assert_eq!(ids(account.alike(&looked_for)), [1], "{date}");
        }
    }

    #[test]
    fn the_size_alone_only_asks_to_look_inside() {
        let account = Account::new(&[
            file(1, "IMG_0007.HEIC", 2_000_000, "2025-01-01T00:00:01Z"),
            file(2, "IMG_1234.HEIC", 2_000_000, "2026-12-29T11:15:30Z"),
            file(3, "informe.pdf", 2_000_000, "2026-12-29T11:15:30Z"),
            file(4, "IMG_1234.MOV", 2_000_000, "2026-12-29T11:15:30Z"),
        ]);
        let looked_for = shot("IMG_1234.HEIC", 2_000_000);
        assert_eq!(ids(account.same(&looked_for)), [2]);
        assert_eq!(ids(account.alike(&looked_for)), [1]);
        // Too large to bring to compare, and to be of one size by chance.
        let large = ALIKE_MAX + 1;
        let account = Account::new(&[file(1, "a.mp4", large, "2025-01-01T00:00:01Z")]);
        assert!(account.alike(&shot("b.mp4", large)).is_empty());
        assert!(account.same(&shot("b.mp4", large)).is_empty());
    }

    #[test]
    fn a_live_photo_and_its_video_and_a_raw_and_its_jpeg_are_two_files() {
        let account = Account::new(&[file(1, "IMG_1234.JPG", 900, "2026-12-29T11:15:30Z")]);
        assert!(account.version(&shot("IMG_1234.JPG", 800)).is_some());
        assert!(account.version(&shot("IMG_1234.MOV", 800)).is_none());
        assert!(account.version(&shot("IMG_1234.DNG", 800)).is_none());
        assert!(account.same(&shot("IMG_1234.DNG", 900)).is_empty());
    }

    #[test]
    fn an_edited_one_is_another_version_of_the_same_shot() {
        let account = Account::new(&[
            file(1, "IMG_1234.HEIC", 2_000_000, "2026-12-29T11:15:30Z"),
            // The camera went back to the same number, another day.
            file(2, "IMG_1235.HEIC", 2_000_000, "2024-06-01T09:00:00Z"),
            // Pages of one scan: one date, and only the number tells them.
            file(3, "Doc 2026 (1).jpg", 700, "2026-12-29T11:15:30Z"),
            // What an app calls all it saves.
            file(4, "image.jpg", 700, "2026-12-29T11:15:30Z"),
        ]);
        let version = |name| account.version(&shot(name, 3_000_000)).map(|file| file.id);
        assert_eq!(version("IMG_1234.jpeg"), Some(1));
        assert_eq!(version("IMG_1235.HEIC"), None);
        assert_eq!(version("Doc 2026 (2).jpg"), None);
        assert_eq!(version("image.jpg"), None);
        let undated = Shot {
            date: None,
            ..shot("IMG_1234.jpeg", 3_000_000)
        };
        assert!(account.version(&undated).is_none());
    }

    #[test]
    fn an_unknown_size_is_never_taken_for_another() {
        let mut nameless = file(1, "IMG_9.HEIC", 0, "2026-12-29T11:15:30Z");
        let account = Account::new(&[nameless.clone()]);
        assert!(account.same(&shot("IMG_9.HEIC", 0)).is_empty());
        nameless.size = None;
        let account = Account::new(&[nameless]);
        assert!(account.same(&shot("IMG_9.HEIC", 0)).is_empty());
        assert!(account.alike(&shot("IMG_9.HEIC", 0)).is_empty());
    }

    #[test]
    fn a_video_in_parts_counts_whole() {
        let part = |id, name: &str, size| file(id, name, size, "2026-12-29T11:15:30Z");
        let account = Account::new(&[
            part(1, "IMG_7.MOV.001", 4_194_303_936),
            part(2, "IMG_7.MOV.002", 1_000_000_000),
        ]);
        assert!(!account.same(&shot("IMG_7.MOV", 5_194_303_936)).is_empty());
        assert!(account.same(&shot("IMG_7.MOV", 4_194_303_936)).is_empty());
    }

    #[test]
    fn stems_lose_only_what_was_added() {
        assert_eq!(stem("IMG_1234_2026-12-01_101530.JPG"), "img_1234");
        assert_eq!(stem("2026-12-01 10.15.30.jpg"), "2026-12-01 10.15.30");
        assert_eq!(stem("_2026-12-01_101530.jpg"), "_2026-12-01_101530");
        assert_eq!(stem("Año_ñ.HEIC"), "año_ñ");
        assert_eq!(without_number("foto (12)"), "foto");
        assert_eq!(without_number("foto (a)"), "foto (a)");
        assert_eq!(without_number("(1)"), "(1)");
        assert_eq!(without_number("foto ()"), "foto ()");
    }
}
