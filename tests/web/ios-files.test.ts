import assert from "node:assert/strict";
import { test } from "node:test";
import { type FileEntry, formatSize, formatSpan, kindOf, previewId, sortFiles, summarize } from "../../src-ios/files.ts";

const file = (name: string, extra: Partial<FileEntry> = {}): FileEntry => ({
  name,
  size: 1,
  date: null,
  added: null,
  normal_id: 1,
  parts: [],
  incomplete: false,
  ...extra,
});

test("el tipo sale de la extensión", () => {
  assert.equal(kindOf("IMG_0001.HEIC"), "photo");
  assert.equal(kindOf("a.b.mov"), "video");
  assert.equal(kindOf("LEEME"), "other");
  assert.equal(kindOf(".ts"), "video");
});

test("solo fotos y vídeos enteros tienen vista previa", () => {
  assert.equal(previewId(file("a.jpg", { normal_id: 7 })), 7);
  assert.equal(previewId(file("a.mkv", { normal_id: null, parts: [{ id: 3 }] })), null);
  assert.equal(previewId(file("a.pdf")), null);
});

test("una carpeta de fotos va de nueva a antigua, sin fecha al final", () => {
  const files = [
    file("vieja.jpg", { date: "2020-01-01T00:00:00Z" }),
    file("b.jpg"),
    file("nueva.jpg", { date: "2026-01-01T00:00:00Z" }),
    file("a.jpg"),
    file("subida.jpg", { added: "2023-01-01T00:00:00Z" }),
  ];
  assert.deepEqual(
    sortFiles(files).map((f) => f.name),
    ["nueva.jpg", "subida.jpg", "vieja.jpg", "a.jpg", "b.jpg"],
  );
});

test("las demás, por nombre y con los números en orden", () => {
  const files = ["b.pdf", "a10.pdf", "a2.pdf", "Á.pdf"].map((name) => file(name));
  assert.deepEqual(
    sortFiles(files).map((f) => f.name),
    ["Á.pdf", "a2.pdf", "a10.pdf", "b.pdf"],
  );
});

test("los tamaños y los tiempos, como en el escritorio", () => {
  assert.equal(formatSize(1536), "1,5 KB");
  assert.equal(formatSize(0), "0 B");
  assert.equal(formatSpan(20), "1 minuto");
  assert.equal(formatSpan(3 * 3600), "3 horas");
  assert.equal(formatSpan(3 * 86400), "3 días");
});

test("lo que dicen los inicios de sesión de cuánto dura el de Telefónica", () => {
  const day = 86400;
  assert.deepEqual(summarize([]), { renewals: 0, longest: null, askedAgain: [] });
  assert.deepEqual(
    summarize([
      { at: 0, shown: true },
      { at: day, shown: false },
      { at: 2 * day, shown: false },
      { at: 5 * day, shown: true },
      { at: 5 * day + 60, shown: false },
    ]),
    { renewals: 1, longest: 2 * day, askedAgain: [5 * day] },
  );
});
