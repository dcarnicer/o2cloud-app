// A PDF in the viewer (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { PDF_KEPT, PDF_MAX_BYTES, PdfsRead, pdfNote, pdfPlan, pdfSupported } from "../../src/viewer-pdf.ts";

test("the web view's own word first; from before it said, only Linux's has no PDF reader", () => {
  assert.equal(pdfSupported(true, "linux"), true);
  assert.equal(pdfSupported(false, "mac"), false);
  assert.equal(pdfSupported(undefined, "mac"), true);
  assert.equal(pdfSupported(undefined, "windows"), true);
  assert.equal(pdfSupported(undefined, "linux"), false);
});

test("a PDF is read whole unless the system can't show it or it is too big", () => {
  assert.equal(pdfPlan(true, 180_000), "read");
  assert.equal(pdfPlan(true, null), "read");
  assert.equal(pdfPlan(true, PDF_MAX_BYTES), "read");
  assert.equal(pdfPlan(true, PDF_MAX_BYTES + 1), "too-big");
  assert.equal(pdfPlan(false, 10), "unsupported");
  assert.equal(pdfPlan(false, PDF_MAX_BYTES + 1), "unsupported");
});

test("each case says what to do", () => {
  assert.match(pdfNote("loading"), /Cargando el PDF entero/);
  assert.match(pdfNote("shown"), /PDF entero/);
  assert.match(pdfNote("unsupported"), /no muestra PDF dentro de la app.*descárgalo/);
  assert.match(pdfNote("too-big", 70 * 1024 * 1024 + 1), /71 MB.*descárgalo/);
  assert.match(pdfNote("failed", 0, "sin conexión"), /sin conexión.*Descárgalo/);
  assert.doesNotMatch(pdfNote("failed"), /: \./);
});

test("the last PDFs read are kept, and what is dropped is released", () => {
  const released: string[] = [];
  const release = (value: string) => released.push(value);
  const read = new PdfsRead<string>();
  assert.equal(PDF_KEPT, 2);
  read.set(1, "a", release);
  read.set(2, "b", release);
  assert.equal(read.get(1), "a");
  // 2 was used less recently than 1.
  read.set(3, "c", release);
  assert.deepEqual(released, ["b"]);
  assert.equal(read.get(2), undefined);
  // The same file again, read anew: the old one goes.
  read.set(1, "a2", release);
  assert.deepEqual(released, ["b", "a"]);
  read.clear(release);
  assert.deepEqual(released.sort(), ["a", "a2", "b", "c"].sort());
  assert.equal(read.get(1), undefined);
});
