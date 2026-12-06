//! «Sincronizar carpeta»: the CLI's own `upload-dir --update [--delete]`,
//! as the user asked (2026-12-03: «comportarnos como se comporte la cli»).
//! New and changed files go up (the cloud's old copy to O2's trash); with
//! `--delete`, what the local folder no longer has goes to O2's trash too,
//! within the CLI's own limits. A dry run comes first, for the user to see
//! and confirm. Since 1.8.2 (o2cloud-cli#84) the CLI matches names however
//! their accents are encoded (decomposed on a macOS disk, composed in O2);
//! before, such a folder would all have gone up again, and 0.5.2 refused
//! those syncs.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::AppHandle;

use crate::cli;
use crate::transfer::{self, Watchdog};
use crate::types::TransferProgress;

/// How a sync job goes: `--delete` or not, and the most it may move to the
/// trash (what the user saw in the dry run; more, and nothing goes).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SyncSpec {
    #[serde(default)]
    pub delete: bool,
    #[serde(default)]
    pub delete_max: Option<u64>,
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
    /// With `--delete`: files and folders to the trash (`delete` +
    /// `delete_folders`, the CLI's `--delete-max` count is their sum).
    pub delete_files: u64,
    pub delete_folders: u64,
    /// `--delete` entries, as many as `delete_files` + `delete_folders`
    /// counts at the top (a folder counts all it holds).
    pub delete_items: u64,
    /// Some of what goes to the trash, for the question.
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
    /// The CLI's warnings (deletions held back, over its limits…).
    pub warnings: Vec<String>,
}

/// Whether an `upload-dir` item is one of `--delete`'s: a cloud file or
/// folder, with no local path.
fn is_delete_item(event: &Value) -> bool {
    !event["rel"].is_string() && !event["local"].is_string()
}

/// A dry-run `item` event: what it would do with one local file, or (with
/// `--delete`) one cloud file or folder.
fn take_plan_event(plan: &mut SyncPlan, event: &Value) {
    plan.duplicates += event["duplicates"].as_array().map_or(0, |d| d.len() as u64);
    if event["action"] == "skipped" {
        match event["reason"].as_str() {
            Some("older") => plan.older += 1,
            _ => plan.unchanged += 1,
        }
    }
    if !(event["action"] == "deleted" && is_delete_item(event)) {
        return;
    }
    plan.delete_items +=
        event["files"].as_u64().unwrap_or(0) + event["folders"].as_u64().unwrap_or(0);
    if plan.delete_examples.len() < 5
        && let Some(cloud) = event["path"].as_str().or(event["name"].as_str())
    {
        let folder = event["kind"] == "folder";
        plan.delete_examples
            .push(format!("{cloud}{}", if folder { "/" } else { "" }));
    }
}

/// The counts of a dry run's summary (in its `end` event); `unchanged` and
/// `older` come from the items' `reason`.
fn take_plan_summary(plan: &mut SyncPlan, summary: &Value) {
    let n = |key: &str| summary[key].as_u64().unwrap_or(0);
    plan.upload = n("uploaded");
    plan.update = n("updated");
    plan.resume = n("resumed");
    plan.new_folders = n("new_folders");
    plan.beyond_limits = n("beyond_limits");
    plan.delete_files = n("deleted");
    plan.delete_folders = n("deleted_folders");
}

/// The error of an `end` event, if the run failed.
fn end_error(event: &Value) -> Option<cli::RunError> {
    event["error"]
        .is_object()
        .then(|| serde_json::from_value(event["error"].clone()).unwrap_or_default())
}

use cli::item_error;

/// The CLI's arguments for a sync of `local` into the O2 folder `folder_id`
/// (`None`, the root).
fn sync_args(local: &Path, folder_id: Option<u64>, spec: &SyncSpec, dry_run: bool) -> Vec<String> {
    let mut args = vec![
        "upload-dir".to_string(),
        local.to_string_lossy().into_owned(),
        "--update".to_string(),
    ];
    if let Some(id) = folder_id {
        args.extend(["-f".to_string(), id.to_string()]);
    }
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
    args
}

/// What syncing `local` into the O2 folder `folder_id` would do, with
/// `--delete` to see what it would take to the trash. Nothing changes.
pub async fn plan(
    app: &AppHandle,
    cli_path: &Path,
    local: &Path,
    folder_id: Option<u64>,
    delete: bool,
) -> Result<SyncPlan, String> {
    match dry_run(app, cli_path, local, folder_id, delete).await {
        // Some checks the CLI makes only with `--delete` (an empty folder,
        // a name O2 changes, a drive's root): the sync can still go without.
        Err(err) if delete && err.contains("--delete") => {
            let mut plan = dry_run(app, cli_path, local, folder_id, false).await?;
            plan.delete_refused = Some(err);
            Ok(plan)
        }
        other => other,
    }
}

async fn dry_run(
    app: &AppHandle,
    cli_path: &Path,
    local: &Path,
    folder_id: Option<u64>,
    delete: bool,
) -> Result<SyncPlan, String> {
    let spec = SyncSpec {
        delete,
        delete_max: None,
    };
    let args = sync_args(local, folder_id, &spec, true);
    let (events, mut lines) = tokio::sync::mpsc::unbounded_channel();
    let exit = cli::run_lines(app, cli_path, &args, events, |_| {
        std::ops::ControlFlow::Continue(())
    })
    .await?;
    let mut plan = SyncPlan::default();
    let mut error = None;
    while let Ok(line) = lines.try_recv() {
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match event["event"].as_str() {
            Some("item") => take_plan_event(&mut plan, &event),
            Some("end") => {
                take_plan_summary(&mut plan, &event["summary"]);
                error = end_error(&event);
            }
            _ => {}
        }
    }
    if exit.code != 0 {
        return Err(match error {
            Some(error) if error.session_ended() => cli::SESSION_EXPIRED.into(),
            Some(error) => crate::commands::explain_folder_limit(&error.message),
            None => cli::error_detail(&exit.output.stderr).to_string(),
        });
    }
    plan.warnings = exit
        .output
        .stderr
        .lines()
        .filter_map(|line| line.trim().strip_prefix("⚠ "))
        .map(str::to_string)
        .collect();
    Ok(plan)
}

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
    bytes_finished: u64,
    in_flight: HashMap<String, u64>,
    failed: Vec<String>,
    /// Why the CLI moved nothing to the trash (`delete_withheld`).
    withheld: Option<String>,
    /// A `waiting` event since the last look: how long the CLI may wait.
    waiting: Option<Option<Duration>>,
    error: Option<cli::RunError>,
}

impl Progress {
    fn take(&mut self, line: &str) -> bool {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        // A file in flight and its item, by the path the CLI gives both.
        let local = event["rel"]
            .as_str()
            .or(event["local"].as_str())
            .unwrap_or("")
            .to_string();
        match event["event"].as_str() {
            Some("start") => {
                self.started = true;
                self.files_total = event["files"].as_u64().unwrap_or(0);
                self.bytes_total = event["bytes"].as_u64().unwrap_or(0);
            }
            Some("progress") => {
                self.in_flight
                    .insert(local, event["bytes"].as_u64().unwrap_or(0));
            }
            Some("waiting") => {
                self.waiting = Some(event["patience_s"].as_u64().map(Duration::from_secs));
            }
            Some("end") => {
                let summary = &event["summary"];
                if let Some(why) = summary["delete_withheld"].as_str().filter(|w| !w.is_empty()) {
                    self.withheld = Some(why.to_string());
                }
                self.error = end_error(&event);
            }
            Some("item") => {
                let action = event["action"].as_str().unwrap_or("");
                // `--delete`: a cloud file or folder (with what it held).
                if is_delete_item(&event) {
                    let cloud = event["path"].as_str().or(event["name"].as_str()).unwrap_or("?");
                    if action == "deleted" {
                        self.deleted += event["files"].as_u64().unwrap_or(0);
                        self.deleted_folders += event["folders"].as_u64().unwrap_or(0);
                    } else {
                        self.failed.push(format!("{cloud}: {}", item_error(&event)));
                    }
                    return true;
                }
                self.in_flight.remove(&local);
                self.files_done += 1;
                match (action, event["reason"].as_str()) {
                    ("uploaded", _) => self.uploaded += 1,
                    ("updated", _) => self.updated += 1,
                    ("skipped", Some("older")) => self.older += 1,
                    ("skipped", _) => self.unchanged += 1,
                    _ => {
                        self.failed.push(format!("{local}: {}", item_error(&event)));
                        return true;
                    }
                }
                self.bytes_finished += event["size"].as_u64().unwrap_or(0);
            }
            _ => return false,
        }
        true
    }

    fn bytes_done(&self) -> u64 {
        let done = self.bytes_finished + self.in_flight.values().sum::<u64>();
        done.min(self.bytes_total.max(self.bytes_finished))
    }

    fn message(&self) -> String {
        if self.started {
            format!("{} de {} archivos", self.files_done, self.files_total)
        } else {
            "Comparando con O2…".into()
        }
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
    let args = sync_args(local, folder_id, spec, false);
    let (events, mut lines) = tokio::sync::mpsc::unbounded_channel();
    let mut watchdog = Watchdog::new();
    let mut limit = transfer::WAITING_LIMIT;
    let exit = cli::run_lines(app, cli_path, &args, events, |_| {
        let mut changed = false;
        while let Ok(line) = lines.try_recv() {
            changed |= progress.take(&line);
        }
        if let Some(patience) = progress.waiting.take() {
            // O2 didn't answer a part, or is checking a recent copy: the
            // CLI waits for it (1.8.1: up to 20 min).
            limit = transfer::WAITING_LIMIT.max(
                patience.unwrap_or(Duration::ZERO) + Duration::from_secs(5 * 60),
            );
            watchdog.moved();
            transfer::emit(
                app,
                row(
                    &progress,
                    "upload",
                    "O2 no ha contestado al recibir un archivo; esperando a que aparezca…".into(),
                ),
            );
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
    if exit.code != 0 {
        match &progress.error {
            Some(error) if error.session_ended() => {
                return Err(cli::SESSION_EXPIRED.into());
            }
            // Some files failed: the rest are done.
            Some(error) if error.code == "partial_failure" => {}
            Some(error) => return Err(crate::commands::explain_folder_limit(&error.message)),
            None => return Err(cli::error_detail(&exit.output.stderr).to_string()),
        }
    }
    let outcome = SyncOutcome {
        files: progress.files_total,
        uploaded: progress.uploaded,
        updated: progress.updated,
        unchanged: progress.unchanged,
        older: progress.older,
        deleted: progress.deleted,
        deleted_folders: progress.deleted_folders,
        failed: std::mem::take(&mut progress.failed),
        withheld: progress.withheld.take(),
    };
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

    /// The CLI's dry run and real run of a sync against a real account,
    /// read as the app reads them: a folder with its accents decomposed
    /// (NFD) where O2 has them composed is the same folder (CLI 1.8.2,
    /// o2cloud-cli#84: nothing to upload again); a changed file
    /// is updated and a deleted one goes to the trash with `--delete`. It
    /// works in `/o2app-live-sync`, deleted for good at the end. Run with
    /// `O2CLOUD_LIVE_CLI=… cargo test live_sync -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_sync() {
        use unicode_normalization::UnicodeNormalization;
        let cli = std::env::var("O2CLOUD_LIVE_CLI").expect("O2CLOUD_LIVE_CLI");
        let run = |args: &[String]| {
            let out = std::process::Command::new(&cli)
                .args(args)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
            )
        };
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        // Run with `--json-lines` and read its events as `plan`/`run` do.
        let events = |args: Vec<String>| -> (i32, Vec<Value>) {
            let (code, out) = run(&args);
            let events = out
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .collect();
            (code, events)
        };
        let dry = |local: &Path, folder: u64, delete: bool| -> SyncPlan {
            let spec = SyncSpec { delete, delete_max: None };
            let (code, events) = events(sync_args(local, Some(folder), &spec, true));
            assert_eq!(code, 0, "{events:?}");
            let mut plan = SyncPlan::default();
            for event in &events {
                match event["event"].as_str() {
                    Some("item") => take_plan_event(&mut plan, event),
                    Some("end") => take_plan_summary(&mut plan, &event["summary"]),
                    _ => {}
                }
            }
            plan
        };

        let (code, out) = run(&s(&["mkdir", "-p", "/o2app-live-sync", "--json"]));
        assert_eq!(code, 0, "{out}");
        let folder = serde_json::from_str::<Value>(&out).unwrap()["items"][0]["ids"][0]
            .as_u64()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!("o2app-sync-{}", std::process::id()));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // O2 gets «canción» composed, from a first upload.
            let nfc: String = "canci\u{f3}n".nfc().collect();
            let first = tmp.join("nfc").join("disco");
            std::fs::create_dir_all(first.join(&nfc)).unwrap();
            std::fs::write(first.join(&nfc).join("a.txt"), "hola").unwrap();
            std::fs::write(first.join("b.txt"), "uno").unwrap();
            std::fs::write(first.join("c.txt"), "se borrará").unwrap();
            let (code, _) = run(&sync_args(&first, Some(folder), &SyncSpec::default(), false));
            assert_eq!(code, 0);
            // O2 lists a new upload some seconds later.
            std::thread::sleep(Duration::from_secs(15));

            // The same folder with the accent decomposed: the same to the
            // CLI (1.8.2), nothing to upload again.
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
            assert_eq!((plan.upload, plan.new_folders, plan.unchanged), (0, 0, 1), "{plan:?}");

            // Back on the first: a changed file, a new one, one deleted.
            std::fs::write(first.join("b.txt"), "dos, más largo").unwrap();
            std::fs::write(first.join("d.txt"), "nuevo").unwrap();
            std::fs::remove_file(first.join("c.txt")).unwrap();
            let plan = dry(&first, folder, true);
            println!("plan: {plan:?}");
            assert_eq!((plan.upload, plan.update, plan.delete_items), (1, 1, 1), "{plan:?}");
            assert_eq!(plan.delete_examples, ["/o2app-live-sync/disco/c.txt"]);
            let spec = SyncSpec { delete: true, delete_max: Some(plan.delete_items) };
            let (code, events) = events(sync_args(&first, Some(folder), &spec, false));
            let mut progress = Progress::default();
            for event in &events {
                progress.take(&event.to_string());
            }
            println!("run: {progress:?}");
            assert_eq!(code, 0, "{events:?}");
            assert_eq!((progress.uploaded, progress.updated, progress.deleted), (1, 1, 1));
            assert!(progress.failed.is_empty());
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
        assert_eq!(
            sync_args(local, Some(7), &only, true),
            ["upload-dir", "/Volumes/X/fotos", "--update", "-f", "7", "--dry-run", "--json-lines"]
        );
        let mirror = SyncSpec {
            delete: true,
            delete_max: Some(12),
        };
        assert_eq!(
            sync_args(local, None, &mirror, false),
            ["upload-dir", "/Volumes/X/fotos", "--update", "--delete", "--delete-max", "12", "--json-lines"]
        );
    }

    #[test]
    fn reads_a_dry_run() {
        let mut plan = SyncPlan::default();
        for line in [
            r#"{"event":"item","kind":"file","action":"uploaded","ids":[],"name":"x.jpg","path":"/F/a/x.jpg","folderid":null,"local":"/d/a/x.jpg","rel":"a/x.jpg","size":1}"#,
            r#"{"event":"item","kind":"file","action":"updated","ids":[],"name":"y.jpg","path":"/F/y.jpg","folderid":5,"local":"/d/y.jpg","rel":"y.jpg","size":1,"duplicates":[11,12]}"#,
            r#"{"event":"item","kind":"file","action":"skipped","reason":"same","ids":[3],"name":"s1.jpg","local":"/d/s1.jpg","rel":"s1.jpg","size":1}"#,
            r#"{"event":"item","kind":"file","action":"skipped","reason":"same","ids":[4],"name":"s2.jpg","local":"/d/s2.jpg","rel":"s2.jpg","size":1}"#,
            r#"{"event":"item","kind":"file","action":"skipped","reason":"empty","ids":[],"name":"e.txt","local":"/d/e.txt","rel":"e.txt","size":0}"#,
            r#"{"event":"item","kind":"file","action":"skipped","reason":"older","ids":[5],"name":"o.jpg","local":"/d/o.jpg","rel":"o.jpg","size":1}"#,
            r#"{"event":"item","kind":"folder","action":"deleted","ids":[9],"name":"viejo","path":"/F/viejo","files":3,"folders":2}"#,
            r#"{"event":"item","kind":"file","action":"deleted","ids":[10],"name":"z.txt","path":"/F/z.txt","files":1,"folders":0}"#,
        ] {
            take_plan_event(&mut plan, &serde_json::from_str(line).unwrap());
        }
        take_plan_summary(
            &mut plan,
            &serde_json::from_str(r#"{"files":6,"uploaded":1,"updated":1,"resumed":0,"skipped":4,"conflict":0,"failed":0,"bytes":null,"beyond_limits":0,"new_folders":1,"deleted":4,"deleted_folders":2}"#).unwrap(),
        );
        assert_eq!((plan.upload, plan.update, plan.unchanged, plan.older, plan.new_folders), (1, 1, 3, 1, 1));
        assert_eq!((plan.delete_files, plan.delete_folders, plan.delete_items), (4, 2, 6));
        assert_eq!(plan.delete_examples, ["/F/viejo/", "/F/z.txt"]);
        assert_eq!(plan.duplicates, 2);
    }

    #[test]
    fn reads_a_run() {
        let mut progress = Progress::default();
        for line in [
            r#"{"event":"start","schema":2,"command":"upload-dir","run":"r","dry_run":false,"files":3,"bytes":30}"#,
            r#"{"event":"progress","rel":"a.jpg","bytes":5,"size":10}"#,
            r#"{"event":"waiting","name":"b.bin.002","reason":"unanswered","patience_s":600}"#,
            r#"{"event":"item","kind":"file","action":"uploaded","ids":[1],"name":"a.jpg","local":"/d/a.jpg","rel":"a.jpg","size":10}"#,
            r#"{"event":"item","kind":"file","action":"updated","ids":[3],"name":"b.jpg","local":"/d/b.jpg","rel":"b.jpg","size":10,"replaced":[2]}"#,
            r#"{"event":"item","kind":"file","action":"failed","ids":[],"name":"c.jpg","local":"/d/c.jpg","rel":"c.jpg","size":10,"error":{"code":"api_error","message":"Upload rejected","retryable":false,"status":400,"sapi_code":"MED-1050"}}"#,
            r#"{"event":"item","kind":"folder","action":"deleted","ids":[7],"name":"old","path":"/F/old","files":2,"folders":1}"#,
            r#"{"event":"item","kind":"file","action":"failed","ids":[8],"name":"x.txt","path":"/F/x.txt","files":1,"folders":0,"error":{"code":"api_error","message":"Delete failed: FOL-1036","retryable":false,"status":400,"sapi_code":"FOL-1036"}}"#,
            r#"{"event":"end","summary":{"files":3,"uploaded":1,"updated":1,"failed":1,"deleted":2,"deleted_folders":1,"delete_failed":1,"delete_withheld":"the account changed meanwhile"},"error":{"code":"partial_failure","message":"1 of 3 failed","retryable":false,"exit_code":6,"status":null,"sapi_code":null}}"#,
        ] {
            assert!(progress.take(line));
        }
        assert_eq!(progress.withheld.as_deref(), Some("the account changed meanwhile"));
        assert_eq!(progress.waiting, Some(Some(Duration::from_secs(600))));
        assert_eq!((progress.uploaded, progress.updated, progress.files_done), (1, 1, 3));
        // A folder counts with what it held; a failed deletion isn't a file done.
        assert_eq!((progress.deleted, progress.deleted_folders), (2, 1));
        assert_eq!(
            progress.failed,
            ["c.jpg: Upload rejected (MED-1050)", "/F/x.txt: Delete failed: FOL-1036"]
        );
        assert_eq!(progress.bytes_done(), 20);
        assert_eq!(progress.error.as_ref().map(|e| e.code.as_str()), Some("partial_failure"));
        // Skipped files: already there, or newer in the cloud.
        let mut skipped = Progress::default();
        skipped.take(r#"{"event":"item","kind":"file","action":"skipped","reason":"same","ids":[1],"rel":"s.jpg","size":4}"#);
        skipped.take(r#"{"event":"item","kind":"file","action":"skipped","reason":"older","ids":[2],"rel":"o.jpg","size":4}"#);
        assert_eq!((skipped.unchanged, skipped.older, skipped.files_done), (1, 1, 2));
        assert!(skipped.failed.is_empty());
    }
}
