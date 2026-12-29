**Cúmulo** is a native desktop client for **O2 Cloud** and, experimentally,
**Movistar Cloud** (Telefónica España), built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## 1.7.0

Large folders sent as `.zip` go up in several, each under 4 GiB, and a fix for
overwriting files inside an uploaded folder. With the new CLI 2.9.1.

- **Fixed: overwriting a file inside an uploaded folder.** When you uploaded a
  folder, O2 already had another version of a file in one of its subfolders and
  you chose «Sobrescribir», the file went to the folder above instead of its
  own. If that folder had a file of the same name, it was replaced and went to
  O2's trash. Now each file goes to its own subfolder. If this happened to you
  with 1.6.2, look for the replaced file in «Papelera». A question about such
  files left unanswered by 1.6.2 uploads nothing when it doesn't know the
  subfolder, and says so: upload the folder again to choose.
- **«Carpeta como .zip…» with a large folder.** Up to 1.6.2 it was one zip,
  which above 4 GiB went up in parts (`.001`, `.002`…) that only open once
  joined. Now it goes as `Fotos.001.zip`, `Fotos.002.zip`…, and each opens by
  itself, also if you download it from O2's website. To restore the folder,
  unzip them all into the same place. A folder that fits in 4 GiB is still one
  `Fotos.zip`.
- **Room on disk for one zip, not for the whole folder.** Each is made, uploaded
  and deleted before the next. Only a file over 4 GiB needs more: it has a zip
  of its own, which goes up in parts as before.
- **«Reintentar» goes on from the zip that failed**, as does the queue after a
  new login or a restart: the ones already in O2 aren't made or sent again. An
  upload that an earlier version began as a single large zip carries on as it
  was.
- **Actividad says «Comprimiendo»** with its progress and time left while a zip
  is being made. It said «Subiendo», and counted it as upload speed.
- **A zip with a file just under 4 GiB** that doesn't compress could fail while
  being made. Fixed.
- **O2's limit of about 10,000 folders:** the message now says it is on the
  whole account. It suggested uploading fewer folders at a time, which doesn't
  help.
- **Linux: security update** of `zbus` (RUSTSEC-2026-0724), in the CLI and in
  the app. Another program on the same D-Bus could cut the CLI off from the
  keychain.
- **CLI 2.9.1** is bundled and required.

Two things to know when sending a large folder again. If it has changed, the
number of zips can be another, and the ones left over from before stay in O2, for
you to delete. And one that an earlier version already sent as a single zip over
4 GiB goes up again, in several: the old zip stays there too.

Coming from 1.6.2? That's all. Coming from 1.6.1 or older? The sections below
apply too, down to your version.

## 1.6.2

A small release for the new CLI 2.8.0. Nothing changes in how the app works
with your files.

- **CLI 2.8.0** is bundled and required. It is the same code as 2.7.1; its
  author renamed the Linux downloads.
- **Linux: CLI updates from Settings work again.** Up to 1.6.1 the app looks
  for the old name, so it can't find 2.8.0 or later: Settings says you are up
  to date while naming a newer version. Updating the app is enough.
- **Settings says so when a newer CLI can't be installed from there** (it has
  no file for your system under the name the app knows), instead of «Estás al
  día».

Coming from 1.6.1? That's all. Coming from 1.6.0 or older? The sections below
apply too, down to your version.

## 1.6.1

Files of up to 4 GiB go up whole, with the new CLI 2.7.1.

- **Whole up to 4 GiB.** O2's limit is 4 GiB to the byte (4,294,967,296), but
  files went up in parts from 4000 MiB on. Now they go in parts only above the
  limit, so the 4 GiB pieces `split -b 4G` makes go up as they are. A file
  that an earlier version already put in parts stays so: it is found as
  uploaded, and an upload cut short goes on from its parts.
- **Fixes 1.6.0 with CLI 2.7.1 (Windows and Linux).** Settings already offered
  that CLI. With it, a file between 4000 MiB and 4 GiB went up well but ended
  in error («El CLI devolvió 0 partes y la app esperaba 2»), also on retry.
  The file is in your account: with this version, retrying says it was
  already there.
- **Your own `.001`, `.002`… volumes of 4 GiB** are shown as the files they
  are, not joined as if the CLI had split them, which could leave the `.000`
  out.
- **No second copy after a retry.** An upload repeated right after another is
  no longer sent again when O2 is slow to list it.
- **CLI 2.7.1** is bundled and required.

Coming from 1.6.0? That's all. Coming from 1.5.0 or older? The sections below
apply too, down to your version.

## 1.6.0

No more «Mostrar más»: lists scroll on, and «Subir desde Fotos» works with
the whole Photos library, not with the pages loaded so far.

- **Long lists scroll on.** A folder (or Música, Documentos, Papelera…) draws
  500 rows and the next ones as you near the end; the arrow keys and End go
  past them too. O2 already gave each listing whole, so the filter, the sort
  and ⌘A already went by all of it.
- **The whole library in «Subir desde Fotos».** The first 300 items show at
  once and the rest is read in the background in batches of 1,000, with its
  progress («leyendo Fotos: 12.000 de 52.017»), each batch checked against
  what is already in the account. The name filter, «Solo más de 4 GB»,
  «Ocultar los ya subidos», «Seleccionar pendientes» and «Todo» go by the
  whole library: pressed before it is all read, «Seleccionar pendientes» and
  «Todo» say «Seleccionando…» and select once it is. Rows appear as you
  scroll. If a batch fails, «Seguir leyendo» goes on from it.
- **Fotos remembers names and sizes.** Reading an item's name and size is
  the slow part (some 1-2 minutes for 50,000 items). They are now kept in the
  app's cache, by each item's modification date: the next time, only new or
  edited items are read. It is the Mac's library, not the account's, so
  logging in or out keeps it; «Vaciar caché» in Ajustes removes it. If
  reading this way fails, the window lists the library as before.
- **Big queues stay light.** With 1,000 jobs or more (a whole library
  selected), the queue is saved and shown to the window at most once a
  second, always as it is then; quitting still saves it at once. With 40,000
  jobs the saved queue takes some 11 MB, and every job that started or ended
  rewrote it. Smaller queues work as before.
- **CLI 2.7.0** remains bundled and required.

Coming from 1.5.0? That's all. Coming from 1.4.0 or older? The sections below
apply too, down to your version.

## 1.5.0

This release turns the retro player into real Winamp windows, replaces
Last.fm with ListenBrainz, shows each song's real quality and adds your own
playlists with M3U.

- **Vista Winamp.** The player's «Vista Winamp» button opens
  [Webamp](https://github.com/captbaritone/webamp)'s windows over the app
  (Winamp 2.9 rebuilt in HTML5, MIT): main window, 10-band equalizer and
  playlist, draggable, with classic `.wsz` skins (pick one and it is kept;
  «Skin original de Webamp» goes back) and double size. Cúmulo's player is
  still the one playing: Webamp's playlist is its list in the order it plays,
  with «A continuación» right after the song; previous, next, shuffle,
  repeat, volume and double-click go to it; ListenBrainz, preloading and
  restoring work as before. Editing the list from Webamp is refused with a
  notice, and eject opens your playlists. The equalizer, balance and spectrum
  work on the real sound: in this view songs go through Web Audio, served by
  the app itself with CORS headers (`cumulo-media://`, only for the service's
  own links, nothing kept on disk). The equalizer, balance and size are
  remembered. Closing Webamp goes back to the normal player without stopping
  the music. Milkdrop is not included (it would need `unsafe-eval`). It
  replaces the retro look that only recoloured the player bar.
- **ListenBrainz replaces Last.fm.** Ajustes › ListenBrainz takes your own
  user token («Obtener token en ListenBrainz» opens the page where it is),
  checks it and keeps it only in the system keychain. «Escuchando ahora» when
  a song starts and a listen once it passes half its length or 4 minutes;
  listens wait in an offline queue and go out when the network returns. No
  application key is needed. Last.fm is gone: since 1 December 2026 it
  requires a Pro subscription to create an API key, and 1.4.0 shipped
  without one, so «Conectar con Last.fm» never connected. The queue it may
  have left is deleted at startup.
- **The file's real quality.** The player shows the format, codec, bits,
  sampling rate and bitrate of the song playing, read from the file's own
  headers (MP3, FLAC, Ogg Vorbis/Opus, MP4/M4A, WAV, AAC), never guessed
  from the extension; what can't be read says so.
- **Your own playlists.** Create, open, rename, delete and reorder playlists,
  and add or remove songs from Canciones, albums, artists, genres, folders
  and the playlist itself («Añadir canciones…»). They are kept on this
  computer for each account and cleared when you log out; import and export
  M3U/M3U8 to take them elsewhere (entries that can't be matched are listed).
  A song already in a playlist isn't added twice.
- **CLI 2.7.0** remains bundled and required.

Coming from 1.4.0? That's all. Coming from 1.3.0 or older? The sections below
apply too, down to your version.

## 1.4.0

This release adds search filters, folder sizes, downloads that mirror O2,
whole PDFs in the viewer, a fuller music player, Música by artist and genre,
Last.fm scrobbling (which couldn't connect, and is replaced by ListenBrainz
in 1.5.0), the CLI's self-renewing app login, a faster Fotos list and a
tidier upload library, plus accessibility fixes and the VoiceOver pass.

- **Search with filters.** The whole-account search (`find`) now takes a name
  pattern (`*` and `?`), kind (folders, photos, videos, music, documents),
  minimum and maximum size, taken/created and added dates, and a folder to
  search under. A filter alone searches without text; typing still filters the
  folder on show.
- **Folder sizes in Inicio.** A new card lists what each top-level folder
  takes, with its files and subfolders, biggest first (`du`); pressing one
  opens it.
- **Downloads that update or mirror.** «Descargar» offers updating changed
  files (`download-dir --update`) and mirroring a folder into O2, moving local
  extras to `.o2cloud-trash` inside it (`--update --delete`). «Ver antes qué
  se descargaría» previews it with `--dry-run`. Moments, places, people and
  albums download whole with «Descargar todo…» (`download-dir --label`).
- **Copy folders** on O2's side with «Copiar a…» (`cp -r`), without
  downloading anything; into its own folder the copy is called «nombre
  (copia)».
- **Saved listings refresh on their own:** a listing older than 5 minutes (or
  made stale by an upload, move, copy or rename) is shown at once and asked
  for again in the background after 1.5 s. If it fails, the rows on show stay
  with a quiet notice and it retries later. «Recargar» still asks at once.
- **Whole PDFs in the viewer.** Photos and videos still open in the viewer;
  a PDF shows its first page and then the whole document with the system PDF
  reader (up to 64 MB; Linux keeps the first page and tells you to download).
  ← → between PDFs already read does not download them again, and nothing
  stays on disk after closing. Videos of a second or less show `0:01`, and
  Cámara remembers video lengths between launches.
- **A fuller music player.** Volume and mute, shuffle, repeat (off / list /
  this song), «A continuación» with menus and a panel (move up, down, remove,
  clear), preloading the next song in the last 30 seconds, restoring what was
  playing paused when the app opens again, and Space to play/pause whenever it
  does nothing else in the view.
- **Música by artist and genre.** New Artistas and Géneros tabs with cover
  cards, «Sin artista»/«Sin género» at the end, an artist header with albums,
  songs, total length and genres, and a sortable Género column in Canciones.
  Playing, queuing, searching (also by genre) and restoring work with these
  views.
- **Login de app del CLI.** The login dialog and Ajustes › Sesión can also
  sign in with the CLI's app login: the session renews itself for about 60
  days without SMS, using the OAuth client id and secret you supply. They go
  to the CLI in its environment, never in the command line, are redacted from
  logs and errors, and are cleared when you close the dialog or finish.
  Cúmulo does not include any credentials, and the default web login remains.
- **Last.fm (removed in 1.5.0).** This release added «Escuchando ahora»
  and scrobbles for Last.fm, but it shipped without the Last.fm API key they
  need, so «Conectar con Last.fm» couldn't connect; since 1 December 2026
  Last.fm requires a Pro subscription to create one. 1.5.0 replaces
  it with ListenBrainz, which needs no application key: you paste
  your own ListenBrainz user token in Ajustes and it is kept in the system
  keychain.
- **Fotos (macOS) opens faster.** The first «Fotos y vídeos» page counts the
  library with `PHFetchResult.count`, filters with `PHFetchOptions`
  predicates and only reads the requested page, instead of walking all 52,000
  items first. The summary and the page keep the same order and filters.
- **A tidier upload library.** When old snapshots are compacted, their files
  are now also deleted for good from O2's trash (in batches, only this
  device's snapshots with the exact `library-…json` name, never anything
  else). Forgetting the library does the same. A failed cleanup never breaks
  compaction; what remains is tried again next time.
- **Accessibility.** Fixed the 12 issues in the accessibility harness:
  header and list as single Tab stops with arrow keys, labelled dialogs and
  announced errors, «Mover a…» as a listbox, longer notices with pause and F6,
  and ≥ 3:1 contrast in segmented controls and progress tracks. The manual
  VoiceOver pass was done on macOS, including fixing grid cells announcing
  «vacío» when navigating tables; the cell text is now read with name, type,
  duration and date.
- **CLI 2.7.0** remains bundled and required. Nothing the app reads changed
  in it, and `cp -r` is now used for copying folders.

Coming from 1.3.0? That's all. Coming from 1.2.0 or older? The sections below
apply too, down to your version.

## 1.3.0

This release comes from a review of the whole app. Its fixes were tried in
the real app on macOS and Windows before publishing.

- **«Subir» offers everything wherever it shows.** In Inicio, Recientes,
  Música, Documentos and Cámara it offered only files; now it offers a
  folder, a folder as `.zip`, «Sincronizar carpeta…» and Fotos too, all to
  the root, as files already went. The list's background menu offers the
  same.
- **One Cúmulo at a time.** Opening the app again brings the open window to
  the front instead of starting a second copy that shared its queue.
- **The login window opens over the app's window**, on its screen and in
  front. With the app on a second display, it could open where it couldn't
  be seen.
- **Fotos (macOS).** A Live Photo goes up with its video, and a RAW+JPEG
  pair with both files. Each item goes up with its capture date (UTC) in its
  name, `IMG_1234_2026-12-01_101530.heic`: cameras repeat their numbers, and
  a different photo no longer finds its name taken. What was uploaded before
  keeps its name. A removed or paused Fotos job leaves no exported copy
  behind.
- **Two accounts of the same service are told apart** by their phone
  number: a queued job waits for its own account, and each account has its
  own upload library, so a file is never taken for «already there» because
  the other account had it.
- **Moving folders.** When O2 refuses a move with `FOL-1010` (it believes
  the destination is inside the folder, though it isn't), the app says so
  in Spanish, names each item that failed and tells how many were moved.
- **The queue is safer.** It is saved only once the disk has it, on its own
  thread, and the app says so if it can't be saved; a queue that can't be
  read is no longer taken for an empty one. A failed job is never forgotten
  by itself, «Limpiar terminadas» clears only what went well, and
  «Reintentar las fallidas» retries only the failed ones it counts.
- **Stopping cleanly on Windows too.** Pausing, removing a job or quitting
  asks the CLI to stop (Ctrl+C, as on macOS and Linux) and only kills it
  after 3 seconds; if Cúmulo itself is killed, its CLIs end with it.
- **Folders.** A folder upload checks its destination by ID, so one moved to
  the trash meanwhile isn't made again; it is refused for O2's limit of
  10,000 folders only when it clearly won't fit (the trash counts); and a
  failed listing never leads to a twin folder.
- **Names with emojis.** O2 drops emojis from names, so such a file was
  uploaded again on each sync and its parts weren't found to resume; names
  are now compared as O2 keeps them.
- **Files in parts.** Renaming one renames its parts and its manifest too;
  a downloaded one is checked against its manifest before the manifest is
  removed; and its parts are found whatever way the name's accents are
  written.
- **Safer with what comes from O2.** A part manifest can only name its own
  file's parts, a download into a chosen folder stays in it whatever the
  name O2 gives, and a name starting with a dash is never taken for an
  option. On Windows and Linux, the CLI that Settings installs is chosen and
  checked by the app itself: this platform's archive from the CLI's own
  releases, only if it matches their `SHA256SUMS`. At start the app runs
  only its own CLI, not every `o2cloud` on the `PATH`.
- **«Sincronizar carpeta…»:** a deletion plan you approved expires after 3
  days, and is shown again against what there is then.
- **Cámara** dates a photo by local time (one taken on 31 December at night
  no longer lands in the next year) and lists HEVC videos.
- **Fixes.** A download already whole in its folder counts as done instead
  of failing with «ya existe»; the player stops once every song has failed,
  keeps its queue when a file can't be played, and media keys have the same
  guard as play; the slideshow and the player ask for a login when the
  session has ended; Inicio says when the space couldn't be read; a big
  selection in the Papelera is restored or deleted in runs of 200; a folder
  upload or its `.zip` says how many symbolic links it passed over;
  «Actualizar y reiniciar» starts a single update; Space no longer steals
  the focused button's press; and a dozen smaller ones.
- **CLI 2.7.0**, bundled and required. It adds `cp -r`, copying a folder
  with everything in it on the server; the app doesn't use it yet. Nothing
  the app reads changed. GitHub Actions are pinned to commits, and the Rust
  dependencies with advisories were updated.

Coming from 1.2.0? That's all. Coming from 1.1.0 or older? The sections below
apply too, down to your version.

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

- **CLI 2.x** (2.2.1 in 1.0.0, 2.3.0 in 1.1.0, 2.6.0 in 1.2.0, 2.7.0 in 1.3.0, 2.7.1 in 1.6.1, 2.8.0 in 1.6.2, 2.9.1 since 1.7.0). Bundled and required;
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

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 2.9.1 CLI is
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
