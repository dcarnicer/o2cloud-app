//! The transfer queue. Every upload and download the app is asked for is a
//! job, saved to disk and started in the order it was added: uploads one at
//! a time (photos and loose files, `UPLOADS_AT_ONCE`), downloads one at a
//! time, the two side by side. A folder O2 won't move whole is moved in
//! parts by a job too (`move_parts`), in a lane of its own. The queue
//! survives the app closing and carries on by itself when it opens again.
//!
//! Everything can be paused (the running jobs go back to wait at their
//! place), a job removed (cancelled if it runs: an upload in parts cut
//! half-way takes the parts it sent to O2's trash) and a failed one
//! retried. An upload from a disk that isn't there waits for it.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::service::Service;
use crate::types::PartRef;

/// How often jobs waiting for their disk are looked at again.
const WAITING_RECHECK: Duration = Duration::from_secs(20);

/// How long a lane waits for a disk to say whether those jobs' paths are
/// there (see `DiskLook`).
const DISK_ANSWER: Duration = Duration::from_secs(2);

/// Photos and loose files that go up at the same time, at most
/// (`QueueView::next_beside`): O2 takes about a second to answer for each
/// one once it has it, however small. As many as a folder's
/// (`transfer::DIR_JOBS`): O2 answers 408 to many started at once. On iOS
/// the CLI runs inside the app, one upload at a time.
const UPLOADS_AT_ONCE: usize = if cfg!(target_os = "ios") { 1 } else { 2 };

/// Jobs that went well kept at most: the oldest go first, except those with
/// something still to deal with (a conflict to answer). One that failed is
/// never forgotten by itself: it stays to be retried, or removed by hand.
const MAX_FINISHED: usize = 100;

/// Set as the app quits: the CLI processes it stops then end in errors,
/// which mustn't be saved as the jobs' outcome. No lane takes such an end
/// from then on (`ends_for_the_queue`), so those jobs stay on disk as they
/// were, and run again on the next launch. What does happen until the app
/// is gone is still saved: a job that ended well, the parts one sent.
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

pub fn shut_down() {
    SHUTTING_DOWN.store(true, Ordering::SeqCst);
    // What was changed before is still to reach the disk.
    let writers = WRITERS.lock().unwrap().clone();
    for writer in writers {
        writer.flush(Duration::from_secs(5));
    }
}

/// A queue saved this big or more (about 1,000 jobs) is written at most
/// every `SAVE_PAUSE`: one of tens of thousands of Photos items takes
/// megabytes, and each job that starts or ends changes it. What changes
/// meanwhile waits for the next write, as the newest snapshot; a flush
/// (the app quitting) doesn't wait. A smaller queue is written as before,
/// as soon as the writer is free.
const BIG_SAVE: usize = 256 * 1024;
const SAVE_PAUSE: Duration = Duration::from_secs(1);

/// A queue of this many jobs or more is told to the window at most every
/// `TELL_PAUSE` (`Queue::tell`): it reads the whole queue each time.
const BIG_QUEUE: usize = 1_000;
const TELL_PAUSE: Duration = Duration::from_secs(1);

/// A message for the writer: a snapshot replaces the one waiting, a flush
/// waits for the write.
fn take_write(
    msg: WriteMsg,
    latest: &mut Option<Vec<u8>>,
    acks: &mut Vec<std::sync::mpsc::Sender<()>>,
) {
    match msg {
        WriteMsg::Save(json) => *latest = Some(json),
        WriteMsg::Flush(ack) => acks.push(ack),
    }
}

/// What the writer thread is asked.
enum WriteMsg {
    /// The queue as it must be on disk now.
    Save(Vec<u8>),
    /// Tell when everything sent before is written.
    Flush(std::sync::mpsc::Sender<()>),
}

/// The writers alive, to flush as the app quits.
static WRITERS: Mutex<Vec<SaveWriter>> = Mutex::new(Vec::new());

/// Writes queue.json off the thread that changed the queue. The snapshots
/// are made under the queue's lock and reach this thread in that order, so
/// the file never goes back to an older one. No delay: each is written as
/// soon as the thread is free (one superseded while it waited is skipped:
/// the newest is what counts).
#[derive(Clone)]
struct SaveWriter {
    tx: std::sync::mpsc::Sender<WriteMsg>,
}

impl SaveWriter {
    /// `done` hears how each write went.
    fn spawn(file: PathBuf, done: impl Fn(Result<(), String>) + Send + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<WriteMsg>();
        let spawned = std::thread::Builder::new()
            .name("queue-writer".into())
            .spawn(move || {
                // When the last big snapshot was written (`BIG_SAVE`).
                let mut big_written: Option<Instant> = None;
                while let Ok(first) = rx.recv() {
                    let mut latest = None;
                    let mut acks = Vec::new();
                    // The newest snapshot among those already waiting; the
                    // flushes are answered once it is written.
                    take_write(first, &mut latest, &mut acks);
                    for msg in rx.try_iter() {
                        take_write(msg, &mut latest, &mut acks);
                    }
                    // After a big one, the next waits out `SAVE_PAUSE`
                    // (taking the newer ones that come), unless flushed.
                    if let Some(at) = big_written {
                        loop {
                            let left = SAVE_PAUSE.saturating_sub(at.elapsed());
                            if left.is_zero() || !acks.is_empty() {
                                break;
                            }
                            match rx.recv_timeout(left) {
                                Ok(msg) => take_write(msg, &mut latest, &mut acks),
                                Err(_) => break,
                            }
                        }
                    }
                    if let Some(json) = latest {
                        let big = json.len() >= BIG_SAVE;
                        done(write_json(&file, &json).map_err(|error| error.to_string()));
                        big_written = big.then(Instant::now);
                    }
                    for ack in acks {
                        let _ = ack.send(());
                    }
                }
            });
        let writer = Self { tx };
        if spawned.is_ok() {
            WRITERS.lock().unwrap().push(writer.clone());
        }
        writer
    }

    fn save(&self, json: Vec<u8>) {
        let _ = self.tx.send(WriteMsg::Save(json));
    }

    /// Wait (up to `patience`) until what was sent is written.
    fn flush(&self, patience: Duration) {
        let (ack, done) = std::sync::mpsc::channel();
        if self.tx.send(WriteMsg::Flush(ack)).is_ok() {
            let _ = done.recv_timeout(patience);
        }
    }
}

/// Whether the end of a job is the queue's to note: not when the app is
/// quitting and it didn't end well (the CLI it stopped failed it).
fn ends_for_the_queue(outcome: &Outcome) -> bool {
    outcome.ok || !SHUTTING_DOWN.load(Ordering::SeqCst)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Upload,
    Download,
    /// Folders moved in parts (`JobSpec::MoveFolder`).
    Move,
}

impl Lane {
    /// Every lane, each run by its own `run_lane`.
    pub const ALL: [Lane; 3] = [Lane::Upload, Lane::Download, Lane::Move];
}

/// The arguments of a file download (`download_entry`'s).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadArgs {
    pub id: u64,
    pub name: String,
    pub dest: String,
    pub chunked: bool,
    #[serde(default)]
    pub cli_split: Option<bool>,
    #[serde(default)]
    pub manifest_id: Option<u64>,
    #[serde(default)]
    pub parts: Option<Vec<PartRef>>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub folder_id: Option<u64>,
    #[serde(default)]
    pub folder_path: Option<String>,
    #[serde(default)]
    pub overwrite: Option<bool>,
}

/// What a job does.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobSpec {
    /// A local file or folder, into an O2 folder.
    UploadPath {
        path: String,
        folder_id: Option<u64>,
        folder_path: String,
        /// "overwrite", "skip" or "duplicate" (keep both, only a file
        /// sent whole); otherwise a file of another size is asked about.
        #[serde(default)]
        on_conflict: Option<String>,
        /// The file's SHA-256, if the duplicate check worked it out.
        #[serde(default)]
        known_sha256: Option<String>,
        /// A folder sent as a `.zip` the app makes (several, if large),
        /// which takes no folders from O2's limit.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        zip: bool,
        /// «Sincronizar carpeta»: the CLI's `upload-dir --update`, with
        /// `--delete` if so (see `sync_dir`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sync: Option<crate::sync_dir::SyncSpec>,
    },
    /// An item of the Photos library.
    UploadPhoto {
        asset_id: String,
        folder_id: Option<u64>,
        folder_path: String,
        /// The iPhone's automatic copy put it here (`ios_backup`), not the
        /// user: what the account already has, wherever it is, isn't sent.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        auto: bool,
    },
    /// A file.
    Download { args: DownloadArgs },
    /// A folder with everything in it, into the local folder `dest`.
    /// `update` replaces changed files, and `delete` (with `update`) moves
    /// aside local extras so the folder mirrors the cloud.
    DownloadFolder {
        id: u64,
        name: String,
        dest: String,
        #[serde(default)]
        update: bool,
        #[serde(default)]
        delete: bool,
        /// Only files with these extensions (`--ext`, see `file_types`);
        /// none, everything. Never with `delete`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ext: Vec<String>,
    },
    /// The photos and videos of a label (a moment, place, person or
    /// album), into a folder of its name inside `dest`.
    DownloadLabel {
        /// The label's ID, as `labels --json` gives it.
        label: String,
        name: String,
        dest: String,
    },
    /// A folder O2 won't move whole (FOL-1036), moved into `to_id` in parts
    /// (`move_parts`): its ID, name and path when the move was asked for,
    /// and the destination's ID (`None`: the root) and path.
    MoveFolder {
        id: u64,
        name: String,
        path: String,
        to_id: Option<u64>,
        to_path: String,
    },
}

impl JobSpec {
    pub fn lane(&self) -> Lane {
        match self {
            JobSpec::UploadPath { .. } | JobSpec::UploadPhoto { .. } => Lane::Upload,
            JobSpec::Download { .. }
            | JobSpec::DownloadFolder { .. }
            | JobSpec::DownloadLabel { .. } => Lane::Download,
            JobSpec::MoveFolder { .. } => Lane::Move,
        }
    }

    /// Put in the queue by the iPhone's automatic copy, not by the user.
    pub fn is_auto(&self) -> bool {
        matches!(self, JobSpec::UploadPhoto { auto: true, .. })
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    /// Its local file or folder isn't there (a disk not connected).
    Waiting,
    Done,
    Failed,
}

/// A file of an upload that goes in parts, and the parts of that name its
/// folder already had when it started: if the upload is removed half-way,
/// the others are what it sent, and go to the trash.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PartialUpload {
    pub name: String,
    pub folder_id: Option<u64>,
    pub folder_path: String,
    pub before: Vec<u64>,
    /// The whole file's size: parts adding up to it are a finished file.
    #[serde(default)]
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Job {
    /// Also the ID of its row in the transfers list (a folder upload's
    /// files are `<id>/<…>`).
    pub id: String,
    pub spec: JobSpec,
    /// What the row shows.
    pub name: String,
    #[serde(default)]
    pub size: u64,
    pub state: JobState,
    #[serde(default)]
    pub message: String,
    /// Files in parts it began to send and didn't finish.
    #[serde(default)]
    pub partials: Vec<PartialUpload>,
    /// Keeping both (`"duplicate"`): the files of its name, and of its
    /// copies' names, the folder had before it first sent its own, to know
    /// that one if it has to go again (`transfer::upload_copy`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_before: Option<Vec<u64>>,
    /// Files O2 has in another version, as the CLI described them, until
    /// the user says what to do with them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<serde_json::Value>,
    /// What a folder move in parts has done so far, to carry on from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_state: Option<crate::move_parts::MoveState>,
    /// The service of the session it was added with: its folder IDs are that
    /// account's, so it only runs with a session of that service. None: O2
    /// Cloud's (a job from before 1.1, or added before any `status` said the
    /// service).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<Service>,
    /// The phone of the account it was added with: two accounts can be of
    /// one service, and its folder IDs are only its own account's, so it
    /// only runs with a session of that phone. None: not pinned yet (a job
    /// from before this field, or added before any `status` said the
    /// phone): it takes the phone of the first session of its service that
    /// `settle` sees, so a single-account user never waits for a phone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// Waiting (`JobState::Waiting`) for a session of this service, its
    /// own (and of its phone): the session is another's. It goes back to its place in the
    /// queue once a session of its service is back (`QueueView::settle`);
    /// it never fails for it, nor is forgotten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<Service>,
}

impl Job {
    /// A sync with `--delete` is approved as it is added: note when.
    fn stamp_approval(&mut self) {
        if let JobSpec::UploadPath {
            sync: Some(sync), ..
        } = &mut self.spec
            && sync.delete
        {
            sync.approved_at = Some(crate::sync_dir::now_secs());
        }
    }

    /// A new job, queued, of `service`'s account.
    pub fn new(
        id: String,
        spec: JobSpec,
        name: String,
        size: u64,
        service: Option<Service>,
    ) -> Self {
        Self {
            id,
            spec,
            name,
            size,
            state: JobState::Queued,
            message: String::new(),
            partials: Vec::new(),
            copy_before: None,
            conflicts: Vec::new(),
            move_state: None,
            service,
            phone: None,
            waits_for: None,
        }
    }

    pub fn lane(&self) -> Lane {
        self.spec.lane()
    }

    /// The service whose account it is (see `service`).
    pub fn service(&self) -> Service {
        self.service.unwrap_or_default()
    }

    #[cfg(test)]
    fn finished(&self) -> bool {
        matches!(self.state, JobState::Done | JobState::Failed)
    }

    /// Wait for a session of its own service; `same_service` when the
    /// session is of that service but of another phone.
    fn wait_for_its_service(&mut self, same_service: bool) {
        let service = self.service();
        self.state = JobState::Waiting;
        self.waits_for = Some(service);
        self.message = if same_service {
            account_wait_message(service)
        } else {
            service_wait_message(service)
        };
    }

    /// Whether it waits for a session of its service (not for its disk).
    pub fn waits_for_service(&self) -> bool {
        self.state == JobState::Waiting && self.waits_for.is_some()
    }
}

/// What a job waiting for a session of `service` says.
pub fn service_wait_message(service: Service) -> String {
    format!(
        "Espera a una sesión de {}: seguirá sola al iniciarla.",
        service.name()
    )
}

/// What a job waiting for its own account says when the session is of the
/// same service but of another phone.
pub fn account_wait_message(service: Service) -> String {
    format!(
        "Espera a su cuenta de {}: la sesión es de otro teléfono. Seguirá sola al iniciar la suya.",
        service.name()
    )
}

/// Whether a job's phone and the session's can be the same account: an
/// unknown one (None, from an old file or a CLI that says none) never
/// contradicts; only two known, different phones do.
pub fn phones_fit(job: Option<&str>, session: Option<&str>) -> bool {
    match (job, session) {
        (Some(job), Some(session)) => job == session,
        _ => true,
    }
}

/// Whether `message` is what 1.1.0 left on a job it failed because the
/// session was another service's («Es de O2 Cloud, y la sesión es de
/// Movistar Cloud: …»): such a job waits for its service instead.
fn failed_for_another_service(message: &str) -> bool {
    message.starts_with("Es de ") && message.contains(", y la sesión es de ")
}

/// Why the queue is paused.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Paused {
    /// The user paused it.
    User,
    /// The O2 session ended: it goes on after logging in.
    Session,
    /// The CLI couldn't read the session (the keychain refused it, or its
    /// file is damaged: `cli_schema::unreadable_session`): no command
    /// could run, so nothing fails meanwhile. It goes on after a «Reanudar»,
    /// a login or a logout; `QueueView::pause_reason` says why.
    SessionUnreadable,
}

impl Paused {
    /// Whether a login ends it: it was for the session.
    pub fn ends_on_login(self) -> bool {
        matches!(self, Paused::Session | Paused::SessionUnreadable)
    }

    /// Whether a logout ends it: one for a session the CLI couldn't read,
    /// which a logout takes away (the next job then finds none, and waits
    /// for a login as for an ended one).
    pub fn ends_on_logout(self) -> bool {
        self == Paused::SessionUnreadable
    }
}

/// An upload that stopped running, whatever its end (done, failed, paused,
/// removed), and when: O2 may take a while to list what it had sent
/// (`move_parts::AFTER_UPLOADS`).
#[derive(Clone, Debug, PartialEq)]
pub struct EndedUpload {
    at: Instant,
    spec: JobSpec,
    /// It went up, and beside another one: the note the CLI keeps of what
    /// it has just uploaded (`recent-uploads.json`), which it writes with
    /// no lock, may have been lost to the other's. Until O2 lists its file,
    /// nothing else may know that it is there (`next_beside`).
    unnoted: bool,
}

/// A light upload that runs (`QueueView::light`).
#[derive(Clone, Debug, PartialEq)]
struct LightRun {
    id: String,
    /// Another one has run beside it.
    beside: bool,
}

/// What is saved, and what the frontend gets.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct QueueView {
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub paused: Option<Paused>,
    /// Why, in the app's words, for a pause the queue made itself and the
    /// front has no words of its own for (`Paused::SessionUnreadable`).
    #[serde(default)]
    pub pause_reason: Option<String>,
    /// The session's service, as the last `status` said (`None`: not known
    /// yet, or not since a run found it changed). Only jobs of this service
    /// run; the others wait for theirs (`settle`). Not saved: a `status`
    /// says it again after a restart.
    #[serde(skip)]
    pub session: Option<Service>,
    /// The phone of that session, as the same `status` said (None: not
    /// said). Only jobs of this phone run (`settle`); not saved either.
    #[serde(skip)]
    pub session_phone: Option<String>,
    /// Jobs taken out of the queue whose parts are still to clean up, each
    /// as it was removed, with the `partials` left to deal with: they
    /// couldn't go to the trash of their account then (no session, or
    /// another service's; the listing or the `rm` failed), another job may
    /// carry on from them, or O2 may yet list one more. Saved, so they
    /// aren't forgotten, until they are dealt with (`cleaned`; see
    /// `commands::clean_up_pending`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cleanups: Vec<Job>,
    /// The uploads that stopped running a moment ago (`change` keeps them):
    /// a folder moved in parts isn't taken for empty on a listing that may
    /// not have what they sent yet (`upload_ended_into`). Not saved.
    #[serde(skip)]
    pub(crate) ended: Vec<EndedUpload>,
    /// When the app started and read this queue. What its uploads did
    /// before isn't known (`ended` isn't saved), so the start counts as the
    /// end of one, into any folder.
    #[serde(skip)]
    pub(crate) started: Option<Instant>,
    /// The iPhone's uploads wait, each at its place, for a network they may
    /// use or for the app to be back in sight (`ios_uploads`): not a pause,
    /// which is the user's to end. Not saved: it is worked out again on
    /// start. Never on the desktop.
    #[serde(skip)]
    pub(crate) uploads_held: bool,
    /// Only the automatic copy's uploads wait: the user let the ones they
    /// chose go on mobile data this once (`ios_uploads`). Not saved.
    #[serde(skip)]
    pub(crate) auto_held: bool,
    /// The light uploads among those that run, as found when they started
    /// (`LaneApp::light`): others may run beside them. Not saved.
    #[serde(skip)]
    light: Vec<LightRun>,
}

/// How a job ended.
#[derive(Debug, Default)]
pub struct Outcome {
    pub ok: bool,
    pub message: String,
    /// The O2 session ended: the job waits for a login.
    pub session_expired: bool,
    /// The CLI couldn't read the session (`message` says why): the job
    /// waits at its place, and the queue pauses.
    pub session_unreadable: bool,
    /// The session is another service's than the job's (the CLI refused it,
    /// or a `status` said so): the job waits for a session of its own.
    pub other_service: bool,
    /// Its local file or folder went away (a disk unplugged): it waits.
    pub missing: bool,
    /// There was no connection to do it with: it goes back to its place.
    /// Only the iPhone's uploads, where that is ordinary and their lane then
    /// waits for one (`ios_uploads`).
    pub unreachable: bool,
    /// For the frontend: the upload summary or the folder download's.
    pub detail: Option<serde_json::Value>,
    /// An upload's files O2 has in another version.
    pub conflicts: Vec<serde_json::Value>,
}

/// The queue's state, in order of addition, and what it does with it. The
/// pure part: no app, no disk, so it can be tested.
impl QueueView {
    /// Restored after a restart: what was running waits again at its place.
    pub fn restored(mut self) -> Self {
        for job in &mut self.jobs {
            if job.state == JobState::Running {
                job.state = JobState::Queued;
                job.message.clear();
            }
            // 1.1.0 failed a job whose service wasn't the session's: it
            // waits for its service now, as it would have.
            if job.state == JobState::Failed && failed_for_another_service(&job.message) {
                job.wait_for_its_service(false);
            }
        }
        // A session pause is decided again by the next job.
        if matches!(self.paused, Some(Paused::Session | Paused::SessionUnreadable)) {
            self.paused = None;
            self.pause_reason = None;
        }
        self
    }

    /// A `status` said the session is `service`'s (see `settle`).
    #[cfg(test)]
    pub fn set_session(&mut self, service: Service) {
        self.set_account(service, None);
    }

    /// A `status` said the session is `service`'s, of `phone`.
    pub fn set_account(&mut self, service: Service, phone: Option<String>) {
        self.session = Some(service);
        self.session_phone = phone;
    }

    /// With the session's service known, each job follows it: one of
    /// another service, queued or running, waits for a session of its own
    /// (kept, at its place, with what it sent in parts: never failed nor
    /// forgotten); one waiting for this service goes back to its place.
    /// Returns the running ones it stopped, for their runs to be stopped as
    /// a pause does. Done after every change of the queue, so a job added,
    /// retried or put back never stays queued for another service's session.
    pub fn settle(&mut self) -> Vec<String> {
        let Some(session) = self.session else {
            return Vec::new();
        };
        let phone = self.session_phone.as_deref();
        let mut stopped = Vec::new();
        for job in &mut self.jobs {
            let same_service = job.service() == session;
            let own = same_service && phones_fit(job.phone.as_deref(), phone);
            // Not pinned to a phone yet: it is the one of the session its
            // service first has (see `Job::phone`).
            if own && job.phone.is_none() && !matches!(job.state, JobState::Done | JobState::Failed) {
                job.phone = phone.map(str::to_string);
            }
            match job.state {
                JobState::Queued | JobState::Running if !own => {
                    if job.state == JobState::Running {
                        stopped.push(job.id.clone());
                    }
                    job.wait_for_its_service(same_service);
                }
                _ if own && job.waits_for_service() => {
                    job.state = JobState::Queued;
                    job.waits_for = None;
                    job.message.clear();
                }
                _ => {}
            }
        }
        stopped
    }

    /// Whether `lane` has a job to start, and may.
    fn may_start(&self, lane: Lane) -> bool {
        self.paused.is_none()
            && !(lane == Lane::Upload && self.uploads_held)
            && self.next_queued(lane).is_some()
    }

    /// The first job of `lane` queued, less those that have to wait
    /// (`auto_held`).
    fn next_queued(&self, lane: Lane) -> Option<&Job> {
        self.jobs.iter().find(|job| {
            job.lane() == lane
                && job.state == JobState::Queued
                && !(self.auto_held && job.spec.is_auto())
        })
    }

    fn running(&self, lane: Lane) -> impl Iterator<Item = &Job> {
        self.jobs
            .iter()
            .filter(move |job| job.lane() == lane && job.state == JobState::Running)
    }

    /// The next job of `lane`, if it may start now: always the first one
    /// queued, which nothing goes ahead of. With others running, up to
    /// `at_once` in all: only beside light ones, never beside one that goes
    /// to the same file (O2 would keep two copies, or the second not see
    /// the first), and only if it is light too, which the caller finds out
    /// (`LaneApp::light`). Nor, even alone, just after one to the same file
    /// that the CLI may not know of (`EndedUpload::unnoted`).
    fn next_beside(&self, lane: Lane, at_once: usize, now: Instant) -> Option<&Job> {
        if !self.may_start(lane) {
            return None;
        }
        let next = self.next_queued(lane)?;
        let running = self.running(lane).count();
        let room = running == 0
            || (running < at_once
                && self.running(lane).all(|job| {
                    self.light.iter().any(|light| light.id == job.id) && !same_file(job, next)
                }));
        let unlisted = self.ended.iter().any(|ended| {
            ended.unnoted
                && now.duration_since(ended.at) < crate::move_parts::AFTER_UPLOADS
                && same_path_target(&ended.spec, &next.spec)
        });
        (room && !unlisted).then_some(next)
    }

    /// Start the job `id` of `lane`, `light` or not, if it still may
    /// (`next_beside`): now marked running.
    fn start_beside(
        &mut self,
        lane: Lane,
        id: &str,
        light: bool,
        at_once: usize,
        now: Instant,
    ) -> Option<Job> {
        let beside = self.running(lane).next().is_some();
        self.next_beside(lane, at_once, now)
            .filter(|next| next.id == id && (light || !beside))?;
        if light {
            for other in &mut self.light {
                other.beside |= beside;
            }
            self.light.push(LightRun {
                id: id.to_string(),
                beside,
            });
        }
        self.start_next(lane)
    }

    /// The next job of `lane` to run, now marked running.
    pub fn start_next(&mut self, lane: Lane) -> Option<Job> {
        if !self.may_start(lane) {
            return None;
        }
        let next = self.next_queued(lane)?.id.clone();
        let job = self.job_mut(&next)?;
        job.state = JobState::Running;
        job.message.clear();
        Some(job.clone())
    }

    fn job_mut(&mut self, id: &str) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.id == id)
    }

    /// A job ended. A session that ended, or that the CLI couldn't read,
    /// puts it back and pauses the queue; a missing disk leaves it waiting.
    /// Whether it was still in the queue to take the outcome.
    pub fn finish(&mut self, id: &str, outcome: &Outcome) -> bool {
        // Set aside for a session of its service as it ended (the session
        // changed service meanwhile): its end mustn't pause the queue of the
        // service now in use, and a result it did reach still counts.
        let set_aside = self.job_mut(id).is_some_and(|job| job.waits_for_service());
        if self.paused.is_none() && !set_aside {
            if outcome.session_expired {
                self.paused = Some(Paused::Session);
            } else if outcome.session_unreadable {
                self.paused = Some(Paused::SessionUnreadable);
                self.pause_reason = Some(outcome.message.clone());
            }
        }
        let (session, session_phone) = (self.session, self.session_phone.clone());
        let Some(job) = self.job_mut(id) else {
            return false;
        };
        let reached_an_end = set_aside
            && !outcome.other_service
            && !outcome.session_expired
            && !outcome.session_unreadable
            && !outcome.missing
            && !outcome.unreachable;
        // Running, or put back by a pause that came as it ended: what it
        // did counts. (One a pause did stop never gets here.)
        if !matches!(job.state, JobState::Running | JobState::Queued) && !reached_an_end {
            return false;
        }
        if reached_an_end {
            job.waits_for = None;
        }
        if outcome.other_service {
            // Its service's session is gone (or the app had a stale idea of
            // it): it waits, as it is, for a `status` that says its service.
            let service = job.service();
            let other_phone = session == Some(service)
                && !phones_fit(job.phone.as_deref(), session_phone.as_deref());
            job.wait_for_its_service(other_phone);
            if self.session == Some(service) {
                self.session = None;
                self.session_phone = None;
            }
        } else if outcome.session_expired {
            job.state = JobState::Queued;
            job.message = "Esperando a que inicies sesión en O2".into();
        } else if outcome.session_unreadable {
            // Back at its place, as a pause leaves it: the queue says why
            // (no words of its own, that a restart, which doesn't keep this
            // pause, would leave behind).
            job.state = JobState::Queued;
            job.message.clear();
        } else if outcome.unreachable {
            job.state = JobState::Queued;
            job.message.clear();
        } else if outcome.missing {
            job.state = JobState::Waiting;
            job.message = waiting_message(&job.spec);
        } else {
            job.state = if outcome.ok {
                JobState::Done
            } else {
                JobState::Failed
            };
            job.message = outcome.message.clone();
            job.conflicts = outcome.conflicts.clone();
            // A failed one keeps what it sent in parts: a retry carries on
            // from it, and removing it takes it to the trash.
            if outcome.ok {
                job.partials.clear();
                job.copy_before = None;
            }
        }
        self.forget_old();
        true
    }

    /// Forget the oldest jobs that went well over `MAX_FINISHED`. Never one
    /// that failed: «Reintentar las fallidas» is for all of them, however
    /// many.
    fn forget_old(&mut self) {
        let mut over = self
            .jobs
            .iter()
            .filter(|job| job.state == JobState::Done)
            .count()
            .saturating_sub(MAX_FINISHED);
        self.jobs.retain(|job| {
            // Something still to deal with: parts to clean up, a conflict
            // to answer, or a session of its service to wait for.
            let pending =
                !job.partials.is_empty() || !job.conflicts.is_empty() || job.waits_for.is_some();
            if over > 0 && job.state == JobState::Done && !pending {
                over -= 1;
                false
            } else {
                true
            }
        });
    }

    /// Pause: the running jobs go back to wait at their place.
    pub fn pause(&mut self) -> Vec<String> {
        self.paused = Some(Paused::User);
        self.pause_reason = None;
        let mut stopped = Vec::new();
        for job in &mut self.jobs {
            if job.state == JobState::Running {
                job.state = JobState::Queued;
                job.message = "En pausa".into();
                stopped.push(job.id.clone());
            }
        }
        stopped
    }

    /// The uploads wait (see `uploads_held`). With `running` too, the one
    /// under way goes back to wait at its place, as a pause leaves it, with
    /// what it sent in parts kept; without it, that one goes on. Returns
    /// those it stopped.
    #[cfg(any(target_os = "ios", test))]
    pub fn hold_uploads(&mut self, running: bool) -> Vec<String> {
        self.uploads_held = true;
        let mut stopped = Vec::new();
        for job in &mut self.jobs {
            if running && job.lane() == Lane::Upload && job.state == JobState::Running {
                job.state = JobState::Queued;
                job.message.clear();
                stopped.push(job.id.clone());
            }
        }
        stopped
    }

    /// The automatic copy's uploads wait, or no longer (`auto_held`).
    /// Returns those of its own it stopped, as `hold_uploads`.
    #[cfg(any(target_os = "ios", test))]
    pub fn hold_auto(&mut self, held: bool) -> Vec<String> {
        self.auto_held = held;
        let mut stopped = Vec::new();
        for job in &mut self.jobs {
            if held && job.spec.is_auto() && job.state == JobState::Running {
                job.state = JobState::Queued;
                job.message.clear();
                stopped.push(job.id.clone());
            }
        }
        stopped
    }

    /// Add jobs at the end, in their order. What the user asks for goes
    /// before what the automatic copy still has to send, though: that may be
    /// a whole library.
    pub fn add(&mut self, jobs: Vec<Job>) {
        let (auto, asked): (Vec<Job>, Vec<Job>) =
            jobs.into_iter().partition(|job| job.spec.is_auto());
        let at = self
            .jobs
            .iter()
            .position(|job| job.spec.is_auto() && job.state == JobState::Queued)
            .unwrap_or(self.jobs.len());
        self.jobs.splice(at..at, asked);
        self.jobs.extend(auto);
    }

    pub fn resume(&mut self) {
        self.paused = None;
        self.pause_reason = None;
        for job in &mut self.jobs {
            if job.state == JobState::Queued {
                job.message.clear();
            }
        }
    }

    #[cfg(test)]
    pub fn remove(&mut self, id: &str) -> Option<Job> {
        self.remove_many(&[id.to_string()]).pop()
    }

    /// Take the jobs `ids` out of the queue, whatever their state, in one
    /// go: none of them starts as another goes. What they had sent in parts
    /// is still to clean up: noted (`cleanups`) in the same change, so
    /// nothing that happens next (no session, the app closing) can make the
    /// queue forget it.
    pub fn remove_many(&mut self, ids: &[String]) -> Vec<Job> {
        let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let (gone, left): (Vec<Job>, Vec<Job>) = std::mem::take(&mut self.jobs)
            .into_iter()
            .partition(|job| ids.contains(job.id.as_str()));
        self.jobs = left;
        let sent_parts = gone.iter().filter(|job| !job.partials.is_empty());
        self.cleanups.extend(sent_parts.cloned());
        gone
    }

    /// The parts of `partial`, which the removed job `id` had sent, are
    /// dealt with: in the trash, or none of them left to take there.
    pub fn cleaned(&mut self, id: &str, partial: &PartialUpload) {
        for job in self.cleanups.iter_mut().filter(|job| job.id == id) {
            job.partials.retain(|other| other != partial);
        }
        self.cleanups.retain(|job| !job.partials.is_empty());
    }

    /// Failed jobs `ids` go again, at the end of the queue, as if added now.
    pub fn retry(&mut self, ids: &[String]) -> usize {
        let mut again = Vec::new();
        self.jobs.retain(|job| {
            if job.state == JobState::Failed && ids.contains(&job.id) {
                again.push(job.clone());
                false
            } else {
                true
            }
        });
        let count = again.len();
        for job in &mut again {
            job.state = JobState::Queued;
            job.message.clear();
        }
        self.add(again);
        count
    }

    /// The user answered about the conflicts of job `id`.
    pub fn conflicts_answered(&mut self, id: &str) {
        if let Some(job) = self.job_mut(id) {
            job.conflicts.clear();
        }
    }

    /// Take the jobs that went well out, except those with a conflict still
    /// to answer; returns them. A failed one stays, whatever the window
    /// knew when it asked (one may fail as «Limpiar» is clicked): it is
    /// retried or removed by itself, which asks first when it sent parts.
    pub fn clear_finished(&mut self) -> Vec<Job> {
        let (finished, rest) = std::mem::take(&mut self.jobs)
            .into_iter()
            .partition(|job| job.state == JobState::Done && job.conflicts.is_empty());
        self.jobs = rest;
        finished
    }

    /// Whether a job other than `removed`, not done, may upload `partial`'s
    /// file too, resuming from its parts: then they stay.
    pub fn partial_in_use(&self, partial: &PartialUpload, removed: &Job) -> bool {
        self.jobs.iter().any(|job| {
            job.id != removed.id
                && job.state != JobState::Done
                // Folder IDs are of one service's account.
                && job.service() == removed.service()
                && (job.spec == removed.spec
                    || job.partials.iter().any(|other| {
                        other.name == partial.name && other.folder_id == partial.folder_id
                    })
                    || matches!(&job.spec, JobSpec::UploadPath { path, folder_id, folder_path, .. }
                        if (*folder_id == partial.folder_id
                            && Path::new(path).file_name().is_some_and(|name| *name == *partial.name))
                            || folder_upload_reaches(path, folder_path, &partial.folder_path)))
        })
    }

    /// Whether an upload still to run, or running, goes into the folder
    /// `id` (at `path`) or into a folder in it: a folder moved in parts
    /// waits for it before it is emptied and removed. One waiting for its
    /// disk doesn't count (it may never come back).
    pub fn uploads_pending_into(&self, id: u64, path: &str) -> bool {
        self.jobs.iter().any(|job| {
            matches!(job.state, JobState::Queued | JobState::Running)
                && upload_goes_into(&job.spec, id, path)
        })
    }

    /// How long before `now` an upload into the folder `id` (at `path`), or
    /// into a folder in it, last stopped running, as far as is known
    /// (`ended`, `started`): O2 may not list yet what it sent, and a folder
    /// moved in parts isn't removed on a listing from before it does.
    pub fn upload_ended_into(&self, id: u64, path: &str, now: Instant) -> Option<Duration> {
        self.ended
            .iter()
            .filter(|ended| upload_goes_into(&ended.spec, id, path))
            .map(|ended| ended.at)
            .chain(self.started)
            .map(|at| now.duration_since(at))
            .min()
    }

    /// How long ago an upload of `spec` stopped, if it was lately: O2 may
    /// have got the whole file and not list it yet.
    #[cfg(any(target_os = "ios", test))]
    pub fn stopped_ago(&self, spec: &JobSpec, now: Instant) -> Option<Duration> {
        self.ended
            .iter()
            .filter(|ended| ended.spec == *spec)
            .map(|ended| now.duration_since(ended.at))
            .min()
    }

    /// A change of the queue, as `Queue::change` makes it at `now`: every
    /// job then follows the session's service (`settle`, whose stopped jobs
    /// it returns), and the uploads that ran before it and don't after it
    /// (done, failed, paused, removed) are kept in `ended` for as long as
    /// O2 may take to list what they sent.
    fn change<T>(&mut self, now: Instant, f: impl FnOnce(&mut Self) -> T) -> (T, Vec<String>) {
        let running: Vec<(String, JobSpec)> = self
            .jobs
            .iter()
            .filter(|job| job.lane() == Lane::Upload && job.state == JobState::Running)
            .map(|job| (job.id.clone(), job.spec.clone()))
            .collect();
        let result = f(self);
        let stopped = self.settle();
        self.ended
            .retain(|ended| now.duration_since(ended.at) < crate::move_parts::AFTER_UPLOADS);
        for (id, spec) in running {
            let job = self.jobs.iter().find(|job| job.id == id);
            if job.is_some_and(|job| job.state == JobState::Running) {
                continue;
            }
            let went_up =
                job.is_some_and(|job| job.state == JobState::Done && job.conflicts.is_empty());
            let beside = self.light.iter().any(|light| light.id == id && light.beside);
            self.light.retain(|light| light.id != id);
            self.ended.push(EndedUpload {
                at: now,
                spec,
                unnoted: went_up && beside,
            });
        }
        (result, stopped)
    }

    /// The move in parts of the folder `id` still to run, or running, if
    /// there is one: a folder isn't moved twice at once.
    pub fn pending_move_of(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|job| {
            matches!(job.state, JobState::Queued | JobState::Running)
                && matches!(job.spec, JobSpec::MoveFolder { id: moving, .. } if moving == id)
        })
    }

    /// The paths the jobs waiting for their disk wait for.
    fn waiting_paths(&self) -> Vec<PathBuf> {
        self.jobs
            .iter()
            .filter(|job| job.state == JobState::Waiting && job.waits_for.is_none())
            .filter_map(|job| match &job.spec {
                JobSpec::UploadPath { path, .. } => Some(PathBuf::from(path)),
                _ => None,
            })
            .collect()
    }

    /// Jobs waiting for a path that `exists` now goes back to the queue at
    /// their place. Whether any did.
    pub fn recheck_waiting(&mut self, exists: impl Fn(&Path) -> bool) -> bool {
        let mut any = false;
        for job in &mut self.jobs {
            if job.state == JobState::Waiting
                && job.waits_for.is_none()
                && let JobSpec::UploadPath { path, .. } = &job.spec
                && exists(Path::new(path))
            {
                job.state = JobState::Queued;
                job.message.clear();
                any = true;
            }
        }
        any
    }
}

/// Whether uploading the local folder `path` into O2's `folder_path` may
/// put files in `target` (it, or a folder in it). A file, or a path that
/// isn't there to tell, counts if its name could be on the way.
fn folder_upload_reaches(path: &str, folder_path: &str, target: &str) -> bool {
    let Some(name) = Path::new(path).file_name() else {
        return false;
    };
    let top = format!(
        "{}/{}",
        folder_path.trim_end_matches('/'),
        name.to_string_lossy()
    );
    target == top || target.starts_with(&format!("{top}/"))
}

/// Whether the upload `spec` may put files in the folder `id` (at `path`)
/// or in a folder in it: it goes there, or it is a folder upload that gets
/// there by its name (`folder_upload_reaches`), however the names' accents
/// are encoded (`transfer::name_key`: such an upload goes into the folder
/// of that name that is there, it doesn't make a twin).
fn upload_goes_into(spec: &JobSpec, id: u64, path: &str) -> bool {
    use crate::transfer::name_key;
    let (JobSpec::UploadPath {
        folder_id,
        folder_path,
        ..
    }
    | JobSpec::UploadPhoto {
        folder_id,
        folder_path,
        ..
    }) = spec
    else {
        return false;
    };
    let inside = format!("{}/", path.trim_end_matches('/'));
    *folder_id == Some(id)
        || folder_path == path
        || folder_path.starts_with(&inside)
        || matches!(spec, JobSpec::UploadPath { path: local, .. }
            if folder_upload_reaches(&name_key(local), &name_key(folder_path), &name_key(path)))
}

/// How an upload whose local file isn't there ends: it waits for its disk.
/// The iPhone has none to wait for: its files are copies the app keeps
/// (`ios_uploads`), which a backup restored on another iPhone doesn't bring.
pub fn not_there() -> Outcome {
    if cfg!(target_os = "ios") {
        Outcome {
            message: "Ya no está en el iPhone: vuelve a elegirlo.".into(),
            ..Outcome::default()
        }
    } else {
        Outcome {
            missing: true,
            ..Outcome::default()
        }
    }
}

/// Whether two uploads go into the same folder: by its ID, or by its path
/// (however its accents are encoded).
fn same_folder(a: &JobSpec, b: &JobSpec) -> bool {
    let folder = |spec: &JobSpec| match spec {
        JobSpec::UploadPath {
            folder_id,
            folder_path,
            ..
        }
        | JobSpec::UploadPhoto {
            folder_id,
            folder_path,
            ..
        } => Some((
            *folder_id,
            file_key(folder_path.trim_end_matches('/')),
        )),
        _ => None,
    };
    let (Some(a), Some(b)) = (folder(a), folder(b)) else {
        return false;
    };
    (a.0.is_some() && a.0 == b.0) || a.1 == b.1
}

/// A name to tell whether two uploads are of the same one: as O2 keeps it
/// (`transfer::name_key`), whatever its case.
fn file_key(name: &str) -> String {
    crate::transfer::name_key(name).to_lowercase()
}

/// The `file_key` of the local file a job uploads.
fn path_key(spec: &JobSpec) -> Option<String> {
    let JobSpec::UploadPath { path, .. } = spec else {
        return None;
    };
    Some(file_key(&Path::new(path).file_name()?.to_string_lossy()))
}

/// Whether two uploads of local files go to the same name of the same
/// folder.
fn same_path_target(a: &JobSpec, b: &JobSpec) -> bool {
    path_key(a).is_some_and(|a| Some(a) == path_key(b)) && same_folder(a, b)
}

/// Whether two uploads may put the same file in the same folder. A Photos
/// item goes up with its date after its name, and its other files (a Live
/// Photo's video, a RAW) with another extension: its name without the
/// extension is what is compared. Two items of the same size may be the
/// same photo twice: the second is only skipped once the first is up.
fn same_file(a: &Job, b: &Job) -> bool {
    let stem = |job: &Job| {
        let name = file_key(&job.name);
        match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem.to_string(),
            _ => name,
        }
    };
    if !same_folder(&a.spec, &b.spec) {
        return false;
    }
    match (path_key(&a.spec), path_key(&b.spec)) {
        (Some(a), Some(b)) => a == b,
        (Some(path), None) => path.starts_with(&stem(b)),
        (None, Some(path)) => path.starts_with(&stem(a)),
        (None, None) => stem(a) == stem(b) || (a.size > 0 && a.size == b.size),
    }
}

fn waiting_message(spec: &JobSpec) -> String {
    match spec {
        JobSpec::UploadPath { path, .. } => {
            format!("Esperando: no se encuentra {path} (¿disco desconectado?). Seguirá al volver.")
        }
        _ => "Esperando".into(),
    }
}

/// The queue, shared by the app.
pub struct Queue {
    view: Arc<Mutex<QueueView>>,
    /// When the window was last told, and whether a telling waits
    /// (`tell`).
    told: Arc<Mutex<Told>>,
    file: Option<PathBuf>,
    /// The jobs each lane runs now, to stop them. One is here until its end
    /// is noted (`end_job`): one stopped, until it really has.
    running: Mutex<HashMap<Lane, Vec<(String, tokio::task::AbortHandle)>>>,
    wake: tokio::sync::Notify,
    /// The saved queue couldn't be read on start, and was set aside.
    set_aside: bool,
    /// Or couldn't even be set aside (`in_the_way`): nothing is saved over
    /// it.
    in_the_way: bool,
    /// When a save that failed was last told, while they go on failing
    /// (`tells_unsaved`).
    unsaved: Arc<Mutex<Option<std::time::Instant>>>,
    /// Writes `file` off the thread that changes the queue.
    writer: Option<SaveWriter>,
}

#[derive(Default)]
struct Told {
    at: Option<Instant>,
    due: bool,
}

/// The queue saved in `file`, and whether it couldn't be read: such a
/// file is kept aside (`queue.json.bad-<time>`), not overwritten. Only a
/// file that isn't there is no queue: one the disk won't give (no
/// permission, a read error) is one that couldn't be read, or the first
/// save would write an empty queue over its jobs.
fn read_saved(file: Option<&Path>) -> (QueueView, bool) {
    let raw = file.map(std::fs::read).filter(|read| {
        !matches!(read, Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    });
    let parsed = raw.map(|raw| serde_json::from_slice::<QueueView>(&raw.ok()?).ok());
    let unreadable = matches!(parsed, Some(None));
    if unreadable && let Some(file) = file {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        let _ = std::fs::rename(file, file.with_extension(format!("json.bad-{stamp}")));
    }
    let view = parsed.flatten().unwrap_or_default().restored();
    (view, unreadable)
}

/// Whether `file` still has a saved queue that couldn't be read
/// (`unreadable`, as `read_saved` said): it couldn't be set aside either,
/// and saving over it would lose its jobs.
fn in_the_way(file: Option<&Path>, unreadable: bool) -> bool {
    unreadable && file.is_some_and(|file| !matches!(file.try_exists(), Ok(false)))
}

/// `view` as queue.json keeps it. A pause for a session the CLI couldn't
/// read isn't kept: the next job decides it again after a restart
/// (`QueueView::restored`), and a version of the app before it, not knowing
/// it, would take the whole file for unreadable.
fn saved_form(view: &QueueView) -> std::borrow::Cow<'_, QueueView> {
    if view.paused == Some(Paused::SessionUnreadable) {
        std::borrow::Cow::Owned(QueueView {
            paused: None,
            pause_reason: None,
            ..view.clone()
        })
    } else {
        std::borrow::Cow::Borrowed(view)
    }
}

/// Save `view` in `file`. Written to a temporary file first, which takes
/// the place of the last one only once the disk has it all (`sync_all`):
/// neither a reader nor a power cut finds half a queue.
#[cfg(test)]
fn write_saved(file: &Path, view: &QueueView) -> std::io::Result<()> {
    write_json(file, &serde_json::to_vec(&saved_form(view))?)
}

/// `json` into `file` through a temporary one, on disk before it takes the
/// place of the old: a reader (or a crash) never finds half.
pub(crate) fn write_json(file: &Path, json: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("json.tmp");
    let mut written = std::fs::File::create(&tmp)?;
    written.write_all(json)?;
    written.sync_all()?;
    drop(written);
    std::fs::rename(&tmp, file)
}

/// How often a queue that can't be saved is told again, while it lasts.
const UNSAVED_TOLD_EVERY: Duration = Duration::from_secs(60);

/// A save that failed isn't kept quiet: logged, and told to the window
/// (which shows a `library-warning` as it comes), as `tells_unsaved` says.
fn tell_unsaved(
    app: &AppHandle,
    unsaved: &Mutex<Option<std::time::Instant>>,
    saved: Result<(), String>,
) {
    let tell = tells_unsaved(
        &mut unsaved.lock().unwrap(),
        saved.is_err(),
        std::time::Instant::now(),
    );
    if let (true, Err(error)) = (tell, saved) {
        eprintln!("queue.json: {error}");
        let _ = app.emit(
            "library-warning",
            format!(
                "No se ha podido guardar la cola: {error}. Si Cúmulo se cierra así, al volver a abrirlo no estará como la dejas."
            ),
        );
    }
}

/// Whether a save that `failed` is told, `told` being when the last one
/// was (None: the last save worked). Every change of the queue saves it,
/// so one that keeps failing (a full disk) is told as it starts to, and
/// then every `UNSAVED_TOLD_EVERY`: the first time may be before the window
/// listens.
fn tells_unsaved(
    told: &mut Option<std::time::Instant>,
    failed: bool,
    now: std::time::Instant,
) -> bool {
    if !failed {
        *told = None;
        return false;
    }
    if told.is_some_and(|told| now.duration_since(told) < UNSAVED_TOLD_EVERY) {
        return false;
    }
    *told = Some(now);
    true
}

impl Queue {
    /// `<app data>/queue.json`, as it was left.
    pub fn load(app: &AppHandle) -> Self {
        let file = app
            .path()
            .app_data_dir()
            .ok()
            .map(|dir| dir.join("queue.json"));
        let (view, set_aside) = read_saved(file.as_deref());
        #[cfg(target_os = "ios")]
        let view = crate::ios_uploads::restored(app, view);
        let in_the_way = in_the_way(file.as_deref(), set_aside);
        let unsaved = Arc::new(Mutex::new(None));
        // A write that fails is told as `tell_if_unsaved` does, from the
        // writer's thread.
        let writer = file.clone().filter(|_| !in_the_way).map(|file| {
            let app = app.clone();
            let unsaved = unsaved.clone();
            SaveWriter::spawn(file, move |saved| tell_unsaved(&app, &unsaved, saved))
        });
        Self {
            view: Arc::new(Mutex::new(QueueView {
                started: Some(Instant::now()),
                ..view
            })),
            told: Arc::new(Mutex::new(Told::default())),
            file,
            running: Mutex::new(HashMap::new()),
            wake: tokio::sync::Notify::new(),
            set_aside,
            in_the_way,
            unsaved,
            writer,
        }
    }

    /// Whether the queue saved couldn't be read on start, and was set
    /// aside: what its jobs left on disk (their parts, their Photos
    /// exports) is not theirs to lose then, in case it is put back
    /// (`local_cache::prune_on_start`).
    pub fn set_aside(&self) -> bool {
        self.set_aside
    }

    pub fn view(&self) -> QueueView {
        self.view.lock().unwrap().clone()
    }

    /// Change the queue, save it, tell the frontend and wake the lanes.
    /// Saved and told with the lock held, so two changes can't land in the
    /// wrong order.
    /// Every job then follows the session's service (`QueueView::settle`):
    /// one running for another service's account is stopped, as a pause
    /// stops it.
    fn change<T>(&self, app: &AppHandle, f: impl FnOnce(&mut QueueView) -> T) -> T {
        self.change_with(f, |view, saved| {
            self.tell_if_unsaved(app, saved);
            self.tell(app, view);
        })
    }

    /// `change`, with `tell` telling how the queue is and how its save went.
    fn change_with<T>(
        &self,
        f: impl FnOnce(&mut QueueView) -> T,
        tell: impl FnOnce(&QueueView, Result<(), String>),
    ) -> T {
        let (result, stopped) = {
            let mut view = self.view.lock().unwrap();
            let (result, stopped) = view.change(Instant::now(), f);
            let saved = self.save(&view);
            tell(&view, saved);
            (result, stopped)
        };
        if !stopped.is_empty() {
            self.stop(&stopped);
            // A Photos item being exported stops exporting too.
            for id in &stopped {
                crate::photos::cancel_export(id);
            }
        }
        self.wake.notify_waiters();
        result
    }

    /// Tell the window how the queue is (`queue-changed`), under the queue's
    /// lock. At once; a big one (`BIG_QUEUE`), at most every `TELL_PAUSE`:
    /// a change within it is told at its end, with the queue as it is
    /// then. Each telling is of the queue as it is when told, so the
    /// window never gets an older one after a newer one.
    fn tell(&self, app: &AppHandle, view: &QueueView) {
        let app = app.clone();
        self.tell_with(
            view,
            Arc::new(move |view: &QueueView| {
                let _ = app.emit("queue-changed", view);
            }),
        );
    }

    /// `tell`, with `emit` doing the telling.
    fn tell_with(&self, view: &QueueView, emit: Arc<dyn Fn(&QueueView) + Send + Sync>) {
        let mut told = self.told.lock().unwrap();
        let since = told.at.map(|at| at.elapsed());
        if view.jobs.len() < BIG_QUEUE || since.is_none_or(|since| since >= TELL_PAUSE) {
            told.at = Some(Instant::now());
            emit(view);
            return;
        }
        if told.due {
            return;
        }
        told.due = true;
        let wait = TELL_PAUSE.saturating_sub(since.unwrap_or_default());
        let (queue, told) = (self.view.clone(), self.told.clone());
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            // The same order as `change`: the queue's lock, then this.
            let view = queue.lock().unwrap();
            let mut told = told.lock().unwrap();
            told.due = false;
            told.at = Some(Instant::now());
            emit(&view);
        });
    }

    /// The session's service, as the queue last heard it.
    pub fn session(&self) -> Option<Service> {
        self.view.lock().unwrap().session
    }

    /// The phone of that session, as the queue last heard it.
    pub fn session_phone(&self) -> Option<String> {
        self.view.lock().unwrap().session_phone.clone()
    }

    /// A `status` said the session is `service`'s: the jobs of another
    /// service wait for theirs (one running is stopped, its parts kept), and
    /// those waiting for this one go back to their place. Nothing is saved
    /// or said when nothing changes.
    pub fn set_session(&self, app: &AppHandle, service: Service, phone: Option<String>) {
        let changes = {
            let view = self.view.lock().unwrap();
            let mut after = view.clone();
            after.set_account(service, phone.clone());
            after.settle();
            after.jobs != view.jobs
        };
        if changes {
            self.change(app, |view| view.set_account(service, phone));
        } else {
            self.view.lock().unwrap().set_account(service, phone);
        }
    }

    /// Save `view` in the queue's file (`write_saved`), or say why not.
    fn save(&self, view: &QueueView) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if self.in_the_way {
            return Err(format!(
                "la que había guardada no se ha podido leer ni apartar, y no se escribe encima ({})",
                file.display()
            ));
        }
        // Under the caller's lock: the snapshot is in order; the disk
        // write is the writer thread's, and told from there if it fails.
        let json = serde_json::to_vec(&saved_form(view)).map_err(|error| error.to_string())?;
        if let Some(writer) = &self.writer {
            writer.save(json);
        }
        Ok(())
    }

    /// A save that failed isn't kept quiet: logged, and told to the window
    /// (which shows a `library-warning` as it comes), as often as
    /// `tells_unsaved` says.
    fn tell_if_unsaved(&self, app: &AppHandle, saved: Result<(), String>) {
        tell_unsaved(app, &self.unsaved, saved);
    }

    pub fn add(&self, app: &AppHandle, mut jobs: Vec<Job>) {
        // The user approved a sync's deletions as it was added.
        for job in &mut jobs {
            job.stamp_approval();
        }
        self.change(app, |view| view.add(jobs));
    }

    pub fn set_partials(&self, app: &AppHandle, id: &str, partials: Vec<PartialUpload>) {
        self.change(app, |view| {
            if let Some(job) = view.job_mut(id) {
                job.partials = partials;
            }
        });
    }

    /// See `Job::copy_before`.
    pub fn set_copy_before(&self, app: &AppHandle, id: &str, before: Vec<u64>) {
        self.change(app, |view| {
            if let Some(job) = view.job_mut(id) {
                job.copy_before = Some(before);
            }
        });
    }

    /// Keep what a folder move in parts has done (see `move_parts`).
    pub fn set_move_state(&self, app: &AppHandle, id: &str, state: crate::move_parts::MoveState) {
        self.change(app, |view| {
            if let Some(job) = view.job_mut(id) {
                job.move_state = Some(state);
            }
        });
    }

    fn stop(&self, ids: &[String]) {
        let running = self.running.lock().unwrap();
        for (job, handle) in running.values().flatten() {
            if ids.contains(job) {
                handle.abort();
            }
        }
    }

    /// The job `lane` may start now (`QueueView::next_beside`), and those
    /// that run beside it. None while one it was told to stop (paused,
    /// removed, of another account) hasn't ended: started again meanwhile,
    /// the same file would go up twice.
    fn next(&self, lane: Lane, at_once: usize) -> Option<(Job, Vec<Job>)> {
        let view = self.view.lock().unwrap();
        let next = view.next_beside(lane, at_once, Instant::now())?.clone();
        let beside: Vec<Job> = view.running(lane).cloned().collect();
        let stopping = self
            .running
            .lock()
            .unwrap()
            .get(&lane)
            .is_some_and(|runs| runs.iter().any(|(id, _)| beside.iter().all(|job| job.id != *id)));
        (!stopping).then_some((next, beside))
    }

    pub fn pause(&self, app: &AppHandle) {
        let stopped = self.change(app, QueueView::pause);
        self.stop(&stopped);
    }

    pub fn resume(&self, app: &AppHandle) {
        self.change(app, QueueView::resume);
    }

    /// See `QueueView::hold_uploads`. A Photos item being exported stops
    /// exporting too. Nothing is saved or said if nothing changes.
    #[cfg(target_os = "ios")]
    pub fn hold_uploads(&self, app: &AppHandle, running: bool) {
        let changes = {
            let view = self.view.lock().unwrap();
            !view.uploads_held
                || running
                    && view
                        .jobs
                        .iter()
                        .any(|job| job.lane() == Lane::Upload && job.state == JobState::Running)
        };
        if changes {
            let stopped = self.change(app, |view| view.hold_uploads(running));
            self.stop(&stopped);
            for id in &stopped {
                crate::photos::cancel_export(id);
            }
        }
    }

    /// See `QueueView::hold_auto`. As `hold_uploads`, nothing is saved or
    /// said if nothing changes.
    #[cfg(target_os = "ios")]
    pub fn hold_auto(&self, app: &AppHandle, held: bool) {
        if self.view.lock().unwrap().auto_held != held {
            let stopped = self.change(app, |view| view.hold_auto(held));
            self.stop(&stopped);
            for id in &stopped {
                crate::photos::cancel_export(id);
            }
        }
    }

    /// The uploads held go on.
    #[cfg(target_os = "ios")]
    pub fn release_uploads(&self, app: &AppHandle) {
        if self.view.lock().unwrap().uploads_held {
            self.change(app, |view| view.uploads_held = false);
        }
    }

    /// Until the queue changes: to be asked for before looking at it
    /// (`Notified::enable`), so that a change meanwhile isn't missed.
    #[cfg(target_os = "ios")]
    pub fn changed(&self) -> tokio::sync::futures::Notified<'_> {
        self.wake.notified()
    }

    /// What `look` makes of the queue, without a copy of it.
    #[cfg(target_os = "ios")]
    pub fn look<T>(&self, look: impl FnOnce(&QueueView) -> T) -> T {
        look(&self.view.lock().unwrap())
    }

    /// Wait (up to `patience`) until the queue as it is now is on disk: iOS
    /// may end the app right after.
    #[cfg(target_os = "ios")]
    pub fn flush(&self, patience: Duration) {
        if let Some(writer) = &self.writer {
            writer.flush(patience);
        }
    }

    /// Remove the jobs, and stop those that run. Returns them, with what
    /// they had half-uploaded, for the caller to clean up. Out of the queue
    /// first: a lane starting one just now sees that and stops it itself.
    pub fn remove(&self, app: &AppHandle, ids: &[String]) -> Vec<Job> {
        let jobs = self.change(app, |view| view.remove_many(ids));
        self.stop(ids);
        jobs
    }

    pub fn conflicts_answered(&self, app: &AppHandle, id: &str) {
        self.change(app, |view| view.conflicts_answered(id));
    }

    pub fn retry(&self, app: &AppHandle, ids: &[String]) -> usize {
        self.change(app, |view| view.retry(ids))
    }

    pub fn clear_finished(&self, app: &AppHandle) -> Vec<Job> {
        self.change(app, QueueView::clear_finished)
    }

    /// The removed jobs whose parts are still to clean up
    /// (`QueueView::cleanups`).
    pub fn cleanups(&self) -> Vec<Job> {
        self.view.lock().unwrap().cleanups.clone()
    }

    /// See `QueueView::cleaned`. Nothing is saved or said if it wasn't
    /// kept any more.
    pub fn cleaned(&self, app: &AppHandle, id: &str, partial: &PartialUpload) {
        let kept = self
            .cleanups()
            .iter()
            .any(|job| job.id == id && job.partials.contains(partial));
        if kept {
            self.change(app, |view| view.cleaned(id, partial));
        }
    }
}

/// A lane's look at whether the paths of the jobs waiting for their disk
/// are there. Made with the queue free and away from the lane: a disk that
/// doesn't answer (a network one, mounted but gone) holds whoever asks
/// about it, and whoever holds the queue then holds the window too.
#[derive(Default)]
struct DiskLook {
    /// One that hasn't answered yet: no other is made meanwhile.
    asked: Option<tokio::task::JoinHandle<Vec<PathBuf>>>,
}

impl DiskLook {
    /// The paths the jobs of `view` wait for that are there, as `exists`
    /// says. A look that takes longer than `DISK_ANSWER` isn't waited for:
    /// nothing is there for now, and a later call has its answer.
    async fn back(
        &mut self,
        view: &Mutex<QueueView>,
        exists: impl Fn(&Path) -> bool + Send + 'static,
    ) -> Vec<PathBuf> {
        let mut look = match self.asked.take() {
            Some(look) if look.is_finished() => look,
            Some(look) => {
                self.asked = Some(look);
                return Vec::new();
            }
            None => {
                let paths = view.lock().unwrap().waiting_paths();
                if paths.is_empty() {
                    return paths;
                }
                tokio::task::spawn_blocking(move || {
                    paths.into_iter().filter(|path| exists(path)).collect()
                })
            }
        };
        match tokio::time::timeout(DISK_ANSWER, &mut look).await {
            Ok(there) => there.unwrap_or_default(),
            Err(_) => {
                self.asked = Some(look);
                Vec::new()
            }
        }
    }
}

/// What the lanes need of the app. A trait so the tests can run a lane with
/// jobs of their own, with no app and no CLI (as `move_parts::MoveOps`).
pub(crate) trait LaneApp: Clone + Send + Sync + 'static {
    fn queue(&self) -> &Queue;
    /// `Queue::change`.
    fn change<T>(&self, f: impl FnOnce(&mut QueueView) -> T) -> T;
    /// Uploads that may run at once now, at most.
    fn uploads_at_once(&self) -> usize;
    /// Whether `job` is an upload light enough to run beside others: a
    /// single file that goes whole. `beside`: those running now. Asks the
    /// disk, so it may take as long as the disk does.
    fn light(&self, job: &Job, beside: &[Job]) -> bool;
    fn run(&self, job: &Job) -> impl Future<Output = Outcome> + Send;
    /// Tell the window that `job` ended as `outcome`.
    fn ended(&self, job: &Job, outcome: &Outcome);
    /// An upload found no connection (`Outcome::unreachable`, the iPhone's):
    /// the others wait too.
    fn unreachable(&self);
}

impl LaneApp for AppHandle {
    fn queue(&self) -> &Queue {
        &self.state::<crate::commands::AppState>().inner().queue
    }

    fn change<T>(&self, f: impl FnOnce(&mut QueueView) -> T) -> T {
        LaneApp::queue(self).change(self, f)
    }

    fn uploads_at_once(&self) -> usize {
        uploads_at_once(
            crate::cli::uploads_limited(),
            crate::transfer::asks_for_calm(),
        )
    }

    fn light(&self, job: &Job, beside: &[Job]) -> bool {
        match &job.spec {
            JobSpec::UploadPath {
                path,
                zip: false,
                sync: None,
                ..
            } => is_whole_file(Path::new(path)),
            // Each is copied to the disk first: they must all fit. One whose
            // size Photos doesn't say may be a long video.
            JobSpec::UploadPhoto { .. } => {
                job.size > 0
                    && crate::transfer::goes_whole(job.size)
                    && crate::commands::photos_fit(
                        self,
                        beside
                            .iter()
                            .chain([job])
                            .filter(|job| matches!(job.spec, JobSpec::UploadPhoto { .. }))
                            .map(|job| job.size),
                    )
            }
            _ => false,
        }
    }

    async fn run(&self, job: &Job) -> Outcome {
        crate::commands::run_job(self, job).await
    }

    fn unreachable(&self) {
        #[cfg(target_os = "ios")]
        crate::ios_uploads::unreachable(self);
    }

    fn ended(&self, job: &Job, outcome: &Outcome) {
        #[cfg(target_os = "ios")]
        if outcome.ok {
            crate::ios_backup::sent(job);
        }
        let _ = self.emit(
            "queue-job-finished",
            serde_json::json!({
                "id": job.id,
                "spec": job.spec,
                "ok": outcome.ok,
                "message": outcome.message,
                "session_expired": outcome.session_expired,
                "session_unreadable": outcome.session_unreadable,
                "other_service": outcome.other_service,
                "missing": outcome.missing,
                "detail": outcome.detail,
            }),
        );
    }
}

/// One at a time with a speed limit for uploads (`limited`: each CLI run
/// keeps to it by itself, and two would go at twice the limit), and while
/// O2 can't keep up (`calm`).
fn uploads_at_once(limited: bool, calm: bool) -> usize {
    if limited || calm { 1 } else { UPLOADS_AT_ONCE }
}

/// Whether `path` is a file that goes up whole: not a folder, nor one so
/// large that it may go in parts.
fn is_whole_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| meta.is_file() && crate::transfer::goes_whole(meta.len()))
}

/// `LaneApp::light`, asked away from the lane: a disk that doesn't answer
/// holds whoever asks. With no answer in `DISK_ANSWER`, the job goes alone.
async fn is_light<A: LaneApp>(app: &A, job: &Job, beside: Vec<Job>) -> bool {
    let look = {
        let (app, job) = (app.clone(), job.clone());
        tokio::task::spawn_blocking(move || app.light(&job, &beside))
    };
    matches!(tokio::time::timeout(DISK_ANSWER, look).await, Ok(Ok(true)))
}

/// Run `lane`'s jobs for as long as the app runs, started in order: one at
/// a time, or a few light uploads (`QueueView::next_beside`). The lane only
/// starts them; `end_job` sees to the end of each.
pub(crate) async fn run_lane<A: LaneApp>(app: A, lane: Lane) {
    let mut disks = DiskLook::default();
    // The next upload, once found not to be light: it waits for the others
    // to end, and isn't looked at again each time the queue changes.
    let mut heavy: Option<String> = None;
    loop {
        let queue = app.queue();
        // Listening before looking, so a job added meanwhile isn't missed.
        let woken = queue.wake.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        // Jobs waiting for their disk go back at their place once it's there.
        let back = disks.back(&queue.view, Path::exists).await;
        if !back.is_empty() {
            app.change(|view| {
                view.recheck_waiting(|path| back.iter().any(|there| there == path))
            });
        }
        let at_once = if lane == Lane::Upload {
            app.uploads_at_once()
        } else {
            1
        };
        let next = match queue.next(lane, at_once) {
            Some((job, beside)) => {
                let alone = beside.is_empty();
                let light = at_once > 1
                    && heavy.as_ref() != Some(&job.id)
                    && is_light(&app, &job, beside).await;
                heavy = (!light).then(|| job.id.clone());
                // Not even tried if it can't start: every change of the
                // queue wakes the lanes, this one too.
                if (light || alone) && !SHUTTING_DOWN.load(Ordering::SeqCst) {
                    app.change(|view| {
                        view.start_beside(lane, &job.id, light, at_once, Instant::now())
                    })
                } else {
                    None
                }
            }
            None => None,
        };
        let Some(job) = next else {
            // Nothing to do: wait to be woken (a job added, one that ended,
            // a resume…), and now and then look at the jobs waiting for
            // their disk.
            tokio::select! {
                _ = woken => {}
                _ = tokio::time::sleep(WAITING_RECHECK) => {}
            }
            continue;
        };
        // Its file or folder isn't there: it waits, and the rest go on.
        if let JobSpec::UploadPath { path, .. } = &job.spec
            && !Path::new(path).exists()
        {
            app.change(|view| view.finish(&job.id, &not_there()));
            continue;
        }
        // A job paused and resumed at once: its last run's CLI, asked to
        // stop, must be gone before it starts again, or both would send the
        // same file.
        crate::cli::stopped_runs_ended().await;
        let task = {
            let app = app.clone();
            let job = job.clone();
            tokio::spawn(async move { app.run(&job).await })
        };
        queue
            .running
            .lock()
            .unwrap()
            .entry(lane)
            .or_default()
            .push((job.id.clone(), task.abort_handle()));
        // A pause or a removal that came before it could be stopped.
        let still_running = queue
            .view
            .lock()
            .unwrap()
            .jobs
            .iter()
            .any(|j| j.id == job.id && j.state == JobState::Running);
        if !still_running {
            task.abort();
        }
        tokio::spawn(end_job(app.clone(), lane, job, task));
    }
}

/// Wait for `job`, which `lane` started as `task`, and note its end. Only
/// then is it out of `Queue::running`, for the lane to start another.
async fn end_job<A: LaneApp>(
    app: A,
    lane: Lane,
    job: Job,
    task: tokio::task::JoinHandle<Outcome>,
) {
    /// Two that end at once: the window hears of the end of each right
    /// after the change it made, before the other's.
    static ENDING: Mutex<()> = Mutex::new(());
    let result = task.await;
    {
        let _one = ENDING.lock().unwrap_or_else(|error| error.into_inner());
        match result {
            Ok(outcome) => {
                if ends_for_the_queue(&outcome) {
                    // Before the job goes back: the lane mustn't take it
                    // again at once.
                    if outcome.unreachable {
                        app.unreachable();
                    }
                    let kept = app.change(|view| view.finish(&job.id, &outcome));
                    // Back at its place, it isn't over: nothing more to tell.
                    if kept && !outcome.unreachable {
                        app.ended(&job, &outcome);
                    }
                }
            }
            // Stopped by a pause or a removal, which set its state.
            Err(err) if err.is_cancelled() => {}
            Err(_) => {
                let outcome = Outcome {
                    message: "Error interno al transferir".into(),
                    ..Outcome::default()
                };
                if ends_for_the_queue(&outcome) {
                    app.change(|view| view.finish(&job.id, &outcome));
                }
            }
        }
    }
    let queue = app.queue();
    if let Some(runs) = queue.running.lock().unwrap().get_mut(&lane) {
        runs.retain(|(id, _)| *id != job.id);
    }
    queue.wake.notify_waiters();
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeping_both_survives_a_restart_and_a_queue_without_it_still_reads() {
        let old: Job = serde_json::from_str(
            r#"{"id":"u1","spec":{"kind":"upload_path","path":"/disk/a.txt","folder_id":7,"folder_path":"/F"},"name":"a.txt","state":"queued"}"#,
        )
        .unwrap();
        assert_eq!(old.copy_before, None);
        assert!(!serde_json::to_string(&old).unwrap().contains("copy_before"));

        let mut job = old;
        if let JobSpec::UploadPath { on_conflict, .. } = &mut job.spec {
            *on_conflict = Some("duplicate".into());
        }
        job.copy_before = Some(vec![1, 2]);
        let back: Job = serde_json::from_str(&serde_json::to_string(&job).unwrap()).unwrap();
        assert_eq!(back, job);

        // A failed try keeps the note for «Reintentar»; a good one drops it.
        let mut view = QueueView {
            jobs: vec![back],
            ..QueueView::default()
        };
        view.jobs[0].state = JobState::Running;
        view.finish("u1", &Outcome::default());
        assert_eq!(view.retry(&["u1".into()]), 1);
        assert_eq!(view.jobs[0].copy_before, Some(vec![1, 2]));
        view.jobs[0].state = JobState::Running;
        let ok = Outcome {
            ok: true,
            ..Outcome::default()
        };
        view.finish("u1", &ok);
        assert_eq!(view.jobs[0].copy_before, None);
    }

    #[test]
    fn writer_keeps_order_and_flushes() {
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        let file = dir.join("queue.json");
        let writer = SaveWriter::spawn(file.clone(), |saved| assert_eq!(saved, Ok(())));
        for n in 0..200 {
            writer.save(format!("{{\"n\":{n}}}").into_bytes());
        }
        writer.flush(Duration::from_secs(5));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"n\":199}");
        assert!(!file.with_extension("json.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writer_reports_a_failed_write() {
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("queue.json.tmp")).unwrap();
        let (told, heard) = std::sync::mpsc::channel();
        let writer = SaveWriter::spawn(dir.join("queue.json"), move |saved| {
            let _ = told.send(saved);
        });
        writer.save(b"{}".to_vec());
        assert!(heard.recv_timeout(Duration::from_secs(5)).unwrap().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    use super::*;

    fn upload(id: &str, path: &str) -> Job {
        Job {
            id: id.into(),
            spec: JobSpec::UploadPath {
                path: path.into(),
                folder_id: None,
                folder_path: "/".into(),
                on_conflict: None,
                known_sha256: None,
                zip: false,
                sync: None,
            },
            name: id.into(),
            size: 0,
            state: JobState::Queued,
            message: String::new(),
            partials: Vec::new(),
            copy_before: None,
            conflicts: Vec::new(),
            move_state: None,
            service: None,
            phone: None,
            waits_for: None,
        }
    }

    fn download(id: &str) -> Job {
        Job {
            spec: JobSpec::DownloadFolder {
                id: 1,
                name: id.into(),
                dest: "/tmp".into(),
                update: false,
                delete: false,
                ext: Vec::new(),
            },
            ..upload(id, "/x")
        }
    }

    fn states(view: &QueueView) -> Vec<(String, JobState)> {
        view.jobs.iter().map(|j| (j.id.clone(), j.state)).collect()
    }

    #[test]
    fn several_leave_the_queue_at_once_and_none_starts_meanwhile() {
        let part = PartialUpload {
            name: "b.bin".into(),
            folder_id: None,
            folder_path: "/".into(),
            before: Vec::new(),
            size: 10,
        };
        let mut sent = upload("b", "/b");
        sent.partials = vec![part];
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), sent, upload("c", "/c"), download("d")],
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        let gone = view.remove_many(&["c", "b", "a", "otro"].map(String::from));
        // In the queue's order, as they were: the caller sees which ran.
        let states: Vec<_> = gone.iter().map(|job| (job.id.as_str(), job.state)).collect();
        assert_eq!(
            states,
            [
                ("a", JobState::Running),
                ("b", JobState::Queued),
                ("c", JobState::Queued),
            ]
        );
        assert_eq!(view.jobs.len(), 1);
        assert_eq!(view.cleanups, [gone[1].clone()], "what it sent in parts");
        assert!(view.start_next(Lane::Upload).is_none());
        assert!(view.remove_many(&[]).is_empty());
    }

    #[test]
    fn held_uploads_wait_at_their_place_and_nothing_else_does() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b"), download("c")],
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);

        // For a network: the one under way goes on, and no other starts.
        assert!(view.hold_uploads(false).is_empty());
        assert_eq!(view.jobs[0].state, JobState::Running);
        assert!(view.start_next(Lane::Upload).is_none());
        assert_eq!(view.start_next(Lane::Download).unwrap().id, "c");

        // iOS wants the app to stop: it goes back first, and isn't failed.
        assert_eq!(view.hold_uploads(true), ["a"]);
        assert_eq!(
            states(&view),
            [
                ("a".into(), JobState::Queued),
                ("b".into(), JobState::Queued),
                ("c".into(), JobState::Running),
            ]
        );
        assert_eq!(view.paused, None, "it isn't the user's pause");
        assert!(view.hold_uploads(true).is_empty(), "nothing else to stop");

        view.uploads_held = false;
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
    }

    #[test]
    fn a_hold_doesnt_end_the_users_pause_nor_outlives_the_app() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a")],
            ..QueueView::default()
        };
        view.pause();
        view.hold_uploads(true);
        view.uploads_held = false;
        assert_eq!(view.paused, Some(Paused::User));
        assert!(view.start_next(Lane::Upload).is_none());

        // Neither saved nor told: the iPhone works it out as it starts.
        view.resume();
        view.hold_uploads(false);
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("held"), "{json}");
        let mut back: QueueView = serde_json::from_str(&json).unwrap();
        assert!(back.start_next(Lane::Upload).is_some());
    }

    #[test]
    fn what_the_user_asks_for_goes_before_the_automatic_copy() {
        let auto = |id: &str| Job {
            spec: JobSpec::UploadPhoto {
                asset_id: id.into(),
                folder_id: None,
                folder_path: "/".into(),
                auto: true,
            },
            ..upload(id, "/x")
        };
        let ids = |view: &QueueView| -> Vec<String> {
            view.jobs.iter().map(|job| job.id.clone()).collect()
        };
        let mut view = QueueView::default();
        view.add(vec![upload("a", "/a"), auto("1"), auto("2"), auto("3")]);
        view.start_next(Lane::Upload);
        view.finish("a", &ok());
        // The one that has begun isn't overtaken.
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "1");
        view.add(vec![upload("b", "/b"), upload("c", "/c")]);
        view.add(vec![upload("d", "/d"), auto("4")]);
        assert_eq!(ids(&view), ["a", "1", "b", "c", "d", "2", "3", "4"]);
        // Held, only the user's go on; the one under way goes back.
        assert_eq!(view.hold_auto(true), ["1"]);
        for id in ["b", "c", "d"] {
            assert_eq!(view.start_next(Lane::Upload).unwrap().id, id);
            view.finish(id, &ok());
        }
        assert!(view.start_next(Lane::Upload).is_none());
        assert!(view.hold_auto(false).is_empty());
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "1");
        // Tried again, the user's doesn't wait for the copy either.
        view.add(vec![upload("e", "/e")]);
        view.finish("1", &Outcome::default());
        view.start_next(Lane::Upload);
        view.finish("e", &Outcome::default());
        view.retry(&["1".into(), "e".into()]);
        assert_eq!(ids(&view)[4..], ["e", "2", "3", "4", "1"]);
    }

    #[test]
    fn an_upload_cut_is_known_to_have_been_for_a_while() {
        let mut view = QueueView::default();
        view.jobs = vec![upload("a", "/a"), upload("b", "/b")];
        let start = Instant::now();
        let first = view.jobs[0].spec.clone();
        view.change(start, |view| view.start_next(Lane::Upload));
        assert_eq!(view.stopped_ago(&first, start), None);
        view.change(start, |view| view.hold_uploads(true));
        let later = start + Duration::from_secs(4);
        assert_eq!(view.stopped_ago(&first, later), Some(Duration::from_secs(4)));
        assert_eq!(view.stopped_ago(&view.jobs[1].spec, later), None);
    }

    #[test]
    fn an_upload_with_no_connection_goes_back_to_its_place() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b")],
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        view.jobs[0].message = "Subiendo…".into();
        let unreachable = Outcome {
            unreachable: true,
            message: "No hay conexión".into(),
            ..Outcome::default()
        };
        assert!(view.finish("a", &unreachable));
        assert_eq!(view.jobs[0].state, JobState::Queued);
        assert_eq!(view.jobs[0].message, "", "it hasn't failed");
        assert_eq!(view.paused, None);
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
    }

    #[test]
    fn a_sync_is_an_upload_that_says_how() {
        let sync: JobSpec = serde_json::from_str(
            r#"{"kind":"upload_path","path":"/d","folder_id":3,"folder_path":"/F","sync":{"delete":true,"delete_max":12}}"#,
        )
        .unwrap();
        assert!(matches!(
            &sync,
            JobSpec::UploadPath { sync: Some(spec), .. } if spec.delete && spec.delete_max == Some(12)
        ));
        assert_eq!(sync.lane(), Lane::Upload);
        // Older queues have none, and plain uploads don't write it.
        let plain: JobSpec = serde_json::from_str(
            r#"{"kind":"upload_path","path":"/d","folder_id":null,"folder_path":"/"}"#,
        )
        .unwrap();
        assert!(matches!(plain, JobSpec::UploadPath { sync: None, .. }));
        assert!(!serde_json::to_string(&plain).unwrap().contains("sync"));
    }

    #[test]
    fn a_job_of_some_types_keeps_them_and_one_without_writes_nothing() {
        // As 1.7.0 saved them: no types, and none written back.
        let saved = [
            r#"{"kind":"download_folder","id":15,"name":"Viaje","dest":"/tmp","update":true,"delete":true}"#,
            r#"{"kind":"upload_path","path":"/d","folder_id":3,"folder_path":"/F","on_conflict":null,"known_sha256":null,"sync":{"delete":false,"delete_max":null}}"#,
        ];
        for text in saved {
            let spec: JobSpec = serde_json::from_str(text).unwrap();
            assert!(!serde_json::to_string(&spec).unwrap().contains(r#""ext""#));
        }
        // With types, they are there again after reopening the app.
        let typed = [
            r#"{"kind":"download_folder","id":15,"name":"Viaje","dest":"/tmp","update":false,"delete":false,"ext":["jpg","mp4"]}"#,
            r#"{"kind":"upload_path","path":"/d","folder_id":3,"folder_path":"/F","sync":{"delete":false,"delete_max":null,"ext":["jpg","mp4"]}}"#,
        ];
        for text in typed {
            let spec: JobSpec = serde_json::from_str(text).unwrap();
            let again = serde_json::to_string(&spec).unwrap();
            assert!(again.contains(r#""ext":["jpg","mp4"]"#), "{again}");
            assert_eq!(serde_json::from_str::<JobSpec>(&again).unwrap(), spec);
        }
    }

    #[test]
    fn a_download_is_a_folder_mirror_or_a_label() {
        // A folder download from before mirrors has neither flag: it only
        // skips what is there, as before.
        let old: JobSpec = serde_json::from_str(
            r#"{"kind":"download_folder","id":15,"name":"Viaje","dest":"/tmp"}"#,
        )
        .unwrap();
        assert!(matches!(
            old,
            JobSpec::DownloadFolder {
                update: false,
                delete: false,
                ..
            }
        ));
        assert_eq!(old.lane(), Lane::Download);
        let mirror: JobSpec = serde_json::from_str(
            r#"{"kind":"download_folder","id":15,"name":"Viaje","dest":"/tmp","update":true,"delete":true}"#,
        )
        .unwrap();
        assert!(matches!(
            mirror,
            JobSpec::DownloadFolder {
                update: true,
                delete: true,
                ..
            }
        ));
        let label: JobSpec = serde_json::from_str(
            r#"{"kind":"download_label","label":"205","name":"Lisboa","dest":"/tmp"}"#,
        )
        .unwrap();
        assert!(matches!(
            label,
            JobSpec::DownloadLabel { ref label, .. } if label == "205"
        ));
        assert_eq!(label.lane(), Lane::Download);
    }

    #[test]
    fn a_zip_upload_is_an_upload_that_says_so() {
        // queue.json from before 0.5 has no `zip`.
        let old: JobSpec = serde_json::from_str(
            r#"{"kind":"upload_path","path":"/d","folder_id":null,"folder_path":"/"}"#,
        )
        .unwrap();
        assert!(matches!(old, JobSpec::UploadPath { zip: false, .. }));
        assert!(!serde_json::to_string(&old).unwrap().contains("zip"));
        let zip: JobSpec = serde_json::from_str(
            r#"{"kind":"upload_path","path":"/d","folder_id":7,"folder_path":"/b","zip":true}"#,
        )
        .unwrap();
        assert!(matches!(zip, JobSpec::UploadPath { zip: true, .. }));
        assert_eq!(zip.lane(), Lane::Upload);
        assert!(
            serde_json::to_string(&zip)
                .unwrap()
                .contains(r#""zip":true"#)
        );
    }

    #[test]
    fn runs_each_lane_in_order_of_addition() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), download("d"), upload("b", "/b")],
            paused: None,
            ..QueueView::default()
        };
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
        // One at a time per lane, but the lanes are apart.
        assert_eq!(view.start_next(Lane::Download).unwrap().id, "d");
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "b");
        assert!(view.start_next(Lane::Upload).is_none());
        let ok = Outcome {
            ok: true,
            message: "Carpeta completada".into(),
            ..Outcome::default()
        };
        view.finish("a", &ok);
        assert_eq!(view.jobs[0].state, JobState::Done);
        assert_eq!(view.jobs[0].message, "Carpeta completada");
    }

    #[test]
    fn pausing_puts_the_running_job_back_at_its_place() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b")],
            paused: None,
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        assert_eq!(view.pause(), ["a"]);
        assert!(view.start_next(Lane::Upload).is_none(), "paused");
        view.resume();
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
        // One that ended just as a pause came keeps what it did, and isn't
        // run again.
        view.pause();
        assert!(view.finish(
            "a",
            &Outcome {
                ok: true,
                ..Outcome::default()
            }
        ));
        assert_eq!(view.jobs[0].state, JobState::Done);
        view.resume();
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "b");
        // A removed one takes nothing.
        view.remove("b");
        assert!(!view.finish("b", &Outcome::default()));
    }

    #[test]
    fn a_session_that_ends_pauses_and_keeps_the_job() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a")],
            paused: None,
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        view.finish(
            "a",
            &Outcome {
                session_expired: true,
                ..Outcome::default()
            },
        );
        assert_eq!(view.paused, Some(Paused::Session));
        assert_eq!(view.jobs[0].state, JobState::Queued);
        // After a restart the next job decides again.
        assert_eq!(view.clone().restored().paused, None);
    }

    #[test]
    fn a_session_it_cant_read_pauses_without_failing_a_job() {
        // Many queued; both lanes run one when the keychain refuses.
        let mut jobs: Vec<Job> = (0..300).map(|n| upload(&format!("u{n}"), "/a")).collect();
        jobs.push(download("d"));
        let mut view = QueueView {
            jobs,
            ..QueueView::default()
        };
        let refused = Outcome {
            session_unreadable: true,
            message: "El llavero del sistema no ha dejado leer la sesión de O2: …".into(),
            ..Outcome::default()
        };
        view.start_next(Lane::Upload);
        view.start_next(Lane::Download);
        assert!(view.finish("u0", &refused));
        assert_eq!(view.paused, Some(Paused::SessionUnreadable));
        assert_eq!(view.pause_reason.as_deref(), Some(refused.message.as_str()));
        // Nothing else starts, and the other lane's job comes back too.
        assert!(view.start_next(Lane::Upload).is_none());
        assert!(view.finish("d", &refused));
        // Every job kept, at its place, none failed.
        assert_eq!(view.jobs.len(), 301);
        assert!(view.jobs.iter().all(|job| job.state == JobState::Queued));
        assert_eq!(view.jobs[0].id, "u0");
        assert_eq!(view.jobs[0].message, "");
        // The front gets why.
        let told = serde_json::to_value(&view).unwrap();
        assert_eq!(told["paused"], "session_unreadable");
        assert_eq!(told["pause_reason"], refused.message.as_str());
        // A login or a logout ends it; «Reanudar» too, with its reason.
        let paused = view.paused.unwrap();
        assert!(paused.ends_on_login() && paused.ends_on_logout());
        let mut resumed = view.clone();
        resumed.resume();
        assert_eq!((resumed.paused, &resumed.pause_reason), (None, &None));
        assert_eq!(resumed.start_next(Lane::Upload).unwrap().id, "u0");
        // A restart decides again, and queue.json doesn't keep it (an
        // older app wouldn't read it).
        assert_eq!(view.clone().restored().paused, None);
        let saved = serde_json::to_value(saved_form(&view)).unwrap();
        assert_eq!(saved["paused"], serde_json::Value::Null);
        assert_eq!(saved["jobs"].as_array().unwrap().len(), 301);
        // Another pause isn't ended by a logout, nor the user's by a login.
        assert!(Paused::Session.ends_on_login() && !Paused::Session.ends_on_logout());
        assert!(!Paused::User.ends_on_login() && !Paused::User.ends_on_logout());
        // A user's pause keeps its kind: a job ending so goes back to wait.
        let mut user = QueueView {
            jobs: vec![upload("a", "/a")],
            ..QueueView::default()
        };
        user.start_next(Lane::Upload);
        user.pause();
        user.finish("a", &refused);
        assert_eq!((user.paused, &user.pause_reason), (Some(Paused::User), &None));
        assert_eq!(user.jobs[0].state, JobState::Queued);
    }

    #[test]
    fn a_missing_disk_waits_and_comes_back() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/Volumes/Off/a"), upload("b", "/b")],
            paused: None,
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        view.finish(
            "a",
            &Outcome {
                missing: true,
                ..Outcome::default()
            },
        );
        assert_eq!(view.jobs[0].state, JobState::Waiting);
        assert!(view.jobs[0].message.contains("/Volumes/Off/a"));
        // The others go on meanwhile.
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "b");
        assert!(!view.recheck_waiting(|_| false));
        assert!(view.recheck_waiting(|p| p == Path::new("/Volumes/Off/a")));
        assert_eq!(view.jobs[0].state, JobState::Queued);
    }

    #[tokio::test]
    async fn a_disk_is_asked_with_the_queue_free_and_not_waited_for() {
        let mut waiting = upload("a", "/Volumes/Off/a");
        waiting.state = JobState::Waiting;
        // One waiting for a session of its service waits for no disk.
        let mut other = upload("s", "/Volumes/Off/s");
        other.wait_for_its_service(false);
        let view = std::sync::Arc::new(Mutex::new(QueueView {
            jobs: vec![waiting, other, upload("b", "/b")],
            ..QueueView::default()
        }));
        let path = PathBuf::from("/Volumes/Off/a");
        assert_eq!(view.lock().unwrap().waiting_paths(), [path.clone()]);
        // Asked with the queue free: the window, which needs it, isn't held
        // for as long as the disk takes to answer.
        let mut disks = DiskLook::default();
        let queue = view.clone();
        let back = disks.back(&view, move |_| queue.try_lock().is_ok()).await;
        assert_eq!(back, [path.clone()]);
        // A disk that doesn't answer isn't waited for, nor asked again
        // meanwhile; what it says in the end is had then.
        let (answer, answered) = std::sync::mpsc::channel::<()>();
        let asked = std::time::Instant::now();
        let back = disks.back(&view, move |_| answered.recv().is_ok()).await;
        assert!(back.is_empty() && asked.elapsed() >= DISK_ANSWER);
        let again = std::time::Instant::now();
        assert!(disks.back(&view, |_| true).await.is_empty());
        assert!(again.elapsed() < DISK_ANSWER);
        answer.send(()).unwrap();
        while !disks.asked.as_ref().unwrap().is_finished() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(disks.back(&view, |_| false).await, [path]);
        // With none waiting, no disk is asked.
        view.lock().unwrap().jobs.clear();
        assert!(disks.back(&view, |_| true).await.is_empty());
        assert!(disks.asked.is_none());
    }

    #[test]
    fn retry_goes_to_the_end_and_remove_takes_any() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b"), upload("c", "/c")],
            paused: None,
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        view.finish("a", &Outcome::default()); // failed
        assert_eq!(view.retry(&["a".into(), "b".into()]), 1, "only failed jobs");
        assert_eq!(
            states(&view),
            [
                ("b".into(), JobState::Queued),
                ("c".into(), JobState::Queued),
                ("a".into(), JobState::Queued),
            ]
        );
        assert_eq!(view.remove("c").unwrap().id, "c");
        assert!(view.remove("zz").is_none());
        view.start_next(Lane::Upload);
        view.finish(
            "b",
            &Outcome {
                ok: true,
                ..Outcome::default()
            },
        );
        view.clear_finished();
        assert_eq!(states(&view), [("a".into(), JobState::Queued)]);
    }

    /// What `Queue::change` does after each change.
    fn changed(view: &mut QueueView, f: impl FnOnce(&mut QueueView)) -> Vec<String> {
        f(view);
        view.settle()
    }

    #[test]
    fn jobs_of_another_service_wait_and_are_never_dropped() {
        // 150 uploads queued by 1.0.x (no service: O2 Cloud's), and more
        // finished than the queue keeps.
        let mut view = QueueView::default();
        for i in 0..MAX_FINISHED + 20 {
            let mut done = upload(&format!("done{i}"), "/a");
            done.state = JobState::Done;
            view.jobs.push(done);
        }
        for i in 0..150 {
            view.jobs.push(upload(&format!("j{i}"), "/a"));
        }
        let mut old: QueueView = serde_json::from_slice(&serde_json::to_vec(&view).unwrap()).unwrap();
        old = old.restored();
        // A Movistar Cloud session: none runs, none fails, none goes.
        let stopped = changed(&mut old, |view| view.set_session(Service::Movistar));
        assert!(stopped.is_empty());
        let waiting: Vec<&Job> = old.jobs.iter().filter(|job| job.waits_for_service()).collect();
        assert_eq!(waiting.len(), 150);
        assert!(waiting.iter().all(|job| job.waits_for == Some(Service::O2)));
        assert_eq!(
            waiting[0].message,
            "Espera a una sesión de O2 Cloud: seguirá sola al iniciarla."
        );
        assert!(old.jobs.iter().all(|job| job.state != JobState::Failed));
        assert_eq!(old.start_next(Lane::Upload), None);
        // A Movistar Cloud job added meanwhile runs, and as the queue
        // forgets old finished jobs it never forgets a waiting one.
        let mut movistar = upload("m", "/b");
        movistar.service = Some(Service::Movistar);
        changed(&mut old, |view| view.jobs.push(movistar));
        let next = old.start_next(Lane::Upload).unwrap();
        assert_eq!(next.id, "m");
        old.finish(
            "m",
            &Outcome {
                ok: true,
                ..Outcome::default()
            },
        );
        assert_eq!(old.jobs.iter().filter(|job| job.waits_for_service()).count(), 150);
        assert_eq!(old.jobs.iter().filter(|job| job.finished()).count(), MAX_FINISHED);
        // Saved and read again as such (the app quit meanwhile).
        let mut again: QueueView = serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
        again = again.restored();
        assert_eq!(again.jobs.iter().filter(|job| job.waits_for_service()).count(), 150);
        // Back to O2 Cloud: all of them run, in their order.
        changed(&mut again, |view| view.set_session(Service::O2));
        assert!(again.jobs.iter().all(|job| job.waits_for.is_none()));
        let mut ran = Vec::new();
        while let Some(job) = again.start_next(Lane::Upload) {
            ran.push(job.id.clone());
            again.finish(
                &job.id,
                &Outcome {
                    ok: true,
                    ..Outcome::default()
                },
            );
            again.settle();
        }
        assert_eq!(ran, (0..150).map(|i| format!("j{i}")).collect::<Vec<_>>());
        assert!(again.jobs.iter().all(|job| job.state == JobState::Done));
    }

    #[test]
    fn an_end_after_the_switch_doesnt_pause_the_new_service_and_counts() {
        // An O2 job running when the session became Movistar's: set aside.
        let mut view = QueueView {
            jobs: vec![upload("o2", "/a"), upload("done-o2", "/b")],
            ..QueueView::default()
        };
        let mut movistar = upload("m", "/c");
        movistar.service = Some(Service::Movistar);
        view.jobs.push(movistar);
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "o2");
        changed(&mut view, |view| view.set_session(Service::Movistar));
        assert!(view.job_mut("o2").unwrap().waits_for_service());
        // Its run then ends with O2's session expired: that's O2's, not
        // Movistar's, so the queue isn't paused and Movistar's job runs.
        assert!(!view.finish(
            "o2",
            &Outcome {
                session_expired: true,
                ..Outcome::default()
            },
        ));
        assert_eq!(view.paused, None);
        assert!(view.job_mut("o2").unwrap().waits_for_service());
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "m");
        // One that did finish as the switch came counts as done: it isn't
        // uploaded again when O2's session is back.
        let mut view = QueueView {
            jobs: vec![upload("o2", "/a")],
            ..QueueView::default()
        };
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "o2");
        changed(&mut view, |view| view.set_session(Service::Movistar));
        assert!(view.finish(
            "o2",
            &Outcome {
                ok: true,
                message: "Subido".into(),
                ..Outcome::default()
            },
        ));
        let job = view.job_mut("o2").unwrap();
        assert_eq!((job.state, job.waits_for), (JobState::Done, None));
    }

    #[test]
    fn a_switch_while_a_job_runs_stops_it_and_it_waits_with_its_parts() {
        let mut view = QueueView {
            jobs: vec![upload("big", "/a"), upload("next", "/b"), download("d")],
            ..QueueView::default()
        };
        changed(&mut view, |view| view.set_session(Service::O2));
        let running = view.start_next(Lane::Upload).unwrap();
        assert_eq!(running.id, "big");
        view.jobs[0].partials = vec![PartialUpload {
            name: "big.iso".into(),
            folder_id: Some(7),
            folder_path: "/a".into(),
            before: vec![],
            size: 5_000_000_000,
        }];
        // A login to Movistar Cloud (here or in a terminal): stopped as a
        // pause stops it, waiting, its parts kept; the rest wait too.
        let stopped = changed(&mut view, |view| view.set_session(Service::Movistar));
        assert_eq!(stopped, ["big"]);
        assert!(
            view.jobs
                .iter()
                .all(|job| job.waits_for_service() && job.waits_for == Some(Service::O2))
        );
        assert_eq!(view.jobs[0].partials.len(), 1);
        // Its run then ends as refused: it stays as it is.
        assert!(!view.finish(
            "big",
            &Outcome {
                other_service: true,
                ..Outcome::default()
            }
        ));
        // Back to O2 Cloud: at their place again, the first one first.
        changed(&mut view, |view| view.set_session(Service::O2));
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "big");
        assert_eq!(view.start_next(Lane::Download).unwrap().id, "d");
        assert_eq!(view.jobs[0].partials.len(), 1);
    }

    fn ok() -> Outcome {
        Outcome {
            ok: true,
            ..Outcome::default()
        }
    }

    #[test]
    fn a_job_of_one_phone_waits_for_its_own_account_of_the_same_service() {
        let mut job = upload("a", "/a");
        job.phone = Some("600000001".into());
        let mut view = QueueView {
            jobs: vec![job],
            ..QueueView::default()
        };
        // The session is the other phone's, of the same service: it waits,
        // not failed, and nothing runs.
        changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000002".into()))
        });
        assert!(view.jobs[0].waits_for_service());
        assert_eq!(view.jobs[0].waits_for, Some(Service::O2));
        assert_eq!(view.jobs[0].message, account_wait_message(Service::O2));
        assert_ne!(view.jobs[0].message, service_wait_message(Service::O2));
        assert_eq!(view.jobs[0].phone.as_deref(), Some("600000001"));
        assert_eq!(view.start_next(Lane::Upload), None);
        // Its own phone is back: it runs.
        changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000001".into()))
        });
        assert_eq!(view.jobs[0].waits_for, None);
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
    }

    #[test]
    fn a_running_job_is_stopped_when_the_session_is_another_phones() {
        let mut job = upload("a", "/a");
        job.phone = Some("600000001".into());
        let mut view = QueueView {
            jobs: vec![job],
            ..QueueView::default()
        };
        changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000001".into()))
        });
        view.start_next(Lane::Upload);
        let stopped = changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000002".into()))
        });
        assert_eq!(stopped, vec!["a".to_string()]);
        assert!(view.jobs[0].waits_for_service());
    }

    #[test]
    fn a_run_refused_for_the_phone_it_ran_with_says_the_account_waits() {
        let mut job = upload("a", "/a");
        job.phone = Some("600000001".into());
        let mut view = QueueView {
            jobs: vec![job],
            ..QueueView::default()
        };
        changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000001".into()))
        });
        view.start_next(Lane::Upload);
        // Its run found a session it can't use, the queue's own idea of it
        // being the other phone's.
        view.set_account(Service::O2, Some("600000002".into()));
        assert!(view.finish(
            "a",
            &Outcome {
                other_service: true,
                ..Outcome::default()
            }
        ));
        assert_eq!(view.jobs[0].message, account_wait_message(Service::O2));
        assert_eq!((view.session, view.session_phone.clone()), (None, None));
    }

    #[test]
    fn a_job_with_no_phone_runs_under_any_phone_of_its_service_and_keeps_it() {
        // From an old queue.json: no phone saved.
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b")],
            ..QueueView::default()
        };
        assert_eq!(view.jobs[0].phone, None);
        changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000002".into()))
        });
        assert!(view.jobs.iter().all(|job| job.waits_for.is_none()));
        // It took the first phone seen, and keeps it from then on.
        assert_eq!(view.jobs[0].phone.as_deref(), Some("600000002"));
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
        view.finish("a", &ok());
        changed(&mut view, |view| {
            view.set_account(Service::O2, Some("600000001".into()))
        });
        assert!(view.jobs[1].waits_for_service());
        // A session that says no phone contradicts nothing.
        changed(&mut view, |view| view.set_account(Service::O2, None));
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "b");
    }

    #[test]
    fn the_phone_of_a_job_is_saved_only_when_there_is_one() {
        let mut job = upload("a", "/a");
        job.phone = Some("600000001".into());
        let view = QueueView {
            jobs: vec![job, upload("b", "/b")],
            ..QueueView::default()
        };
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["jobs"][0]["phone"], "600000001");
        assert!(json["jobs"][1].get("phone").is_none());
        assert!(json.get("session_phone").is_none());
        // A queue.json from before it reads, with no phone.
        let old: QueueView = serde_json::from_str(QUEUE_0_5_6).unwrap();
        assert!(old.jobs.iter().all(|job| job.phone.is_none()));
        let again: QueueView = serde_json::from_value(json).unwrap();
        assert_eq!(again.jobs[0].phone.as_deref(), Some("600000001"));
        assert_eq!(again.jobs[1].phone, None);
    }

    #[test]
    fn phones_contradict_only_when_both_are_known_and_differ() {
        assert!(phones_fit(Some("600000001"), Some("600000001")));
        assert!(!phones_fit(Some("600000001"), Some("600000002")));
        assert!(phones_fit(None, Some("600000001")));
        assert!(phones_fit(Some("600000001"), None));
        assert!(phones_fit(None, None));
    }

    #[test]
    fn a_job_its_run_finds_with_another_services_session_waits() {
        // The app thought the session was O2 Cloud's; the CLI said it is
        // the other's (a login in a terminal). It waits, not failed, and
        // the queue no longer trusts what it knew: the next `status` says.
        let mut view = QueueView {
            jobs: vec![upload("a", "/a")],
            ..QueueView::default()
        };
        changed(&mut view, |view| view.set_session(Service::O2));
        view.start_next(Lane::Upload);
        assert!(view.finish(
            "a",
            &Outcome {
                other_service: true,
                message: "La sesión de O2 ha caducado.".into(),
                ..Outcome::default()
            }
        ));
        assert!(view.jobs[0].waits_for_service());
        assert_eq!(view.paused, None);
        assert_eq!(view.session, None);
        view.settle();
        assert_eq!(view.start_next(Lane::Upload), None);
        // A `status` that says O2 Cloud (back already): it goes on.
        changed(&mut view, |view| view.set_session(Service::O2));
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "a");
    }

    #[test]
    fn added_or_retried_for_another_service_it_waits() {
        let mut view = QueueView::default();
        changed(&mut view, |view| view.set_session(Service::Movistar));
        // Added by a window still showing O2 Cloud's account.
        let mut failed = upload("f", "/f");
        failed.state = JobState::Failed;
        changed(&mut view, |view| {
            view.jobs.push(upload("a", "/a"));
            view.jobs.push(failed);
        });
        assert!(view.jobs[0].waits_for_service());
        assert_eq!(view.jobs[1].state, JobState::Failed);
        // «Reintentar» on a failed O2 Cloud job: it waits for O2 Cloud.
        changed(&mut view, |view| {
            view.retry(&["f".to_string()]);
        });
        assert!(view.jobs.iter().all(|job| job.waits_for_service()));
        // Its disk being back doesn't make it run with this session.
        assert!(!view.clone().recheck_waiting(|_| true));
        // A pause and a resume don't either.
        changed(&mut view, |view| {
            view.pause();
            view.resume();
        });
        assert_eq!(view.start_next(Lane::Upload), None);
    }

    #[test]
    fn what_1_1_0_failed_for_another_service_waits() {
        let mut old = upload("a", "/a");
        old.state = JobState::Failed;
        old.message = "Es de O2 Cloud, y la sesión es de Movistar Cloud: inicia sesión en O2 \
                       Cloud y pulsa «Reintentar», o quítala."
            .into();
        let mut other = upload("b", "/b");
        other.state = JobState::Failed;
        other.message = "No se ha podido".into();
        let view = QueueView {
            jobs: vec![old, other],
            ..QueueView::default()
        }
        .restored();
        assert!(view.jobs[0].waits_for_service());
        assert_eq!(view.jobs[0].waits_for, Some(Service::O2));
        assert_eq!(view.jobs[1].state, JobState::Failed);
        // Written only when there is one.
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["jobs"][0]["waits_for"], "o2");
        assert!(json["jobs"][1].get("waits_for").is_none());
        assert!(json.get("session").is_none());
    }

    #[test]
    fn keeps_a_bounded_number_of_finished_jobs() {
        let mut view = QueueView::default();
        for i in 0..MAX_FINISHED + 5 {
            view.jobs.push(upload(&format!("ok{i}"), "/a"));
        }
        view.jobs.push(upload("bad", "/a"));
        view.jobs.push(upload("next", "/a"));
        // The first and "bad" fail; the rest go well.
        while let Some(job) = view.start_next(Lane::Upload) {
            if job.id == "next" {
                break;
            }
            let outcome = Outcome {
                ok: job.id != "ok0" && job.id != "bad",
                ..Outcome::default()
            };
            view.finish(&job.id, &outcome);
        }
        let done = view
            .jobs
            .iter()
            .filter(|job| job.state == JobState::Done)
            .count();
        assert_eq!(done, MAX_FINISHED);
        // The oldest that went well went first; the failures stay, and
        // take no room from those that went well.
        let state_of = |id: &str| {
            view.jobs
                .iter()
                .find(|job| job.id == id)
                .map(|job| job.state)
        };
        assert_eq!(state_of("ok0"), Some(JobState::Failed));
        assert_eq!(state_of("bad"), Some(JobState::Failed));
        assert_eq!(state_of("ok4"), None);
        assert_eq!(state_of("ok5"), Some(JobState::Done));
        assert_eq!(state_of("next"), Some(JobState::Running));
    }

    #[test]
    fn a_failed_job_is_never_forgotten_by_itself() {
        // Many added at once, one job each, and all fail (a full disk).
        let mut view = QueueView::default();
        for i in 0..4 * MAX_FINISHED {
            view.jobs.push(upload(&format!("bad{i}"), "/a"));
        }
        while let Some(job) = view.start_next(Lane::Upload) {
            view.finish(&job.id, &Outcome::default());
        }
        let failed = |view: &QueueView| {
            view.jobs
                .iter()
                .filter(|job| job.state == JobState::Failed)
                .map(|job| job.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(failed(&view).len(), 4 * MAX_FINISHED);
        // Nor as others go well after them, which are kept as ever.
        for i in 0..MAX_FINISHED + 5 {
            view.jobs.push(upload(&format!("ok{i}"), "/a"));
        }
        while let Some(job) = view.start_next(Lane::Upload) {
            let ok = Outcome {
                ok: true,
                ..Outcome::default()
            };
            view.finish(&job.id, &ok);
        }
        assert_eq!(view.jobs.len(), 5 * MAX_FINISHED);
        assert_eq!(view.jobs.last().unwrap().id, format!("ok{}", MAX_FINISHED + 4));
        // «Reintentar las fallidas» has every one of them to retry.
        let all = failed(&view);
        assert_eq!(all.len(), 4 * MAX_FINISHED);
        assert_eq!(view.retry(&all), 4 * MAX_FINISHED);
    }

    #[test]
    fn parts_another_job_may_resume_from_stay() {
        let partial = PartialUpload {
            name: "big.mkv".into(),
            folder_id: Some(7),
            folder_path: "/F".into(),
            before: vec![],
            size: 10,
        };
        let mut removed = upload("a", "/disk/big.mkv");
        if let JobSpec::UploadPath { folder_id, .. } = &mut removed.spec {
            *folder_id = Some(7);
        }
        let mut view = QueueView::default();
        assert!(!view.partial_in_use(&partial, &removed));
        // The same file again, to the same folder.
        let mut again = removed.clone();
        again.id = "b".into();
        view.jobs.push(again.clone());
        assert!(view.partial_in_use(&partial, &removed));
        // Once that one is done, the parts are its file's (see trash_partial).
        view.jobs[0].state = JobState::Done;
        assert!(!view.partial_in_use(&partial, &removed));
        // A folder upload that is sending that same file.
        let mut folder = upload("c", "/disk");
        folder.partials = vec![partial.clone()];
        view.jobs.push(folder);
        assert!(view.partial_in_use(&partial, &removed));
        // A folder upload that will go into that folder.
        let mut view = QueueView::default();
        let mut disk = upload("e", "/disk/Pelis");
        if let JobSpec::UploadPath { folder_path, .. } = &mut disk.spec {
            *folder_path = "/".into();
        }
        view.jobs.push(disk);
        let inside = PartialUpload {
            folder_path: "/Pelis/2024".into(),
            ..partial.clone()
        };
        assert!(view.partial_in_use(&inside, &removed));
        let elsewhere = PartialUpload {
            folder_path: "/Pelis2".into(),
            ..partial.clone()
        };
        assert!(!view.partial_in_use(&elsewhere, &removed));
        // Another file to the same folder doesn't touch them.
        let mut view = QueueView::default();
        let mut other = upload("d", "/disk/other.mkv");
        if let JobSpec::UploadPath { folder_id, .. } = &mut other.spec {
            *folder_id = Some(7);
        }
        view.jobs.push(other);
        assert!(!view.partial_in_use(&partial, &removed));
    }

    #[test]
    fn a_failed_upload_keeps_its_parts_to_clean_up() {
        let mut view = QueueView::default();
        let mut job = upload("a", "/a");
        job.partials = vec![PartialUpload {
            name: "a".into(),
            folder_id: None,
            folder_path: "/".into(),
            before: vec![1],
            size: 10,
        }];
        view.jobs.push(job);
        view.start_next(Lane::Upload);
        view.finish("a", &Outcome::default());
        assert_eq!(view.jobs[0].partials.len(), 1);
        // «Limpiar terminadas» leaves it, though the window that asked may
        // not have known it failed: its parts go only with a removal.
        assert!(view.clear_finished().is_empty());
        assert_eq!(view.jobs.len(), 1);
        let removed = view.remove("a").unwrap();
        assert_eq!(removed.partials.len(), 1);
        assert!(view.jobs.is_empty());
    }

    #[test]
    fn a_removed_jobs_parts_are_kept_in_mind_until_cleaned_up() {
        let partial = |name: &str| PartialUpload {
            name: name.into(),
            folder_id: Some(7),
            folder_path: "/F".into(),
            before: vec![1],
            size: 10,
        };
        let mut job = upload("a", "/disk/Videos");
        job.service = Some(Service::Movistar);
        job.partials = vec![partial("a.bin"), partial("b.bin")];
        let mut view = QueueView {
            jobs: vec![job, upload("c", "/c")],
            ..QueueView::default()
        };
        // One that sent nothing in parts leaves nothing behind.
        view.remove("c");
        assert!(view.cleanups.is_empty());
        // Out of the queue, and noted with what it sent, and in whose account.
        let removed = view.remove("a").unwrap();
        assert!(view.jobs.is_empty());
        assert_eq!(view.cleanups, [removed]);
        // Through a restart too (there was no session to trash them with).
        let saved = serde_json::to_vec(&saved_form(&view)).unwrap();
        let mut back = serde_json::from_slice::<QueueView>(&saved)
            .unwrap()
            .restored();
        assert_eq!(back.cleanups, view.cleanups);
        assert_eq!(back.cleanups[0].service(), Service::Movistar);
        // One file's parts in the trash: the other's are still to go.
        back.cleaned("a", &partial("a.bin"));
        assert_eq!(back.cleanups[0].partials, [partial("b.bin")]);
        back.cleaned("zz", &partial("b.bin"));
        assert_eq!(back.cleanups.len(), 1);
        back.cleaned("a", &partial("b.bin"));
        assert!(back.cleanups.is_empty());
        // With none it is written as 1.2.0 wrote it, and 1.2.0's queue.json,
        // which has none, reads.
        assert!(!serde_json::to_string(&back).unwrap().contains("cleanups"));
        let old: QueueView = serde_json::from_str(
            r#"{"jobs":[{"id":"u1","spec":{"kind":"upload_path","path":"/disk/a.bin","folder_id":7,"folder_path":"/F","on_conflict":null,"known_sha256":null},"name":"a.bin","size":10,"state":"failed","message":"No se ha podido","partials":[{"name":"a.bin","folder_id":7,"folder_path":"/F","before":[],"size":10}],"service":"o2"}],"paused":null,"pause_reason":null}"#,
        )
        .unwrap();
        assert_eq!((old.jobs.len(), old.cleanups.len()), (1, 0));
    }

    #[test]
    fn parts_left_for_another_job_go_once_that_one_is_removed_too() {
        let partial = PartialUpload {
            name: "a.bin".into(),
            folder_id: None,
            folder_path: "/".into(),
            before: vec![],
            size: 10,
        };
        // The same file queued twice; the first sent parts and is removed:
        // they stay, for the second may carry on from them.
        let mut first = upload("a", "/disk/a.bin");
        first.partials = vec![partial.clone()];
        let mut view = QueueView {
            jobs: vec![first, upload("b", "/disk/a.bin")],
            ..QueueView::default()
        };
        view.remove("a");
        let left = view.cleanups[0].clone();
        assert!(view.partial_in_use(&partial, &left));
        // The second is removed before it ran (nothing of its own to clean
        // up): the first's parts are still noted, and nobody's to resume.
        view.remove("b");
        assert_eq!(view.cleanups, [left.clone()]);
        assert!(!view.partial_in_use(&partial, &left));
    }

    /// A queue.json as 0.5.6 (CLI 1.9.1) wrote it, made up for the test:
    /// what an upload in parts had sent, conflicts as the 1.x CLI described
    /// them (its `file` event: `cloud` with `id` or `parts`), a sync, a
    /// zip, a Photos item, downloads.
    const QUEUE_0_5_6: &str = r#"{"jobs":[
        {"id":"u1","spec":{"kind":"upload_path","path":"/Volumes/Externo/Videos/clip.mov","folder_id":11,"folder_path":"/Videos","on_conflict":null,"known_sha256":null},"name":"clip.mov","size":5368709120,"state":"running","message":"Subiendo clip.mov (el CLI lo trocea)…","partials":[{"name":"clip.mov","folder_id":11,"folder_path":"/Videos","before":[101],"size":5368709120}]},
        {"id":"u2","spec":{"kind":"upload_path","path":"/Volumes/Externo/Docs/informe.pdf","folder_id":12,"folder_path":"/Docs","on_conflict":null,"known_sha256":"9834876dcfb05cb167a5c24953eba58c4ac89b1adf57f28f2f9d09af107ee8f0"},"name":"informe.pdf","size":1000,"state":"failed","message":"Hay otra versión en O2: elige qué hacer","partials":[],"conflicts":[{"event":"file","local":"/Volumes/Externo/Docs/informe.pdf","name":"informe.pdf","folderid":12,"size":1000,"modified":"2026-11-30T10:00:00Z","skipped":true,"action":"conflict","cloud":{"size":900,"modified":"2026-11-01T09:00:00Z","id":555}}]},
        {"id":"u3","spec":{"kind":"upload_path","path":"/Volumes/Externo/Album","folder_id":null,"folder_path":"/","on_conflict":null,"known_sha256":null,"zip":true},"name":"Album.zip","size":0,"state":"failed","message":"Hay otra versión en O2: elige qué hacer","partials":[],"conflicts":[{"event":"file","local":"/Volumes/Externo/Album","zip":true,"name":"Album.zip","folderid":1,"size":20000,"modified":null,"skipped":true,"action":"conflict","cloud":{"size":19000,"modified":null,"parts":[31,32]}}]},
        {"id":"u4","spec":{"kind":"upload_path","path":"/Volumes/Externo/Fotos","folder_id":13,"folder_path":"/Fotos","on_conflict":null,"known_sha256":null,"sync":{"delete":true,"delete_max":3}},"name":"Fotos","size":0,"state":"queued","message":"","partials":[]},
        {"id":"u5","spec":{"kind":"upload_path","path":"/Volumes/Externo/b.txt","folder_id":12,"folder_path":"/Docs","on_conflict":"overwrite","known_sha256":null},"name":"b.txt","size":3,"state":"waiting","message":"Esperando: no se encuentra /Volumes/Externo/b.txt (¿disco desconectado?). Seguirá al volver.","partials":[]},
        {"id":"p1","spec":{"kind":"upload_photo","asset_id":"0000-AAAA/L0/001","folder_id":null,"folder_path":"/"},"name":"IMG_0001.HEIC","size":2000,"state":"queued","message":"","partials":[]},
        {"id":"d1","spec":{"kind":"download","args":{"id":201,"name":"pelicula.mkv","dest":"/Volumes/Externo/Descargas/pelicula.mkv","chunked":true,"cliSplit":true,"manifestId":203,"parts":[{"id":201,"name":"pelicula.mkv.001","size":4194304000},{"id":202,"name":"pelicula.mkv.002","size":1000}],"size":4194305000,"folderId":14,"folderPath":"/Pelis","overwrite":false}},"name":"pelicula.mkv","size":4194305000,"state":"done","message":"Descargado","partials":[]},
        {"id":"d2","spec":{"kind":"download_folder","id":15,"name":"Viaje","dest":"/Volumes/Externo/Descargas"},"name":"Viaje","size":0,"state":"failed","message":"No se pudieron descargar 1 de 3 archivos","partials":[]}
    ],"paused":"user"}"#;

    #[test]
    fn reads_the_queue_0_5_6_left() {
        let view = serde_json::from_slice::<QueueView>(QUEUE_0_5_6.as_bytes())
            .expect("0.5.6's queue.json reads")
            .restored();
        assert_eq!(view.jobs.len(), 8);
        assert_eq!(view.paused, Some(Paused::User));
        // The upload that was running waits at its place, with what it had
        // sent in parts (to resume, or to trash if removed).
        assert_eq!(view.jobs[0].state, JobState::Queued);
        assert_eq!(view.jobs[0].partials[0].before, [101]);
        assert_eq!(view.jobs[0].partials[0].size, 5_368_709_120);
        assert!(matches!(
            &view.jobs[3].spec,
            JobSpec::UploadPath { sync: Some(sync), .. } if sync.delete && sync.delete_max == Some(3)
        ));
        assert!(matches!(
            &view.jobs[2].spec,
            JobSpec::UploadPath { zip: true, .. }
        ));
        assert!(matches!(
            &view.jobs[4].spec,
            JobSpec::UploadPath { on_conflict: Some(policy), .. } if policy == "overwrite"
        ));
        assert_eq!(view.jobs[4].state, JobState::Waiting);
        let JobSpec::Download { args } = &view.jobs[6].spec else {
            panic!("a download");
        };
        assert_eq!(args.parts.as_ref().map(Vec::len), Some(2));
        assert_eq!((args.cli_split, args.manifest_id), (Some(true), Some(203)));
        assert_eq!(view.jobs[7].lane(), Lane::Download);
        // None is a folder moved in parts, and saved again they don't say
        // so (the queue 1.0 wrote before it had them is the same).
        assert!(view.jobs.iter().all(|job| job.move_state.is_none()));
        assert!(!serde_json::to_string(&view).unwrap().contains("move_state"));

        // Its conflicts, in the 1.x CLI's words, are still asked about:
        // they read as the app's conflicts now, the cloud's copy in `cloud`
        // as the front reads it.
        let conflict = |job: usize| -> crate::types::UploadConflict {
            serde_json::from_value(view.jobs[job].conflicts[0].clone()).unwrap()
        };
        let file = conflict(1);
        assert_eq!(
            (file.local.as_str(), file.name.as_str(), file.size, file.zip),
            (
                "/Volumes/Externo/Docs/informe.pdf",
                "informe.pdf",
                1000,
                false
            )
        );
        assert_eq!(
            (file.cloud.size, file.cloud.modified.as_deref()),
            (900, Some("2026-11-01T09:00:00Z"))
        );
        assert_eq!(
            crate::transfer::conflict_message(&file),
            "Ya hay un informe.pdf de otro tamaño en O2 (900 B allí, 1000 B aquí)"
        );
        let zip = conflict(2);
        assert!(zip.zip && zip.local == "/Volumes/Externo/Album");
        assert_eq!((zip.cloud.size, zip.cloud.modified), (19000, None));
        // Kept as they were: saved again, the front finds what it did.
        let saved = serde_json::to_value(&view).unwrap();
        assert_eq!(saved["jobs"][1]["conflicts"][0]["cloud"]["size"], 900);
        assert_eq!(saved["jobs"][2]["conflicts"][0]["zip"], true);
        let back: QueueView = serde_json::from_value(saved).unwrap();
        assert_eq!(back, view);
        // Answered, they go.
        let mut view = view;
        view.conflicts_answered("u2");
        assert!(view.jobs[1].conflicts.is_empty());
    }

    fn move_job(id: &str) -> Job {
        Job {
            spec: JobSpec::MoveFolder {
                id: 10,
                name: "Viaje".into(),
                path: "/Fotos/Viaje".into(),
                to_id: Some(20),
                to_path: "/Destino".into(),
            },
            name: "Viaje".into(),
            ..upload(id, "/x")
        }
    }

    #[test]
    fn a_folder_moved_in_parts_is_a_job_of_its_own_lane() {
        let mut view = QueueView {
            jobs: vec![upload("u", "/a"), move_job("m"), download("d")],
            paused: None,
            ..QueueView::default()
        };
        // Side by side with uploads and downloads.
        assert_eq!(view.start_next(Lane::Move).unwrap().id, "m");
        assert_eq!(view.start_next(Lane::Upload).unwrap().id, "u");
        assert_eq!(view.start_next(Lane::Download).unwrap().id, "d");
        assert!(view.start_next(Lane::Move).is_none());
        // What it did goes to queue.json and comes back after a restart,
        // waiting at its place to carry on.
        view.jobs[1].move_state = Some(crate::move_parts::MoveState {
            made: vec![crate::move_parts::MadeFolder {
                from: 10,
                to: 5001,
                path: "/Destino/Viaje".into(),
            }],
            making: Some(12),
            trashed: vec![13],
            removed: vec![14],
            done: 340,
        });
        let saved = serde_json::to_string(&view).unwrap();
        assert!(saved.contains(
            r#""spec":{"kind":"move_folder","id":10,"name":"Viaje","path":"/Fotos/Viaje","to_id":20,"to_path":"/Destino"}"#
        ));
        assert!(saved.contains(
            r#""move_state":{"made":[{"from":10,"to":5001,"path":"/Destino/Viaje"}],"making":12,"trashed":[13],"removed":[14],"done":340}"#
        ));
        let back: QueueView = serde_json::from_str(&saved).unwrap();
        assert_eq!(back, view);
        let mut back = back.restored();
        assert_eq!(back.jobs[1].state, JobState::Queued);
        assert_eq!(back.jobs[1].move_state, view.jobs[1].move_state);
        // Failed, «Reintentar» carries on from it too.
        back.start_next(Lane::Move);
        back.finish(
            "m",
            &Outcome {
                message: "2 elementos no se han movido".into(),
                ..Outcome::default()
            },
        );
        assert_eq!(back.jobs[1].state, JobState::Failed);
        assert_eq!(back.retry(&["m".into()]), 1);
        let again = back.start_next(Lane::Move).unwrap();
        assert_eq!(again.move_state.unwrap().done, 340);
        // Only what it has is written: the state starts empty.
        let fresh = serde_json::to_string(&move_job("n")).unwrap();
        assert!(!fresh.contains("move_state"));
        let state: crate::move_parts::MoveState = serde_json::from_str("{}").unwrap();
        assert_eq!(state, crate::move_parts::MoveState::default());
    }

    #[test]
    fn a_move_in_parts_knows_the_uploads_into_its_folder() {
        let into = |id: &str, folder_id: Option<u64>, folder_path: &str, state: JobState| {
            let mut job = upload(id, "/disk/a.jpg");
            job.state = state;
            if let JobSpec::UploadPath {
                folder_id: f,
                folder_path: p,
                ..
            } = &mut job.spec
            {
                *f = folder_id;
                *p = folder_path.into();
            }
            job
        };
        let pending = |jobs: Vec<Job>| {
            QueueView { jobs, ..QueueView::default() }.uploads_pending_into(10, "/Fotos/Viaje")
        };
        let one = |folder_id: Option<u64>, folder_path: &str, state: JobState| {
            pending(vec![into("a", folder_id, folder_path, state)])
        };
        assert!(one(Some(10), "/Fotos/Viaje", JobState::Queued));
        assert!(one(Some(11), "/Fotos/Viaje/2019", JobState::Running));
        // By its ID, wherever the path said it was.
        assert!(one(Some(10), "/Otra", JobState::Queued));
        // Not another folder, nor one done, failed or waiting for its disk.
        assert!(!one(Some(12), "/Fotos/Viaje 2", JobState::Queued));
        assert!(!pending(vec![
            into("a", Some(10), "/Fotos/Viaje", JobState::Done),
            into("b", Some(10), "/Fotos/Viaje", JobState::Failed),
            into("c", Some(10), "/Fotos/Viaje", JobState::Waiting),
        ]));
        // A folder upload into another folder that gets into it by its
        // name (however a disk from macOS encodes it), or through it.
        let named = |local: &str, folder_path: &str, moved: &str| {
            let mut job = into("a", Some(2), folder_path, JobState::Queued);
            if let JobSpec::UploadPath { path, .. } = &mut job.spec {
                *path = local.into();
            }
            QueueView { jobs: vec![job], ..QueueView::default() }.uploads_pending_into(10, moved)
        };
        assert!(named("/disk/Viaje", "/Fotos", "/Fotos/Viaje"));
        assert!(named("/disk/Fotos", "/", "/Fotos/Viaje"));
        assert!(named("/disk/Montan\u{303}a", "/Fotos", "/Fotos/Monta\u{f1}a"));
        assert!(!named("/disk/Viaje 2", "/Fotos", "/Fotos/Viaje"));
        assert!(!named("/disk/Viaje", "/Otra", "/Fotos/Viaje"));
        // A folder isn't moved in parts twice at once.
        let mut view = QueueView {
            jobs: vec![move_job("m")],
            paused: None,
            ..QueueView::default()
        };
        assert_eq!(view.pending_move_of(10).unwrap().id, "m");
        assert!(view.pending_move_of(11).is_none());
        view.jobs[0].state = JobState::Done;
        assert!(view.pending_move_of(10).is_none());
    }

    #[test]
    fn a_move_in_parts_knows_the_uploads_that_just_stopped() {
        let into = |id: &str, local: &str, folder_id: Option<u64>, folder_path: &str| {
            let mut job = upload(id, local);
            if let JobSpec::UploadPath {
                folder_id: f,
                folder_path: p,
                ..
            } = &mut job.spec
            {
                *f = folder_id;
                *p = folder_path.into();
            }
            job
        };
        let mut view = QueueView {
            jobs: vec![
                into("a", "/disk/a.jpg", Some(10), "/Fotos/Viaje"),
                into("b", "/disk/Viaje", Some(2), "/Fotos"),
                into("c", "/disk/c.jpg", Some(30), "/Otra"),
                into("d", "/disk/d.jpg", Some(11), "/Fotos/Viaje/2019"),
            ],
            ..QueueView::default()
        };
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let ago = |view: &QueueView, secs: u64| {
            view.upload_ended_into(10, "/Fotos/Viaje", at(secs))
                .map(|ago| ago.as_secs())
        };
        // One into the folder runs: not stopped yet (it is pending).
        view.change(at(0), |view| view.start_next(Lane::Upload));
        assert_eq!(ago(&view, 5), None);
        // Done: no longer pending, and O2 may not list its file yet.
        let done = Outcome {
            ok: true,
            ..Outcome::default()
        };
        view.change(at(10), |view| view.finish("a", &done));
        assert_eq!(ago(&view, 12), Some(2));
        // Also once its job is out of the queue.
        view.change(at(13), |view| view.remove("a"));
        assert_eq!(ago(&view, 15), Some(5));
        assert_eq!(view.upload_ended_into(30, "/Otra", at(15)), None);
        // A folder upload that gets into it by its name, removed as it ran.
        view.change(at(20), |view| view.start_next(Lane::Upload));
        view.change(at(30), |view| view.remove("b"));
        assert_eq!(ago(&view, 31), Some(1));
        // One that failed elsewhere isn't this folder's.
        view.change(at(31), |view| view.start_next(Lane::Upload));
        view.change(at(40), |view| view.finish("c", &Outcome::default()));
        assert_eq!(ago(&view, 41), Some(11));
        assert_eq!(
            view.upload_ended_into(30, "/Otra", at(41)),
            Some(Duration::from_secs(1))
        );
        // One into a folder in it, paused: it stopped, and is pending.
        view.change(at(50), |view| view.start_next(Lane::Upload));
        view.change(at(55), |view| view.pause());
        assert_eq!(ago(&view, 56), Some(1));
        assert!(view.uploads_pending_into(10, "/Fotos/Viaje"));
        // Kept for as long as O2 may take to list what they sent (the
        // older ones go at the next change), and never saved: queue.json
        // is as it was.
        view.change(at(95), |_| ());
        assert_eq!(view.ended.len(), 2);
        let saved = serde_json::to_string(&view).unwrap();
        assert!(!saved.contains("ended") && !saved.contains("started"));
        let back: QueueView = serde_json::from_str(&saved).unwrap();
        assert!(back.ended.is_empty() && back.started.is_none());
        view.change(at(55) + crate::move_parts::AFTER_UPLOADS, |_| ());
        assert!(view.ended.is_empty());
        assert_eq!(ago(&view, 120), None);
        // After a restart what the uploads did before isn't known: the
        // app's start counts as the end of one, into any folder.
        let restarted = QueueView {
            started: Some(at(200)),
            ..back
        };
        assert_eq!(ago(&restarted, 230), Some(30));
        assert_eq!(
            restarted.upload_ended_into(30, "/Otra", at(230)),
            Some(Duration::from_secs(30))
        );
    }

    #[test]
    fn restarts_where_it_was() {
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b")],
            paused: None,
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        view.jobs[0].partials = vec![PartialUpload {
            name: "big.iso".into(),
            folder_id: Some(7),
            folder_path: "/x".into(),
            before: vec![1],
            size: 5_000_000_000,
        }];
        let saved = serde_json::to_vec(&view).unwrap();
        let back = serde_json::from_slice::<QueueView>(&saved)
            .unwrap()
            .restored();
        assert_eq!(back.jobs[0].state, JobState::Queued);
        // What it had half-uploaded is still known, to resume or clean up.
        assert_eq!(back.jobs[0].partials[0].before, [1]);
        // The frontend's spec format.
        let spec: JobSpec = serde_json::from_str(
            r#"{"kind":"upload_path","path":"/a","folder_id":3,"folder_path":"/F"}"#,
        )
        .unwrap();
        assert_eq!(spec.lane(), Lane::Upload);
        let spec: JobSpec = serde_json::from_str(
            r#"{"kind":"download","args":{"id":1,"name":"a","dest":"/d/a","chunked":false,"overwrite":true}}"#,
        )
        .unwrap();
        assert_eq!(spec.lane(), Lane::Download);
    }

    #[test]
    fn a_saved_queue_that_cant_be_read_is_set_aside_and_said() {
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("queue.json");
        // None yet, or none to be had: an empty queue, nothing set aside.
        assert!(!read_saved(Some(&file)).1);
        assert!(!read_saved(None).1);
        // One saved: read as it was.
        let view = QueueView {
            jobs: vec![upload("job-1", "/Users/x/Viajes")],
            ..QueueView::default()
        };
        std::fs::write(&file, serde_json::to_vec(&view).unwrap()).unwrap();
        let (read, set_aside) = read_saved(Some(&file));
        assert_eq!((read.jobs.len(), set_aside), (1, false));
        // Cut short: an empty queue, the file kept aside and said so.
        std::fs::write(&file, b"{\"jobs\":[{\"id\":").unwrap();
        let (read, set_aside) = read_saved(Some(&file));
        assert_eq!((read.jobs.len(), set_aside), (0, true));
        assert!(!file.exists());
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            kept.len() == 1 && kept[0].starts_with("queue.json.bad-"),
            "{kept:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A queue built by hand, saving in `file` (or nowhere).
    fn bare_queue(file: Option<PathBuf>) -> Queue {
        Queue {
            view: Arc::new(Mutex::new(QueueView::default())),
            told: Arc::new(Mutex::new(Told::default())),
            writer: file.clone().map(|file| SaveWriter::spawn(file, |_| {})),
            file,
            running: Mutex::new(HashMap::new()),
            wake: tokio::sync::Notify::new(),
            set_aside: false,
            in_the_way: false,
            unsaved: Arc::new(Mutex::new(None)),
        }
    }

    fn many_uploads(count: usize) -> Vec<Job> {
        (0..count).map(|i| upload(&format!("j{i}"), "/a")).collect()
    }

    #[test]
    fn a_big_queue_is_told_at_most_every_pause_as_it_is_then() {
        let queue = bare_queue(None);
        let told: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
        let emit = {
            let told = told.clone();
            Arc::new(move |view: &QueueView| told.lock().unwrap().push(view.jobs.len()))
                as Arc<dyn Fn(&QueueView) + Send + Sync>
        };
        let tell = |queue: &Queue| {
            let view = queue.view.lock().unwrap();
            queue.tell_with(&view, emit.clone());
        };

        // A small queue: every change, at once.
        queue.view.lock().unwrap().jobs = many_uploads(10);
        tell(&queue);
        tell(&queue);
        assert_eq!(*told.lock().unwrap(), [10, 10]);

        // A big one within the pause: told once, at its end, as it is then.
        told.lock().unwrap().clear();
        queue.view.lock().unwrap().jobs = many_uploads(BIG_QUEUE + 500);
        tell(&queue);
        tell(&queue);
        assert!(told.lock().unwrap().is_empty());
        queue.view.lock().unwrap().jobs.pop();
        std::thread::sleep(TELL_PAUSE + Duration::from_millis(400));
        assert_eq!(*told.lock().unwrap(), [BIG_QUEUE + 499]);

        // Past the pause, at once again.
        std::thread::sleep(TELL_PAUSE);
        tell(&queue);
        assert_eq!(*told.lock().unwrap(), [BIG_QUEUE + 499, BIG_QUEUE + 499]);
    }

    /// `shut_down` flushes every writer, those of the other tests too: the
    /// tests that time a writer don't run beside it.
    static WRITERS_TIMED: Mutex<()> = Mutex::new(());

    #[test]
    fn a_big_queue_is_written_at_most_every_pause_but_a_flush_writes_at_once() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        let file = dir.join("queue.json");
        let writer = SaveWriter::spawn(file.clone(), |_| {});
        let big = |tag: u8| vec![tag; BIG_SAVE];
        let first_byte = || std::fs::read(&file).ok().and_then(|raw| raw.first().copied());

        writer.save(big(b'1'));
        writer.flush(Duration::from_secs(5));
        assert_eq!(first_byte(), Some(b'1'));

        // Within the pause: not yet, and only the newest is written.
        writer.save(big(b'2'));
        writer.save(big(b'3'));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(first_byte(), Some(b'1'));
        std::thread::sleep(SAVE_PAUSE);
        assert_eq!(first_byte(), Some(b'3'));

        // A flush (the app quitting) doesn't wait out the pause.
        writer.save(big(b'4'));
        let asked = Instant::now();
        writer.flush(Duration::from_secs(5));
        assert!(asked.elapsed() < SAVE_PAUSE / 2, "{:?}", asked.elapsed());
        assert_eq!(first_byte(), Some(b'4'));

        // A small queue after it is written as soon as the pause allows,
        // and the ones after it at once.
        std::thread::sleep(SAVE_PAUSE);
        writer.save(b"[1]".to_vec());
        writer.flush(Duration::from_secs(5));
        writer.save(b"[2]".to_vec());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(std::fs::read(&file).unwrap(), b"[2]");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_happens_as_the_app_quits_is_still_saved() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        let file = dir.join("queue.json");
        let queue = bare_queue(Some(file.clone()));
        let mut view = QueueView {
            jobs: vec![upload("a", "/a"), download("d")],
            ..QueueView::default()
        };
        view.start_next(Lane::Upload);
        view.start_next(Lane::Download);
        // The app quits with both running, and the download ends well
        // before it is gone: that is saved. The upload it stopped ends in
        // an error no lane takes (`run_lane`): it stays as it was.
        shut_down();
        let ok = Outcome {
            ok: true,
            ..Outcome::default()
        };
        assert!(ends_for_the_queue(&ok));
        assert!(!ends_for_the_queue(&Outcome::default()));
        assert!(view.finish("d", &ok));
        let saved = queue.save(&view);
        queue.writer.as_ref().unwrap().flush(Duration::from_secs(5));
        SHUTTING_DOWN.store(false, Ordering::SeqCst);
        assert_eq!(saved, Ok(()));
        // On the next launch the upload runs again, and the download doesn't.
        let (read, _) = read_saved(Some(&file));
        assert_eq!(
            states(&read),
            [
                ("a".into(), JobState::Queued),
                ("d".into(), JobState::Done)
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_saved_queue_the_disk_wont_give_is_set_aside_too() {
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        let file = dir.join("queue.json");
        // There, but not to be read (a folder in its place here; a file
        // without permission, a disk that fails): that isn't "no queue",
        // which the first save would write over. Kept aside as well.
        std::fs::create_dir_all(&file).unwrap();
        let (read, set_aside) = read_saved(Some(&file));
        assert_eq!((read.jobs.len(), set_aside), (0, true));
        assert!(!file.exists());
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            kept.len() == 1 && kept[0].starts_with("queue.json.bad-"),
            "{kept:?}"
        );
        // Aside, it isn't in the way of the next save; still there, it is.
        assert!(!in_the_way(Some(&file), set_aside));
        std::fs::create_dir_all(&file).unwrap();
        assert!(in_the_way(Some(&file), true));
        // Not one that was read, nor where there is no file to save in.
        assert!(!in_the_way(Some(&file), false));
        assert!(!in_the_way(None, true));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_queue_that_cant_be_set_aside_stays_and_is_in_the_way() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        let file = dir.join("queue.json");
        std::fs::create_dir_all(&file).unwrap();
        // Its folder takes no changes: nothing in it can be moved aside.
        let allow = |mode| {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        allow(0o555);
        // (A superuser is let through all the same: nothing to see then.)
        if std::fs::create_dir(dir.join("probe")).is_err() {
            let (read, set_aside) = read_saved(Some(&file));
            assert_eq!((read.jobs.len(), set_aside), (0, true));
            assert!(file.exists());
            assert!(in_the_way(Some(&file), set_aside));
        }
        allow(0o755);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_is_whole_or_says_it_failed() {
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        let file = dir.join("queue.json");
        let view = QueueView {
            jobs: vec![upload("a", "/a")],
            ..QueueView::default()
        };
        // Its folder is made if it isn't there; nothing else stays in it.
        write_saved(&file, &view).unwrap();
        assert_eq!(read_saved(Some(&file)), (view.clone(), false));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // One that can't be written says so, and the last one stays whole.
        let tmp = file.with_extension("json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        let more = QueueView {
            jobs: vec![upload("a", "/a"), upload("b", "/b")],
            ..QueueView::default()
        };
        assert!(write_saved(&file, &more).is_err());
        assert_eq!(read_saved(Some(&file)), (view, false));
        // Saved again once it can be.
        std::fs::remove_dir(&tmp).unwrap();
        write_saved(&file, &more).unwrap();
        assert_eq!(read_saved(Some(&file)), (more, false));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_queue_that_cant_be_saved_is_told_now_and_then() {
        let start = std::time::Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut told = None;
        // Saves that work say nothing.
        assert!(!tells_unsaved(&mut told, false, at(0)));
        // The first that fails is told; not each one after it (every
        // change of the queue saves it)...
        assert!(tells_unsaved(&mut told, true, at(1)));
        assert!(!tells_unsaved(&mut told, true, at(2)));
        assert!(!tells_unsaved(&mut told, true, at(60)));
        // ...but again while it lasts.
        assert!(tells_unsaved(&mut told, true, at(61)));
        assert!(!tells_unsaved(&mut told, true, at(62)));
        // Saved, and failing anew: told at once.
        assert!(!tells_unsaved(&mut told, false, at(63)));
        assert!(tells_unsaved(&mut told, true, at(64)));
    }

    /// A Photos item of `size` bytes, into the root.
    fn photo(id: &str, name: &str, size: u64) -> Job {
        Job {
            spec: JobSpec::UploadPhoto {
                asset_id: id.into(),
                folder_id: None,
                folder_path: "/".into(),
                auto: false,
            },
            name: name.into(),
            size,
            ..upload(id, "/x")
        }
    }

    fn uploads(ids: &[&str]) -> QueueView {
        QueueView {
            jobs: ids.iter().map(|id| upload(id, &format!("/{id}"))).collect(),
            ..QueueView::default()
        }
    }

    /// Start the next upload as a lane does, if it is `light`: its ID.
    fn start_light(view: &mut QueueView, at_once: usize, light: bool, now: Instant) -> Option<String> {
        let id = view.next_beside(Lane::Upload, at_once, now)?.id.clone();
        view.change(now, |view| view.start_beside(Lane::Upload, &id, light, at_once, now))
            .0
            .map(|job| job.id)
    }

    fn went_up() -> Outcome {
        Outcome {
            ok: true,
            ..Outcome::default()
        }
    }

    #[test]
    fn two_light_uploads_run_together_and_a_third_waits() {
        let now = Instant::now();
        let mut view = uploads(&["a", "b", "c"]);
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "a");
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "b");
        assert!(view.next_beside(Lane::Upload, 2, now).is_none());
        // The second ends first: the third takes its place.
        view.change(now, |view| view.finish("b", &went_up()));
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "c");
        assert!(view.next_beside(Lane::Upload, 2, now).is_none());
    }

    #[test]
    fn a_heavy_upload_goes_alone_and_nothing_goes_ahead_of_it() {
        let now = Instant::now();
        let mut view = uploads(&["a", "b", "folder", "c"]);
        start_light(&mut view, 2, true, now);
        start_light(&mut view, 2, true, now);
        view.change(now, |view| view.finish("a", &went_up()));
        // There is room, but it waits for the one that runs; «c», light,
        // doesn't go before it.
        assert_eq!(view.next_beside(Lane::Upload, 2, now).unwrap().id, "folder");
        assert!(start_light(&mut view, 2, false, now).is_none());
        assert!(
            view.start_beside(Lane::Upload, "c", true, 2, now).is_none(),
            "not the next one"
        );
        view.change(now, |view| view.finish("b", &went_up()));
        assert_eq!(start_light(&mut view, 2, false, now).unwrap(), "folder");
        // Nor does anything run beside it.
        assert!(view.next_beside(Lane::Upload, 2, now).is_none());
        view.change(now, |view| view.finish("folder", &went_up()));
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "c");
    }

    #[test]
    fn with_a_speed_limit_or_a_busy_o2_uploads_go_one_at_a_time() {
        assert_eq!(uploads_at_once(false, false), UPLOADS_AT_ONCE);
        assert_eq!(uploads_at_once(true, false), 1);
        assert_eq!(uploads_at_once(false, true), 1);
        let now = Instant::now();
        let mut view = uploads(&["a", "b", "c"]);
        start_light(&mut view, 1, true, now);
        assert!(view.next_beside(Lane::Upload, 1, now).is_none());
        // The limit is set with two running: no other starts until both end.
        start_light(&mut view, 2, true, now);
        view.change(now, |view| view.finish("a", &went_up()));
        assert!(view.next_beside(Lane::Upload, 1, now).is_none());
        view.change(now, |view| view.finish("b", &went_up()));
        assert_eq!(start_light(&mut view, 1, true, now).unwrap(), "c");
    }

    #[test]
    fn downloads_and_moves_still_go_one_at_a_time() {
        let now = Instant::now();
        let mut view = QueueView {
            jobs: vec![download("a"), download("b"), upload("u", "/u")],
            ..QueueView::default()
        };
        assert_eq!(view.next_beside(Lane::Download, 1, now).unwrap().id, "a");
        view.start_beside(Lane::Download, "a", false, 1, now).unwrap();
        assert!(view.next_beside(Lane::Download, 1, now).is_none());
        // The lanes don't wait for each other.
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "u");
    }

    #[test]
    fn two_uploads_to_the_same_file_never_run_together() {
        let into = |mut job: Job, id: Option<u64>, path: &str| {
            if let JobSpec::UploadPath {
                folder_id,
                folder_path,
                ..
            }
            | JobSpec::UploadPhoto {
                folder_id,
                folder_path,
                ..
            } = &mut job.spec
            {
                *folder_id = id;
                *folder_path = path.into();
            }
            job
        };
        // Whether the second waits for the first, whichever goes first.
        let waits = |a: Job, b: Job| {
            let now = Instant::now();
            let waits = |first: Job, second: Job| {
                let mut view = QueueView {
                    jobs: vec![first, second],
                    ..QueueView::default()
                };
                start_light(&mut view, 2, true, now).unwrap();
                view.next_beside(Lane::Upload, 2, now).is_none()
            };
            let (one, other) = (waits(a.clone(), b.clone()), waits(b, a));
            assert_eq!(one, other);
            one
        };
        let file = |id: &str, path: &str| upload(id, path);
        assert!(waits(file("a", "/1/Foto.jpg"), file("b", "/2/Foto.jpg")));
        // Whatever its case, and however its accents are encoded.
        assert!(waits(file("a", "/1/Foto.jpg"), file("b", "/2/FOTO.JPG")));
        assert!(waits(file("a", "/1/caf\u{e9}.txt"), file("b", "/2/cafe\u{301}.txt")));
        // O2 leaves the emojis out of a name.
        assert!(waits(file("a", "/1/IMG.jpg"), file("b", "/2/IMG\u{1f600}.jpg")));
        assert!(!waits(file("a", "/1/Foto.jpg"), file("b", "/2/Foto 2.jpg")));
        // Another folder is another file, whether told by its ID or its path.
        let a = || file("a", "/1/Foto.jpg");
        let b = || file("b", "/2/Foto.jpg");
        assert!(!waits(into(a(), Some(1), "/A"), into(b(), Some(2), "/B")));
        assert!(!waits(into(a(), None, "/"), into(b(), Some(2), "/B")));
        assert!(waits(into(a(), Some(1), "/A"), into(b(), Some(1), "/A antes")));
        assert!(waits(into(a(), None, "/A/"), into(b(), Some(1), "/A")));
        // Photos: the date goes after the name, and a Live Photo's video
        // or a RAW has another extension.
        assert!(waits(photo("a", "IMG_1.HEIC", 10), photo("b", "IMG_1.JPG", 20)));
        assert!(!waits(photo("a", "IMG_1.HEIC", 10), photo("b", "IMG_2.HEIC", 20)));
        // The same photo twice: the second is skipped once the first is up.
        assert!(waits(photo("a", "IMG_1.HEIC", 10), photo("b", "IMG_2.HEIC", 10)));
        assert!(waits(photo("a", "IMG_1.HEIC", 10), file("b", "/2/IMG_1 2020.heic")));
        assert!(!waits(photo("a", "IMG_1.HEIC", 10), file("b", "/2/IMG_2.heic")));
    }

    #[test]
    fn the_same_file_again_waits_until_o2_lists_the_one_that_ran_beside_another() {
        let start = Instant::now();
        let at = |secs: u64| start + Duration::from_secs(secs);
        let listed = crate::move_parts::AFTER_UPLOADS.as_secs();
        let view = || QueueView {
            jobs: vec![upload("a", "/1/a.txt"), upload("b", "/1/b.txt")],
            ..QueueView::default()
        };
        let again = || upload("again", "/2/A.txt");
        // Beside «b», the CLI's note of «a» may be lost.
        let mut together = view();
        start_light(&mut together, 2, true, at(0));
        start_light(&mut together, 2, true, at(1));
        together.change(at(5), |view| view.finish("a", &went_up()));
        together.change(at(5), |view| view.finish("b", &went_up()));
        together.jobs.push(again());
        together.jobs.push(upload("c", "/1/c.txt"));
        assert!(together.next_beside(Lane::Upload, 2, at(4 + listed)).is_none());
        assert_eq!(
            together.next_beside(Lane::Upload, 2, at(5 + listed)).unwrap().id,
            "again"
        );
        // Alone, it isn't: the CLI knows of it, as before.
        let mut alone = view();
        start_light(&mut alone, 2, true, at(0));
        alone.change(at(5), |view| view.finish("a", &went_up()));
        alone.jobs[1] = again();
        assert!(alone.next_beside(Lane::Upload, 2, at(6)).is_some());
        // Nor does one that didn't go up, or that waits for an answer about
        // the copy that is there, hold its next go.
        for outcome in [
            Outcome::default(),
            Outcome {
                ok: true,
                conflicts: vec![serde_json::json!({})],
                ..Outcome::default()
            },
        ] {
            let mut not_up = view();
            start_light(&mut not_up, 2, true, at(0));
            start_light(&mut not_up, 2, true, at(1));
            not_up.change(at(5), |view| view.finish("a", &outcome));
            not_up.jobs.push(again());
            assert!(not_up.next_beside(Lane::Upload, 2, at(6)).is_some());
        }
    }

    #[test]
    fn a_pause_puts_the_two_that_run_back_at_their_place() {
        let now = Instant::now();
        let mut view = uploads(&["done", "a", "b", "c"]);
        start_light(&mut view, 2, true, now);
        view.change(now, |view| view.finish("done", &went_up()));
        start_light(&mut view, 2, true, now);
        start_light(&mut view, 2, true, now);
        let (stopped, _) = view.change(now, QueueView::pause);
        assert_eq!(stopped, ["a", "b"]);
        assert!(view.light.is_empty());
        assert!(view.next_beside(Lane::Upload, 2, now).is_none());
        assert_eq!(
            states(&view)[1..],
            [
                ("a".into(), JobState::Queued),
                ("b".into(), JobState::Queued),
                ("c".into(), JobState::Queued),
            ]
        );
        view.change(now, QueueView::resume);
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "a");
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "b");
    }

    #[test]
    fn another_account_stops_the_two_that_run() {
        let now = Instant::now();
        let mut view = uploads(&["a", "b"]);
        view.set_session(Service::O2);
        start_light(&mut view, 2, true, now);
        start_light(&mut view, 2, true, now);
        let ((), stopped) = view.change(now, |view| view.set_session(Service::Movistar));
        assert_eq!(stopped, ["a", "b"]);
        assert!(view.jobs.iter().all(Job::waits_for_service));
        // Back to theirs: again in order.
        view.change(now, |view| view.set_session(Service::O2));
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "a");
        assert_eq!(start_light(&mut view, 2, true, now).unwrap(), "b");
    }

    #[test]
    fn a_queue_saved_with_two_running_comes_back_in_order() {
        let now = Instant::now();
        let mut view = uploads(&["a", "b", "c"]);
        start_light(&mut view, 2, true, now);
        start_light(&mut view, 2, true, now);
        let saved = serde_json::to_string(&view).unwrap();
        assert!(!saved.contains("light"));
        let mut back = serde_json::from_str::<QueueView>(&saved).unwrap().restored();
        assert!(back.jobs.iter().all(|job| job.state == JobState::Queued));
        assert_eq!(start_light(&mut back, 2, true, now).unwrap(), "a");
        assert_eq!(start_light(&mut back, 2, true, now).unwrap(), "b");
        assert_eq!(states(&back)[2], ("c".into(), JobState::Queued));
    }

    #[test]
    fn a_single_file_is_light_and_a_folder_or_a_huge_one_is_not() {
        let dir = std::env::temp_dir().join(format!("o2cloud-queue-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.jpg");
        std::fs::write(&file, b"a").unwrap();
        assert!(is_whole_file(&file));
        assert!(!is_whole_file(&dir));
        assert!(!is_whole_file(&dir.join("gone.jpg")));
        // (Sparse: it takes no room.)
        let huge = std::fs::File::create(dir.join("huge.mov")).unwrap();
        huge.set_len(crate::transfer::APP_CHUNK_SIZE + 1).unwrap();
        assert!(!is_whole_file(&dir.join("huge.mov")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The app of a lane run by a test: its jobs do nothing, and end when
    /// told to.
    #[derive(Clone)]
    struct FakeApp(Arc<Fake>);

    struct Fake {
        queue: Queue,
        heavy: Vec<String>,
        seen: Mutex<Seen>,
        /// How each job told to end ends.
        ends: tokio::sync::watch::Sender<HashMap<String, fn() -> Outcome>>,
    }

    #[derive(Default)]
    struct Seen {
        /// The jobs in the order they started, those running now, and the
        /// most there were at once.
        started: Vec<String>,
        running: Vec<String>,
        most: usize,
        /// What the window was told: `id:state…` of the queue, `id!` of an
        /// end.
        told: Vec<String>,
    }

    impl FakeApp {
        fn new(jobs: Vec<Job>, heavy: &[&str]) -> Self {
            let queue = bare_queue(None);
            queue.view.lock().unwrap().jobs = jobs;
            Self(Arc::new(Fake {
                queue,
                heavy: heavy.iter().map(|id| id.to_string()).collect(),
                seen: Mutex::default(),
                ends: tokio::sync::watch::Sender::new(HashMap::new()),
            }))
        }

        fn end(&self, id: &str, how: fn() -> Outcome) {
            self.0.ends.send_modify(|ends| {
                ends.insert(id.into(), how);
            });
        }

        fn running(&self) -> Vec<String> {
            self.0.seen.lock().unwrap().running.clone()
        }

        fn started(&self) -> Vec<String> {
            self.0.seen.lock().unwrap().started.clone()
        }

        /// Wait until `done`, and then a little more: what mustn't happen
        /// has its chance to.
        async fn until(&self, done: impl Fn(&Self) -> bool) {
            let asked = Instant::now();
            while !done(self) {
                assert!(
                    asked.elapsed() < Duration::from_secs(15),
                    "started {:?}, running {:?}, {:?}",
                    self.started(),
                    self.running(),
                    states(&self.0.queue.view())
                );
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    impl LaneApp for FakeApp {
        fn queue(&self) -> &Queue {
            &self.0.queue
        }

        fn change<T>(&self, f: impl FnOnce(&mut QueueView) -> T) -> T {
            self.0.queue.change_with(f, |view, _| {
                let told = states(view)
                    .into_iter()
                    .map(|(id, state)| format!("{id}:{state:?}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                self.0.seen.lock().unwrap().told.push(told);
            })
        }

        fn uploads_at_once(&self) -> usize {
            2
        }

        fn light(&self, job: &Job, _: &[Job]) -> bool {
            !self.0.heavy.contains(&job.id)
        }

        async fn run(&self, job: &Job) -> Outcome {
            /// Out of those running however it ends (stopped, too).
            struct Running(FakeApp, String);
            impl Drop for Running {
                fn drop(&mut self) {
                    let mut seen = self.0.0.seen.lock().unwrap();
                    seen.running.retain(|id| *id != self.1);
                }
            }
            let mut ends = self.0.ends.subscribe();
            {
                let mut seen = self.0.seen.lock().unwrap();
                assert!(!seen.running.contains(&job.id), "twice at once: {}", job.id);
                seen.started.push(job.id.clone());
                seen.running.push(job.id.clone());
                seen.most = seen.most.max(seen.running.len());
            }
            let _running = Running(self.clone(), job.id.clone());
            let end = ends
                .wait_for(|ends| ends.contains_key(&job.id))
                .await
                .unwrap()[&job.id];
            end()
        }

        fn unreachable(&self) {}

        fn ended(&self, job: &Job, _: &Outcome) {
            self.0.seen.lock().unwrap().told.push(format!("{}!", job.id));
        }
    }

    /// Photos of these IDs: their files needn't be on the disk to run.
    fn photos(ids: &[&str]) -> Vec<Job> {
        ids.iter().map(|id| photo(id, &format!("{id}.jpg"), 0)).collect()
    }

    #[tokio::test]
    async fn a_lane_never_runs_more_than_two_and_starts_them_in_order() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let names: Vec<String> = (0..40).map(|n| format!("j{n:02}")).collect();
        let ids: Vec<&str> = names.iter().map(String::as_str).collect();
        let heavy = ["j07", "j08", "j20"];
        let app = FakeApp::new(photos(&ids), &heavy);
        let lane = tokio::spawn(run_lane(app.clone(), Lane::Upload));
        app.until(|app| app.running().len() == 2).await;
        assert_eq!(app.running(), ["j00", "j01"]);
        // Each time one of those running ends, now one, now the other.
        for step in 0..ids.len() {
            app.until(|app| !app.running().is_empty()).await;
            let running = app.running();
            if running.iter().any(|id| heavy.contains(&id.as_str())) {
                assert_eq!(running.len(), 1, "{running:?}");
            }
            let ended = running[step % running.len()].clone();
            app.end(&ended, went_up);
            app.until(|app| !app.running().contains(&ended)).await;
        }
        app.until(|app| {
            let view = app.0.queue.view();
            view.jobs.iter().all(|job| job.state == JobState::Done)
        })
        .await;
        assert_eq!(app.started(), ids);
        assert_eq!(app.0.seen.lock().unwrap().most, 2);
        lane.abort();
    }

    #[tokio::test]
    async fn a_file_that_isnt_there_waits_and_the_rest_go_on_beside_the_one_that_runs() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let mut jobs = photos(&["a", "off", "c", "d"]);
        jobs[1] = upload("off", "/Volumes/Off/off.jpg");
        // Light or not, as its disk leaves it to be told.
        for heavy in [&[][..], &["off"]] {
            let app = FakeApp::new(jobs.clone(), heavy);
            let lane = tokio::spawn(run_lane(app.clone(), Lane::Upload));
            app.until(|app| !app.running().is_empty()).await;
            if !heavy.is_empty() {
                assert_eq!(app.running(), ["a"]);
                app.end("a", went_up);
            }
            app.until(|app| app.running().len() == 2).await;
            assert_eq!(app.0.queue.view().jobs[1].state, JobState::Waiting);
            assert!(!app.started().contains(&"off".into()));
            lane.abort();
        }
    }

    #[tokio::test]
    async fn removing_one_of_two_leaves_the_other_running() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let app = FakeApp::new(photos(&["a", "b", "c"]), &[]);
        let lane = tokio::spawn(run_lane(app.clone(), Lane::Upload));
        app.until(|app| app.running() == ["a", "b"]).await;
        // As `Queue::remove`.
        app.change(|view| view.remove("a"));
        app.0.queue.stop(&["a".into()]);
        app.until(|app| app.running() == ["b", "c"]).await;
        assert_eq!(app.started(), ["a", "b", "c"]);
        assert!(!app.0.seen.lock().unwrap().told.contains(&"a!".into()));
        lane.abort();
    }

    #[tokio::test]
    async fn a_pause_stops_both_and_a_resume_starts_them_again_in_order() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let app = FakeApp::new(photos(&["a", "b", "c"]), &[]);
        let lane = tokio::spawn(run_lane(app.clone(), Lane::Upload));
        app.until(|app| app.running() == ["a", "b"]).await;
        // As `Queue::pause` and `Queue::resume`, at once: neither starts
        // again before its last run has ended (`run` would say so).
        let stopped = app.change(QueueView::pause);
        app.0.queue.stop(&stopped);
        app.change(QueueView::resume);
        app.until(|app| app.started().len() == 4).await;
        assert_eq!(app.started(), ["a", "b", "a", "b"]);
        assert_eq!(app.running(), ["a", "b"]);
        lane.abort();
    }

    #[test]
    fn nothing_starts_while_one_told_to_stop_has_not_ended() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let queue = bare_queue(None);
        queue.view.lock().unwrap().jobs = photos(&["a", "b", "c"]);
        let now = Instant::now();
        for _ in 0..2 {
            start_light(&mut queue.view.lock().unwrap(), 2, true, now).unwrap();
        }
        let run = |id: &str| (id.to_string(), runtime.spawn(async {}).abort_handle());
        queue
            .running
            .lock()
            .unwrap()
            .insert(Lane::Upload, vec![run("a"), run("b")]);
        // «a» is removed, or both paused and resumed: there is room, but
        // their CLI may still be sending.
        queue.view.lock().unwrap().change(now, |view| view.remove("a"));
        assert!(queue.next(Lane::Upload, 2).is_none());
        queue.running.lock().unwrap().get_mut(&Lane::Upload).unwrap().remove(0);
        let (next, beside) = queue.next(Lane::Upload, 2).unwrap();
        assert_eq!((next.id.as_str(), beside.len()), ("c", 1));
        queue.view.lock().unwrap().change(now, |view| {
            view.pause();
            view.resume();
        });
        assert!(queue.next(Lane::Upload, 2).is_none());
        queue.running.lock().unwrap().clear();
        assert_eq!(queue.next(Lane::Upload, 2).unwrap().0.id, "b");
    }

    #[tokio::test]
    async fn a_session_that_ends_in_both_pauses_once_and_puts_both_back() {
        let _alone = WRITERS_TIMED.lock().unwrap_or_else(|error| error.into_inner());
        let app = FakeApp::new(photos(&["a", "b", "c"]), &[]);
        let lane = tokio::spawn(run_lane(app.clone(), Lane::Upload));
        app.until(|app| app.running() == ["a", "b"]).await;
        app.0.seen.lock().unwrap().told.clear();
        let expired: fn() -> Outcome = || Outcome {
            session_expired: true,
            ..Outcome::default()
        };
        app.0.ends.send_modify(|ends| {
            ends.insert("a".into(), expired);
            ends.insert("b".into(), expired);
        });
        app.until(|app| {
            let told = &app.0.seen.lock().unwrap().told;
            told.iter().filter(|told| told.ends_with('!')).count() == 2
        })
        .await;
        let view = app.0.queue.view();
        assert_eq!(view.paused, Some(Paused::Session));
        assert_eq!(
            states(&view),
            [
                ("a".into(), JobState::Queued),
                ("b".into(), JobState::Queued),
                ("c".into(), JobState::Queued),
            ]
        );
        assert_eq!(view.jobs[0].message, view.jobs[1].message);
        assert_eq!(app.started(), ["a", "b"], "nothing starts without a session");
        // The end of each is told after the change it made, and before the
        // other's: the window sees the queue pause once.
        let told = app.0.seen.lock().unwrap().told.clone();
        let (first, second) = if told[1] == "a!" { ("a", "b") } else { ("b", "a") };
        assert_eq!(told.len(), 4, "{told:?}");
        assert!(told[0].contains(&format!("{first}:Queued")), "{told:?}");
        assert!(told[0].contains(&format!("{second}:Running")), "{told:?}");
        assert_eq!(told[3], format!("{second}!"));
        lane.abort();
    }
}
