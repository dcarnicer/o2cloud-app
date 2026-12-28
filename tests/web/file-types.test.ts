// «Sincronizar carpeta» and «Descargar carpeta» with only some types
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  chosenTypes,
  jobTypes,
  nothingToDownload,
  onlyTypes,
  parseExtensions,
  syncNoMatches,
  syncUpToDate,
  typesName,
  typesNote,
} from "../../src/file-types.ts";

const ext = (choice: Parameters<typeof chosenTypes>[0], custom = "") => {
  const chosen = chosenTypes(choice, custom);
  assert.ok("ext" in chosen);
  return chosen.ext;
};

test("every file sends no extensions at all", () => {
  assert.deepEqual(ext("all"), []);
  // Whatever was left written in the other field.
  assert.deepEqual(ext("all", "///"), []);
});

test("photos and videos take what phones and cameras write", () => {
  const media = ext("media");
  for (const one of ["jpg", "jpeg", "heic", "heif", "dng", "raw", "cr3", "nef", "arw", "mov", "mp4", "mkv", "m2ts", "mts"]) {
    assert.ok(media.includes(one), one);
  }
  assert.ok(!media.includes("pdf") && !media.includes("mp3"));
  assert.ok(ext("music").includes("flac"));
  assert.ok(ext("documents").includes("epub"));
});

test("each list is lowercase, without dots and without repeats", () => {
  for (const choice of ["media", "music", "documents"] as const) {
    const list = ext(choice);
    assert.equal(new Set(list).size, list.length, choice);
    assert.ok(list.every((e) => /^[a-z0-9]+$/.test(e)), choice);
  }
});

test("other extensions are read with or without dots, in any case", () => {
  assert.deepEqual(parseExtensions(" pdf, .EPUB ;*.tar.gz  pdf "), { ext: ["pdf", "epub", "tar.gz"] });
});

test("what is not an extension is said in Spanish and nothing is sent", () => {
  const error = (text: string) => {
    const read = parseExtensions(text);
    assert.ok("error" in read, text);
    return read.error;
  };
  assert.equal(error("  , "), "Escribe al menos una extensión, por ejemplo: pdf, epub.");
  assert.equal(
    error("pdf, a/b"),
    "«a/b» no es una extensión. Escríbelas separadas por comas, por ejemplo: pdf, epub.",
  );
  for (const bad of ["*", ".", "*.*", "-rf", "..jpg", "jpg.", "a\\b", "x".repeat(31)]) error(bad);
  error(Array.from({ length: 41 }, (_, i) => `e${i}`).join(","));
});

test("what was chosen has a name", () => {
  assert.equal(typesName(ext("media")), "fotos y vídeos");
  assert.equal(typesName(ext("music")), "música");
  assert.equal(typesName(ext("documents")), "documentos");
  assert.equal(typesName(["pdf", "epub"]), "archivos .pdf, .epub");
  assert.equal(typesName(["a", "b", "c", "d", "e", "f", "g"]), "archivos .a, .b, .c, .d, .e y 2 más");
  assert.equal(onlyTypes(ext("media")), "Solo fotos y vídeos");
  assert.equal(onlyTypes([]), "");
  assert.equal(onlyTypes(undefined), "");
});

test("a job says its types and one without them says none", () => {
  assert.deepEqual(jobTypes({ kind: "download_folder", ext: ["jpg"] }), ["jpg"]);
  assert.deepEqual(jobTypes({ kind: "upload_path", sync: { ext: ["pdf"] } }), ["pdf"]);
  assert.deepEqual(jobTypes({ kind: "download_folder" }), []);
  assert.deepEqual(jobTypes({ kind: "upload_path", sync: null }), []);
  assert.deepEqual(jobTypes({ kind: "download_label" }), []);
  assert.deepEqual(jobTypes(undefined), []);
});

test("nothing to do with types chosen does not speak for the whole folder", () => {
  const media = ext("media");
  assert.equal(syncUpToDate("Viaje", "/Viaje", []), "«Viaje» ya está al día en /Viaje.");
  assert.equal(
    syncUpToDate("Viaje", "/Viaje", media),
    "En «Viaje», lo elegido (fotos y vídeos) ya está al día en /Viaje. Lo demás no se ha mirado.",
  );
  assert.equal(syncNoMatches("Viaje", media), "En «Viaje» no hay fotos y vídeos: no hay nada que sincronizar.");
  assert.equal(nothingToDownload(true, []), "Todo está al día: no hay nada que descargar.");
  assert.equal(nothingToDownload(true, media), "Lo elegido (fotos y vídeos) está al día: no hay nada que descargar.");
  assert.equal(nothingToDownload(false, media), "No hay fotos y vídeos que descargar.");
});

test("the note says what the CLI does with the types", () => {
  assert.match(typesNote("sync"), /\.zip.*no se quita nada\./);
  assert.match(typesNote("download"), /no se quita nada del disco\. Lo que subió en partes una versión antigua.*«Todos los archivos»\./);
});
