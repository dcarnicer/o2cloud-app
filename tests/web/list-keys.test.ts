// What Space does in the window, by where it is pressed (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { listSpace } from "../../src/list-keys.ts";

test("a control the focus is on takes Space, also with a photo selected", () => {
  // Tabbed to «Descargar» with one photo selected: the button presses,
  // the photo doesn't open.
  assert.equal(listSpace("control", true), "own");
  assert.equal(listSpace("control", false), "own");
});

test("in the list, a preview of the one file there is, as Quick Look", () => {
  assert.equal(listSpace("list", true), "preview");
  // With the focus nowhere in particular: what is selected.
  assert.equal(listSpace("other", true), "preview");
});

test("in the list with nothing to preview, nothing: it never scrolls", () => {
  // A folder, several files, a file with no preview.
  assert.equal(listSpace("list", false), "nothing");
});

test("elsewhere with nothing to preview, it is left alone", () => {
  assert.equal(listSpace("other", false), "own");
});
