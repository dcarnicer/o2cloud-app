//! Downloading a whole folder with the CLI's `download-dir`: its progress in
//! the transfer row, and afterwards the files this app once uploaded in its
//! own parts (`name.o2part.NNN` + `name.o2manifest.json`), which the CLI
//! brings down as they are, joined and checked against their SHA-256. The
//! CLI joins the files it split itself.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cli;
use crate::transfer::{self, Watchdog};
use crate::types::{ChunkManifest, TransferProgress};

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
    /// Bytes of the files done (downloaded or already there).
    bytes_finished: u64,
    /// Bytes so far of each file being downloaded, by its local path.
    in_flight: HashMap<String, u64>,
    /// «cloud path: error» of each file that failed.
    pub failed: Vec<String>,
    /// The app's own part manifests now on disk, to join their parts.
    pub manifests: BTreeSet<PathBuf>,
    /// The app's manifests of files the CLI split (and joined).
    pub split_manifests: BTreeSet<PathBuf>,
    /// The error the run ended with (in its `end` event).
    pub error: Option<cli::RunError>,
}

impl Progress {
    /// Take one line of the CLI's stdout. Whether it was an event.
    pub fn take(&mut self, line: &str) -> bool {
        let Ok(event) = serde_json::from_str::<Value>(line) else {
            return false;
        };
        // A file in flight and its item, by the path the CLI gives both.
        let key = event["rel"]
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
                    .insert(key, event["bytes"].as_u64().unwrap_or(0));
            }
            Some("item") => {
                self.in_flight.remove(&key);
                self.files_done += 1;
                match event["action"].as_str() {
                    Some(action @ ("downloaded" | "updated" | "skipped")) => {
                        if action == "skipped" {
                            self.skipped += 1;
                        } else {
                            self.downloaded += 1;
                        }
                        self.bytes_finished += event["size"].as_u64().unwrap_or(0);
                        if let Some(path) = event["local"].as_str() {
                            if path.ends_with(".o2manifest.json") {
                                self.manifests.insert(PathBuf::from(path));
                            } else if path.ends_with(".o2split.json") {
                                self.split_manifests.insert(PathBuf::from(path));
                            }
                        }
                    }
                    _ => {
                        let cloud = event["path"]
                            .as_str()
                            .or_else(|| event["name"].as_str())
                            .unwrap_or("?");
                        self.failed.push(format!("{cloud}: {}", cli::item_error(&event)));
                    }
                }
            }
            Some("end") => {
                self.error = event["error"]
                    .is_object()
                    .then(|| serde_json::from_value(event["error"].clone()).unwrap_or_default());
            }
            _ => return false,
        }
        true
    }

    /// Bytes downloaded or found already there, never past the total.
    pub fn bytes_done(&self) -> u64 {
        let done = self.bytes_finished + self.in_flight.values().sum::<u64>();
        done.min(self.bytes_total.max(self.bytes_finished))
    }

    /// What the transfer row says while it runs.
    fn message(&self) -> String {
        if self.started {
            format!("{} de {} archivos", self.files_done, self.files_total)
        } else {
            "Preparando la lista de archivos…".into()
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

/// Download the cloud folder `target` (its ID) into the local folder `dest`,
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

    let args = vec![
        "download-dir".to_string(),
        target.to_string(),
        "-o".to_string(),
        dest.to_string_lossy().into_owned(),
        "--json-lines".to_string(),
    ];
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

    if exit.code != 0 {
        match &progress.error {
            Some(error) if error.session_ended() => {
                return Err(cli::SESSION_EXPIRED.into());
            }
            // Some files failed: the rest are there, and joined below.
            Some(error) if error.code == "partial_failure" => {}
            Some(error) => return Err(error.message.clone()),
            None => return Err(cli::error_detail(&exit.output.stderr).to_string()),
        }
    }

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
    // the app, and the file it describes is there.
    for manifest in &progress.split_manifests {
        if let Some(file) = manifest
            .to_str()
            .and_then(|p| p.strip_suffix(".o2split.json"))
            .map(Path::new)
            && file.is_file()
        {
            let _ = tokio::fs::remove_file(manifest).await;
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
    // Only plain names next to the manifest: a manifest from the cloud
    // mustn't make the app read or write anywhere else.
    let plain =
        |name: &str| !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\']);
    if manifest.name != base
        || manifest.parts.is_empty()
        || !manifest.parts.iter().all(|p| plain(&p.name))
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

    #[test]
    fn follows_download_dir_events() {
        let mut p = Progress::default();
        assert!(!p.take("→ Downloading /Fotos"));
        assert!(p.take(
            r#"{"event":"start","schema":2,"command":"download-dir","run":"r","dry_run":false,"files":4,"bytes":400}"#
        ));
        assert_eq!((p.started, p.files_total, p.bytes_total), (true, 4, 400));
        p.take(r#"{"event":"progress","rel":"Fotos/a.jpg","bytes":40,"size":100}"#);
        p.take(r#"{"event":"progress","rel":"Fotos/b.jpg","bytes":10,"size":100}"#);
        assert_eq!(p.bytes_done(), 50);
        p.take(r#"{"event":"item","kind":"file","action":"downloaded","ids":[1],"name":"a.jpg","path":"/Fotos/a.jpg","local":"/d/Fotos/a.jpg","rel":"Fotos/a.jpg","size":100}"#);
        assert_eq!((p.files_done, p.downloaded, p.bytes_done()), (1, 1, 110));
        p.take(r#"{"event":"item","kind":"file","action":"failed","ids":[2],"name":"b.jpg","path":"/Fotos/b.jpg","local":"/d/Fotos/b.jpg","rel":"Fotos/b.jpg","size":100,"error":{"code":"network","message":"HTTP request failed","retryable":true,"status":null,"sapi_code":null}}"#);
        p.take(r#"{"event":"item","kind":"file","action":"skipped","reason":"same","ids":[3],"name":"big.mkv.o2manifest.json","path":"/Fotos/big.mkv.o2manifest.json","local":"/d/Fotos/big.mkv.o2manifest.json","rel":"Fotos/big.mkv.o2manifest.json","size":100}"#);
        // `--update`: a newer copy in the cloud replaced the local one.
        p.take(r#"{"event":"item","kind":"file","action":"updated","ids":[4],"name":"c.jpg","path":"/Fotos/c.jpg","local":"/d/Fotos/c.jpg","rel":"Fotos/c.jpg","size":100}"#);
        assert_eq!((p.files_done, p.downloaded, p.skipped), (4, 2, 1));
        assert_eq!(p.failed, ["/Fotos/b.jpg: HTTP request failed"]);
        assert!(
            p.manifests
                .contains(Path::new("/d/Fotos/big.mkv.o2manifest.json"))
        );
        // Never past the total, even if sizes disagree.
        assert!(p.bytes_done() <= 400);
        p.take(r#"{"event":"end","summary":{"files":4,"downloaded":1,"updated":1,"skipped":1,"failed":1,"bytes":200},"error":{"code":"partial_failure","message":"1 of 4 files failed to download","retryable":false,"exit_code":6,"status":null,"sapi_code":null}}"#);
        assert_eq!(
            p.error.as_ref().map(|e| e.code.as_str()),
            Some("partial_failure")
        );
        // A run that ended well has no error.
        let mut ok = Progress::default();
        ok.take(r#"{"event":"end","summary":{"files":0}}"#);
        assert!(ok.error.is_none());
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

    /// `download-dir` against a real account, read as the app reads it, then
    /// the app's parts joined. Run with `O2CLOUD_LIVE_CLI=<o2cloud 1.4.2+>
    /// cargo test live_download_dir -- --ignored --nocapture`. It works in a
    /// folder `/o2app-live-dl` it creates and moves to O2's trash.
    #[tokio::test]
    #[ignore]
    async fn live_download_dir() {
        let Ok(cli) = std::env::var("O2CLOUD_LIVE_CLI") else {
            panic!("set O2CLOUD_LIVE_CLI to the o2cloud binary");
        };
        let run = |args: &[&str], env: &[(&str, &str)]| {
            let out = std::process::Command::new(&cli)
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
        let created = cli::parse_run(&cli::CliOutput {
            stdout,
            stderr: String::new(),
        })
        .unwrap();
        let folder = created.items.last().unwrap()["ids"][0]
            .as_u64()
            .unwrap()
            .to_string();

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

        let target = out.to_string_lossy().into_owned();
        let download = || {
            let (code, stdout, stderr) = run(
                &["download-dir", &folder, "-o", &target, "--json-lines"],
                &small_parts,
            );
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
        let target = format!("folder:{folder}");
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_secs(3));
            if run(&["trash", "rm", &target, "-y", "--json"], &[]).0 != 3 {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
