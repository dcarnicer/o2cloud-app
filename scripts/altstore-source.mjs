#!/usr/bin/env node
// Write the app source (site/altstore.json) for a published iPhone release,
// from its IPA: the file that Feather, AltStore and SideStore read to offer
// each version. On a Mac (it uses plutil and codesign):
//   node scripts/altstore-source.mjs Cumulo_0.1.0_ios.ipa ios-v0.1.0 ["What's new"]
// AltStore refuses an app whose version, hash or permissions aren't the ones
// its source says, so they are read from the IPA. The versions already in the
// file stay after the new one: the first is the latest for all three, and
// Feather lets you download any of them.
// Format: https://faq.altstore.io/developers/make-a-source
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";

const REPO = "https://github.com/dcarnicer/o2cloud-app";
const SITE = "https://dcarnicer.github.io/o2cloud-app/";
// Feather knows a source by this: with another, whoever has it added would
// have it twice. Never change it.
const IDENTIFIER = "es.dabi.o2cloud.source";
const ICON = `${SITE}img/apple-touch-icon.png`;
const TINT = "#0A64E0";
const OUTPUT = resolve(import.meta.dirname, "../site/altstore.json");

// Every app has these, and AltStore doesn't ask for them.
const COMMON_ENTITLEMENTS = ["application-identifier", "com.apple.developer.team-identifier"];

const plistJson = (args, input) =>
  JSON.parse(execFileSync("plutil", ["-convert", "json", "-o", "-", ...args], { input }));

/** What the source needs to know, from the IPA itself. */
export function readIpa(ipa) {
  const dir = mkdtempSync(join(tmpdir(), "altstore-source-"));
  try {
    execFileSync("unzip", ["-q", ipa, "-d", dir]);
    const apps = readdirSync(join(dir, "Payload")).filter((name) => name.endsWith(".app"));
    if (apps.length !== 1) throw new Error(`${ipa} has ${apps.length} apps, not one`);
    const app = join(dir, "Payload", apps[0]);
    const info = plistJson([join(app, "Info.plist")]);
    // Fails on an unsigned app, which has none.
    const signature = spawnSync("codesign", ["-d", "--entitlements", "-", "--xml", app]);
    const entitlements =
      signature.status === 0 && signature.stdout.length ? plistJson(["-"], signature.stdout) : {};
    const file = readFileSync(ipa);
    return {
      name: info.CFBundleName,
      bundleIdentifier: info.CFBundleIdentifier,
      version: info.CFBundleShortVersionString,
      buildVersion: info.CFBundleVersion,
      minOSVersion: info.MinimumOSVersion,
      size: file.length,
      sha256: createHash("sha256").update(file).digest("hex"),
      entitlements: Object.keys(entitlements)
        .filter((key) => !COMMON_ENTITLEMENTS.includes(key))
        .sort(),
      privacy: Object.fromEntries(
        Object.entries(info).filter(([key]) => /^NS.+UsageDescription/.test(key)),
      ),
    };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** The whole source: `previous` is the one published until now, if any. */
export function altstoreSource(ipa, tag, { previous, notes, date = new Date() } = {}) {
  const app = readIpa(ipa);
  if (tag !== `ios-v${app.version}`) {
    throw new Error(`the tag is ${tag} and the IPA's version is ${app.version}`);
  }
  // GitHub renames an asset with other characters, and the link would break.
  const file = basename(ipa);
  if (!/^[\w.-]+$/.test(file)) throw new Error(`${file} isn't a release asset's name`);

  const version = {
    version: app.version,
    buildVersion: app.buildVersion,
    date: date.toISOString().slice(0, 10),
    ...(notes ? { localizedDescription: notes } : {}),
    downloadURL: `${REPO}/releases/download/${tag}/${file}`,
    size: app.size,
    sha256: app.sha256,
    minOSVersion: app.minOSVersion,
  };
  const older = (previous?.apps[0].versions ?? []).filter((v) => v.version !== app.version);
  return {
    name: app.name,
    identifier: IDENTIFIER,
    subtitle: "O2 Cloud en el iPhone",
    website: SITE,
    iconURL: ICON,
    tintColor: TINT,
    apps: [
      {
        name: app.name,
        bundleIdentifier: app.bundleIdentifier,
        developerName: "dcarnicer",
        subtitle: "Cliente no oficial para O2 Cloud",
        localizedDescription:
          "Tus archivos, fotos y música de O2 Cloud en el iPhone. " +
          "No está afiliado a Telefónica, O2 ni Movistar.",
        iconURL: ICON,
        tintColor: TINT,
        category: "utilities",
        versions: [version, ...older],
        appPermissions: { entitlements: app.entitlements, privacy: app.privacy },
      },
    ],
  };
}

if (process.argv[1] && realpathSync(process.argv[1]) === import.meta.filename) {
  const [ipa, tag, notes] = process.argv.slice(2);
  if (!ipa || !tag) {
    console.error('usage: node scripts/altstore-source.mjs <ipa> <ios-vX.Y.Z> ["What\'s new"]');
    process.exit(1);
  }
  const previous = existsSync(OUTPUT) ? JSON.parse(readFileSync(OUTPUT, "utf8")) : undefined;
  const source = altstoreSource(ipa, tag, { previous, notes });
  writeFileSync(OUTPUT, `${JSON.stringify(source, null, 2)}\n`);
  console.log(`${OUTPUT}: ${source.apps[0].versions.map((v) => v.version).join(", ")}`);
}
