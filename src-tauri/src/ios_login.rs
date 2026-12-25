//! The login on iOS: the service's web login, in a web view that remembers
//! Telefónica's sign-in (`login_ios.m`). A web session ends soon without
//! use, and iOS stops the app when it isn't on screen, so most openings
//! need a new one: while the sign-in lasts it comes by itself; if not, the
//! login is shown.
//!
//! Each login is noted with whether it had to be shown, to learn how long
//! the sign-in lasts.

use std::ffi::{CStr, CString, c_char};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::service::Service;

unsafe extern "C" {
    fn cumulo_login_start(url: *const c_char, host: *const c_char);
    fn cumulo_login_show(title: *const c_char);
    fn cumulo_login_poll() -> *mut c_char;
    fn cumulo_login_free(text: *mut c_char);
    fn cumulo_login_keep();
    fn cumulo_login_end();
    fn cumulo_login_forget();
}

const POLL: Duration = Duration::from_millis(300);
/// A page of Telefónica's still for this long is waiting for the user.
const STILL: Duration = Duration::from_millis(1500);
/// The most a login stays hidden.
const HIDDEN_MAX: Duration = Duration::from_secs(12);
/// The most logins kept in the log.
const LOG_MAX: usize = 200;

#[derive(Debug, Default, Deserialize)]
struct Snapshot {
    #[serde(default)]
    closed: bool,
    #[serde(default)]
    loading: bool,
    #[serde(default)]
    url: String,
    #[serde(default)]
    failure: Option<String>,
    #[serde(default)]
    cookies: Vec<Cookie>,
}

#[derive(Debug, Deserialize)]
struct Cookie {
    name: String,
    domain: String,
    value: String,
}

/// A login that worked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Login {
    /// When, in Unix seconds.
    pub at: u64,
    /// Whether it had to be shown (the phone number and the SMS), rather
    /// than coming by itself.
    pub shown: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// This install's web device ID: the same for all its logins.
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    logins: Vec<Login>,
}

fn kept_file(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("ios-logins.json"))
}

fn read_kept(app: &AppHandle) -> Kept {
    kept_file(app)
        .ok()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default()
}

/// Kept only to look at: failing to write it doesn't fail the login.
fn write_kept(app: &AppHandle, kept: &Kept) {
    if let (Ok(file), Ok(json)) = (kept_file(app), serde_json::to_vec(kept)) {
        let _ = std::fs::write(file, json);
    }
}

fn poll() -> Snapshot {
    // SAFETY: a string of `strdup`'s, copied and freed here.
    let json = unsafe {
        let text = cumulo_login_poll();
        if text.is_null() {
            return Snapshot::default();
        }
        let json = CStr::from_ptr(text).to_string_lossy().into_owned();
        cumulo_login_free(text);
        json
    };
    serde_json::from_str(&json).unwrap_or_default()
}

/// The web view goes however the login ends, also if it is given up.
struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: may be called at any time.
        unsafe { cumulo_login_end() }
    }
}

/// Log in to `service`, and give the cookies of its session.
pub async fn cookies(app: &AppHandle, service: Service) -> Result<(String, String), String> {
    let mut kept = read_kept(app);
    let device = kept
        .device
        .get_or_insert_with(|| format!("web-{}", uuid::Uuid::new_v4().simple()))
        .clone();
    write_kept(app, &kept);

    let c = |text: String| CString::new(text).map_err(|e| e.to_string());
    let host = service.base_url().trim_start_matches("https://").to_string();
    let (url, host_c) = (c(service.authorize_url(&device))?, c(host.clone())?);
    let title = c(service.name().to_string())?;
    // SAFETY: the strings are copied before it returns.
    unsafe { cumulo_login_start(url.as_ptr(), host_c.as_ptr()) };
    let _open = Open;

    let started = Instant::now();
    let mut shown = false;
    let mut still: Option<(String, Instant)> = None;
    let mut refused = 0;
    loop {
        tokio::time::sleep(POLL).await;
        let now = poll();
        if now.closed {
            return Err("Has cerrado la ventana de inicio de sesión.".into());
        }
        let cookie = |name| {
            service.cookie(
                now.cookies
                    .iter()
                    .map(|c| (c.name.as_str(), Some(c.domain.as_str()), c.value.as_str())),
                name,
            )
        };
        if let (Some(jsessionid), Some(validationkey)) =
            (cookie("JSESSIONID"), cookie("validationKey"))
        {
            let at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            kept.logins.push(Login { at, shown });
            let extra = kept.logins.len().saturating_sub(LOG_MAX);
            kept.logins.drain(..extra);
            write_kept(app, &kept);
            // SAFETY: may be called at any time.
            unsafe { cumulo_login_keep() };
            return Ok((jsessionid, validationkey));
        }
        if let Some(why) = now.failure.filter(|_| !shown) {
            return Err(format!("No se pudo abrir el inicio de sesión: {why}"));
        }
        // As in `wait_for_cookies`: a login that works may pass by here.
        if now.url.starts_with(service.login_error_url()) {
            refused += 1;
            if refused >= 10 {
                return Err(format!(
                    "{} ha rechazado el inicio de sesión. Inténtalo de nuevo.",
                    service.name()
                ));
            }
        } else {
            refused = 0;
        }
        if !shown {
            let waits = waits_for_user(&now.url, now.loading, &host);
            match &still {
                Some((url, _)) if waits && *url == now.url => {}
                _ => still = waits.then(|| (now.url.clone(), Instant::now())),
            }
            let asks = still.as_ref().is_some_and(|(_, at)| at.elapsed() >= STILL);
            if asks || started.elapsed() >= HIDDEN_MAX {
                // SAFETY: the string is copied before it returns.
                unsafe { cumulo_login_show(title.as_ptr()) };
                shown = true;
            }
        }
    }
}

/// Whether the page at `url` may be asking for something: one of
/// Telefónica's (not the service's own `host`), loaded.
fn waits_for_user(url: &str, loading: bool, host: &str) -> bool {
    !loading
        && url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .is_some_and(|at| !at.is_empty() && at != host)
}

/// Forget Telefónica's sign-in, as the user logs out: the next login asks.
pub fn forget() {
    // SAFETY: may be called at any time.
    unsafe { cumulo_login_forget() }
}

/// The logins made on this iPhone, the oldest first.
#[tauri::command]
pub fn ios_logins(app: AppHandle) -> Vec<Login> {
    read_kept(&app).logins
}
