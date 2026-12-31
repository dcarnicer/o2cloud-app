<p align="center"><img src="app-icon.png" alt="Cúmulo's icon: a cloud with a sunset over hills inside it" width="112"></p>

<h1 align="center">Cúmulo</h1>

<p align="center">
  <b>A client for O2 Cloud and, experimentally, Movistar Cloud.</b><br>
  macOS · Windows · Linux · <a href="#iphone">iPhone</a> · <a href="#android">Android</a><br>
  <a href="https://dcarnicer.github.io/o2cloud-app/">Website (Spanish)</a> · <a href="README.es.md">Leer en español</a>
</p>

<p align="center">
  <a href="https://github.com/dcarnicer/o2cloud-app/releases/latest"><img src="https://img.shields.io/github/v/release/dcarnicer/o2cloud-app?label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
</p>

> **Unofficial project.** Cúmulo is not affiliated with, endorsed by or
> supported by Telefónica, O2, Movistar or Synchronoss. Use it only with your own
> account and in accordance with the service terms.

<p align="center"><img src="docs/screenshots/main-window.png" alt="Cúmulo's main window on macOS: the sidebar with Archivos, Fotos and Biblioteca; the folder «Viajes» listed with photo thumbnails, sizes and dates; and the Actividad panel on the right with an upload and a download in progress and five uploads queued" width="900"></p>

Cúmulo is a native app for your **O2 Cloud** (Telefónica España) storage, on the
computer, [on the iPhone](#iphone) and [on Android](#android): browse it like a
folder on your computer, upload and download in a queue that survives restarts, and
see your photos, music and documents. O2 Cloud gives 10 TB but refuses any file over 4 GB; Cúmulo uploads
those in verifiable parts.

It is built with Tauri 2 and Rust on top of
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), which it
includes. Up to 0.5.6 it was called «O2 Cloud». The interface is in Spanish.

**Movistar Cloud, experimental.** Since 1.1 (CLI 2.3.0) Cúmulo can also sign
in to Movistar Cloud, Telefónica's same platform with its own accounts and
servers: choose it in the login dialog. It is experimental: the CLI's author
has tried it with a real account, but it hasn't been tried with Cúmulo yet.
If you use it, tell us how it goes in
[o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99) or
in this repository's [issues](https://github.com/dcarnicer/o2cloud-app/issues).

**On your phone too.** Cúmulo for [iPhone](#iphone) and [Android](#android) copies
your new photos to O2 by itself, none twice, and has your folders, photos and music.
It isn't on the App Store or Google Play: you install it yourself.

## What it does

- **Inicio and Recientes.** The app opens on Inicio: the space used, folders
  against O2's limit of 10,000, the trash, the latest files and what takes up
  space (by kind and by top-level folder). Recientes lists what was added last
  across the account.
- **Signing in.** O2's login window (phone and SMS), or the CLI's app login
  from the dialog or Ajustes with the OAuth client id and secret you supply:
  its session renews itself for about 60 days without SMS.
- **Files and folders.** Browse the account as a list or as icons, with
  thumbnails; sort by name, size, date or when a file was added, and preview
  photos, PDFs and videos (streamed from O2). Search a
  folder or the whole account. Download files or whole folders, rename, move,
  copy on O2's side (nothing is downloaded), and pin folders to the sidebar.
- **Photos.** Cámara gathers what your phone syncs and what you upload from
  Fotos in a grid by years, months or days. O2's Momentos, Lugares (on a map,
  nearby places grouped) and Personas (with faces, which you can rename, merge
  or correct in O2; face recognition turned on or off from Ajustes, with a
  warning before it deletes the people), and slideshows. On
  macOS, upload straight from
  the Photos library, iCloud originals included, skipping what is already in O2.
- **Music and documents.** Música by title, artist, album, artist or genre,
  with covers and a player across the window (volume and mute, shuffle, repeat,
  «A continuación» queue, media keys), or Winamp's windows over the app
  (Webamp, with a working equalizer, spectrum and classic `.wsz` skins).
  Optional ListenBrainz listens with your
  own user token (kept in the system keychain) and an offline queue.
  Documentos lists every document and the folder it is in.
- **Transfers and the Actividad panel.** Every upload and download is a job in a
  queue that survives closing the app: it carries on where it was, waits for a
  disk that isn't connected or for a new login, pauses and retries. Actividad
  shows first what needs you, with the whole message and one button, then
  what is running, with its speed and time left. Upload and download speed
  limits.
- **Files over 4 GB.** Uploaded in parts with a SHA-256 manifest, checked as a
  whole file when downloaded, and resumed from the parts already in O2 if cut.
- **Big folders.** O2 won't move a folder with more than 1,000 items at once:
  Cúmulo moves it in parts on its own. It checks O2's limit of about 10,000
  folders before uploading a folder, and can upload a folder as a `.zip` (a
  large one, as several of under 4 GB that open on their own).
- **Checks before uploading.** Nothing goes up twice (a shared library of
  SHA-256 hashes, kept in your own account, spots duplicates across your
  devices), when O2 has another version of a file you choose whether to
  overwrite it, skip it or keep both, and files O2 would refuse (a wrong
  extension, a JPEG it can't read) are found first and can be repaired.
- **Sync.** «Sincronizar carpeta…» brings a folder of your disk up to date in O2,
  showing what it will do first, and removes what you deleted only if you say
  so. You can also sync only some file types, such as photos and videos.
- **Trash and links.** Papelera to restore, delete for good or empty O2's trash;
  public links to share a file or folder, and Enlaces compartidos to copy or
  remove them, one or several at a time.
- **Keyboard and accessibility.** Every action from the keyboard (Shift+F10 for a
  row's menu, arrows in lists and grids, F6 between areas), names and
  announcements for screen readers, zoom, and light and dark themes measured
  for contrast.
- **macOS, Windows and Linux.** A Mac-style window with a Spanish menu bar on
  macOS, the system's title bar on Windows and Linux. It updates itself, and
  only installs updates signed with its own key.

Everything in detail: [docs/features.md](docs/features.md).

## Screenshots

All made with invented data (no real account) by the
[UI harness](scripts/ui-harness/README.md).

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Inicio: three cards with the space used (201 GB of 500 GB), folders (31 of 10,000, three of them in the trash) and the trash (3.4 GB, 15 items); below, the eight latest files with where they are and when they were added, and what takes up space: videos, documents, photos and music, each with its size and a bar"><br><sub><b>Inicio:</b> where the app opens.</sub></td>
    <td width="50%"><img src="docs/screenshots/recent.png" alt="Recientes: the files added last across the account, newest first, with their location, size, date and when they were added"><br><sub><b>Recientes:</b> what was added last, wherever it is.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/activity.png" alt="The Actividad panel beside the account's root: four items that need attention, each with its message and one button (Elegir…, Reintentar, Reparar…), then two transfers in progress with their speed and time left, and five uploads in the queue"><br><sub><b>Actividad:</b> what needs you first, then what is running.</sub></td>
    <td width="50%"><img src="docs/screenshots/camera.png" alt="Cámara as a photo grid grouped by month: three photos on their way from Fotos, one of them at 60 %, then November and October 2026, with videos showing their length and a rail of years on the right"><br><sub><b>Cámara:</b> your phone's photos, by month.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/people.png" alt="Personas: six round faces, «Persona 1» to «Persona 6», each with the number of photos they appear in"><br><sub><b>Personas:</b> the people O2 recognised.</sub></td>
    <td><img src="docs/screenshots/music-dark.png" alt="Música in dark mode: six album covers, and the player along the bottom of the window playing «Mar de fondo» by «Los Ejemplos» at 1:04 of 3:50"><br><sub><b>Música</b> in dark mode, with the player.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/trash.png" alt="The Papelera view: fifteen deleted files and folders with their size, when they were deleted and how long until O2 deletes them for good, and a «Vaciar papelera» button"><br><sub><b>Papelera:</b> restore, delete for good or empty.</sub></td>
    <td><img src="docs/screenshots/windows.png" alt="Cúmulo on Windows 11, with the system's title bar: the folder «Viajes» with five items selected and the bar at the bottom offering Descargar, Mover a…, the trash and more actions"><br><sub><b>Windows:</b> the same app, with the system's title bar.</sub></td>
  </tr>
</table>

## Install

Download the file for your system from the
**[latest release](https://github.com/dcarnicer/o2cloud-app/releases/latest)**:

| System | File |
| --- | --- |
| macOS 11 (Big Sur) or later, Apple Silicon or Intel | `Cumulo_<version>_universal.dmg` (or the `.app.tar.gz` archive) |
| Windows 10 or 11, x64 | `Cumulo_<version>_x64-setup.exe` (installs for your user) or `Cumulo_<version>_x64.msi` (for the whole computer) |
| Linux x64: Ubuntu 22.04 or later, or a similar distribution | `Cumulo_<version>_amd64.AppImage` or `Cumulo_<version>_amd64.deb` |

The `o2cloud` CLI is included, so there is nothing else to install. You can check
the download against `SHA256SUMS.txt` in the same release
(`shasum -a 256 -c SHA256SUMS.txt` on macOS, `sha256sum -c SHA256SUMS.txt` on
Linux).

**The builds are not signed by Apple or Microsoft.** Cúmulo is a free personal
project, so it doesn't pay for code-signing certificates, and your system will
warn the first time:

- **macOS:** the app is signed with the project's own certificate but not
  notarised. Open it once with right-click › Open, or allow it in System Settings
  › Privacy & Security.
- **Windows:** SmartScreen may stop the installer: choose More info › Run anyway.
- **Linux:** the packages are unsigned. Make the AppImage executable
  (`chmod +x`) and run it, or install the `.deb`
  (`sudo apt install ./Cumulo_<version>_amd64.deb`).

After that, Cúmulo updates itself: it offers each new version on startup and in
Ajustes («Actualizar y reiniciar»), and installs it only if it is signed with the
app's own key. Notes for each system: [`WINDOWS.md`](WINDOWS.md) and
[`LINUX.md`](LINUX.md) (in Spanish).

## First steps

1. **Sign in.** Open Cúmulo and press «Iniciar sesión»: a window from O2 opens,
   where you enter your phone number and the code O2 sends you by SMS. O2 ends
   the session after a while unused; while Cúmulo is open, it keeps it alive.
2. **Allow the keychain once (macOS).** The session is kept in your system's
   keychain (the macOS Keychain, the Windows Credential Manager, or GNOME
   Keyring / KWallet on Linux). On macOS, the first time, the system may ask for
   your login password so that `o2cloud` can use its keychain item: type it and
   choose **«Permitir siempre»** (Always Allow). It holds across updates.
3. **Use it.** Drag files or folders onto the window, or use «Subir»; open
   Actividad from the toolbar (⌥⌘L, or Ctrl+Alt+L) to follow the transfers. The
   shortcuts are listed in Ajustes (⌘, on macOS).

On macOS, «Subir › Desde Fotos…» asks for permission to read the Photos library
the first time.

## iPhone

<p align="center"><img src="docs/screenshots/iphone.png" alt="Cúmulo on three iPhones: Fotos, with a grid of photos and videos by month; Ajustes, with the automatic copy of new photos turned on and up to date; and an album in Música, with its cover, its quality (MP3, 44.1 kHz, 320 kbps) and its songs" width="800"></p>

Cúmulo for iPhone is a separate app, with an interface of its own, for O2 Cloud
accounts. You install it yourself ([how](#install-it-on-the-iphone)). It needs
iOS 17 or later and is made only for the iPhone, not for the iPad.

What it does:

- **Back up new photos by itself**, if you turn it on in Ajustes. It never sends
  one your account already has, even if O2's own app sent it, and never deletes
  anything, in O2 or on the iPhone. It works when you open the app, and now and
  then when iOS decides to wake it.
- **Look around.** Your folders as a list or a grid; your photos (Cámara,
  Momentos, Lugares and Personas, where you can name people and merge them);
  videos, streamed from O2; and search, in a folder or the whole account, with
  filters.
- **Music**, streamed from O2, by song, folder, album, artist or genre, with the
  covers inside the songs (or beside them, in their folder) and each song's
  quality: «MP3 320», «ALAC 24/96». It goes on with the iPhone locked.
- **Open documents and whole PDFs** in the iPhone's own viewer (Quick Look). The
  file is downloaded to show it.
- **Save and share.** A file, with the iPhone's share sheet: another app, or
  «Guardar en Archivos» (Save to Files). Or its public link.
- **Upload** the photos, videos and files you choose. Photos go up as the
  originals and show in Cámara. What is already in O2 isn't sent again, and uploads
  wait for Wi‑Fi unless you allow mobile data. If you leave the app they go on for
  as long as iOS lets them, and the rest when you open it again.
- **Tidy up.** Create folders; rename, move and copy; and the trash, to restore,
  delete for good or empty.

What it doesn't do yet: upload or download whole folders, open or change files in
parts, show Lugares on a map, the Actividad panel, ListenBrainz or Movistar
Cloud.

You sign in on O2's own page, with your phone number and the SMS code. The
session stays on the iPhone, its secrets in the keychain. The app asks for your
photos only when you are going to upload them. Besides O2, it only asks GitHub
whether there is a new version.

The first versions have been tried in the simulator more than on real iPhones: if
something goes wrong, tell us in the
[issues](https://github.com/dcarnicer/o2cloud-app/issues), with what «Copiar
diagnóstico» gives you in Ajustes (it has no names, paths or phone number).

### Install it on the iPhone

It isn't on the App Store. Its versions are in the
[releases](https://github.com/dcarnicer/o2cloud-app/releases) tagged `ios-v…`,
apart from the desktop ones, each with an unsigned IPA. An app on your iPhone
signs it and installs it. Add this source to it to see every version there:

```
https://dcarnicer.github.io/o2cloud-app/altstore.json
```

- **[Feather](https://github.com/claration/Feather)**, if you have a signing
  certificate of your own: Sources › Add Source, download the version you want
  and sign it. Keep the identifier, `es.dabi.o2cloud`: with another, iOS takes it
  for a different app, which starts without your session. The app lasts as long as
  the certificate.
- **[AltStore Classic](https://faq.altstore.io/altstore-classic/your-altstore) or
  [SideStore](https://docs.sidestore.io/docs/installation/prerequisites)**, which
  sign it with your Apple account and need a computer the first time. With a free
  account it lasts 7 days: after that the app won't open until it is renewed. They
  try to do it in the background, and you can do it by hand. A free account also
  allows only three apps installed this way at a time. AltStore PAL, the one for
  the European Union, won't do: it only installs apps notarised by Apple.

**It can't update itself:** iOS doesn't allow it. Ajustes says when there is a new
version, and you install it the same way, over the old one. If iOS refuses because
the old one was signed with another certificate or account, delete the old one
first; you will have to sign in again.

## Android

<p align="center"><img src="docs/screenshots/android.png" alt="Cúmulo on three Android phones: Inicio, with the space used (201 GB of 500 GB), the folders and what was added last; Ajustes, with the automatic copy of new photos turned on and up to date; and Música, with the songs, their covers and the quality of each one" width="800"></p>

Cúmulo for Android is the [iPhone](#iphone) app, for O2 Cloud accounts too. It needs
Android 10 or later on a 64-bit phone. It does what the iPhone's does, and this its
own way:

- **New photos go up with the app closed**, if you turn it on in Ajustes: Android
  wakes Cúmulo soon after you take them. It takes only what is in the camera's folder,
  so no chats and no screenshots, and never sends one your account already has.
- **Uploads go on when you leave the app**, with a notification that says how far they
  are.
- **Saving a file** puts it in Descargas (Downloads). Documents and whole PDFs open in
  the app your phone has for them.
- **ALAC songs don't play yet:** Android's web view can't read them. The app says so
  and goes on to the next one.

The session stays on the phone, in the app's own folder, which other apps can't read
and backups leave out. Besides O2, the app only asks GitHub whether there is a new
version.

**It is a first version**, tried in an emulator, also with a real account, but not on a
real phone. Some makers (Xiaomi, Huawei, Samsung, OnePlus…) close apps to save battery:
if photos only go up when you open Cúmulo, take it out of the battery optimisation. If
something goes wrong, tell us in the
[issues](https://github.com/dcarnicer/o2cloud-app/issues), with what «Copiar
diagnóstico» gives you in Ajustes (it has no names, paths or phone number).

### Install it on Android

It isn't on Google Play. On the phone:

1. [Download the `.apk`](https://github.com/dcarnicer/o2cloud-app/releases/download/android-v0.1.0/Cumulo_0.1.0_android.apk).
   It is in its release, tagged `android-v…`, with its `SHA256SUMS.txt`.
2. Open it. The first time, Android asks you to let your browser install apps, and may
   warn that it doesn't know who made it.

**It can't update itself.** Ajustes says when there is a new version, and you install it
the same way, over the old one: nothing is lost.

## Coming from O2 Cloud 0.5.x

Cúmulo 1.0 is the same app under a new name: update from the app («Actualizar y
reiniciar») or install it over the old one, and your settings, transfer queue,
upload library and session carry over. On macOS the app renames itself to
«Cúmulo» in Applications; on Windows the installer replaces «O2 Cloud» (pin it to
the taskbar again); on Linux the `cumulo` package replaces `o2-cloud`. Look for
«Cúmulo», not «O2», in Spotlight, the Start menu or your launcher.

The first run moves the session into the system's keychain, after which a 0.5.x
version can't read it: going back means signing in again. Details for each
system: [Renamed from O2 Cloud](docs/how-it-works.md#renamed-from-o2-cloud).

## Privacy

- **Your files and your session only go to O2.** The app talks to O2 through the
  CLI. Besides O2, it only asks GitHub whether there is a new version (of the
  app, and on Windows and Linux of the CLI), and loads OpenStreetMap's map tiles
  if you open Lugares on the map (OpenStreetMap sees which areas are viewed,
  never your photos; «Lista» shows the places without it). No analytics, no
  telemetry.
- **The session** stays on your computer: its secrets in the system's keychain,
  the rest in the CLI's `auth.json`. The app doesn't store any password.
- **The upload library** (the SHA-256 of what you upload, to spot duplicates) is
  kept in a hidden folder of your own O2 account, `/.o2cloud-gui/`.
- **Bug reports stay with you.** Ajustes › «Crear informe de fallo…» saves a
  `.zip` with the versions, the system and the CLI's latest logs, with file and
  folder names replaced and no keys. Nothing is sent: review it and attach it to
  an issue yourself. See also [`SECURITY.md`](SECURITY.md).

## Documentation

- [Features in detail](docs/features.md)
- [How it works](docs/how-it-works.md): the CLI, files in parts, the queue, the
  session and keychain, known limitations
- [Development](docs/development.md): build, run, test, the UI harness, project
  layout
- [Tested status](docs/tested.md): what has been checked against a real account
- The [iPhone app](IOS.md) and the [Android app](ANDROID.md): how they are made and what
  they still lack (in Spanish)
- [Roadmap](ROADMAP.md) and [pending tests](PENDING_TESTS.md) (in Spanish)
- [Releasing](RELEASING.md)

## Credits

This app would not exist without
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), by
**[Daniel Pérez Fernández (@danielperez9430)](https://github.com/danielperez9430)**,
released under the MIT license. The CLI implements the O2 Cloud/SAPI access,
login, native split uploads, the fast by-ID operations, the linear `ls` and the
file-list cache. Cúmulo is the interface, verification, Photos and
shared-library layer on top of it.

Thanks also for the quick fixes and the detailed work on 0.10–1.2, for the
labels and media commands that power the photo and music views, and for
answering the performance, split-upload and conflict issues that shaped this
client. And for [PR #4](https://github.com/dcarnicer/o2cloud-app/pull/4), where
most of what is new in Cúmulo 1.2 comes from: Inicio and Recientes, editing
people, the map of places, links to files, videos in the viewer and more.

Issues and pull requests are welcome: see
[development.md](docs/development.md#contributing).

## Trademarks

O2 Cloud and Movistar Cloud are trademarks of Telefónica. Cúmulo is an
unofficial client, not affiliated with, endorsed by or supported by Telefónica,
O2, Movistar or Synchronoss. It uses the same unofficial API as the CLI, and the
service can change at any time. Use it only with your own account and in
accordance with the service terms.

## License

The app's code is MIT; see [`LICENSE`](LICENSE). The bundled `o2cloud-cli` is
also MIT, and the map, the icons and the slideshow music have their own
notices: see
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
