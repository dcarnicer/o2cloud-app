// What Space does in the viewer, by where it is pressed (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { viewerSpace } from "../../src/viewer-keys.ts";

const states = [
  [true, false],
  [false, true],
  [false, false],
] as const;

test("a button the user focused presses, also while a video plays", () => {
  for (const [shown, offered] of states) {
    // Descargar, Cerrar, ◀ and ▶ of the next one: not the video's play.
    assert.equal(viewerSpace("button", true, shown, offered), "own");
    // The video's own controls take it, however it got the focus.
    assert.equal(viewerSpace("video", true, shown, offered), "own");
    assert.equal(viewerSpace("video", false, shown, offered), "own");
  }
});

test("elsewhere, and on the video's ▶, it plays, pauses or closes", () => {
  for (const target of ["other", "play"] as const) {
    for (const chosen of [true, false]) {
      assert.equal(viewerSpace(target, chosen, true, false), "toggle");
      assert.equal(viewerSpace(target, chosen, false, true), "start");
      assert.equal(viewerSpace(target, chosen, false, false), "close");
    }
  }
});

test("on Cerrar as the viewer opens, it plays the video, as Quick Look", () => {
  // The viewer puts the focus there itself: not the user's choice.
  assert.equal(viewerSpace("button", false, false, true), "start");
  assert.equal(viewerSpace("button", false, true, false), "toggle");
  assert.equal(viewerSpace("button", false, false, false), "close");
});
