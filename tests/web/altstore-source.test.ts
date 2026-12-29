import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { altstoreSource } from "../../scripts/altstore-source.mjs";

// Reads the IPA with plutil and codesign, which only macOS has.
const options = { skip: process.platform !== "darwin" };
const dir = mkdtempSync(join(tmpdir(), "altstore-source-test-"));
after(() => rmSync(dir, { recursive: true, force: true }));

const date = new Date("2027-01-15T12:00:00Z");

function plist(file: string, values: Record<string, unknown>) {
  writeFileSync(file, JSON.stringify(values));
  execFileSync("plutil", ["-convert", "binary1", file]);
}

/** An IPA like the workflow's; with `entitlements`, signed ad hoc with them. */
function makeIpa(version: string, entitlements?: Record<string, unknown>) {
  const root = mkdtempSync(join(dir, "ipa-"));
  const app = join(root, "Payload", "Cúmulo.app");
  mkdirSync(app, { recursive: true });
  plist(join(app, "Info.plist"), {
    CFBundleExecutable: "Cúmulo",
    CFBundleIdentifier: "es.dabi.o2cloud",
    CFBundleName: "Cúmulo",
    CFBundlePackageType: "APPL",
    CFBundleShortVersionString: version,
    CFBundleVersion: `${version}.7`,
    MinimumOSVersion: "17.0",
    NSPhotoLibraryAddUsageDescription: "Guarda en Fotos.",
  });
  if (entitlements) {
    copyFileSync("/usr/bin/true", join(app, "Cúmulo"));
    const file = join(root, "entitlements.plist");
    plist(file, entitlements);
    execFileSync("plutil", ["-convert", "xml1", file]);
    execFileSync("codesign", ["--force", "--sign", "-", "--entitlements", file, app], {
      stdio: "ignore",
    });
  } else {
    writeFileSync(join(app, "Cúmulo"), "not signed");
  }
  const ipa = join(root, `Cumulo_${version}_ios.ipa`);
  execFileSync("zip", ["-qr", ipa, "Payload"], { cwd: root });
  return ipa;
}

test("the source says what the IPA is", options, () => {
  const ipa = makeIpa("0.1.0");
  const source = altstoreSource(ipa, "ios-v0.1.0", { date, notes: "La primera." });
  const file = readFileSync(ipa);
  const [app] = source.apps;
  assert.equal(source.identifier, "es.dabi.o2cloud.source");
  assert.equal(source.iconURL, app.iconURL);
  assert.equal(app.name, "Cúmulo");
  assert.equal(app.bundleIdentifier, "es.dabi.o2cloud");
  assert.deepEqual(app.versions, [
    {
      version: "0.1.0",
      buildVersion: "0.1.0.7",
      date: "2027-01-15",
      localizedDescription: "La primera.",
      downloadURL:
        "https://github.com/dcarnicer/o2cloud-app/releases/download/ios-v0.1.0/Cumulo_0.1.0_ios.ipa",
      size: file.length,
      sha256: createHash("sha256").update(file).digest("hex"),
      minOSVersion: "17.0",
    },
  ]);
  assert.deepEqual(app.appPermissions, {
    entitlements: [],
    privacy: { NSPhotoLibraryAddUsageDescription: "Guarda en Fotos." },
  });
});

test("a signed app's entitlements are listed, but not the ones every app has", options, () => {
  const ipa = makeIpa("0.1.0", {
    "application-identifier": "ABCDE12345.es.dabi.o2cloud",
    "com.apple.developer.team-identifier": "ABCDE12345",
    "keychain-access-groups": ["ABCDE12345.es.dabi.o2cloud"],
    "com.apple.developer.siri": true,
  });
  const [app] = altstoreSource(ipa, "ios-v0.1.0", { date }).apps;
  assert.deepEqual(app.appPermissions.entitlements, [
    "com.apple.developer.siri",
    "keychain-access-groups",
  ]);
  assert.equal("localizedDescription" in app.versions[0], false);
});

test("the new version goes first, once, and the older ones stay", options, () => {
  const first = altstoreSource(makeIpa("0.1.0"), "ios-v0.1.0", { date });
  const second = makeIpa("0.2.0");
  const versions = (source: typeof first) => source.apps[0].versions.map((v) => v.version);
  const source = altstoreSource(second, "ios-v0.2.0", { date, previous: first });
  assert.deepEqual(versions(source), ["0.2.0", "0.1.0"]);
  const again = altstoreSource(second, "ios-v0.2.0", { date, previous: source });
  assert.deepEqual(versions(again), ["0.2.0", "0.1.0"]);
});

test("another version's tag, or a name GitHub would change, is refused", options, () => {
  const ipa = makeIpa("0.1.0");
  assert.throws(() => altstoreSource(ipa, "ios-v0.2.0"), /ios-v0\.2\.0.*0\.1\.0/);
  assert.throws(() => altstoreSource(ipa, "v0.1.0"), /v0\.1\.0/);
  const accented = join(dir, "Cúmulo.ipa");
  copyFileSync(ipa, accented);
  assert.throws(() => altstoreSource(accented, "ios-v0.1.0"), /Cúmulo\.ipa/);
});
