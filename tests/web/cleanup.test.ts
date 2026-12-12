// What is said of the parts an upload had sent, once its job is out of the
// queue (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { cleanupNotices, type Cleanup } from "../../src/cleanup.ts";

const where = { here: "O2" };
const said = (cleanup: Cleanup, name?: string, keptIn?: string) =>
  cleanupNotices(cleanup, { ...where, keptIn }, name).map((notice) => notice.message);

test("parts that went to the trash are counted", () => {
  assert.deepEqual(said({ trashed: 1, kept: 0, pending: 0 }, "a.bin"), ["1 parte de «a.bin» en la papelera de O2."]);
  assert.deepEqual(said({ trashed: 3, kept: 0 }), ["3 partes en la papelera de O2."]);
  const [notice] = cleanupNotices({ trashed: 3, kept: 0 }, where);
  assert.equal(notice.type, "success");
});

test("parts that couldn't go to the trash are said to be still there", () => {
  // No session, no network: nothing was listed, so nobody knows there were none.
  const messages = said({ trashed: 0, kept: 0, pending: 1 }, "a.bin");
  assert.deepEqual(messages, [
    "Las partes ya subidas de «a.bin» siguen en O2: ahora no se han podido llevar a la papelera. Irán solas cuando haya sesión.",
  ]);
  assert.ok(!messages.some((message) => message.startsWith("No quedaban")));
  // Some went and some didn't (several failed uploads removed at once): both are said.
  assert.deepEqual(said({ trashed: 2, kept: 0, pending: 1 }), [
    "Las partes ya subidas siguen en O2: ahora no se han podido llevar a la papelera. Irán solas cuando haya sesión.",
    "2 partes en la papelera de O2.",
  ]);
});

test("«No quedaban partes» only when there were none to take", () => {
  assert.deepEqual(said({ trashed: 0, kept: 0, pending: 0 }, "a.bin"), [
    "No quedaban partes de «a.bin» que llevar a la papelera.",
  ]);
  // Not for several uploads at once, nor when the CLI left some (said apart, as an error).
  assert.deepEqual(said({ trashed: 0, kept: 0 }), []);
  assert.deepEqual(said({ trashed: 0, kept: 0, left: ["El archivo 12 sigue donde estaba"] }, "a.bin"), []);
});

test("parts that stay for now say where and until when", () => {
  // In the other service's account: its own name, and that they go once there is a session there.
  assert.deepEqual(said({ trashed: 0, kept: 1, kept_in: "movistar", pending: 0 }, "a.bin", "Movistar Cloud"), [
    "Las partes ya subidas de «a.bin» se quedan por ahora en Movistar Cloud: irán solas a su papelera cuando haya una sesión de Movistar Cloud.",
  ]);
  // Another job of the queue carries on from them.
  assert.deepEqual(said({ trashed: 0, kept: 1, pending: 0 }, "a.bin"), [
    "Las partes ya subidas de «a.bin» se quedan en O2: otra subida de la cola sigue desde ellas.",
  ]);
});
