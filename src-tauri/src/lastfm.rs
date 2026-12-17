//! Last.fm: «Escuchando ahora», scrobbles, web authorization and the
//! offline queue.
//!
//! The account is connected in Ajustes with Last.fm's web authorization
//! (`auth.getToken` → the user allows Cúmulo on last.fm → `auth.getSession`).
//! Only the session key is kept, in the system's keychain (macOS Keychain,
//! Windows Credential Manager, Secret Service through `secret-tool` on
//! Linux); never a password, and it is never written to logs or settings.
//! Scrobbles that can't be sent wait in `lastfm-queue.json` (in the app's
//! config folder) and are sent when the network comes back.
//!
//! ## API credentials
//!
//! Last.fm's API needs an application key and shared secret. Cúmulo ships
//! none in the repository: fill them in one of these two ways:
//!
//! - At runtime: environment variables `CUMULO_LASTFM_API_KEY` and
//!   `CUMULO_LASTFM_API_SECRET`.
//! - At build time: `LASTFM_API_KEY` and `LASTFM_API_SECRET` (Cargo reads
//!   them with `option_env!`; for Tauri, export them before
//!   `npm run tauri build`).
//!
//! Runtime variables win over build-time ones. Both are read as text and
//! never shown in the UI, logs or error messages.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

/// Last.fm's API endpoint (JSON responses).
pub const API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
/// The page where the user allows Cúmulo to use their Last.fm account.
pub const AUTH_URL: &str = "https://www.last.fm/api/auth/";
/// Environment variables read at runtime for the application credentials.
pub const API_KEY_ENV: &str = "CUMULO_LASTFM_API_KEY";
pub const API_SECRET_ENV: &str = "CUMULO_LASTFM_API_SECRET";
/// Build-time credentials, empty unless set when compiling.
const BUILTIN_API_KEY: &str = match option_env!("LASTFM_API_KEY") {
    Some(key) => key,
    None => "",
};
const BUILTIN_API_SECRET: &str = match option_env!("LASTFM_API_SECRET") {
    Some(secret) => secret,
    None => "",
};

/// Last.fm only accepts scrobbles for tracks longer than this (seconds).
#[cfg(test)]
pub const SCROBBLE_MIN_SECONDS: f64 = 30.0;
/// A track is scrobbled after half its duration or four minutes, whichever
/// comes first.
#[cfg(test)]
pub const SCROBBLE_AFTER_SECONDS: f64 = 240.0;

/// Event sent to the window when the Last.fm state changes (status payload).
pub const LASTFM_CHANGED: &str = "lastfm-changed";

const KEYCHAIN_SERVICE: &str = "es.dabi.o2cloud.lastfm";
const KEYCHAIN_ACCOUNT: &str = "session";
const RETRY_AFTER: Duration = Duration::from_secs(30);
const IDLE_RECHECK: Duration = Duration::from_secs(5 * 60);
const MAX_DRAIN: usize = 50;

// ---------- Credentials ----------

/// The Last.fm application credentials (API key and shared secret).
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub api_key: String,
    pub api_secret: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("api_key", &self.api_key)
            .field("api_secret", &"<oculta>")
            .finish()
    }
}

/// Credentials from `env` (runtime) or else the build-time values. Blank
/// values count as absent; both key and secret are needed.
pub fn credentials_from(
    mut env: impl FnMut(&str) -> Option<String>,
    builtin_key: &str,
    builtin_secret: &str,
) -> Option<Credentials> {
    let pick = |from_env: Option<String>, builtin: &str| {
        from_env
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| builtin.to_string())
            .trim()
            .to_string()
    };
    let api_key = pick(env(API_KEY_ENV), builtin_key);
    let api_secret = pick(env(API_SECRET_ENV), builtin_secret);
    if api_key.is_empty() || api_secret.is_empty() {
        None
    } else {
        Some(Credentials {
            api_key,
            api_secret,
        })
    }
}

/// The credentials configured in this build or process.
pub fn credentials() -> Option<Credentials> {
    credentials_from(
        |name| std::env::var(name).ok(),
        BUILTIN_API_KEY,
        BUILTIN_API_SECRET,
    )
}

#[derive(Clone)]
enum CredentialsSource {
    Environment,
    #[cfg(test)]
    Fixed(Option<Credentials>),
}

// ---------- Scrobble rules ----------

/// The seconds of playback after which Last.fm wants the scrobble, or `None`
/// when the track is not scrobblable (30 seconds or shorter, or no duration).
#[cfg(test)]
pub fn scrobble_threshold(duration: Option<f64>) -> Option<f64> {
    let duration = duration?;
    if !duration.is_finite() || duration <= SCROBBLE_MIN_SECONDS {
        return None;
    }
    Some((duration / 2.0).min(SCROBBLE_AFTER_SECONDS))
}

/// Whether a track has been played far enough to scrobble it.
#[cfg(test)]
pub fn scrobble_due(played: f64, duration: Option<f64>) -> bool {
    if !played.is_finite() || played < 0.0 {
        return false;
    }
    scrobble_threshold(duration).is_some_and(|threshold| played >= threshold)
}

// ---------- Tracks, scrobbles and sessions ----------

/// What Last.fm needs to identify a track. Sent by the player when playback
/// starts («Escuchando ahora») and when the scrobble threshold is reached.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub artist: String,
    pub track: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_number: Option<u32>,
    /// Seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

impl TrackInfo {
    /// Cleaned up: Last.fm needs a non-blank artist and track; optional
    /// fields that are blank, zero or invalid are left out.
    pub fn normalized(self) -> Option<Self> {
        let artist = self.artist.trim().to_string();
        let track = self.track.trim().to_string();
        if artist.is_empty() || track.is_empty() {
            return None;
        }
        let album = self
            .album
            .map(|album| album.trim().to_string())
            .filter(|album| !album.is_empty());
        let track_number = self.track_number.filter(|number| *number > 0);
        let duration = self
            .duration
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .map(|seconds| seconds.round())
            .filter(|seconds| *seconds >= 1.0);
        Some(Self {
            artist,
            track,
            album,
            track_number,
            duration,
        })
    }
}

/// A scrobble waiting for its timestamp (Unix seconds) to be sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scrobble {
    #[serde(flatten)]
    pub info: TrackInfo,
    pub timestamp: i64,
}

/// The Last.fm session: the user's name and the session key that signs
/// requests as them. Only the keychain stores it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub name: String,
    pub key: String,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("name", &self.name)
            .field("key", &"<oculta>")
            .finish()
    }
}

/// What Ajustes shows of Last.fm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastfmStatus {
    /// The application credentials (API key and secret) are configured.
    pub configured: bool,
    pub connected: bool,
    pub username: Option<String>,
    /// Scrobbles waiting in the offline queue.
    pub pending: usize,
    /// Last problem, to show in Ajustes; `None` when all is well.
    pub error: Option<String>,
}

// ---------- Errors ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LastfmError {
    NotConfigured,
    Network(String),
    Server(u16),
    Api { code: i32, message: String },
    Unexpected(String),
}

impl LastfmError {
    pub fn api_code(&self) -> Option<i32> {
        match self {
            Self::Api { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// `auth.getSession` before the user has allowed Cúmulo.
    pub fn token_pending(&self) -> bool {
        self.api_code() == Some(14)
    }

    /// The session was revoked or expired: connecting again is needed.
    pub fn invalid_session(&self) -> bool {
        matches!(self.api_code(), Some(4) | Some(9))
    }

    /// Last.fm's API key or signature is wrong (or suspended): retrying the
    /// same request won't help until the credentials are fixed.
    pub fn invalid_credentials(&self) -> bool {
        matches!(self.api_code(), Some(10) | Some(13) | Some(26))
    }

    /// Worth retrying later: no network, server trouble or rate limits.
    pub fn retryable(&self) -> bool {
        match self {
            Self::Network(_) | Self::Server(_) | Self::Unexpected(_) => true,
            Self::Api { code, .. } => matches!(*code, 8 | 11 | 16 | 29),
            Self::NotConfigured => false,
        }
    }

    /// Last.fm explicitly rejected this scrobble's parameters (not the
    /// session nor the network): drop it instead of blocking the queue.
    pub fn permanent_for_item(&self) -> bool {
        matches!(self.api_code(), Some(6 | 7))
    }

    /// What Ajustes says of the error (Spanish, without secrets).
    pub fn user_message(&self) -> String {
        match self {
            Self::NotConfigured => {
                "Last.fm no está configurado: faltan la clave de API y el secreto de la aplicación."
                    .to_string()
            }
            Self::Network(_) => {
                "No se ha podido conectar con Last.fm. Se reintentará cuando vuelva la conexión."
                    .to_string()
            }
            Self::Server(status) => format!(
                "Last.fm ha respondido con un error del servidor (HTTP {status}). Se reintentará."
            ),
            Self::Unexpected(detail) => {
                format!("Last.fm ha dado una respuesta inesperada: {detail}")
            }
            Self::Api { code, message } => match *code {
                4 | 9 => "La sesión de Last.fm ha caducado o se ha revocado. Vuelve a conectar la cuenta."
                    .to_string(),
                6 | 7 => format!("Last.fm ha rechazado los datos de la canción ({message})."),
                10 => "Last.fm rechaza la clave de API de esta aplicación.".to_string(),
                13 => "Last.fm rechaza la firma de la petición: revisa el secreto de API de la aplicación."
                    .to_string(),
                14 => "Todavía no has autorizado Cúmulo en Last.fm.".to_string(),
                26 => "Last.fm ha suspendido la clave de API de esta aplicación.".to_string(),
                29 => "Last.fm ha pedido esperar un poco antes de enviar más scrobbles; se reintentará."
                    .to_string(),
                8 | 11 | 16 => {
                    "Last.fm no está disponible ahora mismo; se reintentará.".to_string()
                }
                _ if message.trim().is_empty() => {
                    format!("Last.fm ha devuelto un error ({code}).")
                }
                _ => format!("Last.fm ha devuelto un error ({code}): {}", message.trim()),
            },
        }
    }
}

impl std::fmt::Display for LastfmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.user_message())
    }
}

// ---------- Signing (MD5) ----------

mod md5 {
    const SHIFT: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const TABLE: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];

    pub fn hex(input: &[u8]) -> String {
        let mut message = input.to_vec();
        let bit_len = (input.len() as u64).wrapping_mul(8);
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend_from_slice(&bit_len.to_le_bytes());
        let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
        for chunk in message.chunks_exact(64) {
            let mut block = [0u32; 16];
            for (index, word) in block.iter_mut().enumerate() {
                *word = u32::from_le_bytes([
                    chunk[index * 4],
                    chunk[index * 4 + 1],
                    chunk[index * 4 + 2],
                    chunk[index * 4 + 3],
                ]);
            }
            let [mut a, mut b, mut c, mut d] = state;
            for i in 0..64 {
                let (f, g) = match i {
                    0..16 => ((b & c) | (!b & d), i),
                    16..32 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                    32..48 => (b ^ c ^ d, (3 * i + 5) % 16),
                    _ => (c ^ (b | !d), (7 * i) % 16),
                };
                let f = f
                    .wrapping_add(a)
                    .wrapping_add(TABLE[i])
                    .wrapping_add(block[g]);
                a = d;
                d = c;
                c = b;
                b = b.wrapping_add(f.rotate_left(SHIFT[i]));
            }
            state[0] = state[0].wrapping_add(a);
            state[1] = state[1].wrapping_add(b);
            state[2] = state[2].wrapping_add(c);
            state[3] = state[3].wrapping_add(d);
        }
        let mut bytes = [0u8; 16];
        for (index, word) in state.iter().enumerate() {
            bytes[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        hex::encode(bytes)
    }
}

/// Last.fm's request signature: every parameter except `format`, `callback`
/// and `api_sig`, sorted by name, as `name + value`, then the shared secret;
/// MD5 in lowercase hexadecimal.
pub fn sign_params(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut text = String::new();
    for (name, value) in params {
        if matches!(name.as_str(), "format" | "callback" | "api_sig") {
            continue;
        }
        text.push_str(name);
        text.push_str(value);
    }
    text.push_str(secret);
    md5::hex(text.as_bytes())
}

/// The form sent to Last.fm: method, API key and the extra parameters, all
/// signed, then `api_sig` and `format=json` (which aren't part of the
/// signature).
pub fn signed_form(
    credentials: &Credentials,
    method: &str,
    extra: &[(&str, String)],
) -> Vec<(String, String)> {
    let mut params: BTreeMap<String, String> = BTreeMap::new();
    params.insert("method".to_string(), method.to_string());
    params.insert("api_key".to_string(), credentials.api_key.clone());
    for (name, value) in extra {
        if !value.is_empty() {
            params.insert((*name).to_string(), value.clone());
        }
    }
    let signature = sign_params(&params, &credentials.api_secret);
    let mut form: Vec<(String, String)> = params.into_iter().collect();
    form.push(("api_sig".to_string(), signature));
    form.push(("format".to_string(), "json".to_string()));
    form
}

/// Percent-encoding for a query value (`RFC 3986` unreserved characters are
/// kept).
pub fn url_encode(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The Last.fm page that asks the user to allow Cúmulo with `token`.
pub fn auth_url(api_key: &str, token: &str) -> String {
    format!(
        "{AUTH_URL}?api_key={}&token={}",
        url_encode(api_key),
        url_encode(token)
    )
}

// ---------- HTTP transport ----------

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub body: String,
}

/// The tiny HTTP surface Last.fm needs: a form POST that returns the status
/// and body, or a network error. Tests replace it with a scripted fake.
pub trait HttpTransport: Send + Sync {
    fn post_form<'a>(
        &'a self,
        url: &'a str,
        form: Vec<(String, String)>,
    ) -> BoxFuture<'a, Result<HttpReply, String>>;
}

pub struct ReqwestTransport {
    client: reqwest::Client,
}

impl ReqwestTransport {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("Cumulo/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }
}

impl HttpTransport for ReqwestTransport {
    fn post_form<'a>(
        &'a self,
        url: &'a str,
        form: Vec<(String, String)>,
    ) -> BoxFuture<'a, Result<HttpReply, String>> {
        Box::pin(async move {
            let response = self
                .client
                .post(url)
                .form(&form)
                .send()
                .await
                .map_err(|_| "sin conexión con Last.fm".to_string())?;
            let status = response.status().as_u16();
            let body = response
                .text()
                .await
                .map_err(|_| "respuesta interrumpida de Last.fm".to_string())?;
            Ok(HttpReply { status, body })
        })
    }
}

// ---------- API client ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrobbleReply {
    pub accepted: u32,
    pub ignored: u32,
}

fn json_u32(value: &serde_json::Value) -> Option<u32> {
    value
        .as_u64()
        .map(|number| number as u32)
        .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
}

fn parse_reply(reply: HttpReply) -> Result<serde_json::Value, LastfmError> {
    let parsed = serde_json::from_str::<serde_json::Value>(&reply.body).ok();
    if let Some(value) = &parsed
        && let Some(error) = value.get("error")
    {
        let code = error
            .as_i64()
            .map(|code| code as i32)
            .or_else(|| error.as_str().and_then(|text| text.trim().parse().ok()));
        if let Some(code) = code {
            let message = value
                .get("message")
                .and_then(|message| message.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            return Err(LastfmError::Api { code, message });
        }
    }
    if !(200..300).contains(&reply.status) {
        return Err(LastfmError::Server(reply.status));
    }
    parsed.ok_or_else(|| LastfmError::Unexpected("la respuesta no es JSON".to_string()))
}

fn track_params(session_key: &str, track: &TrackInfo) -> Vec<(&'static str, String)> {
    let mut params: Vec<(&'static str, String)> = vec![
        ("sk", session_key.to_string()),
        ("artist", track.artist.clone()),
        ("track", track.track.clone()),
    ];
    if let Some(album) = &track.album {
        params.push(("album", album.clone()));
    }
    if let Some(track_number) = track.track_number {
        params.push(("trackNumber", track_number.to_string()));
    }
    if let Some(duration) = track.duration {
        params.push(("duration", format!("{}", duration.round() as i64)));
    }
    params
}

/// Last.fm's API calls, over an injectable transport.
pub struct LastfmClient<'a> {
    transport: &'a dyn HttpTransport,
    credentials: Credentials,
}

impl<'a> LastfmClient<'a> {
    pub fn new(transport: &'a dyn HttpTransport, credentials: Credentials) -> Self {
        Self {
            transport,
            credentials,
        }
    }

    async fn call(
        &self,
        method: &str,
        extra: &[(&str, String)],
    ) -> Result<serde_json::Value, LastfmError> {
        let form = signed_form(&self.credentials, method, extra);
        let reply = self
            .transport
            .post_form(API_URL, form)
            .await
            .map_err(LastfmError::Network)?;
        parse_reply(reply)
    }

    pub async fn get_token(&self) -> Result<String, LastfmError> {
        let value = self.call("auth.getToken", &[]).await?;
        value
            .get("token")
            .and_then(|token| token.as_str())
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(str::to_string)
            .ok_or_else(|| LastfmError::Unexpected("auth.getToken no ha devuelto un token".into()))
    }

    pub async fn get_session(&self, token: &str) -> Result<Session, LastfmError> {
        let value = self
            .call("auth.getSession", &[("token", token.to_string())])
            .await?;
        let session = value.get("session").ok_or_else(|| {
            LastfmError::Unexpected("auth.getSession no ha devuelto sesión".into())
        })?;
        let name = session
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let key = session
            .get("key")
            .and_then(|key| key.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() || key.is_empty() {
            return Err(LastfmError::Unexpected(
                "la sesión de Last.fm no tiene nombre o clave".into(),
            ));
        }
        Ok(Session { name, key })
    }

    pub async fn update_now_playing(
        &self,
        session_key: &str,
        track: &TrackInfo,
    ) -> Result<(), LastfmError> {
        self.call("track.updateNowPlaying", &track_params(session_key, track))
            .await?;
        Ok(())
    }

    pub async fn scrobble(
        &self,
        session_key: &str,
        scrobble: &Scrobble,
    ) -> Result<ScrobbleReply, LastfmError> {
        let mut extra = track_params(session_key, &scrobble.info);
        extra.push(("timestamp", scrobble.timestamp.to_string()));
        let value = self.call("track.scrobble", &extra).await?;
        let attr = value
            .get("scrobbles")
            .and_then(|scrobbles| scrobbles.get("@attr"))
            .ok_or_else(|| {
                LastfmError::Unexpected("track.scrobble no ha devuelto el resultado".into())
            })?;
        let accepted = attr.get("accepted").and_then(json_u32).unwrap_or(0);
        let ignored = attr.get("ignored").and_then(json_u32).unwrap_or(0);
        Ok(ScrobbleReply { accepted, ignored })
    }
}

// ---------- Offline queue ----------

/// Scrobbles waiting to be sent, newest last, saved to disk after every
/// change so they survive closing the app without a network.
pub struct ScrobbleQueue {
    file: Option<PathBuf>,
    items: Mutex<Vec<Scrobble>>,
}

impl ScrobbleQueue {
    /// Reads the queue at `file` (missing, empty or damaged: no scrobbles).
    pub fn load(file: Option<PathBuf>) -> Self {
        let items = file
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|raw| serde_json::from_slice::<Vec<Scrobble>>(&raw).ok())
            .unwrap_or_default();
        Self {
            file,
            items: Mutex::new(items),
        }
    }

    fn save(&self, items: &[Scrobble]) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(items).map_err(|error| error.to_string())?;
        let tmp = file.with_extension("json.tmp");
        std::fs::write(&tmp, &bytes).map_err(|error| error.to_string())?;
        std::fs::rename(&tmp, file).map_err(|error| error.to_string())
    }

    pub fn push(&self, scrobble: Scrobble) -> Result<(), String> {
        let mut items = self.items.lock().unwrap_or_else(|error| error.into_inner());
        items.push(scrobble);
        self.save(&items)
    }

    pub fn peek(&self) -> Option<Scrobble> {
        self.items
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .first()
            .cloned()
    }

    pub fn pop_front(&self) -> Option<Scrobble> {
        let mut items = self.items.lock().unwrap_or_else(|error| error.into_inner());
        if items.is_empty() {
            return None;
        }
        let first = items.remove(0);
        let _ = self.save(&items);
        Some(first)
    }

    pub fn len(&self) -> usize {
        self.items
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) -> Result<(), String> {
        let mut items = self.items.lock().unwrap_or_else(|error| error.into_inner());
        items.clear();
        self.save(&items)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DrainOutcome {
    /// Scrobbles Last.fm accepted.
    pub sent: usize,
    /// Scrobbles Last.fm answered but ignored (removed from the queue).
    pub ignored: usize,
    /// Scrobbles rejected for their parameters (removed from the queue).
    pub rejected: usize,
    /// Scrobbles still waiting.
    pub remaining: usize,
    /// The error that stopped the drain (the front scrobble stays queued).
    pub error: Option<LastfmError>,
    /// Last scrobble rejected for its parameters, if any.
    pub rejection: Option<LastfmError>,
    /// The session was revoked or expired.
    pub session_invalid: bool,
}

/// Sends queued scrobbles oldest first. Stops at the first error that affects
/// the whole session or the network, keeping that scrobble and the rest;
/// scrobbles Last.fm rejects for their parameters are dropped so they don't
/// block the queue.
pub async fn drain_queue(
    client: &LastfmClient<'_>,
    queue: &ScrobbleQueue,
    session_key: &str,
    limit: usize,
) -> DrainOutcome {
    let mut outcome = DrainOutcome::default();
    for _ in 0..limit {
        let Some(scrobble) = queue.peek() else {
            break;
        };
        match client.scrobble(session_key, &scrobble).await {
            Ok(reply) => {
                queue.pop_front();
                if reply.accepted > 0 {
                    outcome.sent += 1;
                } else {
                    outcome.ignored += 1;
                }
            }
            Err(error) if error.permanent_for_item() => {
                queue.pop_front();
                outcome.rejected += 1;
                outcome.rejection = Some(error);
            }
            Err(error) => {
                outcome.session_invalid = error.invalid_session();
                outcome.error = Some(error);
                break;
            }
        }
    }
    outcome.remaining = queue.len();
    outcome
}

// ---------- Secret store (system keychain) ----------

/// Where the Last.fm session is kept. Production uses the OS keychain;
/// tests use an in-memory fake.
pub trait SecretStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, secret: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

pub struct KeychainStore;

impl SecretStore for KeychainStore {
    fn load(&self) -> Result<Option<String>, String> {
        platform_store::load()
    }

    fn save(&self, secret: &str) -> Result<(), String> {
        platform_store::save(secret)
    }

    fn delete(&self) -> Result<(), String> {
        platform_store::delete()
    }
}

#[cfg(target_os = "macos")]
mod platform_store {
    use super::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE};
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    /// `errSecItemNotFound` from the Security framework.
    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

    fn llavero_error(action: &str, code: i32) -> String {
        format!(
            "El llavero de macOS no ha dejado {action} la sesión de Last.fm (código {code}). \
             Desbloquea el llavero o vuelve a intentarlo."
        )
    }

    pub fn load() -> Result<Option<String>, String> {
        match get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| "La sesión de Last.fm del llavero no es texto válido.".to_string()),
            Err(error) if error.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(error) => Err(llavero_error("leer", error.code())),
        }
    }

    pub fn save(secret: &str) -> Result<(), String> {
        set_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT, secret.as_bytes())
            .map_err(|error| llavero_error("guardar", error.code()))
    }

    pub fn delete() -> Result<(), String> {
        match delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(error) => Err(llavero_error("borrar", error.code())),
        }
    }
}

#[cfg(windows)]
mod platform_store {
    use std::ptr;

    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };

    use super::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target() -> Vec<u16> {
        wide(&format!("{KEYCHAIN_SERVICE}/{KEYCHAIN_ACCOUNT}"))
    }

    pub fn load() -> Result<Option<String>, String> {
        let name = target();
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        let ok = unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            if code == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(format!(
                "El Administrador de credenciales de Windows no ha dejado leer la sesión de Last.fm (error {code})."
            ));
        }
        let result = unsafe {
            if credential.is_null() {
                Err(
                    "El Administrador de credenciales de Windows devolvió una entrada vacía."
                        .to_string(),
                )
            } else {
                let entry = &*credential;
                let bytes = if entry.CredentialBlob.is_null() || entry.CredentialBlobSize == 0 {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(
                        entry.CredentialBlob,
                        entry.CredentialBlobSize as usize,
                    )
                };
                String::from_utf8(bytes.to_vec()).map(Some).map_err(|_| {
                    "La sesión de Last.fm guardada en Windows no es texto válido.".to_string()
                })
            }
        };
        unsafe { CredFree(credential as *const core::ffi::c_void) };
        result
    }

    pub fn save(secret: &str) -> Result<(), String> {
        let mut name = target();
        let mut user = wide(KEYCHAIN_ACCOUNT);
        let mut blob = secret.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            ..Default::default()
        };
        let ok = unsafe { CredWriteW(&credential, 0) };
        if ok == 0 {
            let code = unsafe { GetLastError() };
            return Err(format!(
                "El Administrador de credenciales de Windows no ha dejado guardar la sesión de Last.fm (error {code})."
            ));
        }
        Ok(())
    }

    pub fn delete() -> Result<(), String> {
        let name = target();
        let ok = unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok != 0 {
            return Ok(());
        }
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            Ok(())
        } else {
            Err(format!(
                "El Administrador de credenciales de Windows no ha dejado borrar la sesión de Last.fm (error {code})."
            ))
        }
    }
}

#[cfg(all(
    unix,
    not(target_os = "macos"),
    not(target_os = "ios"),
    not(target_os = "android")
))]
mod platform_store {
    use std::io::Write;
    use std::process::{Command, Stdio};

    use super::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE};

    const HINT: &str =
        "Instala libsecret-tools (secret-tool) y desbloquea el llavero (GNOME Keyring o KWallet).";

    pub fn load() -> Result<Option<String>, String> {
        let output = Command::new("secret-tool")
            .args([
                "lookup",
                "service",
                KEYCHAIN_SERVICE,
                "account",
                KEYCHAIN_ACCOUNT,
            ])
            .output()
            .map_err(|error| {
                format!(
                    "No se ha podido usar secret-tool para leer la sesión de Last.fm ({error}). {HINT}"
                )
            })?;
        if output.status.success() {
            let text = String::from_utf8(output.stdout)
                .map_err(|_| "La sesión de Last.fm del llavero no es texto válido.".to_string())?;
            let text = text.trim_end_matches(['\r', '\n']).to_string();
            if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(text))
            }
        } else if output.status.code() == Some(1) && output.stderr.is_empty() {
            Ok(None)
        } else {
            Err(format!(
                "El llavero de Linux no ha dejado leer la sesión de Last.fm. {HINT}"
            ))
        }
    }

    pub fn save(secret: &str) -> Result<(), String> {
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=Cúmulo: sesión de Last.fm",
                "service",
                KEYCHAIN_SERVICE,
                "account",
                KEYCHAIN_ACCOUNT,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| {
                format!(
                    "No se ha podido usar secret-tool para guardar la sesión de Last.fm ({error}). {HINT}"
                )
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(secret.as_bytes())
                .map_err(|_| "No se ha podido enviar la sesión al llavero de Linux.".to_string())?;
        }
        let status = child.wait().map_err(|error| {
            format!(
                "El llavero de Linux no ha terminado de guardar la sesión de Last.fm ({error})."
            )
        })?;
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "El llavero de Linux no ha dejado guardar la sesión de Last.fm. {HINT}"
            ))
        }
    }

    pub fn delete() -> Result<(), String> {
        let output = Command::new("secret-tool")
            .args([
                "clear",
                "service",
                KEYCHAIN_SERVICE,
                "account",
                KEYCHAIN_ACCOUNT,
            ])
            .output()
            .map_err(|error| {
                format!(
                    "No se ha podido usar secret-tool para borrar la sesión de Last.fm ({error}). {HINT}"
                )
            })?;
        if output.status.success() || (output.status.code() == Some(1) && output.stderr.is_empty())
        {
            Ok(())
        } else {
            Err(format!(
                "El llavero de Linux no ha dejado borrar la sesión de Last.fm. {HINT}"
            ))
        }
    }
}

#[cfg(any(target_os = "ios", target_os = "android"))]
mod platform_store {
    const UNSUPPORTED: &str = "El llavero del sistema no está disponible en esta plataforma.";

    pub fn load() -> Result<Option<String>, String> {
        Err(UNSUPPORTED.to_string())
    }

    pub fn save(_secret: &str) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    pub fn delete() -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }
}

// ---------- Service state ----------

enum SessionSlot {
    Unloaded,
    Loaded(Option<Session>),
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

fn scrobble_count(count: usize) -> String {
    if count == 1 {
        "1 scrobble".to_string()
    } else {
        format!("{count} scrobbles")
    }
}

/// Last.fm state shared by the commands, the player's background work and
/// the queue worker.
pub struct Lastfm {
    queue: ScrobbleQueue,
    store: Arc<dyn SecretStore>,
    transport: Arc<dyn HttpTransport>,
    credentials: CredentialsSource,
    session: Mutex<SessionSlot>,
    pending_auth: Mutex<Option<String>>,
    last_error: Mutex<Option<String>>,
    wake: tokio::sync::Notify,
    app: Option<AppHandle>,
}

impl Lastfm {
    /// The running app's Last.fm service: queue in
    /// `<app config>/lastfm-queue.json`, session in the OS keychain.
    pub fn new(app: &AppHandle) -> Arc<Self> {
        let queue_file = app
            .path()
            .app_config_dir()
            .ok()
            .map(|dir| dir.join("lastfm-queue.json"));
        Arc::new(Self {
            queue: ScrobbleQueue::load(queue_file),
            store: Arc::new(KeychainStore),
            transport: Arc::new(ReqwestTransport::new()),
            credentials: CredentialsSource::Environment,
            session: Mutex::new(SessionSlot::Unloaded),
            pending_auth: Mutex::new(None),
            last_error: Mutex::new(None),
            wake: tokio::sync::Notify::new(),
            app: Some(app.clone()),
        })
    }

    fn credentials(&self) -> Option<Credentials> {
        match &self.credentials {
            CredentialsSource::Environment => credentials(),
            #[cfg(test)]
            CredentialsSource::Fixed(credentials) => credentials.clone(),
        }
    }

    fn load_session(&self) -> Result<Option<Session>, String> {
        let mut slot = self
            .session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let SessionSlot::Loaded(session) = &*slot {
            return Ok(session.clone());
        }
        match self.store.load()? {
            None => {
                *slot = SessionSlot::Loaded(None);
                Ok(None)
            }
            Some(raw) => match serde_json::from_str::<Session>(&raw) {
                Ok(session)
                    if !session.key.trim().is_empty() && !session.name.trim().is_empty() =>
                {
                    *slot = SessionSlot::Loaded(Some(session.clone()));
                    Ok(Some(session))
                }
                _ => Err("La sesión de Last.fm guardada en el llavero está dañada. \
                     Desconecta y vuelve a conectar la cuenta."
                    .to_string()),
            },
        }
    }

    fn current_session(&self) -> Option<Session> {
        self.load_session().ok().flatten()
    }

    fn save_session(&self, session: &Session) -> Result<(), String> {
        let raw = serde_json::to_string(session).map_err(|error| error.to_string())?;
        self.store.save(&raw)?;
        let mut slot = self
            .session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *slot = SessionSlot::Loaded(Some(session.clone()));
        Ok(())
    }

    fn invalidate_session(&self, error: &LastfmError) {
        let _ = self.store.delete();
        let mut slot = self
            .session
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *slot = SessionSlot::Loaded(None);
        self.set_last_error(Some(error.user_message()));
    }

    fn set_last_error(&self, message: Option<String>) -> bool {
        let mut slot = self
            .last_error
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if *slot == message {
            false
        } else {
            *slot = message;
            true
        }
    }

    fn notify_changed(&self) {
        if let Some(app) = &self.app {
            let _ = app.emit(LASTFM_CHANGED, self.status());
        }
    }

    pub fn status(&self) -> LastfmStatus {
        let configured = self.credentials().is_some();
        let (session, keychain_error) = match self.load_session() {
            Ok(session) => (session, None),
            Err(error) => (None, Some(error)),
        };
        let error = keychain_error.or_else(|| {
            self.last_error
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        });
        LastfmStatus {
            configured,
            connected: session.is_some(),
            username: session.map(|session| session.name),
            pending: self.queue.len(),
            error,
        }
    }

    /// Asks Last.fm for a request token and returns the page the user must
    /// open to allow Cúmulo. `complete_auth` finishes the connection once
    /// they have.
    pub async fn begin_auth(&self) -> Result<String, String> {
        let Some(credentials) = self.credentials() else {
            return Err(LastfmError::NotConfigured.user_message());
        };
        let client = LastfmClient::new(self.transport.as_ref(), credentials.clone());
        let token = client
            .get_token()
            .await
            .map_err(|error| error.user_message())?;
        let url = auth_url(&credentials.api_key, &token);
        *self
            .pending_auth
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(token);
        Ok(url)
    }

    /// Checks whether the user allowed the pending token. `None` while they
    /// haven't yet; `Some(session)` once connected and saved in the keychain.
    pub async fn complete_auth(&self) -> Result<Option<Session>, String> {
        let Some(token) = self
            .pending_auth
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
        else {
            return Err("No hay ninguna conexión con Last.fm en curso.".to_string());
        };
        let Some(credentials) = self.credentials() else {
            self.cancel_auth();
            return Err(LastfmError::NotConfigured.user_message());
        };
        let client = LastfmClient::new(self.transport.as_ref(), credentials);
        match client.get_session(&token).await {
            Ok(session) => {
                if let Err(error) = self.save_session(&session) {
                    self.cancel_auth();
                    return Err(error);
                }
                self.cancel_auth();
                self.set_last_error(None);
                self.wake.notify_one();
                self.notify_changed();
                Ok(Some(session))
            }
            Err(error) if error.token_pending() => Ok(None),
            Err(error) => {
                if !error.retryable() {
                    self.cancel_auth();
                }
                Err(error.user_message())
            }
        }
    }

    pub fn cancel_auth(&self) {
        *self
            .pending_auth
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    }

    /// Disconnects Last.fm: forgets the session key in the keychain and
    /// discards the scrobbles still waiting (they were for that account).
    pub fn disconnect(&self) -> Result<(), String> {
        self.cancel_auth();
        self.store.delete()?;
        {
            let mut slot = self
                .session
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            *slot = SessionSlot::Loaded(None);
        }
        self.queue.clear()?;
        self.set_last_error(None);
        self.notify_changed();
        Ok(())
    }

    /// «Escuchando ahora». Best effort: without credentials, session or
    /// network it says nothing and keeps playing.
    pub async fn now_playing(&self, track: TrackInfo) -> Result<bool, String> {
        let Some(track) = track.normalized() else {
            return Ok(false);
        };
        let Some(credentials) = self.credentials() else {
            return Ok(false);
        };
        let Some(session) = self.current_session() else {
            return Ok(false);
        };
        let client = LastfmClient::new(self.transport.as_ref(), credentials);
        let changed = match client.update_now_playing(&session.key, &track).await {
            Ok(()) => self.set_last_error(None),
            Err(error) if error.invalid_session() => {
                self.invalidate_session(&error);
                true
            }
            Err(error) => self.set_last_error(Some(error.user_message())),
        };
        if changed {
            self.notify_changed();
        }
        Ok(true)
    }

    /// Adds a due scrobble to the offline queue (with the current time) and
    /// wakes the worker to send it. Nothing is queued when Last.fm isn't
    /// configured or connected.
    pub fn enqueue_scrobble(&self, track: TrackInfo) -> Result<bool, String> {
        let Some(info) = track.normalized() else {
            return Ok(false);
        };
        if self.credentials().is_none() || self.current_session().is_none() {
            return Ok(false);
        }
        let scrobble = Scrobble {
            info,
            timestamp: unix_now(),
        };
        self.queue.push(scrobble)?;
        self.wake.notify_one();
        self.notify_changed();
        Ok(true)
    }

    pub fn request_flush(&self) {
        self.wake.notify_one();
    }

    /// One pass over the queue: sends what it can, keeps what failed on the
    /// network or the session, drops what Last.fm rejects.
    async fn drain_once(&self) -> DrainOutcome {
        let Some(credentials) = self.credentials() else {
            return DrainOutcome::default();
        };
        let session = match self.load_session() {
            Ok(Some(session)) => session,
            Ok(None) => return DrainOutcome::default(),
            Err(error) => {
                if self.set_last_error(Some(error)) {
                    self.notify_changed();
                }
                return DrainOutcome::default();
            }
        };
        let client = LastfmClient::new(self.transport.as_ref(), credentials);
        let outcome = drain_queue(&client, &self.queue, &session.key, MAX_DRAIN).await;
        if outcome.session_invalid
            && let Some(error) = &outcome.error
        {
            self.invalidate_session(error);
        }
        let handled = outcome.sent + outcome.ignored + outcome.rejected;
        let message = if let Some(error) = &outcome.error {
            Some(error.user_message())
        } else if let Some(rejection) = &outcome.rejection {
            Some(format!(
                "Last.fm ha rechazado {}: {}",
                scrobble_count(outcome.rejected),
                rejection.user_message()
            ))
        } else if outcome.ignored > 0 {
            Some(format!(
                "Last.fm ha ignorado {}.",
                scrobble_count(outcome.ignored)
            ))
        } else if outcome.sent > 0 {
            None
        } else {
            return outcome;
        };
        let changed_error = self.set_last_error(message);
        if handled > 0 || changed_error {
            self.notify_changed();
        }
        outcome
    }

    /// What the background worker does before waiting: drains the queue if
    /// there is something to send, and returns how long it may sleep.
    async fn tick(&self) -> Duration {
        if self.queue.is_empty() || self.credentials().is_none() {
            return IDLE_RECHECK;
        }
        if !matches!(self.load_session(), Ok(Some(_))) {
            return IDLE_RECHECK;
        }
        let outcome = self.drain_once().await;
        if outcome.remaining == 0 {
            return IDLE_RECHECK;
        }
        match &outcome.error {
            Some(error) if error.retryable() => RETRY_AFTER,
            // Revoked session or bad credentials: wait for the user to
            // connect/fix the configuration (a new connect wakes the worker).
            Some(error) if error.invalid_session() || error.invalid_credentials() => IDLE_RECHECK,
            Some(_) => IDLE_RECHECK,
            None => Duration::from_millis(10),
        }
    }
}

/// Sends the queued scrobbles in the background. Wakes on new scrobbles, on
/// connecting and on the window's `online` event; retries periodically when
/// the network or Last.fm is down.
pub async fn run_worker(app: AppHandle) {
    let lastfm = app.state::<crate::commands::AppState>().lastfm.clone();
    loop {
        let woken = lastfm.wake.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        let wait = lastfm.tick().await;
        tokio::select! {
            _ = woken => {}
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

// ---------- Opening the browser ----------

fn open_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let child = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let child = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let child = std::process::Command::new("xdg-open").arg(url).spawn();
    #[cfg(not(any(target_os = "macos", windows, unix)))]
    let child: Result<std::process::Child, std::io::Error> = Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "plataforma no soportada",
    ));
    child.map(|_| ()).map_err(|error| {
        format!("No se ha podido abrir el navegador para autorizar Last.fm: {error}")
    })
}

// ---------- Tauri commands ----------

#[tauri::command]
pub fn lastfm_status(state: tauri::State<'_, crate::commands::AppState>) -> LastfmStatus {
    state.lastfm.status()
}

/// Starts the web authorization: asks Last.fm for a token, opens the page
/// where the user allows Cúmulo, and keeps the token for `lastfm_complete_auth`.
#[tauri::command]
pub async fn lastfm_begin_auth(
    state: tauri::State<'_, crate::commands::AppState>,
) -> Result<String, String> {
    let url = state.lastfm.begin_auth().await?;
    if let Err(error) = open_in_browser(&url) {
        state.lastfm.cancel_auth();
        return Err(error);
    }
    Ok(url)
}

/// Polls the pending authorization once: `None` while the user hasn't
/// allowed Cúmulo yet; the new status once connected.
#[tauri::command]
pub async fn lastfm_complete_auth(
    state: tauri::State<'_, crate::commands::AppState>,
) -> Result<Option<LastfmStatus>, String> {
    let session = state.lastfm.complete_auth().await?;
    Ok(session.map(|_| state.lastfm.status()))
}

#[tauri::command]
pub fn lastfm_cancel_auth(state: tauri::State<'_, crate::commands::AppState>) {
    state.lastfm.cancel_auth();
}

#[tauri::command]
pub fn lastfm_disconnect(
    state: tauri::State<'_, crate::commands::AppState>,
) -> Result<LastfmStatus, String> {
    state.lastfm.disconnect()?;
    Ok(state.lastfm.status())
}

/// «Escuchando ahora», sent in the background without holding playback.
#[tauri::command]
pub async fn lastfm_now_playing(
    state: tauri::State<'_, crate::commands::AppState>,
    track: TrackInfo,
) -> Result<(), String> {
    let lastfm = state.lastfm.clone();
    tauri::async_runtime::spawn(async move {
        let _ = lastfm.now_playing(track).await;
    });
    Ok(())
}

/// Queues a scrobble (the player calls it when the threshold is reached)
/// and wakes the worker to send it in the background.
#[tauri::command]
pub fn lastfm_scrobble(
    state: tauri::State<'_, crate::commands::AppState>,
    track: TrackInfo,
) -> Result<bool, String> {
    state.lastfm.enqueue_scrobble(track)
}

/// Wakes the worker now (the window's `online` event, or at startup).
#[tauri::command]
pub fn lastfm_flush(state: tauri::State<'_, crate::commands::AppState>) {
    state.lastfm.request_flush();
}

// ---------- Tests ----------

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use serde_json::json;

    use super::*;

    const KEY: &str = "KEY";
    const SECRET: &str = "SECRET";
    const SESSION_KEY: &str = "SESION";

    fn creds() -> Credentials {
        Credentials {
            api_key: KEY.to_string(),
            api_secret: SECRET.to_string(),
        }
    }

    fn session() -> Session {
        Session {
            name: "oyente".to_string(),
            key: SESSION_KEY.to_string(),
        }
    }

    fn stored_session() -> String {
        serde_json::to_string(&session()).unwrap()
    }

    fn track(artist: &str, title: &str) -> TrackInfo {
        TrackInfo {
            artist: artist.to_string(),
            track: title.to_string(),
            album: None,
            track_number: None,
            duration: None,
        }
    }

    #[derive(Default)]
    struct FakeTransport {
        replies: Mutex<VecDeque<Result<HttpReply, String>>>,
        requests: Mutex<Vec<(String, Vec<(String, String)>)>>,
    }

    impl FakeTransport {
        fn new(replies: Vec<Result<HttpReply, String>>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies.into()),
                requests: Mutex::new(Vec::new()),
            })
        }

        fn reply(&self, reply: Result<HttpReply, String>) {
            self.replies.lock().unwrap().push_back(reply);
        }

        fn ok(body: serde_json::Value) -> Result<HttpReply, String> {
            Ok(HttpReply {
                status: 200,
                body: body.to_string(),
            })
        }

        fn api_error(code: i32, message: &str) -> Result<HttpReply, String> {
            Ok(HttpReply {
                status: 400,
                body: json!({ "error": code, "message": message }).to_string(),
            })
        }

        fn offline() -> Result<HttpReply, String> {
            Err("sin red".to_string())
        }

        fn requests(&self) -> Vec<(String, Vec<(String, String)>)> {
            self.requests.lock().unwrap().clone()
        }

        fn form(&self, index: usize) -> BTreeMap<String, String> {
            self.requests.lock().unwrap()[index]
                .1
                .iter()
                .cloned()
                .collect()
        }
    }

    impl HttpTransport for FakeTransport {
        fn post_form<'a>(
            &'a self,
            url: &'a str,
            form: Vec<(String, String)>,
        ) -> BoxFuture<'a, Result<HttpReply, String>> {
            self.requests.lock().unwrap().push((url.to_string(), form));
            let reply = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("sin respuesta preparada".to_string()));
            Box::pin(async move { reply })
        }
    }

    #[derive(Default)]
    struct MemoryStore {
        value: Mutex<Option<String>>,
        load_error: Mutex<Option<String>>,
    }

    impl MemoryStore {
        fn with(value: Option<String>) -> Arc<Self> {
            Arc::new(Self {
                value: Mutex::new(value),
                load_error: Mutex::new(None),
            })
        }

        fn value(&self) -> Option<String> {
            self.value.lock().unwrap().clone()
        }
    }

    impl SecretStore for MemoryStore {
        fn load(&self) -> Result<Option<String>, String> {
            if let Some(error) = self.load_error.lock().unwrap().clone() {
                return Err(error);
            }
            Ok(self.value.lock().unwrap().clone())
        }

        fn save(&self, secret: &str) -> Result<(), String> {
            *self.value.lock().unwrap() = Some(secret.to_string());
            Ok(())
        }

        fn delete(&self) -> Result<(), String> {
            *self.value.lock().unwrap() = None;
            Ok(())
        }
    }

    fn service(
        transport: Arc<FakeTransport>,
        store: Arc<MemoryStore>,
        credentials: Option<Credentials>,
        queue_file: Option<PathBuf>,
    ) -> Arc<Lastfm> {
        Arc::new(Lastfm {
            queue: ScrobbleQueue::load(queue_file),
            store,
            transport,
            credentials: CredentialsSource::Fixed(credentials),
            session: Mutex::new(SessionSlot::Unloaded),
            pending_auth: Mutex::new(None),
            last_error: Mutex::new(None),
            wake: tokio::sync::Notify::new(),
            app: None,
        })
    }

    fn queue_file(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cumulo-lastfm-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("lastfm-queue.json")
    }

    // ----- Thresholds -----

    #[test]
    fn threshold_is_half_or_four_minutes_and_only_over_30_seconds() {
        // 30 s or shorter: never.
        assert_eq!(scrobble_threshold(Some(30.0)), None);
        assert_eq!(scrobble_threshold(Some(12.0)), None);
        assert_eq!(scrobble_threshold(None), None);
        assert_eq!(scrobble_threshold(Some(f64::NAN)), None);
        assert!(!scrobble_due(30.0, Some(30.0)));
        // Over 30 s and under 8 min: half its duration.
        assert_eq!(scrobble_threshold(Some(31.0)), Some(15.5));
        assert_eq!(scrobble_threshold(Some(200.0)), Some(100.0));
        assert!(!scrobble_due(99.9, Some(200.0)));
        assert!(scrobble_due(100.0, Some(200.0)));
        assert!(scrobble_due(150.0, Some(200.0)));
        // 8 min or more: 4 minutes, whichever comes first.
        assert_eq!(scrobble_threshold(Some(480.0)), Some(240.0));
        assert_eq!(scrobble_threshold(Some(600.0)), Some(240.0));
        assert!(!scrobble_due(239.9, Some(600.0)));
        assert!(scrobble_due(240.0, Some(600.0)));
        assert!(!scrobble_due(f64::NAN, Some(200.0)));
        assert!(!scrobble_due(-5.0, Some(200.0)));
    }

    // ----- Credentials and signing -----

    #[test]
    fn credentials_come_from_environment_or_build_without_blanks() {
        let none = |_: &str| None;
        assert!(credentials_from(none, "", "").is_none());
        assert!(credentials_from(none, "KEY", "").is_none());
        assert!(
            credentials_from(
                |name| match name {
                    API_KEY_ENV => Some("  ".to_string()),
                    _ => Some("SECRET".to_string()),
                },
                "",
                ""
            )
            .is_none()
        );
        // Blank runtime values fall back to the build-time ones.
        let blank_env = credentials_from(
            |name| match name {
                API_KEY_ENV => Some("  ".to_string()),
                API_SECRET_ENV => Some(String::new()),
                _ => None,
            },
            "KEY",
            "SECRET",
        )
        .unwrap();
        assert_eq!(blank_env.api_key, "KEY");
        assert_eq!(blank_env.api_secret, "SECRET");
        // Build-time values.
        let built = credentials_from(none, " BUILDKEY ", " BUILDSECRET ").unwrap();
        assert_eq!(built.api_key, "BUILDKEY");
        assert_eq!(built.api_secret, "BUILDSECRET");
        // Runtime values win over build-time ones.
        let runtime = credentials_from(
            |name| match name {
                API_KEY_ENV => Some("ENVKEY".to_string()),
                API_SECRET_ENV => Some("ENVSECRET".to_string()),
                _ => None,
            },
            "KEY",
            "SECRET",
        )
        .unwrap();
        assert_eq!(runtime.api_key, "ENVKEY");
        assert_eq!(runtime.api_secret, "ENVSECRET");
        // A partial runtime pair fills the secret from the build value.
        let mixed = credentials_from(
            |name| match name {
                API_KEY_ENV => Some("ENVKEY".to_string()),
                _ => None,
            },
            "KEY",
            "SECRET",
        )
        .unwrap();
        assert_eq!(mixed.api_key, "ENVKEY");
        assert_eq!(mixed.api_secret, "SECRET");
    }

    #[test]
    fn md5_matches_the_reference_vectors() {
        assert_eq!(md5::hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5::hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5::hex(b"message digest"),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
    }

    #[test]
    fn signature_sorts_parameters_and_appends_the_secret() {
        let mut params = BTreeMap::new();
        params.insert("artist".to_string(), "Artist".to_string());
        params.insert("track".to_string(), "Title".to_string());
        params.insert("method".to_string(), "track.scrobble".to_string());
        params.insert("api_key".to_string(), KEY.to_string());
        params.insert("timestamp".to_string(), "1700000000".to_string());
        // format and api_sig never take part in the signature.
        params.insert("format".to_string(), "json".to_string());
        params.insert("api_sig".to_string(), "ignored".to_string());
        assert_eq!(
            sign_params(&params, SECRET),
            "1e563c81d4876ef27297a20e7a4852f6"
        );
    }

    #[test]
    fn signed_form_carries_method_key_signature_and_json_format() {
        let form: BTreeMap<String, String> = signed_form(&creds(), "auth.getToken", &[])
            .into_iter()
            .collect();
        assert_eq!(
            form.get("method").map(String::as_str),
            Some("auth.getToken")
        );
        assert_eq!(form.get("api_key").map(String::as_str), Some(KEY));
        assert_eq!(form.get("format").map(String::as_str), Some("json"));
        assert_eq!(
            form.get("api_sig").map(String::as_str),
            Some("66ee63a18da3c919f987b342697d913c")
        );
        // Blank extra values aren't sent.
        let form: BTreeMap<String, String> = signed_form(
            &creds(),
            "track.updateNowPlaying",
            &[("album", String::new()), ("artist", "A".to_string())],
        )
        .into_iter()
        .collect();
        assert!(!form.contains_key("album"));
        assert_eq!(form.get("artist").map(String::as_str), Some("A"));
    }

    #[test]
    fn secrets_are_hidden_from_debug_output() {
        let text = format!("{:?} {:?}", creds(), session());
        assert!(!text.contains(SECRET));
        assert!(!text.contains(SESSION_KEY));
        assert!(text.contains("<oculta>"));
    }

    #[test]
    fn auth_url_encodes_key_and_token() {
        assert_eq!(
            auth_url("KEY", "abc123"),
            "https://www.last.fm/api/auth/?api_key=KEY&token=abc123"
        );
        assert_eq!(url_encode("a b/c?&=ñ"), "a%20b%2Fc%3F%26%3D%C3%B1");
        assert_eq!(
            auth_url("a b", "t&k"),
            "https://www.last.fm/api/auth/?api_key=a%20b&token=t%26k"
        );
    }

    // ----- Auth flow -----

    #[tokio::test]
    async fn web_auth_gets_a_token_waits_for_approval_and_saves_the_session() {
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({ "token": "TOKEN123" })),
            FakeTransport::api_error(14, "This token has not been authorized yet"),
            FakeTransport::ok(json!({
                "session": { "name": "oyente", "key": SESSION_KEY, "subscriber": 0 }
            })),
        ]);
        let store = MemoryStore::with(None);
        let lastfm = service(transport.clone(), store.clone(), Some(creds()), None);

        let url = lastfm.begin_auth().await.unwrap();
        assert_eq!(
            url,
            "https://www.last.fm/api/auth/?api_key=KEY&token=TOKEN123"
        );
        let first = transport.form(0);
        assert_eq!(
            first.get("method").map(String::as_str),
            Some("auth.getToken")
        );
        assert_eq!(first.get("api_key").map(String::as_str), Some(KEY));
        assert_eq!(first.get("format").map(String::as_str), Some("json"));
        assert!(first.contains_key("api_sig"));
        assert_eq!(transport.requests()[0].0, API_URL);

        // The user hasn't pressed «Allow» yet.
        assert_eq!(lastfm.complete_auth().await.unwrap(), None);
        assert_eq!(store.value(), None);
        assert!(!lastfm.status().connected);

        // Now they have.
        let session = lastfm.complete_auth().await.unwrap().unwrap();
        assert_eq!(session, self::session());
        let third = transport.form(2);
        assert_eq!(
            third.get("method").map(String::as_str),
            Some("auth.getSession")
        );
        assert_eq!(third.get("token").map(String::as_str), Some("TOKEN123"));
        assert!(third.contains_key("api_sig"));
        // Only the keychain got the session key (as JSON), never the queue.
        let saved = store.value().unwrap();
        assert!(saved.contains(SESSION_KEY));
        assert!(!saved.contains(SECRET));
        let status = lastfm.status();
        assert!(status.configured && status.connected);
        assert_eq!(status.username.as_deref(), Some("oyente"));
        // The pending token is gone: another poll asks for a new login.
        assert!(lastfm.complete_auth().await.is_err());
    }

    #[tokio::test]
    async fn auth_keeps_the_token_on_network_errors_and_drops_it_on_rejection() {
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({ "token": "T1" })),
            FakeTransport::offline(),
            FakeTransport::ok(json!({
                "session": { "name": "oyente", "key": SESSION_KEY }
            })),
        ]);
        let store = MemoryStore::with(None);
        let lastfm = service(transport.clone(), store.clone(), Some(creds()), None);
        lastfm.begin_auth().await.unwrap();
        let error = lastfm.complete_auth().await.unwrap_err();
        assert!(error.contains("No se ha podido conectar"), "{error}");
        // The token is still pending: the next poll may succeed.
        assert!(lastfm.complete_auth().await.unwrap().is_some());
        assert_eq!(store.value().unwrap(), stored_session());

        // A rejected token (not error 14): the pending auth is dropped.
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({ "token": "T2" })),
            FakeTransport::api_error(4, "Authentication failed"),
        ]);
        let lastfm = service(transport, MemoryStore::with(None), Some(creds()), None);
        lastfm.begin_auth().await.unwrap();
        let error = lastfm.complete_auth().await.unwrap_err();
        assert!(error.contains("sesión de Last.fm"), "{error}");
        assert!(lastfm.complete_auth().await.is_err());
    }

    #[tokio::test]
    async fn auth_without_credentials_explains_what_is_missing() {
        let transport = FakeTransport::new(vec![]);
        let lastfm = service(transport.clone(), MemoryStore::with(None), None, None);
        let error = lastfm.begin_auth().await.unwrap_err();
        assert!(error.contains("no está configurado"), "{error}");
        assert!(transport.requests().is_empty());
        let status = lastfm.status();
        assert!(!status.configured && !status.connected);
    }

    #[tokio::test]
    async fn auth_fails_cleanly_when_the_keychain_refuses_to_save() {
        struct RefusingStore;
        impl SecretStore for RefusingStore {
            fn load(&self) -> Result<Option<String>, String> {
                Ok(None)
            }
            fn save(&self, _secret: &str) -> Result<(), String> {
                Err("El llavero está bloqueado.".to_string())
            }
            fn delete(&self) -> Result<(), String> {
                Ok(())
            }
        }
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({ "token": "T" })),
            FakeTransport::ok(json!({
                "session": { "name": "oyente", "key": SESSION_KEY }
            })),
        ]);
        let lastfm = Arc::new(Lastfm {
            queue: ScrobbleQueue::load(None),
            store: Arc::new(RefusingStore),
            transport,
            credentials: CredentialsSource::Fixed(Some(creds())),
            session: Mutex::new(SessionSlot::Unloaded),
            pending_auth: Mutex::new(None),
            last_error: Mutex::new(None),
            wake: tokio::sync::Notify::new(),
            app: None,
        });
        lastfm.begin_auth().await.unwrap();
        let error = lastfm.complete_auth().await.unwrap_err();
        assert!(error.contains("llavero"), "{error}");
        assert!(!lastfm.status().connected);
        // The pending token was dropped with the failed save.
        assert!(lastfm.complete_auth().await.is_err());
    }

    // ----- Now playing and scrobbles -----

    #[tokio::test]
    async fn now_playing_sends_signed_track_fields_and_skips_unusable_tracks() {
        let transport = FakeTransport::new(vec![FakeTransport::ok(json!({
            "nowplaying": { "artist": { "#text": "Artist" } }
        }))]);
        let store = MemoryStore::with(Some(stored_session()));
        let lastfm = service(transport.clone(), store, Some(creds()), None);
        let info = TrackInfo {
            artist: " Artist ".to_string(),
            track: " Title ".to_string(),
            album: Some(" Album ".to_string()),
            track_number: Some(3),
            duration: Some(215.4),
        };
        assert!(lastfm.now_playing(info).await.unwrap());
        let form = transport.form(0);
        assert_eq!(
            form.get("method").map(String::as_str),
            Some("track.updateNowPlaying")
        );
        assert_eq!(form.get("artist").map(String::as_str), Some("Artist"));
        assert_eq!(form.get("track").map(String::as_str), Some("Title"));
        assert_eq!(form.get("album").map(String::as_str), Some("Album"));
        assert_eq!(form.get("trackNumber").map(String::as_str), Some("3"));
        assert_eq!(form.get("duration").map(String::as_str), Some("215"));
        assert_eq!(form.get("sk").map(String::as_str), Some(SESSION_KEY));
        assert_eq!(form.get("api_key").map(String::as_str), Some(KEY));
        assert_eq!(form.get("format").map(String::as_str), Some("json"));
        // Independent MD5 of the sorted signed parameters.
        assert_eq!(
            form.get("api_sig").map(String::as_str),
            Some("64cbf1dd468fe7bf7c6388aec7b57f9f")
        );

        // No artist or blank title: nothing is sent.
        assert!(!lastfm.now_playing(track("  ", "Title")).await.unwrap());
        assert!(!lastfm.now_playing(track("Artist", "")).await.unwrap());
        assert_eq!(transport.requests().len(), 1);

        // A rejected session is forgotten and Ajustes is told.
        transport.reply(FakeTransport::api_error(9, "Invalid session key"));
        assert!(lastfm.now_playing(track("Artist", "Title")).await.unwrap());
        let status = lastfm.status();
        assert!(!status.connected);
        assert!(status.error.unwrap().contains("Vuelve a conectar"));
        // Without session nothing else is sent.
        assert!(!lastfm.now_playing(track("Artist", "Title")).await.unwrap());
    }

    #[tokio::test]
    async fn now_playing_is_skipped_without_credentials_or_session() {
        let transport = FakeTransport::new(vec![]);
        let lastfm = service(
            transport.clone(),
            MemoryStore::with(Some(stored_session())),
            None,
            None,
        );
        assert!(!lastfm.now_playing(track("Artist", "Title")).await.unwrap());
        let lastfm = service(
            transport.clone(),
            MemoryStore::with(None),
            Some(creds()),
            None,
        );
        assert!(!lastfm.now_playing(track("Artist", "Title")).await.unwrap());
        assert!(transport.requests().is_empty());
    }

    #[tokio::test]
    async fn scrobble_is_queued_offline_persisted_and_sent_when_online() {
        let file = queue_file("offline");
        let transport = FakeTransport::new(vec![
            FakeTransport::offline(),
            FakeTransport::ok(json!({
                "scrobbles": { "@attr": { "accepted": 1, "ignored": 0 } }
            })),
        ]);
        let store = MemoryStore::with(Some(stored_session()));
        let lastfm = service(transport.clone(), store, Some(creds()), Some(file.clone()));

        let mut info = track("Artist", "Title");
        info.album = Some("Album".to_string());
        info.duration = Some(184.6);
        assert!(lastfm.enqueue_scrobble(info.clone()).unwrap());
        assert_eq!(lastfm.status().pending, 1);
        // Saved on disk, without any session key.
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("Title"));
        assert!(!saved.contains(SESSION_KEY));
        let parsed: Vec<Scrobble> = serde_json::from_str(&saved).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].info.artist, "Artist");
        assert_eq!(parsed[0].info.album.as_deref(), Some("Album"));
        assert!(parsed[0].timestamp > 0);

        // Offline: the worker tries, fails and keeps the scrobble.
        let outcome = lastfm.drain_once().await;
        assert_eq!(outcome.sent, 0);
        assert_eq!(outcome.remaining, 1);
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(
            lastfm
                .status()
                .error
                .unwrap()
                .contains("No se ha podido conectar")
        );
        assert_eq!(lastfm.status().pending, 1);

        // Online again: the same scrobble goes out with its original time.
        let outcome = lastfm.drain_once().await;
        assert_eq!(outcome.sent, 1);
        assert_eq!(outcome.remaining, 0);
        assert_eq!(lastfm.status().pending, 0);
        assert!(lastfm.status().error.is_none());
        let form = transport.form(1);
        assert_eq!(
            form.get("method").map(String::as_str),
            Some("track.scrobble")
        );
        assert_eq!(form.get("artist").map(String::as_str), Some("Artist"));
        assert_eq!(form.get("track").map(String::as_str), Some("Title"));
        assert_eq!(form.get("album").map(String::as_str), Some("Album"));
        assert_eq!(form.get("duration").map(String::as_str), Some("185"));
        assert_eq!(form.get("sk").map(String::as_str), Some(SESSION_KEY));
        assert_eq!(
            form.get("timestamp").map(String::as_str),
            Some(parsed[0].timestamp.to_string().as_str())
        );
        assert!(form.contains_key("api_sig"));
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "[]");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn queue_survives_a_restart_and_sends_in_order() {
        let file = queue_file("restart");
        let transport = FakeTransport::new(vec![]);
        let store = MemoryStore::with(Some(stored_session()));
        let first = service(
            transport.clone(),
            store.clone(),
            Some(creds()),
            Some(file.clone()),
        );
        first.enqueue_scrobble(track("Uno", "Primera")).unwrap();
        first.enqueue_scrobble(track("Dos", "Segunda")).unwrap();
        assert_eq!(first.status().pending, 2);
        drop(first);

        // A new instance reads the same file.
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({
                "scrobbles": { "@attr": { "accepted": 1, "ignored": 0 } }
            })),
            FakeTransport::ok(json!({
                "scrobbles": { "@attr": { "accepted": 1, "ignored": 0 } }
            })),
        ]);
        let second = service(transport.clone(), store, Some(creds()), Some(file.clone()));
        assert_eq!(second.status().pending, 2);
        let outcome = second.drain_once().await;
        assert_eq!(outcome.sent, 2);
        assert_eq!(second.status().pending, 0);
        assert_eq!(
            transport.form(0).get("track").map(String::as_str),
            Some("Primera")
        );
        assert_eq!(
            transport.form(1).get("track").map(String::as_str),
            Some("Segunda")
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn a_revoked_session_keeps_queued_scrobbles_and_disconnects() {
        let file = queue_file("revoked");
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({ "token": "T" })),
            FakeTransport::ok(json!({ "session": { "name": "oyente", "key": SESSION_KEY } })),
        ]);
        let store = MemoryStore::with(None);
        let lastfm = service(
            transport.clone(),
            store.clone(),
            Some(creds()),
            Some(file.clone()),
        );
        lastfm.begin_auth().await.unwrap();
        lastfm.complete_auth().await.unwrap();
        lastfm.enqueue_scrobble(track("Artist", "Title")).unwrap();

        transport.reply(FakeTransport::api_error(9, "Invalid session key"));
        let outcome = lastfm.drain_once().await;
        assert!(outcome.session_invalid);
        assert_eq!(outcome.remaining, 1);
        assert_eq!(store.value(), None);
        let status = lastfm.status();
        assert!(!status.connected);
        assert_eq!(status.pending, 1);
        assert!(status.error.unwrap().contains("Vuelve a conectar"));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn rejected_scrobbles_are_dropped_and_the_rest_go_on() {
        let file = queue_file("rejected");
        let transport = FakeTransport::new(vec![]);
        let store = MemoryStore::with(Some(stored_session()));
        let lastfm = service(transport.clone(), store, Some(creds()), Some(file.clone()));
        lastfm.enqueue_scrobble(track("Bad", "Params")).unwrap();
        lastfm.enqueue_scrobble(track("Good", "Song")).unwrap();

        transport.reply(FakeTransport::api_error(6, "Invalid parameters"));
        transport.reply(FakeTransport::ok(json!({
            "scrobbles": { "@attr": { "accepted": 1, "ignored": 0 } }
        })));
        let outcome = lastfm.drain_once().await;
        assert_eq!(outcome.rejected, 1);
        assert_eq!(outcome.sent, 1);
        assert_eq!(outcome.remaining, 0);
        assert!(outcome.rejection.is_some());
        assert!(outcome.error.is_none());
        let status = lastfm.status();
        assert_eq!(status.pending, 0);
        assert!(status.error.unwrap().contains("rechazado"));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn ignored_scrobbles_leave_the_queue_and_are_reported() {
        let transport = FakeTransport::new(vec![FakeTransport::ok(json!({
            "scrobbles": { "@attr": { "accepted": 0, "ignored": 1 } }
        }))]);
        let store = MemoryStore::with(Some(stored_session()));
        let lastfm = service(transport, store, Some(creds()), None);
        lastfm
            .enqueue_scrobble(track("Artist", "Too short?"))
            .unwrap();
        let outcome = lastfm.drain_once().await;
        assert_eq!(outcome.ignored, 1);
        assert_eq!(outcome.remaining, 0);
        assert!(lastfm.status().error.unwrap().contains("ignorado"));
    }

    #[tokio::test]
    async fn bad_responses_keep_the_queue_and_map_errors_in_spanish() {
        let file = queue_file("errors");
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(json!({})),
            Ok(HttpReply {
                status: 200,
                body: "<html>not json</html>".to_string(),
            }),
            Ok(HttpReply {
                status: 503,
                body: "unavailable".to_string(),
            }),
        ]);
        let lastfm = service(
            transport,
            MemoryStore::with(Some(stored_session())),
            Some(creds()),
            Some(file.clone()),
        );
        lastfm.enqueue_scrobble(track("Artist", "Title")).unwrap();

        // A 200 without the scrobble result is unexpected: the scrobble
        // stays queued instead of being lost.
        let outcome = lastfm.drain_once().await;
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(lastfm.status().error.unwrap().contains("inesperada"));
        assert_eq!(lastfm.status().pending, 1);

        // Non-JSON and server errors keep the scrobble queued too.
        let outcome = lastfm.drain_once().await;
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(lastfm.status().error.unwrap().contains("inesperada"));
        let outcome = lastfm.drain_once().await;
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(lastfm.status().error.unwrap().contains("HTTP 503"));
        assert_eq!(lastfm.status().pending, 1);

        // Messages for API errors.
        assert!(
            LastfmError::Api {
                code: 10,
                message: String::new()
            }
            .user_message()
            .contains("clave de API")
        );
        assert!(
            LastfmError::Api {
                code: 13,
                message: String::new()
            }
            .user_message()
            .contains("firma")
        );
        assert!(
            LastfmError::Api {
                code: 26,
                message: String::new()
            }
            .user_message()
            .contains("suspendido")
        );
        assert!(
            LastfmError::Api {
                code: 29,
                message: String::new()
            }
            .user_message()
            .contains("esperar")
        );
        assert!(
            !LastfmError::Api {
                code: 10,
                message: String::new()
            }
            .retryable()
        );
        assert!(
            LastfmError::Api {
                code: 29,
                message: String::new()
            }
            .retryable()
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn scrobbles_are_not_queued_when_disconnected_and_disconnect_clears_the_queue() {
        let file = queue_file("disconnect");
        let transport = FakeTransport::new(vec![]);
        let store = MemoryStore::with(None);
        let lastfm = service(transport, store.clone(), Some(creds()), Some(file.clone()));
        assert!(!lastfm.enqueue_scrobble(track("Artist", "Title")).unwrap());
        assert_eq!(lastfm.status().pending, 0);

        // Connected: queued; disconnecting forgets the session and the queue.
        let store = MemoryStore::with(Some(stored_session()));
        let lastfm = service(
            FakeTransport::new(vec![]),
            store.clone(),
            Some(creds()),
            Some(file.clone()),
        );
        assert!(lastfm.enqueue_scrobble(track("Artist", "Title")).unwrap());
        assert_eq!(lastfm.status().pending, 1);
        lastfm.disconnect().unwrap();
        assert_eq!(store.value(), None);
        let status = lastfm.status();
        assert!(!status.connected);
        assert_eq!(status.pending, 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "[]");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn damaged_queue_file_is_read_as_empty_and_keychain_errors_are_shown() {
        let file = queue_file("damaged");
        std::fs::write(&file, "{not json").unwrap();
        let queue = ScrobbleQueue::load(Some(file.clone()));
        assert!(queue.is_empty());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());

        let store = MemoryStore::with(None);
        *store.load_error.lock().unwrap() =
            Some("El llavero de macOS no ha dejado leer la sesión de Last.fm.".to_string());
        let lastfm = service(FakeTransport::new(vec![]), store, Some(creds()), None);
        let status = lastfm.status();
        assert!(status.configured);
        assert!(!status.connected);
        assert!(status.error.unwrap().contains("llavero"));
    }

    #[tokio::test]
    async fn track_normalization_drops_blank_and_zero_fields() {
        let info = TrackInfo {
            artist: "  Artist ".into(),
            track: " Title ".into(),
            album: Some("   ".into()),
            track_number: Some(0),
            duration: Some(0.2),
        }
        .normalized()
        .unwrap();
        assert_eq!(info.artist, "Artist");
        assert_eq!(info.track, "Title");
        assert_eq!(info.album, None);
        assert_eq!(info.track_number, None);
        assert_eq!(info.duration, None);
        assert!(track(" ", "Title").normalized().is_none());
    }
}
