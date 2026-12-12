//! «Mover por partes». O2 refuses to move a folder with too many items at
//! once (`FOL-1036`; `quota` says `folder_move_items: 1000`): on 2026-12-07
//! a folder with 1,160 files of its own failed, one with 1,034 files in
//! subfolders moved. Such a folder (S) is moved by a job of the queue,
//! without asking: a folder of its name (T) is made in the destination (D),
//! S's subfolders go into T one by one (each the same way if it is too big
//! as well), then its files, a couple at a time. Once a fresh listing finds
//! S empty, S goes to the trash and is deleted for good from it, so that it
//! takes no room among the account's 10,000 folders (O2 counts the trashed
//! ones).
//!
//! The job can stop anywhere (a pause, the app closing, the session
//! ending, «Reintentar» after a failure) and carries on: each run lists S
//! and T again and moves what is still in S (a file keeps its ID, so one
//! already in T is done). What O2 can't tell again is kept in the job
//! (`MoveState`, in queue.json): the folders it made (a folder of that name
//! in D that it didn't make stops it before anything moves) and the ones it
//! sent to the trash. Only those are deleted for good, and `rm` without
//! `-r` refuses a folder that isn't empty. A file whose name T already has
//! stays in S and is reported, never overwritten.

use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use std::task::Poll;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::cli::{self, SESSION_EXPIRED};
use crate::cli_schema::{Action, CliError, Envelope, Item, Kind};
use crate::commands::{AppState, cli_error_text, explain_folder_limit, explain_organize_error};
use crate::queue::{Job, JobSpec, Outcome};
use crate::target;
use crate::transfer;
use crate::types::TransferProgress;

/// O2's code for a folder move (or delete) with too many items.
pub const TOO_MANY_ITEMS: &str = "FOL-1036";

/// The CLI's code for a run that did part of what it was asked: for `rm`, a
/// folder that went to the trash only in part (CLI 2.4.0).
const PARTLY_DONE: &str = "partial_failure";

/// Files moved at once. The app has moved a selection's files 3 at a time
/// (`PARALLEL_DELETES`) since 0.5.0 without O2 minding; 2 leaves room for
/// the uploads and downloads going on meanwhile.
pub const PARALLEL_MOVES: usize = 2;

/// Times a folder is listed (and what it has moved) before giving up on
/// emptying it: O2's listings may lag behind the moves, or files may come.
const MAX_ROUNDS: usize = 5;

/// The wait before listing again a folder whose listing only had what was
/// moved already (O2 lists a change after 10–60 s).
const SETTLE: Duration = Duration::from_secs(15);

/// How often the uploads into a folder about to be emptied are looked at.
const UPLOADS_RECHECK: Duration = Duration::from_secs(20);

/// After those uploads, the time O2 may take to list what they sent: a
/// folder isn't removed for empty on a listing from before that.
pub(crate) const AFTER_UPLOADS: Duration = Duration::from_secs(60);

/// How often the count of what was moved is saved (the folders made and
/// trashed are saved at once).
const SAVE_EVERY: Duration = Duration::from_secs(5);

/// Whether O2 refused a folder move because the folder has too many items.
pub fn too_many_items(error: &CliError) -> bool {
    error.sapi_code.as_deref() == Some(TOO_MANY_ITEMS)
}

/// What a move in parts has done that O2 can't tell again, kept in its job
/// (queue.json) for the next run.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MoveState {
    /// The folders it made: one for S, and one for each subfolder too big
    /// to move whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub made: Vec<MadeFolder>,
    /// The folder whose copy was being made when the job stopped: a copy
    /// found there, empty, is the one it made without learning its ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub making: Option<u64>,
    /// Folders it emptied and sent to the trash, still to delete for good.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trashed: Vec<u64>,
    /// Folders it emptied and removed: done with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<u64>,
    /// Items moved so far (files, and subfolders moved whole).
    #[serde(default)]
    pub done: u64,
}

/// A folder the job made in the destination for one it moves in parts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MadeFolder {
    /// The folder moved in parts.
    pub from: u64,
    /// Its copy, and the copy's path.
    pub to: u64,
    pub path: String,
}

/// The move a job does: S (`id`, `name`, `path` when the move was asked
/// for) into D (`to_id`, `None` for the root, at `to_path`).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub to_id: Option<u64>,
    pub to_path: String,
}

impl Plan {
    pub fn of(spec: &JobSpec) -> Option<Self> {
        match spec {
            JobSpec::MoveFolder {
                id,
                name,
                path,
                to_id,
                to_path,
            } => Some(Self {
                id: *id,
                name: name.clone(),
                path: path.clone(),
                to_id: *to_id,
                to_path: to_path.clone(),
            }),
            _ => None,
        }
    }

    /// D, as the user knows it.
    fn dest_name(&self) -> String {
        match last_segment(&self.to_path) {
            "" => crate::service::of_work().name().to_string(),
            name => name.to_string(),
        }
    }
}

/// What the move needs from the CLI and the app: the queue's job runs it
/// with the CLI (`CliOps`), the tests with a fake O2.
pub trait MoveOps: Sync {
    /// Run `o2cloud <args>` (they have `--json`) and read its envelope. An
    /// error here is a run with nothing to read, or `SESSION_EXPIRED`.
    fn run(
        &self,
        args: Vec<String>,
    ) -> impl Future<Output = Result<Envelope<Item, Value>, String>> + Send;
    /// Keep the state with the job.
    fn save(&self, state: &MoveState);
    /// Tell the job's row how it goes: what was moved of how much, and a
    /// note while it waits (none: the usual line).
    fn progress(&self, done: u64, total: u64, note: Option<&str>);
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send;
    /// Whether an upload of the queue still goes into the folder `id` (at
    /// `path`) or into one in it.
    fn uploads_pending_into(&self, id: u64, path: &str) -> bool;
    /// How long ago an upload of the queue into that folder, or into one in
    /// it, last stopped (done or not), as far as is known.
    fn upload_ended_into(&self, id: u64, path: &str) -> Option<Duration>;
}

/// Why a move in parts stopped before the end.
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// The O2 session ended: the job waits for a login and carries on.
    Session,
    /// It failed: the job lands in «Necesita tu atención», with this
    /// message; «Reintentar» carries on.
    Failed(String),
}

/// How a move in parts ended: all of S moved and S removed (`ok`), or with
/// things left in S (named in `message`).
#[derive(Debug)]
pub struct Finished {
    pub ok: bool,
    pub message: String,
    pub detail: MoveDetail,
}

/// For the frontend, once the job is over: where S went, for the sidebar's
/// pins, and the folders made for it and its subfolders (new IDs).
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct MoveDetail {
    pub from_id: u64,
    pub from_path: String,
    pub to_id: Option<u64>,
    pub to_path: Option<String>,
    pub made: Vec<MadeFolder>,
    pub moved: u64,
    /// S is gone: everything moved.
    pub removed: bool,
}

/// A failed CLI run, as the move tells them apart.
enum Failure {
    Session,
    /// The CLI's error, after `retries` attempts more.
    Cli {
        error: CliError,
        retries: usize,
    },
    /// A run with nothing to read (the CLI didn't start, or its output
    /// isn't what the app reads).
    Plain(String),
}

impl Failure {
    fn code(&self) -> &str {
        match self {
            Failure::Cli { error, .. } => &error.code,
            _ => "",
        }
    }

    /// What the user reads: in Spanish when the app knows the error, the
    /// CLI's words below; and how many times it failed.
    fn text(&self) -> String {
        match self {
            Failure::Session => SESSION_EXPIRED.into(),
            Failure::Cli { error, retries } => {
                transfer::gave_up(explain_organize_error(&cli_error_text(error)), *retries)
            }
            Failure::Plain(text) => text.clone(),
        }
    }

    /// Stop with it: `context` first, the error below.
    fn stop(self, context: &str) -> Stop {
        match self {
            Failure::Session => Stop::Session,
            other if context.is_empty() => Stop::Failed(other.text()),
            other => Stop::Failed(format!("{context}\n{}", other.text())),
        }
    }
}

/// What stays in S, to tell the user.
#[derive(Debug, Clone, PartialEq)]
enum Problem {
    /// T has something of that name already (its path from S's parent).
    Taken(String),
    /// Moving it failed, and why.
    Failed(String, String),
}

/// A file or folder of a listing.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: u64,
    name: String,
}

/// What `ls folder:<id> --json` says of a folder: its path, and its folders and
/// files (a file stored in parts as its parts, each moved on its own).
#[derive(Debug, Default)]
struct Listing {
    path: Option<String>,
    folders: Vec<Entry>,
    files: Vec<Entry>,
}

impl Listing {
    fn of(envelope: Envelope<Item, Value>) -> Self {
        let path = envelope
            .summary
            .get("path")
            .and_then(Value::as_str)
            .map(str::to_string);
        let mut listing = Self {
            path,
            ..Self::default()
        };
        for item in envelope.items {
            let Some(id) = item.id() else { continue };
            let entry = Entry {
                id,
                name: item.name.unwrap_or_default(),
            };
            match item.kind {
                Some(Kind::Folder) => listing.folders.push(entry),
                Some(Kind::File) => listing.files.push(entry),
                _ => {}
            }
        }
        listing
    }

    fn len(&self) -> usize {
        self.folders.len() + self.files.len()
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A folder by its ID (`None`: the root) and path.
#[derive(Debug, Clone)]
struct Place {
    id: Option<u64>,
    path: String,
}

enum Removal {
    Done,
    /// `rm` found something in it: O2's listing was behind.
    NotEmpty,
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| arg.to_string()).collect()
}

/// `ls` of a folder by its ID: only that folder's own files (no listing
/// of the whole account), as the CLI's `mv` looks for a name taken. By its
/// typed ID, as every target here (`crate::target`): a folder gone isn't
/// taken for a folder or file named like its number.
fn ls(id: u64) -> Vec<String> {
    args(&["ls", &target::folder(id), "--folder-only", "--json"])
}

/// `mv` of the folder `id` into the folder `to`.
fn mv_folder(id: u64, to: u64) -> Vec<String> {
    args(&["mv", &target::folder(id), &target::folder(to), "--json"])
}

/// `mv` of the file `id` into the folder `to`: a file and a folder can have
/// the same ID, and a plain number is the folder's.
fn mv_file(id: u64, to: u64) -> Vec<String> {
    args(&["mv", &target::file(id), &target::folder(to), "--json"])
}

pub(crate) fn last_segment(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn join_path(parent: &str, name: &str) -> String {
    crate::commands::join_path(parent, name)
}

/// «1.160»: thousands with a dot, as Spanish writes them.
pub(crate) fn thousands(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

/// «1 elemento», «12 elementos».
fn count_of(count: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        thousands(count as u64),
        if count == 1 { one } else { many }
    )
}

/// Run futures side by side on this task, until all have ended.
async fn join_all<F: Future<Output = ()>>(futures: impl IntoIterator<Item = F>) {
    let mut futures: Vec<Option<Pin<Box<F>>>> =
        futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for slot in futures.iter_mut() {
            if let Some(future) = slot {
                if future.as_mut().poll(cx).is_ready() {
                    *slot = None;
                } else {
                    pending = true;
                }
            }
        }
        if pending {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
}

/// Move `plan`'s folder in parts, carrying on from `state`.
pub async fn move_in_parts<O: MoveOps>(
    ops: &O,
    plan: &Plan,
    state: MoveState,
) -> Result<Finished, Stop> {
    let mover = Mover {
        ops,
        plan,
        state: Mutex::new(state),
        counts: Mutex::new(Counts::default()),
        problems: Mutex::new(Vec::new()),
    };
    mover.tell(None);
    // Emptied and sent to the trash when the job stopped: deleted for good
    // first (only those).
    for id in mover.state().trashed {
        mover.purge(id, &plan.name).await?;
    }
    let source = Entry {
        id: plan.id,
        name: plan.name.clone(),
    };
    let dest = Place {
        id: plan.to_id,
        path: plan.to_path.clone(),
    };
    let result = mover.folder(source, plan.path.clone(), dest, true).await;
    // Also when it stopped: the count of what was moved is saved now and
    // then only.
    mover.save();
    let removed = result?;
    mover.tell(None);
    Ok(mover.finished(removed))
}

#[derive(Default)]
struct Counts {
    /// Items listed and not dealt with yet.
    left: u64,
    /// When the state was last saved.
    saved: Option<Instant>,
}

struct Mover<'a, O: MoveOps> {
    ops: &'a O,
    plan: &'a Plan,
    state: Mutex<MoveState>,
    counts: Mutex<Counts>,
    problems: Mutex<Vec<Problem>>,
}

impl<O: MoveOps> Mover<'_, O> {
    fn state(&self) -> MoveState {
        self.state.lock().unwrap().clone()
    }

    fn update(&self, change: impl FnOnce(&mut MoveState)) {
        change(&mut self.state.lock().unwrap());
    }

    fn save(&self) {
        let state = self.state();
        self.counts.lock().unwrap().saved = Some(Instant::now());
        self.ops.save(&state);
    }

    /// Save the count of what was moved, every `SAVE_EVERY` at most.
    fn save_now_and_then(&self) {
        let due = self
            .counts
            .lock()
            .unwrap()
            .saved
            .is_none_or(|at| at.elapsed() >= SAVE_EVERY);
        if due {
            self.save();
        }
    }

    fn problem_count(&self) -> usize {
        self.problems.lock().unwrap().len()
    }

    /// Something stays in S: it isn't waited for any more.
    fn problem(&self, problem: Problem) {
        self.problems.lock().unwrap().push(problem);
        self.dealt_with();
    }

    fn add_left(&self, count: usize) {
        self.counts.lock().unwrap().left += count as u64;
    }

    /// An item listed is dealt with (moved, there already, or a problem).
    fn dealt_with(&self) {
        let mut counts = self.counts.lock().unwrap();
        counts.left = counts.left.saturating_sub(1);
    }

    fn tell(&self, note: Option<&str>) {
        let done = self.state.lock().unwrap().done;
        let left = self.counts.lock().unwrap().left;
        let problems = self.problem_count() as u64;
        self.ops.progress(done, done + left + problems, note);
    }

    /// A path for the user: from S's parent («Viaje/2019/a.jpg»).
    fn rel(&self, path: &str) -> String {
        let parent = self
            .plan
            .path
            .trim_end_matches('/')
            .strip_suffix(last_segment(&self.plan.path))
            .unwrap_or("/");
        path.strip_prefix(parent)
            .unwrap_or(path)
            .trim_start_matches('/')
            .to_string()
    }

    /// Run the CLI, trying again what may pass as transfers do (the CLI
    /// says it may, or O2's front gave up waiting: 408) with their waits.
    /// A move that O2 did despite the error is found done the next time
    /// (`skipped`), so trying again is safe. Not a `partial_failure`: only an
    /// `rm` that took some of a folder to the trash says it (CLI 2.4.0), and
    /// that is told, not done again.
    async fn run(&self, args: Vec<String>) -> Result<Envelope<Item, Value>, Failure> {
        let mut retries = 0;
        loop {
            let failure = match self.ops.run(args.clone()).await {
                Err(text) if text == SESSION_EXPIRED => Failure::Session,
                Err(text) => Failure::Plain(text),
                Ok(envelope) => match envelope.error.clone() {
                    None => return Ok(envelope),
                    Some(error) if error.session_ended() => Failure::Session,
                    Some(error) => Failure::Cli { error, retries },
                },
            };
            let delay = match &failure {
                Failure::Cli { error, .. }
                    if transfer::worth_retrying(error) && error.code != PARTLY_DONE =>
                {
                    transfer::RETRY_DELAYS.get(retries).copied()
                }
                _ => None,
            };
            let Some(delay) = delay else {
                return Err(failure);
            };
            retries += 1;
            self.tell(Some(&transfer::retry_notice(
                &failure.text(),
                delay,
                retries,
            )));
            self.ops.sleep(delay).await;
            self.tell(None);
        }
    }

    /// Move the folder `source` (at `path`) into `dest`, in parts: the
    /// folder this job made for it there, or a new one. Whether `source`
    /// ended empty and removed; if not, what stays in it is a problem.
    fn folder<'s>(
        &'s self,
        source: Entry,
        path: String,
        dest: Place,
        top: bool,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Stop>> + Send + 's>> {
        Box::pin(async move {
            if self.state().removed.contains(&source.id) {
                return Ok(true);
            }
            let Some(target) = self.target(&source, &path, &dest, top).await? else {
                return Ok(false);
            };
            let mut rounds = 0;
            loop {
                rounds += 1;
                if rounds > MAX_ROUNDS {
                    return Err(Stop::Failed(format!(
                        "No se ha podido vaciar «{}»: al volver a mirarla sigue teniendo cosas. \
                         Lo movido está en «{}»; «Reintentar» sigue con lo que quede.",
                        self.rel(&path),
                        target.path
                    )));
                }
                self.wait_for_uploads(source.id, &path).await;
                let listed = match self.run(ls(source.id)).await {
                    Ok(envelope) => Listing::of(envelope),
                    Err(failure) if failure.code() == "not_found" => {
                        return self.vanished(&path, &target, top);
                    }
                    Err(failure) => return Err(failure.stop("")),
                };
                if listed.is_empty() {
                    // Empty as O2 lists it, which may be without what an
                    // upload has just sent, or sends now: once those are
                    // waited for, it is listed again (not a round more:
                    // nothing was found in it).
                    if self.uploads_unlisted(source.id, &path).await {
                        rounds -= 1;
                        continue;
                    }
                    // Verified empty by this fresh listing: it goes.
                    match self.remove(&source, &path).await? {
                        Removal::Done => return Ok(true),
                        Removal::NotEmpty => {
                            self.ops.sleep(SETTLE).await;
                            continue;
                        }
                    }
                }
                let Some(target_id) = target.id else {
                    return Err(Stop::Failed("La carpeta de destino no tiene ID.".into()));
                };
                let there = match self.run(ls(target_id)).await {
                    Ok(envelope) => Listing::of(envelope),
                    Err(failure) if failure.code() == "not_found" => {
                        return Err(Stop::Failed(format!(
                            "La carpeta «{}» ya no está (¿se ha borrado o movido?): lo que quedaba \
                             en «{}» sigue allí.",
                            target.path,
                            self.rel(&path)
                        )));
                    }
                    Err(failure) => return Err(failure.stop("")),
                };
                self.add_left(listed.len());
                self.tell(None);
                let problems = self.problem_count();
                let done = self.state().done;
                for sub in &listed.folders {
                    self.subfolder(sub, &path, &target, &there).await?;
                }
                self.files(&listed.files, &path, target_id, &there).await?;
                self.save();
                if self.problem_count() > problems {
                    return Ok(false);
                }
                // Only what was moved already: O2's listing is behind.
                if self.state().done == done {
                    self.ops.sleep(SETTLE).await;
                }
            }
        })
    }

    /// The folder this job made for `source` in `dest`, or a new one. None
    /// (a problem) for a subfolder whose name `dest` has already; for S,
    /// that stops the job before anything moves.
    async fn target(
        &self,
        source: &Entry,
        path: &str,
        dest: &Place,
        top: bool,
    ) -> Result<Option<Place>, Stop> {
        if let Some(made) = self.state().made.iter().find(|m| m.from == source.id) {
            return Ok(Some(Place {
                id: Some(made.to),
                path: made.path.clone(),
            }));
        }
        let resumed = self.state().making == Some(source.id);
        // Where the destination is now (by its ID): it may have been
        // renamed or moved since, and `mkdir -p` makes what isn't there.
        let dest_path = match dest.id {
            None => "/".to_string(),
            Some(id) => match self.run(ls(id)).await {
                Ok(envelope) => Listing::of(envelope)
                    .path
                    .unwrap_or_else(|| dest.path.clone()),
                Err(failure) if failure.code() == "not_found" => {
                    return Err(Stop::Failed(format!(
                        "La carpeta de destino «{}» ya no está (¿se ha borrado o movido?): \
                         «{}» no se ha movido.",
                        dest.path,
                        self.rel(path)
                    )));
                }
                Err(failure) => return Err(failure.stop("")),
            },
        };
        self.update(|state| state.making = Some(source.id));
        self.save();
        let new_path = join_path(&dest_path, &source.name);
        let made = match self.run(args(&["mkdir", "-p", "--json", &new_path])).await {
            Ok(envelope) => envelope.items.last().cloned(),
            Err(Failure::Session) => return Err(Stop::Session),
            Err(failure) => {
                return Err(Stop::Failed(explain_folder_limit(&format!(
                    "No se ha podido crear «{new_path}» para mover «{}» por partes.\n{}",
                    self.rel(path),
                    failure.text()
                ))));
            }
        };
        let Some((made, id)) = made.and_then(|item| item.id().map(|id| (item, id))) else {
            return Err(Stop::Failed(format!(
                "No se ha podido crear «{new_path}»: el CLI no devolvió su ID."
            )));
        };
        if dest.id.is_some() && made.folderid != dest.id {
            return Err(Stop::Failed(format!(
                "«{new_path}» no ha quedado dentro de la carpeta de destino: «{}» no se ha movido.",
                self.rel(path)
            )));
        }
        if made.action == Some(Action::Exists) {
            // Only one this job made and never learned of (it stopped
            // while making it), empty, is its own.
            let ours = resumed
                && match self.run(ls(id)).await {
                    Ok(envelope) => Listing::of(envelope).is_empty(),
                    Err(Failure::Session) => return Err(Stop::Session),
                    Err(_) => false,
                };
            if !ours {
                self.update(|state| state.making = None);
                self.save();
                let dest_name = match last_segment(&dest_path) {
                    "" => crate::service::of_work().name(),
                    name => name,
                };
                if top {
                    return Err(Stop::Failed(format!(
                        "Ya hay otra carpeta «{}» en «{dest_name}»: no se ha movido nada. Cambia \
                         el nombre de una de las dos y pulsa «Reintentar».",
                        source.name
                    )));
                }
                self.problem(Problem::Taken(self.rel(path)));
                return Ok(None);
            }
        }
        let made_path = made.path.clone().unwrap_or(new_path);
        self.update(|state| {
            state.making = None;
            state.made.push(MadeFolder {
                from: source.id,
                to: id,
                path: made_path.clone(),
            });
        });
        self.save();
        Ok(Some(Place {
            id: Some(id),
            path: made_path,
        }))
    }

    /// The folder being moved isn't there any more.
    fn vanished(&self, path: &str, target: &Place, top: bool) -> Result<bool, Stop> {
        if !top {
            // Someone else moved or deleted it: nothing of it to move.
            return Ok(true);
        }
        Err(Stop::Failed(format!(
            "No se encuentra «{}» (¿se ha borrado o movido?). Lo que ya se había movido está \
             en «{}».",
            self.rel(path),
            target.path
        )))
    }

    /// Wait for the uploads into the folder that are still to run: they
    /// would land in a folder about to go. Then a while, for O2 to list
    /// what they sent.
    async fn wait_for_uploads(&self, id: u64, path: &str) {
        let note = format!(
            "Esperando a que acaben las subidas a «{}»…",
            last_segment(path)
        );
        let mut waited = false;
        while self.ops.uploads_pending_into(id, path) {
            waited = true;
            self.tell(Some(&note));
            self.ops.sleep(UPLOADS_RECHECK).await;
        }
        if waited {
            self.ops.sleep(AFTER_UPLOADS).await;
            self.tell(None);
        }
    }

    /// Whether a listing of the folder taken just now may lack what an
    /// upload sent: one into it is still to run (`wait_for_uploads` waits
    /// for it before the next listing), or one stopped less than
    /// `AFTER_UPLOADS` ago, and the rest of that time is waited here. A
    /// folder such a listing finds empty isn't removed for it: what is
    /// deleted for good with it can't be brought back.
    async fn uploads_unlisted(&self, id: u64, path: &str) -> bool {
        if self.ops.uploads_pending_into(id, path) {
            return true;
        }
        let ended = self.ops.upload_ended_into(id, path);
        let Some(left) = ended
            .and_then(|ago| AFTER_UPLOADS.checked_sub(ago))
            .filter(|left| !left.is_zero())
        else {
            return false;
        };
        self.tell(Some(&format!(
            "Esperando por si O2 aún no lista lo último subido a «{}»…",
            last_segment(path)
        )));
        self.ops.sleep(left).await;
        self.tell(None);
        true
    }

    /// A subfolder of the folder at `parent`: into `target` whole, or in
    /// parts if O2 won't (or if this job began it in parts).
    async fn subfolder(
        &self,
        sub: &Entry,
        parent: &str,
        target: &Place,
        there: &Listing,
    ) -> Result<(), Stop> {
        let path = join_path(parent, &sub.name);
        if self.state().made.iter().any(|m| m.from == sub.id) {
            self.dealt_with();
            return self
                .folder(sub.clone(), path, target.clone(), false)
                .await
                .map(|_| ());
        }
        if there.folders.iter().any(|f| f.id == sub.id) {
            // Moved already: the listing was behind.
            self.dealt_with();
            return Ok(());
        }
        if there.folders.iter().any(|f| f.name == sub.name) {
            self.problem(Problem::Taken(self.rel(&path)));
            return Ok(());
        }
        let Some(target_id) = target.id else {
            return Err(Stop::Failed("La carpeta de destino no tiene ID.".into()));
        };
        match self.run(mv_folder(sub.id, target_id)).await {
            Ok(envelope) => self.moved(&envelope),
            Err(Failure::Cli { error, .. }) if too_many_items(&error) => {
                self.dealt_with();
                self.folder(sub.clone(), path, target.clone(), false)
                    .await?;
            }
            Err(failure) => self.item_failed(failure, &path)?,
        }
        self.tell(None);
        Ok(())
    }

    /// The files of the folder at `parent` into `target`, `PARALLEL_MOVES`
    /// at a time. One whose name `target` has already stays.
    async fn files(
        &self,
        files: &[Entry],
        parent: &str,
        target: u64,
        there: &Listing,
    ) -> Result<(), Stop> {
        let ids: HashSet<u64> = there.files.iter().map(|f| f.id).collect();
        let names: HashSet<&str> = there.files.iter().map(|f| f.name.as_str()).collect();
        let mut todo = VecDeque::new();
        for file in files {
            if ids.contains(&file.id) {
                self.dealt_with();
            } else if names.contains(file.name.as_str()) {
                self.problem(Problem::Taken(self.rel(&join_path(parent, &file.name))));
            } else {
                todo.push_back(file.clone());
            }
        }
        let todo = Mutex::new(todo);
        let stop: Mutex<Option<Stop>> = Mutex::new(None);
        join_all((0..PARALLEL_MOVES).map(|_| self.file_worker(&todo, &stop, target, parent))).await;
        match stop.into_inner().unwrap() {
            Some(stop) => Err(stop),
            None => Ok(()),
        }
    }

    async fn file_worker(
        &self,
        todo: &Mutex<VecDeque<Entry>>,
        stop: &Mutex<Option<Stop>>,
        target: u64,
        parent: &str,
    ) {
        loop {
            if stop.lock().unwrap().is_some() {
                return;
            }
            let next = todo.lock().unwrap().pop_front();
            let Some(file) = next else { return };
            let result = match self.run(mv_file(file.id, target)).await {
                Ok(envelope) => {
                    self.moved(&envelope);
                    Ok(())
                }
                Err(failure) => self.item_failed(failure, &join_path(parent, &file.name)),
            };
            if let Err(error) = result {
                stop.lock().unwrap().get_or_insert(error);
                return;
            }
            self.tell(None);
        }
    }

    /// `mv` did it (`moved`), or found it there already (`skipped`).
    fn moved(&self, envelope: &Envelope<Item, Value>) {
        if envelope
            .items
            .iter()
            .any(|item| item.action == Some(Action::Moved))
        {
            self.update(|state| state.done += 1);
        }
        self.dealt_with();
        self.save_now_and_then();
    }

    /// An item that couldn't be moved: its name taken, gone, or refused by
    /// O2 (it stays, and the rest goes on). The session ending, O2 failing
    /// again and again or the CLI not running stop the job.
    fn item_failed(&self, failure: Failure, path: &str) -> Result<(), Stop> {
        match &failure {
            Failure::Cli { error, .. } if error.code == "conflict" => {
                self.problem(Problem::Taken(self.rel(path)));
            }
            Failure::Cli { error, .. } if error.code == "not_found" => self.dealt_with(),
            Failure::Cli { error, .. } if !transfer::worth_retrying(error) => {
                let why = failure.text();
                let first = why.lines().next().unwrap_or_default().to_string();
                self.problem(Problem::Failed(self.rel(path), first));
            }
            _ => {
                return Err(failure.stop(&format!("Se ha parado al mover «{}».", self.rel(path))));
            }
        }
        Ok(())
    }

    /// `source`, found empty: to the trash with `rm` (without `-r`, which
    /// refuses a folder with anything in it), then deleted for good. By its
    /// typed ID: a folder gone meanwhile is never taken for a file of that
    /// ID, or for something named like the number.
    async fn remove(&self, source: &Entry, path: &str) -> Result<Removal, Stop> {
        match self
            .run(args(&["rm", &target::folder(source.id), "--json"]))
            .await
        {
            Ok(_) => {}
            Err(failure) if failure.code() == "invalid" => return Ok(Removal::NotEmpty),
            // Without `-r` the CLI refuses a folder with anything in it
            // before anything goes, so this isn't expected; but were it to
            // say it took some of it to the trash and then failed, that is
            // what the user reads (with its counts, below), not a retry.
            Err(failure) if failure.code() == PARTLY_DONE => {
                return Err(failure.stop(&format!(
                    "Todo lo de «{}» está ya en su sitio nuevo, pero al quitar la carpeta vacía \
                     el CLI dice que llevó algo a la papelera antes de fallar (abajo, qué): \
                     mira la Papelera antes de pulsar «Reintentar».",
                    self.rel(path)
                )));
            }
            Err(failure) if failure.code() == "not_found" => {
                // Gone already, and it was empty: nothing to delete.
                self.update(|state| state.removed.push(source.id));
                self.save();
                return Ok(Removal::Done);
            }
            Err(failure) => {
                return Err(failure.stop(&format!(
                    "Todo lo de «{}» está ya en su sitio nuevo, pero la carpeta vacía no se ha \
                     podido quitar.",
                    self.rel(path)
                )));
            }
        }
        self.update(|state| state.trashed.push(source.id));
        self.save();
        self.purge(source.id, &self.rel(path)).await?;
        Ok(Removal::Done)
    }

    /// Delete for good the folder `id` this job emptied and sent to the
    /// trash. Not there any more (deleted already), or restored meanwhile
    /// (in use: `trash rm` refuses it): left alone.
    async fn purge(&self, id: u64, name: &str) -> Result<(), Stop> {
        match self
            .run(args(&["trash", "rm", &target::folder(id), "-y", "--json"]))
            .await
        {
            Ok(_) => {}
            Err(failure) if matches!(failure.code(), "not_found" | "invalid") => {}
            Err(failure) => {
                return Err(failure.stop(&format!(
                    "La carpeta vacía «{name}» está en la papelera de O2 y no se ha podido borrar \
                     para siempre (cuenta para el límite de 10.000 carpetas); «Reintentar» lo \
                     vuelve a intentar."
                )));
            }
        }
        self.update(|state| {
            state.trashed.retain(|t| *t != id);
            if !state.removed.contains(&id) {
                state.removed.push(id);
            }
        });
        self.save();
        Ok(())
    }

    fn finished(&self, removed: bool) -> Finished {
        let state = self.state();
        let problems = self.problems.lock().unwrap().clone();
        let target = state.made.iter().find(|m| m.from == self.plan.id);
        let target_path = target
            .map(|t| t.path.clone())
            .unwrap_or_else(|| join_path(&self.plan.to_path, &self.plan.name));
        let detail = MoveDetail {
            from_id: self.plan.id,
            from_path: self.plan.path.clone(),
            to_id: target.map(|t| t.to),
            to_path: target.map(|t| t.path.clone()),
            made: state.made.clone(),
            moved: state.done,
            removed,
        };
        if removed && problems.is_empty() {
            return Finished {
                ok: true,
                message: format!(
                    "Movida a «{}» por partes ({})",
                    self.plan.dest_name(),
                    count_of(state.done as usize, "elemento", "elementos")
                ),
                detail,
            };
        }
        Finished {
            ok: false,
            message: problems_message(&problems, &self.plan.name, &target_path),
            detail,
        }
    }
}

/// What stays in S and why, said to the user: the first line in short, the
/// names below.
fn problems_message(problems: &[Problem], source: &str, target: &str) -> String {
    let taken: Vec<&str> = problems
        .iter()
        .filter_map(|p| match p {
            Problem::Taken(name) => Some(name.as_str()),
            Problem::Failed(..) => None,
        })
        .collect();
    let failed: Vec<(&str, &str)> = problems
        .iter()
        .filter_map(|p| match p {
            Problem::Failed(name, why) => Some((name.as_str(), why.as_str())),
            Problem::Taken(_) => None,
        })
        .collect();
    let some = |names: &[&str]| {
        const SHOWN: usize = 10;
        let mut list = names
            .iter()
            .take(SHOWN)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        if names.len() > SHOWN {
            list.push_str(&format!(
                " y {} más",
                thousands((names.len() - SHOWN) as u64)
            ));
        }
        list
    };
    let mut lines = Vec::new();
    match taken.len() {
        0 => {}
        1 => lines.push(format!(
            "1 elemento no se ha movido: en «{target}» ya hay otro con su nombre. Sigue en \
             «{source}»: cámbiale el nombre y pulsa «Reintentar». ({})",
            some(&taken)
        )),
        n => lines.push(format!(
            "{} no se han movido: en «{target}» ya hay otros con su nombre. Siguen en «{source}»: \
             cámbiales el nombre y pulsa «Reintentar». ({})",
            count_of(n, "elemento", "elementos"),
            some(&taken)
        )),
    }
    if !failed.is_empty() {
        let (verb, stays) = if failed.len() == 1 {
            ("no se ha podido mover", "sigue")
        } else {
            ("no se han podido mover", "siguen")
        };
        lines.push(format!(
            "{} {verb}; {stays} en «{source}» y «Reintentar» lo vuelve a intentar.",
            count_of(failed.len(), "elemento", "elementos")
        ));
        for (name, why) in failed.iter().take(5) {
            lines.push(format!("{name}: {why}"));
        }
    }
    lines.push(format!("Lo demás ya está en «{target}»."));
    lines.join("\n")
}

/// The move of a job, with the CLI: progress to its row, state to the
/// queue.
struct CliOps<'a> {
    app: &'a AppHandle,
    cli_path: PathBuf,
    job_id: String,
    name: String,
    headline: String,
}

impl MoveOps for CliOps<'_> {
    async fn run(&self, args: Vec<String>) -> Result<Envelope<Item, Value>, String> {
        cli::run_envelope::<Item, Value>(self.app, &self.cli_path, &args).await
    }

    fn save(&self, state: &MoveState) {
        self.app
            .state::<AppState>()
            .queue
            .set_move_state(self.app, &self.job_id, state.clone());
    }

    fn progress(&self, done: u64, total: u64, note: Option<&str>) {
        let message = match note {
            Some(note) => note.to_string(),
            None if total > 0 => format!(
                "{} · {} de {}",
                self.headline,
                thousands(done),
                thousands(total)
            ),
            None => format!("{}…", self.headline),
        };
        transfer::emit(
            self.app,
            TransferProgress {
                id: self.job_id.clone(),
                kind: "move".into(),
                name: self.name.clone(),
                phase: "move".into(),
                current: done,
                total,
                bytes_done: 0,
                bytes_total: 0,
                message,
            },
        );
    }

    fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send {
        tokio::time::sleep(delay)
    }

    fn uploads_pending_into(&self, id: u64, path: &str) -> bool {
        self.app
            .state::<AppState>()
            .queue
            .view()
            .uploads_pending_into(id, path)
    }

    fn upload_ended_into(&self, id: u64, path: &str) -> Option<Duration> {
        self.app
            .state::<AppState>()
            .queue
            .view()
            .upload_ended_into(id, path, Instant::now())
    }
}

/// Run a `MoveFolder` job of the queue.
pub async fn run_job(app: &AppHandle, cli_path: &Path, job: &Job) -> Result<Outcome, String> {
    let plan = Plan::of(&job.spec).ok_or("No es un movimiento de carpeta.")?;
    let ops = CliOps {
        app,
        cli_path: cli_path.to_path_buf(),
        job_id: job.id.clone(),
        name: job.name.clone(),
        headline: format!("Moviendo «{}» a «{}»", plan.name, plan.dest_name()),
    };
    let state = job.move_state.clone().unwrap_or_default();
    match move_in_parts(&ops, &plan, state).await {
        Ok(finished) => Ok(Outcome {
            ok: finished.ok,
            message: finished.message,
            detail: serde_json::to_value(&finished.detail).ok(),
            ..Outcome::default()
        }),
        Err(Stop::Session) => Err(SESSION_EXPIRED.into()),
        Err(Stop::Failed(message)) => Err(message),
    }
}

/// A folder `move_entries` left to a job: O2 wouldn't move it whole.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct InParts {
    /// The job (its row in Actividad).
    pub job: String,
    pub id: u64,
    pub name: String,
}

/// The path of the folder `id`, as `ls` says it.
async fn folder_path(app: &AppHandle, cli_path: &Path, id: u64) -> Result<String, String> {
    let listed = cli::run_envelope::<Item, Value>(app, cli_path, &ls(id)).await?;
    if let Some(error) = &listed.error {
        return Err(cli_error_text(error));
    }
    Listing::of(listed)
        .path
        .ok_or_else(|| "El CLI no dijo dónde está la carpeta.".to_string())
}

/// Add to the queue the move in parts of the folder `id` into `to` (its
/// ID; `None`, the root), unless it is there already.
pub async fn queue_move(
    app: &AppHandle,
    cli_path: &Path,
    id: u64,
    to: Option<u64>,
) -> Result<InParts, String> {
    let state = app.state::<AppState>();
    if let Some(job) = state.queue.view().pending_move_of(id) {
        return Ok(InParts {
            job: job.id.clone(),
            id,
            name: job.name.clone(),
        });
    }
    let path = folder_path(app, cli_path, id).await?;
    let to_path = match to {
        None => "/".to_string(),
        Some(to) => folder_path(app, cli_path, to).await?,
    };
    let name = last_segment(&path).to_string();
    // Of the account the move was asked for in (the window's, which the
    // session's is), whose folder IDs these are.
    let job = Job::new(
        uuid::Uuid::new_v4().to_string(),
        JobSpec::MoveFolder {
            id,
            name: name.clone(),
            path,
            to_id: to,
            to_path,
        },
        name.clone(),
        0,
        state.work_service(),
    );
    let parts = InParts {
        job: job.id.clone(),
        id,
        name,
    };
    state.queue.add(app, vec![job]);
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{CliExit, CliOutput};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn cli2_fixture(name: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/cli2")
                .join(name),
        )
        .unwrap()
    }

    fn envelope(stdout: &str, code: i32) -> Result<Envelope<Item, Value>, String> {
        cli::envelope_of(&CliExit {
            code,
            output: CliOutput {
                stdout: stdout.into(),
                stderr: String::new(),
            },
        })
    }

    /// What CLI 2.2.0 said on the owner's account on 2026-12-07 when a
    /// folder with 1,160 files of its own was moved (exit 1).
    fn too_many(command: &str) -> Value {
        json!({"schema":2,"command":command,"run":"00000000","items":[],"summary":{},"error":{
            "code":"api_error",
            "message":"API error: Update folder failed: Folder operation cannot be performed (FOL-1036) — too many items for one folder move or delete…",
            "retryable":false,"status":null,"sapi_code":"FOL-1036","exit_code":1,"run":"00000000"}})
    }

    fn error(
        command: &str,
        code: &str,
        message: &str,
        retryable: bool,
        status: Option<u16>,
        exit: i32,
    ) -> Value {
        json!({"schema":2,"command":command,"run":"00000000","items":[],"summary":{},"error":{
            "code":code,"message":message,"retryable":retryable,"status":status,"sapi_code":null,
            "exit_code":exit,"run":"00000000"}})
    }

    /// An answer given instead of the fake's own, the `nth` time (from 0)
    /// a command starting with `prefix` runs.
    struct Fault {
        prefix: String,
        nth: usize,
        seen: usize,
        answer: Answer,
    }

    enum Answer {
        Out(Value, i32),
        Session,
        /// The fake's own answer, after adding a file to the folder.
        AddFile(u64, &'static str),
        /// The fake's own answer, as an upload of the queue stores a file
        /// in the folder, which O2 lists `LISTING_LAG` after the upload
        /// ends: it has, or it does after so many checks find it pending.
        Upload(u64, &'static str, usize),
    }

    /// What the fake takes to list a file an upload stored (O2: 10–60 s).
    const LISTING_LAG: Duration = Duration::from_secs(45);

    /// O2 as the CLI 2.2.0 shows it, for the commands a move in parts
    /// runs; each answer in the shape of the CLI's real output (the
    /// fixtures named next to each).
    #[derive(Default)]
    struct O2 {
        /// ID → (name, parent). The root is 1.
        folders: BTreeMap<u64, (String, u64)>,
        /// ID → (name, folder).
        files: BTreeMap<u64, (String, u64)>,
        /// Folders in the trash.
        trash: Vec<u64>,
        next: u64,
        /// Direct items over which a folder isn't moved whole.
        limit: usize,
        log: Vec<String>,
        saves: Vec<MoveState>,
        progress: Vec<(u64, u64, Option<String>)>,
        sleeps: Vec<Duration>,
        faults: Vec<Fault>,
        /// The next checks of pending uploads that say yes.
        uploads: usize,
        /// When the last of those uploads ended, by the fake's clock
        /// (`now`), and the files it stored, not listed until
        /// `LISTING_LAG` after that.
        upload_ended: Option<Duration>,
        unlisted: Vec<u64>,
        /// Runs take a turn of the runtime, as the CLI's take time: what
        /// goes at once shows in `most_at_once`.
        slow: bool,
        at_once: usize,
        most_at_once: usize,
    }

    struct Fake(Mutex<O2>);

    /// The ID of a typed target (`folder:12`), which every run of the move
    /// must use: a plain number fails the test.
    fn typed(target: &str, kind: &str) -> u64 {
        target
            .strip_prefix(kind)
            .and_then(|id| id.strip_prefix(':'))
            .and_then(|id| id.parse().ok())
            .unwrap_or_else(|| panic!("«{target}» isn't a {kind}:<id>"))
    }

    impl O2 {
        fn new(limit: usize) -> Self {
            let mut o2 = Self {
                limit,
                next: 5000,
                ..Self::default()
            };
            o2.folders.insert(1, ("/".into(), 0));
            o2
        }

        fn folder(&mut self, id: u64, name: &str, parent: u64) {
            self.folders.insert(id, (name.into(), parent));
        }

        fn files(&mut self, folder: u64, first: u64, count: u64) {
            for id in first..first + count {
                self.files.insert(id, (format!("IMG_{id}.jpg"), folder));
            }
        }

        fn path(&self, id: u64) -> String {
            if id == 1 {
                return "/".into();
            }
            let (name, parent) = &self.folders[&id];
            join_path(&self.path(*parent), name)
        }

        /// The fake's clock: the time slept so far.
        fn now(&self) -> Duration {
            self.sleeps.iter().sum()
        }

        /// What O2 lists in a folder (as `ls`, and as the CLI's `rm` looks
        /// at it): not yet what an upload has just stored.
        fn children(&self, id: u64) -> (Vec<u64>, Vec<u64>) {
            let folders = self
                .folders
                .iter()
                .filter(|(_, f)| f.1 == id)
                .map(|(k, _)| *k)
                .collect();
            let listed = self
                .upload_ended
                .is_some_and(|ended| self.now() >= ended + LISTING_LAG);
            let files = self
                .files
                .iter()
                .filter(|(k, f)| f.1 == id && (listed || !self.unlisted.contains(k)))
                .map(|(k, _)| *k)
                .collect();
            (folders, files)
        }

        fn files_in(&self, id: u64) -> Vec<String> {
            let mut names: Vec<String> = self
                .children(id)
                .1
                .iter()
                .map(|f| self.files[f].0.clone())
                .collect();
            names.sort();
            names
        }

        fn child_named(&self, parent: u64, name: &str) -> Option<u64> {
            self.folders
                .iter()
                .find(|(_, f)| f.1 == parent && f.0 == name)
                .map(|(k, _)| *k)
        }

        /// `ls folder:<id> --folder-only --json` (`ls-folder.json`,
        /// `ls-root-folder-only.json`, `error-not-found.json`).
        fn ls(&self, id: u64) -> (Value, i32) {
            if !self.folders.contains_key(&id) {
                return (
                    error(
                        "ls",
                        "not_found",
                        &format!(
                            "Not found: Folder '{id}' not found. Try `o2cloud ls` to browse from root."
                        ),
                        false,
                        None,
                        3,
                    ),
                    3,
                );
            }
            let path = self.path(id);
            let (folders, files) = self.children(id);
            let mut items = Vec::new();
            for f in &folders {
                items.push(json!({"kind":"folder","ids":[f],"name":self.folders[f].0,"path":self.path(*f),"folderid":id,"files":null,"size":null}));
            }
            for f in &files {
                items.push(json!({"kind":"file","ids":[f],"name":self.files[f].0,"path":join_path(&path, &self.files[f].0),"folderid":id,"size":1000,"date":"2024-07-14T10:30:00Z","added":"2024-08-02T18:45:10Z"}));
            }
            (
                json!({"schema":2,"command":"ls","run":"00000000","items":items,"summary":{"path":path,"folders":folders.len(),"files":files.len(),"bytes":1000*files.len(),"total":files.len()}}),
                0,
            )
        }

        /// `mv folder:<id>|file:<id> folder:<dest> --json` (`mv.json`,
        /// `mv-same.json`, `mv-folder.json`, `cp-conflict.json`'s conflict).
        /// Only the kind named: as the CLI 2.5.0, a folder and a file of the
        /// same ID are told apart, and none of that kind is not found.
        fn mv(&mut self, id: u64, folder: bool, dest: u64) -> (Value, i32) {
            if let Some((name, parent)) = self.folders.get(&id).cloned().filter(|_| folder) {
                let item = |action: &str| json!({"kind":"folder","action":action,"ids":[id],"name":name,"path":join_path(&self.path(dest), &name),"folderid":dest,"from":{"path":self.path(id),"name":name}});
                if parent == dest {
                    return (
                        json!({"schema":2,"command":"mv","run":"00000000","items":[item("skipped")],"summary":{}}),
                        0,
                    );
                }
                if self.child_named(dest, &name).is_some() {
                    return (
                        error(
                            "mv",
                            "conflict",
                            &format!("{} already has a folder named '{name}'", self.path(dest)),
                            false,
                            None,
                            5,
                        ),
                        5,
                    );
                }
                let (folders, files) = self.children(id);
                if folders.len() + files.len() > self.limit {
                    return (too_many("mv"), 1);
                }
                let out = json!({"schema":2,"command":"mv","run":"00000000","items":[item("moved")],"summary":{}});
                self.folders.get_mut(&id).unwrap().1 = dest;
                return (out, 0);
            }
            let Some((name, folder)) = self.files.get(&id).cloned().filter(|_| !folder) else {
                let kind = if folder { "folder" } else { "file" };
                return (
                    error(
                        "mv",
                        "not_found",
                        &format!("Not found: there is no {kind} with the ID {id}"),
                        false,
                        None,
                        3,
                    ),
                    3,
                );
            };
            let to = join_path(&self.path(dest), &name);
            if folder == dest {
                return (
                    json!({"schema":2,"command":"mv","run":"00000000","items":[{"kind":"file","action":"skipped","ids":[id],"name":name,"path":to,"folderid":dest,"reason":"same"}],"summary":{}}),
                    0,
                );
            }
            if self.files_in(dest).contains(&name) {
                return (
                    error(
                        "mv",
                        "conflict",
                        &format!("{} already has a file named '{name}'", self.path(dest)),
                        false,
                        None,
                        5,
                    ),
                    5,
                );
            }
            let from = join_path(&self.path(folder), &name);
            self.files.get_mut(&id).unwrap().1 = dest;
            (
                json!({"schema":2,"command":"mv","run":"00000000","items":[{"kind":"file","action":"moved","ids":[id],"name":name,"path":to,"folderid":dest,"from":{"path":from,"name":name}}],"summary":{}}),
                0,
            )
        }

        /// `mkdir -p --json <path>` (`mkdir.json`, `mkdir-exists.json`).
        fn mkdir(&mut self, path: &str) -> (Value, i32) {
            let mut current = 1;
            let mut shown = String::new();
            let mut items = Vec::new();
            let mut created = 0;
            for part in path.split('/').filter(|p| !p.is_empty()) {
                shown.push('/');
                shown.push_str(part);
                let parent = current;
                let action = match self.child_named(parent, part) {
                    Some(id) => {
                        current = id;
                        "exists"
                    }
                    None => {
                        self.next += 1;
                        current = self.next;
                        self.folder(current, part, parent);
                        created += 1;
                        "created"
                    }
                };
                items.push(json!({"kind":"folder","action":action,"ids":[current],"name":part,"path":shown,"folderid":parent}));
            }
            (
                json!({"schema":2,"command":"mkdir","run":"00000000","items":items,"summary":{"created":created}}),
                0,
            )
        }

        /// `rm folder:<id> --json`, no `-r` (`rm-folder.json`; one with
        /// something in it is refused, as the CLI's `delete_folder` does).
        fn rm(&mut self, id: u64) -> (Value, i32) {
            let Some((name, _)) = self.folders.get(&id).cloned() else {
                return (
                    error(
                        "rm",
                        "not_found",
                        &format!(
                            "Not found: there is no folder with the ID {id}"
                        ),
                        false,
                        None,
                        3,
                    ),
                    3,
                );
            };
            let (folders, files) = self.children(id);
            if !folders.is_empty() || !files.is_empty() {
                return (
                    error(
                        "rm",
                        "invalid",
                        &format!(
                            "{name}/ contains {} files and {} subfolders; use --recursive (-r) to delete the folder and all its contents",
                            files.len(),
                            folders.len()
                        ),
                        false,
                        None,
                        2,
                    ),
                    2,
                );
            }
            let path = self.path(id);
            self.folders.remove(&id);
            self.trash.push(id);
            (
                json!({"schema":2,"command":"rm","run":"00000000","items":[{"kind":"folder","action":"deleted","ids":[id],"name":name,"path":path}],"summary":{"deleted":1,"failed":0}}),
                0,
            )
        }

        /// `trash rm folder:<id> -y --json` (`trash-rm.json`,
        /// `trash-restore-not-found.json`'s not found). What went to the
        /// trash in the folder is deleted for good with it.
        fn purge(&mut self, target: &str) -> (Value, i32) {
            let id = typed(target, "folder");
            if !self.trash.contains(&id) {
                return (
                    error(
                        "trash rm",
                        "not_found",
                        &format!(
                            "Not found: not in the trash: {id} (nothing was done). What is inside a trashed folder isn't listed on its own: it comes back with the folder"
                        ),
                        false,
                        None,
                        3,
                    ),
                    3,
                );
            }
            self.trash.retain(|t| *t != id);
            self.files.retain(|_, f| f.1 != id);
            (
                json!({"schema":2,"command":"trash rm","run":"00000000","items":[{"kind":"folder","ids":[id],"name":"x","action":"purged"}],"summary":{"purged":1,"failed":0,"verified":true}}),
                0,
            )
        }

        fn answer(&mut self, args: &[String]) -> Result<(Value, i32), String> {
            let line = args.join(" ");
            self.log.push(line.clone());
            let mut fault = None;
            for f in &mut self.faults {
                if line.starts_with(&f.prefix) {
                    if f.seen == f.nth {
                        fault = Some(std::mem::replace(&mut f.answer, Answer::Session));
                    }
                    f.seen += 1;
                }
            }
            match fault {
                Some(Answer::Out(out, code)) => return Ok((out, code)),
                Some(Answer::Session) => return Err(SESSION_EXPIRED.into()),
                Some(Answer::AddFile(id, name)) => {
                    let folder = typed(&args[1], "folder");
                    self.files.insert(id, (name.into(), folder));
                }
                Some(Answer::Upload(id, name, checks)) => {
                    let folder = typed(&args[1], "folder");
                    self.files.insert(id, (name.into(), folder));
                    self.unlisted.push(id);
                    self.uploads = checks;
                    self.upload_ended = (checks == 0).then(|| self.now());
                }
                None => {}
            }
            Ok(match args[0].as_str() {
                "ls" => self.ls(typed(&args[1], "folder")),
                "mv" if args[1].starts_with("folder:") => {
                    self.mv(typed(&args[1], "folder"), true, typed(&args[2], "folder"))
                }
                "mv" => self.mv(typed(&args[1], "file"), false, typed(&args[2], "folder")),
                "mkdir" => self.mkdir(&args[3]),
                "rm" => self.rm(typed(&args[1], "folder")),
                "trash" => self.purge(&args[2]),
                other => panic!("unexpected command {other}"),
            })
        }
    }

    impl MoveOps for Fake {
        fn run(
            &self,
            args: Vec<String>,
        ) -> impl Future<Output = Result<Envelope<Item, Value>, String>> + Send {
            let (answer, slow) = {
                let mut o2 = self.0.lock().unwrap();
                (o2.answer(&args), o2.slow)
            };
            async move {
                if slow {
                    {
                        let mut o2 = self.0.lock().unwrap();
                        o2.at_once += 1;
                        o2.most_at_once = o2.most_at_once.max(o2.at_once);
                    }
                    tokio::task::yield_now().await;
                    self.0.lock().unwrap().at_once -= 1;
                }
                let (out, code) = answer?;
                envelope(&format!("{out}\n"), code)
            }
        }

        fn save(&self, state: &MoveState) {
            self.0.lock().unwrap().saves.push(state.clone());
        }

        fn progress(&self, done: u64, total: u64, note: Option<&str>) {
            self.0
                .lock()
                .unwrap()
                .progress
                .push((done, total, note.map(str::to_string)));
        }

        fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send {
            self.0.lock().unwrap().sleeps.push(delay);
            std::future::ready(())
        }

        fn uploads_pending_into(&self, _id: u64, _path: &str) -> bool {
            let mut o2 = self.0.lock().unwrap();
            let pending = o2.uploads > 0;
            o2.uploads = o2.uploads.saturating_sub(1);
            // Found pending for the last time: it ends right then.
            if pending && o2.uploads == 0 {
                o2.upload_ended = Some(o2.now());
            }
            pending
        }

        fn upload_ended_into(&self, _id: u64, _path: &str) -> Option<Duration> {
            let o2 = self.0.lock().unwrap();
            o2.upload_ended.map(|ended| o2.now() - ended)
        }
    }

    impl Fake {
        fn o2(&self) -> std::sync::MutexGuard<'_, O2> {
            self.0.lock().unwrap()
        }

        fn fault(&self, prefix: &str, nth: usize, answer: Answer) {
            self.o2().faults.push(Fault {
                prefix: prefix.into(),
                nth,
                seen: 0,
                answer,
            });
        }

        fn ran(&self, prefix: &str) -> Vec<String> {
            self.o2()
                .log
                .iter()
                .filter(|l| l.starts_with(prefix))
                .cloned()
                .collect()
        }

        fn last_save(&self) -> MoveState {
            self.o2().saves.last().cloned().unwrap_or_default()
        }
    }

    fn run<O: MoveOps>(ops: &O, plan: &Plan, state: MoveState) -> Result<Finished, Stop> {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(move_in_parts(ops, plan, state))
    }

    /// An account with `/Fotos/Viaje` (10): 6 loose files, a subfolder
    /// that moves whole (`Playa`, 2 files) and one too big as well
    /// (`Montaña`, 6 files and a subfolder with 1); `/Destino` (20). O2
    /// moves folders with up to 4 items whole.
    fn account() -> (Fake, Plan) {
        let mut o2 = O2::new(4);
        o2.folder(2, "Fotos", 1);
        o2.folder(10, "Viaje", 2);
        o2.files(10, 100, 6);
        o2.folder(11, "Playa", 10);
        o2.files(11, 200, 2);
        o2.folder(12, "Montaña", 10);
        o2.files(12, 300, 6);
        o2.folder(13, "Cumbre", 12);
        o2.files(13, 400, 1);
        o2.folder(20, "Destino", 1);
        let plan = Plan {
            id: 10,
            name: "Viaje".into(),
            path: "/Fotos/Viaje".into(),
            to_id: Some(20),
            to_path: "/Destino".into(),
        };
        (Fake(Mutex::new(o2)), plan)
    }

    #[test]
    fn reads_what_the_cli_says() {
        // The fixtures of CLI 2.2.0 the move relies on, read as it reads them.
        let listed = Listing::of(envelope(&cli2_fixture("ls-folder.json"), 0).unwrap());
        assert_eq!(listed.path.as_deref(), Some("/Fotos"));
        assert_eq!(
            listed.folders,
            [Entry {
                id: 3,
                name: "2024".into()
            }]
        );
        assert_eq!(
            listed.files.iter().map(|f| f.id).collect::<Vec<_>>(),
            [101, 106, 107, 104]
        );
        let root = Listing::of(envelope(&cli2_fixture("ls-root-folder-only.json"), 0).unwrap());
        assert_eq!(
            (root.path.as_deref(), root.folders.len(), root.files.len()),
            (Some("/"), 4, 1)
        );
        assert!(
            Listing::of(envelope(&cli2_fixture("ls-empty-folder.json"), 0).unwrap()).is_empty()
        );
        for (name, action) in [
            ("mv.json", Action::Moved),
            ("mv-folder.json", Action::Moved),
            ("mv-same.json", Action::Skipped),
        ] {
            let out = envelope(&cli2_fixture(name), 0).unwrap();
            assert_eq!(out.items[0].action, Some(action), "{name}");
        }
        let made = envelope(&cli2_fixture("mkdir.json"), 0).unwrap();
        let last = made.items.last().unwrap();
        assert_eq!(
            (last.id(), last.action, last.folderid),
            (Some(1002), Some(Action::Created), Some(1001))
        );
        assert_eq!(last.path.as_deref(), Some("/Fotos/2025/Verano"));
        let there = envelope(&cli2_fixture("mkdir-exists.json"), 0).unwrap();
        assert_eq!(there.items.last().unwrap().action, Some(Action::Exists));
        // Errors the move tells apart, by code (not by their words).
        let code = |name: &str, exit: i32| {
            envelope(&cli2_fixture(name), exit)
                .unwrap()
                .error
                .unwrap()
                .code
        };
        assert_eq!(code("error-not-found.json", 3), "not_found");
        assert_eq!(code("cp-conflict.json", 5), "conflict");
        assert_eq!(code("trash-restore-not-found.json", 3), "not_found");
        let limit = envelope(&cli2_fixture("mkdir-folder-limit.json"), 1)
            .unwrap()
            .error
            .unwrap();
        assert!(!too_many_items(&limit));
        // The owner's FOL-1036, by its `sapi_code`.
        let refused = envelope(&too_many("mv").to_string(), 1)
            .unwrap()
            .error
            .unwrap();
        assert!(too_many_items(&refused));
        assert!(!refused.retryable);
    }

    #[test]
    fn moves_a_folder_o2_refuses_in_parts() {
        let (fake, plan) = account();
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok, "{}", finished.message);
        assert_eq!(
            finished.message,
            "Movida a «Destino» por partes (14 elementos)"
        );
        let o2 = fake.o2();
        // All of it in /Destino/Viaje, as it was.
        let t = o2.child_named(20, "Viaje").unwrap();
        assert_eq!(o2.files_in(t).len(), 6);
        assert_eq!(o2.files_in(o2.child_named(t, "Playa").unwrap()).len(), 2);
        let montana = o2.child_named(t, "Montaña").unwrap();
        assert_eq!(o2.files_in(montana).len(), 6);
        // Montaña's subfolder fits: moved whole, the same folder.
        assert_eq!(o2.child_named(montana, "Cumbre"), Some(13));
        assert_eq!(o2.files_in(13), ["IMG_400.jpg"]);
        // Playa too: the same folder (its ID), moved whole.
        assert_eq!(o2.child_named(t, "Playa"), Some(11));
        // The old folders are gone, and not even in the trash.
        assert!(!o2.folders.contains_key(&10) && !o2.folders.contains_key(&12));
        assert!(o2.trash.is_empty());
        assert_eq!(o2.files.len(), 15, "nothing lost");
        drop(o2);
        // Only the two emptied folders were deleted for good, each once,
        // and `rm` never with `-r`.
        assert_eq!(
            fake.ran("trash"),
            [
                "trash rm folder:12 -y --json",
                "trash rm folder:10 -y --json"
            ]
        );
        assert_eq!(fake.ran("rm"), ["rm folder:12 --json", "rm folder:10 --json"]);
        // Each subfolder whole first (the big one in parts), then the files.
        let moves = fake.ran("mv");
        assert_eq!(&moves[..2], ["mv folder:11 folder:5001 --json", "mv folder:12 folder:5001 --json"]);
        assert_eq!(moves.len(), 2 + 1 + 6 + 6);
        // What the frontend needs for the pins: S → T, and the big subfolder.
        let detail = finished.detail;
        assert_eq!(
            (detail.from_id, detail.from_path.as_str()),
            (10, "/Fotos/Viaje")
        );
        assert_eq!(
            (detail.to_id, detail.to_path.as_deref()),
            (Some(5001), Some("/Destino/Viaje"))
        );
        assert_eq!(
            detail.made,
            [
                MadeFolder {
                    from: 10,
                    to: 5001,
                    path: "/Destino/Viaje".into()
                },
                MadeFolder {
                    from: 12,
                    to: 5002,
                    path: "/Destino/Viaje/Montaña".into()
                },
            ]
        );
        assert!(detail.removed && detail.moved == 14);
        // The row: «x de y», ending complete.
        let o2 = fake.o2();
        let (done, total, _) = o2.progress.last().unwrap();
        assert_eq!((*done, *total), (14, 14));
        assert!(o2.progress.iter().all(|(d, t, _)| d <= t));
        // The state saved at the end: nothing left to purge.
        let state = o2.saves.last().unwrap();
        assert!(state.trashed.is_empty() && state.making.is_none());
        assert_eq!(state.removed, [12, 10]);
    }

    #[test]
    fn carries_on_after_an_interruption() {
        let (fake, plan) = account();
        // The session ends at the 4th move of Viaje's own files.
        fake.fault("mv file:103 ", 0, Answer::Session);
        let stopped = run(&fake, &plan, MoveState::default());
        assert_eq!(stopped.unwrap_err(), Stop::Session);
        let state = fake.last_save();
        assert_eq!(
            state.made.iter().map(|m| m.from).collect::<Vec<_>>(),
            [10, 12]
        );
        assert_eq!(state.removed, [12]);
        {
            let o2 = fake.o2();
            // Some files moved, the rest still in S; nothing deleted.
            assert!(!o2.files_in(5001).is_empty());
            assert!(!o2.files_in(10).is_empty());
            assert!(o2.folders.contains_key(&10) && o2.trash.is_empty());
        }
        // After a restart (or a login), from the state saved: S and T are
        // listed again and what is still in S goes.
        let before = state.done;
        let finished = run(&fake, &plan, state).unwrap();
        assert!(finished.ok, "{}", finished.message);
        let o2 = fake.o2();
        assert_eq!(o2.files_in(5001).len(), 6);
        assert_eq!(o2.files.len(), 15);
        assert!(!o2.folders.contains_key(&10) && o2.trash.is_empty());
        // Neither T nor Montaña's copy made twice.
        assert_eq!(o2.log.iter().filter(|l| l.starts_with("mkdir")).count(), 2);
        assert_eq!(o2.folders.values().filter(|f| f.0 == "Viaje").count(), 1);
        // The count goes on from where it was.
        assert!(before > 0);
        assert_eq!(finished.detail.moved, 14);
        let (done, total, _) = o2.progress.last().unwrap();
        assert_eq!((*done, *total), (14, 14));
    }

    #[test]
    fn a_job_resumed_with_files_already_in_the_copy_skips_them() {
        // T made by this job earlier; 3 of S's files are in it already, and
        // S's listing still shows one of them (O2's listing is behind).
        let (fake, plan) = account();
        {
            let mut o2 = fake.o2();
            o2.folders.retain(|id, _| ![11, 12, 13].contains(id));
            o2.files.retain(|_, f| f.1 == 10);
            o2.folder(5001, "Viaje", 20);
            for id in [100, 101, 102] {
                o2.files.get_mut(&id).unwrap().1 = 5001;
            }
        }
        let mut stale = fake.o2().ls(10).0;
        stale["items"].as_array_mut().unwrap().push(json!({"kind":"file","ids":[100],"name":"IMG_100.jpg","path":"/Fotos/Viaje/IMG_100.jpg","folderid":10,"size":1000}));
        fake.fault("ls folder:10 ", 0, Answer::Out(stale, 0));
        let state = MoveState {
            made: vec![MadeFolder {
                from: 10,
                to: 5001,
                path: "/Destino/Viaje".into(),
            }],
            done: 3,
            ..MoveState::default()
        };
        let finished = run(&fake, &plan, state).unwrap();
        assert!(finished.ok, "{}", finished.message);
        // Only the 3 still in S moved: the one in both listings wasn't.
        assert_eq!(
            fake.ran("mv"),
            [
                "mv file:103 folder:5001 --json",
                "mv file:104 folder:5001 --json",
                "mv file:105 folder:5001 --json"
            ]
        );
        assert!(fake.ran("mkdir").is_empty());
        assert_eq!(fake.o2().files_in(5001).len(), 6);
        assert_eq!(finished.detail.moved, 6);
    }

    #[test]
    fn a_name_taken_in_the_copy_stays_and_is_said() {
        let (fake, plan) = account();
        {
            let mut o2 = fake.o2();
            o2.folders.retain(|id, _| ![11, 12, 13].contains(id));
            o2.files.retain(|_, f| f.1 == 10);
            // T, made by this job, has a file of one of S's names; and the
            // CLI finds another one taken that T's listing didn't show yet.
            o2.folder(5001, "Viaje", 20);
            o2.files.insert(900, ("IMG_101.jpg".into(), 5001));
        }
        fake.fault(
            "mv file:104 ",
            0,
            Answer::Out(
                error(
                    "mv",
                    "conflict",
                    "/Destino/Viaje already has a file named 'IMG_104.jpg'",
                    false,
                    None,
                    5,
                ),
                5,
            ),
        );
        let state = MoveState {
            made: vec![MadeFolder {
                from: 10,
                to: 5001,
                path: "/Destino/Viaje".into(),
            }],
            ..MoveState::default()
        };
        let finished = run(&fake, &plan, state).unwrap();
        assert!(!finished.ok);
        assert!(!finished.detail.removed);
        assert!(
            finished.message.starts_with(
                "2 elementos no se han movido: en «/Destino/Viaje» ya hay otros con su nombre. \
                 Siguen en «Viaje»: cámbiales el nombre y pulsa «Reintentar». (Viaje/IMG_101.jpg, Viaje/IMG_104.jpg)"
            ),
            "{}",
            finished.message
        );
        assert!(
            finished
                .message
                .ends_with("Lo demás ya está en «/Destino/Viaje».")
        );
        let o2 = fake.o2();
        // Never overwritten: both copies there, the others moved.
        assert_eq!(o2.files_in(10), ["IMG_101.jpg", "IMG_104.jpg"]);
        assert_eq!(o2.files[&900].0, "IMG_101.jpg");
        assert_eq!(o2.files_in(5001).len(), 5);
        // S stays: not to the trash, nothing deleted for good.
        assert!(o2.folders.contains_key(&10));
        assert!(
            !o2.log
                .iter()
                .any(|l| l.starts_with("rm") || l.starts_with("trash"))
        );
        // The row stops short of the whole: 4 of 6.
        let (done, total, _) = o2.progress.last().unwrap();
        assert_eq!((*done, *total), (4, 6));
    }

    #[test]
    fn a_folder_of_that_name_it_did_not_make_stops_it() {
        let (fake, plan) = account();
        fake.o2().folder(30, "Viaje", 20);
        let stopped = run(&fake, &plan, MoveState::default()).unwrap_err();
        assert_eq!(
            stopped,
            Stop::Failed(
                "Ya hay otra carpeta «Viaje» en «Destino»: no se ha movido nada. Cambia el nombre \
                 de una de las dos y pulsa «Reintentar»."
                    .into()
            )
        );
        assert!(
            fake.ran("mv").is_empty() && fake.ran("rm").is_empty() && fake.ran("trash").is_empty()
        );
        assert_eq!(fake.last_save(), MoveState::default());
        // One it was making when it stopped (it never learned its ID) is
        // its own if it is empty.
        let (fake, plan) = account();
        fake.o2().folder(30, "Viaje", 20);
        let state = MoveState {
            making: Some(10),
            ..MoveState::default()
        };
        let finished = run(&fake, &plan, state).unwrap();
        assert!(finished.ok, "{}", finished.message);
        assert_eq!(finished.detail.to_id, Some(30));
        assert_eq!(fake.o2().files_in(30).len(), 6);
        // But not if something is in it.
        let (fake, plan) = account();
        fake.o2().folder(30, "Viaje", 20);
        fake.o2().files.insert(901, ("otra.jpg".into(), 30));
        let state = MoveState {
            making: Some(10),
            ..MoveState::default()
        };
        assert!(matches!(run(&fake, &plan, state), Err(Stop::Failed(_))));
        assert!(fake.ran("mv").is_empty());
    }

    #[test]
    fn the_session_ending_stops_it_with_what_it_did_kept() {
        let (fake, plan) = account();
        // While making Montaña's copy.
        fake.fault("mkdir -p --json /Destino/Viaje/Montaña", 0, Answer::Session);
        assert_eq!(
            run(&fake, &plan, MoveState::default()).unwrap_err(),
            Stop::Session
        );
        let state = fake.last_save();
        assert_eq!(state.making, Some(12));
        assert_eq!(state.made.len(), 1);
        // Carried on, it makes it then (nothing was there).
        let finished = run(&fake, &plan, state).unwrap();
        assert!(finished.ok, "{}", finished.message);
        assert!(fake.o2().trash.is_empty());
    }

    #[test]
    fn deletes_for_good_only_what_it_emptied() {
        let (fake, plan) = account();
        // A file shows up in S as `rm` comes to it: `rm` (without -r)
        // refuses, the file is moved, and then S goes.
        fake.fault("rm folder:10 ", 0, Answer::AddFile(777, "llegó tarde.jpg"));
        // And the session ends just as S was sent to the trash.
        fake.fault("trash rm folder:10", 0, Answer::Session);
        assert_eq!(
            run(&fake, &plan, MoveState::default()).unwrap_err(),
            Stop::Session
        );
        let state = fake.last_save();
        assert_eq!(state.trashed, [10]);
        assert_eq!(fake.o2().trash, [10]);
        assert_eq!(fake.o2().files[&777].1, 5001);
        // Next run: S is deleted for good first, and that's all.
        let finished = run(&fake, &plan, state).unwrap();
        assert!(finished.ok, "{}", finished.message);
        assert!(fake.o2().trash.is_empty());
        assert_eq!(
            fake.ran("trash"),
            [
                "trash rm folder:12 -y --json",
                "trash rm folder:10 -y --json",
                "trash rm folder:10 -y --json"
            ]
        );
        // Only folders this job emptied: a folder someone else trashed is
        // never touched.
        let (fake, plan) = account();
        fake.o2().trash.push(999);
        run(&fake, &plan, MoveState::default()).unwrap();
        assert_eq!(fake.o2().trash, [999]);
        assert!(!fake.ran("trash").iter().any(|l| l.contains("999")));
    }

    #[test]
    fn a_file_with_a_folders_id_is_that_file() {
        // A file of S with the ID of a folder elsewhere (Cumbre, 13): O2's
        // files and folders number apart. By its typed ID (CLI 2.5.0) the
        // file moves, and the folder stays where it was.
        let (fake, plan) = account();
        fake.o2().files.insert(13, ("nota.txt".into(), 10));
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok, "{}", finished.message);
        assert!(fake.ran("mv").contains(&"mv file:13 folder:5001 --json".to_string()));
        let o2 = fake.o2();
        assert_eq!(o2.files[&13].1, 5001);
        let montana = o2.child_named(5001, "Montaña").unwrap();
        assert_eq!(o2.child_named(montana, "Cumbre"), Some(13));
        assert_eq!(o2.files_in(13), ["IMG_400.jpg"]);
    }

    #[test]
    fn a_folder_trashed_in_part_is_said_not_retried() {
        // `rm folder:<id>` without `-r` refuses a folder with something in
        // it before anything goes; were it still to take part of it to the
        // trash and fail (CLI 2.4.0's `partial_failure`, exit 6, retryable),
        // the move stops and says so: trying again wouldn't undo it.
        let (fake, plan) = account();
        let partly = cli2_fixture("rm-folder-partly-trashed.json")
            .replace("folder:2", "folder:10")
            .replace("[2]", "[10]");
        let partly: Value = serde_json::from_str(&partly).unwrap();
        fake.fault("rm folder:10 ", 0, Answer::Out(partly, 6));
        let Err(Stop::Failed(said)) = run(&fake, &plan, MoveState::default()) else {
            panic!("a stop");
        };
        assert!(
            said.starts_with(
                "Todo lo de «Viaje» está ya en su sitio nuevo, pero al quitar la carpeta vacía \
                 el CLI dice que llevó algo a la papelera antes de fallar"
            ),
            "{said}"
        );
        assert!(said.contains("6 file(s) and 1 folder(s) went to the trash"), "{said}");
        // Tried once, never purged, nothing waited for.
        assert_eq!(fake.ran("rm folder:10 ").len(), 1);
        assert!(!fake.ran("trash").iter().any(|l| l.contains("folder:10")));
        assert!(fake.o2().sleeps.iter().all(|d| *d < transfer::RETRY_DELAYS[0]));
        assert!(!fake.last_save().trashed.contains(&10));
    }

    #[test]
    fn what_may_pass_is_tried_again() {
        let (fake, plan) = account();
        // O2 busy (the CLI says it may pass), and its front giving up
        // waiting (408, which the CLI doesn't call retryable).
        fake.fault(
            "mv file:100 ",
            0,
            Answer::Out(
                error(
                    "mv",
                    "server_error",
                    "API error: Update file failed (status 504 Gateway Timeout)",
                    true,
                    Some(504),
                    7,
                ),
                7,
            ),
        );
        fake.fault(
            "mv file:101 ",
            0,
            Answer::Out(
                error(
                    "mv",
                    "api_error",
                    "API error: Update file failed (status 408 Request Timeout)",
                    false,
                    Some(408),
                    1,
                ),
                1,
            ),
        );
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok, "{}", finished.message);
        let o2 = fake.o2();
        assert_eq!(
            o2.sleeps
                .iter()
                .filter(|d| **d == transfer::RETRY_DELAYS[0])
                .count(),
            2
        );
        assert!(o2.progress.iter().any(|(_, _, note)| {
            note.as_deref()
                .is_some_and(|n| n.starts_with("Ha fallado; reintento 1 de 6"))
        }));
        // A refusal that won't pass stays, and the rest goes on.
        drop(o2);
        let (fake, plan) = account();
        fake.fault(
            "mv file:105 ",
            0,
            Answer::Out(
                error(
                    "mv",
                    "api_error",
                    "API error: Update file failed: Not allowed (MED-1000)",
                    false,
                    Some(400),
                    1,
                ),
                1,
            ),
        );
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(!finished.ok);
        assert!(
            finished
                .message
                .starts_with("1 elemento no se ha podido mover; sigue en «Viaje»"),
            "{}",
            finished.message
        );
        assert!(
            finished.message.contains(
                "\nViaje/IMG_105.jpg: API error: Update file failed: Not allowed (MED-1000)"
            ),
            "{}",
            finished.message
        );
        assert!(fake.o2().folders.contains_key(&10));
        // O2 failing again and again stops the job (to retry later).
        let (fake, plan) = account();
        for nth in 0..=transfer::RETRY_DELAYS.len() {
            fake.fault(
                "mv file:100 ",
                nth,
                Answer::Out(
                    error(
                        "mv",
                        "server_error",
                        "API error (status 503)",
                        true,
                        Some(503),
                        7,
                    ),
                    7,
                ),
            );
        }
        let Err(Stop::Failed(message)) = run(&fake, &plan, MoveState::default()) else {
            panic!("it should stop");
        };
        assert!(message.starts_with("Se ha parado al mover «Viaje/IMG_100.jpg».\nHa fallado 7 veces: API error (status 503)"), "{message}");
    }

    #[test]
    fn waits_for_uploads_into_the_folder() {
        let (fake, plan) = account();
        fake.o2().uploads = 2;
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok);
        let o2 = fake.o2();
        assert_eq!(
            o2.sleeps[..3],
            [UPLOADS_RECHECK, UPLOADS_RECHECK, AFTER_UPLOADS]
        );
        assert!(
            o2.progress.iter().any(|(_, _, note)| note.as_deref()
                == Some("Esperando a que acaben las subidas a «Viaje»…"))
        );
    }

    #[test]
    fn a_listing_behind_an_upload_doesnt_take_the_folder() {
        // An upload of the queue stores a file in S and ends as S, all
        // moved, is listed again: no upload is pending, and O2 doesn't list
        // the file yet (nor does the CLI's `rm`, which looks too).
        let (fake, plan) = account();
        fake.fault("ls folder:10 ", 1, Answer::Upload(777, "recién subida.jpg", 0));
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok, "{}", finished.message);
        {
            let o2 = fake.o2();
            // S didn't go on that listing, the file deleted for good with
            // it: the rest of the time O2 may take was waited, once, S
            // listed again and the file moved.
            assert_eq!(o2.files.get(&777).map(|f| f.1), Some(5001));
            assert_eq!(o2.files.len(), 16, "nothing lost");
            assert!(!o2.folders.contains_key(&10) && o2.trash.is_empty());
            assert_eq!(o2.sleeps, [AFTER_UPLOADS]);
            assert!(o2.progress.iter().any(|(_, _, note)| note.as_deref()
                == Some("Esperando por si O2 aún no lista lo último subido a «Viaje»…")));
        }
        assert_eq!(fake.ran("ls folder:10 ").len(), 4);
        assert_eq!(fake.ran("rm folder:10 ").len(), 1);
        assert_eq!(finished.detail.moved, 15);
        // One that came meanwhile and still runs: waited for, then as long.
        let (fake, plan) = account();
        fake.fault("ls folder:10 ", 1, Answer::Upload(777, "recién subida.jpg", 2));
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok, "{}", finished.message);
        let o2 = fake.o2();
        assert_eq!(o2.sleeps, [UPLOADS_RECHECK, AFTER_UPLOADS]);
        assert_eq!(o2.files.get(&777).map(|f| f.1), Some(5001));
        assert!(!o2.folders.contains_key(&10) && o2.trash.is_empty());
    }

    #[test]
    fn the_destination_gone_or_moved() {
        // Moved since the job was added: the copy goes where it is now.
        let (fake, plan) = account();
        fake.o2().folder(20, "Destino nuevo", 2);
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert_eq!(
            finished.detail.to_path.as_deref(),
            Some("/Fotos/Destino nuevo/Viaje")
        );
        // Gone: nothing moves.
        let (fake, plan) = account();
        fake.o2().folders.remove(&20);
        assert!(
            matches!(run(&fake, &plan, MoveState::default()), Err(Stop::Failed(m)) if m.starts_with("La carpeta de destino «/Destino» ya no está"))
        );
        assert!(fake.ran("mv").is_empty() && fake.ran("mkdir").is_empty());
        // Into the root.
        let (fake, mut plan) = account();
        plan.to_id = None;
        plan.to_path = "/".into();
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok);
        assert_eq!(
            finished.message,
            "Movida a «O2 Cloud» por partes (14 elementos)"
        );
        assert_eq!(finished.detail.to_path.as_deref(), Some("/Viaje"));
    }

    #[test]
    fn moves_files_two_at_a_time() {
        let (fake, plan) = account();
        fake.o2().slow = true;
        let finished = run(&fake, &plan, MoveState::default()).unwrap();
        assert!(finished.ok, "{}", finished.message);
        assert_eq!(fake.o2().most_at_once, PARALLEL_MOVES);
        assert_eq!(fake.o2().files_in(5001).len(), 6);
    }

    #[test]
    fn says_numbers_in_spanish() {
        assert_eq!(thousands(340), "340");
        assert_eq!(thousands(1160), "1.160");
        assert_eq!(thousands(1_234_567), "1.234.567");
        assert_eq!(last_segment("/Fotos/Viaje"), "Viaje");
        assert_eq!(last_segment("/"), "");
    }
}
