**Cúmulo** is a native desktop client for **O2 Cloud** and, experimentally,
**Movistar Cloud** (Telefónica España), built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## 1.2.0

Most of what's new comes from
[PR #4](https://github.com/dcarnicer/o2cloud-app/pull/4) by
[Daniel Pérez Fernández](https://github.com/danielperez9430), the CLI's
author. It was built on 0.5.6 and couldn't be merged into Cúmulo, so its
features were redone on Cúmulo's code and design, with his credit on each
commit.

- **Inicio and Recientes.** The app opens on Inicio: the space used, folders
  against O2's limit of 10,000, the trash, the latest files and what takes up
  space. Recientes lists what was added last across the account, with
  «Mostrar en su carpeta».
- **People you can edit in O2.** Rename a person, «Es la misma persona
  que…», «Es otra persona…», «No es esta persona» and «Usar como foto
  principal».
- **Lugares on a map**, with nearby places grouped, a cover and the number of
  photos, a card with «Ver fotos» and «Ver como pase», and «Ver todos».
- **Links to files**, not only folders, in Enlaces compartidos, with multiple
  selection.
- **Videos in the viewer**, streamed from O2 without saving anything to disk.
- **Papelera** says what it is doing, what failed and why, and warns about
  what is in its last days; files go to the trash in batches of 200.
- **List or Icons** in any folder; Cámara by years, months or days.
- **Ajustes:** Automatic, Light or Dark theme; the cache, with «Vaciar
  caché»; listen to the slideshow music; speed limits as plain numbers.
- **Faster:** a checked session is trusted for 45 s, and Momentos, Lugares,
  Personas and Documentos are kept for 90 s, per service; the filter waits
  until you stop typing.
- Notices show their time left and «Ver detalles», empty columns are hidden,
  empty views say what to do, and logging out leaves nothing of the account
  behind.
- **CLI 2.6.0**, bundled and required. Since 2.5.0, everything the app names
  by its ID says what it is (`file:<id>`, `folder:<id>`, `link:<id>`;
  [o2cloud-cli#108](https://github.com/danielperez9430/o2cloud-cli/issues/108)).
  Up to CLI 2.4 a number was looked up as a folder before a file, so
  deleting, moving, renaming, copying, sharing or downloading a file whose ID
  was also a folder's acted on the folder (this already happened in 1.1).
  Also with 2.5.0: a folder that only partly goes to the trash says what it
  took; a session the CLI can't read (a locked keychain, a damaged session
  file) is shown as such, without the login window, and the queue pauses
  with that reason instead of failing every job; `.tmp` files, names that
  start with a dot and Movistar Cloud's upload limit (`MED-1048`) are
  explained in Spanish; and the CLI no longer sends its `validationkey` to a
  redirect. With 2.6.0, the CLI's app login (set up with the CLI) works for
  Movistar Cloud too, so such a session renews itself there as well.
- **The session stays open while Cúmulo is.** O2 ends a session made with
  the app's login window after a while unused (in under an hour, in our
  tests), and the next thing done asked for the SMS code again. Now, while the
  app is open and nothing has used the session for 20 minutes, the app checks
  it with O2, which keeps it alive: left alone for an hour and a half, it
  still listed without a login. It can't while the Mac sleeps or the app is
  closed. The login dialog no longer says a session lasts 24 hours.
- **Fixes.** «Mostrar en su carpeta» could open a folder with an old saved
  listing that lacked the file (a folder made with «Nueva carpeta» was kept
  twice, and one copy never refreshed): the folder is listed again and the
  file selected. «Mover a…» and «Copiar a…» open in the folder you are in,
  show folders by their current name and never offer the folder being moved.
  Native confirmations say in Spanish what they do instead of «OK» and
  «Cancel». The viewer's title no longer sits under the window buttons of
  macOS 26 and later. Counts agree with their number («1 elemento borrado»).

Coming from 1.1.0? That's all. Coming from 1.0.x? 1.1.0 below applies too.
Coming from 0.5.x? Everything below, from 1.0.0, applies too.

## 1.1.0

- **Movistar Cloud, experimental.** With CLI 2.3.0, Cúmulo can sign in to
  Movistar Cloud too, Telefónica's same platform with its own accounts and
  servers: the login dialog asks «O2 Cloud» or «Movistar Cloud
  (experimental)», opens that service's login page and remembers the choice.
  Logged in to Movistar Cloud, everything that names the service says so. Each
  service keeps its own upload library and pinned folders, and a queued
  transfer only goes to the account it was added with: with a session of the
  other service it waits in Actividad, never fails nor is forgotten, and goes
  on by itself when you log in to its service again. The CLI's author has
  tried Movistar Cloud with a real account; with Cúmulo it hasn't been tried
  yet, so tell us how it goes in
  [o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99) or
  in [this repository's issues](https://github.com/dcarnicer/o2cloud-app/issues).
- **Face recognition in Ajustes.** Ajustes › Personas turns O2's face
  recognition on or off. Turning it off asks first: O2 then deletes the people
  it found and the names you gave them, and that can't be undone. When it is
  off, Personas says so, with a button to turn it on.
- **Sessions that renew themselves.** A session of the CLI's app login (set up
  with the CLI; Cúmulo doesn't ship or ask for any OAuth client) renews itself
  with the next command once it expires: the app no longer pauses the queue or
  asks you to log in for it, and Ajustes says «Se renueva sola». Only if the
  renewal fails does it ask for a login.
- **CLI 2.3.0**, bundled and required (it brings Movistar Cloud and `faces`).

Coming from 1.0.0? 1.0.1 below applies too. Coming from 0.5.x? Everything
below, from 1.0.0, applies too.

## 1.0.1

- **Cúmulo is a client for O2 Cloud only.** 1.0.0 called itself a client
  «for O2 Cloud and Movistar Cloud», but it could never sign in to Movistar
  Cloud: that is a separate Telefónica service, with its own accounts and
  servers, and the CLI only connects to O2 Cloud. The app, its installers and
  the docs now say so. Nothing else changes.

Coming from 0.5.x? Everything below, from 1.0.0, applies too.

## New name: O2 Cloud is now Cúmulo

Up to 0.5.6 this app was called **O2 Cloud**. «O2» is a Telefónica trademark,
and an unofficial app shouldn't use it as its name and logo, so from this
version it is **Cúmulo**, with a new icon. It is the same app: **your
settings, transfer queue, upload library and session are kept**, and so are
the Photos permission on macOS and the bundled `o2cloud` CLI. Updating from
the app («Actualizar y reiniciar») takes care of the rest; so does installing
this version over the old one:

- **macOS:** the update is installed where «O2 Cloud» was, and the first time
  it starts the app renames itself to «Cúmulo» in Applications and opens
  again. If it can't (for example, another user's Applications folder), it
  keeps working under the old name and Settings says so: rename it in Finder
  with the app closed. If you drag the new `.dmg` into Applications and keep
  the old app, Cúmulo asks you to move «O2 Cloud» to the Trash: two copies
  would share the same queue.
- **Windows:** the installer removes «O2 Cloud» (without touching its data)
  and installs «Cúmulo» with its Start menu shortcut, and a desktop one if you
  had one. **Pin it to the taskbar again**: the old pin goes with the old app.
  `.msi` installs are upgraded in place.
- **Linux:** the `.deb` package is now `cumulo` and replaces `o2-cloud`; the
  launcher shows «Cúmulo» (pin it again if it was in the dock). The AppImage
  is updated in place and keeps its file name.

Search for «Cúmulo», not «O2», in Spotlight, the Start menu or your
launcher. Downloads are now named `Cumulo_<version>_…`.

## What's new in 1.0

**A new window.** Cúmulo looks and works like a Mac app now («Finder de hoy»):
system font, line icons instead of emoji, a list edge to edge with more rows
in view, and light and dark themes measured for contrast.

- **A sidebar by task:** Archivos («O2 Cloud» and the folders you pin with
  right-click › «Añadir a la barra lateral»), Fotos (Cámara, Momentos,
  Lugares, Personas), Biblioteca (Música, Documentos), Enlaces compartidos and
  Papelera, always in view; its footer shows what is going on and the space
  used. Papelera and Enlaces are views now, not dialogs.
- **Actividad**, a panel on the right that replaces the transfers popover
  (⌥⌘L): what needs you first, with the whole message and one action
  («Elegir…», «Reparar…», «Reintentar»), then what is running with real
  progress, the queue and what finished. Pause and an expired session are
  said once, at the top.
- **Photos as photos:** Cámara, a moment, a place or a person open as a grid
  by month with a year rail and a size slider (Lista/Galería to switch);
  Personas shows faces. It stays smooth on accounts with tens of thousands of
  photos.
- **Música by its tags:** title, artist, album and length, albums with their
  covers, and the player across the window. Documentos shows where each file
  is.
- **One toolbar** on macOS, in the title bar: back and forward, the path,
  «Subir», reload, search that says where it looks (and offers the whole
  account), and Actividad. The selection's actions are in a bar at the bottom.
  A Spanish menu bar (full screen with ⌃⌘F, zoom, Ajustes with ⌘,). In narrow
  or zoomed windows the sidebar becomes a drawer and dates give way to names.
- **Everything by keyboard:** rename, move, copy and share from the selection
  bar or the row's menu (Shift+F10), arrows in lists and grids, F6 between
  sidebar, content and Actividad. Screen readers get names, states and
  announcements of what finishes or needs attention.

**Moving big folders.** O2 won't move a folder with more than 1,000 items at
once. «Mover a…» now does it in parts on its own, as a job in Actividad that
carries on after a pause, a restart or a new login, and never overwrites a
file with the same name.

## Under the hood

- **CLI 2.x** (2.2.1 in 1.0.0, 2.3.0 in 1.1.0, 2.6.0 since 1.2.0). Bundled and required;
  CLI 1.x is no longer supported. The
  app reads the CLI's new JSON (schema 2), and retries and O2's refusals are
  told by O2's own status and error codes rather than by a message's text.
  On macOS the CLI is updated with the app (Settings no longer installs
  one); Windows and Linux keep the update in Settings.
- **The session moves to the system's keychain.** The first time this
  version runs, the CLI moves the session's secrets from its `auth.json` into
  the macOS Keychain, the Windows Credential Manager or the Secret Service on
  Linux (GNOME Keyring, KWallet); no new login is needed. After that,
  **0.5.x can't read the session**: going back to it means logging in again.
  On macOS the bundled CLI is signed with the app's certificate, so the
  keychain lets it in across updates: macOS may ask once for your password
  («Permitir siempre»), not after every update. To keep the session in
  `auth.json` instead (a NAS, a server, jobs with no desktop), set
  `O2CLOUD_KEYCHAIN=0`.
- **macOS 11 or later** (was 10.15).
- **Stopping transfers cleanly.** Pausing, removing a job or quitting asks
  the CLI to stop and only kills it after 3 seconds.
- **«Sincronizar carpeta…» respects the upload speed limit**, which it had
  been left without.
- **Fixes.** A session that expired, or a conflict that showed up, after a
  retry marked the job as failed instead of waiting for the login or asking;
  the Papelera failed to list when O2 didn't say its size; the Lugares map
  drew over dialogs; photos and videos edited in Fotos were uploaded as
  `FullSizeRender.jpeg` (or `.heic`, `.mov`), so a second edited one collided
  with the first as «another version»: they now take the original's name
  (`IMG_1234.jpeg`), as Fotos does when it exports them. Edited items already
  uploaded keep their old name; retry the conflicts in Actividad and they go up
  under the right one.
- **Linux:** the bundled CLI is now the official build, which runs on Ubuntu
  22.04 and later.

## Downloads

- **macOS** — universal `.dmg` for Apple Silicon and Intel (macOS 11 or later).
- **macOS (portable)** — `.app.tar.gz` archive with the same universal app.
- **Windows** — x64 `.msi` or NSIS `.exe` installer.
- **Linux** — x64 `.AppImage` or `.deb` package.

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 2.6.0 CLI is
included with every installer, so the app works without a separate CLI install.
On Windows and Linux the app also accepts a newer 2.x CLI from Settings or
`O2CLOUD_CLI`; on macOS, from `O2CLOUD_CLI`.

Verify the downloads against the attached `SHA256SUMS.txt`:

```sh
sha256sum -c SHA256SUMS.txt     # Linux
shasum -a 256 -c SHA256SUMS.txt # macOS
```

## These builds are not signed

macOS builds are **signed with the project's own self-signed certificate and
not notarized**; Windows and Linux builds are **not code-signed**. These are free, personal-project builds, so no paid
signing certificates are used. The operating system may warn the first time you
open them:

- **macOS:** right-click the app → **Open**, or allow it in **System Settings →
  Privacy & Security**.
- **Windows:** choose **More info → Run anyway** in the SmartScreen prompt.
- **Linux:** the packages are unsigned; check the SHA-256 of the downloaded file
  if you mirror them.

## Credits

The CLI, its O2 API implementation and the file-splitting logic come from
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), created by
[Daniel Pérez Fernández (@danielperez9430)](https://github.com/danielperez9430)
and released under the MIT license; most of 1.2.0's new features come from
his [PR #4](https://github.com/dcarnicer/o2cloud-app/pull/4). Cúmulo is an
independent GUI layer and is not affiliated with Telefónica, O2 or Movistar.
O2 Cloud and Movistar Cloud are trademarks of Telefónica.

See
[THIRD_PARTY_NOTICES.md](https://github.com/dcarnicer/o2cloud-app/blob/main/THIRD_PARTY_NOTICES.md)
for license details.
