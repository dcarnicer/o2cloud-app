# Releasing Cúmulo

This is the canonical release checklist. Follow it in order so every release is
built, checked and published the same way.

It is the desktop app's. The phones' apps have their own versions, tags and
workflows: see [Releasing the iPhone app](#releasing-the-iphone-app) and
[Releasing the Android app](#releasing-the-android-app).

The pipeline is tag-driven:

```
version bump -> commit to main -> gitleaks green -> annotated tag -> CI
  -> draft release -> checksums -> review -> publish
```

## Signing policy

Unsigned builds are the accepted default. This is a free personal project and
does not buy code-signing certificates or notarization. Do not block a release
on signing.

macOS is signed with the project's own self-signed certificate (free, not
from Apple, not notarized); Windows and Linux are unsigned. Keep the warning
and the bypass instructions in the release body. Signing with Apple or
Authenticode certificates is optional future work, not a release requirement.

The self-signed certificate is not about Gatekeeper, which warns all the same:
macOS ties the Photos permission to the app's signature, and an ad-hoc one
changes with every build, so each update lost it. See
[The macOS signing certificate](#the-macos-signing-certificate).

The in-app updater does not wait for code signing. Its updates are signed with
the app's own updater key (minisign, free), and the app refuses anything not
signed with it; see [The updater signing key](#the-updater-signing-key).

## Rules

- The app version lives in `package.json`, `package-lock.json`,
  `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and
  `src-tauri/tauri.conf.json`. Use the bump script; never edit only one file.
- The tag is `v` + the app version (`0.2.0` -> `v0.2.0`). CI rejects a tag that
  does not match.
- Releases are **drafts created by CI**. Do not upload installers by hand.
- Never move or delete a tag that already has a **published** release. Bump the
  version and publish a new one instead.
- The unsigned warning is expected. Never remove it from the release body
  unless the build is actually signed.
- Keep the bundled CLI pinned until changing it is a deliberate, reviewed
  change (see [Changing the bundled CLI](#changing-the-bundled-cli)).
- Never change `bundle.windows.wix.upgradeCode`
  (`fa59e285-d8c6-5eeb-93d8-d82a57b568c7`, the one Tauri derived from «O2
  Cloud»): it is what lets an `.msi` install of Cúmulo replace the old app
  instead of going next to it. CI refuses any other. Nor the identifier
  (`es.dabi.o2cloud`), the executable's name (`o2cloud-app`) or the macOS
  certificate; see [Renamed from O2 Cloud](#renamed-from-o2-cloud).

## 1. Start from a clean main

```bash
git switch main
git pull --ff-only
git status --short          # must be empty
gh run list --workflow gitleaks --limit 1
```

The latest `gitleaks` run on `main` must be green.

## 2. Bump the version

Pick the next [SemVer](https://semver.org/) version and run:

```bash
npm run release:version -- 0.2.0
```

The script updates the five version files together:

```
package.json
package-lock.json
src-tauri/Cargo.toml
src-tauri/Cargo.lock
src-tauri/tauri.conf.json
```

Check the diff:

```bash
git diff -- package.json package-lock.json \
  src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json
```

All five must show the same version.

## 3. Validate locally

```bash
npm ci
npm run build
sh src-tauri/vendor/fetch-cli.sh   # Cargo wants that folder; nothing if it is there
(cd src-tauri && cargo test --locked)
gitleaks git --redact --no-banner --verbose .
```

`cargo test --locked` is important: it is what CI runs, and it fails if
`Cargo.lock` was not bumped.

Optional macOS universal smoke test:

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
# The repo tracks the universal CLI at src-tauri/bin/macos/o2cloud; CI
# rebuilds it from both official assets.
# Sign as CI does: import the certificate into a keychain in the search list
# (see "The macOS signing certificate"), or use APPLE_SIGNING_IDENTITY=- for
# an ad-hoc build that loses the Photos permission on every rebuild.
APPLE_SIGNING_IDENTITY="O2 Cloud self-signed (dcarnicer)" \
  npm run tauri build -- --target universal-apple-darwin --bundles app,dmg
```

The CI workflow is the source of truth for Windows and Linux; they cannot be
built on macOS.

If the interface changed, refresh the README's screenshots (invented data, never
a real account) and commit `docs/screenshots/` with the release:

```bash
node scripts/ui-harness/docs-shots.mjs
```

## 4. Commit and push

```bash
git add package.json package-lock.json \
  src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json
git commit -m "Release 0.2.0"
git push origin main
```

Wait for the `gitleaks` run on that commit to pass before tagging:

```bash
gh run list --workflow gitleaks --limit 1
```

## 5. Create and push the tag

```bash
git tag -a v0.2.0 -m "Cúmulo 0.2.0"
git push origin v0.2.0
```

Pushing the tag triggers `.github/workflows/release.yml`. It:

1. verifies the tag against all version files, and that the MSI upgrade code
   is still the pinned one;
2. creates the draft release, titled «Cúmulo vX.Y.Z», from
   `.github/release-body.md`;
3. builds macOS universal, Windows x64 and Linux x64;
4. uploads the installers and their updater signatures (`.sig`) to the draft;
5. writes `latest.json` for the in-app updater from those signatures,
   refusing any not made with the app's key;
6. writes and uploads `SHA256SUMS.txt`.

## 6. Watch the workflow

```bash
gh run list --workflow release --limit 1
gh run watch <run-id> --exit-status
gh run view <run-id>
```

Expected jobs:

```
create-release
build (macos-latest, ...)
build (windows-latest, ...)
build (ubuntu-22.04, ...)
updater-json
checksums
```

Expected draft assets, all named in ASCII by `releaseAssetNamePattern`
(`Cumulo_[version]_[arch][setup][ext]`; GitHub would rewrite the «ú» its own
way):

- macOS: `Cumulo_X.Y.Z_universal.dmg` (arm64 + x86_64) and
  `Cumulo_X.Y.Z_universal.app.tar.gz`.
- Windows: `Cumulo_X.Y.Z_x64.msi` and `Cumulo_X.Y.Z_x64-setup.exe`.
- Linux: `Cumulo_X.Y.Z_amd64.AppImage` and `Cumulo_X.Y.Z_amd64.deb`.
- A `.sig` next to the macOS `.app.tar.gz`, both Windows installers and both
  Linux packages.
- `latest.json`.
- `SHA256SUMS.txt`.

That is 11 files plus `latest.json` and `SHA256SUMS.txt`. Up to 0.5.6 they were
`O2.Cloud_X.Y.Z_…` (and the `.msi` had `_en-US`).

All build, `updater-json` and checksum jobs must be green. If one fails, see
[Recovering from a failed run](#recovering-from-a-failed-run).

## 7. Review the draft

Inspect the draft and its assets:

```bash
gh release view v0.2.0 --json isDraft,assets,url
```

Download and verify the checksums:

```bash
mkdir -p "/tmp/o2cloud-v0.2.0"
gh release download v0.2.0 --dir "/tmp/o2cloud-v0.2.0"
cd "/tmp/o2cloud-v0.2.0"

# Linux:
sha256sum -c SHA256SUMS.txt
# macOS:
shasum -a 256 -c SHA256SUMS.txt
```

Every asset must report `OK`.

Add a `## Changes` section at the top of the release notes and keep the
standard sections (downloads, unsigned warning, credits) below it:

```bash
git log --oneline v0.1.0..v0.2.0
```

Smoke-test the installers when possible:

- macOS: mount the `.dmg`, open the app, accept the Gatekeeper prompt, check
  that Settings shows the bundled CLI 2.9.1.
- Windows: install the `.msi` or `-setup.exe`, accept the SmartScreen prompt,
  check the same.
- Linux: run the `.AppImage` or install the `.deb`, check the same.
- If the release changes the CLI: on a Mac logged in with the previous
  release, update from the app and check that the session carries on, and
  whether macOS asks to let `o2cloud` use its `o2cloud-cli` keychain item
  (a new CLI binary is a new signature; see
  [Changing the bundled CLI](#changing-the-bundled-cli)). Say so in the notes
  if it does.
- Re-run the opt-in `live_cli` with the bundled CLI: overwrite a file uploaded
  seconds earlier and confirm it waits for O2 instead of leaving two copies.
- Check `latest.json`: its version is the tag's, and every platform points to
  an asset of this release (`Cumulo_X.Y.Z_…`).
- Check the `.deb`: `dpkg-deb -f Cumulo_X.Y.Z_amd64.deb Package Conflicts
  Replaces Description` gives `cumulo`, `o2-cloud`, `o2-cloud` and «Cliente
  para O2 Cloud y Movistar Cloud»; `dpkg-deb -c` lists
  `usr/share/applications/Cumulo.desktop` and `usr/lib/Cumulo/…`.
- **First Cúmulo release (1.0.0):** before publishing, run the upgrade checks
  from 0.5.6 on each platform in `PENDING_TESTS.md` §38 (they imitate what the
  updater does, so the draft is enough), and again with the real updater once
  it is published.

```bash
gh release download v0.2.0 --pattern latest.json --output - | jq '.version, (.platforms | map_values(.url))'
```

## 8. Publish

For a stable release:

```bash
gh release edit v0.2.0 --draft=false --latest
```

For a prerelease, mark it and do not make it latest:

```bash
gh release edit v0.2.0 --draft=false --prerelease --latest=false
```

Publishing makes the release GitHub's latest, and with it its `latest.json`:
from then on every installed app from 0.2.5 on offers it on startup. A draft
or prerelease is not offered.

## 9. After publishing

- Open the public release URL in a private window and download one asset.
- Confirm the downloaded file matches `SHA256SUMS.txt`.
- Install on each platform and confirm the app lists files and Settings shows
  the CLI version/origin.
- On a machine with the previous release installed, open it: it must offer the
  new version, and «Actualizar y reiniciar» must leave the new version running
  with no second copy of the app.
- Update the release checklist in `PENDING_TESTS.md` if a platform was tested
  for the first time.
- Announce the release with the public URL.

## Recovering from a failed run

### The workflow failed before the release was published

The release is still a draft. If the fix changes code, delete the draft and
the tag, fix on `main`, and recreate the tag:

```bash
gh release delete v0.2.0 --yes
git push --delete origin v0.2.0
git tag -d v0.2.0

# fix, commit and push to main; wait for gitleaks
git tag -a v0.2.0 -m "Cúmulo 0.2.0"
git push origin v0.2.0
```

If the code is correct and only a runner failed, re-run the failed jobs from
the Actions UI or with `gh run rerun <run-id> --failed`. The action replaces
assets with the same names.

Whenever a build asset is replaced, re-run the `checksums` job too; otherwise
`SHA256SUMS.txt` still describes the old file. You can re-run just that job
from the Actions UI, or with
`gh run rerun <run-id> --job <checksums-job-id>`.

### The release was already published

Do not move the tag or replace its assets. Bump the patch version and publish
a new release.

### The version check rejects the tag

The tag does not match the app version, or the five version files disagree.
Delete the tag, fix the version with `npm run release:version -- X.Y.Z`, commit,
push, and recreate the tag.

### A checksum does not match

Do not publish. Delete the draft and re-run the release. If it happens again,
check whether a proxy or download mirror altered the asset.

### CI refuses because a published release already exists

That is intentional: the workflow will not replace assets on a published
release. Bump the version.

## Changing the bundled CLI

The workflow pins `o2cloud` 2.9.1 (JSON schema 2) in three places, all
official release assets checked by SHA-256:

- macOS: the Apple Silicon and Intel archives, combined with `lipo` into one
  universal `bin/macos/o2cloud` (no Intel-only component in the universal app);
- Windows: the `x86_64-pc-windows-msvc` zip;
- Linux: the `x86_64-linux-desktop` archive (`x86_64-unknown-linux-gnu` before
  2.8.0). The step fails if its firm
  glibc needs (not counting weak references) go past Ubuntu 22.04's
  GLIBC_2.35; 2.9.1 needs GLIBC_2.34. Never the `-headless` builds: they have no
  keychain and no login window.

The repo also tracks the universal macOS CLI at `src-tauri/bin/macos/o2cloud`
for local builds; CI rebuilds it the same way.

The CI-only configs `src-tauri/tauri.macos.release.conf.json`,
`tauri.windows.release.conf.json` and `tauri.linux.release.conf.json` select the
CLI that goes into each installer. Keep them in sync when the layout changes.

The CLI keeps the session's secrets in the system's keychain, and the macOS
login keychain lets a program read an item by its code signature. The
official CLI is signed ad hoc on Apple Silicon (its signature is the build's
hash) and not at all on Intel, so to the keychain every new CLI is another
program, and macOS asks for the user's password after each update. CI
therefore signs the bundled universal CLI with the app's certificate under
the fixed identifier `es.dabi.o2cloud.cli` («Sign the bundled o2cloud CLI
(macOS)», after its checksum is checked and before the build seals the
app): one «Permitir siempre» then holds for later CLIs signed alike. Checked
on a Mac on 7 Dec 2026: 2.2.0 and 2.1.0 signed with one identity and that
identifier read the same keychain entry without asking, while the official
2.1.0 asked twice. A CLI from GitHub keeps the official signature, so on
macOS Settings doesn't install CLIs (`cli::MANAGED_UPDATES`): there the CLI
is updated with the app, which is why each CLI release needs an app
release. Local builds (`app.sh`, `tauri dev`) use the
repo's binary, not re-signed.

To change the CLI version:

1. Download the new release's assets and `SHA256SUMS` into an empty
   directory, check them (`shasum -a 256 --ignore-missing -c SHA256SUMS`) and
   their build attestation
   (`gh attestation verify <file> -R danielperez9430/o2cloud-cli`: built by
   the CLI's release workflow from the tag). Update the version and hashes in
   `.github/workflows/release.yml`, and rebuild `src-tauri/bin/macos/o2cloud`
   as in [`docs/development.md`](docs/development.md#building-the-bundled-cli).
   If the release names its files another way, change `asset_name` in
   `src-tauri/src/cli.rs` too: Settings looks for them by name (a test checks
   that both agree).
2. Set `MIN_VERSION` in `src-tauri/src/cli.rs` to the version being bundled:
   the app always requires the latest CLI, so a CLI updated from Settings or
   `O2CLOUD_CLI` that is older isn't used, and Settings offers the update
   (Windows and Linux; on macOS the app release is the update).
   Update `SUPPORTED_MAJOR` when moving to a new major version (Settings only
   offers updates within it).
3. Update the CLI's version and what it brings in
   [`docs/how-it-works.md`](docs/how-it-works.md#the-cli), the commands in
   `docs/development.md`, `LINUX.md` and `WINDOWS.md`, and
   `THIRD_PARTY_NOTICES.md` if licenses or notices changed.
4. Move the iPhone app's CLI to the same version: `TAG` and `COMMIT` in
   `src-tauri/vendor/fetch-cli.sh`, and the patch if it no longer applies (see
   [`src-tauri/vendor/README.md`](src-tauri/vendor/README.md)). Every platform's
   build runs that script, so a patch that fails stops them all.
5. Run the smoke test and a full release build on all three platforms.
6. If the Linux step refuses the new CLI's glibc needs, build it from source
   at its tag on the Ubuntu 22.04 runner instead (as 0.5.x did; see
   [`LINUX.md`](LINUX.md)), or decide to drop Ubuntu 22.04. Document the
   Linux GLIBC requirement either way.

Commit it on `main` before the app's version bump, and release the app
with it.

## If code signing is ever added

This is optional and is not required for a release. When an Apple Developer ID
is available:

1. Add the signing secrets to the repository.
2. Replace the "Import the macOS signing certificate" step with Tauri's own
   `APPLE_CERTIFICATE`/`APPLE_SIGNING_IDENTITY` and the notarization
   variables. A new certificate changes the app's signature, so users grant
   the Photos permission once more.
3. Remove the macOS unsigned warning from `.github/release-body.md`.
4. Test the notarized `.dmg` on a clean Mac.

For Windows, configure Authenticode signing in the Tauri bundle settings and
remove the Windows unsigned warning. Linux packages can be signed separately.

The in-app updater keeps working with code signing; it only needs its own
key (below).

## The macOS signing certificate

Release builds for macOS are signed with a self-signed code-signing
certificate, «O2 Cloud self-signed (dcarnicer)», valid until 2036. It keeps
the app's old name on purpose: a new certificate would change the signature,
and everyone would lose the Photos permission and the CLI keychain's
«Permitir siempre» (it only shows in `codesign -dv`). If it ever changes, do
it with notarization, which changes the signature anyway. Its
signature requirement is `identifier "es.dabi.o2cloud" and certificate leaf =
H"c3dcfb53…"`, the same for every build, so the Photos permission survives
updates (an ad-hoc signature is the build's hash). The hardened runtime is on,
and `src-tauri/Entitlements.plist` declares the Photos library access it
needs.

- Certificate and key: `~/.tauri/o2cloud-app-macos-signing.p12` (and the
  certificate alone as `.cert.pem`) on the release Mac. The password is in the
  Keychain as «O2 Cloud macOS signing certificate password» (service
  `o2cloud-app macOS signing certificate password`).
- CI reads `MACOS_SIGNING_CERTIFICATE` (the `.p12` in base64) and
  `MACOS_SIGNING_CERTIFICATE_PASSWORD`, imports them into a temporary keychain
  and signs with `APPLE_SIGNING_IDENTITY`. Not `APPLE_CERTIFICATE`: Tauri only
  takes Apple certificates from it. `create-release` fails at once if either
  secret is missing.
- **Keep a backup** with the updater key. A new certificate means a new
  signature: everyone grants the Photos permission once more.

To set the secrets again:

```bash
base64 -i ~/.tauri/o2cloud-app-macos-signing.p12 | tr -d '\n' \
  | gh secret set MACOS_SIGNING_CERTIFICATE
security find-generic-password -s "o2cloud-app macOS signing certificate password" -w \
  | tr -d '\n' | gh secret set MACOS_SIGNING_CERTIFICATE_PASSWORD
```

Check a build's signature (step 7):

```bash
codesign -d -r- "/Volumes/Cúmulo/Cúmulo.app"     # … certificate leaf = H"c3dcfb53…"
codesign -d --entitlements - "/Volumes/Cúmulo/Cúmulo.app"   # photos-library
```

## The updater signing key

The app (0.2.5 and later) installs an update only if it is signed with the
private key whose public half is `plugins.updater.pubkey` in
`src-tauri/tauri.conf.json`.

- Private key: `~/.tauri/o2cloud-app-updater.key` on the release Mac. Its
  password is in the macOS Keychain as «O2 Cloud updater signing key
  password» (service `o2cloud-app updater key password`).
- CI reads both from the repository secrets `TAURI_SIGNING_PRIVATE_KEY` (the
  key file's contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The
  `create-release` job fails at once if either is missing.
- **Keep a backup of the key and its password** (a password manager). If the
  key is lost, installed apps can never be updated again from the app: a new
  key means a new `pubkey`, which only a manual install brings.
- Never commit the private key. The public key is meant to be public.

To set or replace the secrets:

```bash
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/o2cloud-app-updater.key
security find-generic-password -s "o2cloud-app updater key password" -w \
  | tr -d '\n' | gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD
```

Local release builds with the release configs need the same two variables:

```bash
export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/o2cloud-app-updater.key)"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(security find-generic-password -s "o2cloud-app updater key password" -w)"
```

## Renamed from O2 Cloud

The app was «O2 Cloud» up to 0.5.6 and is «Cúmulo» from 1.0.0. A 0.5.x install
may update straight to any later release, so what moves it to the new name
stays in every release (the full reasoning is in `design/renombre/PLAN.md`):

| Piece | Where | Why |
| --- | --- | --- |
| `productName` «Cúmulo», «Cumulo» on Linux | `tauri.conf.json`, `tauri.linux.conf.json` | A `.deb` package name can't have a «ú»; `linux/cumulo.desktop` shows «Cúmulo» in the launcher |
| MSI `upgradeCode` `fa59e285-…` | `tauri.conf.json` (CI checks it) | Tauri derives it from the name; with the old one the `.msi` upgrades «O2 Cloud» in place |
| NSIS post-install hook | `src-tauri/windows/hooks.nsh` | The NSIS installer doesn't see «O2 Cloud» under another name: the hook uninstalls it silently (keeping the app data) and creates the Start menu shortcut that update mode skips |
| `Conflicts`/`Replaces: o2-cloud` | `tauri.linux.conf.json` | The `.deb` package goes from `o2-cloud` to `cumulo`; both ship `/usr/bin/o2cloud-app` |
| Self-rename at start | `src-tauri/src/rename.rs` | The macOS updater keeps the bundle's path: the new app renames `O2 Cloud.app` to `Cúmulo.app` and opens it again |
| `releaseAssetNamePattern` | `release.yml` | ASCII asset names; `latest.json` follows them |

What stays: the identifier `es.dabi.o2cloud` (data folder, WebView storage,
Photos permission, keychain items), the executable `o2cloud-app` (the `.deb`
update restarts `/usr/bin/o2cloud-app`), the CLI and its keychain item, the
certificate, the updater key and endpoint, the `o2cloud.*` `localStorage` keys
(`o2cloud.resumeQueueAfterUpdate` carries the queue across the update) and the
`/.o2cloud-gui` folder in the account.

## Releasing the iPhone app

The iPhone app is released apart from the desktop one, from this same
repository, with `.github/workflows/ios.yml`. CI builds an **unsigned** IPA, which
Feather signs with each user's certificate, and AltStore or SideStore with their
Apple account, so there are no certificates and no secrets here.

- **Until the iPhone app is merged into `main`, release it from the `ios` branch.**
  The run uses the workflow of the tagged commit, so nothing else has to be in
  `main`; only `site/altstore.json` goes there (step 5), because Pages deploys
  from it.
- Its version lives only in `src-tauri/tauri.ios.conf.json`, and
  `npm run release:version` doesn't touch it. It is `X.Y.Z` and nothing else: iOS
  takes no `-beta.1`.
- The tag is `ios-v` + that version (`0.1.0` -> `ios-v0.1.0`). CI rejects any
  other. `release.yml` only runs for tags that start with `v`.
- It is **never «latest»**. The desktop updater reads `latest.json` from this
  repository's latest release: were it an iPhone one, no desktop app would find an
  update until the next desktop release. So CI makes the draft a prerelease, which
  GitHub never takes for the latest, and only [publishing it](#4-publish), with
  `--latest=false`, takes that mark off. (0.1.0 and 0.2.0 stayed prereleases.)
- Publish only the IPA CI built. One built on a Mac has the paths of its user's
  folder inside and, if signed, the team and the provisioning profile.

### 1. Bump the version

On a clean `ios` with `gitleaks` green, as in
[step 1](#1-start-from-a-clean-main), change `version` in
`src-tauri/tauri.ios.conf.json`. Every build that people install needs a new
one: Feather and AltStore tell versions apart by it. The next iPhone build on a
Mac writes it in `src-tauri/gen/apple/o2cloud-app_iOS/Info.plist` too: commit
both. The welcome says how much the app takes and how much O2's own does
(`src-ios/main.ts`; where from, in `IOS.md`): look at both again. Then:

```bash
npm ci
npm run build:ios
npm run test:web
git add src-tauri/tauri.ios.conf.json src-tauri/gen/apple/o2cloud-app_iOS/Info.plist
git commit -m "Release iPhone 0.1.0"
git push origin ios
```

To check that CI can build it before there is a tag, run the workflow by hand: it
builds and checks the IPA, and publishes nothing. GitHub only offers it once
`ios.yml` is in `main`.

```bash
gh workflow run ios.yml --ref ios
```

### 2. Create and push the tag

With `gitleaks` green on that commit:

```bash
git tag -a ios-v0.1.0 -m "Cúmulo para iPhone 0.1.0"
git push origin ios-v0.1.0
gh run list --workflow ios --limit 1
gh run watch <run-id> --exit-status
```

The workflow:

1. verifies the tag against the version;
2. builds `Cumulo_X.Y.Z_ios.ipa` with Xcode 27, unsigned;
3. checks it: the identifier, the version and the minimum iOS; no extensions, no
   provisioning profile, no development team, and no paths of the runner's user
   folder;
4. creates the draft, marked as a prerelease to be safe, with the IPA and
   `SHA256SUMS.txt`.

If it fails, delete the tag (and the draft, if there is one), fix and tag again,
as in [Recovering from a failed run](#recovering-from-a-failed-run).

### 3. Review the draft

```bash
mkdir -p /tmp/cumulo-ios-v0.1.0
gh release download ios-v0.1.0 --dir /tmp/cumulo-ios-v0.1.0
cd /tmp/cumulo-ios-v0.1.0
shasum -a 256 -c SHA256SUMS.txt
unzip -l Cumulo_0.1.0_ios.ipa     # one app, no PlugIns, no embedded.mobileprovision
```

Install that IPA on an iPhone with Feather, AltStore Classic or SideStore, over
the previous version if there is one, and go through its section in
`PENDING_TESTS.md`: another certificate signs it, and the keychain and the saved
session depend on that. Add a `## Changes` section at the top of the notes.

### 4. Publish

```bash
gh release edit ios-v0.1.0 --draft=false --prerelease=false --latest=false
```

Then, at once, check that the desktop updater still finds its own:

```bash
gh api repos/dcarnicer/o2cloud-app/releases/latest --jq .tag_name     # a v… tag
curl -fsSL https://github.com/dcarnicer/o2cloud-app/releases/latest/download/latest.json | jq .version
```

If it isn't a `v…` tag, mark the iPhone's as a prerelease again
(`gh release edit ios-v0.1.0 --prerelease`) before anything else.

The installed iPhone apps look at the `ios-v…` releases and say so in Ajustes.

### 5. Update the app source

`site/altstore.json` is what tells Feather, AltStore and SideStore about a new
version. Do it after publishing, never before: its link to the IPA has to work.
On a Mac, on `ios`, with the IPA downloaded from the release:

```bash
node scripts/altstore-source.mjs /tmp/cumulo-ios-v0.1.0/Cumulo_0.1.0_ios.ipa \
  ios-v0.1.0 "Qué cambia, en una o dos frases."
git diff site/altstore.json
git add site/altstore.json
git commit -m "App source: iPhone 0.1.0"
git push origin ios
```

Then take that same file to `main`, and nothing else:

```bash
git switch main
git pull --ff-only
git checkout ios -- site/altstore.json
git commit -m "App source: iPhone 0.1.0"
git push origin main
```

The script reads the version, size, hash, minimum iOS and permissions from the
IPA (AltStore refuses an app that doesn't match its source) and keeps the
previous versions below. The push to `main` deploys the site (`pages.yml`).
Check it:

```bash
gh run list --workflow pages --limit 1
curl -fsSL https://dcarnicer.github.io/o2cloud-app/altstore.json | jq '.apps[0].versions[0]'
curl -fsSIL "$(jq -r '.apps[0].versions[0].downloadURL' site/altstore.json)" | grep -i '^content-length'
```

People add that address, `https://dcarnicer.github.io/o2cloud-app/altstore.json`,
in Feather, AltStore or SideStore, under Sources. In Feather, opening
`feather://source/https://dcarnicer.github.io/o2cloud-app/altstore.json` on the
iPhone adds it. Neither the address nor the source's `identifier` can change:
whoever has it added would stop getting versions.

## Releasing the Android app

As the iPhone's, apart from the desktop one and never «latest». CI
(`.github/workflows/android.yml`) builds an **unsigned** APK and checks it; the
release Mac signs it, because the key never leaves it, and creates the release.

- **Until the Android app is merged into `main`, release it from the `android`
  branch.** The run uses the workflow of the tagged commit.
- Its version lives only in `src-tauri/tauri.android.conf.json`. It is `X.Y.Z` and
  nothing else. The tag is `android-v` + that version. Android refuses to install a
  version older than the one it has.
- Publish only the APK CI built. One built on a Mac has the paths of its user's
  folder inside.

### The Android signing key

Android only updates an app with another signed with the same key. **If it is lost,
nobody can update: everyone has to uninstall the app and start again.**

- Private key: `~/.tauri/cumulo-android-signing.p12` on the release Mac, alias
  `cumulo`. Its password is in the macOS Keychain (service `cumulo android signing
  key password`).
- **Keep a backup of both** (a password manager). They aren't in GitHub.
- What it is known by is in `scripts/android-sign.sh`, which refuses to sign with
  any other: SHA-256
  `953ab80801052c756b684df241a1ea1396a60c3bc8183fe28c2b36ae1d3b855f`.
- Its certificate says `CN=Cumulo` and nothing else: it is public, in every APK.

### Steps

1. On a clean `android`, change `version` in `src-tauri/tauri.android.conf.json`, and
   try `node scripts/android-sim/sim.mjs build release` in the emulator
   (`scripts/android-sim/README.md`): what Android cuts from the published build is
   only seen there. Then:

   ```bash
   npm run build:ios
   npm run test:web
   git commit -am "Release Android 0.1.0"
   git push origin android
   ```

2. With `gitleaks` green on that commit:

   ```bash
   git tag -a android-v0.1.0 -m "Cúmulo para Android 0.1.0"
   git push origin android-v0.1.0
   gh run list --workflow android --limit 1
   gh run watch <run-id> --exit-status
   ```

3. Take the APK and sign it:

   ```bash
   mkdir -p /tmp/cumulo-android-v0.1.0
   gh run download <run-id> --name android-unsigned --dir /tmp/cumulo-android-v0.1.0
   scripts/android-sign.sh /tmp/cumulo-android-v0.1.0/Cumulo_0.1.0_android-unsigned.apk
   ```

4. Install it in a phone or an emulator, over the previous version if there is one,
   and open it.

5. Write the notes and create the draft. A prerelease, which GitHub never takes for
   the latest:

   ```bash
   cd /tmp/cumulo-android-v0.1.0
   gh release create android-v0.1.0 Cumulo_0.1.0_android.apk SHA256SUMS.txt \
     --repo dcarnicer/o2cloud-app --verify-tag --draft --prerelease --latest=false \
     --title "Cúmulo para Android 0.1.0" --notes-file notes.md
   ```

6. Publish it, and check at once that the desktop updater still finds its own, as in
   the iPhone's [step 4](#4-publish):

   ```bash
   gh release edit android-v0.1.0 --draft=false --latest=false
   gh api repos/dcarnicer/o2cloud-app/releases/latest --jq .tag_name     # a v… tag
   ```

7. The READMEs and the website link straight to the APK (GitHub's search of releases
   doesn't show the files). On `main`, and then on `android`:

   ```bash
   sed -i '' -E 's#android-v[0-9.]+/Cumulo_[0-9.]+_android#android-v0.1.0/Cumulo_0.1.0_android#' \
     README.md README.es.md site/index.html
   ```

The installed Android apps look at the `android-v…` releases and say so in Ajustes.

## Checklist

Copy this into the release pull request or issue:

```
- [ ] main is clean and the latest gitleaks run is green
- [ ] npm run release:version -- X.Y.Z (five files match)
- [ ] npm run build
- [ ] cargo test --locked
- [ ] docs/screenshots/ refreshed if the interface changed (docs-shots.mjs)
- [ ] commit "Release X.Y.Z" pushed to main
- [ ] gitleaks green on that commit
- [ ] annotated tag vX.Y.Z pushed
- [ ] create-release (MSI upgrade code check included), three builds,
      updater-json and checksums are green
- [ ] assets named Cumulo_X.Y.Z_… (ASCII), 11 + latest.json + SHA256SUMS.txt
- [ ] SHA256SUMS.txt downloaded and verified
- [ ] latest.json has this version and points to this release's assets
- [ ] .deb: Package cumulo, Conflicts/Replaces o2-cloud
- [ ] 1.0.0 only: upgrade from 0.5.6 checked on each platform (PENDING_TESTS.md §38)
- [ ] draft notes have a Changes section and the standard warnings
- [ ] installers smoke-tested on macOS, Windows and Linux when available
- [ ] release published (not draft), prerelease flag if needed
- [ ] public download and checksum verified
- [ ] PENDING_TESTS.md updated
```

For an iPhone release:

```
- [ ] ios is clean and the latest gitleaks run is green
- [ ] version changed in src-tauri/tauri.ios.conf.json, commit pushed to ios
- [ ] annotated tag ios-vX.Y.Z pushed; the ios run is green
- [ ] draft: Cumulo_X.Y.Z_ios.ipa and SHA256SUMS.txt, verified
- [ ] IPA installed with Feather, AltStore or SideStore, over the previous version
- [ ] draft notes have a Changes section
- [ ] published with --latest=false; releases/latest is still the desktop's
- [ ] site/altstore.json regenerated from the published IPA, taken to main and
      deployed
- [ ] PENDING_TESTS.md updated
```
