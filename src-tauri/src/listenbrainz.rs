//! ListenBrainz: «Escuchando ahora», listens and the offline queue.
//!
//! The account is connected in Ajustes with the user's own ListenBrainz user
//! token (shown on <https://listenbrainz.org/settings/>). No application key
//! is needed: Cúmulo checks the token with `GET /1/validate-token` and keeps
//! it, with the account's user name, only in the system's keychain (macOS
//! Keychain, Windows Credential Manager, Secret Service through
//! `secret-tool` on Linux). It is never written to logs, settings or error
//! messages, and `Debug` hides it.
//!
//! «Escuchando ahora» goes as a `playing_now` submission when a song really
//! starts playing. A listen (half the song or 4 minutes, decided by the
//! player: `src/listenbrainz.ts`) waits in `listenbrainz-queue.json` (in the
//! app's config folder) and the background worker sends it: alone as
//! `single`, a backlog as `import` in batches, and nothing is lost while
//! the network or ListenBrainz is down.
//!
//! Cúmulo 1.4.0 had Last.fm instead, which couldn't connect (it shipped
//! without Last.fm's API key). The queue file it may have left
//! (`lastfm-queue.json`) is deleted at startup; its keychain entry, if any,
//! is left alone.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager};

/// `GET`: whether a user token is valid, and whose it is.
pub const VALIDATE_TOKEN_URL: &str = "https://api.listenbrainz.org/1/validate-token";
/// `POST`: «Escuchando ahora» and listens.
pub const SUBMIT_LISTENS_URL: &str = "https://api.listenbrainz.org/1/submit-listens";
/// The page where the user finds their token.
pub const SETTINGS_URL: &str = "https://listenbrainz.org/settings/";

/// Event sent to the window when the ListenBrainz state changes (status
/// payload).
pub const LISTENBRAINZ_CHANGED: &str = "listenbrainz-changed";

/// What the listens say played them and sent them (`media_player` and
/// `submission_client`, without the version, as ListenBrainz asks).
const CLIENT_NAME: &str = "Cúmulo";
/// The app's version (Cargo's, the same as Tauri's and package.json's).
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// ListenBrainz refuses a `listened_at` before this (Unix seconds).
pub const LISTEN_MINIMUM_TS: i64 = 1_033_430_400;
/// ListenBrainz's limit for `duration_ms` (24 days), in seconds.
const MAX_DURATION_SECONDS: f64 = 2_073_600.0;
/// Listens per `import` request: well under ListenBrainz's 1000 per request
/// (and its 10 MB per request), so one request never gets too big.
pub const MAX_BATCH: usize = 50;
const _: () = assert!(MAX_BATCH > 0 && MAX_BATCH < 1000);
/// Requests in one pass over the queue before the worker looks again.
const MAX_REQUESTS: usize = 20;
/// ListenBrainz asks clients for at most one call a second.
const REQUEST_GAP: Duration = Duration::from_secs(1);
/// A wait asked for with `X-RateLimit-Reset-In` is honoured up to this.
const MAX_RATE_WAIT_SECONDS: u64 = 15 * 60;
/// Tokens are UUIDs (36 characters); anything far longer isn't one.
const MAX_TOKEN_LEN: usize = 256;

const KEYCHAIN_SERVICE: &str = "es.dabi.o2cloud.listenbrainz";
const KEYCHAIN_ACCOUNT: &str = "token";
const QUEUE_FILE: &str = "listenbrainz-queue.json";
/// What Cúmulo 1.4.0's Last.fm left in the same folder.
const LEGACY_QUEUE_FILES: [&str; 2] = ["lastfm-queue.json", "lastfm-queue.json.tmp"];
const RETRY_AFTER: Duration = Duration::from_secs(30);
const IDLE_RECHECK: Duration = Duration::from_secs(5 * 60);

// ---------- Tracks and listens ----------

/// What ListenBrainz needs to identify a track. Sent by the player when
/// playback starts («Escuchando ahora») and when a listen is due.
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
    /// Cleaned up: ListenBrainz needs a non-blank artist and track; optional
    /// fields that are blank, zero or out of its limits are left out.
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
            .filter(|seconds| *seconds >= 1.0 && *seconds <= MAX_DURATION_SECONDS);
        Some(Self {
            artist,
            track,
            album,
            track_number,
            duration,
        })
    }
}

/// A listen waiting to be sent: the track and when its playback started
/// (Unix seconds, ListenBrainz's `listened_at`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listen {
    #[serde(flatten)]
    pub info: TrackInfo,
    pub listened_at: i64,
}

/// When a listen happened: the playback start the player says, if it is
/// one ListenBrainz takes and not in the future; otherwise now.
pub fn listen_time(given: Option<i64>, now: i64) -> i64 {
    match given {
        Some(time) if time >= LISTEN_MINIMUM_TS && time <= now + 60 => time,
        _ => now,
    }
}

/// `track_metadata` as ListenBrainz takes it. Missing data is left out, never
/// sent blank.
fn track_metadata(track: &TrackInfo) -> serde_json::Value {
    let mut additional = serde_json::Map::new();
    additional.insert("media_player".into(), CLIENT_NAME.into());
    additional.insert("media_player_version".into(), CLIENT_VERSION.into());
    additional.insert("submission_client".into(), CLIENT_NAME.into());
    additional.insert("submission_client_version".into(), CLIENT_VERSION.into());
    if let Some(number) = track.track_number {
        // A string in ListenBrainz's field table.
        additional.insert("tracknumber".into(), number.to_string().into());
    }
    if let Some(seconds) = track.duration {
        additional.insert(
            "duration_ms".into(),
            ((seconds * 1000.0).round() as u64).into(),
        );
    }
    let mut metadata = serde_json::Map::new();
    metadata.insert("artist_name".into(), track.artist.clone().into());
    metadata.insert("track_name".into(), track.track.clone().into());
    if let Some(album) = &track.album {
        metadata.insert("release_name".into(), album.clone().into());
    }
    metadata.insert("additional_info".into(), additional.into());
    metadata.into()
}

/// «Escuchando ahora»: `playing_now`, one track, no `listened_at`.
pub fn playing_now_body(track: &TrackInfo) -> serde_json::Value {
    json!({
        "listen_type": "playing_now",
        "payload": [{ "track_metadata": track_metadata(track) }],
    })
}

/// Listens to submit: `single` for one, `import` for several (a backlog).
pub fn listens_body(listens: &[Listen]) -> serde_json::Value {
    let listen_type = if listens.len() == 1 {
        "single"
    } else {
        "import"
    };
    let payload: Vec<serde_json::Value> = listens
        .iter()
        .map(|listen| {
            json!({
                "listened_at": listen.listened_at,
                "track_metadata": track_metadata(&listen.info),
            })
        })
        .collect();
    json!({ "listen_type": listen_type, "payload": payload })
}

// ---------- Account and status ----------

/// The connected account: the user name ListenBrainz gave for the token,
/// and the token that sends listens as them. Only the keychain stores it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub user_name: String,
    pub token: String,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("user_name", &self.user_name)
            .field("token", &"<oculto>")
            .finish()
    }
}

/// What Ajustes shows of ListenBrainz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListenBrainzStatus {
    pub connected: bool,
    pub username: Option<String>,
    /// Listens waiting in the offline queue.
    pub pending: usize,
    /// Last problem, to show in Ajustes; `None` when all is well.
    pub error: Option<String>,
}

/// A token as typed: trimmed, and refused (without repeating it) when it
/// can't be one.
pub fn clean_token(token: &str) -> Result<String, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("Pega tu token de usuario de ListenBrainz.".to_string());
    }
    if token.len() > MAX_TOKEN_LEN || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(
            "Eso no parece un token de ListenBrainz: cópialo tal cual de tu página de ajustes de ListenBrainz."
                .to_string(),
        );
    }
    Ok(token.to_string())
}

// ---------- Errors ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenBrainzError {
    /// No network, or the request didn't finish.
    Network(String),
    /// The token isn't valid (HTTP 401, or `valid: false`).
    InvalidToken,
    /// Too many requests (HTTP 429): the seconds to wait, if said.
    RateLimited(Option<u64>),
    /// ListenBrainz refused the listens themselves (HTTP 400), with its
    /// reason (never the token).
    Rejected(String),
    /// Server trouble or another status it shouldn't give.
    Server(u16),
    /// A reply that couldn't be understood.
    Unexpected(String),
}

impl ListenBrainzError {
    /// Worth retrying later: no network, server trouble or rate limits.
    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Self::Network(_) | Self::RateLimited(_) | Self::Server(_) | Self::Unexpected(_)
        )
    }

    /// ListenBrainz refused these listens (not the token nor the network):
    /// dropped instead of blocking the queue.
    pub fn permanent_for_item(&self) -> bool {
        matches!(self, Self::Rejected(_))
    }

    /// The token was revoked or changed: connecting again is needed.
    pub fn invalid_token(&self) -> bool {
        matches!(self, Self::InvalidToken)
    }

    /// How long ListenBrainz asked to wait (`X-RateLimit-Reset-In`).
    pub fn wait(&self) -> Option<Duration> {
        match self {
            Self::RateLimited(Some(seconds)) => Some(Duration::from_secs(
                (*seconds).clamp(1, MAX_RATE_WAIT_SECONDS),
            )),
            _ => None,
        }
    }

    /// What Ajustes says of the error (Spanish, without the token).
    pub fn user_message(&self) -> String {
        match self {
            Self::Network(_) => {
                "No se ha podido conectar con ListenBrainz. Se reintentará cuando vuelva la conexión."
                    .to_string()
            }
            Self::InvalidToken => "ListenBrainz ya no acepta el token guardado. Vuelve a conectar la cuenta con tu token de usuario."
                .to_string(),
            Self::RateLimited(_) => {
                "ListenBrainz ha pedido esperar un poco antes de enviar más escuchas; se reintentará."
                    .to_string()
            }
            Self::Rejected(reason) if reason.is_empty() => {
                "ListenBrainz ha rechazado los datos de la canción.".to_string()
            }
            Self::Rejected(reason) => {
                format!("ListenBrainz ha rechazado los datos de la canción ({reason}).")
            }
            Self::Server(status) => format!(
                "ListenBrainz ha respondido con un error (HTTP {status}). Se reintentará."
            ),
            Self::Unexpected(detail) => {
                format!("ListenBrainz ha dado una respuesta inesperada: {detail}")
            }
        }
    }

    /// What connecting says of the error: nothing is retried then.
    fn connect_message(&self) -> String {
        match self {
            Self::InvalidToken => "ListenBrainz no reconoce ese token. Cópialo otra vez de tu página de ajustes de ListenBrainz."
                .to_string(),
            Self::Network(_) => "No se ha podido conectar con ListenBrainz para comprobar el token. Revisa la conexión y vuelve a intentarlo."
                .to_string(),
            Self::RateLimited(_) => {
                "ListenBrainz ha pedido esperar un poco. Vuelve a intentarlo en unos segundos."
                    .to_string()
            }
            Self::Server(status) => format!(
                "ListenBrainz ha respondido con un error (HTTP {status}). Vuelve a intentarlo más tarde."
            ),
            other => other.user_message(),
        }
    }
}

impl std::fmt::Display for ListenBrainzError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.user_message())
    }
}

// ---------- HTTP transport ----------

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
}

/// One request to ListenBrainz's API, signed with the user's token.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    /// Sent as `Authorization: Token <token>`.
    pub token: String,
    /// JSON (for `POST`).
    pub body: Option<String>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("token", &"<oculto>")
            .field("body", &self.body)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub body: String,
    /// `X-RateLimit-Reset-In`: seconds until the rate limit window ends.
    pub reset_in: Option<u64>,
}

/// The tiny HTTP surface ListenBrainz needs: a request that returns the
/// status, body and rate limit wait, or a network error. Tests replace it
/// with a scripted fake.
pub trait HttpTransport: Send + Sync {
    fn send<'a>(&'a self, request: HttpRequest) -> BoxFuture<'a, Result<HttpReply, String>>;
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
    fn send<'a>(&'a self, request: HttpRequest) -> BoxFuture<'a, Result<HttpReply, String>> {
        Box::pin(async move {
            let mut authorization =
                reqwest::header::HeaderValue::from_str(&format!("Token {}", request.token))
                    .map_err(|_| "el token no se puede enviar".to_string())?;
            authorization.set_sensitive(true);
            let builder = match request.method {
                HttpMethod::Get => self.client.get(&request.url),
                HttpMethod::Post => self.client.post(&request.url),
            }
            .header(reqwest::header::AUTHORIZATION, authorization);
            let builder = match request.body {
                Some(body) => builder
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body),
                None => builder,
            };
            let response = builder
                .send()
                .await
                .map_err(|_| "sin conexión con ListenBrainz".to_string())?;
            let status = response.status().as_u16();
            let reset_in = response
                .headers()
                .get("X-RateLimit-Reset-In")
                .and_then(|value| value.to_str().ok())
                .and_then(|text| text.trim().parse::<u64>().ok());
            let body = response
                .text()
                .await
                .map_err(|_| "respuesta interrumpida de ListenBrainz".to_string())?;
            Ok(HttpReply {
                status,
                body,
                reset_in,
            })
        })
    }
}

// ---------- API client ----------

/// ListenBrainz's reason for a 400 (`error`), short and without the token
/// even if it were echoed.
fn rejection_reason(body: &str, token: &str) -> String {
    let reason = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| error.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let reason = if token.is_empty() {
        reason
    } else {
        reason.replace(token, "<oculto>")
    };
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.chars().count() > 200 {
        format!("{}…", reason.chars().take(200).collect::<String>())
    } else {
        reason
    }
}

/// A `submit-listens` reply: 200 with `{"status": "ok"}` is the only
/// success (a 200 that says nothing, as a captive portal's page, keeps the
/// listens queued).
fn parse_submit_reply(reply: HttpReply, token: &str) -> Result<(), ListenBrainzError> {
    match reply.status {
        200..=299 => {
            let value = serde_json::from_str::<serde_json::Value>(&reply.body)
                .map_err(|_| ListenBrainzError::Unexpected("la respuesta no es JSON".into()))?;
            if value.get("status").and_then(|status| status.as_str()) == Some("ok") {
                Ok(())
            } else {
                Err(ListenBrainzError::Unexpected(
                    "no confirma que se haya recibido".into(),
                ))
            }
        }
        400 => Err(ListenBrainzError::Rejected(rejection_reason(
            &reply.body,
            token,
        ))),
        401 => Err(ListenBrainzError::InvalidToken),
        429 => Err(ListenBrainzError::RateLimited(reply.reset_in)),
        status => Err(ListenBrainzError::Server(status)),
    }
}

/// A `validate-token` reply: the token's user name, or why not.
fn parse_validate_reply(reply: HttpReply) -> Result<String, ListenBrainzError> {
    match reply.status {
        200..=299 => {
            let value = serde_json::from_str::<serde_json::Value>(&reply.body)
                .map_err(|_| ListenBrainzError::Unexpected("la respuesta no es JSON".into()))?;
            match value.get("valid").and_then(|valid| valid.as_bool()) {
                Some(true) => value
                    .get("user_name")
                    .and_then(|name| name.as_str())
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
                    .ok_or_else(|| {
                        ListenBrainzError::Unexpected("no dice de qué usuario es el token".into())
                    }),
                Some(false) => Err(ListenBrainzError::InvalidToken),
                None => Err(ListenBrainzError::Unexpected(
                    "no dice si el token es válido".into(),
                )),
            }
        }
        400 | 401 => Err(ListenBrainzError::InvalidToken),
        429 => Err(ListenBrainzError::RateLimited(reply.reset_in)),
        status => Err(ListenBrainzError::Server(status)),
    }
}

/// ListenBrainz's API calls, over an injectable transport.
pub struct ListenBrainzClient<'a> {
    transport: &'a dyn HttpTransport,
}

impl<'a> ListenBrainzClient<'a> {
    pub fn new(transport: &'a dyn HttpTransport) -> Self {
        Self { transport }
    }

    async fn send(&self, request: HttpRequest) -> Result<HttpReply, ListenBrainzError> {
        self.transport
            .send(request)
            .await
            .map_err(ListenBrainzError::Network)
    }

    async fn post(&self, token: &str, body: serde_json::Value) -> Result<(), ListenBrainzError> {
        let reply = self
            .send(HttpRequest {
                method: HttpMethod::Post,
                url: SUBMIT_LISTENS_URL.to_string(),
                token: token.to_string(),
                body: Some(body.to_string()),
            })
            .await?;
        parse_submit_reply(reply, token)
    }

    /// The user name the token belongs to.
    pub async fn validate_token(&self, token: &str) -> Result<String, ListenBrainzError> {
        let reply = self
            .send(HttpRequest {
                method: HttpMethod::Get,
                url: VALIDATE_TOKEN_URL.to_string(),
                token: token.to_string(),
                body: None,
            })
            .await?;
        parse_validate_reply(reply)
    }

    pub async fn playing_now(
        &self,
        token: &str,
        track: &TrackInfo,
    ) -> Result<(), ListenBrainzError> {
        self.post(token, playing_now_body(track)).await
    }

    pub async fn submit(&self, token: &str, listens: &[Listen]) -> Result<(), ListenBrainzError> {
        self.post(token, listens_body(listens)).await
    }
}

// ---------- Offline queue ----------

/// Listens waiting to be sent, newest last, saved to disk after every
/// change so they survive closing the app without a network.
pub struct ListenQueue {
    file: Option<PathBuf>,
    items: Mutex<Vec<Listen>>,
}

impl ListenQueue {
    /// Reads the queue at `file` (missing, empty or damaged: no listens).
    pub fn load(file: Option<PathBuf>) -> Self {
        let items = file
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|raw| serde_json::from_slice::<Vec<Listen>>(&raw).ok())
            .unwrap_or_default();
        Self {
            file,
            items: Mutex::new(items),
        }
    }

    fn save(&self, items: &[Listen]) -> Result<(), String> {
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

    fn lock_items(&self) -> std::sync::MutexGuard<'_, Vec<Listen>> {
        self.items.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn push(&self, listen: Listen) -> Result<(), String> {
        let mut items = self.lock_items();
        items.push(listen);
        self.save(&items)
    }

    /// The oldest `count` listens, still queued.
    pub fn peek(&self, count: usize) -> Vec<Listen> {
        self.lock_items().iter().take(count).cloned().collect()
    }

    /// Takes `sent` off the front, if it is still there (a disconnect in
    /// between may have emptied the queue).
    pub fn remove_front(&self, sent: &[Listen]) {
        let mut items = self.lock_items();
        if !sent.is_empty() && items.starts_with(sent) {
            items.drain(..sent.len());
            let _ = self.save(&items);
        }
    }

    pub fn len(&self) -> usize {
        self.lock_items().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) -> Result<(), String> {
        let mut items = self.lock_items();
        items.clear();
        self.save(&items)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DrainOutcome {
    /// Listens ListenBrainz accepted.
    pub sent: usize,
    /// Listens it refused for their data (removed from the queue).
    pub rejected: usize,
    /// Listens still waiting.
    pub remaining: usize,
    /// The error that stopped the drain (its listens stay queued).
    pub error: Option<ListenBrainzError>,
    /// Last refusal of a listen for its data, if any.
    pub rejection: Option<ListenBrainzError>,
    /// The token was revoked or changed.
    pub token_invalid: bool,
}

/// Sends queued listens oldest first, in batches of up to `MAX_BATCH`, at
/// most `max_requests` requests `gap` apart. Stops at the first error that
/// affects the whole account or the network, keeping those listens and the
/// rest. A batch refused for its data (400) is sent again one listen at a
/// time, so only the listens ListenBrainz refuses on their own are dropped.
pub async fn drain_queue(
    client: &ListenBrainzClient<'_>,
    queue: &ListenQueue,
    token: &str,
    max_requests: usize,
    gap: Duration,
) -> DrainOutcome {
    let mut outcome = DrainOutcome::default();
    // Listens still to be sent alone after a refused batch.
    let mut alone = 0usize;
    for request in 0..max_requests {
        let batch = queue.peek(if alone > 0 { 1 } else { MAX_BATCH });
        if batch.is_empty() {
            break;
        }
        if request > 0 && !gap.is_zero() {
            tokio::time::sleep(gap).await;
        }
        match client.submit(token, &batch).await {
            Ok(()) => {
                queue.remove_front(&batch);
                outcome.sent += batch.len();
                alone = alone.saturating_sub(1);
            }
            Err(error) if error.permanent_for_item() && batch.len() > 1 => {
                alone = batch.len();
            }
            Err(error) if error.permanent_for_item() => {
                queue.remove_front(&batch);
                outcome.rejected += 1;
                outcome.rejection = Some(error);
                alone = alone.saturating_sub(1);
            }
            Err(error) => {
                outcome.token_invalid = error.invalid_token();
                outcome.error = Some(error);
                break;
            }
        }
    }
    outcome.remaining = queue.len();
    outcome
}

// ---------- Secret store (system keychain) ----------

/// Where the ListenBrainz account is kept. Production uses the OS
/// keychain; tests use an in-memory fake.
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
            "El llavero de macOS no ha dejado {action} el token de ListenBrainz (código {code}). \
             Desbloquea el llavero o vuelve a intentarlo."
        )
    }

    pub fn load() -> Result<Option<String>, String> {
        match get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT) {
            Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| {
                "El token de ListenBrainz del llavero no es texto válido.".to_string()
            }),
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
                "El Administrador de credenciales de Windows no ha dejado leer el token de ListenBrainz (error {code})."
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
                    "El token de ListenBrainz guardado en Windows no es texto válido.".to_string()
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
                "El Administrador de credenciales de Windows no ha dejado guardar el token de ListenBrainz (error {code})."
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
                "El Administrador de credenciales de Windows no ha dejado borrar el token de ListenBrainz (error {code})."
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
                    "No se ha podido usar secret-tool para leer el token de ListenBrainz ({error}). {HINT}"
                )
            })?;
        if output.status.success() {
            let text = String::from_utf8(output.stdout).map_err(|_| {
                "El token de ListenBrainz del llavero no es texto válido.".to_string()
            })?;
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
                "El llavero de Linux no ha dejado leer el token de ListenBrainz. {HINT}"
            ))
        }
    }

    pub fn save(secret: &str) -> Result<(), String> {
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=Cúmulo: token de ListenBrainz",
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
                    "No se ha podido usar secret-tool para guardar el token de ListenBrainz ({error}). {HINT}"
                )
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(secret.as_bytes())
                .map_err(|_| "No se ha podido enviar el token al llavero de Linux.".to_string())?;
        }
        let status = child.wait().map_err(|error| {
            format!(
                "El llavero de Linux no ha terminado de guardar el token de ListenBrainz ({error})."
            )
        })?;
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "El llavero de Linux no ha dejado guardar el token de ListenBrainz. {HINT}"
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
                    "No se ha podido usar secret-tool para borrar el token de ListenBrainz ({error}). {HINT}"
                )
            })?;
        if output.status.success() || (output.status.code() == Some(1) && output.stderr.is_empty())
        {
            Ok(())
        } else {
            Err(format!(
                "El llavero de Linux no ha dejado borrar el token de ListenBrainz. {HINT}"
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

enum AccountSlot {
    Unloaded,
    Loaded(Option<Account>),
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// Deletes the queue file Cúmulo 1.4.0's Last.fm may have left in `dir`.
fn remove_legacy_queue(dir: &Path) {
    for name in LEGACY_QUEUE_FILES {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

/// ListenBrainz state shared by the commands, the player's background work
/// and the queue worker.
pub struct ListenBrainz {
    queue: ListenQueue,
    store: Arc<dyn SecretStore>,
    transport: Arc<dyn HttpTransport>,
    account: Mutex<AccountSlot>,
    last_error: Mutex<Option<String>>,
    /// The pause between two requests of one pass (none in tests).
    request_gap: Duration,
    wake: tokio::sync::Notify,
    app: Option<AppHandle>,
}

impl ListenBrainz {
    /// The running app's ListenBrainz service: queue in
    /// `<app config>/listenbrainz-queue.json`, account in the OS keychain.
    pub fn new(app: &AppHandle) -> Arc<Self> {
        let config_dir = app.path().app_config_dir().ok();
        if let Some(dir) = &config_dir {
            remove_legacy_queue(dir);
        }
        Arc::new(Self {
            queue: ListenQueue::load(config_dir.map(|dir| dir.join(QUEUE_FILE))),
            store: Arc::new(KeychainStore),
            transport: Arc::new(ReqwestTransport::new()),
            account: Mutex::new(AccountSlot::Unloaded),
            last_error: Mutex::new(None),
            request_gap: REQUEST_GAP,
            wake: tokio::sync::Notify::new(),
            app: Some(app.clone()),
        })
    }

    fn client(&self) -> ListenBrainzClient<'_> {
        ListenBrainzClient::new(self.transport.as_ref())
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, AccountSlot> {
        self.account
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn load_account(&self) -> Result<Option<Account>, String> {
        let mut slot = self.slot();
        if let AccountSlot::Loaded(account) = &*slot {
            return Ok(account.clone());
        }
        match self.store.load()? {
            None => {
                *slot = AccountSlot::Loaded(None);
                Ok(None)
            }
            Some(raw) => match serde_json::from_str::<Account>(&raw) {
                Ok(account)
                    if !account.token.trim().is_empty() && !account.user_name.trim().is_empty() =>
                {
                    *slot = AccountSlot::Loaded(Some(account.clone()));
                    Ok(Some(account))
                }
                _ => Err(
                    "El token de ListenBrainz guardado en el llavero está dañado. \
                     Desconecta y vuelve a conectar la cuenta."
                        .to_string(),
                ),
            },
        }
    }

    fn current_account(&self) -> Option<Account> {
        self.load_account().ok().flatten()
    }

    fn save_account(&self, account: &Account) -> Result<(), String> {
        let raw = serde_json::to_string(account).map_err(|error| error.to_string())?;
        self.store.save(&raw)?;
        *self.slot() = AccountSlot::Loaded(Some(account.clone()));
        Ok(())
    }

    /// ListenBrainz no longer takes the token: it is forgotten (the
    /// keychain entry too) and Ajustes asks to connect again. Queued
    /// listens stay, for when it is.
    fn invalidate_account(&self, error: &ListenBrainzError) {
        let _ = self.store.delete();
        *self.slot() = AccountSlot::Loaded(None);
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
            let _ = app.emit(LISTENBRAINZ_CHANGED, self.status());
        }
    }

    pub fn status(&self) -> ListenBrainzStatus {
        let (account, keychain_error) = match self.load_account() {
            Ok(account) => (account, None),
            Err(error) => (None, Some(error)),
        };
        let error = keychain_error.or_else(|| {
            self.last_error
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        });
        ListenBrainzStatus {
            connected: account.is_some(),
            username: account.map(|account| account.user_name),
            pending: self.queue.len(),
            error,
        }
    }

    /// Connects with the user's token: ListenBrainz must say it is valid,
    /// and whose; then it goes to the keychain and the worker sends what
    /// was waiting. Errors never repeat the token.
    pub async fn connect(&self, token: &str) -> Result<ListenBrainzStatus, String> {
        let token = clean_token(token)?;
        let user_name = self
            .client()
            .validate_token(&token)
            .await
            .map_err(|error| error.connect_message())?;
        self.save_account(&Account { user_name, token })?;
        self.set_last_error(None);
        self.wake.notify_one();
        self.notify_changed();
        Ok(self.status())
    }

    /// Disconnects ListenBrainz: forgets the token in the keychain and
    /// discards the listens still waiting (they were for that account).
    pub fn disconnect(&self) -> Result<(), String> {
        self.store.delete()?;
        *self.slot() = AccountSlot::Loaded(None);
        self.queue.clear()?;
        self.set_last_error(None);
        self.notify_changed();
        Ok(())
    }

    /// «Escuchando ahora». Best effort: without an account or network it
    /// says nothing and playback goes on.
    pub async fn now_playing(&self, track: TrackInfo) -> Result<bool, String> {
        let Some(track) = track.normalized() else {
            return Ok(false);
        };
        let Some(account) = self.current_account() else {
            return Ok(false);
        };
        let changed = match self.client().playing_now(&account.token, &track).await {
            Ok(()) => self.set_last_error(None),
            Err(error) if error.invalid_token() => {
                self.invalidate_account(&error);
                true
            }
            Err(error) => self.set_last_error(Some(error.user_message())),
        };
        if changed {
            self.notify_changed();
        }
        Ok(true)
    }

    /// Adds a due listen to the offline queue (with when its playback
    /// started, `listened_at`, or now) and wakes the worker to send it.
    /// Nothing is queued without a connected account.
    pub fn enqueue_listen(
        &self,
        track: TrackInfo,
        listened_at: Option<i64>,
    ) -> Result<bool, String> {
        let Some(info) = track.normalized() else {
            return Ok(false);
        };
        if self.current_account().is_none() {
            return Ok(false);
        }
        let listen = Listen {
            info,
            listened_at: listen_time(listened_at, unix_now()),
        };
        self.queue.push(listen)?;
        self.wake.notify_one();
        self.notify_changed();
        Ok(true)
    }

    pub fn request_flush(&self) {
        self.wake.notify_one();
    }

    /// One pass over the queue: sends what it can, keeps what failed on
    /// the network or the token, drops what ListenBrainz refuses.
    async fn drain_once(&self) -> DrainOutcome {
        let account = match self.load_account() {
            Ok(Some(account)) => account,
            Ok(None) => return DrainOutcome::default(),
            Err(error) => {
                if self.set_last_error(Some(error)) {
                    self.notify_changed();
                }
                return DrainOutcome::default();
            }
        };
        let client = self.client();
        let outcome = drain_queue(
            &client,
            &self.queue,
            &account.token,
            MAX_REQUESTS,
            self.request_gap,
        )
        .await;
        if outcome.token_invalid
            && let Some(error) = &outcome.error
        {
            self.invalidate_account(error);
        }
        let handled = outcome.sent + outcome.rejected;
        let message = if let Some(error) = &outcome.error {
            Some(error.user_message())
        } else if let Some(rejection) = &outcome.rejection {
            let reason = match rejection {
                ListenBrainzError::Rejected(reason) if !reason.is_empty() => {
                    format!(" ({reason})")
                }
                _ => String::new(),
            };
            Some(if outcome.rejected == 1 {
                format!(
                    "ListenBrainz ha rechazado 1 escucha por sus datos{reason}: se ha descartado."
                )
            } else {
                format!(
                    "ListenBrainz ha rechazado {} escuchas por sus datos{reason}: se han descartado.",
                    outcome.rejected
                )
            })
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
        if self.queue.is_empty() || !matches!(self.load_account(), Ok(Some(_))) {
            return IDLE_RECHECK;
        }
        let outcome = self.drain_once().await;
        if outcome.remaining == 0 {
            return IDLE_RECHECK;
        }
        match &outcome.error {
            // A rate limit waits as ListenBrainz says; the network or the
            // server, a while; a token no longer valid, for the user to
            // connect again (connecting wakes the worker).
            Some(error) => error.wait().unwrap_or(if error.retryable() {
                RETRY_AFTER
            } else {
                IDLE_RECHECK
            }),
            // More than one pass holds: the next one after the usual gap.
            None => REQUEST_GAP,
        }
    }
}

/// Sends the queued listens in the background. Wakes on new listens, on
/// connecting and on the window's `online` event; retries periodically when
/// the network or ListenBrainz is down.
pub async fn run_worker(app: AppHandle) {
    let listenbrainz = app
        .state::<crate::commands::AppState>()
        .listenbrainz
        .clone();
    loop {
        let woken = listenbrainz.wake.notified();
        tokio::pin!(woken);
        woken.as_mut().enable();
        let wait = listenbrainz.tick().await;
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
        format!("No se ha podido abrir el navegador con la página de ListenBrainz: {error}")
    })
}

// ---------- Tauri commands ----------

#[tauri::command]
pub fn listenbrainz_status(
    state: tauri::State<'_, crate::commands::AppState>,
) -> ListenBrainzStatus {
    state.listenbrainz.status()
}

/// Checks the user token with ListenBrainz and, if it is valid, keeps it
/// in the keychain. Returns the new status (with the user name).
#[tauri::command]
pub async fn listenbrainz_connect(
    state: tauri::State<'_, crate::commands::AppState>,
    token: String,
) -> Result<ListenBrainzStatus, String> {
    state.listenbrainz.connect(&token).await
}

#[tauri::command]
pub fn listenbrainz_disconnect(
    state: tauri::State<'_, crate::commands::AppState>,
) -> Result<ListenBrainzStatus, String> {
    state.listenbrainz.disconnect()?;
    Ok(state.listenbrainz.status())
}

/// «Escuchando ahora», sent in the background without holding playback.
#[tauri::command]
pub async fn listenbrainz_now_playing(
    state: tauri::State<'_, crate::commands::AppState>,
    track: TrackInfo,
) -> Result<(), String> {
    let listenbrainz = state.listenbrainz.clone();
    tauri::async_runtime::spawn(async move {
        let _ = listenbrainz.now_playing(track).await;
    });
    Ok(())
}

/// Queues a listen (the player calls it when it is due, with when its
/// playback started) and wakes the worker to send it in the background.
#[tauri::command]
pub fn listenbrainz_listen(
    state: tauri::State<'_, crate::commands::AppState>,
    track: TrackInfo,
    listened_at: Option<i64>,
) -> Result<bool, String> {
    state.listenbrainz.enqueue_listen(track, listened_at)
}

/// Wakes the worker now (the window's `online` event).
#[tauri::command]
pub fn listenbrainz_flush(state: tauri::State<'_, crate::commands::AppState>) {
    state.listenbrainz.request_flush();
}

/// Opens the ListenBrainz page where the user finds their token.
#[tauri::command]
pub fn listenbrainz_open_settings() -> Result<(), String> {
    open_in_browser(SETTINGS_URL)
}

// ---------- Tests ----------

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use serde_json::Value;

    use super::*;

    /// A stand-in token: tests never use a real one.
    const TOKEN: &str = "00000000-1111-2222-3333-444444444444";
    const USER: &str = "oyente";

    fn account() -> Account {
        Account {
            user_name: USER.to_string(),
            token: TOKEN.to_string(),
        }
    }

    fn stored_account() -> String {
        serde_json::to_string(&account()).unwrap()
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
        requests: Mutex<Vec<HttpRequest>>,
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

        fn status(status: u16, body: Value) -> Result<HttpReply, String> {
            Ok(HttpReply {
                status,
                body: body.to_string(),
                reset_in: None,
            })
        }

        fn ok() -> Result<HttpReply, String> {
            Self::status(200, json!({ "status": "ok" }))
        }

        fn valid(user: &str) -> Result<HttpReply, String> {
            Self::status(
                200,
                json!({ "code": 200, "message": "Token valid.", "valid": true, "user_name": user }),
            )
        }

        fn bad_request(reason: &str) -> Result<HttpReply, String> {
            Self::status(400, json!({ "code": 400, "error": reason }))
        }

        fn unauthorized() -> Result<HttpReply, String> {
            Self::status(
                401,
                json!({ "code": 401, "error": "Invalid authorization token." }),
            )
        }

        fn offline() -> Result<HttpReply, String> {
            Err("sin red".to_string())
        }

        fn requests(&self) -> Vec<HttpRequest> {
            self.requests.lock().unwrap().clone()
        }

        fn body(&self, index: usize) -> Value {
            let request = self.requests.lock().unwrap()[index].clone();
            serde_json::from_str(request.body.as_deref().unwrap()).unwrap()
        }
    }

    impl HttpTransport for FakeTransport {
        fn send<'a>(&'a self, request: HttpRequest) -> BoxFuture<'a, Result<HttpReply, String>> {
            self.requests.lock().unwrap().push(request);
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

    fn service_with(
        transport: Arc<FakeTransport>,
        store: Arc<dyn SecretStore>,
        queue_file: Option<PathBuf>,
    ) -> Arc<ListenBrainz> {
        Arc::new(ListenBrainz {
            queue: ListenQueue::load(queue_file),
            store,
            transport,
            account: Mutex::new(AccountSlot::Unloaded),
            last_error: Mutex::new(None),
            request_gap: Duration::ZERO,
            wake: tokio::sync::Notify::new(),
            app: None,
        })
    }

    fn service(
        transport: Arc<FakeTransport>,
        store: Arc<MemoryStore>,
        queue_file: Option<PathBuf>,
    ) -> Arc<ListenBrainz> {
        service_with(transport, store, queue_file)
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cumulo-listenbrainz-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn queue_file(name: &str) -> PathBuf {
        temp_dir(name).join(QUEUE_FILE)
    }

    // ----- Payloads -----

    #[test]
    fn playing_now_has_one_track_without_listened_at() {
        let info = TrackInfo {
            artist: " Artist ".to_string(),
            track: " Title ".to_string(),
            album: Some(" Album ".to_string()),
            track_number: Some(3),
            duration: Some(215.4),
        }
        .normalized()
        .unwrap();
        let body = playing_now_body(&info);
        assert_eq!(body["listen_type"], "playing_now");
        let payload = body["payload"].as_array().unwrap();
        assert_eq!(payload.len(), 1);
        assert!(payload[0].get("listened_at").is_none());
        let metadata = &payload[0]["track_metadata"];
        assert_eq!(metadata["artist_name"], "Artist");
        assert_eq!(metadata["track_name"], "Title");
        assert_eq!(metadata["release_name"], "Album");
        let additional = &metadata["additional_info"];
        assert_eq!(additional["tracknumber"], "3");
        assert_eq!(additional["duration_ms"], 215_000);
        assert!(additional.get("duration").is_none());
        assert_eq!(additional["media_player"], "Cúmulo");
        assert_eq!(additional["submission_client"], "Cúmulo");
        assert_eq!(
            additional["media_player_version"],
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(
            additional["submission_client_version"],
            env!("CARGO_PKG_VERSION")
        );
    }

    #[test]
    fn missing_data_is_left_out_not_sent_blank() {
        let body = playing_now_body(&track("Artist", "Title"));
        let metadata = &body["payload"][0]["track_metadata"];
        assert!(metadata.get("release_name").is_none());
        let additional = metadata["additional_info"].as_object().unwrap();
        assert!(!additional.contains_key("tracknumber"));
        assert!(!additional.contains_key("duration_ms"));
    }

    #[test]
    fn one_listen_is_single_and_several_are_import() {
        let one = vec![Listen {
            info: track("Artist", "Title"),
            listened_at: 1_700_000_000,
        }];
        let body = listens_body(&one);
        assert_eq!(body["listen_type"], "single");
        assert_eq!(body["payload"].as_array().unwrap().len(), 1);
        assert_eq!(body["payload"][0]["listened_at"], 1_700_000_000);
        assert_eq!(body["payload"][0]["track_metadata"]["track_name"], "Title");

        let several = vec![
            Listen {
                info: track("Uno", "Primera"),
                listened_at: 1_700_000_000,
            },
            Listen {
                info: track("Dos", "Segunda"),
                listened_at: 1_700_000_300,
            },
        ];
        let body = listens_body(&several);
        assert_eq!(body["listen_type"], "import");
        let payload = body["payload"].as_array().unwrap();
        assert_eq!(payload.len(), 2);
        assert_eq!(payload[0]["track_metadata"]["artist_name"], "Uno");
        assert_eq!(payload[1]["listened_at"], 1_700_000_300);
    }

    #[test]
    fn track_normalization_drops_blank_zero_and_out_of_range_fields() {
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
        assert!(track("Artist", "  ").normalized().is_none());
        // Longer than ListenBrainz's 24 days: the duration is left out.
        let mut long = track("Artist", "Title");
        long.duration = Some(MAX_DURATION_SECONDS + 1.0);
        assert_eq!(long.normalized().unwrap().duration, None);
        let mut nan = track("Artist", "Title");
        nan.duration = Some(f64::NAN);
        assert_eq!(nan.normalized().unwrap().duration, None);
    }

    #[test]
    fn listen_time_is_the_playback_start_when_it_is_plausible() {
        let now = 1_800_000_000;
        assert_eq!(listen_time(Some(now - 200), now), now - 200);
        assert_eq!(listen_time(None, now), now);
        // Before ListenBrainz's minimum, or in the future: now.
        assert_eq!(listen_time(Some(5), now), now);
        assert_eq!(listen_time(Some(LISTEN_MINIMUM_TS - 1), now), now);
        assert_eq!(listen_time(Some(now + 3600), now), now);
    }

    // ----- Tokens -----

    #[test]
    fn tokens_are_trimmed_and_odd_ones_refused_without_repeating_them() {
        assert_eq!(clean_token(&format!("  {TOKEN}\n")).unwrap(), TOKEN);
        assert!(clean_token("   ").unwrap_err().contains("Pega"));
        let spaced = "abc def";
        let error = clean_token(spaced).unwrap_err();
        assert!(!error.contains(spaced));
        assert!(clean_token(&"a".repeat(MAX_TOKEN_LEN + 1)).is_err());
        assert!(clean_token("ñandú").is_err());
    }

    #[test]
    fn the_token_is_hidden_from_debug_output() {
        let request = HttpRequest {
            method: HttpMethod::Get,
            url: VALIDATE_TOKEN_URL.to_string(),
            token: TOKEN.to_string(),
            body: None,
        };
        let text = format!("{:?} {:?}", account(), request);
        assert!(!text.contains(TOKEN), "{text}");
        assert!(text.contains("<oculto>"));
        assert!(text.contains(USER));
    }

    #[test]
    fn a_rejection_reason_never_carries_the_token() {
        let reply = HttpReply {
            status: 400,
            body: json!({ "code": 400, "error": format!("bad listen for token {TOKEN}") })
                .to_string(),
            reset_in: None,
        };
        let error = parse_submit_reply(reply, TOKEN).unwrap_err();
        assert!(error.permanent_for_item());
        let message = error.user_message();
        assert!(!message.contains(TOKEN), "{message}");
        assert!(!format!("{error:?}").contains(TOKEN));
        assert!(message.contains("<oculto>"));
        // Long reasons are cut.
        let reply = HttpReply {
            status: 400,
            body: json!({ "error": "x".repeat(1000) }).to_string(),
            reset_in: None,
        };
        let ListenBrainzError::Rejected(reason) = parse_submit_reply(reply, TOKEN).unwrap_err()
        else {
            panic!("not a rejection");
        };
        assert!(reason.chars().count() <= 201);
    }

    // ----- Connecting -----

    #[tokio::test]
    async fn connect_validates_the_token_and_keeps_it_only_in_the_keychain() {
        let file = queue_file("connect");
        let transport = FakeTransport::new(vec![FakeTransport::valid(USER)]);
        let store = MemoryStore::with(None);
        let listenbrainz = service(transport.clone(), store.clone(), Some(file.clone()));

        let status = listenbrainz.connect(&format!(" {TOKEN} ")).await.unwrap();
        assert!(status.connected);
        assert_eq!(status.username.as_deref(), Some(USER));
        assert_eq!(status.error, None);

        let requests = transport.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, HttpMethod::Get);
        assert_eq!(requests[0].url, VALIDATE_TOKEN_URL);
        assert_eq!(requests[0].token, TOKEN);
        assert_eq!(requests[0].body, None);

        // The keychain has the token and the user name, as JSON.
        let saved: Account = serde_json::from_str(&store.value().unwrap()).unwrap();
        assert_eq!(saved, account());
        // The status never carries it.
        assert!(!serde_json::to_string(&status).unwrap().contains(TOKEN));
        // Nor does the queue file, once a listen is queued.
        assert!(
            listenbrainz
                .enqueue_listen(track("Artist", "Title"), None)
                .unwrap()
        );
        assert!(!std::fs::read_to_string(&file).unwrap().contains(TOKEN));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn an_invalid_token_is_not_kept_and_errors_do_not_repeat_it() {
        for reply in [
            FakeTransport::status(
                200,
                json!({ "code": 200, "message": "Token invalid.", "valid": false }),
            ),
            FakeTransport::unauthorized(),
        ] {
            let transport = FakeTransport::new(vec![reply]);
            let store = MemoryStore::with(None);
            let listenbrainz = service(transport, store.clone(), None);
            let error = listenbrainz.connect(TOKEN).await.unwrap_err();
            assert!(error.contains("no reconoce ese token"), "{error}");
            assert!(!error.contains(TOKEN));
            assert_eq!(store.value(), None);
            assert!(!listenbrainz.status().connected);
        }
    }

    #[tokio::test]
    async fn connect_explains_network_and_server_trouble() {
        let transport = FakeTransport::new(vec![
            FakeTransport::offline(),
            FakeTransport::status(503, json!({})),
            Ok(HttpReply {
                status: 429,
                body: String::new(),
                reset_in: Some(10),
            }),
            FakeTransport::status(200, json!({ "valid": true })),
        ]);
        let listenbrainz = service(transport.clone(), MemoryStore::with(None), None);
        let error = listenbrainz.connect(TOKEN).await.unwrap_err();
        assert!(error.contains("Revisa la conexión"), "{error}");
        let error = listenbrainz.connect(TOKEN).await.unwrap_err();
        assert!(error.contains("HTTP 503"), "{error}");
        let error = listenbrainz.connect(TOKEN).await.unwrap_err();
        assert!(error.contains("esperar"), "{error}");
        // Valid but without a user name: not taken.
        let error = listenbrainz.connect(TOKEN).await.unwrap_err();
        assert!(error.contains("inesperada"), "{error}");
        assert!(!listenbrainz.status().connected);

        // A blank token never leaves the app.
        let before = transport.requests().len();
        assert!(listenbrainz.connect("  ").await.is_err());
        assert_eq!(transport.requests().len(), before);
    }

    #[tokio::test]
    async fn connect_fails_cleanly_when_the_keychain_refuses_to_save() {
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
        let transport = FakeTransport::new(vec![FakeTransport::valid(USER)]);
        let listenbrainz = service_with(transport, Arc::new(RefusingStore), None);
        let error = listenbrainz.connect(TOKEN).await.unwrap_err();
        assert!(error.contains("llavero"), "{error}");
        assert!(!error.contains(TOKEN));
        assert!(!listenbrainz.status().connected);
    }

    // ----- Now playing and listens -----

    #[tokio::test]
    async fn now_playing_posts_playing_now_with_the_token_and_skips_unusable_tracks() {
        let transport = FakeTransport::new(vec![FakeTransport::ok()]);
        let store = MemoryStore::with(Some(stored_account()));
        let listenbrainz = service(transport.clone(), store, None);
        let mut info = track(" Artist ", " Title ");
        info.duration = Some(184.6);
        assert!(listenbrainz.now_playing(info).await.unwrap());
        let request = &transport.requests()[0];
        assert_eq!(request.method, HttpMethod::Post);
        assert_eq!(request.url, SUBMIT_LISTENS_URL);
        assert_eq!(request.token, TOKEN);
        let body = transport.body(0);
        assert_eq!(body["listen_type"], "playing_now");
        assert!(body["payload"][0].get("listened_at").is_none());
        assert_eq!(
            body["payload"][0]["track_metadata"]["artist_name"],
            "Artist"
        );
        assert_eq!(
            body["payload"][0]["track_metadata"]["additional_info"]["duration_ms"],
            185_000
        );

        // No artist or blank title: nothing is sent.
        assert!(
            !listenbrainz
                .now_playing(track("  ", "Title"))
                .await
                .unwrap()
        );
        assert!(!listenbrainz.now_playing(track("Artist", "")).await.unwrap());
        assert_eq!(transport.requests().len(), 1);

        // A token no longer valid is forgotten and Ajustes is told.
        transport.reply(FakeTransport::unauthorized());
        assert!(
            listenbrainz
                .now_playing(track("Artist", "Title"))
                .await
                .unwrap()
        );
        let status = listenbrainz.status();
        assert!(!status.connected);
        assert!(status.error.unwrap().contains("Vuelve a conectar"));
        // Without an account nothing else is sent.
        assert!(
            !listenbrainz
                .now_playing(track("Artist", "Title"))
                .await
                .unwrap()
        );
        assert_eq!(transport.requests().len(), 2);
    }

    #[tokio::test]
    async fn listen_is_queued_offline_persisted_and_sent_when_online() {
        let file = queue_file("offline");
        let transport = FakeTransport::new(vec![FakeTransport::offline(), FakeTransport::ok()]);
        let store = MemoryStore::with(Some(stored_account()));
        let listenbrainz = service(transport.clone(), store, Some(file.clone()));

        let mut info = track("Artist", "Title");
        info.album = Some("Album".to_string());
        info.duration = Some(184.6);
        let started = unix_now() - 120;
        assert!(listenbrainz.enqueue_listen(info, Some(started)).unwrap());
        assert_eq!(listenbrainz.status().pending, 1);
        // Saved on disk, without the token.
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("Title"));
        assert!(!saved.contains(TOKEN));
        let parsed: Vec<Listen> = serde_json::from_str(&saved).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].info.album.as_deref(), Some("Album"));
        assert_eq!(parsed[0].listened_at, started);

        // Offline: the worker tries, fails and keeps the listen.
        let outcome = listenbrainz.drain_once().await;
        assert_eq!(outcome.sent, 0);
        assert_eq!(outcome.remaining, 1);
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(
            listenbrainz
                .status()
                .error
                .unwrap()
                .contains("No se ha podido conectar")
        );
        assert_eq!(listenbrainz.status().pending, 1);

        // Online again: the same listen goes out with its original time.
        let outcome = listenbrainz.drain_once().await;
        assert_eq!(outcome.sent, 1);
        assert_eq!(outcome.remaining, 0);
        let status = listenbrainz.status();
        assert_eq!(status.pending, 0);
        assert!(status.error.is_none());
        let body = transport.body(1);
        assert_eq!(body["listen_type"], "single");
        assert_eq!(body["payload"][0]["listened_at"], started);
        assert_eq!(
            body["payload"][0]["track_metadata"]["release_name"],
            "Album"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "[]");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn queue_survives_a_restart_and_a_backlog_goes_as_import_in_order() {
        let file = queue_file("restart");
        let store = MemoryStore::with(Some(stored_account()));
        let first = service(
            FakeTransport::new(vec![]),
            store.clone(),
            Some(file.clone()),
        );
        first.enqueue_listen(track("Uno", "Primera"), None).unwrap();
        first.enqueue_listen(track("Dos", "Segunda"), None).unwrap();
        assert_eq!(first.status().pending, 2);
        drop(first);

        // A new instance reads the same file and sends both in one request.
        let transport = FakeTransport::new(vec![FakeTransport::ok()]);
        let second = service(transport.clone(), store, Some(file.clone()));
        assert_eq!(second.status().pending, 2);
        let outcome = second.drain_once().await;
        assert_eq!(outcome.sent, 2);
        assert_eq!(second.status().pending, 0);
        assert_eq!(transport.requests().len(), 1);
        let body = transport.body(0);
        assert_eq!(body["listen_type"], "import");
        assert_eq!(
            body["payload"][0]["track_metadata"]["track_name"],
            "Primera"
        );
        assert_eq!(
            body["payload"][1]["track_metadata"]["track_name"],
            "Segunda"
        );
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn a_big_backlog_goes_in_batches_under_the_limit() {
        let transport = FakeTransport::new(vec![
            FakeTransport::ok(),
            FakeTransport::ok(),
            FakeTransport::ok(),
        ]);
        let store = MemoryStore::with(Some(stored_account()));
        let listenbrainz = service(transport.clone(), store, None);
        let total = MAX_BATCH * 2 + 5;
        for index in 0..total {
            listenbrainz
                .enqueue_listen(track("Artist", &format!("Song {index}")), None)
                .unwrap();
        }
        let outcome = listenbrainz.drain_once().await;
        assert_eq!(outcome.sent, total);
        assert_eq!(outcome.remaining, 0);
        let sizes: Vec<usize> = (0..3)
            .map(|index| transport.body(index)["payload"].as_array().unwrap().len())
            .collect();
        assert_eq!(sizes, vec![MAX_BATCH, MAX_BATCH, 5]);
        assert_eq!(transport.body(2)["listen_type"], "import");
    }

    #[tokio::test]
    async fn an_invalid_token_keeps_queued_listens_and_disconnects() {
        let file = queue_file("revoked");
        let transport = FakeTransport::new(vec![FakeTransport::valid(USER)]);
        let store = MemoryStore::with(None);
        let listenbrainz = service(transport.clone(), store.clone(), Some(file.clone()));
        listenbrainz.connect(TOKEN).await.unwrap();
        listenbrainz
            .enqueue_listen(track("Artist", "Title"), None)
            .unwrap();

        transport.reply(FakeTransport::unauthorized());
        let outcome = listenbrainz.drain_once().await;
        assert!(outcome.token_invalid);
        assert_eq!(outcome.remaining, 1);
        assert_eq!(store.value(), None);
        let status = listenbrainz.status();
        assert!(!status.connected);
        assert_eq!(status.pending, 1);
        assert!(status.error.unwrap().contains("Vuelve a conectar"));
        // Nothing more is tried until the user connects again.
        assert_eq!(listenbrainz.tick().await, IDLE_RECHECK);
        assert_eq!(transport.requests().len(), 2);

        // Connecting again sends what was waiting.
        transport.reply(FakeTransport::valid(USER));
        transport.reply(FakeTransport::ok());
        listenbrainz.connect(TOKEN).await.unwrap();
        let outcome = listenbrainz.drain_once().await;
        assert_eq!(outcome.sent, 1);
        assert_eq!(listenbrainz.status().pending, 0);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn a_refused_listen_is_dropped_and_the_rest_go_on() {
        let file = queue_file("rejected");
        let transport = FakeTransport::new(vec![]);
        let store = MemoryStore::with(Some(stored_account()));
        let listenbrainz = service(transport.clone(), store, Some(file.clone()));
        listenbrainz
            .enqueue_listen(track("Bad", "Data"), None)
            .unwrap();

        // Alone: refused (400) and dropped, never retried.
        transport.reply(FakeTransport::bad_request("track_name is too long"));
        let outcome = listenbrainz.drain_once().await;
        assert_eq!(outcome.rejected, 1);
        assert_eq!(outcome.remaining, 0);
        assert!(outcome.error.is_none());
        let status = listenbrainz.status();
        assert_eq!(status.pending, 0);
        let message = status.error.unwrap();
        assert!(message.contains("rechazado 1 escucha"), "{message}");
        assert!(message.contains("track_name is too long"), "{message}");

        // In a batch: the batch is refused, then each listen goes alone and
        // only the bad one is dropped.
        listenbrainz
            .enqueue_listen(track("Good", "One"), None)
            .unwrap();
        listenbrainz
            .enqueue_listen(track("Bad", "Data"), None)
            .unwrap();
        listenbrainz
            .enqueue_listen(track("Good", "Two"), None)
            .unwrap();
        let before = transport.requests().len();
        transport.reply(FakeTransport::bad_request("invalid listen"));
        transport.reply(FakeTransport::ok());
        transport.reply(FakeTransport::bad_request("invalid listen"));
        transport.reply(FakeTransport::ok());
        let outcome = listenbrainz.drain_once().await;
        assert_eq!(outcome.sent, 2);
        assert_eq!(outcome.rejected, 1);
        assert_eq!(outcome.remaining, 0);
        let requests = transport.requests();
        assert_eq!(requests.len(), before + 4);
        assert_eq!(transport.body(before)["listen_type"], "import");
        for (offset, title) in [(1, "One"), (2, "Data"), (3, "Two")] {
            let body = transport.body(before + offset);
            assert_eq!(body["listen_type"], "single");
            assert_eq!(body["payload"][0]["track_metadata"]["track_name"], title);
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "[]");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn a_rate_limit_keeps_the_queue_and_waits_as_asked() {
        let transport = FakeTransport::new(vec![Ok(HttpReply {
            status: 429,
            body: json!({ "code": 429, "error": "Too many requests" }).to_string(),
            reset_in: Some(42),
        })]);
        let store = MemoryStore::with(Some(stored_account()));
        let listenbrainz = service(transport.clone(), store, None);
        listenbrainz
            .enqueue_listen(track("Artist", "Title"), None)
            .unwrap();
        assert_eq!(listenbrainz.tick().await, Duration::from_secs(42));
        let status = listenbrainz.status();
        assert_eq!(status.pending, 1);
        assert!(status.connected);
        assert!(status.error.unwrap().contains("esperar"));

        // Without a wait said: the usual retry. An absurd one is capped.
        transport.reply(FakeTransport::status(429, json!({})));
        assert_eq!(listenbrainz.tick().await, RETRY_AFTER);
        transport.reply(Ok(HttpReply {
            status: 429,
            body: String::new(),
            reset_in: Some(1_000_000),
        }));
        assert_eq!(
            listenbrainz.tick().await,
            Duration::from_secs(MAX_RATE_WAIT_SECONDS)
        );
        // Sent once it lets.
        transport.reply(FakeTransport::ok());
        assert_eq!(listenbrainz.tick().await, IDLE_RECHECK);
        assert_eq!(listenbrainz.status().pending, 0);
        assert!(listenbrainz.status().error.is_none());
    }

    #[tokio::test]
    async fn server_errors_and_odd_replies_keep_the_queue_for_later() {
        let file = queue_file("errors");
        let transport = FakeTransport::new(vec![
            FakeTransport::status(200, json!({})),
            Ok(HttpReply {
                status: 200,
                body: "<html>portal</html>".to_string(),
                reset_in: None,
            }),
            FakeTransport::status(503, json!({ "error": "down" })),
            FakeTransport::status(500, json!({})),
        ]);
        let listenbrainz = service(
            transport,
            MemoryStore::with(Some(stored_account())),
            Some(file.clone()),
        );
        listenbrainz
            .enqueue_listen(track("Artist", "Title"), None)
            .unwrap();

        // A 200 that doesn't say «ok» (a captive portal, say) keeps it.
        let outcome = listenbrainz.drain_once().await;
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(listenbrainz.status().error.unwrap().contains("inesperada"));
        let outcome = listenbrainz.drain_once().await;
        assert!(outcome.error.as_ref().unwrap().retryable());
        // Server errors too, and the worker retries after a while.
        let outcome = listenbrainz.drain_once().await;
        assert!(outcome.error.as_ref().unwrap().retryable());
        assert!(listenbrainz.status().error.unwrap().contains("HTTP 503"));
        assert_eq!(listenbrainz.tick().await, RETRY_AFTER);
        assert_eq!(listenbrainz.status().pending, 1);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[tokio::test]
    async fn listens_are_not_queued_when_disconnected_and_disconnect_clears_the_queue() {
        let file = queue_file("disconnect");
        let listenbrainz = service(
            FakeTransport::new(vec![]),
            MemoryStore::with(None),
            Some(file.clone()),
        );
        assert!(
            !listenbrainz
                .enqueue_listen(track("Artist", "Title"), None)
                .unwrap()
        );
        assert_eq!(listenbrainz.status().pending, 0);

        // Connected: queued; disconnecting forgets the token and the queue.
        let store = MemoryStore::with(Some(stored_account()));
        let listenbrainz = service(
            FakeTransport::new(vec![]),
            store.clone(),
            Some(file.clone()),
        );
        assert!(
            listenbrainz
                .enqueue_listen(track("Artist", "Title"), None)
                .unwrap()
        );
        assert_eq!(listenbrainz.status().pending, 1);
        listenbrainz.disconnect().unwrap();
        assert_eq!(store.value(), None);
        let status = listenbrainz.status();
        assert!(!status.connected);
        assert_eq!(status.pending, 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "[]");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_disconnect_during_a_send_does_not_drop_newer_listens() {
        let queue = ListenQueue::load(None);
        let sent = vec![Listen {
            info: track("Artist", "Old"),
            listened_at: 1_700_000_000,
        }];
        queue.push(sent[0].clone()).unwrap();
        queue.clear().unwrap();
        let newer = Listen {
            info: track("Artist", "New"),
            listened_at: 1_700_000_500,
        };
        queue.push(newer.clone()).unwrap();
        queue.remove_front(&sent);
        assert_eq!(queue.peek(10), vec![newer]);
    }

    #[test]
    fn damaged_queue_file_is_read_as_empty_and_keychain_errors_are_shown() {
        let file = queue_file("damaged");
        std::fs::write(&file, "{not json").unwrap();
        let queue = ListenQueue::load(Some(file.clone()));
        assert!(queue.is_empty());
        let _ = std::fs::remove_dir_all(file.parent().unwrap());

        let store = MemoryStore::with(None);
        *store.load_error.lock().unwrap() =
            Some("El llavero de macOS no ha dejado leer el token de ListenBrainz.".to_string());
        let listenbrainz = service(FakeTransport::new(vec![]), store, None);
        let status = listenbrainz.status();
        assert!(!status.connected);
        assert!(status.error.unwrap().contains("llavero"));

        // A keychain entry that isn't an account.
        let listenbrainz = service(
            FakeTransport::new(vec![]),
            MemoryStore::with(Some("{}".to_string())),
            None,
        );
        assert!(listenbrainz.status().error.unwrap().contains("dañado"));
    }

    #[test]
    fn the_last_fm_queue_left_by_1_4_0_is_deleted() {
        let dir = temp_dir("legacy");
        std::fs::write(dir.join("lastfm-queue.json"), "[]").unwrap();
        std::fs::write(dir.join("lastfm-queue.json.tmp"), "[]").unwrap();
        std::fs::write(dir.join(QUEUE_FILE), "[]").unwrap();
        remove_legacy_queue(&dir);
        assert!(!dir.join("lastfm-queue.json").exists());
        assert!(!dir.join("lastfm-queue.json.tmp").exists());
        assert!(dir.join(QUEUE_FILE).exists());
        // Nothing to delete is fine too.
        remove_legacy_queue(&dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
