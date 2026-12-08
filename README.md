# Cúmulo

**Cúmulo** is a native, cross-platform desktop client for **O2 Cloud and Movistar Cloud** (Telefónica España), built with **Tauri 2 + Rust** and backed by the [`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli) binary. It was called «O2 Cloud» up to 0.5.6 ([Renamed from O2 Cloud](#renamed-from-o2-cloud)).

The app is a graphical layer on top of the CLI: it does not reimplement O2's private API. That keeps authentication, uploads and downloads in one audited place, and lets the app update the CLI independently.

> **Unofficial project.** Cúmulo is not affiliated with, endorsed by or supported by Telefónica, O2, Movistar or Synchronoss. Use it only with your own account and in accordance with the service terms.

What's next, including the UI revamp that comes with the CLI 2.x
migration, is in [`ROADMAP.md`](ROADMAP.md).

## Renamed from O2 Cloud

Up to 0.5.6 the app was called **O2 Cloud**. «O2» is a Telefónica trademark, so
from 1.0 the app is **Cúmulo**, with a new icon. Nothing else changes: it keeps
its identifier (`es.dabi.o2cloud`), so the settings, the transfer queue, the
upload library and the session carry over, and the bundled CLI is still
`o2cloud`. Updating from the app, or installing the new version over the old
one, takes care of the name:

- **macOS:** the updater installs Cúmulo where O2 Cloud was, and the first time
  it starts the app renames itself from «O2 Cloud» to «Cúmulo» in Applications
  and opens again. If it can't (another user's Applications folder, a
  read-only disk), it keeps the old name and Settings says so: rename it in
  Finder with the app closed. If the new `.dmg` was dragged in next to the old
  app, Cúmulo asks to move «O2 Cloud» to the Trash, since two copies would
  share the queue.
- **Windows:** the installer removes «O2 Cloud», keeping its data, and installs
  «Cúmulo» with its Start menu shortcut (and a desktop one if there was one).
  Pin it to the taskbar again. An `.msi` install is upgraded in place.
- **Linux:** the `.deb` package is now `cumulo` and replaces `o2-cloud`; the
  launcher shows «Cúmulo». The AppImage is updated in place and keeps its file
  name.

Look for «Cúmulo», not «O2», in Spotlight, the Start menu or the launcher.
How each platform's upgrade works, and why, is in
[`design/renombre/PLAN.md`](design/renombre/PLAN.md).

## Why this exists

O2 Cloud gives 10 TB but enforces a **4 GB limit per file** on the server. The official apps and web UI stop there. The gateway/WebDAV approach does not bypass it either: the rejection comes from O2 (`MED-1020: File size exceeds configured max file size limit`).

This app keeps the convenience of a desktop client and adds a **verifiable chunking layer**:

```
movie.mkv                         -> logical file shown in the app
movie.mkv.001 / .002              -> CLI-split parts for new files over 4 GB
movie.mkv.o2split.json            -> sizes + SHA-256 hashes (written by the app)
```

New files over 4 GB are split by `o2cloud-cli`. The app adds the manifest, verifies the whole-file SHA-256 after the CLI joins the parts on download, and keeps the same hash in its shared upload library. Each part is a normal object below O2's limit; `cat` or 7-Zip can also reconstruct the file without the app.

Files uploaded with older versions keep their `.o2part.NNN` + `.o2manifest.json` format and remain readable, downloadable and deletable. The O2 web UI shows the parts and the manifest; the app hides them behind a single logical file.

## Features

- Native Tauri UI, no Docker.
- Login/logout through an O2 login window (phone + SMS); the CLI validates and stores the session.
- Finder-style window: a sidebar with the root, «Cámara» and the root folders; a path bar; search within the folder; columns sortable by name, size, date or when each file was added to the account (CLI 1.9's `added`, which a rename or move doesn't change); multiple selection (click, ⌘/Ctrl, ⇧, ⌘A/Ctrl+A) to download or move to the O2 trash at once; a context menu; and keyboard shortcuts (listed in Settings, with the right symbols on each platform).
- **Organize:** rename (a file the CLI uploaded in parts is renamed with all its parts) and «Mover a…» (pick the folder from O2's tree; a folder can't go inside itself) from the menu of the selection, through the CLI's `rename` and `mv`. O2 won't move or delete a folder with more than 1,000 items at once (`FOL-1036`; `quota --json` gives the account's limits); the app says so. Files in the app's old `.o2part` format can't be renamed. «Copiar a…» copies files (not folders) into another folder on O2's side, with nothing downloaded (`cp`; a file in parts is copied with all its parts); into its own folder, the copy is named «nombre (copia)».
- **Search the whole account:** Enter in the search box looks up names in the whole account with the CLI's `find`; the results show where each file and folder is and work like any folder view (open, preview, download, rename, move, share, trash). Typing without Enter still filters the folder shown.
- **Papelera:** the sidebar's «Papelera» lists O2's trash (what each item is, its size, when it was deleted and when O2 deletes it for good), and restores or deletes for good what is ticked, or empties it, through the CLI's `trash` (1.7.0, asked for in [o2cloud-cli#79](https://github.com/danielperez9430/o2cloud-cli/issues/79)). What is inside a trashed folder comes back with it. Deleting for good asks first and can't be undone. On 2026-12-01 O2's «empty» left 66 big files behind; since 1.7.1 the CLI deletes what it leaves one by one, and the app says what is still there, and why.
- **Public links:** «Compartir enlace…» makes a link anyone can open (the CLI's `share`) and copies it; «Enlaces compartidos» in the sidebar lists the folders with one, to copy or remove it (`shares`, `unshare`). The CLI can't list or remove a single file's link; moving the file to the trash ends it.
- **Folders as a .zip:** «Subir › Carpeta como .zip…» sends a folder as one `.zip`, which uses no folders from O2's limit of about 10,000. The app makes the zip itself in its cache on the Mac (checking first there is room), with progress: photos, videos, music and archives are stored as they are and the rest deflated at a fast level, so it goes at disk speed rather than the 35 MB/s of the CLI's `upload-zip`; empty folders and hidden files are kept, links left out. It keeps the zip until it's in O2 and uploads it as any file: one over 4 GB goes in parts, and O2's 504s at the end of a big part (frequent on 2026-12-01; O2 lists the part minutes later) are retried, resuming from the parts O2 has. The zip comes out the same if made again (entries in order with their files' dates, and the zip dated as the newest file), so the CLI takes it for the same file and resumes even then. It's deleted once uploaded, or when its job is removed; a light request every 5 minutes keeps the O2 session alive while it's made.
- Download, delete (to the O2 trash) and create folders. Several files download into a chosen folder without replacing anything there. A whole folder downloads with everything in it through the CLI's `download-dir`, as a folder of its name: files already there with the same size are skipped, a cut download carries on, and files the app once uploaded in `.o2part` parts are joined and checked against their SHA-256 afterwards.
- **Previews:** photos, videos and PDFs show a thumbnail in the list (asked for only for the rows in view, a batch at a time, through the CLI's `thumbnails`), and Space, a double click or Enter opens a large preview with ← → to go through the folder's ones and a download button. A video shows a still and a PDF its first page. The signed links come straight from O2 into the page; an expired one is asked for again.
- **A transfer queue that outlives the app:** every upload (file, folder, Photos item) and download (file, folder) is a job saved in `queue.json` in the app's data folder. Uploads run one at a time and downloads one at a time, side by side, each in the order they were added. Closing the app stops them; on the next start the queue carries on by itself where it was (a file in parts resumes from its parts, a folder skips what's already in O2, a folder download continues). From the transfers list: «Pausar»/«Reanudar» everything (the running job waits again at its place), «Cancelar» the running job, «Quitar» any other, «Reintentar» a failed one (it goes to the end of the queue; the button survives a restart) or all of them. An upload from a disk that isn't connected waits for it instead of failing, and an O2 session that ends pauses the queue until you log in again. Files O2 has in another version are asked about once nothing more is queued for that folder; until you answer, the row says so with «Elegir…», also after a restart.
- **Folder limit, checked first:** an O2 account holds 10,000 folders besides the root, those in the trash included. Before a folder upload the app counts the folders it would create (comparing names as they're compared on upload, accents either way) against the account's (one `find ""`) and the trash's, as the CLI's `upload-dir` does since 1.7.1; one that doesn't fit doesn't start, and the row says how many it needs and suggests a .zip.
- **Files O2 would refuse, checked first:** before an upload, the app runs the CLI's `fix` (it only reads) on what was chosen: photos, videos, audio and PDFs whose extension isn't what they are, JPEGs whose colour profile O2 can't read (`MED-1000`), and names O2 changes (quotes around them, a final dot). If it finds any, it asks: «Reparar y subir» renames or repairs them on the disk with `fix --apply` (contents and dates kept), «Subir sin reparar» or «Cancelar». A failed upload O2 refused for what's in it has «Reparar…» on its row: the same check and question, then it goes again (with its new name if it had to change). Nothing on the disk changes without the user saying so. On a real backup of 12,536 media files it found 13 wrong extensions.
- **Sincronizar carpeta…** (Subir menu): a local folder into the folder shown, as the CLI's `upload-dir --update` does it: new files go up, changed ones (another size, or newer on the disk) replace O2's copy, which goes to the trash, and files newer in O2 are left alone. A dry run comes first and is shown; if O2 has files or folders the disk no longer has, the question offers «Sincronizar y quitar lo borrado» (`--delete`, capped with `--delete-max` at what was shown: if there is more by then, nothing is deleted) or «Sincronizar sin quitar nada». Names are matched however their accents are encoded (NFD on a macOS disk, NFC in O2) by the CLI since 1.8.2 ([o2cloud-cli#84](https://github.com/danielperez9430/o2cloud-cli/issues/84)); 0.5.2, with 1.8.1, refused syncs that would have uploaded such folders a second time. It runs as a queue job, with the 504 waits of 1.8.1.
- **Bug reports:** Settings › «Crear informe de fallo…» saves the CLI's `debug-report` (version, system, settings without keys and the logs of its last runs, with file and folder names replaced) where the user says; nothing is sent.
- **Speed limits:** Settings › «Velocidad de las transferencias» caps uploads and downloads separately, in MB/s, through the CLI's `--bwlimit` (1.6.0). It applies from the next file; pausing and resuming the queue applies it to the one in progress, which resumes from its parts.
- **Nothing left half-uploaded:** cancelling or removing an upload of a big file in parts, or clearing it once it failed, takes the parts that upload had sent (and its manifest) to O2's trash. Parts that were in the folder before, parts another job of the queue may resume from, and a file that did go up whole are never touched.
- Transfers live in a popover from the toolbar, with bytes, speed and time left; the toolbar button shows how many are running. Upload progress and the file's SHA-256 come from the CLI's `--json-lines` events, so a completed upload isn't read a second time.
- Drag and drop files/folders. Uploads skip files already in the folder with the same name and size (so retrying a folder upload doesn't duplicate it), and a folder upload goes into a subfolder already there with its name: names are compared however their accents are encoded (a disk from macOS has them decomposed, NFD; the same folder uploaded from elsewhere may be in O2 composed, NFC, and O2 keeps names as sent), so it doesn't make a twin folder and upload everything again. Folder uploads leave out hidden files and what O2 always rejects (`.tmp` files and FrontPage's `_vti_cnf` metadata folders); the row and the final notice say how many were left out. By default they don't create, in O2, subfolders with nothing to upload (Settings › «No crear carpetas vacías al subir»), since O2 allows about 10,000 folders an account.
- Automatic chunking. New files over 4 GB use the CLI's native split (`name.001`, …) and get an app-written `name.o2split.json` with whole-file and per-part SHA-256; files up to 4 GB go up as a single file. Existing `.o2part` files remain readable. An interrupted upload resumes from the parts already in O2.
- Downloads go to `<name>.o2download` and are renamed into place only when complete; `.o2part` files are checked part by part and as a whole, and CLI splits are joined by the CLI and checked against the manifest's whole-file SHA-256.
- Listings are cached for 5 minutes while browsing: with CLI 1.2.1 the first full `ls` on 106,000 files took 12.1 s (0.12 took 24.6 s on the same account) and later ones about 0.5 s / 2 requests. Startup asks the CLI for a fresh listing, which its own cache makes fast, so the window never waits on a stale saved copy. The last few listings are still saved on disk for navigation and to keep the root visible after a transfer; uploads mark that cache stale instead of deleting it.
- **Recuerdos:** O2's own **Momentos**, **Lugares** (on an OpenStreetMap map by default, or as a list; the choice is remembered) and **Personas**, each opening as a virtual folder of its photos. A moment or place can play as a slideshow (5 s per photo, keyboard controls, optional CC0 music) and places show their photo count on the map.
- **Biblioteca:** O2's **Música** and **Documentos** lists, wherever the files live. Música shows every song, its **albums** (from the songs' tags: by album and artist, a compilation once as «Varios artistas», songs without an album tag under «Sin álbum»; an album plays in track order) or, with «Carpetas», one entry per folder holding songs (by its name, with where it is beside it, and a ▶ to play it); a folder plays through its own songs. The player shows each song's title and artist, also to the system's media controls. Songs in any folder play in the app too (double click, Enter or ▶), going through that folder's songs; O2 doesn't treat `.flac` or `.ogg` as music, so those only download. Songs stream from O2's signed links with a player (previous, next, seek, media keys); documents open/download like any file. Uploads from these views go to the root, where O2 files them by kind.
- **Upload conflicts:** when O2 already has the same name with another size, the app shows both sizes and dates and asks, per file, whether to overwrite (the old copy goes to O2's trash) or skip, instead of silently creating `name (1)`.
- **Accessibility:** dialogs trap focus and are announced, notifications are live regions, and primary buttons keep 5.9:1 contrast. It does not meet WCAG 2.1 AA yet: the audit before the redesign (`design/diagnostico/accesibilidad.md`) found contrast below AA on 20 screens and actions with no keyboard route; `scripts/ui-harness/a11y.mjs --strict` is the check the redesign has to pass.
- **Virtual "Cámara" folder**: groups photos/videos by year at the UI level without moving anything in O2. It holds everything that comes from a photo sync, together and whatever the names: what the phone app syncs (files with no folder, which O2 lists in the root) and what was uploaded from Photos (known from the upload library, from any Mac sharing it). Uploads from Photos always go to the root for that, whatever folder is open. Other photos and videos in the root folder itself stay in the root. If the root folder can't be listed (`ls / --folder-only`), it goes by names as before (screenshots, WhatsApp, Telegram, screen recordings and wallpapers left out).
- CLI manager: shows the current CLI version/origin, checks GitHub releases, downloads a new binary, tries it against the account and keeps the current CLI if it cannot list files. It only offers updates within the supported CLI major version (2.x).
- **Subir desde Fotos (macOS)**: a Photos view lists the library's videos, photos or both, filters by name, type, album, favorites, date range and size (including «más de 4 GB»), loads thumbnails and pages of 300, marks what is already in O2, can select only the pending ones, and exports the selected originals — iCloud-only ones included — straight into the chunked upload. The date range is prefilled with the last month and enabled with the «Por fecha» checkbox; «Limpiar» removes it. Files already in the target folder with the same name and size are skipped before downloading them from iCloud, and a download can be cancelled while it runs.
- **Shared upload library**: every upload records its SHA-256 in a hidden `/.o2cloud-gui/library/` folder in O2. Each device writes an immutable snapshot and merges the snapshots from the others, so a photo or video uploaded from another Mac is recognised before exporting it again. An optional Settings toggle also hashes non-media files before upload, so renamed documents are matched by content too. If a match is only in another folder, the app lists the duplicates and asks, file by file, whether to skip each one or upload another copy. Settings shows the library, syncs it, reconciles it against the account, forgets this device's copy and can index `.o2manifest.json` or `.o2split.json` files to recover their hashes.
- Settings for camera grouping, the optional preflight hashing of non-media files, and the slideshow's music (two CC0 piano pieces or none).

## Tested status

Tested on macOS 27 (Apple Silicon) against a real O2 Spain account:

- Login via SMS: works through the CLI's login window; the app's own login window (same OAuth flow) still needs an end-to-end run.
- 20 MB upload: works.
- 2 MB upload through the app: works; queue reaches `Subido (id …)`.
- A raw 4.2 GB single-file upload is rejected by O2 after the full transfer with `MED-1020`; the limit is server-side.
- **4.2 GB upload through the app: works.** Split into two parts (3.5 GB + 0.7 GB), both accepted; the manifest SHA-256 matched the local file byte for byte.
- Three real videos already stored this way in `/Videos`: 4.4 GB, 6.6 GB and 7.2 GB, each split into two parts.
- `.o2part.001` and `.o2manifest.json` filenames are accepted by O2 and preserved in listings.
- O2 is eventually consistent on writes: new files can take ~10–60 s to appear in `ls`.
- Virtual camera folder: 46,433 items / ~525 GB classified. The 161 non-camera root files were moved to `/Varios`, leaving the root clean.
- PhotoKit (standalone harness, macOS 27): listed the library's videos with their original filenames and sizes, and exported one original byte for byte. The permission prompt and the full Photos view still need a run in the bundled app.
- Upload library: a snapshot was uploaded to, listed in, downloaded from and deleted from the real `/.o2cloud-gui/library/` folder; merge, fingerprint and prune unit tests pass. Syncing between two physical devices still needs an end-to-end run.
- macOS bundle: the debug `.app` carries `NSPhotoLibraryUsageDescription` and `LSMinimumSystemVersion` (10.15 when this was checked; 11.0 since the minimum was raised for the redesign), so the Photos permission is declared where TCC looks for it.

The bundled CLI is now **2.2.1** (JSON schema 2), and the app requires 2.2.1 or
later within 2.x; 1.x is no longer supported. The session's secrets now live
in the system's keychain (see [Session and keychain](#session-and-keychain)).
The 0.2.1 macOS bundle was smoke-tested (app 0.2.1, CLI 1.3.1 in both slices);
the 1.3.1–2.2.0 account checks are tracked in
[`PENDING_TESTS.md`](PENDING_TESTS.md).
A smoke on 26 Nov 2026 against the real account passed: `status`/`quota`,
root and whole-account `ls`, `mkdir`, upload/download/rm, a 25 KB split with
join + SHA-256, resume after deleting one part, `--on-conflict
duplicate/fail/skip`, empty-JPEG rejection, JSON errors, the app's
create/upload/download/delete flows, and the in-app CLI update from managed
0.12.0 to 1.2.1. On 106,606 files the first full `ls` took **12.1 s** with
1.2.1 vs **24.6 s** with 0.12 (later ones about 0.5 s). The opt-in
`live_labels` test passed with 119 moments, 268 places, 0 people (face
recognition is off), 898 songs and 28,880 documents.

The opt-in `live_cli` test used to fail in one edge case: overwriting a file
uploaded seconds earlier. O2 rejected the old copy's delete with `MED-1017`
(not validated yet) and the CLI left both copies. CLI 1.2.2 fixed it by
waiting for O2 to finish checking the recent copy (up to 2 minutes per step),
and the app now treats its `waiting` events as activity so the transfer
watchdog does not stop it. With 1.4.2, on 28 Nov 2026, `live_cli` passed
whole, overwrite included.
The macOS flows above were last exercised with 0.8.0; Windows/Linux and the
3.5–4 GB `.o2part` comparison are still tracked in
[`PENDING_TESTS.md`](PENDING_TESTS.md).

Tested on Windows 11 (x86_64) with the `o2cloud-cli` 0.8.0 Windows build:

- `cargo test` (39 tests), `npm run build`, the debug app and the release bundles build and run.
- The app finds `o2cloud.exe` through `O2CLOUD_CLI`, a managed download or `PATH`, shows its version and reports `Not logged in` as expected.
- The Settings update flow downloaded and installed the `o2cloud-cli` 0.8.0 Windows build (without a session, so it skipped the account test), wrote `current.json` and switched to it. The CLI's own login window («O2 Cloud - Iniciar sesión») opens and responds.
- The NSIS installer installs, the installed app finds the managed CLI, and the uninstaller removes it cleanly.
- Real O2 account on Windows: SMS login, 46,463-item virtual camera view, a 5,321-file folder, a 32.3 MB download, a 79 B upload with spaces/`ñ` and a byte-identical download, a 300 MB chunked upload (256 MB + 44 MB) with a matching SHA-256 on download, and a folder upload that skipped a hidden file. The test files were deleted afterwards.
- UI checks on Windows: folder navigation, search, `Ctrl+F`/`Ctrl+A`/`Esc`, context menu, Settings/update check, library sync, the transfers panel and the native «Guardar archivo» dialog all work.
- Windows-specific paths were fixed and exercised: invalid download names, atomic cache saves, hidden/system files in folder uploads, temporary chunk names and the upload progress watchdog.
- Still pending on Windows: cancelling/resuming a >3.5 GB chunked upload, session expiry, native drag and drop, and the installer bootstrap on a machine without WebView2.

Tested on Linux x86_64 under WSL2 (Ubuntu 24.04, WSLg):

- `cargo check --all-targets`, `cargo test` (38 tests), `npm run build` and the debug app build and run.
- The app opened under WSLg with a real account in read-only mode: root listing, folder rows, search and keyboard navigation.
- The published `o2cloud-cli` 0.8.0 Linux binary requires GLIBC 2.43 and fails on Ubuntu 24.04 (2.39); the CLI was built from source instead.
- The CLI's own login window does not work under WSLg; an existing `~/.config/o2cli/auth.json` was used for the read-only test. See [`LINUX.md`](LINUX.md) for the setup and details.

Pending validation tests are tracked in [`PENDING_TESTS.md`](PENDING_TESTS.md). See [`WINDOWS.md`](WINDOWS.md) for the Windows audit and [`LINUX.md`](LINUX.md) for the WSL2/Linux notes.

## Requirements

- macOS 11 (Big Sur) or later, Windows 10/11 or Linux.
- Rust 1.85+ and Node 22+ to build.
- An O2 Cloud / Movistar Cloud account.
- The `o2cloud` CLI from [`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli). Release installers bundle 2.2.1 on macOS, Windows and Linux, and the app needs 2.2.1 or later within 2.x (Settings only offers updates within 2.x; 1.x is no longer supported); local builds use `src-tauri/bin/<platform>/` when present, and the app can download the CLI from its GitHub release on first run.
- A system keychain for the session (macOS Keychain, Windows Credential Manager, or a Secret Service such as GNOME Keyring or KWallet on Linux); without one the CLI keeps it in its `auth.json`.
- On Windows: Microsoft Edge WebView2 Runtime (included in Windows 10/11; the installer can bootstrap it) and the Visual Studio 2022 Build Tools with the «Desktop development with C++» workload for the MSVC Rust target.
- On Linux: WebKitGTK 4.1 and GTK 3 development packages; the full `apt` command is in [`LINUX.md`](LINUX.md).
- For «Subir desde Fotos»: permission to read the Photos library (macOS only).

## Build

On macOS, `app.sh` installs the dependencies when needed and runs the right command:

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

### Git hooks

Commits are checked with [gitleaks](https://github.com/gitleaks/gitleaks) before
they are created. Install it and enable the versioned hook:

```bash
brew install gitleaks        # macOS; see the link above for other systems
./scripts/setup-git-hooks.sh
```

The same check runs in CI on every push and pull request. If a finding is a
confirmed false positive, skip the local check once with
`SKIP_GITLEAKS=1 git commit ...`; the CI scan still runs.

Or by hand:

```bash
npm install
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
`npm run tauri build -- --no-bundle` only produces the `.exe`.

## Releases

Releases are built by GitHub Actions from an annotated `v*` tag and left as
drafts. The canonical, step-by-step process is
[`RELEASING.md`](RELEASING.md); follow it for every release instead of tagging
by hand from memory.

In short:

```bash
npm run release:version -- 0.2.0   # syncs all five version files
npm run build
(cd src-tauri && cargo test --locked)
git commit -am "Release 0.2.0" && git push origin main
git tag -a v0.2.0 -m "Cúmulo 0.2.0"
git push origin v0.2.0
```

CI verifies that the tag matches every version file, creates a draft release,
builds macOS universal, Windows x64 and Linux x64, bundles the pinned `o2cloud`
2.2.1 CLI, and uploads `SHA256SUMS.txt`. Review the draft, verify the
checksums and smoke-test the installers before publishing it.

These artifacts are **not code-signed** with Apple or Windows certificates:
macOS is signed with the project's own self-signed certificate (so the Photos
permission survives updates) but not notarized, and Windows/Linux are
unsigned. Gatekeeper and SmartScreen will warn
on other machines. This is intentional for a free personal project; manual
downloads work after confirming the prompt.

From 0.2.5 the app updates itself: on startup it reads `latest.json` from the
latest GitHub release and, if there is a newer version, offers it with a
notification and in Settings (**Cúmulo → Actualizar y reiniciar**). The
update is installed only if it is signed with the app's own updater key
(minisign, independent of code signing), never while a transfer runs, and with
the same kind of installer the app came from (`.app`, NSIS or MSI, AppImage or
`.deb`), so it leaves no second copy. Versions before 0.2.5 have no updater:
install 0.2.5 by hand once. The key and the release steps are in
[`RELEASING.md`](RELEASING.md#the-updater-signing-key).

## CLI management

The app requires `o2cloud` **2.2.1 or newer within 2.x**; release builds bundle
**2.2.1**. 1.x is no longer supported: 2.0 changed the JSON the app reads
(schema 2: one object per run, or events ending in `end`, with typed errors
that carry O2's HTTP status and SAPI code; cancelling ends with exit 130)
and moved the session's secrets to the system's keychain (see
[Session and keychain](#session-and-keychain)). The app passes every option
it relies on (`--on-conflict`, `-j`, `--bwlimit`), so a `config.toml` of the
CLI can't change what it does. 2.0 also adds `capabilities`, filters for
`find`, `du` with the account's folder count, a cloud-to-disk mirror
(`download-dir --update --delete`) and `--profile`; 2.1 edits people and
albums (`labels rename`, `merge`, `add`, `remove`, `cover`); 2.2 lists and
removes links to single files (`shares`, `unshare`). The app reads their
output but doesn't offer the new commands yet, and «Enlaces compartidos»
still lists folder links only.

Before 2.0: 1.0 made the app rely on exit codes, JSON errors and
`--on-conflict`; 1.1 added labels; 1.2 added `media`, labels' covers,
locations and thumbnails, and lists a file as soon as it is uploaded. 1.2.1
stops re-uploading names with emoji (O2 drops characters outside Unicode's
BMP) and lists the name O2 keeps. 1.2.2 makes overwriting a file uploaded
moments earlier wait for O2 to validate it (`MED-1017`), with `waiting`
events that the app counts as activity. 1.3 adds
`upload-dir --update --delete` to mirror a folder; the app does not use it.
1.4 adds `fix` (formerly `fix-jpeg`, which the app does not use either) and,
when O2 rejects a file whose extension doesn't match what it is (`MED-1050`,
`MED-1000`), says what it really is; the app shows that in Spanish, with the
extension to use. 1.4.1 finds a file uploaded moments ago by its path, which
the app's split-file downloads use. 1.4.2 makes `download-dir` find files and
folders with emoji under their own name, which the app's folder download uses.
1.4.3 keeps names with invisible characters (U+0080–U+009F, from accents
decoded twice), backslashes and tabs as they are there, so it doesn't
download them again. 1.5.0 adds `thumbnails <id>... --json`, which gives the
thumbnail and preview links for a batch of files, for previews in folder
views, and song tags (title, artist, album, track, genre) in
`media music --json`; both were asked for in
[o2cloud-cli#64](https://github.com/danielperez9430/o2cloud-cli/issues/64).
1.5.1 gives up a connection that moves nothing for 2 minutes and waits up to
10 for O2's answer to each part it sends, so the app no longer cuts an upload
after 3 minutes without progress (which made a retry send a 4 GB part O2 had
already taken a second time) and retries that stall; it resumes parts only
if they have the file's date, and renews the session once when several
commands find it expired at the same time. 1.6.0 resumes a file in parts that has a
part there twice from the oldest copy and moves the others to the trash
([o2cloud-cli#69](https://github.com/danielperez9430/o2cloud-cli/issues/69)),
which matters now that the queue resumes uploads on its own; the row says
when it did. It also lists a folder O2 keeps with no name (made with a name
of only emoji) instead of failing on the whole account, which the app shows
as «(sin nombre)», and adds `--bwlimit`, which the app's speed limits use (0.4.1). 1.6.1 says a part there twice whose copies
aren't all this file's is that, with the copies' IDs, instead of another
version whose overwrite would replace every part; the app says it in
Spanish and doesn't offer to overwrite. 1.6.2–1.6.4 warn, on `upload`,
about names O2 changes (quotes around them, a final dot) and about a file
that is in the folder more than once under its name, with the IDs, and
refuse a name O2 would leave empty; `upload-dir` and `fix` handle both,
and the app uses neither. The app ignores the warnings. 1.7.0 adds `trash`
(list, restore, delete for good, empty; asked in o2cloud-cli#79), which the
app's Papelera uses, and `limits` in `quota --json`. 1.7.1 deletes one by
one what O2's «empty» leaves in the trash and lists what is still there
(exit 6, `not_deleted`), which the app shows; its `upload-dir` refuses an
upload that needs more folders than the account has room for, and the
app's folder upload does the same check (it counts the folders it would
create, NFC names compared, against the account's and the trash's). 1.8.0
keeps `upload-zip`'s zip until it's uploaded (the app makes its own). 1.8.1
waits, after a `502`/`504` or a dead connection once a whole file or part
was sent, for it to show up in its folder (2 min plus 4 per GB, up to 20),
with a `waiting` event (`reason: "unanswered"`): the app shows it on the
row and doesn't take the wait for a stall, and if it didn't show up waits
at least 10 minutes before trying again. 1.8.2 matches local names with O2's however their accents are encoded ([o2cloud-cli#84](https://github.com/danielperez9430/o2cloud-cli/issues/84)) in `upload`, `upload-dir` and its `--delete`, and cloud paths too, and no longer garbles a file renamed to a name with accents or «ñ» (`maÃ±ana`; none on the account). 1.9.0 adds `added` to `ls` and `find --json` (when a file was added to the account, unchanged by a rename or move; the app shows it as «Añadido» and sorts by it) and has `upload-dir --update` list what it changed (the app already shows its own dry run and counts). 1.9.1 fixes a Windows stack overflow and a run that waited for the session lock.
Settings only offers updates within the supported major version (2.x),
looking for the newest 2.x release rather than GitHub's «Latest» (a later
1.x fix could become that); a 1.x CLI, or a 2.x older than 2.2.1, is
detected but not used. On startup the app asks GitHub for the
latest CLI; if it's newer, a notification links to Settings with
«Actualizar CLI» ready (not when `O2CLOUD_CLI` is set, and nothing is said
offline). Windows and Linux only: on macOS the CLI is updated with the app
(see [Session and keychain](#session-and-keychain)), Settings doesn't offer
it, and a CLI it installed before isn't used.

The CLI also brought the earlier performance work: 0.10 made `download`/`rm`
by ID or path take 3 requests instead of listing
the whole account, 0.11 made `ls` linear, and 0.12 added the file-list cache.
On 106,606 files the first full `ls` took 12.1 s with 1.2.1 (24.6 s with 0.12)
and later ones about 0.5 s / 2 requests.

Uploads run with `--json-lines`: progress and the SHA-256 come from the CLI's
events, and a same-name file of another size is a conflict the app asks about
(overwrite or skip) instead of a silent `name (1)`. Resuming a split upload
rejects another version's parts instead of taking their IDs.

0.9.0 also added native split uploads (`name.001`, `name.002`, joined again by
`o2cloud download name`), `--skip-existing` and parallel `upload-dir`. The app
now uses that mode for **new files over 4 GB**: the CLI splits and joins them,
and the app adds `name.o2split.json` with the whole-file and per-part SHA-256,
so the upload library and Photos deduplication keep working. Files up to 4 GB
are uploaded as a single file; the app's `.o2part.NNN` + `.o2manifest.json`
format is kept for files uploaded before the hybrid (and as a fallback if
`PREFER_CLI_SPLIT` is disabled). A file uploaded from the CLI in parts is
grouped by the app when it has a `name.o2split.json` manifest or its first part
is large enough to be a real split; otherwise it appears as its individual
`.001` files.

### File format compatibility

Existing `.o2part.NNN` + `.o2manifest.json` files stay readable, downloadable
and deletable; no migration is required. New files over 4 GB use
`name.001` + `name.o2split.json`. The app decides per file from the part names,
so both formats can coexist in the same folder, and the shared library indexes
both manifest types.

The app resolves the CLI in this order:

1. `O2CLOUD_CLI` environment variable.
2. The newer of the app's own two (on a tie, the managed one):
   - managed update: `~/Library/Application Support/es.dabi.o2cloud/cli/current.json` on macOS, `%APPDATA%\es.dabi.o2cloud\cli\current.json` on Windows;
   - bundled binary: `Contents/Resources/bin/<platform>/o2cloud` on macOS, `bin\windows-x86_64\o2cloud.exe` on Windows.

   Until 0.2.2 a managed CLI always won, so a CLI updated from Settings once
   kept running over a newer one bundled with a later app.
3. `o2cloud` in `PATH`.
4. `~/.local/bin` and `~/.cargo/bin`.

This Windows build does not bundle the CLI. On first run Settings opens and
**Buscar actualización** downloads the
`o2cloud-x86_64-pc-windows-msvc.zip` release published by `o2cloud-cli`, tests
it against the account when there is an active session and makes it current.

On Linux, the official 2.2.1 binary (`o2cloud-x86_64-unknown-linux-gnu`)
needs GLIBC 2.34 or later, so it runs on Ubuntu 22.04 and later. It is built
on Ubuntu 24.04, and its only GLIBC 2.39 references are weak ones that the
loader skips when they're missing. Earlier notes gave GLIBC 2.39 for 0.13
and later; on 1.9.1, 2.2.0 and 2.2.1 that figure comes only from those weak
references. The published 0.9.0–0.12.0 binaries did need GLIBC 2.43. To
build it from source instead, and place it at
`src-tauri/bin/linux-x86_64/o2cloud`, see [`LINUX.md`](LINUX.md).

An older CLI is kept only as a last resort, so the app can show which version
needs updating.

### Session and keychain

Since CLI 2.0 the session's secrets (its keys and tokens) are kept in the
system's keychain: the macOS Keychain (the login keychain, under
`o2cloud-cli`), the Windows Credential Manager, or the Secret Service on
Linux (GNOME Keyring, KWallet). The rest stays in the CLI's `auth.json`
(`~/Library/Application Support/o2cli/` on macOS, `%APPDATA%\o2cli\` on
Windows, `~/.config/o2cli/` on Linux). The first run of a 2.x CLI moves a 1.x
session there by itself, so updating from 0.5.x needs no new login. The app
doesn't choose where the session goes; the CLI does.

- **No way back without logging in.** Once moved, a 0.5.x app (CLI 1.x)
  can't read the session and asks to log in again. Logging in there writes a
  1.x session, which the next 2.x run moves to the keychain again.
- **macOS and the CLI's signature.** The Keychain lets a program read an item
  by its code signature. The official CLI is signed ad hoc (Apple Silicon) or
  not at all (Intel), so each new version would be another program and macOS
  would ask for your password after every update. Release builds sign the
  bundled CLI with the app's certificate under a fixed identifier
  (`es.dabi.o2cloud.cli`), so one «Permitir siempre» holds across app
  updates. A CLI from GitHub would keep its official signature and make
  macOS ask for each one, so on macOS Settings doesn't install CLIs: the
  CLI is updated with the app, which bundles every new one.
- **`O2CLOUD_KEYCHAIN=0`** keeps the whole session in `auth.json`, and moves
  one already in the keychain back there on the next run. It is for where no
  keychain can be opened: a NAS or a server, jobs with no desktop (cron over
  SSH), or copying a session to another machine (log in with it set). The app
  never sets it, but passes it on to the CLI when it is in the environment the
  app starts from. Where there is no keychain at all (no Secret Service
  running, the static `-musl` builds) the CLI keeps everything in `auth.json`
  by itself.
- `o2cloud status` says where the session is (`stored` in `--json`).

### Bundled CLI

Release builds bundle `o2cloud` **2.2.1** on every platform, the official
release binaries, each checked against the SHA-256 in the CLI release's
`SHA256SUMS` (and its build attestation when pinned):

- **macOS:** the official Apple Silicon and Intel binaries combined into one
  universal `o2cloud`, so the app has no Intel-only executable and macOS 28
  doesn't warn about it. Each slice keeps its upstream signature.
- **Windows:** the official `o2cloud.exe`. Local Windows builds do not bundle
  it and download it on first run.
- **Linux:** the official `x86_64-unknown-linux-gnu` binary, which runs on
  Ubuntu 22.04 and later (GLIBC 2.34); the release workflow checks that
  before bundling it. Up to 0.5.x the app compiled the CLI from source for
  this. Not the static `-musl` builds, which have no keychain or login
  window, and no Linux ARM64 build.

Each release build passes a platform-specific config
(`src-tauri/tauri.{macos,windows,linux}.release.conf.json`) so an installer only
contains its own CLI binary.

The 2.2.1 CLI brings schema 2, the session in the keychain, the new
commands above and 2.0.1's fixes (a file uploaded moments ago found after a
link change, a renewal meanwhile no longer failing a run); 2.2.1 itself only
updates dependencies, among them serde_json for RUSTSEC-2026-0650 (a JSON
nested deep enough could overflow the stack while O2's answers were read).
Before that, it includes the fix for accounts with negative `creationdate`
values ([o2cloud-cli#8](https://github.com/danielperez9430/o2cloud-cli/pull/8)),
the download/ID/SAPI fixes from 0.9.0, the by-ID/path fast path from 0.10.0,
the linear `ls` from 0.11.0, the file-list cache from 0.12.0, the pre-1970
names/depth fixes and `fix-jpeg` from 0.13.x, `download-dir` from 0.14, the
0.15.4 security fix, the 1.x exit codes, JSON errors, `--on-conflict`,
`--json-lines`, labels and media, the `MED-1017` overwrite wait from 1.2.2,
the directory mirror from 1.3, the extension check from 1.4, the by-path
lookup of recent uploads from 1.4.1, the `download-dir` name fixes from
1.4.2 and 1.4.3, the thumbnails and song tags from 1.5.0, the by-name
matching and rename fixes from 1.8.2, and the `added` date and
`upload-dir --update` change lines from 1.9.0. 1.9.1 fixes a Windows stack
overflow and waiting for the session lock. No local patch is applied.

With `--json` (`--format json`), each run prints one compact object on
stdout, `{"schema":2,"command",…,"items":[…],"summary":{…},"error"?}`, with
new IDs in each item's `ids`; with `--json-lines` (`--format jsonl`), one
event per line, the last always `end`. The app reads schema 2 only
([the CLI's `docs/SCHEMA.md`](https://github.com/danielperez9430/o2cloud-cli/blob/v2.2.1/docs/SCHEMA.md)).

## Known limitations

- O2's 4 GB per-file limit is enforced server-side. Chunking is a workaround, not a bypass.
- O2 allows about **10,000 folders per account**. Past that, creating one fails with `FOL-1035` ("Maximum folder count reached for user"), so folder uploads stop creating their subfolders. Folders in the trash still count until the trash is emptied from O2's website (the CLI can't): on 2026-12-01 an account refused new folders at 9,884, and moving 957 empty folders to the trash freed none. The app explains the error in Spanish. Deep trees (backups, app data, photo catalogue previews) use up the limit fast; zip them before uploading.
- A web session ends after a while without use. The CLI reports it with exit code 4 (no login window); the app maps it to its own sign-in prompt.
- Changes made outside the app (phone, web) show up after the refresh button, or after 5 minutes.
- A stale saved listing is shown with a «Pulsa Recargar» notice instead of refreshing automatically. Two large listing responses in quick succession can lose the second one in WKWebView, so the refresh is left to an explicit user action.
- Overwriting a file uploaded moments earlier can take up to 2 minutes per replacement step while O2 validates the recent copy (`MED-1017`); CLI 1.2.2+ waits for it instead of failing. If O2 takes longer, the CLI reports the error.
- O2 rejects some files whose extension doesn't match what they are, such as an iPhone HEIC photo renamed `.jpg` (`MED-1050`). The transfer row says what the file is and which extension to give it; the app never renames local files itself.
- O2 deletes what is in the trash for good after 60 days on this account (`quota --json` gives it). Until then, trashed folders still count toward the ~10,000-folder limit.
- O2 checks what is in a file, not only its name: an empty or damaged file, a text file named `.gif` (FrontPage's `_vti_cnf` metadata) or any `.tmp` file is rejected (`MED-1050`, `MED-1000`) and retrying doesn't help. The row says so in Spanish; folder uploads leave `.tmp` files and `_vti_cnf` folders out up front.
- Lugares opens on the map, which loads OpenStreetMap tiles: OpenStreetMap sees which areas are viewed, never the photos. «Lista» shows the same places without it, and the app remembers that choice.
- O2's internal API is unofficial and can change without notice.
- The virtual camera folder is a heuristic. It may include downloaded photos and excludes some unusual camera filenames. It is a UI view; the O2 web UI still shows everything at the root.
- Chunked files are visible as parts in the O2 web/app. Do not rename or delete individual parts.
- Downloading a folder again downloads the parts of files the app once uploaded in `.o2part` parts again: after each run they are joined and removed, so the CLI doesn't find them. Everything else already there is skipped.
- The Photos view loads pages of 300 and requests thumbnails for the visible rows; counting the library for the summary walks every asset, so the first «Fotos y vídeos» page takes about 1–2 minutes with 52,000 items. An iCloud download can be cancelled, and the app checks for the original's size plus 128 MB of free space before downloading it.
- Photos permission is tied to the app's code signature. Release builds from 0.2.7 share one (the project's self-signed certificate), so updates keep it; until 0.2.6 they were ad-hoc signed and each update lost it, and their hardened runtime lacked the Photos entitlement. An ad-hoc development build (`app.sh`) may still ask again after a rebuild.
- Hashing non-media files before upload is opt-in. It reads each selected file once, applies to individual files (folders keep the name+size check) and, when the selection has no media, uses the shared library instead of a whole-account scan.
- The shared library lives in `/.o2cloud-gui/library/` inside the O2 account. The app hides that folder, but the O2 web UI shows it and its snapshot files. Do not delete it there unless you are willing to lose the shared hashes; the app recreates the folder but not the old snapshots. The `-gui` suffix keeps the plain `.o2cloud` name free for the official app.
- Matching against files that are not in the library yet uses a whole-account listing (`ls -a`): about 5.6 s the first time and 0.3 s after that with CLI 0.12, and the app caches it for 5 minutes.
- Files uploaded before the library existed or outside this app are matched by original name + size (Photos also use the capture date), not by hash. Local photo/video files are hashed during preflight when that is cheap (up to 512 MB, or larger if a same-size file already exists); other local files are not hashed unless the opt-in is on.
- The preflight conflict check applies to individual files. Folder uploads still use the target-folder name + size check.
- Preflight hashing is skipped for individual files over 512 MB unless O2 or the shared library already has a file of the same size: reading a 20 GB video from a slow external disk before starting the upload took minutes per file and made the app look stuck. A unique size cannot be a content duplicate, so those files are matched by name + size, and their SHA-256 is recorded after the upload.
- The conflict dialog lists every duplicate and lets each file be skipped or uploaded separately.
- Each upload batch writes a small snapshot with just its own entries. After 8 own snapshots the app publishes a full one and removes the old deltas, which are moved to the O2 trash.
- Syncing the library between two physical Macs has not been tested end to end yet.
- The macOS build is not notarized. Local `app.sh` builds are ad-hoc signed; release builds use the project's self-signed certificate. Either way Gatekeeper warns on other Macs; notarization would need an Apple Developer ID.
- The Windows installers are not code-signed. SmartScreen may warn; for personal use, build from source or use the unsigned installer. Release builds are unsigned as well.
- Linux release packages are unsigned. They bundle the official 2.2.1 Linux CLI, which runs on Ubuntu 22.04 and later (GLIBC 2.34).
- macOS ARM64 is the main tested target. Windows x86_64 builds, its unit tests pass and the main flows were tested against a real O2 account; very large chunked transfers, cancellation/resume and session expiry still need a Windows run. Linux x86_64 builds and runs under WSL2, but uploads/downloads, the CLI login window and native desktop packaging still need a Linux run. The CLI publishes macOS, Linux x86_64 and Windows x86_64 binaries, plus static Linux x86_64 and ARM64 `-musl` builds without the login window or the keychain (for a NAS or a server); the app doesn't ship Linux ARM64.
- The published `o2cloud-cli` Linux 0.8.0–0.12.0 binaries need GLIBC 2.43; 2.2.1 needs 2.34, and the release workflow checks it before bundling. Under WSLg, the CLI's login window fails; use a native Linux desktop, or copy a session made elsewhere with `O2CLOUD_KEYCHAIN=0` so that its `auth.json` holds all of it.
- The session lives in the system's keychain since CLI 2.0. Going back to a 0.5.x app (CLI 1.x) means logging in again, and on macOS the CLI is updated only with the app, so that the keychain doesn't ask for the password with each version (see [Session and keychain](#session-and-keychain)).
- On Windows, upload progress comes from the CLI's `--json-lines` events, the same as on macOS; the old per-process I/O counters are gone.
- Windows rejects some names that O2 accepts (`<>:"/\|?*`, `CON`, `PRN`, trailing dots/spaces, very long names). Downloads replace those characters and the saved file may have a slightly different name than the one shown in O2. Chunk temporary files use app-controlled names, so a remote part name cannot escape the download folder.

## Roadmap

### OTA updates: GUI and CLI

Done in 0.2.5: the app's own updater (signed `latest.json` per installer type,
checked on startup and from Settings, restart after install; since 0.4.0 the
transfer queue pauses for the restart and carries on after it) next to the
CLI's; both offer a newer version with a notification
that opens Settings. Next:

- Check periodically while the app stays open, and download in the
  background so the restart is the only wait.
- Stable/beta channels, and keeping the previous version for a rollback.
- Verify that the new version can still list files before switching to it.
- Test: an update on Windows and Linux (NSIS, MSI, AppImage, `.deb`), offline
  and interrupted downloads, and a bad signature.

### Transfer queue: next steps

Done in 0.4.0: the queue is kept by the backend and saved, carries on by
itself on start, and can be paused, cancelled, emptied and retried; an upload
in parts cut half-way cleans up after itself. 0.4.1 adds upload and download
speed limits in Settings. Jobs run strictly in the order
they were added. Next:

- With CLI 1.6.0, a part found twice in O2 is cleaned up by the CLI on resume
  (o2cloud-cli#69); say so in the row from `duplicates_trashed`.
- Test: quitting mid-upload on Windows and Linux, and a queue of thousands of
  jobs.

### File previews: next steps

Done in 0.3.0 with the CLI's `thumbnails` (asked for in o2cloud-cli#24 and
#64): thumbnails in the rows and a viewer for photos, videos (a still) and
PDFs (the first page). Next:

- Play a video and read a whole PDF in the viewer. `thumbnails` gives no link
  to the file itself; `media videos --json` does, for every video at once, or
  the CLI could add it to `thumbnails` (its request already asks O2 for it).
- A grid view with bigger thumbnails for photo folders.

### Download whole folders: next steps

Done in 0.2.6 (asked for in o2cloud-cli#24), with `download-dir`. Next:

- A «what would download» step from `--dry-run` before a large folder.
- Downloading a moment or place with `download-dir --label`.

### Música: next steps

By folder (0.2.6) and by album (0.3.0, with the tags CLI 1.5.0 gives,
o2cloud-cli#64) are done. Next:

- O2 keeps no album-artist tag, so albums are told apart by album and artist,
  and a compilation is guessed (several artists, no repeated track number in
  one folder). A two-disc compilation in one folder splits by artist, and one
  album with a single «feat.» track shows as «Varios artistas».
- A view by artist, and the genre.

### CLI split support: next steps

- Stage 1 (done): read-only support for `name.001`, `name.002`, … groups plus
  an optional `name.o2split.json` manifest: group them as one logical file,
  download them with a single `o2cloud download <base>` (the CLI joins them),
  verify the whole-file SHA-256 when the manifest exists, and delete all parts
  together.
- Stage 2 (prototype in place): new files over 4 GB use the CLI's native split
  and get `name.o2split.json` with the whole-file
  and per-part SHA-256. Smaller files still use the app's chunking while this
  is evaluated; the app hashes the file once after the CLI upload and uses
  the CLI's part layout for the manifest.
- Stage 3 (after evaluation): remove the fallback `.o2part` upload path and
  keep read/download support for old `.o2part` files.
- Validate with a real file over 4 GB on macOS, Windows and Linux, and compare
  disk use, upload time and restart behaviour against the old chunking.
  Deletion still costs one `rm` per part until the upstream CLI supports
  deleting a split group by base name.

### Upload library: next steps

- Test a real two-Mac sync (one snapshot each, then an upload from the other).
- Empty the old snapshots left in O2's trash after compaction.

### Photos: remaining validation

- Test cancelling a real iCloud download when nothing is cached.

### Photos: performance

- Count the library with `PHFetchResult.count` and `PHFetchOptions` predicates
  instead of walking all 52,000 assets; the first «Fotos y vídeos» page takes
  about 1–2 minutes.

### PhotoKit notes (25 Oct 2026)

What a manual run showed with three videos of 4.4–7.2 GB on an "Optimize Mac Storage" library:

- AppleScript `export … with using originals` returns without error but writes nothing when the original is only in iCloud.
- With a VPN on, every iCloud download failed, in Photos itself too, while playback still streamed. PhotoKit reports this as `PHPhotosErrorDomain` 3169 (network error).
- `cloudphotod` downloads the whole original to `~/Library/Caches/CloudKit/com.apple.cloudphotod/…/MMCS/` before handing over any data, so each video needs about its size in free disk on top of the upload's part file. Large libraries need one asset at a time and a free-space check.
- The asset's original size is in the Photos database (`ZADDITIONALASSETATTRIBUTES.ZORIGINALFILESIZE`); PhotoKit only exposes it through `PHAssetResource`'s undocumented `fileSize` key.

## Building the bundled CLI

Use the official release assets, check them against the release's
`SHA256SUMS` and build attestation, and combine them into one universal
binary (the repo tracks the result as `src-tauri/bin/macos/o2cloud`):

```bash
work="$(mktemp -d)"
gh release download v2.2.1 --repo danielperez9430/o2cloud-cli --dir "$work" \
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
src-tauri/bin/macos/o2cloud --version   # o2cloud 2.2.1
```

Or build both architectures from source and combine them:

```bash
git clone https://github.com/danielperez9430/o2cloud-cli.git
cd o2cloud-cli
git checkout v2.2.1
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin
lipo -create target/aarch64-apple-darwin/release/o2cloud \
  target/x86_64-apple-darwin/release/o2cloud \
  -output /path/to/o2cloud-app/src-tauri/bin/macos/o2cloud
```

## Project layout

```
src/                    Tauri frontend (vanilla TS)
src-tauri/src/          Rust backend
  cache.rs              listing cache
  cli.rs                CLI discovery, execution, updates
  transfer.rs           chunking, SHA-256, upload/download
  camera.rs             virtual camera classification
  photos.rs             Photos library commands and export (PhotoKit)
  photos.m              Objective-C PhotoKit bridge
  library.rs            shared SHA-256 upload library and O2 snapshots
  commands.rs           Tauri commands
  rename.rs             macOS: «O2 Cloud.app» renames itself to «Cúmulo.app»
src-tauri/Info.plist    NSPhotoLibraryUsageDescription (Photos permission)
src-tauri/windows/      NSIS hook that removes the old «O2 Cloud» install
src-tauri/linux/        .desktop template («Cúmulo»; the Linux product name is Cumulo)
src-tauri/bin/          bundled CLI binaries
.githooks/              versioned Git hooks (gitleaks pre-commit)
scripts/                hook setup and version bump
.github/workflows/      CI (gitleaks, release)
app.sh                  macOS build/run helper
app.ps1                 Windows build/run helper
RELEASING.md            release checklist and recovery steps
WINDOWS.md              Windows audit, fixes and manual test checklist
LINUX.md                Linux/WSL2 setup and test notes
```

## Acknowledgements

This app would not exist without [`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), by **[Daniel Pérez Fernández (@danielperez9430)](https://github.com/danielperez9430)**. The CLI implements the O2 Cloud/SAPI access, login, native split uploads, the fast by-ID operations, the linear `ls` and the file-list cache. This app is the GUI, verification, Photos and shared-library layer on top of it.

Thanks also for the quick fixes and the detailed work on 0.10–1.2, for the labels/media commands that power the new views, and for answering the performance, split-upload and conflict issues that shaped this client.

## Disclaimer

O2 Cloud and Movistar Cloud are trademarks of Telefónica. Cúmulo is an unofficial client, not affiliated with, endorsed by or supported by Telefónica, O2, Movistar or Synchronoss. It uses the same unofficial SAPI as the CLI; the service can change at any time. Use it only with your own account and in accordance with the service terms.

## Contributing

Issues and pull requests are welcome. Changes to login, the O2 API, splitting or the CLI cache belong in [`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli); this repository focuses on the desktop UI, verification, Photos and the shared library. Please read [`SECURITY.md`](SECURITY.md) before sharing logs or reproducing a problem. Release steps are in [`RELEASING.md`](RELEASING.md).

## License

The app code is MIT; see [`LICENSE`](LICENSE). The bundled `o2cloud-cli` is also MIT; see [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
