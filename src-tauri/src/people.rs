//! People, places and moments changed in O2 Cloud, as its website does,
//! through the CLI's `labels rename|merge|add|remove|cover` (2.1).

use tauri::{AppHandle, State};

use crate::cli;
use crate::commands::AppState;

/// A change to a label, as the CLI's arguments.
#[derive(Debug, PartialEq)]
pub enum LabelChange {
    /// Name a person; empty, back to none.
    Rename { id: String, name: String },
    /// People that are the same one, into `into`.
    Merge { ids: Vec<String>, into: String },
    /// Photos into a label (they stay in their folders).
    Add { id: String, files: Vec<u64> },
    /// Photos out of a label (they stay in their folders).
    Remove { id: String, files: Vec<u64> },
    /// One of its photos as its cover.
    Cover { id: String, file: u64 },
}

/// An O2 label's ID: digits only, so the CLI can't read it as an option.
fn label_id(id: &str) -> Result<String, String> {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(id.to_string())
    } else {
        Err("Persona no válida".into())
    }
}

impl LabelChange {
    /// The CLI's arguments, once what it says is checked.
    pub fn args(&self) -> Result<Vec<String>, String> {
        let mut args = vec!["labels".to_string()];
        match self {
            LabelChange::Rename { id, name } => {
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                if name.chars().count() > 100 {
                    return Err("El nombre puede tener como mucho 100 caracteres.".into());
                }
                args.extend(["rename".into(), label_id(id)?, name]);
            }
            LabelChange::Merge { ids, into } => {
                let into = label_id(into)?;
                let mut others = Vec::new();
                for id in ids {
                    let id = label_id(id)?;
                    if id != into && !others.contains(&id) {
                        others.push(id);
                    }
                }
                if others.is_empty() {
                    return Err("Elige otra persona con la que fusionarla.".into());
                }
                args.push("merge".into());
                args.extend(others);
                args.extend(["--into".into(), into]);
            }
            LabelChange::Add { id, files } | LabelChange::Remove { id, files } => {
                if files.is_empty() {
                    return Err("No hay fotos seleccionadas.".into());
                }
                let action = if matches!(self, LabelChange::Add { .. }) {
                    "add"
                } else {
                    "remove"
                };
                args.extend([action.into(), label_id(id)?]);
                args.extend(files.iter().map(u64::to_string));
            }
            LabelChange::Cover { id, file } => {
                args.extend(["cover".into(), label_id(id)?, file.to_string()]);
            }
        }
        args.push("--json".into());
        Ok(args)
    }
}

async fn change(app: &AppHandle, state: &AppState, change: LabelChange) -> Result<(), String> {
    let args = change.args()?;
    let cli_path = state.cli.path_or_err()?;
    let result =
        cli::run_envelope_ok::<serde_json::Value, serde_json::Value>(app, &cli_path, &args)
            .await
            .map(|_| ());
    // People and their photos changed (or maybe did, on an error).
    state.listings.clear();
    result
}

/// Name a person in O2; an empty name takes it away.
#[tauri::command]
pub async fn rename_person(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), String> {
    change(&app, &state, LabelChange::Rename { id, name }).await
}

/// Join people O2 took for different ones into `into`. No way back.
#[tauri::command]
pub async fn merge_people(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    into: String,
) -> Result<(), String> {
    change(&app, &state, LabelChange::Merge { ids, into }).await
}

/// Take photos out of a person, place or moment.
#[tauri::command]
pub async fn remove_from_label(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    files: Vec<u64>,
) -> Result<(), String> {
    change(&app, &state, LabelChange::Remove { id, files }).await
}

/// Photos that are another person: into `to`, then out of `from`. Put
/// in first: if taking them out fails, they're in both, never in neither.
#[tauri::command]
pub async fn move_to_person(
    app: AppHandle,
    state: State<'_, AppState>,
    from: String,
    to: String,
    files: Vec<u64>,
) -> Result<(), String> {
    if label_id(&from)? == label_id(&to)? {
        return Err("Ya son de esta persona.".into());
    }
    let add = LabelChange::Add {
        id: to,
        files: files.clone(),
    };
    let remove = LabelChange::Remove { id: from, files };
    // Both checked before anything changes.
    remove.args()?;
    change(&app, &state, add).await?;
    change(&app, &state, remove).await.map_err(|error| {
        format!("Ya están en la otra persona, pero no se han podido quitar de esta: {error}")
    })
}

/// Make one of a label's photos its cover.
#[tauri::command]
pub async fn set_label_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    file: u64,
) -> Result<(), String> {
    change(&app, &state, LabelChange::Cover { id, file }).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename(id: &str, name: &str) -> Result<Vec<String>, String> {
        LabelChange::Rename {
            id: id.into(),
            name: name.into(),
        }
        .args()
    }

    fn merge(ids: &[&str], into: &str) -> Result<Vec<String>, String> {
        LabelChange::Merge {
            ids: ids.iter().map(|id| id.to_string()).collect(),
            into: into.into(),
        }
        .args()
    }

    #[test]
    fn asks_the_cli_for_each_change() {
        assert_eq!(
            rename("12", "  Ana   García ").unwrap(),
            ["labels", "rename", "12", "Ana García", "--json"]
        );
        // Empty: back to no name.
        assert_eq!(
            rename("12", "  ").unwrap(),
            ["labels", "rename", "12", "", "--json"]
        );
        assert_eq!(
            merge(&["13", "12", "14", "13"], "12").unwrap(),
            ["labels", "merge", "13", "14", "--into", "12", "--json"]
        );
        assert_eq!(
            LabelChange::Remove {
                id: "12".into(),
                files: vec![5, 6]
            }
            .args()
            .unwrap(),
            ["labels", "remove", "12", "5", "6", "--json"]
        );
        assert_eq!(
            LabelChange::Add {
                id: "13".into(),
                files: vec![5, 6]
            }
            .args()
            .unwrap(),
            ["labels", "add", "13", "5", "6", "--json"]
        );
        assert_eq!(
            LabelChange::Cover {
                id: "12".into(),
                file: 5
            }
            .args()
            .unwrap(),
            ["labels", "cover", "12", "5", "--json"]
        );
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        // Only an O2 label's ID: nothing the CLI could read as an option.
        assert!(rename("--help", "x").is_err());
        assert!(LabelChange::Cover {
            id: "".into(),
            file: 5
        }
        .args()
        .is_err());
        assert!(rename("12", &"a".repeat(101)).is_err());
        assert!(rename("12", &"a".repeat(100)).is_ok());
        // Merging one with itself, or with nobody.
        assert!(merge(&["12"], "12").is_err());
        assert!(merge(&["x"], "12").is_err());
        assert!(LabelChange::Remove {
            id: "12".into(),
            files: vec![]
        }
        .args()
        .is_err());
        assert!(LabelChange::Add {
            id: "-1".into(),
            files: vec![5]
        }
        .args()
        .is_err());
    }
}
