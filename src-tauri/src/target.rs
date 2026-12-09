//! What the app names to the CLI as a file, a folder or a link.
//!
//! By its ID, always typed (CLI 2.5.0): `file:<id>` is only the file of
//! that ID, `folder:<id>` only the folder, `link:<id>` only the public
//! link, and each fails (`not_found`, exit 3) if there is none, without
//! trying another kind or a name. A plain number is tried as a folder
//! first, then as a file, then as a name: a file whose ID a folder also has
//! would get the folder (`rm` took it to the trash, `rename` renamed it),
//! and a gone folder's ID could reach a root folder named like it.
//!
//! By its path, always absolute (`/Fotos/a.jpg`): since 2.5.0 a bare
//! `file:12`, `folder:12` or `link:12` is that ID, no longer what has that
//! name, which only its path reaches (`/file:12`).

/// The file of this ID, and nothing else: `file:<id>`.
pub(crate) fn file(id: u64) -> String {
    format!("file:{id}")
}

/// The folder of this ID, and nothing else: `folder:<id>`.
pub(crate) fn folder(id: u64) -> String {
    format!("folder:{id}")
}

/// The public link of this ID (to a folder or to files), and nothing else:
/// `link:<id>`, which `unshare` takes.
pub(crate) fn link(id: u64) -> String {
    format!("link:{id}")
}

/// A destination folder: its ID, or the root (`None`), `/`.
pub(crate) fn folder_or_root(id: Option<u64>) -> String {
    id.map_or_else(|| "/".to_string(), folder)
}

/// A cloud path as the CLI can't take it for an ID: from the root, with
/// `/` first (`Fotos/a.jpg` and `/Fotos/a.jpg` are both `/Fotos/a.jpg`).
pub(crate) fn path(path: &str) -> String {
    let path = path.trim();
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

/// A file by its name in the folder of this ID (`folder:<id>/<name>`):
/// there whatever that folder's path is now. The CLI takes a typed folder
/// ID as a path's first part.
pub(crate) fn in_folder(folder_id: u64, name: &str) -> String {
    format!("{}/{name}", folder(folder_id))
}

/// Whether the CLI takes `name` for a typed ID, as its `typed_id` does:
/// `file:`, `folder:` or `link:`, then digits (spaces around them aside).
pub(crate) fn is_typed_id(name: &str) -> bool {
    let Some((kind, id)) = name.split_once(':') else {
        return false;
    };
    let id = id.trim();
    matches!(kind, "file" | "folder" | "link")
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
}

/// A file by its name alone, which the CLI looks for in the whole account.
/// One named like a typed ID (`file:12`), which the CLI would take for that
/// ID, goes by its path from the root instead: there, or not found.
pub(crate) fn name(name: &str) -> String {
    if is_typed_id(name) {
        path(name)
    } else {
        name.to_string()
    }
}

/// The ID of `target` as the app gave it, `file:<id>` (or, from a CLI
/// before 2.5.0, a plain number): how `rm` names a target that failed.
pub(crate) fn file_id(target: &str) -> Option<u64> {
    let id = target.strip_prefix("file:").unwrap_or(target);
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .then(|| id.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_ids_by_their_kind() {
        assert_eq!(file(150), "file:150");
        assert_eq!(folder(150), "folder:150");
        assert_eq!(link(402), "link:402");
        assert_eq!(folder_or_root(Some(3)), "folder:3");
        assert_eq!(folder_or_root(None), "/");
        assert_eq!(in_folder(2, "big.iso"), "folder:2/big.iso");
    }

    #[test]
    fn paths_go_from_the_root() {
        // A name like a typed ID is that name only from the root.
        assert_eq!(path("file:12"), "/file:12");
        assert_eq!(path("folder:12/a.txt"), "/folder:12/a.txt");
        assert_eq!(path("/Fotos/a.jpg"), "/Fotos/a.jpg");
        assert_eq!(path(" Fotos/a.jpg "), "/Fotos/a.jpg");
    }

    #[test]
    fn a_name_like_a_typed_id_goes_by_its_path() {
        for typed in ["file:12", "folder:12", "link:12", "file: 12 "] {
            assert!(is_typed_id(typed), "{typed}");
        }
        for plain in ["12", "file:", "file:a.jpg", "File:12", "files:12", "/file:12", "a:1"] {
            assert!(!is_typed_id(plain), "{plain}");
        }
        assert_eq!(name("file:12"), "/file:12");
        assert_eq!(name("vacaciones.mov"), "vacaciones.mov");
        assert_eq!(name("file:a.mov"), "file:a.mov");
    }

    #[test]
    fn reads_back_the_file_id_rm_names() {
        assert_eq!(file_id("file:150"), Some(150));
        assert_eq!(file_id("150"), Some(150));
        assert_eq!(file_id("folder:150"), None);
        assert_eq!(file_id("file:"), None);
        assert_eq!(file_id("file:a.jpg"), None);
        assert_eq!(file_id("/Fotos/a.jpg"), None);
    }
}
