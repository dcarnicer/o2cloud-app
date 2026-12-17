//! The CLI's output for programs, schema 2 (o2cloud-cli 2.x, its
//! `docs/SCHEMA.md`): with `--json` one object per run (`Envelope`), with
//! `--json-lines` one event per line (`Event`). The rest of the app reads
//! the CLI through these types, not through loose JSON.
//!
//! What a later 2.x may add is tolerated: unknown fields are ignored, and
//! an unknown event, kind or action reads as `Unknown`/`Other` instead of
//! failing the whole output.


use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::cli::{MIN_VERSION, SESSION_EXPIRED};

/// The schema of the CLI's output the app reads: the 2.x one.
pub const SCHEMA: u64 = 2;

/// What a `--json` run prints: one object, also when it fails. A failed
/// run has `error`, last, after the items it got through: a partial
/// failure (exit 6) has every file's outcome and then the error. Parse it
/// with `parse_envelope`; `into_result` turns its error into the app's.
#[derive(Debug, Clone, Deserialize)]
#[serde(bound(deserialize = "I: Deserialize<'de>, S: Deserialize<'de> + Default"))]
pub struct Envelope<I = Value, S = Value> {
    /// `2`; 0 if it isn't there (a 1.x CLI's output had none).
    #[serde(default)]
    pub schema: u64,
    /// The command as typed, subcommand included: `ls`, `trash empty`…
    // The header is read by the tests only, for now: the app knows what it
    // ran. Kept so a run can be identified in a report.
    #[allow(dead_code)]
    #[serde(default)]
    pub command: String,
    /// The run's ID, which also finds its log (`o2cloud debug-report`).
    #[allow(dead_code)]
    #[serde(default)]
    pub run: Option<String>,
    /// Only on commands with `--dry-run`.
    #[allow(dead_code)]
    #[serde(default)]
    pub dry_run: Option<bool>,
    /// What the command listed or did.
    #[serde(default = "Vec::new")]
    pub items: Vec<I>,
    /// Counts and totals (`{}` if none).
    #[serde(default)]
    pub summary: S,
    /// Only if the run failed.
    #[serde(default)]
    pub error: Option<CliError>,
}

impl<I, S> Envelope<I, S> {
    /// The envelope, or its error as the app shows it (`CliError::message_for_app`):
    /// for commands where a failed run leaves nothing to use.
    pub fn into_result(self) -> Result<Self, String> {
        match &self.error {
            Some(error) => Err(error.message_for_app()),
            None => Ok(self),
        }
    }
}

/// An error the CLI reports: the run's (`Envelope::error`, `EndEvent::error`)
/// or one item's (`Item::error`, which has no `exit_code` nor `run`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct CliError {
    /// `network`, `auth_failed`, `config`, `login_window`, `invalid`, `io`,
    /// `server_error`, `api_error`, `not_found`, `ambiguous`,
    /// `session_expired`, `not_logged_in`, `conflict`, `partial_failure`,
    /// `bad_response`, `cancelled`, `crash`; an item's may also be
    /// `not_done` (the run stopped before it). A later CLI may add more.
    #[serde(default)]
    pub code: String,
    /// What went wrong, in English (the CLI's words).
    #[serde(default)]
    pub message: String,
    /// Whether running the same command again may well work.
    #[serde(default)]
    pub retryable: bool,
    /// The process's exit status: the run's error only.
    #[serde(default)]
    pub exit_code: Option<i32>,
    /// The run's ID: the run's error only.
    #[serde(default)]
    pub run: Option<String>,
    /// The HTTP status O2 answered, if it answered.
    #[serde(default)]
    pub status: Option<u16>,
    /// O2's own code for the error (e.g. `MED-1017`), if it gave one.
    #[serde(default)]
    pub sapi_code: Option<String>,
}

impl CliError {
    /// Not logged in, or O2 no longer accepts the session (exit 4).
    ///
    /// Every reading of a run's error comes here, so it also notes that a
    /// session that renews itself failed to (see `cli::SESSION_ENDED`): the
    /// CLI renews such a session before any command, and says
    /// `session_expired` only when the renewal was refused.
    ///
    /// A run for one service's account (`cli::for_service`, which says
    /// `--service`) that the CLI refused because the session is the other
    /// service's (`other_service`) ends here too, so every step stops at it
    /// as at an ended session; but that session hasn't ended, so it is noted
    /// for that work (which waits for its service), not as ended.
    pub fn session_ended(&self) -> bool {
        if self.other_service() {
            crate::cli::note_other_service();
            return true;
        }
        let ended = self.ends_session();
        if ended {
            crate::cli::note_session_ended();
        }
        ended
    }

    /// Not logged in, or the session refused (exit 4): `session_ended`
    /// without noting anything. `login_window` (exit 1) is the CLI's own
    /// login window failing to open (`the login window can't open on this
    /// system`, or `O2CLOUD_LOGIN_WINDOW=1` where there is no display): the
    /// app never wants that window (`cli::run_inner` clears the variable),
    /// but should one ever be reached the session is expired all the same,
    /// so it is treated as ended and opens the app's own login.
    fn ends_session(&self) -> bool {
        matches!(
            self.code.as_str(),
            "session_expired" | "not_logged_in" | "auth_failed" | "login_window"
        )
    }

    /// The CLI refused a session of another service than the run asked for
    /// with `--service` (CLI 2.3.0's `service::check`: «Authentication
    /// failed: the session is for O2 Cloud, and this run is for Movistar
    /// Cloud: log in to …»). It refuses, and leaves the session as it is.
    pub fn other_service(&self) -> bool {
        self.code == "auth_failed"
            && self.message.contains("the session is for ")
            && self.message.contains("and this run is for ")
    }

    /// Cancelled: SIGTERM, Ctrl-C or a confirmation answered no (exit 130).
    pub fn cancelled(&self) -> bool {
        self.code == "cancelled"
    }

    /// The keychain wouldn't give the CLI the session: the user answered
    /// «Denegar» to macOS, or the keychain is locked (2.x keeps the
    /// session's secrets there). The CLI says so as a `config` error.
    pub fn keychain_refused(&self) -> bool {
        self.code == "config" && self.message.contains("kept in the system's keychain")
    }

    /// The CLI couldn't read the file it keeps the session in (`auth.json`:
    /// «Failed to read auth file …», «Failed to parse auth file: …»), a
    /// `config` error. Until CLI 2.3.2 `status` said "not logged in" for
    /// it, as for a refusing keychain; now only no session is that, and
    /// this is an error, which the app says rather than take it for a
    /// logout.
    pub fn session_unreadable(&self) -> bool {
        self.code == "config" && self.message.contains(" auth file")
    }

    /// The error as the app reports it: `SESSION_EXPIRED` for an ended
    /// session (the front opens the login window on it), the keychain's
    /// refusal and a session file it can't read in Spanish (neither is an
    /// ended session: no login window; a job ending on either pauses the
    /// queue, `unreadable_session`), else the CLI's message.
    pub fn message_for_app(&self) -> String {
        self.message_noting(true)
    }

    /// `message_for_app` for `login`'s own error: the cookies weren't taken,
    /// which says nothing of the session there was before (one that renews
    /// itself still does), so nothing is noted.
    pub fn message_for_login(&self) -> String {
        self.message_noting(false)
    }

    fn message_noting(&self, note: bool) -> String {
        let ended = if note {
            self.session_ended()
        } else {
            self.ends_session()
        };
        if ended {
            SESSION_EXPIRED.into()
        } else if self.keychain_refused() {
            format!(
                "{KEYCHAIN_REFUSED}{}: se denegó el permiso o está bloqueado. Vuelve a \
                 intentarlo y, si el sistema pregunta, pulsa «Permitir siempre»; o cierra \
                 sesión y vuelve a entrar.",
                crate::service::of_work().short()
            )
        } else if self.session_unreadable() {
            format!(
                "{SESSION_FILE_UNREADABLE}su archivo está dañado. Cierra sesión y vuelve a \
                 entrar.\n{}",
                self.message
            )
        } else if self.message.trim().is_empty() {
            format!("El CLI falló ({}).", self.code)
        } else {
            self.message.clone()
        }
    }
}

/// How the app's words begin for a keychain that wouldn't give the CLI the
/// session (`CliError::keychain_refused`) and for a session file it can't
/// read (`CliError::session_unreadable`).
const KEYCHAIN_REFUSED: &str = "El llavero del sistema no ha dejado leer la sesión de ";
const SESSION_FILE_UNREADABLE: &str = "No se ha podido leer la sesión guardada en este equipo: ";

/// Whether `text`, an error as the app reports it (`message_for_app`), is
/// a session the CLI couldn't read: the keychain refused it, or its file is
/// damaged. Not an ended session, so no login window; but no command can
/// run until it is read again, so a queued job ending on it pauses the
/// queue instead of failing (`queue::Paused::SessionUnreadable`).
pub fn unreadable_session(text: &str) -> bool {
    text.contains(KEYCHAIN_REFUSED) || text.contains(SESSION_FILE_UNREADABLE)
}

/// What a `--json-lines` run prints, one per line (`parse_event`): `start`
/// first, `end` always last (also when the run failed before starting, or
/// was cancelled).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
#[serde(bound(deserialize = "I: Deserialize<'de>, S: Deserialize<'de> + Default"))]
pub enum Event<I = Value, S = Value> {
    Start(StartEvent),
    /// An item, as in `Envelope::items`.
    Item(I),
    Progress(ProgressEvent),
    Retry(RetryEvent),
    Waiting(WaitingEvent),
    /// `upload-zip`'s steps. The app zips folders itself and runs `upload`,
    /// so it has no reader yet.
    #[allow(dead_code)]
    Phase(PhaseEvent),
    End(EndEvent<S>),
    /// An event a later CLI added.
    #[serde(other)]
    Unknown,
}

/// The first event, with the envelope's header.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct StartEvent {
    #[serde(default)]
    pub schema: u64,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub run: Option<String>,
    #[serde(default)]
    pub dry_run: Option<bool>,
    /// How many files, when known beforehand (`upload-zip` starts zipping,
    /// before it knows).
    #[serde(default)]
    pub files: Option<u64>,
    /// How many bytes, when known beforehand.
    #[serde(default)]
    pub bytes: Option<u64>,
}

/// A transfer's bytes so far (at most every 250 ms per file).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ProgressEvent {
    /// The file, relative to the directory transferred (directory commands)…
    #[serde(default)]
    pub rel: Option<String>,
    /// …or its absolute path; the same as its item's.
    #[serde(default)]
    pub local: Option<String>,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub size: u64,
}

/// A request tried again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct RetryEvent {
    /// `busy`, `server`, `connection`, `validating`, `outage`.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub attempt: u64,
    #[serde(default)]
    pub wait_ms: Option<u64>,
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub sapi_code: Option<String>,
    /// The file, for a file's transfer.
    #[serde(default)]
    pub name: Option<String>,
}

/// Waiting for a file O2 hasn't confirmed: data doesn't move meanwhile,
/// and that isn't a stalled transfer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct WaitingEvent {
    #[serde(default)]
    pub name: Option<String>,
    /// `unanswered` (O2 didn't answer once all was sent, and may have
    /// stored it) or `validating` (O2 is still checking a copy, `MED-1017`).
    #[serde(default)]
    pub reason: String,
    /// How long the CLI waits at most, when it says.
    #[serde(default)]
    pub patience_s: Option<u64>,
    #[serde(default)]
    pub sapi_code: Option<String>,
}

/// A step of `upload-zip`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PhaseEvent {
    /// `zipping`, `zipped`, `zip_kept`.
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub files: Option<u64>,
    #[serde(default)]
    pub bytes: Option<u64>,
    /// The zip.
    #[serde(default)]
    pub local: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

/// The last event: the run's summary, and its error if it failed.
#[derive(Debug, Clone, Deserialize)]
#[serde(bound(deserialize = "S: Deserialize<'de> + Default"))]
pub struct EndEvent<S = Value> {
    #[serde(default)]
    pub summary: S,
    #[serde(default)]
    pub error: Option<CliError>,
}

/// The fields an item has in every command, one meaning per name
/// (SCHEMA.md, «Items»). A command's own fields go in a struct that
/// flattens this one (`#[serde(flatten)] item: Item`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Item {
    /// `None` only for an `rm` target that failed.
    #[serde(default)]
    pub kind: Option<Kind>,
    /// What was done; none in listings.
    #[serde(default)]
    pub action: Option<Action>,
    /// Why it was skipped.
    #[serde(default)]
    pub reason: Option<Reason>,
    /// The cloud IDs: one for a file or folder, several for a file stored
    /// in parts, none for what has none yet (a dry run's new file, a
    /// failed upload).
    #[serde(default, deserialize_with = "null_as_default")]
    pub ids: Vec<u64>,
    /// The name in the cloud.
    #[serde(default)]
    pub name: Option<String>,
    /// The path in the cloud, from `/`.
    #[serde(default)]
    pub path: Option<String>,
    /// The ID of the folder it is in.
    #[serde(default)]
    pub folderid: Option<u64>,
    /// The local path, absolute.
    #[serde(default)]
    pub local: Option<String>,
    /// The path inside the directory transferred, with `/`.
    #[serde(default)]
    pub rel: Option<String>,
    /// Bytes.
    #[serde(default)]
    pub size: Option<u64>,
    /// Dates, ISO 8601 UTC (`2024-05-01T10:00:00Z`).
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub added: Option<String>,
    #[serde(default)]
    pub modified: Option<String>,
    #[serde(default)]
    pub deleted: Option<String>,
    #[serde(default)]
    pub expires: Option<String>,
    #[serde(default)]
    pub created: Option<String>,
    /// `picture`, `video`, `audio`, `file`.
    #[serde(default, rename = "type")]
    pub media_type: Option<String>,
    /// Why it failed (`action` `failed` or `conflict`).
    #[serde(default)]
    pub error: Option<CliError>,
}

impl Item {
    /// The ID of a whole file or folder: the first of `ids`.
    pub fn id(&self) -> Option<u64> {
        self.ids.first().copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    Folder,
    Link,
    Label,
    Account,
    /// A kind a later CLI added.
    #[serde(other)]
    Other,
}

/// What was done to an item. A dry run uses the same words for what it
/// would do; `Resumed` is only a dry run's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Uploaded,
    Updated,
    Downloaded,
    Resumed,
    Skipped,
    Conflict,
    Failed,
    /// To the trash.
    Deleted,
    /// For good.
    Purged,
    Restored,
    Created,
    Exists,
    Copied,
    Moved,
    Renamed,
    Shared,
    Unshared,
    Fixed,
    Found,
    /// `login`'s account.
    LoggedIn,
    /// `logout`'s account.
    LoggedOut,
    /// An action a later CLI added.
    #[serde(other)]
    Other,
}

/// Why an item was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// Already there as it is.
    Same,
    Older,
    Differs,
    Empty,
    /// A reason a later CLI added.
    #[serde(other)]
    Other,
}

/// What `o2cloud capabilities --json` says (its `summary`; no items).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Capabilities {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub schema: u64,
    /// `human`, `json`, `jsonl`.
    #[serde(default)]
    pub formats: Vec<String>,
    /// Every command, and `parent sub` for subcommands (`trash empty`).
    #[serde(default)]
    pub commands: Vec<String>,
    /// `streaming`, `cancel`, `item_errors`, `retry_events`, `dry_run`,
    /// `login_session`, `profiles`, `local_mirror`, `services`, and where
    /// the build has them `login_app` (the app login that renews itself),
    /// `login_web` (the login window) and `keychain`.
    #[serde(default)]
    pub features: Vec<String>,
}

impl Capabilities {
    pub fn has_feature(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }

    // Only the tests ask yet (besides `login_app`, which Login checks).
    #[allow(dead_code)]
    pub fn has_command(&self, command: &str) -> bool {
        self.commands.iter().any(|c| c == command)
    }
}

/// The envelope a finished `--json` run printed on stdout (any text before
/// it is skipped, just in case). Its `error`, if the run failed, is left
/// for the caller: see `Envelope::into_result`. Output that isn't schema 2
/// is an error that says which CLI the app needs.
pub fn parse_envelope<I, S>(stdout: &str) -> Result<Envelope<I, S>, String>
where
    I: DeserializeOwned,
    S: DeserializeOwned + Default,
{
    // What the CLI printed isn't repeated in the errors: it can hold
    // signed links to files.
    let json = stdout
        .find(['{', '['])
        .map(|start| &stdout[start..])
        .ok_or_else(|| "El CLI no devolvió JSON.".to_string())?;
    match serde_json::from_str::<Envelope<I, S>>(json) {
        Ok(envelope) if envelope.schema == SCHEMA => Ok(envelope),
        Ok(envelope) => Err(schema_error(Some(envelope.schema).filter(|&s| s > 0))),
        // Not this shape: another schema's (a 1.x printed an array or its
        // own object), or JSON the types here can't read.
        Err(error) => match serde_json::from_str::<Value>(json) {
            Ok(value) => match value.get("schema").and_then(Value::as_u64) {
                Some(SCHEMA) => Err(format!("JSON inválido del CLI: {error}")),
                schema => Err(schema_error(schema)),
            },
            Err(_) => Err(format!("JSON inválido del CLI: {error}")),
        },
    }
}

/// One line of a `--json-lines` run as an event. A `start` of another
/// schema is an error, as in `parse_envelope`; an event a later CLI added
/// is `Event::Unknown`.
pub fn parse_event<I, S>(line: &str) -> Result<Event<I, S>, String>
where
    I: DeserializeOwned,
    S: DeserializeOwned + Default,
{
    let line = line.trim();
    if !line.starts_with('{') {
        return Err("El CLI escribió una línea que no es un evento.".into());
    }
    let event: Event<I, S> =
        serde_json::from_str(line).map_err(|e| format!("Evento inválido del CLI: {e}"))?;
    match &event {
        Event::Start(start) if start.schema != SCHEMA => {
            Err(schema_error(Some(start.schema).filter(|&s| s > 0)))
        }
        _ => Ok(event),
    }
}

/// The error for output of another schema than the app's (`None`: it
/// didn't say, as 1.x's `--json`).
fn schema_error(schema: Option<u64>) -> String {
    let found = match schema {
        Some(schema) => format!("es del esquema {schema}"),
        None => "no es del esquema 2".to_string(),
    };
    format!(
        "La salida del CLI de O2 Cloud {found} y la app lee el esquema {SCHEMA}: \
         hace falta la versión {MIN_VERSION} o una 2.x posterior. Actualízalo desde Ajustes."
    )
}

/// `null` as the type's default (an empty list), not an error.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A summary with the fields a test reads.
    #[derive(Debug, Default, Deserialize)]
    struct Counts {
        #[serde(default)]
        files: u64,
        #[serde(default)]
        uploaded: u64,
        #[serde(default)]
        failed: u64,
    }

    #[test]
    fn reads_an_envelope() {
        let stdout = r#"{"schema":2,"command":"ls","run":"3fa9c1d2","items":[{"kind":"folder","ids":[11],"name":"Fotos","path":"/Fotos","folderid":1,"files":3},{"kind":"file","ids":[1636579324],"name":"a.jpg","path":"/a.jpg","folderid":1,"size":40,"date":"2024-05-01T10:00:00Z","added":"2024-05-02T10:00:00Z"}],"summary":{"path":"/","folders":1,"files":1,"bytes":40,"total":1}}"#;
        let envelope: Envelope<Item> = parse_envelope(stdout).unwrap();
        assert_eq!(envelope.schema, 2);
        assert_eq!(envelope.command, "ls");
        assert_eq!(envelope.run.as_deref(), Some("3fa9c1d2"));
        assert_eq!(envelope.dry_run, None);
        assert!(envelope.error.is_none());
        let [folder, file] = &envelope.items[..] else {
            panic!("two items");
        };
        assert_eq!(folder.kind, Some(Kind::Folder));
        assert_eq!(folder.id(), Some(11));
        assert_eq!(file.kind, Some(Kind::File));
        assert_eq!(file.ids, vec![1636579324]);
        assert_eq!(file.folderid, Some(1));
        assert_eq!(file.size, Some(40));
        assert_eq!(file.added.as_deref(), Some("2024-05-02T10:00:00Z"));
        assert_eq!(file.action, None);
        assert_eq!(envelope.summary["path"], "/");
        // As the app reads it, through `into_result`.
        assert_eq!(envelope.into_result().unwrap().items.len(), 2);

        // Leading text is skipped; trailing whitespace is fine.
        let envelope: Envelope =
            parse_envelope("warning: x\n{\"schema\":2,\"command\":\"quota\",\"run\":null,\"items\":[],\"summary\":{}}\n")
                .unwrap();
        assert_eq!(envelope.run, None);
        assert!(envelope.items.is_empty());
    }

    #[test]
    fn keeps_the_items_of_a_run_that_failed_halfway() {
        // `upload-dir` with one file uploaded and one failed: exit 6, the
        // items, then the run's error.
        let stdout = r#"{"schema":2,"command":"upload-dir","run":"3fa9c1d2","dry_run":false,"items":[{"kind":"file","action":"uploaded","ids":[7],"name":"a.jpg","path":"/F/a.jpg","folderid":3,"local":"/tmp/F/a.jpg","rel":"a.jpg","size":5,"sha256":"ab"},{"kind":"file","action":"failed","ids":[],"name":"b.jpg","path":"/F/b.jpg","folderid":3,"local":"/tmp/F/b.jpg","rel":"b.jpg","size":6,"error":{"code":"server_error","message":"Upload failed (status 502)","retryable":true,"status":502,"sapi_code":null}}],"summary":{"files":2,"uploaded":1,"updated":0,"skipped":0,"conflict":0,"failed":1,"bytes":5},"error":{"code":"partial_failure","message":"1 of 2 files failed","retryable":true,"exit_code":6,"run":"3fa9c1d2","status":null,"sapi_code":null}}"#;
        let envelope: Envelope<Item, Counts> = parse_envelope(stdout).unwrap();
        assert_eq!(envelope.dry_run, Some(false));
        assert_eq!(envelope.items.len(), 2);
        assert_eq!(envelope.items[0].action, Some(Action::Uploaded));
        assert_eq!(envelope.items[0].rel.as_deref(), Some("a.jpg"));
        let failed = &envelope.items[1];
        assert_eq!(failed.action, Some(Action::Failed));
        assert!(failed.ids.is_empty());
        let item_error = failed.error.as_ref().unwrap();
        assert_eq!(item_error.code, "server_error");
        assert_eq!(item_error.status, Some(502));
        assert!(item_error.retryable);
        // An item's error has no exit code nor run.
        assert_eq!((item_error.exit_code, &item_error.run), (None, &None));
        assert_eq!(
            (
                envelope.summary.files,
                envelope.summary.uploaded,
                envelope.summary.failed
            ),
            (2, 1, 1)
        );
        let error = envelope.error.clone().unwrap();
        assert_eq!(
            error,
            CliError {
                code: "partial_failure".into(),
                message: "1 of 2 files failed".into(),
                retryable: true,
                exit_code: Some(6),
                run: Some("3fa9c1d2".into()),
                status: None,
                sapi_code: None,
            }
        );
        // For a caller that can't use half a run.
        assert_eq!(envelope.into_result().unwrap_err(), "1 of 2 files failed");
    }

    #[test]
    fn a_keychain_that_refuses_the_session_is_said_in_spanish() {
        // CLI 2.2.0's words (config.rs, load_auth_in), exit 1.
        let refused = CliError {
            code: "config".into(),
            message: "the session is kept in the system's keychain, but the keychain \
                      refused it. Unlock the keychain, or log in again (`o2cloud login`; \
                      with O2CLOUD_KEYCHAIN=0 the session is kept in auth.json instead)"
                .into(),
            exit_code: Some(1),
            ..Default::default()
        };
        assert!(refused.keychain_refused() && !refused.session_ended());
        assert!(refused.message_for_app().starts_with("El llavero del sistema"));
        assert!(unreadable_session(&refused.message_for_app()));
        // Another config error keeps the CLI's words.
        let other = CliError {
            code: "config".into(),
            message: "Configuration error: Invalid config.toml: expected value".into(),
            ..Default::default()
        };
        assert!(!other.keychain_refused() && !other.session_unreadable());
        assert_eq!(other.message_for_app(), other.message);
        assert!(!unreadable_session(&other.message_for_app()));
        assert!(!unreadable_session(SESSION_EXPIRED));
    }

    #[test]
    fn a_session_file_it_cant_read_is_no_logout() {
        // CLI 2.3.2: `status` says it as an error, not "not logged in"
        // (2.5.0's words, exit 1).
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2/status-session-damaged.json");
        let envelope: Envelope = parse_envelope(&std::fs::read_to_string(path).unwrap()).unwrap();
        let error = envelope.error.clone().unwrap();
        assert_eq!(error.exit_code, Some(1));
        assert!(error.session_unreadable() && !error.keychain_refused());
        let notes = crate::cli::ENDED_NOTES.with(std::cell::Cell::get);
        let said = envelope.into_result().unwrap_err();
        assert_ne!(said, SESSION_EXPIRED);
        assert!(
            said.starts_with("No se ha podido leer la sesión guardada en este equipo"),
            "{said}"
        );
        // The CLI's words below, on hover.
        assert!(said.ends_with("Failed to parse auth file: EOF while parsing a value at line 1 column 18"));
        assert!(unreadable_session(&said));
        // Not noted as ended.
        assert_eq!(crate::cli::ENDED_NOTES.with(std::cell::Cell::get), notes);
    }

    #[test]
    fn an_ended_session_is_the_apps_session_expired() {
        let stdout = r#"{"schema":2,"command":"ls","run":"aa","items":[],"summary":{},"error":{"code":"session_expired","message":"Session expired: log in again","retryable":false,"exit_code":4,"run":"aa","status":401,"sapi_code":null}}"#;
        let envelope: Envelope = parse_envelope(stdout).unwrap();
        let error = envelope.error.as_ref().unwrap();
        assert!(error.session_ended());
        assert_eq!(error.status, Some(401));
        assert_eq!(envelope.into_result().unwrap_err(), SESSION_EXPIRED);

        let cancelled = CliError {
            code: "cancelled".into(),
            message: "Cancelled".into(),
            exit_code: Some(130),
            ..Default::default()
        };
        assert!(cancelled.cancelled() && !cancelled.session_ended());
        assert_eq!(cancelled.message_for_app(), "Cancelled");
    }

    #[test]
    fn a_login_window_error_is_an_ended_session() {
        // The CLI's login window failing (`login_window`, exit 1) still means
        // the session is expired: the app treats it as ended and opens its own
        // login, rather than showing the CLI's window message.
        let login_window = CliError {
            code: "login_window".into(),
            message: "the login window can't open on this system (no display)".into(),
            exit_code: Some(1),
            ..Default::default()
        };
        assert!(login_window.ends_session());
        assert!(login_window.session_ended());
        assert_eq!(login_window.message_for_app(), SESSION_EXPIRED);
    }

    #[test]
    fn rejects_other_schemas() {
        let error = |stdout: &str| parse_envelope::<Value, Value>(stdout).unwrap_err();
        // 1.x's `--json`: a plain object, an array, an error alone.
        for stdout in [
            r#"{"logged_in":true,"phone":"+34600000000","session":"active"}"#,
            r#"[{"id":1,"name":"a.jpg"}]"#,
            r#"{"error":{"code":"not_found","message":"Not found","retryable":false,"exit_code":3}}"#,
        ] {
            let message = error(stdout);
            assert!(message.contains("no es del esquema 2"), "{message}");
            assert!(message.contains(MIN_VERSION), "{message}");
        }
        let message = error(r#"{"schema":1,"command":"ls","items":[],"summary":{}}"#);
        assert!(message.contains("es del esquema 1"), "{message}");
        let message = error(r#"{"schema":3,"command":"ls","items":[],"summary":{}}"#);
        assert!(message.contains("es del esquema 3"), "{message}");
        // Schema 1 that doesn't fit the envelope's types still says so.
        let message = error(r#"{"schema":1,"items":{"a":1}}"#);
        assert!(message.contains("es del esquema 1"), "{message}");
        // Schema 2 the types can't read, and no JSON at all.
        let message = error(r#"{"schema":2,"command":"ls","items":{"a":1},"summary":{}}"#);
        assert!(message.starts_with("JSON inválido del CLI"), "{message}");
        assert_eq!(error("Error: boom"), "El CLI no devolvió JSON.");
        assert!(error("{not json").starts_with("JSON inválido del CLI"));
    }

    #[test]
    fn tolerates_unknown_fields_kinds_and_actions() {
        let stdout = r#"{"schema":2,"command":"x","run":"r","new_header":1,"items":[{"kind":"album","action":"teleported","reason":"why_not","ids":null,"name":"a","extra":{"deep":[1,2]}}],"summary":{"files":1,"later":"yes"},"error":null}"#;
        let envelope: Envelope<Item, Counts> = parse_envelope(stdout).unwrap();
        let item = &envelope.items[0];
        assert_eq!(item.kind, Some(Kind::Other));
        assert_eq!(item.action, Some(Action::Other));
        assert_eq!(item.reason, Some(Reason::Other));
        assert!(item.ids.is_empty());
        assert_eq!(envelope.summary.files, 1);
        assert!(envelope.error.is_none());
    }

    #[test]
    fn a_command_extends_the_common_item() {
        // `ls`'s folders say how many files they hold; `trash list` has
        // `origin`: fields of their own, next to the common ones.
        #[derive(Debug, Deserialize)]
        struct Listed {
            #[serde(flatten)]
            item: Item,
            #[serde(default)]
            files: Option<u64>,
        }
        let stdout = r#"{"schema":2,"command":"ls","run":"r","items":[{"kind":"folder","ids":[11],"name":"Fotos","path":"/Fotos","folderid":1,"files":3},{"kind":"file","action":"skipped","reason":"same","ids":[5,6],"name":"big.iso","type":"file"}],"summary":{}}"#;
        let envelope: Envelope<Listed> = parse_envelope(stdout).unwrap();
        assert_eq!(envelope.items[0].item.kind, Some(Kind::Folder));
        assert_eq!(envelope.items[0].files, Some(3));
        let file = &envelope.items[1];
        assert_eq!(file.item.ids, vec![5, 6]);
        assert_eq!(file.item.reason, Some(Reason::Same));
        assert_eq!(file.item.media_type.as_deref(), Some("file"));
        assert_eq!(file.files, None);
    }

    #[test]
    fn reads_every_event() {
        type Line = Event<Item, Counts>;
        let event = |line: &str| parse_event::<Item, Counts>(line).unwrap();

        let Line::Start(start) = event(
            r#"{"event":"start","schema":2,"command":"upload-dir","run":"3fa9c1d2","dry_run":false,"files":120,"bytes":5242880}"#,
        ) else {
            panic!("start");
        };
        assert_eq!(start.command, "upload-dir");
        assert_eq!((start.files, start.bytes), (Some(120), Some(5242880)));
        assert_eq!(start.dry_run, Some(false));
        // `upload-zip` doesn't know its totals at first.
        let Line::Start(start) = event(
            r#"{"event":"start","schema":2,"command":"upload-zip","run":"r","files":null,"bytes":null}"#,
        ) else {
            panic!("start");
        };
        assert_eq!((start.files, start.bytes), (None, None));

        let Line::Progress(progress) =
            event(r#"{"event":"progress","rel":"fotos/a.jpg","bytes":1048576,"size":4194304}"#)
        else {
            panic!("progress");
        };
        assert_eq!(progress.rel.as_deref(), Some("fotos/a.jpg"));
        assert_eq!((progress.bytes, progress.size), (1048576, 4194304));
        let Line::Progress(progress) =
            event(r#"{"event":"progress","local":"/tmp/a.jpg","bytes":1,"size":2}"#)
        else {
            panic!("progress");
        };
        assert_eq!(progress.local.as_deref(), Some("/tmp/a.jpg"));

        let Line::Item(item) = event(
            r#"{"event":"item","kind":"file","action":"uploaded","ids":[1636579324],"name":"a.jpg","local":"/tmp/a.jpg","size":4,"sha256":"ab"}"#,
        ) else {
            panic!("item");
        };
        assert_eq!(item.action, Some(Action::Uploaded));
        assert_eq!(item.id(), Some(1636579324));

        let Line::Retry(retry) = event(
            r#"{"event":"retry","reason":"busy","attempt":1,"wait_ms":1200,"status":503,"sapi_code":null}"#,
        ) else {
            panic!("retry");
        };
        assert_eq!(
            retry,
            RetryEvent {
                reason: "busy".into(),
                attempt: 1,
                wait_ms: Some(1200),
                status: Some(503),
                sapi_code: None,
                name: None,
            }
        );

        let Line::Waiting(waiting) = event(
            r#"{"event":"waiting","name":"a.jpg","reason":"validating","sapi_code":"MED-1017","patience_s":null}"#,
        ) else {
            panic!("waiting");
        };
        assert_eq!(waiting.reason, "validating");
        assert_eq!(waiting.sapi_code.as_deref(), Some("MED-1017"));
        assert_eq!(waiting.patience_s, None);
        let Line::Waiting(waiting) = event(
            r#"{"event":"waiting","name":"big.bin.003","patience_s":1080,"reason":"unanswered"}"#,
        ) else {
            panic!("waiting");
        };
        assert_eq!(waiting.patience_s, Some(1080));

        let Line::Phase(phase) =
            event(r#"{"event":"phase","phase":"zipping","files":3,"bytes":30}"#)
        else {
            panic!("phase");
        };
        assert_eq!((phase.phase.as_str(), phase.files), ("zipping", Some(3)));
        let Line::Phase(phase) =
            event(r#"{"event":"phase","phase":"zipped","local":"/tmp/F.zip","size":31}"#)
        else {
            panic!("phase");
        };
        assert_eq!(phase.local.as_deref(), Some("/tmp/F.zip"));

        let Line::End(end) = event(
            r#"{"event":"end","summary":{"files":2,"uploaded":1,"failed":1},"error":{"code":"partial_failure","message":"1 failed","retryable":true,"exit_code":6,"run":"r","status":null,"sapi_code":null}}"#,
        ) else {
            panic!("end");
        };
        assert_eq!(end.summary.uploaded, 1);
        assert_eq!(end.error.unwrap().exit_code, Some(6));
        // A run that failed before starting, or was cancelled, ends too.
        let Line::End(end) = event(
            r#"{"event":"end","summary":{},"error":{"code":"cancelled","message":"Cancelled","retryable":false,"exit_code":130,"run":null,"status":null,"sapi_code":null}}"#,
        ) else {
            panic!("end");
        };
        assert!(end.error.unwrap().cancelled());
        let Line::End(end) = event(r#"{"event":"end","summary":{"files":0}}"#) else {
            panic!("end");
        };
        assert!(end.error.is_none());
    }

    #[test]
    fn tolerates_unknown_events_and_fields() {
        let event = |line: &str| parse_event::<Item, Value>(line);
        assert!(matches!(
            event(r#"{"event":"heartbeat","at":"2026-12-07T10:00:00Z"}"#),
            Ok(Event::Unknown)
        ));
        let Ok(Event::Progress(progress)) =
            event(r#"{"bytes":5,"event":"progress","eta_ms":10,"rel":"a","size":9}"#)
        else {
            panic!("progress");
        };
        assert_eq!(progress.bytes, 5);
        // The item as plain JSON, without the tag.
        let Ok(Event::Item(item)) =
            parse_event::<Value, Value>(r#"{"event":"item","kind":"file","ids":[1]}"#)
        else {
            panic!("item");
        };
        assert_eq!(item["ids"][0], 1);
        // Not an event at all, or not this schema's.
        assert!(event("→ Uploading a.jpg").is_err());
        assert!(event(r#"{"kind":"file"}"#).is_err());
        let message = event(r#"{"event":"start","schema":1,"command":"upload"}"#).unwrap_err();
        assert!(message.contains("es del esquema 1"), "{message}");
    }

    /// Every fixture the CLI wrote, 2.2.0 to 2.5.0 (tests/fixtures/cli2,
    /// MANIFEST.md there): the common types read each `--json` output and
    /// each `--json-lines` line, whatever the command.
    #[test]
    fn reads_every_fixture() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli2");
        let mut read = 0;
        for dir in [root.clone(), root.join("transfers")] {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries {
                let path = entry.unwrap().path();
                let name = path.display().to_string();
                let extension = path.extension().and_then(|e| e.to_str());
                if !matches!(extension, Some("json" | "jsonl")) {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                match extension {
                    Some("json") => {
                        let envelope = parse_envelope::<Item, Value>(&text)
                            .unwrap_or_else(|e| panic!("{name}: {e}"));
                        assert!(!envelope.command.is_empty(), "{name}");
                    }
                    Some("jsonl") => {
                        let events: Vec<Event<Item, Value>> = text
                            .lines()
                            .map(|l| parse_event(l).unwrap_or_else(|e| panic!("{name}: {e}: {l}")))
                            .collect();
                        assert!(
                            matches!(events.last(), Some(Event::End(_))),
                            "{name}: `end` is always last"
                        );
                        assert!(
                            !events.iter().any(|e| matches!(e, Event::Unknown)),
                            "{name}: an event the app doesn't know"
                        );
                    }
                    _ => continue,
                }
                read += 1;
            }
        }
        assert!(read >= 90, "only {read} fixtures read");
    }

    fn fixture(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    #[test]
    fn reads_the_cli_errors() {
        let error = |name: &str| {
            parse_envelope::<Item, Value>(&fixture(name))
                .unwrap()
                .error
                .unwrap()
        };
        let expired = error("error-session-expired.json");
        assert!(expired.session_ended());
        assert_eq!(expired.exit_code, Some(4));
        assert_eq!(expired.message_for_app(), SESSION_EXPIRED);
        // A mistake in the command line: no run yet.
        let invalid = error("error-invalid-args.json");
        assert_eq!(invalid.code, "invalid");
        assert_eq!((invalid.exit_code, invalid.run), (Some(2), None));
        let server = error("error-server.json");
        assert_eq!((server.code.as_str(), server.retryable), ("server_error", true));
        assert_eq!((server.status, server.exit_code), (Some(503), Some(7)));
        assert!(!server.session_ended());
        assert!(server.message_for_app().contains("503"));
        assert_eq!(error("error-not-found.json").exit_code, Some(3));
    }

    #[test]
    fn reads_capabilities() {
        let stdout = r#"{"schema":2,"command":"capabilities","run":null,"items":[],"summary":{"version":"2.2.0","schema":2,"formats":["human","json","jsonl"],"commands":["login","ls","trash","trash list","trash empty","labels rename"],"features":["streaming","cancel","item_errors","retry_events","dry_run","login_session","profiles","local_mirror","login_app","login_web","keychain"]}}"#;
        let caps = parse_envelope::<Value, Capabilities>(stdout)
            .unwrap()
            .into_result()
            .unwrap()
            .summary;
        assert_eq!(caps.version, "2.2.0");
        assert_eq!(caps.schema, 2);
        assert!(caps.has_feature("login_web"));
        assert!(caps.has_feature("login_app"));
        assert!(!caps.has_feature("teleport"));
        assert!(caps.has_command("trash empty"));
        assert!(!caps.has_command("fix-jpeg"));
    }
}
