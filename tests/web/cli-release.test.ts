import assert from "node:assert/strict";
import { test } from "node:test";
import { cliReleaseText, installable } from "../../src/cli-release.ts";

const url = "https://github.com/danielperez9430/o2cloud-cli/releases/download/v2.8.1/o2cloud.tar.gz";

test("offers a newer CLI with this system's file", () => {
  const release = { current: "2.8.0", latest: "2.8.1", update_available: true, asset_url: url };
  assert.equal(installable(release), true);
  assert.equal(cliReleaseText(release), "Hay una versión nueva: 2.8.1 (actual: 2.8.0).");
});

test("a newer CLI without this system's file isn't «al día»", () => {
  // CLI 2.8.0 renamed its Linux files: the app looked for the old name.
  const release = { current: "2.7.1", latest: "2.8.0", update_available: true, asset_url: null };
  assert.equal(installable(release), false);
  const text = cliReleaseText(release);
  assert.match(text, /^Hay una versión nueva, la 2\.8\.0 \(actual: 2\.7\.1\), pero no se puede instalar/);
  assert.doesNotMatch(text, /al día/);
});

test("says it is up to date only when it is", () => {
  const same = { current: "2.8.0", latest: "2.8.0", update_available: false, asset_url: url };
  assert.equal(installable(same), false);
  assert.equal(cliReleaseText(same), "Estás al día (2.8.0). Última publicada: 2.8.0.");
  const none = { current: "2.8.0", latest: null, update_available: false, asset_url: null };
  assert.equal(cliReleaseText(none), "No se pudo determinar la última versión.");
});
