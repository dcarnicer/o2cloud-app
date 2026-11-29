A native desktop client for **O2 Cloud / Movistar Cloud** (Telefónica España),
built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## Changes

- **The transfer queue survives closing the app.** Every upload and download
  is saved as a job and, on the next start, the queue carries on by itself
  where it was: a big file resumes from the parts already in O2, a folder
  skips what's already there, a folder download continues. Uploads run one at
  a time and downloads one at a time, side by side, in the order they were
  added.
- **Manage it from Transferencias:** «Pausar»/«Reanudar» everything,
  «Cancelar» what is running, «Quitar» anything still queued, «Reintentar» a
  failed job (also after a restart) or all of them, and see the whole queue,
  not just the next three.
- **Nothing left half-uploaded:** cancelling or removing an upload of a big
  file in parts takes the parts it had already sent to O2's trash. Parts that
  were there before, parts another job may resume from and a file that did
  finish are never touched.
- An upload from a disk that isn't connected waits for it instead of failing;
  an O2 session that ends pauses the queue until you log in again.
- Updating the app no longer waits for transfers to end: the queue pauses for
  the restart and carries on after it.
- A folder that can't be read to the end (a disk that went away mid-upload)
  now says how many files were never tried, and «Reintentar» uploads them.
- **o2cloud CLI 1.6.0** bundled and required: a big file with a part in
  O2 twice (a cut upload sent it again) resumes from the oldest copy and the
  extra copy goes to the trash, instead of refusing to go on; a folder O2
  keeps with no name (made with only emoji) no longer breaks every listing
  and shows as «(sin nombre)».
- Includes everything from 0.3.x (retry failed transfers, previews, Música by
  album, CLI 1.5.1) and 0.2.x.

## Downloads

- **macOS** — universal `.dmg` for Apple Silicon and Intel (macOS 10.15 or later).
- **macOS (portable)** — `.app.tar.gz` archive with the same universal app.
- **Windows** — x64 `.msi` or NSIS `.exe` installer.
- **Linux** — x64 `.AppImage` or `.deb` package.

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 1.6.0 CLI is
included with every installer, so the app works without a separate CLI install.
The app still accepts a newer CLI from Settings or `O2CLOUD_CLI`.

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
and released under the MIT license. This desktop app is an independent GUI
layer and is not affiliated with O2 or Telefónica.

See
[THIRD_PARTY_NOTICES.md](https://github.com/dcarnicer/o2cloud-app/blob/main/THIRD_PARTY_NOTICES.md)
for license details.
