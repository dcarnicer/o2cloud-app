// Generator of the CLI 2.3.0 schema-2 fixtures in
// src-tauri/tests/fixtures/cli2/ for the changes to people the app makes
// (Personas: `labels rename|merge|add|remove|cover`), run with the very
// arguments the app builds (`people::LabelChange::args`, with `--service`
// first as `cli::for_service` puts it): options first, then `--`, then
// the label and what the user typed, so a name that starts with `-` is
// never read as an option (see MANIFEST.md there). It is an integration
// test of the o2cloud CLI, not of this app: it runs the CLI's debug build
// against the mock server of the CLI's own tests (tests/common), never
// the real O2 Cloud or Movistar Cloud, the real session or the keychain.
//
// To regenerate:
//
//   git clone https://github.com/danielperez9430/o2cloud-cli /tmp/o2cli
//   cd /tmp/o2cli && git checkout v2.3.0
//   cp /path/to/o2cloud-app/scripts/cli2-fixtures/people.rs tests/zz_people.rs
//   O2APP_FIXTURES_OUT=/path/to/o2cloud-app/src-tauri/tests/fixtures/cli2 \
//     cargo test --test zz_people -- --test-threads=1
//
// Debug build only (`cargo test` without `--release`): the harness refuses
// a binary without the test switch. O2APP_FIXTURES_LOG=<file> also writes
// one tab-separated line per fixture (name, exit code, args, scenario).
// Without O2APP_FIXTURES_OUT the tests still run and check what the CLI
// sent, writing nothing.

//! Schema-2 fixtures of CLI 2.3.0 for o2cloud-app: a person named (a name
//! that starts with `-`, and none), two people merged, photos moved to
//! another person (added there, then taken out here), a cover, and a
//! change refused for being of the other service's account.
//!
//! The mock answers `POST /sapi/label?action=get` with the account's
//! labels (as `tests/labels.rs` does: the same IDs as `reads.rs`' account,
//! people `201` without a name and `202` `Persona 1`, place `203` `Vigo`)
//! and every change with `{}`. It doesn't keep what a change did: each
//! summary's `label` is the label as the mock still lists it.
//!
//! Normalization, as `reads.rs` does: run IDs -> `"run":"00000000"` (no
//! fixture here has a path or a URL).
#![cfg(debug_assertions)]

mod common;

use std::path::PathBuf;

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, ResponseTemplate};

/// A stored web session; `service` as 2.3 writes it (none: O2 Cloud's).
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

/// Two people (one without a name) and a place, as `label?action=get`
/// lists them.
async fn labels(o2: &O2) {
    Mock::given(method("POST"))
        .and(path("/sapi/label"))
        .and(query_param("action", "get"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": {"more": false, "labels": [
                {"labelid": 201, "name": null, "origin": "face", "items": [101, 102], "coverid": 101,
                 "cover": {"id": 101, "boundary": {
                     "upperleft": {"x": 40.0, "y": 20.0}, "lowerright": {"x": 55.0, "y": 42.5}}}},
                {"labelid": 202, "name": "Persona 1", "origin": "face", "items": [103], "coverid": 103},
                {"labelid": 203, "name": "Vigo", "origin": "geolocalized", "items": [101, 103]}
            ]}
        })))
        .mount(&o2.server)
        .await;
    for action in ["save", "merge", "add-item", "remove-item", "set-cover"] {
        Mock::given(method("POST"))
            .and(path("/sapi/label"))
            .and(query_param("action", action))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {}})))
            .mount(&o2.server)
            .await;
    }
}

/// The bodies of the `action` requests sent.
async fn sent(o2: &O2, action: &str) -> Vec<Value> {
    o2.server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| {
            r.url.path() == "/sapi/label"
                && r.url.query_pairs().any(|(k, v)| k == "action" && v == action)
        })
        .map(|r| serde_json::from_slice(&r.body).unwrap())
        .collect()
}

// ---------------------------------------------------------------------
// Running and writing
// ---------------------------------------------------------------------

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("O2APP_FIXTURES_OUT").map(PathBuf::from)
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

/// Run `o2cloud args` in `o2`, write its stdout as `name` (if asked to),
/// and return it (normalized) with the exit code.
fn run(o2: &O2, name: &str, scenario: &str, args: &[&str]) -> (String, i32) {
    let out = o2
        .cmd()
        .env("O2CLOUD_KEYCHAIN", "0")
        .args(args)
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = fixed_runs(&String::from_utf8_lossy(&out.stdout));
    for line in text.lines() {
        serde_json::from_str::<Value>(line)
            .unwrap_or_else(|e| panic!("{name}: not JSON ({e}): {line}\nstderr: {}", stderr(&out)));
    }
    if let Some(dir) = out_dir() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), &text).unwrap();
        if let Some(log) = std::env::var_os("O2APP_FIXTURES_LOG") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .unwrap();
            writeln!(f, "{name}\t{code}\t{}\t{scenario}", args.join(" ")).unwrap();
        }
    }
    eprintln!("{name} (exit {code}): {}", stderr(&out));
    (text, code)
}

// ---------------------------------------------------------------------
// Personas: names, merges, photos moved, covers
// ---------------------------------------------------------------------

#[tokio::test]
async fn people_as_the_app_changes_them() {
    let o2 = O2::start_with(Some(session(None))).await;
    labels(&o2).await;

    // A name that starts with `-`, after `--`: a name, not an option.
    let (text, code) = run(
        &o2,
        "labels-rename-dash.json",
        "CLI 2.3.0: naming a person with a name that starts with `-`, after `--`, as the app does",
        &["--service", "o2", "labels", "rename", "--json", "--", "201", "-Persona 3"],
    );
    assert_eq!(code, 0, "{text}");
    // No name: back to none (null), as O2 has a person it didn't name.
    let (text, code) = run(
        &o2,
        "labels-rename-none.json",
        "CLI 2.3.0: a person's name taken away (an empty name)",
        &["--service", "o2", "labels", "rename", "--json", "--", "201", ""],
    );
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        sent(&o2, "save").await,
        [
            json!({"data": {"labelid": 201, "name": "-Persona 3"}}),
            json!({"data": {"labelid": 201, "name": null}}),
        ]
    );

    let (text, code) = run(
        &o2,
        "labels-merge-people.json",
        "CLI 2.3.0: a person merged into another, `--into` before `--`",
        &["--service", "o2", "labels", "merge", "--into", "201", "--json", "--", "202"],
    );
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        sent(&o2, "merge").await,
        [json!({"data": {"labelids": [202, 201], "to": 201}})]
    );

    // «Es otra persona…»: into the other one first, then out of this one.
    let (text, code) = run(
        &o2,
        "labels-add-person.json",
        "CLI 2.3.0: a photo of person 201 added to person 202 (the first half of moving it)",
        &["--service", "o2", "labels", "add", "--json", "--", "202", "101"],
    );
    assert_eq!(code, 0, "{text}");
    let (text, code) = run(
        &o2,
        "labels-remove-person.json",
        "CLI 2.3.0: the photo taken out of person 201 (the second half; also «No es esta persona»)",
        &["--service", "o2", "labels", "remove", "--json", "--", "201", "101"],
    );
    assert_eq!(code, 0, "{text}");
    let (text, code) = run(
        &o2,
        "labels-remove-not-in.json",
        "CLI 2.3.0: taking out a photo the person doesn't have: not_found (exit 3), nothing sent",
        &["--service", "o2", "labels", "remove", "--json", "--", "201", "999"],
    );
    assert_eq!(code, 3, "{text}");
    assert_eq!(sent(&o2, "add-item").await, [json!({"data": {"items": [101], "labelid": 202}})]);
    assert_eq!(sent(&o2, "remove-item").await, [json!({"data": {"items": [101], "labelid": 201}})]);

    let (text, code) = run(
        &o2,
        "labels-cover-person.json",
        "CLI 2.3.0: one of a person's photos as its cover",
        &["--service", "o2", "labels", "cover", "--json", "--", "201", "102"],
    );
    assert_eq!(code, 0, "{text}");
    assert_eq!(sent(&o2, "set-cover").await, [json!({"data": {"labelid": 201, "coverid": 102}})]);
}

#[tokio::test]
async fn people_of_the_other_service() {
    // A Movistar Cloud session: a change for it goes through...
    let o2 = O2::start_with(Some(session(Some("movistar")))).await;
    labels(&o2).await;
    let (text, code) = run(
        &o2,
        "labels-rename-movistar.json",
        "CLI 2.3.0: naming a person in Movistar Cloud (`--service movistar`, its session)",
        &["--service", "movistar", "labels", "rename", "--json", "--", "202", "Persona 4"],
    );
    assert_eq!(code, 0, "{text}");
    // ...and one for O2 Cloud's account is refused before anything is
    // sent (auth_failed, exit 4): a merge of one account's people never
    // reaches the other's.
    let (text, code) = run(
        &o2,
        "labels-merge-other-service.json",
        "CLI 2.3.0: `--service o2 labels merge …` with a Movistar Cloud session: refused (auth_failed, exit 4), nothing sent",
        &["--service", "o2", "labels", "merge", "--into", "201", "--json", "--", "202"],
    );
    assert_eq!(code, 4, "{text}");
    assert!(text.contains("the session is for ") && text.contains("and this run is for "), "{text}");
    assert!(sent(&o2, "merge").await.is_empty());
    assert_eq!(sent(&o2, "save").await.len(), 1);
}
