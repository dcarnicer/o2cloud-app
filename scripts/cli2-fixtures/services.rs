// Generator of the CLI 2.3.0 schema-2 fixtures in
// src-tauri/tests/fixtures/cli2/ for what 2.3.0 adds and the app reads:
// the service (O2 Cloud or Movistar Cloud, experimental) in `status`,
// `login` and `capabilities`, a run for the other service than the
// session's, and `faces` (see MANIFEST.md there). It is
// an integration test of the o2cloud CLI, not of this app: it runs the
// CLI's debug build against the mock server of the CLI's own tests
// (tests/common), never the real O2 Cloud or Movistar Cloud, the real
// session or the keychain.
//
// To regenerate:
//
//   git clone https://github.com/danielperez9430/o2cloud-cli /tmp/o2cli
//   cd /tmp/o2cli && git checkout v2.3.0   # v2.5.0 for the `cli25_` test
//   cp /path/to/o2cloud-app/scripts/cli2-fixtures/services.rs tests/zz_services.rs
//   O2APP_FIXTURES_OUT=/path/to/o2cloud-app/src-tauri/tests/fixtures/cli2 \
//     cargo test --test zz_services -- --test-threads=1
//
// Debug build only (`cargo test` without `--release`): the harness refuses
// a binary without the test switch. O2APP_FIXTURES_LOG=<file> also writes
// one tab-separated line per fixture (name, exit code, args, scenario).

//! Schema-2 fixtures of CLI 2.3.0 for o2cloud-app: `status`, `login` and
//! `capabilities` with the service, a run for the other service, and
//! `faces`.
//!
//! Each test mounts the few answers its commands need on the mock server
//! of `tests/common` (loopback, a temporary config and cache dir,
//! `O2CLOUD_KEYCHAIN=0`), runs the debug binary and writes its stdout,
//! normalized, to `$O2APP_FIXTURES_OUT/<name>`. Without that variable every
//! test does nothing.
//!
//! Normalization, as `reads.rs` does (field order, nulls and the compact
//! form stay as printed):
//! - the temporary dir (as given and canonical) -> `/fixture`;
//! - the mock's base URL -> the service's (`https://cloud.o2online.es` or
//!   `https://micloud.movistar.es`);
//! - run IDs -> `"run":"00000000"`;
//! - the `since` of a session a login of the test made (its time) ->
//!   `2026-12-09T10:00:00Z`.
#![cfg(debug_assertions)]

mod common;

use std::path::PathBuf;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

const O2_URL: &str = "https://cloud.o2online.es";
const MOVISTAR_URL: &str = "https://micloud.movistar.es";
/// A login's time, fixed.
const LOGIN_TIME: &str = "2026-12-09T10:00:00Z";

/// A stored web session; `service` as 2.3 writes it (none: O2 Cloud's,
/// as every session from before 2.3).
fn session(service: Option<&str>) -> Value {
    let mut s = json!({
        "validationkey": KEY,
        "jsessionid": "test-jsessionid",
        "platform": "web",
        "msisdn": "600000000",
        "device_id": "test-device",
        "logged_in_at": 1_700_000_000u64,
    });
    if let Some(service) = service {
        s["service"] = json!(service);
    }
    s
}

fn ok(v: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(v)
}

/// What `status`, `login` and the session check of other commands ask:
/// the session (`profile/role`), the phone (`profile`), the storage space
/// and the folder list.
async fn account(o2: &O2) {
    Mock::given(method("GET"))
        .and(path("/sapi/profile/role"))
        .respond_with(ok(json!({"data": {}})))
        .mount(&o2.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sapi/profile"))
        .and(query_param("action", "get"))
        .respond_with(ok(json!({
            "data": {"user": {"phones": [{"phonenumber": "34600000000"}]}}
        })))
        .mount(&o2.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/sapi/media"))
        .and(query_param("action", "get-storage-space"))
        .respond_with(ok(json!({"data": {
            "quota": 1_099_511_627_776u64, "used": 5_002_269_872u64,
            "free": 1_094_509_357_904u64, "softdeleted": 2_650_000u64,
        }})))
        .mount(&o2.server)
        .await;
    o2.folders(&[(1, "/", 0), (2, "Fotos", 1)]).await;
    o2.changes().await;
}

/// `GET /sapi/features`: face recognition is `status` (none: the account
/// doesn't list it), `times` times, then the next mock mounted answers.
async fn features(o2: &O2, status: Option<&str>, times: Option<u64>) {
    let mut list = vec![json!({"name": "tagging", "status": "active"})];
    if let Some(status) = status {
        list.push(json!({"name": "facerecognition", "status": status, "deactivatablebyuser": false}));
    }
    let mock = Mock::given(method("GET"))
        .and(path("/sapi/features"))
        .respond_with(ok(json!({"data": {"features": list}})));
    match times {
        Some(n) => mock.up_to_n_times(n).mount(&o2.server).await,
        None => mock.mount(&o2.server).await,
    }
}

/// `POST /sapi/features/facerecognition?action=<action>`, and the profile
/// property the website sets when it turns it on.
async fn switch(o2: &O2, action: &'static str) {
    Mock::given(method("POST"))
        .and(path("/sapi/features/facerecognition"))
        .and(query_param("action", action))
        .respond_with(ok(json!({"data": {}})))
        .mount(&o2.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/sapi/profile/properties"))
        .and(query_param("action", "set"))
        .respond_with(ok(json!({"data": {}})))
        .mount(&o2.server)
        .await;
}

/// Every SAPI request answered 401: a web session that has ended.
async fn expired(o2: &O2) {
    Mock::given(wiremock::matchers::path_regex("^/sapi/"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&o2.server)
        .await;
}

/// How many requests changed something (turned a feature on or off).
async fn switches(o2: &O2) -> usize {
    o2.server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().starts_with("/sapi/features/"))
        .count()
}

// ---------------------------------------------------------------------
// Running and writing
// ---------------------------------------------------------------------

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("O2APP_FIXTURES_OUT").map(PathBuf::from)
}

fn skip() -> bool {
    if out_dir().is_none() {
        eprintln!("O2APP_FIXTURES_OUT not set: nothing written");
        return true;
    }
    false
}

/// `"run":"<id>"` -> `"run":"00000000"`.
fn fixed_runs(text: &str) -> String {
    let key = "\"run\":\"";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(key) {
        out.push_str(&rest[..i + key.len()]);
        rest = &rest[i + key.len()..];
        let end = rest.find('"').unwrap_or(rest.len());
        out.push_str("00000000");
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn normalize(o2: &O2, base: &str, text: &str) -> String {
    let mut t = text.to_string();
    let given = o2.dir.path().display().to_string();
    let canonical = std::fs::canonicalize(o2.dir.path())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| given.clone());
    let mut dirs = vec![canonical, given];
    dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
    for d in dirs {
        t = t.replace(&d, "/fixture");
    }
    t = t.replace(&o2.server.uri(), base);
    fixed_runs(&t)
}

/// The `since` of a session made by a login of this run (today's), fixed;
/// that of a session the test stored (2023) stays.
fn fixed_since(text: &str) -> String {
    let today = {
        let out = std::process::Command::new("date")
            .args(["-u", "+%Y-%m-%dT"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return text.to_string();
    };
    match v["items"][0]["since"].as_str() {
        Some(since) if since.starts_with(&today) => text.replace(since, LOGIN_TIME),
        _ => text.to_string(),
    }
}

/// A fixture to write: its file name, the scenario it shows, and the
/// service whose URL the mock's stands for.
struct Fix<'a> {
    name: &'a str,
    scenario: &'a str,
    base: &'a str,
}

fn fx<'a>(name: &'a str, scenario: &'a str) -> Fix<'a> {
    Fix {
        name,
        scenario,
        base: O2_URL,
    }
}

fn movistar<'a>(name: &'a str, scenario: &'a str) -> Fix<'a> {
    Fix {
        name,
        scenario,
        base: MOVISTAR_URL,
    }
}

/// Run `o2cloud args` (with `vars`) in `o2`, write its stdout as
/// `fix.name`, and return it (normalized) with the exit code.
fn run(o2: &O2, fix: Fix, args: &[&str], vars: &[(&str, &str)]) -> (String, i32) {
    let mut cmd = o2.cmd();
    cmd.env("O2CLOUD_KEYCHAIN", "0");
    for (k, v) in vars {
        cmd.env(k, v);
    }
    let out = cmd.args(args).output().unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = fixed_since(&normalize(o2, fix.base, &String::from_utf8_lossy(&out.stdout)));
    for line in text.lines() {
        serde_json::from_str::<Value>(line).unwrap_or_else(|e| {
            panic!("{}: not JSON ({e}): {line}\nstderr: {}", fix.name, stderr(&out))
        });
    }
    if let Some(dir) = out_dir() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(fix.name), &text).unwrap();
        if let Some(log) = std::env::var_os("O2APP_FIXTURES_LOG") {
            use std::io::Write;
            let env: Vec<String> = vars
                .iter()
                .map(|(k, _)| format!("{k}=…"))
                .collect();
            let shown = [env, args.iter().map(|a| a.to_string()).collect()].concat();
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .unwrap();
            writeln!(f, "{}\t{}\t{}\t{}", fix.name, code, shown.join(" "), fix.scenario).unwrap();
        }
    }
    eprintln!("{} (exit {code}): {}", fix.name, stderr(&out));
    (text, code)
}

const COOKIES: [(&str, &str); 2] = [
    ("O2CLOUD_JSESSIONID", "fixture-jsessionid"),
    ("O2CLOUD_VALIDATIONKEY", "fixture-validationkey"),
];

// ---------------------------------------------------------------------
// The service: capabilities, status and login
// ---------------------------------------------------------------------

#[tokio::test]
async fn services_status_and_login() {
    if skip() {
        return;
    }
    // What this CLI can do: `faces` among the commands, `services` among
    // the features.
    let o2 = O2::start_with(None).await;
    let (text, _) = run(&o2, fx("capabilities-2.3.json", "CLI 2.3.0: `faces`, and `services` among the features"), &["capabilities", "--json"], &[]);
    assert!(text.contains("\"services\"") && text.contains("\"faces\""), "{text}");

    // A session from before 2.3 (no service): O2 Cloud's. Then the app's
    // login to Movistar Cloud with the cookies of its login window, a
    // status with no flag (the session's service), a logout and a login
    // to O2 Cloud again, with no flag.
    let o2 = O2::start_with(Some(session(None))).await;
    account(&o2).await;
    let (text, _) = run(&o2, fx("status-o2.json", "CLI 2.3.0: an O2 Cloud session (from before 2.3), active: `service` o2"), &["status", "--json"], &[]);
    assert!(text.contains("\"service\":\"o2\""), "{text}");
    let (text, code) = run(
        &o2,
        movistar("login-movistar.json", "CLI 2.3.0: `--service movistar login` with the login window's cookies in the environment, as the app does; replaces the O2 Cloud session"),
        &["--service", "movistar", "login", "--json"],
        &COOKIES,
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"service\":\"movistar\""), "{text}");
    assert_eq!(o2.saved_session().unwrap()["service"], "movistar");
    let (text, _) = run(&o2, movistar("status-movistar.json", "CLI 2.3.0: the Movistar Cloud session, active, with no `--service`: the session's"), &["status", "--json"], &[]);
    assert!(text.contains("\"service\":\"movistar\""), "{text}");
    run(&o2, movistar("logout-movistar.json", "CLI 2.3.0: logout of the Movistar Cloud session"), &["logout", "--json"], &[]);
    let (text, code) = run(
        &o2,
        fx("login-o2.json", "CLI 2.3.0: `login` with no `--service` and the cookies in the environment, after the logout: O2 Cloud"),
        &["login", "--json"],
        &COOKIES,
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"service\":\"o2\""), "{text}");

    // An expired Movistar Cloud session: `status` says which service it
    // was for.
    let o2 = O2::start_with(Some(session(Some("movistar")))).await;
    expired(&o2).await;
    let (text, _) = run(&o2, movistar("status-movistar-expired.json", "CLI 2.3.0: a stored Movistar Cloud web session the service answers 401 to"), &["status", "--json"], &[]);
    assert!(text.contains("\"session\":\"expired\""), "{text}");
}

// ---------------------------------------------------------------------
// A run for the other service than the session's
// ---------------------------------------------------------------------

/// How many requests reached the service.
async fn requests(o2: &O2) -> usize {
    o2.server.received_requests().await.unwrap().len()
}

#[tokio::test]
async fn a_run_for_the_other_service() {
    if skip() {
        return;
    }
    // The app runs a queued job's commands with `--service <the job's>`. A
    // session of the other service is refused before anything is sent
    // (auth_failed, exit 4), and left as it was: the CLI neither switches
    // to the run's service nor logs out.
    for (session_service, run_service, name, fix) in [
        (None, "movistar", "ls-other-service.json", fx as for<'a> fn(&'a str, &'a str) -> Fix<'a>),
        (Some("movistar"), "o2", "ls-other-service-movistar.json", movistar),
    ] {
        let o2 = O2::start_with(Some(session(session_service))).await;
        account(&o2).await;
        let before = o2.saved_session();
        let scenario = format!(
            "CLI 2.3.0: `--service {run_service} ls --json` with a session of the other service: refused (auth_failed, exit 4), nothing sent, the session kept"
        );
        let (text, code) = run(&o2, fix(name, &scenario), &["--service", run_service, "ls", "--json"], &[]);
        assert_eq!(code, 4, "{text}");
        assert!(text.contains("\"code\":\"auth_failed\""), "{text}");
        assert!(text.contains("the session is for ") && text.contains("and this run is for "), "{text}");
        assert_eq!(requests(&o2).await, 0);
        assert_eq!(o2.saved_session(), before);
        // With no flag, the session's service: still there, and active.
        let out = o2.cmd().env("O2CLOUD_KEYCHAIN", "0").args(["status", "--json"]).output().unwrap();
        let status = String::from_utf8_lossy(&out.stdout);
        assert!(status.contains("\"session\":\"active\""), "{status}");
        assert_eq!(o2.saved_session(), before);
    }

    // `status` for the other service says nothing of the session there is
    // (2.3.0: no session; since 2.3.2 an error, `auth_failed`), why the app
    // never says `--service` to `status`.
    let o2 = O2::start_with(Some(session(None))).await;
    account(&o2).await;
    let before = o2.saved_session();
    let (text, _) = run(&o2, movistar("status-other-service.json", "`--service movistar status --json` with an O2 Cloud session (2.3.0: not logged in; since 2.3.2: refused, auth_failed, exit 4)"), &["--service", "movistar", "status", "--json"], &[]);
    assert!(!text.contains("\"session\":\"active\""), "{text}");
    assert_eq!(o2.saved_session(), before);

    // A login whose cookies the service refuses: auth_failed (exit 4), and
    // the session there was stays as it was.
    let o2 = O2::start_with(Some(app_session())).await;
    expired(&o2).await;
    let before = o2.saved_session();
    let (text, code) = run(&o2, fx("login-refused.json", "CLI 2.3.0: `--service o2 login --json` with cookies the service refuses (401): auth_failed, exit 4; the session there was kept"), &["--service", "o2", "login", "--json"], &COOKIES);
    assert_eq!(code, 4, "{text}");
    assert!(text.contains("\"code\":\"auth_failed\""), "{text}");
    assert_eq!(o2.saved_session(), before);
}

// ---------------------------------------------------------------------
// A session that renews itself (the CLI's «app» login)
// ---------------------------------------------------------------------

/// The token the CLI's mobile-app login keeps, as its own tests make it
/// (`tests/cli.rs`): it carries a refresh token, so the session renews
/// itself. No OAuth client is stored or needed to renew it.
fn app_token() -> String {
    use base64::Engine;
    let token = json!({"data": {"refreshtoken": "test-refresh", "pat": "x"}});
    base64::engine::general_purpose::STANDARD.encode(token.to_string())
}

fn app_session() -> Value {
    json!({
        "validationkey": KEY,
        "jsessionid": "test-jsessionid",
        "access_token": app_token(),
        "platform": "app",
        "msisdn": "600000000",
        "device_id": "test-device",
        "logged_in_at": 1_700_000_000u64,
    })
}

/// The old key refused (the session expired), everywhere `status` and a
/// command look; the renewal (`POST /sapi/login/oauth?action=login`, with the
/// stored token) answered with `renewal`, and the renewed key accepted.
async fn expired_app_session(o2: &O2, renewal: ResponseTemplate) {
    for (m, p) in [("GET", "/sapi/profile/role"), ("POST", "/sapi/media/folder")] {
        Mock::given(method(m))
            .and(path(p))
            .and(query_param("validationkey", KEY))
            .respond_with(ResponseTemplate::new(401))
            .with_priority(1)
            .mount(&o2.server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/sapi/login/oauth"))
        .and(query_param("action", "login"))
        .respond_with(renewal)
        .mount(&o2.server)
        .await;
}

#[tokio::test]
async fn a_session_that_renews_itself() {
    if skip() {
        return;
    }
    // Expired, and renewed by the next command: `status` says it expired
    // (and renews silently), `faces` renews it and answers, `status` then
    // says it is active.
    let o2 = O2::start_with(Some(app_session())).await;
    expired_app_session(
        &o2,
        ok(json!({"data": {"jsessionid": "renewed-jsessionid", "validationkey": "renewed-key"}})),
    )
    .await;
    account(&o2).await;
    features(&o2, Some("active"), None).await;
    let (text, _) = run(&o2, fx("status-app-expired.json", "CLI 2.3.0: a session of the CLI's app login (it renews itself), expired: the next command renews it"), &["status", "--json"], &[]);
    assert!(text.contains("\"renews_silently\":true") && text.contains("\"session\":\"expired\""), "{text}");
    let (text, code) = run(&o2, fx("faces-app-renewed.json", "CLI 2.3.0: `faces` with that expired session: renewed silently, then answered"), &["faces", "--json"], &[]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(o2.saved_session().unwrap()["validationkey"], "renewed-key");
    let (text, _) = run(&o2, fx("status-app-renewed.json", "CLI 2.3.0: right after: the renewed session, active"), &["status", "--json"], &[]);
    assert!(text.contains("\"session\":\"active\""), "{text}");

    // The renewal refused: the command says the session ended, and the
    // stored session (and what `status` says of it) stays as it was.
    let o2 = O2::start_with(Some(app_session())).await;
    expired_app_session(&o2, ResponseTemplate::new(401)).await;
    account(&o2).await;
    features(&o2, Some("active"), None).await;
    let status = || {
        let out = o2.cmd().env("O2CLOUD_KEYCHAIN", "0").args(["status", "--json"]).output().unwrap();
        normalize(&o2, O2_URL, &String::from_utf8_lossy(&out.stdout))
    };
    let before = status();
    assert!(before.contains("\"renews_silently\":true") && before.contains("\"session\":\"expired\""), "{before}");
    let (_, code) = run(&o2, fx("faces-app-renewal-refused.json", "CLI 2.3.0: `faces` with that expired session, its renewal refused (401): session_expired, exit 4"), &["faces", "--json"], &[]);
    assert_eq!(code, 4);
    assert_eq!(status(), before, "status after a refused renewal");
}

// ---------------------------------------------------------------------
// faces
// ---------------------------------------------------------------------

#[tokio::test]
async fn faces_states() {
    if skip() {
        return;
    }
    for (name, status, scenario) in [
        ("faces-on.json", Some("active"), "face recognition on (SAPI `active`)"),
        ("faces-off.json", Some("activatable"), "face recognition off (`activatable`)"),
        ("faces-turning-on.json", Some("activating"), "turning on: going through the photos (`activating`)"),
        ("faces-not-offered.json", Some("notactivatable"), "not offered to this account (`notactivatable`)"),
        ("faces-not-listed.json", None, "the account doesn't list the feature: not offered"),
        ("faces-other-state.json", Some("deactivating"), "a status the CLI has no word for: passed on as it is"),
    ] {
        let o2 = O2::start().await;
        account(&o2).await;
        features(&o2, status, None).await;
        run(&o2, fx(name, &format!("CLI 2.3.0: `faces`, {scenario}")), &["faces", "--json"], &[]);
        assert_eq!(switches(&o2).await, 0);
    }
}

#[tokio::test]
async fn faces_on_and_off() {
    if skip() {
        return;
    }
    // On: it was off; the service then says it is turning on.
    let o2 = O2::start().await;
    account(&o2).await;
    features(&o2, Some("activatable"), Some(1)).await;
    features(&o2, Some("activating"), None).await;
    switch(&o2, "activate").await;
    let (text, code) = run(&o2, fx("faces-turn-on.json", "CLI 2.3.0: `faces on` when off: turned on, now turning on"), &["faces", "on", "--json"], &[]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(switches(&o2).await, 1);

    // On, when it already is: nothing sent.
    let o2 = O2::start().await;
    account(&o2).await;
    features(&o2, Some("active"), None).await;
    run(&o2, fx("faces-turn-on-already.json", "CLI 2.3.0: `faces on` when on: nothing changes"), &["faces", "on", "--json"], &[]);
    assert_eq!(switches(&o2).await, 0);

    // On, where it isn't offered: refused.
    let o2 = O2::start().await;
    account(&o2).await;
    features(&o2, Some("notactivatable"), None).await;
    let (_, code) = run(&o2, fx("faces-turn-on-not-offered.json", "CLI 2.3.0: `faces on` where it isn't offered: refused (invalid, exit 2)"), &["faces", "on", "--json"], &[]);
    assert_eq!(code, 2);
    assert_eq!(switches(&o2).await, 0);

    // Off, confirmed with -y (as the app does after asking): the people
    // and their names are deleted in the service.
    let o2 = O2::start().await;
    account(&o2).await;
    features(&o2, Some("active"), Some(1)).await;
    features(&o2, Some("activatable"), None).await;
    switch(&o2, "deactivate").await;
    let (text, code) = run(&o2, fx("faces-turn-off.json", "CLI 2.3.0: `faces off -y` when on: turned off"), &["faces", "off", "-y", "--json"], &[]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(switches(&o2).await, 1);

    // Off without -y and without a terminal: refused, nothing sent.
    let o2 = O2::start().await;
    account(&o2).await;
    features(&o2, Some("active"), None).await;
    let (_, code) = run(&o2, fx("faces-turn-off-unconfirmed.json", "CLI 2.3.0: `faces off` without -y and without a terminal: refused (invalid, exit 2), nothing sent"), &["faces", "off", "--json"], &[]);
    assert_eq!(code, 2);
    assert_eq!(switches(&o2).await, 0);

    // The session has ended.
    let o2 = O2::start().await;
    expired(&o2).await;
    let (_, code) = run(&o2, fx("faces-session-expired.json", "CLI 2.3.0: `faces` with a web session the service answers 401 to (exit 4)"), &["faces", "--json"], &[]);
    assert_eq!(code, 4);
}

// ---------------------------------------------------------------------
// Since CLI 2.3.2 (generated from tag v2.5.0): `status` with a session it
// can't read is an error, no longer "not logged in" (commands.rs
// `fetch_session_status`; the front doesn't take it for a logout)
// ---------------------------------------------------------------------

#[tokio::test]
async fn cli25_status_of_a_session_unread() {
    if skip() {
        return;
    }
    // The session's file damaged: not JSON any more.
    let o2 = O2::start_with(None).await;
    std::fs::create_dir_all(o2.config_dir()).unwrap();
    std::fs::write(o2.config_dir().join("auth.json"), "{\"validationkey\": ").unwrap();
    let (text, code) = run(&o2, fx("status-session-damaged.json", "CLI 2.5.0: `status --json` with the session's file damaged: an error (config, exit 1), not \"not logged in\""), &["status", "--json"], &[]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("\"code\":\"config\""), "{text}");
    // No session at all is still "not logged in", as 2.2.0 wrote it
    // (`status-logged-out.json`).
    let o2 = O2::start_with(None).await;
    let out = o2.cmd().env("O2CLOUD_KEYCHAIN", "0").args(["status", "--json"]).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"logged_in\":false"));
}
