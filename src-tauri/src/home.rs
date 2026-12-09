//! Recientes and Inicio: what the account was given last, what takes its
//! space, and how many folders it has of those O2 allows. Worked out from
//! the whole account's listing (`ls -a`, kept as for Cámara) and `du`.
//!
//! Both come from PR #4 of the app's repository, by the CLI's author
//! (danielperez9430), rebuilt on the app's own listing.

use serde::{Deserialize, Serialize};

use crate::types::LogicalFile;

/// How many files Recientes lists.
pub const RECENT_FILES: usize = 300;
/// How many of them Inicio shows.
pub const HOME_RECENT_FILES: usize = 8;

/// The files added to the account last, newest first (those added at the
/// same moment by name), as many as `limit`. `files` are whole files (in
/// parts, one), each with its folder. A file O2 says nothing of when it was
/// added isn't among them: it can't be said to be recent.
pub fn recent(mut files: Vec<LogicalFile>, limit: usize) -> Vec<LogicalFile> {
    files.retain(|file| file.added.is_some());
    // The CLI writes every date as `YYYY-MM-DDTHH:MM:SSZ`: as text, in order.
    files.sort_by(|a, b| {
        b.added
            .cmp(&a.added)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    files.truncate(limit);
    files
}

/// The kinds Inicio's «Qué ocupa espacio» tells apart, in the order they
/// are shown when they take the same.
const KINDS: [&str; 4] = ["photos", "videos", "music", "documents"];

/// A file's kind by its name, as the CLI's `find --type` tells it:
/// `photos` (camera raw files too), `videos`, `music`, or else `documents`
/// (a name with no extension too), as Documentos takes everything else.
pub fn kind_of(name: &str) -> &'static str {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return "documents";
    };
    if stem.is_empty() {
        return "documents";
    }
    match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "webp" | "heic" | "heif" | "avif" | "bmp"
        | "tif" | "tiff" | "svg" | "ico" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf"
        | "orf" | "rw2" => "photos",
        "mp4" | "m4v" | "mov" | "avi" | "mkv" | "webm" | "3gp" | "3g2" | "mpg" | "mpeg" | "mts"
        | "m2ts" | "wmv" | "flv" | "vob" | "ogv" => "videos",
        "mp3" | "m4a" | "wav" | "flac" | "aac" | "ogg" | "oga" | "opus" | "wma" | "aif"
        | "aiff" | "alac" | "amr" | "mid" | "midi" => "music",
        _ => "documents",
    }
}

/// The bytes and files of one kind.
#[derive(Serialize, Debug, PartialEq)]
pub struct SpaceByKind {
    pub kind: &'static str,
    pub bytes: u64,
    pub files: u64,
}

/// What takes the account's space, by kind, biggest first; a kind with no
/// file is left out. `files` are whole files: one in parts counts once,
/// with all its bytes.
pub fn space_by_kind(files: &[LogicalFile]) -> Vec<SpaceByKind> {
    let mut kinds: Vec<SpaceByKind> = KINDS
        .into_iter()
        .map(|kind| SpaceByKind {
            kind,
            bytes: 0,
            files: 0,
        })
        .collect();
    for file in files {
        let kind = kind_of(&file.name);
        if let Some(entry) = kinds.iter_mut().find(|entry| entry.kind == kind) {
            entry.bytes += file.size;
            entry.files += 1;
        }
    }
    kinds.retain(|entry| entry.files > 0);
    // Stable: the same bytes keep KINDS' order.
    kinds.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    kinds
}

/// What Inicio shows of the account's files: the ones added last and what
/// takes the space.
#[derive(Serialize)]
pub struct HomeOverview {
    pub recent: Vec<LogicalFile>,
    pub kinds: Vec<SpaceByKind>,
}

/// How many folders the account has of the most O2 allows (`FOL-1035`),
/// those in the trash counted until it's emptied: `du`'s `folder_limit`
/// (CLI 2.2 on).
#[derive(Deserialize, Serialize, Debug, PartialEq, Clone)]
pub struct FolderLimit {
    /// The account's and the trash's.
    pub used: u64,
    /// The most O2 allows (10,000).
    pub max: u64,
    /// In the account itself, the root aside.
    #[serde(default)]
    pub account: Option<u64>,
    /// Those the trash lists; none if it couldn't be listed.
    #[serde(default)]
    pub trash: Option<u64>,
    /// The trash's folders hold others that count too (or the trash
    /// couldn't be listed): the account has at least `used`.
    #[serde(default)]
    pub at_least: bool,
}

/// What the app reads of `du --json`'s summary.
#[derive(Deserialize, Default)]
pub struct DuSummary {
    #[serde(default)]
    pub folder_limit: Option<FolderLimit>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64, added: Option<&str>) -> LogicalFile {
        LogicalFile {
            name: name.into(),
            size,
            date: None,
            added: added.map(str::to_string),
            chunked: false,
            cli_split: false,
            manifest_id: None,
            normal_id: Some(size),
            parts: Vec::new(),
            incomplete: false,
            folder_path: Some("/".into()),
        }
    }

    #[test]
    fn recent_files_are_the_newest_added_first() {
        let files = vec![
            file("old.jpg", 1, Some("2024-01-01T00:00:00Z")),
            file("new.pdf", 2, Some("2026-12-01T10:00:00Z")),
            file("unknown.txt", 3, None),
            file("B.txt", 4, Some("2025-06-01T00:00:00Z")),
            file("a.txt", 5, Some("2025-06-01T00:00:00Z")),
        ];
        let names = |files: Vec<LogicalFile>| files.into_iter().map(|f| f.name).collect::<Vec<_>>();
        // The same moment: by name, whatever its case.
        assert_eq!(
            names(recent(files.clone(), 10)),
            ["new.pdf", "a.txt", "B.txt", "old.jpg"]
        );
        assert_eq!(names(recent(files, 2)), ["new.pdf", "a.txt"]);
        assert!(recent(Vec::new(), 8).is_empty());
    }

    #[test]
    fn tells_the_kinds_apart_as_the_cli_does() {
        assert_eq!(kind_of("IMG_0001.HEIC"), "photos");
        assert_eq!(kind_of("raw.DNG"), "photos");
        assert_eq!(kind_of("clip.MOV"), "videos");
        assert_eq!(kind_of("song.flac"), "music");
        assert_eq!(kind_of("factura.PDF"), "documents");
        // Everything else is Documentos', as in its view.
        assert_eq!(kind_of("copia.zip"), "documents");
        assert_eq!(kind_of("LEEME"), "documents");
        assert_eq!(kind_of(".jpg"), "documents");
    }

    #[test]
    fn says_what_takes_the_space_biggest_first() {
        let mut parts = file("big.mkv", 500, None);
        parts.chunked = true;
        let files = [
            file("a.jpg", 100, None),
            file("b.heic", 50, None),
            file("c.mov", 400, None),
            // In parts: one file, with all its bytes.
            parts,
            file("d.mp3", 10, None),
            file("e.pdf", 5, None),
            file("f.zip", 1, None),
        ];
        let got: Vec<_> = space_by_kind(&files)
            .into_iter()
            .map(|k| (k.kind, k.bytes, k.files))
            .collect();
        assert_eq!(
            got,
            [
                ("videos", 900, 2),
                ("photos", 150, 2),
                ("music", 10, 1),
                ("documents", 6, 2)
            ]
        );
        // No file of a kind: not there; an empty file still is. The same
        // bytes: in the kinds' own order.
        let only = space_by_kind(&[
            file("vacio.txt", 0, None),
            file("b.mp3", 1, None),
            file("a.jpg", 1, None),
        ]);
        assert_eq!(
            only.iter().map(|k| (k.kind, k.files)).collect::<Vec<_>>(),
            [("photos", 1), ("music", 1), ("documents", 1)]
        );
        assert!(space_by_kind(&[]).is_empty());
    }

    #[test]
    fn reads_the_folder_limit_as_du_says_it() {
        let stdout = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli2/du.json"),
        )
        .unwrap();
        let du: crate::cli_schema::Envelope<serde_json::Value, DuSummary> =
            crate::cli_schema::parse_envelope(&stdout).unwrap();
        assert_eq!(
            du.summary.folder_limit,
            Some(FolderLimit {
                used: 7,
                max: 10_000,
                account: Some(6),
                trash: Some(1),
                at_least: true,
            })
        );
        // A trash that couldn't be listed, and a CLI that says nothing of it.
        let unlisted: DuSummary = serde_json::from_str(
            r#"{"folder_limit":{"used":5,"max":10000,"account":5,"trash":null,"at_least":true}}"#,
        )
        .unwrap();
        assert_eq!(unlisted.folder_limit.unwrap().trash, None);
        let none: DuSummary = serde_json::from_str("{}").unwrap();
        assert!(none.folder_limit.is_none());
    }
}
