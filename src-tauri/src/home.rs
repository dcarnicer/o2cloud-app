//! Recientes: what the account was given last. Worked out from the whole
//! account's listing (`ls -a`, kept as for Cámara).
//!
//! From PR #4 of the app's repository, by the CLI's author
//! (danielperez9430), rebuilt on the app's own listing.

use crate::types::LogicalFile;

/// How many files Recientes lists.
pub const RECENT_FILES: usize = 300;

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
}
