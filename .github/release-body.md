A native desktop client for **O2 Cloud / Movistar Cloud** (Telefónica España),
built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## Changes

**1.0.0** moves the app to the o2cloud CLI 2.x and redesigns it.

- **A new design**, in a light and a dark theme (Automático, Claro or
  Oscuro, in Ajustes). It has:
  - one top bar, with Inicio and Recientes;
  - a grid or a list for files;
  - a selection bar with every action;
  - Cámara as a timeline, by year, month or day.
- **People in O2 itself.** People are named, merged («Es la misma
  persona que…») and corrected («Es otra persona…», «No es esta
  persona», «Usar como foto principal») as on O2's website. Each person
  shows their face.
- **Places map.** Nearby places are grouped. Each place shows its cover
  photo, and a card opens its photos or a slideshow.
- **Videos play in the viewer.** They stream from O2: nothing is saved.
- **Enlaces compartidos** lists links to files too, with their pictures.
  Several can be copied or removed at once.
- **Papelera** shows what it is doing, keeps what failed and says why, and
  shows the days left before O2 deletes each item.
- **Faster.** Fewer CLI calls per action, people and media kept for a
  moment, and files moved to the trash in batches.
- **CLI 2.2.1.** Bundled and required.

## Downloads

- **macOS** — universal `.dmg` for Apple Silicon and Intel (macOS 10.15 or later).
- **macOS (portable)** — `.app.tar.gz` archive with the same universal app.
- **Windows** — x64 `.msi` or NSIS `.exe` installer.
- **Linux** — x64 `.AppImage` or `.deb` package.

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 2.2.1 CLI is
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
