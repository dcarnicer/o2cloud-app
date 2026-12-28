//! «Sincronizar carpeta»: the CLI's own `upload-dir --update [--delete]`,
//! as the user asked (2026-12-03: «comportarnos como se comporte la cli»).
//! New and changed files go up (the cloud's old copy to O2's trash); with
//! `--delete`, what the local folder no longer has goes to O2's trash too,
//! within the CLI's own limits. A dry run comes first, for the user to see
//! and confirm. The CLI matches names however their accents are encoded
//! (decomposed on a macOS disk, composed in O2; o2cloud-cli#84, 1.8.2);
//! before, such a folder would all have gone up again, and 0.5.2 refused
//! those syncs.
//!
//! The CLI's output is schema 2 (`cli_schema`): an `item` per file (`rel`,
//! its path in the folder) and per cloud file or folder `--delete` takes
//! (no `rel`), then `end` with the counts and the run's error.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::cli::{self, Waiting};
use crate::cli_schema::{self, Action, CliError, EndEvent, Event, Item, Kind, Reason};
use crate::transfer::{self, Watchdog};
use crate::types::{TransferProgress, null_as_default};

/// How a sync job goes: `--delete` or not, and the most it may move to the
/// trash (what the user saw in the dry run; more, and nothing goes).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SyncSpec {
    #[serde(default)]
    pub delete: bool,
    #[serde(default)]
    pub delete_max: Option<u64>,
    /// When the user approved the deletions (Unix seconds), set as the job
    /// is added. A job from before this had none: it counts as expired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<u64>,
    /// Only files with these extensions (`--ext`, see `file_types`); none,
    /// everything. Never with `delete`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ext: Vec<String>,
}

/// How long an approved `--delete` plan stays good. A job may wait weeks in
/// the queue (a disk away, a pause); the folder changes meanwhile, so what
/// the user saw is no longer what would go to the trash.
pub const PLAN_MAX_AGE_SECS: u64 = 3 * 24 * 60 * 60;

impl SyncSpec {
    /// Whether the approval of the deletions is too old to run them at
    /// `now` (Unix seconds).
    pub fn plan_expired(&self, now: u64) -> bool {
        self.delete
            && self
                .approved_at
                .is_none_or(|at| now.saturating_sub(at) > PLAN_MAX_AGE_SECS)
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// What a dry run says a sync would do.
#[derive(Serialize, Debug, Default, PartialEq)]
pub struct SyncPlan {
    pub upload: u64,
    pub update: u64,
    pub resume: u64,
    pub unchanged: u64,
    /// Older on the disk than in O2: left alone.
    pub older: u64,
    pub new_folders: u64,
    /// With `--delete`: files and folders to the trash (`deleted` +
    /// `deleted_folders`, the CLI's `--delete-max` count is their sum).
    pub delete_files: u64,
    pub delete_folders: u64,
    /// `--delete` entries, as many as `delete_files` + `delete_folders`
    /// counts at the top (a folder counts all it holds).
    pub delete_items: u64,
    /// Some of what goes to the trash, for the question: paths in the
    /// synced folder, a folder's with a final `/`.
    pub delete_examples: Vec<String>,
    /// Beyond O2's limits (over 4 GB parts × 999, …): not sent.
    pub beyond_limits: u64,
    /// Extra identical copies of a file there more than once under its
    /// name, which `--delete` trashes too (not counted by `--delete-max`).
    pub duplicates: u64,
    /// Why `--delete` can't be used for this folder (the CLI refuses it:
    /// nothing to upload, a name O2 changes, a drive's root…); the plan is
    /// then without it.
    pub delete_refused: Option<String>,
    /// With types chosen: the folder has no file of any of them (the CLI
    /// stops there), so there is nothing to sync.
    pub no_matches: bool,
    /// The CLI's warnings (deletions held back, over its limits…).
    pub warnings: Vec<String>,
}

/// An `upload-dir` item: the common fields, and those of a deletion and a
/// dry run.
#[derive(Debug, Default, Deserialize)]
struct SyncItem {
    #[serde(flatten)]
    item: Item,
    /// A deletion's: the files and folders it takes (a folder, itself and
    /// all it holds).
    #[serde(default, deserialize_with = "null_as_default")]
    files: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    folders: u64,
    /// In a dry run, the extra identical copies of the file (their IDs).
    #[serde(default, deserialize_with = "null_as_default")]
    duplicates: Vec<u64>,
}

impl SyncItem {
    /// A cloud file or folder `--delete` takes to the trash (or failed to):
    /// it has no local path.
    fn deletion(&self) -> bool {
        self.item.rel.is_none() && self.item.local.is_none()
    }
}

/// The counts in `upload-dir`'s `end` the app reads. `skipped` counts every
/// reason, so those the app tells apart come from the items.
#[derive(Debug, Default, Deserialize)]
struct SyncSummary {
    #[serde(default, deserialize_with = "null_as_default")]
    uploaded: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    updated: u64,
    /// A dry run's: files in parts to finish.
    #[serde(default, deserialize_with = "null_as_default")]
    resumed: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    new_folders: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    beyond_limits: u64,
    /// With `--delete`: the files and folders it took (or would take).
    #[serde(default, deserialize_with = "null_as_default")]
    deleted: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    deleted_folders: u64,
    /// With `--delete`: why nothing (or not all) went to the trash.
    #[serde(default, deserialize_with = "null_as_default")]
    delete_withheld: Vec<String>,
}

/// What reading a dry run's items has found so far.
#[derive(Debug, Default)]
struct PlanReader {
    plan: SyncPlan,
    /// The cloud path of the folder synced, from a file's `path` and
    /// `rel`: deletions are said within it, as the local files are.
    root: Option<String>,
}

impl PlanReader {
    /// A dry-run item: what it would do with one local file, or (with
    /// `--delete`) one cloud file or folder.
    fn take(&mut self, entry: &SyncItem) {
        let item = &entry.item;
        self.plan.duplicates += entry.duplicates.len() as u64;
        if entry.deletion() {
            if item.action != Some(Action::Deleted) {
                return;
            }
            self.plan.delete_items += entry.files + entry.folders;
            if self.plan.delete_examples.len() < 5
                && let Some(path) = &item.path
            {
                let shown = self
                    .root
                    .as_deref()
                    .and_then(|root| path.strip_prefix(root))
                    .and_then(|rest| rest.strip_prefix('/'))
                    .filter(|rest| !rest.is_empty())
                    .unwrap_or(path);
                let folder = item.kind == Some(Kind::Folder);
                self.plan
                    .delete_examples
                    .push(format!("{shown}{}", if folder { "/" } else { "" }));
            }
            return;
        }
        if self.root.is_none()
            && let (Some(path), Some(rel)) = (&item.path, &item.rel)
        {
            self.root = folder_of(path, rel);
        }
        match (item.action, item.reason) {
            (Some(Action::Skipped), Some(Reason::Same)) => self.plan.unchanged += 1,
            (Some(Action::Skipped), Some(Reason::Older)) => self.plan.older += 1,
            _ => {}
        }
    }

    /// The counts of a dry run's `end`.
    fn take_summary(&mut self, summary: &SyncSummary) {
        let plan = &mut self.plan;
        plan.upload = summary.uploaded;
        plan.update = summary.updated;
        plan.resume = summary.resumed;
        plan.new_folders = summary.new_folders;
        plan.beyond_limits = summary.beyond_limits;
        plan.delete_files = summary.deleted;
        plan.delete_folders = summary.deleted_folders;
    }
}

/// The cloud folder a file synced to `path` is in, `rel` being its path in
/// the local folder: `path` without as many steps as `rel` has (so it
/// doesn't matter how either encodes its accents).
fn folder_of(path: &str, rel: &str) -> Option<String> {
    let mut folder = path.trim_end_matches('/');
    for _ in rel.split('/').filter(|step| !step.is_empty()) {
        folder = &folder[..folder.rfind('/')?];
    }
    Some(folder.to_string())
}

/// The CLI's arguments for a sync of `local` into the O2 folder `folder_id`
/// (`None`, the root). What the app relies on always goes, whatever the
/// user's config.toml of the CLI says: `--on-conflict fail` (with
/// `--update` there are no conflicts, but nothing is uploaded twice if
/// there were) and `-j` (`transfer::DIR_JOBS`). The dry run and the job
/// both come through here, so what is shown is what is done.
fn sync_args(
    local: &Path,
    folder_id: Option<u64>,
    spec: &SyncSpec,
    dry_run: bool,
) -> Result<Vec<String>, String> {
    crate::file_types::check(&spec.ext, spec.delete)?;
    let mut args = vec![
        "upload-dir".to_string(),
        local.to_string_lossy().into_owned(),
        "--update".to_string(),
    ];
    if let Some(id) = folder_id {
        args.extend(["-f".to_string(), crate::target::folder(id)]);
    }
    args.extend([
        "--on-conflict".to_string(),
        "fail".to_string(),
        "-j".to_string(),
        transfer::DIR_JOBS.to_string(),
    ]);
    crate::file_types::push_ext(&mut args, &spec.ext);
    if spec.delete {
        args.push("--delete".into());
        if let Some(max) = spec.delete_max {
            args.extend(["--delete-max".to_string(), max.to_string()]);
        }
    }
    if dry_run {
        args.push("--dry-run".into());
    }
    args.push("--json-lines".into());
    Ok(args)
}

/// What syncing `local` into the O2 folder `folder_id` would do, with
/// `--delete` to see what it would take to the trash. Nothing changes.
pub async fn plan(
    app: &AppHandle,
    cli_path: &Path,
    local: &Path,
    folder_id: Option<u64>,
    delete: bool,
    ext: &[String],
) -> Result<SyncPlan, String> {
    // Refused here too: the error below mustn't be taken for the CLI
    // refusing `--delete`, and the plan made again without it.
    crate::file_types::check(ext, delete)?;
    match dry_run(app, cli_path, local, folder_id, delete, ext).await {
        // Some checks the CLI makes only with `--delete` (an empty folder,
        // a name O2 changes, a drive's root): the sync can still go without.
        Err(err) if delete && err.contains("--delete") => {
            let mut plan = dry_run(app, cli_path, local, folder_id, false, ext).await?;
            plan.delete_refused = Some(err);
            Ok(plan)
        }
        Err(err) if !ext.is_empty() && err == NOTHING_OF_THOSE_TYPES => Ok(SyncPlan {
            no_matches: true,
            ..SyncPlan::default()
        }),
        other => other,
    }
}

const NOTHING_OF_THOSE_TYPES: &str =
    "En la carpeta no hay ningún archivo de los tipos elegidos.";

/// The error of a run of `upload-dir`, as the app says it: an ended
/// session is `SESSION_EXPIRED`; O2's limit of folders is explained.
fn run_error(error: &CliError) -> String {
    if error.session_ended() {
        return cli::SESSION_EXPIRED.into();
    }
    // `--ext` with no such file in the folder: «no .jpg, .png files in …».
    if error.code == "not_found"
        && error.message.contains("no .")
        && error.message.contains(" files in ")
    {
        return NOTHING_OF_THOSE_TYPES.into();
    }
    let mut message = error.message_for_app();
    // The CLI keeps O2's codes out of some messages: the explanation looks
    // for this one in the text.
    if let Some(code) = error.sapi_code.as_deref().filter(|c| !message.contains(c)) {
        message = format!("{message} ({code})");
    }
    crate::commands::explain_folder_limit(&message)
}

/// The error of a run that ended without saying why on stdout (it couldn't
/// start, or was killed): what it said on stderr, or its exit code.
fn unexplained(exit: &cli::CliExit) -> String {
    match cli::error_detail(&exit.output.stderr) {
        "" => format!(
            "El CLI terminó con el código {} sin decir por qué.",
            exit.code
        ),
        detail => detail.to_string(),
    }
}

/// Read a dry run's output (`--json-lines`): its plan, or why it failed.
fn read_dry_run(lines: &[String], exit: &cli::CliExit) -> Result<SyncPlan, String> {
    let mut reader = PlanReader::default();
    let mut end: Option<EndEvent<SyncSummary>> = None;
    let mut unread = None;
    for line in lines.iter().filter(|line| line.starts_with('{')) {
        match cli_schema::parse_event::<SyncItem, SyncSummary>(line) {
            Ok(Event::Item(item)) => reader.take(&item),
            Ok(Event::End(last)) => end = Some(last),
            Ok(_) => {}
            Err(error) => {
                unread.get_or_insert(error);
            }
        }
    }
    match end {
        Some(EndEvent {
            error: Some(error), ..
        }) => Err(run_error(&error)),
        Some(end) if exit.code == 0 => {
            reader.take_summary(&end.summary);
            reader.plan.warnings = warnings(&exit.output.stderr);
            Ok(reader.plan)
        }
        _ => Err(unread.unwrap_or_else(|| unexplained(exit))),
    }
}

/// The CLI's warnings on stderr (`⚠ …`): deletions held back, over its
/// limits…
fn warnings(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter_map(|line| line.trim().strip_prefix("⚠ "))
        .map(str::to_string)
        .collect()
}

async fn dry_run(
    app: &AppHandle,
    cli_path: &Path,
    local: &Path,
    folder_id: Option<u64>,
    delete: bool,
    ext: &[String],
) -> Result<SyncPlan, String> {
    let spec = SyncSpec {
        delete,
        delete_max: None,
        approved_at: None,
        ext: ext.to_vec(),
    };
    let args = sync_args(local, folder_id, &spec, true)?;
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let exit = cli::run_lines(app, cli_path, &args, events, |_| {
        std::ops::ControlFlow::Continue(())
    })
    .await?;
    let mut lines = Vec::new();
    while let Ok(line) = received.try_recv() {
        lines.push(line);
    }
    read_dry_run(&lines, &exit)
}

const EXPIRED_PLAN: &str = "la aprobación del borrado tiene más de 3 días y la carpeta puede haber cambiado; \
     sincroniza la carpeta de nuevo para revisar y aprobar lo que se quitaría";

/// What a sync run has done so far (`upload-dir --json-lines`).
#[derive(Debug, Default)]
struct Progress {
    started: bool,
    files_total: u64,
    bytes_total: u64,
    files_done: u64,
    uploaded: u64,
    updated: u64,
    unchanged: u64,
    older: u64,
    deleted: u64,
    deleted_folders: u64,
    /// Files the run didn't get to: the session ended first (items with
    /// `session_expired`). Not failures: they go when it carries on.
    not_done: u64,
    bytes_finished: u64,
    /// Bytes so far of each file going up, by its path in the folder
    /// (`rel`): with `-j`, several at once.
    in_flight: HashMap<String, u64>,
    failed: Vec<String>,
    /// Why the CLI moved nothing (or not all) to the trash
    /// (`delete_withheld`).
    withheld: Option<String>,
    /// A wait since the last look, and what for.
    waiting: Option<Waiting>,
    /// The run's error (`end`).
    error: Option<CliError>,
}

impl Progress {
    /// Take one line of the CLI's stdout. Whether it was an event.
    fn take(&mut self, line: &str) -> bool {
        let Ok(event) = cli_schema::parse_event::<SyncItem, SyncSummary>(line) else {
            return false;
        };
        match event {
            Event::Start(start) => {
                self.started = true;
                self.files_total = start.files.unwrap_or(0);
                self.bytes_total = start.bytes.unwrap_or(0);
            }
            Event::Progress(progress) => {
                if let Some(rel) = progress.rel.or(progress.local) {
                    self.in_flight.insert(rel, progress.bytes);
                }
            }
            Event::Waiting(waiting) => self.wait(Waiting::of(&waiting)),
            // Several come before the first `waiting` (an update sets the
            // old copy aside before sending the new one).
            Event::Retry(retry) if retry.reason == "validating" => self.wait(Waiting::Validating),
            Event::Item(item) => self.take_item(item),
            Event::End(end) => self.take_end(end),
            // A retry, a phase: it's alive.
            Event::Retry(_) | Event::Phase(_) | Event::Unknown => {}
        }
        true
    }

    /// A wait the CLI announced. One for a file O2 didn't answer, not yet
    /// looked at, keeps its patience: with `-j`, another file's wait can
    /// come right after it.
    fn wait(&mut self, wait: Waiting) {
        if !(wait == Waiting::Validating
            && matches!(self.waiting, Some(Waiting::Unanswered { .. })))
        {
            self.waiting = Some(wait);
        }
    }

    fn take_item(&mut self, entry: SyncItem) {
        let item = &entry.item;
        let error = || match &item.error {
            Some(error) => transfer::explain(error),
            // A conflict (not with `--update`) says it in `existing`.
            None if item.action == Some(Action::Conflict) => format!(
                "ya hay uno de otro tamaño en {}",
                crate::service::of_work().short()
            ),
            None => "error".to_string(),
        };
        // `--delete`: a cloud file or folder (with what it held).
        if entry.deletion() {
            if item.action == Some(Action::Deleted) {
                self.deleted += entry.files;
                self.deleted_folders += entry.folders;
            } else {
                let path = item.path.as_deref().unwrap_or("?");
                self.failed.push(format!("{path}: {}", error()));
            }
            return;
        }
        let rel = item
            .rel
            .clone()
            .or_else(|| item.local.clone())
            .unwrap_or_default();
        self.in_flight.remove(&rel);
        match item.action {
            Some(Action::Uploaded) => self.uploaded += 1,
            Some(Action::Updated) => self.updated += 1,
            Some(Action::Skipped) if item.reason == Some(Reason::Older) => self.older += 1,
            // The same, empty (O2 refuses empty images)…
            Some(Action::Skipped) => self.unchanged += 1,
            // Not started: the session ended first.
            Some(Action::Failed)
                if item
                    .error
                    .as_ref()
                    .is_some_and(|e| e.session_ended() || e.code == "not_done") =>
            {
                self.not_done += 1;
                return;
            }
            _ => {
                self.files_done += 1;
                self.failed.push(format!("{rel}: {}", error()));
                return;
            }
        }
        self.files_done += 1;
        self.bytes_finished += item.size.unwrap_or(0);
    }

    fn take_end(&mut self, end: EndEvent<SyncSummary>) {
        let withheld = end.summary.delete_withheld;
        if !withheld.is_empty() {
            self.withheld = Some(withheld.join("; "));
        }
        self.error = end.error;
    }

    fn bytes_done(&self) -> u64 {
        let done = self.bytes_finished + self.in_flight.values().sum::<u64>();
        done.min(self.bytes_total.max(self.bytes_finished))
    }

    fn message(&self) -> String {
        if self.started {
            format!(
                "{} de {} {}",
                self.files_done,
                self.files_total,
                crate::commands::files_noun(self.files_total)
            )
        } else {
            "Comparando con O2…".into()
        }
    }

    /// How the run ended, from its exit code and error: the outcome (the
    /// files that failed listed in it), or why there is none.
    fn outcome(&mut self, exit: &cli::CliExit) -> Result<SyncOutcome, String> {
        match &self.error {
            None if exit.code == 0 => {}
            None => return Err(unexplained(exit)),
            // The rest go after logging in again.
            Some(error) if error.session_ended() => return Err(cli::SESSION_EXPIRED.into()),
            // Some files failed or were conflicts, or `--delete` was held
            // back or failed (exit 6, which wins over 5): the rest is done,
            // and the outcome says what wasn't.
            Some(error) if error.code == "partial_failure" || error.code == "conflict" => {}
            Some(error) if error.cancelled() => {
                return Err("Se ha detenido la sincronización.".into());
            }
            Some(error) => return Err(run_error(error)),
        }
        Ok(SyncOutcome {
            files: self.files_total,
            uploaded: self.uploaded,
            updated: self.updated,
            unchanged: self.unchanged,
            older: self.older,
            deleted: self.deleted,
            deleted_folders: self.deleted_folders,
            failed: std::mem::take(&mut self.failed),
            withheld: self.withheld.take(),
        })
    }
}

/// How a sync ended.
#[derive(Serialize, Debug, Default)]
pub struct SyncOutcome {
    pub files: u64,
    pub uploaded: u64,
    pub updated: u64,
    pub unchanged: u64,
    pub older: u64,
    pub deleted: u64,
    pub deleted_folders: u64,
    pub failed: Vec<String>,
    /// Why nothing went to the trash, if the CLI held it back.
    pub withheld: Option<String>,
}

/// What the job says when it's over: the first failure, deletions held
/// back, or what it did.
pub fn outcome_message(outcome: &SyncOutcome) -> String {
    if let Some(first) = outcome.failed.first() {
        // A folder `--delete` couldn't take to the trash at once (FOL-1036)
        // is said first, with what to do.
        let first = outcome
            .failed
            .iter()
            .find(|failed| failed.contains(crate::move_parts::TOO_MANY_ITEMS))
            .map_or_else(
                || first.clone(),
                |failed| crate::commands::explain_delete_error(failed),
            );
        return format!(
            "No se pudieron sincronizar {} elementos\n{first}",
            outcome.failed.len()
        );
    }
    match &outcome.withheld {
        Some(why) => format!(
            "{}; no se ha quitado nada de O2: {why}",
            done_message(outcome)
        ),
        None => done_message(outcome),
    }
}

/// What the row says once a sync is over.
pub fn done_message(outcome: &SyncOutcome) -> String {
    let mut parts = vec![format!("{} subidos", outcome.uploaded)];
    if outcome.updated > 0 {
        parts.push(format!("{} actualizados", outcome.updated));
    }
    if outcome.unchanged > 0 {
        parts.push(format!("{} ya estaban", outcome.unchanged));
    }
    if outcome.older > 0 {
        parts.push(format!("{} más nuevos en O2 (no se tocan)", outcome.older));
    }
    if outcome.deleted + outcome.deleted_folders > 0 {
        parts.push(format!(
            "{} archivos y {} carpetas a la papelera",
            outcome.deleted, outcome.deleted_folders
        ));
    }
    format!("Sincronizada: {}", parts.join(", "))
}

/// Sync `local` into the O2 folder `folder_id` as the job `transfer_id`.
pub async fn run(
    app: &AppHandle,
    cli_path: &Path,
    local: &Path,
    folder_id: Option<u64>,
    spec: &SyncSpec,
    transfer_id: &str,
    name: &str,
) -> Result<SyncOutcome, String> {
    let row = |progress: &Progress, phase: &str, message: String| TransferProgress {
        id: transfer_id.into(),
        kind: "upload".into(),
        name: name.into(),
        phase: phase.into(),
        current: progress.files_done,
        total: progress.files_total,
        bytes_done: progress.bytes_done(),
        bytes_total: progress.bytes_total,
        message,
    };
    let mut progress = Progress::default();
    transfer::emit(app, row(&progress, "upload", progress.message()));
    // Before an expired approval drops `delete` below: types and removing
    // together are an error, however old.
    crate::file_types::check(&spec.ext, spec.delete)?;
    // A stale approval doesn't delete: the files still go up, and what to
    // trash is asked again (a new sync shows the folder as it is now).
    let expired = spec.plan_expired(now_secs());
    let spec = &SyncSpec {
        delete: spec.delete && !expired,
        ..spec.clone()
    };
    let args = sync_args(local, folder_id, spec, false)?;
    let (events, mut lines) = tokio::sync::mpsc::unbounded_channel();
    let mut watchdog = Watchdog::new();
    let mut limit = transfer::WAITING_LIMIT;
    let exit = cli::run_lines(app, cli_path, &args, events, |_| {
        let mut changed = false;
        while let Ok(line) = lines.try_recv() {
            changed |= progress.take(&line);
        }
        if let Some(waiting) = progress.waiting.take() {
            // O2 didn't answer a part (the CLI looks for it up to 20 min),
            // or is checking a recent copy an update replaces.
            let (patience, message) = match waiting {
                Waiting::Unanswered { patience } => (
                    patience,
                    "O2 no ha contestado al recibir un archivo; esperando a que aparezca…",
                ),
                Waiting::Validating => (
                    Duration::ZERO,
                    "O2 está comprobando una copia reciente; esperando…",
                ),
            };
            limit = limit.max(patience + Duration::from_secs(5 * 60));
            watchdog.moved();
            transfer::emit(app, row(&progress, "upload", message.into()));
        } else if changed {
            watchdog.moved();
            transfer::emit(app, row(&progress, "upload", progress.message()));
        }
        // Comparing a large folder with O2 takes a while before the first
        // event, and each part O2's answer; the CLI gives up dead
        // connections itself. This is the last resort.
        watchdog.check(limit)
    })
    .await?;
    while let Ok(line) = lines.try_recv() {
        progress.take(&line);
    }
    let mut outcome = progress.outcome(&exit)?;
    if expired {
        outcome.withheld = Some(EXPIRED_PLAN.into());
    }
    let phase = if outcome.failed.is_empty() && outcome.withheld.is_none() {
        "done"
    } else {
        "error"
    };
    transfer::emit(app, row(&progress, phase, outcome_message(&outcome)));
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_expires() {
        let at = 1_000_000;
        let spec = |delete, approved_at| SyncSpec {
            delete,
            delete_max: Some(3),
            approved_at,
            ext: Vec::new(),
        };
        assert!(!spec(true, Some(at)).plan_expired(at + PLAN_MAX_AGE_SECS));
        assert!(spec(true, Some(at)).plan_expired(at + PLAN_MAX_AGE_SECS + 1));
        // A job from before the stamp, or a clock gone back.
        assert!(spec(true, None).plan_expired(at));
        assert!(!spec(true, Some(at + 10)).plan_expired(at));
        // Nothing to delete, nothing to expire.
        assert!(!spec(false, None).plan_expired(at));
        // Old queue.json: no `approved_at` loads, and isn't saved back empty.
        let old: SyncSpec = serde_json::from_str(r#"{"delete":true,"delete_max":3}"#).unwrap();
        assert_eq!(old.approved_at, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("approved_at"));
    }

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2/transfers")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn exit(code: i32, stderr: &str) -> cli::CliExit {
        cli::CliExit {
            code,
            output: cli::CliOutput {
                // `run_lines` sends stdout to the caller, line by line.
                stdout: String::new(),
                stderr: stderr.into(),
            },
        }
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    /// A CLI 2.2.0 dry run as `dry_run` reads it, with its exit code.
    fn dry(name: &str, code: i32) -> Result<SyncPlan, String> {
        read_dry_run(&lines(&fixture(name)), &exit(code, ""))
    }

    /// A CLI 2.2.0 real run, its lines through `Progress::take` as `run`
    /// takes them, and how it ended.
    fn run_of(text: &str, code: i32) -> (Progress, Result<SyncOutcome, String>) {
        let mut progress = Progress::default();
        for line in text.lines() {
            assert!(progress.take(line), "{line}");
            // What the row shows is never past the total.
            assert!(progress.bytes_done() <= progress.bytes_total.max(progress.bytes_finished));
        }
        let outcome = progress.outcome(&exit(code, ""));
        (progress, outcome)
    }

    /// The CLI's dry run and real run of a sync against a real account,
    /// read as the app reads them: a folder with its accents decomposed
    /// (NFD) where O2 has them composed is the same folder (o2cloud-cli#84:
    /// nothing to upload again); a changed file is updated and a deleted
    /// one goes to the trash with `--delete`. It works in
    /// `/o2app-live-sync`, deleted for good at the end. Run with
    /// `O2CLOUD_LIVE_CLI=<o2cloud 2.5.0+> cargo test live_sync -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn live_sync() {
        use unicode_normalization::UnicodeNormalization;
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[String]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        };
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        // Read as `plan` reads it.
        let dry = |local: &Path, folder: u64, delete: bool| -> SyncPlan {
            let spec = SyncSpec {
                delete,
                ..SyncSpec::default()
            };
            let (code, stdout, stderr) = run(&sync_args(local, Some(folder), &spec, true).unwrap());
            read_dry_run(&lines(&stdout), &exit(code, &stderr)).unwrap()
        };

        let (code, out, _) = run(&s(&["mkdir", "-p", "/o2app-live-sync", "--json"]));
        assert_eq!(code, 0, "{out}");
        let created: cli_schema::Envelope<Item> = cli_schema::parse_envelope(&out).unwrap();
        let folder = created.items.last().and_then(Item::id).unwrap();
        let tmp = std::env::temp_dir().join(format!("o2app-sync-{}", std::process::id()));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // O2 gets «canción» composed, from a first upload.
            let nfc: String = "canci\u{f3}n".nfc().collect();
            let first = tmp.join("nfc").join("disco");
            std::fs::create_dir_all(first.join(&nfc)).unwrap();
            std::fs::write(first.join(&nfc).join("a.txt"), "hola").unwrap();
            std::fs::write(first.join("b.txt"), "uno").unwrap();
            std::fs::write(first.join("c.txt"), "se borrará").unwrap();
            let (code, _, _) = run(&sync_args(
                &first,
                Some(folder),
                &SyncSpec::default(),
                false,
            )
            .unwrap());
            assert_eq!(code, 0);
            // O2 lists a new upload some seconds later.
            std::thread::sleep(Duration::from_secs(15));

            // The same folder with the accent decomposed: the same to the
            // CLI, nothing to upload again.
            let nfd: String = nfc.nfd().collect();
            let second = tmp.join("nfd").join("disco");
            std::fs::create_dir_all(second.join(&nfd)).unwrap();
            std::fs::write(second.join(&nfd).join("a.txt"), "hola").unwrap();
            // With the date of the one uploaded: newer, `--update` would
            // send it again, as it should.
            let date = std::fs::metadata(first.join(&nfc).join("a.txt"))
                .and_then(|m| m.modified())
                .unwrap();
            std::fs::File::options()
                .write(true)
                .open(second.join(&nfd).join("a.txt"))
                .and_then(|f| f.set_modified(date))
                .unwrap();
            let plan = dry(&second, folder, false);
            println!("NFD plan: {plan:?}");
            assert_eq!(
                (plan.upload, plan.new_folders, plan.unchanged),
                (0, 0, 1),
                "{plan:?}"
            );

            // Back on the first: a changed file, a new one, one deleted.
            std::fs::write(first.join("b.txt"), "dos, más largo").unwrap();
            std::fs::write(first.join("d.txt"), "nuevo").unwrap();
            std::fs::remove_file(first.join("c.txt")).unwrap();
            let plan = dry(&first, folder, true);
            println!("plan: {plan:?}");
            assert_eq!(
                (plan.upload, plan.update, plan.delete_items),
                (1, 1, 1),
                "{plan:?}"
            );
            assert_eq!(plan.delete_examples, ["c.txt"]);
            let spec = SyncSpec {
                delete: true,
                delete_max: Some(plan.delete_items),
                ..SyncSpec::default()
            };
            let (code, stdout, stderr) = run(&sync_args(&first, Some(folder), &spec, false).unwrap());
            let mut progress = Progress::default();
            for line in stdout.lines() {
                progress.take(line);
            }
            println!("run: {progress:?}");
            let outcome = progress.outcome(&exit(code, &stderr)).unwrap();
            assert_eq!(code, 0, "{stderr}");
            assert_eq!(
                (outcome.uploaded, outcome.updated, outcome.deleted),
                (1, 1, 1)
            );
            assert!(outcome.failed.is_empty());
        }));
        // To the trash, and out of it.
        let _ = run(&s(&["rm", "-r", "-y", "/o2app-live-sync"]));
        let target = format!("folder:{folder}");
        for _ in 0..10 {
            std::thread::sleep(Duration::from_secs(3));
            if run(&s(&["trash", "rm", &target, "-y", "--json"])).0 != 3 {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn builds_the_clis_arguments() {
        let local = Path::new("/Volumes/X/fotos");
        let only = SyncSpec::default();
        // `--on-conflict fail` and `-j 2` always: a config.toml of the
        // user's CLI mustn't change them. The folder by its typed ID.
        assert_eq!(
            sync_args(local, Some(7), &only, true).unwrap(),
            [
                "upload-dir",
                "/Volumes/X/fotos",
                "--update",
                "-f",
                "folder:7",
                "--on-conflict",
                "fail",
                "-j",
                "2",
                "--dry-run",
                "--json-lines"
            ]
        );
        let mirror = SyncSpec {
            delete: true,
            delete_max: Some(12),
            ..SyncSpec::default()
        };
        assert_eq!(
            sync_args(local, None, &mirror, false).unwrap(),
            [
                "upload-dir",
                "/Volumes/X/fotos",
                "--update",
                "--on-conflict",
                "fail",
                "-j",
                "2",
                "--delete",
                "--delete-max",
                "12",
                "--json-lines"
            ]
        );
    }

    #[test]
    fn chosen_types_go_in_the_dry_run_and_in_the_job() {
        let local = Path::new("/Volumes/X/fotos");
        let photos = SyncSpec {
            ext: vec!["jpg".into(), "mp4".into()],
            ..SyncSpec::default()
        };
        for dry_run in [true, false] {
            let args = sync_args(local, Some(7), &photos, dry_run).unwrap();
            let at = args.iter().position(|a| a == "--ext").unwrap();
            assert_eq!(args[at + 1], "jpg,mp4");
            assert!(!args.iter().any(|a| a == "--delete"));
            // Without types, not a word about them.
            let all = sync_args(local, Some(7), &SyncSpec::default(), dry_run).unwrap();
            assert!(!all.iter().any(|a| a == "--ext"));
        }
        let both = SyncSpec {
            delete: true,
            delete_max: Some(2),
            ..photos.clone()
        };
        assert_eq!(
            sync_args(local, Some(7), &both, false),
            Err(crate::file_types::NO_DELETE_WITH_TYPES.to_string())
        );
    }

    #[test]
    fn a_saved_sync_keeps_its_types_and_an_old_one_has_none() {
        let old: SyncSpec = serde_json::from_str(r#"{"delete":false,"delete_max":null}"#).unwrap();
        assert!(old.ext.is_empty());
        assert!(!serde_json::to_string(&old).unwrap().contains("ext"));
        let photos = SyncSpec {
            ext: vec!["jpg".into()],
            ..SyncSpec::default()
        };
        let saved = serde_json::to_string(&photos).unwrap();
        assert_eq!(serde_json::from_str::<SyncSpec>(&saved).unwrap(), photos);
    }

    #[test]
    fn a_folder_with_none_of_the_types_is_said_in_spanish() {
        let end = fixture("upload-dir-delete-refused.jsonl");
        let line = end.lines().find(|l| l.contains(r#""event":"end""#)).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(line).unwrap();
        value["error"]["code"] = "not_found".into();
        value["error"]["message"] = "Not found: no .jpg, .mp4 files in /x/fotos".into();
        assert_eq!(
            read_dry_run(&[value.to_string()], &exit(3, "")),
            Err(NOTHING_OF_THOSE_TYPES.to_string())
        );
    }

    #[test]
    fn reads_a_dry_run() {
        // New (one in a new folder), changed, the same, older, empty.
        let plan = dry("upload-dir-dry-run.jsonl", 0).unwrap();
        assert_eq!(
            (plan.upload, plan.update, plan.resume, plan.new_folders),
            (2, 1, 0, 1)
        );
        // `skipped` counts them all: same and older are told by the items.
        assert_eq!((plan.unchanged, plan.older), (1, 1));
        assert_eq!(
            (plan.delete_items, plan.beyond_limits, plan.duplicates),
            (0, 0, 0)
        );
        assert!(plan.delete_examples.is_empty() && plan.delete_refused.is_none());
        // A file in parts to finish.
        let plan = dry("upload-dir-dry-run-resume.jsonl", 0).unwrap();
        assert_eq!((plan.resume, plan.upload), (1, 0));
        // A file there twice, alike: `--delete` trashes the extra copy.
        let plan = dry("upload-dir-dry-run-duplicates.jsonl", 0).unwrap();
        assert_eq!((plan.duplicates, plan.unchanged), (1, 2));
    }

    #[test]
    fn reads_what_delete_would_take() {
        // A file, and a folder with what it holds: said within the folder
        // synced, as the files are (their cloud `path` is the whole path).
        let mut plan = dry("upload-dir-dry-run-delete.jsonl", 0).unwrap();
        assert_eq!((plan.delete_files, plan.delete_folders), (2, 1));
        assert_eq!(plan.delete_items, 3);
        plan.delete_examples.sort();
        assert_eq!(plan.delete_examples, ["gone.txt", "oldsub/"]);
        assert_eq!(
            (plan.upload, plan.update, plan.unchanged, plan.older),
            (2, 1, 1, 1)
        );
        // `--json` says the same, in one object.
        let envelope: cli_schema::Envelope<SyncItem, SyncSummary> =
            cli_schema::parse_envelope(&fixture("upload-dir-dry-run-delete.json")).unwrap();
        assert_eq!(envelope.dry_run, Some(true));
        let mut reader = PlanReader::default();
        for item in &envelope.items {
            reader.take(item);
        }
        reader.take_summary(&envelope.summary);
        reader.plan.delete_examples.sort();
        assert_eq!(reader.plan, plan);
        // Before any file says where the folder is, the whole path.
        let mut reader = PlanReader::default();
        let text = fixture("upload-dir-dry-run-delete.jsonl");
        let gone = text
            .lines()
            .find(|l| l.contains(r#""name":"gone.txt""#))
            .unwrap();
        let Ok(Event::Item(item)) = cli_schema::parse_event::<SyncItem, SyncSummary>(gone) else {
            panic!("an item");
        };
        reader.take(&item);
        assert_eq!(reader.plan.delete_examples, ["/Fotos/pics/gone.txt"]);
    }

    #[test]
    fn finds_the_folder_synced() {
        assert_eq!(
            folder_of("/Fotos/pics/sub/deep.txt", "sub/deep.txt").as_deref(),
            Some("/Fotos/pics")
        );
        assert_eq!(
            folder_of("/Fotos/pics/a.txt", "a.txt").as_deref(),
            Some("/Fotos/pics")
        );
        // Into the root.
        assert_eq!(folder_of("/pics/a.txt", "a.txt").as_deref(), Some("/pics"));
        assert_eq!(folder_of("/a.txt", "a/b/c.txt"), None);
    }

    #[test]
    fn a_dry_run_that_refuses_delete_says_why() {
        // An empty folder with `--delete`: refused (exit 2), with words
        // that name it, so the plan is made again without it.
        let err = dry("upload-dir-delete-refused.jsonl", 2).unwrap_err();
        assert!(err.contains("--delete"), "{err}");
        assert!(err.contains("has no files to upload"), "{err}");
        // Cut short (no `end`): what stderr said.
        let text = fixture("upload-dir-dry-run.jsonl");
        let cut: Vec<String> = text
            .lines()
            .filter(|l| !l.starts_with(r#"{"event":"end""#))
            .map(str::to_string)
            .collect();
        assert_eq!(
            read_dry_run(&cut, &exit(-1, "")).unwrap_err(),
            "El CLI terminó con el código -1 sin decir por qué."
        );
        // The CLI's warnings come from stderr.
        let plan = read_dry_run(
            &lines(&fixture("upload-dir-dry-run.jsonl")),
            &exit(0, "→ Comparing\n⚠ --delete would move 7 of the cloud folder's 9 files to the trash, more than half\n"),
        )
        .unwrap();
        assert_eq!(plan.warnings.len(), 1);
        assert!(plan.warnings[0].contains("more than half"));
    }

    #[test]
    fn reads_a_run() {
        // Uploaded × 2 (one into a new folder), updated, the same, older,
        // empty; in the order they ended.
        let (progress, outcome) = run_of(&fixture("upload-dir-update.jsonl"), 0);
        let outcome = outcome.unwrap();
        assert_eq!(
            (
                outcome.uploaded,
                outcome.updated,
                outcome.unchanged,
                outcome.older
            ),
            (2, 1, 2, 1)
        );
        assert_eq!((outcome.files, progress.files_done), (6, 6));
        assert!(outcome.failed.is_empty() && outcome.withheld.is_none());
        assert_eq!(progress.bytes_done(), 20);
        assert!(progress.in_flight.is_empty());
        assert_eq!(
            done_message(&outcome),
            "Sincronizada: 2 subidos, 1 actualizados, 2 ya estaban, 1 más nuevos en O2 (no se tocan)"
        );
        // The same twice, alike: the extra copy to the trash.
        let (_, outcome) = run_of(&fixture("upload-dir-duplicates.jsonl"), 0);
        assert_eq!(outcome.unwrap().unchanged, 2);
    }

    #[test]
    fn follows_files_going_up_at_once() {
        // Two files at once (`-j`): progress by `rel`, interleaved (how
        // many lines and their bytes vary: not compared).
        let mut progress = Progress::default();
        for line in fixture("upload-dir-progress.jsonl").lines() {
            progress.take(line);
            assert!(
                progress
                    .in_flight
                    .keys()
                    .all(|rel| rel == "a.mp4" || rel == "sub/b.mp4")
            );
            assert!(progress.bytes_done() <= 600_000);
        }
        assert!(progress.in_flight.is_empty());
        assert_eq!((progress.uploaded, progress.bytes_done()), (2, 600_000));
    }

    #[test]
    fn reads_what_delete_took() {
        let (_, outcome) = run_of(&fixture("upload-dir-update-delete.jsonl"), 0);
        let outcome = outcome.unwrap();
        // A file, and a folder with the file it held.
        assert_eq!((outcome.deleted, outcome.deleted_folders), (2, 1));
        assert_eq!((outcome.uploaded, outcome.updated), (2, 1));
        assert!(outcome.withheld.is_none() && outcome.failed.is_empty());
        assert!(outcome_message(&outcome).ends_with("2 archivos y 1 carpetas a la papelera"));
        // A deletion that failed: it isn't a file of the folder.
        let text = fixture("upload-dir-update-delete.jsonl");
        let folder = text
            .lines()
            .find(|l| l.contains(r#""kind":"folder""#))
            .unwrap();
        let failed = folder.replace(
            r#""action":"deleted""#,
            r#""action":"failed","error":{"code":"api_error","message":"API error: Delete failed: (FOL-1036)","retryable":false,"status":null,"sapi_code":"FOL-1036"}"#,
        );
        let mut progress = Progress::default();
        progress.take(&failed);
        assert_eq!(progress.files_done, 0);
        assert_eq!(
            progress.failed,
            ["/Fotos/pics/oldsub: API error: Delete failed: (FOL-1036)"]
        );
    }

    #[test]
    fn a_failed_upload_holds_delete_back() {
        // One refused (400): no deletions, `delete_withheld` (a list),
        // exit 6. The rest is done; the job says what wasn't.
        let (_, outcome) = run_of(&fixture("upload-dir-delete-withheld.jsonl"), 6);
        let outcome = outcome.unwrap();
        assert_eq!(outcome.failed.len(), 1);
        assert!(
            outcome.failed[0].starts_with("new.txt: API error: Upload failed (status 400"),
            "{:?}",
            outcome.failed
        );
        assert!(
            outcome
                .withheld
                .as_deref()
                .is_some_and(|w| w.starts_with("nothing moved to the trash, as 1 file(s) failed"))
        );
        assert_eq!(
            (outcome.deleted, outcome.uploaded, outcome.updated),
            (0, 1, 1)
        );
        assert!(
            outcome_message(&outcome)
                .starts_with("No se pudieron sincronizar 1 elementos\nnew.txt: ")
        );
        // Conflicts (not with `--update`, but if so): listed, not a failed
        // run (exit 5; 6 would win over it).
        let (_, outcome) = run_of(&fixture("upload-dir-conflict.jsonl"), 5);
        let mut failed = outcome.unwrap().failed;
        failed.sort();
        assert_eq!(
            failed,
            [
                "changed.txt: ya hay uno de otro tamaño en O2",
                "old.txt: ya hay uno de otro tamaño en O2"
            ]
        );
    }

    #[test]
    fn a_tmp_file_is_left_out_and_holds_delete_back() {
        // CLI 2.4.2 doesn't send a file whose name ends in .tmp: the dry
        // run counts it beyond the limits, among what goes up as planned…
        let plan = dry("upload-dir-tmp-dry-run.jsonl", 0).unwrap();
        assert_eq!(plan.beyond_limits, 1);
        assert_eq!((plan.upload, plan.update, plan.unchanged), (2, 1, 1));
        assert_eq!((plan.delete_files, plan.delete_folders), (2, 1));
        // …and the run fails it, which holds back `--delete` (exit 6), said
        // in Spanish with the CLI's words below.
        let (_, outcome) = run_of(&fixture("upload-dir-tmp.jsonl"), 6);
        let outcome = outcome.unwrap();
        assert_eq!(outcome.failed.len(), 1);
        assert!(
            outcome.failed[0].starts_with(
                "borrador.tmp: O2 no acepta archivos cuyo nombre acaba en .tmp: cámbiale el \
                 nombre para subirlo.\n"
            ),
            "{:?}",
            outcome.failed
        );
        assert!(outcome.withheld.as_deref().is_some_and(|w| w.contains("left out")));
        assert_eq!((outcome.deleted, outcome.uploaded), (0, 2));
    }

    #[test]
    fn an_ended_session_is_files_not_done() {
        // Every upload answered 401: failed items with `session_expired`,
        // which are files to carry on with after logging in, not failures.
        let (progress, outcome) = run_of(&fixture("upload-dir-session-expired.jsonl"), 4);
        assert_eq!(outcome.unwrap_err(), cli::SESSION_EXPIRED);
        assert_eq!((progress.not_done, progress.files_done), (6, 0));
        assert!(progress.failed.is_empty());
    }

    #[test]
    fn a_stopped_run_is_not_a_sync() {
        // SIGTERM (the app quitting): what was done before, then `end`
        // with `cancelled`, exit 130.
        let (progress, outcome) = run_of(&fixture("upload-dir-cancelled.jsonl"), 130);
        assert_eq!(outcome.unwrap_err(), "Se ha detenido la sincronización.");
        assert_eq!(progress.unchanged, 1);
        // SIGKILL: no `end`, no exit code.
        let text = fixture("upload-dir-update.jsonl");
        let cut: String = text
            .lines()
            .filter(|l| !l.starts_with(r#"{"event":"end""#))
            .map(|l| format!("{l}\n"))
            .collect();
        let (_, outcome) = run_of(&cut, -1);
        assert_eq!(
            outcome.unwrap_err(),
            "El CLI terminó con el código -1 sin decir por qué."
        );
    }

    #[test]
    fn says_what_it_waits_for() {
        let mut progress = Progress::default();
        progress.take(
            r#"{"event":"waiting","name":"b.bin.002","reason":"unanswered","patience_s":600}"#,
        );
        // Another file's wait for O2 to validate doesn't lose its patience.
        progress.take(r#"{"event":"waiting","name":"a.txt","reason":"validating","sapi_code":"MED-1017","patience_s":null}"#);
        assert_eq!(
            progress.waiting.take(),
            Some(Waiting::Unanswered {
                patience: Duration::from_secs(600)
            })
        );
        // An update waits for O2 to validate the old copy before sending.
        for line in fixture("upload-overwrite-validating.jsonl").lines().take(3) {
            progress.take(line);
        }
        assert_eq!(progress.waiting.take(), Some(Waiting::Validating));
        // Not an event.
        assert!(!progress.take("→ Uploading a.jpg"));
    }
}
