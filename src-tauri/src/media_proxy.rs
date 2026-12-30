//! The player's songs through the app itself (`cumulo-media://`), for the
//! Winamp view: its equalizer, balance and spectrum need the audio in the
//! page's Web Audio graph, and a media element of another origin only
//! reaches it with CORS headers, which the services' signed links don't
//! send. The page asks for `cumulo-media://localhost/<the signed link,
//! percent-encoded>` (`http://cumulo-media.localhost/…` on Windows; the
//! frontend builds it with `convertFileSrc`) and this module fetches that
//! range of the link and answers it with the headers the page needs.
//!
//! - Only the services' own HTTPS links are fetched (`service::is_cloud_url`):
//!   it is not a proxy for anything else.
//! - Each answer is at most [`CHUNK`] bytes: a request for the rest of the
//!   file (`bytes=N-`) gets a `206` with the next chunk, and the media
//!   element asks for the following one. Nothing is cached or written to
//!   disk.
//! - An expired link answers as the service does (403, 404…): the player
//!   asks for fresh links and loads the song again, as with the direct ones.

use std::sync::OnceLock;
use std::time::Duration;

use tauri::http::{header, HeaderMap, HeaderValue, Method, Request, Response, StatusCode};

/// The URI scheme the page uses for these songs.
pub const SCHEME: &str = "cumulo-media";
/// The most bytes one answer carries (2 MiB: tens of seconds of a lossy
/// song, a few of a high-resolution FLAC).
pub const CHUNK: u64 = 2 * 1024 * 1024;

/// What a `Range` header asks for (only single ranges in bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeRequest {
    /// `bytes=start-` or `bytes=start-end` (inclusive).
    From { start: u64, end: Option<u64> },
    /// `bytes=-len`: the last `len` bytes.
    Suffix(u64),
}

/// The range a `Range` header asks for; `None` without one, or with one that
/// isn't a single byte range (the whole file is asked for then, chunk by
/// chunk).
pub fn parse_range(value: Option<&str>) -> Option<RangeRequest> {
    let spec = value?.trim().strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    let (start, end) = (start.trim(), end.trim());
    if start.is_empty() {
        let len: u64 = end.parse().ok()?;
        return (len > 0).then_some(RangeRequest::Suffix(len));
    }
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        None
    } else {
        let end: u64 = end.parse().ok()?;
        if end < start {
            return None;
        }
        Some(end)
    };
    Some(RangeRequest::From { start, end })
}

/// The `Range` sent to the service: what was asked for, capped at
/// [`CHUNK`] bytes (from the start of the file without a range).
pub fn upstream_range(asked: Option<RangeRequest>) -> String {
    match asked.unwrap_or(RangeRequest::From { start: 0, end: None }) {
        RangeRequest::From { start, end } => {
            let last = start.saturating_add(CHUNK - 1);
            let end = end.map_or(last, |end| end.min(last));
            format!("bytes={start}-{end}")
        }
        RangeRequest::Suffix(len) => format!("bytes=-{}", len.min(CHUNK)),
    }
}

/// `%XX` escapes decoded (the page encodes the link with
/// `encodeURIComponent`); `None` if they don't make UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The signed link a `cumulo-media` URI carries in its path, if it is one
/// of `allowed` (the services' own links, in the app).
pub fn target_url(path: &str, allowed: impl Fn(&str) -> bool) -> Option<String> {
    let encoded = path.strip_prefix('/').unwrap_or(path);
    if encoded.is_empty() {
        return None;
    }
    let url = percent_decode(encoded)?;
    allowed(&url).then_some(url)
}

/// `bytes start-end/total` of a `Content-Range` header (total may be `*`).
pub fn parse_content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let spec = value.trim().strip_prefix("bytes")?.trim();
    let (range, total) = spec.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start = start.trim().parse().ok()?;
    let end = end.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        total => Some(total.parse().ok()?),
    };
    (end >= start).then_some((start, end, total))
}

pub(crate) fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            // The bytes as they are on the server: a compressed answer
            // wouldn't match the ranges.
            .no_gzip()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .pool_idle_timeout(Duration::from_secs(90))
            .user_agent(concat!("Cumulo/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// The headers every answer carries: the page may read it from another
/// origin (the app's), and nothing of it is kept.
fn base_response(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "Content-Length, Content-Range, Accept-Ranges, Content-Type",
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "bytes")
}

fn plain(status: StatusCode) -> Response<Vec<u8>> {
    base_response(status)
        .body(Vec::new())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

/// At most `cap` bytes of `response`'s body, read as they arrive (a server
/// that ignores the range doesn't make it read the whole file).
async fn read_capped(mut response: reqwest::Response, cap: u64) -> Result<Vec<u8>, reqwest::Error> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let room = cap.saturating_sub(body.len() as u64) as usize;
        body.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if body.len() as u64 >= cap {
            break;
        }
    }
    Ok(body)
}

fn copy_content_type(from: &HeaderMap) -> HeaderValue {
    from.get(header::CONTENT_TYPE)
        .cloned()
        .unwrap_or_else(|| HeaderValue::from_static("application/octet-stream"))
}

/// Answer one request of the page: the range of the signed link it asks for.
pub async fn serve(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    serve_with(request, client(), crate::service::is_cloud_url).await
}

/// [`serve`], with the client and the links allowed given (for the tests).
pub async fn serve_with(
    request: Request<Vec<u8>>,
    client: &reqwest::Client,
    allowed: impl Fn(&str) -> bool,
) -> Response<Vec<u8>> {
    let method = request.method().clone();
    if method == Method::OPTIONS {
        return base_response(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Range")
            .body(Vec::new())
            .unwrap_or_else(|_| Response::new(Vec::new()));
    }
    if method != Method::GET && method != Method::HEAD {
        return plain(StatusCode::METHOD_NOT_ALLOWED);
    }
    let Some(url) = target_url(request.uri().path(), allowed) else {
        return plain(StatusCode::FORBIDDEN);
    };
    let asked = parse_range(
        request
            .headers()
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok()),
    );
    let upstream = match client
        .get(&url)
        .header(header::RANGE, upstream_range(asked))
        .send()
        .await
    {
        Ok(response) => response,
        Err(_) => return plain(StatusCode::BAD_GATEWAY),
    };
    let status = upstream.status();
    let headers = upstream.headers().clone();
    let content_type = copy_content_type(&headers);
    match status {
        StatusCode::PARTIAL_CONTENT => {
            let Some((start, _end, total)) = headers
                .get(header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_content_range)
            else {
                return plain(StatusCode::BAD_GATEWAY);
            };
            let body = if method == Method::HEAD {
                Vec::new()
            } else {
                match read_capped(upstream, CHUNK).await {
                    Ok(body) => body,
                    Err(_) => return plain(StatusCode::BAD_GATEWAY),
                }
            };
            if body.is_empty() && method != Method::HEAD {
                return plain(StatusCode::BAD_GATEWAY);
            }
            let end = start + (body.len() as u64).max(1) - 1;
            let total = total.map_or_else(|| "*".to_string(), |total| total.to_string());
            base_response(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{total}"))
                .header(header::CONTENT_LENGTH, body.len().to_string())
                .body(body)
                .unwrap_or_else(|_| plain(StatusCode::BAD_GATEWAY))
        }
        StatusCode::OK => {
            // The server ignored the range: its first chunk is good for a
            // request from the start; anything else would mean reading the
            // file up to there.
            let from_start = matches!(
                asked.unwrap_or(RangeRequest::From { start: 0, end: None }),
                RangeRequest::From { start: 0, .. }
            );
            if !from_start {
                return plain(StatusCode::BAD_GATEWAY);
            }
            let total = upstream.content_length();
            let body = if method == Method::HEAD {
                Vec::new()
            } else {
                match read_capped(upstream, CHUNK).await {
                    Ok(body) => body,
                    Err(_) => return plain(StatusCode::BAD_GATEWAY),
                }
            };
            match total {
                Some(total) if total > body.len() as u64 && !body.is_empty() => {
                    base_response(StatusCode::PARTIAL_CONTENT)
                        .header(header::CONTENT_TYPE, content_type)
                        .header(
                            header::CONTENT_RANGE,
                            format!("bytes 0-{}/{total}", body.len() - 1),
                        )
                        .header(header::CONTENT_LENGTH, body.len().to_string())
                        .body(body)
                        .unwrap_or_else(|_| plain(StatusCode::BAD_GATEWAY))
                }
                _ => base_response(StatusCode::OK)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(header::CONTENT_LENGTH, body.len().to_string())
                    .body(body)
                    .unwrap_or_else(|_| plain(StatusCode::BAD_GATEWAY)),
            }
        }
        StatusCode::RANGE_NOT_SATISFIABLE => {
            let mut response = base_response(status);
            if let Some(range) = headers.get(header::CONTENT_RANGE) {
                response = response.header(header::CONTENT_RANGE, range.clone());
            }
            response
                .body(Vec::new())
                .unwrap_or_else(|_| plain(StatusCode::BAD_GATEWAY))
        }
        // An expired link (403), a file gone (404), the service down…: as
        // the service says, for the player to ask for fresh links.
        other => plain(other),
    }
}

/// `file` served over HTTP on 127.0.0.1 with ranges, and how many bytes of
/// it each answer had.
#[cfg(test)]
pub(crate) async fn test_server(file: Vec<u8>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<usize>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let log = sent.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = vec![0u8; 4096];
            let n = socket.read(&mut buffer).await.unwrap_or(0);
            let text = String::from_utf8_lossy(&buffer[..n]).to_ascii_lowercase();
            let range = text.lines().find_map(|line| line.strip_prefix("range:"));
            let (start, end) = match parse_range(range) {
                Some(RangeRequest::From { start, end }) => (start, end.unwrap_or(u64::MAX)),
                _ => (0, u64::MAX),
            };
            let end = end.min(file.len() as u64 - 1);
            let body = &file[start.min(end + 1) as usize..=end as usize];
            log.lock().unwrap().push(body.len());
            let head = format!(
                "HTTP/1.1 206 X\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nConnection: close\r\n\r\n",
                body.len(),
                file.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(body).await;
        }
    });
    (format!("http://{address}/song"), sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn reads_single_byte_ranges_only() {
        assert_eq!(parse_range(None), None);
        assert_eq!(
            parse_range(Some("bytes=0-")),
            Some(RangeRequest::From { start: 0, end: None })
        );
        assert_eq!(
            parse_range(Some("bytes=100-199")),
            Some(RangeRequest::From { start: 100, end: Some(199) })
        );
        assert_eq!(parse_range(Some("bytes=-500")), Some(RangeRequest::Suffix(500)));
        assert_eq!(parse_range(Some(" bytes= 7 - 9 ")), Some(RangeRequest::From { start: 7, end: Some(9) }));
        assert_eq!(parse_range(Some("bytes=0-1,5-9")), None);
        assert_eq!(parse_range(Some("bytes=9-1")), None);
        assert_eq!(parse_range(Some("bytes=-0")), None);
        assert_eq!(parse_range(Some("items=0-1")), None);
        assert_eq!(parse_range(Some("bytes=a-b")), None);
    }

    #[test]
    fn asks_the_service_for_at_most_one_chunk() {
        assert_eq!(upstream_range(None), format!("bytes=0-{}", CHUNK - 1));
        assert_eq!(
            upstream_range(Some(RangeRequest::From { start: 10, end: None })),
            format!("bytes=10-{}", 10 + CHUNK - 1)
        );
        assert_eq!(
            upstream_range(Some(RangeRequest::From { start: 0, end: Some(1) })),
            "bytes=0-1"
        );
        assert_eq!(
            upstream_range(Some(RangeRequest::From { start: 5, end: Some(u64::MAX) })),
            format!("bytes=5-{}", 5 + CHUNK - 1)
        );
        assert_eq!(upstream_range(Some(RangeRequest::Suffix(128))), "bytes=-128");
        assert_eq!(
            upstream_range(Some(RangeRequest::Suffix(CHUNK * 3))),
            format!("bytes=-{CHUNK}")
        );
    }

    #[test]
    fn takes_only_allowed_links_from_the_path() {
        let allowed = |url: &str| url.starts_with("https://cloud.o2online.es/");
        assert_eq!(
            target_url("/https%3A%2F%2Fcloud.o2online.es%2Fa%3Fsig%3Dx%2By", allowed).as_deref(),
            Some("https://cloud.o2online.es/a?sig=x+y")
        );
        assert_eq!(target_url("/https%3A%2F%2Fexample.com%2Fa", allowed), None);
        assert_eq!(target_url("/", allowed), None);
        assert_eq!(target_url("/https%3A%2F%2Fcloud.o2online.es%2F%ZZ", allowed), None);
        assert_eq!(target_url("/%FF", |_| true), None);
        // The real check: only the services' own links.
        assert!(target_url(
            "/https%3A%2F%2Fcloud.o2online.es%2Fsong.mp3",
            crate::service::is_cloud_url
        )
        .is_some());
        assert!(target_url("/http%3A%2F%2F127.0.0.1%2Fx", crate::service::is_cloud_url).is_none());
    }

    #[test]
    fn reads_content_ranges() {
        assert_eq!(parse_content_range("bytes 0-9/100"), Some((0, 9, Some(100))));
        assert_eq!(parse_content_range("bytes 5-5/*"), Some((5, 5, None)));
        assert_eq!(parse_content_range("bytes 9-5/100"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
    }

    /// A file served over HTTP on 127.0.0.1: with ranges (`honour`), or
    /// ignoring them, or answering `status` to everything.
    async fn server(file: Vec<u8>, honour: bool, status: Option<u16>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else { return };
                let file = file.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 4096];
                    let n = socket.read(&mut buffer).await.unwrap_or(0);
                    let text = String::from_utf8_lossy(&buffer[..n]).to_string();
                    let range = text
                        .lines()
                        .find_map(|line| line.to_ascii_lowercase().strip_prefix("range:").map(|r| r.trim().to_string()));
                    let (code, body, extra) = if let Some(code) = status {
                        (code, Vec::new(), String::new())
                    } else if let (true, Some(RangeRequest::From { start, end })) =
                        (honour, parse_range(range.as_deref()))
                    {
                        let end = end.unwrap_or(file.len() as u64 - 1).min(file.len() as u64 - 1);
                        let body = file[start as usize..=end as usize].to_vec();
                        (206, body, format!("Content-Range: bytes {start}-{end}/{}\r\n", file.len()))
                    } else {
                        (200, file.clone(), String::new())
                    };
                    let head = format!(
                        "HTTP/1.1 {code} X\r\nContent-Type: audio/mpeg\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });
        format!("http://{address}/song.mp3")
    }

    fn page_request(url: &str, range: Option<&str>) -> Request<Vec<u8>> {
        let encoded: String = url
            .bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect();
        let mut builder = Request::builder().uri(format!("cumulo-media://localhost/{encoded}"));
        if let Some(range) = range {
            builder = builder.header(header::RANGE, range);
        }
        builder.body(Vec::new()).unwrap()
    }

    fn file(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[tokio::test]
    async fn answers_the_range_asked_for_with_cors() {
        let data = file(5000);
        let url = server(data.clone(), true, None).await;
        let client = reqwest::Client::builder().no_gzip().build().unwrap();
        let response = serve_with(page_request(&url, Some("bytes=100-199")), &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 100-199/5000");
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "audio/mpeg");
        assert_eq!(response.headers()[header::CONTENT_LENGTH], "100");
        assert_eq!(response.body(), &data[100..200]);
    }

    #[tokio::test]
    async fn caps_an_open_range_at_one_chunk() {
        let len = (CHUNK as usize) + 1000;
        let data = file(len);
        let url = server(data.clone(), true, None).await;
        let client = reqwest::Client::builder().no_gzip().build().unwrap();
        let response = serve_with(page_request(&url, Some("bytes=0-")), &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers()[header::CONTENT_RANGE],
            format!("bytes 0-{}/{len}", CHUNK - 1).as_str()
        );
        assert_eq!(response.body().len() as u64, CHUNK);
        // The rest, when the element asks for it.
        let response = serve_with(page_request(&url, Some(&format!("bytes={CHUNK}-"))), &client, |_| true).await;
        assert_eq!(
            response.headers()[header::CONTENT_RANGE],
            format!("bytes {CHUNK}-{}/{len}", len - 1).as_str()
        );
        assert_eq!(response.body(), &data[CHUNK as usize..]);
    }

    #[tokio::test]
    async fn a_server_ignoring_ranges_serves_only_from_the_start() {
        let len = (CHUNK as usize) + 10;
        let data = file(len);
        let url = server(data.clone(), false, None).await;
        let client = reqwest::Client::builder().no_gzip().build().unwrap();
        let response = serve_with(page_request(&url, Some("bytes=0-")), &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.body().len() as u64, CHUNK);
        assert_eq!(
            response.headers()[header::CONTENT_RANGE],
            format!("bytes 0-{}/{len}", CHUNK - 1).as_str()
        );
        let response = serve_with(page_request(&url, Some("bytes=50-")), &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        // A small file whole.
        let url = server(file(300), false, None).await;
        let response = serve_with(page_request(&url, None), &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body().len(), 300);
    }

    #[tokio::test]
    async fn passes_on_the_services_errors_and_refuses_other_links() {
        let client = reqwest::Client::builder().no_gzip().build().unwrap();
        let url = server(Vec::new(), true, Some(403)).await;
        let response = serve_with(page_request(&url, Some("bytes=0-")), &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        // Not one of the services' links: not fetched.
        let url = server(file(10), true, None).await;
        let response = serve(page_request(&url, Some("bytes=0-"))).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(response.body().is_empty());
        // Only reading.
        let mut request = page_request(&url, None);
        *request.method_mut() = Method::POST;
        assert_eq!(serve_with(request, &client, |_| true).await.status(), StatusCode::METHOD_NOT_ALLOWED);
        let mut request = page_request(&url, None);
        *request.method_mut() = Method::OPTIONS;
        let response = serve_with(request, &client, |_| true).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS], "Range");
    }
}
