# Developing Cúmulo

How to build, run and test Cúmulo from source. How it works is in
[how-it-works.md](how-it-works.md); the release process, in
[`RELEASING.md`](../RELEASING.md).

- [Requirements](#requirements)
- [Build](#build)
- [Run in development](#run-in-development)
- [Tests](#tests)
- [The UI harness](#the-ui-harness)
- [Git hooks](#git-hooks)
- [Releases](#releases)
- [Building the bundled CLI](#building-the-bundled-cli)
- [Project layout](#project-layout)
- [Contributing](#contributing)

## Requirements

- Rust 1.85+ and Node 22+.
- macOS 11 (Big Sur) or later, Windows 10/11 or Linux.
- On Windows: the Microsoft Edge WebView2 Runtime (included in Windows 10/11;
  the installer can bootstrap it) and the Visual Studio 2022 Build Tools with the
  «Desktop development with C++» workload for the MSVC Rust target. Details in
  [`WINDOWS.md`](../WINDOWS.md) (Spanish).
- On Linux: WebKitGTK 4.1 and GTK 3 development packages; the full `apt` command
  is in [`LINUX.md`](../LINUX.md) (Spanish).
- The `o2cloud` CLI 2.9.1 or later within 2.x, from
  [`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli). The repo
  tracks the universal macOS binary at `src-tauri/bin/macos/o2cloud`; local
  builds use `src-tauri/bin/<platform>/` when present, and on Windows and Linux
  the app can download the CLI from its GitHub release on first run (Settings ›
  «Buscar actualización»).
- An O2 Cloud account (or a Movistar Cloud one, experimental), for anything
  beyond the UI harness.

## Build

On macOS, `app.sh` installs the dependencies when needed and runs the right
command:

```bash
./app.sh dev      # development window, reloads on changes
./app.sh build    # .app
./app.sh open     # open the built app, building it first if missing
./app.sh dmg      # .app + .dmg installer
```

On Windows, `app.ps1` does the same:

```powershell
.\app.ps1 dev        # development window, reloads on changes
.\app.ps1 build      # release .exe
.\app.ps1 open       # open the built app, building it first if missing
.\app.ps1 installer  # .exe + .msi installers
```

If PowerShell blocks the script, run
`powershell -ExecutionPolicy Bypass -File .\app.ps1 dev` (or `pwsh` if you use
PowerShell 7).

Or by hand:

```bash
npm install
sh src-tauri/vendor/fetch-cli.sh   # the iPhone app's CLI: Cargo wants its folder everywhere
npm run tauri dev      # development
npm run tauri build    # .app + .dmg on macOS, .exe + .msi on Windows
```

The macOS bundle is produced at:

```
src-tauri/target/release/bundle/macos/Cúmulo.app
src-tauri/target/release/bundle/dmg/Cúmulo_<version>_aarch64.dmg
```

The Windows build is produced at:

```
src-tauri\target\release\o2cloud-app.exe
src-tauri\target\release\bundle\nsis\Cúmulo_<version>_x64-setup.exe
src-tauri\target\release\bundle\msi\Cúmulo_<version>_x64_en-US.msi
```

Local builds carry the name with its accent; on Linux the product name is
`Cumulo` (a `.deb` package name can't have one). The release's files are
renamed to ASCII by CI: `Cumulo_<version>_universal.dmg`,
`Cumulo_<version>_x64-setup.exe`, `Cumulo_<version>_amd64.deb` and so on.

The Windows installers are not code-signed, so SmartScreen may warn the first
time they are run. Building from source avoids the installers entirely:
`npm run tauri build -- --no-bundle` only produces the `.exe`. Local `app.sh`
builds on macOS are signed ad hoc, so each rebuild may ask for the Photos
permission again; to sign as CI does, see
[`RELEASING.md`](../RELEASING.md#3-validate-locally).

## Run in development

`./app.sh dev` (or `npm run tauri dev`) opens a development window that reloads
on changes. It is the real app: it uses the real data folder
(`es.dabi.o2cloud`: settings, the transfer queue, the listing cache) and the
real O2 session. Close any installed copy first, since two copies would share
the queue.

On macOS, the CLI in the repo (`src-tauri/bin/macos/o2cloud`) is the official
universal binary, not re-signed, so the login keychain doesn't know it and macOS
asks for your password when it reads the session. To avoid that, point
`O2CLOUD_CLI` at a copy signed like CI's, with the same identity and the fixed
identifier `es.dabi.o2cloud.cli`
([why](how-it-works.md#session-and-keychain)):

```bash
cp src-tauri/bin/macos/o2cloud /tmp/o2cloud-dev
codesign --force --timestamp=none --sign "O2 Cloud self-signed (dcarnicer)" \
  --identifier es.dabi.o2cloud.cli /tmp/o2cloud-dev
O2CLOUD_CLI=/tmp/o2cloud-dev ./app.sh dev
```

The signing identity is the project's certificate
([`RELEASING.md`](../RELEASING.md#the-macos-signing-certificate)). Without it,
sign the copy with an identity of your own and the same identifier: macOS asks
once, and «Permitir siempre» then holds for later copies signed the same way.
`O2CLOUD_CLI` also lets you try another 2.x CLI on any platform.

The app only reaches O2 through the CLI. To work on the interface without an
account, or without touching the real data, use [the UI harness](#the-ui-harness).

## Tests

```bash
npm run build                          # TypeScript + Vite
sh src-tauri/vendor/fetch-cli.sh       # Cargo wants that folder; nothing if it is there
(cd src-tauri && cargo test --locked)  # what CI runs
```

`cargo test` includes the CLI's real schema-2 output for every command the app
reads, recorded from the CLI's debug build against the mock O2 of the CLI's own
tests (never the real service): `src-tauri/tests/fixtures/cli2/` (see its
`MANIFEST.md`), generated by `scripts/cli2-fixtures/`.

**Live tests** run the real CLI against a real account. They are ignored by
default and each works in a folder it creates and deletes (or only reads):

```bash
O2CLOUD_LIVE_CLI=/path/to/o2cloud cargo test --manifest-path src-tauri/Cargo.toml \
  live_cli -- --ignored --nocapture
```

The live tests are `live_cli`, `live_whole_files`, `live_thumbnails`,
`live_labels`, `live_organize`, `live_folder_room`, `live_trash`,
`live_download_dir` and `live_sync` (`O2CLOUD_LIVE_CLI`), and `live_unanswered`
(`O2CLOUD_LIVE_DEBUG_CLI`, a debug build of the CLI). On macOS use a CLI signed
as above, or the keychain asks for the password on each run. What has been run
against a real account, and when, is in [tested.md](tested.md) and
[`PENDING_TESTS.md`](../PENDING_TESTS.md).

## The UI harness

`scripts/ui-harness/` captures every screen and state of the interface in
headless Chrome, with the Tauri IPC mocked and an invented account (no real
names, phone number or paths). It never opens the real app, `tauri dev` or the
CLI. Its README, in Spanish, has the details:
[`scripts/ui-harness/README.md`](../scripts/ui-harness/README.md).

```bash
npm --prefix scripts/ui-harness install          # once
node scripts/ui-harness/capture.mjs --out scripts/ui-harness/out/capturas --no-axe
node scripts/ui-harness/compare.mjs design/diagnostico/capturas scripts/ui-harness/out/capturas
node scripts/ui-harness/a11y.mjs --no-build --out scripts/ui-harness/out/a11y \
     --baseline design/diagnostico/a11y.json
node scripts/ui-harness/docs-shots.mjs           # the README's screenshots
```

- `capture.mjs` makes the captures (the baseline in
  `design/diagnostico/capturas/`), and `compare.mjs` compares two runs pixel by
  pixel: every front-end change is checked against the baseline.
- `a11y.mjs` walks the interface with the keyboard and measures it; with
  `--baseline`, nothing that passed may fail.
- `docs-shots.mjs` remakes the screenshots in `docs/screenshots/`: the scenarios
  in `docs-scenarios.mjs`, at 2×, framed like macOS window screenshots. Run it
  for each release whose interface changed.

## Git hooks

Commits are checked with [gitleaks](https://github.com/gitleaks/gitleaks) before
they are created. Install it and enable the versioned hook:

```bash
brew install gitleaks        # macOS; see the link above for other systems
./scripts/setup-git-hooks.sh
```

The same check runs in CI on every push and pull request. If a finding is a
confirmed false positive, skip the local check once with
`SKIP_GITLEAKS=1 git commit ...`; the CI scan still runs.

## Releases

Releases are built by GitHub Actions from an annotated `v*` tag and left as
drafts. The canonical, step-by-step process is
[`RELEASING.md`](../RELEASING.md); follow it for every release instead of
tagging by hand from memory.

In short:

```bash
npm run release:version -- 1.0.1   # syncs all five version files
npm run build
(cd src-tauri && cargo test --locked)
git commit -am "Release 1.0.1" && git push origin main
git tag -a v1.0.1 -m "Cúmulo 1.0.1"
git push origin v1.0.1
```

CI verifies that the tag matches every version file, creates a draft release,
builds macOS universal, Windows x64 and Linux x64, bundles the pinned `o2cloud`
2.9.1 CLI, and uploads `SHA256SUMS.txt`. Review the draft, verify the checksums
and smoke-test the installers before publishing it.

These artifacts are **not code-signed** with Apple or Windows certificates:
macOS is signed with the project's own self-signed certificate (so the Photos
permission and the keychain's «Permitir siempre» survive updates) but not
notarised, and Windows and Linux are unsigned. Gatekeeper and SmartScreen warn
on other machines. This is intentional for a free personal project; manual
downloads work after confirming the prompt. The updater's own key and the
release steps are in
[`RELEASING.md`](../RELEASING.md#the-updater-signing-key).

## Building the bundled CLI

Use the official release assets, check them against the release's `SHA256SUMS`
and build attestation, and combine them into one universal binary (the repo
tracks the result as `src-tauri/bin/macos/o2cloud`):

```bash
work="$(mktemp -d)"
gh release download v2.9.1 --repo danielperez9430/o2cloud-cli --dir "$work" \
  --pattern 'o2cloud-*-apple-darwin.tar.gz' --pattern SHA256SUMS
(cd "$work" && shasum -a 256 --ignore-missing -c SHA256SUMS)
for f in "$work"/o2cloud-*-apple-darwin.tar.gz; do
  gh attestation verify "$f" -R danielperez9430/o2cloud-cli
done
mkdir -p "$work/arm" "$work/intel" src-tauri/bin/macos
tar -xzf "$work/o2cloud-aarch64-apple-darwin.tar.gz" -C "$work/arm"
tar -xzf "$work/o2cloud-x86_64-apple-darwin.tar.gz" -C "$work/intel"
lipo -create "$work/arm/o2cloud" "$work/intel/o2cloud" \
  -output src-tauri/bin/macos/o2cloud
src-tauri/bin/macos/o2cloud --version   # o2cloud 2.9.1
```

Or build both architectures from source and combine them:

```bash
git clone https://github.com/danielperez9430/o2cloud-cli.git
cd o2cloud-cli
git checkout v2.9.1
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create target/aarch64-apple-darwin/release/o2cloud \
  target/x86_64-apple-darwin/release/o2cloud \
  -output /path/to/o2cloud-app/src-tauri/bin/macos/o2cloud
```

The Linux CLI built from source, for an older system: [`LINUX.md`](../LINUX.md).
Changing the pinned version (the workflow's hashes, `MIN_VERSION`):
[`RELEASING.md`](../RELEASING.md#changing-the-bundled-cli).

## Project layout

```
src/                    front end (vanilla TypeScript)
  main.ts               the app's interface
  photo-grid.ts         the photo grid (Cámara, moments, places, people)
  player.ts             the music player's decisions (shuffle, repeat, queue, restore)
  playlists.ts          own playlists and M3U/M3U8 import/export
  audio-quality.ts      formatting the quality read from song headers
  upload-conflicts.ts   what is asked when an upload finds another version in O2
  icons.ts              line icons
  styles/               CSS in layers and tokens (see its README.md)
src-tauri/src/          Rust backend
  commands.rs           Tauri commands
  cli.rs                CLI discovery, execution, updates
  cli_schema.rs         the CLI's JSON output (schema 2)
  queue.rs              the persistent transfer queue
  transfer.rs           uploads and downloads, parts, SHA-256
  move_parts.rs         moving big folders in parts
  download_dir.rs       whole-folder downloads
  sync_dir.rs           «Sincronizar carpeta»
  zipper.rs             «Carpeta como .zip»
  cache.rs              listing cache
  camera.rs             Cámara classification
  audio_meta.rs         reading audio quality from song headers (ranged HTTP)
  song_pictures.rs, picture.m  the cover inside a song (ranged HTTP), made small (iPhone)
  song_notes.rs         the covers and qualities kept in the cache (iPhone)
  playlists.rs          reading/writing M3U files chosen in native dialogs
  library.rs            shared SHA-256 upload library and its O2 snapshots
  photos.rs, photos.m   Photos library and export (PhotoKit, Objective-C bridge)
  app_menu.rs           the macOS menu bar, in Spanish
  rename.rs             macOS: «O2 Cloud.app» renames itself to «Cúmulo.app»
  types.rs              shared types
src-tauri/Info.plist    NSPhotoLibraryUsageDescription (Photos permission)
src-tauri/Entitlements.plist  hardened runtime entitlements (Photos)
src-tauri/windows/      NSIS hook that removes the old «O2 Cloud» install
src-tauri/linux/        .desktop template («Cúmulo»; the Linux product name is Cumulo)
src-tauri/bin/          bundled CLI binaries
src-tauri/tests/fixtures/cli2/  the CLI's recorded schema-2 output
public/music/           the slideshow's CC0 piano pieces
.githooks/              versioned Git hooks (gitleaks pre-commit)
scripts/                hook setup, version bump, CLI fixture generators
scripts/ui-harness/     UI captures, comparisons, accessibility checks, docs screenshots
design/                 redesign diagnosis, prototype, phases, icon and rename plan (Spanish)
docs/                   user and developer documentation; screenshots
.github/workflows/      CI (gitleaks, release)
app.sh                  macOS build/run helper
app.ps1                 Windows build/run helper
RELEASING.md            release checklist and recovery steps
WINDOWS.md              Windows audit, fixes and manual test checklist (Spanish)
LINUX.md                Linux/WSL2 setup and test notes (Spanish)
ROADMAP.md              what's next (Spanish)
PENDING_TESTS.md        validation log and pending checks (Spanish)
```

## Contributing

Issues and pull requests are welcome. Changes to login, the O2 API, splitting
or the CLI cache belong in
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli); this repository
focuses on the desktop interface, verification, Photos and the shared library.
Please read [`SECURITY.md`](../SECURITY.md) before sharing logs or reproducing a
problem, and never post real file names, session files or account details.
