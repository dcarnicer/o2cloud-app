//! Names given in the app to the people O2 grouped faces into. O2's API
//! only lists its labels (`sapi/label?action=get`): a name can't be saved
//! there, so it stays on this computer, in `person_names.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use crate::types::VirtualFolder;

/// The most a name can be, in characters.
const MAX_NAME: usize = 80;

fn names_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("person_names.json"))
}

/// The names saved, by the label's ID; none if there is no file or it
/// can't be read.
pub fn load(path: &Path) -> HashMap<String, String> {
    std::fs::read(path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}

/// Give `id` a name, or take it away with an empty one. The name kept.
pub fn set(names: &mut HashMap<String, String>, id: &str, name: &str) -> Result<Option<String>, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Persona no válida".into());
    }
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > MAX_NAME {
        return Err(format!("El nombre puede tener como mucho {MAX_NAME} caracteres."));
    }
    if name.is_empty() {
        names.remove(id);
        return Ok(None);
    }
    names.insert(id.to_string(), name.clone());
    Ok(Some(name))
}

/// The people of a listing with the names given to them here.
pub fn apply(folders: &mut [VirtualFolder], names: &HashMap<String, String>) {
    for folder in folders {
        if let Some(name) = folder.key.strip_prefix("label:").and_then(|id| names.get(id)) {
            folder.name = name.clone();
        }
    }
}

/// The names saved on this computer (`label_folders` puts them on people).
pub fn saved(app: &AppHandle) -> HashMap<String, String> {
    names_path(app).map(|path| load(&path)).unwrap_or_default()
}

/// Name a person, here only; an empty name goes back to O2's.
#[tauri::command]
pub fn set_person_name(app: AppHandle, id: String, name: String) -> Result<Option<String>, String> {
    let path = names_path(&app)?;
    let mut names = load(&path);
    let kept = set(&mut names, &id, &name)?;
    let raw = serde_json::to_vec_pretty(&names).map_err(|e| e.to_string())?;
    std::fs::write(&path, raw).map_err(|e| e.to_string())?;
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: u64, name: &str) -> VirtualFolder {
        VirtualFolder {
            key: format!("label:{id}"),
            name: name.into(),
            files: 1,
            size: 0,
            kind: "label-people".into(),
            date: None,
            thumbnail: None,
            location: None,
            artist: None,
        }
    }

    #[test]
    fn names_a_person_here() {
        let mut names = HashMap::new();
        assert_eq!(set(&mut names, "12", "  Ana   García ").unwrap().as_deref(), Some("Ana García"));
        assert_eq!(names["12"], "Ana García");
        // An empty name takes it away.
        assert_eq!(set(&mut names, "12", "   ").unwrap(), None);
        assert!(names.is_empty());
        // Only an O2 label's ID; a name of a sensible length.
        assert!(set(&mut names, "", "Ana").is_err());
        assert!(set(&mut names, "../x", "Ana").is_err());
        assert!(set(&mut names, "12", &"a".repeat(MAX_NAME + 1)).is_err());
        assert!(set(&mut names, "12", &"a".repeat(MAX_NAME)).is_ok());
    }

    #[test]
    fn puts_the_names_on_the_people() {
        let mut folders = vec![person(12, "12"), person(13, "Luis")];
        let names = HashMap::from([("12".to_string(), "Ana".to_string())]);
        apply(&mut folders, &names);
        assert_eq!(folders[0].name, "Ana");
        assert_eq!(folders[1].name, "Luis");
    }

    #[test]
    fn reads_what_it_saved() {
        let path = std::env::temp_dir().join(format!("o2-names-{}.json", uuid::Uuid::new_v4()));
        assert!(load(&path).is_empty());
        std::fs::write(&path, r#"{"12":"Ana"}"#).unwrap();
        assert_eq!(load(&path)["12"], "Ana");
        std::fs::write(&path, "not json").unwrap();
        assert!(load(&path).is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
