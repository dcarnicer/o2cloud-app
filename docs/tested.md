# Tested status

The project's validation record: what has been run against a real O2 Spain
account, on which system and with which CLI. It was the «Tested status» section
of the README up to 1.0, and is kept as it was written; later checks, release by
release and with what is still pending, are in
[`PENDING_TESTS.md`](../PENDING_TESTS.md) (Spanish; §38 for Cúmulo 1.0 and CLI
2.2). The Windows audit is in [`WINDOWS.md`](../WINDOWS.md) and the WSL2/Linux
notes in [`LINUX.md`](../LINUX.md).

## macOS

Tested on macOS 27 (Apple Silicon) against a real O2 Spain account:

- Login via SMS: works through the CLI's login window; the app's own login window
  (same OAuth flow) still needs an end-to-end run.
- 20 MB upload: works.
- 2 MB upload through the app: works; queue reaches `Subido (id …)`.
- A raw 4.2 GB single-file upload is rejected by O2 after the full transfer with
  `MED-1020`; the limit is server-side.
- **4.2 GB upload through the app: works.** Split into two parts (3.5 GB +
  0.7 GB), both accepted; the manifest SHA-256 matched the local file byte for
  byte.
- Three real videos already stored this way in one folder: 4.4 GB, 6.6 GB and
  7.2 GB, each split into two parts.
- `.o2part.001` and `.o2manifest.json` filenames are accepted by O2 and
  preserved in listings.
- O2 is eventually consistent on writes: new files can take ~10–60 s to appear in
  `ls`.
- Virtual camera folder: 46,433 items / ~525 GB classified. The 161 non-camera
  root files were moved to a folder of their own, leaving the root clean.
- PhotoKit (standalone harness, macOS 27): listed the library's videos with their
  original filenames and sizes, and exported one original byte for byte. The
  permission prompt and the full Photos view still need a run in the bundled app.
- Upload library: a snapshot was uploaded to, listed in, downloaded from and
  deleted from the real `/.o2cloud-gui/library/` folder; merge, fingerprint and
  prune unit tests pass. Syncing between two physical devices still needs an
  end-to-end run.
- macOS bundle: the debug `.app` carries `NSPhotoLibraryUsageDescription` and
  `LSMinimumSystemVersion` (10.15 when this was checked; 11.0 since the minimum
  was raised for the redesign), so the Photos permission is declared where TCC
  looks for it.

The bundled CLI is now **2.9.1** (JSON schema 2), and the app requires 2.9.1 or
later within 2.x; 1.x is no longer supported. The session's secrets now live in
the system's keychain (see
[Session and keychain](how-it-works.md#session-and-keychain)). The 0.2.1 macOS
bundle was smoke-tested (app 0.2.1, CLI 1.3.1 in both slices); the 1.3.1–2.2.0
account checks are tracked in [`PENDING_TESTS.md`](../PENDING_TESTS.md) (§38
has the 2.2.0 live tests and the 2.2.1 update; §39, CLI 2.3.0, Movistar Cloud,
face recognition and sessions that renew themselves; §40, 1.2.0 with CLI 2.5.0's
typed IDs and 2.6.0; none of them tried with a real account yet; §41, 1.3.0 and
CLI 2.7.0, whose fixes were tried in the real app on a Mac and on Windows
before the release; §47, 1.6.1 and CLI 2.7.1; §48,
1.6.2 and CLI 2.8.0, the same code; §50, 1.7.0 and CLI 2.9.1).

A smoke on 26 Nov 2026 against the real account passed: `status`/`quota`, root
and whole-account `ls`, `mkdir`, upload/download/rm, a 25 KB split with join +
SHA-256, resume after deleting one part, `--on-conflict duplicate/fail/skip`,
empty-JPEG rejection, JSON errors, the app's create/upload/download/delete
flows, and the in-app CLI update from managed 0.12.0 to 1.2.1. On 106,606 files
the first full `ls` took **12.1 s** with 1.2.1 vs **24.6 s** with 0.12 (later
ones about 0.5 s). The opt-in `live_labels` test passed with 119 moments, 268
places, 0 people (face recognition is off), 898 songs and 28,880 documents.

The opt-in `live_cli` test used to fail in one edge case: overwriting a file
uploaded seconds earlier. O2 rejected the old copy's delete with `MED-1017` (not
validated yet) and the CLI left both copies. CLI 1.2.2 fixed it by waiting for O2
to finish checking the recent copy (up to 2 minutes per step), and the app now
treats its `waiting` events as activity so the transfer watchdog does not stop
it. With 1.4.2, on 28 Nov 2026, `live_cli` passed whole, overwrite included.
The macOS flows above were last exercised with 0.8.0; Windows/Linux and the
3.5–4 GB `.o2part` comparison are still tracked in
[`PENDING_TESTS.md`](../PENDING_TESTS.md).

## Windows

Tested on Windows 11 (x86_64) with the `o2cloud-cli` 0.8.0 Windows build:

- `cargo test` (39 tests), `npm run build`, the debug app and the release
  bundles build and run.
- The app finds `o2cloud.exe` through `O2CLOUD_CLI`, a managed download or
  `PATH`, shows its version and reports `Not logged in` as expected.
- The Settings update flow downloaded and installed the `o2cloud-cli` 0.8.0
  Windows build (without a session, so it skipped the account test), wrote
  `current.json` and switched to it. The CLI's own login window («O2 Cloud -
  Iniciar sesión») opens and responds.
- The NSIS installer installs, the installed app finds the managed CLI, and the
  uninstaller removes it cleanly.
- Real O2 account on Windows: SMS login, 46,463-item virtual camera view, a
  5,321-file folder, a 32.3 MB download, a 79 B upload with spaces/`ñ` and a
  byte-identical download, a 300 MB chunked upload (256 MB + 44 MB) with a
  matching SHA-256 on download, and a folder upload that skipped a hidden file.
  The test files were deleted afterwards.
- UI checks on Windows: folder navigation, search, `Ctrl+F`/`Ctrl+A`/`Esc`,
  context menu, Settings/update check, library sync, the transfers panel and the
  native «Guardar archivo» dialog all work.
- Windows-specific paths were fixed and exercised: invalid download names, atomic
  cache saves, hidden/system files in folder uploads, temporary chunk names and
  the upload progress watchdog.
- Still pending on Windows: cancelling/resuming a >3.5 GB chunked upload, session
  expiry, native drag and drop, and the installer bootstrap on a machine without
  WebView2.

## Linux

Tested on Linux x86_64 under WSL2 (Ubuntu 24.04, WSLg):

- `cargo check --all-targets`, `cargo test` (38 tests), `npm run build` and the
  debug app build and run.
- The app opened under WSLg with a real account in read-only mode: root listing,
  folder rows, search and keyboard navigation.
- The published `o2cloud-cli` 0.8.0 Linux binary requires GLIBC 2.43 and fails on
  Ubuntu 24.04 (2.39); the CLI was built from source instead.
- The CLI's own login window does not work under WSLg; an existing
  `~/.config/o2cli/auth.json` was used for the read-only test. See
  [`LINUX.md`](../LINUX.md) for the setup and details.

## Still to check for 1.0

Upgrading from 0.5.6 on each system with the real updater, Windows and Linux
with CLI 2.2.1 and the keychain, a Mac with an Intel processor and a pass with
VoiceOver: [`PENDING_TESTS.md`](../PENDING_TESTS.md) §38 and
[`ROADMAP.md`](../ROADMAP.md).
