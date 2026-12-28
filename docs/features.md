# Features in detail

What Cúmulo 1.1 does, area by area. The short version is in the
[README](../README.md); how it works underneath (the CLI, files in parts, the
queue, the session) is in [how-it-works.md](how-it-works.md).

The interface is in Spanish; labels are quoted as they appear in it
(«Mover a…»).

Much of what came in 1.2 (Inicio, Recientes, Iconos, people edited in O2,
the places map, links to files, videos in the viewer, Papelera's progress,
the theme, the cache, faster commands) comes from
[pull request #4](https://github.com/dcarnicer/o2cloud-app/pull/4) by Daniel
Pérez (danielperez9430), the CLI's author, rebuilt on Cúmulo's code and
design; each of those commits credits him.

- [The window](#the-window)
- [Signing in](#signing-in)
- [Files and folders](#files-and-folders)
- [Uploading](#uploading)
- [Actividad and the transfer queue](#actividad-and-the-transfer-queue)
- [Photos](#photos)
- [Music and documents](#music-and-documents)
- [The shared upload library](#the-shared-upload-library)
- [Settings](#settings)
- [Updates](#updates)
- [Keyboard and accessibility](#keyboard-and-accessibility)

## The window

- A native Tauri app; no Docker, no browser. Since 1.0 it looks and works like
  a Mac app («Finder de hoy»): the system font, line icons instead of emoji, a
  list edge to edge with more rows in view, and light and dark themes whose
  colours were measured for contrast (the table is in
  [`design/prototipo/README.md`](../design/prototipo/README.md)).
- **A sidebar by task**, always in view: Inicio and Recientes, Archivos («O2 Cloud», the account's
  root, and the folders pinned with right-click › «Añadir a la barra
  lateral»), Fotos (Cámara, Momentos, Lugares, Personas), Biblioteca (Música,
  Documentos), Enlaces compartidos and Papelera. Its footer shows what is going
  on (transfers running, what needs you) and the space used.
- **One toolbar**, on macOS also the title bar: back and forward, the path,
  «Subir», reload, the search box (which says where it looks, and offers the
  whole account) and the Actividad button. The selection's actions are in a
  status bar at the bottom.
- **On macOS, a Spanish menu bar**: full screen with ⌃⌘F, zoom with ⌘+ ⌘− ⌘0,
  Ajustes with ⌘,. Windows and Linux keep their own title bar and no menu bar.
- **Narrow or zoomed windows:** the sidebar becomes a drawer opened from the
  toolbar, and the date columns give way to the names.
- Columns sortable by name, size, date or «Añadido», when each file was added
  to the account (CLI 1.9's `added`, which a rename or move doesn't change).
- **Long lists scroll on (1.6):** O2 gives a folder's listing whole, and the
  filter, the sort and ⌘A go by all of it; the list draws 500 rows at a time
  and the next ones as it nears its end (the «Mostrar más» button is gone).
  The arrow keys and End go past the rows drawn too. Grids draw only what is
  in view.
- Multiple selection with click, ⌘/Ctrl-click, ⇧-click and ⌘A/Ctrl+A, to
  download, move or send to the O2 trash at once; a context menu on every row;
  keyboard shortcuts, listed in Settings with the right symbols on each
  platform (⌘ on macOS, Ctrl on Windows and Linux).
- **Listings are cached for 5 minutes** while browsing: with CLI 1.2.1 the
  first full `ls` of an account with 106,000 files took 12.1 s (CLI 0.12 took
  24.6 s on the same account) and later ones about 0.5 s and 2 requests.
  Startup asks the CLI for a fresh listing, which its own cache makes fast, so
  the window never waits on a stale saved copy. The last few listings are
  still saved on disk, for navigation and to keep the root visible after a
  transfer; uploads mark that cache stale instead of deleting it, and a
  folder shown from its saved copy is listed again on its own a moment later.
- Changes made elsewhere (the phone, the web) show up after the reload button,
  or after 5 minutes.
- **The filter waits until you stop typing** (150 ms); emptying it shows
  everything at once, Enter still searches the whole account and Esc clears it.
- **Columns no row uses are hidden**, with their header (Cámara's years have no
  dates, for instance). The name, the checkbox, «#» and the actions always stay.
- **Notices** show the time they have left with a thin line, which stops while
  the pointer or the focus is on them. A long error shows its first line and
  «Ver detalles». At most four show at once: the oldest that needs nothing
  closes first, and one that asks for an answer is never pushed out. The same
  notice again restarts the one shown instead of stacking a copy.
- **Empty views say what can be done:** «Quitar el filtro» when a filter
  leaves nothing, «Subir archivos…» where uploads land, «Subir desde Fotos…» in
  an empty Cámara on a Mac.

## Signing in

- Log in and out through O2's own login window: phone number and SMS code. The
  CLI validates the session and keeps it, its secrets in the system's keychain
  ([Session and keychain](how-it-works.md#session-and-keychain)).
- **O2 Cloud or Movistar Cloud (experimental).** Since 1.1 the login dialog
  asks which: «O2 Cloud» (the default) or «Movistar Cloud (experimental)»,
  whose login page opens instead, and remembers the choice. Once logged in,
  everything that names the service says the session's (the sidebar's root,
  the path bar, the search, Ajustes, the messages). A queued transfer stays
  with the account it was added with: with a session of the other service it
  waits in Actividad and goes on by itself once its service's session is
  back. Movistar Cloud has been tried by the CLI's author with a real
  account, not yet with Cúmulo
  ([O2 Cloud and Movistar Cloud](how-it-works.md#o2-cloud-and-movistar-cloud)).
- **Login de app del CLI (1.4):** the login dialog and Ajustes › Sesión also
  offer the CLI's app login, whose session renews itself for about 60 days
  without SMS. It asks for the OAuth client id and secret the user supplies;
  they travel to the CLI in its environment (never in argv), are redacted from
  logs and errors, and are cleared when the dialog closes. Cúmulo carries no
  credentials and the default web login remains.
- A session that ends (O2 ends web sessions after a while without use) is
  noticed and the app asks to log in again; the transfer queue pauses until
  then and carries on afterwards. A session of the CLI's app login, which
  renews itself, isn't asked for again when it expires: the next thing done
  renews it, and only if that fails does the app ask to log in. A session the
  CLI can't read (a locked or refusing keychain, a damaged session file) is
  said once, without the login window; the queue pauses with why, and goes on
  with «Reanudar», a login or a logout.

## Files and folders

- **Inicio** (1.2) shows the account at a glance: the space used; the folders
  counted against O2's 10,000 limit (`du`; the trash's count until it is
  emptied, and the bar turns amber from 90 %); the trash; the 8 files added
  last, with «Ver todos»; what takes the space by kind (photos, videos,
  music, documents); and what each top-level folder holds, biggest first
  (`du -d 1`, each with its files and subfolders, opening the folder). Each
  card opens what it describes, and grey shapes stand in while each part
  loads. The app opens on it.
- **Recientes** (1.2) lists the 300 files added last, wherever they are,
  newest first, with their «Ubicación». It reads the same listing as Cámara, so
  it asks the CLI for nothing more. «Mostrar en su carpeta» opens a file's
  folder with it chosen.
- **Lista or Iconos** (1.2) in the toolbar shows any folder as icons, with
  thumbnails, the same selection, menus and keys as the list, and the status
  bar's slider for their size. The choice is remembered for every folder.
- **Browse, download, send to the trash and create folders** («Subir › Nueva
  carpeta…»). Several files download into a chosen folder without replacing
  anything there.
- **A whole folder downloads** with everything in it, through the CLI's
  `download-dir`, as a folder of its name: files already there with the same
  size are skipped, a cut download carries on, and files the app once uploaded
  in `.o2part` parts are joined and checked against their SHA-256 afterwards.
  The download dialog also offers replacing changed files (`--update`) and
  mirroring the folder into the cloud (`--update --delete`, moving local
  extras to `.o2cloud-trash` inside it), and «Ver antes qué se descargaría»
  runs `--dry-run` first, showing what would be downloaded, updated and moved
  aside before anything changes. «Qué archivos» takes only some types, as the
  CLI's `--ext` does: «Fotos y vídeos», «Música», «Documentos» or «Otras
  extensiones…» («Extensiones», e.g. `pdf, epub`). It looks at each file's
  name, not at what is inside a `.zip`, and folders with no file of those types
  aren't created. With types chosen nothing is removed from the disk: «Espejo»
  is switched off and says why, and the backend refuses both together. A file
  over 4 GiB that the CLI split is joined and checked as usual. Files an app
  before 0.1.0 uploaded in `.o2part` parts can't be downloaded by type; for
  those, choose «Todos los archivos».
- **A moment, place, person or album downloads whole** from its view with
  «Descargar todo…» (`download-dir --label <id>`), into a folder named after
  the label.
- Downloads go to `<name>.o2download` and are renamed into place only when
  complete. Files in the app's old `.o2part` parts are checked part by part
  and as a whole; files the CLI split are joined by the CLI and checked
  against the whole-file SHA-256 of their manifest
  ([files in parts](how-it-works.md#the-4-gb-limit-and-files-in-parts)).
- **Previews:** photos, videos and PDFs show a thumbnail in the list (asked for
  only for the rows in view, a batch at a time, through the CLI's
  `thumbnails`). Space, a double click or Enter opens a large preview, with ← →
  to go through the folder's ones and a download button. A PDF shows its first
  page at once and then the whole PDF, read by the web view's own PDF reader
  (up to 64 MB; macOS and Windows have one, Linux's WebKitGTK doesn't and keeps
  the first page, saying so); a PDF the preview only passes through isn't
  downloaded, and nothing of it stays on disk. A video shows a still and ▶ (or Space) plays it (1.2), streamed from
  its signed link (`media videos`), only of the session's service: nothing is
  saved to disk. Music pauses meanwhile and goes on when the preview closes. If
  it can't play, the app asks for a new link once, then says why and offers
  «Descargar». The signed links come straight from O2 into the page; an expired
  one is asked for again.
- **Organise:** «Renombrar» (a file the CLI uploaded in parts is renamed with
  all its parts) and «Mover a…» (pick the folder from O2's tree; a folder
  can't go inside itself), through the CLI's `rename` and `mv`, from the
  selection bar or the row's menu. Files in the app's old `.o2part` format
  can't be renamed. «Copiar a…» copies files and folders into another folder
  on O2's side, with nothing downloaded (`cp`; `cp -r` for a folder, with
  nothing in the copy created inside itself); a file in parts is copied with
  all its parts. Into its own folder, the copy is named «nombre (copia)».
- **Moving big folders:** O2 won't move a folder with more than 1,000 items at
  once (`FOL-1036`; `quota --json` gives the account's limits). Since 1.0
  «Mover a…» then moves it in parts on its own, as a job in Actividad that
  carries on after a pause, a restart or a new login, and never overwrites a
  file with the same name ([how](how-it-works.md#moving-big-folders-in-parts)).
  O2 won't send such a folder to the trash at once either: the app says so and
  how to do it (what is in it first, then the empty folder).
- **Search the whole account:** Enter in the search box looks up names in the
  whole account with the CLI's `find`. The results show where each file and
  folder is and work like any folder view (open, preview, download, rename,
  move, share, trash). «Filtros…» narrows the search with `find`'s filters:
  a `*`/`?` name pattern, kind (folders, photos, videos, music, documents),
  minimum and maximum size, taken/created and added dates, and a folder to
  search under; a filter alone searches even without text. A file over 4 GiB,
  which O2 keeps in parts, is found by «Vídeos», «Fotos», «Música» and the size
  filters: the app asks for its parts and decides on the whole file. A name
  pattern such as `*.mp4` doesn't find it, since O2 keeps it as `.mp4.001`.
  Typing without Enter filters the folder shown; the box says where it looks,
  and offers «Buscar … en todo O2 Cloud ↵».
- **Papelera** is a view (until 0.5.x, a dialog). It lists O2's trash: what
  each item is, its size, when it was deleted and when O2 deletes it for good,
  and restores or deletes for good what is ticked, or empties it, through the
  CLI's `trash` (CLI 1.7.0, asked for in
  [o2cloud-cli#79](https://github.com/danielperez9430/o2cloud-cli/issues/79)).
  What was inside a trashed folder comes back with it. Deleting for good asks
  first and can't be undone. On 2026-12-01 O2's «empty» left 66 big files
  behind; since CLI 1.7.1 the CLI deletes what it leaves one by one, and the
  app says what is still there, and why. Since 1.2, while it restores, deletes
  or empties, each item and the button say so and Actividad lists it; what
  couldn't be done stays, selected, with why on its row; a failure of the
  whole action stays over the list until the next one; and «Se borra» turns
  amber at three days or less.
- **Moving to the trash** sends up to 200 files per `rm` (1.2; one run per
  file before), the parts of a file in parts before its manifest. A file only
  counts as gone when the CLI says that file went. Every file and folder goes
  by its typed ID (`file:<id>`, `folder:<id>`, CLI 2.5.0), so a file whose ID
  a folder also has is that file, never the folder (before, a plain number was
  a folder first:
  [o2cloud-cli#108](https://github.com/danielperez9430/o2cloud-cli/issues/108)).
  A folder that went to the trash only in part (O2 refused the folder itself
  after taking some of what it held) is said with what went, which is in
  Papelera. A selection made while it runs is kept.
- **Public links:** «Compartir enlace…» makes a link anyone can open (the CLI's
  `share`) and copies it. «Enlaces compartidos», a view, lists the links
  (`shares`): to folders and, since 1.2, to files, with a thumbnail, when it was
  made, and «En partes» for a file uploaded in parts. Several can be copied or
  unshared at once (`unshare`). Unsharing always asks first, since a removed
  link can't be recovered. Each goes by its typed ID (`unshare link:<id>`,
  CLI 2.5.0), and only once `shares` still lists a link of that kind with
  that ID, so only that link is removed: one already gone (removed on the
  web) is said and the list reloads, never taking a folder's link with the
  same number, and a number that a link to files and a folder's link both
  have is refused, to be removed on the web. A link that couldn't be
  removed stays selected with why. Moving a file to the trash ends its
  link.

## Uploading

From «Subir» (files, a folder, «Carpeta como .zip…», «Sincronizar
carpeta…», «Desde Fotos…» on macOS, «Nueva carpeta…») or by dragging files
and folders onto the window.

- **Nothing uploaded twice:** uploads skip files already in the folder with the
  same name and size, so retrying a folder upload doesn't duplicate it. A
  folder upload goes into a subfolder already there with its name: names are
  compared however their accents are encoded (a disk from macOS has them
  decomposed, NFD; the same folder uploaded from elsewhere may be in O2
  composed, NFC, and O2 keeps names as sent), so it doesn't make a twin folder
  and upload everything again.
- Folder uploads leave out hidden files and what O2 always rejects (`.tmp`
  files and FrontPage's `_vti_cnf` metadata folders); the row and the final
  notice say how many were left out. Symbolic links aren't followed, in a
  folder or in its .zip, and they are counted and said the same way. On
  Windows, files with the *hidden* or *system* attribute (`desktop.ini`,
  `Thumbs.db`) are left out too. By default they don't create, in O2,
  subfolders with nothing to upload (Settings › «No crear carpetas vacías al
  subir»), since O2 allows about 10,000 folders an account.
- **Upload conflicts:** when O2 already has the same name with another size,
  the app shows both sizes and dates and asks, per file: «Sobrescribir» (the
  old copy goes to O2's trash), «Ignorar» (the default, and what Escape does:
  nothing is uploaded), or «Conservar las dos», which uploads yours beside the
  other as `name (1)` and leaves O2's copy as it is. «Conservar las dos» is only
  for whole files: not for a folder's `.zip` or a file in parts (over 4 GiB),
  where the window doesn't offer it and the backend refuses it without uploading
  anything. Retrying, or closing and reopening the app, doesn't make a second
  copy: the upload recognises its own. Actividad says «Subido como «a (1).txt»».
- **Files over 4 GiB** go up in parts, automatically: the CLI splits them
  (`name.001`, `name.002`, …) and the app adds `name.o2split.json` with the
  whole-file and per-part SHA-256. Files up to 4 GiB go up as a single file. An
  interrupted upload resumes from the parts already in O2
  ([files in parts](how-it-works.md#the-4-gb-limit-and-files-in-parts)).
- **Nothing left half-uploaded:** cancelling or removing an upload of a big file
  in parts, or clearing it once it failed, takes the parts that upload had sent
  (and its manifest) to O2's trash. Parts that were in the folder before, parts
  another job of the queue may resume from, and a file that did go up whole
  are never touched. Parts that can't go to the trash right then (the session
  ended, there is no network, the session is the other service's, or another
  job may still resume from them) are kept in mind in `queue.json`, also
  through a restart, and go once a session of their service is there and no
  job needs them; the notice says they are still there.
- **The folder limit, checked first:** an O2 account holds 10,000 folders
  besides the root, those in the trash included. Before a folder upload the app
  counts the folders it would create (comparing names as they're compared on
  upload, accents either way) against the account's (one `find ""`) and the
  trash's, as the CLI's `upload-dir` does since 1.7.1. One that doesn't fit
  doesn't start, and the row says how many it needs, that the limit is on the
  whole account (fewer at a time doesn't help), and suggests a .zip
  ([the folder limit](how-it-works.md#the-folder-limit)).
- **Files O2 would refuse, checked first:** before an upload, the app runs the
  CLI's `fix` (it only reads) on what was chosen: photos, videos, audio and
  PDFs whose extension isn't what they are, JPEGs whose colour profile O2 can't
  read (`MED-1000`), and names O2 changes (quotes around them, a final dot). If
  it finds any, it asks: «Reparar y subir» renames or repairs them on the disk
  with `fix --apply` (contents and dates kept), «Subir sin reparar» or
  «Cancelar». A failed upload O2 refused for what's in it has «Reparar…» on its
  row: the same check and question, then it goes again (with its new name if it
  had to change). Nothing on the disk changes without the user saying so. On a
  real backup of 12,536 media files it found 13 wrong extensions.
- **Folders as a .zip:** «Subir › Carpeta como .zip…» sends a folder as a
  `.zip`, which uses no folders from O2's limit of about 10,000. A large one,
  whose zip could pass 4 GiB, goes in several (`Fotos.001.zip`,
  `Fotos.002.zip`…): each opens by itself, and is made, uploaded and deleted
  before the next, so the computer needs room for one, not for the whole
  folder. Actividad says how many are up and lists the one on its way. If one
  fails, «Reintentar» goes on from it. To restore the folder, unzip them all into
  the same place ([how it works](how-it-works.md#folders-as-zip)). The app makes
  the zip itself in its cache on the computer (checking first there is room),
  with progress: photos, videos, music and archives are stored as they are and
  the rest deflated at a fast level, so it goes at disk speed rather than the
  35 MB/s of the CLI's `upload-zip`; empty folders and hidden files are kept,
  links left out. It keeps the zip until it's in O2 and uploads it as any file:
  one with a file over 4 GB goes in parts, and O2's 504s at the end of a big part
  (frequent on 2026-12-01; O2 lists the part minutes later) are retried, resuming
  from the parts O2 has. The zip comes out the same if made again (entries in order
  with their files' dates, and the zip dated as the newest file), so the CLI
  takes it for the same file and resumes even then. A zip kept from an earlier
  try (a failed job retried) is sent only if the folder hasn't changed since
  (its files' names, sizes and dates); otherwise it's made again. It's deleted once
  uploaded, or when its job is removed (unless another job of the queue zips
  the same folder); a light request every 5 minutes keeps the O2 session alive
  while it's made.
- **«Sincronizar carpeta…»** puts a local folder into the folder shown, as the
  CLI's `upload-dir --update` does it: new files go up, changed ones (another
  size, or newer on the disk) replace O2's copy, which goes to the trash, and
  files newer in O2 are left alone. Before the folder choice, a small window
  asks «Qué archivos»: «Todos los archivos» (the default), «Fotos y vídeos»,
  «Música», «Documentos» or «Otras extensiones…» («Extensiones», e.g.
  `pdf, epub`), then «Elegir carpeta…». With types chosen, only files of those
  types are synced (by name, as the CLI's `--ext`; what is inside a `.zip`
  doesn't count), folders with none of them aren't created, and what the disk no
  longer has stays in O2. The job keeps its types through a retry, a pause or a
  restart, and Actividad says so: «Solo fotos y vídeos», or «Solo archivos
  .pdf, .epub». A dry run comes first and is shown; if O2 has files or folders
  the disk no longer has, the question offers «Sincronizar y quitar lo borrado»
  (`--delete`, capped with `--delete-max` at what was shown: if there is more
  by then, nothing is deleted) or «Sincronizar sin quitar nada». Names are
  matched however their accents are encoded (NFD on a macOS disk, NFC in O2) by the CLI since 1.8.2
  ([o2cloud-cli#84](https://github.com/danielperez9430/o2cloud-cli/issues/84));
  0.5.2, with CLI 1.8.1, refused syncs that would have uploaded such folders a
  second time. It runs as a queue job, with CLI 1.8.1's waits after a 504, and
  since 1.0 within the upload speed limit. Files O2 never takes by their name
  (a `.tmp` since CLI 2.4.2, one too long) are left out and said; while one is
  left out, the CLI moves nothing to the trash, and the dry run's question
  says so.
- **«Desde Fotos…»** (macOS): see [Photos](#photos).

## Actividad and the transfer queue

- **Actividad** is a panel on the right (⌥⌘L, Ctrl+Alt+L on Windows and Linux,
  or the toolbar button, which shows how many transfers there are). From 1100 px it sits beside the list;
  in narrower windows it goes over it. It replaced 0.5.x's transfers popover.
  It shows, in this order:
  - **«Necesita tu atención»:** what needs you, with the whole message and one
    action: «Elegir…» (files O2 has in another version), «Reparar…» (a file O2
    refused for what's in it), «Reintentar». «Detalles» shows the technical
    detail.
  - **«En curso»:** what is running, with real progress, bytes, speed and time
    left. Upload progress and the file's SHA-256 come from the CLI's
    `--json-lines` events, so a completed upload isn't read a second time.
  - **«En cola»** (with «Ver todo») and **«Terminadas»** (with «Limpiar»).
  - A paused queue or an expired session is said once, at the top, with
    «Reanudar» or «Iniciar sesión…».
- **A queue that outlives the app:** every upload (file, folder, Photos item),
  download (file, folder) and move in parts is a job saved in `queue.json` in
  the app's data folder. Downloads run one at a time, and uploads one at a
  time, or two at a time for loose files and photos under 3,500 MiB (about
  3.4 GiB; [how](how-it-works.md#the-transfer-queue)), side by side with the
  downloads, each in the order they were added. Closing the app
  stops them; on the next start the queue carries on by itself where it was (a
  file in parts resumes from its parts, a folder skips what's already in O2, a
  folder download continues).
- **Big queues (1.6):** with 1,000 jobs or more (a whole Photos library
  selected), `queue.json` is written at most once a second, the newest state
  each time, and the window is told of the queue at most once a second, as
  it is then (never an older state after a newer one): with 40,000 jobs the
  file takes some 11 MB and each start or end of a job changed it. Quitting
  still writes it at once. A smaller queue is written and told on every
  change, as before.
- «Pausar»/«Reanudar» everything (the running job waits again at its place),
  «Cancelar» the running job, «Quitar» any other, «Reintentar» a failed one (it
  goes to the end of the queue; the button survives a restart) or all of them.
  Pausing, removing a job or quitting asks the CLI to stop and only kills it
  after 3 seconds.
- An upload from a disk that isn't connected waits for it instead of failing,
  and an O2 session that ends pauses the queue until you log in again. One the
  CLI can't read pauses it too, saying why in Actividad, with «Reanudar»: no
  job is failed for it.
- Files O2 has in another version are asked about once nothing more is queued
  for that folder; until you answer, the row says so with «Elegir…», also after
  a restart.
- **Speed limits:** Settings › «Velocidad de las transferencias» caps uploads and
  downloads separately, in MB/s, through the CLI's `--bwlimit` (CLI 1.6.0, app
  0.4.1). It applies from the next file; pausing and resuming the queue applies
  it to the one in progress, which resumes from its parts.

## Photos

- **Cámara**, a virtual folder: everything that comes from a photo sync,
  together and whatever the names, without moving anything in O2. That is what
  the phone app syncs (files with no folder, which O2 lists in the root) and
  what was uploaded from Fotos (known from the upload library, from any Mac
  sharing it). Uploads from Fotos always go to the root for that, whatever
  folder is open. Other photos and videos in the root folder itself stay in the
  root. If the root folder can't be listed (`ls / --folder-only`), it goes by
  names as before (screenshots, WhatsApp, Telegram, screen recordings and
  wallpapers left out). Settings › «Agrupar fotos y vídeos en «Cámara»» turns it
  off.
- **Photos as photos (1.0):** Cámara, a moment, a place or a person open as a
  grid by month, with the month's header fixed while scrolling, a rail of years
  to jump, videos with their length, what is being uploaded from Fotos, and a
  size slider in the status bar (remembered). Cámara groups by «Años»,
  «Meses» or «Días» (1.2; remembered). «Lista»/«Galería» switches to a
  list (Cámara's list groups by year) and is remembered for each kind of view.
  It stays smooth with tens of thousands of photos: only the rows in view are
  in the page, and only their thumbnails are asked for.
- **Momentos, Lugares and Personas**, O2's own: each opens as a virtual folder
  of its photos. Lugares opens on an OpenStreetMap map or as a list; the
  choice is remembered. Personas shows faces, cut from the cover where O2 says
  the face is (CLI 2.1's `face`). A moment or a place plays as a slideshow
  («Ver como pase»: 5 s per photo, keyboard controls, optional CC0 piano
  music). Those O2 keeps empty (no photos) don't show, and in Lugares › Lista
  each place shows its cover.
- **The places map** (1.2): places close together on screen are one marker,
  with the cover of the one with most photos and the photos of all. A place
  opens in a card with «Ver fotos» and «Ver como pase»; a group zooms in until
  its places part, and places in the same spot open as a list. «Ver todos»
  fits every place again. The tiles are darkened in the dark theme. All of it
  works by keyboard.
- **People, edited in O2 itself** (1.2; CLI `labels rename|merge|add|remove|
  cover`): a person's menu in Personas names it («Ponerle nombre…» /
  «Cambiar el nombre…»; empty takes the name away) or merges it with another
  («Es la misma persona que…», a picker with faces, asked first in a native
  confirmation because O2 can't undo it; the named one keeps its name). Inside
  a person, the selected photos can go to another person («Es otra persona…»:
  added there first, then taken out here, in batches of 200), leave it («No es
  esta persona»), or one becomes its picture («Usar como foto principal»). One
  change at a time, and only for the service on screen.
- <a id="personas"></a>**Face recognition** (since 1.1, CLI 2.3's `faces`):
  O2 groups photos by person only with it on. Ajustes › «Personas» has the
  «Reconocimiento de caras» switch. Turning it on starts it, and while O2 goes
  through the photos Personas says so. Turning it off first asks, in a native
  confirmation, because O2 then deletes the people it found and the names
  given to them (that can't be undone: turned on again, it has to find them
  again and they have to be named again). When it is off, Personas says so,
  with «Activar el reconocimiento de caras»; where O2 doesn't offer it to the
  account, Ajustes says that and the switch is disabled.
- **Subir desde Fotos (macOS):** a view of the Photos library lists its videos,
  photos or both; filters by name, type, album, favourites, date range and size
  (including «más de 4 GB»); marks what is already in O2; can select only the
  pending ones; and exports the selected
  originals (iCloud-only ones included) straight into the upload in parts. The
  date range is prefilled with the last month and enabled with the «Por fecha»
  checkbox; «Limpiar» removes it. Files already in the target folder with the
  same name and size are skipped before downloading them from iCloud, and a
  download can be cancelled while it runs. Photos and videos edited in Fotos go
  up under the original's name (`IMG_1234.jpeg`), as Fotos does when it exports
  them (until 1.0 they went up as `FullSizeRender.jpeg`). Since 1.3 each item
  goes up with its capture date (UTC) after its name
  (`IMG_1234_2026-12-01_101530.jpeg`): cameras repeat their numbers and
  everything from Fotos goes to one folder, so a different photo no longer
  finds its name taken. A Live Photo takes its video along, and a RAW+JPEG
  pair both files. It needs permission to read the Photos library.
  - **The whole library, not a page of it (1.6):** the first 300 items show
    at once, and the rest is read in the background in batches of 1,000
    («leyendo Fotos: 12.000 de 52.017»), each matched with the upload library
    as it comes. The name filter, «Solo más de 4 GB», «Ocultar los ya
    subidos», «Seleccionar pendientes» and «Todo» go by all of it: pressed
    before it is all read and matched, «Seleccionar pendientes» and «Todo»
    say «Seleccionando…» and select once it is (a row ticked by hand
    meanwhile cancels that). Rows are drawn 300 at a time as the list
    scrolls. Album, favourites, type and dates filter in PhotoKit's fetch, and
    changing them reads again; closing the window stops the read. If a batch
    fails, «Seguir leyendo» goes on from it.
  - **Kept between launches:** an item's name and size come from its
    resources, the slow part (some 1-2 minutes for 50,000 items); the cheap
    page (`o2_photos_page_json`: identifier, dates, type, size in pixels)
    comes first, and only the items the app hasn't kept, or kept from before
    they changed (`modificationDate`), are read (`o2_photos_details_json`).
    They are kept in `photos-details.json` in the app's cache folder
    (`photo_cache.rs`), written every 10 s while reading and at the end;
    what left the library goes when a read of the whole library (no filter)
    sees all the rest. It is the Mac's library, not the account's: logging
    in or out keeps it, and «Vaciar caché» (Ajustes › Caché, counted with
    the listings) removes it.

## Music and documents

- **Música** lists O2's music wherever the files live, by their tags: number,
  title, artist, album and length. **«Álbumes»** shows covers (O2's, or one
  made with the album's name), from the songs' tags: by album and artist, a
  compilation once as «Varios artistas», songs without an album tag under «Sin
  álbum». An album opens with its cover and length, and plays in track order.
  **«Carpetas»** shows one entry per folder holding songs (by its name, with
  where it is beside it, and a ▶ to play it); a folder plays through its own
  songs.
- **The player** runs across the bottom of the window with the cover: previous,
  next, seek, media keys, and the song's title and artist, also in the system's
  media controls. Songs stream from O2's signed links. Songs in any folder play
  too (double click, Enter or ▶), going through that folder's songs. O2 doesn't
  treat `.flac` or `.ogg` as music, so those only download.
- Volume and mute, **shuffle** (the rest of the list in a random order after
  the song playing) and **repeat** (no: the list ends back at its first song,
  paused; the list; or this song, which «Siguiente» still skips), kept between
  runs. Space plays and pauses where it does nothing else (not on a control,
  in a field, over a dialog, a menu or the viewer, nor with a photo selected,
  where it is still the preview).
- **«A continuación»:** songs, albums and Música's folders added from their
  menu («Reproducir a continuación» puts them first, «Añadir a «A
  continuación»» last) play before the rest of the list and stay when other
  music is chosen; the player's panel shows them (move up, down, remove,
  «Vaciar») and what follows from the list. Closing the player empties it.
- The next song loads in the last 30 seconds of the one playing, so none
  waits for its link. What was playing, where it was, the list and «A
  continuación» come back paused when the app opens again (for the same
  account), with fresh links.
- **«Artistas» y «Géneros» (1.4):** Música groups songs by artist or genre
  as cover cards (with counts, «Sin artista»/«Sin género» at the end). An
  artist opens a header with its cover, albums, songs, total length and genres;
  a genre opens its songs. A sortable **Género** column appears in Canciones
  when songs have tags, and the search also finds by genre. Playing, «A
  continuación», searching and restoring work with these sources.
- **ListenBrainz (1.5, replaces Last.fm):** «Escuchando ahora»
  (`playing_now`) when a song really starts playing, and a listen once it
  passes half its length or 4 minutes, whichever is lower (ListenBrainz's
  guideline; with an unknown length, at 4 minutes, so a song of unknown length
  that ends earlier isn't sent). Each play is sent at most once, with
  `listened_at` set to when that play started; pausing, resuming or seeking
  doesn't send it again. Only artist, title, album, track number and duration
  go, with Cúmulo as `media_player`/`submission_client` and the app's version.
  Listens wait in a persistent offline queue (`listenbrainz-queue.json` in the
  app's config folder) and go out in the background when the network returns:
  one as `single`, a backlog as `import` in batches of 50. A listen
  ListenBrainz refuses (400) is dropped, a rate limit (429) waits as long as
  `X-RateLimit-Reset-In` says, and a token it no longer accepts (401) is
  forgotten, keeping the queue for when you connect again. Ajustes connects
  with your own user token, pasted from
  [your ListenBrainz settings](https://listenbrainz.org/settings/) («Obtener
  token en ListenBrainz» opens that page): Cúmulo checks it with
  `validate-token` and keeps it only in the system keychain (macOS Keychain,
  Windows Credential Manager, Linux Secret Service through `secret-tool`),
  never in a file, log or message. «Desconectar» forgets the token and the
  listens still waiting. No application key is needed. 1.4.0 had Last.fm
  instead, but it shipped without the Last.fm API key, so it couldn't connect
  (since 1 December 2026 Last.fm requires a Pro subscription to create one);
  Last.fm is gone, and the queue file it may have left is deleted at startup.
- **Vista Winamp (1.5):** the player's «Vista Winamp» button (`aria-pressed`,
  remembered between runs; the normal player stays the default) opens
  [Webamp](https://github.com/captbaritone/webamp)'s windows over the app (a
  reimplementation of Winamp 2.9 in HTML5, MIT): main window, 10-band
  equalizer and playlist, draggable, first stacked at the bottom right. The
  player bar shrinks to a strip with the song, «A continuación», the
  playlists, the skin button and the way back; Space and the media keys keep
  working.
  - **Cúmulo's player stays in charge** (`src/winamp.ts`): Webamp's media is
    an adapter over it. Its playlist is the player's list in the order it
    plays, with «A continuación» right after the song playing; previous,
    next, play, pause, stop, seeking, volume, shuffle, repeat (on = the list or
    this song) and double-clicking a row go to the player, and what the player
    does comes back (song, time, shuffle, repeat, volume). The main window
    shows the file's real bitrate, sampling rate and channels. Editing
    Webamp's playlist (removing, sorting, adding files) is refused with a
    notice; eject, «Load list» and «Save list» open Cúmulo's playlists.
    Closing or minimizing Webamp goes back to the normal player; the music
    goes on.
  - **Real equalizer, balance and spectrum:** from the first time the view
    shows (and for the rest of the run), both audio elements go through a Web
    Audio graph (preamp, ten bands as Winamp's, balance, analyser, volume),
    flat outside the view. A media element of another origin only reaches Web
    Audio with CORS headers, which the services' signed links don't send, so
    in this view the songs come through the app: `cumulo-media://localhost/
    <signed link>` (`http://cumulo-media.localhost/…` on Windows), which
    `media_proxy.rs` answers with the range asked for (2 MB at most per
    answer), only for the services' own links, without caching anything. An
    expired link answers as the service does, so the player asks for fresh
    links as usual. The equalizer, balance and double size are kept
    (`localStorage`, `o2cloud.winamp`).
  - **Skins:** the strip's skin button picks a classic `.wsz` (checked to be a
    zip, up to 16 MB), copied to the app's config folder (`winamp/skin.wsz`) so
    it is there at the next start; «Skin original de Webamp» goes back to the
    default one. Thousands are at the Winamp Skin Museum (skins.webamp.org).
  - Not included: Milkdrop (it compiles presets at run time and would need
    `unsafe-eval` in the CSP). Webamp loads only when the view first opens (a
    separate chunk of about 300 KB compressed).
- **Calidad del archivo (1.5):** el reproductor muestra formato, códec, profundidad
  (bits), frecuencia de muestreo y tasa de bits de la canción en reproducción.
  La lee el backend (`audio_meta.rs`) de las cabeceras del propio archivo con
  peticiones HTTP `Range` al enlace firmado (la CSP no deja que la página las
  pida): MP3 (ID3v2 y Xing/Info para VBR), FLAC (STREAMINFO), Ogg Vorbis y Opus,
  MP4/M4A (AAC, ALAC, AC-3/E-AC-3 y Opus), WAV y AAC ADTS. No se adivina por la
  extensión: si una cabecera no se entiende o no está, la línea dice «sin
  datos» o «desconocida»; en códecs con pérdida la profundidad se muestra como
  «sin bits». El detalle completo va en el `title` y el `aria-label`.
- **Listas de reproducción propias (1.5):** además de «A continuación»,
  crear, abrir, renombrar, borrar, reordenar, añadir y quitar canciones en
  listas guardadas en este equipo (`localStorage`, clave `o2cloud.playlists`),
  una por cuenta y servicio; sobreviven al reinicio y se borran al cerrar
  sesión. Se guardan en local, no en O2, para funcionar sin cambios en el CLI,
  con varias cuentas/servicios y sin conexión; M3U/M3U8 es la vía portable.
  Una canción que ya está en la lista no se repite. Las canciones se añaden
  desde canciones, álbumes, artistas, géneros y carpetas (menú contextual → «Añadir a lista de reproducción…», eligiendo una
  lista o creando otra) y desde la propia lista con «Añadir canciones…»
  (buscador sobre las canciones de la cuenta). Exportar escribe M3U8 con
  `#EXTM3U`, `#EXTINF:<segundos>,<artista> - <título>`, una línea
  `#CUMULO-ID:<id>` con el ID de O2 y la ruta de O2; importar acepta M3U/M3U8
  (BOM, CRLF/LF, UTF-8 o Windows-1252), casa primero por ID y después por ruta
  o nombre de archivo único, y crea la lista con las canciones encontradas
  avisando de las entradas inválidas u omitidas. Reproducir una lista usa el
  reproductor normal (con Aleatorio, Repetir, Espacio, precarga, ListenBrainz y la
  restauración), y «A continuación» sigue funcionando por encima.
- **Documentos** lists O2's documents wherever they are, with «Ubicación», the
  folder of each; they open and download like any file.
- Uploads from these views go to the root, where O2 files them by kind.
  «Subir» offers there what it offers in a folder (files, a folder, a
  folder as .zip, «Sincronizar carpeta…», Fotos), as in Inicio, Recientes
  and Cámara, all to the root; a moment, a place, a person, a search,
  Papelera and Enlaces take nothing in.

## The shared upload library

- Every upload records its SHA-256 in a hidden `/.o2cloud-gui/library/` folder
  in O2. Each device writes an immutable snapshot and merges the snapshots from
  the others, so a photo or video uploaded from another computer is recognised
  before exporting it again.
- An optional setting («Hashear otros archivos antes de subir») also hashes
  non-media files before upload, so renamed documents are matched by content
  too.
- If a match is only in another folder, the app lists the duplicates («Ya está
  en O2») and asks, file by file, whether to skip each one or upload another
  copy.
- Settings › «Biblioteca de subidas» shows the library, syncs it, reconciles it
  against the account, forgets this device's copy and can index
  `.o2manifest.json` or `.o2split.json` files to recover their hashes.

How it matches files, and its limits:
[the shared upload library](how-it-works.md#the-shared-upload-library).

## Settings

- **Apariencia** (1.2): Automático (the system's), Claro or Oscuro, applied at
  once, to the window's title bar too; the window starts in the chosen one, with
  no flash of the other.
- **Subidas y vista:** Cámara grouping, «No crear carpetas vacías al subir»,
  the optional hashing of non-media files before upload, and the slideshow's
  music (two CC0 piano pieces by Kistol, or none), with ▶ to try it (a song
  playing in Música waits).
- **Velocidad de las transferencias:** upload and download limits; the boxes
  only take a number of MB/s.
- **Caché** (1.2): what the app keeps on disk by kind (folder listings, parts
  of transfers, Photos exports, zipped folders, the upload library's temporary
  files, and the system's thumbnail cache) and how much of it the queue needs.
  «Vaciar caché» clears the listings and whatever no job in the queue needs;
  at start the same is cleaned by itself. Parts, photos and zips of a job still
  in the queue (paused, waiting, set aside, of either service) are never
  removed.
- **Cúmulo:** the version, «Buscar actualización» and «Actualizar y
  reiniciar».
- **CLI de O2 Cloud:** the CLI's version and where it comes from; on Windows and
  Linux, «Buscar actualización» and «Actualizar CLI» (on macOS the CLI comes with
  the app: [the CLI](how-it-works.md#the-cli)).
  **«Crear informe de fallo…»** saves the CLI's `debug-report` where you say: a
  `.zip` with the version, the system, the settings without keys and the logs of
  its last runs, with file and folder names replaced. Nothing is sent; review it
  and attach it to an issue.
- **Biblioteca de subidas**, **Personas** (face recognition, above),
  **Sesión** (active, or expired and renewing itself; the service; the phone
  and the space; «Iniciar sesión» or «Cerrar sesión», one at a time; and the
  login de app block with client id and secret), **ListenBrainz** (the user
  token field, «Obtener token en ListenBrainz», disconnect, status and pending
  listens) and **Atajos de teclado**.
  Logging out reloads the window, with nothing of the account left.

## Updates

- The app updates itself (since 0.2.5): on startup it reads `latest.json` from
  the latest GitHub release and, if there is a newer version, offers it with a
  notification and in Settings («Actualizar y reiniciar»).
- The update is installed only if it is signed with the app's own updater key
  (minisign, independent of code signing), never while a transfer runs, and
  with the same kind of installer the app came from (`.app`, NSIS or MSI,
  AppImage or `.deb`), so it leaves no second copy. Since 0.4.0 the transfer
  queue pauses for the restart and carries on after it. Versions before 0.2.5
  have no updater: install 0.2.5 or later by hand once.
- Only one Cúmulo runs at a time (since 1.3): opening it again brings the
  open window to the front, and the queue is never shared by two copies.
- On Windows and Linux, startup also asks GitHub for the latest CLI; if it's
  newer, a notification links to Settings with «Actualizar CLI» ready (not when
  `O2CLOUD_CLI` is set, and nothing is said offline). On macOS the CLI is
  updated with the app.

## Keyboard and accessibility

- **Everything by keyboard:** rename, move, copy and share from the selection
  bar or the row's menu (Shift+F10 or the menu key), arrows in lists and grids
  (⇧ extends the selection), Space for the preview, F6 between the sidebar, the
  content and Actividad, ⌥⌘L (Ctrl+Alt+L) for Actividad, ⌘F/Ctrl+F for search.
- Dialogs trap focus and are announced; notifications are live regions; screen
  readers get names, states and announcements of what finishes or needs
  attention. Each photo in the grid is named by its file, kind, length and date
  («IMG_….jpg, foto, 7 nov 2026»).
- The window zooms (⌘+ ⌘− ⌘0) and stays usable at 200 %; forced colours
  (Windows high contrast) and reduced motion are respected.
- axe-core finds no WCAG 2.1 AA violations in the main screens and dialogs, in
  light or dark, and all checks of `scripts/ui-harness/a11y.mjs` pass (0
  failures against the baseline). The manual VoiceOver pass was done on macOS;
  grid cells announce their file name, kind, length and date also when moving
  through the table with VO+arrows. The audit before the redesign is in
  [`design/diagnostico/accesibilidad.md`](../design/diagnostico/accesibilidad.md).
