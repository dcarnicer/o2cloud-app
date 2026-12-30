//! The automatic copy of the iPhone's photos: the new photos and videos of
//! its library go up by themselves, each once.
//!
//! Off until the user turns it on in Ajustes. From then on it sends what
//! comes into the library; what was there already, only if asked to. It
//! deletes nothing, neither here nor in O2, and sends nothing again: not what
//! O2 has already, whoever put it there (`same_photo`), nor what it sent and
//! was edited here or deleted there afterwards (`Kept::settled`).
//!
//! It only decides what to send. The queue sends it, as it does the photos
//! chosen by hand, and those don't wait for a whole library: only a few of
//! its own are in the queue at once (`AT_ONCE`). It looks at the library when
//! the app is opened, and when iOS wakes it for this (`uploads_ios.m`).
//!
//! What can be decided without an iPhone is tested on any system.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::photo_cache::CheapAsset;
use crate::queue::{Job, JobSpec, JobState, QueueView};
use crate::service::Service;

/// Its own jobs in the queue at once, those that failed included: if all
/// fail, no more are sent to fail too.
const AT_ONCE: usize = 20;

/// One that failed goes again by itself after this long, and this many times
/// at most while the app runs.
const RETRY_AFTER: Duration = Duration::from_secs(3600);
const RETRIES: u8 = 3;

/// PhotoKit's identifier of an item (`<UUID>/L0/001`), less what they all end
/// in: there may be tens of thousands of them.
fn short(id: &str) -> &str {
    id.split('/').next().unwrap_or(id)
}

/// The account the copy is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Account {
    service: Service,
    phone: Option<String>,
}

impl Account {
    /// Whether it is the session's. One whose phone nobody has said yet
    /// may be.
    fn is(&self, service: Service, phone: Option<&str>) -> bool {
        self.service == service && crate::queue::phones_fit(self.phone.as_deref(), phone)
    }
}

fn yes() -> bool {
    true
}

/// What is remembered (`<app data>/ios-backup.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    account: Option<Account>,
    #[serde(default = "yes")]
    videos: bool,
    /// The videos of the Live Photos too.
    #[serde(default)]
    live_videos: bool,
    /// When it was turned on, in Unix milliseconds.
    #[serde(default)]
    since: i64,
    /// When it last had nothing left to send.
    #[serde(default)]
    up_to_date: Option<i64>,
    /// How many times iOS has woken the app since, and the last one.
    #[serde(default)]
    wakes: u32,
    #[serde(default)]
    woken: Option<i64>,
    /// In the library when it was turned on: not sent unless asked to.
    #[serde(default)]
    before: HashSet<String>,
    /// Dealt with: sent, found in O2, or taken out of the queue by the user.
    #[serde(default)]
    settled: HashSet<String>,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            enabled: false,
            account: None,
            videos: true,
            live_videos: false,
            since: 0,
            up_to_date: None,
            wakes: 0,
            woken: None,
            before: HashSet::new(),
            settled: HashSet::new(),
        }
    }
}

fn kept(file: &Path) -> Kept {
    std::fs::read(file)
        .ok()
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

impl Kept {
    /// Turned on for `account`, with `library` in the phone, at `now`.
    fn turn_on(&mut self, account: Account, library: &[CheapAsset], now: i64) {
        let same = self.account.as_ref().is_some_and(|own| {
            own.is(account.service, account.phone.as_deref())
        });
        if !same {
            // What another account has says nothing of this one.
            self.settled.clear();
        }
        self.account = Some(account);
        self.enabled = true;
        self.since = now;
        self.up_to_date = None;
        self.wakes = 0;
        self.woken = None;
        self.before = library
            .iter()
            .map(|asset| short(&asset.id))
            .filter(|id| !self.settled.contains(*id))
            .map(str::to_string)
            .collect();
    }

    /// The library is the one it knew with other identifiers: a new iPhone,
    /// or this one restored. What was there before the copy began is still
    /// not to be sent; the rest is looked for in O2, as anything new.
    fn follow(&mut self, library: &[CheapAsset]) {
        let known = |id: &str| self.before.contains(id) || self.settled.contains(id);
        if library.is_empty()
            || self.before.is_empty() && self.settled.is_empty()
            || library.iter().any(|asset| known(short(&asset.id)))
        {
            return;
        }
        let since = self.since;
        // All of it, if the user asked for what there was before too.
        let whole = self.before.is_empty();
        self.settled.clear();
        self.before = library
            .iter()
            .filter(|asset| !whole && asset.date.is_none_or(|date| date < since))
            .map(|asset| short(&asset.id).to_string())
            .collect();
    }

    fn wants(&self, asset: &CheapAsset) -> bool {
        self.videos || asset.media_type != "video"
    }

    /// What of `library` is still to be looked at: not from before, nor dealt
    /// with, nor in the queue (`queued`).
    fn unseen(&self, library: &[CheapAsset], queued: &HashSet<String>) -> Vec<CheapAsset> {
        library
            .iter()
            .filter(|asset| {
                let id = short(&asset.id);
                self.wants(asset)
                    && !self.before.contains(id)
                    && !self.settled.contains(id)
                    && !queued.contains(id)
            })
            .cloned()
            .collect()
    }

    /// Those of `library` from before it was turned on.
    fn earlier(&self, library: &[CheapAsset]) -> Vec<CheapAsset> {
        library
            .iter()
            .filter(|asset| self.wants(asset) && self.before.contains(short(&asset.id)))
            .cloned()
            .collect()
    }

    fn settle(&mut self, id: &str) {
        let id = short(id);
        self.before.remove(id);
        self.settled.insert(id.to_string());
    }
}

/// The items of `library` of one kind and moment, to the millisecond: one
/// photo and its duplicate, which may be edited to be another photo.
fn twins(library: &[CheapAsset]) -> HashSet<String> {
    let mut moments: HashMap<(i64, &str), Vec<&str>> = HashMap::new();
    for asset in library {
        if let Some(date) = asset.date {
            moments
                .entry((date, &asset.media_type))
                .or_default()
                .push(&asset.id);
        }
    }
    moments
        .into_values()
        .filter(|ids| ids.len() > 1)
        .flatten()
        .map(str::to_string)
        .collect()
}

/// The item of the copy that `job` sends, if it is one of its own.
fn own(job: &Job) -> Option<&str> {
    match &job.spec {
        JobSpec::UploadPhoto {
            asset_id,
            auto: true,
            ..
        } => Some(asset_id),
        _ => None,
    }
}

/// The items of the library in the queue, chosen by hand or not.
fn queued(view: &QueueView) -> HashSet<String> {
    view.jobs
        .iter()
        .filter(|job| job.state != JobState::Done)
        .filter_map(|job| match &job.spec {
            JobSpec::UploadPhoto { asset_id, .. } => Some(short(asset_id).to_string()),
            _ => None,
        })
        .collect()
}

/// Its own jobs still to send, and those that failed.
fn own_jobs(view: &QueueView) -> (usize, usize) {
    view.jobs.iter().filter(|job| own(job).is_some()).fold(
        (0, 0),
        |(left, failed), job| match job.state {
            JobState::Done => (left, failed),
            JobState::Failed => (left, failed + 1),
            _ => (left + 1, failed),
        },
    )
}

/// One to be sent, not in the queue yet.
#[derive(Debug, Clone, PartialEq)]
struct ToSend {
    id: String,
    name: String,
    size: u64,
    video: bool,
}

/// What of `pending` isn't in the queue yet, for the window to count it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Waiting {
    photos: usize,
    videos: usize,
    bytes: u64,
}

impl Waiting {
    fn of(pending: &[ToSend]) -> Self {
        let videos = pending.iter().filter(|one| one.video).count();
        Self {
            photos: pending.len() - videos,
            videos,
            bytes: pending.iter().map(|one| one.size).sum(),
        }
    }
}

/// Move into the queue as many of `pending` as fit now. One that got there
/// by hand meanwhile, or that is `settled`, is left out.
fn feed(
    pending: &mut Vec<ToSend>,
    settled: &HashSet<String>,
    view: &QueueView,
) -> Vec<ToSend> {
    if pending.is_empty() {
        return Vec::new();
    }
    let queued = queued(view);
    pending.retain(|one| {
        let id = short(&one.id);
        !queued.contains(id) && !settled.contains(id)
    });
    let (left, failed) = own_jobs(view);
    let room = AT_ONCE.saturating_sub(left + failed).min(pending.len());
    pending.drain(..room).collect()
}

/// When each one that failed was sent again by itself, and how many times.
#[derive(Default)]
struct Retries(HashMap<String, (u8, Instant)>);

impl Retries {
    /// Its own jobs that failed and are to be tried again now.
    fn due(&mut self, view: &QueueView, now: Instant) -> Vec<String> {
        let failed: Vec<&Job> = view
            .jobs
            .iter()
            .filter(|job| job.state == JobState::Failed && own(job).is_some())
            .collect();
        self.0.retain(|id, _| view.jobs.iter().any(|job| job.id == *id));
        let mut again = Vec::new();
        for job in failed {
            let (times, last) = self.0.get(&job.id).copied().unwrap_or((0, now));
            if times == 0 || times < RETRIES && now.duration_since(last) >= RETRY_AFTER {
                self.0.insert(job.id.clone(), (times + 1, now));
                again.push(job.id.clone());
            }
        }
        again
    }
}

/// How far a look at the library is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Looking {
    seen: usize,
    total: usize,
}

/// What the window is told (`ios_backup`, `ios-backup-changed`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Backup {
    enabled: bool,
    videos: bool,
    live_videos: bool,
    /// What the user lets the app see of Fotos, as `photos_access_status`:
    /// the copy needs all of it (`authorized`).
    access: String,
    looking: Option<Looking>,
    /// Still to be sent, in the queue or not yet.
    left: usize,
    /// Of those, the ones that aren't in the queue yet.
    waiting: Waiting,
    failed: usize,
    /// From before it was turned on, and not sent.
    earlier: usize,
    /// When it last had nothing left, in Unix milliseconds.
    up_to_date: Option<i64>,
    /// How many times iOS has woken the app for it, and the last one: only
    /// for «Copiar diagnóstico».
    wakes: u32,
    woken: Option<i64>,
    /// Why it couldn't look at the library, or at O2.
    problem: Option<String>,
}

/// What there is to send from before the copy was turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Earlier {
    photos: usize,
    videos: usize,
    bytes: u64,
    /// In O2 already.
    there: usize,
}

#[cfg(mobile)]
mod device {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use tauri::{AppHandle, Emitter, Manager};
    use tokio::sync::Notify;

    use super::*;
    use crate::commands::{self, AppState};
    use crate::photos::{self, PhotoAsset};

    #[cfg(target_os = "android")]
    use crate::phone_android::{cumulo_backup_over, cumulo_backup_register, cumulo_backup_wanted};
    #[cfg(target_os = "ios")]
    unsafe extern "C" {
        fn cumulo_backup_register();
        fn cumulo_backup_wanted(wanted: bool);
        fn cumulo_backup_over(whole: bool);
    }

    /// How many items are asked for their name and size at once.
    const NAMED_AT_ONCE: usize = 200;
    /// How often it looks by itself while the app runs.
    const LOOK_EVERY: Duration = Duration::from_secs(15 * 60);
    /// How often, at most, what is settled is written. What isn't in time is
    /// found in O2 by the next look.
    const SAVE_EVERY: Duration = Duration::from_secs(10);
    /// How long iOS keeps the app awake for a session that ended: the window
    /// renews it by itself, if Telefónica remembers the user (`backup.ts`).
    const LOGIN_PATIENCE: Duration = Duration::from_secs(25);

    #[derive(Default)]
    struct Engine {
        kept: Kept,
        dirty: bool,
        saved: Option<Instant>,
        pending: Vec<ToSend>,
        looking: Option<Looking>,
        earlier: usize,
        problem: Option<String>,
        /// Something was looked at or sent since it was last up to date.
        busy: bool,
        retries: Retries,
        /// When iOS last woke the app.
        awake_since: Option<Instant>,
        /// What the window was last told.
        told: Option<Backup>,
    }

    /// Locked before the queue, never the other way round, and never kept
    /// while waiting for anything.
    static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
    static LOOK: Notify = Notify::const_new();
    static FEED: Notify = Notify::const_new();
    /// A look is asked for, or under way.
    static TO_LOOK: AtomicBool = AtomicBool::new(false);
    /// One look at a time, a preview of what there was before included.
    static ONE_LOOK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn engine<T>(with: impl FnOnce(&mut Engine) -> T) -> T {
        with(ENGINE.lock().unwrap().get_or_insert_default())
    }

    fn file(app: &AppHandle) -> Result<PathBuf, String> {
        let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        Ok(dir.join("ios-backup.json"))
    }

    /// Write what is remembered, if it changed; not too often unless `now`.
    fn save(app: &AppHandle, now: bool) -> Result<(), String> {
        let json = engine(|engine| {
            let due = now || engine.saved.is_none_or(|at| at.elapsed() >= SAVE_EVERY);
            if !engine.dirty || !due {
                return None;
            }
            engine.dirty = false;
            engine.saved = Some(Instant::now());
            serde_json::to_vec(&engine.kept).ok()
        });
        let Some(json) = json else { return Ok(()) };
        crate::queue::write_json(&file(app)?, &json).map_err(|error| {
            engine(|engine| engine.dirty = true);
            format!("No se pudo guardar el ajuste: {error}")
        })
    }

    /// Whether it is on, for the account of the session.
    fn active(app: &AppHandle) -> bool {
        let state = app.state::<AppState>();
        let phone = state.phone();
        engine(|engine| {
            engine.kept.enabled
                && engine.kept.account.as_ref().is_some_and(|account| {
                    account.is(state.service().unwrap_or_default(), phone.as_deref())
                })
        })
    }

    fn status(app: &AppHandle) -> Backup {
        let enabled = active(app);
        let access = photos::authorization_status();
        let (left, failed) = app.state::<AppState>().queue.look(own_jobs);
        engine(|engine| Backup {
            enabled,
            videos: engine.kept.videos,
            live_videos: engine.kept.live_videos,
            access,
            looking: engine.looking,
            left: if enabled { left + engine.pending.len() } else { 0 },
            waiting: if enabled { Waiting::of(&engine.pending) } else { Waiting::default() },
            failed: if enabled { failed } else { 0 },
            earlier: if enabled { engine.earlier } else { 0 },
            up_to_date: engine.kept.up_to_date.filter(|_| enabled),
            wakes: engine.kept.wakes,
            woken: engine.kept.woken,
            problem: engine.problem.clone().filter(|_| enabled),
        })
    }

    /// Tell the window, if anything it shows changed.
    fn tell(app: &AppHandle) {
        let now = status(app);
        let changed = engine(|engine| {
            let changed = engine.told.as_ref() != Some(&now);
            engine.told = Some(now.clone());
            changed
        });
        if changed {
            let _ = app.emit("ios-backup-changed", now);
        }
    }

    /// The videos of the Live Photos it sends go too.
    pub fn live_videos(_app: &AppHandle) -> bool {
        engine(|engine| engine.kept.live_videos)
    }

    /// Before iOS is done opening the app, as it asks: what it wakes it for.
    pub fn register() {
        // SAFETY: called once, on the main thread, before the app runs.
        unsafe { cumulo_backup_register() };
    }

    /// As the app starts, before the queue's lanes do.
    pub fn prepare(app: &AppHandle) {
        let kept = file(app).map(|file| kept(&file)).unwrap_or_default();
        let enabled = kept.enabled;
        engine(|engine| {
            engine.earlier = kept.before.len();
            engine.kept = kept;
        });
        // SAFETY: may be called from any thread.
        unsafe { cumulo_backup_wanted(enabled) };
        look_again();
    }

    /// Look at the library when it can be: the app is in sight, there is
    /// another network, a session, or iOS woke it.
    pub fn look_again() {
        if engine(|engine| engine.kept.enabled) {
            TO_LOOK.store(true, Ordering::SeqCst);
            LOOK.notify_one();
        }
    }

    /// iOS is about to stop the app.
    pub fn stopping(app: &AppHandle) {
        let _ = save(app, true);
    }

    /// An upload ended well: of a photo chosen by hand too, which isn't to
    /// be sent again either.
    pub fn sent(job: &Job) {
        if let JobSpec::UploadPhoto { asset_id, .. } = &job.spec {
            engine(|engine| {
                if engine.kept.enabled {
                    engine.kept.settle(asset_id);
                    engine.dirty = true;
                }
            });
        }
    }

    /// The user took these out of the queue: they aren't put there again.
    pub fn removed(jobs: &[Job]) {
        engine(|engine| {
            for id in jobs
                .iter()
                .filter(|job| job.state != JobState::Done)
                .filter_map(own)
            {
                engine.kept.settle(id);
                engine.dirty = true;
            }
        });
    }

    fn looking(app: &AppHandle, looking: Option<Looking>) {
        engine(|engine| engine.looking = looking);
        tell(app);
    }

    /// `assets` with their names, telling the window how far it is.
    async fn named(app: &AppHandle, assets: Vec<CheapAsset>) -> Result<Vec<PhotoAsset>, String> {
        let details = app.state::<AppState>().photo_details.clone();
        let total = assets.len();
        let mut named = Vec::with_capacity(total);
        for (index, some) in assets.chunks(NAMED_AT_ONCE).enumerate() {
            looking(
                app,
                Some(Looking {
                    seen: index * NAMED_AT_ONCE,
                    total,
                }),
            );
            named.extend(photos::named(details.clone(), some.to_vec()).await?);
        }
        tokio::task::spawn_blocking(move || details.save_if_due(true));
        Ok(named)
    }

    /// Those of `assets` that O2 doesn't have. The ones it has are settled.
    async fn missing(
        app: &AppHandle,
        library: &[CheapAsset],
        assets: Vec<CheapAsset>,
    ) -> Result<Vec<PhotoAsset>, String> {
        let state = app.state::<AppState>();
        let mut assets = named(app, assets).await?;
        let twins = twins(library);
        let there = commands::photos_there(app, &state, &assets, &twins).await?;
        // `status` may have said only now whose session it is.
        if !active(app) {
            return Ok(Vec::new());
        }
        engine(|engine| {
            for id in &there {
                engine.kept.settle(id);
                engine.dirty = true;
            }
        });
        assets.retain(|asset| !there.contains(&asset.id));
        Ok(assets)
    }

    /// Look for what is new in the library, and leave it to be sent.
    async fn look(app: &AppHandle) -> Result<(), String> {
        if photos::authorization_status() != "authorized" {
            return Ok(());
        }
        let state = app.state::<AppState>();
        let library = photos::library().await?;
        let in_queue = state.queue.look(queued);
        let unseen = engine(|engine| {
            engine.kept.follow(&library);
            engine.earlier = engine.kept.earlier(&library).len();
            engine.kept.unseen(&library, &in_queue)
        });
        let to_send = if unseen.is_empty() {
            Vec::new()
        } else {
            missing(app, &library, unseen).await?
        };
        engine(|engine| {
            engine.busy = true;
            engine.pending = to_send
                .into_iter()
                .map(|asset| ToSend {
                    id: asset.id,
                    name: asset.name,
                    size: asset.size,
                    video: asset.media_type == "video",
                })
                .collect();
        });
        Ok(())
    }

    /// For as long as the app runs: look when asked to, and now and then.
    pub async fn run(app: AppHandle) {
        tauri::async_runtime::spawn(run_feed(app.clone()));
        loop {
            tokio::select! {
                _ = LOOK.notified() => {}
                _ = tokio::time::sleep(LOOK_EVERY) => {}
            }
            // Turned off meanwhile, or of another account.
            if !active(&app) {
                TO_LOOK.store(false, Ordering::SeqCst);
                tell(&app);
                FEED.notify_one();
                continue;
            }
            let looked = {
                let _one = ONE_LOOK.lock().await;
                TO_LOOK.store(true, Ordering::SeqCst);
                look(&app).await
            };
            if let Err(error) = &looked {
                eprintln!("Copia de fotos: {error}");
            }
            engine(|engine| {
                engine.looking = None;
                engine.problem = looked.err();
            });
            TO_LOOK.store(false, Ordering::SeqCst);
            FEED.notify_one();
        }
    }

    /// Whether iOS woke the app for the copy, and hasn't been told it is over.
    static WOKEN: AtomicBool = AtomicBool::new(false);

    /// Put into the queue what fits, note when there is nothing left, and
    /// let iOS stop the app once what it woke it for is done.
    async fn run_feed(app: AppHandle) {
        let queue = &app.state::<AppState>().queue;
        loop {
            let changed = queue.changed();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if active(&app) {
                let ready = engine(|engine| {
                    let Engine { pending, kept, .. } = engine;
                    queue.look(|view| feed(pending, &kept.settled, view))
                });
                if !ready.is_empty() {
                    let service = app.state::<AppState>().service();
                    let jobs = ready
                        .into_iter()
                        .map(|one| {
                            let spec = JobSpec::UploadPhoto {
                                asset_id: one.id,
                                folder_id: None,
                                folder_path: "/".into(),
                                auto: true,
                            };
                            let id = uuid::Uuid::new_v4().to_string();
                            Job::new(id, spec, one.name, one.size, service)
                        })
                        .collect();
                    queue.add(&app, jobs);
                }
                let (left, failed) = queue.look(own_jobs);
                let looked = !TO_LOOK.load(Ordering::SeqCst);
                engine(|engine| {
                    let left = left + engine.pending.len();
                    engine.busy |= left > 0;
                    if engine.busy
                        && looked
                        && left + failed == 0
                        && engine.problem.is_none()
                    {
                        engine.busy = false;
                        // Written with the next change: the next look says
                        // it again.
                        engine.kept.up_to_date = Some(crate::library::now_ms());
                    }
                });
            }
            let _ = save(&app, false);
            tell(&app);
            #[cfg(target_os = "android")]
            if WOKEN.load(Ordering::SeqCst) {
                renew_behind(&app);
            }
            if WOKEN.load(Ordering::SeqCst) && nothing_to_do(&app) {
                WOKEN.store(false, Ordering::SeqCst);
                let _ = save(&app, true);
                queue.flush(Duration::from_secs(2));
                let whole = queue.look(own_jobs).0 == 0
                    && engine(|engine| engine.pending.is_empty() && engine.problem.is_none());
                // SAFETY: may be called from any thread.
                unsafe { cumulo_backup_over(whole) };
            }
            let again = if engine(|engine| engine.dirty) || WOKEN.load(Ordering::SeqCst) {
                SAVE_EVERY
            } else {
                Duration::from_secs(3600)
            };
            tokio::select! {
                // Not at every change of a big queue.
                _ = changed => tokio::time::sleep(Duration::from_millis(200)).await,
                _ = FEED.notified() => {}
                _ = tokio::time::sleep(again) => {}
            }
        }
    }

    /// The session has ended, and there is something for it.
    fn wants_login(app: &AppHandle) -> bool {
        let stopped = app
            .state::<AppState>()
            .queue
            .look(|view| view.paused.is_some_and(crate::queue::Paused::ends_on_login));
        stopped
            || engine(|engine| engine.problem.as_deref() == Some(crate::cli::SESSION_EXPIRED))
    }

    /// The window renews a session that ended (`backup.ts`). Android opens
    /// the app with none: once each time it does, it is renewed here.
    #[cfg(target_os = "android")]
    fn renew_behind(app: &AppHandle) {
        if !wants_login(app)
            || crate::phone_android::has_window()
            || RENEWED.swap(true, Ordering::SeqCst)
        {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let (state, web) = (app.state::<AppState>(), Some("web".into()));
            match commands::login(app.clone(), state, None, web, None, None, None, Some(true)).await
            {
                Ok(_) => look_again(),
                Err(error) => {
                    eprintln!("Copia de fotos: {error}");
                    // Without a network, for one, the next time will do.
                    if error == crate::ios_login::ASKS {
                        crate::phone_android::ask_to_enter();
                    }
                }
            }
        });
    }

    #[cfg(target_os = "android")]
    static RENEWED: AtomicBool = AtomicBool::new(false);

    /// Nothing goes up, nor will until something changes that iOS keeping
    /// the app awake doesn't bring.
    fn nothing_to_do(app: &AppHandle) -> bool {
        if TO_LOOK.load(Ordering::SeqCst) {
            return false;
        }
        let just_woken = engine(|engine| {
            engine
                .awake_since
                .is_some_and(|at| at.elapsed() < LOGIN_PATIENCE)
        });
        if just_woken && wants_login(app) {
            return false;
        }
        let uploads = app.state::<AppState>().queue.look(|view| {
            view.paused.is_none()
                && view.jobs.iter().any(|job| {
                    job.lane() == crate::queue::Lane::Upload
                        && matches!(job.state, JobState::Queued | JobState::Running)
                })
        });
        !uploads || crate::ios_uploads::held()
    }

    /// Send again those that failed, if it is time to.
    fn retry_failed(app: &AppHandle) {
        if !active(app) {
            return;
        }
        let queue = &app.state::<AppState>().queue;
        let view = queue.view();
        let again = engine(|engine| engine.retries.due(&view, Instant::now()));
        if !again.is_empty() {
            queue.retry(app, &again);
        }
    }

    /// The app is in sight.
    pub fn in_sight(app: &AppHandle) {
        retry_failed(app);
        look_again();
    }

    /// iOS woke the app to look for photos.
    pub fn woken(app: &AppHandle) {
        WOKEN.store(true, Ordering::SeqCst);
        #[cfg(target_os = "android")]
        RENEWED.store(false, Ordering::SeqCst);
        engine(|engine| {
            engine.awake_since = Some(Instant::now());
            engine.kept.wakes += 1;
            engine.kept.woken = Some(crate::library::now_ms());
            engine.dirty = true;
        });
        in_sight(app);
        FEED.notify_one();
    }

    /// iOS wants no more of what it woke the app for.
    pub fn asleep(app: &AppHandle) {
        WOKEN.store(false, Ordering::SeqCst);
        stopping(app);
    }

    // ---------- Commands ----------

    #[tauri::command]
    pub fn ios_backup(app: AppHandle) -> Backup {
        status(&app)
    }

    /// Turn it on or off, and say what it sends. On, it asks for the
    /// permission to see Fotos if it was never asked for; without all of it,
    /// it stays off, and what is returned says so (`access`).
    #[tauri::command]
    pub async fn ios_backup_set(
        app: AppHandle,
        enabled: bool,
        videos: bool,
        live_videos: bool,
    ) -> Result<Backup, String> {
        let was = active(&app);
        if enabled && !was {
            if photos::authorization_status() == "not_determined" {
                photos::request_access().await?;
            }
            if photos::authorization_status() != "authorized" {
                return Ok(status(&app));
            }
            let (service, phone) = commands::session_account(&app).await?;
            let library = photos::library().await?;
            engine(|engine| {
                engine
                    .kept
                    .turn_on(Account { service, phone }, &library, crate::library::now_ms());
                engine.earlier = engine.kept.before.len();
                engine.pending.clear();
                engine.problem = None;
            });
        }
        engine(|engine| {
            engine.kept.enabled = enabled;
            engine.kept.videos = videos;
            engine.kept.live_videos = live_videos;
            engine.dirty = true;
            if !videos || !enabled {
                // Looked for again if it goes on.
                engine.pending.clear();
            }
        });
        if was && !enabled {
            let own: Vec<String> = app.state::<AppState>().queue.look(|view| {
                view.jobs
                    .iter()
                    .filter(|job| job.state != JobState::Done && own(job).is_some())
                    .map(|job| job.id.clone())
                    .collect()
            });
            commands::remove_jobs(&app, &own).await;
        }
        // SAFETY: may be called from any thread.
        unsafe { cumulo_backup_wanted(enabled) };
        let saved = save(&app, true);
        look_again();
        FEED.notify_one();
        saved.map(|()| status(&app))
    }

    /// What there is to send of the photos from before it was turned on.
    #[tauri::command]
    pub async fn ios_backup_earlier(app: AppHandle) -> Result<Earlier, String> {
        let _one = ONE_LOOK.lock().await;
        let found = async {
            let library = photos::library().await?;
            let earlier = engine(|engine| engine.kept.earlier(&library));
            let all = earlier.len();
            let missing = if earlier.is_empty() {
                Vec::new()
            } else {
                missing(&app, &library, earlier).await?
            };
            let videos = missing.iter().filter(|asset| asset.media_type == "video").count();
            engine(|engine| engine.earlier = missing.len());
            Ok(Earlier {
                photos: missing.len() - videos,
                videos,
                bytes: missing.iter().map(|asset| asset.size).sum(),
                there: all - missing.len(),
            })
        }
        .await;
        looking(&app, None);
        let _ = save(&app, true);
        found
    }

    /// Send them too: those of the kinds it sends now.
    #[tauri::command]
    pub async fn ios_backup_send_earlier(app: AppHandle) -> Result<Backup, String> {
        let library = photos::library().await?;
        engine(|engine| {
            for asset in engine.kept.earlier(&library) {
                engine.kept.before.remove(short(&asset.id));
            }
            engine.earlier = 0;
            engine.dirty = true;
        });
        let saved = save(&app, true);
        look_again();
        saved.map(|()| status(&app))
    }
}

#[cfg(mobile)]
pub use device::*;

#[cfg(test)]
mod tests {
    use super::*;

    const ON: i64 = 1_798_539_330_000;

    fn item(n: u32, date: i64, kind: &str) -> CheapAsset {
        CheapAsset {
            id: format!("ITEM-{n}/L0/001"),
            modified: date,
            date: Some(date),
            duration: 0.0,
            media_type: kind.into(),
            width: 1,
            height: 1,
        }
    }

    fn photo(n: u32, date: i64) -> CheapAsset {
        item(n, date, "photo")
    }

    fn account(phone: &str) -> Account {
        Account {
            service: Service::O2,
            phone: Some(phone.into()),
        }
    }

    fn numbers(assets: &[CheapAsset]) -> Vec<String> {
        assets.iter().map(|asset| short(&asset.id).to_string()).collect()
    }

    fn job(n: u32, auto: bool, state: JobState) -> Job {
        let spec = JobSpec::UploadPhoto {
            asset_id: format!("ITEM-{n}/L0/001"),
            folder_id: None,
            folder_path: "/".into(),
            auto,
        };
        let mut job = Job::new(format!("job-{n}"), spec, "IMG.HEIC".into(), 1, None);
        job.state = state;
        job
    }

    fn queue(jobs: Vec<Job>) -> QueueView {
        let mut view = QueueView::default();
        view.jobs = jobs;
        view
    }

    fn to_send(n: u32) -> ToSend {
        ToSend {
            id: format!("ITEM-{n}/L0/001"),
            name: "IMG.HEIC".into(),
            size: 1,
            video: n % 10 == 9,
        }
    }

    #[test]
    fn it_is_off_until_turned_on_and_remembers_it() {
        let root = std::env::temp_dir().join(format!("cumulo-copy-{}", uuid::Uuid::new_v4()));
        let file = root.join("ios-backup.json");
        assert_eq!(kept(&file), Kept::default());
        assert!(!Kept::default().enabled && Kept::default().videos);
        let mut own = Kept::default();
        own.turn_on(account("600"), &[photo(1, ON)], ON);
        own.settle("ITEM-2/L0/001");
        crate::queue::write_json(&file, &serde_json::to_vec(&own).unwrap()).unwrap();
        assert_eq!(kept(&file), own);
        // Halfway written, or of another version: off, and nothing is sent.
        std::fs::write(&file, b"{\"enabled\":tr").unwrap();
        assert!(!kept(&file).enabled);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_what_comes_after_turning_it_on_is_sent_once() {
        let mut own = Kept::default();
        own.turn_on(account("600"), &[photo(2, ON), photo(1, ON - 5)], ON);
        let none = HashSet::new();
        // One saved today of a photo taken years ago is new here too.
        let library = [photo(4, ON + 9), photo(2, ON), photo(1, ON - 5), photo(3, 7)];
        assert_eq!(numbers(&own.unseen(&library, &none)), ["ITEM-4", "ITEM-3"]);
        assert_eq!(numbers(&own.earlier(&library)), ["ITEM-2", "ITEM-1"]);
        // In the queue already, chosen by hand.
        let view = queue(vec![job(4, false, JobState::Queued)]);
        assert_eq!(numbers(&own.unseen(&library, &queued(&view))), ["ITEM-3"]);
        // Sent: edited afterwards, it isn't another one.
        own.settle("ITEM-4/L0/001");
        own.settle("ITEM-3/L0/001");
        let edited = [CheapAsset {
            modified: ON + 50,
            ..photo(4, ON + 9)
        }];
        assert!(own.unseen(&edited, &none).is_empty());
    }

    #[test]
    fn videos_are_left_for_when_they_are_wanted() {
        let mut own = Kept::default();
        own.turn_on(account("600"), &[item(1, ON, "video")], ON);
        own.videos = false;
        let library = [item(2, ON + 1, "video"), item(1, ON, "video"), photo(3, ON + 1)];
        assert_eq!(numbers(&own.unseen(&library, &HashSet::new())), ["ITEM-3"]);
        assert!(own.earlier(&library).is_empty());
        own.videos = true;
        assert_eq!(
            numbers(&own.unseen(&library, &HashSet::new())),
            ["ITEM-2", "ITEM-3"]
        );
    }

    #[test]
    fn turned_on_again_it_starts_from_then() {
        let mut own = Kept::default();
        own.turn_on(account("600"), &[photo(1, ON)], ON);
        own.settle("ITEM-2/L0/001");
        own.enabled = false;
        let library = [photo(3, ON + 2), photo(2, ON + 1), photo(1, ON)];
        own.turn_on(account("600"), &library, ON + 3);
        assert!(own.unseen(&library, &HashSet::new()).is_empty());
        // The one sent isn't among those that could be sent too.
        assert_eq!(numbers(&own.earlier(&library)), ["ITEM-3", "ITEM-1"]);
        // Another account has none of them.
        own.turn_on(account("611"), &library, ON + 4);
        assert_eq!(own.earlier(&library).len(), 3);
        assert!(own.settled.is_empty());
    }

    #[test]
    fn it_is_only_of_the_account_it_was_turned_on_for() {
        let own = account("600");
        assert!(own.is(Service::O2, Some("600")));
        assert!(own.is(Service::O2, None));
        assert!(!own.is(Service::O2, Some("611")));
    }

    #[test]
    fn a_library_with_other_identifiers_isnt_all_new() {
        let mut own = Kept::default();
        own.turn_on(account("600"), &[photo(1, ON - 9), photo(2, ON - 8)], ON);
        own.settle("ITEM-3/L0/001");
        // One known is enough: it is the same library.
        let mut same = own.clone();
        same.follow(&[photo(1, ON - 9), photo(9, ON - 1)]);
        assert_eq!(same, own);
        // Nor does one that doesn't answer say anything.
        same.follow(&[]);
        assert_eq!(same, own);
        let restored = [photo(13, ON + 1), photo(12, ON - 8), photo(11, ON - 9)];
        own.follow(&restored);
        assert_eq!(numbers(&own.unseen(&restored, &HashSet::new())), ["ITEM-13"]);
        assert_eq!(own.earlier(&restored).len(), 2);
        // With all of it asked for, all of it is looked for in O2.
        own.before.clear();
        own.settle("ITEM-13/L0/001");
        let again = [photo(22, ON - 8), photo(21, ON - 9)];
        own.follow(&again);
        assert_eq!(own.unseen(&again, &HashSet::new()).len(), 2);
    }

    #[test]
    fn a_duplicate_in_the_phone_is_told_by_its_moment() {
        let library = [photo(1, ON), photo(2, ON), photo(3, ON + 1), item(4, ON, "video")];
        let mut twins: Vec<String> = twins(&library).into_iter().collect();
        twins.sort();
        assert_eq!(twins, ["ITEM-1/L0/001", "ITEM-2/L0/001"]);
    }

    #[test]
    fn it_puts_only_a_few_in_the_queue_and_none_twice() {
        let mut pending: Vec<ToSend> = (0..30).map(to_send).collect();
        let settled = HashSet::from(["ITEM-1".to_string()]);
        let view = queue(vec![
            job(0, false, JobState::Queued),
            job(100, true, JobState::Failed),
            job(101, true, JobState::Running),
            job(102, true, JobState::Done),
        ]);
        let ready = feed(&mut pending, &settled, &view);
        assert_eq!(ready.len(), AT_ONCE - 2);
        assert_eq!(ready[0], to_send(2));
        assert_eq!(pending.len(), 28 - ready.len());
        let waiting = Waiting::of(&pending);
        assert_eq!((waiting.photos, waiting.videos, waiting.bytes), (9, 1, 10));
        assert_eq!(own_jobs(&view), (1, 1));
        // With as many failed as it may have, it waits.
        let failed = (200..220).map(|n| job(n, true, JobState::Failed)).collect();
        assert!(feed(&mut pending, &settled, &queue(failed)).is_empty());
        assert_eq!(pending.len(), 10);
    }

    #[test]
    fn a_failed_one_is_tried_again_a_few_times_and_not_at_once() {
        let mut retries = Retries::default();
        let view = queue(vec![
            job(1, true, JobState::Failed),
            job(2, false, JobState::Failed),
            job(3, true, JobState::Queued),
        ]);
        let start = Instant::now();
        assert_eq!(retries.due(&view, start), ["job-1"]);
        assert!(retries.due(&view, start + Duration::from_secs(60)).is_empty());
        assert_eq!(retries.due(&view, start + RETRY_AFTER), ["job-1"]);
        assert_eq!(retries.due(&view, start + RETRY_AFTER * 2), ["job-1"]);
        assert!(retries.due(&view, start + RETRY_AFTER * 3).is_empty());
        // Removed, it is forgotten.
        retries.due(&queue(Vec::new()), start);
        assert!(retries.0.is_empty());
    }
}
