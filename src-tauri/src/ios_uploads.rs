//! Uploading from the phone. The queue is the desktop's (`queue.rs`); this
//! is what it needs around it there:
//!
//! - The system's pickers of photos and files (`uploads_ios.m`; on
//!   Android, `Uploads.kt`), and a place
//!   to keep the copies iOS gives of the files until they are up.
//! - A gate for the uploads (`Gate`): none starts on mobile data unless the
//!   user said so, nor with no network, nor once iOS wants the app to stop.
//!   They wait at their place in the queue, and go on by themselves.
//! - Going on for a while with the app out of sight, saying how far they are
//!   (`Batch`).
//!
//! What can be decided without an iPhone is tested on any system.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::queue::{Job, JobSpec, JobState, Lane, QueueView};

/// Under the app's data (`app_data_dir`), the files chosen that aren't up
/// yet, each in a folder of its own so that it keeps its name.
const PICKED: &str = "ios-picked";

/// How long an upload under way is left alone once it may not use the
/// network there is: a Wi‑Fi that comes and goes doesn't cut it, and one
/// that is gone doesn't have a long video go up on mobile data.
const NETWORK_GRACE: Duration = Duration::from_secs(5);

/// How long the uploads wait to try again when O2 couldn't be reached though
/// there is a network. A change of network, or opening the app, tries sooner.
const UNREACHABLE_WAIT: Duration = Duration::from_secs(20);

/// How long the files of a job stay once nothing in the queue needs them:
/// a conflict answered with «Sobrescribir» is another job for the same file.
const FILES_GRACE: Duration = Duration::from_secs(5);

/// How long the app asks to go on while its uploads wait for a network.
const LINGER: Duration = Duration::from_secs(30);

// ---------- When they may go up ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    /// One that costs nothing: Wi‑Fi, a cable.
    Wifi,
    /// Mobile data, or another iOS calls expensive.
    Mobile,
    None,
}

impl Network {
    /// As `cumulo_network_watch` says it.
    fn of(kind: i32) -> Self {
        match kind {
            0 => Self::None,
            1 => Self::Wifi,
            _ => Self::Mobile,
        }
    }
}

/// Why the next upload doesn't start, when it isn't the user's pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Held {
    /// There is no network, or only one they may not use.
    Network,
    /// iOS stopped the app: they go on once it is in sight.
    Background,
}

/// What the window is told (`ios_uploads`, `ios-uploads-changed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Uploads {
    /// They may use mobile data too: the user's choice, remembered.
    mobile_data: bool,
    /// But only those the user chose, and until they are up.
    once: bool,
    network: Network,
    held: Option<Held>,
}

/// What decides whether an upload may start.
#[derive(Debug, Clone, Copy)]
struct Gate {
    mobile_data: bool,
    once: bool,
    network: Network,
    /// iOS cut them, and the app isn't back in sight.
    cut: bool,
    /// There is a network, but O2 couldn't be reached a moment ago.
    unreachable: bool,
}

impl Gate {
    /// Until the network is known, nothing starts.
    const fn new() -> Self {
        Self {
            mobile_data: false,
            once: false,
            network: Network::None,
            cut: false,
            unreachable: false,
        }
    }

    fn uploads(&self) -> Uploads {
        // A Wi‑Fi that doesn't get to O2 is no network for this.
        let network = if self.unreachable {
            Network::None
        } else {
            self.network
        };
        let may = match network {
            Network::Wifi => true,
            Network::Mobile => self.mobile_data,
            Network::None => false,
        };
        Uploads {
            mobile_data: self.mobile_data,
            once: self.once,
            network,
            held: if self.cut {
                Some(Held::Background)
            } else if may {
                None
            } else {
                Some(Held::Network)
            },
        }
    }
}

impl Uploads {
    /// The automatic copy waits for a Wi‑Fi though others don't: «Subir
    /// ahora» was for what was chosen, not for a whole library.
    fn holds_auto(&self) -> bool {
        self.once && self.network != Network::Wifi
    }
}

/// Whether the queue still has something of what «Subir ahora» was for.
fn chosen_to_do(view: &QueueView) -> bool {
    view.jobs.iter().any(|job| {
        job.lane() == Lane::Upload
            && !job.spec.is_auto()
            && matches!(job.state, JobState::Queued | JobState::Running)
    })
}

/// What is remembered (`<app data>/ios-uploads.json`).
#[derive(Debug, Default, Serialize, Deserialize)]
struct Remembered {
    #[serde(default)]
    mobile_data: bool,
    #[serde(default)]
    once: bool,
}

fn remembered(file: &Path) -> Remembered {
    std::fs::read(file)
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

// ---------- The files chosen ----------

/// A file chosen, now the app's.
#[derive(Debug, Clone, Serialize)]
pub struct PickedFile {
    path: String,
    name: String,
    size: u64,
}

/// Take the copy iOS made at `from` into a folder of its own under `root`:
/// iOS empties its own when it likes. Moved, so its dates and bytes are the
/// ones it had, and no room is needed twice. `None` for a folder.
fn take(root: &Path, from: &Path) -> Result<Option<PickedFile>, String> {
    let read = |error: std::io::Error| format!("No se pudo leer el archivo elegido: {error}");
    let meta = std::fs::metadata(from).map_err(read)?;
    let (true, Some(name)) = (meta.is_file(), from.file_name()) else {
        return Ok(None);
    };
    let folder = root.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&folder).map_err(read)?;
    let path = folder.join(name);
    if let Err(error) = std::fs::rename(from, &path) {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(read(error));
    }
    Ok(Some(PickedFile {
        path: path.to_string_lossy().into_owned(),
        name: name.to_string_lossy().into_owned(),
        size: meta.len(),
    }))
}

/// The folder under `root` of the file `path`, if it is one of those `take`
/// made: never `root` itself, nor anything out of it.
fn folder_of(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut inside = path.strip_prefix(root).ok()?.components();
    match (inside.next(), inside.next(), inside.next()) {
        (Some(Component::Normal(folder)), Some(Component::Normal(_)), None) => {
            Some(root.join(folder))
        }
        _ => None,
    }
}

/// `path` where the app's data are now. iOS may move them when the app is
/// updated or installed again, and the queue keeps whole paths.
fn moved_to(root: &Path, path: &str) -> Option<String> {
    let mut back = Path::new(path).components().rev();
    let (Component::Normal(name), Component::Normal(folder), Component::Normal(picked)) =
        (back.next()?, back.next()?, back.next()?)
    else {
        return None;
    };
    (picked == PICKED).then(|| root.join(folder).join(name).to_string_lossy().into_owned())
}

/// The queue `view` with its chosen files where they are now.
fn moved(root: &Path, mut view: QueueView) -> QueueView {
    for job in view.jobs.iter_mut().chain(&mut view.cleanups) {
        if let JobSpec::UploadPath { path, .. } = &mut job.spec
            && let Some(now) = moved_to(root, path)
        {
            *path = now;
        }
    }
    view
}

/// Whether `job` still needs its file: until it is up, and while the user
/// hasn't said what to do with O2's other version of it.
fn needs_its_file(job: &Job) -> bool {
    job.state != JobState::Done || !job.conflicts.is_empty()
}

/// The folders under `root` of the files of the queue's jobs that are `which`.
fn files_of(root: &Path, view: &QueueView, which: impl Fn(&Job) -> bool) -> HashSet<PathBuf> {
    view.jobs
        .iter()
        .filter(|job| which(job))
        .filter_map(|job| match &job.spec {
            JobSpec::UploadPath { path, .. } => folder_of(root, Path::new(path)),
            _ => None,
        })
        .collect()
}

/// The folders under `root` of the files the queue needs.
fn needed(root: &Path, view: &QueueView) -> HashSet<PathBuf> {
    files_of(root, view, needs_its_file)
}

/// Remove what is in `root` that nobody needs: files chosen and never
/// uploaded, or whose job ended as the app closed.
fn prune(root: &Path, needed: &HashSet<PathBuf>) {
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if !needed.contains(&path) {
            let _ = std::fs::remove_dir_all(&path).or_else(|_| std::fs::remove_file(&path));
        }
    }
}

/// The files the queue stops needing, to remove them.
#[derive(Default)]
struct Files {
    /// Those of all its jobs, and of the ones that need them.
    all: HashSet<PathBuf>,
    needed: HashSet<PathBuf>,
    /// No longer needed, and since when.
    over: HashMap<PathBuf, Instant>,
}

impl Files {
    /// The queue has `all` now, and needs `needed` of them. Returns the
    /// folders to remove: those it has stopped needing, for `FILES_GRACE`.
    /// A small file may be up before it is first seen here: one that comes
    /// already done counts too.
    fn settle(
        &mut self,
        all: HashSet<PathBuf>,
        needed: HashSet<PathBuf>,
        now: Instant,
    ) -> Vec<PathBuf> {
        for folder in self.needed.iter().chain(all.difference(&self.all)) {
            if !needed.contains(folder) {
                self.over.insert(folder.clone(), now);
            }
        }
        self.over.retain(|folder, _| !needed.contains(folder));
        self.all = all;
        self.needed = needed;
        let gone: Vec<PathBuf> = self
            .over
            .iter()
            .filter(|(_, since)| now.duration_since(**since) >= FILES_GRACE)
            .map(|(folder, _)| folder.clone())
            .collect();
        for folder in &gone {
            self.over.remove(folder);
        }
        gone
    }
}

// ---------- How far they are ----------

/// What is read of a `transfer-progress`.
#[derive(Debug, Deserialize)]
struct Moved {
    id: String,
    kind: String,
    name: String,
    phase: String,
    bytes_done: u64,
    bytes_total: u64,
}

/// One upload of the batch, in bytes moved: a photo's count twice, as they
/// come from Photos and as they go up.
#[derive(Debug, Default)]
struct Share {
    photo: bool,
    /// What it is expected to be, until its files say so.
    expected: u64,
    /// Bytes of stretches that are over: another file of it (a Live Photo's
    /// video), another phase, or the same one from the start.
    passed: u64,
    name: String,
    phase: String,
    done: u64,
    total: u64,
    over: bool,
}

impl Share {
    fn new(job: &Job) -> Self {
        // A size nobody knows, or almost none, still counts for something.
        const LEAST: u64 = 1 << 20;
        let photo = matches!(job.spec, JobSpec::UploadPhoto { .. });
        Self {
            photo,
            expected: job.size.max(LEAST) * if photo { 2 } else { 1 },
            ..Self::default()
        }
    }

    fn hear(&mut self, moved: Moved) {
        if moved.name != self.name || moved.phase != self.phase || moved.bytes_done < self.done {
            self.passed += self.done;
            self.done = 0;
            self.total = 0;
        }
        // «done» and «error» repeat what the upload already said.
        if !matches!(moved.phase.as_str(), "done" | "error") {
            self.done = moved.bytes_done;
            self.total = moved.bytes_total.max(moved.bytes_done);
        }
        self.name = moved.name;
        self.phase = moved.phase;
    }

    /// Bytes moved, and those it will have moved by its end. The first never
    /// goes back, and grows for as long as anything moves: iOS stops a task
    /// that doesn't.
    fn bytes(&self) -> (u64, u64) {
        let moved = self.passed + self.done;
        if self.over {
            let whole = moved.max(self.expected);
            return (whole, whole);
        }
        let to_come = if self.photo && self.phase == "export" {
            self.total
        } else {
            0
        };
        let left = self.total - self.done + to_come;
        (moved, (moved + left).max(self.expected).max(moved + 1))
    }
}

/// The uploads since there were none to do: what iOS shows of them while the
/// app isn't in sight.
#[derive(Default)]
struct Batch {
    jobs: HashMap<String, Share>,
    failed: bool,
}

impl Batch {
    /// The queue as it is now. Returns whether there are uploads to do.
    fn look(&mut self, view: &QueueView) -> bool {
        let uploads = || view.jobs.iter().filter(|job| job.lane() == Lane::Upload);
        let to_do = |job: &Job| matches!(job.state, JobState::Queued | JobState::Running);
        for job in uploads() {
            if to_do(job) {
                let share = self
                    .jobs
                    .entry(job.id.clone())
                    .or_insert_with(|| Share::new(job));
                share.over = false;
            } else if let Some(share) = self.jobs.get_mut(&job.id) {
                share.over = true;
            }
        }
        // One removed doesn't count; one that ended does, though its row is
        // cleared.
        let here: HashSet<&str> = uploads().map(|job| job.id.as_str()).collect();
        self.jobs
            .retain(|id, share| share.over || here.contains(id.as_str()));
        self.failed = uploads()
            .any(|job| job.state == JobState::Failed && self.jobs.contains_key(&job.id));
        view.paused.is_none() && uploads().any(to_do)
    }

    /// They are all over, or wait for the user: the next is another batch.
    fn close(&mut self) {
        if self.jobs.values().all(|share| share.over) {
            self.jobs.clear();
        }
    }

    /// Whether every one of them is up.
    fn whole(&self) -> bool {
        !self.failed && self.jobs.values().all(|share| share.over)
    }

    fn hear(&mut self, moved: Moved) {
        // A folder's files are `<id>/<…>`.
        let id = moved.id.split('/').next().unwrap_or_default();
        if moved.kind == "upload"
            && let Some(share) = self.jobs.get_mut(id)
        {
            share.hear(moved);
        }
    }

    fn bytes(&self) -> (u64, u64) {
        self.jobs.values().fold((0, 0), |(done, total), share| {
            let (its_done, its_total) = share.bytes();
            (done + its_done, total + its_total)
        })
    }

    /// «3 de 12», the third being the one under way.
    fn text(&self) -> String {
        let total = self.jobs.len();
        let over = self.jobs.values().filter(|share| share.over).count();
        format!("{} de {total}", (over + 1).min(total))
    }
}

#[cfg(mobile)]
mod device {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::sync::{Mutex, OnceLock};

    use tauri::{AppHandle, Emitter, Listener, Manager, State};
    use tokio::sync::oneshot;

    use super::*;
    use crate::commands::AppState;
    use crate::{ios_app, ios_backup, photos};

    type Picked = extern "C" fn(*mut c_void, *const c_char);
    #[cfg(target_os = "ios")]
    type Picker = unsafe extern "C" fn(*mut c_void, Picked);
    #[cfg(target_os = "android")]
    type Picker = unsafe fn(*mut c_void, Picked);

    #[cfg(target_os = "android")]
    use crate::phone_android::{
        cumulo_network_watch, cumulo_open_settings, cumulo_pick_files, cumulo_pick_photos,
        cumulo_readable_behind, cumulo_uploads_begin, cumulo_uploads_end, cumulo_uploads_prepare,
        cumulo_uploads_progress,
    };
    #[cfg(target_os = "ios")]
    unsafe extern "C" {
        fn cumulo_pick_photos(context: *mut c_void, picked: Picked);
        fn cumulo_pick_files(context: *mut c_void, picked: Picked);
        fn cumulo_readable_behind(path: *const c_char);
        fn cumulo_open_settings();
        fn cumulo_network_watch(changed: extern "C" fn(c_int));
        fn cumulo_uploads_prepare(event: extern "C" fn(c_int));
        fn cumulo_uploads_begin(title: *const c_char, subtitle: *const c_char);
        fn cumulo_uploads_progress(done: i64, total: i64, subtitle: *const c_char);
        fn cumulo_uploads_end(whole: bool);
    }

    /// What iOS calls has no other way to the app.
    static APP: OnceLock<AppHandle> = OnceLock::new();
    /// Locked before the queue, never the other way round.
    static GATE: Mutex<Gate> = Mutex::new(Gate::new());

    fn uploads() -> Uploads {
        GATE.lock().unwrap().uploads()
    }

    /// Whether they may go with mobile data.
    pub fn mobile_data() -> bool {
        uploads().mobile_data
    }

    /// Whether they wait for something: a network, or the app in sight.
    pub fn held() -> bool {
        uploads().held.is_some()
    }

    fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
        app.path().app_data_dir().map_err(|e| e.to_string())
    }

    fn picked_dir(app: &AppHandle) -> Result<PathBuf, String> {
        Ok(data_dir(app)?.join(PICKED))
    }

    // ---------- The gate ----------

    /// Change what the uploads may do; the queue does as it says, and the
    /// window is told. `at_once` stops the one under way too, when it may no
    /// longer go on; else it has `NETWORK_GRACE`.
    fn change(app: &AppHandle, at_once: bool, how: impl FnOnce(&mut Gate)) {
        let mut gate = GATE.lock().unwrap();
        let before = gate.uploads();
        how(&mut gate);
        let now = gate.uploads();
        let queue = &app.state::<AppState>().queue;
        queue.hold_auto(app, now.holds_auto());
        match now.held {
            None => queue.release_uploads(app),
            Some(Held::Background) => queue.hold_uploads(app, true),
            Some(Held::Network) => {
                queue.hold_uploads(app, at_once);
                if before.held != now.held && !at_once {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(NETWORK_GRACE).await;
                        let gate = GATE.lock().unwrap();
                        if gate.uploads().held.is_some() {
                            app.state::<AppState>().queue.hold_uploads(&app, true);
                        }
                    });
                }
            }
        }
        if now != before {
            let _ = app.emit("ios-uploads-changed", now);
        }
    }

    /// An upload found no way to O2: the rest would find none either. They
    /// wait a little, and try again.
    pub fn unreachable(app: &AppHandle) {
        change(app, false, |gate| gate.unreachable = true);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(UNREACHABLE_WAIT).await;
            change(&app, false, |gate| gate.unreachable = false);
        });
    }

    extern "C" fn network_changed(kind: c_int) {
        if let Some(app) = APP.get() {
            change(app, false, |gate| {
                gate.network = Network::of(kind);
                gate.unreachable = false;
            });
            if Network::of(kind) != Network::None {
                ios_backup::look_again();
            }
        }
    }

    /// What iOS does with the app (`CumuloInSight` and the rest, in
    /// uploads_ios.m), on the main thread.
    extern "C" fn app_event(event: c_int) {
        let Some(app) = APP.get() else { return };
        match event {
            1 => {
                change(app, true, |gate| gate.cut = true);
                ios_backup::stopping(app);
                // iOS may end the app as soon as this returns.
                app.state::<AppState>().queue.flush(Duration::from_secs(2));
            }
            2 => change(app, false, |gate| gate.cut = false),
            // iOS woke it for the automatic copy, or wants no more of that.
            3 => {
                change(app, false, |gate| {
                    gate.cut = false;
                    gate.unreachable = false;
                });
                ios_backup::woken(app);
            }
            4 => {
                ios_backup::asleep(app);
                app.state::<AppState>().queue.flush(Duration::from_secs(2));
            }
            _ => {
                change(app, false, |gate| {
                    gate.cut = false;
                    gate.unreachable = false;
                });
                ios_backup::in_sight(app);
            }
        }
    }

    // ---------- As the app starts ----------

    /// The queue as it was saved, before anything reads it: its chosen files
    /// may be elsewhere now.
    pub fn restored(app: &AppHandle, view: QueueView) -> QueueView {
        match picked_dir(app) {
            Ok(root) => moved(&root, view),
            Err(_) => view,
        }
    }

    fn preference(app: &AppHandle) -> Result<PathBuf, String> {
        Ok(data_dir(app)?.join("ios-uploads.json"))
    }

    /// Before the queue's lanes start: whether the uploads may, and what no
    /// job needs any more goes. Not if the queue saved couldn't be read
    /// (`Queue::set_aside`): its jobs may be had again, and the files they
    /// need are nowhere else.
    pub fn prepare(app: &AppHandle) {
        let _ = APP.set(app.clone());
        let remembered = preference(app).map(|file| remembered(&file)).unwrap_or_default();
        let queue = &app.state::<AppState>().queue;
        if let Ok(root) = picked_dir(app)
            && !queue.set_aside()
        {
            prune(&root, &queue.look(|view| needed(&root, view)));
        }
        change(app, true, |gate| {
            gate.mobile_data = remembered.mobile_data;
            gate.once = remembered.once;
        });
        // SAFETY: both functions may be called from any thread, for as long
        // as the app runs.
        unsafe {
            cumulo_uploads_prepare(app_event);
            cumulo_network_watch(network_changed);
        }
    }

    fn c(text: &str) -> CString {
        CString::new(text).unwrap_or_default()
    }

    /// For as long as the app runs: ask iOS to let the uploads go on while
    /// there are, say how far they are, and remove the files that are up.
    pub async fn run(app: AppHandle) {
        static BATCH: Mutex<Option<Batch>> = Mutex::new(None);
        fn batch<T>(with: impl FnOnce(&mut Batch) -> T) -> T {
            with(BATCH.lock().unwrap().get_or_insert_default())
        }
        app.listen_any("transfer-progress", |event| {
            if let Ok(moved) = serde_json::from_str::<Moved>(event.payload()) {
                batch(|batch| batch.hear(moved));
            }
        });

        let queue = &app.state::<AppState>().queue;
        let root = picked_dir(&app).ok();
        let mut files = Files::default();
        // iOS was asked to let them go on.
        let mut asked = false;
        let mut waiting: Option<Instant> = None;
        loop {
            let changed = queue.changed();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let (to_do, (all, needed)) = queue.look(|view| {
                let files = root
                    .as_deref()
                    .map(|root| (files_of(root, view, |_| true), needed(root, view)));
                (batch(|batch| batch.look(view)), files.unwrap_or_default())
            });
            let now = Instant::now();
            for folder in files.settle(all, needed, now) {
                let _ = std::fs::remove_dir_all(folder);
            }

            // What was let go on mobile data this once is up.
            if uploads().once && !queue.look(chosen_to_do) {
                let _ = allow_mobile_data(&app, false, false);
            }
            let held = uploads().held;
            waiting = match held {
                Some(Held::Network) => waiting.or(Some(now)),
                _ => None,
            };
            let going = to_do
                && match held {
                    None => true,
                    Some(Held::Network) => waiting.is_some_and(|since| since.elapsed() < LINGER),
                    Some(Held::Background) => false,
                };
            let ((done, total), text, whole) =
                batch(|batch| (batch.bytes(), c(&batch.text()), batch.whole()));
            // SAFETY: the strings are copied before each returns.
            unsafe {
                if going && !asked {
                    cumulo_uploads_begin(c"Subiendo a O2 Cloud".as_ptr(), text.as_ptr());
                }
                if going {
                    cumulo_uploads_progress(done as i64, total as i64, text.as_ptr());
                } else if asked {
                    cumulo_uploads_end(whole);
                }
            }
            asked = going;
            if !to_do {
                batch(Batch::close);
            }

            let look_again = if going || !files.over.is_empty() {
                Duration::from_secs(1)
            } else {
                Duration::from_secs(3600)
            };
            tokio::select! {
                // Not at every change of a big queue.
                _ = changed => tokio::time::sleep(Duration::from_millis(200)).await,
                _ = tokio::time::sleep(look_again) => {}
            }
        }
    }

    // ---------- Commands ----------

    extern "C" fn picked(context: *mut c_void, json: *const c_char) {
        // SAFETY: the box `pick` left, given back once.
        let tell =
            unsafe { Box::from_raw(context.cast::<oneshot::Sender<Option<Vec<String>>>>()) };
        let chosen = (!json.is_null()).then(|| {
            // SAFETY: a string of iOS's, alive until this returns.
            let json = unsafe { CStr::from_ptr(json) };
            serde_json::from_slice(json.to_bytes()).unwrap_or_default()
        });
        let _ = tell.send(chosen);
    }

    /// Show one of the pickers and wait for what is chosen.
    async fn pick(with: Picker) -> Result<Vec<String>, String> {
        let (tell, chosen) = oneshot::channel::<Option<Vec<String>>>();
        // SAFETY: `picked` is called once, with this context.
        unsafe { with(Box::into_raw(Box::new(tell)).cast(), picked) };
        match chosen.await {
            Ok(Some(chosen)) => Ok(chosen),
            _ => Err("No se ha podido abrir el selector: vuelve a intentarlo.".into()),
        }
    }

    #[derive(Serialize)]
    pub struct PickedPhotos {
        photos: Vec<photos::Chosen>,
        /// Chosen, but out of what the user lets the app see.
        unreadable: usize,
    }

    #[tauri::command]
    pub async fn ios_pick_photos() -> Result<PickedPhotos, String> {
        let mut access = photos::authorization_status();
        if access == "not_determined" {
            access = photos::request_access().await?;
        }
        if !matches!(access.as_str(), "authorized" | "limited") {
            return Err(format!(
                "Cúmulo no tiene permiso para ver tus fotos: dáselo en Ajustes del {}.",
                crate::PHONE
            ));
        }
        let mut ids = pick(cumulo_pick_photos).await?;
        let chosen = ids.len();
        // One iOS gives no identifier of can't be read either.
        ids.retain(|id| !id.is_empty());
        let nameless = chosen - ids.len();
        if ids.is_empty() {
            return Ok(PickedPhotos {
                photos: Vec::new(),
                unreadable: nameless,
            });
        }
        let (photos, missing) = photos::chosen(ids).await?;
        Ok(PickedPhotos {
            photos,
            unreadable: missing + nameless,
        })
    }

    #[tauri::command]
    pub async fn ios_pick_files(app: AppHandle) -> Result<Vec<PickedFile>, String> {
        let root = picked_dir(&app)?;
        let chosen = pick(cumulo_pick_files).await?;
        if chosen.is_empty() {
            return Ok(Vec::new());
        }
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        ios_app::no_backup(&root);
        let mut files = Vec::new();
        let discard = |files: &[PickedFile]| {
            for file in files {
                if let Some(folder) = folder_of(&root, Path::new(&file.path)) {
                    let _ = std::fs::remove_dir_all(folder);
                }
            }
        };
        for from in &chosen {
            match take(&root, Path::new(from)) {
                Ok(Some(file)) => {
                    // SAFETY: the string is copied before it returns.
                    unsafe { cumulo_readable_behind(c(&file.path).as_ptr()) };
                    files.push(file);
                }
                Ok(None) => {}
                Err(error) => {
                    discard(&files);
                    return Err(error);
                }
            }
        }
        // They are here already: what counts is what they leave.
        let size: u64 = files.iter().map(|file| file.size).sum();
        if let Some(problem) = ios_app::problem_with_room(size) {
            discard(&files);
            return Err(problem);
        }
        Ok(files)
    }

    /// Chosen, and not to be uploaded in the end. One the queue has stays.
    #[tauri::command]
    pub fn ios_discard_files(
        app: AppHandle,
        state: State<'_, AppState>,
        paths: Vec<String>,
    ) -> Result<(), String> {
        let root = picked_dir(&app)?;
        let needed = state.queue.look(|view| needed(&root, view));
        for path in &paths {
            if let Some(folder) = folder_of(&root, Path::new(path))
                && !needed.contains(&folder)
            {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
        Ok(())
    }

    #[tauri::command]
    pub fn ios_open_settings() {
        // SAFETY: may be called at any time.
        unsafe { cumulo_open_settings() };
    }

    #[tauri::command]
    pub fn ios_uploads() -> Uploads {
        uploads()
    }

    fn allow_mobile_data(app: &AppHandle, allow: bool, once: bool) -> Result<(), String> {
        let json = serde_json::to_vec(&Remembered {
            mobile_data: allow,
            once,
        })
        .map_err(|e| e.to_string())?;
        let saved = crate::queue::write_json(&preference(app)?, &json);
        change(app, true, |gate| {
            gate.mobile_data = allow;
            gate.once = once;
        });
        saved.map_err(|e| format!("No se pudo guardar el ajuste: {e}"))
    }

    /// Whether they may use mobile data too: with `once`, only those chosen
    /// by hand that are in the queue now. Told not to, the one under way on
    /// it stops at once.
    #[tauri::command]
    pub fn ios_uploads_mobile_data(
        app: AppHandle,
        allow: bool,
        once: Option<bool>,
    ) -> Result<(), String> {
        allow_mobile_data(&app, allow, allow && once.unwrap_or(false))
    }
}

#[cfg(mobile)]
pub use device::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::Outcome;

    fn file(id: &str, path: &str, size: u64) -> Job {
        let spec = JobSpec::UploadPath {
            path: path.into(),
            folder_id: None,
            folder_path: "/".into(),
            on_conflict: None,
            known_sha256: None,
            zip: false,
            sync: None,
        };
        Job::new(id.into(), spec, id.into(), size, None)
    }

    fn photo(id: &str, size: u64) -> Job {
        let spec = JobSpec::UploadPhoto {
            asset_id: format!("{id}/L0/001"),
            folder_id: None,
            folder_path: String::new(),
            auto: false,
        };
        Job::new(id.into(), spec, id.into(), size, None)
    }

    fn queue(jobs: Vec<Job>) -> QueueView {
        let mut view = QueueView::default();
        view.jobs = jobs;
        view
    }

    fn scratch() -> PathBuf {
        let root = std::env::temp_dir().join(format!("cumulo-picked-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn gate(network: Network, mobile_data: bool) -> Gate {
        Gate {
            mobile_data,
            network,
            ..Gate::new()
        }
    }

    #[test]
    fn mobile_data_is_used_only_if_the_user_said_so() {
        let held = |network, mobile_data| gate(network, mobile_data).uploads().held;
        assert_eq!(held(Network::Wifi, false), None);
        assert_eq!(held(Network::Mobile, false), Some(Held::Network));
        assert_eq!(held(Network::Mobile, true), None);
        assert_eq!(held(Network::None, true), Some(Held::Network));
        // Nothing starts before the network is known.
        assert_eq!(Gate::new().uploads().held, Some(Held::Network));
        assert_eq!(
            [0, 1, 2].map(Network::of),
            [Network::None, Network::Wifi, Network::Mobile]
        );
    }

    #[test]
    fn cut_by_ios_they_wait_for_the_app_whatever_the_network() {
        for network in [Network::Wifi, Network::Mobile, Network::None] {
            let gate = Gate {
                cut: true,
                ..gate(network, false)
            };
            assert_eq!(gate.uploads().held, Some(Held::Background));
        }
    }

    #[test]
    fn a_wifi_that_doesnt_get_to_o2_is_told_as_no_network() {
        let gate = Gate {
            unreachable: true,
            ..gate(Network::Wifi, true)
        };
        let told = serde_json::to_value(gate.uploads()).unwrap();
        assert_eq!(
            told,
            serde_json::json!({"mobile_data": true, "once": false, "network": "none", "held": "network"})
        );
    }

    #[test]
    fn this_once_on_mobile_data_isnt_for_the_automatic_copy() {
        let mut once = gate(Network::Mobile, true);
        assert!(!once.uploads().holds_auto());
        once.once = true;
        assert!(once.uploads().holds_auto());
        assert_eq!(once.uploads().held, None);
        once.network = Network::Wifi;
        assert!(!once.uploads().holds_auto());

        let auto = |job: Job| Job {
            spec: JobSpec::UploadPhoto {
                asset_id: "x".into(),
                folder_id: None,
                folder_path: "/".into(),
                auto: true,
            },
            ..job
        };
        assert!(chosen_to_do(&queue(vec![auto(photo("a", 1)), photo("b", 1)])));
        assert!(!chosen_to_do(&queue(vec![auto(photo("a", 1))])));
    }

    #[test]
    fn the_choice_of_mobile_data_is_no_until_it_is_saved() {
        let root = scratch();
        let file = root.join("ios-uploads.json");
        assert!(!remembered(&file).mobile_data);
        std::fs::write(&file, "{\"mobile_data\":true}").unwrap();
        assert!(remembered(&file).mobile_data);
        std::fs::write(&file, "no es JSON").unwrap();
        assert!(!remembered(&file).mobile_data);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_chosen_file_keeps_its_name_its_bytes_and_its_date() {
        let (root, inbox) = (scratch(), scratch());
        let from = inbox.join("Año nuevo.txt");
        std::fs::write(&from, "hola").unwrap();
        let taken_on = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        std::fs::File::options()
            .write(true)
            .open(&from)
            .unwrap()
            .set_modified(taken_on)
            .unwrap();

        let kept = take(&root, &from).unwrap().unwrap();
        assert_eq!((kept.name.as_str(), kept.size), ("Año nuevo.txt", 4));
        assert!(!from.exists(), "moved, not copied");
        assert_eq!(std::fs::read(&kept.path).unwrap(), b"hola");
        let meta = std::fs::metadata(&kept.path).unwrap();
        assert_eq!(meta.modified().unwrap(), taken_on);

        // Another of the same name doesn't take its place; a folder isn't one.
        std::fs::write(&from, "adiós").unwrap();
        let other = take(&root, &from).unwrap().unwrap();
        assert_ne!(other.path, kept.path);
        assert!(take(&root, &inbox).unwrap().is_none());
        assert!(take(&root, &inbox.join("no está")).is_err());
        for dir in [root, inbox] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn only_a_chosen_files_own_folder_is_ever_removed() {
        let root = Path::new("/datos/ios-picked");
        let of = |path: &str| folder_of(root, Path::new(path));
        assert_eq!(
            of("/datos/ios-picked/uno/a.txt"),
            Some("/datos/ios-picked/uno".into())
        );
        for path in [
            "/datos/ios-picked",
            "/datos/ios-picked/uno",
            "/datos/ios-picked/../queue.json",
            "/datos/ios-picked/uno/..",
            "/datos/ios-picked/uno/../../queue.json",
            "/datos/ios-picked/uno/dos/a.txt",
            "/datos/ios-picked-no/uno/a.txt",
            "/datos/queue.json",
            "ios-picked/uno/a.txt",
            "",
        ] {
            assert_eq!(of(path), None, "{path}");
        }
    }

    #[test]
    fn the_queue_finds_its_files_where_the_app_is_now() {
        let root = Path::new("/nuevo/Library/Application Support/app/ios-picked");
        let old = "/viejo/Library/Application Support/app/ios-picked/uno/a.txt";
        let mut view = queue(vec![
            file("a", old, 1),
            file("b", "/otra/b.txt", 1),
            photo("c", 1),
        ]);
        view.cleanups = vec![file("d", old, 1)];
        let now = moved(root, view.clone());
        let path = |job: &Job| match &job.spec {
            JobSpec::UploadPath { path, .. } => path.clone(),
            _ => String::new(),
        };
        let expected = root.join("uno/a.txt").to_string_lossy().into_owned();
        assert_eq!(path(&now.jobs[0]), expected);
        assert_eq!(path(&now.cleanups[0]), expected);
        assert_eq!(now.jobs[1..], view.jobs[1..]);
        assert_eq!(moved(root, now.clone()), now, "already there");
    }

    #[test]
    fn a_file_stays_until_its_upload_ends_well() {
        let root = scratch();
        let path = |name: &str| root.join(name).join("a.txt");
        let job = |name: &str, state: JobState| Job {
            state,
            ..file(name, &path(name).to_string_lossy(), 1)
        };
        let conflict = Job {
            conflicts: vec![serde_json::json!({"name": "a.txt"})],
            ..job("conflicto", JobState::Done)
        };
        let view = queue(vec![
            job("espera", JobState::Queued),
            job("falló", JobState::Failed),
            conflict,
            job("subido", JobState::Done),
        ]);
        for name in ["espera", "falló", "conflicto", "subido", "sin cola"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(path(name), "x").unwrap();
        }
        prune(&root, &needed(&root, &view));
        for name in ["espera", "falló", "conflicto"] {
            assert!(path(name).exists(), "{name}");
        }
        for name in ["subido", "sin cola"] {
            assert!(!root.join(name).exists(), "{name}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_conflict_answered_has_time_to_upload_its_file_again() {
        let one = || HashSet::from([PathBuf::from("/p/uno")]);
        let none = HashSet::new;
        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        let mut files = Files::default();
        assert!(files.settle(one(), one(), start).is_empty());
        // Answered: for a moment no job needs it, until the new one does.
        assert!(files.settle(none(), none(), after(1)).is_empty());
        assert!(files.settle(one(), one(), after(2)).is_empty());
        assert!(files.settle(one(), one(), after(60)).is_empty());
        // Up: it goes, once, though its job stays in the list.
        assert!(files.settle(one(), none(), after(61)).is_empty());
        assert!(files.settle(one(), none(), after(63)).is_empty());
        assert_eq!(
            files.settle(one(), none(), after(66)),
            [PathBuf::from("/p/uno")]
        );
        assert!(files.settle(one(), none(), after(90)).is_empty());
        assert!(files.over.is_empty());
    }

    #[test]
    fn a_file_up_before_it_is_looked_at_goes_too() {
        let one = || HashSet::from([PathBuf::from("/p/uno")]);
        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        let mut files = Files::default();
        assert!(
            files
                .settle(HashSet::new(), HashSet::new(), start)
                .is_empty()
        );
        assert!(files.settle(one(), HashSet::new(), after(1)).is_empty());
        assert_eq!(
            files.settle(one(), HashSet::new(), after(6)),
            [PathBuf::from("/p/uno")]
        );
        assert!(files.settle(one(), HashSet::new(), after(12)).is_empty());
        assert!(files.over.is_empty());
    }

    fn told(id: &str, name: &str, phase: &str, done: u64, total: u64) -> Moved {
        Moved {
            id: id.into(),
            kind: "upload".into(),
            name: name.into(),
            phase: phase.into(),
            bytes_done: done,
            bytes_total: total,
        }
    }

    const MB: u64 = 1 << 20;

    #[test]
    fn says_which_one_goes_up_of_how_many() {
        let mut view = queue(vec![
            file("a", "/a", 10 * MB),
            file("b", "/b", 10 * MB),
            photo("c", 10 * MB),
        ]);
        let mut batch = Batch::default();
        assert!(batch.look(&view));
        assert_eq!(batch.text(), "1 de 3");
        // The photo counts twice: read, and sent.
        assert_eq!(batch.bytes(), (0, 40 * MB));

        view.start_next(Lane::Upload);
        batch.hear(told("a", "a", "upload", 4 * MB, 10 * MB));
        assert_eq!(batch.bytes(), (4 * MB, 40 * MB));

        let up = Outcome {
            ok: true,
            ..Outcome::default()
        };
        view.finish("a", &up);
        assert!(batch.look(&view));
        assert_eq!(batch.text(), "2 de 3");
        assert_eq!(batch.bytes(), (10 * MB, 40 * MB));
        // Its row cleared, it still was the first of three; one taken out
        // before its turn isn't of them.
        view.jobs.retain(|job| job.id != "a");
        assert!(batch.look(&view));
        assert_eq!(batch.text(), "2 de 3");
        view.jobs.retain(|job| job.id != "b");
        assert!(batch.look(&view));
        assert_eq!(batch.text(), "2 de 2");

        view.start_next(Lane::Upload);
        view.finish("c", &up);
        assert!(!batch.look(&view));
        assert!(batch.whole());
        let (done, total) = batch.bytes();
        assert_eq!(done, total);

        // The next ones start from the first again.
        batch.close();
        view.jobs = vec![file("d", "/d", MB)];
        assert!(batch.look(&view));
        assert_eq!(batch.text(), "1 de 1");
    }

    #[test]
    fn a_pause_keeps_the_count_and_a_failure_isnt_whole() {
        let mut view = queue(vec![file("a", "/a", MB), file("b", "/b", MB)]);
        let mut batch = Batch::default();
        view.start_next(Lane::Upload);
        batch.look(&view);
        view.finish("a", &Outcome::default());
        view.pause();
        assert!(!batch.look(&view), "nothing to do while paused");
        batch.close();
        assert_eq!(batch.text(), "2 de 2");
        view.resume();
        assert!(batch.look(&view));
        view.start_next(Lane::Upload);
        view.finish(
            "b",
            &Outcome {
                ok: true,
                ..Outcome::default()
            },
        );
        assert!(!batch.look(&view));
        assert!(!batch.whole(), "one didn't go up");
    }

    #[test]
    fn progress_never_goes_back_nor_stops_while_bytes_move() {
        let mut batch = Batch::default();
        // A Live Photo: only the photo's size is known beforehand.
        batch.look(&queue(vec![photo("a", 4 * MB)]));
        let mut last = 0;
        for (name, phase, done, total) in [
            ("a.heic", "export", 2 * MB, 4 * MB),
            ("a.heic", "export", 4 * MB, 4 * MB),
            ("a.heic", "upload", MB, 4 * MB),
            // Cut, and sent again from the start.
            ("a.heic", "upload", MB / 2, 4 * MB),
            ("a.heic", "upload", 4 * MB, 4 * MB),
            ("a.mov", "export", MB, 9 * MB),
            ("a.mov", "upload", 9 * MB, 9 * MB),
        ] {
            batch.hear(told("a", name, phase, done, total));
            let (moved, whole) = batch.bytes();
            assert!(moved > last, "{name} {phase}: {moved} after {last}");
            assert!(moved < whole, "not over yet: {moved} of {whole}");
            last = moved;
        }
        // What isn't an upload of the batch says nothing.
        batch.hear(told("otro", "a.mov", "upload", 99 * MB, 99 * MB));
        batch.hear(Moved {
            kind: "download".into(),
            ..told("a", "a.mov", "download", 99 * MB, 99 * MB)
        });
        assert_eq!(batch.bytes().0, last);
    }
}
