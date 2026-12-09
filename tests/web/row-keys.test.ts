// The keys of Papelera's and Enlaces compartidos' rows (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { shareKey, trashKey } from "../../src/row-keys.ts";

test("a link to a folder and one to files of the same ID are two rows", () => {
  const folder = shareKey({ folder: true, id: 402 });
  const files = shareKey({ folder: false, id: 402 });
  assert.notEqual(folder, files);
  // The same link, the same row, whatever else it says.
  assert.equal(shareKey({ folder: true, id: 402 }), folder);
  assert.notEqual(shareKey({ folder: true, id: 404 }), folder);
});

test("a trashed folder and file of the same ID are two rows", () => {
  assert.notEqual(trashKey({ kind: "folder", id: 150 }), trashKey({ kind: "file", id: 150 }));
});
