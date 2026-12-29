use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::cli;
use crate::cli_schema::{self, Action, CliError, EndEvent, Envelope, Event, Item, Kind, Reason};
use crate::types::{
    ChunkManifest, CliSplitManifest, LogicalFile, ManifestPart, PartRef, RemoteFile,
    TransferProgress, UploadConflict, UploadItem, UploadOutput,
};

pub(crate) const READ_BUFFER: usize = 1024 * 1024;

/// The CLI's split part size, the same since 0.9: 4000 MiB. The app uses the
/// same layout to write the manifest that turns a CLI split into a verified
/// logical file. Keep this in sync with `o2cloud-cli`'s `DEFAULT_PART_SIZE`.
pub(crate) const CLI_PART_SIZE: u64 = 4000 * 1024 * 1024;

/// The largest file the CLI sends whole: O2's own limit, 4 GiB to the byte
/// (its `MAX_WHOLE_SIZE`, since 2.7.1). Up to 2.7.0 it split them from
/// `CLI_PART_SIZE` on (see `goes_in_parts`).
pub(crate) const CLI_MAX_WHOLE_SIZE: u64 = 4096 * 1024 * 1024;

/// How much smaller than `CLI_PART_SIZE` the CLI's full parts may be: it
/// takes some bytes off when the file is an exact multiple of it (its
/// `PART_SHRINK_MAX`).
const CLI_PART_SHRINK_MAX: u64 = 64;
const CLI_MAX_PARTS: u64 = 999;

/// Fallback part size for the app's own `.o2part` chunking if
/// `PREFER_CLI_SPLIT` is turned off. It is a constant now: the user-facing
/// chunk-size setting was removed because the CLI owns that decision.
pub const APP_CHUNK_SIZE: u64 = 3500 * 1024 * 1024;

/// Prototype switch: files over 4 GiB are split by the CLI and get an
/// `o2split.json` manifest from the app; smaller files go up as a single
/// file. Set this to false to return to the app's own `.o2part` chunking.
const PREFER_CLI_SPLIT: bool = true;

/// Hashing a file before uploading costs one full read. On a slow external
/// disk that takes minutes per file (a 20 GB video at 40 MB/s is over eight
/// minutes), and a batch would not start uploading until every file had been
/// read. Above this size the file is only hashed when something in O2 or the
/// library already has its size: a content duplicate must have the same size,
/// so a unique size cannot be one. Name+size matching still runs for every
/// file, and the SHA-256 is recorded after the upload.
pub const PREFLIGHT_HASH_MAX_BYTES: u64 = 512 * 1024 * 1024;

pub fn should_hash_before_upload(size: u64, same_size_exists: bool) -> bool {
    size <= PREFLIGHT_HASH_MAX_BYTES || same_size_exists
}

pub(crate) fn emit(app: &AppHandle, progress: TransferProgress) {
    let _ = app.emit("transfer-progress", progress);
}

/// Mark a transfer as failed, so its row doesn't look stuck.
pub fn emit_failed(app: &AppHandle, transfer_id: &str, kind: &str, name: &str, err: &str) {
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: kind.into(),
            name: name.into(),
            phase: "error".into(),
            current: 0,
            total: 0,
            bytes_done: 0,
            bytes_total: 0,
            message: err.into(),
        },
    );
}

/// `--folder folder:<id>`: into that folder only (CLI 2.5.0); none, the
/// root.
fn append_folder_arg(args: &mut Vec<String>, folder_id: Option<u64>) {
    if let Some(id) = folder_id {
        args.push("--folder".into());
        args.push(crate::target::folder(id));
    }
}

/// A transfer whose data stops moving for this long is stopped and tried
/// again. The CLI sets no time limit on sending or receiving file data, so
/// a dead connection would otherwise hold up the queue forever.
pub(crate) const STALLED_AFTER: Duration = Duration::from_secs(3 * 60);

/// How long O2 may take while no data can move: before a download's first
/// byte (the CLI lists the whole account first) and once an upload is sent
/// (O2 stores it before answering).
pub(crate) const WAITING_LIMIT: Duration = Duration::from_secs(15 * 60);

/// Files `upload-dir` and `download-dir` move at once (`-j`): as many as
/// the app's releases with CLI 1.9.1 did. Always given: 2.x moves 4 by
/// default, or the `jobs` of the user's config.toml of the CLI, and O2
/// already answers 408 to many uploads started at once.
pub(crate) const DIR_JOBS: &str = "2";

/// Beyond the CLI's own wait for an upload O2 didn't answer (see
/// `cli::Waiting::Unanswered`), before it is taken as stalled: its last
/// look at the folder, which may be slow when O2 is.
const UNANSWERED_MARGIN: Duration = Duration::from_secs(5 * 60);

/// Added to the error of an upload O2 didn't answer and the CLI didn't
/// find in the folder after waiting for it. O2 may still be storing it, so
/// the next attempt waits longer (see `retry_delay`).
const UNANSWERED_NOTE: &str = "O2 no contestó al recibirlo y no lo ha listado tras esperar";

/// The least wait before trying again an upload O2 didn't answer and
/// didn't list: sent again too soon, it would go up twice.
const UNANSWERED_RETRY_MIN: Duration = Duration::from_secs(10 * 60);

/// The waits before each new attempt at a transfer that failed for a reason
/// that may pass. At least a minute, so that an upload O2 stored despite the
/// error is in its listings by then (that takes up to 60 s); and long at the
/// end: on 2026-12-01 O2 answered 504 at the end of most 4 GB parts and
/// listed some only after more than 10 minutes, and each try resumes from
/// the parts it lists.
pub(crate) const RETRY_DELAYS: [Duration; 6] = [
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(4 * 60),
    Duration::from_secs(8 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(15 * 60),
];

/// How long uploads still go one at a time after trying again one that
/// failed because O2 couldn't keep up (`Calm`).
const CALM_AFTER: Duration = Duration::from_secs(5 * 60);

/// Until when O2 asks for calm: an upload failed for a reason that may pass
/// (408, 429, 5xx, a connection that died). No other starts beside one that
/// waits to try again, nor for a while after it does (`asks_for_calm`).
#[derive(Default)]
struct Calm {
    until: Option<Instant>,
}

impl Calm {
    /// An upload failed at `now`, and goes again in `delay`.
    fn ask(&mut self, now: Instant, delay: Duration) {
        self.until = self.until.max(Some(now + delay + CALM_AFTER));
    }

    fn asked(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }
}

static CALM: std::sync::Mutex<Calm> = std::sync::Mutex::new(Calm { until: None });

/// Whether uploads should go one at a time for now (see `Calm`).
pub(crate) fn asks_for_calm() -> bool {
    CALM.lock()
        .unwrap_or_else(|error| error.into_inner())
        .asked(Instant::now())
}

/// Note that an upload failed and goes again in `delay` (see `Calm`).
fn ask_for_calm(delay: Duration) {
    CALM.lock()
        .unwrap_or_else(|error| error.into_inner())
        .ask(Instant::now(), delay);
}

/// Held by each new attempt at a file of the queue: two that failed
/// together don't go again together.
static RETRY_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How the error of a transfer stopped by its `Watchdog` starts.
const STALLED: &str = "La transferencia se ha atascado";

/// Notices a transfer that has gone too long without moving.
pub(crate) struct Watchdog {
    last_move: Instant,
}

impl Watchdog {
    pub(crate) fn new() -> Self {
        Self {
            last_move: Instant::now(),
        }
    }

    pub(crate) fn moved(&mut self) {
        self.last_move = Instant::now();
    }

    /// Break once nothing has moved for `limit`.
    pub(crate) fn check(&self, limit: Duration) -> ControlFlow<String> {
        if self.last_move.elapsed() < limit {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(format!("{STALLED}: {} sin avanzar", minutes(limit)))
        }
    }
}

fn minutes(duration: Duration) -> String {
    format!("{} min", duration.as_secs().div_ceil(60))
}

/// Why one run of a transfer failed, as its retries need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    /// What the row shows: the CLI's words, below the app's explanation in
    /// Spanish when it has one; `SESSION_EXPIRED`; or a conflict
    /// (`CONFLICT_PREFIX`).
    pub message: String,
    /// Another run may well work (see `worth_retrying`).
    pub retry: bool,
}

impl Failed {
    fn new(message: impl Into<String>, retry: bool) -> Self {
        Self {
            message: message.into(),
            retry,
        }
    }

    /// An error of the app's own, or of a run with nothing to read: tried
    /// again only if it is the watchdog's (the transfer stalled).
    fn plain(message: String) -> Self {
        let retry = message.starts_with(STALLED);
        Self { message, retry }
    }

    /// What the CLI said of a transfer that failed: the run's error, or the
    /// file's.
    fn of(error: &CliError) -> Self {
        if error.session_ended() {
            Self::new(cli::SESSION_EXPIRED, false)
        } else if error.cancelled() {
            Self::new("Se ha cancelado.", false)
        } else {
            Self::new(explain(error), worth_retrying(error))
        }
    }
}

/// Whether a transfer the CLI failed may work if tried again. The CLI says
/// so (`retryable`): the connection failed or went dead (it gives up one
/// that moves nothing for 2 min), or O2 failed or was busy (5xx, 429).
/// Also 408: O2's front gave up waiting for the request before taking it
/// (42 of 109 files on 2026-12-03, each a few seconds in), so nothing was
/// stored and it can go again. And a download the CLI found short, or of a
/// file O2 has no link for yet (uploaded a moment ago): the CLI calls those
/// an API error and "not found", so only their words tell. Not when O2
/// refused it (e.g. MED-1020, the 4 GB limit), the session expired or a
/// local file couldn't be read or written.
pub(crate) fn worth_retrying(error: &CliError) -> bool {
    error.retryable
        || error.status == Some(408)
        || error.message.contains("Download incomplete")
        || error.message.contains("has no download URL yet")
}

/// How long to wait before trying a failed transfer again, if at all.
fn retry_delay(failed: &Failed, retries: usize) -> Option<Duration> {
    let delay = RETRY_DELAYS
        .get(retries)
        .copied()
        .filter(|_| failed.retry)?;
    Some(if failed.message.contains(UNANSWERED_NOTE) {
        delay.max(UNANSWERED_RETRY_MIN)
    } else {
        delay
    })
}

/// What a transfer's row says while it waits to try again. The row shows
/// the first line; the error is there on hover.
pub(crate) fn retry_notice(err: &str, delay: Duration, retry: usize) -> String {
    format!(
        "Ha fallado; reintento {retry} de {} en {}…\n{err}",
        RETRY_DELAYS.len(),
        minutes(delay)
    )
}

/// The error of a transfer that won't be tried again, saying how many runs
/// failed. Not for an expired session or a conflict: their callers tell
/// them by the exact message (`== SESSION_EXPIRED`, `conflict_of`), to
/// pause the queue for a login or ask the user, however many runs failed
/// before.
pub(crate) fn gave_up(err: String, retries: usize) -> String {
    if retries == 0 || err == cli::SESSION_EXPIRED || err.starts_with(CONFLICT_PREFIX) {
        err
    } else {
        format!("Ha fallado {} veces: {err}", retries + 1)
    }
}

/// Upload `path` with the CLI and return its new ID, trying again when it
/// fails for a reason that may pass. `sent` is called with how much of the
/// file the CLI has sent so far, each time that changes (its size once all
/// of it is on its way: see `all_sent`), and with 0 and a notice while
/// waiting to try again.
async fn cli_upload(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    sent: impl FnMut(u64, Option<&str>),
) -> Result<u64, String> {
    cli_upload_full(app, cli_path, path, folder_id, OnConflict::Ask, &[], false, sent)
        .await?
        .single_id()
}

/// What to do when the folder already has a file of that name with another
/// size (the CLI's `--on-conflict`, always given: a user's config.toml of
/// the CLI sets it otherwise).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnConflict {
    /// Don't upload it: the upload fails with a conflict (see
    /// `conflict_of`) for the user to decide (`--on-conflict fail`).
    Ask,
    /// Replace the cloud's copy (it goes to O2's trash once the new one is
    /// up).
    Overwrite,
    /// Leave the cloud's copy: used to resume a split upload, whose parts
    /// already in the folder are skipped.
    Skip,
    /// Keep both: O2 names the new one `name (1)` and the one there stays
    /// (`--on-conflict duplicate`). Only for a file sent whole
    /// (`upload_copy`): the parts of two versions would get mixed up.
    Duplicate,
}

/// `cli_upload` with the conflict policy, returning what the CLI said:
/// the ID(s), and the SHA-256 it computed while sending the file.
/// `before` (with `Duplicate`): the files of its name and of its copies'
/// names the folder had before the first try (`named_like`). `in_turn`:
/// each new attempt waits for that of another file to end (`RETRY_TURN`).
#[allow(clippy::too_many_arguments)]
async fn cli_upload_full(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    on_conflict: OnConflict,
    before: &[u64],
    in_turn: bool,
    mut sent: impl FnMut(u64, Option<&str>),
) -> Result<UploadOutput, String> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("No se puede leer {}: {e}", path.display()))?;
    let size = meta.len();
    let mut retries = 0;
    loop {
        let result: Result<UploadOutput, Failed> = async {
            let _turn = if in_turn && retries > 0 {
                Some(RETRY_TURN.lock().await)
            } else {
                None
            };
            // An upload can fail after O2 got all of it; sending it again
            // would make a duplicate.
            // A copy kept next to another version isn't listed under this
            // name, but as `name (1)`.
            if retries > 0
                && let Some(id) = match on_conflict {
                    OnConflict::Duplicate => {
                        let files = folder_files(app, cli_path, folder_id).await?;
                        own_copy(&files, &name, size, modified_secs(&meta), before)
                            .map(|file| file.id)
                    }
                    _ => find_uploaded(app, cli_path, folder_id, &name, size).await?,
                }
            {
                return Ok(UploadOutput {
                    id: Some(id),
                    ..Default::default()
                });
            }
            upload_attempt(app, cli_path, path, folder_id, on_conflict, 0, &mut sent).await
        }
        .await;
        let failed = match result {
            Ok(output) => return Ok(output),
            Err(failed) => failed,
        };
        let Some(delay) = retry_delay(&failed, retries) else {
            return Err(gave_up(failed.message, retries));
        };
        ask_for_calm(delay);
        retries += 1;
        sent(0, Some(&retry_notice(&failed.message, delay, retries)));
        tokio::time::sleep(delay).await;
    }
}

/// Upload a file with the CLI's native split. The CLI skips the parts
/// already in the folder (`--on-conflict skip`), so retrying is safe.
/// Returns the full `parts` list, including skipped parts. `skipped` is
/// what the parts already there hold (`parts_already_there`), which the
/// CLI's progress doesn't count: with it, `sent` is told the whole size
/// once the rest has been sent (see `all_sent`). A retry may find more
/// parts there (sent by the run before): its last wait then shows as
/// sending.
async fn cli_upload_split(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    on_conflict: OnConflict,
    skipped: u64,
    mut sent: impl FnMut(u64, Option<&str>),
) -> Result<UploadOutput, String> {
    // Resuming keeps the parts already there; the user's choice to
    // overwrite replaces another version's.
    let policy = match on_conflict {
        OnConflict::Overwrite => OnConflict::Overwrite,
        _ => OnConflict::Skip,
    };
    let mut retries = 0;
    loop {
        let result =
            upload_attempt(app, cli_path, path, folder_id, policy, skipped, &mut sent).await;
        let failed = match result {
            Ok(output) => return Ok(output),
            Err(failed) => failed,
        };
        let Some(delay) = retry_delay(&failed, retries) else {
            return Err(gave_up(failed.message, retries));
        };
        ask_for_calm(delay);
        retries += 1;
        sent(0, Some(&retry_notice(&failed.message, delay, retries)));
        tokio::time::sleep(delay).await;
    }
}

/// The ID of a file named `name` with `size` bytes in `folder_id`, if O2
/// lists one.
async fn find_uploaded(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: Option<u64>,
    name: &str,
    size: u64,
) -> Result<Option<u64>, Failed> {
    let files = folder_files(app, cli_path, folder_id).await?;
    Ok(files
        .into_iter()
        .find(|file| file.name == name && file.size == Some(size))
        .map(|file| file.id))
}

fn modified_secs(meta: &std::fs::Metadata) -> Option<i64> {
    let since = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
    Some(since.ok()?.as_secs() as i64)
}

/// Whether `candidate` is what O2 names a second upload of `name`:
/// `a (2).txt` for `a.txt` (the CLI's `is_numbered_copy`).
fn is_numbered_copy(candidate: &str, name: &str) -> bool {
    let (candidate, name) = (name_key(candidate), name_key(name));
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, Some(ext)),
        _ => (name.as_str(), None),
    };
    let rest = match ext {
        Some(ext) => candidate
            .strip_suffix(ext)
            .and_then(|rest| rest.strip_suffix('.')),
        None => Some(candidate.as_str()),
    };
    rest.and_then(|rest| rest.strip_prefix(stem))
        .and_then(|rest| rest.strip_prefix(" ("))
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The files with `name` or a copy's name: none of them is what a
/// `Duplicate` upload of `name` starting now will send.
fn named_like(files: &[RemoteFile], name: &str) -> Vec<u64> {
    files
        .iter()
        .filter(|file| {
            name_key(&file.name) == name_key(name) || is_numbered_copy(&file.name, name)
        })
        .map(|file| file.id)
        .collect()
}

/// A photo or a video: O2 may give it the date it reads inside the file,
/// not the one it was sent with.
fn has_own_date(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some(
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "tif" | "tiff" | "dng"
                | "cr2" | "cr3" | "nef" | "arw" | "mp4" | "mov" | "m4v" | "avi" | "mkv" | "3gp"
                | "mts" | "m2ts" | "webm"
        )
    )
}

/// The copy a `Duplicate` upload of `name` already left in the folder: not
/// there `before` it started, of its size, named as it or as a copy of it,
/// and (a photo or video apart) of the date it was sent with, so another
/// file that came meanwhile under one of those names isn't taken for it.
fn own_copy<'a>(
    files: &'a [RemoteFile],
    name: &str,
    size: u64,
    modified: Option<i64>,
    before: &[u64],
) -> Option<&'a RemoteFile> {
    let same_date = |file: &RemoteFile| {
        let listed = file.date.as_deref().and_then(crate::camera::parse_epoch);
        match (listed, modified) {
            (Some(listed), Some(modified)) => listed.abs_diff(modified) <= 2,
            _ => true,
        }
    };
    let ids = named_like(files, name);
    files
        .iter()
        .filter(|file| ids.contains(&file.id) && !before.contains(&file.id))
        .filter(|file| file.size == Some(size))
        .filter(|file| has_own_date(name) || same_date(file))
        .min_by_key(|file| file.id)
}

/// The name O2 gives the copy when its listing doesn't show it yet: the
/// first `name (n)` not taken.
fn free_copy_name(files: &[RemoteFile], name: &str) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    let taken = |candidate: &str| {
        files
            .iter()
            .any(|file| name_key(&file.name) == name_key(candidate))
    };
    (1..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_string())
}

/// Whether `name` (`size` bytes) is, or would be, in parts in this folder:
/// its own size or what is there of that name.
fn in_parts(existing: &ExistingFiles, name: &str, size: u64) -> bool {
    size > CLI_MAX_WHOLE_SIZE
        || goes_in_parts(existing, name, size)
        || [".o2split.json", ".o2manifest.json", ".o2part.001"]
            .iter()
            .any(|end| has_name(existing, &format!("{name}{end}")))
        || existing
            .get(&name_key(&format!("{name}.001")))
            .is_some_and(|sizes| sizes.iter().any(|size| is_cli_part_size(*size)))
}

/// Why both versions of a file in parts, or of a `.zip` of a folder, aren't
/// kept.
pub(crate) const NO_COPY: &str =
    "No se pueden conservar las dos versiones de un .zip de carpeta ni de un archivo en partes; \
     no se ha subido nada.";

/// What `upload_attempt` keeps between its looks at a run (every
/// `cli::WATCH_INTERVAL`), to tell a transfer that moves, or waits for O2,
/// from one that has stalled.
struct UploadWatch {
    /// The bytes of the file last shown.
    last: u64,
    /// The run's events seen so far (other than `progress`).
    events: u64,
    watchdog: Watchdog,
    /// How long nothing may move. The CLI gives up a connection that moves
    /// nothing for 2 minutes, and waits up to 10 for O2's answer to each
    /// part it sent: a 4 GB part may take minutes. Cutting it here after 3
    /// minutes without progress made the retry send a part O2 had already
    /// taken, but didn't list yet, a second time. This is only the last
    /// resort.
    limit: Duration,
    /// How long the CLI said it would look for a part O2 didn't answer for.
    unanswered: Option<Duration>,
    /// Bytes of the file the run neither sends nor counts: the parts of a
    /// split upload already in the folder, which the CLI skips.
    skipped: u64,
}

impl UploadWatch {
    fn new(skipped: u64) -> Self {
        Self {
            last: 0,
            events: 0,
            watchdog: Watchdog::new(),
            limit: WAITING_LIMIT,
            unanswered: None,
            skipped,
        }
    }

    /// A look at the run: `sent` is told how far it has got when that
    /// changes (the whole size once all of it is on its way: see
    /// `all_sent`), or what it waits for; it breaks once nothing has moved
    /// for too long.
    fn look(
        &mut self,
        watched: &cli::Watched,
        sent: &mut impl FnMut(u64, Option<&str>),
    ) -> ControlFlow<String> {
        let (bytes, step, size) = (watched.bytes(), watched.step(), watched.size());
        match watched.take_waiting() {
            // O2 is still checking a copy it got moments ago (`MED-1017`),
            // up to 2 min per step, with events all along: an overwrite
            // sets the old copy aside before sending the new one (2.x), and
            // trashes it after. What was sent so far stays as it is, and
            // the bytes sent next still count as moving.
            Some(cli::Waiting::Validating) => {
                self.last = bytes;
                self.watchdog.moved();
                sent(
                    bytes,
                    Some("O2 está comprobando una copia reciente; esperando…"),
                );
            }
            // O2 didn't answer once the file or a part was sent (on
            // 2026-12-01, `504` at the end of most 4 GB parts, listed
            // minutes later). The CLI looks for it in the folder for up to
            // `patience` (20 min at most), saying nothing meanwhile.
            Some(cli::Waiting::Unanswered { patience }) => {
                self.last = bytes;
                self.watchdog.moved();
                self.limit = self.limit.max(patience + UNANSWERED_MARGIN);
                self.unanswered = Some(patience);
                sent(
                    bytes,
                    Some(&format!(
                        "O2 no ha contestado al recibirlo; esperando a que aparezca \
                         (hasta {})…",
                        minutes(patience)
                    )),
                );
            }
            None => {}
        }
        // Up or down (a piece sent again starts over): it moves.
        if bytes != self.last {
            self.last = bytes;
            self.watchdog.moved();
            // Data moves again (the next part): the wait is over, and the
            // part was found.
            self.limit = WAITING_LIMIT;
            self.unanswered = None;
            if all_sent(bytes, step, size, self.skipped) {
                sent(size, None);
            } else {
                sent(bytes, None);
            }
        }
        // Any other event (a retry, a wait, the file done): it's alive.
        let events = watched.events();
        if events != self.events {
            self.events = events;
            self.watchdog.moved();
        }
        self.watchdog.check(self.limit)
    }
}

/// Whether the CLI has sent all it will of a file, from its `progress`:
/// `bytes` so far, the `step` of the latest event (`cli::Watched`) and the
/// file's `size`, of which `skipped` bytes (parts already in the folder)
/// are neither sent nor counted. The CLI has no event for that (it knows,
/// but only a `waiting` for an unanswered piece says so): it tells its
/// progress at most every 250 ms (its `PROGRESS_EVERY`) and not at the
/// end, so the last event can stop short of the end by what it sent after
/// it, in less than 250 ms: less than a step at the pace of the step
/// before, which took 250 ms or more. Within a step of the end, then, the
/// rest is on its way or about to be (a step early at most: 250 ms of
/// sending, and one of the CLI's chunks); O2 may still take minutes to
/// answer for it. A file sent in less than 250 ms has no progress at all,
/// and a pace that picks up at the very end goes beyond a step: those show
/// as sending until O2 answers.
fn all_sent(bytes: u64, step: u64, size: u64, skipped: u64) -> bool {
    let to_send = size.saturating_sub(skipped);
    bytes > 0 && to_send > 0 && bytes.saturating_add(step) >= to_send
}

/// How much of a file uploaded in `pieces` (`cli_split_layout`) its parts
/// already in the folder hold: those `--on-conflict skip` doesn't send
/// again.
fn parts_already_there(existing: &ExistingFiles, pieces: &[(String, u64, u64)]) -> u64 {
    pieces
        .iter()
        .filter(|(part, _, len)| already_uploaded(existing, part, *len))
        .map(|(_, _, len)| len)
        .sum()
}

/// One run of `o2cloud upload --json-lines`, stopped if it stalls (see
/// `UploadWatch`). The CLI reports how much it has sent (`progress`
/// events), what it waits for (`waiting`, `retry`) and what became of the
/// file (its `item`); a file of another size already in the folder is a
/// conflict (see `conflict_of`) unless `on_conflict` says otherwise.
/// `skipped`: what of the file the CLI won't send (see `UploadWatch`).
async fn upload_attempt(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    on_conflict: OnConflict,
    skipped: u64,
    sent: &mut impl FnMut(u64, Option<&str>),
) -> Result<UploadOutput, Failed> {
    let args = upload_args(path, folder_id, on_conflict);
    let watched = Arc::new(cli::Watched::default());
    let mut watch = UploadWatch::new(skipped);
    let ran = cli::run_events(app, cli_path, &args, watched.clone(), |_pid| {
        watch.look(&watched, sent)
    })
    .await;
    let result = match ran {
        Ok(exit) => read_upload(exit.code, &exit.output, Some(path)),
        Err(err) => Err(Failed::plain(err)),
    };
    // Ended while waiting for a part O2 didn't answer (the CLI didn't find
    // it, or the watchdog stopped the wait): O2 may still be storing it, so
    // the next try waits longer. Not for a session to log in again to, nor
    // a conflict to ask about.
    result.map_err(|mut failed| {
        if let Some(patience) = watch.unanswered
            && failed.message != cli::SESSION_EXPIRED
            && !failed.message.starts_with(CONFLICT_PREFIX)
        {
            failed.message = format!(
                "{}\n{UNANSWERED_NOTE} {}.",
                failed.message,
                minutes(patience)
            );
        }
        failed
    })
}

/// How often a long zip makes a light request, so that O2 doesn't end the
/// session while the folder is compressed (77 GB took 1 h 40 min with the
/// CLI's zip, and the session had ended when its upload began).
pub(crate) const SESSION_KEEPALIVE: Duration = Duration::from_secs(5 * 60);

/// The name of the `.zip` made of `dir`: the folder's name (of each, when it
/// goes in several: `zipper::volumes`).
pub fn zip_name(dir: &Path) -> String {
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "archive".into());
    format!("{name}.zip")
}

/// The CLI arguments of one upload. The conflict policy always goes:
/// `fail` for Ask (the CLI's own default without a terminal) reports a file
/// of another size with exit 5 for the app to ask about, where an
/// `on_conflict` in the user's config.toml of the CLI would otherwise
/// overwrite it, skip it or upload it twice.
fn upload_args(path: &Path, folder_id: Option<u64>, on_conflict: OnConflict) -> Vec<String> {
    let policy = match on_conflict {
        OnConflict::Ask => "fail",
        OnConflict::Overwrite => "overwrite",
        OnConflict::Skip => "skip",
        OnConflict::Duplicate => "duplicate",
    };
    let mut args = vec![
        "upload".to_string(),
        path.to_string_lossy().to_string(),
        "--json-lines".to_string(),
        "--on-conflict".to_string(),
        policy.to_string(),
    ];
    append_folder_arg(&mut args, folder_id);
    args
}

/// What an `upload --json-lines` run ended with, from its exit code and
/// events, as a message: for the live tests, which look at the output
/// alone.
#[cfg(test)]
pub(crate) fn upload_result(code: i32, output: &cli::CliOutput) -> Result<UploadOutput, String> {
    read_upload(code, output, None).map_err(|failed| failed.message)
}

/// The error of a run that said nothing on stdout (it couldn't start, or
/// was killed): what it said on stderr, or its exit code.
fn unexplained(code: i32, stderr: &str) -> String {
    match cli::error_detail(stderr) {
        "" => format!("El CLI terminó con el código {code} sin decir por qué."),
        detail => detail.to_string(),
    }
}

/// What an `upload --json-lines` run of `local` ended with, from its exit
/// code and events (schema 2). The file's `item` says what became of it;
/// with none (the run failed before it knew its files, or was cancelled),
/// the run's `end`; with neither (killed), stderr.
pub(crate) fn read_upload(
    code: i32,
    output: &cli::CliOutput,
    local: Option<&Path>,
) -> Result<UploadOutput, Failed> {
    let mut items: Vec<UploadItem> = Vec::new();
    let mut end: Option<EndEvent> = None;
    let mut unread = None;
    for line in output.stdout.lines().filter(|line| line.starts_with('{')) {
        match cli_schema::parse_event::<UploadItem, serde_json::Value>(line) {
            Ok(Event::Item(item)) => items.push(item),
            Ok(Event::End(last)) => end = Some(last),
            Ok(_) => {}
            // Another schema's output, or an event the types can't read.
            Err(error) => {
                unread.get_or_insert(error);
            }
        }
    }
    // The app sends one file a run: its item (with several, `local`'s).
    let local = local.map(|path| path.to_string_lossy().into_owned());
    let at = items
        .iter()
        .rposition(|upload| local.is_some() && upload.item.local == local)
        .or(items.len().checked_sub(1));
    let Some(upload) = at.map(|at| items.swap_remove(at)) else {
        return Err(match end.and_then(|end| end.error) {
            Some(error) => Failed::of(&error),
            None if code == 0 && unread.is_none() => {
                Failed::plain("El CLI no informó del archivo subido.".into())
            }
            None => Failed::plain(unread.unwrap_or_else(|| unexplained(code, &output.stderr))),
        });
    };
    let name = upload
        .item
        .name
        .clone()
        .unwrap_or_else(|| "este archivo".into());
    match (upload.item.action, upload.item.reason) {
        (Some(Action::Uploaded | Action::Updated), _) => Ok(upload.into()),
        // Resuming a file in parts (`--on-conflict skip`) found parts that
        // aren't this file's: of another size or date, or a part there
        // twice. Never taken for ours.
        (Some(Action::Skipped), Some(Reason::Differs)) => Err(Failed::new(
            format!(
                "En esta carpeta ya hay partes de {name} que no son de este archivo \
                 (de otra versión, o alguna repetida); bórralas o cambia el nombre \
                 antes de subir este."
            ),
            false,
        )),
        // O2 refuses an empty image: the CLI doesn't send it.
        (Some(Action::Skipped), Some(Reason::Empty)) => Err(Failed::new(
            format!(
                "{} no acepta imágenes vacías: {name} no se ha subido.",
                crate::service::of_work().short()
            ),
            false,
        )),
        // Already there as it is: the cloud's IDs.
        (Some(Action::Skipped), _) => Ok(upload.into()),
        // Another size there: for the user to decide.
        (Some(Action::Conflict), _) if upload.existing.is_some() => {
            let conflict = UploadConflict {
                local: upload.item.local.clone().unwrap_or_default(),
                folder_id: None,
                folder_path: None,
                zip: false,
                name,
                size: upload.item.size.unwrap_or_default(),
                modified: upload.item.modified.clone(),
                cloud: upload.existing.clone().unwrap_or_default(),
            };
            let json = serde_json::to_string(&conflict).unwrap_or_default();
            Err(Failed::new(format!("{CONFLICT_PREFIX}{json}"), false))
        }
        // A part in the folder more than once whose copies aren't all this
        // file's: not another version to overwrite (that would replace
        // every part), but a copy to trash by hand; why is in `error`.
        (Some(Action::Conflict), _) => Err(Failed::new(
            match &upload.item.error {
                Some(error) => explain(error),
                None => format!("{name} choca con lo que hay en esta carpeta de O2."),
            },
            false,
        )),
        _ => Err(match &upload.item.error {
            Some(error) => Failed::of(error),
            None => Failed::plain(format!("El CLI no subió {name} y no dijo por qué.")),
        }),
    }
}

/// An upload error as the row shows it. When O2 refuses a file for what's
/// in it, or the CLI won't resume parts that aren't this file's, the first
/// line (what the row shows) says it in Spanish, with how to fix it by hand
/// (the app's user has no CLI to run); the CLI's text stays below it,
/// shown on hover.
pub(crate) fn explain(error: &CliError) -> String {
    let message = error.message_for_app();
    match wrong_extension(&message)
        .or_else(|| parts_mismatch(&message))
        .or_else(|| refused(error))
    {
        Some(notice) => format!("{notice}\n{message}"),
        None => message,
    }
}

/// The CLI's words for a name the service never takes: one ending in
/// `.tmp`, which `upload` refuses before sending it (2.4.2; `upload-dir`
/// leaves it out, as a file that failed) or after O2's `MED-1000` for it
/// (2.4.1), and one starting with a dot (`COM-1011`, 2.4.1). Without the
/// service's name, which the CLI says (O2 Cloud or Movistar Cloud, 2.3.1).
const NAME_ENDS_IN_TMP: &str = "doesn't take files whose name ends in .tmp";
const NAME_STARTS_WITH_DOT: &str = "doesn't take a file name that starts with a dot";

/// The CLI's note on a Movistar Cloud upload that stalled before all of it
/// was sent (2.4.1): Movistar stops reading one rather than refuse it while
/// it limits the size of an account's uploads (`MED-1048`).
const STALLED_AT_LIMIT: &str = "stops reading an upload when it limits the size";

/// The service refusing a file, told by the CLI's words for a name it never
/// takes or by its own code (`sapi_code`; the CLI keeps it out of the
/// message's text): `MED-1050` (empty or damaged, or not what its extension
/// says), `MED-1000` (it couldn't read it, e.g. a colour profile the CLI
/// found damaged), whether said with a 400 or in an error envelope with a
/// 200, and Movistar Cloud's `MED-1048` (the size of this account's uploads
/// limited for now). Said in Spanish, naming the service the work is for,
/// with what matters: renaming it, a smaller file, or trying again won't
/// change it.
fn refused(error: &CliError) -> Option<String> {
    let cloud = crate::service::of_work().short();
    let message = &error.message;
    if message.contains(NAME_ENDS_IN_TMP) {
        return Some(format!(
            "{cloud} no acepta archivos cuyo nombre acaba en .tmp: cámbiale el nombre para \
             subirlo."
        ));
    }
    if message.contains(NAME_STARTS_WITH_DOT) {
        return Some(format!(
            "{cloud} no acepta nombres de archivo que empiezan por un punto: cámbiale el \
             nombre para subirlo."
        ));
    }
    if message.contains(STALLED_AT_LIMIT) {
        return Some(format!(
            "{cloud} ha dejado de recibir el archivo a medias. Lo hace también mientras limita \
             el tamaño de las subidas de esta cuenta (pasa un tiempo tras subir mucho): un \
             archivo más pequeño puede subir."
        ));
    }
    let code = error.sapi_code.as_deref()?;
    if code == "MED-1048" {
        return Some(format!(
            "{cloud} limita por ahora el tamaño de las subidas de esta cuenta (pasa tras subir \
             mucho): los archivos más pequeños pueden seguir subiendo; vuelve a intentarlo con \
             este más tarde."
        ));
    }
    let what = if code == "MED-1000" && message.contains("colour profile") {
        format!("{cloud} no acepta esta imagen: su perfil de color está dañado y no puede leerlo.")
    } else if code == "MED-1050" {
        format!(
            "{cloud} no acepta este archivo: está vacío o dañado, o lo que contiene no es lo \
             que dice su extensión."
        )
    } else if code == "MED-1000" {
        format!("{cloud} no ha podido leer este archivo: puede estar dañado o incompleto.")
    } else {
        return None;
    };
    Some(format!("{what} Reintentarlo no servirá."))
}

/// The CLI won't resume a file in parts when the parts of its name in the
/// folder aren't this file's: "the parts of NAME already in this folder
/// don't match this file (PART differs); delete them first", or, for a
/// part there more than once, "PART is in this folder N times (IDs A, B),
/// and not all of them match this file; move the ones that don't to the
/// trash (`o2cloud rm <id>`)". Said in Spanish, with no CLI to run.
fn parts_mismatch(message: &str) -> Option<String> {
    if let Some((_, rest)) = message.split_once("the parts of ")
        && let Some((name, rest)) =
            rest.split_once(" already in this folder don't match this file (")
        && let Some((part, _)) = rest.split_once(" differs)")
    {
        return Some(format!(
            "En esta carpeta ya hay partes de {name} que no son de este archivo ({part} es de otra versión); bórralas o cambia el nombre antes de subir este."
        ));
    }
    let (before, rest) = message.split_once(" is in this folder ")?;
    let (times, rest) = rest.split_once(" times (IDs ")?;
    let (ids, _) = rest.split_once("), and not all of them match this file")?;
    let part = before.rsplit(": ").next().unwrap_or(before).trim();
    Some(format!(
        "{part} está {times} veces en esta carpeta (IDs {ids}) y no todas son de este archivo; mueve a la papelera las que no lo sean y vuelve a subirlo."
    ))
}

/// The CLI's hint for a file whose content isn't what its extension says
/// ("… — it's a PNG image named .jpg: `o2cloud fix <file> --apply` renames
/// it to .png"), in Spanish and without a CLI to run.
fn wrong_extension(message: &str) -> Option<String> {
    let (_, reason) = message.split_once(" — it's ")?;
    let (described, rest) = reason.split_once(" named .")?;
    let (named, rest) = rest.split_once(": ")?;
    let (_, right) = rest.rsplit_once(" renames it to .")?;
    let described = described
        .strip_prefix("an ")
        .or_else(|| described.strip_prefix("a "))?;
    let kind = [
        ("image", "una imagen"),
        ("video", "un vídeo"),
        ("audio file", "un audio"),
        ("document", "un documento"),
    ]
    .iter()
    .find_map(|(what, es)| {
        let name = described.strip_suffix(what)?.trim_end();
        (!name.is_empty()).then(|| format!("{es} {name}"))
    })?;
    Some(format!(
        "{} no lo acepta: es {kind}, aunque su nombre acabe en .{named}. \
         Cambia la extensión del archivo a .{right} y vuelve a subirlo.",
        crate::service::of_work().short()
    ))
}

/// How an upload error that is a conflict starts: the conflict follows
/// (`UploadConflict`, as JSON), for the frontend to ask what to do.
pub const CONFLICT_PREFIX: &str = "\u{1}conflict:";

/// A file of another size already in the folder (`local`, `name`, `size`,
/// `modified`, and `cloud` with the cloud copy's `size`, `modified` and
/// `ids`), if that's what the upload error `err` is.
pub fn conflict_of(err: &str) -> Option<UploadConflict> {
    serde_json::from_str(err.strip_prefix(CONFLICT_PREFIX)?).ok()
}

/// A conflict as a person reads it.
pub fn conflict_message(conflict: &UploadConflict) -> String {
    let name = match conflict.name.as_str() {
        "" => "archivo",
        name => name,
    };
    format!(
        "Ya hay un {name} de otro tamaño en O2 ({} allí, {} aquí)",
        human_size(conflict.cloud.size),
        human_size(conflict.size),
    )
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

/// Download `target` (as `download_attempt` takes it) to `path` with the
/// CLI, trying again when it fails
/// for a reason that may pass. `received` is called with the size of the
/// file so far, each time that grows, and with 0 and a notice while waiting
/// to try again.
async fn cli_download(
    app: &AppHandle,
    cli_path: &Path,
    target: &str,
    path: &Path,
    mut received: impl FnMut(u64, Option<&str>),
) -> Result<(), String> {
    let mut retries = 0;
    loop {
        let failed = match download_attempt(app, cli_path, target, path, &mut received).await {
            Ok(()) => return Ok(()),
            Err(failed) => failed,
        };
        let Some(delay) = retry_delay(&failed, retries) else {
            // The CLI marks a download in progress with a hidden file next
            // to it; the app removes its own partial file, so that too.
            let _ = tokio::fs::remove_file(download_marker(path)).await;
            return Err(gave_up(failed.message, retries));
        };
        retries += 1;
        received(0, Some(&retry_notice(&failed.message, delay, retries)));
        tokio::time::sleep(delay).await;
    }
}

/// The hidden file the CLI keeps next to a download while it's incomplete
/// (`.<name>.o2dl`), so running it again resumes it.
pub(crate) fn download_marker(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.o2dl"))
}

/// The CLI arguments of one download. `--json`: one object at the end,
/// whose error says what kind it is (whether to try again); how far it has
/// got is the size of the file on disk.
fn download_args(target: &str, path: &Path) -> Vec<String> {
    vec![
        "download".to_string(),
        target.to_string(),
        "-o".to_string(),
        path.to_string_lossy().to_string(),
        "--json".to_string(),
    ]
}

/// What a `download --json` run that didn't end well failed with.
fn download_failure(exit: &cli::CliExit) -> Failed {
    // Killed, or it couldn't start: nothing on stdout.
    if exit.output.stdout.trim().is_empty() {
        return Failed::plain(unexplained(exit.code, &exit.output.stderr));
    }
    match cli::envelope_of::<serde_json::Value, serde_json::Value>(exit) {
        Ok(Envelope {
            error: Some(error), ..
        }) if error.session_ended() => Failed::new(cli::SESSION_EXPIRED, false),
        Ok(Envelope {
            error: Some(error), ..
        }) if error.cancelled() => Failed::new("Se ha cancelado.", false),
        Ok(Envelope {
            error: Some(error), ..
        }) => Failed::new(error.message_for_app(), worth_retrying(&error)),
        Ok(_) => Failed::plain(unexplained(exit.code, &exit.output.stderr)),
        Err(message) => Failed::plain(message),
    }
}

/// One run of `o2cloud download`, stopped if it stalls. `target` is a
/// file's typed ID (`file:<id>`), or the base name of a file the CLI split
/// in parts, which it joins from its `.001` parts (`split_target`).
async fn download_attempt(
    app: &AppHandle,
    cli_path: &Path,
    target: &str,
    path: &Path,
    received: &mut impl FnMut(u64, Option<&str>),
) -> Result<(), Failed> {
    // `path` is always the app's own file. One left by a stopped attempt
    // would make the CLI refuse to write.
    let _ = tokio::fs::remove_file(path).await;
    let args = download_args(target, path);
    let mut last = None;
    let mut watchdog = Watchdog::new();
    let exit = cli::run_exit_watched(app, cli_path, &args, |_| {
        // The CLI creates the file once O2 starts sending it.
        if let Ok(meta) = std::fs::metadata(path)
            && Some(meta.len()) > last
        {
            last = Some(meta.len());
            watchdog.moved();
            received(meta.len(), None);
        }
        watchdog.check(if last.is_some() {
            STALLED_AFTER
        } else {
            WAITING_LIMIT
        })
    })
    .await
    .map_err(Failed::plain)?;
    if exit.code == 0 {
        Ok(())
    } else {
        Err(download_failure(&exit))
    }
}

/// One run of `download` for someone waiting for the file (`ios_app`), who
/// is told soon rather than after `cli_download`'s minutes: its error, and
/// whether trying again may work. Nothing is left of one that failed.
#[cfg(target_os = "ios")]
pub(crate) async fn download_once(
    app: &AppHandle,
    cli_path: &Path,
    target: &str,
    path: &Path,
    mut received: impl FnMut(u64),
) -> Result<(), (String, bool)> {
    let mut grown = |bytes: u64, _: Option<&str>| received(bytes);
    let done = download_attempt(app, cli_path, target, path, &mut grown).await;
    if done.is_err() {
        let _ = tokio::fs::remove_file(download_marker(path)).await;
    }
    done.map_err(|failed| (failed.message, failed.retry))
}

/// The files of the O2 folder `folder_id` (`None`: the root), each part of
/// a file in parts on its own (`ls --json`, schema 2).
async fn folder_files(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: Option<u64>,
) -> Result<Vec<RemoteFile>, Failed> {
    let mut args = vec!["ls".to_string(), "--json".to_string()];
    if let Some(id) = folder_id {
        args.push(crate::target::folder(id));
    }
    let listing: Envelope<Item> = cli::run_envelope(app, cli_path, &args)
        .await
        .map_err(Failed::plain)?;
    match &listing.error {
        Some(error) if error.session_ended() => Err(Failed::new(cli::SESSION_EXPIRED, false)),
        Some(error) => Err(Failed::new(error.message_for_app(), worth_retrying(error))),
        None => Ok(listing.items.into_iter().filter_map(remote_file).collect()),
    }
}

/// A file of a listing as the app keeps it; none for a folder.
fn remote_file(item: Item) -> Option<RemoteFile> {
    if item.kind != Some(Kind::File) {
        return None;
    }
    Some(RemoteFile {
        id: item.id()?,
        name: item.name.unwrap_or_default(),
        size: item.size,
        date: item.date,
        added: item.added,
        path: item.path,
    })
}

pub async fn current_folder_files(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: Option<u64>,
) -> Result<Vec<RemoteFile>, String> {
    folder_files(app, cli_path, folder_id)
        .await
        .map_err(|failed| failed.message)
}

/// Files already in a folder: the sizes seen for each name (`name_key`).
pub type ExistingFiles = HashMap<String, Vec<u64>>;

/// A name as compared with O2's, whichever way its accents are encoded.
/// O2 keeps a name as it was sent, and a disk from macOS has them
/// decomposed (NFD: «a» and the accent) where the same folder uploaded
/// from elsewhere has them composed (NFC): compared as they are, a folder
/// went up again as a twin (a real case: 2,377 files in 105 folders).
/// O2 also drops the characters outside the BMP (emojis) from a name, so a
/// local `IMG😀.jpg` is listed as `IMG.jpg`: they are left out of the key
/// too, or such a file never matched its own copy (re-uploaded, and a
/// resumed split started over). The name is only a hint: the size, and the
/// SHA-256 where one is known, are what say two files are the same.
pub fn name_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    name.nfc().filter(|c| (*c as u32) <= 0xFFFF).collect()
}

pub fn existing_files(files: &[RemoteFile]) -> ExistingFiles {
    let mut existing = ExistingFiles::new();
    for file in files {
        if let Some(size) = file.size {
            existing.entry(name_key(&file.name)).or_default().push(size);
        }
    }
    existing
}

pub(crate) fn already_uploaded(existing: &ExistingFiles, name: &str, size: u64) -> bool {
    existing
        .get(&name_key(name))
        .is_some_and(|sizes| sizes.contains(&size))
}

/// Whether the folder has a file of that name, of whatever size.
fn has_name(existing: &ExistingFiles, name: &str) -> bool {
    existing.contains_key(&name_key(name))
}

/// Logical files already in a listing, with their full size. Unlike
/// `existing_files`, a completed chunked file appears under its logical name
/// (not its parts), which lets the Photos view skip it before exporting it.
pub fn logical_files_existing(files: &[RemoteFile]) -> ExistingFiles {
    let (logical, _) = group_logical_files(files.to_vec());
    let mut existing = ExistingFiles::new();
    for file in logical.into_iter().filter(|file| !file.incomplete) {
        existing
            .entry(name_key(&file.name))
            .or_default()
            .push(file.size);
    }
    existing
}

/// The IDs of the file `name` of `size` in a listing, the one
/// `already_uploaded` found: its own, or those of a chunked file's manifest
/// and parts.
pub fn existing_ids(files: &[RemoteFile], name: &str, size: u64) -> Vec<u64> {
    let key = name_key(name);
    let mut ids: Vec<u64> = files
        .iter()
        .filter(|file| file.size == Some(size) && name_key(&file.name) == key)
        .map(|file| file.id)
        .collect();
    let (logical, _) = group_logical_files(files.to_vec());
    for file in logical
        .into_iter()
        .filter(|file| !file.incomplete && file.size == size && name_key(&file.name) == key)
    {
        ids.extend(file.normal_id.into_iter().chain(file.manifest_id));
        ids.extend(file.parts.iter().map(|part| part.id));
    }
    ids.sort_unstable();
    ids.dedup();
    ids
}

pub enum UploadOutcome {
    Uploaded,
    /// A file with the same name and size was already in the folder, from
    /// an earlier upload. Uploading it again would only make a duplicate.
    Skipped,
}

/// What an upload produced, so the shared upload library can record it.
pub struct UploadReceipt {
    pub outcome: UploadOutcome,
    pub sha256: Option<String>,
    /// The new file ID, or a chunked file's manifest ID.
    pub remote_id: Option<u64>,
    /// The name O2 now uses for the file/manifest.
    pub remote_name: String,
    pub size: u64,
}

/// SHA-256 of a local file, read in chunks.
pub async fn sha256_file(path: &Path) -> Result<String, String> {
    sha256_file_with_progress(path, |_| {}).await
}

/// SHA-256 of a local file, read in chunks. `progress` is called with the
/// bytes hashed so far after each read, so a long hash can show it is alive.
pub async fn sha256_file_with_progress(
    path: &Path,
    mut progress: impl FnMut(u64),
) -> Result<String, String> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|error| format!("No se puede abrir {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; READ_BUFFER];
    let mut hashed = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        hashed += read as u64;
        progress(hashed);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// SHA-256 of the whole file and of each part, in one sequential pass.
/// `parts` are the CLI layout ranges; the returned hashes are in the same
/// order.
async fn sha256_split_file(
    path: &Path,
    parts: &[(String, u64, u64)],
    mut progress: impl FnMut(u64),
) -> Result<(String, Vec<String>), String> {
    if parts.is_empty() {
        return Err("No hay partes que verificar".into());
    }
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|error| format!("No se puede abrir {}: {error}", path.display()))?;
    let mut whole = Sha256::new();
    let mut part_hashes = Vec::with_capacity(parts.len());
    let mut part_index = 0usize;
    let mut part_left = parts[0].2;
    let mut part_hasher = Sha256::new();
    let mut hashed = 0u64;
    let mut buffer = vec![0u8; READ_BUFFER];
    loop {
        let read = file
            .read(&mut buffer)
            .await
            .map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        let mut at = 0usize;
        while at < read {
            if part_index >= parts.len() {
                return Err("El archivo tiene más datos que partes".into());
            }
            let take = ((read - at) as u64).min(part_left) as usize;
            whole.update(&buffer[at..at + take]);
            part_hasher.update(&buffer[at..at + take]);
            hashed += take as u64;
            part_left -= take as u64;
            at += take;
            if part_left == 0 {
                part_hashes.push(hex::encode(
                    std::mem::replace(&mut part_hasher, Sha256::new()).finalize(),
                ));
                part_index += 1;
                if part_index < parts.len() {
                    part_left = parts[part_index].2;
                }
            }
        }
        progress(hashed);
    }
    if part_index != parts.len() || part_left != 0 {
        return Err(format!(
            "El archivo no coincide con las {} partes esperadas",
            parts.len()
        ));
    }
    Ok((hex::encode(whole.finalize()), part_hashes))
}

/// A logical file is a normal object, the app's chunk group or a CLI split.
pub fn group_logical_files(files: Vec<RemoteFile>) -> (Vec<LogicalFile>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut old_manifests: HashMap<(String, String), RemoteFile> = HashMap::new();
    let mut old_parts: HashMap<(String, String), Vec<RemoteFile>> = HashMap::new();
    let mut cli_manifests: HashMap<(String, String), RemoteFile> = HashMap::new();
    let mut cli_candidates: HashMap<(String, String), Vec<(u64, RemoteFile)>> = HashMap::new();
    let mut normals: Vec<RemoteFile> = Vec::new();
    let mut normal_keys: HashSet<(String, String)> = HashSet::new();

    for file in files {
        let folder = remote_parent(file.path.as_deref());
        if let Some(base) = file.name.strip_suffix(".o2manifest.json") {
            old_manifests.insert((folder, base.to_string()), file);
        } else if let Some(base) = file.name.strip_suffix(".o2split.json") {
            cli_manifests.insert((folder, base.to_string()), file);
        } else if let Some((base, _)) = split_part_name(&file.name) {
            old_parts.entry((folder, base)).or_default().push(file);
        } else if let Some((base, number)) = cli_part_name(&file.name) {
            cli_candidates
                .entry((folder, base))
                .or_default()
                .push((number, file));
        } else {
            normal_keys.insert((folder, file.name.clone()));
            normals.push(file);
        }
    }

    let mut logical = Vec::new();

    // CLI-native split: `name.001`, `name.002`, … plus an optional
    // `name.o2split.json` written by the app. Without a manifest, only group
    // parts of the size the CLI makes them, so someone's own `photo.001`
    // files, or 4 GiB volumes, are not mistaken for one.
    for ((folder, base), mut entries) in cli_candidates {
        entries.sort_by_key(|(number, _)| *number);
        let manifest = cli_manifests.remove(&(folder.clone(), base.clone()));
        let has_manifest = manifest.is_some();
        let numbers_ok = entries
            .first()
            .map(|(number, _)| *number == 1)
            .unwrap_or(false)
            && entries.windows(2).all(|pair| pair[1].0 == pair[0].0 + 1);
        let sizes: Vec<Option<u64>> = entries.iter().map(|(_, file)| file.size).collect();
        let sizes_known = sizes.iter().all(Option::is_some);
        let first_size = sizes.first().copied().flatten().unwrap_or(0);
        let non_last_equal = sizes[..sizes.len().saturating_sub(1)]
            .iter()
            .all(|size| *size == sizes.first().copied().flatten());
        // The CLI always makes the last part strictly smaller, including when
        // the size is an exact multiple. This also catches a split whose last
        // part is still missing: the highest part found is then full-size.
        let last_ok = sizes
            .last()
            .copied()
            .flatten()
            .is_some_and(|last| last < first_size);
        let base_exists = normal_keys.contains(&(folder, base.clone()));
        let cli_sized = is_cli_part_size(first_size);
        let valid = entries.len() >= 2
            && numbers_ok
            && sizes_known
            && non_last_equal
            && last_ok
            && !base_exists
            && (has_manifest || cli_sized);

        if !valid {
            if has_manifest || (cli_sized && entries.len() >= 2) {
                warnings.push(format!(
                    "'{base}' tiene partes .001 que no forman un conjunto completo; se muestran por separado."
                ));
            }
            if let Some(manifest) = manifest {
                normals.push(manifest);
            }
            normals.extend(entries.into_iter().map(|(_, file)| file));
            continue;
        }

        let total: u64 = sizes.iter().flatten().sum();
        let refs: Vec<PartRef> = entries
            .iter()
            .map(|(_, file)| PartRef {
                id: file.id,
                name: file.name.clone(),
                size: file.size.unwrap_or(0),
            })
            .collect();

        if !has_manifest {
            warnings.push(format!(
                "'{base}' tiene partes .001 del CLI; se puede descargar unido, pero sin verificación."
            ));
        }

        logical.push(LogicalFile {
            name: base,
            size: total,
            date: entries.first().and_then(|(_, file)| file.date.clone()),
            added: entries.first().and_then(|(_, file)| file.added.clone()),
            chunked: true,
            cli_split: true,
            manifest_id: manifest.as_ref().map(|m| m.id),
            normal_id: None,
            parts: refs,
            incomplete: false,
            folder_path: None,
        });
    }

    for file in normals {
        logical.push(LogicalFile {
            name: file.name,
            size: file.size.unwrap_or(0),
            date: file.date,
            added: file.added,
            chunked: false,
            cli_split: false,
            manifest_id: None,
            normal_id: Some(file.id),
            parts: Vec::new(),
            incomplete: false,
            folder_path: None,
        });
    }

    // The app's own chunks: `name.o2part.001`, … + `name.o2manifest.json`.
    for ((folder, base), mut chunk_files) in old_parts {
        chunk_files.sort_by(|a, b| a.name.cmp(&b.name));
        let manifest = old_manifests.remove(&(folder, base.clone()));
        let total: u64 = chunk_files.iter().map(|f| f.size.unwrap_or(0)).sum();
        let refs: Vec<PartRef> = chunk_files
            .iter()
            .map(|f| PartRef {
                id: f.id,
                name: f.name.clone(),
                size: f.size.unwrap_or(0),
            })
            .collect();

        if manifest.is_none() {
            warnings.push(format!(
                "'{base}' tiene fragmentos pero no un manifiesto; se puede descargar, pero sin verificación."
            ));
        }

        logical.push(LogicalFile {
            name: base,
            size: total,
            date: chunk_files.first().and_then(|f| f.date.clone()),
            added: chunk_files.first().and_then(|f| f.added.clone()),
            chunked: true,
            cli_split: false,
            manifest_id: manifest.as_ref().map(|m| m.id),
            normal_id: None,
            parts: refs,
            incomplete: manifest.is_none(),
            folder_path: None,
        });
    }

    for ((_folder, base), manifest) in old_manifests {
        warnings.push(format!(
            "'{base}' tiene manifiesto pero no se han encontrado sus fragmentos."
        ));
        logical.push(LogicalFile {
            name: base,
            size: 0,
            date: manifest.date,
            added: manifest.added,
            chunked: true,
            cli_split: false,
            manifest_id: Some(manifest.id),
            normal_id: None,
            parts: Vec::new(),
            incomplete: true,
            folder_path: None,
        });
    }

    for ((_folder, base), manifest) in cli_manifests {
        warnings.push(format!(
            "'{base}' tiene un manifiesto de split del CLI pero no se han encontrado sus partes."
        ));
        logical.push(LogicalFile {
            name: base,
            size: 0,
            date: manifest.date,
            added: manifest.added,
            chunked: true,
            cli_split: true,
            manifest_id: Some(manifest.id),
            normal_id: None,
            parts: Vec::new(),
            incomplete: true,
            folder_path: None,
        });
    }

    logical.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    (logical, warnings)
}

/// The folder part of a full `ls -a` path, or "" when the listing came from a
/// single folder and has no paths.
/// The files stored in parts among `files` (the app's `name.o2part.NNN` +
/// manifest, or the CLI's `name.001`…), each whole: by its own name and size,
/// as a folder view shows it. The account's listing has only their parts.
pub fn whole_files(files: &[RemoteFile]) -> Vec<RemoteFile> {
    let mut by_folder: HashMap<String, Vec<RemoteFile>> = HashMap::new();
    for file in files {
        let name = file.name.as_str();
        let in_parts = name.ends_with(".o2manifest.json")
            || name.ends_with(".o2split.json")
            || split_part_name(name).is_some()
            || cli_part_name(name).is_some();
        if in_parts {
            let folder = remote_parent(Some(file.path.as_deref().unwrap_or("/")));
            by_folder.entry(folder).or_default().push(file.clone());
        }
    }
    let mut whole = Vec::new();
    for (folder, group) in by_folder {
        let (logical, _) = group_logical_files(group);
        for file in logical {
            if !file.chunked || file.incomplete || file.size == 0 {
                continue;
            }
            let Some(id) = file
                .manifest_id
                .or(file.normal_id)
                .or_else(|| file.parts.first().map(|p| p.id))
            else {
                continue;
            };
            let path = crate::commands::join_path(&folder, &file.name);
            whole.push(RemoteFile {
                id,
                name: file.name,
                size: Some(file.size),
                date: file.date,
                added: file.added,
                path: Some(path),
            });
        }
    }
    whole
}

fn remote_parent(path: Option<&str>) -> String {
    match path.and_then(|path| path.rsplit_once('/')) {
        Some(("", _)) => "/".into(),
        Some((folder, _)) => folder.to_string(),
        None => String::new(),
    }
}

pub(crate) fn split_part_name(name: &str) -> Option<(String, u64)> {
    let marker = ".o2part.";
    let idx = name.rfind(marker)?;
    let base = &name[..idx];
    let number = &name[idx + marker.len()..];
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((base.to_string(), number.parse().ok()?))
}

/// `name.001` → (`name`, 1). Excludes the app's own `.o2part.NNN` format and
/// only accepts the three-digit suffix the CLI produces.
pub(crate) fn cli_part_name(name: &str) -> Option<(String, u64)> {
    if name.contains(".o2part.") {
        return None;
    }
    let (base, number) = name.rsplit_once('.')?;
    if base.is_empty() || number.len() != 3 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number = number.parse().ok()?;
    (number > 0).then(|| (base.to_string(), number))
}

/// Whether `size` is that of a full part of the CLI's, as the CLI itself
/// tells its parts (`cli_part_size`). Someone's own volumes (`photo.001`,
/// or the 4 GiB ones of `split -b 4G`, which go up whole) aren't.
fn is_cli_part_size(size: u64) -> bool {
    (CLI_PART_SIZE - CLI_PART_SHRINK_MAX..=CLI_PART_SIZE).contains(&size)
}

/// Whether a file of `size` bytes always goes up whole, whatever its folder
/// has (see `goes_in_parts`).
pub(crate) fn goes_whole(size: u64) -> bool {
    size <= CLI_PART_SIZE.min(APP_CHUNK_SIZE)
}

/// Whether the CLI will send the file `name` in parts to a folder that has
/// `existing` (its `file_pieces`): one over O2's limit; or one between
/// `CLI_PART_SIZE` and that limit whose parts are there from a CLI up to
/// 2.7.0, with no whole copy, which it goes on from instead of sending it
/// whole next to them. The app's manifest of such a file counts as its
/// parts: without them, `upload_cli_split` says what is wrong.
fn goes_in_parts(existing: &ExistingFiles, name: &str, size: u64) -> bool {
    if size > CLI_MAX_WHOLE_SIZE {
        return true;
    }
    let first_part = || {
        existing
            .get(&name_key(&format!("{name}.001")))
            .and_then(|sizes| sizes.iter().max())
            .is_some_and(|size| is_cli_part_size(*size))
    };
    size > CLI_PART_SIZE
        && !has_name(existing, name)
        && (has_name(existing, &format!("{name}.o2split.json")) || first_part())
}

/// The CLI's layout for a file (`name`, offset, length per part). It mirrors
/// `upload_pieces` in `o2cloud-cli` 0.9/0.10, including the one-byte shrink
/// when the size is an exact multiple of the part size. The last part is
/// always smaller, which is what `download` uses to detect a truncated set.
fn cli_split_layout(name: &str, size: u64) -> Result<(u64, Vec<(String, u64, u64)>), String> {
    cli_split_layout_with(name, size, CLI_PART_SIZE)
}

fn cli_split_layout_with(
    name: &str,
    size: u64,
    part_size: u64,
) -> Result<(u64, Vec<(String, u64, u64)>), String> {
    if part_size < 2 {
        return Err("El tamaño de parte debe ser al menos 2 bytes".into());
    }
    if size <= part_size {
        return Ok((part_size, vec![(name.to_string(), 0, size)]));
    }
    let mut part = part_size;
    while size % part == 0 && part > 2 {
        part -= 1;
    }
    let count = size.div_ceil(part);
    if count > CLI_MAX_PARTS {
        return Err(format!(
            "{name} necesitaría {count} partes; el máximo de la CLI es {CLI_MAX_PARTS}"
        ));
    }
    let pieces = (0..count)
        .map(|index| {
            let offset = index * part;
            let length = part.min(size - offset);
            (format!("{name}.{:03}", index + 1), offset, length)
        })
        .collect();
    Ok((part, pieces))
}

/// The name of a part of `old` once the file is called `new`:
/// `old.o2part.003` → `new.o2part.003`. None if it isn't a part of `old`.
pub fn renamed_part(part: &str, old: &str, new: &str) -> Option<String> {
    let rest = part.strip_prefix(old)?;
    // `old` + a separator: `movie.mkv.001`, not `movie.mkv2`'s part.
    rest.starts_with('.').then(|| format!("{new}{rest}"))
}

/// A manifest's JSON (the app's `.o2manifest.json` or `.o2split.json`) for
/// the file renamed to `new`: its `name` and the base of its parts' names
/// change, everything else (sizes, hashes) stays as it was.
pub fn renamed_manifest(raw: &[u8], new: &str) -> Result<Vec<u8>, String> {
    let mut manifest: serde_json::Value =
        serde_json::from_slice(raw).map_err(|e| format!("Manifiesto inválido: {e}"))?;
    let old = manifest
        .get("name")
        .and_then(|name| name.as_str())
        .ok_or("El manifiesto no dice cómo se llama el archivo")?
        .to_string();
    if let Some(parts) = manifest.get_mut("parts").and_then(|parts| parts.as_array_mut()) {
        for part in parts {
            let name = part
                .get("name")
                .and_then(|name| name.as_str())
                .and_then(|name| renamed_part(name, &old, new))
                .ok_or("El manifiesto tiene partes que no son de este archivo")?;
            part["name"] = name.into();
        }
    }
    manifest["name"] = new.into();
    serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())
}

/// Upload, as `manifest_name` into `folder_id` (`None`: the root), a copy of
/// the manifest `manifest_id` for the file renamed to `new`: the parts of a
/// file in parts are found by the names in its manifest, so renaming the file
/// without it would leave the file undownloadable. Returns its new ID. The
/// old one stays until the parts have been renamed.
pub async fn upload_renamed_manifest(
    app: &AppHandle,
    cli_path: &Path,
    manifest_id: u64,
    folder_id: Option<u64>,
    manifest_name: &str,
    new: &str,
) -> Result<u64, String> {
    let temp_root = app_cache_dir(app)?
        .join("transfers")
        .join(uuid::Uuid::new_v4().to_string());
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|e| e.to_string())?;
    let result = async {
        let old_path = temp_root.join("manifest.json");
        cli_download(
            app,
            cli_path,
            &crate::target::file(manifest_id),
            &old_path,
            |_, _| {},
        )
        .await?;
        let raw = tokio::fs::read(&old_path).await.map_err(|e| e.to_string())?;
        let renamed = renamed_manifest(&raw, new)?;
        let new_path = temp_root.join(manifest_name);
        tokio::fs::write(&new_path, renamed)
            .await
            .map_err(|e| e.to_string())?;
        cli_upload(app, cli_path, &new_path, folder_id, |_, _| {}).await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&temp_root).await;
    result
}

/// Upload one local file into `folder_id`, chunked if it is larger than
/// `chunk_size`. `existing` is what the folder already holds.
#[allow(clippy::too_many_arguments)]
pub async fn upload_one(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    chunk_size: u64,
    transfer_id: &str,
    existing: &ExistingFiles,
    known_sha256: Option<&str>,
    on_conflict: OnConflict,
) -> Result<UploadReceipt, String> {
    let result = upload_file(
        app,
        cli_path,
        path,
        folder_id,
        chunk_size,
        transfer_id,
        existing,
        known_sha256,
        on_conflict,
    )
    .await;
    if let Err(err) = &result {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // A conflict waits for the user's answer; its row says why.
        let shown = conflict_of(err).map(|c| conflict_message(&c));
        emit_failed(
            app,
            transfer_id,
            "upload",
            &name,
            shown.as_deref().unwrap_or(err),
        );
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn upload_file(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    chunk_size: u64,
    transfer_id: &str,
    existing: &ExistingFiles,
    known_sha256: Option<&str>,
    on_conflict: OnConflict,
) -> Result<UploadReceipt, String> {
    // Keeping both goes by `upload_copy`: from here, the CLI would upload
    // everything again, next to what is there.
    if on_conflict == OnConflict::Duplicate {
        return Err(NO_COPY.to_string());
    }
    let meta = tokio::fs::metadata(path)
        .await
        .map_err(|e| format!("No se puede leer {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} no es un archivo", path.display()));
    }
    let size = meta.len();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Nombre de archivo inválido")?
        .to_string();

    if PREFER_CLI_SPLIT {
        if goes_in_parts(existing, &name, size) {
            return upload_cli_split(
                app,
                cli_path,
                path,
                &name,
                size,
                folder_id,
                transfer_id,
                existing,
                known_sha256,
                on_conflict,
            )
            .await;
        }
    } else if size > chunk_size {
        return upload_chunked(
            app,
            cli_path,
            path,
            &name,
            size,
            folder_id,
            chunk_size,
            transfer_id,
            existing,
            known_sha256,
        )
        .await;
    }

    if already_uploaded(existing, &name, size) {
        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.clone(),
                phase: "done".into(),
                current: 1,
                total: 1,
                bytes_done: size,
                bytes_total: size,
                message: "Ya estaba en O2; no se vuelve a subir".into(),
            },
        );
        return Ok(UploadReceipt {
            outcome: UploadOutcome::Skipped,
            sha256: None,
            remote_id: None,
            remote_name: name,
            size,
        });
    }

    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "upload".into(),
            name: name.clone(),
            phase: "upload".into(),
            current: 0,
            total: 1,
            bytes_done: 0,
            bytes_total: size,
            message: format!("Subiendo {}", name),
        },
    );
    let uploaded = cli_upload_full(
        app,
        cli_path,
        path,
        folder_id,
        on_conflict,
        &[],
        true,
        |sent, notice| {
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.clone(),
                    phase: "upload".into(),
                    current: 0,
                    total: 1,
                    bytes_done: sent.min(size),
                    bytes_total: size,
                    message: match notice {
                        Some(notice) => notice.to_string(),
                        // Once everything is sent, O2 still has to store it and answer.
                        None if sent >= size => "Enviado; O2 lo está procesando…".into(),
                        None => format!("Subiendo {name}"),
                    },
                },
            );
        },
    )
    .await?;
    // In parts after all: the CLI found there parts of it the app's
    // listing, older, didn't have (see `goes_in_parts`).
    if !uploaded.parts.is_empty() && size > CLI_PART_SIZE {
        return finish_cli_split(
            app,
            cli_path,
            path,
            &name,
            size,
            folder_id,
            transfer_id,
            known_sha256,
            uploaded,
        )
        .await;
    }
    finish_whole(
        app,
        path,
        name,
        size,
        transfer_id,
        known_sha256,
        uploaded,
        None,
    )
    .await
}

/// The end of the upload of a file the CLI sent whole (`uploaded`): its
/// SHA-256 and its receipt. `kept_as`: the name O2 gave it, next to the
/// version already there (`upload_copy`).
#[allow(clippy::too_many_arguments)]
async fn finish_whole(
    app: &AppHandle,
    path: &Path,
    name: String,
    size: u64,
    transfer_id: &str,
    known_sha256: Option<&str>,
    uploaded: UploadOutput,
    kept_as: Option<String>,
) -> Result<UploadReceipt, String> {
    let id = uploaded.single_id()?;
    // O2 had it, with that size (the CLI looked; the app's listing was
    // older): its copy's ID.
    let already_there = uploaded.reason == Some(Reason::Same);
    let sha256 = match sent_sha256(known_sha256, uploaded.sha256) {
        Some(hash) => Some(hash),
        None => {
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.clone(),
                    phase: "hash".into(),
                    current: 0,
                    total: 1,
                    bytes_done: 0,
                    bytes_total: size,
                    message: "Calculando SHA-256…".into(),
                },
            );
            let mut last = Instant::now();
            sha256_file_with_progress(path, |done| {
                if done < size && last.elapsed() < Duration::from_millis(500) {
                    return;
                }
                last = Instant::now();
                emit(
                    app,
                    TransferProgress {
                        id: transfer_id.into(),
                        kind: "upload".into(),
                        name: name.clone(),
                        phase: "hash".into(),
                        current: 0,
                        total: 1,
                        bytes_done: done.min(size),
                        bytes_total: size,
                        message: "Calculando SHA-256…".into(),
                    },
                );
            })
            .await
            .ok()
        }
    };
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "upload".into(),
            name: name.clone(),
            phase: "done".into(),
            current: 1,
            total: 1,
            bytes_done: size,
            bytes_total: size,
            message: if let Some(kept) = &kept_as {
                format!("Subido como «{kept}»")
            } else if already_there {
                format!("Ya estaba en O2 (id {id})")
            } else {
                format!("Subido (id {id})")
            },
        },
    );
    Ok(UploadReceipt {
        outcome: UploadOutcome::Uploaded,
        sha256,
        remote_id: Some(id),
        remote_name: kept_as.unwrap_or(name),
        size,
    })
}

/// «Conservar las dos»: upload `path` next to the version O2 has under its
/// name, which stays as it is. `noted`: what of its name the folder had
/// before this job first sent it (`named_like`), if it did: a copy that got
/// there since is the job's own, and isn't sent again. `note` saves that
/// before anything is sent, so a retry or a restart knows it.
#[allow(clippy::too_many_arguments)]
pub async fn upload_copy(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    folder_id: Option<u64>,
    transfer_id: &str,
    known_sha256: Option<&str>,
    noted: Option<Vec<u64>>,
    note: impl FnOnce(&[u64]),
) -> Result<UploadReceipt, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("Nombre de archivo inválido")?
        .to_string();
    let result = async {
        let meta = tokio::fs::metadata(path)
            .await
            .map_err(|e| format!("No se puede leer {}: {e}", path.display()))?;
        if !meta.is_file() {
            return Err(format!("{} no es un archivo", path.display()));
        }
        let size = meta.len();
        // Asked to O2 now: the version chosen to keep may have come, or the
        // copy gone up, since any listing the app has.
        let files = current_folder_files(app, cli_path, folder_id).await?;
        let existing = existing_files(&files);
        if in_parts(&existing, &name, size) {
            return Err(NO_COPY.to_string());
        }
        let ours = noted.as_deref().and_then(|before| {
            own_copy(&files, &name, size, modified_secs(&meta), before).cloned()
        });
        if let Some(file) = ours {
            let uploaded = UploadOutput {
                id: Some(file.id),
                ..Default::default()
            };
            return finish_whole(
                app,
                path,
                name.clone(),
                size,
                transfer_id,
                known_sha256,
                uploaded,
                Some(file.name),
            )
            .await;
        }
        let progress = |phase: &str, bytes_done: u64, message: String| {
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.clone(),
                    phase: phase.into(),
                    current: u64::from(phase == "done"),
                    total: 1,
                    bytes_done,
                    bytes_total: size,
                    message,
                },
            );
        };
        // This very version got there meanwhile: nothing to keep twice.
        if already_uploaded(&existing, &name, size) {
            progress("done", size, "Ya estaba en O2; no se vuelve a subir".into());
            return Ok(UploadReceipt {
                outcome: UploadOutcome::Skipped,
                sha256: None,
                remote_id: None,
                remote_name: name.clone(),
                size,
            });
        }
        let before = match noted {
            Some(before) => before,
            None => {
                let before = named_like(&files, &name);
                note(&before);
                before
            }
        };
        progress("upload", 0, format!("Subiendo {name}"));
        let uploaded = cli_upload_full(
            app,
            cli_path,
            path,
            folder_id,
            OnConflict::Duplicate,
            &before,
            true,
            |sent, notice| {
                let message = match notice {
                    Some(notice) => notice.to_string(),
                    None if sent >= size => "Enviado; O2 lo está procesando…".into(),
                    None => format!("Subiendo {name}"),
                };
                progress("upload", sent.min(size), message);
            },
        )
        .await?;
        // The CLI says the name it sent; the one O2 gave it is in the folder.
        let id = uploaded.single_id()?;
        let kept = current_folder_files(app, cli_path, folder_id)
            .await
            .ok()
            .and_then(|now| now.into_iter().find(|file| file.id == id))
            .map(|file| file.name)
            .unwrap_or_else(|| free_copy_name(&files, &name));
        finish_whole(
            app,
            path,
            name.clone(),
            size,
            transfer_id,
            known_sha256,
            uploaded,
            Some(kept),
        )
        .await
    }
    .await;
    if let Err(err) = &result {
        emit_failed(app, transfer_id, "upload", &name, err);
    }
    result
}

/// The SHA-256 the library records for a file the CLI uploaded whole: the
/// one the CLI computed as it sent the file (no second read), which is of
/// what went up; without it, the one `known` from the check made when the
/// file was queued. That one first would record the hash the file had
/// then, for whatever it has become since.
fn sent_sha256(known: Option<&str>, sent: Option<String>) -> Option<String> {
    sent.or_else(|| known.map(str::to_string))
}

/// Upload a file that goes in parts (`goes_in_parts`) with the CLI's own
/// split, then add `name.o2split.json` with the whole-file and per-part
/// SHA-256.
/// This keeps the CLI as the only split/join implementation while preserving
/// the app's verifiable, content-addressed manifest.
#[allow(clippy::too_many_arguments)]
async fn upload_cli_split(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    name: &str,
    size: u64,
    folder_id: Option<u64>,
    transfer_id: &str,
    existing: &ExistingFiles,
    known_sha256: Option<&str>,
    on_conflict: OnConflict,
) -> Result<UploadReceipt, String> {
    let (_, pieces) = cli_split_layout(name, size)?;
    let total_parts = pieces.len() as u64;
    let manifest_name = format!("{name}.o2split.json");

    if has_name(existing, &manifest_name) {
        let same = pieces
            .iter()
            .all(|(part_name, _, part_size)| already_uploaded(existing, part_name, *part_size));
        if !same {
            return Err(format!(
                "Ya hay un «{name}» troceado distinto en esta carpeta. Bórralo antes de volver a subirlo."
            ));
        }
        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.to_string(),
                phase: "done".into(),
                current: total_parts,
                total: total_parts,
                bytes_done: size,
                bytes_total: size,
                message: "Ya estaba en O2; no se vuelve a subir".into(),
            },
        );
        return Ok(UploadReceipt {
            outcome: UploadOutcome::Skipped,
            sha256: None,
            remote_id: None,
            remote_name: manifest_name,
            size,
        });
    }

    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "upload".into(),
            name: name.to_string(),
            phase: "upload".into(),
            current: 0,
            total: total_parts,
            bytes_done: 0,
            bytes_total: size,
            message: format!("Subiendo {name} (el CLI lo trocea)…"),
        },
    );
    // Resuming skips the parts already there (the CLI's progress doesn't
    // count them); overwriting sends them all again.
    let skipped = match on_conflict {
        OnConflict::Overwrite => 0,
        _ => parts_already_there(existing, &pieces),
    };
    let output = cli_upload_split(
        app,
        cli_path,
        path,
        folder_id,
        on_conflict,
        skipped,
        |sent, notice| {
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.to_string(),
                    phase: "upload".into(),
                    current: 0,
                    total: total_parts,
                    bytes_done: sent.min(size),
                    bytes_total: size,
                    message: match notice {
                        Some(notice) => notice.to_string(),
                        None if sent >= size => "Enviado; O2 lo está procesando…".into(),
                        None => format!("Subiendo {name} (el CLI lo trocea)…"),
                    },
                },
            );
        },
    )
    .await?;
    // Whole after all: its parts left the folder, or a whole copy got
    // there, since the app listed it (see `goes_in_parts`).
    if output.id.is_some() && size <= CLI_MAX_WHOLE_SIZE {
        let name = name.to_string();
        return finish_whole(
            app,
            path,
            name,
            size,
            transfer_id,
            known_sha256,
            output,
            None,
        )
        .await;
    }
    finish_cli_split(
        app,
        cli_path,
        path,
        name,
        size,
        folder_id,
        transfer_id,
        known_sha256,
        output,
    )
    .await
}

/// The end of the upload of a file the CLI sent in parts (`output`): its
/// hashes, its manifest and its receipt.
#[allow(clippy::too_many_arguments)]
async fn finish_cli_split(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    name: &str,
    size: u64,
    folder_id: Option<u64>,
    transfer_id: &str,
    known_sha256: Option<&str>,
    output: UploadOutput,
) -> Result<UploadReceipt, String> {
    let (part_size, pieces) = cli_split_layout(name, size)?;
    let total_parts = pieces.len() as u64;
    let manifest_name = format!("{name}.o2split.json");
    if output.parts.len() != pieces.len() {
        return Err(format!(
            "El CLI devolvió {} partes y la app esperaba {total_parts}; actualiza la app.",
            output.parts.len()
        ));
    }

    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "upload".into(),
            name: name.to_string(),
            phase: "hash".into(),
            current: 0,
            total: total_parts,
            bytes_done: 0,
            bytes_total: size,
            message: "Calculando SHA-256…".into(),
        },
    );
    let mut last = Instant::now();
    let (sha256, part_hashes) = sha256_split_file(path, &pieces, |done| {
        if done < size && last.elapsed() < Duration::from_millis(500) {
            return;
        }
        last = Instant::now();
        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.to_string(),
                phase: "hash".into(),
                current: 0,
                total: total_parts,
                bytes_done: done.min(size),
                bytes_total: size,
                message: "Calculando SHA-256…".into(),
            },
        );
    })
    .await?;
    if let Some(expected) = known_sha256
        && expected != sha256
    {
        return Err("El archivo ha cambiado desde que se comprobó si ya estaba en O2.".into());
    }
    if part_hashes.len() != pieces.len() {
        return Err("No se han podido calcular los hashes de todas las partes".into());
    }

    let manifest = CliSplitManifest {
        format: "o2cloud-cli-split".into(),
        version: 1,
        name: name.to_string(),
        size,
        sha256: sha256.clone(),
        part_size: Some(part_size),
        parts: pieces
            .iter()
            .zip(part_hashes)
            .map(|((part_name, _, part_size), hash)| ManifestPart {
                name: part_name.clone(),
                size: *part_size,
                sha256: Some(hash),
            })
            .collect(),
        created_at: None,
    };
    let temp_root = app_cache_dir(app)?.join("transfers").join(transfer_id);
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|error| error.to_string())?;
    let manifest_path = temp_root.join(&manifest_name);
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
    tokio::fs::write(&manifest_path, manifest_json)
        .await
        .map_err(|error| error.to_string())?;
    let modified = tokio::fs::metadata(path)
        .await
        .ok()
        .and_then(|meta| meta.modified().ok());
    set_modified(&manifest_path, modified);

    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "upload".into(),
            name: name.to_string(),
            phase: "manifest".into(),
            current: total_parts,
            total: total_parts,
            bytes_done: size,
            bytes_total: size,
            message: "Subiendo manifiesto…".into(),
        },
    );
    let manifest_result = cli_upload(app, cli_path, &manifest_path, folder_id, |_, notice| {
        if let Some(notice) = notice {
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.to_string(),
                    phase: "manifest".into(),
                    current: total_parts,
                    total: total_parts,
                    bytes_done: size,
                    bytes_total: size,
                    message: format!("Manifiesto: {notice}"),
                },
            );
        }
    })
    .await;
    let _ = tokio::fs::remove_dir_all(&temp_root).await;
    let manifest_id = manifest_result?;

    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "upload".into(),
            name: name.to_string(),
            phase: "done".into(),
            current: total_parts,
            total: total_parts,
            bytes_done: size,
            bytes_total: size,
            message: match output.duplicates_trashed.len() {
                0 => format!("Subido en {total_parts} fragmentos (manifiesto incluido)"),
                1 => format!(
                    "Subido en {total_parts} fragmentos (manifiesto incluido); una parte que estaba repetida, a la papelera"
                ),
                n => format!(
                    "Subido en {total_parts} fragmentos (manifiesto incluido); {n} partes que estaban repetidas, a la papelera"
                ),
            },
        },
    );
    Ok(UploadReceipt {
        outcome: UploadOutcome::Uploaded,
        sha256: Some(sha256),
        remote_id: Some(manifest_id),
        remote_name: manifest_name,
        size,
    })
}

/// Split, hash and upload a large file one part at a time, so it only needs
/// one part's worth of free disk, then upload the manifest. Parts already in
/// the folder with the right name and size (from an interrupted upload) are
/// hashed but not uploaded again.
#[allow(clippy::too_many_arguments)]
async fn upload_chunked(
    app: &AppHandle,
    cli_path: &Path,
    path: &Path,
    name: &str,
    total_size: u64,
    folder_id: Option<u64>,
    chunk_size: u64,
    transfer_id: &str,
    existing: &ExistingFiles,
    known_sha256: Option<&str>,
) -> Result<UploadReceipt, String> {
    let total_parts = total_size.div_ceil(chunk_size);
    let part_name_of = |index: u64| format!("{name}.o2part.{index:03}");
    let part_size_of = |index: u64| chunk_size.min(total_size - (index - 1) * chunk_size);
    let manifest_name = format!("{name}.o2manifest.json");

    if has_name(existing, &manifest_name) {
        let same = (1..=total_parts)
            .all(|index| already_uploaded(existing, &part_name_of(index), part_size_of(index)));
        if !same {
            return Err(format!(
                "Ya hay un «{name}» troceado distinto en esta carpeta. Bórralo antes de volver a subirlo."
            ));
        }
        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.to_string(),
                phase: "done".into(),
                current: total_parts,
                total: total_parts,
                bytes_done: total_size,
                bytes_total: total_size,
                message: "Ya estaba en O2; no se vuelve a subir".into(),
            },
        );
        return Ok(UploadReceipt {
            outcome: UploadOutcome::Skipped,
            sha256: None,
            remote_id: None,
            remote_name: manifest_name,
            size: total_size,
        });
    }

    let temp_root = app_cache_dir(app)?.join("transfers").join(transfer_id);
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|e| e.to_string())?;

    let result: Result<UploadReceipt, String> = async {
        let mut src = tokio::fs::File::open(path)
            .await
            .map_err(|e| format!("No se puede abrir {}: {e}", path.display()))?;
        let modified = src.metadata().await.ok().and_then(|m| m.modified().ok());
        let mut whole = Sha256::new();
        let mut manifest_parts = Vec::new();
        let mut buffer = vec![0u8; READ_BUFFER];
        let mut bytes_done = 0u64;
        let mut resumed = 0u64;

        for index in 1..=total_parts {
            let part_name = part_name_of(index);
            let size = part_size_of(index);
            let already_there = already_uploaded(existing, &part_name, size);
            let part_path = temp_root.join(&part_name);

            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.to_string(),
                    phase: "split".into(),
                    current: index - 1,
                    total: total_parts,
                    bytes_done,
                    bytes_total: total_size,
                    message: format!("Preparando fragmento {index}/{total_parts}…"),
                },
            );

            let mut dst = if already_there {
                None
            } else {
                Some(
                    tokio::fs::File::create(&part_path)
                        .await
                        .map_err(|e| e.to_string())?,
                )
            };
            let mut part_hasher = Sha256::new();
            let mut remaining = size;
            let mut split_emit = Instant::now();
            while remaining > 0 {
                let want = remaining.min(READ_BUFFER as u64) as usize;
                let read = src
                    .read(&mut buffer[..want])
                    .await
                    .map_err(|e| e.to_string())?;
                if read == 0 {
                    return Err(format!(
                        "{} ha cambiado de tamaño durante la subida",
                        path.display()
                    ));
                }
                if let Some(dst) = dst.as_mut() {
                    dst.write_all(&buffer[..read])
                        .await
                        .map_err(|e| e.to_string())?;
                }
                whole.update(&buffer[..read]);
                part_hasher.update(&buffer[..read]);
                remaining -= read as u64;
                // Splitting a part reads gigabytes; say how far it is instead
                // of leaving the row unchanged until the part is written.
                if split_emit.elapsed() >= Duration::from_millis(500) {
                    split_emit = Instant::now();
                    let done = size - remaining;
                    let percent = done * 100 / size.max(1);
                    emit(
                        app,
                        TransferProgress {
                            id: transfer_id.into(),
                            kind: "upload".into(),
                            name: name.to_string(),
                            phase: "split".into(),
                            current: index - 1,
                            total: total_parts,
                            bytes_done,
                            bytes_total: total_size,
                            message: format!(
                                "Preparando fragmento {index}/{total_parts}… {percent}%"
                            ),
                        },
                    );
                }
            }
            manifest_parts.push(ManifestPart {
                name: part_name.clone(),
                size,
                sha256: Some(hex::encode(part_hasher.finalize())),
            });

            if let Some(mut dst) = dst {
                dst.flush().await.map_err(|e| e.to_string())?;
                drop(dst);
                set_modified(&part_path, modified);
                emit(
                    app,
                    TransferProgress {
                        id: transfer_id.into(),
                        kind: "upload".into(),
                        name: name.to_string(),
                        phase: "upload".into(),
                        current: index - 1,
                        total: total_parts,
                        bytes_done,
                        bytes_total: total_size,
                        message: format!("Subiendo fragmento {index}/{total_parts}"),
                    },
                );
                cli_upload(app, cli_path, &part_path, folder_id, |sent, notice| {
                    emit(
                        app,
                        TransferProgress {
                            id: transfer_id.into(),
                            kind: "upload".into(),
                            name: name.to_string(),
                            phase: "upload".into(),
                            current: index - 1,
                            total: total_parts,
                            bytes_done: bytes_done + sent.min(size),
                            bytes_total: total_size,
                            message: match notice {
                                Some(notice) => format!("Fragmento {index}/{total_parts}: {notice}"),
                                None if sent >= size => format!(
                                    "Fragmento {index}/{total_parts} enviado; O2 lo está procesando…"
                                ),
                                None => format!("Subiendo fragmento {index}/{total_parts}"),
                            },
                        },
                    );
                })
                .await?;
                let _ = tokio::fs::remove_file(&part_path).await;
            } else {
                resumed += 1;
            }

            bytes_done += size;
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "upload".into(),
                    name: name.to_string(),
                    phase: "upload".into(),
                    current: index,
                    total: total_parts,
                    bytes_done,
                    bytes_total: total_size,
                    message: if already_there {
                        format!("Fragmento {index}/{total_parts} ya estaba subido")
                    } else {
                        format!("Fragmento {index}/{total_parts} subido")
                    },
                },
            );
        }

        let computed = hex::encode(whole.finalize());
        let sha256 = match known_sha256 {
            Some(hash) if hash == computed => computed,
            Some(_) => {
                return Err(
                    "El archivo ha cambiado desde que se comprobó si ya estaba en O2.".into(),
                );
            }
            None => computed,
        };
        let manifest = ChunkManifest {
            format: "o2cloud-chunks".into(),
            version: 1,
            name: name.to_string(),
            size: total_size,
            sha256: sha256.clone(),
            chunk_size,
            parts: manifest_parts,
            created_at: None,
        };
        let manifest_path = temp_root.join(&manifest_name);
        let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        tokio::fs::write(&manifest_path, manifest_json)
            .await
            .map_err(|e| e.to_string())?;
        set_modified(&manifest_path, modified);

        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.to_string(),
                phase: "manifest".into(),
                current: total_parts,
                total: total_parts,
                bytes_done: total_size,
                bytes_total: total_size,
                message: "Subiendo manifiesto…".into(),
            },
        );

        let manifest_id = cli_upload(app, cli_path, &manifest_path, folder_id, |_, notice| {
            if let Some(notice) = notice {
                emit(
                    app,
                    TransferProgress {
                        id: transfer_id.into(),
                        kind: "upload".into(),
                        name: name.to_string(),
                        phase: "manifest".into(),
                        current: total_parts,
                        total: total_parts,
                        bytes_done: total_size,
                        bytes_total: total_size,
                        message: format!("Manifiesto: {notice}"),
                    },
                );
            }
        })
        .await?;

        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "upload".into(),
                name: name.to_string(),
                phase: "done".into(),
                current: total_parts,
                total: total_parts,
                bytes_done: total_size,
                bytes_total: total_size,
                message: if resumed > 0 {
                    format!("Subido en {total_parts} fragmentos ({resumed} ya estaban)")
                } else {
                    format!("Subido en {total_parts} fragmentos")
                },
            },
        );
        Ok(UploadReceipt {
            outcome: UploadOutcome::Uploaded,
            sha256: Some(sha256),
            remote_id: Some(manifest_id),
            remote_name: manifest_name,
            size: total_size,
        })
    }
    .await;

    // Parts are deleted as they go up; this also removes what an error left.
    let _ = tokio::fs::remove_dir_all(&temp_root).await;
    result
}

/// Give a part or manifest the original's modification time. The CLI sends
/// a file's modification time to O2 as its date, so without this a chunked
/// file is dated when it was uploaded rather than like the original.
fn set_modified(path: &Path, time: Option<std::time::SystemTime>) {
    let Some(time) = time else { return };
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(time);
    }
}

/// The name to save a download under. O2 allows characters and device names
/// that Windows rejects, so they are replaced there. On every platform a
/// path separator in the remote name is replaced too, so a bad name cannot
/// escape the chosen folder.
pub fn download_file_name(name: &str) -> String {
    let name = name.replace('\0', "_");
    if name.is_empty() || name == "." || name == ".." {
        return "_".into();
    }
    #[cfg(windows)]
    {
        windows_safe_file_name(&name)
    }
    #[cfg(not(windows))]
    {
        name.replace('/', "_")
    }
}

/// Whether `dest`, the page's path for a download of `name` into a chosen
/// folder, still ends in that whole name, made safe (`download_file_name`).
/// The page joins the name to the folder, and a name with a path separator
/// (or `..`) joined as it is names a file somewhere else, of which only the
/// name's last part is left at the end. A plain name can't have left the
/// folder, so what the page made of it stands (it replaces what Windows
/// rejects too, before the join).
pub fn download_keeps_to_folder(dest: &Path, name: &str) -> bool {
    let plain = !matches!(name, "" | "." | "..") && !name.contains(std::path::is_separator);
    plain
        || dest.file_name().and_then(|last| last.to_str())
            == Some(download_file_name(name).as_str())
}

/// Whether `dest`, which a download into a chosen folder (one that never
/// replaces anything) found there, is that download already made: a file of
/// the size asked for. One put in place by a run that ended before the queue
/// recorded it (the app closing, a pause) is, and running again must not
/// fail it for its own file; so is the same file downloaded there before.
/// Either way nothing is fetched and nothing replaced. With no size to
/// compare (`None`, or 0 for unknown) it is taken for another file.
pub fn already_downloaded(dest: &Path, size: Option<u64>) -> bool {
    let Some(size) = size.filter(|size| *size > 0) else {
        return false;
    };
    std::fs::metadata(dest).is_ok_and(|there| there.is_file() && there.len() == size)
}

#[cfg(windows)]
fn windows_safe_file_name(name: &str) -> String {
    /// Leave room for `.o2download` and for the folder part of the path.
    const MAX_UTF16: usize = 180;

    let mut safe: String = name
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            character if (character as u32) < 0x20 => '_',
            character => character,
        })
        .collect();

    // Windows silently strips these, which can make the name collide with
    // another file or become a reserved device name.
    safe = safe.trim_end_matches([' ', '.']).to_string();
    if safe.is_empty() || safe == "." || safe == ".." {
        safe = "_".into();
    }

    // CON, PRN, AUX, NUL, COM1-9 and LPT1-9 are reserved even with an
    // extension (`CON.txt`).
    let base = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.contains(&base.as_str()) {
        safe.insert(0, '_');
    }

    // Windows counts a file name in UTF-16 units, with a 255 limit per
    // component. Truncate long names but keep the extension.
    if safe.encode_utf16().count() > MAX_UTF16 {
        let extension_at = safe
            .rfind('.')
            .filter(|at| *at > 0 && safe[*at..].encode_utf16().count() <= 32);
        let (stem, extension) = match extension_at {
            Some(at) => (&safe[..at], &safe[at..]),
            None => (safe.as_str(), ""),
        };
        let extension_units = extension.encode_utf16().count();
        let mut truncated = truncate_utf16(stem, MAX_UTF16 - extension_units);
        truncated.push_str(extension);
        truncated = truncated.trim_end_matches([' ', '.']).to_string();
        safe = if truncated.is_empty() {
            "_".into()
        } else {
            truncated
        };
    }

    safe
}

#[cfg(windows)]
fn truncate_utf16(value: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0;
    for character in value.chars() {
        let width = character.len_utf16();
        if units + width > max_units {
            break;
        }
        out.push(character);
        units += width;
    }
    out
}

/// Where a download is written until it is complete and verified: next to
/// the destination, so putting it in place is a rename.
pub(crate) fn partial_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".o2download");
    dest.with_file_name(name)
}

/// Whether `id` is a job's ID as the app makes them (a UUID, or the page's
/// `t-<time>-<random>` where it can't make one): letters, digits, `-` and
/// `_`, so wherever it names a folder (`transfers/<id>`) it is one plain
/// name, and never another folder's path.
pub fn plain_job_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Where a download keeps its manifest while it runs: `transfers/<id>` in
/// the app's cache, removed with all in it when the download ends. The ID
/// is its job's, which the page (or queue.json) hands in: one that isn't a
/// plain name is refused, since it would name another folder to remove.
fn download_temp_root(app: &AppHandle, transfer_id: &str) -> Result<PathBuf, String> {
    if !plain_job_id(transfer_id) {
        return Err("El identificador de la transferencia no es válido.".into());
    }
    Ok(app_cache_dir(app)?.join("transfers").join(transfer_id))
}

/// Put a finished download in place. The save dialog has already asked
/// before replacing an existing file.
pub(crate) async fn move_into_place(partial: &Path, dest: &Path) -> Result<(), String> {
    // On Windows a rename does not replace an existing file.
    #[cfg(windows)]
    {
        if dest.exists() {
            tokio::fs::remove_file(dest)
                .await
                .map_err(|e| format!("No se puede reemplazar {}: {e}", dest.display()))?;
        }
    }
    tokio::fs::rename(partial, dest)
        .await
        .map_err(|e| format!("No se puede guardar {}: {e}", dest.display()))
}

fn part_id(candidates: &[PartRef], part: &ManifestPart) -> Option<u64> {
    candidates
        .iter()
        .find(|c| c.name == part.name && c.size == part.size)
        .map(|c| c.id)
}

/// Download a chunked file: fetch the manifest, then each part, appending
/// it to the output and checking its SHA-256 on the way, then the SHA-256
/// of the whole file. `known_parts` are the parts in the listing on screen.
#[allow(clippy::too_many_arguments)]
pub async fn download_chunked(
    app: &AppHandle,
    cli_path: &Path,
    folder_id: Option<u64>,
    manifest_id: u64,
    known_parts: &[PartRef],
    name: &str,
    dest: &Path,
    transfer_id: &str,
) -> Result<(), String> {
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "download".into(),
            name: name.to_string(),
            phase: "download".into(),
            current: 0,
            total: 0,
            bytes_done: 0,
            bytes_total: known_parts.iter().map(|p| p.size).sum(),
            message: "Preparando descarga…".into(),
        },
    );
    let temp_root = download_temp_root(app, transfer_id)?;
    tokio::fs::create_dir_all(&temp_root)
        .await
        .map_err(|e| e.to_string())?;
    let partial = partial_path(dest);
    // Left over by an earlier attempt that was killed.
    let _ = tokio::fs::remove_file(&partial).await;

    let result: Result<ChunkManifest, String> = async {
        let manifest_path = temp_root.join("manifest.json");
        let target = crate::target::file(manifest_id);
        cli_download(app, cli_path, &target, &manifest_path, |_, notice| {
            if let Some(notice) = notice {
                emit(
                    app,
                    TransferProgress {
                        id: transfer_id.into(),
                        kind: "download".into(),
                        name: name.to_string(),
                        phase: "download".into(),
                        current: 0,
                        total: 0,
                        bytes_done: 0,
                        bytes_total: known_parts.iter().map(|p| p.size).sum(),
                        message: format!("Manifiesto: {notice}"),
                    },
                );
            }
        })
        .await?;
        let raw = tokio::fs::read(&manifest_path)
            .await
            .map_err(|e| e.to_string())?;
        let manifest: ChunkManifest = serde_json::from_slice(&raw)
            .map_err(|e| format!("Manifiesto inválido: {e}"))?;

        // Only list the folder again if the listing on screen lacks a part.
        let mut candidates = known_parts.to_vec();
        if manifest
            .parts
            .iter()
            .any(|part| part_id(&candidates, part).is_none())
        {
            candidates = current_folder_files(app, cli_path, folder_id)
                .await?
                .into_iter()
                .map(|f| PartRef {
                    id: f.id,
                    name: f.name,
                    size: f.size.unwrap_or(0),
                })
                .collect();
        }

        let mut out = tokio::fs::File::create(&partial)
            .await
            .map_err(|e| format!("No se puede crear {}: {e}", partial.display()))?;
        let total_parts = manifest.parts.len() as u64;
        let mut whole = Sha256::new();
        let mut buffer = vec![0u8; READ_BUFFER];
        let mut bytes_done = 0u64;

        for (idx, part) in manifest.parts.iter().enumerate() {
            let id = part_id(&candidates, part)
                .ok_or_else(|| format!("Falta el fragmento {}", part.name))?;
            // Use an app-controlled name for the temporary part: the remote
            // name may contain characters Windows rejects, or `..`.
            let part_path = temp_root.join(format!("part-{:03}", idx + 1));

            // The CLI looks the part up in the account before data flows.
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "download".into(),
                    name: name.to_string(),
                    phase: "download".into(),
                    current: idx as u64,
                    total: total_parts,
                    bytes_done,
                    bytes_total: manifest.size,
                    message: format!("Preparando fragmento {}/{}…", idx + 1, total_parts),
                },
            );
            let target = crate::target::file(id);
            cli_download(app, cli_path, &target, &part_path, |received, notice| {
                emit(
                    app,
                    TransferProgress {
                        id: transfer_id.into(),
                        kind: "download".into(),
                        name: name.to_string(),
                        phase: "download".into(),
                        current: idx as u64,
                        total: total_parts,
                        bytes_done: bytes_done + received.min(part.size),
                        bytes_total: manifest.size,
                        message: match notice {
                            Some(notice) => format!("Fragmento {}/{}: {notice}", idx + 1, total_parts),
                            None => format!("Descargando fragmento {}/{}", idx + 1, total_parts),
                        },
                    },
                );
            })
            .await?;

            let mut part_file = tokio::fs::File::open(&part_path)
                .await
                .map_err(|e| e.to_string())?;
            let mut part_hasher = Sha256::new();
            let mut part_len = 0u64;
            loop {
                let read = part_file
                    .read(&mut buffer)
                    .await
                    .map_err(|e| e.to_string())?;
                if read == 0 {
                    break;
                }
                out.write_all(&buffer[..read])
                    .await
                    .map_err(|e| e.to_string())?;
                part_hasher.update(&buffer[..read]);
                whole.update(&buffer[..read]);
                part_len += read as u64;
            }
            drop(part_file);
            let _ = tokio::fs::remove_file(&part_path).await;

            if part_len != part.size {
                return Err(format!(
                    "Tamaño inesperado en {}: {} (esperado {})",
                    part.name, part_len, part.size
                ));
            }
            if let Some(expected) = &part.sha256
                && &hex::encode(part_hasher.finalize()) != expected
            {
                return Err(format!("SHA-256 incorrecto en {}", part.name));
            }
            bytes_done += part.size;
        }
        out.flush().await.map_err(|e| e.to_string())?;
        drop(out);

        let actual = hex::encode(whole.finalize());
        if actual != manifest.sha256 {
            return Err(format!(
                "El SHA-256 del archivo reconstruido no coincide (esperado {}, obtenido {}); no se ha guardado.",
                manifest.sha256, actual
            ));
        }
        move_into_place(&partial, dest).await?;
        Ok(manifest)
    }
    .await;

    let _ = tokio::fs::remove_dir_all(&temp_root).await;
    let manifest = match result {
        Ok(manifest) => manifest,
        Err(err) => {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(err);
        }
    };

    let total_parts = manifest.parts.len() as u64;
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "download".into(),
            name: name.to_string(),
            phase: "done".into(),
            current: total_parts,
            total: total_parts,
            bytes_done: manifest.size,
            bytes_total: manifest.size,
            message: "Descarga y verificación completadas".into(),
        },
    );
    Ok(())
}

/// Download a normal file. `size` is its size in the listing, if known.
pub async fn download_normal(
    app: &AppHandle,
    cli_path: &Path,
    id: u64,
    size: Option<u64>,
    dest: &Path,
    transfer_id: &str,
    name: &str,
) -> Result<(), String> {
    let size = size.unwrap_or(0);
    // The CLI looks the file up in the account before data flows.
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "download".into(),
            name: name.to_string(),
            phase: "download".into(),
            current: 0,
            total: 1,
            bytes_done: 0,
            bytes_total: size,
            message: "Preparando descarga…".into(),
        },
    );
    let partial = partial_path(dest);
    // Left over by an earlier attempt that was killed.
    let _ = tokio::fs::remove_file(&partial).await;
    let target = crate::target::file(id);
    let downloaded = cli_download(app, cli_path, &target, &partial, |received, notice| {
        emit(
            app,
            TransferProgress {
                id: transfer_id.into(),
                kind: "download".into(),
                name: name.to_string(),
                phase: "download".into(),
                current: 0,
                total: 1,
                bytes_done: if size > 0 {
                    received.min(size)
                } else {
                    received
                },
                bytes_total: size,
                message: match notice {
                    Some(notice) => notice.to_string(),
                    None => format!("Descargando {name}"),
                },
            },
        );
    })
    .await;
    let result = match downloaded {
        Ok(()) => move_into_place(&partial, dest).await,
        Err(err) => Err(err),
    };
    if result.is_err() {
        let _ = tokio::fs::remove_file(&partial).await;
    }
    result?;
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "download".into(),
            name: name.to_string(),
            phase: "done".into(),
            current: 1,
            total: 1,
            bytes_done: size,
            bytes_total: size,
            message: "Descarga completada".into(),
        },
    );
    Ok(())
}

/// The remote path of a file in `folder`, as `download` expects it.
pub fn join_remote_path(folder: &str, name: &str) -> String {
    let folder = folder.trim();
    if folder.is_empty() || folder == "/" {
        format!("/{name}")
    } else {
        format!("{}/{}", folder.trim_end_matches('/'), name)
    }
}

/// What `download_cli_split` takes for the file `name` the CLI split in
/// parts: its base name in the folder of `folder_id` (`folder:<id>/name`,
/// wherever that folder is now: a queued download may run after it was
/// renamed); else in the folder of path `folder`, from the root; else its
/// name alone, which the CLI looks for in the whole account
/// (`target::name`: never read as a typed ID).
pub fn split_target(folder_id: Option<u64>, folder: Option<&str>, name: &str) -> String {
    match (folder_id, folder.map(str::trim).filter(|f| !f.is_empty())) {
        (Some(id), _) => crate::target::in_folder(id, name),
        (None, Some(folder)) => crate::target::path(&join_remote_path(folder, name)),
        (None, None) => crate::target::name(name),
    }
}

/// Download a file the CLI split (`name.001`, …) by asking the CLI to join it.
/// `target` is the base path (`/folder/name`). With a manifest, verify the
/// whole-file SHA-256 before saving.
#[allow(clippy::too_many_arguments)]
pub async fn download_cli_split(
    app: &AppHandle,
    cli_path: &Path,
    target: &str,
    manifest_id: Option<u64>,
    known_parts: &[PartRef],
    name: &str,
    size: Option<u64>,
    dest: &Path,
    transfer_id: &str,
) -> Result<(), String> {
    let mut total = size.unwrap_or_else(|| known_parts.iter().map(|part| part.size).sum());
    let total_parts = known_parts.len().max(1) as u64;
    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "download".into(),
            name: name.to_string(),
            phase: "download".into(),
            current: 0,
            total: total_parts,
            bytes_done: 0,
            bytes_total: total,
            message: "Preparando descarga…".into(),
        },
    );

    let temp_root = download_temp_root(app, transfer_id)?;
    let partial = partial_path(dest);
    let _ = tokio::fs::remove_file(&partial).await;
    let mut verified = false;

    let result: Result<(), String> = async {
        let mut expected_sha = None;
        if let Some(manifest_id) = manifest_id {
            tokio::fs::create_dir_all(&temp_root)
                .await
                .map_err(|error| error.to_string())?;
            let manifest_path = temp_root.join("manifest.json");
            let manifest_target = crate::target::file(manifest_id);
            cli_download(app, cli_path, &manifest_target, &manifest_path, |_, notice| {
                if let Some(notice) = notice {
                    emit(
                        app,
                        TransferProgress {
                            id: transfer_id.into(),
                            kind: "download".into(),
                            name: name.to_string(),
                            phase: "download".into(),
                            current: 0,
                            total: total_parts,
                            bytes_done: 0,
                            bytes_total: total,
                            message: format!("Manifiesto: {notice}"),
                        },
                    );
                }
            })
            .await?;
            let raw = tokio::fs::read(&manifest_path)
                .await
                .map_err(|error| error.to_string())?;
            let manifest: CliSplitManifest = serde_json::from_slice(&raw)
                .map_err(|error| format!("Manifiesto de split inválido: {error}"))?;
            if manifest.format != "o2cloud-cli-split" {
                return Err(format!(
                    "Manifiesto de split con formato desconocido: {}",
                    manifest.format
                ));
            }
            if name_key(&manifest.name) != name_key(name) {
                return Err(format!(
                    "El manifiesto es de '{}', no de '{name}'",
                    manifest.name
                ));
            }
            if total > 0 && manifest.size != total {
                return Err(format!(
                    "El manifiesto dice {} bytes y la lista {total}",
                    manifest.size
                ));
            }
            if manifest.sha256.trim().is_empty() {
                return Err("El manifiesto de split no tiene SHA-256".into());
            }
            total = manifest.size;
            expected_sha = Some(manifest.sha256.clone());
        }

        cli_download(app, cli_path, target, &partial, |received, notice| {
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "download".into(),
                    name: name.to_string(),
                    phase: "download".into(),
                    current: 0,
                    total: total_parts,
                    bytes_done: if total > 0 {
                        received.min(total)
                    } else {
                        received
                    },
                    bytes_total: total,
                    message: match notice {
                        Some(notice) => notice.to_string(),
                        None => format!("Descargando {name} (el CLI une las partes)…"),
                    },
                },
            );
        })
        .await?;

        let downloaded = tokio::fs::metadata(&partial)
            .await
            .map_err(|error| error.to_string())?
            .len();
        if total > 0 && downloaded != total {
            return Err(format!(
                "Tamaño inesperado: {downloaded} bytes (esperado {total})"
            ));
        }

        if let Some(expected) = expected_sha {
            let mut last = Instant::now();
            emit(
                app,
                TransferProgress {
                    id: transfer_id.into(),
                    kind: "download".into(),
                    name: name.to_string(),
                    phase: "hash".into(),
                    current: total_parts,
                    total: total_parts,
                    bytes_done: 0,
                    bytes_total: total,
                    message: "Verificando SHA-256…".into(),
                },
            );
            let actual = sha256_file_with_progress(&partial, |done| {
                if done < total && last.elapsed() < Duration::from_millis(500) {
                    return;
                }
                last = Instant::now();
                emit(
                    app,
                    TransferProgress {
                        id: transfer_id.into(),
                        kind: "download".into(),
                        name: name.to_string(),
                        phase: "hash".into(),
                        current: total_parts,
                        total: total_parts,
                        bytes_done: done.min(total),
                        bytes_total: total,
                        message: "Verificando SHA-256…".into(),
                    },
                );
            })
            .await?;
            if actual != expected {
                return Err(format!(
                    "El SHA-256 del archivo unido no coincide (esperado {expected}, obtenido {actual}); no se ha guardado."
                ));
            }
            verified = true;
        }

        Ok(())
    }
    .await;

    let _ = tokio::fs::remove_dir_all(&temp_root).await;
    let result = match result {
        Ok(()) => move_into_place(&partial, dest).await,
        Err(error) => {
            let _ = tokio::fs::remove_file(&partial).await;
            Err(error)
        }
    };
    result?;

    emit(
        app,
        TransferProgress {
            id: transfer_id.into(),
            kind: "download".into(),
            name: name.to_string(),
            phase: "done".into(),
            current: total_parts,
            total: total_parts,
            bytes_done: total,
            bytes_total: total,
            message: if verified {
                "Descarga y verificación completadas".into()
            } else {
                "Descarga completada".into()
            },
        },
    );
    Ok(())
}

pub fn app_cache_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("o2cloud");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploads_go_one_at_a_time_while_o2_cant_keep_up() {
        let start = Instant::now();
        let at = |minutes: u64| start + Duration::from_secs(minutes * 60);
        let mut calm = Calm::default();
        assert!(!calm.asked(at(0)));
        // While the one that failed waits to go again, and a while after.
        calm.ask(at(0), Duration::from_secs(60));
        assert!(calm.asked(at(0)) && calm.asked(at(5)));
        assert!(!calm.asked(at(6)));
        // One that waits longer isn't cut short by another's failure.
        calm.ask(at(10), Duration::from_secs(15 * 60));
        calm.ask(at(11), Duration::from_secs(60));
        assert!(calm.asked(at(29)));
        assert!(!calm.asked(at(30)));
    }

    #[test]
    fn a_file_that_may_go_in_parts_doesnt_go_whole_for_sure() {
        assert!(goes_whole(0) && goes_whole(APP_CHUNK_SIZE));
        assert!(!goes_whole(APP_CHUNK_SIZE + 1));
        assert!(!goes_whole(CLI_MAX_WHOLE_SIZE));
    }

    fn fixture(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/cli2/transfers")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// A fixture's stdout as a run of the app gives it to `read_upload`:
    /// through the reader of its output (`cli::Watched`, which leaves the
    /// progress lines out).
    fn output_of(text: &str) -> cli::CliOutput {
        let watched = cli::Watched::default();
        cli::CliOutput {
            stdout: text
                .lines()
                .filter(|line| watched.read(line))
                .map(|line| format!("{line}\n"))
                .collect(),
            stderr: String::new(),
        }
    }

    /// `read_upload` of a CLI 2.2.0 `upload --json-lines` run, with its
    /// exit code (MANIFEST.md).
    fn upload(name: &str, code: i32) -> Result<UploadOutput, Failed> {
        read_upload(code, &output_of(&fixture(name)), None)
    }

    fn first_line(message: &str) -> &str {
        message.lines().next().unwrap_or_default()
    }

    fn listed(id: u64, name: &str, size: u64, date: &str) -> RemoteFile {
        RemoteFile {
            id,
            name: name.into(),
            size: Some(size),
            date: Some(date.into()),
            added: None,
            path: None,
        }
    }

    const SENT: &str = "2024-05-01T10:00:00Z";
    const OTHER: &str = "2024-04-01T10:00:00Z";

    fn sent_secs() -> Option<i64> {
        crate::camera::parse_epoch(SENT)
    }

    #[test]
    fn a_retry_knows_the_copy_it_already_sent_as_name_1() {
        let before = [listed(1, "a.txt", 3, OTHER)];
        let noted = named_like(&before, "a.txt");
        assert_eq!(noted, [1]);
        let now = [before[0].clone(), listed(2, "a (1).txt", 5, SENT)];
        let ours = own_copy(&now, "a.txt", 5, sent_secs(), &noted).unwrap();
        assert_eq!((ours.id, ours.name.as_str()), (2, "a (1).txt"));
        // The version there was trashed meanwhile: it took the name itself.
        let alone = [listed(2, "a.txt", 5, SENT)];
        assert_eq!(own_copy(&alone, "a.txt", 5, sent_secs(), &noted).unwrap().id, 2);
    }

    #[test]
    fn a_retry_does_not_take_a_copy_that_was_there_before_for_its_own() {
        let before = [
            listed(1, "a.txt", 3, OTHER),
            listed(2, "a (1).txt", 5, SENT),
        ];
        let noted = named_like(&before, "a.txt");
        assert_eq!(noted, [1, 2]);
        assert!(own_copy(&before, "a.txt", 5, sent_secs(), &noted).is_none());
        // Its own is the next one.
        let mut now = before.to_vec();
        now.push(listed(3, "a (2).txt", 5, SENT));
        assert_eq!(own_copy(&now, "a.txt", 5, sent_secs(), &noted).unwrap().id, 3);
    }

    #[test]
    fn another_file_that_came_meanwhile_is_not_taken_for_the_copy() {
        for other in [
            // Another size, another name, or another date.
            listed(2, "a (1).txt", 4, SENT),
            listed(2, "a (b).txt", 5, SENT),
            listed(2, "b (1).txt", 5, SENT),
            listed(2, "a (1).txt", 5, OTHER),
        ] {
            assert!(
                own_copy(std::slice::from_ref(&other), "a.txt", 5, sent_secs(), &[1]).is_none(),
                "{other:?}"
            );
        }
        // A photo is listed with the date O2 reads inside it.
        let photo = [listed(2, "a (1).JPG", 5, OTHER)];
        assert!(own_copy(&photo, "a.JPG", 5, sent_secs(), &[1]).is_some());
    }

    #[test]
    fn the_copy_of_a_file_o2_does_not_list_yet_gets_the_first_free_number() {
        let files = [listed(1, "a.txt", 3, OTHER), listed(2, "a (1).txt", 4, OTHER)];
        assert_eq!(free_copy_name(&files, "a.txt"), "a (2).txt");
        assert_eq!(free_copy_name(&files, "README"), "README (1)");
        assert_eq!(free_copy_name(&files, ".bashrc"), ".bashrc (1)");
        assert!(is_numbered_copy("README (1)", "README"));
    }

    #[test]
    fn a_file_in_parts_cannot_be_kept_twice() {
        let folder = |names: &[(&str, u64)]| {
            let files: Vec<RemoteFile> = names
                .iter()
                .map(|(name, size)| listed(1, name, *size, OTHER))
                .collect();
            existing_files(&files)
        };
        let whole = folder(&[("a.bin", 3)]);
        assert!(!in_parts(&whole, "a.bin", 5));
        assert!(in_parts(&whole, "a.bin", CLI_MAX_WHOLE_SIZE + 1));
        for parts in [
            folder(&[("a.bin.001", CLI_PART_SIZE)]),
            folder(&[("a.bin.o2split.json", 100)]),
            folder(&[("a.bin.o2manifest.json", 100)]),
            folder(&[("a.bin.o2part.001", 100)]),
        ] {
            assert!(in_parts(&parts, "a.bin", 5));
        }
        // Someone's own volumes aren't the CLI's parts.
        assert!(!in_parts(&folder(&[("a.bin.001", 100)]), "a.bin", 5));
    }

    #[test]
    fn reads_an_upload() {
        // Uploaded, with the CLI's SHA-256 of what it sent.
        let up = upload("upload-one.jsonl", 0).unwrap();
        assert_eq!(up.id, Some(101));
        assert_eq!(
            up.sha256.as_deref(),
            Some("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824")
        );
        assert!(up.parts.is_empty() && up.reason.is_none());
        assert_eq!(up.single_id(), Ok(101));
        // With progress events on the way (how many varies: not compared).
        assert!(upload("upload-one-progress.jsonl", 0).unwrap().id.is_some());
        // Retries on the way: O2 busy (503) or failing (502), a dropped
        // connection before the run knew its totals. The CLI got through.
        for (name, id) in [
            ("upload-retry-busy.jsonl", 151),
            ("upload-retry-connection.jsonl", 152),
            ("upload-retry-server.jsonl", 154),
            // O2 didn't answer (504), and the file showed up in the folder.
            ("upload-unanswered-found.jsonl", 161),
            // To the folder by its typed ID (`--folder folder:2`, CLI 2.5.0).
            ("upload-folder-id.jsonl", 160),
        ] {
            assert_eq!(upload(name, 0).unwrap().id, Some(id), "{name}");
        }
    }

    #[test]
    fn reads_a_file_in_parts() {
        // `ids` lists the parts, in order: no single ID.
        let up = upload("upload-parts.jsonl", 0).unwrap();
        assert_eq!((up.id, up.parts.as_slice()), (None, &[201, 202, 203][..]));
        assert!(up.sha256.is_some());
        let err = up.single_id().unwrap_err();
        assert!(err.contains("3 partes"), "{err}");
        // Resumed: every part, those already there too; no SHA-256 (the
        // CLI didn't send all of the file).
        let up = upload("upload-parts-resume.jsonl", 0).unwrap();
        assert_eq!(up.parts, [201, 212, 213]);
        assert_eq!(up.sha256, None);
    }

    #[test]
    fn tells_as_the_cli_does_which_files_go_in_parts() {
        // CLI 2.7.1's runs with these files in the folder (MANIFEST.md):
        // one ID for a file sent whole, the parts' for one in parts.
        let gib_4 = CLI_MAX_WHOLE_SIZE;
        let between = CLI_PART_SIZE + 1000;
        for (fixture, name, size, folder, ids) in [
            (
                "upload-4gib-same.jsonl",
                "copia.tar.000",
                gib_4,
                vec![file(301, "copia.tar.000", gib_4)],
                vec![301],
            ),
            (
                "upload-old-parts-same.jsonl",
                "video.mov",
                between,
                vec![
                    file(201, "video.mov.001", CLI_PART_SIZE),
                    file(202, "video.mov.002", 1000),
                ],
                vec![201, 202],
            ),
            (
                "upload-old-parts-resume.jsonl",
                "video.mov",
                between,
                vec![file(201, "video.mov.001", CLI_PART_SIZE)],
                vec![201, 212],
            ),
            (
                "upload-own-volume-same.jsonl",
                "copia.tar",
                between,
                vec![
                    file(301, "copia.tar", between),
                    file(302, "copia.tar.001", gib_4),
                ],
                vec![301],
            ),
        ] {
            let up = upload(fixture, 0).unwrap();
            let sent: Vec<u64> = up.id.into_iter().chain(up.parts.clone()).collect();
            assert_eq!(sent, ids, "{fixture}");
            let in_parts = goes_in_parts(&existing_files(&folder), name, size);
            assert_eq!(in_parts, !up.parts.is_empty(), "{fixture}");
            if in_parts {
                // As many as the app writes in its manifest.
                let (_, pieces) = cli_split_layout(name, size).unwrap();
                assert_eq!(pieces.len(), up.parts.len(), "{fixture}");
            }
        }
    }

    #[test]
    fn a_file_already_there_is_the_clouds_copy() {
        let up = upload("upload-same.jsonl", 0).unwrap();
        assert_eq!((up.id, up.reason), (Some(50), Some(Reason::Same)));
        assert_eq!(up.sha256, None);
    }

    #[test]
    fn another_versions_parts_are_never_taken_for_ours() {
        // Resuming a split (`--on-conflict skip`) whose first part there is
        // of another version: skipped, reason `differs`.
        let failed = upload("upload-parts-differs.jsonl", 0).unwrap_err();
        assert!(
            failed
                .message
                .starts_with("En esta carpeta ya hay partes de big.bin que no son de este archivo"),
            "{}",
            failed.message
        );
        assert!(!failed.retry);
        assert!(conflict_of(&failed.message).is_none());
        assert!(!upload("upload-skip.jsonl", 0).unwrap_err().retry);
    }

    #[test]
    fn a_file_of_another_size_is_asked_about() {
        // No --on-conflict of the user's: `fail`, exit 5, `existing`.
        let failed = upload("upload-conflict.jsonl", 5).unwrap_err();
        assert!(!failed.retry);
        let conflict = conflict_of(&failed.message).expect("a conflict");
        assert_eq!(
            conflict,
            UploadConflict {
                local: "/fixture/local/a.txt".into(),
                folder_id: None,
                folder_path: None,
                zip: false,
                name: "a.txt".into(),
                size: 5,
                modified: Some("2024-05-01T10:00:00Z".into()),
                cloud: crate::types::ExistingCopy {
                    size: 3,
                    modified: Some("2024-04-30T10:00:00Z".into()),
                    ids: vec![50],
                },
            }
        );
        assert_eq!(
            conflict_message(&conflict),
            "Ya hay un a.txt de otro tamaño en O2 (3 B allí, 5 B aquí)"
        );
        // As the front reads it (main.ts `UploadConflict`): the cloud's copy
        // is `cloud`, as 0.5.x had it.
        let json = serde_json::to_value(&conflict).unwrap();
        assert_eq!(json["cloud"]["size"], 3);
        assert_eq!(json["cloud"]["modified"], "2024-04-30T10:00:00Z");
        assert_eq!((json["size"].as_u64(), json.get("zip")), (Some(5), None));
    }

    #[test]
    fn a_part_there_twice_is_not_another_version() {
        // A conflict with the reason in `error` and no `existing`.
        let failed = upload("upload-parts-repeated.jsonl", 5).unwrap_err();
        assert!(conflict_of(&failed.message).is_none(), "{}", failed.message);
        assert!(!failed.retry);
        assert!(
            failed
                .message
                .starts_with("big.bin.001 está 2 veces en esta carpeta (IDs 201, 205)"),
            "{}",
            failed.message
        );
        // The CLI's text stays below, shown on hover.
        assert!(
            failed
                .message
                .contains("\nbig.bin.001 is in this folder 2 times")
        );
    }

    #[test]
    fn an_overwrite_replaces_the_clouds_copy() {
        assert_eq!(upload("upload-overwrite.jsonl", 0).unwrap().id, Some(131));
        // After waiting for O2 to validate the old copy (before the upload).
        assert_eq!(
            upload("upload-overwrite-validating.jsonl", 0).unwrap().id,
            Some(132)
        );
    }

    #[test]
    fn refusals_say_why_in_spanish() {
        // A PNG named .jpg, refused with a 400 (its SAPI code is redacted
        // from the text) or with a 200 and an error envelope.
        for name in ["upload-refused.jsonl", "upload-rejected.jsonl"] {
            let failed = upload(name, 1).unwrap_err();
            assert!(!failed.retry, "{name}");
            assert_eq!(
                first_line(&failed.message),
                "O2 no lo acepta: es una imagen PNG, aunque su nombre acabe en .jpg. \
                 Cambia la extensión del archivo a .png y vuelve a subirlo.",
                "{name}"
            );
            // The CLI's words stay, on hover.
            assert!(failed.message.contains("\nAPI error: Upload "), "{name}");
        }
        // Without the CLI's hint, O2's own code says it: as the refusal
        // above, with the code out of its text.
        let refused = |sapi_code: &str, message: &str| CliError {
            code: "api_error".into(),
            message: message.into(),
            status: Some(400),
            sapi_code: Some(sapi_code.into()),
            ..CliError::default()
        };
        let redacted = "API error: Upload failed (status 400 Bad Request): \
                        {\"error\":{\"code\":\"<redacted>\",\"message\":\"Invalid media content\"}}";
        let message = explain(&refused("MED-1050", redacted));
        assert_eq!(
            first_line(&message),
            "O2 no acepta este archivo: está vacío o dañado, o lo que contiene no es lo que \
             dice su extensión. Reintentarlo no servirá."
        );
        assert!(message.ends_with(redacted));
        assert!(
            first_line(&explain(&refused("MED-1000", redacted)))
                .starts_with("O2 no ha podido leer este archivo")
        );
        assert!(
            first_line(&explain(&refused(
                "MED-1000",
                "API error: Upload rejected: x (MED-1000) — its colour profile (3 chunks) is \
                 damaged, which O2 Cloud can't read"
            )))
            .starts_with("O2 no acepta esta imagen: su perfil de color está dañado")
        );
        // Videos, audio, and an "an".
        assert!(
            first_line(&explain(&refused(
                "MED-1000",
                "API error: Upload failed (status 400 Bad Request): x — it's a QuickTime (MOV) \
                 video named .mp4: `o2cloud fix <file> --apply` renames it to .mov"
            )))
            .starts_with(
                "O2 no lo acepta: es un vídeo QuickTime (MOV), aunque su nombre acabe en .mp4."
            )
        );
        assert!(
            first_line(&explain(&refused(
                "MED-1050",
                "x — it's an M4A audio file named .mp3: `o2cloud fix <file> --apply` renames it \
                 to .m4a"
            )))
            .starts_with("O2 no lo acepta: es un audio M4A, aunque su nombre acabe en .mp3.")
        );
        // Anything else is left as it is: another code (the 4 GB limit,
        // a bad request), or none.
        for error in [
            refused("MED-1020", "API error: Upload failed: MED-1020"),
            refused("COM-1001", redacted),
            CliError {
                message: "HTTP request failed: timed out".into(),
                ..CliError::default()
            },
        ] {
            assert_eq!(explain(&error), error.message);
        }
        // One of two files refused: that one's error, not a run's.
        let out = output_of(&fixture("upload-refused-one-of-two.jsonl"));
        let failed = read_upload(6, &out, Some(Path::new("/fixture/local/b.txt"))).unwrap_err();
        assert!(
            failed
                .message
                .starts_with("API error: Upload failed (status 400")
        );
        assert!(!failed.retry);
        let up = read_upload(6, &out, Some(Path::new("/fixture/local/a.txt"))).unwrap();
        assert_eq!(up.id, Some(141));
    }

    #[test]
    fn names_the_service_never_takes_say_why() {
        // Ending in .tmp: refused before it's sent (CLI 2.4.2, `invalid`,
        // exit 2), or after O2's MED-1000 for it (2.4.1).
        let failed = upload("upload-tmp.jsonl", 2).unwrap_err();
        assert!(!failed.retry);
        assert_eq!(
            first_line(&failed.message),
            "O2 no acepta archivos cuyo nombre acaba en .tmp: cámbiale el nombre para subirlo."
        );
        assert!(failed.message.ends_with("rename it first"));
        let after_med_1000 = CliError {
            code: "api_error".into(),
            message: "API error: Upload rejected: Invalid media content (MED-1000) — O2 Cloud \
                      doesn't take files whose name ends in .tmp: rename it"
                .into(),
            sapi_code: Some("MED-1000".into()),
            ..CliError::default()
        };
        assert_eq!(
            first_line(&explain(&after_med_1000)),
            first_line(&failed.message)
        );
        // Starting with a dot: O2's COM-1011 (2.4.1).
        let failed = upload("upload-dot-name.jsonl", 1).unwrap_err();
        assert!(!failed.retry);
        assert_eq!(
            first_line(&failed.message),
            "O2 no acepta nombres de archivo que empiezan por un punto: cámbiale el nombre \
             para subirlo."
        );
        // MED-1000 without the CLI's words for a .tmp doesn't blame one.
        let unread = CliError {
            sapi_code: Some("MED-1000".into()),
            message: "API error: Upload rejected: Invalid media content (MED-1000)".into(),
            ..CliError::default()
        };
        assert!(!explain(&unread).contains(".tmp"));
    }

    #[tokio::test]
    async fn movistar_clouds_upload_limit_says_a_smaller_file_may_go() {
        // MED-1048, which Movistar Cloud answers for a while after a lot of
        // uploading (CLI 2.4.1): not the file's fault, so not «trying again
        // won't help».
        let (failed, _) = cli::for_service(crate::service::Service::Movistar, async {
            upload("upload-med-1048-movistar.jsonl", 1).unwrap_err()
        })
        .await;
        assert!(!failed.retry);
        assert_eq!(
            first_line(&failed.message),
            "Movistar Cloud limita por ahora el tamaño de las subidas de esta cuenta (pasa \
             tras subir mucho): los archivos más pequeños pueden seguir subiendo; vuelve a \
             intentarlo con este más tarde."
        );
        // Or it stops reading the file, which the CLI gives up as stalled
        // and notes (2.4.1): a network error, retried.
        let stalled = CliError {
            code: "network".into(),
            message: "The upload stalled: nothing arrived or left for 120 s (the connection \
                      seems dead); run the command again to carry on (Movistar Cloud also \
                      stops reading an upload when it limits the size of this account's \
                      uploads, as it does for a while after a lot of uploading: a smaller \
                      file may still go up)"
                .into(),
            retryable: true,
            ..CliError::default()
        };
        let (failed, _) = cli::for_service(crate::service::Service::Movistar, async {
            Failed::of(&stalled)
        })
        .await;
        assert!(failed.retry);
        assert!(
            first_line(&failed.message)
                .starts_with("Movistar Cloud ha dejado de recibir el archivo a medias."),
            "{}",
            failed.message
        );
        assert!(failed.message.ends_with(&stalled.message));
        // The service's own name in what the app says, for both.
        let (tmp, _) = cli::for_service(crate::service::Service::Movistar, async {
            upload("upload-tmp.jsonl", 2).unwrap_err()
        })
        .await;
        assert!(
            tmp.message
                .starts_with("Movistar Cloud no acepta archivos cuyo nombre acaba en .tmp")
        );
    }

    #[test]
    fn says_when_the_parts_there_are_not_this_files() {
        let error = |message: &str| CliError {
            code: "conflict".into(),
            message: message.into(),
            ..CliError::default()
        };
        let differs = "the parts of big.iso already in this folder don't match this file \
                       (big.iso.002 differs); delete them first";
        assert!(explain(&error(differs)).starts_with(
            "En esta carpeta ya hay partes de big.iso que no son de este archivo (big.iso.002 es de otra versión)"
        ));
        let twice = "big.iso.001 is in this folder 2 times (IDs 11, 12), and not all of them \
                     match this file; move the ones that don't to the trash (`o2cloud rm <id>`)";
        let shown = explain(&error(twice));
        assert!(shown.starts_with(
            "big.iso.001 está 2 veces en esta carpeta (IDs 11, 12) y no todas son de este archivo"
        ));
        assert!(shown.ends_with(twice));
    }

    #[test]
    fn retries_what_may_pass() {
        // O2 didn't answer (504) and never listed it; a 503 once all of it
        // was sent, which the CLI looks for too since 2.3.2 (it may have
        // been stored), and didn't find; a dropped connection.
        for name in [
            "upload-unanswered-not-found.jsonl",
            "upload-503-not-found.jsonl",
            "upload-dropped.jsonl",
        ] {
            let failed = upload(name, 7).unwrap_err();
            assert!(failed.retry, "{name}: {}", failed.message);
        }
        // The CLI says it with `retryable`, not with its words.
        let error = |code: &str, status: Option<u16>, retryable: bool, message: &str| CliError {
            code: code.into(),
            message: message.into(),
            retryable,
            status,
            ..CliError::default()
        };
        assert!(worth_retrying(&error("server_error", Some(502), true, "x")));
        assert!(worth_retrying(&error("server_error", Some(429), true, "x")));
        assert!(worth_retrying(&error("network", None, true, "x")));
        // 408: O2's front gave up before taking it (an API error to the CLI).
        assert!(worth_retrying(&error(
            "api_error",
            Some(408),
            false,
            "API error: Upload failed (status 408 Request Timeout): <!DOCTYPE HTML PUBLIC"
        )));
        // Downloads the CLI found short, or with no link yet.
        assert!(worth_retrying(&error(
            "api_error",
            None,
            false,
            "API error: Download incomplete: got 1048576 of 2097152 bytes"
        )));
        assert!(worth_retrying(&error(
            "not_found",
            None,
            false,
            "Not found: Media 1544124548 has no download URL yet (the server may still be \
             processing it; try again in a moment)"
        )));
        // Not a refusal, a file not there, a local error, an ended session.
        assert!(!worth_retrying(&error("api_error", Some(400), false, "x")));
        assert!(!worth_retrying(&error("api_error", Some(404), false, "x")));
        assert!(!worth_retrying(&error(
            "not_found",
            None,
            false,
            "Not found: '999'"
        )));
        assert!(!worth_retrying(&error(
            "io",
            None,
            false,
            "No space left on device"
        )));
        assert!(!worth_retrying(&error(
            "session_expired",
            Some(401),
            false,
            "x"
        )));
        // The app's watchdog.
        assert!(Failed::plain(format!("{STALLED}: 15 min sin avanzar")).retry);
        assert!(!Failed::plain("No se pudo ejecutar /x".into()).retry);
    }

    #[test]
    fn an_ended_session_waits_for_a_login() {
        // Before the run knew its files (`start` with `files: null`, then
        // `end`), or with the upload answered 401 (a failed item).
        for name in [
            "upload-session-expired-before-start.jsonl",
            "upload-session-expired.jsonl",
        ] {
            assert_eq!(
                upload(name, 4).unwrap_err(),
                Failed::new(cli::SESSION_EXPIRED, false),
                "{name}"
            );
        }
    }

    #[test]
    fn a_cancelled_or_killed_run_is_not_an_upload() {
        // SIGTERM (the app quitting): `end` with `cancelled`, exit 130.
        let failed = upload("upload-cancelled.jsonl", 130).unwrap_err();
        assert_eq!(failed, Failed::new("Se ha cancelado.", false));
        // SIGKILL: no `end`, no exit code. Before the file's item, nothing
        // is known…
        let text = fixture("upload-one-progress.jsonl");
        let before_item: String = text
            .lines()
            .take_while(|line| !line.starts_with(r#"{"event":"item""#))
            .map(|line| format!("{line}\n"))
            .collect();
        let failed = read_upload(-1, &output_of(&before_item), None).unwrap_err();
        assert_eq!(
            failed,
            Failed::new("El CLI terminó con el código -1 sin decir por qué.", false)
        );
        // …after it, the item says it's done.
        let without_end: String = text
            .lines()
            .filter(|line| !line.starts_with(r#"{"event":"end""#))
            .map(|line| format!("{line}\n"))
            .collect();
        assert!(
            read_upload(-1, &output_of(&without_end), None)
                .unwrap()
                .id
                .is_some()
        );
        // With nothing on stdout, stderr says why.
        let out = cli::CliOutput {
            stdout: String::new(),
            stderr: "Error: Configuration error: bad config.toml\n".into(),
        };
        assert_eq!(
            read_upload(1, &out, None).unwrap_err().message,
            "Configuration error: bad config.toml"
        );
        // A CLI of another schema says which the app needs.
        let out =
            output_of(r#"{"event":"start","command":"upload","files":1,"bytes":4,"schema":1}"#);
        let failed = read_upload(0, &out, None).unwrap_err();
        assert!(failed.message.contains("esquema 1"), "{}", failed.message);
    }

    #[test]
    fn finds_its_file_among_several() {
        // Several files in one run come as each ends (b, c, a here): the
        // app's is found by `local`.
        let out = output_of(&fixture("upload-several-j4.jsonl"));
        let id = |local: &str| read_upload(0, &out, Some(Path::new(local))).unwrap().id;
        assert_eq!(id("/fixture/local/a.txt"), Some(111));
        assert_eq!(id("/fixture/local/b.txt"), Some(112));
        assert_eq!(id("/fixture/local/c.txt"), Some(113));
    }

    /// Feed `text`'s lines to a run's reader one by one, looking at it
    /// after each as `upload_attempt` does, `minutes` apart: what the row
    /// was told, and whether the watch ever broke.
    fn watch_run(text: &str, minutes: u64) -> (Vec<(u64, Option<String>)>, Option<String>) {
        watch_run_skipping(text, minutes, 0)
    }

    /// `watch_run` of a split upload whose parts already there hold
    /// `skipped` bytes.
    fn watch_run_skipping(
        text: &str,
        minutes: u64,
        skipped: u64,
    ) -> (Vec<(u64, Option<String>)>, Option<String>) {
        let watched = cli::Watched::default();
        let mut watch = UploadWatch::new(skipped);
        let mut shown = Vec::new();
        let mut sent = |bytes: u64, notice: Option<&str>| {
            shown.push((bytes, notice.map(str::to_string)));
        };
        for line in text.lines() {
            watched.read(line);
            watch.watchdog.last_move -= Duration::from_secs(minutes * 60);
            if let ControlFlow::Break(reason) = watch.look(&watched, &mut sent) {
                return (shown, Some(reason));
            }
        }
        (shown, None)
    }

    #[test]
    fn waiting_for_o2_before_the_upload_is_not_a_stall() {
        // An overwrite (2.2.0) waits for O2 to validate the old copy before
        // sending the new one: `retry` × 8, a `waiting`, another retry. Then
        // the file goes up (the progress of a run of a bigger file, here),
        // each look 14 minutes after the last: never stalled, and what is
        // sent shows as it goes, not as all sent.
        let text = fixture("upload-overwrite-validating.jsonl");
        let (waits, end): (Vec<&str>, Vec<&str>) = text.lines().partition(|line| {
            !line.starts_with(r#"{"event":"item""#) && !line.starts_with(r#"{"event":"end""#)
        });
        let progress = fixture("upload-one-progress.jsonl");
        let sending: Vec<&str> = progress
            .lines()
            .filter(|line| line.starts_with(r#"{"event":"progress""#))
            .collect();
        let run = [waits, sending.clone(), end].concat().join("\n");
        let (shown, stalled) = watch_run(&run, 14);
        assert_eq!(stalled, None);
        assert!(shown.iter().any(|(bytes, notice)| *bytes == 0
            && notice.as_deref() == Some("O2 está comprobando una copia reciente; esperando…")));
        let sent: Vec<u64> = shown
            .iter()
            .filter(|(_, notice)| notice.is_none())
            .map(|(bytes, _)| *bytes)
            .collect();
        assert_eq!(sent.len(), sending.len());
        // Up as it goes; within a step of the end, the whole size (see
        // `all_sent`), told again by the last progress.
        assert!(
            sent.windows(2)
                .all(|w| w[0] < w[1] || w == [600_000, 600_000]),
            "{sent:?}"
        );
        assert!(*sent.last().unwrap() <= 600_000);
    }

    /// What the row was told of the bytes sent (no notices).
    fn told_sent(shown: &[(u64, Option<String>)]) -> Vec<u64> {
        shown
            .iter()
            .filter(|(_, notice)| notice.is_none())
            .map(|(bytes, _)| *bytes)
            .collect()
    }

    #[test]
    fn tells_all_was_sent_though_the_last_progress_stops_short() {
        // CLI 2.2.0 tells its progress at most every 250 ms and not at the
        // end: this 600 KB upload's last says 589,824 bytes.
        let text = fixture("upload-one-progress.jsonl");
        let progress: Vec<u64> = text
            .lines()
            .filter_map(cli::progress_bytes_for_tests)
            .collect();
        assert_eq!(progress, [131_072, 262_144, 393_216, 524_288, 589_824]);
        // Within a step of the end (131,072 then 65,536 here), the row is
        // told the whole size, so it says O2 is processing it; not before.
        let sent = told_sent(&watch_run(&text, 0).0);
        assert_eq!(sent, [131_072, 262_144, 393_216, 600_000, 600_000]);
        assert!(!all_sent(393_216, 131_072, 600_000, 0));
        assert!(all_sent(589_824, 65_536, 600_000, 0));
        // No progress yet, or nothing to send: not sent.
        assert!(!all_sent(0, 0, 600_000, 0));
        assert!(!all_sent(100, 100, 1_000, 1_000));
        // A piece sent again after a busy answer goes back (step 0): only
        // all of it is all sent.
        assert!(!all_sent(599_999, 0, 600_000, 0));
        assert!(all_sent(600_000, 0, 600_000, 0));
    }

    #[test]
    fn a_resumed_split_is_all_sent_without_the_parts_already_there() {
        // `upload-parts-resume.jsonl`: big.bin, 2,500 bytes in parts of
        // 1,000, with its first part in the folder: parts 2 and 3 go up.
        let (_, pieces) = cli_split_layout_with("big.bin", 2_500, 1_000).unwrap();
        let existing = existing_files(&[file(201, "big.bin.001", 1_000)]);
        let skipped = parts_already_there(&existing, &pieces);
        assert_eq!(skipped, 1_000);
        assert_eq!(parts_already_there(&ExistingFiles::new(), &pieces), 0);
        // Its progress (none in the fixture: the CLI's mock O2 answers in
        // less than 250 ms) counts only what is sent, so it stops short of
        // 1,500, never near the size: as a slower link would tell it.
        let text = fixture("upload-parts-resume.jsonl");
        let (start, rest) = text.split_once('\n').unwrap();
        let progress: Vec<String> = (1..=14)
            .map(|step| {
                format!(
                    r#"{{"event":"progress","local":"/fixture/local/big.bin","bytes":{},"size":2500}}"#,
                    step * 100
                )
            })
            .collect();
        let run = [start, &progress.join("\n"), rest].join("\n");
        let sent = told_sent(&watch_run_skipping(&run, 0, skipped).0);
        assert_eq!(sent.last(), Some(&2_500));
        assert_eq!(sent.iter().filter(|&&bytes| bytes == 2_500).count(), 1);
        // Counting the part there as still to send, it never would be.
        assert!(told_sent(&watch_run(&run, 0).0).iter().all(|&b| b < 2_500));
    }

    #[test]
    fn a_run_that_says_nothing_stalls() {
        // Unanswered: the CLI looks for the file for 2 minutes, saying
        // nothing: the limit grows with its patience, and the wait is told.
        let text = fixture("upload-unanswered-found.jsonl");
        let (shown, stalled) = watch_run(&text, 14);
        assert_eq!(stalled, None);
        assert!(shown.iter().any(|(_, notice)| {
            notice
                .as_deref()
                .is_some_and(|n| n.starts_with("O2 no ha contestado al recibirlo"))
        }));
        // A 503 once all was sent is looked for the same way (CLI 2.3.2):
        // noted as unanswered, so that a failed run waits longer to retry.
        let watched = cli::Watched::default();
        let mut watch = UploadWatch::new(0);
        for line in fixture("upload-503-not-found.jsonl").lines() {
            watched.read(line);
            let _ = watch.look(&watched, &mut |_, _| {});
        }
        assert_eq!(watch.unanswered, Some(Duration::from_secs(120)));
        // Nothing at all for longer than the limit: stopped, to try again.
        let watched = cli::Watched::default();
        let mut watch = UploadWatch::new(0);
        watched.read(r#"{"event":"start","schema":2,"command":"upload","run":"00000000","files":1,"bytes":5}"#);
        assert_eq!(
            watch.look(&watched, &mut |_, _| {}),
            ControlFlow::Continue(())
        );
        watch.watchdog.last_move -= WAITING_LIMIT;
        let ControlFlow::Break(reason) = watch.look(&watched, &mut |_, _| {}) else {
            panic!("nothing moved for the limit");
        };
        assert!(Failed::plain(reason).retry);
    }

    #[test]
    fn builds_upload_arguments() {
        let p = Path::new("/tmp/a.txt");
        // Ask is the CLI's `fail`, said: a config.toml `on_conflict` of the
        // user's mustn't overwrite or skip it. The folder by its typed ID
        // (CLI 2.5.0): one gone is not found, not one named like its number.
        assert_eq!(
            upload_args(p, Some(5), OnConflict::Ask),
            [
                "upload",
                "/tmp/a.txt",
                "--json-lines",
                "--on-conflict",
                "fail",
                "--folder",
                "folder:5"
            ]
        );
        assert_eq!(
            upload_args(p, None, OnConflict::Overwrite),
            [
                "upload",
                "/tmp/a.txt",
                "--json-lines",
                "--on-conflict",
                "overwrite"
            ]
        );
        assert!(upload_args(p, None, OnConflict::Skip).contains(&"skip".to_string()));
        let args = upload_args(p, Some(5), OnConflict::Duplicate);
        let at = args.iter().position(|a| a == "--on-conflict").unwrap();
        assert_eq!(args[at + 1], "duplicate");
    }

    /// A `--json-lines` fixture as `--json` writes the same run: one
    /// object, with its `start`'s header, its items and its `end`.
    fn envelope_of_lines(name: &str) -> String {
        let mut envelope = serde_json::Map::new();
        let mut items = Vec::new();
        for line in fixture(name).lines() {
            let mut event: serde_json::Value = serde_json::from_str(line).unwrap();
            let kind = event["event"].as_str().unwrap_or_default().to_string();
            event.as_object_mut().unwrap().remove("event");
            match kind.as_str() {
                "start" => {
                    for key in ["schema", "command", "run", "dry_run"] {
                        if let Some(value) = event.get(key) {
                            envelope.insert(key.into(), value.clone());
                        }
                    }
                }
                "item" => items.push(event),
                "end" => {
                    envelope.insert("summary".into(), event["summary"].clone());
                    if let Some(error) = event.get("error") {
                        envelope.insert("error".into(), error.clone());
                    }
                }
                _ => {}
            }
        }
        envelope.insert("items".into(), items.into());
        serde_json::Value::Object(envelope).to_string()
    }

    fn exit(code: i32, stdout: String) -> cli::CliExit {
        cli::CliExit {
            code,
            output: cli::CliOutput {
                stdout,
                stderr: String::new(),
            },
        }
    }

    #[test]
    fn names_a_file_in_parts_by_its_folders_typed_id() {
        // In the folder of its ID, whatever that folder's path is now.
        assert_eq!(
            split_target(Some(2), Some("/Fotos"), "big.bin"),
            "folder:2/big.bin"
        );
        // Without it, by its folder's path from the root.
        assert_eq!(split_target(None, Some("Fotos"), "big.bin"), "/Fotos/big.bin");
        assert_eq!(split_target(None, Some(" "), "big.bin"), "big.bin");
        // A name like a typed ID is never taken for that ID.
        assert_eq!(split_target(None, None, "file:12"), "/file:12");
        // CLI 2.5.0 joins a file's parts named that way, as it does by path
        // (`download folder:2/big.bin`); a file by its typed ID is that
        // file (`download file:10`).
        let joined: Envelope<Item, serde_json::Value> =
            cli_schema::parse_envelope(&fixture("download-parts-folder-id.json")).unwrap();
        assert_eq!(joined.items[0].ids, [201, 202, 203]);
        assert_eq!(joined.items[0].size, Some(2500));
        let one: Envelope<Item, serde_json::Value> =
            cli_schema::parse_envelope(&fixture("download-file-id.json")).unwrap();
        assert_eq!(one.items[0].id(), Some(10));
    }

    #[test]
    fn reads_why_a_download_failed() {
        // The file by its typed ID (CLI 2.5.0), as `download_file` gives it.
        assert_eq!(
            download_args(&crate::target::file(10), Path::new("/d/a.txt")),
            ["download", "file:10", "-o", "/d/a.txt", "--json"]
        );
        // As `--json` writes it (the `.json` fixture of a download that
        // worked is the same object).
        let worked = envelope_of_lines("download.jsonl");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&worked).unwrap(),
            serde_json::from_str::<serde_json::Value>(&fixture("download.json")).unwrap()
        );
        let failed = download_failure(&exit(3, envelope_of_lines("download-not-found.jsonl")));
        assert_eq!(
            failed,
            Failed::new(
                "Not found: '999'. Use a numeric ID, a folder path, or a file path.",
                false
            )
        );
        let failed = download_failure(&exit(5, envelope_of_lines("download-exists.jsonl")));
        assert!(!failed.retry);
        assert!(failed.message.starts_with("Refusing to overwrite"));
        // SIGTERM (the app quitting): `cancelled`, exit 130.
        assert_eq!(
            download_failure(&exit(130, envelope_of_lines("download-cancelled.jsonl"))),
            Failed::new("Se ha cancelado.", false)
        );
        // An ended session, as any command says it.
        let expired = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/cli2/error-session-expired.json"),
        )
        .unwrap();
        assert_eq!(
            download_failure(&exit(4, expired)),
            Failed::new(cli::SESSION_EXPIRED, false)
        );
        // Killed: nothing on stdout.
        let failed = download_failure(&exit(-1, String::new()));
        assert!(
            failed.message.contains("-1") && !failed.retry,
            "{}",
            failed.message
        );
    }

    #[test]
    fn reads_a_folders_files() {
        // `ls --json <id>` (CLI 2.2.0): the folder's files, each part of a
        // file in parts on its own; not its subfolders.
        let listing: Envelope<Item> = cli_schema::parse_envelope(
            &std::fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli2/ls-folder.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let files: Vec<RemoteFile> = listing.items.into_iter().filter_map(remote_file).collect();
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "a.jpg",
                "vacaciones.mov.001",
                "vacaciones.mov.002",
                "video.mp4"
            ]
        );
        assert_eq!((files[0].id, files[0].size), (101, Some(2457600)));
        assert_eq!(files[0].added.as_deref(), Some("2024-08-02T18:45:10Z"));
        // The parts make one file, as the folder view shows it.
        let (logical, _) = group_logical_files(files);
        let movie = logical.iter().find(|f| f.name == "vacaciones.mov").unwrap();
        assert!(movie.cli_split);
        assert_eq!(movie.parts.len(), 2);
    }

    /// CLI 1.8.1's wait for an upload O2 didn't answer, against a real
    /// account: a debug build of the CLI takes the first upload as
    /// unanswered (`O2CLOUD_FAKE_UNANSWERED=1`, as a `504` once it was
    /// sent), then finds it in the folder. The app reads its `waiting` event
    /// and the upload as done. Run with `O2CLOUD_LIVE_DEBUG_CLI=<debug build
    /// of o2cloud 2.2.0+> cargo test live_unanswered -- --ignored
    /// --nocapture`. It works in `/o2app-live-unanswered`, deleted for good
    /// at the end.
    #[test]
    #[ignore]
    fn live_unanswered() {
        let Ok(cli) = std::env::var("O2CLOUD_LIVE_DEBUG_CLI") else {
            panic!("set O2CLOUD_LIVE_DEBUG_CLI to a debug build of o2cloud");
        };
        let run = |args: &[String], env: &[(&str, &str)]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .envs(env.iter().copied())
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                cli::CliOutput {
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                },
            )
        };
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let (code, out) = run(
            &s(&["mkdir", "-p", "/o2app-live-unanswered", "--json"]),
            &[],
        );
        assert_eq!(code, 0, "{}", out.stderr);
        let folder_id = live_created_folder(&out.stdout);
        let dir = std::env::temp_dir().join(format!("o2app-unanswered-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sin-respuesta.txt");
        std::fs::write(&file, b"O2 no contesta").unwrap();

        let started = Instant::now();
        let (code, out) = run(
            &upload_args(&file, Some(folder_id), OnConflict::Ask),
            &[("O2CLOUD_FAKE_UNANSWERED", "1")],
        );
        let waits: Vec<cli::Waiting> = out.stdout.lines().filter_map(cli::waiting_event).collect();
        println!("waits: {waits:?}, in {:?}", started.elapsed());
        let result = upload_result(code, &out);

        // To the trash, and out of it.
        let _ = run(&s(&["rm", "-r", "-y", "/o2app-live-unanswered"]), &[]);
        let target = format!("folder:{folder_id}");
        for _ in 0..10 {
            std::thread::sleep(Duration::from_secs(3));
            if run(&s(&["trash", "rm", &target, "-y", "--json"]), &[]).0 != 3 {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&dir);

        // A small file: 2 min, plus 4 per GB.
        assert!(
            matches!(waits.as_slice(), [cli::Waiting::Unanswered { patience }]
                if patience.as_secs() >= 120 && patience.as_secs() < 130),
            "{waits:?}\n{}",
            out.stdout
        );
        let up = result.expect("found in the folder after the wait");
        assert!(up.id.is_some() && up.reason.is_none(), "{up:?}");
    }

    /// The folder `mkdir -p … --json` (schema 2) made or found: its last
    /// item (one per folder of the path).
    fn live_created_folder(stdout: &str) -> u64 {
        let created: Envelope<Item> = cli_schema::parse_envelope(stdout).unwrap();
        created.items.last().and_then(Item::id).expect("a folder")
    }

    /// The real CLI against a real account, with the app's own arguments
    /// and parsing. Run with `O2CLOUD_LIVE_CLI=<path to o2cloud 2.2.0+>
    /// cargo test live_cli -- --ignored --nocapture`. It works in a folder
    /// `/o2app-live-test` it creates and deletes.
    #[test]
    #[ignore]
    fn live_cli() {
        let Ok(cli) = std::env::var("O2CLOUD_LIVE_CLI") else {
            panic!("set O2CLOUD_LIVE_CLI to the o2cloud binary");
        };
        let run = |args: &[String], env: &[(&str, &str)]| {
            let out = crate::cli::command(&cli)
                .args(args)
                .envs(env.iter().copied())
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            (
                out.status.code().unwrap_or(-1),
                cli::CliOutput {
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                },
            )
        };
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let (code, out) = run(&s(&["mkdir", "-p", "/o2app-live-test", "--json"]), &[]);
        assert_eq!(code, 0, "{}", out.stderr);
        let folder = Some(live_created_folder(&out.stdout));
        let dir = std::env::temp_dir().join(format!("o2app-live-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        let wait = || std::thread::sleep(Duration::from_secs(15));

        // A new file: uploaded, with the CLI's SHA-256 of what it sent.
        std::fs::write(&file, b"hola").unwrap();
        let (code, out) = run(&upload_args(&file, folder, OnConflict::Ask), &[]);
        let up = upload_result(code, &out).unwrap();
        println!("uploaded: {:?}", up);
        assert_eq!(
            up.sha256.as_deref(),
            Some(hex::encode(Sha256::digest(b"hola")).as_str())
        );
        let first_id = up.id.unwrap();
        wait();

        // The same again: skipped, with the cloud's ID.
        let (code, out) = run(&upload_args(&file, folder, OnConflict::Ask), &[]);
        let up = upload_result(code, &out).unwrap();
        println!("again: {:?}", up);
        assert_eq!((up.reason, up.id), (Some(Reason::Same), Some(first_id)));

        // Another size: a conflict for the user, then overwritten.
        std::fs::write(&file, b"hola, otra version").unwrap();
        let (code, out) = run(&upload_args(&file, folder, OnConflict::Ask), &[]);
        assert_eq!(code, 5);
        let conflict = conflict_of(&upload_result(code, &out).unwrap_err()).unwrap();
        println!("conflict: {}", conflict_message(&conflict));
        assert_eq!(conflict.cloud.size, 4);
        let (code, out) = run(&upload_args(&file, folder, OnConflict::Overwrite), &[]);
        let up = upload_result(code, &out).unwrap();
        println!("overwritten: {:?}", up);
        assert!(up.id.is_some_and(|id| id != first_id));

        // A file in parts (100 B parts for the test): resuming against
        // another version's parts is an error, not their IDs.
        let big = dir.join("big.bin");
        std::fs::write(&big, vec![1u8; 250]).unwrap();
        let parts = [("O2CLOUD_PART_SIZE", "100")];
        let (code, out) = run(&upload_args(&big, folder, OnConflict::Skip), &parts);
        let up = upload_result(code, &out).unwrap();
        println!("in parts: {:?}", up);
        assert_eq!(up.parts.len(), 3);
        wait();
        std::fs::write(&big, vec![2u8; 260]).unwrap();
        let (code, out) = run(&upload_args(&big, folder, OnConflict::Skip), &parts);
        let err = upload_result(code, &out).unwrap_err();
        println!("other version's parts: {err}");
        assert!(err.contains("partes de"), "{err}");

        // Progress events, from a bigger file.
        let large = dir.join("large.bin");
        std::fs::write(&large, vec![3u8; 40 * 1024 * 1024]).unwrap();
        let (code, out) = run(&upload_args(&large, folder, OnConflict::Ask), &[]);
        assert_eq!(code, 0, "{}", out.stderr);
        let progress: Vec<u64> = out
            .stdout
            .lines()
            .filter_map(cli::progress_bytes_for_tests)
            .collect();
        println!("progress events: {}", progress.len());
        assert!(!progress.is_empty(), "no progress events");
        assert!(*progress.last().unwrap() <= 40 * 1024 * 1024);

        let _ = run(&s(&["rm", "-r", "-y", "/o2app-live-test"]), &[]);
        // Out of the trash too: it counts toward the folder limit. O2 may
        // take some seconds to list it there (until then, exit 3).
        if let Some(folder) = folder {
            let target = format!("folder:{folder}");
            for _ in 0..10 {
                std::thread::sleep(Duration::from_secs(3));
                if run(&s(&["trash", "rm", &target, "-y", "--json"]), &[]).0 != 3 {
                    break;
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn file(id: u64, name: &str, size: u64) -> RemoteFile {
        RemoteFile {
            id,
            name: name.to_string(),
            size: Some(size),
            date: None,
            added: None,
            path: None,
        }
    }

    fn file_at(id: u64, name: &str, size: u64, path: &str) -> RemoteFile {
        RemoteFile {
            path: Some(path.to_string()),
            ..file(id, name, size)
        }
    }

    #[test]
    fn large_files_skip_the_preflight_hash_unless_a_same_size_file_exists() {
        assert!(should_hash_before_upload(0, false));
        assert!(should_hash_before_upload(PREFLIGHT_HASH_MAX_BYTES, false));
        assert!(!should_hash_before_upload(
            PREFLIGHT_HASH_MAX_BYTES + 1,
            false
        ));
        assert!(should_hash_before_upload(
            PREFLIGHT_HASH_MAX_BYTES + 1,
            true
        ));
    }

    #[test]
    fn records_the_hash_of_what_the_cli_sent() {
        // The file changed after it was queued: the CLI's hash is of what
        // is in O2 now, the one from the queue of what it was.
        assert_eq!(
            sent_sha256(Some("queued"), Some("sent".into())).as_deref(),
            Some("sent")
        );
        assert_eq!(sent_sha256(None, Some("sent".into())).as_deref(), Some("sent"));
        // The CLI said none (the file was there already): the known one.
        assert_eq!(sent_sha256(Some("queued"), None).as_deref(), Some("queued"));
        // Neither: the file is read once more.
        assert_eq!(sent_sha256(None, None), None);
    }

    #[tokio::test]
    async fn hashing_reports_the_bytes_read() {
        let path = std::env::temp_dir().join(format!("o2-hash-progress-{}", std::process::id()));
        let data = vec![7u8; 3 * 1024 * 1024 + 123];
        std::fs::write(&path, &data).unwrap();

        let mut seen = Vec::new();
        let hash = sha256_file_with_progress(&path, |done| seen.push(done))
            .await
            .unwrap();

        assert_eq!(seen.last().copied(), Some(data.len() as u64));
        assert!(seen.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(hash, sha256_file(&path).await.unwrap());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn cli_split_layout_matches_the_cli_parts() {
        let (part, pieces) = cli_split_layout_with("movie.mkv", 25_000, 10_000).unwrap();
        assert_eq!(part, 10_000);
        assert_eq!(
            pieces,
            vec![
                ("movie.mkv.001".into(), 0, 10_000),
                ("movie.mkv.002".into(), 10_000, 10_000),
                ("movie.mkv.003".into(), 20_000, 5_000),
            ]
        );

        // An exact multiple shrinks the part by one, so the last part is
        // always smaller (the CLI uses this to detect a missing tail).
        let (part, pieces) = cli_split_layout_with("movie.mkv", 30_000, 10_000).unwrap();
        assert_eq!(part, 9_999);
        assert_eq!(pieces.len(), 4);
        assert_eq!(pieces.last().unwrap().2, 3);

        let (part, pieces) = cli_split_layout("movie.mkv", CLI_PART_SIZE + 1).unwrap();
        assert_eq!(part, CLI_PART_SIZE);
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1].2, 1);

        assert!(cli_split_layout_with("x", 2_001, 2).is_err());
    }

    #[test]
    fn goes_whole_up_to_4_gib_and_in_parts_above() {
        let none = ExistingFiles::new();
        assert_eq!(CLI_MAX_WHOLE_SIZE, 4_294_967_296);
        for size in [0, CLI_PART_SIZE, CLI_PART_SIZE + 1, CLI_MAX_WHOLE_SIZE] {
            assert!(!goes_in_parts(&none, "copia.tar.000", size), "{size}");
        }
        assert!(goes_in_parts(&none, "copia.tar.000", CLI_MAX_WHOLE_SIZE + 1));
        // Over the limit, the parts are as they were: 4000 MiB and the rest.
        let (part, pieces) = cli_split_layout("movie.mkv", CLI_MAX_WHOLE_SIZE + 1).unwrap();
        assert_eq!(part, CLI_PART_SIZE);
        let sizes: Vec<u64> = pieces.iter().map(|(_, _, len)| *len).collect();
        assert_eq!(sizes, [CLI_PART_SIZE, 96 * 1024 * 1024 + 1]);
        // Whatever the folder has of it.
        let whole = existing_files(&[file(1, "movie.mkv", CLI_MAX_WHOLE_SIZE + 1)]);
        assert!(goes_in_parts(&whole, "movie.mkv", CLI_MAX_WHOLE_SIZE + 1));
    }

    #[test]
    fn goes_on_from_the_parts_an_older_cli_left_of_a_file_up_to_4_gib() {
        let size = CLI_PART_SIZE + 1000;
        let first = |size| file(1, "movie.mkv.001", size);
        // All its parts, or the first only (an upload cut short).
        let all = existing_files(&[first(CLI_PART_SIZE), file(2, "movie.mkv.002", 1000)]);
        assert!(goes_in_parts(&all, "movie.mkv", size));
        let cut = existing_files(&[first(CLI_PART_SIZE)]);
        assert!(goes_in_parts(&cut, "movie.mkv", size));
        assert!(goes_in_parts(&cut, "movie.mkv", CLI_MAX_WHOLE_SIZE));
        // Not another file's, nor a file that never went in parts.
        assert!(!goes_in_parts(&cut, "other.mkv", size));
        assert!(!goes_in_parts(&cut, "movie.mkv", CLI_PART_SIZE));
        // The whole copy wins, whatever its size.
        let both = existing_files(&[first(CLI_PART_SIZE), file(2, "movie.mkv", 10)]);
        assert!(!goes_in_parts(&both, "movie.mkv", size));
        // Someone's own `.001`: another size than the CLI's parts.
        for own in [100, CLI_PART_SIZE - CLI_PART_SHRINK_MAX - 1, CLI_MAX_WHOLE_SIZE] {
            let own = existing_files(&[first(own)]);
            assert!(!goes_in_parts(&own, "movie.mkv", size));
        }
        // The app's manifest: not sent whole next to it.
        let manifest = existing_files(&[file(3, "movie.mkv.o2split.json", 200)]);
        assert!(goes_in_parts(&manifest, "movie.mkv", size));
        // The name with its accents as the disk has them, O2's composed.
        let cloud = existing_files(&[file(1, "canci\u{f3}n.mkv.001", CLI_PART_SIZE)]);
        assert!(goes_in_parts(&cloud, "cancio\u{301}n.mkv", size));
    }

    #[tokio::test]
    async fn hashes_the_whole_file_and_each_cli_part_in_one_pass() {
        let path = std::env::temp_dir().join(format!("o2-split-hash-{}", std::process::id()));
        let data = vec![9u8; 25_000];
        std::fs::write(&path, &data).unwrap();
        let (_, pieces) = cli_split_layout_with("movie.mkv", data.len() as u64, 10_000).unwrap();

        let mut seen = Vec::new();
        let (whole, parts) = sha256_split_file(&path, &pieces, |done| seen.push(done))
            .await
            .unwrap();

        assert_eq!(parts.len(), 3);
        assert_eq!(whole, hex::encode(Sha256::digest(&data)));
        assert_eq!(parts[0], hex::encode(Sha256::digest(&data[..10_000])));
        assert_eq!(parts[1], hex::encode(Sha256::digest(&data[10_000..20_000])));
        assert_eq!(parts[2], hex::encode(Sha256::digest(&data[20_000..])));
        assert_eq!(seen.last().copied(), Some(data.len() as u64));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn logical_file_keys_cover_completed_chunks_but_not_incomplete_ones() {
        let existing = logical_files_existing(&[
            file(1, "movie.mkv.o2part.001", 100),
            file(2, "movie.mkv.o2part.002", 50),
            file(3, "movie.mkv.o2manifest.json", 200),
            file(4, "broken.mkv.o2part.001", 10),
            file(5, "notes.txt", 10),
        ]);
        assert_eq!(existing.get("movie.mkv"), Some(&vec![150]));
        assert_eq!(existing.get("notes.txt"), Some(&vec![10]));
        assert!(!existing.contains_key("broken.mkv"));
    }

    #[test]
    fn groups_chunks_and_manifest_into_one_logical_file() {
        let files = vec![
            file(1, "movie.mkv.o2part.001", 100),
            file(2, "movie.mkv.o2part.002", 50),
            file(3, "movie.mkv.o2manifest.json", 200),
            file(4, "notes.txt", 10),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert!(warnings.is_empty());
        assert_eq!(logical.len(), 2);

        let movie = logical.iter().find(|f| f.name == "movie.mkv").unwrap();
        assert!(movie.chunked);
        assert_eq!(movie.size, 150);
        assert_eq!(movie.manifest_id, Some(3));
        assert_eq!(movie.parts.len(), 2);
        assert!(!movie.incomplete);

        let notes = logical.iter().find(|f| f.name == "notes.txt").unwrap();
        assert!(!notes.chunked);
        assert_eq!(notes.normal_id, Some(4));
    }

    #[test]
    fn marks_chunks_without_manifest_as_incomplete() {
        let files = vec![file(1, "movie.mkv.o2part.001", 100)];
        let (logical, warnings) = group_logical_files(files);
        assert_eq!(warnings.len(), 1);
        assert_eq!(logical.len(), 1);
        assert!(logical[0].chunked);
        assert!(!logical[0].cli_split);
        assert!(logical[0].incomplete);
        assert_eq!(logical[0].manifest_id, None);
    }

    #[test]
    fn groups_cli_split_parts_with_their_manifest() {
        let files = vec![
            file(1, "movie.mkv.001", 100),
            file(2, "movie.mkv.002", 50),
            file(3, "movie.mkv.o2split.json", 200),
            file(4, "notes.txt", 10),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert!(warnings.is_empty());
        assert_eq!(logical.len(), 2);

        let movie = logical.iter().find(|f| f.name == "movie.mkv").unwrap();
        assert!(movie.chunked);
        assert!(movie.cli_split);
        assert_eq!(movie.size, 150);
        assert_eq!(movie.manifest_id, Some(3));
        assert_eq!(movie.parts.len(), 2);
        assert!(!movie.incomplete);

        let notes = logical.iter().find(|f| f.name == "notes.txt").unwrap();
        assert!(!notes.chunked);
        assert!(!notes.cli_split);
    }

    #[test]
    fn reads_added_from_a_listing_and_accepts_an_older_one_without_it() {
        let file: RemoteFile = serde_json::from_str(
            r#"{"id":1,"name":"a.jpg","size":10,"date":null,"added":"2026-12-01T10:00:00Z"}"#,
        )
        .unwrap();
        assert_eq!(file.added.as_deref(), Some("2026-12-01T10:00:00Z"));
        let older: RemoteFile =
            serde_json::from_str(r#"{"id":2,"name":"b.jpg","size":10,"date":null}"#).unwrap();
        assert_eq!(older.added, None);
    }

    #[test]
    fn keeps_when_each_file_was_added() {
        let mut first = file(1, "movie.mkv.001", CLI_PART_SIZE);
        first.added = Some("2026-12-01T10:00:00Z".into());
        let mut second = file(2, "movie.mkv.002", 100);
        second.added = Some("2026-12-01T10:05:00Z".into());
        let (logical, _) = group_logical_files(vec![first, second]);
        assert_eq!(logical[0].added.as_deref(), Some("2026-12-01T10:00:00Z"));

        let mut notes = file(3, "notes.txt", 10);
        notes.added = Some("2026-12-02T10:00:00Z".into());
        let (logical, _) = group_logical_files(vec![notes]);
        assert_eq!(logical[0].added.as_deref(), Some("2026-12-02T10:00:00Z"));
    }

    #[test]
    fn groups_large_cli_parts_without_a_manifest() {
        let files = vec![
            file(1, "movie.mkv.001", CLI_PART_SIZE),
            file(2, "movie.mkv.002", 100),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert_eq!(warnings.len(), 1);
        assert_eq!(logical.len(), 1);
        assert!(logical[0].cli_split);
        assert_eq!(logical[0].manifest_id, None);
        assert!(!logical[0].incomplete);
    }

    #[test]
    fn does_not_group_someones_own_4_gib_volumes() {
        // `split -b 4G -d -a 3`: whole files since CLI 2.7.1. Grouped, they
        // hid `.000` left out of the file they seemed to make.
        let volumes = |size| {
            vec![
                file(1, "2018.tar.gpg.000", size),
                file(2, "2018.tar.gpg.001", size),
                file(3, "2018.tar.gpg.002", size),
                file(4, "2018.tar.gpg.003", 1000),
            ]
        };
        // And 7-Zip's «4092M», bigger than the CLI's parts too.
        for size in [CLI_MAX_WHOLE_SIZE, 4092 * 1024 * 1024] {
            let (logical, warnings) = group_logical_files(volumes(size));
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(logical.len(), 4);
            assert!(logical.iter().all(|file| !file.cli_split));
        }
    }

    #[test]
    fn groups_the_cli_parts_made_some_bytes_smaller() {
        // A file that is an exact multiple of the part size.
        let (part, pieces) = cli_split_layout("movie.mkv", CLI_PART_SIZE * 2).unwrap();
        assert_eq!(part, CLI_PART_SIZE - 1);
        let files: Vec<RemoteFile> = pieces
            .iter()
            .zip(1..)
            .map(|((name, _, len), id)| file(id, name, *len))
            .collect();
        let (logical, _) = group_logical_files(files);
        assert_eq!(logical.len(), 1);
        assert!(logical[0].cli_split);
        assert_eq!(logical[0].size, CLI_PART_SIZE * 2);
        assert!(!is_cli_part_size(CLI_PART_SIZE - CLI_PART_SHRINK_MAX - 1));
        assert!(!is_cli_part_size(CLI_PART_SIZE + 1));
    }

    #[test]
    fn groups_old_and_cli_splits_side_by_side() {
        let files = vec![
            file(1, "old.mkv.o2part.001", 100),
            file(2, "old.mkv.o2part.002", 50),
            file(3, "old.mkv.o2manifest.json", 200),
            file(4, "new.mkv.001", 100),
            file(5, "new.mkv.002", 50),
            file(6, "new.mkv.o2split.json", 200),
            file(7, "notes.txt", 10),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert!(warnings.is_empty());
        assert_eq!(logical.len(), 3);

        let old = logical.iter().find(|file| file.name == "old.mkv").unwrap();
        assert!(old.chunked);
        assert!(!old.cli_split);
        let new = logical.iter().find(|file| file.name == "new.mkv").unwrap();
        assert!(new.chunked);
        assert!(new.cli_split);
    }

    #[test]
    fn does_not_group_small_numbered_files_without_a_manifest() {
        let files = vec![file(1, "photo.001", 100), file(2, "photo.002", 50)];
        let (logical, warnings) = group_logical_files(files);
        assert!(warnings.is_empty());
        assert_eq!(logical.len(), 2);
        assert!(logical.iter().all(|file| !file.cli_split));
    }

    #[test]
    fn does_not_group_cli_parts_when_the_base_file_exists() {
        let files = vec![
            file(1, "movie.mkv", 10),
            file(2, "movie.mkv.001", CLI_PART_SIZE),
            file(3, "movie.mkv.002", 100),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert_eq!(warnings.len(), 1);
        assert_eq!(logical.len(), 3);
        assert!(logical.iter().all(|file| !file.cli_split));
    }

    #[test]
    fn does_not_group_cli_parts_across_folders() {
        let files = vec![
            file_at(1, "movie.001", CLI_PART_SIZE, "/A/movie.001"),
            file_at(2, "movie.002", 100, "/B/movie.002"),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert!(warnings.is_empty());
        assert_eq!(logical.len(), 2);
        assert!(logical.iter().all(|file| !file.cli_split));
    }

    #[test]
    fn does_not_group_old_parts_across_folders() {
        // A listing of the whole account: the same name in two folders.
        let files = vec![
            file_at(1, "movie.mkv.o2part.001", 100, "/A/movie.mkv.o2part.001"),
            file_at(2, "movie.mkv.o2part.002", 50, "/A/movie.mkv.o2part.002"),
            file_at(3, "movie.mkv.o2manifest.json", 200, "/A/movie.mkv.o2manifest.json"),
            file_at(4, "movie.mkv.o2part.001", 70, "/B/movie.mkv.o2part.001"),
            file_at(5, "movie.mkv.o2manifest.json", 200, "/B/movie.mkv.o2manifest.json"),
        ];
        let (logical, warnings) = group_logical_files(files);
        assert!(warnings.is_empty());
        // Each with its own parts and its own manifest.
        let mut seen: Vec<(u64, Option<u64>, Vec<u64>)> = logical
            .iter()
            .map(|file| {
                let parts = file.parts.iter().map(|part| part.id).collect();
                (file.size, file.manifest_id, parts)
            })
            .collect();
        seen.sort();
        assert_eq!(
            seen,
            [(70, Some(5), vec![4]), (150, Some(3), vec![1, 2])]
        );
        assert!(logical.iter().all(|file| file.name == "movie.mkv"));
    }

    #[test]
    fn recognises_a_cli_split_as_existing_for_photos_and_library() {
        let existing = logical_files_existing(&[
            file(1, "movie.mkv.001", 100),
            file(2, "movie.mkv.002", 50),
            file(3, "movie.mkv.o2split.json", 200),
        ]);
        assert_eq!(existing.get("movie.mkv"), Some(&vec![150]));
    }

    #[test]
    fn reads_cli_part_names_without_matching_the_app_format() {
        assert_eq!(
            cli_part_name("movie.mkv.001"),
            Some(("movie.mkv".into(), 1))
        );
        assert_eq!(
            cli_part_name("movie.mkv.999"),
            Some(("movie.mkv".into(), 999))
        );
        assert_eq!(cli_part_name("movie.mkv.o2part.001"), None);
        assert_eq!(cli_part_name("movie.mkv.0001"), None);
        assert_eq!(cli_part_name("movie.mkv.001.txt"), None);
        assert_eq!(cli_part_name("movie.mkv.000"), None);
    }

    #[test]
    fn joins_remote_folder_and_file_names() {
        assert_eq!(join_remote_path("/", "movie.mkv"), "/movie.mkv");
        assert_eq!(
            join_remote_path("/Vídeos", "movie.mkv"),
            "/Vídeos/movie.mkv"
        );
        assert_eq!(
            join_remote_path("/Vídeos/", "movie.mkv"),
            "/Vídeos/movie.mkv"
        );
        assert_eq!(join_remote_path("", "movie.mkv"), "/movie.mkv");
    }

    #[test]
    fn names_match_however_their_accents_are_encoded() {
        // «Mis imágenes» with the accent apart (a disk from macOS) and
        // together (as O2 had it from another upload).
        let nfd = "Mis ima\u{301}genes";
        let nfc = "Mis im\u{e1}genes";
        assert_ne!(nfd, nfc);
        assert_eq!(name_key(nfd), name_key(nfc));
        assert_eq!(name_key(nfd), nfc);
        let existing = existing_files(&[file(1, "canci\u{f3}n.mp3", 10)]);
        assert!(already_uploaded(&existing, "cancio\u{301}n.mp3", 10));
        assert!(!already_uploaded(&existing, "cancio\u{301}n.mp3", 11));
        let logical = logical_files_existing(&[file(2, "Ca\u{301}diz.jpg", 5)]);
        assert!(already_uploaded(&logical, "C\u{e1}diz.jpg", 5));
    }

    #[test]
    fn finds_the_ids_of_the_file_already_there() {
        let files = [
            file(1, "a.jpg", 10),
            file(2, "a.jpg", 20),
            file(3, "movie.mkv.o2part.001", 100),
            file(4, "movie.mkv.o2part.002", 50),
            file(5, "movie.mkv.o2manifest.json", 200),
            file(6, "broken.mkv.o2part.001", 10),
        ];
        assert_eq!(existing_ids(&files, "a.jpg", 10), [1]);
        assert!(existing_ids(&files, "a.jpg", 30).is_empty());
        assert_eq!(existing_ids(&files, "movie.mkv", 150), [3, 4, 5]);
        assert!(existing_ids(&files, "broken.mkv", 10).is_empty());
    }

    #[test]
    fn a_manifest_is_found_however_its_accents_are_encoded() {
        // The manifest of a file in parts, as O2 lists it, and the name a
        // disk from macOS gives the same file: there already, not sent
        // (and hashed) again.
        let existing = existing_files(&[file(1, "canci\u{f3}n.mkv.o2split.json", 200)]);
        assert!(has_name(&existing, "cancio\u{301}n.mkv.o2split.json"));
        assert!(has_name(&existing, "canci\u{f3}n.mkv.o2split.json"));
        assert!(!has_name(&existing, "cancio\u{301}n.mkv.o2manifest.json"));
    }

    #[test]
    fn parts_follow_their_file_when_it_is_renamed() {
        assert_eq!(
            renamed_part("old.mkv.o2part.003", "old.mkv", "new.mkv").as_deref(),
            Some("new.mkv.o2part.003")
        );
        assert_eq!(renamed_part("old.mkv.001", "old.mkv", "new").as_deref(), Some("new.001"));
        // Another file's part, or one that only starts the same.
        assert_eq!(renamed_part("other.mkv.001", "old.mkv", "new.mkv"), None);
        assert_eq!(renamed_part("old.mkv2.001", "old.mkv", "new.mkv"), None);
    }

    #[test]
    fn a_renamed_manifest_keeps_everything_but_the_names() {
        let raw = br#"{"format":"o2cloud-cli-split","version":1,"name":"old.mkv","size":30,"sha256":"aa","part_size":20,"parts":[{"name":"old.mkv.001","size":20,"sha256":"bb"},{"name":"old.mkv.002","size":10,"sha256":"cc"}],"created_at":null}"#;
        let renamed = renamed_manifest(raw, "new.mkv").unwrap();
        let manifest: serde_json::Value = serde_json::from_slice(&renamed).unwrap();
        assert_eq!(manifest["name"], "new.mkv");
        assert_eq!(manifest["parts"][0]["name"], "new.mkv.001");
        assert_eq!(manifest["parts"][1]["name"], "new.mkv.002");
        assert_eq!(manifest["size"], 30);
        assert_eq!(manifest["sha256"], "aa");
        assert_eq!(manifest["parts"][1]["sha256"], "cc");
        assert_eq!(manifest["part_size"], 20);
        // The app's own format too, and the result still reads as one.
        let raw = br#"{"format":"o2cloud-chunked","version":1,"name":"a.bin","size":3,"sha256":"aa","chunk_size":2,"parts":[{"name":"a.bin.o2part.001","size":2},{"name":"a.bin.o2part.002","size":1}]}"#;
        let renamed = renamed_manifest(raw, "b.bin").unwrap();
        let manifest: crate::types::ChunkManifest = serde_json::from_slice(&renamed).unwrap();
        assert_eq!(manifest.name, "b.bin");
        assert_eq!(manifest.parts[1].name, "b.bin.o2part.002");
        // A part that isn't the file's, or no name: nothing is made up.
        let odd = br#"{"name":"a.bin","parts":[{"name":"x.001","size":1}]}"#;
        assert!(renamed_manifest(odd, "b.bin").is_err());
        assert!(renamed_manifest(br#"{"parts":[]}"#, "b.bin").is_err());
        assert!(renamed_manifest(b"no", "b.bin").is_err());
    }

    #[test]
    fn names_match_without_the_characters_o2_drops() {
        // O2 lists `IMG_0001😀.jpg` as `IMG_0001.jpg`; the local name must
        // still find its copy, whole or in parts.
        let local = "IMG_0001\u{1F600}.jpg";
        assert_eq!(name_key(local), "IMG_0001.jpg");
        let existing = existing_files(&[
            file(1, "IMG_0001.jpg", 10),
            file(2, "IMG_0001.jpg.o2split.json", 5),
            file(3, "IMG_0001.jpg.001", 7),
        ]);
        assert!(already_uploaded(&existing, local, 10));
        // The size still has to agree.
        assert!(!already_uploaded(&existing, local, 11));
        assert!(existing.contains_key(&name_key(&format!("{local}.o2split.json"))));
        assert!(already_uploaded(&existing, &format!("{local}.001"), 7));
        // Non-BMP letters that are not emoji go too; BMP ones stay.
        assert_eq!(name_key("a\u{1D400}b\u{2764}.png"), "ab\u{2764}.png");
    }

    #[test]
    fn recognises_files_already_uploaded_by_name_and_size() {
        let existing = existing_files(&[
            file(1, "a.jpg", 10),
            file(2, "a.jpg", 20),
            RemoteFile {
                id: 3,
                name: "unknown-size.jpg".into(),
                size: None,
                date: None,
                added: None,
                path: None,
            },
        ]);
        assert!(already_uploaded(&existing, "a.jpg", 10));
        assert!(already_uploaded(&existing, "a.jpg", 20));
        assert!(!already_uploaded(&existing, "a.jpg", 30));
        assert!(!already_uploaded(&existing, "b.jpg", 10));
        assert!(!already_uploaded(&existing, "unknown-size.jpg", 0));
    }

    #[test]
    fn finds_parts_by_name_and_size() {
        let candidates = vec![
            PartRef {
                id: 1,
                name: "m.o2part.001".into(),
                size: 99,
            },
            PartRef {
                id: 2,
                name: "m.o2part.001".into(),
                size: 100,
            },
        ];
        let part = ManifestPart {
            name: "m.o2part.001".into(),
            size: 100,
            sha256: None,
        };
        assert_eq!(part_id(&candidates, &part), Some(2));
    }

    #[test]
    fn parts_take_the_original_modification_time() {
        let path = std::env::temp_dir().join(format!("o2-mtime-{}", std::process::id()));
        std::fs::write(&path, b"part").unwrap();
        let original = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_662_150_659);
        set_modified(&path, Some(original));
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            original
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn downloads_go_to_a_partial_file_next_to_the_destination() {
        assert_eq!(
            partial_path(Path::new("/tmp/x/movie.mkv")),
            PathBuf::from("/tmp/x/movie.mkv.o2download")
        );
    }

    #[test]
    fn a_job_id_is_one_plain_name() {
        // As the page and the backend make them, and as queue.json has
        // kept them since the queue is saved.
        assert!(plain_job_id("3f2b8c1e-9a4d-4e6f-8b1a-2c3d4e5f6a7b"));
        assert!(plain_job_id("t-1765432100000-k3j5x9abc"));
        assert!(plain_job_id(&uuid::Uuid::new_v4().to_string()));
        // Not what would name another folder under `transfers/`, or none.
        for id in [
            "", ".", "..", "../x", "a/b", "a\\b", "/tmp/x", "C:x", "a b", "a\0b", "ñ",
        ] {
            assert!(!plain_job_id(id), "{id:?}");
        }
        assert!(!plain_job_id(&"a".repeat(65)));
    }

    #[test]
    fn download_names_never_escape_the_destination_folder() {
        assert_eq!(download_file_name("../escape.txt"), ".._escape.txt");
        assert_eq!(download_file_name("a/b.txt"), "a_b.txt");
        assert_eq!(download_file_name(".."), "_");
        assert_eq!(download_file_name(""), "_");
    }

    #[test]
    fn a_download_into_a_folder_carries_its_whole_name() {
        let keeps = |dest: &str, name: &str| download_keeps_to_folder(Path::new(dest), name);
        // A plain name, as the page joined it (or made it safe for Windows).
        assert!(keeps("/d/Descargas/foto.jpg", "foto.jpg"));
        assert!(keeps("/d/Descargas/a_b.txt", "a:b.txt"));
        // One with a separator, made safe before the join.
        assert!(keeps("/d/Descargas/.._.._escape.txt", "../../escape.txt"));
        assert!(keeps("/d/Descargas/a_b.txt", "a/b.txt"));
        assert!(keeps("/d/Descargas/_", ".."));
        // Joined as it was (1.2.0's page on macOS and Linux): the path has
        // left the folder, with only the name's last part at its end.
        assert!(!keeps("/d/escape.txt", "../../escape.txt"));
        assert!(!keeps("/d/Descargas/a/b.txt", "a/b.txt"));
        assert!(!keeps("/d", ".."));
        assert!(!keeps("/d/Descargas", ""));
        assert!(!keeps("/etc/passwd", "/etc/passwd"));
    }

    #[test]
    fn a_download_already_in_its_folder_is_not_another_file() {
        let dir = std::env::temp_dir().join(format!("o2-there-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("carpeta")).unwrap();
        let dest = dir.join("a.bin");
        // Nothing there yet.
        assert!(!already_downloaded(&dest, Some(6)));
        // Put in place by a run that wasn't recorded: the file, whole.
        std::fs::write(&dest, b"123456").unwrap();
        assert!(already_downloaded(&dest, Some(6)));
        // Another file of that name, or no size to tell: «ya existe».
        assert!(!already_downloaded(&dest, Some(7)));
        assert!(!already_downloaded(&dest, Some(0)));
        assert!(!already_downloaded(&dest, None));
        // A folder of that name is never it.
        let folder = dir.join("carpeta");
        let size = std::fs::metadata(&folder).unwrap().len();
        assert!(!already_downloaded(&folder, Some(size)));

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_download_names_replace_reserved_characters_and_names() {
        assert_eq!(download_file_name("video: final?.mp4"), "video_ final_.mp4");
        assert_eq!(download_file_name("CON.txt"), "_CON.txt");
        assert_eq!(download_file_name("lpt9.tar.gz"), "_lpt9.tar.gz");
        assert_eq!(download_file_name("name. "), "name");

        let long = format!("{}.mp4", "a".repeat(300));
        let safe = download_file_name(&long);
        assert!(safe.encode_utf16().count() <= 180);
        assert!(safe.ends_with(".mp4"));
    }

    #[tokio::test]
    async fn move_into_place_replaces_an_existing_file() {
        let dir = std::env::temp_dir().join(format!("o2-move-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("file.bin");
        let partial = partial_path(&dest);
        std::fs::write(&dest, b"old").unwrap();
        std::fs::write(&partial, b"new").unwrap();

        move_into_place(&partial, &dest).await.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"new");
        assert!(!partial.exists());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn gives_up_after_the_last_retry() {
        let err = "HTTP request failed: connection reset";
        let network = Failed::new(err, true);
        let delays: Vec<_> = (0..7)
            .map(|retries| retry_delay(&network, retries))
            .collect();
        let minutes = |m: u64| Some(Duration::from_secs(m * 60));
        assert_eq!(
            delays,
            [
                minutes(1),
                minutes(2),
                minutes(4),
                minutes(8),
                minutes(15),
                minutes(15),
                None
            ]
        );
        // A 504 at the end of a big part is waited for too.
        let unanswered = upload("upload-unanswered-not-found.jsonl", 7).unwrap_err();
        assert!(retry_delay(&unanswered, 5).is_some());
        assert_eq!(
            retry_delay(&Failed::new("Not found: media 7", false), 0),
            None
        );
        // One the CLI waited for in vain waits at least 10 min: O2 may still
        // be storing it, and sent again it would go up twice.
        let unanswered = Failed::new(
            format!("{}\n{UNANSWERED_NOTE} 19 min.", unanswered.message),
            true,
        );
        assert_eq!(retry_delay(&unanswered, 0), minutes(10));
        assert_eq!(retry_delay(&unanswered, 4), minutes(15));
        assert_eq!(retry_delay(&unanswered, 6), None);
        assert_eq!(gave_up(err.into(), 0), err);
        assert_eq!(gave_up(err.into(), 3), format!("Ha fallado 4 veces: {err}"));
    }

    #[test]
    fn a_retried_transfer_keeps_an_expired_session_or_a_conflict_as_is() {
        // A retry that ends with the session expired: the queue pauses for
        // a login only on the exact message.
        let expired = upload("upload-session-expired.jsonl", 4).unwrap_err();
        assert_eq!(retry_delay(&expired, 2), None);
        assert_eq!(gave_up(expired.message, 2), cli::SESSION_EXPIRED);
        // One that ends with a conflict: asked about only if still one.
        let conflict = upload("upload-conflict.jsonl", 5).unwrap_err();
        assert_eq!(retry_delay(&conflict, 1), None);
        let given_up = gave_up(conflict.message.clone(), 1);
        assert_eq!(given_up, conflict.message);
        assert!(conflict_of(&given_up).is_some());
    }

    #[test]
    fn retry_notice_shows_the_wait_first_and_the_error_below() {
        let notice = retry_notice(
            "HTTP request failed: timed out",
            Duration::from_secs(120),
            2,
        );
        assert_eq!(
            notice,
            "Ha fallado; reintento 2 de 6 en 2 min…\nHTTP request failed: timed out"
        );
    }

    #[test]
    fn watchdog_breaks_only_after_nothing_moved_for_the_limit() {
        let mut watchdog = Watchdog::new();
        assert_eq!(
            watchdog.check(Duration::from_secs(60)),
            ControlFlow::Continue(())
        );
        watchdog.last_move -= Duration::from_secs(61);
        let ControlFlow::Break(reason) = watchdog.check(Duration::from_secs(60)) else {
            panic!("a minute without moving should stop it");
        };
        assert!(Failed::plain(reason).retry);
        watchdog.moved();
        assert_eq!(
            watchdog.check(Duration::from_secs(60)),
            ControlFlow::Continue(())
        );
    }
}
