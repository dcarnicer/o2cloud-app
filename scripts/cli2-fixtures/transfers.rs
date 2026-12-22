//! Schema-2 fixtures of the transfer commands (`upload`, `upload-zip`,
//! `upload-dir`, `download`, `download-dir`) for o2cloud-app, produced by
//! running the CLI against the mock O2 Cloud of `tests/common` (loopback
//! server, temporary config/cache dir, `O2CLOUD_KEYCHAIN=0`). Nothing here
//! reaches the real service or a real session.
//!
//! How to regenerate (from a copy of the CLI at tag v2.2.0):
//!
//! ```text
//! cp -R <o2cloud-cli @ v2.2.0> /tmp/fx && cd /tmp/fx
//! cp <o2cloud-app>/scripts/cli2-fixtures/transfers.rs tests/zz_fixtures_transfers.rs
//! O2_FIXTURES_OUT=/tmp/fx/out O2CLOUD_KEYCHAIN=0 \
//!   cargo test --test zz_fixtures_transfers -- --test-threads=1
//! cp /tmp/fx/out/*.jsonl /tmp/fx/out/*.json /tmp/fx/out/*.txt \
//!   <o2cloud-app>/src-tauri/tests/fixtures/cli2/transfers/
//! ```
//!
//! The `cli25_` tests need tag v2.5.0 (`cargo test --test
//! zz_fixtures_transfers cli25_ -- --test-threads=1`).
//!
//! The `cli271_` tests need tag v2.7.1, the same way.
//!
//! Each test writes the run's stdout, normalized (see `normalize`), to
//! `$O2_FIXTURES_OUT/<name>`, and its arguments, environment, exit code
//! and stderr to `$O2_FIXTURES_OUT/_meta/<name>.json` (for the manifest;
//! not a fixture). Without `O2_FIXTURES_OUT` every test does nothing.
//!
//! Local files and cloud files all get fixed dates (`T`), so items are
//! the same on every run; what still varies is said in the manifest
//! (`progress` lines, and the order of items of files sent at once).
#![cfg(debug_assertions)]

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{body_string_contains, method, path, path_regex, query_param};
use wiremock::{Match, Mock, Request, ResponseTemplate};

/// A request whose body has these bytes. (`body_string_contains` needs
/// the whole body to be UTF-8, which a binary file's upload isn't.)
struct BodyHas(Vec<u8>);

impl Match for BodyHas {
    fn matches(&self, request: &Request) -> bool {
        request
            .body
            .windows(self.0.len())
            .any(|w| w == self.0.as_slice())
    }
}

fn body_has(text: impl AsRef<str>) -> BodyHas {
    BodyHas(text.as_ref().as_bytes().to_vec())
}

const ROOT: u64 = 1;
const FOTOS: u64 = 2;
/// 2024-05-01T10:00:00Z: the date of every local and cloud file.
const T: u64 = 1_714_557_600_000;
const DAY: u64 = 86_400_000;
/// The speed limit (bytes a second) for runs that show `progress`, as the
/// app passes it (`--bwlimit <rate>B`).
const BWLIMIT: &str = "262144B";

// ---------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("O2_FIXTURES_OUT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

struct Run {
    args: Vec<String>,
    env: Vec<(String, String)>,
    code: i32,
    stdout: String,
    stderr: String,
}

/// `text` with what changes from run to run made fixed: the test's temp
/// dir (`/fixture`), the mock's port (`9999`), the run ID (`00000000`),
/// the kept zip's slot and the local trash's time stamp.
fn normalize(o2: &O2, text: &str) -> String {
    let raw = o2.dir.path().display().to_string();
    let canon = std::fs::canonicalize(o2.dir.path())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| raw.clone());
    let mut t = text.replace(&canon, "/fixture").replace(&raw, "/fixture");
    t = replace_port(&t);
    t = replace_segment(&t, "\"run\":\"", "00000000");
    t = replace_segment(&t, "/zips/", "SLOT");
    t = replace_segment(&t, "/.o2cloud-trash/", "2026-01-01T00-00-00Z");
    t
}

/// What follows each `prefix`, up to the next `"`, `/`, `\` or white
/// space, as `with`.
fn replace_segment(text: &str, prefix: &str, with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(prefix) {
        out.push_str(&rest[..at + prefix.len()]);
        rest = &rest[at + prefix.len()..];
        let end = rest
            .find(|c: char| matches!(c, '"' | '/' | '\\') || c.is_whitespace())
            .unwrap_or(rest.len());
        out.push_str(with);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// `127.0.0.1:<port>` as `127.0.0.1:9999`.
fn replace_port(text: &str) -> String {
    let prefix = "127.0.0.1:";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(prefix) {
        out.push_str(&rest[..at + prefix.len()]);
        rest = &rest[at + prefix.len()..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        out.push_str(if end > 0 { "9999" } else { "" });
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Write the run's stdout as the fixture `name`, and what made it.
fn save(o2: &O2, name: &str, scenario: &str, run: &Run) {
    let Some(dir) = out_dir() else { return };
    std::fs::create_dir_all(dir.join("_meta")).unwrap();
    std::fs::write(dir.join(name), normalize(o2, &run.stdout)).unwrap();
    let meta = json!({
        "file": name,
        "scenario": scenario,
        "args": run.args.iter().map(|a| normalize(o2, a)).collect::<Vec<_>>(),
        "env": run.env.iter().map(|(k, v)| format!("{k}={}", normalize(o2, v))).collect::<Vec<_>>(),
        "exit": run.code,
        "stderr": normalize(o2, &run.stderr),
    });
    std::fs::write(
        dir.join("_meta").join(format!("{name}.json")),
        serde_json::to_string_pretty(&meta).unwrap(),
    )
    .unwrap();
    eprintln!("{name}: exit {}", run.code);
}

// ---------------------------------------------------------------------
// Running the CLI (only through the harness)
// ---------------------------------------------------------------------

fn s(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}

fn p(path: &Path) -> String {
    path.display().to_string()
}

/// `o2cloud args` against the mock (`O2::cmd`), never the keychain.
fn run(o2: &O2, args: Vec<String>, env: &[(&str, &str)]) -> Run {
    let mut cmd = o2.cmd();
    cmd.env("O2CLOUD_KEYCHAIN", "0")
        .timeout(Duration::from_secs(120));
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.args(&args).output().unwrap();
    Run {
        args,
        env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// `o2cloud args` started against the mock (as `O2::spawn`, plus
/// `O2CLOUD_KEYCHAIN=0`), to signal it.
fn spawn(o2: &O2, args: &[String]) -> std::process::Child {
    #[allow(deprecated)]
    let bin = assert_cmd::cargo::cargo_bin("o2cloud");
    let mut cmd = std::process::Command::new(bin);
    cmd.env_clear();
    for var in ["PATH", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    cmd.env("O2CLOUD_TEST_SERVER", o2.server.uri())
        .env("O2CLOUD_TEST_DIR", o2.dir.path())
        .env("O2CLOUD_LOG_FILE", "0")
        .env("O2CLOUD_KEYCHAIN", "0")
        .env("NO_COLOR", "1")
        .env("HOME", o2.dir.path())
        .env("XDG_CONFIG_HOME", o2.dir.path().join("xdg-config"))
        .env("XDG_CACHE_HOME", o2.dir.path().join("xdg-cache"))
        .current_dir(o2.local())
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    cmd.spawn().unwrap()
}

/// Until the mock has had a request containing `needle`.
async fn wait_for_request(o2: &O2, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !o2.requests().await.iter().any(|r| r.contains(needle)) {
        assert!(Instant::now() < deadline, "no request with {needle}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// SIGTERM to `child` (as the app's `stop_children` sends), and its run.
fn terminate(child: std::process::Child, args: Vec<String>) -> Run {
    let status = std::process::Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    let out = child.wait_with_output().unwrap();
    Run {
        args,
        env: Vec::new(),
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

// ---------------------------------------------------------------------
// The mock account and local files
// ---------------------------------------------------------------------

/// A local file under `dir` with this content, modified at `ms`.
fn file_at(dir: &Path, rel: &str, body: &[u8], ms: u64) -> PathBuf {
    let path = write(dir, rel, body);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_millis(ms))
        .unwrap();
    path
}

/// `n` bytes of content.
fn bytes(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

/// A cloud file as SAPI lists it, dated `ms`.
fn media(id: u64, name: &str, folder: u64, size: u64, ms: u64) -> Value {
    json!({
        "id": id.to_string(), "name": name, "folder": folder, "size": size,
        "date": ms, "uploaded": ms, "modificationdate": ms, "creationdate": ms,
    })
}

/// `media`, with a download URL on the mock (`/dl/<name>`).
fn media_dl(o2: &O2, id: u64, name: &str, folder: u64, size: u64, ms: u64) -> Value {
    let mut m = media(id, name, folder, size, ms);
    m["url"] = format!("{}/dl/{}", o2.server.uri(), name).into();
    m
}

/// Folders, every file of the account, and an empty change log.
async fn account(o2: &O2, folders: &[(u64, &str, u64)], files: Value) {
    o2.folders(folders).await;
    o2.media(files).await;
    o2.changes().await;
}

async fn fotos(o2: &O2, files: Value) {
    account(o2, &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT)], files).await;
}

/// An upload of `name` taken as `id`, answered after `delay_ms`.
async fn upload_ok(o2: &O2, name: &str, id: u64, delay_ms: u64) {
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .and(body_has(format!("\"name\":\"{name}\"")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": id.to_string()}))
                .set_delay(Duration::from_millis(delay_ms)),
        )
        .mount(&o2.server)
        .await;
}

/// An upload of `name` refused with this status and SAPI error.
async fn upload_refused(o2: &O2, name: &str, status: u16, code: &str, message: &str) {
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .and(body_has(format!("\"name\":\"{name}\"")))
        .respond_with(ResponseTemplate::new(status).set_body_json(json!({
            "error": {"code": code, "message": message}
        })))
        .mount(&o2.server)
        .await;
}

/// The files asked for by ID (`get_media_by_ids`): these, for a request
/// naming `ids` exactly (over the whole listing of `O2::media`).
async fn by_ids(o2: &O2, ids: &[u64], files: Value) {
    let list: Vec<String> = ids.iter().map(|i| format!("\"{i}\"")).collect();
    Mock::given(method("POST"))
        .and(path("/sapi/media"))
        .and(query_param("action", "get"))
        .and(body_string_contains(format!("\"ids\":[{}]", list.join(","))))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {"media": files}})))
        .with_priority(1)
        .mount(&o2.server)
        .await;
}

/// Renames (`save-metadata`), deletions to the trash of files and
/// folders, and folder creations (`id`) all succeed.
async fn changes_succeed(o2: &O2, new_folder_id: u64) {
    Mock::given(method("POST"))
        .and(path_regex(r"^/sapi/upload/[a-z]+$"))
        .and(query_param("action", "save-metadata"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&o2.server)
        .await;
    for (p, action) in [
        ("/sapi/media/file", "delete"),
        ("/sapi/media/folder", "softdelete"),
    ] {
        Mock::given(method("POST"))
            .and(path(p))
            .and(query_param("action", action))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"success": "ok"})))
            .mount(&o2.server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/sapi/media/folder"))
        .and(query_param("action", "save"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": new_folder_id})))
        .mount(&o2.server)
        .await;
}

/// A download of `/dl/<name>` answering `body`.
async fn download_ok(o2: &O2, name: &str, body: &[u8], delay_ms: u64) {
    Mock::given(method("GET"))
        .and(path(format!("/dl/{name}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(body.to_vec())
                .set_delay(Duration::from_millis(delay_ms)),
        )
        .mount(&o2.server)
        .await;
}

/// The arguments of one upload as the app builds them
/// (`transfer.rs::upload_args`), with `extra` before `--folder`.
fn upload_args(files: &[&Path], extra: &[&str]) -> Vec<String> {
    let mut a = vec!["upload".to_string()];
    a.extend(files.iter().map(|f| p(f)));
    a.push("--json-lines".into());
    a.extend(extra.iter().map(|x| x.to_string()));
    a.extend(["--folder".to_string(), FOTOS.to_string()]);
    a
}

// ---------------------------------------------------------------------
// upload
// ---------------------------------------------------------------------

#[tokio::test]
async fn upload_one() {
    if out_dir().is_none() {
        return;
    }
    for (name, format) in [("upload-one.jsonl", "--json-lines"), ("upload-one.json", "--json")] {
        let o2 = O2::start().await;
        fotos(&o2, json!([])).await;
        upload_ok(&o2, "a.txt", 101, 0).await;
        let a = file_at(&o2.local(), "a.txt", b"hello", T);
        let mut args = upload_args(&[&a], &[]);
        args[2] = format.into();
        let r = run(&o2, args, &[]);
        save(&o2, name, "one small file uploaded (sha256 present)", &r);
    }
}

#[tokio::test]
async fn upload_one_progress() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "photo.jpg", 102, 0).await;
    let f = file_at(&o2.local(), "photo.jpg", &bytes(600_000), T);
    let mut args = upload_args(&[&f], &[]);
    args.extend(s(&["--bwlimit", BWLIMIT]));
    let r = run(&o2, args, &[]);
    save(
        &o2,
        "upload-one-progress.jsonl",
        "one 600 KB file with the app's speed limit: progress events keyed by `local`",
        &r,
    );
}

#[tokio::test]
async fn upload_several() {
    if out_dir().is_none() {
        return;
    }
    for (name, jobs, scenario) in [
        (
            "upload-several-j4.jsonl",
            None,
            "three files, default -j (4): items in the order they end (b, c, a), not the order given",
        ),
        (
            "upload-several-j1.jsonl",
            Some("1"),
            "three files with -j 1: one at a time, items in the order given",
        ),
    ] {
        let o2 = O2::start().await;
        fotos(&o2, json!([])).await;
        // a ends last, b first.
        upload_ok(&o2, "a.txt", 111, 900).await;
        upload_ok(&o2, "b.txt", 112, 100).await;
        upload_ok(&o2, "c.txt", 113, 500).await;
        let l = o2.local();
        let a = file_at(&l, "a.txt", b"aaa", T);
        let b = file_at(&l, "b.txt", b"bbbb", T);
        let c = file_at(&l, "c.txt", b"ccccc", T);
        let extra: Vec<&str> = match jobs {
            Some(j) => vec!["-j", j],
            None => vec![],
        };
        let r = run(&o2, upload_args(&[&a, &b, &c], &extra), &[]);
        save(&o2, name, scenario, &r);
    }
}

#[tokio::test]
async fn upload_several_progress() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    let l = o2.local();
    let mut files = Vec::new();
    for (i, n) in ["v1.mp4", "v2.mp4", "v3.mp4"].iter().enumerate() {
        upload_ok(&o2, n, 121 + i as u64, 0).await;
        files.push(file_at(&l, n, &bytes(300_000), T));
    }
    let refs: Vec<&Path> = files.iter().map(|f| f.as_path()).collect();
    let mut args = upload_args(&refs, &[]);
    args.extend(s(&["--bwlimit", BWLIMIT]));
    let r = run(&o2, args, &[]);
    save(
        &o2,
        "upload-several-j4-progress.jsonl",
        "three 300 KB files at once (-j 4) with a speed limit: progress of several files interleaved",
        &r,
    );
}

#[tokio::test]
async fn upload_already_there() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([media(50, "a.txt", FOTOS, 5, T)])).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, upload_args(&[&a], &[]), &[]);
    save(
        &o2,
        "upload-same.jsonl",
        "the folder has a.txt with the same size: skipped, reason same, the cloud's ids",
        &r,
    );
}

#[tokio::test]
async fn upload_conflicts() {
    if out_dir().is_none() {
        return;
    }
    for (name, policy, scenario) in [
        (
            "upload-conflict.jsonl",
            None,
            "a.txt there with another size, no --on-conflict (the app's Ask): conflict, `existing`, exit 5",
        ),
        (
            "upload-skip.jsonl",
            Some("skip"),
            "a.txt there with another size, --on-conflict skip: skipped, reason differs",
        ),
        (
            "upload-overwrite.jsonl",
            Some("overwrite"),
            "a.txt there with another size, --on-conflict overwrite: updated, `replaced` (old copy stepped aside, then trashed)",
        ),
    ] {
        let o2 = O2::start().await;
        let old = media(50, "a.txt", FOTOS, 3, T - DAY);
        fotos(&o2, json!([old.clone()])).await;
        by_ids(&o2, &[50], json!([old])).await;
        changes_succeed(&o2, 7).await;
        upload_ok(&o2, "a.txt", 131, 0).await;
        let a = file_at(&o2.local(), "a.txt", b"hello", T);
        let extra: Vec<&str> = match policy {
            Some(pol) => vec!["--on-conflict", pol],
            None => vec![],
        };
        let r = run(&o2, upload_args(&[&a], &extra), &[]);
        save(&o2, name, scenario, &r);
    }
}

#[tokio::test]
async fn upload_overwrite_validating() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    let old = media(50, "a.txt", FOTOS, 3, T - DAY);
    fotos(&o2, json!([old.clone()])).await;
    by_ids(&o2, &[50], json!([old])).await;
    // The old copy was uploaded moments ago: O2 is still validating it,
    // and won't rename it aside for 10 tries.
    Mock::given(method("POST"))
        .and(path_regex(r"^/sapi/upload/[a-z]+$"))
        .and(query_param("action", "save-metadata"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "error": {"code": "MED-1017", "message": "Media not validated"}
        })))
        .up_to_n_times(10)
        .with_priority(1)
        .mount(&o2.server)
        .await;
    changes_succeed(&o2, 7).await;
    upload_ok(&o2, "a.txt", 132, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, upload_args(&[&a], &["--on-conflict", "overwrite"]), &[]);
    save(
        &o2,
        "upload-overwrite-validating.jsonl",
        "--on-conflict overwrite while O2 still validates the old copy (MED-1017 x10): retry (validating) x8, waiting (validating), retry, then updated",
        &r,
    );
}

#[tokio::test]
async fn upload_refusals() {
    if out_dir().is_none() {
        return;
    }
    // One file, refused: the app's case (one file a run).
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_refused(&o2, "bad.jpg", 400, "MED-1050", "Invalid media content").await;
    // A PNG named .jpg: the CLI says what it really is.
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(bytes(64));
    let bad = file_at(&o2.local(), "bad.jpg", &png, T);
    let r = run(&o2, upload_args(&[&bad], &[]), &[]);
    save(
        &o2,
        "upload-refused.jsonl",
        "one file refused (400, MED-1050; a PNG named .jpg): failed item with error object, run error, exit 1",
        &r,
    );

    // Two files, one refused: partial failure.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "a.txt", 141, 0).await;
    upload_refused(&o2, "b.txt", 400, "COM-1001", "bad request").await;
    let a = file_at(&o2.local(), "a.txt", b"aaa", T);
    let b = file_at(&o2.local(), "b.txt", b"bb", T);
    let r = run(&o2, upload_args(&[&a, &b], &[]), &[]);
    save(
        &o2,
        "upload-refused-one-of-two.jsonl",
        "two files, b.txt refused (400, COM-1001): one uploaded, one failed, partial_failure, exit 6",
        &r,
    );
}

#[tokio::test]
async fn upload_rejected_in_envelope() {
    if out_dir().is_none() {
        return;
    }
    // Refused with a 200 and SAPI's error envelope: "Upload rejected".
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "error": {"code": "MED-1050", "message": "Invalid media content"}
        })))
        .mount(&o2.server)
        .await;
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(bytes(64));
    let bad = file_at(&o2.local(), "bad.jpg", &png, T);
    let r = run(&o2, upload_args(&[&bad], &[]), &[]);
    save(
        &o2,
        "upload-rejected.jsonl",
        "one file refused with a 200 and a SAPI error envelope (MED-1050; a PNG named .jpg): \"Upload rejected\", status null, sapi_code MED-1050, exit 1",
        &r,
    );
}

#[tokio::test]
async fn upload_retry_server() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    // The folder's listing (a read) answers 502 once.
    Mock::given(method("POST"))
        .and(path("/sapi/media"))
        .and(query_param("action", "get"))
        .respond_with(ResponseTemplate::new(502).set_body_string("Bad Gateway"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&o2.server)
        .await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "a.txt", 154, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, upload_args(&[&a], &[]), &[]);
    save(
        &o2,
        "upload-retry-server.jsonl",
        "the folder's listing answered 502 once: a retry event (server, status 502, no name), then uploaded",
        &r,
    );
}

#[tokio::test]
async fn upload_retry_busy() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .respond_with(ResponseTemplate::new(503).set_body_string("Service Unavailable"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&o2.server)
        .await;
    upload_ok(&o2, "a.txt", 151, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, upload_args(&[&a], &[]), &[]);
    save(
        &o2,
        "upload-retry-busy.jsonl",
        "the upload answered 503 once: a retry event (busy, status 503, name), then uploaded",
        &r,
    );
}

#[tokio::test]
async fn upload_retry_connection_before_start() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "a.txt", 152, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    // The folder list's first answer is lost (a read: tried again).
    let proxy = dropping(&o2, "/sapi/media/folder", 1);
    let r = run(&o2, upload_args(&[&a], &[]), &[("O2CLOUD_TEST_SERVER", &proxy)]);
    save(
        &o2,
        "upload-retry-connection.jsonl",
        "the first folder-list request's connection dropped: a retry event (connection) before the run knows its totals, written after start",
        &r,
    );
}

#[tokio::test]
async fn upload_dropped() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "a.txt", 153, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let proxy = dropping(&o2, "/sapi/upload", 1);
    let r = run(&o2, upload_args(&[&a], &[]), &[("O2CLOUD_TEST_SERVER", &proxy)]);
    save(
        &o2,
        "upload-dropped.jsonl",
        "the upload's connection dropped once all was sent: waiting (unanswered), not listed, failed with network, exit 7",
        &r,
    );
}

#[tokio::test]
async fn upload_unanswered() {
    if out_dir().is_none() {
        return;
    }
    for (name, found, scenario) in [
        (
            "upload-unanswered-found.jsonl",
            true,
            "the upload answered 504 and the file showed up in the folder: waiting (unanswered, patience_s), then uploaded",
        ),
        (
            "upload-unanswered-not-found.jsonl",
            false,
            "the upload answered 504 and never showed up: waiting (unanswered), then failed with server_error 504, exit 7",
        ),
    ] {
        let o2 = O2::start().await;
        o2.folders(&[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT)]).await;
        o2.changes().await;
        let now = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        if found {
            // Empty before the upload; there once the 504 came.
            Mock::given(method("POST"))
                .and(path("/sapi/media"))
                .and(query_param("action", "get"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(json!({"data": {"media": []}})),
                )
                .up_to_n_times(1)
                .with_priority(1)
                .mount(&o2.server)
                .await;
            let mut m = media(161, "big.mov", FOTOS, 2048, T);
            m["date"] = (now + 5_000).into();
            m["uploaded"] = (now + 5_000).into();
            o2.media(json!([m])).await;
        } else {
            o2.media(json!([])).await;
        }
        Mock::given(method("POST"))
            .and(path("/sapi/upload"))
            .respond_with(ResponseTemplate::new(504).set_body_string("Gateway Timeout"))
            .mount(&o2.server)
            .await;
        let f = file_at(&o2.local(), "big.mov", &bytes(2048), T);
        let r = run(&o2, upload_args(&[&f], &[]), &[]);
        save(&o2, name, scenario, &r);
    }
}

#[tokio::test]
async fn upload_in_parts() {
    if out_dir().is_none() {
        return;
    }
    // Parts of 1000 bytes (O2CLOUD_PART_SIZE, as files over 4 GB go).
    let env = [("O2CLOUD_PART_SIZE", "1000")];
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    for (n, id) in [("big.bin.001", 201), ("big.bin.002", 202), ("big.bin.003", 203)] {
        upload_ok(&o2, n, id, 0).await;
    }
    let f = file_at(&o2.local(), "big.bin", &bytes(2500), T);
    let r = run(&o2, upload_args(&[&f], &[]), &env);
    save(
        &o2,
        "upload-parts.jsonl",
        "a file stored in 3 parts (O2CLOUD_PART_SIZE=1000 stands in for 4000 MiB): ids lists the parts",
        &r,
    );

    // Resumed: part 1 already there (same size and date).
    let o2 = O2::start().await;
    fotos(&o2, json!([media(201, "big.bin.001", FOTOS, 1000, T)])).await;
    for (n, id) in [("big.bin.002", 212), ("big.bin.003", 213)] {
        upload_ok(&o2, n, id, 0).await;
    }
    let f = file_at(&o2.local(), "big.bin", &bytes(2500), T);
    let r = run(&o2, upload_args(&[&f], &["--on-conflict", "skip"]), &env);
    save(
        &o2,
        "upload-parts-resume.jsonl",
        "a split upload resumed with --on-conflict skip (the app's resume): part 1 there, 2 and 3 sent; uploaded, no sha256",
        &r,
    );

    // Parts of another version there.
    let o2 = O2::start().await;
    fotos(&o2, json!([media(201, "big.bin.001", FOTOS, 999, T)])).await;
    let f = file_at(&o2.local(), "big.bin", &bytes(2500), T);
    let r = run(&o2, upload_args(&[&f], &["--on-conflict", "skip"]), &env);
    save(
        &o2,
        "upload-parts-differs.jsonl",
        "a split upload with --on-conflict skip whose part 1 there is of another version: skipped, reason differs (1.x: action differs)",
        &r,
    );
}

#[tokio::test]
async fn upload_parts_repeated() {
    if out_dir().is_none() {
        return;
    }
    // Part 1 is there twice, one copy of another version (another date).
    let env = [("O2CLOUD_PART_SIZE", "1000")];
    let o2 = O2::start().await;
    fotos(
        &o2,
        json!([
            media(201, "big.bin.001", FOTOS, 1000, T),
            media(205, "big.bin.001", FOTOS, 1000, T - DAY),
        ]),
    )
    .await;
    let f = file_at(&o2.local(), "big.bin", &bytes(2500), T);
    let r = run(&o2, upload_args(&[&f], &[]), &env);
    save(
        &o2,
        "upload-parts-repeated.jsonl",
        "a file in parts whose part 1 is there twice, one copy not of this file, no --on-conflict: conflict with an error object naming the IDs and no `existing` (1.x: `error` string), exit 5",
        &r,
    );
}

#[tokio::test]
async fn upload_session_expired() {
    if out_dir().is_none() {
        return;
    }
    // Before anything: the session check answers 401.
    let o2 = O2::start().await;
    Mock::given(method("POST"))
        .and(path("/sapi/media/folder"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&o2.server)
        .await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, upload_args(&[&a], &[]), &[]);
    save(
        &o2,
        "upload-session-expired-before-start.jsonl",
        "the session expired before the run started (no terminal: no login window): session_expired, exit 4",
        &r,
    );

    // During the upload.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&o2.server)
        .await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, upload_args(&[&a], &[]), &[]);
    save(
        &o2,
        "upload-session-expired.jsonl",
        "the upload answered 401: failed item (session_expired), exit 4",
        &r,
    );
}

#[cfg(unix)]
#[tokio::test]
async fn upload_cancelled() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    // Never answered in time.
    upload_ok(&o2, "a.txt", 171, 60_000).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let args = upload_args(&[&a], &[]);
    let child = spawn(&o2, &args);
    wait_for_request(&o2, "/sapi/upload").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = terminate(child, args);
    save(
        &o2,
        "upload-cancelled.jsonl",
        "SIGTERM while the upload waits for its answer: end with error cancelled, exit 130, no item",
        &r,
    );
}

// ---------------------------------------------------------------------
// upload-zip (not used by the app, which zips the folder itself)
// ---------------------------------------------------------------------

#[tokio::test]
async fn upload_zip() {
    if out_dir().is_none() {
        return;
    }
    let make_dir = |o2: &O2| {
        let dir = o2.local().join("album");
        file_at(&dir, "x.txt", b"xxx", T);
        file_at(&dir, "sub/y.txt", b"yyyy", T);
        dir
    };
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "album.zip", 301, 0).await;
    let dir = make_dir(&o2);
    let args = s(&["upload-zip", &p(&dir), "-f", "2", "--json-lines"]);
    let r = run(&o2, args, &[]);
    save(
        &o2,
        "upload-zip.jsonl",
        "upload-zip: start with null totals, phase zipping, phase zipped, the zip's item, end with summary.zip",
        &r,
    );

    // Refused: the zip is kept, then discarded.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_refused(&o2, "album.zip", 400, "COM-1001", "bad request").await;
    let dir = make_dir(&o2);
    let r = run(&o2, s(&["upload-zip", &p(&dir), "-f", "2", "--json-lines"]), &[]);
    save(
        &o2,
        "upload-zip-kept.jsonl",
        "upload-zip refused: failed item, phase zip_kept, summary.zip.kept true, exit 1",
        &r,
    );
    let r = run(
        &o2,
        s(&["upload-zip", &p(&dir), "--discard", "--json-lines"]),
        &[],
    );
    save(
        &o2,
        "upload-zip-discard.jsonl",
        "upload-zip --discard after a failure: the kept zip deleted (action deleted), summary.discarded",
        &r,
    );
}

// ---------------------------------------------------------------------
// upload-dir («Sincronizar carpeta»: always --update)
// ---------------------------------------------------------------------

const PICS: u64 = 3;
const OLDSUB: u64 = 4;

/// `/Fotos/pics` in the cloud and `pics/` here:
/// - new.txt, sub/deep.txt: only here (sub a new folder);
/// - same.txt: the same size and date;
/// - changed.txt: another size, newer here;
/// - old.txt: another size, older here;
/// - empty.jpg: empty here (never sent);
/// - gone.txt, oldsub/x.txt: only in the cloud (for --delete).
async fn sync_account(o2: &O2) -> PathBuf {
    let cloud = vec![
        media(20, "same.txt", PICS, 3, T),
        media(21, "changed.txt", PICS, 3, T),
        media(22, "old.txt", PICS, 3, T),
        media(23, "gone.txt", PICS, 4, T),
        media(24, "x.txt", OLDSUB, 2, T),
    ];
    account(
        o2,
        &[
            (ROOT, "/", 0),
            (FOTOS, "Fotos", ROOT),
            (PICS, "pics", FOTOS),
            (OLDSUB, "oldsub", PICS),
        ],
        Value::Array(cloud.clone()),
    )
    .await;
    by_ids(o2, &[21], json!([cloud[1]])).await;
    changes_succeed(o2, 7).await;
    let dir = o2.local().join("pics");
    file_at(&dir, "new.txt", b"new", T);
    file_at(&dir, "same.txt", b"abc", T);
    file_at(&dir, "changed.txt", b"12345", T + DAY);
    file_at(&dir, "old.txt", b"12345", T - DAY);
    file_at(&dir, "empty.jpg", b"", T);
    file_at(&dir, "sub/deep.txt", b"deep", T);
    dir
}

/// The arguments of a sync as the app builds them (`sync_dir.rs::sync_args`).
fn sync_args(dir: &Path, delete_max: Option<Option<u64>>, dry_run: bool) -> Vec<String> {
    let mut a = s(&["upload-dir", &p(dir), "--update", "-f", "2"]);
    if let Some(max) = delete_max {
        a.push("--delete".into());
        if let Some(max) = max {
            a.extend(["--delete-max".to_string(), max.to_string()]);
        }
    }
    if dry_run {
        a.push("--dry-run".into());
    }
    a.push("--json-lines".into());
    a
}

#[tokio::test]
async fn upload_dir_dry_runs() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    let dir = sync_account(&o2).await;
    let r = run(&o2, sync_args(&dir, None, true), &[]);
    save(
        &o2,
        "upload-dir-dry-run.jsonl",
        "sync dry run (--update): uploaded (new, with a new folder), updated (replaced), skipped same / older / empty; new_folders; bytes null",
        &r,
    );
    let r = run(&o2, sync_args(&dir, Some(None), true), &[]);
    save(
        &o2,
        "upload-dir-dry-run-delete.jsonl",
        "sync dry run with --delete: as above, plus deleted items (a file, a folder with files/folders counts, cloud paths); summary deleted, deleted_folders",
        &r,
    );
    let mut json_args = sync_args(&dir, Some(None), true);
    *json_args.last_mut().unwrap() = "--json".into();
    let r = run(&o2, json_args, &[]);
    save(
        &o2,
        "upload-dir-dry-run-delete.json",
        "the same dry run with --json: one object, dry_run true",
        &r,
    );
}

#[tokio::test]
async fn upload_dir_dry_runs_without_update() {
    if out_dir().is_none() {
        return;
    }
    // Not what the app runs (it always passes --update): how conflicts and
    // `differs` look.
    let o2 = O2::start().await;
    let dir = sync_account(&o2).await;
    let r = run(
        &o2,
        s(&["upload-dir", &p(&dir), "-f", "2", "--dry-run", "--json-lines"]),
        &[],
    );
    save(
        &o2,
        "upload-dir-dry-run-no-update.jsonl",
        "NOT an app invocation: dry run without --update (no terminal: --on-conflict fail): files of another size are conflicts",
        &r,
    );
    let r = run(
        &o2,
        s(&[
            "upload-dir",
            &p(&dir),
            "-f",
            "2",
            "--on-conflict",
            "skip",
            "--dry-run",
            "--json-lines",
        ]),
        &[],
    );
    save(
        &o2,
        "upload-dir-dry-run-skip.jsonl",
        "NOT an app invocation: dry run with --on-conflict skip: files of another size skipped, reason differs",
        &r,
    );
    uploads(&o2).await;
    let r = run(
        &o2,
        s(&["upload-dir", &p(&dir), "-f", "2", "--json-lines"]),
        &[],
    );
    save(
        &o2,
        "upload-dir-conflict.jsonl",
        "NOT an app invocation: real run without --update: conflicts with `existing` and error objects, exit 5",
        &r,
    );
}

#[tokio::test]
async fn upload_dir_dry_run_resume() {
    if out_dir().is_none() {
        return;
    }
    let env = [("O2CLOUD_PART_SIZE", "1000")];
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (PICS, "pics", FOTOS)],
        json!([media(201, "big.bin.001", PICS, 1000, T)]),
    )
    .await;
    let dir = o2.local().join("pics");
    file_at(&dir, "big.bin", &bytes(2500), T);
    let r = run(&o2, sync_args(&dir, None, true), &env);
    save(
        &o2,
        "upload-dir-dry-run-resume.jsonl",
        "sync dry run of a file in parts with part 1 already there: resumed (a dry run's word only)",
        &r,
    );
}

async fn uploads(o2: &O2) {
    upload_ok(o2, "new.txt", 401, 0).await;
    upload_ok(o2, "changed.txt", 402, 0).await;
    upload_ok(o2, "deep.txt", 403, 0).await;
}

#[tokio::test]
async fn upload_dir_runs() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    let dir = sync_account(&o2).await;
    uploads(&o2).await;
    let r = run(&o2, sync_args(&dir, None, false), &[]);
    save(
        &o2,
        "upload-dir-update.jsonl",
        "sync (--update), real run: uploaded x2 (rel, folderid of the new folder), updated with replaced, skipped same/older/empty",
        &r,
    );

    let o2 = O2::start().await;
    let dir = sync_account(&o2).await;
    uploads(&o2).await;
    let r = run(&o2, sync_args(&dir, Some(Some(3)), false), &[]);
    save(
        &o2,
        "upload-dir-update-delete.jsonl",
        "sync with --delete --delete-max 3, real run: as above, then deleted items for the cloud's gone.txt and oldsub/; summary deleted, deleted_folders, delete_failed, delete_withheld []",
        &r,
    );

    // One upload refused: nothing moved to the trash.
    let o2 = O2::start().await;
    let dir = sync_account(&o2).await;
    upload_refused(&o2, "new.txt", 400, "COM-1001", "bad request").await;
    upload_ok(&o2, "changed.txt", 402, 0).await;
    upload_ok(&o2, "deep.txt", 403, 0).await;
    let r = run(&o2, sync_args(&dir, Some(Some(3)), false), &[]);
    save(
        &o2,
        "upload-dir-delete-withheld.jsonl",
        "sync with --delete where one upload is refused: failed item, no deletions, delete_withheld (a list of strings), partial_failure, exit 6",
        &r,
    );
}

#[tokio::test]
async fn upload_dir_duplicates() {
    if out_dir().is_none() {
        return;
    }
    // same.txt is in the cloud folder twice, both copies alike.
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (PICS, "pics", FOTOS)],
        json!([
            media(20, "same.txt", PICS, 3, T),
            media(25, "same.txt", PICS, 3, T),
            media(26, "keep.txt", PICS, 4, T),
        ]),
    )
    .await;
    changes_succeed(&o2, 7).await;
    let dir = o2.local().join("pics");
    file_at(&dir, "same.txt", b"abc", T);
    file_at(&dir, "keep.txt", b"keep", T);
    let r = run(&o2, sync_args(&dir, Some(None), true), &[]);
    save(
        &o2,
        "upload-dir-dry-run-duplicates.jsonl",
        "sync dry run with --delete where same.txt is in the cloud twice, alike: skipped same with `duplicates` (the extra copy's ids)",
        &r,
    );
    let r = run(&o2, sync_args(&dir, Some(Some(0)), false), &[]);
    save(
        &o2,
        "upload-dir-duplicates.jsonl",
        "the same sync for real (--delete --delete-max 0): the extra copy goes to the trash, `duplicates_trashed`",
        &r,
    );
}

#[tokio::test]
async fn upload_dir_progress() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT)],
        json!([]),
    )
    .await;
    // Each new folder its own ID.
    for (name, id) in [("videos", 8), ("sub", 9)] {
        Mock::given(method("POST"))
            .and(path("/sapi/media/folder"))
            .and(query_param("action", "save"))
            .and(body_has(format!("\"name\":\"{name}\"")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": id})))
            .with_priority(1)
            .mount(&o2.server)
            .await;
    }
    changes_succeed(&o2, 10).await;
    let dir = o2.local().join("videos");
    for (i, n) in ["a.mp4", "sub/b.mp4"].iter().enumerate() {
        upload_ok(&o2, n.rsplit('/').next().unwrap(), 411 + i as u64, 0).await;
        file_at(&dir, n, &bytes(300_000), T);
    }
    let mut args = sync_args(&dir, None, false);
    args.extend(s(&["--bwlimit", BWLIMIT]));
    let r = run(&o2, args, &[]);
    save(
        &o2,
        "upload-dir-progress.jsonl",
        "sync of two 300 KB files with a speed limit: progress events keyed by `rel`, interleaved",
        &r,
    );
}

#[tokio::test]
async fn upload_dir_session_expired() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (PICS, "pics", FOTOS)],
        json!([]),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .respond_with(ResponseTemplate::new(401).set_delay(Duration::from_millis(300)))
        .mount(&o2.server)
        .await;
    let dir = o2.local().join("pics");
    for n in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"] {
        file_at(&dir, n, b"abc", T);
    }
    let r = run(&o2, sync_args(&dir, None, false), &[]);
    save(
        &o2,
        "upload-dir-session-expired.jsonl",
        "sync whose uploads answer 401: every file a failed item with code session_expired, summary not_done (not failed), exit 4",
        &r,
    );
}

#[tokio::test]
async fn upload_dir_delete_refused() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (PICS, "pics", FOTOS)],
        json!([media(20, "a.txt", PICS, 3, T)]),
    )
    .await;
    let dir = o2.local().join("pics");
    std::fs::create_dir_all(&dir).unwrap();
    let r = run(&o2, sync_args(&dir, Some(None), true), &[]);
    save(
        &o2,
        "upload-dir-delete-refused.jsonl",
        "sync dry run with --delete of an empty directory: refused, the message names --delete (the app retries without it), invalid, exit 2",
        &r,
    );
}

#[cfg(unix)]
#[tokio::test]
async fn upload_dir_cancelled() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (PICS, "pics", FOTOS)],
        json!([media(20, "same.txt", PICS, 3, T)]),
    )
    .await;
    upload_ok(&o2, "slow.txt", 421, 60_000).await;
    let dir = o2.local().join("pics");
    file_at(&dir, "same.txt", b"abc", T);
    file_at(&dir, "slow.txt", b"slow", T);
    let args = sync_args(&dir, None, false);
    let child = spawn(&o2, &args);
    wait_for_request(&o2, "/sapi/upload").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = terminate(child, args);
    save(
        &o2,
        "upload-dir-cancelled.jsonl",
        "SIGTERM during a sync: the files done have items, the one in flight none; end cancelled, exit 130",
        &r,
    );
}

// ---------------------------------------------------------------------
// download
// ---------------------------------------------------------------------

#[tokio::test]
async fn download_one() {
    if out_dir().is_none() {
        return;
    }
    for (name, format, scenario) in [
        (
            "download.jsonl",
            Some("--json-lines"),
            "download <id> -o <file> --json-lines: start, item (local absolute, path in the cloud), end",
        ),
        (
            "download.json",
            Some("--json"),
            "download <id> -o <file> --json",
        ),
        (
            "download-no-format.txt",
            None,
            "download <id> -o <file> exactly as the app runs it today (no format): nothing on stdout",
        ),
    ] {
        let o2 = O2::start().await;
        fotos(&o2, json!([media_dl(&o2, 10, "a.txt", FOTOS, 5, T)])).await;
        download_ok(&o2, "a.txt", b"hello", 0).await;
        let target = o2.local().join("dl").join("a.txt");
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        let mut args = s(&["download", "10", "-o", &p(&target)]);
        if let Some(f) = format {
            args.push(f.into());
        }
        let r = run(&o2, args, &[]);
        save(&o2, name, scenario, &r);
    }
}

#[tokio::test]
async fn download_variants() {
    if out_dir().is_none() {
        return;
    }
    // Progress, with the app's speed limit.
    let o2 = O2::start().await;
    fotos(&o2, json!([media_dl(&o2, 11, "v.mp4", FOTOS, 600_000, T)])).await;
    download_ok(&o2, "v.mp4", &bytes(600_000), 0).await;
    let target = o2.local().join("v.mp4");
    let r = run(
        &o2,
        s(&["download", "11", "-o", &p(&target), "--json-lines", "--bwlimit", BWLIMIT]),
        &[],
    );
    save(
        &o2,
        "download-progress.jsonl",
        "a 600 KB download with a speed limit: progress events keyed by `local`",
        &r,
    );

    // A file in parts, by its base path.
    let env = [("O2CLOUD_PART_SIZE", "1000")];
    let o2 = O2::start().await;
    let all = bytes(2500);
    fotos(
        &o2,
        json!([
            media_dl(&o2, 201, "big.bin.001", FOTOS, 1000, T),
            media_dl(&o2, 202, "big.bin.002", FOTOS, 1000, T),
            media_dl(&o2, 203, "big.bin.003", FOTOS, 500, T),
        ]),
    )
    .await;
    download_ok(&o2, "big.bin.001", &all[..1000], 0).await;
    download_ok(&o2, "big.bin.002", &all[1000..2000], 0).await;
    download_ok(&o2, "big.bin.003", &all[2000..], 0).await;
    let target = o2.local().join("big.bin");
    let r = run(
        &o2,
        s(&["download", "/Fotos/big.bin", "-o", &p(&target), "--json-lines"]),
        &env,
    );
    save(
        &o2,
        "download-parts.jsonl",
        "a file in 3 parts downloaded by its base path and joined: ids lists the parts",
        &r,
    );

    // Already there (the app removes its file first).
    let o2 = O2::start().await;
    fotos(&o2, json!([media_dl(&o2, 10, "a.txt", FOTOS, 5, T)])).await;
    download_ok(&o2, "a.txt", b"hello", 0).await;
    let target = file_at(&o2.local(), "a.txt", b"mine", T);
    let r = run(
        &o2,
        s(&["download", "10", "-o", &p(&target), "--json-lines"]),
        &[],
    );
    save(
        &o2,
        "download-exists.jsonl",
        "a download onto a file that is there: refused, conflict, exit 5",
        &r,
    );

    // Not there.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    let target = o2.local().join("x.txt");
    let r = run(
        &o2,
        s(&["download", "999", "-o", &p(&target), "--json-lines"]),
        &[],
    );
    save(
        &o2,
        "download-not-found.jsonl",
        "a download of an ID the account doesn't have: not_found, exit 3",
        &r,
    );

    // Into a folder that is there (2.x).
    let o2 = O2::start().await;
    fotos(&o2, json!([media_dl(&o2, 10, "a.txt", FOTOS, 5, T)])).await;
    download_ok(&o2, "a.txt", b"hello", 0).await;
    let into = o2.local().join("into");
    std::fs::create_dir_all(&into).unwrap();
    let r = run(&o2, s(&["download", "10", "-o", &p(&into), "--json-lines"]), &[]);
    save(
        &o2,
        "download-into-folder.jsonl",
        "download -o <existing folder> (new in 2.0): saved in it under its name",
        &r,
    );
}

#[cfg(unix)]
#[tokio::test]
async fn download_cancelled() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, json!([media_dl(&o2, 10, "a.txt", FOTOS, 5, T)])).await;
    download_ok(&o2, "a.txt", b"hello", 60_000).await;
    let target = o2.local().join("a.txt");
    let args = s(&["download", "10", "-o", &p(&target), "--json-lines"]);
    let child = spawn(&o2, &args);
    wait_for_request(&o2, "/dl/a.txt").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let r = terminate(child, args);
    save(
        &o2,
        "download-cancelled.jsonl",
        "SIGTERM while a download waits for its data: end cancelled, exit 130",
        &r,
    );
}

// ---------------------------------------------------------------------
// download-dir
// ---------------------------------------------------------------------

const SUB: u64 = 3;

/// `/Fotos` in the cloud: a.txt, b.txt, sub/c.txt; `out/Fotos/b.txt`
/// already here (same size and date).
async fn folder_to_download(o2: &O2) -> PathBuf {
    account(
        o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (SUB, "sub", FOTOS)],
        json!([
            media_dl(o2, 10, "a.txt", FOTOS, 3, T),
            media_dl(o2, 11, "b.txt", FOTOS, 2, T),
            media_dl(o2, 12, "c.txt", SUB, 1, T),
        ]),
    )
    .await;
    let out = o2.local().join("out");
    file_at(&out, "Fotos/b.txt", b"bb", T);
    out
}

/// The app's arguments (`download_dir.rs::download_folder`).
fn download_dir_args(out: &Path, extra: &[&str]) -> Vec<String> {
    let mut a = s(&["download-dir", "2", "-o", &p(out), "--json-lines"]);
    a.extend(extra.iter().map(|x| x.to_string()));
    a
}

#[tokio::test]
async fn download_dir_runs() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    let out = folder_to_download(&o2).await;
    download_ok(&o2, "a.txt", b"aaa", 0).await;
    download_ok(&o2, "c.txt", b"c", 0).await;
    let r = run(&o2, download_dir_args(&out, &[]), &[]);
    save(
        &o2,
        "download-dir.jsonl",
        "download-dir as the app runs it: downloaded x2 (rel with the folder's name, local absolute, path in the cloud), skipped same",
        &r,
    );

    let o2 = O2::start().await;
    let out = folder_to_download(&o2).await;
    download_ok(&o2, "a.txt", b"aaa", 0).await;
    download_ok(&o2, "c.txt", b"c", 0).await;
    let mut args = download_dir_args(&out, &[]);
    *args.iter_mut().find(|a| *a == "--json-lines").unwrap() = "--json".into();
    let r = run(&o2, args, &[]);
    save(&o2, "download-dir.json", "the same with --json", &r);

    // c.txt fails.
    let o2 = O2::start().await;
    Mock::given(method("GET"))
        .and(path("/dl/c.txt"))
        .respond_with(ResponseTemplate::new(404).set_body_string("Not Found"))
        .mount(&o2.server)
        .await;
    let out = folder_to_download(&o2).await;
    download_ok(&o2, "a.txt", b"aaa", 0).await;
    let r = run(&o2, download_dir_args(&out, &[]), &[]);
    save(
        &o2,
        "download-dir-failed.jsonl",
        "download-dir where one file answers 404: failed item with error object, partial_failure, exit 6",
        &r,
    );

    // The session expires before the downloads (the URLs by ID: 401).
    let o2 = O2::start().await;
    Mock::given(method("POST"))
        .and(path("/sapi/media"))
        .and(body_string_contains("\"ids\":["))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(1)
        .mount(&o2.server)
        .await;
    let out = folder_to_download(&o2).await;
    let r = run(&o2, download_dir_args(&out, &[]), &[]);
    save(
        &o2,
        "download-dir-session-expired.jsonl",
        "download-dir whose session expires after the listing: the files not started are failed items with code not_done, exit 4",
        &r,
    );
}

#[tokio::test]
async fn download_dir_progress() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    account(
        &o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (SUB, "sub", FOTOS)],
        json!([
            media_dl(&o2, 10, "a.mp4", FOTOS, 300_000, T),
            media_dl(&o2, 11, "b.mp4", SUB, 300_000, T),
        ]),
    )
    .await;
    download_ok(&o2, "a.mp4", &bytes(300_000), 0).await;
    download_ok(&o2, "b.mp4", &bytes(300_000), 0).await;
    let out = o2.local().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let r = run(&o2, download_dir_args(&out, &["--bwlimit", BWLIMIT]), &[]);
    save(
        &o2,
        "download-dir-progress.jsonl",
        "download-dir of two 300 KB files with a speed limit: progress keyed by `rel`, interleaved",
        &r,
    );
}

/// `/Fotos` in the cloud (a.txt, b.txt, sub/c.txt) and, in `out/Fotos`, a
/// stale a.txt, a b.txt newer here, extra.txt and old/x.txt the cloud
/// doesn't have, and a .git never touched (as tests/schema.rs).
async fn local_mirror(o2: &O2) -> PathBuf {
    account(
        o2,
        &[(ROOT, "/", 0), (FOTOS, "Fotos", ROOT), (SUB, "sub", FOTOS)],
        json!([
            media_dl(o2, 10, "a.txt", FOTOS, 3, T),
            media_dl(o2, 11, "b.txt", FOTOS, 2, T),
            media_dl(o2, 12, "c.txt", SUB, 1, T),
        ]),
    )
    .await;
    let out = o2.local().join("out");
    let m = out.join("Fotos");
    file_at(&m, "a.txt", b"ol", T - DAY);
    file_at(&m, "b.txt", b"bbbb", T + DAY);
    file_at(&m, "extra.txt", b"x", T);
    file_at(&m, "old/x.txt", b"xx", T);
    file_at(&m, ".git/config", b"git", T);
    out
}

async fn mounts(o2: &O2) {
    download_ok(o2, "a.txt", b"new", 0).await;
    download_ok(o2, "b.txt", b"bb", 0).await;
    download_ok(o2, "c.txt", b"c", 0).await;
}

#[tokio::test]
async fn download_dir_mirror() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    let out = local_mirror(&o2).await;
    mounts(&o2).await;
    let r = run(&o2, download_dir_args(&out, &["--update"]), &[]);
    save(
        &o2,
        "download-dir-update.jsonl",
        "download-dir --update: updated (old copy into .o2cloud-trash), skipped older, downloaded; summary trash",
        &r,
    );

    let o2 = O2::start().await;
    let out = local_mirror(&o2).await;
    mounts(&o2).await;
    let r = run(
        &o2,
        download_dir_args(&out, &["--update", "--delete", "--dry-run"]),
        &[],
    );
    save(
        &o2,
        "download-dir-update-delete-dry-run.jsonl",
        "download-dir --update --delete --dry-run: what would change, deleted items for local extras (path null, ids []), trash null",
        &r,
    );
    let r = run(&o2, download_dir_args(&out, &["--update", "--delete"]), &[]);
    save(
        &o2,
        "download-dir-update-delete.jsonl",
        "download-dir --update --delete: updated, skipped older, downloaded, local extras deleted (moved into .o2cloud-trash/<time>)",
        &r,
    );

    // c.txt fails: nothing moved aside.
    let o2 = O2::start().await;
    Mock::given(method("GET"))
        .and(path("/dl/c.txt"))
        .respond_with(ResponseTemplate::new(404).set_body_string("Not Found"))
        .mount(&o2.server)
        .await;
    let out = local_mirror(&o2).await;
    download_ok(&o2, "a.txt", b"new", 0).await;
    let r = run(&o2, download_dir_args(&out, &["--update", "--delete"]), &[]);
    save(
        &o2,
        "download-dir-delete-withheld.jsonl",
        "download-dir --update --delete where a download fails: nothing moved aside, delete_withheld, exit 6",
        &r,
    );
}

#[cfg(unix)]
#[tokio::test]
async fn download_dir_cancelled() {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    let out = folder_to_download(&o2).await;
    download_ok(&o2, "a.txt", b"aaa", 60_000).await;
    download_ok(&o2, "c.txt", b"c", 0).await;
    let args = download_dir_args(&out, &[]);
    let child = spawn(&o2, &args);
    wait_for_request(&o2, "/dl/a.txt").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let r = terminate(child, args);
    save(
        &o2,
        "download-dir-cancelled.jsonl",
        "SIGTERM during download-dir: items of the files done, none for the one in flight; end cancelled, exit 130",
        &r,
    );
}

// ---------------------------------------------------------------------
// Since CLI 2.5.0 (generated from tag v2.5.0, `cli25_` tests): folders and
// files by typed ID (`folder:<id>`, `file:<id>`), names the service never
// takes (`.tmp`, 2.4.2; a leading dot and Movistar Cloud's MED-1048,
// 2.4.1), and an upload answered 503 once sent, looked for first (2.3.2)
// ---------------------------------------------------------------------

/// `args` with each folder ID after `--folder` or `-f` typed
/// (`folder:<id>`), as the app sends it since 2.5.0.
fn typed(mut args: Vec<String>) -> Vec<String> {
    for i in 1..args.len() {
        if matches!(args[i - 1].as_str(), "--folder" | "-f")
            && args[i].bytes().all(|b| b.is_ascii_digit())
        {
            args[i] = format!("folder:{}", args[i]);
        }
    }
    args
}

/// An upload of `name` refused as the service refuses a name or an
/// account's upload: a 200 with SAPI's error envelope ("Upload rejected"),
/// which the CLI adds its hint to.
async fn upload_rejected(o2: &O2, name: &str, code: &str, message: &str) {
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .and(body_has(format!("\"name\":\"{name}\"")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "error": {"code": code, "message": message}
        })))
        .mount(&o2.server)
        .await;
}

/// A Movistar Cloud web session (2.3's `service`).
fn movistar_session() -> Value {
    json!({
        "validationkey": KEY,
        "jsessionid": "test-jsessionid",
        "platform": "web",
        "msisdn": "600000000",
        "device_id": "test-device",
        "logged_in_at": 1_700_000_000u64,
        "service": "movistar",
    })
}

#[tokio::test]
async fn cli25_typed_folder_and_file() {
    if out_dir().is_none() {
        return;
    }
    // An upload into a folder by its typed ID, as the app sends it.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_ok(&o2, "a.txt", 160, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, typed(upload_args(&[&a], &["--on-conflict", "fail"])), &[]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    save(&o2, "upload-folder-id.jsonl", "upload into --folder folder:2, as the app sends it: uploaded (exit 0)", &r);

    // A download by the file's typed ID, as the app runs it.
    let o2 = O2::start().await;
    fotos(&o2, json!([media_dl(&o2, 10, "a.txt", FOTOS, 5, T)])).await;
    download_ok(&o2, "a.txt", b"hello", 0).await;
    let to = o2.local().join("dl").join("a.txt");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    let r = run(&o2, s(&["download", "file:10", "-o", &p(&to), "--json"]), &[]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    save(&o2, "download-file-id.json", "download file:10 -o <file> --json, as the app runs it (exit 0)", &r);

    // A file the CLI stored in parts, by its name in its folder given by
    // the folder's typed ID (`folder:2/big.bin`), as the app runs it.
    let env = [("O2CLOUD_PART_SIZE", "1000")];
    let o2 = O2::start().await;
    let all = bytes(2500);
    fotos(
        &o2,
        json!([
            media_dl(&o2, 201, "big.bin.001", FOTOS, 1000, T),
            media_dl(&o2, 202, "big.bin.002", FOTOS, 1000, T),
            media_dl(&o2, 203, "big.bin.003", FOTOS, 500, T),
        ]),
    )
    .await;
    download_ok(&o2, "big.bin.001", &all[..1000], 0).await;
    download_ok(&o2, "big.bin.002", &all[1000..2000], 0).await;
    download_ok(&o2, "big.bin.003", &all[2000..], 0).await;
    let to = o2.local().join("big.bin");
    let r = run(&o2, s(&["download", "folder:2/big.bin", "-o", &p(&to), "--json"]), &env);
    assert_eq!(r.code, 0, "{}", r.stderr);
    assert_eq!(std::fs::read(&to).unwrap(), all);
    save(&o2, "download-parts-folder-id.json", "a file in 3 parts by folder:2/big.bin (its folder's typed ID and its name), downloaded and joined (exit 0)", &r);

    // A folder downloaded by its typed ID, as the app runs it.
    let o2 = O2::start().await;
    let out = folder_to_download(&o2).await;
    download_ok(&o2, "a.txt", b"aaa", 0).await;
    download_ok(&o2, "c.txt", b"c", 0).await;
    let mut args = download_dir_args(&out, &[]);
    args[1] = "folder:2".into();
    let r = run(&o2, args, &[]);
    assert_eq!(r.code, 0, "{}", r.stderr);
    save(&o2, "download-dir-folder-id.jsonl", "download-dir folder:2: the folder by its typed ID, downloaded x2, skipped same (exit 0)", &r);
}

#[tokio::test]
async fn cli25_names_refused() {
    if out_dir().is_none() {
        return;
    }
    // A `.tmp` name: refused before anything is sent.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    let tmp = file_at(&o2.local(), "notas.tmp", b"draft", T);
    let r = run(&o2, typed(upload_args(&[&tmp], &["--on-conflict", "fail"])), &[]);
    assert_ne!(r.code, 0);
    assert!(!o2.requests().await.iter().any(|q| q.starts_with("POST /sapi/upload")));
    save(&o2, "upload-tmp.jsonl", "upload of notas.tmp: refused before sending, the service doesn't take a name ending in .tmp (invalid, exit 2)", &r);

    // A name starting with a dot, refused by the service (COM-1011).
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    upload_rejected(&o2, ".perfil", "COM-1011", "Invalid name").await;
    let dot = file_at(&o2.local(), ".perfil", b"x=1", T);
    let r = run(&o2, typed(upload_args(&[&dot], &["--on-conflict", "fail"])), &[]);
    assert_ne!(r.code, 0);
    save(&o2, "upload-dot-name.jsonl", "upload of .perfil rejected (COM-1011 in an error envelope): the hint says the service doesn't take a name starting with a dot (exit 1)", &r);

    // Movistar Cloud limiting this account's uploads (MED-1048).
    let o2 = O2::start_with(Some(movistar_session())).await;
    fotos(&o2, json!([])).await;
    upload_rejected(&o2, "video.mov", "MED-1048", "Upload size limit").await;
    let mov = file_at(&o2.local(), "video.mov", &bytes(64), T);
    let r = run(&o2, typed(upload_args(&[&mov], &["--on-conflict", "fail"])), &[]);
    assert_ne!(r.code, 0);
    save(&o2, "upload-med-1048-movistar.jsonl", "Movistar Cloud: upload rejected (MED-1048 in an error envelope): the hint says it limits this account's uploads for now (exit 1)", &r);

    // «Sincronizar carpeta» with a `.tmp` in the folder: left out with the
    // files beyond the service's limits, which holds `--delete` back.
    for (name, dry_run, scenario) in [
        ("upload-dir-tmp-dry-run.jsonl", true, "sync dry run (--delete) with a .tmp in the folder: a failed item for it, beyond_limits 1; the deletions it plans are listed (exit 0), though the real run holds them back"),
        ("upload-dir-tmp.jsonl", false, "sync (--delete) with a .tmp in the folder: the rest goes up, the .tmp failed (beyond the limits), nothing moved to the trash (delete_withheld), partial_failure (exit 6)"),
    ] {
        let o2 = O2::start().await;
        let dir = sync_account(&o2).await;
        uploads(&o2).await;
        file_at(&dir, "borrador.tmp", b"draft", T);
        let r = run(&o2, typed(sync_args(&dir, Some(None), dry_run)), &[]);
        save(&o2, name, scenario, &r);
    }
}

#[tokio::test]
async fn cli25_upload_503_looked_for() {
    if out_dir().is_none() {
        return;
    }
    // As `upload_retry_busy`: the upload answered 503 once all of it was
    // sent. 2.3.2 looks for it first (as after a 504), not sending it again.
    let o2 = O2::start().await;
    fotos(&o2, json!([])).await;
    Mock::given(method("POST"))
        .and(path("/sapi/upload"))
        .respond_with(ResponseTemplate::new(503).set_body_string("Service Unavailable"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&o2.server)
        .await;
    upload_ok(&o2, "a.txt", 151, 0).await;
    let a = file_at(&o2.local(), "a.txt", b"hello", T);
    let r = run(&o2, typed(upload_args(&[&a], &["--on-conflict", "fail"])), &[]);
    save(
        &o2,
        "upload-503-not-found.jsonl",
        "the upload answered 503 once sent: a waiting event (unanswered), not found in the folder after waiting, failed (server_error, retryable; exit 7); never sent twice",
        &r,
    );
}

// ---------------------------------------------------------------------
// Since CLI 2.7.1 (generated from tag v2.7.1, `cli271_` tests): files go up
// whole up to 4 GiB, and one between 4000 MiB and that whose parts are
// there, from an older CLI, stays in parts. With the real sizes (no
// `O2CLOUD_PART_SIZE`): the local file is sparse, and at most 1000 bytes
// are sent.
// ---------------------------------------------------------------------

/// The CLI's part size: 4000 MiB.
const PART: u64 = 4000 * 1024 * 1024;

/// A sparse local file of `size` bytes, dated `T`.
fn sparse(o2: &O2, name: &str, size: u64) -> PathBuf {
    let path = o2.local().join(name);
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(size).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_millis(T)).unwrap();
    path
}

/// `upload` as the app runs it, into `folder:2`.
async fn save_271(files: Value, name: &str, policy: &str, size: u64, fixture: &str, what: &str) {
    if out_dir().is_none() {
        return;
    }
    let o2 = O2::start().await;
    fotos(&o2, files).await;
    upload_ok(&o2, &format!("{name}.002"), 212, 0).await;
    let f = sparse(&o2, name, size);
    let r = run(&o2, typed(upload_args(&[&f], &["--on-conflict", policy])), &[]);
    save(&o2, fixture, what, &r);
}

#[tokio::test]
async fn cli271_whole_4_gib_there() {
    save_271(
        json!([media(301, "copia.tar.000", FOTOS, 4096 * 1024 * 1024, T)]),
        "copia.tar.000",
        "fail",
        4096 * 1024 * 1024,
        "upload-4gib-same.jsonl",
        "a file of exactly 4 GiB, there whole: skipped, reason same, one id",
    )
    .await;
}

#[tokio::test]
async fn cli271_old_parts_there() {
    save_271(
        json!([
            media(201, "video.mov.001", FOTOS, PART, T),
            media(202, "video.mov.002", FOTOS, 1000, T),
        ]),
        "video.mov",
        "skip",
        PART + 1000,
        "upload-old-parts-same.jsonl",
        "a file of 4000 MiB + 1000 bytes an older CLI put in parts: skipped, ids lists the parts",
    )
    .await;
}

#[tokio::test]
async fn cli271_old_parts_resumed() {
    save_271(
        json!([media(201, "video.mov.001", FOTOS, PART, T)]),
        "video.mov",
        "skip",
        PART + 1000,
        "upload-old-parts-resume.jsonl",
        "the same with part 1 only: part 2 sent, not the file whole",
    )
    .await;
}

#[tokio::test]
async fn cli271_someones_own_volume_there() {
    save_271(
        json!([
            media(301, "copia.tar", FOTOS, PART + 1000, T),
            media(302, "copia.tar.001", FOTOS, 4096 * 1024 * 1024, T),
        ]),
        "copia.tar",
        "fail",
        PART + 1000,
        "upload-own-volume-same.jsonl",
        "a file of 4000 MiB + 1000 bytes there whole, next to someone's own 4 GiB `.001`: one id",
    )
    .await;
}
