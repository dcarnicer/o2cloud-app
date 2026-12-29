import assert from "node:assert/strict";
import { test } from "node:test";

import {
  Batch,
  Pace,
  jobLine,
  mixOf,
  mixText,
  placesText,
  refused,
  removalWarning,
  runningLine,
  sections,
  sizeText,
  splitChosen,
  stateOf,
  tallyText,
  uploadJobs,
  uploadProblem,
  waitingCopies,
  wordsOf,
  type Job,
  type Progress,
  type Uploads,
} from "../../src-ios/queue.ts";

const MB = 1024 * 1024;

function photo(id: string, state: Job["state"] = "queued", more: Partial<Job> = {}): Job {
  return {
    id,
    spec: { kind: "upload_photo", asset_id: `${id}/L0/001`, folder_id: null, folder_path: "" },
    name: `IMG_${id}.HEIC`,
    size: 2 * MB,
    state,
    message: state === "done" ? "Subido" : "",
    ...more,
  };
}

function file(id: string, state: Job["state"] = "queued", more: Partial<Job> = {}): Job {
  return {
    id,
    spec: { kind: "upload_path", path: `/copias/${id}/${id}.pdf`, folder_id: 7, folder_path: "/Viajes" },
    name: `${id}.pdf`,
    size: MB,
    state,
    message: state === "done" ? "Subido" : "",
    ...more,
  };
}

const conflict = (id: string) => ({
  message: "Hay otra versión en O2: elige qué hacer",
  conflicts: [{ local: `/copias/${id}/${id}.pdf`, name: `${id}.pdf`, size: 2 * MB, modified: "2026-12-06T10:00:00Z", cloud: { size: MB, modified: null } }],
});

const progress = (id: string, part: number, more: Partial<Progress> = {}): Progress => ({
  id,
  kind: "upload",
  phase: "upload",
  bytes_done: part * 2 * MB,
  bytes_total: 2 * MB,
  message: "",
  ...more,
});

const wifi: Uploads = { mobile_data: false, once: false, network: "wifi", held: null };

test("de la cola solo cuentan las subidas, no los movimientos por partes", () => {
  const jobs = uploadJobs({ jobs: [photo("1"), { id: "m", spec: { kind: "move_folder" } }, file("2")], paused: null });
  assert.deepEqual(jobs.map((job) => job.id), ["1", "2"]);
});

test("cada una va a su parte: lo que pide elegir, aparte aunque «haya acabado»", () => {
  const parts = sections(
    [
      photo("1", "done"),
      photo("2", "done"),
      file("3", "done", conflict("3")),
      file("4", "done", { message: "Hay otra versión en O2: elige qué hacer", conflicts: [] }),
      photo("5", "failed"),
      photo("6", "running"),
      photo("7"),
      file("8", "waiting"),
      photo("9"),
    ],
    new Set(["9"]),
  );
  const ids = Object.fromEntries(Object.entries(parts).map(([key, jobs]) => [key, jobs.map((job) => job.id).join()]));
  // La ya contestada (4) no sale, ni la que se está quitando (9); lo último hecho, arriba.
  assert.deepEqual(ids, { conflicts: "3", failed: "5", running: "6", waiting: "7,8", done: "2,1" });
});

test("una tanda cuenta por cuál va, aunque el backend olvide las que han acabado", () => {
  const batch = new Batch();
  assert.equal(batch.follow([photo("1", "running"), photo("2"), photo("3")]).ended, null);
  assert.deepEqual([batch.at, batch.total, batch.left], [1, 3, 3]);
  const { uploaded, ended } = batch.follow([photo("2", "running"), photo("3")]);
  assert.deepEqual(uploaded.map((job) => job.id), ["1"]);
  assert.equal(ended, null);
  assert.deepEqual([batch.at, batch.total, batch.left], [2, 3, 2]);
  batch.follow([photo("2", "done"), photo("3", "running")]);
  const end = batch.follow([photo("2", "done"), photo("3", "done")]).ended;
  assert.equal(tallyText(end!), "3 fotos subidas");
  // Lo que ya había acabado no es de la tanda siguiente.
  batch.follow([photo("2", "done"), photo("3", "done"), file("4", "running")]);
  assert.deepEqual([batch.at, batch.total], [1, 1]);
});

test("lo que se acaba de añadir cuenta aunque termine antes de verlo esperar", () => {
  const batch = new Batch();
  const old = photo("0", "done");
  batch.follow([old]);
  batch.expect([photo("1"), photo("2")]);
  const { uploaded, ended } = batch.follow([old, photo("1", "done"), photo("2", "done", { message: "Ya estaba en O2" })]);
  assert.deepEqual(uploaded.map((job) => job.id), ["1"]);
  assert.equal(tallyText(ended!), "1 foto subida. 1 ya estaba en O2 Cloud");
  assert.equal(batch.follow([old, photo("1", "done")]).ended, null);
  // Si no se han podido poner en la cola, no se las espera.
  batch.expect([photo("3")]);
  batch.expect([photo("3")], true);
  assert.equal(batch.follow([old, photo("3", "done")]).ended, null);
});

test("lo que ya estaba hecho o fallido al abrir la app no se anuncia", () => {
  const batch = new Batch();
  assert.equal(batch.follow([photo("1", "done"), photo("2", "failed")]).ended, null);
  assert.equal(batch.total, 0);
});

test("quitar, reintentar y apartar cambian la cuenta de la tanda", () => {
  const batch = new Batch();
  batch.follow([photo("1", "running"), photo("2"), photo("3"), file("4")]);
  // La 2 se quita, la 4 se aparta (es de otra cuenta) y la 1 falla.
  assert.equal(batch.follow([photo("1", "failed"), photo("3", "running"), file("4", "waiting")], new Set(["2"])).ended, null);
  assert.deepEqual([batch.at, batch.total], [2, 2]);
  // Reintentarla la devuelve a lo que queda.
  batch.follow([photo("3", "running"), photo("1")]);
  assert.deepEqual([batch.at, batch.total, batch.left], [1, 2, 2]);
  const end = batch.follow([photo("1", "done"), photo("3", "done", { message: "Ya estaba en O2" })]).ended;
  assert.equal(tallyText(end!), "1 foto subida. 1 ya estaba en O2 Cloud");
  // Quitarlas todas no es acabar nada.
  batch.follow([photo("5"), photo("6")]);
  assert.equal(batch.follow([], new Set(["5", "6"])).ended, null);
});

test("el aviso del final dice también lo que no ha ido bien", () => {
  const none = { photos: 0, videos: 0, files: 0 };
  assert.equal(tallyText({ uploaded: { photos: 0, videos: 1, files: 0 }, already: 0, conflicts: 0, failed: 0 }), "1 vídeo subido");
  assert.equal(tallyText({ uploaded: { photos: 9, videos: 3, files: 0 }, already: 0, conflicts: 0, failed: 2 }), "12 fotos y vídeos subidos. 2 no se han subido");
  assert.equal(tallyText({ uploaded: none, already: 1, conflicts: 0, failed: 0 }), "Ya estaba en O2 Cloud");
  assert.equal(tallyText({ uploaded: none, already: 0, conflicts: 1, failed: 1 }), "1 espera a que elijas. 1 no se ha subido");
});

test("lo que lleva la tanda solo se mide si se sabe lo que ocupan todas", () => {
  const batch = new Batch();
  batch.follow([photo("1", "running"), photo("2")]);
  batch.follow([photo("1", "done"), photo("2", "running")]);
  assert.deepEqual(batch.bytes(progress("2", 0.5)), { done: 3 * MB, total: 4 * MB });
  // Leerla de Fotos no es subirla.
  assert.deepEqual(batch.bytes(progress("2", 0.5, { phase: "export" })), { done: 2 * MB, total: 4 * MB });
  batch.follow([photo("2", "running"), photo("3", "queued", { size: 0 })]);
  assert.equal(batch.bytes(progress("2", 0.5)), null);
});

test("la velocidad se dice cuando hay de qué fiarse, y deja de decirse si nada se mueve", () => {
  const pace = new Pace();
  pace.note(progress("1", 0), 0);
  pace.note(progress("1", 0.5), 4_000);
  assert.equal(pace.speed(4_000), null);
  pace.note(progress("1", 1), 8_000);
  // La siguiente: lo que se tarda entre una y otra también cuenta.
  pace.note(progress("2", 0.5, { phase: "export" }), 9_000);
  pace.note(progress("2", 0.5), 12_000);
  assert.equal(pace.speed(12_000), (3 * MB) / 12);
  assert.equal(pace.speed(40_000), null);
});

test("el rato que han estado paradas no cuenta para la velocidad", () => {
  const pace = new Pace();
  pace.note(progress("1", 0), 0);
  pace.note(progress("1", 0.5), 10_000);
  assert.equal(pace.speed(10_000), MB / 10);
  // Diez minutos sin Wi‑Fi, o con la app cerrada, y la misma sigue.
  const back = 610_000;
  pace.note(progress("1", 0.5), back);
  assert.equal(pace.speed(back), null);
  pace.note(progress("1", 1), back + 10_000);
  assert.equal(pace.speed(back + 10_000), MB / 10);
  // Traer la siguiente de iCloud, aunque tarde, no es estar parada.
  for (const at of [20_000, 30_000, 40_000]) pace.note(progress("2", 0.5, { phase: "export" }), back + at);
  pace.note(progress("2", 0.5), back + 45_000);
  assert.equal(pace.speed(back + 45_000), (2 * MB) / 45);
});

test("por qué no sube: primero lo que ha pedido quien la usa", () => {
  const queue = { paused: null, running: false, left: 3, uploads: wifi, offline: false };
  const mobile: Uploads = { mobile_data: false, once: false, network: "mobile", held: "network" };
  assert.equal(stateOf({ ...queue, left: 0 }), "none");
  assert.equal(stateOf(queue), "starting");
  assert.equal(stateOf({ ...queue, running: true }), "running");
  assert.equal(stateOf({ ...queue, paused: "user", uploads: mobile }), "user");
  assert.equal(stateOf({ ...queue, paused: "session" }), "session");
  assert.equal(stateOf({ ...queue, paused: "session_unreadable" }), "unreadable");
  assert.equal(stateOf({ ...queue, uploads: mobile }), "wifi");
  // Con datos móviles se ha visto que O2 no contesta: aun así, lo que falta es la Wi‑Fi.
  assert.equal(stateOf({ ...queue, uploads: mobile, offline: true }), "wifi");
  assert.equal(stateOf({ ...queue, uploads: { mobile_data: false, once: false, network: "none", held: "network" } }), "offline");
  assert.equal(stateOf({ ...queue, uploads: { mobile_data: false, once: false, network: "wifi", held: "background" } }), "background");
  assert.equal(stateOf({ ...queue, offline: true }), "offline");
});

test("cada estado se dice con sus palabras, y concuerdan", () => {
  const one = new Batch();
  one.follow([photo("1", "running")]);
  assert.equal(wordsOf("running", one, null, null, null).short, "Subiendo 1 foto");
  assert.equal(wordsOf("wifi", one, null, null, "network").short, "1 espera a la Wi‑Fi");
  assert.equal(wordsOf("wifi", one, null, null, "network").detail, "1 foto · 2,0 MB. Sigue sola al volver la Wi‑Fi.");

  const batch = new Batch();
  batch.follow([photo("1", "running"), photo("2"), file("3")]);
  const running = wordsOf("running", batch, progress("1", 0.5), MB / 60, null);
  assert.deepEqual(running, { short: "Subiendo 1 de 3", title: "Subiendo 1 de 3", detail: "1,0 de 5,0 MB · unos 4 min" });
  assert.match(wordsOf("running", batch, null, null, "network").detail, /Las demás esperan a la Wi‑Fi$/);
  assert.equal(wordsOf("background", batch, null, null, "background").short, "3 esperan a seguir");
  assert.match(wordsOf("offline", batch, null, null, "network").detail, /Siguen solos cuando vuelva\.$/);
  assert.match(wordsOf("session", batch, null, null, null).detail, /ha caducado: al entrar, siguen solos\.$/);
  assert.equal(wordsOf("user", batch, null, null, null).short, "En pausa · 3 archivos");
});

test("cuántas y cuánto ocupan, sin decir más de lo que se sabe", () => {
  assert.equal(mixText(mixOf([photo("1"), photo("2", "queued", { name: "IMG_2.MOV" })])), "2 fotos y vídeos");
  assert.equal(mixText(mixOf([photo("1"), file("2")])), "2 archivos");
  assert.equal(sizeText([0, 0]), "");
  assert.equal(sizeText([MB, 0]), "más de 1,0 MB");
  assert.equal(sizeText([MB, MB]), "2,0 MB");
  assert.deepEqual(waitingCopies([file("1"), file("2", "done"), file("3", "done", conflict("3")), photo("4")]), { count: 2, bytes: 2 * MB });
});

test("la que sube dice qué se está haciendo con ella", () => {
  const job = photo("1", "running");
  assert.deepEqual(runningLine(job, null), { text: "Empezando…", part: null });
  assert.deepEqual(runningLine(job, progress("otra", 0.5)), { text: "Empezando…", part: null });
  assert.deepEqual(runningLine(job, progress("1", 0.5, { phase: "export" })), { text: "Leyendo de Fotos · 1,0 de 2,0 MB", part: 0.5 });
  assert.deepEqual(runningLine(job, progress("1", 0.5)), { text: "1,0 de 2,0 MB", part: 0.5 });
  assert.deepEqual(runningLine(job, progress("1", 1)), { text: "Enviado: O2 lo está guardando…", part: 1 });
  assert.equal(runningLine(job, progress("1", 0, { phase: "hash" })).text, "Preparando…");
});

test("mientras espera para reintentar dice cuándo, y no cuánto queda", () => {
  const batch = new Batch();
  batch.follow([photo("1", "done"), photo("2", "running"), photo("3")]);
  const waits = progress("2", 0, { message: "Ha fallado; reintento 1 de 6 en 1 min…\nHTTP request failed: timed out" });
  assert.deepEqual(runningLine(photo("2", "running"), waits), { text: "Ha fallado; reintento 1 de 6 en 1 min…", part: null });
  const detail = (item: Progress) => wordsOf("running", batch, item, MB, null).detail;
  assert.equal(detail(waits), "4,0 MB");
  assert.equal(detail(progress("2", 0.5)), "1,0 de 4,0 MB · menos de un minuto");
});

test("lo que se dice de cada una, sin el nombre que ya está en la fila", () => {
  assert.equal(jobLine(file("1")), "Viajes · 1,0 MB");
  assert.equal(jobLine(photo("1")), "2,0 MB");
  assert.equal(jobLine(photo("1", "done", { message: "Ya estaba en O2" })), "Ya estaba en O2 Cloud");
  assert.equal(jobLine(file("1", "done", conflict("1"))), "La del iPhone: 2,0 MB, 6 dic 2026\nLa de O2 Cloud: 1,0 MB");
  assert.match(jobLine(file("1", "waiting", { waits_for: "o2" })), /otra cuenta/);
  assert.equal(uploadProblem(photo("1", "failed", { message: "1/L0/001: No se encuentra la foto." })), "No se encuentra la foto.");
  assert.equal(uploadProblem(photo("1", "failed", { message: "IMG_1.HEIC: Ya hay un IMG_1.HEIC de otro tamaño en O2." })), "Ya hay un IMG_1.HEIC de otro tamaño en O2.");
  assert.match(uploadProblem(photo("1", "failed", { message: "IMG_1.HEIC: API error: Upload failed (MED-1004)" })), /No queda espacio en O2 Cloud/);
});

test("lo que no va a poder subir no se ofrece reintentar", () => {
  assert.ok(refused({ message: "a.pdf: O2 no lo acepta: está vacío. Reintentarlo no servirá." }));
  assert.ok(refused({ message: "Upload rejected (MED-1000)" }));
  assert.ok(refused({ message: "Ya no está en el iPhone: vuelve a elegirlo." }));
  assert.ok(!refused({ message: "HTTP request failed: timed out" }));
});

test("se avisa antes de quitar una solo si algo se corta", () => {
  assert.equal(removalWarning(photo("1")), null);
  assert.equal(removalWarning(photo("1", "failed")), null);
  assert.match(removalWarning(photo("1", "running"))!, /a medias/);
  assert.match(removalWarning(file("1", "failed", { partials: [{ name: "1.pdf.part" }] }))!, /papelera.*sigue desde ahí/);
});

test("lo elegido se reparte según lo que ya hay en O2, y dónde", () => {
  const copy = (folder_path: string) => ({ folder_path, remote_name: "x", display_name: "x" });
  const matches: Record<string, { in_target: boolean; copies: ReturnType<typeof copy>[] }> = {
    "a.heic": { in_target: false, copies: [] },
    "b.heic": { in_target: true, copies: [copy("/"), copy("/Casa")] },
    "c.heic": { in_target: false, copies: [copy("/Viajes/Roma")] },
    "d.heic": { in_target: false, copies: [copy("/"), copy("/Casa")] },
    "e.pdf": { in_target: false, copies: [copy("/")] },
  };
  const split = splitChosen(["a.heic", "b.heic", "c.heic", "d.heic", "e.pdf", "nueva.heic"].map((name) => ({ name })), ({ name }) => matches[name]);
  assert.deepEqual(split.fresh.map(({ name }) => name), ["a.heic", "nueva.heic"]);
  assert.deepEqual(split.here.map(({ name }) => name), ["b.heic"]);
  assert.deepEqual(split.elsewhere.map(({ name }) => name), ["c.heic", "d.heic", "e.pdf"]);
  assert.deepEqual(split.where, ["Roma", "Cámara", "Casa", "la carpeta principal"]);
  assert.equal(placesText(split.where), "Roma, Cámara y 2 carpetas más");
  assert.equal(placesText(["Roma", "Casa"]), "Roma y Casa");
});

test("lo de la copia automática que no está en la cola también cuenta", () => {
  const auto = (id: string, state: Job["state"] = "queued", more: Partial<Job> = {}) =>
    photo(id, state, { spec: { kind: "upload_photo", asset_id: `${id}/L0/001`, folder_id: null, folder_path: "/", auto: true }, ...more });
  const batch = new Batch();
  batch.follow([auto("1", "running"), auto("2")]);
  batch.beyond({ photos: 97, videos: 1, bytes: 98 * MB });
  assert.deepEqual([batch.at, batch.total, batch.left], [1, 100, 100]);
  assert.equal(mixText(batch.leftMix()), "100 fotos y vídeos");
  assert.deepEqual(batch.bytes(null), { done: 0, total: 102 * MB });
  assert.equal(wordsOf("running", batch, null, null, null).short, "Subiendo 1 de 100");
  batch.follow([auto("1", "done"), auto("2", "running")]);
  assert.deepEqual([batch.at, batch.total], [2, 100]);
  // Con la cola vacía no hay nada subiendo, falte lo que falte.
  batch.follow([auto("1", "done"), auto("2", "failed")]);
  assert.equal(batch.left, 0);
});

test("que la copia automática no repita una no es noticia", () => {
  const spec: Job["spec"] = { kind: "upload_photo", asset_id: "1/L0/001", folder_id: null, folder_path: "/", auto: true };
  const batch = new Batch();
  batch.follow([photo("1", "running", { spec }), photo("2")]);
  const was = { message: "Ya estaba en O2; no se vuelve a subir" };
  const { ended } = batch.follow([photo("1", "done", { spec, ...was }), photo("2", "done", was)]);
  assert.equal(ended!.already, 1);
  const alone = new Batch();
  alone.follow([photo("1", "running", { spec })]);
  assert.equal(tallyText(alone.follow([photo("1", "done", { spec, ...was })]).ended!), "");
});
