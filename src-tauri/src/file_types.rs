//! «Sincronizar carpeta» and «Descargar carpeta» with only some types of
//! file: the CLI's `--ext` of `upload-dir` and `download-dir`. The lists of
//! each type are the window's (`src/file-types.ts`); here they are only
//! checked, and turned into arguments.
//!
//! With types chosen nothing is ever removed: the CLI refuses `--ext` with
//! `--delete`, and the app refuses it too rather than drop one of the two.

/// The error of types and removing at once.
pub const NO_DELETE_WITH_TYPES: &str = "Al elegir tipos de archivo no se puede quitar nada: \
     elige «Todos los archivos» o no quites lo borrado.";

/// Whether `ext` (no dot, as `tar.gz`) can go to `--ext`, and without
/// `delete`. No types at all is fine: everything.
pub fn check(ext: &[String], delete: bool) -> Result<(), String> {
    if ext.is_empty() {
        return Ok(());
    }
    if delete {
        return Err(NO_DELETE_WITH_TYPES.into());
    }
    // A comma would be two extensions, and a leading `-` an option. The CLI
    // takes off a leading dot or `*` itself: one left would match nothing.
    match ext.iter().find(|e| {
        e.is_empty()
            || e.starts_with(['.', '-', '*'])
            || e.ends_with('.')
            || e.chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, ',' | '/' | '\\'))
    }) {
        Some(bad) => Err(format!("La extensión «{bad}» no es válida.")),
        None => Ok(()),
    }
}

/// `--ext a,b` for `args`; nothing for no types.
pub fn push_ext(args: &mut Vec<String>, ext: &[String]) {
    if !ext.is_empty() {
        args.extend(["--ext".to_string(), ext.join(",")]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types(list: &[&str]) -> Vec<String> {
        list.iter().map(|e| e.to_string()).collect()
    }

    #[test]
    fn extensions_are_checked_before_they_reach_the_cli() {
        assert_eq!(check(&types(&["jpg", "tar.gz", "7z", "mp4.o2split.json"]), false), Ok(()));
        for bad in ["", ".jpg", "*.jpg", "-rf", "a,b", "a b", "a/b", "a\\b", "jpg.", "a\n"] {
            assert!(check(&types(&["pdf", bad]), false).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn types_and_removing_at_once_are_refused() {
        assert_eq!(
            check(&types(&["jpg"]), true),
            Err(NO_DELETE_WITH_TYPES.to_string())
        );
        // Without types, removing is as before.
        assert_eq!(check(&[], true), Ok(()));
    }
}
