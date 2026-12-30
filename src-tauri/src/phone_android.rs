//! What the phone app asks of Android, with the names and the shapes of the
//! functions its iPhone version has in Objective-C (`ios_app.m`,
//! `login_ios.m`, `uploads_ios.m`, `photos.m`): the code that calls them is
//! the same for both.
//!
//! The work is done in Kotlin (`gen/android/app/src/main/java/…/Phone.kt`
//! and the files next to it). There is one way in, `Phone.call`, with a name
//! and its arguments as JSON, and a few back, at the end of this file.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock, mpsc};

use jni::objects::{GlobalRef, JClass, JString, JValue};
use jni::sys::{jint, jlong};
use jni::{JNIEnv, JavaVM};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

// ---------- The way in ----------

/// The VM the app runs in, and `Phone`, which a thread of Rust's wouldn't
/// find by its name: it only knows Android's classes. From the start
/// (`Phone.attach`).
static PHONE: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

fn phone() -> jni::errors::Result<&'static (JavaVM, GlobalRef)> {
    PHONE
        .get()
        .ok_or(jni::errors::Error::NullPtr("Phone.attach"))
}

/// `Phone.call(what, args)`, from any thread. `None` if it gives nothing, or
/// fails: Kotlin says why in the log.
fn call(what: &str, args: Value) -> Option<String> {
    let run = || -> jni::errors::Result<Option<String>> {
        let (vm, class) = phone()?;
        let mut env = vm.attach_current_thread_as_daemon()?;
        let result = env.with_local_frame(16, |env| {
            let what = env.new_string(what)?;
            let args = env.new_string(args.to_string())?;
            let said = env
                .call_static_method(
                    <&JClass>::from(class.as_obj()),
                    "call",
                    "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::from(&what), JValue::from(&args)],
                )?
                .l()?;
            if said.is_null() {
                return Ok(None);
            }
            let said = JString::from(said);
            let said: String = env.get_string(&said)?.into();
            Ok(Some(said))
        });
        // Left pending, the next call from this thread would end the app.
        if env.exception_check()? {
            env.exception_describe()?;
            env.exception_clear()?;
        }
        result
    };
    run().unwrap_or_else(|error: jni::errors::Error| {
        eprintln!("Phone.{what}: {error}");
        None
    })
}

fn tell(what: &str) {
    call(what, Value::Null);
}

fn says_yes(said: Option<String>) -> bool {
    said.as_deref() == Some("true")
}

/// `text` as the functions of Objective-C give theirs: to be freed with
/// `free`.
fn give(text: Option<String>) -> *mut c_char {
    let Some(text) = text.and_then(|text| CString::new(text).ok()) else {
        return std::ptr::null_mut();
    };
    // SAFETY: a valid C string, copied.
    unsafe { libc::strdup(text.as_ptr()) }
}

/// What a C string given to one of these functions says.
///
/// # Safety
/// `text` is null, or a C string alive meanwhile.
unsafe fn heard(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: as the caller says.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

// ---------- The window ----------

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Whether there is an activity for the window: none when Android opens the
/// app behind, for the automatic copy.
pub fn has_window() -> bool {
    says_yes(call("hasWindow", Value::Null))
}

/// Whether the window that has gone will have another: Android took it, not
/// the user. What the app was doing goes on meanwhile.
pub fn comes_back() -> bool {
    says_yes(call("comesBack", Value::Null))
}

/// As the app starts: its window, now or once there is where
/// (`Phone.window`). On the main thread both, so only one opens it.
pub fn prepare(app: &AppHandle) -> tauri::Result<()> {
    let _ = APP.set(app.clone());
    if has_window() { open_window(app) } else { Ok(()) }
}

fn open_window(app: &AppHandle) -> tauri::Result<()> {
    if app.webview_windows().is_empty() {
        crate::open_phone_window(app)?;
    }
    Ok(())
}

/// The app's activity is there.
#[unsafe(no_mangle)]
extern "system" fn Java_es_dabi_o2cloud_Phone_window(_env: JNIEnv, _class: JClass) {
    let Some(app) = APP.get() else { return };
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Err(error) = open_window(&handle) {
            eprintln!("The window: {error}");
        }
    });
}

#[unsafe(no_mangle)]
extern "system" fn Java_es_dabi_o2cloud_Phone_attach(env: JNIEnv, class: JClass) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(class)) {
        let _ = PHONE.set((vm, class));
    }
}

// ---------- What takes long ----------

type Answer = Box<dyn FnOnce(Option<String>) + Send>;

static ANSWERS: LazyLock<Mutex<HashMap<i64, Answer>>> = LazyLock::new(Mutex::default);

/// `call`, for what waits for the user: `answer` gets what Kotlin says with
/// `Phone.answer`, once.
fn ask(what: &str, answer: Answer) {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    ANSWERS.lock().unwrap().insert(id, answer);
    call(what, json!({ "id": id }));
}

fn answered(id: i64, text: Option<String>) {
    let answer = ANSWERS.lock().unwrap().remove(&id);
    if let Some(answer) = answer {
        answer(text);
    }
}

// ---------- The app (`ios_app.m`) ----------

pub unsafe fn cumulo_can_preview(_path: *const c_char) -> bool {
    // Whether some app opens it is known by trying: `cumulo_present_file`.
    true
}

/// Open the file with the user's app for it, or (`share`) offer it to all.
pub unsafe fn cumulo_present_file(path: *const c_char, share: bool) -> bool {
    // SAFETY: as the caller says.
    let path = unsafe { heard(path) };
    says_yes(call("presentFile", json!({ "path": path, "share": share })))
}

/// Leave a copy of the file in the phone's Descargas. An error, if it can't.
pub fn save_to_downloads(path: &std::path::Path) -> Result<(), String> {
    match call("saveFile", json!({ "path": path })).as_deref() {
        Some("") => Ok(()),
        Some(error) => Err(error.to_string()),
        None => Err("No se ha podido guardar en Descargas.".into()),
    }
}

pub unsafe fn cumulo_audio_session() {}

/// The session is a file of the app's: readable with the phone locked, once
/// unlocked since it started, as all of them.
pub unsafe fn cumulo_readable_locked() {}

pub unsafe fn cumulo_work_begin() {
    tell("workBegin");
}

pub unsafe fn cumulo_work_end() {
    tell("workEnd");
}

pub unsafe fn cumulo_free_space() -> i64 {
    call("freeSpace", Value::Null)
        .and_then(|free| free.parse().ok())
        .unwrap_or(-1)
}

/// Nothing of the app goes into Android's copies (`allowBackup`).
pub unsafe fn cumulo_no_backup(_path: *const c_char) {}

pub unsafe fn cumulo_open_url(url: *const c_char) {
    // SAFETY: as the caller says.
    call("openUrl", json!({ "url": unsafe { heard(url) } }));
}

pub unsafe fn cumulo_device() -> *mut c_char {
    give(Some(call("device", Value::Null).unwrap_or_default()))
}

// ---------- The login (`login_ios.m`) ----------

pub unsafe fn cumulo_login_start(url: *const c_char, host: *const c_char) {
    // SAFETY: as the caller says.
    let (url, host) = unsafe { (heard(url), heard(host)) };
    call("loginStart", json!({ "url": url, "host": host }));
}

pub unsafe fn cumulo_login_show(title: *const c_char) {
    // SAFETY: as the caller says.
    call("loginShow", json!({ "title": unsafe { heard(title) } }));
}

pub unsafe fn cumulo_login_poll() -> *mut c_char {
    give(call("loginPoll", Value::Null))
}

pub unsafe fn cumulo_login_free(text: *mut c_char) {
    // SAFETY: from `give`.
    unsafe { libc::free(text.cast()) }
}

pub unsafe fn cumulo_login_keep() {
    tell("loginKeep");
}

pub unsafe fn cumulo_login_end() {
    tell("loginEnd");
}

pub unsafe fn cumulo_login_forget() {
    tell("loginForget");
}

// ---------- Uploading (`uploads_ios.m`) ----------

type Picked = extern "C" fn(*mut c_void, *const c_char);

/// Who waits for a picker: only handed back, never looked at here.
struct Context(*mut c_void);
// SAFETY: the callback may be called from any thread, once.
unsafe impl Send for Context {}

fn pick(what: &str, context: *mut c_void, picked: Picked) {
    let context = Context(context);
    ask(
        what,
        Box::new(move |chosen| {
            let Context(context) = { context };
            let chosen = chosen.and_then(|chosen| CString::new(chosen).ok());
            picked(
                context,
                chosen.as_ref().map_or(std::ptr::null(), |chosen| chosen.as_ptr()),
            );
        }),
    );
}

pub unsafe fn cumulo_pick_photos(context: *mut c_void, picked: Picked) {
    pick("pickPhotos", context, picked);
}

pub unsafe fn cumulo_pick_files(context: *mut c_void, picked: Picked) {
    pick("pickFiles", context, picked);
}

pub unsafe fn cumulo_readable_behind(_path: *const c_char) {}

pub unsafe fn cumulo_open_settings() {
    tell("openSettings");
}

type Changed = extern "C" fn(c_int);

static NETWORK: OnceLock<Changed> = OnceLock::new();
static EVENT: OnceLock<Changed> = OnceLock::new();

pub unsafe fn cumulo_network_watch(changed: Changed) {
    let _ = NETWORK.set(changed);
    tell("networkWatch");
}

pub unsafe fn cumulo_uploads_prepare(event: Changed) {
    let _ = EVENT.set(event);
    tell("uploadsPrepare");
}

pub unsafe fn cumulo_uploads_begin(title: *const c_char, subtitle: *const c_char) {
    // SAFETY: as the caller says.
    let (title, text) = unsafe { (heard(title), heard(subtitle)) };
    call("uploadsBegin", json!({ "title": title, "text": text }));
}

pub unsafe fn cumulo_uploads_progress(done: i64, total: i64, subtitle: *const c_char) {
    // SAFETY: as the caller says.
    let text = unsafe { heard(subtitle) };
    call(
        "uploadsProgress",
        json!({ "done": done, "total": total, "text": text }),
    );
}

pub unsafe fn cumulo_uploads_end(whole: bool) {
    call("uploadsEnd", json!({ "whole": whole }));
}

// ---------- The automatic copy ----------

/// `Waking.kt` asks for it by itself.
pub unsafe fn cumulo_backup_register() {}

pub unsafe fn cumulo_backup_wanted(wanted: bool) {
    call("backupWanted", json!({ "wanted": wanted }));
}

pub unsafe fn cumulo_backup_over(whole: bool) {
    let mobile = crate::ios_uploads::mobile_data();
    call("backupOver", json!({ "whole": whole, "mobile": mobile }));
}

/// Tell the user, who isn't looking, that O2 wants them to log in again: the
/// copy waits for it.
pub fn ask_to_enter() {
    tell("askToEnter");
}

// ---------- The songs' covers (`picture.m`) ----------

/// `picture` as a JPEG of at most `side` pixels each way.
pub fn small_picture(picture: &[u8], side: u32) -> Option<Vec<u8>> {
    let run = || -> jni::errors::Result<Option<Vec<u8>>> {
        let (vm, class) = phone()?;
        let mut env = vm.attach_current_thread_as_daemon()?;
        let result = env.with_local_frame(16, |env| {
            let bytes = env.byte_array_from_slice(picture)?;
            let jpeg = env
                .call_static_method(
                    <&JClass>::from(class.as_obj()),
                    "smallPicture",
                    "([BI)[B",
                    &[JValue::from(&bytes), JValue::Int(side as jint)],
                )?
                .l()?;
            if jpeg.is_null() {
                return Ok(None);
            }
            env.convert_byte_array(jni::objects::JByteArray::from(jpeg))
                .map(Some)
        });
        if env.exception_check()? {
            env.exception_clear()?;
        }
        result
    };
    run().ok().flatten()
}

// ---------- The photo library (`photos.m`) ----------

/// What `photos.rs` calls: MediaStore's photos and videos as PhotoKit's.
pub mod photos {
    use super::*;

    pub type ProgressCallback = extern "C" fn(*mut c_void, u64, u64);

    /// How much is copied at once.
    const CHUNK: usize = 1 << 20;

    static CANCELLED: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Mutex::default);

    /// As PhotoKit numbers it: `status_name` in photos.rs.
    pub unsafe fn o2_photos_authorization_status() -> c_int {
        call("photosAccess", Value::Null)
            .and_then(|status| status.parse().ok())
            .unwrap_or(0)
    }

    /// Ask the user, and wait: not on the main thread.
    pub unsafe fn o2_photos_request_access() -> c_int {
        let (tell, said) = mpsc::channel();
        ask(
            "photosAsk",
            Box::new(move |_| {
                let _ = tell.send(());
            }),
        );
        let _ = said.recv();
        // SAFETY: may be called at any time.
        unsafe { o2_photos_authorization_status() }
    }

    pub unsafe fn o2_photos_albums_json() -> *mut c_char {
        give(call("photosAlbums", Value::Null))
    }

    pub unsafe fn o2_photos_thumbnail_json(identifier: *const c_char, size: c_int) -> *mut c_char {
        // SAFETY: as the caller says.
        let id = unsafe { heard(identifier) };
        give(call("photosThumbnail", json!({ "id": id, "size": size })))
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn o2_photos_list_json(
        media_type: c_int,
        _min_size: u64,
        limit: u32,
        offset: u32,
        album_id: *const c_char,
        favorites_only: c_int,
        start_ms: i64,
        end_ms: i64,
    ) -> *mut c_char {
        // SAFETY: as the caller says.
        unsafe {
            o2_photos_page_json(
                media_type,
                limit,
                offset,
                album_id,
                favorites_only,
                start_ms,
                end_ms,
            )
        }
    }

    pub unsafe fn o2_photos_page_json(
        media_type: c_int,
        limit: u32,
        offset: u32,
        album_id: *const c_char,
        _favorites_only: c_int,
        start_ms: i64,
        end_ms: i64,
    ) -> *mut c_char {
        // SAFETY: as the caller says.
        let album = unsafe { heard(album_id) };
        give(call(
            "photosPage",
            json!({
                "type": media_type, "limit": limit, "offset": offset,
                "album": album, "start": start_ms, "end": end_ms,
            }),
        ))
    }

    pub unsafe fn o2_photos_details_json(ids_json: *const c_char) -> *mut c_char {
        // SAFETY: as the caller says.
        let ids = unsafe { heard(ids_json) };
        let ids: Value = serde_json::from_str(&ids).unwrap_or_default();
        give(call("photosDetails", json!({ "ids": ids })))
    }

    pub unsafe fn o2_photos_asset_json(identifier: *const c_char) -> *mut c_char {
        // SAFETY: as the caller says.
        let id = unsafe { heard(identifier) };
        give(call("photosAsset", json!({ "id": id })))
    }

    /// Each file is an item of its own: a photo with movement has its video
    /// inside, and a RAW is another photo.
    pub unsafe fn o2_photos_extras_json(_identifier: *const c_char) -> *mut c_char {
        give(Some(r#"{"extras":[]}"#.into()))
    }

    /// Copy the item's file, byte by byte as the camera left it, to
    /// `destination`.
    pub unsafe fn o2_photos_export(
        identifier: *const c_char,
        _kind: c_int,
        destination: *const c_char,
        request_key: *const c_char,
        context: *mut c_void,
        progress: Option<ProgressCallback>,
    ) -> *mut c_char {
        // SAFETY: as the caller says.
        let (id, destination, key) =
            unsafe { (heard(identifier), heard(destination), heard(request_key)) };
        CANCELLED.lock().unwrap().insert(key.clone(), false);
        let told = |done, total| {
            if let Some(progress) = progress {
                progress(context, done, total);
            }
        };
        let done = copy_out(&id, &destination, &key, told);
        CANCELLED.lock().unwrap().remove(&key);
        if done.is_err() {
            let _ = std::fs::remove_file(&destination);
        }
        give(done.err())
    }

    fn copy_out(
        id: &str,
        destination: &str,
        key: &str,
        told: impl Fn(u64, u64),
    ) -> Result<(), String> {
        #[derive(Deserialize)]
        struct Opened {
            #[serde(default)]
            fd: Option<i32>,
            #[serde(default)]
            size: u64,
            #[serde(default)]
            error: Option<String>,
        }
        let failed = |error: std::io::Error| format!("No se pudo leer la foto: {error}");
        let opened: Opened = call("photosOpen", json!({ "id": id }))
            .and_then(|said| serde_json::from_str(&said).ok())
            .ok_or("No se pudo leer la foto.")?;
        let Some(fd) = opened.fd else {
            return Err(opened
                .error
                .unwrap_or_else(|| "No se pudo leer la foto.".into()));
        };
        // SAFETY: Kotlin detached it: it is ours to close.
        let mut from = unsafe { File::from_raw_fd(fd) };
        let mut to = File::create(destination).map_err(failed)?;
        let mut chunk = vec![0; CHUNK];
        let mut done = 0u64;
        loop {
            if CANCELLED.lock().unwrap().get(key).copied().unwrap_or(false) {
                return Err("Se ha cancelado.".into());
            }
            let read = from.read(&mut chunk).map_err(failed)?;
            if read == 0 {
                break;
            }
            to.write_all(&chunk[..read]).map_err(failed)?;
            done += read as u64;
            told(done, opened.size.max(done));
        }
        to.sync_all().map_err(failed)
    }

    pub unsafe fn o2_photos_cancel_export(request_key: *const c_char) -> c_int {
        // SAFETY: as the caller says.
        let key = unsafe { heard(request_key) };
        let mut cancelled = CANCELLED.lock().unwrap();
        match cancelled.get_mut(&key) {
            Some(cancel) => {
                *cancel = true;
                1
            }
            None => 0,
        }
    }

    pub unsafe fn o2_photos_free(value: *mut c_char) {
        // SAFETY: from `give`.
        unsafe { libc::free(value.cast()) }
    }
}

// ---------- The ways back ----------

/// What `ask` asked for, by its number.
#[unsafe(no_mangle)]
extern "system" fn Java_es_dabi_o2cloud_Phone_answer(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
    text: JString,
) {
    let text = (!text.is_null())
        .then(|| env.get_string(&text).ok().map(String::from))
        .flatten();
    answered(id, text);
}

/// The network there is now, as `Network::of` reads it.
#[unsafe(no_mangle)]
extern "system" fn Java_es_dabi_o2cloud_Phone_network(_env: JNIEnv, _class: JClass, kind: jint) {
    if let Some(changed) = NETWORK.get() {
        changed(kind);
    }
}

/// What Android does with the app, as `app_event` reads it.
#[unsafe(no_mangle)]
extern "system" fn Java_es_dabi_o2cloud_Phone_event(_env: JNIEnv, _class: JClass, event: jint) {
    if let Some(heard) = EVENT.get() {
        heard(event);
    }
}
