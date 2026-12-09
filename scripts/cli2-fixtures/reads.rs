// Generator of the CLI 2.2.0 schema-2 fixtures in
// src-tauri/tests/fixtures/cli2/ for the commands that aren't transfers
// (see MANIFEST.md there). It is an integration test of the o2cloud CLI,
// not of this app: it runs the CLI's debug build against the mock O2
// Cloud of the CLI's own tests (tests/common), never the real service,
// the real session or the keychain.
//
// To regenerate:
//
//   git clone https://github.com/danielperez9430/o2cloud-cli /tmp/o2cli
//   cd /tmp/o2cli && git checkout v2.2.0
//   cp /path/to/o2cloud-app/scripts/cli2-fixtures/reads.rs tests/zz_fixtures.rs
//   O2APP_FIXTURES_OUT=/path/to/o2cloud-app/src-tauri/tests/fixtures/cli2 \
//     cargo test --test zz_fixtures -- --test-threads=1
//
// Debug build only (`cargo test` without `--release`): the harness refuses
// a binary without the test switch. O2APP_FIXTURES_LOG=<file> also writes
// one tab-separated line per fixture (name, exit code, args, scenario).
//
// The `cli23_` tests need tag v2.3.0 or later, the `cli25_` ones v2.5.0:
// `git checkout v2.5.0`, then `cargo test --test zz_fixtures cli25_ --
// --test-threads=1`.

//! Schema-2 fixtures for o2cloud-app: what `o2cloud --json` prints for
//! every command the app runs that isn't a transfer (status, quota,
//! listings, trash, links, folder and file actions, labels, fix,
//! debug-report, du), run against the mock O2 Cloud of `tests/common`.
//!
//! Not a test of the CLI: a generator. Each `#[tokio::test]` sets up a
//! fake account, runs the debug binary through the harness (loopback
//! mock server, temporary config/cache dir, `O2CLOUD_KEYCHAIN=0`), and
//! writes the run's stdout, normalized, to `$O2APP_FIXTURES_OUT/<name>`.
//! Without that variable every test does nothing.
//!
//! Normalization (nothing else is touched: field order, nulls and the
//! compact form stay as printed):
//! - the temporary dir (as given and canonical) -> `/fixture`;
//! - the mock's base URL (`http://127.0.0.1:PORT`) -> `https://cloud.o2online.es`
//!   (the URL the CLI uses for real, which signed thumbnail and download
//!   links are joined to);
//! - run IDs (`"run":"3fa9c1d2"`) -> `"run":"00000000"`;
//! - two values that depend on the clock or the machine: `login.json`'s
//!   `since` (the login's time) -> `2026-12-07T10:00:00Z`, and
//!   `debug-report.json`'s `size` (the zip's) -> `2048`.
//!
//! Run (from a copy of the CLI at tag v2.2.0, this file in `tests/`):
//!
//! ```sh
//! O2APP_FIXTURES_OUT=/path/to/src-tauri/tests/fixtures/cli2 \
//!   cargo test --test zz_fixtures -- --test-threads=1
//! ```
//!
//! `O2APP_FIXTURES_LOG=<file>` also appends a line per fixture (name,
//! exit code, args, scenario) as tab-separated values, for the manifest.
#![cfg(debug_assertions)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use common::*;
use serde_json::{json, Value};
use wiremock::matchers::{any, method, path, query_param};
use wiremock::{Mock, Request, Respond, ResponseTemplate};

// ---------------------------------------------------------------------
// Dates (Unix ms, UTC)
// ---------------------------------------------------------------------

const D_2024_07_14: u64 = 1_720_953_000_000; // 2024-07-14T10:30:00Z
const D_2024_08_02: u64 = 1_722_624_310_000; // 2024-08-02T18:45:10Z
const D_2025_01_10: u64 = 1_736_524_800_000; // 2025-01-10T16:00:00Z
const D_2025_05_20: u64 = 1_747_731_600_000; // 2025-05-20T09:00:00Z
const D_2026_03_01: u64 = 1_772_359_200_000; // 2026-03-01T10:00:00Z
const D_2026_06_15: u64 = 1_781_524_800_000; // 2026-06-15T12:00:00Z
const D_2026_10_05: u64 = 1_791_198_000_000; // 2026-10-05T11:00:00Z
const D_2026_11_30: u64 = 1_796_026_500_000; // 2026-11-30T08:15:00Z
const D_2026_12_01: u64 = 1_796_115_600_000; // 2026-12-01T09:00:00Z
const D_2026_12_03: u64 = 1_796_318_400_000; // 2026-12-03T17:20:00Z

/// The CLI's part size (`DEFAULT_PART_SIZE`): a file stored in parts has
/// every part but the last this size.
const PART: u64 = (4096 - 96) * 1024 * 1024;

// Folder IDs.
const ROOT: u64 = 1;
const FOTOS: u64 = 2;
const F2024: u64 = 3;
const MUSICA: u64 = 4;
const DOCS: u64 = 5;
const GUI: u64 = 6;
const LIBRARY: u64 = 7;
const VIEJO: u64 = 301; // in the trash

// ---------------------------------------------------------------------
// A fake O2 Cloud account, stateful: what a command changes, the next
// request (of the same run) sees.
// ---------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Folder {
    id: u64,
    name: String,
    parent: u64,
}

fn folder(id: u64, name: &str, parent: u64) -> Folder {
    Folder {
        id,
        name: name.into(),
        parent,
    }
}

#[derive(Default)]
struct State {
    /// Whether the session is good (a 401 otherwise).
    session: bool,
    folders: Vec<Folder>,
    /// Files as O2 has them: `id` as a string, `folder` (absent for the
    /// phone app's uploads), dates in ms, `mediatype`, `url`,
    /// `thumbnails`, `exif`, and `metadata` for music.
    media: Vec<Value>,
    /// The trash as O2 lists it (`entries`).
    trash: Vec<Value>,
    /// What the trash holds, to bring back.
    trashed_folders: Vec<Folder>,
    trashed_media: Vec<Value>,
    labels: Vec<Value>,
    folder_links: Vec<Value>,
    file_links: Vec<Value>,
    /// Bytes used, the trash's included.
    used: u64,
    next_id: u64,
    /// Requests the fake didn't know (a fixture using them is wrong).
    unknown: Vec<String>,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<State>>);

fn ok(v: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(v)
}

fn sapi_error(code: &str, message: &str) -> ResponseTemplate {
    ok(json!({"error": {"code": code, "message": message}}))
}

fn id_of(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

fn ids_in(v: &Value) -> Vec<u64> {
    v.as_array()
        .map(|a| a.iter().map(id_of).collect())
        .unwrap_or_default()
}

fn query(req: &Request, name: &str) -> Option<String> {
    req.url
        .query_pairs()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

impl State {
    fn subtree(&self, id: u64) -> Vec<u64> {
        let mut ids = vec![id];
        let mut i = 0;
        while i < ids.len() {
            let cur = ids[i];
            ids.extend(self.folders.iter().filter(|f| f.parent == cur).map(|f| f.id));
            i += 1;
        }
        ids
    }

    fn trash_bytes(&self) -> u64 {
        self.trashed_media
            .iter()
            .map(|m| m["size"].as_u64().unwrap_or(0))
            .sum()
    }

    /// A file as O2 answers a request: `details` (asked by ID with EXIF
    /// and thumbnails, or listed by kind) leaves out its folder, as the
    /// CLI says O2 does (`ops::labels::Paths`).
    fn answer_item(m: &Value, details: bool, by_kind: bool) -> Value {
        let mut out = m.clone();
        let o = out.as_object_mut().unwrap();
        if details || by_kind {
            o.remove("folder");
        }
        if !details && !by_kind {
            o.remove("exif");
            o.remove("thumbnails");
        }
        if !by_kind {
            o.remove("metadata");
        }
        out
    }

    fn media_get(&self, req: &Request, body: &Value) -> ResponseTemplate {
        let fields = body["data"]["fields"].as_array().cloned().unwrap_or_default();
        let details = fields.iter().any(|f| f == "thumbnails" || f == "exif");
        let wanted = body["data"].get("ids").map(ids_in);
        let folder = query(req, "folderid").and_then(|f| f.parse::<u64>().ok());
        let mut list: Vec<Value> = self
            .media
            .iter()
            .filter(|m| wanted.as_ref().is_none_or(|w| w.contains(&id_of(&m["id"]))))
            .filter(|m| folder.is_none_or(|f| m["folder"].as_u64() == Some(f)))
            .map(|m| Self::answer_item(m, details, false))
            .collect();
        page(&mut list, req);
        ok(json!({"data": {"media": list}}))
    }

    fn media_of_kind(&self, req: &Request, kind: &str) -> ResponseTemplate {
        let mut list: Vec<Value> = self
            .media
            .iter()
            .filter(|m| m["mediatype"] == kind)
            .map(|m| Self::answer_item(m, false, true))
            .collect();
        page(&mut list, req);
        ok(json!({"data": {format!("{kind}s"): list}}))
    }

    fn trash_folder(&mut self, id: u64) {
        let ids = self.subtree(id);
        let Some(f) = self.folders.iter().find(|f| f.id == id).cloned() else {
            return;
        };
        let (gone, kept): (Vec<Folder>, Vec<Folder>) =
            self.folders.drain(..).partition(|f| ids.contains(&f.id));
        self.folders = kept;
        self.trashed_folders.extend(gone);
        let (gone, kept): (Vec<Value>, Vec<Value>) = self
            .media
            .drain(..)
            .partition(|m| m["folder"].as_u64().is_some_and(|f| ids.contains(&f)));
        self.media = kept;
        self.trashed_media.extend(gone);
        self.trash.push(json!({"type": "folder", "id": id, "name": f.name, "date": D_2026_12_03}));
    }

    fn trash_file(&mut self, id: u64) {
        let Some(pos) = self.media.iter().position(|m| id_of(&m["id"]) == id) else {
            return;
        };
        let m = self.media.remove(pos);
        self.trash.push(json!({
            "type": "media", "id": id, "name": m["name"], "mediatype": m["mediatype"],
            "size": m["size"], "date": D_2026_12_03, "origin": "omh",
        }));
        self.trashed_media.push(m);
    }

    fn restore_folder(&mut self, id: u64) -> Option<String> {
        let pos = self
            .trash
            .iter()
            .position(|e| e["type"] == "folder" && id_of(&e["id"]) == id)?;
        self.trash.remove(pos);
        // The folder and those under it, and their files.
        let mut ids = vec![id];
        let mut i = 0;
        while i < ids.len() {
            let cur = ids[i];
            ids.extend(
                self.trashed_folders
                    .iter()
                    .filter(|f| f.parent == cur)
                    .map(|f| f.id),
            );
            i += 1;
        }
        let (back, kept): (Vec<Folder>, Vec<Folder>) = self
            .trashed_folders
            .drain(..)
            .partition(|f| ids.contains(&f.id));
        self.trashed_folders = kept;
        let name = back.iter().find(|f| f.id == id).map(|f| f.name.clone());
        self.folders.extend(back);
        let (back, kept): (Vec<Value>, Vec<Value>) = self
            .trashed_media
            .drain(..)
            .partition(|m| m["folder"].as_u64().is_some_and(|f| ids.contains(&f)));
        self.trashed_media = kept;
        self.media.extend(back);
        name
    }

    fn restore_file(&mut self, id: u64) {
        if let Some(pos) = self
            .trash
            .iter()
            .position(|e| e["type"] == "media" && id_of(&e["id"]) == id)
        {
            self.trash.remove(pos);
        }
        if let Some(pos) = self.trashed_media.iter().position(|m| id_of(&m["id"]) == id) {
            let m = self.trashed_media.remove(pos);
            self.media.push(m);
        }
    }

    fn purge(&mut self, kind: &str, id: u64) {
        self.trash
            .retain(|e| !(e["type"] == kind && id_of(&e["id"]) == id));
        if kind == "folder" {
            let mut ids = vec![id];
            let mut i = 0;
            while i < ids.len() {
                let cur = ids[i];
                ids.extend(
                    self.trashed_folders
                        .iter()
                        .filter(|f| f.parent == cur)
                        .map(|f| f.id),
                );
                i += 1;
            }
            self.trashed_folders.retain(|f| !ids.contains(&f.id));
            let gone: u64 = self
                .trashed_media
                .iter()
                .filter(|m| m["folder"].as_u64().is_some_and(|f| ids.contains(&f)))
                .map(|m| m["size"].as_u64().unwrap_or(0))
                .sum();
            self.used -= gone;
            self.trashed_media
                .retain(|m| !m["folder"].as_u64().is_some_and(|f| ids.contains(&f)));
        } else if let Some(pos) = self.trashed_media.iter().position(|m| id_of(&m["id"]) == id) {
            let m = self.trashed_media.remove(pos);
            self.used -= m["size"].as_u64().unwrap_or(0);
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
}

/// `limit` and `offset`, as O2 pages a list.
fn page(list: &mut Vec<Value>, req: &Request) {
    let offset: usize = query(req, "offset").and_then(|o| o.parse().ok()).unwrap_or(0);
    let limit: usize = query(req, "limit").and_then(|l| l.parse().ok()).unwrap_or(usize::MAX);
    let rest: Vec<Value> = list.drain(..).skip(offset).take(limit).collect();
    *list = rest;
}

impl Respond for Fake {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let mut s = self.0.lock().unwrap();
        let action = query(req, "action").unwrap_or_default();
        let p = req.url.path().to_string();
        let m = req.method.as_str().to_string();
        let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
        if !s.session && p.starts_with("/sapi/") {
            return ResponseTemplate::new(401);
        }
        match (m.as_str(), p.as_str(), action.as_str()) {
            ("GET", "/sapi/profile/role", _) => ok(json!({"data": {}})),
            ("GET", "/sapi/profile", "get") => ok(json!({
                "data": {"user": {"phones": [{"phonenumber": "34600000000"}]}}
            })),
            ("GET", "/sapi/profile/changes", _) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as u64;
                ok(json!({"requesttime": now, "responsetime": now, "data": {}}))
            }
            ("GET", "/sapi/system/information", _) => ok(json!({"data": {
                "trash.cleanup.items-expire-time-in-minutes": "43200",
                "folders.move-updates-limit": "1000",
                "folders.softdelete-updates-limit": "1000",
                "sapi.upload.max-size-in-mb": "4096",
            }})),
            ("GET", "/sapi/media", "get-storage-space") => {
                let quota: u64 = 1_099_511_627_776;
                ok(json!({"data": {
                    "quota": quota, "used": s.used, "free": quota - s.used,
                    "softdeleted": s.trash_bytes(),
                }}))
            }
            ("POST", "/sapi/media/folder", "get") => {
                let list: Vec<Value> = s
                    .folders
                    .iter()
                    .map(|f| json!({"id": f.id, "name": f.name, "parentid": f.parent}))
                    .collect();
                ok(json!({"data": {"folders": list}}))
            }
            ("POST", "/sapi/media/folder", "save") => {
                let d = &body["data"];
                if let Some(id) = d.get("id").map(id_of) {
                    // Rename or move.
                    if let Some(f) = s.folders.iter_mut().find(|f| f.id == id) {
                        f.name = d["name"].as_str().unwrap_or(&f.name).to_string();
                        f.parent = d["parentid"].as_u64().unwrap_or(f.parent);
                    }
                    ok(json!({"data": {}}))
                } else {
                    let id = s.new_id();
                    let name = d["name"].as_str().unwrap_or("").to_string();
                    let parent = d["parentid"].as_u64().unwrap_or(ROOT);
                    s.folders.push(folder(id, &name, parent));
                    ok(json!({"id": id}))
                }
            }
            ("POST", "/sapi/media/folder", "softdelete") => {
                let id: u64 = query(req, "id").and_then(|i| i.parse().ok()).unwrap_or(0);
                s.trash_folder(id);
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/media/folder", "delete") => {
                for id in ids_in(&body["data"]["folders"]) {
                    s.purge("folder", id);
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/media", "get") => s.media_get(req, &body),
            ("POST", "/sapi/media", "restore") => {
                for key in ["pictures", "videos", "files", "audios"] {
                    for id in ids_in(&body["data"][key]) {
                        s.restore_file(id);
                    }
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/media", "delete") => {
                for id in ids_in(&body["data"]["ids"]) {
                    s.purge("media", id);
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/media/file", "delete") => {
                for id in ids_in(&body["data"]["files"]) {
                    s.trash_file(id);
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/media/file", "copy") => {
                let d = &body["data"];
                let src = id_of(&d["id"]);
                let Some(orig) = s.media.iter().find(|m| id_of(&m["id"]) == src).cloned() else {
                    return sapi_error("MED-1005", "Unable to retrieve media with given id");
                };
                let id = s.new_id();
                let mut copy = orig;
                copy["id"] = id.to_string().into();
                copy["folder"] = d["parentid"].clone();
                if let Some(name) = d.get("name") {
                    copy["name"] = name.clone();
                }
                s.used += copy["size"].as_u64().unwrap_or(0);
                s.media.push(copy);
                ok(json!({"data": {"id": id.to_string()}}))
            }
            ("GET", kind, "get") if kind.starts_with("/sapi/media/") => {
                let kind = kind.trim_start_matches("/sapi/media/").to_string();
                s.media_of_kind(req, &kind)
            }
            ("POST", "/sapi/media/trash", "get") => ok(json!({"data": {"entries": s.trash}})),
            ("POST", "/sapi/media/trash", "empty") => {
                let entries = std::mem::take(&mut s.trash);
                for e in entries {
                    let kind = e["type"].as_str().unwrap_or("").to_string();
                    s.trash.push(e.clone());
                    s.purge(&kind, id_of(&e["id"]));
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/trash/folder", "restore") => {
                let id = id_of(&body["data"]["id"]);
                match s.restore_folder(id) {
                    Some(name) => ok(json!({"data": {"name": name}})),
                    None => sapi_error("FOL-1004", "Folder not found in the trash"),
                }
            }
            ("POST", p, "save-metadata") if p.starts_with("/sapi/upload/") => {
                let form: Vec<(String, String)> = url::form_urlencoded::parse(&req.body)
                    .into_owned()
                    .collect();
                let data: Value = form
                    .iter()
                    .find(|(k, _)| k == "data")
                    .and_then(|(_, v)| serde_json::from_str(v).ok())
                    .unwrap_or(Value::Null);
                let d = &data["data"];
                let id = id_of(&d["id"]);
                let Some(item) = s.media.iter_mut().find(|m| id_of(&m["id"]) == id) else {
                    return sapi_error("MED-1005", "Unable to retrieve media with given id");
                };
                if let Some(name) = d.get("name") {
                    item["name"] = name.clone();
                }
                if let Some(f) = d.get("folderid") {
                    item["folder"] = f.clone();
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/label", "get") => {
                let origins: Vec<Value> = body["data"]["origin"].as_array().cloned().unwrap_or_default();
                let list: Vec<Value> = s
                    .labels
                    .iter()
                    .filter(|l| origins.is_empty() || origins.contains(&l["origin"]))
                    .cloned()
                    .collect();
                ok(json!({"data": {"more": false, "labels": list}}))
            }
            ("POST", "/sapi/label", action) => {
                let d = &body["data"];
                let label = |s: &mut State, id: u64| {
                    s.labels.iter_mut().position(|l| id_of(&l["labelid"]) == id)
                };
                match action {
                    "save" => {
                        if let Some(i) = label(&mut s, id_of(&d["labelid"])) {
                            s.labels[i]["name"] = d["name"].clone();
                        }
                    }
                    "merge" => {
                        let to = id_of(&d["to"]);
                        let from: Vec<u64> =
                            ids_in(&d["labelids"]).into_iter().filter(|i| *i != to).collect();
                        let mut items: Vec<u64> = Vec::new();
                        for l in s.labels.iter().filter(|l| from.contains(&id_of(&l["labelid"]))) {
                            items.extend(ids_in(&l["items"]));
                        }
                        s.labels.retain(|l| !from.contains(&id_of(&l["labelid"])));
                        if let Some(i) = label(&mut s, to) {
                            let mut all = ids_in(&s.labels[i]["items"]);
                            for it in items {
                                if !all.contains(&it) {
                                    all.push(it);
                                }
                            }
                            s.labels[i]["items"] = json!(all);
                        }
                    }
                    "add-item" | "remove-item" => {
                        if let Some(i) = label(&mut s, id_of(&d["labelid"])) {
                            let mut all = ids_in(&s.labels[i]["items"]);
                            let given = ids_in(&d["items"]);
                            if action == "add-item" {
                                all.extend(given);
                            } else {
                                all.retain(|x| !given.contains(x));
                            }
                            s.labels[i]["items"] = json!(all);
                        }
                    }
                    "set-cover" => {
                        if let Some(i) = label(&mut s, id_of(&d["labelid"])) {
                            s.labels[i]["coverid"] = d["coverid"].clone();
                        }
                    }
                    _ => {
                        s.unknown.push(format!("{m} {p}?action={action}"));
                        return ResponseTemplate::new(404);
                    }
                }
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/link", "get") => ok(json!({"data": {"links": s.folder_links}})),
            ("POST", "/sapi/link", "delete") => {
                let ids = ids_in(&body["data"]["ids"]);
                s.folder_links.retain(|l| !ids.contains(&id_of(&l["id"])));
                ok(json!({"data": {}}))
            }
            ("POST", "/sapi/link/folder", "save") => {
                let fid = id_of(&body["data"]["folderid"]);
                let id = s.new_id();
                let name = s
                    .folders
                    .iter()
                    .find(|f| f.id == fid)
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                let url = format!("https://cloud.o2online.es/share/fixture-folder-{id}");
                s.folder_links.push(json!({
                    "id": id, "folderid": fid, "foldername": name, "url": url, "usages": 0
                }));
                ok(json!({"data": {"id": id, "url": url}}))
            }
            ("GET", "/sapi/media/set", "list-media-sets") => {
                ok(json!({"data": {"links": s.file_links}}))
            }
            ("POST", "/sapi/media/set", "save") => {
                let items = ids_in(&body["data"]["set"]["items"]);
                let id = s.new_id();
                let url = format!("https://cloud.o2online.es/share/fixture-files-{id}");
                let first = items.first().copied().unwrap_or(0);
                let cover = s
                    .media
                    .iter()
                    .find(|m| id_of(&m["id"]) == first)
                    .map(|m| json!({"id": m["id"], "type": m["mediatype"], "name": m["name"]}))
                    .unwrap_or(json!({}));
                s.file_links.push(json!({
                    "id": id, "url": url, "creationdate": D_2026_12_03,
                    "numberofmedia": items.len(), "cover": cover,
                }));
                ok(json!({"id": id, "url": url}))
            }
            ("POST", "/sapi/media/set", "delete") => {
                let ids = ids_in(&body["data"]["ids"]);
                s.file_links.retain(|l| !ids.contains(&id_of(&l["id"])));
                ok(json!({"data": {}}))
            }
            _ => {
                s.unknown.push(format!("{m} {p}?action={action}"));
                ResponseTemplate::new(404).set_body_json(json!({
                    "error": {"code": "COM-1000", "message": "not in the fixture account"}
                }))
            }
        }
    }
}

/// O2's `trash?action=empty` that leaves one file (seen with big parts).
struct EmptyLeaving(Fake, u64);

impl Respond for EmptyLeaving {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let mut s = self.0 .0.lock().unwrap();
        let entries = s.trash.clone();
        for e in entries {
            let id = id_of(&e["id"]);
            if id != self.1 {
                let kind = e["type"].as_str().unwrap_or("").to_string();
                s.purge(&kind, id);
            }
        }
        ok(json!({"data": {}}))
    }
}

// ---------------------------------------------------------------------
// The account
// ---------------------------------------------------------------------

/// A thumbnail list as O2 gives it: a small one and a large one.
fn thumbs(kind: &str, id: u64) -> Value {
    json!([
        {"w": 320, "h": 240, "url": format!("/sapi/download/{kind}?action=get&k=thumb-{id}-s")},
        {"w": 1440, "h": 1080, "url": format!("/sapi/download/{kind}?action=get&k=thumb-{id}-l")}
    ])
}

fn file(id: u64, name: &str, folder: Option<u64>, mediatype: &str, size: u64, taken: u64, added: u64) -> Value {
    let mut m = json!({
        "id": id.to_string(),
        "name": name,
        "size": size,
        "date": added,
        "uploaded": added,
        "creationdate": taken,
        "modificationdate": taken,
        "mediatype": mediatype,
        "url": format!("/sapi/download/{mediatype}?action=get&k=dl-{id}"),
    });
    if let Some(f) = folder {
        m["folder"] = f.into();
    }
    if matches!(mediatype, "picture" | "video") || name.ends_with(".pdf") {
        m["thumbnails"] = thumbs(mediatype, id);
    }
    m
}

fn song(id: u64, name: &str, size: u64, added: u64, tags: Value) -> Value {
    let mut m = file(id, name, Some(MUSICA), "audio", size, added, added);
    m["metadata"] = tags.to_string().into();
    m
}

/// The fixture account: a few folders, photos (one with GPS), a video,
/// a file stored in two parts, documents, music with tags, the app's
/// hidden library folder, labels, links and a trash with a folder and
/// two files.
fn account() -> State {
    let folders = vec![
        folder(ROOT, "/", 0),
        folder(FOTOS, "Fotos", ROOT),
        folder(F2024, "2024", FOTOS),
        folder(MUSICA, "Música", ROOT),
        folder(DOCS, "Documentos", ROOT),
        folder(GUI, ".o2cloud-gui", ROOT),
        folder(LIBRARY, "library", GUI),
    ];
    let mut a_jpg = file(101, "a.jpg", Some(FOTOS), "picture", 2_457_600, D_2024_07_14, D_2024_08_02);
    a_jpg["exif"] = json!({
        "GPS Latitude": "42 deg 14' 24.00\" N", "GPS Latitude Ref": "North",
        "GPS Longitude": "8 deg 43' 12.00\" W", "GPS Longitude Ref": "West",
    });
    let media = vec![
        a_jpg,
        file(102, "b.jpg", Some(F2024), "picture", 1_843_200, D_2024_08_02, D_2025_01_10),
        file(103, "playa.heic", Some(F2024), "picture", 1_200_000, D_2024_07_14, D_2025_01_10),
        file(104, "video.mp4", Some(FOTOS), "video", 52_428_800, D_2025_05_20, D_2025_05_20),
        file(105, "factura 2024.pdf", Some(DOCS), "file", 180_000, D_2025_01_10, D_2025_01_10),
        file(106, "vacaciones.mov.001", Some(FOTOS), "file", PART, D_2026_06_15, D_2026_06_15),
        file(107, "vacaciones.mov.002", Some(FOTOS), "file", 734_003_200, D_2026_06_15, D_2026_06_15),
        song(108, "Canción 1.mp3", 4_200_000, D_2026_03_01, json!({
            "duration": "215000", "format": "mp3", "title": "Canción 1", "artist": "Grupo 1",
            "album": "Álbum 1", "track_number": "1/10", "genre": "Pop"
        })),
        song(109, "Canción 2.mp3", 3_900_000, D_2026_03_01, json!({
            "duration": "187500", "format": "mp3", "title": "Canción 2", "artist": "Grupo 1",
            "album": "Álbum 1", "track_number": "2"
        })),
        song(110, "sin etiquetas.mp3", 2_000_000, D_2026_03_01, json!({"duration": "60000"})),
        file(111, "IMG_0001.jpg", None, "picture", 3_100_000, D_2026_10_05, D_2026_11_30),
        file(112, "notas.txt", Some(ROOT), "file", 1_024, D_2026_11_30, D_2026_12_01),
        file(113, "o2app-library-device-1.json", Some(LIBRARY), "file", 2_048, D_2026_12_01, D_2026_12_01),
    ];
    let labels = vec![
        json!({"labelid": 201, "name": null, "origin": "face", "items": [101, 102], "coverid": 101,
               "date": D_2024_08_02,
               "cover": {"id": 101, "boundary": {
                   "upperleft": {"x": 40.0, "y": 20.0}, "lowerright": {"x": 55.0, "y": 42.5}}}}),
        json!({"labelid": 202, "name": "Persona 1", "origin": "face", "items": [103], "coverid": 103,
               "date": D_2024_07_14,
               "cover": {"id": 103, "boundary": {
                   "upperleft": {"x": 10.0, "y": 15.0}, "lowerright": {"x": 30.0, "y": 45.0}}}}),
        json!({"labelid": 203, "name": "Vigo", "origin": "geolocalized", "items": [101, 103],
               "date": D_2024_07_14}),
        json!({"labelid": 204, "name": "Verano", "origin": "omh", "items": [101, 102, 104],
               "coverid": 102, "date": D_2025_05_20}),
        json!({"labelid": 205, "name": "Hace un año", "origin": "flashback", "items": [102],
               "date": D_2024_08_02}),
    ];
    let folder_links = vec![json!({
        "id": 401, "folderid": FOTOS, "foldername": "Fotos",
        "url": "https://cloud.o2online.es/share/fixture-folder-401", "usages": 3
    })];
    let file_links = vec![
        json!({"id": 402, "url": "https://cloud.o2online.es/share/fixture-files-402",
               "creationdate": D_2026_11_30, "numberofmedia": 1,
               "cover": {"id": "101", "type": "picture", "name": "a.jpg"}}),
        json!({"id": 403, "url": "https://cloud.o2online.es/share/fixture-files-403",
               "creationdate": D_2026_12_01, "numberofmedia": 2,
               "cover": {"id": "106", "type": "file", "name": "vacaciones.mov.001"}}),
    ];
    let used = media.iter().map(|m| m["size"].as_u64().unwrap()).sum::<u64>();
    let mut s = State {
        session: true,
        folders,
        media,
        labels,
        folder_links,
        file_links,
        used,
        next_id: 1000,
        ..Default::default()
    };
    // The trash: a folder (with a photo in it) and two files.
    s.folders.push(folder(VIEJO, "Viejo", FOTOS));
    s.media.push(file(304, "dentro.jpg", Some(VIEJO), "picture", 900_000, D_2024_07_14, D_2024_08_02));
    s.media.push(file(302, "borrar.jpg", Some(FOTOS), "picture", 1_500_000, D_2025_05_20, D_2025_05_20));
    s.media.push(file(303, "viejo.pdf", Some(DOCS), "file", 250_000, D_2025_01_10, D_2025_01_10));
    s.used += 900_000 + 1_500_000 + 250_000;
    s.trash_folder(VIEJO);
    s.trash_file(302);
    s.trash_file(303);
    // Moved there at different times, newest first in the listing.
    s.trash[0]["date"] = D_2026_12_01.into();
    s.trash[1]["date"] = D_2026_12_03.into();
    s.trash[2]["date"] = D_2026_11_30.into();
    s
}

/// An account with nothing in its trash, links or labels.
fn bare(mut s: State) -> State {
    s.trash.clear();
    s.trashed_folders.clear();
    s.used -= s.trash_bytes();
    s.trashed_media.clear();
    s
}

// ---------------------------------------------------------------------
// Running and writing
// ---------------------------------------------------------------------

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("O2APP_FIXTURES_OUT").map(PathBuf::from)
}

struct Env {
    o2: O2,
    fake: Fake,
}

impl Env {
    async fn new(state: State) -> Env {
        Self::with_session(state, true).await
    }

    async fn with_session(state: State, logged_in: bool) -> Env {
        let o2 = if logged_in {
            O2::start().await
        } else {
            O2::start_with(None).await
        };
        let fake = Fake(Arc::new(Mutex::new(state)));
        Mock::given(any())
            .respond_with(fake.clone())
            .mount(&o2.server)
            .await;
        Env { o2, fake }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.fake.0.lock().unwrap()
    }
}

/// A fixture to write: its file name, and the scenario it shows.
struct Fix<'a> {
    name: &'a str,
    scenario: &'a str,
}

fn fx<'a>(name: &'a str, scenario: &'a str) -> Fix<'a> {
    Fix { name, scenario }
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

fn normalize(env: &Env, text: &str) -> String {
    let mut t = text.to_string();
    let given = env.o2.dir.path().display().to_string();
    let canonical = std::fs::canonicalize(env.o2.dir.path())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| given.clone());
    let mut dirs = vec![canonical, given];
    dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
    for d in dirs {
        t = t.replace(&d, "/fixture");
    }
    t = t.replace(&env.o2.server.uri(), "https://cloud.o2online.es");
    fixed_runs(&t)
}

fn shell_word(a: &str) -> String {
    if !a.is_empty()
        && a.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@".contains(c))
    {
        a.to_string()
    } else {
        format!("'{}'", a.replace('\'', "'\\''"))
    }
}

/// Run `o2cloud args` in `env`, write its stdout as `fix.name`, and
/// return it (normalized) with the exit code.
fn run(env: &Env, fix: Fix, args: &[&str]) -> (String, i32) {
    run_with(env, fix, args, &[])
}

fn run_with(env: &Env, fix: Fix, args: &[&str], vars: &[(&str, &str)]) -> (String, i32) {
    let mut cmd = env.o2.cmd();
    cmd.env("O2CLOUD_KEYCHAIN", "0");
    for (k, v) in vars {
        cmd.env(k, v);
    }
    let out = cmd.args(args).output().unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = normalize(env, &String::from_utf8_lossy(&out.stdout));
    let unknown = std::mem::take(&mut env.state().unknown);
    assert!(
        unknown.is_empty(),
        "{}: requests the fake doesn't know: {unknown:?}\nstderr: {}",
        fix.name,
        stderr(&out)
    );
    // Every fixture is one JSON object per line.
    for line in text.lines() {
        serde_json::from_str::<Value>(line).unwrap_or_else(|e| {
            panic!(
                "{}: not JSON ({e}): {line}\nstderr: {}",
                fix.name,
                stderr(&out)
            )
        });
    }
    if let Some(dir) = out_dir() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(fix.name), &text).unwrap();
        if let Some(log) = std::env::var_os("O2APP_FIXTURES_LOG") {
            use std::io::Write;
            let shown: Vec<String> = args
                .iter()
                .map(|a| normalize(env, a))
                .map(|a| shell_word(&a))
                .collect();
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .unwrap();
            writeln!(
                f,
                "{}\t{}\t{}\t{}",
                fix.name,
                code,
                shown.join(" "),
                fix.scenario
            )
            .unwrap();
        }
    }
    eprintln!("{} (exit {code}): {}", fix.name, stderr(&out));
    (text, code)
}

/// `o2cloud args` whose stdout is text (`--version`): written as it is.
fn run_text(env: &Env, fix: Fix, args: &[&str]) {
    let out = env
        .o2
        .cmd()
        .env("O2CLOUD_KEYCHAIN", "0")
        .args(args)
        .output()
        .unwrap();
    let code = out.status.code().unwrap_or(-1);
    let text = normalize(env, &String::from_utf8_lossy(&out.stdout));
    if let Some(dir) = out_dir() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(fix.name), &text).unwrap();
        if let Some(log) = std::env::var_os("O2APP_FIXTURES_LOG") {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log)
                .unwrap();
            writeln!(f, "{}\t{}\t{}\t{}", fix.name, code, args.join(" "), fix.scenario).unwrap();
        }
    }
}

fn skip() -> bool {
    if out_dir().is_none() {
        eprintln!("O2APP_FIXTURES_OUT not set: nothing written");
        return true;
    }
    false
}

fn local_file(env: &Env, rel: &str, bytes: &[u8]) -> PathBuf {
    write(&env.o2.local(), rel, bytes)
}

fn abs(p: &Path) -> String {
    p.display().to_string()
}

// ---------------------------------------------------------------------
// Phase 1: capabilities, status, quota, errors
// ---------------------------------------------------------------------

#[tokio::test]
async fn phase1_session_and_space() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run_text(&env, fx("version.txt", "the version line the app reads to pick a CLI (text, not JSON)"), &["--version"]);
    run(&env, fx("capabilities.json", "what this CLI can do (no session needed)"), &["capabilities", "--json"]);
    run(&env, fx("status.json", "web session, active; storage in the summary"), &["status", "--json"]);
    run(&env, fx("quota.json", "storage space and the account's limits"), &["quota", "--json"]);

    let env = Env::with_session(account(), false).await;
    run(&env, fx("status-logged-out.json", "no session stored"), &["status", "--json"]);

    let mut s = account();
    s.session = false;
    let env = Env::new(s).await;
    run(&env, fx("status-expired.json", "a stored web session O2 answers 401 to"), &["status", "--json"]);
    run(&env, fx("error-session-expired.json", "ls with a web session O2 answers 401 to"), &["ls", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("error-not-found.json", "ls of a folder path that doesn't exist"), &["ls", "--json", "/No existe"]);
    run(&env, fx("error-invalid-args.json", "an unknown option: clap's error, before the run has an ID"), &["ls", "--no-such-option", "--json"]);
    run(&env, fx("error-invalid.json", "find with nothing to look for: refused by the command"), &["find", "--json"]);

    // O2 answering 503 to the storage space, every time: retried, then
    // the server's failure (exit 7).
    let env = Env::new(account()).await;
    Mock::given(method("GET"))
        .and(path("/sapi/media"))
        .and(query_param("action", "get-storage-space"))
        .respond_with(ResponseTemplate::new(503).set_body_string("Service Unavailable"))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    run(&env, fx("error-server.json", "quota while O2 answers 503: retried, then exit 7"), &["quota", "--json"]);
}

#[tokio::test]
async fn phase1_login_logout() {
    if skip() {
        return;
    }
    let env = Env::with_session(account(), false).await;
    // `since` is the login's time.
    let today = {
        let out = std::process::Command::new("date")
            .args(["-u", "+%Y-%m-%dT"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let (text, _) = run_with(
        &env,
        fx("login.json", "login with the session cookies in the environment, as the app does"),
        &["login", "--json"],
        &[
            ("O2CLOUD_JSESSIONID", "fixture-jsessionid"),
            ("O2CLOUD_VALIDATIONKEY", "fixture-validationkey"),
        ],
    );
    // The login's time, fixed.
    if let Some(dir) = out_dir() {
        let v: Value = serde_json::from_str(text.trim()).unwrap();
        let since = v["items"][0]["since"].as_str().unwrap_or("").to_string();
        assert!(since.starts_with(&today), "{since}");
        let fixed = text.replace(&since, "2026-12-07T10:00:00Z");
        std::fs::write(dir.join("login.json"), fixed).unwrap();
    }
    run(&env, fx("logout.json", "logout"), &["logout", "--json"]);
}

// ---------------------------------------------------------------------
// Phase 2: listings
// ---------------------------------------------------------------------

#[tokio::test]
async fn phase2_ls() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("ls-root.json", "the root: folders (hidden one too), its files and the phone's photos"), &["ls", "--json"]);
    run(&env, fx("ls-folder.json", "a folder by ID: a subfolder, files and a file stored in two parts"), &["ls", "--json", "2"]);
    run(&env, fx("ls-folder-path.json", "a folder by path, as the app's library does"), &["ls", "--json", "/Fotos/2024"]);
    run(&env, fx("ls-root-folder-only.json", "the root folder's own files only (no phone photos)"), &["ls", "/", "--folder-only", "--json"]);
    run(&env, fx("ls-all.json", "every file of the account"), &["ls", "-a", "--json"]);
    run(&env, fx("ls-all-added.json", "every file, newest added first"), &["ls", "-a", "-s", "added", "-r", "--json"]);
    run(&env, fx("ls-all-added-limit.json", "the 3 newest added: total counts all"), &["ls", "-a", "-s", "added", "-r", "--limit", "3", "--json"]);
    run(&env, fx("ls-library.json", "the app's library folder by ID: one snapshot"), &["ls", "--json", "7"]);
    let mut s = account();
    s.media.retain(|m| m["folder"] != LIBRARY);
    let env = Env::new(s).await;
    run(&env, fx("ls-empty-folder.json", "an empty folder"), &["ls", "--json", "7"]);
}

#[tokio::test]
async fn phase2_find_du() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("find.json", "text: a folder and a file match"), &["find", "2024", "--json"]);
    run(&env, fx("find-all.json", "empty text: every folder and file, as the app counts folders"), &["find", "", "--json"]);
    run(&env, fx("find-none.json", "nothing matches"), &["find", "nada-parecido", "--json"]);
    run(&env, fx("find-type-photo.json", "photos only: no folders"), &["find", "--type", "photo", "--json"]);
    run(&env, fx("find-added-after.json", "added since a date"), &["find", "--added-after", "2026-06-01", "--json"]);
    run(&env, fx("find-in.json", "under a folder (itself left out)"), &["find", "--in", "/Fotos", "--json"]);
    run(&env, fx("du.json", "sizes per folder, biggest first, and the folder limit (trash counted)"), &["du", "--json"]);
    run(&env, fx("du-folder.json", "one folder, two levels"), &["du", "/Fotos", "-d", "2", "--json"]);
}

#[tokio::test]
async fn phase2_media_labels_thumbnails() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("media-photos.json", "photos, newest first; one with GPS"), &["media", "photos", "--json"]);
    run(&env, fx("media-music.json", "music by name: full tags, some tags, none"), &["media", "music", "--json"]);
    run(&env, fx("media-documents.json", "documents by name"), &["media", "documents", "--json"]);
    run(&env, fx("labels.json", "every label: people (one unnamed), a place, an album, a moment"), &["labels", "--json"]);
    for kind in ["moments", "places", "people", "albums"] {
        let name = format!("labels-{kind}.json");
        let scenario = format!("labels of one kind ({kind}), as the app lists them");
        run(&env, fx(&name, &scenario), &["labels", "--kind", kind, "--json"]);
    }
    run(&env, fx("label-files.json", "an album's photos and video"), &["labels", "204", "--json"]);
    run(&env, fx("label-files-person.json", "a person's photos"), &["labels", "201", "--json"]);
    run(&env, fx("thumbnails.json", "photo, video, PDF, song (no thumbnails) and an ID that doesn't exist"), &["thumbnails", "101", "104", "105", "108", "999", "--json"]);
}

// ---------------------------------------------------------------------
// Phase 3: trash
// ---------------------------------------------------------------------

#[tokio::test]
async fn phase3_trash() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("trash-list.json", "a folder and two files"), &["trash", "--json"]);
    let env = Env::new(bare(account())).await;
    run(&env, fx("trash-list-empty.json", "nothing in the trash"), &["trash", "--json"]);
    run(&env, fx("trash-empty-already.json", "emptying an empty trash"), &["trash", "empty", "-y", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("trash-restore.json", "a folder and a file back where they were"), &["trash", "restore", "folder:301", "file:302", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("trash-restore-not-found.json", "an ID the trash doesn't list: nothing done"), &["trash", "restore", "file:999", "--json"]);

    // O2 refusing the files' restore: the folder comes back, the file
    // doesn't (exit 6).
    let env = Env::new(account()).await;
    Mock::given(method("POST"))
        .and(path("/sapi/media"))
        .and(query_param("action", "restore"))
        .respond_with(sapi_error("MED-1005", "Unable to retrieve media with given id"))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    run(&env, fx("trash-restore-partial.json", "the folder restored, the file refused by O2"), &["trash", "restore", "folder:301", "file:303", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("trash-rm.json", "a file and a folder deleted for good"), &["trash", "rm", "file:302", "folder:301", "-y", "--json"]);

    // O2 failing the folders' purge: the file goes, the folder stays.
    let env = Env::new(account()).await;
    Mock::given(method("POST"))
        .and(path("/sapi/media/folder"))
        .and(query_param("action", "delete"))
        .respond_with(ResponseTemplate::new(500).set_body_string("Internal Server Error"))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    run(&env, fx("trash-rm-partial.json", "the file deleted for good, the folder's request failing (500)"), &["trash", "rm", "file:302", "folder:301", "-y", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("trash-empty.json", "emptying a trash with a folder and two files"), &["trash", "empty", "-y", "--json"]);

    // O2's empty leaving a file, which won't go one by one either.
    let env = Env::new(account()).await;
    Mock::given(method("POST"))
        .and(path("/sapi/media/trash"))
        .and(query_param("action", "empty"))
        .respond_with(EmptyLeaving(env.fake.clone(), 303))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    Mock::given(method("POST"))
        .and(path("/sapi/media"))
        .and(query_param("action", "delete"))
        .respond_with(sapi_error("MED-1017", "Media is being validated"))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    run(&env, fx("trash-empty-left.json", "O2's empty leaves a file that can't be deleted one by one either (exit 6)"), &["trash", "empty", "-y", "--json"]);
}

// ---------------------------------------------------------------------
// Phase 4: links
// ---------------------------------------------------------------------

#[tokio::test]
async fn phase4_links() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("shares.json", "a link to a folder, one to a file, one to a file in two parts"), &["shares", "--json"]);
    run(&env, fx("share-folder.json", "a folder by ID"), &["share", "3", "--json"]);
    run(&env, fx("share-file.json", "a file by ID"), &["share", "104", "--json"]);
    run(&env, fx("share-parts.json", "a file stored in parts, by its path (as the app does)"), &["share", "/Fotos/vacaciones.mov", "--json"]);
    run(&env, fx("unshare-folder-link.json", "a folder's link by its ID"), &["unshare", "401", "--json"]);
    run(&env, fx("unshare-file-link.json", "a link to files by its ID (2.2)"), &["unshare", "402", "--json"]);
    run(&env, fx("unshare-not-found.json", "an ID that is no link"), &["unshare", "999", "--json"]);
    run(&env, fx("unshare-folder-path.json", "a shared folder by its path: its links"), &["unshare", "/Fotos/2024", "--json"]);
    let mut s = account();
    s.folder_links.clear();
    s.file_links.clear();
    let env = Env::new(s).await;
    run(&env, fx("shares-empty.json", "nothing shared"), &["shares", "--json"]);
}

// ---------------------------------------------------------------------
// Phase 5: actions
// ---------------------------------------------------------------------

#[tokio::test]
async fn phase5_folders_files() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("mkdir.json", "a nested path: one folder there, two created"), &["mkdir", "-p", "--json", "/Fotos/2025/Verano"]);
    run(&env, fx("mkdir-exists.json", "the app's library path, already there"), &["mkdir", "-p", "--json", "/.o2cloud-gui/library"]);

    let env = Env::new(account()).await;
    Mock::given(method("POST"))
        .and(path("/sapi/media/folder"))
        .and(query_param("action", "save"))
        .respond_with(sapi_error("FOL-1035", "Max number of folders reached"))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    run(&env, fx("mkdir-folder-limit.json", "O2 refusing a new folder: the 10,000 folder limit"), &["mkdir", "-p", "--json", "/Fotos/Nueva"]);

    let env = Env::new(account()).await;
    run(&env, fx("cp.json", "a file by ID into another folder"), &["cp", "101", "5", "--json"]);
    run(&env, fx("cp-same-folder.json", "a copy in its own folder, with --name"), &["cp", "101", "2", "--name", "a (copia).jpg", "--json"]);
    run(&env, fx("cp-parts.json", "a file stored in parts, by its path, to the root"), &["cp", "/Fotos/vacaciones.mov", "/", "--json"]);
    run(&env, fx("cp-conflict.json", "the folder has a file of that name (exit 5)"), &["cp", "101", "5", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("mv.json", "a file by ID into a folder by ID"), &["mv", "104", "3", "--json"]);
    run(&env, fx("mv-same.json", "a file into the folder it is in: skipped"), &["mv", "101", "2", "--json"]);
    run(&env, fx("mv-folder.json", "a folder into another"), &["mv", "3", "5", "--json"]);
    run(&env, fx("mv-to-root.json", "a file to the root"), &["mv", "105", "/", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("rename.json", "a file by ID"), &["rename", "101", "playa.jpg", "--json"]);
    run(&env, fx("rename-same.json", "to the name it has: skipped, reason same"), &["rename", "102", "b.jpg", "--json"]);
    run(&env, fx("rename-folder.json", "a folder by ID"), &["rename", "3", "2024 (viaje)", "--json"]);
    run(&env, fx("rename-parts.json", "a file stored in parts, by its path"), &["rename", "/Fotos/vacaciones.mov", "verano.mov", "--json"]);

    let env = Env::new(account()).await;
    run(&env, fx("rm.json", "a file by ID, to the trash"), &["rm", "104", "--json"]);
    run(&env, fx("rm-partial.json", "one target deleted, one not found (exit 6)"), &["rm", "102", "/Fotos/no-existe.jpg", "--json"]);
    run(&env, fx("rm-folder.json", "a folder with what is in it, as the app does it"), &["rm", "3", "-r", "-y", "--json"]);
    run(&env, fx("rm-parts.json", "a file stored in parts, by its path"), &["rm", "/Fotos/vacaciones.mov", "--json"]);
    run(&env, fx("rm-not-found.json", "the only target not found (exit 3)"), &["rm", "/Fotos/no-existe.jpg", "--json"]);
}

#[tokio::test]
async fn phase5_labels_edit() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("labels-rename.json", "naming a person"), &["labels", "rename", "201", "Persona 2", "--json"]);
    run(&env, fx("labels-merge.json", "a person merged into another"), &["labels", "merge", "202", "--into", "201", "--json"]);
    run(&env, fx("labels-add.json", "a photo added to an album (one already in it)"), &["labels", "add", "204", "103", "101", "--json"]);
    run(&env, fx("labels-remove.json", "a video taken out of an album"), &["labels", "remove", "204", "104", "--json"]);
    run(&env, fx("labels-cover.json", "an album's cover"), &["labels", "cover", "204", "101", "--json"]);
    run(&env, fx("labels-merge-invalid.json", "a place is no person: refused (exit 2)"), &["labels", "merge", "203", "--into", "201", "--json"]);
}

/// A PNG's first bytes: enough for `fix` to tell what it is.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\0IEND\xaeB`\x82";

/// A minimal JPEG whose ICC profile (`size` bytes, declaring `declared`)
/// is split in chunks of `chunk` bytes all labelled "1 of 1", as
/// `jpeg::tests::jpeg_with_profile` builds them: `fix` calls it
/// mislabelled when the chunks make the declared profile, damaged when
/// they don't.
fn jpeg_one_of_one(size: usize, chunk: usize, declared: u32) -> Vec<u8> {
    let mut profile = vec![0u8; size];
    profile[..4].copy_from_slice(&declared.to_be_bytes());
    profile[36..40].copy_from_slice(b"acsp");
    for (k, b) in profile.iter_mut().enumerate().skip(40) {
        *b = (k % 251) as u8;
    }
    let tag = b"ICC_PROFILE\0";
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
    out.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    for part in profile.chunks(chunk) {
        let len = 2 + tag.len() + 2 + part.len();
        out.extend_from_slice(&[0xFF, 0xE2]);
        out.extend_from_slice(&(len as u16).to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&[1, 1]);
        out.extend_from_slice(part);
    }
    out.extend_from_slice(&[0xFF, 0xDA, 0, 2, 0x12, 0x34, 0xFF, 0xD9]);
    out
}

#[tokio::test]
async fn phase5_fix_report() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    // A folder to upload with: a PNG named .jpg, a name ending in a dot,
    // one in quotes, a JPEG with a mislabelled colour profile, one with a
    // damaged one, and a good image.
    let dir = env.o2.local().join("Fotos");
    local_file(&env, "Fotos/captura.jpg", PNG);
    local_file(&env, "Fotos/nota.", b"hola");
    local_file(&env, "Fotos/\"cita.txt\"", b"hola");
    local_file(&env, "Fotos/bien.png", PNG);
    local_file(&env, "Fotos/perfil.jpg", &jpeg_one_of_one(100_000, 30_000, 100_000));
    local_file(&env, "Fotos/roto.jpg", &jpeg_one_of_one(100_000, 30_000, 200_000));
    run(&env, fx("fix.json", "a folder with a PNG named .jpg, two names O2 changes, a mislabelled and a damaged colour profile"), &["fix", &abs(&dir), "--json"]);
    run(&env, fx("fix-apply.json", "the same, --apply: renamed and repaired (the damaged one stays found)"), &["fix", &abs(&dir), "--apply", "--json"]);
    run(&env, fx("fix-clean.json", "after --apply: only the damaged profile is left"), &["fix", &abs(&dir), "--json"]);
    // A name that would be taken: refused (exit 2).
    let dir2 = env.o2.local().join("Otra");
    local_file(&env, "Otra/foto.jpg", PNG);
    local_file(&env, "Otra/foto.png", PNG);
    run(&env, fx("fix-apply-failed.json", "--apply where the right name is taken (exit 2)"), &["fix", &abs(&dir2), "--apply", "--json"]);
    run(&env, fx("fix-not-found.json", "a path that doesn't exist (exit 3)"), &["fix", &abs(&env.o2.local().join("no-existe")), "--json"]);

    // A report (the harness keeps no run logs: only the summary).
    let report = env.o2.local().join("informe.zip");
    let (text, _) = run(
        &env,
        fx("debug-report.json", "a report written where -o says"),
        &["debug-report", "-o", &abs(&report), "--json"],
    );
    // The zip's size depends on the machine: fixed.
    if let Some(dir) = out_dir() {
        let v: Value = serde_json::from_str(text.trim()).unwrap();
        let size = v["items"][0]["size"].as_u64().unwrap();
        let fixed = text.replace(&format!("\"size\":{size}"), "\"size\":2048");
        std::fs::write(dir.join("debug-report.json"), fixed).unwrap();
    }
}

// ---------------------------------------------------------------------
// Since CLI 2.3.0 (generated from tag v2.3.0, whose `rm`, `media` and
// mock are those of 2.2.0): files to the trash in batches, and the
// videos' links for the viewer
// ---------------------------------------------------------------------

/// O2 trashing a file as usual, and the session ending right after: the
/// next request of the run gets a 401.
struct DeleteThenExpire(Fake);

impl Respond for DeleteThenExpire {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let answer = self.0.respond(req);
        self.0 .0.lock().unwrap().session = false;
        answer
    }
}

#[tokio::test]
async fn cli23_rm_batches_and_videos() {
    if skip() {
        return;
    }
    let env = Env::new(account()).await;
    run(&env, fx("media-videos.json", "videos, newest first, each with its signed link, which the viewer streams"), &["media", "videos", "--json"]);
    run(&env, fx("rm-batch.json", "several files by ID in one run, as the app sends them to the trash"), &["rm", "101", "102", "103", "--json"]);
    // 100 is no file nor folder, and older than the newest file: not found
    // at once (a newer ID would be waited for as a fresh upload).
    run(&env, fx("rm-batch-partial.json", "several by ID, one not there: the others go (exit 6)"), &["rm", "105", "100", "112", "--json"]);

    let env = Env::new(account()).await;
    Mock::given(method("POST"))
        .and(path("/sapi/media/file"))
        .and(query_param("action", "delete"))
        .respond_with(DeleteThenExpire(env.fake.clone()))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    run(&env, fx("rm-batch-session-expired.json", "several by ID, the session ending after the first: the run stops there (exit 4)"), &["rm", "101", "102", "103", "--json"]);
}

// ---------------------------------------------------------------------
// CLI 2.3.0 again: what a run did when an ID is of two things, or the
// read after a change fails. The app reads what each item says it did
// (commands.rs `rm_left`, `unshared`; people.rs `change_result`).
// ---------------------------------------------------------------------

/// O2 answering the labels as the fake does until one is changed (named,
/// merged, its cover set), and with a 500 every time after it: the change
/// is done, the read the CLI makes to show it fails.
struct LabelsUnreadAfterChange(Fake, Arc<std::sync::atomic::AtomicBool>);

impl Respond for LabelsUnreadAfterChange {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        use std::sync::atomic::Ordering;
        let action = query(req, "action").unwrap_or_default();
        if action == "get" && self.1.load(Ordering::SeqCst) {
            return ResponseTemplate::new(500).set_body_json(json!({
                "error": {"code": "COM-1000", "message": "Internal error"}
            }));
        }
        let answer = self.0.respond(req);
        if ["save", "merge", "set-cover"].contains(&action.as_str()) {
            self.1.store(true, Ordering::SeqCst);
        }
        answer
    }
}

#[tokio::test]
async fn cli23_ids_of_two_kinds_and_unread_changes() {
    if skip() {
        return;
    }
    // A file whose ID is also an empty folder's: `rm <id>` takes a folder
    // ID first, and trashes an empty one without `-r`.
    let mut s = account();
    s.folders.push(folder(150, "Vacía", FOTOS));
    s.media.push(file(150, "foto.jpg", Some(FOTOS), "picture", 1_000_000, D_2026_06_15, D_2026_06_15));
    let env = Env::new(s).await;
    let (text, code) = run(&env, fx("rm-batch-folder-id.json", "a file's ID that is also an empty folder's: the folder goes, the file stays (exit 0)"), &["rm", "101", "150", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"kind\":\"folder\""), "{text}");
    assert!(env.state().media.iter().any(|m| id_of(&m["id"]) == 150));
    assert!(env.state().folders.iter().all(|f| f.id != 150));

    // A link already gone whose ID is a shared folder's: `unshare <id>`
    // falls through to the folder and removes its links.
    let mut s = account();
    s.folders.push(folder(402, "Compartida", ROOT));
    s.folder_links.push(json!({
        "id": 404, "folderid": 402, "foldername": "Compartida",
        "url": "https://cloud.o2online.es/share/fixture-folder-404", "usages": 0
    }));
    let env = Env::new(s).await;
    let (text, code) = run(&env, fx("unshare-link-and-folder-id.json", "the link to files 402 while the shared folder 402 has its ID too: refused (exit 2), nothing removed"), &["unshare", "402", "--json"]);
    assert_eq!(code, 2, "{text}");
    // The link to files removed elsewhere (the website, another device).
    env.state().file_links.retain(|l| id_of(&l["id"]) != 402);
    let (text, code) = run(&env, fx("unshare-gone-link-folder-id.json", "402 once that link is gone: the shared folder 402's link (404) goes instead"), &["unshare", "402", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"target_ids\":[402]"), "{text}");
    assert!(env.state().folder_links.iter().all(|l| id_of(&l["id"]) != 404));

    // A person named, two merged, a cover set, as the app sends them; O2
    // does each, then fails the read the CLI makes to show it.
    let env = Env::new(account()).await;
    let changed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    Mock::given(method("POST"))
        .and(path("/sapi/label"))
        .respond_with(LabelsUnreadAfterChange(env.fake.clone(), changed.clone()))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    let again = || changed.store(false, std::sync::atomic::Ordering::SeqCst);
    let (text, code) = run(&env, fx("labels-merge-unread.json", "a person merged into another; the labels' read after it fails (500): an error, though the merge was done"), &["--service", "o2", "labels", "merge", "--into", "201", "--json", "--", "202"]);
    assert_ne!(code, 0, "{text}");
    assert!(env.state().labels.iter().all(|l| id_of(&l["labelid"]) != 202));
    again();
    let (text, code) = run(&env, fx("labels-merge-gone.json", "the same merge again, after it: the person merged is no more (not_found, exit 3)"), &["--service", "o2", "labels", "merge", "--into", "201", "--json", "--", "202"]);
    assert_eq!(code, 3, "{text}");
    again();
    let (text, code) = run(&env, fx("labels-rename-unread.json", "a person named; the read after it fails: an error, though it was named"), &["--service", "o2", "labels", "rename", "--json", "--", "201", "Persona 2"]);
    assert_ne!(code, 0, "{text}");
    again();
    let (text, code) = run(&env, fx("labels-cover-unread.json", "a cover set; the read after it fails: an error, though it was set"), &["--service", "o2", "labels", "cover", "--json", "--", "201", "102"]);
    assert_ne!(code, 0, "{text}");
    let labels = env.state().labels.clone();
    let person = labels.iter().find(|l| id_of(&l["labelid"]) == 201).unwrap();
    assert_eq!((person["name"].as_str(), id_of(&person["coverid"])), (Some("Persona 2"), 102));
}

// ---------------------------------------------------------------------
// Since CLI 2.5.0 (generated from tag v2.5.0): typed IDs (`file:<id>`,
// `folder:<id>`, `link:<id>`), which the app sends wherever it names
// something by its ID, and a folder's `rm -r` that fails partway (2.4.0).
// The app reads what each item says it did (commands.rs `rm_left`,
// `folder_trashed`, `unshared`; move_parts.rs `remove`).
// ---------------------------------------------------------------------

/// O2 refusing to trash the folder `id` itself (`FOL-1036`, too many
/// items), after what was in it went: `rm -r` fails partway.
struct SoftdeleteRefused(Fake, u64);

impl Respond for SoftdeleteRefused {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        if query(req, "id").and_then(|i| i.parse::<u64>().ok()) == Some(self.1) {
            return sapi_error("FOL-1036", "Too many items to update");
        }
        self.0.respond(req)
    }
}

/// The account, with an empty folder `150` `Vacía` in /Fotos and a file
/// `150` `foto.jpg` there: one ID, two kinds.
fn account_with_same_ids() -> State {
    let mut s = account();
    s.folders.push(folder(150, "Vacía", FOTOS));
    s.media.push(file(150, "foto.jpg", Some(FOTOS), "picture", 1_000_000, D_2026_06_15, D_2026_06_15));
    s
}

#[tokio::test]
async fn cli25_typed_ids() {
    if skip() {
        return;
    }
    // `rm file:<id>`: the files, never the folder of that ID (2.3.0 took
    // the empty folder 150: `rm-batch-folder-id.json`).
    let env = Env::new(account_with_same_ids()).await;
    let (text, code) = run(&env, fx("rm-file-ids.json", "files by typed ID, one of them the ID of an empty folder too: both files go, the folder stays (exit 0)"), &["rm", "file:101", "file:150", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(env.state().folders.iter().any(|f| f.id == 150));
    assert!(env.state().media.iter().all(|m| id_of(&m["id"]) != 150));
    // One gone (and older than the newest file: not waited for).
    let (text, code) = run(&env, fx("rm-file-ids-partial.json", "files by typed ID, one not there: the other goes; the failed item's `target` is as given (exit 6)"), &["rm", "file:105", "file:100", "--json"]);
    assert_eq!(code, 6, "{text}");
    assert!(text.contains("\"target\":\"file:100\""), "{text}");

    // `mv`, `rename`, `share`, `cp` of the file 150, beside the folder 150.
    let env = Env::new(account_with_same_ids()).await;
    let (text, code) = run(&env, fx("mv-file-id.json", "the file 150 into the folder 5 by typed IDs, beside the folder 150: the file moves (exit 0)"), &["mv", "file:150", "folder:5", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"kind\":\"file\""), "{text}");
    let (text, code) = run(&env, fx("mv-folder-id.json", "the folder 150 into the folder 5 by typed IDs (exit 0)"), &["mv", "folder:150", "folder:5", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"kind\":\"folder\""), "{text}");
    let (text, code) = run(&env, fx("rename-file-id.json", "the file 150 renamed by its typed ID (exit 0)"), &["rename", "file:150", "foto 2.jpg", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\"kind\":\"file\""), "{text}");
    let (text, code) = run(&env, fx("share-file-id.json", "a link to the file 150 by its typed ID (exit 0)"), &["share", "file:150", "--json"]);
    assert_eq!(code, 0, "{text}");
    let (text, code) = run(&env, fx("cp-file-id.json", "the file 150 copied into the root by typed IDs (exit 0)"), &["cp", "file:150", "folder:1", "--json"]);
    assert_eq!(code, 0, "{text}");

    // `ls folder:<id>`, and one gone: not found, nothing named like it
    // tried.
    let env = Env::new(account()).await;
    run(&env, fx("ls-folder-id.json", "a folder's own listing by its typed ID, as move_parts asks (exit 0)"), &["ls", "folder:2", "--folder-only", "--json"]);
    let (text, code) = run(&env, fx("ls-folder-id-gone.json", "a folder's typed ID that is no folder's: not found (exit 3)"), &["ls", "folder:999", "--folder-only", "--json"]);
    assert_eq!(code, 3, "{text}");

    // `rm folder:<id>` without `-r`: an empty one goes; one with
    // something in it is refused before anything goes; one gone is not
    // found.
    let env = Env::new(account_with_same_ids()).await;
    let (text, code) = run(&env, fx("rm-folder-id-empty.json", "an empty folder by its typed ID, without -r, as move_parts removes one it emptied: it goes, the file 150 stays (exit 0)"), &["rm", "folder:150", "--json"]);
    assert_eq!(code, 0, "{text}");
    assert!(env.state().media.iter().any(|m| id_of(&m["id"]) == 150));
    let (text, code) = run(&env, fx("rm-folder-id-not-empty.json", "a folder with something in it by its typed ID, without -r: refused, nothing goes (exit 2)"), &["rm", "folder:2", "--json"]);
    assert_eq!(code, 2, "{text}");
    let (text, code) = run(&env, fx("rm-folder-id-gone.json", "the folder 150 again, gone: not found (exit 3), the file 150 untouched"), &["rm", "folder:150", "--json"]);
    assert_eq!(code, 3, "{text}");
    assert!(env.state().media.iter().any(|m| id_of(&m["id"]) == 150));
}

#[tokio::test]
async fn cli25_rm_folders() {
    if skip() {
        return;
    }
    // A folder with a subfolder, as the app deletes one.
    let env = Env::new(account()).await;
    let (text, code) = run(&env, fx("rm-folder-id-recursive.json", "a folder with files and a subfolder by its typed ID, -r -y as the app sends it (exit 0)"), &["rm", "folder:2", "-r", "-y", "--json"]);
    assert_eq!(code, 0, "{text}");

    // The folder itself refused once its content went.
    let env = Env::new(account()).await;
    Mock::given(method("POST"))
        .and(path("/sapi/media/folder"))
        .and(query_param("action", "softdelete"))
        .respond_with(SoftdeleteRefused(env.fake.clone(), FOTOS))
        .with_priority(1)
        .mount(&env.o2.server)
        .await;
    let (text, code) = run(&env, fx("rm-folder-partly-trashed.json", "a folder by its typed ID, -r -y; O2 refuses the folder itself (FOL-1036) once its files and subfolder went: `failed` with `trashed`, partial_failure (exit 6)"), &["rm", "folder:2", "-r", "-y", "--json"]);
    assert_eq!(code, 6, "{text}");
    assert!(text.contains("\"trashed\""), "{text}");
    assert!(env.state().folders.iter().any(|f| f.id == FOTOS));
}

#[tokio::test]
async fn cli25_unshare_links() {
    if skip() {
        return;
    }
    // The folder link 401 and the link to files 402, each by its typed ID.
    let env = Env::new(account()).await;
    let (text, code) = run(&env, fx("unshare-link-folder.json", "the folder link 401 by its typed ID (exit 0)"), &["unshare", "link:401", "--json"]);
    assert_eq!(code, 0, "{text}");
    let (text, code) = run(&env, fx("unshare-link-files.json", "the link to files 402 by its typed ID (exit 0)"), &["unshare", "link:402", "--json"]);
    assert_eq!(code, 0, "{text}");

    // The link to files 402 beside the shared folder 402 (its link 404):
    // `link:402` is only ever the link. Once gone, not found: the folder's
    // link stays (2.3.0 removed it: `unshare-gone-link-folder-id.json`).
    let mut s = account();
    s.folders.push(folder(402, "Compartida", ROOT));
    s.folder_links.push(json!({
        "id": 404, "folderid": 402, "foldername": "Compartida",
        "url": "https://cloud.o2online.es/share/fixture-folder-404", "usages": 0
    }));
    let env = Env::new(s).await;
    let (text, code) = run(&env, fx("unshare-link-beside-folder-id.json", "the link to files 402 by its typed ID, while the shared folder 402 has that ID too: only the link goes (exit 0)"), &["unshare", "link:402", "--json"]);
    assert_eq!(code, 0, "{text}");
    let (text, code) = run(&env, fx("unshare-link-gone.json", "link:402 again, gone: not found (exit 3); the folder 402's link stays"), &["unshare", "link:402", "--json"]);
    assert_eq!(code, 3, "{text}");
    assert!(env.state().folder_links.iter().any(|l| id_of(&l["id"]) == 404));

    // A link to files whose ID a folder link has too: which to remove
    // isn't known, so neither goes.
    let mut s = account();
    s.file_links.push(json!({
        "id": 401, "url": "https://cloud.o2online.es/share/fixture-files-401",
        "creationdate": D_2026_12_01, "numberofmedia": 1,
        "cover": {"id": "112", "type": "file", "name": "notas.txt"}
    }));
    let env = Env::new(s).await;
    let (text, code) = run(&env, fx("unshare-link-both.json", "link:401 when a folder link and a link to files both have that ID: refused (exit 2), neither removed"), &["unshare", "link:401", "--json"]);
    assert_eq!(code, 2, "{text}");
}
