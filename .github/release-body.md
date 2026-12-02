A native desktop client for **O2 Cloud / Movistar Cloud** (Telefónica España),
built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## Changes

- **o2cloud CLI 1.8.1, bundled and required.** When O2 doesn't answer at
  the end of a big part (a `504`) but stores it anyway, the CLI now waits
  for it to show up instead of failing. The app gives the CLI that time
  and says so on the row («esperando a que aparezca»), instead of taking
  the wait for a stalled transfer. If the part doesn't show up, the next
  try waits at least 10 minutes, so it isn't sent twice.
- **Folder uploads check the folder limit first.** An O2 account holds
  10,000 folders, and those in the trash count. A folder upload that
  needs more than there is room for no longer starts and stops half done.
  It says how many folders it needs and how many the account has, and
  suggests uploading it as a .zip.
- **Vaciar papelera** says what O2 couldn't delete, and why. The CLI
  (1.7.1) now deletes on its own what O2's «empty» leaves behind.
- **Cámara holds everything from a photo sync:** what the phone app syncs
  and what was uploaded from Photos, whatever the names (a `@…_story_…`
  photo was left out before). Uploads from Photos always go to the root
  with it, whatever folder is open. Other videos put in the root folder
  stay in the root.
- **Copiar a…:** copies files to another folder on O2's side, without
  downloading them. A copy in the same folder is named «nombre (copia)».
- **Ajustes › Crear informe de fallo…:** saves the CLI's report for a bug
  report as a .zip. It has file and folder names replaced and no keys, and
  is sent nowhere.

## Downloads

- **macOS** — universal `.dmg` for Apple Silicon and Intel (macOS 10.15 or later).
- **macOS (portable)** — `.app.tar.gz` archive with the same universal app.
- **Windows** — x64 `.msi` or NSIS `.exe` installer.
- **Linux** — x64 `.AppImage` or `.deb` package.

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 1.8.1 CLI is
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
