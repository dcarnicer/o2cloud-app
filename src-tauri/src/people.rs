//! People changed in the service itself, as its website does (Personas):
//! named, merged, photos moved to another person or taken out of one, a
//! cover chosen. Through the CLI's `labels rename|merge|add|remove|cover`
//! (2.1). From danielperez9430's PR #4, on this app's service and session
//! handling.
//!
//! Nothing here is kept: Personas and a person's photos are a `labels`
//! run each time they are listed (`commands::list_dir`), so the front
//! lists them again after a change and sees it.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, State};

use crate::cli;
use crate::cli_schema::{CliError, Envelope};
use crate::commands::{self, AppState};
use crate::service::Service;

/// The most a label's name can be, in characters (the CLI's limit, as
/// O2's website's).
const MAX_NAME: usize = 100;

/// Said of a change that failed once it may have been made: `rename`,
/// `merge` and `cover` read the label again after it to show it (CLI
/// 2.3.0's `label_now`) and fail if that read does, though the change was
/// kept. The front reloads the view on it (`main.ts`'s
/// `RELOAD_TO_CHECK`).
const MAYBE_DONE: &str = "Puede que se haya hecho: recarga para comprobarlo.";

/// Said when a merge finds one of the two gone: most often merged already,
/// by a merge that seemed to fail, now tried again.
const MERGED_ALREADY: &str = "Una de las dos personas ya no está: puede que ya se hayan fusionado. Recarga para comprobarlo.";

/// A change to a label, as the CLI's arguments.
#[derive(Debug, Clone, PartialEq)]
pub enum LabelChange {
    /// Name a person; an empty name takes it away.
    Rename { id: String, name: String },
    /// People face recognition took for different ones, into `into`.
    Merge { ids: Vec<String>, into: String },
    /// Photos into a label (they stay in their folders).
    Add { id: String, files: Vec<u64> },
    /// Photos out of a label (they stay in their folders).
    Remove { id: String, files: Vec<u64> },
    /// One of a label's photos as its cover.
    Cover { id: String, file: u64 },
}

/// A label's ID, as `list_dir` gives it (`label:<id>`): digits only.
fn label_id(id: &str) -> Result<String, String> {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(id.to_string())
    } else {
        Err("Persona no válida".into())
    }
}

/// Each file once, in the order given; some must be given.
fn file_ids(files: &[u64]) -> Result<Vec<String>, String> {
    let mut ids: Vec<u64> = Vec::with_capacity(files.len());
    for file in files {
        if !ids.contains(file) {
            ids.push(*file);
        }
    }
    if ids.is_empty() {
        return Err("No hay fotos seleccionadas.".into());
    }
    Ok(ids.iter().map(u64::to_string).collect())
}

/// A person's new name as the CLI keeps it: no spaces at its ends nor
/// runs of them; empty, none.
fn person_name(name: &str) -> Result<String, String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() > MAX_NAME {
        return Err(format!(
            "El nombre puede tener como mucho {MAX_NAME} caracteres."
        ));
    }
    Ok(name)
}

impl LabelChange {
    /// Whether the CLI reads the label again after this change, and fails
    /// if that read does (`MAYBE_DONE`); `add` and `remove` don't fail on
    /// it.
    fn read_after(&self) -> bool {
        matches!(
            self,
            LabelChange::Rename { .. } | LabelChange::Merge { .. } | LabelChange::Cover { .. }
        )
    }

    /// The CLI's arguments, once what they say is checked. Options first,
    /// then `--`, then the label and what the user gave: a name that
    /// starts with `-` is a name, not an option the CLI would refuse or
    /// take (`-h`, `--help`).
    pub fn args(&self) -> Result<Vec<String>, String> {
        let (action, options, positional): (&str, Vec<String>, Vec<String>) = match self {
            LabelChange::Rename { id, name } => (
                "rename",
                Vec::new(),
                vec![label_id(id)?, person_name(name)?],
            ),
            LabelChange::Merge { ids, into } => {
                let into = label_id(into)?;
                let mut others: Vec<String> = Vec::new();
                for id in ids {
                    let id = label_id(id)?;
                    if id != into && !others.contains(&id) {
                        others.push(id);
                    }
                }
                if others.is_empty() {
                    return Err("Elige otra persona con la que juntarla.".into());
                }
                ("merge", vec!["--into".into(), into], others)
            }
            LabelChange::Add { id, files } => (
                "add",
                Vec::new(),
                [vec![label_id(id)?], file_ids(files)?].concat(),
            ),
            LabelChange::Remove { id, files } => (
                "remove",
                Vec::new(),
                [vec![label_id(id)?], file_ids(files)?].concat(),
            ),
            LabelChange::Cover { id, file } => {
                ("cover", Vec::new(), vec![label_id(id)?, file.to_string()])
            }
        };
        Ok(["labels".to_string(), action.to_string()]
            .into_iter()
            .chain(options)
            .chain(["--json".to_string(), "--".to_string()])
            .chain(positional)
            .collect())
    }
}

/// One change to people at a time: a second one while another is on its
/// way (a double click, Enter twice) is refused, never sent again. The
/// front waits for each anyway; this is in case it didn't.
static CHANGING: AtomicBool = AtomicBool::new(false);

/// A change under way; when it goes, another may start.
struct Changing;

impl Changing {
    fn begin() -> Result<Self, String> {
        CHANGING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map(|_| Changing)
            .map_err(|_| {
                "Ya se está guardando otro cambio en las personas. Espera a que termine.".into()
            })
    }
}

impl Drop for Changing {
    fn drop(&mut self) {
        CHANGING.store(false, Ordering::SeqCst);
    }
}

/// What the CLI said of `change`: done, or its error in the app's words.
fn change_result(
    change: &LabelChange,
    envelope: Envelope<serde_json::Value, serde_json::Value>,
) -> Result<(), String> {
    match &envelope.error {
        None => Ok(()),
        Some(error) => Err(explain(change, error)),
    }
}

/// Errors the CLI gives before it sends a change: a label, photo or
/// argument it refused, or no session (or the other service's) to send it
/// with. Any other may come once the change was made.
fn refused_before_sending(error: &CliError) -> bool {
    matches!(
        error.code.as_str(),
        "not_found"
            | "ambiguous"
            | "invalid"
            | "config"
            | "login_window"
            | "not_logged_in"
            | "session_expired"
            | "auth_failed"
    )
}

/// The CLI's error for `change`, in Spanish where it says something the
/// user can act on; its own words below.
fn explain(change: &LabelChange, error: &CliError) -> String {
    let text = commands::cli_error_text(error);
    let what = if error.code == "not_found" && error.message.contains("not in label") {
        "Alguna de las fotos ya no está en esta persona. Recarga la vista y vuelve a intentarlo."
    } else if error.code == "not_found" && matches!(change, LabelChange::Merge { .. }) {
        MERGED_ALREADY
    } else if error.code == "not_found" {
        "Esa persona ya no está. Recarga la vista y vuelve a intentarlo."
    } else if error.message.contains("not a person") {
        "Solo se pueden juntar personas."
    } else if change.read_after() && !refused_before_sending(error) {
        MAYBE_DONE
    } else {
        return text;
    };
    format!("{what}\n{text}")
}

/// A run of `change` that gave no answer to read (cut short, timed out):
/// it may have been made all the same.
fn unanswered(change: &LabelChange, error: String) -> String {
    if change.read_after() && error != cli::SESSION_EXPIRED {
        format!("{MAYBE_DONE}\n{error}")
    } else {
        error
    }
}

/// Run `changes` in order, for the account the window shows (`service`,
/// `commands::for_window_service`); stop at the first that fails. Each is
/// checked before anything is sent. The error says how many were done
/// before it.
async fn run_changes(
    app: &AppHandle,
    state: &AppState,
    service: Service,
    changes: &[LabelChange],
) -> Result<(), (usize, String)> {
    let runs = changes
        .iter()
        .map(LabelChange::args)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| (0, error))?;
    let _changing = Changing::begin().map_err(|error| (0, error))?;
    let cli_path = state.cli.path_or_err().map_err(|error| (0, error))?;
    let done = std::sync::atomic::AtomicUsize::new(0);
    let result = commands::for_window_service(state, service, async {
        // With an ended session the CLI would open its own login window.
        commands::ensure_session(app, &cli_path).await?;
        for (change, args) in changes.iter().zip(&runs) {
            let envelope = cli::run_envelope(app, &cli_path, args)
                .await
                .map_err(|error| unanswered(change, error))?;
            change_result(change, envelope)?;
            done.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    })
    .await;
    // People and their photos changed, or may have on an error: the kept
    // `labels` and `media` reads go (`AppState::account_changed`).
    state.account_changed();
    result.map_err(|error| (done.load(Ordering::SeqCst), error))
}

/// One change, its error as it is.
async fn run_change(
    app: &AppHandle,
    state: &AppState,
    service: Service,
    change: LabelChange,
) -> Result<(), String> {
    run_changes(app, state, service, &[change])
        .await
        .map_err(|(_, error)| error)
}

/// Name a person in the service; an empty name takes it away.
#[tauri::command]
pub async fn rename_person(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
    service: Service,
) -> Result<(), String> {
    run_change(&app, &state, service, LabelChange::Rename { id, name }).await
}

/// Join people face recognition took for different ones into `into`:
/// their photos go to it, and they go. No way back.
#[tauri::command]
pub async fn merge_people(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    into: String,
    service: Service,
) -> Result<(), String> {
    run_change(&app, &state, service, LabelChange::Merge { ids, into }).await
}

/// The most photos one `labels add|remove` run is given: a selection of
/// thousands goes in runs of this many, each one request to the service
/// and a command line of a sane length.
const FILES_PER_RUN: usize = 200;

/// `files`, each once in the order given, in runs of `FILES_PER_RUN`;
/// some must be given.
fn file_runs(files: &[u64]) -> Result<Vec<Vec<u64>>, String> {
    let mut once: Vec<u64> = Vec::with_capacity(files.len());
    let mut seen = std::collections::HashSet::new();
    for file in files {
        if seen.insert(*file) {
            once.push(*file);
        }
    }
    if once.is_empty() {
        return Err("No hay fotos seleccionadas.".into());
    }
    Ok(once.chunks(FILES_PER_RUN).map(<[u64]>::to_vec).collect())
}

/// How many photos the `changes` of that kind (`Add` or `Remove`) take.
fn photos_in(changes: &[LabelChange], adds: bool) -> usize {
    changes
        .iter()
        .map(|change| match change {
            LabelChange::Add { files, .. } if adds => files.len(),
            LabelChange::Remove { files, .. } if !adds => files.len(),
            _ => 0,
        })
        .sum()
}

/// The changes of «No es esta persona»: the photos out of `id`, a run of
/// them at a time.
fn remove_changes(id: String, files: &[u64]) -> Result<Vec<LabelChange>, String> {
    Ok(file_runs(files)?
        .into_iter()
        .map(|files| LabelChange::Remove {
            id: id.clone(),
            files,
        })
        .collect())
}

/// What failed of taking photos out, after `done` of its `changes`.
fn remove_error(changes: &[LabelChange], done: usize, error: String) -> String {
    let removed = photos_in(&changes[..done], false);
    if removed == 0 {
        return error;
    }
    let total = photos_in(changes, false);
    format!(
        "Se han quitado {removed} de las {total} fotos; las demás siguen en esta persona: {error}"
    )
}

/// Take photos out of a person: «No es esta persona».
#[tauri::command]
pub async fn remove_from_person(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    files: Vec<u64>,
    service: Service,
) -> Result<(), String> {
    let changes = remove_changes(id, &files)?;
    run_changes(&app, &state, service, &changes)
        .await
        .map_err(|(done, error)| remove_error(&changes, done, error))
}

/// The changes of «Es otra persona…», a run of photos at a time: all into
/// `to` first, then out of `from`. If taking them out fails they are in
/// both, never in neither.
fn move_changes(from: String, to: String, files: Vec<u64>) -> Result<Vec<LabelChange>, String> {
    if label_id(&from)? == label_id(&to)? {
        return Err("Ya son de esta persona.".into());
    }
    let runs = file_runs(&files)?;
    let adds = runs.iter().map(|files| LabelChange::Add {
        id: to.clone(),
        files: files.clone(),
    });
    let removes = runs.iter().map(|files| LabelChange::Remove {
        id: from.clone(),
        files: files.clone(),
    });
    Ok(adds.chain(removes).collect())
}

/// What failed of a move, after `done` of its `changes`: how far it got.
fn move_error(changes: &[LabelChange], done: usize, error: String) -> String {
    let added = photos_in(&changes[..done], true);
    let removed = photos_in(&changes[..done], false);
    let total = photos_in(changes, true);
    if added == 0 {
        error
    } else if added < total {
        format!(
            "{added} de las {total} fotos ya están también en la otra persona, y ninguna se ha quitado de esta: {error}"
        )
    } else if removed == 0 {
        format!(
            "Lo elegido ya está también en la otra persona, pero no se ha podido quitar de esta: {error}"
        )
    } else {
        format!(
            "Lo elegido ya está también en la otra persona, pero solo se han quitado de esta {removed} de las {total} fotos: {error}"
        )
    }
}

/// «Es otra persona…»: photos of `from` that are `to`.
#[tauri::command]
pub async fn move_to_person(
    app: AppHandle,
    state: State<'_, AppState>,
    from: String,
    to: String,
    files: Vec<u64>,
    service: Service,
) -> Result<(), String> {
    let changes = move_changes(from, to, files)?;
    run_changes(&app, &state, service, &changes)
        .await
        .map_err(|(done, error)| move_error(&changes, done, error))
}

/// One of a person's photos as its picture: «Usar como foto principal».
#[tauri::command]
pub async fn set_person_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    file: u64,
    service: Service,
) -> Result<(), String> {
    run_change(&app, &state, service, LabelChange::Cover { id, file }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli_schema::parse_envelope;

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

    fn fixture(name: &str) -> Envelope<serde_json::Value, serde_json::Value> {
        let path = format!("{}/tests/fixtures/cli2/{name}", env!("CARGO_MANIFEST_DIR"));
        parse_envelope(&std::fs::read_to_string(&path).unwrap()).unwrap()
    }

    /// The change a fixture is of, by its name (`labels-<action>…`), with
    /// the IDs `fixtures/cli2/MANIFEST.md` gives.
    fn change_of(name: &str) -> LabelChange {
        let id = "201".to_string();
        match name.trim_end_matches(".json").split('-').nth(1) {
            Some("rename") => LabelChange::Rename {
                id,
                name: "Persona 2".into(),
            },
            Some("merge") => LabelChange::Merge {
                ids: vec!["202".into()],
                into: id,
            },
            Some("add") => LabelChange::Add {
                id,
                files: vec![101],
            },
            Some("remove") => LabelChange::Remove {
                id,
                files: vec![101],
            },
            Some("cover") => LabelChange::Cover { id, file: 102 },
            _ => panic!("no change for {name}"),
        }
    }

    /// What the app says of the run in fixture `name`.
    fn result_of(name: &str) -> Result<(), String> {
        change_result(&change_of(name), fixture(name))
    }

    /// The arguments as `fixtures/cli2/MANIFEST.md` lists them for the run
    /// that made each fixture (after `--service <id>`): the CLI 2.3.0 took
    /// these very ones.
    #[test]
    fn asks_the_cli_as_the_fixtures_were_made() {
        let joined = |args: Vec<String>| args.join(" ");
        assert_eq!(
            joined(rename("201", "-Persona 3").unwrap()),
            "labels rename --json -- 201 -Persona 3"
        );
        assert_eq!(
            rename("201", "").unwrap(),
            ["labels", "rename", "--json", "--", "201", ""]
        );
        assert_eq!(
            joined(merge(&["202"], "201").unwrap()),
            "labels merge --into 201 --json -- 202"
        );
        let moved = move_changes("201".into(), "202".into(), vec![101]).unwrap();
        let [add, remove] = &moved[..] else {
            panic!("{moved:?}");
        };
        assert_eq!(joined(add.args().unwrap()), "labels add --json -- 202 101");
        assert_eq!(
            joined(remove.args().unwrap()),
            "labels remove --json -- 201 101"
        );
        let cover = LabelChange::Cover {
            id: "201".into(),
            file: 102,
        };
        assert_eq!(
            joined(cover.args().unwrap()),
            "labels cover --json -- 201 102"
        );
    }

    #[test]
    fn user_text_goes_after_the_options() {
        // Whatever the name, it comes after `--`, last: never an option.
        for name in ["-h", "--help", "--into 5", "-", "--"] {
            let args = rename("12", name).unwrap();
            let end = args.iter().position(|a| a == "--").unwrap();
            assert_eq!(args[end + 1..], ["12".to_string(), name.to_string()]);
            assert!(args[..end].iter().all(|a| a != name));
        }
        // Spaces as the CLI keeps them; only spaces: no name.
        assert_eq!(rename("12", "  Ana   García ").unwrap()[5], "Ana García");
        assert_eq!(rename("12", " \t ").unwrap()[5], "");
        assert!(rename("12", &"a".repeat(MAX_NAME)).is_ok());
        assert!(rename("12", &"á".repeat(MAX_NAME + 1)).is_err());
    }

    #[test]
    fn refuses_what_makes_no_sense() {
        // Only a label's ID: nothing the CLI could read as an option.
        assert!(rename("--help", "x").is_err());
        assert!(rename("-1", "x").is_err());
        assert!(rename("", "x").is_err());
        // Merging one with itself, or with nobody; each once.
        assert!(merge(&["12"], "12").is_err());
        assert!(merge(&[], "12").is_err());
        assert!(merge(&["x"], "12").is_err());
        assert_eq!(
            merge(&["13", "12", "14", "13"], "12").unwrap().join(" "),
            "labels merge --into 12 --json -- 13 14"
        );
        // Photos: some, each once.
        let remove = |files: Vec<u64>| {
            LabelChange::Remove {
                id: "12".into(),
                files,
            }
            .args()
        };
        assert!(remove(vec![]).is_err());
        assert_eq!(
            remove(vec![5, 6, 5]).unwrap().join(" "),
            "labels remove --json -- 12 5 6"
        );
        // A move needs two people, both checked before anything is sent.
        assert!(move_changes("12".into(), "12".into(), vec![5]).is_err());
        assert!(move_changes("12".into(), "-3".into(), vec![5]).is_err());
        assert!(move_changes("12".into(), "13".into(), vec![]).is_err());
        assert!(remove_changes("12".into(), &[]).is_err());
    }

    #[test]
    fn a_move_puts_in_before_it_takes_out() {
        let changes = move_changes("12".into(), "13".into(), vec![5]).unwrap();
        let [first, second] = &changes[..] else {
            panic!("{changes:?}");
        };
        assert!(matches!(first, LabelChange::Add { id, .. } if id == "13"));
        assert!(matches!(second, LabelChange::Remove { id, .. } if id == "12"));
        // Failing at the first, nothing changed; at the second, they're in
        // both, and it says so.
        assert_eq!(move_error(&changes, 0, "no".into()), "no");
        let both = move_error(&changes, 1, "no".into());
        assert!(
            both.contains("también en la otra persona") && both.ends_with("no"),
            "{both}"
        );
    }

    /// The files of each run, as the changes give them.
    fn runs_of(changes: &[LabelChange]) -> Vec<(&'static str, usize, u64)> {
        changes
            .iter()
            .map(|change| match change {
                LabelChange::Add { files, .. } => ("add", files.len(), files[0]),
                LabelChange::Remove { files, .. } => ("remove", files.len(), files[0]),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn many_photos_go_a_run_at_a_time_all_in_before_any_out() {
        // 450 photos, one of them twice: runs of 200, 200 and 50.
        let mut files: Vec<u64> = (1..=450).collect();
        files.push(7);
        let changes = move_changes("12".into(), "13".into(), files.clone()).unwrap();
        assert_eq!(
            runs_of(&changes),
            [
                ("add", 200, 1),
                ("add", 200, 201),
                ("add", 50, 401),
                ("remove", 200, 1),
                ("remove", 200, 201),
                ("remove", 50, 401),
            ]
        );
        assert!(changes.iter().all(|change| change.args().is_ok()));
        let removes = remove_changes("12".into(), &files).unwrap();
        assert_eq!(
            runs_of(&removes),
            [
                ("remove", 200, 1),
                ("remove", 200, 201),
                ("remove", 50, 401)
            ]
        );
    }

    #[test]
    fn says_how_far_a_change_of_many_photos_got() {
        let files: Vec<u64> = (1..=450).collect();
        let moved = move_changes("12".into(), "13".into(), files.clone()).unwrap();
        // Stopped in the second run in: the first 200 are in both.
        assert_eq!(move_error(&moved, 0, "no".into()), "no");
        let half = move_error(&moved, 1, "no".into());
        assert!(half.starts_with("200 de las 450 fotos ya están también en la otra persona, y ninguna se ha quitado de esta"), "{half}");
        // All in; stopped taking them out, in the first run or later.
        let none_out = move_error(&moved, 3, "no".into());
        assert!(
            none_out.contains("no se ha podido quitar de esta"),
            "{none_out}"
        );
        let some_out = move_error(&moved, 5, "no".into());
        assert!(
            some_out.contains("solo se han quitado de esta 400 de las 450 fotos"),
            "{some_out}"
        );
        assert!(some_out.ends_with(": no"), "{some_out}");
        // «No es esta persona», stopped in the third run.
        let removes = remove_changes("12".into(), &files).unwrap();
        assert_eq!(remove_error(&removes, 0, "no".into()), "no");
        let left = remove_error(&removes, 2, "no".into());
        assert!(
            left.starts_with(
                "Se han quitado 400 de las 450 fotos; las demás siguen en esta persona"
            ),
            "{left}"
        );
    }

    #[test]
    fn one_change_at_a_time() {
        let first = Changing::begin().unwrap();
        // A second one (a double click) while the first is on its way.
        let second = Changing::begin();
        assert!(second.is_err(), "a second change started");
        drop(first);
        // Once it's over (or failed), the next one goes.
        let again = Changing::begin();
        assert!(again.is_ok());
    }

    #[test]
    fn reads_what_the_cli_said() {
        for name in [
            "labels-rename-dash.json",
            "labels-rename-none.json",
            "labels-merge-people.json",
            "labels-add-person.json",
            "labels-remove-person.json",
            "labels-cover-person.json",
            "labels-rename-movistar.json",
            // 2.2.0's, of the same commands without `--`.
            "labels-rename.json",
            "labels-merge.json",
            "labels-add.json",
            "labels-remove.json",
            "labels-cover.json",
        ] {
            assert_eq!(result_of(name), Ok(()), "{name}");
        }
        let missing = result_of("labels-remove-not-in.json").unwrap_err();
        assert!(
            missing.starts_with("Alguna de las fotos ya no está en esta persona"),
            "{missing}"
        );
        assert!(missing.contains("not in label 201: 999"), "{missing}");
        let place = result_of("labels-merge-invalid.json").unwrap_err();
        assert!(
            place.starts_with("Solo se pueden juntar personas."),
            "{place}"
        );
    }

    #[tokio::test]
    async fn a_change_for_the_other_service_is_refused_as_such() {
        // The session became Movistar Cloud's while O2 Cloud's people were
        // on show: the CLI refused the merge, sent nothing, and the change
        // ends as the work of another service, not as an ended session.
        let (result, other_service) = cli::for_service(Service::O2, async {
            result_of("labels-merge-other-service.json")
        })
        .await;
        assert!(result.is_err());
        assert!(other_service);
    }

    #[test]
    fn a_change_whose_read_fails_may_have_been_made() {
        // Named, merged or given a cover, then the label's read after it
        // failed: it may be done, and the app says so, the CLI's words below.
        for name in [
            "labels-rename-unread.json",
            "labels-merge-unread.json",
            "labels-cover-unread.json",
        ] {
            let error = result_of(name).unwrap_err();
            assert!(error.starts_with(MAYBE_DONE), "{name}: {error}");
            assert!(error.contains("Get labels failed"), "{name}: {error}");
        }
        // The merge tried again finds the person merged no more.
        let again = result_of("labels-merge-gone.json").unwrap_err();
        assert!(again.starts_with(MERGED_ALREADY), "{again}");
        assert!(again.contains("no label '202'"), "{again}");
        // Refused before anything was sent: nothing to check.
        let refused = result_of("labels-merge-invalid.json").unwrap_err();
        assert!(!refused.contains(MAYBE_DONE), "{refused}");
        // `add` and `remove` don't fail on that read: their error is one.
        let failed = fixture("labels-merge-unread.json").error.unwrap();
        let add = change_of("labels-add.json");
        assert!(!explain(&add, &failed).contains(MAYBE_DONE));
        // A run that gave no answer may have made it too; not an ended
        // session's, which sent nothing.
        let rename = change_of("labels-rename.json");
        assert!(unanswered(&rename, "cut".into()).starts_with(MAYBE_DONE));
        let ended = unanswered(&rename, cli::SESSION_EXPIRED.into());
        assert_eq!(ended, cli::SESSION_EXPIRED);
        assert_eq!(unanswered(&add, "cut".into()), "cut");
    }
}
