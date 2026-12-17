// What the notices show of an error, and which give way to a new one
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { NOTICE_MIN_MS, NOTICE_SUMMARY, noticeText, noticeTimeout, noticesToClose } from "../../src/notices.ts";

test("a short error is shown whole", () => {
  assert.deepEqual(noticeText("No se ha podido crear la carpeta."), {
    summary: "No se ha podido crear la carpeta.",
    details: null,
  });
  assert.deepEqual(noticeText("  Sin conexión  \n"), { summary: "Sin conexión", details: null });
});

test("an error of several lines shows its first, the rest behind «Ver detalles»", () => {
  const message = "El CLI ha fallado (código 1).\nstderr: timeout\n  at upload";
  assert.deepEqual(noticeText(message), {
    summary: "El CLI ha fallado (código 1).",
    details: "stderr: timeout\n  at upload",
  });
});

test("a long line is cut at a space, and given whole in the details", () => {
  const message = `No se ha podido subir ${"un-archivo-de-nombre-largo ".repeat(10)}a O2 Cloud.`;
  const { summary, details } = noticeText(message);
  assert.ok(summary.length <= NOTICE_SUMMARY, `${summary.length}`);
  assert.ok(summary.endsWith("…"));
  assert.ok(message.startsWith(summary.slice(0, -1)));
  assert.ok(!summary.slice(0, -1).endsWith(" "));
  assert.equal(details, message);
  // With no space to cut at, it is cut where it must be.
  const word = "x".repeat(400);
  assert.equal(noticeText(word).summary, `${"x".repeat(NOTICE_SUMMARY - 1)}…`);
});

test("the oldest that needn't stay give way to a new notice", () => {
  // Five, the newest last: the oldest goes.
  assert.deepEqual(noticesToClose([false, false, false, false, false], 4), [0]);
  assert.deepEqual(noticesToClose([false, false, false, false, false, false], 4), [0, 1]);
  // Within the limit, none.
  assert.deepEqual(noticesToClose([false, true, false], 4), []);
});

test("a notice that needs an answer is never pushed out", () => {
  // The oldest asks something: the next one goes instead.
  assert.deepEqual(noticesToClose([true, false, false, false, false], 4), [1]);
  // All of the older ones stay: none goes, not even the new one.
  assert.deepEqual(noticesToClose([true, true, true, true, false], 4), []);
  assert.deepEqual(noticesToClose([true, true, true, true, true, false], 4), []);
});

test("a notice stays at least 10 s, an error 20 s, and one until closed stays so", () => {
  assert.equal(noticeTimeout("success", 5000), 10_000);
  assert.equal(noticeTimeout("info", 9000), 10_000);
  assert.equal(noticeTimeout("info", 15_000), 15_000);
  assert.equal(noticeTimeout("error", 10_000), 20_000);
  assert.equal(noticeTimeout("error", 30_000), 30_000);
  assert.equal(noticeTimeout("info", 0), 0);
  assert.equal(noticeTimeout("error", 0), 0);
  assert.ok(NOTICE_MIN_MS.error >= 20_000 && NOTICE_MIN_MS.success >= 10_000 && NOTICE_MIN_MS.info >= 10_000);
});
