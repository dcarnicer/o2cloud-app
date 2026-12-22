# CLI 2.x transfer fixtures (schema 2)

Real stdout of `o2cloud` 2.2.0 (tag `v2.2.0`; the last sections', 2.5.0 and
2.7.1)
for `upload`, `upload-zip`, `upload-dir`, `download` and `download-dir`,
captured by running the CLI's
debug build against the mock O2 Cloud of its own integration tests
(`tests/common`: a loopback wiremock server, a temporary config/cache dir,
`O2CLOUD_KEYCHAIN=0`). No real account or session was involved. All files
are `mock run`s: nothing here is hand-written.

- `.jsonl`: `--json-lines` (alias of `--format jsonl`), one event a line.
- `.json`: `--json` (alias of `--format json`), one object.
- `.txt`: a run without a format (human output): its stdout.

The args are the app's own where the app runs that command
(`transfer.rs::upload_args`, `sync_dir.rs::sync_args`,
`download_dir.rs::download_folder`, `transfer.rs::download_attempt`), with
`--bwlimit <rate>B` appended as `cli.rs::with_speed_limit` does when a speed
limit is set. Rows whose scenario starts with "NOT an app invocation",
"Format flag added", "Several files in one run" or "2.x mirror to disk" use
args the app doesn't pass today; they show the shapes phase 6 may adopt or
that the app's current args can't produce.

## Normalization

Applied to stdout and to the args below (`normalize` in the generator):

| In the fixture | Stands for |
|---|---|
| `/fixture` | the test's temporary dir (its raw and canonical paths). Local files are in `/fixture/local` (the run's cwd) |
| `http://127.0.0.1:9999` | the mock server or proxy (never printed on stdout in these runs) |
| `"run":"00000000"` | the run ID (8 hex digits, random) |
| `/fixture/cache/o2cli/zips/SLOT/` | `upload-zip`'s kept-zip slot (first 24 hex digits of the SHA-256 of the source path) |
| `.o2cloud-trash/2026-01-01T00-00-00Z` | `download-dir`'s local trash, stamped with the run's time |

Every local and cloud file is dated 2024-05-01T10:00:00Z (`T`), or a day
either side where a test needs newer/older, so `modified`, `existing` and
`sha256` are the same on every run (except the zip's, below).

An env `O2CLOUD_TEST_SERVER=http://127.0.0.1:9999` in a row is a proxy in
front of the mock (`tests/common::dropping`) that drops the connection of
the first matching request.

`O2CLOUD_PART_SIZE=1000` (env, debug builds) stands in for the 4000 MiB part
size, so a 2500-byte file goes up in 3 parts (`.001`–`.003`); output shapes are
those of a real split.

## Nondeterministic parts

Tests should not compare these byte for byte:

- `progress` lines (how many, their `bytes`, how they interleave):
  `*-progress.jsonl`. They come at most every 250 ms per file; the last one
  may stop short of `size` (`download-progress.jsonl`): the `item` is the
  completion signal.
- The order of `item` lines of files transferred at once (`-j 4` by default in
  `upload-dir`/`download-dir`, and in `upload` with several files): every
  `upload-dir-*` and `download-dir*` fixture, `upload-dir-session-expired.jsonl`.
  `upload-several-j4.jsonl` is ordered b, c, a by mock delays (900/100/500 ms).
  Dry-run items are emitted as the per-file futures finish too.
- `retry` `wait_ms` for `busy`/`server`/`connection`: backoff plus 100–499 ms
  of jitter (`api.rs::backoff`); `validating` is always 1500.
- `upload-dropped.jsonl`: the network error's message depends on when the
  connection drops.
- `upload-zip.jsonl`: the zip's `sha256` (the CLI writes its entries with the
  time they were zipped, `zip::SimpleFileOptions::default()`); its `size` is
  stable.
- `*-cancelled.jsonl`: which items were out before SIGTERM.

## Fixtures

### upload

| File | Exact args | Scenario | Exit | Source |
|---|---|---|---|---|
| `upload-cancelled.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | SIGTERM while the upload waits for its answer: end with error cancelled, exit 130, no item | 130 | mock run (`upload_cancelled`) |
| `upload-conflict.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | a.txt there with another size, no --on-conflict (the app's Ask): conflict, `existing`, exit 5 | 5 | mock run (`upload_conflicts`) |
| `upload-dropped.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2`<br>env `O2CLOUD_TEST_SERVER=http://127.0.0.1:9999` | the upload's connection dropped once all was sent: waiting (unanswered), not listed, failed with network, exit 7 | 7 | mock run (`upload_dropped`) |
| `upload-one-progress.jsonl` | `upload /fixture/local/photo.jpg --json-lines --folder 2 --bwlimit 262144B` | one 600 KB file with the app's speed limit: progress events keyed by `local` | 0 | mock run (`upload_one_progress`) |
| `upload-one.json` | `upload /fixture/local/a.txt --json --folder 2` | one small file uploaded (sha256 present) | 0 | mock run (`upload_one`) |
| `upload-one.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | one small file uploaded (sha256 present) | 0 | mock run (`upload_one`) |
| `upload-overwrite-validating.jsonl` | `upload /fixture/local/a.txt --json-lines --on-conflict overwrite --folder 2` | --on-conflict overwrite while O2 still validates the old copy (MED-1017 x10): retry (validating) x8, waiting (validating), retry, then updated | 0 | mock run (`upload_overwrite_validating`) |
| `upload-overwrite.jsonl` | `upload /fixture/local/a.txt --json-lines --on-conflict overwrite --folder 2` | a.txt there with another size, --on-conflict overwrite: updated, `replaced` (old copy stepped aside, then trashed) | 0 | mock run (`upload_conflicts`) |
| `upload-parts-differs.jsonl` | `upload /fixture/local/big.bin --json-lines --on-conflict skip --folder 2`<br>env `O2CLOUD_PART_SIZE=1000` | a split upload with --on-conflict skip whose part 1 there is of another version: skipped, reason differs (1.x: action differs) | 0 | mock run (`upload_in_parts`) |
| `upload-parts-repeated.jsonl` | `upload /fixture/local/big.bin --json-lines --folder 2`<br>env `O2CLOUD_PART_SIZE=1000` | a file in parts whose part 1 is there twice, one copy not of this file, no --on-conflict: conflict with an error object naming the IDs and no `existing` (1.x: `error` string), exit 5 | 5 | mock run (`upload_parts_repeated`) |
| `upload-parts-resume.jsonl` | `upload /fixture/local/big.bin --json-lines --on-conflict skip --folder 2`<br>env `O2CLOUD_PART_SIZE=1000` | a split upload resumed with --on-conflict skip (the app's resume): part 1 there, 2 and 3 sent; uploaded, no sha256 | 0 | mock run (`upload_in_parts`) |
| `upload-parts.jsonl` | `upload /fixture/local/big.bin --json-lines --folder 2`<br>env `O2CLOUD_PART_SIZE=1000` | a file stored in 3 parts (O2CLOUD_PART_SIZE=1000 stands in for 4000 MiB): ids lists the parts | 0 | mock run (`upload_in_parts`) |
| `upload-refused-one-of-two.jsonl` | `upload /fixture/local/a.txt /fixture/local/b.txt --json-lines --folder 2` | two files, b.txt refused (400, COM-1001): one uploaded, one failed, partial_failure, exit 6 | 6 | mock run (`upload_refusals`) |
| `upload-refused.jsonl` | `upload /fixture/local/bad.jpg --json-lines --folder 2` | one file refused (400, MED-1050; a PNG named .jpg): failed item with error object, run error, exit 1 | 1 | mock run (`upload_refusals`) |
| `upload-rejected.jsonl` | `upload /fixture/local/bad.jpg --json-lines --folder 2` | one file refused with a 200 and a SAPI error envelope (MED-1050; a PNG named .jpg): "Upload rejected", status null, sapi_code MED-1050, exit 1 | 1 | mock run (`upload_rejected_in_envelope`) |
| `upload-retry-busy.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | the upload answered 503 once: a retry event (busy, status 503, name), then uploaded. As 2.2.0 did it: since 2.3.2 a 503 once all was sent is looked for first (`upload-503-not-found.jsonl`) | 0 | mock run (`upload_retry_busy`) |
| `upload-retry-connection.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2`<br>env `O2CLOUD_TEST_SERVER=http://127.0.0.1:9999` | the first folder-list request's connection dropped: a retry event (connection) before the run knows its totals, written after start | 0 | mock run (`upload_retry_connection_before_start`) |
| `upload-retry-server.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | the folder's listing answered 502 once: a retry event (server, status 502, no name), then uploaded | 0 | mock run (`upload_retry_server`) |
| `upload-same.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | the folder has a.txt with the same size: skipped, reason same, the cloud's ids | 0 | mock run (`upload_already_there`) |
| `upload-session-expired-before-start.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | the session expired before the run started (no terminal: no login window): session_expired, exit 4 | 4 | mock run (`upload_session_expired`) |
| `upload-session-expired.jsonl` | `upload /fixture/local/a.txt --json-lines --folder 2` | the upload answered 401: failed item (session_expired), exit 4 | 4 | mock run (`upload_session_expired`) |
| `upload-several-j1.jsonl` | `upload /fixture/local/a.txt /fixture/local/b.txt /fixture/local/c.txt --json-lines -j 1 --folder 2` | Several files in one run (the app sends one a run today): three files with -j 1: one at a time, items in the order given | 0 | mock run (`upload_several`) |
| `upload-several-j4-progress.jsonl` | `upload /fixture/local/v1.mp4 /fixture/local/v2.mp4 /fixture/local/v3.mp4 --json-lines --folder 2 --bwlimit 262144B` | Several files in one run (the app sends one a run today): three 300 KB files at once (-j 4) with a speed limit: progress of several files interleaved | 0 | mock run (`upload_several_progress`) |
| `upload-several-j4.jsonl` | `upload /fixture/local/a.txt /fixture/local/b.txt /fixture/local/c.txt --json-lines --folder 2` | Several files in one run (the app sends one a run today): three files, default -j (4): items in the order they end (b, c, a), not the order given | 0 | mock run (`upload_several`) |
| `upload-skip.jsonl` | `upload /fixture/local/a.txt --json-lines --on-conflict skip --folder 2` | a.txt there with another size, --on-conflict skip: skipped, reason differs | 0 | mock run (`upload_conflicts`) |
| `upload-unanswered-found.jsonl` | `upload /fixture/local/big.mov --json-lines --folder 2` | the upload answered 504 and the file showed up in the folder: waiting (unanswered, patience_s), then uploaded | 0 | mock run (`upload_unanswered`) |
| `upload-unanswered-not-found.jsonl` | `upload /fixture/local/big.mov --json-lines --folder 2` | the upload answered 504 and never showed up: waiting (unanswered), then failed with server_error 504, exit 7 | 7 | mock run (`upload_unanswered`) |

### upload-zip (not used by the app: it zips the folder itself and runs `upload`)

| File | Exact args | Scenario | Exit | Source |
|---|---|---|---|---|
| `upload-zip-discard.jsonl` | `upload-zip /fixture/local/album --discard --json-lines` | upload-zip --discard after a failure: the kept zip deleted (action deleted), summary.discarded | 0 | mock run (`upload_zip`) |
| `upload-zip-kept.jsonl` | `upload-zip /fixture/local/album -f 2 --json-lines` | upload-zip refused: failed item, phase zip_kept, summary.zip.kept true, exit 1 | 1 | mock run (`upload_zip`) |
| `upload-zip.jsonl` | `upload-zip /fixture/local/album -f 2 --json-lines` | upload-zip: start with null totals, phase zipping, phase zipped, the zip's item, end with summary.zip | 0 | mock run (`upload_zip`) |

### upload-dir («Sincronizar carpeta»)

| File | Exact args | Scenario | Exit | Source |
|---|---|---|---|---|
| `upload-dir-cancelled.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --json-lines` | SIGTERM during a sync: the files done have items, the one in flight none; end cancelled, exit 130 | 130 | mock run (`upload_dir_cancelled`) |
| `upload-dir-conflict.jsonl` | `upload-dir /fixture/local/pics -f 2 --json-lines` | NOT an app invocation: real run without --update: conflicts with `existing` and error objects, exit 5 | 5 | mock run (`upload_dir_dry_runs_without_update`) |
| `upload-dir-delete-refused.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --delete --dry-run --json-lines` | sync dry run with --delete of an empty directory: refused, the message names --delete (the app retries without it), invalid, exit 2 | 2 | mock run (`upload_dir_delete_refused`) |
| `upload-dir-delete-withheld.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --delete --delete-max 3 --json-lines` | sync with --delete where one upload is refused: failed item, no deletions, delete_withheld (a list of strings), partial_failure, exit 6 | 6 | mock run (`upload_dir_runs`) |
| `upload-dir-dry-run-delete.json` | `upload-dir /fixture/local/pics --update -f 2 --delete --dry-run --json` | the same dry run with --json: one object, dry_run true | 0 | mock run (`upload_dir_dry_runs`) |
| `upload-dir-dry-run-delete.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --delete --dry-run --json-lines` | sync dry run with --delete: as above, plus deleted items (a file, a folder with files/folders counts, cloud paths); summary deleted, deleted_folders | 0 | mock run (`upload_dir_dry_runs`) |
| `upload-dir-dry-run-duplicates.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --delete --dry-run --json-lines` | sync dry run with --delete where same.txt is in the cloud twice, alike: skipped same with `duplicates` (the extra copy's ids) | 0 | mock run (`upload_dir_duplicates`) |
| `upload-dir-dry-run-no-update.jsonl` | `upload-dir /fixture/local/pics -f 2 --dry-run --json-lines` | NOT an app invocation: dry run without --update (no terminal: --on-conflict fail): files of another size are conflicts | 0 | mock run (`upload_dir_dry_runs_without_update`) |
| `upload-dir-dry-run-resume.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --dry-run --json-lines`<br>env `O2CLOUD_PART_SIZE=1000` | sync dry run of a file in parts with part 1 already there: resumed (a dry run's word only) | 0 | mock run (`upload_dir_dry_run_resume`) |
| `upload-dir-dry-run-skip.jsonl` | `upload-dir /fixture/local/pics -f 2 --on-conflict skip --dry-run --json-lines` | NOT an app invocation: dry run with --on-conflict skip: files of another size skipped, reason differs | 0 | mock run (`upload_dir_dry_runs_without_update`) |
| `upload-dir-dry-run.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --dry-run --json-lines` | sync dry run (--update): uploaded (new, with a new folder), updated (replaced), skipped same / older / empty; new_folders; bytes null | 0 | mock run (`upload_dir_dry_runs`) |
| `upload-dir-duplicates.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --delete --delete-max 0 --json-lines` | the same sync for real (--delete --delete-max 0): the extra copy goes to the trash, `duplicates_trashed` | 0 | mock run (`upload_dir_duplicates`) |
| `upload-dir-progress.jsonl` | `upload-dir /fixture/local/videos --update -f 2 --json-lines --bwlimit 262144B` | sync of two 300 KB files with a speed limit: progress events keyed by `rel`, interleaved | 0 | mock run (`upload_dir_progress`) |
| `upload-dir-session-expired.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --json-lines` | sync whose uploads answer 401: every file a failed item with code session_expired, summary not_done (not failed), exit 4 | 4 | mock run (`upload_dir_session_expired`) |
| `upload-dir-update-delete.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --delete --delete-max 3 --json-lines` | sync with --delete --delete-max 3, real run: as above, then deleted items for the cloud's gone.txt and oldsub/; summary deleted, deleted_folders, delete_failed, delete_withheld [] | 0 | mock run (`upload_dir_runs`) |
| `upload-dir-update.jsonl` | `upload-dir /fixture/local/pics --update -f 2 --json-lines` | sync (--update), real run: uploaded x2 (rel, folderid of the new folder), updated with replaced, skipped same/older/empty | 0 | mock run (`upload_dir_runs`) |

### download

| File | Exact args | Scenario | Exit | Source |
|---|---|---|---|---|
| `download-cancelled.jsonl` | `download 10 -o /fixture/local/a.txt --json-lines` | Format flag added (the app runs `download` without one today): SIGTERM while a download waits for its data: end cancelled, exit 130 | 130 | mock run (`download_cancelled`) |
| `download-exists.jsonl` | `download 10 -o /fixture/local/a.txt --json-lines` | Format flag added (the app runs `download` without one today): a download onto a file that is there: refused, conflict, exit 5 | 5 | mock run (`download_variants`) |
| `download-into-folder.jsonl` | `download 10 -o /fixture/local/into --json-lines` | Format flag added (the app runs `download` without one today): download -o <existing folder> (new in 2.0): saved in it under its name | 0 | mock run (`download_variants`) |
| `download-no-format.txt` | `download 10 -o /fixture/local/dl/a.txt` | download <id> -o <file> exactly as the app runs it today (no format): nothing on stdout | 0 | mock run (`download_one`) |
| `download-not-found.jsonl` | `download 999 -o /fixture/local/x.txt --json-lines` | Format flag added (the app runs `download` without one today): a download of an ID the account doesn't have: not_found, exit 3 | 3 | mock run (`download_variants`) |
| `download-parts.jsonl` | `download /Fotos/big.bin -o /fixture/local/big.bin --json-lines`<br>env `O2CLOUD_PART_SIZE=1000` | Format flag added (the app runs `download` without one today): a file in 3 parts downloaded by its base path and joined: ids lists the parts | 0 | mock run (`download_variants`) |
| `download-progress.jsonl` | `download 11 -o /fixture/local/v.mp4 --json-lines --bwlimit 262144B` | Format flag added (the app runs `download` without one today): a 600 KB download with a speed limit: progress events keyed by `local` | 0 | mock run (`download_variants`) |
| `download.json` | `download 10 -o /fixture/local/dl/a.txt --json` | Format flag added (the app runs `download` without one today): download <id> -o <file> --json | 0 | mock run (`download_one`) |
| `download.jsonl` | `download 10 -o /fixture/local/dl/a.txt --json-lines` | Format flag added (the app runs `download` without one today): download <id> -o <file> --json-lines: start, item (local absolute, path in the cloud), end | 0 | mock run (`download_one`) |

### download-dir

| File | Exact args | Scenario | Exit | Source |
|---|---|---|---|---|
| `download-dir-cancelled.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines` | SIGTERM during download-dir: items of the files done, none for the one in flight; end cancelled, exit 130 | 130 | mock run (`download_dir_cancelled`) |
| `download-dir-delete-withheld.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines --update --delete` | 2.x mirror to disk (the app runs `download-dir` without `--update`/`--delete` today): download-dir --update --delete where a download fails: nothing moved aside, delete_withheld, exit 6 | 6 | mock run (`download_dir_mirror`) |
| `download-dir-failed.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines` | download-dir where one file answers 404: failed item with error object, partial_failure, exit 6 | 6 | mock run (`download_dir_runs`) |
| `download-dir-progress.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines --bwlimit 262144B` | download-dir of two 300 KB files with a speed limit: progress keyed by `rel`, interleaved | 0 | mock run (`download_dir_progress`) |
| `download-dir-session-expired.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines` | download-dir whose session expires after the listing: the files not started are failed items with code not_done, exit 4 | 4 | mock run (`download_dir_runs`) |
| `download-dir-update-delete-dry-run.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines --update --delete --dry-run` | 2.x mirror to disk (the app runs `download-dir` without `--update`/`--delete` today): download-dir --update --delete --dry-run: what would change, deleted items for local extras (path null, ids []), trash null | 0 | mock run (`download_dir_mirror`) |
| `download-dir-update-delete.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines --update --delete` | 2.x mirror to disk (the app runs `download-dir` without `--update`/`--delete` today): download-dir --update --delete: updated, skipped older, downloaded, local extras deleted (moved into .o2cloud-trash/<time>) | 0 | mock run (`download_dir_mirror`) |
| `download-dir-update.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines --update` | 2.x mirror to disk (the app runs `download-dir` without `--update`/`--delete` today): download-dir --update: updated (old copy into .o2cloud-trash), skipped older, downloaded; summary trash | 0 | mock run (`download_dir_mirror`) |
| `download-dir.json` | `download-dir 2 -o /fixture/local/out --json` | the same with --json | 0 | mock run (`download_dir_runs`) |
| `download-dir.jsonl` | `download-dir 2 -o /fixture/local/out --json-lines` | download-dir as the app runs it: downloaded x2 (rel with the folder's name, local absolute, path in the cloud), skipped same | 0 | mock run (`download_dir_runs`) |

### Since CLI 2.5.0 (`cli25_` tests, tag `v2.5.0`)

The folder and the file by their typed IDs, as the app sends them since
2.5.0 (`--folder folder:<id>`, `download file:<id>`, `download-dir
folder:<id>`, a file in parts as `folder:<id>/<name>`); names the service
never takes (`.tmp`, 2.4.2; a leading dot, 2.4.1) and Movistar Cloud's
`MED-1048` (2.4.1), each refused in an error envelope with a 200, which
is when the CLI adds its hint; and an upload answered 503 once all of it
was sent, looked for first (2.3.2).

| File | Args | Scenario | Exit | Source |
|---|---|---|---|---|
| `upload-folder-id.jsonl` | `upload /fixture/local/a.txt --json-lines --on-conflict fail --folder folder:2` | into the folder by its typed ID: uploaded | 0 | mock run (`cli25_typed_folder_and_file`) |
| `download-file-id.json` | `download file:10 -o /fixture/local/dl/a.txt --json` | the file by its typed ID, as `download_attempt` runs it | 0 | mock run (`cli25_typed_folder_and_file`) |
| `download-parts-folder-id.json` | `download folder:2/big.bin -o /fixture/local/big.bin --json` (env `O2CLOUD_PART_SIZE=1000`) | a file in 3 parts by its folder's typed ID and its name (`transfer.rs::split_target`): downloaded and joined | 0 | mock run (`cli25_typed_folder_and_file`) |
| `download-dir-folder-id.jsonl` | `download-dir folder:2 -o /fixture/local/out --json-lines` | the folder by its typed ID: 2 downloaded, 1 the same | 0 | mock run (`cli25_typed_folder_and_file`) |
| `upload-tmp.jsonl` | `upload /fixture/local/notas.tmp --json-lines --on-conflict fail --folder folder:2` | refused before it's sent: the service doesn't take a name ending in `.tmp` (`invalid`) | 2 | mock run (`cli25_names_refused`); `src/api.rs` (`upload_name_problem`) |
| `upload-dot-name.jsonl` | `upload /fixture/local/.perfil --json-lines --on-conflict fail --folder folder:2` | `COM-1011` in an error envelope: the hint says the service doesn't take a name that starts with a dot | 1 | mock run (`cli25_names_refused`); `src/api.rs` (`rejection_hint`) |
| `upload-med-1048-movistar.jsonl` | `upload /fixture/local/video.mov --json-lines --on-conflict fail --folder folder:2` (a Movistar Cloud session) | `MED-1048` in an error envelope: the hint says Movistar Cloud limits this account's uploads for now, and smaller files may still go | 1 | mock run (`cli25_names_refused`); `src/api.rs` (`rejection_hint`) |
| `upload-dir-tmp-dry-run.jsonl` | `upload-dir /fixture/local/pics --update -f folder:2 --delete --dry-run --json-lines` | a sync's dry run with a `.tmp` in the folder: a `failed` item for it, `beyond_limits: 1`; the deletions are still listed | 0 | mock run (`cli25_names_refused`); `src/ops/upload_dir.rs` |
| `upload-dir-tmp.jsonl` | `upload-dir /fixture/local/pics --update -f folder:2 --delete --json-lines` | the same for real: the rest goes up, the `.tmp` fails, nothing goes to the trash (`delete_withheld`), `partial_failure` | 6 | mock run (`cli25_names_refused`); `src/ops/upload_dir.rs` |
| `upload-503-not-found.jsonl` | `upload /fixture/local/a.txt --json-lines --on-conflict fail --folder folder:2` | answered 503 once sent: a `waiting` event (`unanswered`, `patience_s` 120), not found in the folder after it, failed (`server_error`, retryable); never sent twice | 7 | mock run (`cli25_upload_503_looked_for`); `src/ops/upload.rs` |

The tests above these, run on `v2.5.0` too, came out as from 2.2.0 but
for what varies between runs (the order files end in, retry waits,
progress lines, the zip) and `upload-retry-busy.jsonl`: since 2.3.2 a
503 once all was sent is looked for first, and with the mock not storing
it the run ends as `upload-503-not-found.jsonl`. The 2.2.0 files stay.

Not captured: Movistar Cloud's stall when it limits an account's uploads
(the CLI's note "Movistar Cloud also stops reading an upload when it
limits the size of this account's uploads…", a `network` error, 2.4.1):
it takes the CLI's 120 s without a byte moving. The app's test builds
the error from the CLI's words (`transfer.rs`).

### Since CLI 2.7.1 (`cli271_` tests, tag `v2.7.1`)

Files go up whole up to 4 GiB (to 4000 MiB before), and one between those
sizes whose parts are in the folder, from an older CLI, stays in parts:
what `transfer.rs::goes_in_parts` tells beforehand. With the real sizes, no
`O2CLOUD_PART_SIZE`: the local files are sparse, and only
`upload-old-parts-resume.jsonl` sends anything (1000 bytes).

| File | Args | Scenario | Exit | Source |
|---|---|---|---|---|
| `upload-4gib-same.jsonl` | `upload /fixture/local/copia.tar.000 --json-lines --on-conflict fail --folder folder:2` | exactly 4 GiB, there whole: skipped, reason same, one id | 0 | mock run (`cli271_whole_4_gib_there`) |
| `upload-old-parts-same.jsonl` | `upload /fixture/local/video.mov --json-lines --on-conflict skip --folder folder:2` | 4000 MiB + 1000 bytes, there in an older CLI's parts: skipped, `ids` lists the parts | 0 | mock run (`cli271_old_parts_there`) |
| `upload-old-parts-resume.jsonl` | `upload /fixture/local/video.mov --json-lines --on-conflict skip --folder folder:2` | the same with part 1 only: part 2 sent, not the file whole | 0 | mock run (`cli271_old_parts_resumed`) |
| `upload-own-volume-same.jsonl` | `upload /fixture/local/copia.tar --json-lines --on-conflict fail --folder folder:2` | 4000 MiB + 1000 bytes there whole, next to someone's own 4 GiB `copia.tar.001`: one id | 0 | mock run (`cli271_someones_own_volume_there`) |

## Not covered, and why

- `retry` with `reason: "outage"` (folder list answering 200 + `FOL-1000`):
  reachable, but it's on the session check, not a transfer; same event shape.
- A `--delete` deletion that fails (a deletion item with `action: "failed"`
  and an `error` object, `delete_failed` > 0) and `delete_withheld` for "changed meanwhile":
  reachable only with a change log that changes between the two plans
  (tests/schema.rs `mirror_with_a_change` does it); the item and summary
  shapes are those of `upload-dir-update-delete.jsonl` /
  `upload-dir-delete-withheld.jsonl` (`report_deletion`, `deletion_entry` in
  `src/ops/upload_dir.rs`).
- `beyond_limits` items (a name O2 can't keep): a `failed` item with error
  code `invalid`, counted in `beyond_limits` and `failed`
  (`src/ops/upload_dir.rs`, tests/schema.rs
  `a_file_beyond_the_limits_is_one_of_the_files`).
- A SIGKILL'd run (what the app's watchdog `child.kill()` and `kill_on_drop`
  send): stdout keeps every line written so far and there is no `end`
  (`docs/SCHEMA.md`); nothing to capture.
- Files over 4 GB, and one between 4000 MiB and 4 GiB sent whole: shapes are
  those of the `O2CLOUD_PART_SIZE` runs and of `upload-one.jsonl`.

## Regenerate

From a copy of the CLI at tag `v2.2.0` (never against the real service: the
mock and the temp dir are required by the debug build, and
`O2CLOUD_KEYCHAIN=0` keeps the keychain out):

```sh
cp -R <o2cloud-cli@v2.2.0> /tmp/fx && cd /tmp/fx
cp <o2cloud-app>/scripts/cli2-fixtures/transfers.rs tests/zz_fixtures_transfers.rs
O2_FIXTURES_OUT=/tmp/fx/out O2CLOUD_KEYCHAIN=0 \
  CARGO_TARGET_DIR=/tmp/fx/target \
  cargo test --test zz_fixtures_transfers -- --test-threads=1
cp /tmp/fx/out/*.jsonl /tmp/fx/out/*.json /tmp/fx/out/*.txt \
  <o2cloud-app>/src-tauri/tests/fixtures/cli2/transfers/
```

`/tmp/fx/out/_meta/<file>.json` has each run's args, env, exit code and
stderr (normalized), from which the tables above were made.

The `cli25_` tests need tag `v2.5.0` (`cargo test --test
zz_fixtures_transfers cli25_ -- --test-threads=1`), and the `cli271_` ones
tag `v2.7.1`.
