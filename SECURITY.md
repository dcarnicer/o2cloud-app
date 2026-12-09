# Security

## Reporting a vulnerability

Please do not open a public issue with session cookies, `auth.json`, tokens,
passwords, personal file names or O2 account details. Use GitHub's private
security advisory for this repository, or contact the maintainer directly.

## How authentication works

The app does not store your O2 password. The bundled `o2cloud` CLI performs the
OAuth/SMS flow, or accepts the session cookies from the app's own login window,
and stores the session: since CLI 2.0 (Cúmulo 1.0) its secrets go to the
system's keychain (macOS Keychain, Windows Credential Manager, or the Secret
Service on Linux) and the rest to the CLI's config directory (`auth.json`,
readable only by your user). With `O2CLOUD_KEYCHAIN=0`, or where there is no
keychain, all of it stays in `auth.json`. The app calls the CLI as a subprocess
and never logs the session cookies. More in
[`docs/how-it-works.md`](docs/how-it-works.md#session-and-keychain).

Settings › «Crear informe de fallo…» makes a `.zip` for bug reports with file
and folder names replaced and no keys; nothing is sent. Review it before
attaching it to an issue.

The O2 Cloud SAPI used by the CLI is unofficial. Telefónica can change it at
any time; a broken session or API is not a vulnerability in this app.

## Scope

Cúmulo is a personal, unofficial client. It is not affiliated with, endorsed
by or supported by Telefónica, O2, Movistar or Synchronoss. Use it only with your
own account and in accordance with the service terms.
