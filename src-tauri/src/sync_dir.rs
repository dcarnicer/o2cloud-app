//! «Sincronizar carpeta»: the CLI's own `upload-dir --update [--delete]`,
//! as the user asked (2026-12-03: «comportarnos como se comporte la cli»).
//! New and changed files go up (the cloud's old copy to O2's trash); with
//! `--delete`, what the local folder no longer has goes to O2's trash too,
//! within the CLI's own limits. A dry run comes first, for the user to see
//! and confirm, and to refuse a sync that would make twins: the CLI matches
//! names byte for byte, so a folder whose accents are decomposed on the disk
//! (NFD, macOS) and composed in O2 (NFC) would all go up again
//! (o2cloud-cli#84). Its `--delete` already keeps such names.

use std::collections::{HashMap, HashSet};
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
    /// Local paths that would go up again next to a copy O2 has under the
    /// same name with its accents encoded otherwise.
    pub twins: Vec<String>,
    /// The CLI's warnings (deletions held back, over its limits…).
    pub warnings: Vec<String>,
}

/// A dry-run `file` event: what it would do with one local file, or (with
/// `--delete`) one cloud file or folder.
fn take_plan_event(plan: &mut SyncPlan, event: &Value, uploads: &mut Vec<(String, bool)>) {
    plan.duplicates += event["duplicates"].as_array().map_or(0, |d| d.len() as u64);
    match event["action"].as_str() {
        Some("upload") => {
            if let Some(local) = event["local"].as_str() {
                uploads.push((local.to_string(), event["folderid"].is_null()));
            }
        }
        Some("delete") => {
            plan.delete_items += event["files"].as_u64().unwrap_or(0)
                + event["folders"].as_u64().unwrap_or(0);
            if plan.delete_examples.len() < 5
                && let Some(cloud) = event["cloud"].as_str()
            {
                let folder = event["folder"].as_bool().unwrap_or(false);
                plan.delete_examples
                    .push(format!("{cloud}{}", if folder { "/" } else { "" }));
            }
        }
        _ => {}
    }
}

/// The counts of a dry run's `summary` event.
fn take_plan_summary(plan: &mut SyncPlan, summary: &Value) {
    let n = |key: &str| summary[key].as_u64().unwrap_or(0);
    plan.upload = n("upload");
    plan.update = n("update");
    plan.resume = n("resume");
    plan.unchanged = n("unchanged");
    plan.older = n("older");
    plan.new_folders = n("new_folders");
    plan.beyond_limits = n("beyond_limits");
    plan.delete_files = n("delete");
    plan.delete_folders = n("delete_folders");
}

/// Of the files a dry run would upload as new (`local`, and whether its
/// folder is new to the CLI), those O2 already has, or whose folder it
/// already has, with the accents of the name encoded otherwise: what the
/// CLI would upload a second time. `remote_root` is where the local folder
/// goes in O2; `cloud_files` and `cloud_folders` are the account's paths
/// as `path_key` gives them.
pub fn twins(
    uploads: &[(String, bool)],
    remote_root: &str,
    cloud_files: &HashSet<String>,
    cloud_folders: &HashSet<String>,
) -> Vec<String> {
    // As O2 keeps names: accents composed, and without what is beyond
    // Unicode's BMP (emoji), which it drops.
    let key = |path: &str| {
        let bmp: String = path.chars().filter(|&c| (c as u32) <= 0xFFFF).collect();
        crate::commands::path_key(&bmp)
    };
    uploads
        .iter()
        .filter(|(local, new_folder)| {
            let remote = format!("{}/{}", remote_root.trim_end_matches('/'), local);
            if cloud_files.contains(&key(&remote)) {
                return true;
            }
            let parent = remote.rsplit_once('/').map_or("/", |(p, _)| p);
            *new_folder && cloud_folders.contains(&key(parent))
        })
        .map(|(local, _)| local.clone())
        .collect()
}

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

/// Every file and folder of the account, by `path_key` (one `find ""`).
#[derive(Deserialize)]
struct AccountPaths {
    #[serde(default)]
    folders: Vec<PathOnly>,
    #[serde(default)]
    files: Vec<PathOnly>,
}

#[derive(Deserialize)]
struct PathOnly {
    #[serde(default)]
    path: Option<String>,
}

/// What syncing `local` into `folder_path` (`folder_id`) would do, with
/// `--delete` to see what it would take to the trash. Nothing changes.
pub async fn plan(
    app: &AppHandle,
    cli_path: &Path,
    local: &Path,
    folder_id: Option<u64>,
    folder_path: &str,
    delete: bool,
) -> Result<SyncPlan, String> {
    match dry_run(app, cli_path, local, folder_id, folder_path, delete).await {
        // Some checks the CLI makes only with `--delete` (an empty folder,
        // a name O2 changes, a drive's root): the sync can still go without.
        Err(err) if delete && err.contains("--delete") => {
            let mut plan = dry_run(app, cli_path, local, folder_id, folder_path, false).await?;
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
    folder_path: &str,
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
    let mut uploads = Vec::new();
    let mut error = None;
    while let Ok(line) = lines.try_recv() {
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match event["event"].as_str() {
            Some("file") => take_plan_event(&mut plan, &event, &mut uploads),
            Some("summary") => take_plan_summary(&mut plan, &event),
            Some("error") => {
                error = Some((
                    event["code"].as_str().unwrap_or("").to_string(),
                    event["message"].as_str().unwrap_or("error").to_string(),
                ))
            }
            _ => {}
        }
    }
    if exit.code != 0 {
        return Err(match error {
            Some((code, _)) if code == "session_expired" || code == "not_logged_in" => {
                cli::SESSION_EXPIRED.into()
            }
            Some((_, message)) => crate::commands::explain_folder_limit(&message),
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
    if !uploads.is_empty() {
        let find = vec!["find".to_string(), String::new(), "--json".to_string()];
        let account: AccountPaths = cli::run_json(app, cli_path, &find).await?;
        let keys = |paths: &[PathOnly]| -> HashSet<String> {
            paths
                .iter()
                .filter_map(|p| p.path.as_deref())
                .map(crate::commands::path_key)
                .collect()
        };
        let name = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let remote_root = crate::commands::join_path(folder_path, &name);
        plan.twins = twins(
            &uploads,
            &remote_root,
            &keys(&account.files),
            &keys(&account.folders),
        );
    }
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
    error: Option<(String, String)>,
}

impl Progress {
    fn take(&mut self, line: &str) -> bool {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        let local = event["local"].as_str().unwrap_or("").to_string();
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
            Some("summary") => {
                if let Some(why) = event["delete_withheld"].as_str().filter(|w| !w.is_empty()) {
                    self.withheld = Some(why.to_string());
                }
            }
            Some("file") => {
                let action = event["action"].as_str().unwrap_or("");
                // `--delete`: a cloud file or folder (with what it held).
                if local.is_empty() && event["cloud"].is_string() {
                    let cloud = event["cloud"].as_str().unwrap_or("?");
                    if action == "deleted" {
                        self.deleted += event["files"].as_u64().unwrap_or(0);
                        self.deleted_folders += event["folders"].as_u64().unwrap_or(0);
                    } else {
                        let error = event["error"].as_str().unwrap_or("error");
                        self.failed.push(format!("{cloud}: {error}"));
                    }
                    return true;
                }
                self.in_flight.remove(&local);
                self.files_done += 1;
                match action {
                    "uploaded" | "updated" | "skipped" | "older" | "empty" | "differs" => {
                        match action {
                            "uploaded" => self.uploaded += 1,
                            "updated" => self.updated += 1,
                            "older" => self.older += 1,
                            _ => self.unchanged += 1,
                        }
                        self.bytes_finished += event["size"].as_u64().unwrap_or(0);
                    }
                    _ => {
                        let what = if local.is_empty() {
                            event["cloud"].as_str().unwrap_or("?").to_string()
                        } else {
                            local
                        };
                        let error = event["error"].as_str().unwrap_or("error");
                        self.failed.push(format!("{what}: {error}"));
                    }
                }
            }
            Some("error") => {
                self.error = Some((
                    event["code"].as_str().unwrap_or("").to_string(),
                    event["message"].as_str().unwrap_or("error").to_string(),
                ));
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
            Some((code, _)) if code == "session_expired" || code == "not_logged_in" => {
                return Err(cli::SESSION_EXPIRED.into());
            }
            // Some files failed: the rest are done.
            Some((code, _)) if code == "partial_failure" => {}
            Some((_, message)) => return Err(crate::commands::explain_folder_limit(message)),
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
    /// (NFD) where O2 has them composed is refused as twins; a changed file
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
        let dry = |local: &Path, folder: u64, delete: bool| -> (SyncPlan, Vec<(String, bool)>) {
            let spec = SyncSpec { delete, delete_max: None };
            let (code, events) = events(sync_args(local, Some(folder), &spec, true));
            assert_eq!(code, 0, "{events:?}");
            let mut plan = SyncPlan::default();
            let mut uploads = Vec::new();
            for event in &events {
                match event["event"].as_str() {
                    Some("file") => take_plan_event(&mut plan, event, &mut uploads),
                    Some("summary") => take_plan_summary(&mut plan, event),
                    _ => {}
                }
            }
            (plan, uploads)
        };

        let (code, out) = run(&s(&["mkdir", "-p", "/o2app-live-sync", "--json"]));
        assert_eq!(code, 0, "{out}");
        let folder = serde_json::from_str::<Value>(&out).unwrap()["id"].as_u64().unwrap();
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

            // The same folder with the accent decomposed: twins, refused.
            let nfd: String = nfc.nfd().collect();
            let second = tmp.join("nfd").join("disco");
            std::fs::create_dir_all(second.join(&nfd)).unwrap();
            std::fs::write(second.join(&nfd).join("a.txt"), "hola").unwrap();
            let (plan, uploads) = dry(&second, folder, false);
            let account = |kind: &str| -> HashSet<String> {
                let (_, out) = run(&s(&["find", "", "--json"]));
                serde_json::from_str::<Value>(&out).unwrap()[kind]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|e| e["path"].as_str())
                    .map(crate::commands::path_key)
                    .collect()
            };
            let found = twins(&uploads, "/o2app-live-sync/disco", &account("files"), &account("folders"));
            println!("NFD plan: {plan:?}; twins {found:?}");
            assert_eq!(found.len(), 1, "{uploads:?}");

            // Back on the first: a changed file, a new one, one deleted.
            std::fs::write(first.join("b.txt"), "dos, más largo").unwrap();
            std::fs::write(first.join("d.txt"), "nuevo").unwrap();
            std::fs::remove_file(first.join("c.txt")).unwrap();
            let (plan, uploads) = dry(&first, folder, true);
            println!("plan: {plan:?}");
            assert_eq!((plan.upload, plan.update, plan.delete_items), (1, 1, 1), "{uploads:?}");
            assert_eq!(plan.delete_examples, ["c.txt"]);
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
        let mut uploads = Vec::new();
        for line in [
            r#"{"event":"file","dry_run":true,"local":"a/x.jpg","action":"upload","folderid":null,"size":1}"#,
            r#"{"event":"file","dry_run":true,"local":"y.jpg","action":"update","folderid":5,"size":1,"duplicates":[11,12]}"#,
            r#"{"event":"file","dry_run":true,"action":"delete","cloud":"viejo","id":9,"folder":true,"files":3,"folders":2}"#,
            r#"{"event":"file","dry_run":true,"action":"delete","cloud":"z.txt","id":10,"folder":false,"files":1,"folders":0}"#,
        ] {
            take_plan_event(&mut plan, &serde_json::from_str(line).unwrap(), &mut uploads);
        }
        take_plan_summary(
            &mut plan,
            &serde_json::from_str(r#"{"event":"summary","dry_run":true,"upload":1,"update":1,"resume":0,"unchanged":4,"older":0,"differs":0,"conflicts":0,"empty":0,"beyond_limits":0,"new_folders":1,"delete":4,"delete_folders":2}"#).unwrap(),
        );
        assert_eq!(uploads, [("a/x.jpg".to_string(), true)]);
        assert_eq!((plan.upload, plan.update, plan.unchanged, plan.new_folders), (1, 1, 4, 1));
        assert_eq!((plan.delete_files, plan.delete_folders, plan.delete_items), (4, 2, 6));
        assert_eq!(plan.delete_examples, ["viejo/", "z.txt"]);
        assert_eq!(plan.duplicates, 2);
    }

    #[test]
    fn finds_what_would_go_up_twice() {
        use crate::commands::path_key;
        let set = |paths: &[&str]| paths.iter().map(|p| path_key(p)).collect::<HashSet<_>>();
        // O2 has the folder with its accent composed (NFC).
        let folders = set(&["/", "/Fotos", "/Fotos/pueblo", "/Fotos/pueblo/Teru\u{e9}l"]);
        let files = set(&["/Fotos/pueblo/Teru\u{e9}l/1.jpg"]);
        let uploads = vec![
            // On the disk decomposed (NFD): the CLI sees a new folder.
            ("Terue\u{301}l/1.jpg".to_string(), true),
            ("Terue\u{301}l/2.jpg".to_string(), true),
            // Really new.
            ("nueva/3.jpg".to_string(), true),
            ("4.jpg".to_string(), false),
        ];
        assert_eq!(
            twins(&uploads, "/Fotos/pueblo", &files, &folders),
            ["Terue\u{301}l/1.jpg", "Terue\u{301}l/2.jpg"]
        );
        // O2 drops emoji from names: with them too.
        let folders = set(&["/", "/F", "/F/Teru\u{e9}l "]);
        let uploads = vec![("Terue\u{301}l \u{1F389}/1.jpg".to_string(), true)];
        assert_eq!(twins(&uploads, "/F", &HashSet::new(), &folders).len(), 1);
    }

    #[test]
    fn reads_a_run() {
        let mut progress = Progress::default();
        for line in [
            r#"{"event":"start","command":"upload-dir","files":3,"bytes":30,"schema":1}"#,
            r#"{"event":"progress","local":"a.jpg","bytes":5,"size":10}"#,
            r#"{"event":"waiting","name":"b.bin.002","reason":"unanswered","patience_s":600}"#,
            r#"{"event":"file","local":"a.jpg","action":"uploaded","size":10,"ids":[1]}"#,
            r#"{"event":"file","local":"b.jpg","action":"updated","size":10,"replaced":[2]}"#,
            r#"{"event":"file","local":"c.jpg","action":"failed","error":"MED-1050"}"#,
            r#"{"event":"file","action":"deleted","cloud":"old","folder":true,"files":2,"folders":1}"#,
            r#"{"event":"file","action":"failed","cloud":"x.txt","folder":false,"files":1,"folders":0,"error":"FOL-1036"}"#,
            r#"{"event":"summary","files":3,"uploaded":1,"deleted":2,"delete_withheld":"the account changed meanwhile"}"#,
        ] {
            assert!(progress.take(line));
        }
        assert_eq!(progress.withheld.as_deref(), Some("the account changed meanwhile"));
        assert_eq!(progress.waiting, Some(Some(Duration::from_secs(600))));
        assert_eq!((progress.uploaded, progress.updated, progress.files_done), (1, 1, 3));
        // A folder counts with what it held; a failed deletion isn't a file done.
        assert_eq!((progress.deleted, progress.deleted_folders), (2, 1));
        assert_eq!(progress.failed, ["c.jpg: MED-1050", "x.txt: FOL-1036"]);
        assert_eq!(progress.bytes_done(), 20);
    }
}
