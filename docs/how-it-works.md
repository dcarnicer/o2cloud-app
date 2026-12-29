# How Cúmulo works

The technical side of Cúmulo 1.1: what it is built on, how it gets around
O2's limits, and what to expect from it. What it does, feature by feature, is
in [features.md](features.md); building and testing it, in
[development.md](development.md).

- [A graphical layer over the CLI](#a-graphical-layer-over-the-cli)
- [O2 Cloud and Movistar Cloud](#o2-cloud-and-movistar-cloud)
- [Renamed from O2 Cloud](#renamed-from-o2-cloud)
- [The 4 GB limit and files in parts](#the-4-gb-limit-and-files-in-parts)
- [The transfer queue](#the-transfer-queue)
- [Moving big folders in parts](#moving-big-folders-in-parts)
- [The CLI](#the-cli)
- [Session and keychain](#session-and-keychain)
- [The shared upload library](#the-shared-upload-library)
- [Cámara](#cámara)
- [Subir desde Fotos and PhotoKit](#subir-desde-fotos-and-photokit)
- [The folder limit](#the-folder-limit)
- [Folders as .zip](#folders-as-zip)
- [Known limitations](#known-limitations)

## A graphical layer over the CLI

Cúmulo is a Tauri 2 app: a Rust backend and a vanilla TypeScript front end in
the system's web view (WKWebView on macOS, WebView2 on Windows, WebKitGTK on
Linux). Everything it does in the account it does by running the
[`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) CLI as a
subprocess and reading its JSON output.

It does not reimplement O2's private API (the unofficial SAPI the CLI uses).
That keeps authentication, uploads and downloads in one audited place, and
lets the app update the CLI independently. The CLI implements the O2 access,
the login, native split uploads, the fast by-ID operations, the linear `ls`
and the file-list cache; the app is the interface, the verification
(SHA-256 manifests), Photos, the persistent queue and the shared upload
library on top of it.

The app passes every option it relies on (`--on-conflict`, `-j`,
`--bwlimit`), so a `config.toml` of the CLI can't change what it does (with
one exception, the service: see below).

## O2 Cloud and Movistar Cloud

Since 1.1 (CLI 2.3.0) Cúmulo can also sign in to **Movistar Cloud**,
**experimentally**. Movistar Cloud is Telefónica's same platform as O2 Cloud
on its own servers (`micloud.movistar.es`), with its own accounts. The CLI's
author has tried it with a real Movistar Cloud account (the login window,
uploads, downloads, moves, links, the trash and face recognition); Cúmulo
hasn't been tried with one yet. Reports are welcome in
[o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99) or
this repository's issues.

- **Choosing it.** The login dialog offers «O2 Cloud» or «Movistar Cloud
  (experimental)» when the CLI's `capabilities` has the `services` feature
  (2.3.0 does). O2 Cloud is the default; the app remembers the last one used.
- **The login.** The app's own login window opens the chosen service's web
  login, as the CLI does for `--service`: `https://micloud.movistar.es/sapi/oauth/pkce/authorize?platform=web&deviceid=web-…`
  (O2 Cloud's is the same path on `cloud.o2online.es`). The service makes the
  PKCE challenge and sends the window on to Telefónica's page for it
  (`t3.movistar.es`), which comes back to `/sapi/login/oauth` on the service's
  host; a refused login ends on its `/ui/html/oauth.html`. That redirect sets
  the session's `JSESSIONID` and `validationKey` cookies on the service's
  host, which the app takes and hands to
  `o2cloud --service <o2|movistar> login --json` in the environment. Only
  the host's cookies, or failing those one set for the whole domain
  (`o2online.es`, `movistar.es`): never those of the same name that
  Telefónica's pages set on their own hosts (`t3.…`, `apiseg.telefonica.es`).
  A host cookie still empty is waited for, as up to 1.0.1. The web login has
  no client ID or secret of its own. A login that fails doesn't end the
  session there was (one that renews itself still does).
- **After the login** the session remembers its service, and the commands
  the window asks for use it with no flag (the CLI takes it from the
  session; a session is never sent to the other service). `status --json`
  says `service`, and the app follows it: every text that names the service
  (the root in the sidebar and the path bar, the search, the session
  messages, Ajustes, notices) says Movistar Cloud. The app's own name
  (Cúmulo) and the CLI's («CLI de O2 Cloud») don't change.
- **Logging out and in with the other service** works, and what belongs to
  an account stays with it: each service has its own upload library
  (`library.json` for O2 Cloud, `library-movistar.json`), its own pinned
  folders, its own cached listings (saved with their service; a
  `listings.json` from before 1.1 is O2 Cloud's) and its own queue jobs.
- **A queue job is its account's.** It belongs to the service it was added
  with (one from before 1.1 is O2 Cloud's): its folder IDs are that
  account's. With a session of the other service it never fails nor is
  forgotten: it waits in Actividad («Espera a una sesión de O2 Cloud»),
  kept in `queue.json`, and goes on by itself, at its place, once a session
  of its service is back. A change of service while a job runs (the app's
  login dialog, or `o2cloud --service movistar login` in a terminal, which
  the next `status` sees) stops it as a pause does, keeping what it sent.
  Every CLI run of a job says `--service <the job's>`, so the CLI itself
  refuses a session of the other service (2.3.0 refuses it with
  `auth_failed` before sending anything, and leaves the session as it is),
  and each step's session check compares the service too. Removing a job of
  the other service's account keeps the parts it sent in parts for now (only
  a session there can take them to its trash), and says so: the queue
  remembers them, and they go to that trash once a session of its service
  is back. What a job
  uploads goes into its own service's library, whatever the session is by
  then; library syncs run for the library's service, under its lock.
- **The window loads again** whenever a `status` finds the session's service
  changed (also while the first listing is on its way), so nothing listed
  from the other account stays on screen, nor is acted on by path there.
  The CLI keeps each service's cache apart.
- **One session at a time.** The CLI keeps one session (per profile), so
  switching services means logging in again. An `O2CLOUD_SERVICE` in the
  environment the app starts from isn't passed to the CLI, but a `service`
  in the CLI's `config.toml` would make every run ask for that service and
  refuse the other's session: don't set it if you use the app.

## Renamed from O2 Cloud

Up to 0.5.6 the app was called **O2 Cloud**. «O2» is a Telefónica trademark,
and an unofficial app shouldn't use it as its name and logo, so from 1.0 the
app is **Cúmulo**, with a new icon. Nothing else changes: it keeps its
identifier (`es.dabi.o2cloud`), so the settings, the transfer queue, the
upload library, the session and the Photos permission on macOS carry over, and
the bundled CLI is still `o2cloud`. Updating from the app («Actualizar y
reiniciar»), or installing the new version over the old one, takes care of the
name:

- **macOS:** the updater installs Cúmulo where O2 Cloud was, and the first time
  it starts the app renames itself from «O2 Cloud» to «Cúmulo» in Applications
  and opens again. If it can't (another user's Applications folder, a
  read-only disk), it keeps the old name and Settings says so: rename it in
  Finder with the app closed. If the new `.dmg` was dragged in next to the old
  app, Cúmulo asks to move «O2 Cloud» to the Trash, since two copies would
  share the queue.
- **Windows:** the installer removes «O2 Cloud», keeping its data, and installs
  «Cúmulo» with its Start menu shortcut (and a desktop one if there was one).
  Pin it to the taskbar again: the old pin goes with the old app. An `.msi`
  install is upgraded in place.
- **Linux:** the `.deb` package is now `cumulo` and replaces `o2-cloud`; the
  launcher shows «Cúmulo» (pin it again if it was in the dock). The AppImage
  is updated in place and keeps its file name.

Look for «Cúmulo», not «O2», in Spotlight, the Start menu or the launcher.
Downloads are now named `Cumulo_<version>_…`.

The first run of 1.0 also moves the session into the system's keychain, after
which a 0.5.x app can't read it: see [Session and keychain](#session-and-keychain).

How each platform's upgrade works, and why, is in
[`design/renombre/PLAN.md`](../design/renombre/PLAN.md) (Spanish); what each
release must keep for it, in
[`RELEASING.md`](../RELEASING.md#renamed-from-o2-cloud).

## The 4 GB limit and files in parts

O2 Cloud gives 10 TB but enforces a **4 GB limit per file** on the server. The
official apps and web UI stop there. The gateway/WebDAV approach does not get
around it either: the rejection comes from O2 itself (`MED-1020: File size
exceeds configured max file size limit`). A raw 4.2 GB upload is rejected by
O2 after the whole transfer.

Cúmulo keeps the convenience of a desktop client and adds a **verifiable
layer of parts**:

```
movie.mkv                         -> logical file shown in the app
movie.mkv.001 / .002              -> CLI-split parts for new files over 4 GiB
movie.mkv.o2split.json            -> sizes + SHA-256 hashes (written by the app)
```

- **New files over 4 GiB** are split by the CLI (its native split since 0.9.0:
  parts of 4000 MiB, `name.001`, `name.002`, …, joined again by
  `o2cloud download name`). The app adds `name.o2split.json` with the
  whole-file and per-part SHA-256, using the CLI's part layout, so the shared
  upload library and the Photos duplicate check keep working. Files up to
  4 GiB (4,294,967,296 bytes, as `split -b 4G` makes them) go up as a single
  file. Up to 1.6.0, with CLI 2.7.0, those from 4000 MiB on went in parts: one
  whose parts are in the folder stays so, or is resumed from them, instead of
  going up whole next to them (`goes_in_parts`).
- Each part is a normal object below O2's limit. `cat` or 7-Zip can rebuild the
  file without the app.
- On download the CLI joins the parts and the app checks the result against
  the manifest's whole-file SHA-256. Downloads go to `<name>.o2download` and are
  renamed into place only when complete.
- An interrupted upload resumes from the parts already in O2. Resuming rejects
  another version's parts instead of taking their IDs; the CLI resumes parts
  only if they have the file's date (1.5.1), and a part that is there twice is
  resumed from its oldest copy, the others going to the trash (1.6.0,
  [o2cloud-cli#69](https://github.com/danielperez9430/o2cloud-cli/issues/69));
  the row says when that happened.
- **The old format:** files the app uploaded before it used the CLI's split
  (development builds before 0.1.0) are `name.o2part.NNN` +
  `name.o2manifest.json`. They stay
  readable, downloadable and deletable; no migration is needed. They are
  checked part by part and as a whole on download, and can't be renamed. The
  app's own `.o2part` upload path is still there as a fallback if the
  `PREFER_CLI_SPLIT` constant is turned off (`src-tauri/src/transfer.rs`).
- **Both formats coexist:** the app decides per file from the part names, so
  both can be in the same folder, and the shared library indexes both manifest
  types. A file uploaded from the CLI in parts is grouped by the app when it has
  a `name.o2split.json` manifest or its first part is of the size the CLI makes
  them (4000 MiB, or up to 64 bytes less); otherwise it appears as its
  individual `.001` files, so ordinary `photo.001` files, or someone's own
  4 GiB volumes, aren't taken for one.
- The O2 web UI and apps show the parts and the manifest; the app hides them
  behind a single logical file. Don't rename or delete individual parts there.
- Deleting a file in parts costs one `rm` per part (until the CLI can delete a
  split group by its base name). A file in parts is renamed, copied and moved
  with all its parts.

## The transfer queue

- Every upload, download and move in parts is a job, saved to `queue.json` in
  the app's data folder (`~/Library/Application Support/es.dabi.o2cloud/` on
  macOS, `%APPDATA%\es.dabi.o2cloud\` on Windows, `~/.local/share/es.dabi.o2cloud/`
  on Linux) and run in the order it was added: uploads and downloads in two
  lanes side by side, one job at a time in each lane, except that loose files
  and photos under 3,500 MiB upload two at a time (below); moves in parts in a
  lane of their own.
- The two-at-a-time rule: loose files and photos under 3,500 MiB (about 3.4
  GiB) start two at a time, in queue order, never two of the same file (same
  folder and name). Folders, `.zip` files, syncs and bigger files go alone, and
  so does every upload while a speed limit is set or for 5 minutes after O2
  asks for calm. On the iPhone, uploads are always one at a time. Actividad adds
  the speeds of the two.
- The queue is kept by the backend (since 0.4.0) and carries on by itself when
  the app starts: a file in parts resumes from its parts, a folder upload skips
  what is already in O2, a folder download continues.
- It pauses when the O2 session ends, and when the app restarts for an update,
  and carries on after the login or the restart.
- Each job is the account's of the service it was added with: with a session
  of the other service it waits, and carries on when its service's session is
  back ([O2 Cloud and Movistar Cloud](#o2-cloud-and-movistar-cloud)).
- Pausing, removing a job or quitting asks the CLI to stop and only kills it
  after 3 seconds: SIGTERM, or on Windows a Ctrl+C that a short-lived copy of
  the app's exe sends to the CLI's console (`--cumulo-ctrl-c <pid>`).
- Uploads run with `--json-lines`: progress and the SHA-256 come from the CLI's
  events, and a same-name file of another size is a conflict the app asks about
  (overwrite, skip, or keep both as `name (1)`, for whole files only); a
  `name (1)` is never made silently. A `waiting` event (O2
  checking a copy uploaded moments ago, or a part O2 didn't answer for) counts as
  activity, so the transfer watchdog doesn't take it for a stall.

What the user sees of it: [Actividad and the transfer queue](features.md#actividad-and-the-transfer-queue).

## Moving big folders in parts

O2 refuses to move a folder with too many items at once (`FOL-1036`; `quota`
says `folder_move_items: 1000`). On 2026-12-07 a folder with 1,160 files of its
own failed, while one with 1,034 files in subfolders moved. Since 1.0 such a
folder is moved by a job of the queue, without asking:

- A folder of its name is made in the destination; the subfolders go into it one
  by one (each the same way if it is too big as well), then the files, a couple
  at a time. Once a fresh listing finds the original empty, it goes to the trash
  and is deleted for good from there, so that it takes no room among the
  account's 10,000 folders (O2 counts the trashed ones). An upload of the queue
  into the original or into a folder in it (a folder upload that enters it by
  name included) is waited for, and so is the minute after it stopped, for O2 to
  list what it sent: an empty listing from before that isn't enough, and the
  folder is listed again. After a restart the start counts as such a stop.
- The job can stop anywhere (a pause, the app closing, the session ending,
  «Reintentar» after a failure) and carries on: each run lists both folders again
  and moves what is still in the original (a file keeps its ID, so one already
  moved is done). What O2 can't tell again is kept in the job: the folders it
  made (a folder of that name in the destination that it didn't make stops it
  before anything moves) and the ones it sent to the trash. Only those are
  deleted for good.
- A file whose name the destination already has stays where it was and is
  reported in Actividad, never overwritten.

O2 can also refuse a move with `FOL-1010` («Cycling redundancy»): it believes
the destination is inside the folder being moved. On 2026-12-12 it said so of a
folder whose IDs showed it wasn't, and O2's web failed the same way: stale data
on O2's side. Since 1.3 the app says so in Spanish, suggests moving the
folder's contents into a new folder in the destination instead, and warns not to
delete the folder until O2 fixes it (its trash could take the destination with
it). When several items are moved, one refused doesn't stop the rest: each
failed item is named, and the notice says how many were moved.

## The CLI

### Version and output

The app requires `o2cloud` **2.9.1 or newer within 2.x**; release builds bundle
**2.9.1**. 1.x is no longer supported: 2.0 changed the JSON the app reads and
moved the session's secrets to the system's keychain
([Session and keychain](#session-and-keychain)).

With `--json` (`--format json`), each run prints one compact object on stdout,
`{"schema":2,"command",…,"items":[…],"summary":{…},"error"?}`, with new IDs in
each item's `ids`; with `--json-lines` (`--format jsonl`), one event per line,
the last always `end`. Errors are typed and carry O2's HTTP status and SAPI
code, so the app tells retries and O2's refusals by those rather than by a
message's text; cancelling ends with exit code 130. The app reads schema 2 only
([the CLI's `docs/SCHEMA.md`](https://github.com/danielperez9430/o2cloud-cli/blob/v2.9.1/docs/SCHEMA.md)).

Everything the app names by its ID goes with its kind (2.5.0's typed IDs,
`src-tauri/src/target.rs`): `file:<id>`, `folder:<id>` (also as a path's
start, `folder:<id>/<name>`, for a file in parts) and `link:<id>`. Each is
only that kind, and one that isn't there is `not_found`. O2's files and
folders number apart, and a plain number was tried as a folder first, so
`rm`, `mv`, `rename`, `cp`, `share` and `download` of a file whose ID a
folder also had acted on the folder. A path always starts at the root
(`/Fotos/a.jpg`), and a name alone that looks like a typed ID (`file:12`)
goes by its path from the root, so it's never taken for one.

2.0 also adds `capabilities`, filters for `find`, `du` with the account's folder
count, a cloud-to-disk mirror (`download-dir --update --delete`) and
`--profile`; 2.1 edits people and albums (`labels rename`, `merge`, `add`,
`remove`, `cover`); 2.2 lists and removes links to single files (`shares`,
`unshare`). Since 1.2 the app uses `du` (Inicio), the people changes
(Personas) and the links to files («Enlaces compartidos»); the filters of
`find`, the folder mirror and `cp -r` are offered too, while `--profile` is
not (see the [ROADMAP](../ROADMAP.md)).
2.3 adds Movistar Cloud (`--service`, `service` in
`status` and `login`, the `services` feature) and `faces`, which the app does
use ([O2 Cloud and Movistar Cloud](#o2-cloud-and-movistar-cloud),
[features](features.md#personas)).

### Where the app finds it

In this order:

1. The `O2CLOUD_CLI` environment variable.
2. The newer of the app's own two (on a tie, the managed one):
   - a managed update (Windows and Linux only): `%APPDATA%\es.dabi.o2cloud\cli\current.json`
     on Windows, `~/.local/share/es.dabi.o2cloud/cli/current.json` on Linux (on
     macOS, one installed by Settings before 1.0 in
     `~/Library/Application Support/es.dabi.o2cloud/cli/` is no longer used);
   - the bundled binary: `Cúmulo.app/Contents/Resources/bin/macos/o2cloud` on
     macOS, `bin\windows-x86_64\o2cloud.exe` next to the app on Windows,
     `/usr/lib/Cumulo/bin/linux-x86_64/o2cloud` for the `.deb` on Linux.

   Until 0.2.2 a managed CLI always won, so a CLI updated from Settings once kept
   running over a newer one bundled with a later app.
3. `o2cloud` in `PATH`.
4. `~/.local/bin` and `~/.cargo/bin`.

A 1.x CLI, or a 2.x older than 2.9.1, is detected but not used; an older CLI is
kept only as a last resort, so the app can show which version needs updating.

### The bundled CLI

Release builds bundle `o2cloud` **2.9.1** on every platform, the official
release binaries, each checked against the SHA-256 in the CLI release's
`SHA256SUMS` (and its build attestation when pinned):

- **macOS:** the official Apple Silicon and Intel binaries combined into one
  universal `o2cloud`, so the app has no Intel-only executable and macOS 28
  doesn't warn about it. CI signs it with the app's certificate under a fixed
  identifier ([why](#session-and-keychain)).
- **Windows:** the official `o2cloud.exe`. Local Windows builds don't bundle it:
  on first run Settings opens and «Buscar actualización» downloads the
  `o2cloud-x86_64-pc-windows-msvc.zip` release published by `o2cloud-cli`, tests
  it against the account when there is an active session and makes it current.
- **Linux:** the official `x86_64-linux-desktop` binary
  (`x86_64-unknown-linux-gnu` before 2.8.0). It needs GLIBC 2.34
  or later, so it runs on Ubuntu 22.04 and later; it is built on Ubuntu 24.04,
  and its only GLIBC 2.39 references are weak ones that the loader skips when
  they're missing (earlier notes gave GLIBC 2.39 for 0.13 and later; on 1.9.1,
  2.2.0, 2.2.1, 2.3.0, 2.5.0, 2.6.0, 2.7.0, 2.7.1, 2.8.0 and 2.9.1 that
  figure comes only from those weak references). The
  release workflow checks it before bundling it. Up to 0.5.x the app compiled
  the CLI from source for this; the published 0.9.0–0.12.0 binaries did need
  GLIBC 2.43. Not the static `-headless` builds, which have no keychain or login
  window, and no Linux ARM64 build. To build it from source instead and place
  it at `src-tauri/bin/linux-x86_64/o2cloud`, see [`LINUX.md`](../LINUX.md).

Each release build passes a platform-specific config
(`src-tauri/tauri.{macos,windows,linux}.release.conf.json`) so an installer only
contains its own CLI binary. No local patch is applied to the CLI. How to
rebuild the universal macOS binary:
[development.md](development.md#building-the-bundled-cli); how to change the
pinned version: [`RELEASING.md`](../RELEASING.md#changing-the-bundled-cli).

### Updating the CLI

- **macOS:** the CLI is updated with the app, which bundles every new one.
  Settings doesn't install CLIs, and one it installed before isn't used: a CLI
  from GitHub keeps its official signature, and the keychain would ask for the
  password for each version ([Session and keychain](#session-and-keychain)).
- **Windows and Linux:** Settings shows the current CLI's version and origin,
  checks GitHub's releases, downloads a new binary, tries it against the account
  and keeps the current CLI if the new one can't list files. What it downloads
  is the backend's to decide, never the window's: this platform's archive of
  the release it found, only from `o2cloud-cli`'s own release downloads, and
  checked against the SHA-256 in that release's `SHA256SUMS` before it is
  unpacked or run (a release without one isn't installed). That check catches
  a damaged or swapped download, not a release replaced at GitHub: the build
  attestation, which the bundled CLI is checked against when pinned, isn't
  verified here. It only offers
  updates within the supported major version (2.x), looking for the newest 2.x
  release rather than GitHub's «Latest» (a later 1.x fix could become that). On
  startup the app asks GitHub for the latest CLI; if it's newer, a notification
  links to Settings with «Actualizar CLI» ready (not when `O2CLOUD_CLI` is set,
  and nothing is said offline).
- On every platform the app also accepts a newer 2.x CLI through
  `O2CLOUD_CLI`.

### What each CLI version brought

The 2.x CLI brings schema 2, the session in the keychain, the new commands
above and 2.0.1's fixes (a file uploaded moments ago found after a link change,
a renewal meanwhile no longer failing a run); 2.2.1 updates dependencies,
among them serde_json for RUSTSEC-2026-0650 (a JSON nested deep enough could
overflow the stack while O2's answers were read). **2.3.0** adds Movistar Cloud,
experimental (`--service movistar`; a session remembers its service and later
runs use it; each service has its own cache; `status` and `login --json` say
`service`, and `capabilities` has the `services` feature), and `faces`: whether
face recognition is on (`on`, `off`, `turning_on`, `not_offered`), and `faces
on`/`faces off`, which deletes the people found and their names and asks
first (`-y` without a terminal).

- **2.3.1** names Movistar Cloud in its messages when the session is
  Movistar's (the app matches none of those words by the service's name).
- **2.3.2**: `status` says "not logged in" only when there is no session;
  trouble reading one (a damaged file, a refusing keychain, the other
  service's with `--service`) is an error, which the app shows without
  asking for a login; a queued job that meets it pauses the queue, with
  why, rather than fail ([below](#session-and-keychain)). An upload
  answered 503 once all was sent is looked for before sending it again, as
  after a 504 (the app then waits longer before its own retry). A `login`
  with no `--service` logs in to the stored session's service, so the
  app's always says which.
  `rm`, `mv`, `rename`, `cp`, `share` and `unshare` take names as they are
  (`Docs` is not `DOCS`; the app names what it acts on by ID or by the path
  a listing gave). `faces off` answered no ends with exit 130, a panic
  with 101, and `rm -r` without a terminal needs `--yes` (the app's
  `faces off` and `rm -r` always say `-y`).
- **2.4.0**: a folder's `rm -r` that fails partway says what went to the
  trash before (`trashed`) and ends `partial_failure` (exit 6): the app
  says what went, which is in Papelera (a move in parts stops on it rather
  than retry). `command` names the subcommand (`labels rename`, `faces
  off`; the app compares none). An error with context added (replacing a
  file's old version, a `--delete`) keeps its kind, so a dropped
  connection is a network error (exit 7), which the app retries. And the
  fix that matters most: a redirect no longer sends the URL it came from
  as `Referer`, the session's `validationkey` in it, nor goes to plain
  HTTP. Also listings that page right with servers giving shorter pages,
  `trash empty` checking what is left after a request that failed, `mkdir`
  never making a folder twice on a retry, and `--service movistar logout`
  leaving an O2 Cloud session alone (the app's logout says no
  `--service`, so it ends the session there is).
- **2.4.1 and 2.4.2**: a name ending in `.tmp` is refused before it's sent
  (`upload-dir` leaves it out with what's beyond the limits), a name
  starting with a dot (`COM-1011`) and Movistar Cloud's `MED-1048` (the
  size of an account's uploads limited for a while after a lot of
  uploading) say why, and so does an upload to Movistar Cloud that stalls
  for that reason. The app says each in Spanish, naming the account's
  service.
- **2.5.0**: typed IDs ([above](#version-and-output)). `unshare link:<id>`
  removes a link only, never a folder by its ID, so the app no longer
  refuses a file link's number that a shared folder also has. It still
  looks the link up in `shares` first, of the kind the window showed: a
  link to files already gone could take a folder's link with that number.
- **2.6.0**: the mobile-app login (`--oauth-client-id`, set up with the CLI;
  the session that renews itself) works for Movistar Cloud too, so a
  Movistar session can renew itself as O2's does. The CLI's own login window
  no longer aborts on macOS when it loses focus; the app logs in from its own
  window anyway. Nothing else the app reads changed.
- **2.7.0**: `cp -r` copies a folder with everything in it, on the server
  (the folders a level at a time, then the files, `-j` at a time), which
  «Copiar a…» uses for folders too. It also adds `download-dir --label` for
  labels; nothing else the app reads changed.
- **2.7.1**: a file of up to 4 GiB to the byte goes up whole (up to 4000 MiB
  before), and one that an older CLI put in parts stays in them
  ([o2cloud-cli#113](https://github.com/danielperez9430/o2cloud-cli/issues/113)).
  The app tells the same way which files go in parts
  ([above](#the-4-gb-limit-and-files-in-parts)). What the CLI sent to a folder
  in the last minutes counts as there though O2 doesn't list it yet, so a
  retry right after an upload doesn't leave a second copy.
- **2.8.0**: the same code as 2.7.1; its Linux downloads are named for what
  they are for, `linux-desktop` (the one the app uses) and `linux-headless`
  ([o2cloud-cli#115](https://github.com/danielperez9430/o2cloud-cli/issues/115)).
  Settings looks for this system's file by name (`cli::asset_name`), so Cúmulo
  up to 1.6.1 on Linux can't install it from there. If a newer CLI has no file
  under the name it knows, Settings now says so instead of «Estás al día».
- **2.9.0**: `upload-zip` sends a folder whose zip could pass 4 GiB in several
  zips, each made, uploaded and deleted before the next
  ([o2cloud-cli#118](https://github.com/danielperez9430/o2cloud-cli/issues/118)).
  The app makes its own zips ([why](#folders-as-zip)) and does the same, with the
  same names. When an upload needs more folders than the account can have, the
  CLI's message says the limit is on the whole account; so does the app's.
- **2.9.1**: `zbus` 5.19.1, for RUSTSEC-2026-0724. On Linux, another program on
  the same D-Bus could cut the CLI off from the keychain (the Secret Service).
  The app had the same `zbus` on Linux, for keeping to one copy of itself, and
  updates it too.

Before 2.0, in the order the app came to rely on them:

- **0.8–0.15:** the fix for accounts with negative `creationdate` values
  ([o2cloud-cli#8](https://github.com/danielperez9430/o2cloud-cli/pull/8)); 0.9.0's
  download, ID and SAPI fixes, native split uploads, `--skip-existing` and
  parallel `upload-dir`; 0.10's by-ID or by-path `download`/`rm` in 3 requests
  instead of listing the whole account; 0.11's linear `ls`; 0.12's file-list
  cache; 0.13's pre-1970 names and depth fixes and `fix-jpeg`; 0.14's
  `download-dir`; 0.15.4's security fix. On 106,606 files the first full `ls`
  took 12.1 s with 1.2.1 (24.6 s with 0.12) and later ones about 0.5 s and 2
  requests.
- **1.0** made the app rely on exit codes, JSON errors, `--on-conflict` and
  `--json-lines`. **1.1** added labels. **1.2** added `media`, labels' covers,
  locations and thumbnails, and lists a file as soon as it is uploaded.
  **1.2.1** stops re-uploading names with emoji (O2 drops characters outside
  Unicode's BMP) and lists the name O2 keeps. **1.2.2** makes overwriting a file
  uploaded moments earlier wait for O2 to validate it (`MED-1017`), with
  `waiting` events that the app counts as activity.
- **1.3** adds `upload-dir --update --delete` to mirror a folder. **1.4** adds
  `fix` (formerly `fix-jpeg`) and, when O2 rejects a file whose extension
  doesn't match what it is (`MED-1050`, `MED-1000`), says what it really is; the
  app shows that in Spanish, with the extension to use. **1.4.1** finds a file
  uploaded moments ago by its path, which the app's split-file downloads use.
  **1.4.2** makes `download-dir` find files and folders with emoji under their
  own name, which the app's folder download uses. **1.4.3** keeps names with
  invisible characters (U+0080–U+009F, from accents decoded twice), backslashes
  and tabs as they are there, so it doesn't download them again.
- **1.5.0** adds `thumbnails <id>... --json`, which gives the thumbnail and
  preview links for a batch of files (previews in folder views), and song tags
  (title, artist, album, track, genre) in `media music --json`; both were asked
  for in [o2cloud-cli#64](https://github.com/danielperez9430/o2cloud-cli/issues/64).
  **1.5.1** gives up a connection that moves nothing for 2 minutes and waits up
  to 10 for O2's answer to each part it sends, so the app no longer cuts an
  upload after 3 minutes without progress (which made a retry send a 4 GB part
  O2 had already taken a second time) and retries that stall; it resumes parts
  only if they have the file's date, and renews the session once when several
  commands find it expired at the same time.
- **1.6.0** resumes a file in parts that has a part there twice from the oldest
  copy and moves the others to the trash
  ([o2cloud-cli#69](https://github.com/danielperez9430/o2cloud-cli/issues/69)),
  which matters now that the queue resumes uploads on its own; the row says when
  it did. It also lists a folder O2 keeps with no name (made with a name of only
  emoji) instead of failing on the whole account, which the app shows as «(sin
  nombre)», and adds `--bwlimit`, which the app's speed limits use (0.4.1).
  **1.6.1** says a part there twice whose copies aren't all this file's is that,
  with the copies' IDs, instead of another version whose overwrite would replace
  every part; the app says it in Spanish and doesn't offer to overwrite.
  **1.6.2–1.6.4** warn, on `upload`, about names O2 changes (quotes around them,
  a final dot) and about a file that is in the folder more than once under its
  name, with the IDs, and refuse a name O2 would leave empty; `upload-dir` and
  `fix` handle both. The app ignores the warnings.
- **1.7.0** adds `trash` (list, restore, delete for good, empty; asked for in
  [o2cloud-cli#79](https://github.com/danielperez9430/o2cloud-cli/issues/79)),
  which the app's Papelera uses, and `limits` in `quota --json`. **1.7.1**
  deletes one by one what O2's «empty» leaves in the trash and lists what is
  still there (exit 6, `not_deleted`), which the app shows; its `upload-dir`
  refuses an upload that needs more folders than the account has room for, and
  the app's folder upload does the same check.
- **1.8.0** keeps `upload-zip`'s zip until it's uploaded (the app makes its
  own, [why](#folders-as-zip)). **1.8.1** waits, after a `502`/`504` or a dead
  connection once a whole file or part was sent, for it to show up in its folder
  (2 min plus 4 per GB, up to 20), with a `waiting` event
  (`reason: "unanswered"`): the app shows it on the row and doesn't take the wait
  for a stall, and if it didn't show up waits at least 10 minutes before trying
  again. **1.8.2** matches local names with
  O2's however their accents are encoded
  ([o2cloud-cli#84](https://github.com/danielperez9430/o2cloud-cli/issues/84)) in
  `upload`, `upload-dir` and its `--delete`, and cloud paths too, and no longer
  garbles a file renamed to a name with accents or «ñ» (`maÃ±ana`).
- **1.9.0** adds `added` to `ls` and `find --json` (when a file was added to the
  account, unchanged by a rename or move; the app shows it as «Añadido» and
  sorts by it) and has `upload-dir --update` list what it changed (the app
  already shows its own dry run and counts). **1.9.1** fixes a Windows stack
  overflow and a run that waited for the session lock.

The app's own requirements over time are in the comment on `MIN_VERSION` in
`src-tauri/src/cli.rs`.

## Session and keychain

The app does not store an O2 password (the login is a phone number and an SMS
code). The CLI does the login, or takes the session cookies from the app's own
login window, and keeps the session. Since CLI 2.0 the session's secrets (its keys and tokens) are kept in
the system's keychain: the macOS Keychain (the login keychain, under
`o2cloud-cli`), the Windows Credential Manager, or the Secret Service on Linux
(GNOME Keyring, KWallet). The rest stays in the CLI's `auth.json`
(`~/Library/Application Support/o2cli/` on macOS, `%APPDATA%\o2cli\` on
Windows, `~/.config/o2cli/` on Linux). The first run of a 2.x CLI moves a 1.x
session there by itself, so updating from 0.5.x needs no new login. The app
doesn't choose where the session goes; the CLI does.

- **No way back without logging in.** Once moved, a 0.5.x app (CLI 1.x) can't
  read the session and asks to log in again. Logging in there writes a 1.x
  session, which the next 2.x run moves to the keychain again.
- **macOS and the CLI's signature.** The Keychain lets a program read an item by
  its code signature. The official CLI is signed ad hoc (Apple Silicon) or not
  at all (Intel), so each new version would be another program and macOS would
  ask for your password after every update. Release builds sign the bundled CLI
  with the app's certificate under a fixed identifier (`es.dabi.o2cloud.cli`),
  so one «Permitir siempre» holds across app updates. A CLI from GitHub would
  keep its official signature and make macOS ask for each one, so on macOS
  Settings doesn't install CLIs: the CLI is updated with the app, which bundles
  every new one. (Checked on a Mac on 7 Dec 2026: two CLI versions signed with
  one identity and that identifier read the same keychain entry without asking,
  while the official one asked twice.)
- **`O2CLOUD_KEYCHAIN=0`** keeps the whole session in `auth.json`, and moves one
  already in the keychain back there on the next run. It is for where no
  keychain can be opened: a NAS or a server, jobs with no desktop (cron over
  SSH), or copying a session to another machine (log in with it set). The app
  never sets it, but passes it on to the CLI when it is in the environment the
  app starts from. Where there is no keychain at all (no Secret Service running,
  the static `-headless` builds) the CLI keeps everything in `auth.json` by itself.
- `o2cloud status` says where the session is (`stored` in `--json`).
- A web session ends after a while without use. The CLI reports it with exit
  code 4 (no login window); the app maps it to its own sign-in prompt.
- **A session the CLI can't read is no logout** (since CLI 2.3.2). `status`
  says "not logged in" only when there is no session; a damaged `auth.json`
  or a keychain that refuses is an error (`config`). The app shows it, in
  Spanish, once while it lasts (not again for each folder opened), and
  without its login window: the session known stays on screen (with none,
  the window waits signed out, its «Iniciar sesión» there). Before, it was
  taken for a logout. No command can run meanwhile, so a queued job that
  meets it isn't failed: it goes back to its place and the queue pauses
  (`Paused::SessionUnreadable`), Actividad saying why, until «Reanudar», a
  login or a logout (after which, with no session, the next job waits for a
  login). The pause isn't kept in `queue.json`: after a restart the first
  job finds out again.
- **A session that renews itself** (since 1.1). The CLI's other login, the
  mobile app's («Advanced: staying logged in without SMS» in its README, with an
  OAuth client the user supplies to the CLI; the app never ships, asks for or
  stores one), keeps a refresh token: `status --json` says
  `renews_silently: true` (and `login: "app"`), and once the session expires,
  `session: "expired"` until the next command, which renews it silently
  before running. The app no longer takes that for a logout: it runs the
  command as usual (no login dialog, no queue pause), and Ajustes says «Se
  renueva sola». Only if the renewal is refused does the command answer
  `session_expired` (exit 4); the CLI leaves the session as it was, so the
  app remembers that a run said so and from then on asks for a login, as for
  any ended session, until a login or a `status` that finds it active. A
  renewal that fails on the network is that error, not a logout. A login made
  with the app's window is always a web one.
- **Fewer `status` runs** (since 1.2, from PR #4). Before, every command was
  preceded by a `status`. Now a `status` that finds the session usable is
  trusted for 45 s, for that service only; it is forgotten on login, logout, a
  service switch and any command that says the session ended. Work for a
  service passes `--service`, so the CLI itself refuses a session of the
  other one: the queue and the library always did, and since 1.2 every change
  made from the window too (trash, rename, move, copy, new folder, links,
  Papelera, people, face recognition), for the service the window shows. The quota comes from
  that same `status` when the CLI gives it.
- **A web session kept alive while the app is open.** O2 ends a web session
  after a while with no requests: about 2 h in the CLI author's tests, but
  one ended in under 50 minutes with the app open and idle (10 Dec 2026),
  while one in constant use lasted over 14 h. A login with the app's window
  is always a web one, and with fewer `status` runs a window left open sent
  nothing, so the next thing done asked for an SMS code again. Now the app
  notes when each CLI run that talked to the service ends (any command, the
  queue's and the library's too; only one whose exit shows the service
  answered: not one that failed on the network, or was killed), and
  once a minute, if it knows a web session that is logged in and nothing has
  used it for 20 minutes (`keep_alive::KEEP_ALIVE_AFTER`), it sends the
  same `status` as ever, whose requests (the account's role, then its
  storage) are real use of the session; it renews nothing. Never during a
  login or a logout, for a session that renews itself, or with a CLI the
  app can't use; and one at a time. One that fails on the network says
  nothing and is sent again after a wait that doubles (2, 4, 8, 16, then 20
  minutes). One that finds the session
  ended tells the window (`session-ended`), which shows it ended (the
  sidebar, Ajustes) without the login dialog, and none is sent again until a
  login: the next thing done asks for
  a login, and a queued job meets the ended session as before. The time
  since is the wall clock's, so the first check after the Mac wakes counts
  the hours it slept, and finds out at once. Nothing can keep the session
  alive while the Mac sleeps or the app is closed.
- **Reads kept for 90 s** (since 1.2): `labels` (Momentos, Lugares, Personas)
  and `media <kind>` (Música, Documentos), in memory only and per service,
  since their signed links shouldn't reach the disk. Anything that changes the
  account clears them (deletes, moves, renames, copies, uploads, restores,
  people changes, new folders), as do «Recargar», login, logout and a service
  switch; a read still running when they are cleared isn't kept.

## The shared upload library

- Every upload records its SHA-256 in a hidden `/.o2cloud-gui/library/` folder
  inside the O2 account. Each device writes an immutable snapshot and merges the
  snapshots from the others. Each upload batch writes a small snapshot with just
  its own entries; after 8 of its own snapshots a device publishes a full one and
  removes the old deltas, which are moved to the O2 trash.
- An upload is added to the library and saved as soon as it ends, before it
  waits its turn to publish the snapshot (a sync or a reconcile can take minutes
  to release it); a folder or Fotos upload that is interrupted records what it
  had sent. A snapshot may also carry `photos_ids`, the IDs of files found in the
  root already there when a Fotos upload skipped them (or sent without a hash):
  they are still from Fotos for Cámara. 1.2.0 ignores that field.
- The app hides that folder, but the O2 web UI shows it and its snapshot files.
  Do not delete it there unless you are willing to lose the shared hashes; the
  app recreates the folder but not the old snapshots. The `-gui` suffix keeps the
  plain `.o2cloud` name free for the official app.
- Files uploaded before the library existed, or outside this app, are matched by
  original name and size (Photos items also by capture date), not by hash.
  Local photo and video files are hashed during the check before uploading when
  that is cheap (up to 512 MB, or larger if a same-size file already exists);
  other local files are hashed only with the opt-in setting.
- Hashing non-media files before upload is opt-in. It reads each selected file
  once, applies to individual files (folders keep the name and size check) and,
  when the selection has no media, uses the shared library instead of a
  whole-account scan.
- That check is skipped for individual files over 512 MB unless O2 or the shared
  library already has a file of the same size: reading a 20 GB video from a slow
  external disk before starting the upload took minutes per file and made the app
  look stuck. A unique size can't be a content duplicate, so those files are
  matched by name and size, and their SHA-256 is recorded after the upload.
- Matching against files that are not in the library yet uses a whole-account
  listing (`ls -a`): about 5.6 s the first time and 0.3 s after that with CLI
  0.12; the app caches it for 5 minutes.
- The duplicate check («Ya está en O2») applies to individual files; folder
  uploads use the target folder's name and size check. The dialog lists every
  duplicate and lets each file be skipped or uploaded separately.

## Cámara

Cámara is a view of the app, not a folder in O2: nothing is moved, and the O2
web UI still shows those files in the root. It holds what comes from a photo
sync: what the phone app syncs (files with no folder, which O2 lists in the
root) and what was uploaded from Fotos (known from the upload library). When the
root folder can't be listed with `ls / --folder-only`, it goes by file names
instead: a heuristic that may include downloaded photos and leave out unusual
camera file names. On a real account it classified 46,433 items (about 525 GB).

## Subir desde Fotos and PhotoKit

«Subir desde Fotos» (macOS only) uses PhotoKit through an Objective-C bridge
(`src-tauri/src/photos.m`). It needs permission to read the Photos library,
declared in `Info.plist` (`NSPhotoLibraryUsageDescription`) and, with the
hardened runtime, in `Entitlements.plist`.

- The permission is tied to the app's code signature. Release builds from 0.2.7
  share one (the project's self-signed certificate), so updates keep it; until
  0.2.6 they were signed ad hoc and each update lost it, and their hardened
  runtime lacked the Photos entitlement. An ad-hoc development build (`app.sh`)
  may still ask again after a rebuild.
- The view loads pages of 300 and asks for thumbnails for the visible rows.
  Lists use `PHFetchResult.count` for the total and PhotoKit predicates for the
  media type, favorites and date range, then only read the requested page with
  `objectAtIndex:`. A minimum size is not a PhotoKit predicate (it comes from
  `PHAssetResource`'s undocumented `fileSize`), so only when `min_size` is given
  is every matching asset scanned for its size to keep the total exact; the
  app's view always asks with `min_size` 0.
- An iCloud download can be cancelled, and the app checks that there is room for
  the original's size plus 128 MB before downloading it.
- **What is already in O2** is told by the upload library and, for what this app
  didn't send, by the rules in `same_photo.rs`. O2 lists a name, a size and a date
  (the local time, as if it were UTC), and no hash. The same size to the byte is
  the same file if its name is the same too, whatever its case, its extension or
  the ` (1)` O2 adds; or if it was taken at the same moment, give or take a time
  zone. A file of up to 64 MiB with only its size in common with up to four others
  is compared with them by content, downloading them. The picker marks the first
  two kinds; the third is found as the photo is about to go up.
- The iPhone's automatic copy uses the same rules over the whole account, and one
  more: an item with the name and moment of one in O2 and another size is an
  edited version of it, and isn't sent. See [IOS.md](../IOS.md) (in Spanish).

What a manual run showed on 25 Oct 2026, with three videos of 4.4–7.2 GB on an
«Optimize Mac Storage» library:

- AppleScript `export … with using originals` returns without error but writes
  nothing when the original is only in iCloud.
- With a VPN on, every iCloud download failed, in Photos itself too, while
  playback still streamed. PhotoKit reports this as `PHPhotosErrorDomain` 3169
  (network error).
- `cloudphotod` downloads the whole original to
  `~/Library/Caches/CloudKit/com.apple.cloudphotod/…/MMCS/` before handing over
  any data, so each video needs about its size in free disk on top of the
  upload's part file. Large libraries need one asset at a time and a free-space
  check.
- The asset's original size is in the Photos database
  (`ZADDITIONALASSETATTRIBUTES.ZORIGINALFILESIZE`); PhotoKit only exposes it
  through `PHAssetResource`'s undocumented `fileSize` key.

## The viewer

Space, a double click or Enter on a photo, a video or a PDF opens it
(`showViewerFile` in `main.ts`).

- **Photos and the first page of a PDF** come from the CLI's `thumbnails`
  (`preview`), signed links straight from the service into an `<img>`.
- **A video** streams from its signed link (`media videos`: `video_links`).
  That read lists the whole account, so it is kept 90 s (`read_kept`) and the
  length of each video (`video_durations`, for the grid's badges) is taken from
  the same one; a link that stopped opening asks again (`fresh`).
- **A whole PDF** (`viewer_pdf` in `viewer.rs`): once the viewer has stayed 0.4 s
  on it, the backend has the CLI download it to `<cache>/viewer/`, reads it,
  deletes the file and gives the page its bytes (a raw IPC response, not
  JSON). The page makes a `Blob` and puts its URL in an `<iframe>`; the
  CSP's `frame-src blob:` lets that frame show a document the page itself
  made, and nothing from the network. The last two PDFs read are kept while the
  viewer is open (← → back and forth doesn't download again) and released when
  it closes. The first page stays on show until the PDF is there; if the PDF
  can't be read, it stays, and the note says why. The `.pdf` name isn't
  trusted: what doesn't start with `%PDF-` is refused.
- **Lengths of videos** are asked for with `media videos` only when the grid
  has a video the page hasn't been told of; they are kept in memory and in
  `video-durations.json` (per account: service and phone), so Cámara shows its
  badges at once from the second time, also after a restart. Logging out,
  another account or «Vaciar caché» forget them. A clip of less than a second
  says «0:01», not «0:00» (`formatClipTime`).

## The folder limit

O2 allows about **10,000 folders per account** besides the root. Past that,
creating one fails with `FOL-1035` («Maximum folder count reached for user»),
so folder uploads stop creating their subfolders; the app explains the error in
Spanish. Folders in the trash still count until the trash is emptied: on
2026-12-01 an account refused new folders at 9,884, and moving 957 empty folders
to the trash freed none. O2 deletes what is in the trash for good after 60 days
on this account (`quota --json` gives it).

The limit is on all the account has: uploading fewer folders at a time doesn't
help. Deep trees (backups, app data, photo catalogue previews) use it up fast:
zip them before uploading («Carpeta como .zip…»). The app checks a folder upload
against the limit before it starts, and doesn't create empty subfolders by
default ([features](features.md#uploading)).

## Folders as .zip

«Carpeta como .zip…» makes the zip in the app (`src-tauri/src/zipper.rs`) and
uploads it with the CLI's `upload`, instead of running its `upload-zip`, because
that command:

- leaves empty folders out;
- says nothing in JSON while it zips but one event before and one after, so a
  long zip would have no progress (77 GB took it 1 h 40 min);
- compresses at a slower level, and gives a zip made again another date, where
  the app's comes out byte for byte the same and an upload cut halfway carries on
  even if the zip is gone.

**A large folder goes in several zips.** One zip of up to 4 GiB is `Fotos.zip`.
If it could take more, the folder goes as `Fotos.001.zip`, `Fotos.002.zip`… of
under 4 GiB, in the folder's order, as the CLI's `upload-zip` does since 2.9.0:

- Each is made, uploaded and deleted before the next, so the disk needs room for
  one, not for the whole folder. A file over 4 GiB has a zip of its own, as large
  as the file, which goes up in parts.
- Each opens by itself with the files it has. To restore the folder, unzip them
  all into the same place.
- What a zip will take isn't known before making it, so its files count
  uncompressed, plus an eighth for those deflate could make larger. A folder of
  text that would have fitted in one zip can go in two.
- If one fails, the job stops there and its zip is kept; «Reintentar» (or the
  queue, after a login or a restart) goes on from it. Those already up are
  written down in `volumes.json`, next to the zip, by name, target folder, size
  and what they were made of, and aren't made again unless their files changed
  or the folder in O2 no longer has them.
- One that O2 has in another version doesn't stop the rest: it is asked about at
  the end, once for all the folder's zips.
- If the folder changes after an upload that ended, uploading it again can give
  another number of zips: the ones left over from before stay in O2, to be
  deleted by hand.
- An upload begun as a single zip over 4 GiB (Cúmulo up to 1.6) carries on as it
  was: its parts are in O2.
- A folder Cúmulo up to 1.6 sent whole as a single zip over 4 GiB goes up again,
  in several, if it is sent again: the old zip stays in O2.

## Known limitations

- **Movistar Cloud is experimental**: tried by the CLI's author with a real
  account, not yet with Cúmulo. Its limits (4 GB per file, about 10,000
  folders) are assumed to be O2 Cloud's, being the same platform; some rarer
  messages of the CLI may still say O2 Cloud. See
  [O2 Cloud and Movistar Cloud](#o2-cloud-and-movistar-cloud).
- O2's 4 GB per-file limit is enforced by the server. Files in parts are a
  workaround, not a bypass, and the parts are visible in O2's web UI and apps.
- O2's internal API is unofficial and can change without notice.
- About 10,000 folders per account, trash included
  ([the folder limit](#the-folder-limit)).
- Changes made outside the app (phone, web) show up after the reload button, or
  after 5 minutes.
- A stale saved listing (older than 5 minutes, or made stale by an upload, a
  move, a copy or a rename) is shown at once and asked for again in the
  background once it has stayed on show for 1.5 s (`src/saved-listing.ts`).
  Two large listing responses in quick succession can lose the second one in
  WKWebView, hence the wait, and a folder left before it is never asked for.
  Only the view on show is refreshed, and one that failed isn't asked for again
  on its own for a minute: it keeps the rows it had, with the «Mostrando el
  último listado guardado» notice and the reason. «Recargar» always asks.
- O2 is eventually consistent on writes: new files can take ~10–60 s to appear
  in a listing.
- Overwriting a file uploaded moments earlier can take up to 2 minutes per
  replacement step while O2 validates the recent copy (`MED-1017`); the CLI
  waits for it instead of failing. If O2 takes longer, the CLI reports the
  error.
- O2 checks what is in a file, not only its name: an empty or damaged file, a
  text file named `.gif` (FrontPage's `_vti_cnf` metadata) or any `.tmp` file is
  rejected (`MED-1050`, `MED-1000`) and retrying doesn't help. The row says so
  in Spanish; folder uploads leave `.tmp` files and `_vti_cnf` folders out up
  front. A file whose extension doesn't match what it is (an iPhone HEIC photo
  renamed `.jpg`) is rejected the same way; the row says what the file is and
  which extension to give it, and the app renames nothing on disk unless asked
  («Reparar…»).
- Lugares opens on the map, which loads OpenStreetMap tiles: OpenStreetMap sees
  which areas are viewed, never the photos. «Lista» shows the same places
  without it, and the app remembers that choice.
- Música: O2 keeps no album-artist tag, so albums are told apart by album and
  artist, and a compilation is guessed (several artists, no repeated track
  number in one folder). A two-disc compilation in one folder splits by artist,
  and one album with a single «feat.» track shows as «Varios artistas».
- Downloading a folder again downloads the parts of files the app once uploaded
  in `.o2part` parts again: after each run they are joined and removed, so the
  CLI doesn't find them. Everything else already there is skipped.
- «Enlaces compartidos» lists folder links only.
- The viewer reads a PDF whole with the web view's own PDF reader, not one of
  the app's: macOS's WKWebView (PDFKit) and Windows's WebView2 (Edge) have one;
  Linux's WebKitGTK doesn't (`navigator.pdfViewerEnabled` is false), so there
  the viewer keeps the first page and tells the user to download it. A PDF over
  64 MB is left to «Descargar». The reader is the system's: its toolbar, search
  and zoom are what that system gives, and with the focus inside it ← → and Esc
  go to the reader, not to the viewer (Cerrar still closes it).
  See [the viewer](#the-viewer).
- Syncing the upload library between two physical computers hasn't been tested
  end to end yet.
- **Unsigned builds.** The macOS build is not notarised: release builds use the
  project's self-signed certificate and local `app.sh` builds are signed ad hoc;
  either way Gatekeeper warns on other Macs (notarisation would need an Apple
  Developer ID). The Windows installers are not code-signed, so SmartScreen may
  warn; to avoid the installers, build from source. Linux packages are unsigned.
- **Platforms.** macOS on Apple Silicon is the main tested target. Windows
  x86_64 builds, its unit tests pass and the main flows were tested against a
  real O2 account; very large transfers in parts, cancelling and resuming them,
  and session expiry still need a Windows run. Linux x86_64 builds and runs
  under WSL2, but uploads and downloads, the CLI's login window and the native
  packages still need a Linux run ([tested.md](tested.md)). The CLI publishes
  macOS, Linux x86_64 and Windows x86_64 binaries, plus static Linux x86_64 and
  ARM64 `-headless` builds without the login window or the keychain (for a NAS or a
  server); the app doesn't ship Linux ARM64.
- Under WSLg the CLI's login window fails; use a native Linux desktop, or copy a
  session made elsewhere with `O2CLOUD_KEYCHAIN=0`, so that its `auth.json`
  holds all of it ([`LINUX.md`](../LINUX.md)).
- The session lives in the system's keychain since CLI 2.0: going back to a 0.5.x
  app means logging in again, and on macOS the CLI is updated only with the app
  ([Session and keychain](#session-and-keychain)).
- On Windows, upload progress comes from the CLI's `--json-lines` events, the
  same as on macOS; the old per-process I/O counters are gone.
- Windows rejects some names that O2 accepts (`<>:"/\|?*`, `CON`, `PRN`,
  trailing dots or spaces, very long names). Downloads replace those characters,
  and the saved file may have a slightly different name than the one shown in
  O2. Temporary part files use names the app controls, so a remote part name
  can't escape the download folder ([`WINDOWS.md`](../WINDOWS.md)).
