//! Downloading a whole folder with the CLI's `download-dir`: its progress in
//! the transfer row, and afterwards the files this app once uploaded in its
//! own parts (`name.o2part.NNN` + `name.o2manifest.json`), which the CLI
//! brings down as they are, joined and checked against their SHA-256. The
//! CLI joins the files it split itself.
//!
//! The CLI's output is schema 2 (`cli_schema`): an `item` per file, with
//! `rel` (its path from the folder downloaded, the folder's own name
//! first), `local` (where it is on disk) and `path` (where it is in O2),
//! then `end` with the run's error.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cli;
use crate::cli_schema::{self, Action, CliError, Event, Item};
use crate::transfer::{self, Watchdog};
use crate::types::{ChunkManifest, CliSplitManifest, TransferProgress};

/// What a `download-dir --json-lines` run has done so far.
#[derive(Debug, Default)]
pub struct Progress {
    /// The CLI has listed the folder and said how much there is.
    pub started: bool,
    pub files_total: u64,
    pub bytes_total: u64,
    /// Files downloaded, already there or failed.
    pub files_done: u64,
    pub downloaded: u64,
    pub skipped: u64,
    /// Files the run didn't get to: the session ended first (`not_done`).
    /// Not failures: they come down when it carries on.
    pub not_done: u64,
    /// Bytes of the files done (downloaded or already there).
    bytes_finished: u64,
    /// Bytes so far of each file being downloaded, by its path from the
    /// folder (`rel`): with `-j`, several at once.
    in_flight: HashMap<String, u64>,
    /// «cloud path: error» of each file that failed.
    pub failed: Vec<String>,
    /// The app's own part manifests now on disk, to join their parts.
    pub manifests: BTreeSet<PathBuf>,
    /// The app's manifests of files the CLI split (and joined).
    pub split_manifests: BTreeSet<PathBuf>,
    /// The error the run ended with (`end`).
    pub error: Option<CliError>,
}

impl Progress {
    /// Take one line of the CLI's stdout. Whether it was an event.
    pub fn take(&mut self, line: &str) -> bool {
        let Ok(event) = cli_schema::parse_event::<Item, serde_json::Value>(line) else {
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
            Event::Item(item) => self.take_item(item),
            Event::End(end) => self.error = end.error,
            // A retry, a wait: it's alive.
            Event::Retry(_) | Event::Waiting(_) | Event::Phase(_) | Event::Unknown => {}
        }
        true
    }

    fn take_item(&mut self, item: Item) {
        if let Some(rel) = item.rel.as_ref().or(item.local.as_ref()) {
            self.in_flight.remove(rel);
        }
        match item.action {
            // `--delete`'s local extras (the app doesn't mirror): not files
            // of the folder.
            Some(Action::Deleted) => {}
            Some(Action::Downloaded | Action::Updated) => {
                self.downloaded += 1;
                self.finished(&item);
            }
            Some(Action::Skipped) => {
                self.skipped += 1;
                self.finished(&item);
            }
            // Not started: the session ended first.
            Some(Action::Failed)
                if item
                    .error
                    .as_ref()
                    .is_some_and(|e| e.code == "not_done" || e.session_ended()) =>
            {
                self.not_done += 1;
            }
            _ => {
                self.files_done += 1;
                let cloud = item.path.as_deref().or(item.name.as_deref()).unwrap_or("?");
                let error = item
                    .error
                    .as_ref()
                    .map_or("error", |error| error.message.as_str());
                self.failed.push(format!("{cloud}: {error}"));
            }
        }
    }

    /// A file now on disk (downloaded, or there already).
    fn finished(&mut self, item: &Item) {
        self.files_done += 1;
        self.bytes_finished += item.size.unwrap_or(0);
        // The app's manifests, by the file on disk: `local` (`path` is
        // where it is in O2).
        if let Some(local) = &item.local {
            if local.ends_with(".o2manifest.json") {
                self.manifests.insert(PathBuf::from(local));
            } else if local.ends_with(".o2split.json") {
                self.split_manifests.insert(PathBuf::from(local));
            }
        }
    }

    /// Bytes downloaded or found already there, never past the total.
    pub fn bytes_done(&self) -> u64 {
        let done = self.bytes_finished + self.in_flight.values().sum::<u64>();
        done.min(self.bytes_total.max(self.bytes_finished))
    }

    /// What the transfer row says while it runs.
    fn message(&self) -> String {
        if self.started {
            format!(
                "{} de {} {}",
                self.files_done,
                self.files_total,
                crate::commands::files_noun(self.files_total)
            )
        } else {
            "Preparando la lista de archivos…".into()
        }
    }

    /// Whether the run got through, from its exit code and error: some
    /// files may have failed (they are in `failed`), or why it didn't.
    fn ended(&self, exit: &cli::CliExit) -> Result<(), String> {
        match &self.error {
            None if exit.code == 0 => Ok(()),
            None => Err(match cli::error_detail(&exit.output.stderr) {
                "" => format!(
                    "El CLI terminó con el código {} sin decir por qué.",
                    exit.code
                ),
                detail => detail.to_string(),
            }),
            // The rest come down after logging in again.
            Some(error) if error.session_ended() => Err(cli::SESSION_EXPIRED.into()),
            // Some files failed: the rest are there, and joined below.
            Some(error) if error.code == "partial_failure" => Ok(()),
            Some(error) if error.cancelled() => Err("Se ha detenido la descarga.".into()),
            Some(error) => Err(error.message_for_app()),
        }
    }
}

/// How a folder download ended, for the frontend's notice.
#[derive(Debug, Serialize)]
pub struct FolderDownload {
    pub files: u64,
    pub downloaded: u64,
    pub skipped: u64,
    /// Files the app had uploaded in its own parts, joined again.
    pub joined: u64,
    /// One line per file that failed (or couldn't be joined).
    pub failed: Vec<String>,
}

/// The CLI's arguments to download the cloud folder `target` into `dest`.
/// `-j` always goes (`transfer::DIR_JOBS`), whatever the user's config.toml
/// of the CLI says.
fn download_args(target: &str, dest: &Path) -> Vec<String> {
    vec![
        "download-dir".to_string(),
        target.to_string(),
        "-o".to_string(),
        dest.to_string_lossy().into_owned(),
        "-j".to_string(),
        transfer::DIR_JOBS.to_string(),
        "--json-lines".to_string(),
    ]
}

/// Download the cloud folder `target` (`folder:<id>`) into the local folder `dest`,
/// where the CLI creates a folder of its name. Shown as the transfer
/// `transfer_id`, named `name`. Files already there with the same size are
/// skipped and cut downloads resumed; nothing local is overwritten.
pub async fn download_folder(
    app: &AppHandle,
    cli_path: &Path,
    target: &str,
    name: &str,
    dest: &Path,
    transfer_id: &str,
) -> Result<FolderDownload, String> {
    let row = |progress: &Progress, phase: &str, message: String| TransferProgress {
        id: transfer_id.into(),
        kind: "download".into(),
        name: name.into(),
        phase: phase.into(),
        current: progress.files_done,
        total: progress.files_total,
        bytes_done: progress.bytes_done(),
        bytes_total: progress.bytes_total,
        message,
    };
    let mut progress = Progress::default();
    transfer::emit(app, row(&progress, "download", progress.message()));

    let args = download_args(target, dest);
    let (events, mut lines) = tokio::sync::mpsc::unbounded_channel();
    let mut watchdog = Watchdog::new();
    let exit = cli::run_lines(app, cli_path, &args, events, |_| {
        let mut changed = false;
        while let Ok(line) = lines.try_recv() {
            changed |= progress.take(&line);
        }
        if changed {
            watchdog.moved();
            transfer::emit(app, row(&progress, "download", progress.message()));
        }
        // Listing a large folder the first time takes a while before the
        // first event; after that, files keep moving.
        watchdog.check(if progress.started {
            transfer::STALLED_AFTER
        } else {
            transfer::WAITING_LIMIT
        })
    })
    .await?;
    // What came after the last look.
    while let Ok(line) = lines.try_recv() {
        progress.take(&line);
    }
    progress.ended(&exit)?;

    let mut failed = std::mem::take(&mut progress.failed);
    let mut joined = 0;
    for manifest in &progress.manifests {
        match join_app_parts(manifest).await {
            Ok(true) => joined += 1,
            Ok(false) => {}
            Err(err) => failed.push(format!("{}: {err}", manifest.display())),
        }
    }
    // The app's manifest of a file the CLI split and has joined: only for
    // the app, so it goes once the file it describes is there and is that
    // file.
    if !progress.split_manifests.is_empty() {
        transfer::emit(
            app,
            row(&progress, "download", "Verificando SHA-256…".into()),
        );
    }
    for manifest in &progress.split_manifests {
        if let Err(err) = drop_split_manifest(manifest).await {
            failed.push(err);
        }
    }

    let outcome = FolderDownload {
        files: progress.files_total,
        downloaded: progress.downloaded,
        skipped: progress.skipped,
        joined,
        failed,
    };
    let (phase, message) = if outcome.failed.is_empty() {
        ("done", done_message(&outcome))
    } else {
        ("error", failed_message(&outcome))
    };
    transfer::emit(app, row(&progress, phase, message));
    Ok(outcome)
}

fn done_message(outcome: &FolderDownload) -> String {
    let mut message = format!("{} descargados", outcome.downloaded);
    if outcome.skipped > 0 {
        message.push_str(&format!(", {} ya estaban", outcome.skipped));
    }
    if outcome.joined > 0 {
        message.push_str(&format!(", {} unidos de sus partes", outcome.joined));
    }
    message
}

/// The first line for the row, the files that failed below (on hover).
fn failed_message(outcome: &FolderDownload) -> String {
    const SHOWN: usize = 20;
    let mut message = format!(
        "No se pudieron descargar {} de {} archivos",
        outcome.failed.len(),
        outcome.files
    );
    for line in outcome.failed.iter().take(SHOWN) {
        message.push('\n');
        message.push_str(line);
    }
    if outcome.failed.len() > SHOWN {
        message.push_str(&format!("\n…y {} más", outcome.failed.len() - SHOWN));
    }
    message
}

/// Remove the app's manifest (`name.o2split.json`) of a file the CLI split,
/// once `name`, which the CLI joined next to it, is checked against the
/// manifest's size and whole-file SHA-256, as a download of that file alone
/// checks it (`transfer::download_cli_split`). A file that isn't there (it
/// failed, and is in the run's list) leaves the manifest as it was. One that
/// isn't the manifest's keeps the manifest too, and is the error: «file:
/// why».
async fn drop_split_manifest(manifest_path: &Path) -> Result<(), String> {
    let Some(file) = manifest_path
        .to_str()
        .and_then(|p| p.strip_suffix(".o2split.json"))
        .map(Path::new)
    else {
        return Ok(());
    };
    let Ok(meta) = tokio::fs::metadata(file).await else {
        return Ok(());
    };
    if !meta.is_file() {
        return Ok(());
    }
    let checked: Result<(), String> = async {
        let raw = tokio::fs::read(manifest_path)
            .await
            .map_err(|e| format!("no se puede leer su manifiesto: {e}"))?;
        let manifest: CliSplitManifest = serde_json::from_slice(&raw)
            .map_err(|e| format!("su manifiesto no es válido: {e}"))?;
        if meta.len() != manifest.size {
            return Err(format!(
                "mide {} bytes y su manifiesto dice {}",
                meta.len(),
                manifest.size
            ));
        }
        if !transfer::sha256_file(file)
            .await?
            .eq_ignore_ascii_case(manifest.sha256.trim())
        {
            return Err("el SHA-256 del archivo unido no coincide con el de su manifiesto".into());
        }
        Ok(())
    }
    .await;
    checked.map_err(|err| format!("{}: {err}", file.display()))?;
    let _ = tokio::fs::remove_file(manifest_path).await;
    Ok(())
}

/// Join the parts a manifest (`name.o2manifest.json`) lists, next to it,
/// into `name`, checking each part's size and SHA-256 and the whole file's.
/// Then the parts and the manifest go. `Ok(false)` if `name` was already
/// there whole (its leftover parts go too). On any mismatch nothing is
/// saved and the parts stay.
pub async fn join_app_parts(manifest_path: &Path) -> Result<bool, String> {
    let dir = manifest_path
        .parent()
        .ok_or("el manifiesto no está en una carpeta")?;
    let base = manifest_path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".o2manifest.json"))
        .ok_or("no es un manifiesto de partes")?;
    let raw = tokio::fs::read(manifest_path)
        .await
        .map_err(|e| format!("no se puede leer el manifiesto: {e}"))?;
    let manifest: ChunkManifest =
        serde_json::from_slice(&raw).map_err(|e| format!("manifiesto no válido: {e}"))?;
    // Only the file's own parts, next to the manifest (`name.o2part.NNN`):
    // a manifest from the cloud mustn't make the app read or write anywhere
    // else, nor remove as a part another file of the folder, the file
    // itself or the manifest.
    let own_part =
        |name: &str| {
            transfer::split_part_name(name)
                .is_some_and(|(of, _)| transfer::name_key(&of) == transfer::name_key(base))
        };
    if transfer::name_key(&manifest.name) != transfer::name_key(base)
        || manifest.parts.is_empty()
        || !manifest.parts.iter().all(|p| own_part(&p.name))
    {
        return Err("manifiesto no válido".into());
    }
    let dest = dir.join(base);
    let parts: Vec<PathBuf> = manifest.parts.iter().map(|p| dir.join(&p.name)).collect();
    let remove_parts = || async {
        for part in &parts {
            let _ = tokio::fs::remove_file(part).await;
        }
        let _ = tokio::fs::remove_file(manifest_path).await;
    };

    // Parts the CLI takes for its own (a first part up to 64 bytes under
    // its part size, 4000 MiB; the app's were 3500 MiB) come down joined
    // as `name.o2part`.
    let joined_by_cli = dir.join(format!("{base}.o2part"));

    if let Ok(meta) = tokio::fs::metadata(&dest).await {
        if meta.len() == manifest.size {
            remove_parts().await;
            let _ = tokio::fs::remove_file(&joined_by_cli).await;
            return Ok(false);
        }
        return Err(format!("ya hay un {base} de otro tamaño"));
    }

    if !parts.iter().any(|p| p.exists())
        && tokio::fs::metadata(&joined_by_cli)
            .await
            .is_ok_and(|m| m.len() == manifest.size)
    {
        if !transfer::sha256_file(&joined_by_cli)
            .await?
            .eq_ignore_ascii_case(&manifest.sha256)
        {
            return Err("el SHA-256 del archivo unido no coincide".into());
        }
        transfer::move_into_place(&joined_by_cli, &dest).await?;
        let _ = tokio::fs::remove_file(manifest_path).await;
        return Ok(true);
    }

    let partial = transfer::partial_path(&dest);
    let result: Result<(), String> = async {
        let mut out = tokio::fs::File::create(&partial)
            .await
            .map_err(|e| format!("no se puede crear {}: {e}", partial.display()))?;
        let mut whole = Sha256::new();
        let mut buffer = vec![0u8; transfer::READ_BUFFER];
        for (part, path) in manifest.parts.iter().zip(&parts) {
            let mut input = tokio::fs::File::open(path)
                .await
                .map_err(|_| format!("falta la parte {}", part.name))?;
            let mut hasher = Sha256::new();
            let mut len = 0u64;
            loop {
                let read = input.read(&mut buffer).await.map_err(|e| e.to_string())?;
                if read == 0 {
                    break;
                }
                out.write_all(&buffer[..read])
                    .await
                    .map_err(|e| e.to_string())?;
                hasher.update(&buffer[..read]);
                whole.update(&buffer[..read]);
                len += read as u64;
            }
            if len != part.size {
                return Err(format!(
                    "la parte {} mide {len} bytes y debería medir {}",
                    part.name, part.size
                ));
            }
            if let Some(expected) = &part.sha256
                && !hex::encode(hasher.finalize()).eq_ignore_ascii_case(expected)
            {
                return Err(format!("el SHA-256 de la parte {} no coincide", part.name));
            }
        }
        out.flush().await.map_err(|e| e.to_string())?;
        drop(out);
        if !hex::encode(whole.finalize()).eq_ignore_ascii_case(&manifest.sha256) {
            return Err("el SHA-256 del archivo unido no coincide; no se ha guardado".into());
        }
        transfer::move_into_place(&partial, &dest).await
    }
    .await;
    if let Err(err) = result {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(err);
    }
    remove_parts().await;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ManifestPart;

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2/transfers")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn exit(code: i32) -> cli::CliExit {
        cli::CliExit {
            code,
            output: cli::CliOutput {
                stdout: String::new(),
                stderr: String::new(),
            },
        }
    }

    /// A CLI 2.2.0 `download-dir --json-lines` run, its lines through
    /// `Progress::take` as `download_folder` takes them, and how it ended.
    fn run_of(text: &str, code: i32) -> (Progress, Result<(), String>) {
        let mut progress = Progress::default();
        for line in text.lines() {
            assert!(progress.take(line), "{line}");
            // Never past the total.
            assert!(progress.bytes_done() <= progress.bytes_total.max(progress.bytes_finished));
        }
        let ended = progress.ended(&exit(code));
        (progress, ended)
    }

    #[test]
    fn follows_download_dir_events() {
        // The folder by its typed ID (CLI 2.5.0), as the queue's job gives it.
        assert_eq!(
            download_args(&crate::target::folder(2), Path::new("/d/out")),
            [
                "download-dir",
                "folder:2",
                "-o",
                "/d/out",
                "-j",
                "2",
                "--json-lines"
            ]
        );
        // As the app runs it: two downloaded, one there already (the order
        // they end in varies).
        let (mut p, ended) = run_of(&fixture("download-dir.jsonl"), 0);
        assert_eq!(ended, Ok(()));
        assert_eq!((p.started, p.files_total, p.bytes_total), (true, 3, 6));
        assert_eq!((p.files_done, p.downloaded, p.skipped), (3, 2, 1));
        assert_eq!(p.bytes_done(), 6);
        assert!(p.failed.is_empty() && p.manifests.is_empty());
        assert!(!p.take("→ Downloading /Fotos"));
        // `--json` says the same, in one object.
        let envelope: cli_schema::Envelope<Item> =
            cli_schema::parse_envelope(&fixture("download-dir.json")).unwrap();
        let mut q = Progress::default();
        for item in envelope.items {
            q.take_item(item);
        }
        assert_eq!((q.files_done, q.downloaded, q.skipped), (3, 2, 1));
        // The same folder named `folder:2` (CLI 2.5.0): the same run.
        let (p, ended) = run_of(&fixture("download-dir-folder-id.jsonl"), 0);
        assert_eq!(ended, Ok(()));
        assert_eq!((p.files_done, p.downloaded, p.skipped), (3, 2, 1));
    }

    #[test]
    fn follows_files_coming_down_at_once() {
        // Two at once (`-j`): progress by `rel`, the folder's own name
        // first (how many lines and their bytes vary: not compared).
        let mut p = Progress::default();
        for line in fixture("download-dir-progress.jsonl").lines() {
            p.take(line);
            assert!(
                p.in_flight
                    .keys()
                    .all(|rel| rel == "Fotos/a.mp4" || rel == "Fotos/sub/b.mp4")
            );
        }
        assert!(p.in_flight.is_empty());
        assert_eq!((p.downloaded, p.bytes_done()), (2, 600_000));
    }

    #[test]
    fn finds_the_apps_manifests_by_their_file_on_disk() {
        // `path` is where a file is in O2 now; the manifest to join is the
        // one on disk, `local`.
        let text = fixture("download-dir.jsonl");
        let item = text
            .lines()
            .find(|l| l.contains(r#""name":"a.txt""#))
            .unwrap();
        let mut p = Progress::default();
        p.take(&item.replace("a.txt", "movie.mkv.o2manifest.json"));
        p.take(
            &item
                .replace("a.txt", "clip.mov.o2split.json")
                .replace("downloaded", "skipped\",\"reason\":\"same"),
        );
        assert_eq!(
            p.manifests.iter().collect::<Vec<_>>(),
            [Path::new(
                "/fixture/local/out/Fotos/movie.mkv.o2manifest.json"
            )]
        );
        assert_eq!(
            p.split_manifests.iter().collect::<Vec<_>>(),
            [Path::new("/fixture/local/out/Fotos/clip.mov.o2split.json")]
        );
        // Without a file on disk, none.
        let mut p = Progress::default();
        p.take(&item.replace("a.txt", "x.o2manifest.json").replace(
            r#""local":"/fixture/local/out/Fotos/x.o2manifest.json","#,
            "",
        ));
        assert_eq!(p.downloaded, 1);
        assert!(p.manifests.is_empty());
    }

    #[test]
    fn says_which_files_failed() {
        // One file answered 404: listed with its cloud path and the CLI's
        // words; the run went through (exit 6).
        let (p, ended) = run_of(&fixture("download-dir-failed.jsonl"), 6);
        assert_eq!(ended, Ok(()));
        assert_eq!(
            p.failed,
            ["/Fotos/sub/c.txt: API error: Download failed (status 404 Not Found): Not Found"]
        );
        assert_eq!((p.files_done, p.downloaded, p.skipped), (3, 1, 1));
        let outcome = FolderDownload {
            files: p.files_total,
            downloaded: p.downloaded,
            skipped: p.skipped,
            joined: 0,
            failed: p.failed.clone(),
        };
        assert!(failed_message(&outcome).starts_with("No se pudieron descargar 1 de 3 archivos\n"));
    }

    #[test]
    fn an_ended_session_is_files_not_done() {
        // The session expired after the listing: the files not started
        // are `not_done`, for after logging in again, not failures.
        let (p, ended) = run_of(&fixture("download-dir-session-expired.jsonl"), 4);
        assert_eq!(ended, Err(cli::SESSION_EXPIRED.into()));
        assert_eq!((p.not_done, p.skipped, p.files_done), (2, 1, 1));
        assert!(p.failed.is_empty());
    }

    #[test]
    fn a_stopped_run_is_not_a_download() {
        // SIGTERM (the app quitting): what was done, then `cancelled`.
        let (p, ended) = run_of(&fixture("download-dir-cancelled.jsonl"), 130);
        assert_eq!(ended, Err("Se ha detenido la descarga.".into()));
        assert_eq!(p.files_done, 2);
        // SIGKILL: no `end`, no exit code.
        let text = fixture("download-dir.jsonl");
        let cut: String = text
            .lines()
            .filter(|l| !l.starts_with(r#"{"event":"end""#))
            .map(|l| format!("{l}\n"))
            .collect();
        let (_, ended) = run_of(&cut, -1);
        assert_eq!(
            ended,
            Err("El CLI terminó con el código -1 sin decir por qué.".into())
        );
    }

    #[test]
    fn a_mirror_to_disk_reads_too() {
        // `--update --delete` (not the app's yet): updated is downloaded,
        // what goes into the local trash isn't a file of the folder.
        let (p, ended) = run_of(&fixture("download-dir-update-delete.jsonl"), 0);
        assert_eq!(ended, Ok(()));
        assert_eq!((p.files_done, p.downloaded, p.skipped), (3, 2, 1));
        let (p, ended) = run_of(&fixture("download-dir-delete-withheld.jsonl"), 6);
        assert_eq!(ended, Ok(()));
        assert_eq!(p.failed.len(), 1);
    }

    fn manifest_for(dir: &Path, name: &str, parts: &[&[u8]]) -> PathBuf {
        let mut whole = Sha256::new();
        let mut entries = Vec::new();
        for (i, data) in parts.iter().enumerate() {
            let part_name = format!("{name}.o2part.{:03}", i + 1);
            std::fs::write(dir.join(&part_name), data).unwrap();
            whole.update(data);
            entries.push(ManifestPart {
                name: part_name,
                size: data.len() as u64,
                sha256: Some(hex::encode(Sha256::digest(data))),
            });
        }
        let manifest = ChunkManifest {
            format: "o2cloud-chunks".into(),
            version: 1,
            name: name.into(),
            size: parts.iter().map(|p| p.len() as u64).sum(),
            sha256: hex::encode(whole.finalize()),
            chunk_size: 4,
            parts: entries,
            created_at: None,
        };
        let path = dir.join(format!("{name}.o2manifest.json"));
        std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        path
    }

    #[tokio::test]
    async fn joins_the_apps_parts_and_checks_them() {
        let dir = std::env::temp_dir().join(format!("o2-join-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        // Joined, then parts and manifest gone.
        let manifest = manifest_for(&dir, "movie.mkv", &[b"abcd", b"efgh", b"ij"]);
        assert_eq!(join_app_parts(&manifest).await, Ok(true));
        assert_eq!(std::fs::read(dir.join("movie.mkv")).unwrap(), b"abcdefghij");
        assert!(!manifest.exists() && !dir.join("movie.mkv.o2part.001").exists());

        // A damaged part: nothing saved, the parts stay.
        let manifest = manifest_for(&dir, "bad.bin", &[b"1234", b"56"]);
        std::fs::write(dir.join("bad.bin.o2part.002"), b"XX").unwrap();
        assert!(
            join_app_parts(&manifest)
                .await
                .unwrap_err()
                .contains("SHA-256")
        );
        assert!(!dir.join("bad.bin").exists());
        assert!(dir.join("bad.bin.o2part.001").exists() && manifest.exists());

        // Already there whole (an earlier run): only the leftovers go.
        let manifest = manifest_for(&dir, "done.bin", &[b"1234", b"56"]);
        std::fs::write(dir.join("done.bin"), b"123456").unwrap();
        assert_eq!(join_app_parts(&manifest).await, Ok(false));
        assert!(!manifest.exists() && !dir.join("done.bin.o2part.001").exists());

        // Parts the CLI took for its own and joined as `name.o2part`.
        let manifest = manifest_for(&dir, "cli.bin", &[b"1234", b"56"]);
        std::fs::remove_file(dir.join("cli.bin.o2part.001")).unwrap();
        std::fs::remove_file(dir.join("cli.bin.o2part.002")).unwrap();
        std::fs::write(dir.join("cli.bin.o2part"), b"123456").unwrap();
        assert_eq!(join_app_parts(&manifest).await, Ok(true));
        assert_eq!(std::fs::read(dir.join("cli.bin")).unwrap(), b"123456");
        assert!(!manifest.exists() && !dir.join("cli.bin.o2part").exists());

        // A part name that leaves the folder is refused.
        let manifest = manifest_for(&dir, "evil.bin", &[b"1"]);
        let mut m: ChunkManifest =
            serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        m.parts[0].name = "../outside".into();
        std::fs::write(&manifest, serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!(
            join_app_parts(&manifest).await,
            Err("manifiesto no válido".into())
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_split_manifest_goes_once_its_file_is_checked() {
        let dir = std::env::temp_dir().join(format!("o2-split-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let split_manifest = |name: &str, whole: &[u8]| {
            let manifest = CliSplitManifest {
                format: "o2cloud-cli-split".into(),
                version: 1,
                name: name.into(),
                size: whole.len() as u64,
                sha256: hex::encode(Sha256::digest(whole)),
                part_size: None,
                parts: Vec::new(),
                created_at: None,
            };
            let path = dir.join(format!("{name}.o2split.json"));
            std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
            path
        };

        // The file the CLI joined is the manifest's: the manifest goes.
        let manifest = split_manifest("a.bin", b"123456");
        std::fs::write(dir.join("a.bin"), b"123456").unwrap();
        assert_eq!(drop_split_manifest(&manifest).await, Ok(()));
        assert!(!manifest.exists() && dir.join("a.bin").exists());

        // Of its size, with other contents: said, and both stay.
        let manifest = split_manifest("b.bin", b"123456");
        std::fs::write(dir.join("b.bin"), b"12345X").unwrap();
        let err = drop_split_manifest(&manifest).await.unwrap_err();
        assert!(err.contains("b.bin: ") && err.contains("SHA-256"), "{err}");
        assert!(manifest.exists() && dir.join("b.bin").exists());

        // Cut short.
        let manifest = split_manifest("c.bin", b"123456");
        std::fs::write(dir.join("c.bin"), b"123").unwrap();
        let err = drop_split_manifest(&manifest).await.unwrap_err();
        assert!(err.contains("mide 3 bytes"), "{err}");
        assert!(manifest.exists());

        // A manifest that says nothing to check the file against.
        let manifest = dir.join("d.bin.o2split.json");
        std::fs::write(&manifest, b"{").unwrap();
        std::fs::write(dir.join("d.bin"), b"123456").unwrap();
        let err = drop_split_manifest(&manifest).await.unwrap_err();
        assert!(err.contains("manifiesto no es válido"), "{err}");
        assert!(manifest.exists());

        // The file didn't come down: nothing to check, nothing removed.
        let manifest = split_manifest("e.bin", b"123456");
        assert_eq!(drop_split_manifest(&manifest).await, Ok(()));
        assert!(manifest.exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_manifest_names_only_its_files_own_parts() {
        let dir = std::env::temp_dir().join(format!("o2-join-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        // The file is there whole, so what the manifest lists would go as
        // its leftover parts: another file of the folder, another file's
        // part, the file itself, the manifest. All refused, and still there.
        for listed in [
            "notas.txt",
            "otro.bin.o2part.001",
            "a.bin",
            "a.bin.o2manifest.json",
            "a.bin.o2part.x",
        ] {
            let manifest = manifest_for(&dir, "a.bin", &[b"1234"]);
            std::fs::write(dir.join("a.bin"), b"1234").unwrap();
            std::fs::write(dir.join("notas.txt"), b"mine").unwrap();
            std::fs::write(dir.join("otro.bin.o2part.001"), b"1234").unwrap();
            std::fs::write(dir.join("a.bin.o2part.x"), b"1234").unwrap();
            let mut m: ChunkManifest =
                serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
            m.parts[0].name = listed.into();
            std::fs::write(&manifest, serde_json::to_vec(&m).unwrap()).unwrap();
            assert_eq!(
                join_app_parts(&manifest).await,
                Err("manifiesto no válido".into()),
                "{listed}"
            );
            assert!(dir.join(listed).exists(), "{listed}");
            assert!(dir.join("a.bin").exists() && manifest.exists(), "{listed}");
        }

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `download-dir` against a real account, read as the app reads it, then
    /// the app's parts joined. Run with `O2CLOUD_LIVE_CLI=<o2cloud 2.5.0+>
    /// cargo test live_download_dir -- --ignored --nocapture`. It works in a
    /// folder `/o2app-live-dl` it creates and moves to O2's trash.
    #[tokio::test]
    #[ignore]
    async fn live_download_dir() {
        let Ok(cli) = std::env::var("O2CLOUD_LIVE_CLI") else {
            panic!("set O2CLOUD_LIVE_CLI to the o2cloud binary");
        };
        let run = |args: &[&str], env: &[(&str, &str)]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .envs(env.iter().copied())
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        };
        // The CLI joins parts of its own size; 100 bytes for this test.
        let small_parts = [("O2CLOUD_PART_SIZE", "100")];
        let tmp = std::env::temp_dir().join(format!("o2-live-dl-{}", std::process::id()));
        let (src, out) = (tmp.join("src"), tmp.join("out"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&out).unwrap();

        let (code, stdout, stderr) = run(&["mkdir", "-p", "/o2app-live-dl", "--json"], &[]);
        assert_eq!(code, 0, "{stderr}");
        // `mkdir -p`: an item per folder of the path, the last one's.
        let created: cli_schema::Envelope<Item> = cli_schema::parse_envelope(&stdout).unwrap();
        let folder = crate::target::folder(created.items.last().and_then(Item::id).unwrap());

        // A plain file, one with emoji (O2 drops them from the name), one the
        // CLI splits, and two in the app's own parts with their manifests:
        // `clip.bin`'s first part is far from the CLI's part size, so it
        // comes down in parts; `movie.bin`'s is within 64 bytes of it, so
        // the CLI joins it as `movie.bin.o2part`.
        let split: Vec<u8> = (0..250u32).map(|i| (i % 251) as u8).collect();
        let movie_parts: [&[u8]; 2] = [&[7u8; 64], &[9u8; 36]];
        let clip_parts: [&[u8]; 2] = [&[3u8; 30], &[4u8; 20]];
        std::fs::write(src.join("a.txt"), b"hola").unwrap();
        std::fs::write(src.join("emoji 😀.txt"), b"emoji").unwrap();
        std::fs::write(src.join("split.bin"), &split).unwrap();
        let movie = manifest_for(&src, "movie.bin", &movie_parts);
        let clip = manifest_for(&src, "clip.bin", &clip_parts);
        let uploads = [
            (src.join("a.txt"), false),
            (src.join("emoji 😀.txt"), false),
            (src.join("split.bin"), true),
            (movie, false),
            (src.join("movie.bin.o2part.001"), false),
            (src.join("movie.bin.o2part.002"), false),
            (clip, false),
            (src.join("clip.bin.o2part.001"), false),
            (src.join("clip.bin.o2part.002"), false),
        ];
        for (path, parts) in &uploads {
            let path = path.to_string_lossy();
            let env: &[(&str, &str)] = if *parts { &small_parts } else { &[] };
            let (code, _, stderr) = run(&["upload", &path, "--folder", &folder, "--json"], env);
            assert_eq!(code, 0, "{path}: {stderr}");
        }

        // As the app runs it.
        let args = download_args(&folder, &out);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let download = || {
            let (code, stdout, stderr) = run(&args, &small_parts);
            let mut progress = Progress::default();
            for line in stdout.lines() {
                progress.take(line);
            }
            (code, progress, stderr)
        };
        // O2's folder listing takes a while to show new files. 8 jobs:
        // a.txt, the emoji file, split.bin, movie.bin.o2part, two clip parts
        // and two manifests.
        let mut first = None;
        for _ in 0..6 {
            std::thread::sleep(std::time::Duration::from_secs(15));
            let (code, progress, stderr) = download();
            assert_eq!(code, 0, "{stderr}");
            if progress.files_total == 8 {
                first = Some(progress);
                break;
            }
            println!("listed {} of 8 files; waiting", progress.files_total);
        }
        let first = first.expect("O2 never listed the 8 files");
        println!("first: {first:?}");
        assert!(first.started && first.failed.is_empty(), "{first:?}");
        assert_eq!((first.files_done, first.downloaded), (8, 8));
        assert_eq!(first.bytes_done(), first.bytes_total);
        let local = out.join("o2app-live-dl");
        assert_eq!(std::fs::read(local.join("a.txt")).unwrap(), b"hola");
        assert_eq!(std::fs::read(local.join("split.bin")).unwrap(), split);
        assert_eq!(first.manifests.len(), 2, "{first:?}");
        for manifest in &first.manifests {
            assert_eq!(
                join_app_parts(manifest).await,
                Ok(true),
                "{}",
                manifest.display()
            );
        }
        assert_eq!(
            std::fs::read(local.join("movie.bin")).unwrap(),
            [movie_parts[0], movie_parts[1]].concat()
        );
        assert_eq!(
            std::fs::read(local.join("clip.bin")).unwrap(),
            [clip_parts[0], clip_parts[1]].concat()
        );
        let mut left: Vec<String> = std::fs::read_dir(&local)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["a.txt", "clip.bin", "emoji .txt", "movie.bin", "split.bin"]
        );

        // Again: what's there is skipped. The app's parts come down again
        // (they were joined and removed) and only their leftovers go.
        let (code, again, stderr) = download();
        assert_eq!(code, 0, "{stderr}");
        println!("again: {again:?}");
        assert!(again.failed.is_empty(), "{again:?}");
        assert_eq!(again.skipped, 3, "{again:?}");
        for manifest in &again.manifests {
            assert_eq!(join_app_parts(manifest).await, Ok(false));
        }
        let mut left_again: Vec<String> = std::fs::read_dir(&local)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left_again.sort();
        assert_eq!(left_again, left);

        let _ = run(&["rm", "-r", "-y", "/o2app-live-dl"], &[]);
        // Out of the trash too: it counts toward the folder limit. O2 may
        // take some seconds to list it there (until then, exit 3).
        // `folder` is its typed ID already (`folder:<id>`).
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(3));
            if run(&["trash", "rm", &folder, "-y", "--json"], &[]).0 != 3 {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
