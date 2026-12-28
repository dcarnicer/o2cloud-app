import assert from "node:assert/strict";
import { test } from "node:test";
import {
  cantChange,
  type FileEntry,
  fileIds,
  formatAgo,
  formatSize,
  formatSpan,
  formatUntil,
  joinPath,
  kindOf,
  lastSegment,
  nameProblem,
  photoGroups,
  photosText,
  pictureId,
  playable,
  previewId,
  printOf,
  sortFiles,
  sortPhotos,
  summarize,
  tintOf,
  trackTitle,
} from "../../src-ios/files.ts";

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

test("un listado que vuelve igual tiene la misma huella, y con algo nuevo no", () => {
  const files = [file("a.jpg"), file("b.jpg")];
  assert.equal(printOf(files), printOf([file("a.jpg"), file("b.jpg")]));
  assert.notEqual(printOf(files), printOf([...files, file("c.jpg")]));
  assert.notEqual(printOf(files), printOf([files[0], { ...files[1], size: files[1].size + 1 }]));
  assert.notEqual(printOf(files), printOf([files[1], files[0]]));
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

test("un archivo en partes ni se ve ni se oye ni se cambia desde el móvil", () => {
  const parts = file("largo.mp4", { normal_id: null, chunked: true, parts: [{ id: 3 }, { id: 4 }] });
  assert.equal(previewId(parts), null);
  assert.equal(pictureId(file("a.pdf", { normal_id: 9 })), 9);
  assert.equal(pictureId(file("a.pdf", { normal_id: 9, incomplete: true })), null);
  assert.equal(playable(file("a.mp3")), true);
  assert.equal(playable(file("a.mp3", { chunked: true })), false);
  assert.equal(cantChange(file("a.jpg")), null);
  assert.match(cantChange(parts) ?? "", /en partes/);
  assert.match(cantChange(file("a.img", { incomplete: true })) ?? "", /faltan partes/);
  assert.deepEqual(fileIds(file("a.jpg", { normal_id: 12 })), { ids: [12], manifest_id: null });
});

test("los nombres que O2 no admite se dicen antes de mandarlos", () => {
  assert.equal(nameProblem("Viaje a Lisboa"), null);
  assert.equal(nameProblem("   "), "Escribe un nombre.");
  assert.match(nameProblem("a/b") ?? "", /barras/);
  assert.match(nameProblem("a\\b") ?? "", /barras/);
  assert.notEqual(nameProblem(".."), null);
  assert.notEqual(nameProblem("x".repeat(256)), null);
});

test("las rutas: unir y decir dónde está algo", () => {
  assert.equal(joinPath("/", "Viajes"), "/Viajes");
  assert.equal(joinPath("/Viajes", "Lisboa"), "/Viajes/Lisboa");
  assert.equal(joinPath("/Viajes/", "Lisboa"), "/Viajes/Lisboa");
  assert.equal(lastSegment("/Viajes/Lisboa"), "Lisboa");
  assert.equal(lastSegment("/"), "O2 Cloud");
  assert.equal(lastSegment(""), "O2 Cloud");
});

test("hace cuánto y cuánto falta, en días del calendario", () => {
  const now = new Date("2026-03-15T09:00:00").getTime();
  assert.equal(formatAgo("2026-03-15T00:30:00", now), "hoy");
  // Anoche, hace menos de 24 horas: ya es «ayer».
  assert.equal(formatAgo("2026-03-14T23:30:00", now), "ayer");
  assert.equal(formatAgo("2026-03-12T12:00:00", now), "hace 3 días");
  assert.match(formatAgo("2026-01-02T12:00:00", now), /2 ene 2026/);
  assert.equal(formatAgo(null, now), "");
  assert.equal(formatUntil("2026-03-15T08:00:00", now), "hoy");
  assert.equal(formatUntil("2026-03-16T08:00:00", now), "mañana");
  assert.equal(formatUntil("2026-03-27T09:00:00", now), "en 12 días");
});

test("el orden elegido manda sobre el automático", () => {
  const files = [
    file("b.pdf", { size: 10, date: "2024-01-01T12:00:00", added: "2026-01-01T12:00:00" }),
    file("a.pdf", { size: 30, date: "2025-01-01T12:00:00", added: "2024-06-01T12:00:00" }),
    file("c.pdf", { size: 20 }),
  ];
  const names = (key: Parameters<typeof sortFiles>[1]) => sortFiles(files, key).map((f) => f.name);
  assert.deepEqual(names("name"), ["a.pdf", "b.pdf", "c.pdf"]);
  assert.deepEqual(names("size"), ["a.pdf", "c.pdf", "b.pdf"]);
  assert.deepEqual(names("date"), ["a.pdf", "b.pdf", "c.pdf"]);
  assert.deepEqual(names("added"), ["b.pdf", "a.pdf", "c.pdf"]);
  // No toca la lista que recibe.
  assert.deepEqual(files.map((f) => f.name), ["b.pdf", "a.pdf", "c.pdf"]);
});

test("las fotos se agrupan por meses y cada año empieza una vez en el raíl", () => {
  const files = sortPhotos([
    file("sin.jpg"),
    file("ene.jpg", { date: "2025-01-10T12:00:00" }),
    file("dic-a.jpg", { date: "2025-12-24T12:00:00" }),
    file("mar.mov", { date: "2026-03-02T12:00:00" }),
    file("dic-b.mov", { date: "2025-12-25T12:00:00" }),
    // Subida en 2026, pero sin fecha de foto: «Sin fecha», no 2026.
    file("subida.jpg", { added: "2026-02-01T12:00:00" }),
  ]);
  assert.deepEqual(
    files.map((f) => f.name),
    ["mar.mov", "dic-b.mov", "dic-a.jpg", "ene.jpg", "sin.jpg", "subida.jpg"],
  );
  assert.deepEqual(photoGroups(files, "months"), [
    { key: "2026-2", label: "Marzo de 2026", meta: "1 vídeo", rail: "2026", count: 1 },
    { key: "2025-11", label: "Diciembre de 2025", meta: "2 fotos y vídeos", rail: "2025", count: 2 },
    { key: "2025-0", label: "Enero de 2025", meta: "1 foto", rail: "", count: 1 },
    { key: "none", label: "Sin fecha", meta: "2 fotos", rail: "Sin fecha", count: 2 },
  ]);
  assert.deepEqual(
    photoGroups(files, "years").map((group) => [group.label, group.count]),
    [
      ["2026", 1],
      ["2025", 3],
      ["Sin fecha", 2],
    ],
  );
  assert.equal(photoGroups(files, "days").length, 5);
  assert.deepEqual(photoGroups([], "months"), []);
});

test("cuántas fotos y vídeos, con su plural", () => {
  assert.equal(photosText(1, 0), "1 foto");
  assert.equal(photosText(3, 3), "3 vídeos");
  assert.equal(photosText(1200, 4), "1200 fotos y vídeos");
});

test("una canción sin etiquetas se llama como su archivo, y su portada tiene siempre el mismo tinte", () => {
  assert.equal(trackTitle({ title: "Arena", name: "01 arena.mp3" }), "Arena");
  assert.equal(trackTitle({ title: null, name: "Fado de la plaza.mp3" }), "Fado de la plaza");
  assert.equal(tintOf("Mareas"), tintOf("Mareas"));
  for (const album of ["", "Mareas", "Luces de ciudad", "Ñ"]) assert.ok(tintOf(album) >= 0 && tintOf(album) < 6);
});
