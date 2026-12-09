// What Space does in the viewer, by where it is pressed (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { viewerSpace } from "../../src/viewer-keys.ts";

test("a focused button presses, also while a video plays", () => {
  for (const [shown, offered] of [
    [true, false],
    [false, true],
    [false, false],
  ]) {
    // Descargar, Cerrar, ◀ and ▶ of the next one: not the video's play.
    assert.equal(viewerSpace("button", shown, offered), "own");
    // The video's own controls take it.
    assert.equal(viewerSpace("video", shown, offered), "own");
  }
});

test("elsewhere, and on the video's ▶, it plays, pauses or closes", () => {
  for (const target of ["other", "play"] as const) {
    assert.equal(viewerSpace(target, true, false), "toggle");
    assert.equal(viewerSpace(target, false, true), "start");
    assert.equal(viewerSpace(target, false, false), "close");
  }
});
