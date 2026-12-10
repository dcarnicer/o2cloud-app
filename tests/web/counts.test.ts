// Counts and the words that agree with them (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { agree, plural } from "../../src/counts.ts";

/** As Papelera says what it did (reportTrashOutcome in main.ts). */
const trashDone = (count: number, one: string, many: string) =>
  `${plural(count, "elemento", "elementos")} ${agree(count, one, many)}`;

test("one is singular, any other number plural", () => {
  assert.equal(plural(1, "persona", "personas"), "1 persona");
  assert.equal(plural(0, "persona", "personas"), "0 personas");
  assert.equal(plural(6, "persona", "personas"), "6 personas");
  assert.equal(plural(1, "día", "días"), "1 día");
});

test("what was done agrees with how many", () => {
  assert.equal(trashDone(1, "borrado para siempre", "borrados para siempre"), "1 elemento borrado para siempre");
  assert.equal(trashDone(3, "borrado para siempre", "borrados para siempre"), "3 elementos borrados para siempre");
  assert.equal(trashDone(1, "restaurado", "restaurados"), "1 elemento restaurado");
  assert.equal(trashDone(0, "restaurado", "restaurados"), "0 elementos restaurados");
  assert.equal(`${agree(1, "Subido", "Subidos")} ${plural(1, "archivo", "archivos")}`, "Subido 1 archivo");
});

test("thousands as written in Spain", () => {
  assert.equal(plural(12345, "elemento", "elementos"), "12.345 elementos");
});
