// The rows a view goes on hiding after they were taken out of it, and when
// it shows them again (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  REMOVAL_GRACE_MS,
  forgetMoved,
  forgetRemoved,
  forgetRestored,
  partialMoveMessage,
  rememberRemoved,
  removedNow,
  type Removals,
} from "../../src/removals.ts";

// Two folders' views and the root's, by their keys (`crumbKey`).
const docs = "5|/Documentos|";
const other = "6|/Otra|";
const root = "|/|";
const hidden = (removals: Removals, view: string, now: number) => [...removedNow(removals, view, now)].sort();

test("a row taken out stays hidden in its view for the grace time, and no longer", () => {
  const removals: Removals = new Map();
  rememberRemoved(removals, docs, ["file:7", "folder:8"], 1000);
  assert.deepEqual(hidden(removals, docs, 1000), ["file:7", "folder:8"]);
  assert.deepEqual(hidden(removals, other, 1000), []);
  assert.deepEqual(hidden(removals, docs, 1000 + REMOVAL_GRACE_MS - 1), ["file:7", "folder:8"]);
  assert.deepEqual(hidden(removals, docs, 1000 + REMOVAL_GRACE_MS), []);
  // Nothing is kept for a view with nothing hidden.
  assert.equal(removals.size, 0);
});

test("each row has its own time: one taken out later doesn't hide the first for longer", () => {
  const removals: Removals = new Map();
  rememberRemoved(removals, docs, ["file:7"], 0);
  rememberRemoved(removals, docs, ["file:9"], REMOVAL_GRACE_MS - 1000);
  assert.deepEqual(hidden(removals, docs, REMOVAL_GRACE_MS - 1), ["file:7", "file:9"]);
  assert.deepEqual(hidden(removals, docs, REMOVAL_GRACE_MS), ["file:9"]);
  assert.deepEqual(hidden(removals, docs, 2 * REMOVAL_GRACE_MS - 1000), []);
});

test("what O2 refused to take out shows again, there only", () => {
  const removals: Removals = new Map();
  rememberRemoved(removals, docs, ["file:7", "file:9"], 0);
  rememberRemoved(removals, root, ["file:7"], 0);
  forgetRemoved(removals, docs, ["file:7"]);
  assert.deepEqual(hidden(removals, docs, 1), ["file:9"]);
  assert.deepEqual(hidden(removals, root, 1), ["file:7"]);
  forgetRemoved(removals, other, ["file:9"]);
  assert.deepEqual(hidden(removals, docs, 1), ["file:9"]);
});

test("moved out of a folder and back, the folder shows it again at once", () => {
  const removals: Removals = new Map();
  // «Documentos» → «Otra», by mistake.
  rememberRemoved(removals, docs, ["file:7", "cli:a.bin"], 0);
  forgetMoved(removals, ["file:7", "cli:a.bin"], docs);
  assert.deepEqual(hidden(removals, docs, 1), ["cli:a.bin", "file:7"]);
  // And back, from «Otra»: it goes from there, and «Documentos» has it.
  rememberRemoved(removals, other, ["file:7", "cli:a.bin"], 1000);
  forgetMoved(removals, ["file:7", "cli:a.bin"], other);
  assert.deepEqual(hidden(removals, docs, 1001), []);
  assert.deepEqual(hidden(removals, other, 1001), ["cli:a.bin", "file:7"]);
});

test("a move shows again only what moved", () => {
  const removals: Removals = new Map();
  rememberRemoved(removals, docs, ["file:7", "file:9"], 0);
  rememberRemoved(removals, other, ["file:7"], 1000);
  forgetMoved(removals, ["file:7"], other);
  // «file:9», sent to the trash from «Documentos», stays hidden there.
  assert.deepEqual(hidden(removals, docs, 1001), ["file:9"]);
});

test("restored from the trash, its folder shows it again, wherever it was hidden", () => {
  const removals: Removals = new Map();
  // Sent to the trash from Cámara: hidden there and in the root.
  rememberRemoved(removals, "|/|camera", ["file:7", "file:9"], 0);
  rememberRemoved(removals, root, ["file:7", "file:9"], 0);
  rememberRemoved(removals, docs, ["folder:7"], 0);
  forgetRestored(removals, [{ id: 7, kind: "file" }]);
  assert.deepEqual(hidden(removals, "|/|camera", 1), ["file:9"]);
  assert.deepEqual(hidden(removals, root, 1), ["file:9"]);
  // A folder with the file's ID is another thing.
  assert.deepEqual(hidden(removals, docs, 1), ["folder:7"]);
  forgetRestored(removals, [{ id: 7, kind: "folder" }]);
  assert.deepEqual(hidden(removals, docs, 1), []);
});

test("a file in parts comes back as its parts: the rows that go by a name show again", () => {
  const removals: Removals = new Map();
  rememberRemoved(removals, docs, ["cli:a.bin", "chunked:b.bin", "file:9", "folder:3"], 0);
  // Folders alone bring no file back.
  forgetRestored(removals, [{ id: 40, kind: "folder" }]);
  assert.deepEqual(hidden(removals, docs, 1), ["chunked:b.bin", "cli:a.bin", "file:9", "folder:3"]);
  // Its parts, with their own IDs (and one the CLI gave no ID for).
  forgetRestored(removals, [
    { id: 41, kind: "file" },
    { id: null, kind: "file" },
  ]);
  assert.deepEqual(hidden(removals, docs, 1), ["file:9", "folder:3"]);
});

test("a move O2 refused in part says how many went, with each error below", () => {
  const error = "«Archivo 2019»: O2 no deja mover esta carpeta ahí (FOL-1010)\nAPI error: Update folder failed";
  assert.equal(partialMoveMessage(4, 1, [error]), `Se movieron 3 de 4 elementos\n${error}`);
  assert.equal(partialMoveMessage(4, 2, ["«a»: x", "«b»: y"]), "Se movieron 2 de 4 elementos\n«a»: x\n«b»: y");
  assert.equal(partialMoveMessage(2, 2, ["«a»: x", "«b»: y"]), "No se movió ningún elemento de 2\n«a»: x\n«b»: y");
  // A file in parts whose two parts failed is one item that stayed, not two.
  assert.equal(
    partialMoveMessage(3, 1, ["«peli.mkv»: x", "«peli.mkv»: y"]),
    "Se movieron 2 de 3 elementos\n«peli.mkv»: x\n«peli.mkv»: y",
  );
  // One item alone: its own error, as before.
  assert.equal(partialMoveMessage(1, 1, [error]), error);
});
