A native desktop client for **O2 Cloud / Movistar Cloud** (Telefónica España),
built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## Changes

- **Papelera:** the sidebar lists O2's trash and restores, deletes for good
  or empties it (o2cloud CLI 1.7.0, bundled and required). Folders in the
  trash still count toward O2's limit of about 10,000 folders an account.
- **Organize and find:** «Renombrar…» and «Mover a…» from the selection's
  menu; Enter in the search box searches the whole account; «Compartir
  enlace…» and «Enlaces compartidos» for public links.
- **Subir carpeta como .zip:** a folder goes up as one `.zip`, using no
  folders from O2's limit. The app makes the zip itself (fast: photos and
  videos aren't compressed again), keeps it until it's in O2, and resumes
  its parts when O2 answers 504 at the end of a big part.
- **Folder uploads:** leave out what O2 always rejects (`.tmp`, FrontPage's
  `_vti_cnf`) and, by default, folders with nothing to upload; go into a
  folder already in O2 whatever the encoding of its accents, instead of
  making a twin; and say in Spanish why O2 refused a file (`MED-1050`,
  `MED-1000`) or a new folder (`FOL-1035`, the folder limit).
- Transfers that may pass are tried again for longer (up to about 45
  minutes), and a zip keeps the O2 session alive while it's made.

## Downloads

- **macOS** — universal `.dmg` for Apple Silicon and Intel (macOS 10.15 or later).
- **macOS (portable)** — `.app.tar.gz` archive with the same universal app.
- **Windows** — x64 `.msi` or NSIS `.exe` installer.
- **Linux** — x64 `.AppImage` or `.deb` package.

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 1.7.0 CLI is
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
