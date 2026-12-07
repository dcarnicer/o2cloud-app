# Transfers: what the app reads from 1.x, and where it is in 2.2.0

The guide for phase 6 of `V2_PLAN.md`. Line numbers are those of `2d200ad`
(before phase 1); the fixtures named are in this directory (`MANIFEST.md`).

## Events

- `file` → `item`. The `summary` and `error` events are gone: both are in
  `end` (`end.summary`, `end.error`), which is always the last line.
- `start` has `schema: 2`, `run`, and `dry_run` (`upload-dir`,
  `download-dir` only). A run that fails before starting still writes
  `start` (`files`/`bytes` null), then `end` with `summary: {}`.
- `"event"` is the first key of every line.

## `cli.rs`

- `progress_bytes` (397-407) still works: `{"event":"progress","local"|"rel","bytes","size"}`.
  `bytes` is per file and adds up across parts; parts already in the cloud
  aren't counted (a resumed split never reaches `size`); a busy retry goes
  back to the start of that piece; the last `progress` can stop short of
  `size`. The `item` is what says a file is done. A single `fetch_max`
  counter is only right with one file per run.
- `waiting_event` (376-394) works unchanged: unanswered
  `{"name","reason":"unanswered","patience_s":N}`; validating
  `{"name","reason":"validating","sapi_code":"MED-1017","patience_s":null}`
  (1.x had `code`).
- Login-window marker (425, 683-690): 2.x never opens it without a
  terminal; the run ends with exit 4 and `session_expired`.
- `child.kill()` (687, 699) and `kill_on_drop` are SIGKILL: no `end` line,
  exit -1. Only `stop_children` (573-590, SIGTERM) gets `end` with
  `cancelled` and exit 130.
- `--bwlimit {n}B` is accepted.
- **`config.toml`**: a user's CLI `config.toml` sets `jobs`, `bwlimit` and
  `on_conflict` when the flag is absent. The app must pass every flag it
  relies on explicitly.

## `transfer.rs`

- `upload_args` (452-465), Ask: passes no `--on-conflict` and relies on the
  no-terminal default `fail`; a `config.toml` `on_conflict` would override
  it. Pass `--on-conflict fail`.
- `-j`: a single-file `upload` ignores it; files only go at once when one
  run has several. The app sends one file per run.
- `upload_result` (469-520):
  - 476-486: `last("error")` → `end.error`; `session_expired`,
    `not_logged_in` and `conflict` keep their codes.
  - 487: `last("file")` → the `item` (with several files, match by `local`).
  - 491-500: `action: "differs"` → `skipped` + `reason: "differs"`, with
    the cloud's `ids` (`upload-parts-differs.jsonl`). New: `skipped` +
    `same` (`upload-same.jsonl`).
  - 507-516: `error` is always an object now, so `is_string()` no longer
    tells cases apart. Another-size conflict: `existing` {`size`,
    `modified`, `ids`}, `error`, `ids: []`. A part there twice: `error`,
    no `existing` (`upload-parts-repeated.jsonl`).
  - 517: a failure before the totals are known: `start` (`files: null`) +
    `end`, no item.
  - Exit codes for one file: 0; 5 conflict; 1 refused (`api_error`); 7
    `server_error`/`network` (504 or a dropped connection, after a
    `waiting`); 4 (item `failed`, code `session_expired`); 130 cancelled.
- `UploadOutput` (types.rs 310-325; transfer.rs 1331, 1495, 1627): `id` →
  `ids[0]`; `parts` → `ids` (more than one: parts; a resume lists every
  part, those already there too). `duplicates_trashed` and `sha256` keep
  their names; `sha256` is missing when the run didn't send every byte
  (resume, skipped).
- Conflict (`conflict_message` 624-632; commands.rs 2049-2061, 3681-3684;
  main.ts 263-270, 4930-4939): `cloud.size`/`cloud.modified` →
  `existing.size`/`existing.modified` (ISO); `existing.ids` is new;
  `name`, `size`, `modified`, `local` (absolute) stay.
- `refused` (543-559): a 400 with a SAPI code says `Upload failed (status
  400 …): {"error":{"code":"<redacted>"…`, with `status: 400` and
  `sapi_code` set (the CLI redacts the code from the text); only an O2
  error envelope with HTTP 200 says `Upload rejected: … (MED-1050)`, with
  `status: null`. Read `error.sapi_code`. The "it's a PNG image named
  .jpg" hint is in both.
- `worth_retrying` (160-182): the texts it looks for still match, but
  `error.retryable` and `error.status` say it directly now.
- Validating (382-389) assumes the wait comes after the file is sent. In
  2.2.0 an overwrite first renames the old copy aside, which can emit
  `retry` × 8 (`validating`, no `name`), then `waiting`, then the upload
  (`upload-overwrite-validating.jsonl`).
- `download_attempt` (690-725): without a format flag stdout is empty
  (`download-no-format.txt`); exit codes still apply (5 if the file is
  there, 3 not found). The `.<name>.o2dl` marker is unchanged.

## `sync_dir.rs`

- Dry run (166-173): `file`/`summary`/`error` → `item`/`end.summary`/
  `end.error`. The `--delete` fallback (133) still works: the message still
  has "--delete" (exit 2, `upload-dir-delete-refused.jsonl`).
- `take_plan_event` (67-81): `action: "delete"` → `"deleted"`; `cloud`
  (relative to the folder) → `path` (whole cloud path) and `name`;
  `folder: bool` → `kind: "folder"`; `files`, `folders`, `duplicates` keep
  their names. Deletions have no `local`/`rel`.
- `take_plan_summary` (84-95): `upload`/`update`/`resume` →
  `uploaded`/`updated`/`resumed`; `delete` → `deleted`; `delete_folders` →
  `deleted_folders`. `unchanged` and `older` are gone: `skipped` counts
  same + older + differs + empty, so count the items' reasons. `bytes` is
  null in a dry run.
- `Progress::take` (220-289): progress has only `rel`; items have `rel`
  and an absolute `local`: key `in_flight` by `rel` (224, 233, 257).
  `delete_withheld` (239) is an array of strings. Tell deletions by the
  missing `rel` (246), not by `cloud`. `older`/`empty`/`differs` (260) →
  `skipped` + `reason`. `error` (252, 275) is an object: read `.message`.
  New: `failed` items with code `session_expired` are files not done
  (`summary.not_done`), not failures; the run exits 4.
- Exit codes (419-429): 6 also when `delete_withheld` is non-empty or
  `delete_failed` > 0 with every upload done; 6 wins over 5; 130 on
  cancel. With `--update`, `conflict`/`differs` never happen.

## `download_dir.rs`

- Progress (51, 60, 63): `rel`, which includes the folder's own name
  (`Fotos/a.txt`): key by `rel`.
- **Manifest detection (73) breaks silently**: `path` is now the cloud
  path (`/Fotos/a.txt`). Use `local`, or the `.o2manifest.json` /
  `.o2split.json` detection gets cloud paths.
- Failures (82-86): `cloud` → `path`; `error` → `error.message`.
- Files already there come first.
- Session expiry: files not started are `failed` with code `not_done`,
  counted in `failed`; exit 4. Any failed file: exit 6.

## Order, cancellation, partial failures

- With `-j 4`, items come as files finish (dry runs too), and progress
  lines of up to 4 files interleave, keyed by `local` (`upload`) or `rel`
  (directory commands).
- Deletions come after the files. `upload-dir` real run: folders, then
  files; `download-dir`: files, then folders.
- SIGTERM: items already written stay, the file in flight gets none, and
  `end` has `summary: {}` and `error.code` `cancelled`, exit 130.
- Several files in one `upload`: some failed → `partial_failure`, exit 6;
  all failed → the first error's code; only conflicts → exit 5; session
  expired → the rest are `failed` with `session_expired`, exit 4.

## Where 2.2.0 differs from SCHEMA.md

- The item error code `not_done` is only `download-dir`'s; `upload-dir`
  and `upload` say `session_expired` for files never started.
- `retry.name` is only on busy retries of an upload body.
- `waiting` (validating) has `sapi_code`, and `patience_s` null.
- Failed `upload` items have no `size` or `folderid`; files `upload-dir`
  never started have no `size`.
- Conflict `ids`: a real run's is `[]` (the cloud's are in `existing`); a
  dry run's has the cloud's IDs and no `existing` or `error`. A dry run's
  `skipped`/`same` has `ids: []`.
- SAPI codes in messages are `<redacted>`.
- `download-dir`: `action`/`reason` come after `size`; deletions have
  `size: null` in a real run (not in the dry run) and `folderid: null`; its
  trash is `<dest>/<Folder>/.o2cloud-trash/<ISO with dashes>`.
- `upload-zip`: `zip_kept` comes after the item and before `end`.
