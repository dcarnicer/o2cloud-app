// The name a download is saved under (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { safeDownloadName } from "../../src/download-name.ts";

test("a remote name stays one file name on every system", () => {
  for (const windows of [false, true]) {
    assert.equal(safeDownloadName("foto.jpg", windows), "foto.jpg");
    // Joined to the chosen folder, these would name a file somewhere else.
    assert.equal(safeDownloadName("../../escape.txt", windows), ".._.._escape.txt");
    assert.equal(safeDownloadName("a/b.txt", windows), "a_b.txt");
    assert.equal(safeDownloadName("/etc/passwd", windows), "_etc_passwd");
    assert.equal(safeDownloadName("..", windows), "_");
    assert.equal(safeDownloadName(".", windows), "_");
    assert.equal(safeDownloadName("", windows), "_");
    assert.equal(safeDownloadName("a\u0000b", windows), "a_b");
  }
});

test("macOS and Linux keep what only Windows rejects", () => {
  assert.equal(safeDownloadName("video: final?.mp4", false), "video: final?.mp4");
  assert.equal(safeDownloadName("a\\b.txt", false), "a\\b.txt");
  assert.equal(safeDownloadName("CON.txt", false), "CON.txt");
  assert.equal(safeDownloadName("name. ", false), "name. ");
});

test("Windows names lose its reserved characters and device names", () => {
  assert.equal(safeDownloadName("video: final?.mp4", true), "video_ final_.mp4");
  assert.equal(safeDownloadName("a\\b.txt", true), "a_b.txt");
  assert.equal(safeDownloadName("CON.txt", true), "_CON.txt");
  assert.equal(safeDownloadName("lpt9.tar.gz", true), "_lpt9.tar.gz");
  assert.equal(safeDownloadName("name. ", true), "name");
  const long = safeDownloadName(`${"a".repeat(300)}.mp4`, true);
  assert.ok(long.length <= 180 && long.endsWith(".mp4"), long);
});
