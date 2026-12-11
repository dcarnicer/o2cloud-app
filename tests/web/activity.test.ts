// What a row of Actividad says of what is running (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { transferVerb } from "../../src/activity.ts";

test("an upload and a download say which they are", () => {
  assert.equal(transferVerb("upload"), "Subiendo");
  assert.equal(transferVerb("download"), "Descargando");
});

test("the duplicate check is no download", () => {
  // `library_check_paths` counts the files it has looked at (kind `library`).
  assert.equal(transferVerb("library"), null);
});

test("nor is any other operation listed in Actividad", () => {
  for (const kind of ["delete", "move", "copy", "cli", ""]) assert.equal(transferVerb(kind), null, kind);
});
