A native desktop client for **O2 Cloud / Movistar Cloud** (Telefónica España),
built with Tauri 2 and backed by
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli).

## Changes

- **CLI 2.2.0.** Bundled and required; CLI 1.x is no longer supported.
  The app reads the CLI's new JSON (schema 2). Nothing changes on screen,
  but retries and O2's refusals are now told by O2's own status and error
  codes rather than by the text of a message.
- **The session moves to the system's keychain.** The first time this
  version runs, the CLI moves the session's secrets from its `auth.json` into the
  macOS Keychain, the Windows Credential Manager or the Secret Service on
  Linux (GNOME Keyring, KWallet); no new login is needed. After that,
  **0.5.x can't read the session**: going back to it means logging in
  again. On macOS the bundled CLI is now signed with the app's
  certificate, so the keychain lets it in across updates: macOS may ask
  once for your password («Permitir siempre»), not after every update. To
  keep the session in `auth.json` instead (a NAS, a
  server, jobs with no desktop), set `O2CLOUD_KEYCHAIN=0`.
- **Stopping transfers cleanly.** Pausing, removing a job or quitting
  asks the CLI to stop (it ends its output as cancelled) and only kills
  it after 3 seconds.
- **«Sincronizar carpeta…» respects the upload speed limit**, which it
  had been left without.
- **Fixes.** A session that expired, or a conflict that showed up, after
  a retry marked the job as failed instead of waiting for the login or
  asking; the Papelera failed to list when O2 didn't say its size.
- **Linux:** the bundled CLI is now the official build, which runs on
  Ubuntu 22.04 and later.

## Downloads

- **macOS** — universal `.dmg` for Apple Silicon and Intel (macOS 10.15 or later).
- **macOS (portable)** — `.app.tar.gz` archive with the same universal app.
- **Windows** — x64 `.msi` or NSIS `.exe` installer.
- **Linux** — x64 `.AppImage` or `.deb` package.

The [`o2cloud`](https://github.com/danielperez9430/o2cloud-cli) 2.2.0 CLI is
included with every installer, so the app works without a separate CLI install.
The app still accepts a newer 2.x CLI from Settings or `O2CLOUD_CLI`.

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
