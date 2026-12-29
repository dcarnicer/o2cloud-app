// Los escenarios de subir desde el iPhone (ios.mjs): elegir, lo que se
// pregunta antes, la hoja «Subidas» en cada estado y lo que pasa al acabar.

import { entry, listings, notice, sheetButton, tab, toast, top } from "./ios-helpers.mjs";

const indicator = (h) => h.page.locator(".uploads-bar");
const indicatorText = (h) => h.page.locator(".uploads-bar-text").textContent();
const add = (h, name) => top(h).getByRole("button", { name, exact: true });
const dialogs = (h) => h.page.locator("dialog[open]").count();
const card = (h) => h.page.locator(".up-card");
const part = (h, title) => h.page.locator(".up-part").filter({ has: h.page.getByRole("heading", { name: new RegExp(`^${title}`) }) });
/** Una acción de un menú, por su rótulo (el nombre lleva también su detalle). */
const choice = (h, label) => h.page.locator("dialog[open] .menu-row").filter({ has: h.page.getByText(label, { exact: true }) });
/** La cola, como la tiene el backend. */
const jobs = (h) => h.page.evaluate(async () => (await window.__TAURI_INTERNALS__.invoke("queue_view")).jobs);
const names = async (h) => (await jobs(h)).map((job) => job.name);
/** Cambia la red, el permiso o si iOS la ha parado. */
const system = (h, change) => h.page.evaluate((c) => window.__harness.uploads(c), change);
const queue = (h, view) => h.page.evaluate((v) => window.__harness.setQueue(v), view);
/** Hasta que la cola se queda sin nada que subir. */
const drained = async (h) => {
  for (let turn = 0; turn < 100; turn++) {
    if ((await jobs(h)).every((job) => job.state === "done" || job.state === "failed")) return;
    await h.wait(100);
  }
  h.expect(false, "la cola acaba");
};
/** La letra grande de Ajustes del iPhone. */
const bigText = (h, size = 26) => h.page.addStyleTag({ content: `:root { font-size: ${size}px !important }` });

const photo = (id, name, state, more = {}) => ({
  id, name, state, message: "", partials: [], service: "o2",
  size: /MOV$/.test(name) ? 48_200_000 : 2_640_000,
  spec: { kind: "upload_photo", asset_id: `FOTO-${id}/L0/001`, folder_id: null, folder_path: "" },
  ...more,
});
const file = (id, name, state, more = {}) => ({
  id, name, state, message: "", partials: [], service: "o2", size: 1_840_000,
  spec: { kind: "upload_path", path: `/ios-picked/${id}/${name}`, folder_id: 1000, folder_path: "/Viajes" },
  ...more,
});

/** Una cola con algo de cada cosa. */
const MIXED = {
  paused: null,
  jobs: [
    photo("s1", "IMG_5001.HEIC", "done", { message: "Subido" }),
    photo("s2", "IMG_5002.HEIC", "done", { message: "Ya estaba en O2" }),
    file("s3", "Billetes de tren.pdf", "done", {
      message: "Hay otra versión en O2: elige qué hacer",
      conflicts: [
        {
          local: "/ios-picked/s3/Billetes de tren.pdf", name: "Billetes de tren.pdf", size: 1_840_000, modified: "2026-12-06T10:12:00Z",
          cloud: { size: 1_210_000, modified: "2026-10-02T09:00:00Z" },
        },
      ],
    }),
    photo("s4", "IMG_5003.MOV", "failed", {
      message: "IMG_5003.MOV: Espacio libre insuficiente en el disco: hacen falta 180 MB.",
    }),
    file("s5", "Plano.pdf", "failed", { message: "Plano.pdf: API error: Upload rejected: Invalid media content (MED-1000)" }),
    photo("s6", "IMG_5004.MOV", "running"),
    photo("s7", "IMG_5005.HEIC", "queued"),
    photo("s8", "IMG_5006.HEIC", "queued"),
    file("s9", "Itinerario.docx", "queued"),
  ],
};
const progress = (h, id, name, part, size, phase = "upload", message = "") =>
  h.page.evaluate(
    (item) => window.__harness.emit("transfer-progress", item),
    { id, kind: "upload", name, phase, current: 1, total: 1, bytes_done: Math.round(size * part), bytes_total: size, message },
  );

const openUploads = async (h) => {
  await tab(h, "Inicio");
  await entry(h, "Subidas").click();
  await h.settle();
};

/** Tres fotos nuevas, y otras que `photoMatches` dice que ya están: un número
 * que es múltiplo de 7, en Cámara; de 5, en Viajes. */
const chosen = (...numbers) =>
  numbers.map((n) => ({ asset_id: `ELEGIDA-${n}/L0/001`, name: `IMG_${n}.HEIC`, size: 2_600_000, kind: "image" }));

export const uploads = [
  {
    name: "subir-fotos",
    title: "Subir fotos desde Fotos: elegirlas es todo lo que hay que hacer",
    dark: true,
    config: { iosPhotos: 12, uploading: { ms: 250, hold: "IMG_9071.HEIC" } },
    async run(h) {
      await tab(h, "Fotos");
      h.expect((await indicator(h).count()) === 0, "sin nada subiendo no hay indicador");
      await add(h, "Subir fotos").click();
      await h.page.waitForFunction(() => /3 de 12/.test(document.querySelector(".uploads-bar-text")?.textContent ?? ""));
      await h.wait(700);
      h.expect((await dialogs(h)) === 0, "no se pregunta nada");
      const list = await jobs(h);
      h.expect(list.length === 12, "las doce están en la cola");
      h.expect(
        list.every(({ spec }) => spec.kind === "upload_photo" && spec.folder_id === null && spec.folder_path === "" && spec.asset_id),
        "van a la raíz, por su identificador",
      );
      h.expect((await indicatorText(h)).startsWith("Subiendo 3 de 12"), "el indicador dice por cuál va");
      await h.shot();
      await indicator(h).click();
      await h.settle(350);
      await h.shot("hoja");
      await sheetButton(h, "Pausar las subidas").click();
      await h.settle(500);
      h.expect((await h.calls("queue_pause")).length === 1, "pausar llega al backend");
      h.expect((await card(h).textContent()).includes("En pausa"), "y se dice");
      await h.shot("pausa");
      await sheetButton(h, "Seguir").click();
      await h.settle(300);
      h.expect((await h.calls("queue_resume")).length === 1, "y seguir también");
    },
  },
  {
    name: "subir-una",
    title: "Una sola foto: sale en Cámara al acabar, sin perder el sitio, con un aviso",
    config: { iosPhotos: 1, uploading: { ms: 900 } },
    async run(h) {
      await tab(h, "Fotos");
      const before = (await h.calls("list_dir")).length;
      const body = top(h).locator(".body");
      await body.evaluate((node) => node.scrollTo(0, 900));
      await h.wait(300);
      // La primera que se ve entera, y a qué altura.
      const seen = () =>
        h.page.evaluate(() => {
          const edge = document.querySelector(".pane:not([hidden]) .body").getBoundingClientRect().top;
          const cells = [...document.querySelectorAll(".pane:not([hidden]) .photo-grid__cell")].filter((cell) => cell.getBoundingClientRect().top > edge);
          cells.sort((a, b) => Number(a.dataset.index) - Number(b.dataset.index));
          return { name: cells[0].getAttribute("aria-label"), top: Math.round(cells[0].getBoundingClientRect().top) };
        });
      const first = await seen();
      await add(h, "Subir fotos").click();
      await h.page.locator(".uploads-bar").waitFor();
      h.expect((await indicatorText(h)) === "Subiendo 1 foto", "con una sola no se cuenta «1 de 1»");
      await drained(h);
      await toast(h).waitFor();
      h.expect((await toast(h).textContent()) === "1 foto subida", "un aviso al acabar");
      await h.settle(1600);
      h.expect((await indicator(h).count()) === 0, "y el indicador se va");
      h.expect((await h.calls("list_dir")).length === before + 1, "Cámara se lee otra vez, sola");
      const after = await seen();
      h.expect(after.name === first.name && Math.abs(after.top - first.top) <= 1, `no se pierde el sitio (${JSON.stringify([first, after])})`);
      await body.evaluate((node) => node.scrollTo(0, 0));
      await h.wait(300);
      h.expect((await h.page.getByRole("gridcell", { name: /IMG_9001/ }).or(h.page.locator('[aria-label*="IMG_9001"]')).count()) > 0, "la nueva está la primera");
      await h.shot();
    },
  },
  {
    name: "subir-archivos",
    title: "Subir archivos a la carpeta abierta; al acabar salen en ella",
    config: { libraryCheck: [], uploading: { ms: 500 } },
    async run(h) {
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await add(h, "Añadir a Viajes").click();
      await h.wait(350);
      await h.shot("menu");
      await choice(h, "Subir archivos").click();
      await h.page.locator(".uploads-bar").waitFor();
      const list = await jobs(h);
      h.expect(list.length === 2 && list.every(({ spec }) => spec.folder_id === 1000 && spec.folder_path === "/Viajes"), "van a la carpeta abierta");
      h.expect(list[0].spec.path === "/ios-picked/1/Presupuesto reforma.pdf", "con la copia que dio el selector");
      await h.called("library_check_paths", { folderId: 1000, folderPath: "/Viajes" });
      await drained(h);
      await toast(h).waitFor();
      h.expect((await toast(h).textContent()) === "2 archivos subidos", "un aviso por tanda");
      await h.settle(1500);
      h.expect((await entry(h, "Presupuesto reforma.pdf").count()) === 1, "salen en la carpeta sin recargarla a mano");
      await h.shot();
    },
  },
  {
    name: "subir-por-ruta",
    title: "En una carpeta abierta por su ruta, los archivos no acaban en la raíz",
    config: { libraryCheck: [], uploading: { ms: 200 } },
    async run(h) {
      await tab(h, "Inicio");
      await entry(h, "Documentos").click();
      await h.settle();
      const row = top(h).locator(".row").filter({ hasText: "Casa ·" }).first();
      await row.getByRole("button", { name: /^Acciones de/ }).click();
      await sheetButton(h, "Mostrar en su carpeta").click();
      await h.settle();
      await add(h, "Añadir a Casa").click();
      await choice(h, "Subir archivos").click();
      await h.settle();
      const casa = Object.values(h.fixture.folders).find((folder) => folder.path === "/Casa");
      const list = await jobs(h);
      h.expect(list.length === 2 && list.every(({ spec }) => spec.folder_id === casa.id), "se busca su ID antes de subir");
    },
  },
  {
    name: "subir-inicio",
    title: "Desde Inicio: fotos o archivos, y a qué carpeta van",
    config: { libraryCheck: [] },
    async run(h) {
      await h.settle();
      await add(h, "Subir a O2 Cloud").click();
      await h.wait(350);
      await h.shot("menu");
      await choice(h, "Subir archivos").click();
      await h.settle(350);
      await h.shot("carpeta");
      await sheetButton(h, "Cancelar").click();
      await h.settle(300);
      await h.called("ios_discard_files", { paths: ["/ios-picked/1/Presupuesto reforma.pdf", "/ios-picked/2/Notas de la reunión.txt"] });
      h.expect((await jobs(h)).length === 0, "cancelar no sube nada");

      await add(h, "Subir a O2 Cloud").click();
      await choice(h, "Subir archivos").click();
      await h.settle(350);
      await h.page.locator("dialog[open]").getByRole("button", { name: "Casa", exact: true }).click();
      await h.settle();
      await sheetButton(h, "Subir aquí").click();
      await h.settle(300);
      const casa = Object.values(h.fixture.folders).find((folder) => folder.path === "/Casa");
      h.expect((await jobs(h)).every(({ spec }) => spec.folder_id === casa.id && spec.folder_path === "/Casa"), "van a la elegida");
      h.expect((await h.calls("ios_discard_files")).length === 1, "y sus copias se quedan");
    },
  },
  {
    name: "subir-repetidas",
    title: "Las que ya están en O2 se quedan fuera, y se puede cambiar de idea",
    // 9009 = 7·1287: en Cámara; 9005: en Viajes; las otras dos, nuevas.
    config: { iosPhotos: chosen(9001, 9003, 9009, 9005) },
    async run(h) {
      await tab(h, "Fotos");
      await add(h, "Subir fotos").click();
      await h.settle(350);
      await h.shot();
      await choice(h, "Subir solo lo nuevo").click();
      await h.settle(300);
      h.expect(JSON.stringify(await names(h)) === JSON.stringify(["IMG_9001.HEIC", "IMG_9003.HEIC"]), "solo van las nuevas");
      h.expect((await toast(h).textContent()).includes("1 foto ya estaba en Cámara"), "y se dice cuál se queda fuera");
      await h.shot("aviso");

      await add(h, "Subir fotos").click();
      await choice(h, "Subir todo").click();
      await h.settle(300);
      h.expect((await names(h)).slice(2).join() === "IMG_9001.HEIC,IMG_9003.HEIC,IMG_9005.HEIC", "o todas, menos la que ya está donde iría");

      await h.configure({ iosPhotos: chosen(9009) });
      await add(h, "Subir fotos").click();
      await h.settle(300);
      h.expect((await toast(h).textContent()).includes("Ya está en Cámara: no se sube otra vez"), "si ya están todas, no hay nada que subir");
      h.expect((await jobs(h)).length === 5, "y la cola sigue igual");

      // Con mucha cuenta que mirar, se dice; y no hay por qué esperar.
      await h.configure({ iosPhotos: chosen(9004), delays: { library_match_photos: 4000 } });
      await add(h, "Subir fotos").click();
      await h.page.getByText("Mirando si ya están en O2 Cloud…").waitFor();
      await h.wait(350);
      await h.shot("mirando");
      await sheetButton(h, "Subir sin mirar").click();
      await h.wait(400);
      h.expect((await names(h)).at(-1) === "IMG_9004.HEIC", "se puede subir sin esperar");
      await add(h, "Subir fotos").click();
      await h.page.getByText("Mirando si ya están en O2 Cloud…").waitFor();
      await sheetButton(h, "Cancelar").click();
      await h.settle(300);
      h.expect((await jobs(h)).length === 6, "o cancelar");
    },
  },
  {
    name: "subir-moviles",
    title: "Con datos móviles: ahora o al volver la Wi‑Fi",
    config: { iosPhotos: 12, iosNetwork: "mobile", uploading: { ms: 200 } },
    async run(h) {
      await tab(h, "Fotos");
      await add(h, "Subir fotos").click();
      await h.settle(350);
      await h.shot();
      await choice(h, "Esperar a la Wi‑Fi").click();
      await h.settle(500);
      h.expect((await indicatorText(h)) === "12 esperan a la Wi‑Fi", "se dice a qué esperan");
      h.expect((await jobs(h)).every((job) => job.state === "queued"), "y no empieza ninguna");
      await h.shot("esperan");
      // Más, mientras otras esperan: ya se eligió esperar.
      await add(h, "Subir fotos").click();
      await h.settle(400);
      h.expect((await dialogs(h)) === 0, "no se vuelve a preguntar");
      await indicator(h).click();
      await h.settle(350);
      await h.shot("hoja");
      await sheetButton(h, "Subir ahora con datos móviles").click();
      await h.wait(300);
      await h.called("ios_uploads_mobile_data", { allow: true, once: true });
      await drained(h);
      await h.settle(400);
      const after = await h.page.evaluate(() => window.__TAURI_INTERNALS__.invoke("ios_uploads"));
      h.expect(!after.mobile_data && !after.once, "era solo por esta vez");
      await sheetButton(h, "Hecho").click();
      await h.wait(300);

      // La Wi‑Fi vuelve: siguen solas.
      await add(h, "Subir fotos").click();
      await choice(h, "Esperar a la Wi‑Fi").click();
      await h.settle(400);
      await system(h, { iosNetwork: "wifi" });
      await h.wait(600);
      h.expect((await indicatorText(h)).startsWith("Subiendo"), "con Wi‑Fi siguen solas");
    },
  },
  {
    name: "subir-permiso",
    title: "Sin permiso para ver las fotos, o solo para algunas",
    config: { photosStatus: "not_determined", photosAnswer: "denied" },
    async run(h) {
      await tab(h, "Fotos");
      await add(h, "Subir fotos").click();
      await h.settle(350);
      h.expect((await h.calls("photos_request_access")).length === 1, "se pide el permiso");
      h.expect((await h.calls("ios_pick_photos")).length === 0, "y sin él no sale el selector");
      await h.shot("denegado");
      await sheetButton(h, "Abrir Ajustes").click();
      await h.settle();
      h.expect((await h.calls("ios_open_settings")).length === 1, "lleva a los ajustes de iOS");

      await h.configure({ photosStatus: "limited", iosPhotos: 0, iosUnreadable: 3 });
      await add(h, "Subir fotos").click();
      await h.settle(350);
      await h.shot("limitado");
      await sheetButton(h, "Cancelar").click();
      await h.wait(300);

      await h.configure({ iosPhotos: 2, iosUnreadable: 1 });
      await add(h, "Subir fotos").click();
      await h.settle(300);
      h.expect((await jobs(h)).length === 2, "las que sí se leen se suben");
      h.expect((await toast(h).textContent()).includes("Cúmulo solo ve algunas de tus fotos: 1 no se ha podido leer"), "y se dice cuántas no");
      await h.shot("algunas");

      await h.configure({ photosStatus: "restricted" });
      await add(h, "Subir fotos").click();
      await h.settle(350);
      await h.shot("restringido");
    },
  },
  {
    name: "subir-aviso",
    title: "Una foto que sube en un momento no tapa lo que hay que saber de las otras",
    config: { photosStatus: "limited", iosPhotos: 1, iosUnreadable: 2, uploading: { ms: 150 } },
    async run(h) {
      const both = async (done, rest) => {
        await drained(h);
        await h.page.waitForFunction((text) => document.querySelector(".toast")?.textContent.startsWith(text), done);
        const said = await toast(h).textContent();
        h.expect(said.includes(rest), `se dicen las dos cosas: «${said}»`);
      };
      await tab(h, "Fotos");
      await add(h, "Subir fotos").click();
      await both("1 foto subida. ", "Cúmulo solo ve algunas de tus fotos: 2 no se han podido leer");
      await h.settle(300);
      await h.shot();
      await toast(h).getByRole("button", { name: "Ajustes" }).click();
      await h.settle(200);
      h.expect((await h.calls("ios_open_settings")).length === 1, "y sigue llevando a los ajustes");

      // Otra tanda no arrastra lo de la anterior, ya leído.
      await h.configure({ iosPhotos: chosen(9003, 9009), iosUnreadable: 0 });
      await add(h, "Subir fotos").click();
      await both("1 foto subida. ", "1 foto ya estaba en Cámara");
      h.expect(!(await toast(h).textContent()).includes("solo ve algunas"), "solo lo de esta");
    },
  },
  {
    name: "subidas",
    title: "La hoja «Subidas» con algo de cada cosa, y lo que se hace con cada una",
    dark: true,
    config: { queue: MIXED },
    async run(h) {
      await h.settle();
      await h.shot("inicio");
      await openUploads(h);
      for (const bytes of [0.2, 0.25, 0.3, 0.36]) {
        await progress(h, "s6", "IMG_5004.MOV", bytes, 48_200_000);
        await h.wait(150);
      }
      await h.wait(500);
      const running = part(h, "Ahora");
      h.expect((await running.textContent()).includes("16,5 de 46,0 MB"), `dice cuánto lleva: ${await running.textContent()}`);
      await h.shot();
      const failed = part(h, "No se han subido");
      const said = await failed.textContent();
      h.expect(said.includes("No queda sitio en el iPhone"), "el disco lleno, en una frase");
      h.expect(said.includes("O2 no acepta este archivo"), "y lo que O2 rechaza");
      h.expect((await failed.getByRole("button", { name: "Reintentar Plano.pdf" }).count()) === 0, "que no se ofrece reintentar");
      await failed.getByRole("button", { name: "Reintentar IMG_5003.MOV" }).click();
      await h.settle(300);
      await h.called("queue_retry", { ids: ["s4"] });

      const conflicts = part(h, "Ya hay otra versión");
      await conflicts.getByRole("button", { name: "Sobrescribir" }).click();
      await h.settle(400);
      const again = (await jobs(h)).at(-1);
      h.expect(again.spec.on_conflict === "overwrite" && again.spec.path === "/ios-picked/s3/Billetes de tren.pdf", "sobrescribir es subirlo otra vez, diciéndolo");
      await h.called("queue_conflicts_answered", { id: "s3" });
      const order = await h.page.evaluate(() => window.__harness.calls.map(({ cmd }) => cmd).filter((cmd) => /queue_(add|conflicts)/.test(cmd)));
      h.expect(order.join() === "queue_add,queue_conflicts_answered", "primero la nueva, y luego se da por contestada");
      h.expect((await h.calls("ios_discard_files")).length === 0, "y su copia sigue haciendo falta");

      // Quitar la que está subiendo se pregunta; una que espera, no.
      await part(h, "En espera").getByRole("button", { name: "Quitar IMG_5005.HEIC" }).click();
      await h.settle(300);
      await h.called("queue_remove_many", { ids: ["s7"] });
      await part(h, "Ahora").getByRole("button", { name: "Cancelar IMG_5004.MOV" }).click();
      await h.wait(350);
      await h.shot("cancelar");
      await sheetButton(h, "Dejar de subir").click();
      await h.settle(300);
      await h.called("queue_remove_many", { ids: ["s6"] });

      await part(h, "En espera").getByRole("button", { name: "Quitar todo" }).click();
      await h.wait(350);
      await h.shot("quitar");
      await h.page.locator("dialog[role=alertdialog]").getByRole("button", { name: "Quitar todo" }).click();
      await h.settle(400);
      const removed = await h.calls("queue_remove_many");
      h.expect(removed.length === 3 && removed[2].args.ids.length > 1, "«Quitar todo» las quita con una sola petición");
      await part(h, "Ya en O2 Cloud").getByRole("button", { name: "Limpiar" }).click();
      await h.settle(400);
      h.expect((await names(h)).join() === "Plano.pdf", `solo queda la que no se puede subir: ${await names(h)}`);
      await part(h, "No se han subido").getByRole("button", { name: "Quitar Plano.pdf" }).click();
      await h.settle(400);
      await h.shot("vacia");
    },
  },
  {
    name: "subidas-conflictos",
    title: "Varios archivos que O2 ya tiene en otra versión: uno a uno o todos",
    config: {
      uploading: { ms: 120, conflicts: ["Uno.pdf", "Dos.pdf", "Tres.pdf"] },
      queue: { paused: null, jobs: ["Uno.pdf", "Dos.pdf", "Tres.pdf"].map((name, at) => file(`c${at}`, name, "queued")) },
    },
    async run(h) {
      await h.settle();
      await h.page.evaluate(() => window.__harness.uploads({}));
      await toast(h).waitFor();
      h.expect((await toast(h).textContent()).startsWith("3 esperan a que elijas"), "el aviso del final lo dice");
      await h.shot("aviso");
      h.expect((await indicatorText(h)) === "3 sin subir", "y el indicador se queda hasta que se miren");
      await toast(h).getByRole("button", { name: "Ver" }).click();
      await h.settle(350);
      await h.shot();
      await part(h, "Ya hay otra versión").getByRole("button", { name: "Omitir Dos.pdf" }).or(part(h, "Ya hay otra versión").getByRole("button", { name: "Omitir" }).nth(1)).first().click();
      await h.settle(300);
      await h.called("ios_discard_files", { paths: ["/ios-picked/c1/Dos.pdf"] });
      await part(h, "Ya hay otra versión").getByRole("button", { name: "Todos…" }).click();
      await h.wait(350);
      await h.shot("todos");
      await sheetButton(h, "Sobrescribir todos").click();
      await drained(h);
      await h.settle(400);
      h.expect((await jobs(h)).filter((job) => job.spec.on_conflict === "overwrite" && job.message === "Subido").length === 2, "se suben las otras dos");
      await sheetButton(h, "Hecho").click();
      await h.wait(300);
      h.expect((await indicator(h).count()) === 0, "ya no queda nada por mirar");
    },
  },
  {
    name: "subidas-estados",
    title: "Por qué no sube: la Wi‑Fi, iOS, la conexión, la sesión",
    config: { iosLogin: "asks" },
    async run(h) {
      const six = Array.from({ length: 6 }, (_, at) => photo(`e${at}`, `IMG_60${10 + at}.HEIC`, "queued"));
      await h.settle();
      const see = async (name, change, view, line) => {
        await h.configure({});
        await system(h, { iosNetwork: "wifi", iosCut: false, ...change });
        await queue(h, { paused: null, jobs: six, ...view });
        await h.wait(500);
        const said = await indicatorText(h);
        h.expect(said === line, `${name}: «${said}», no «${line}»`);
        await indicator(h).click();
        await h.settle(350);
        await h.shot(name);
        await sheetButton(h, "Hecho").click();
        await h.wait(300);
      };
      await see("fondo", { iosCut: true }, {}, "6 esperan a seguir");
      await see("sin-red", { iosNetwork: "none" }, {}, "6 esperan la conexión");
      await see("usuario", {}, { paused: "user" }, "En pausa · 6 fotos");
      await see("ilegible", {}, { paused: "session_unreadable" }, "6 esperan a que las sigas");
      await see("sesion", {}, { paused: "session" }, "6 esperan a que entres");
      const logins = (await h.calls("login")).map(({ args }) => args.quiet);
      h.expect(logins.length === 1 && logins[0] === true, `se intenta renovar la sesión una vez, sin enseñar nada: ${logins}`);
      h.expect((await notice(h).textContent()).includes("caducado"), "y el aviso de abajo pide entrar");
      await indicator(h).click();
      await h.settle(300);
      await sheetButton(h, "Entrar").click();
      await h.settle(500);
      h.expect((await h.calls("login")).at(-1).args.quiet === false, "«Entrar» enseña la página de O2");
      h.expect((await notice(h).count()) === 0, "y al entrar el aviso se va");
    },
  },
  {
    name: "subidas-reintento",
    title: "Ha fallado y espera para reintentar: se dice cuándo; y VoiceOver cuenta bien las que esperan",
    config: { queue: MIXED },
    async run(h) {
      const size = 48_200_000;
      await openUploads(h);
      await progress(h, "s6", "IMG_5004.MOV", 0.4, size);
      await h.wait(500);
      const running = part(h, "Ahora");
      const waits = "Ha fallado; reintento 1 de 6 en 1 min…\nHTTP request failed: timed out";
      await progress(h, "s6", "IMG_5004.MOV", 0, size, "upload", waits);
      await h.wait(600);
      const said = await running.textContent();
      h.expect(said.includes("Ha fallado; reintento 1 de 6 en 1 min…"), `se ve en su fila: ${said}`);
      h.expect(!said.includes("HTTP"), "sin el error del CLI");
      await h.shot();
      await progress(h, "s6", "IMG_5004.MOV", 0.1, size);
      await h.wait(600);
      h.expect((await running.textContent()).includes("de 46,0 MB"), "y al volver a subir, cuánto lleva");
      await sheetButton(h, "Hecho").click();
      await h.wait(300);

      // Al caducar la sesión, la que subía vuelve a contarse un poco después.
      const two = [photo("v1", "IMG_1.HEIC", "failed", { message: "Tu sesión ha caducado" }), photo("v2", "IMG_2.HEIC", "queued")];
      await queue(h, { paused: "session", jobs: two });
      await h.wait(300);
      await queue(h, { paused: "session", jobs: two.map((job) => ({ ...job, state: "queued", message: "" })) });
      await h.wait(900);
      const spoken = await h.page.locator("#status").textContent();
      h.expect(spoken === "2 esperan a que entres", `las cuenta todas: «${spoken}»`);
    },
  },
  {
    name: "subidas-tiempo",
    title: "Un vídeo grande: lo que queda, cuando ya hay de qué fiarse",
    config: { queue: { paused: null, jobs: [photo("t1", "IMG_8001.MOV", "queued", { size: 480_000_000 })] }, uploading: { ms: 60_000, pace: 60 } },
    async run(h) {
      await h.settle();
      await system(h, {});
      await indicator(h).click();
      await h.wait(4_000);
      const early = await card(h).locator(".up-detail").textContent();
      h.expect(/^\d+,\d de 458 MB$/.test(early), `al empezar, solo lo que lleva: «${early}»`);
      await h.wait(8_000);
      const later = await card(h).locator(".up-detail").textContent();
      h.expect(/^\d+,?\d* de 458 MB · (unos \d min|menos de un minuto)$/.test(later), `y luego cuánto queda: «${later}»`);
      await h.shot();
    },
  },
  {
    name: "subidas-miles",
    title: "Miles en la cola: la hoja abre y se mueve igual",
    config: {
      queue: {
        paused: null,
        jobs: Array.from({ length: 4000 }, (_, at) => photo(`m${at}`, `IMG_${1000 + at}.HEIC`, at < 60 ? "done" : at < 100 ? "failed" : at === 100 ? "running" : "queued", { message: at < 60 ? "Subido" : at < 100 ? "No se ha podido subir." : "" })),
      },
    },
    async run(h) {
      await openUploads(h);
      await h.shot();
      const rows = () => h.page.locator("dialog[open] .up-row").count();
      const first = await rows();
      h.expect(first < 300, `no se pintan todas: ${first} filas de 4.000`);
      // Cada cambio de la cola toca lo que cambia, no la hoja entera.
      const cost = await h.page.evaluate(async () => {
        const { jobs } = await window.__TAURI_INTERNALS__.invoke("queue_view");
        let changed = 0;
        const seen = new MutationObserver((records) => (changed += records.length));
        seen.observe(document.querySelector("dialog[open]"), { childList: true, subtree: true, characterData: true });
        let longest = 0;
        const watch = new PerformanceObserver((list) => list.getEntries().forEach((entry) => (longest = Math.max(longest, entry.duration))));
        watch.observe({ entryTypes: ["longtask"] });
        for (let turn = 0; turn < 10; turn++) {
          const at = 100 + turn;
          jobs[at] = { ...jobs[at], state: "done", message: "Subido" };
          jobs[at + 1] = { ...jobs[at + 1], state: "running" };
          window.__harness.setQueue({ paused: null, jobs });
          await new Promise((resolve) => setTimeout(resolve, 260));
        }
        return { changed, longest: Math.round(longest) };
      });
      h.note(`10 cambios de la cola: ${cost.changed} cambios en la página, la tarea más larga ${cost.longest} ms`);
      h.expect(cost.changed < 200, `10 cambios tocan ${cost.changed} cosas de la página`);
      await h.page.locator("dialog[open]").evaluate((node) => node.scrollTo(0, node.scrollHeight));
      await h.wait(400);
      h.expect((await rows()) > first, "al bajar salen más");
    },
  },
  {
    name: "subidas-dock",
    title: "El indicador, el reproductor y el aviso a la vez, sin tapar nada",
    dark: true,
    config: { queue: MIXED, songCount: 40 },
    async run(h) {
      await tab(h, "Música");
      await h.page.locator(".track-row button").nth(2).click();
      await h.settle(400);
      await h.shot("mini");
      await h.configure({ offline: true });
      await system(h, { iosNetwork: "none" });
      await top(h).locator(".body").evaluate((node) => node.scrollTo(0, node.scrollHeight));
      await h.page.evaluate(() => window.dispatchEvent(new Event("offline")));
      await h.wait(500);
      await notice(h).waitFor();
      const last = await h.page.evaluate(() => {
        const rows = [...document.querySelectorAll(".pane:not([hidden]) .track-row")];
        const end = document.querySelector(".pane:not([hidden]) .body");
        end.scrollTo(0, end.scrollHeight);
        return document.querySelector(".dock").getBoundingClientRect().top - rows.at(-1).getBoundingClientRect().bottom;
      });
      h.expect(last >= 0, `la última canción queda por encima de lo fijo (${Math.round(last)} px)`);
      await h.shot("todo");
    },
  },
  {
    name: "subidas-apaisado",
    title: "De lado: lo fijo, en una línea, y la hoja",
    size: { width: 852, height: 393 },
    safe: "landscape",
    config: { queue: MIXED },
    async run(h) {
      await tab(h, "Música");
      await h.page.locator(".track-row button").nth(1).click();
      await h.settle(400);
      await h.page.evaluate(() => window.dispatchEvent(new Event("offline")));
      await h.wait(400);
      const boxes = await h.page.locator(".dock > :not(:empty)").evaluateAll((nodes) => nodes.map((node) => node.getBoundingClientRect().left));
      h.expect(boxes.length === 3 && new Set(boxes).size === 3, "las tres cosas, una junto a otra");
      await h.shot();
      await indicator(h).click();
      await h.settle(350);
      await h.shot("hoja");
    },
  },
  {
    name: "subidas-letra",
    title: "Con la letra más grande y en un iPhone pequeño",
    size: { width: 375, height: 667 },
    config: { queue: MIXED, iosNetwork: "mobile" },
    async run(h) {
      await bigText(h);
      await tab(h, "Archivos");
      await entry(h, "Viajes").click();
      await h.settle();
      await h.shot("carpeta");
      await add(h, "Añadir a Viajes").click();
      await h.wait(350);
      await h.shot("menu");
      await sheetButton(h, "Cancelar").click();
      await h.wait(300);
      await indicator(h).click();
      await h.settle(350);
      await h.shot("hoja");
      const wide = await h.page.locator("dialog[open]").evaluate((node) => node.scrollWidth - node.clientWidth);
      h.expect(wide <= 0, `nada se sale de lado (${wide} px)`);
      const small = await h.page.locator("dialog[open] button:visible").evaluateAll((nodes) =>
        nodes.filter((node) => node.getBoundingClientRect().height < 43.5).map((node) => node.textContent || node.getAttribute("aria-label")),
      );
      h.expect(!small.length, `botones de menos de 44: ${small.join(", ")}`);
    },
  },
  {
    name: "subidas-ajustes",
    title: "Ajustes: subir con datos móviles, y lo que ocupan los que esperan",
    dark: true,
    config: { queue: MIXED, iosNetwork: "mobile" },
    async run(h) {
      await h.settle();
      await h.page.getByRole("button", { name: "Ajustes" }).click();
      await h.settle(350);
      const mobile = h.page.getByRole("switch", { name: "Subir con datos móviles" });
      h.expect((await mobile.getAttribute("aria-checked")) === "false", "apagado de inicio");
      await mobile.scrollIntoViewIfNeeded();
      await h.shot();
      const said = await h.page.locator("dialog[open]").textContent();
      h.expect(said.includes("Ahora esperan 3 archivos: 5,3 MB en el iPhone"), "lo que ocupan las copias");
      await mobile.click();
      await h.settle(300);
      await h.called("ios_uploads_mobile_data", { allow: true, once: false });
      h.expect((await mobile.getAttribute("aria-checked")) === "true", "y se enciende");
      await h.shot("encendido");
      await h.configure({ fail: { ios_uploads_mobile_data: "No se pudo guardar el ajuste: disco lleno" } });
      await mobile.click();
      await h.settle(300);
      h.expect((await mobile.getAttribute("aria-checked")) === "true", "si no se guarda, se queda como estaba");
    },
  },
  {
    name: "subidas-vuelta",
    title: "Lo que acaba con la app cerrada o detrás se cuenta al volver",
    config: { queue: { paused: null, jobs: [photo("v1", "IMG_7001.HEIC", "queued"), photo("v2", "IMG_7002.HEIC", "queued")] } },
    async run(h) {
      await h.settle(400);
      const hide = (hidden) =>
        h.page.evaluate((on) => {
          Object.defineProperty(document, "hidden", { value: on, configurable: true });
          document.dispatchEvent(new Event("visibilitychange"));
        }, hidden);
      await hide(true);
      await queue(h, { paused: null, jobs: [photo("v1", "IMG_7001.HEIC", "done", { message: "Subido" }), photo("v2", "IMG_7002.HEIC", "failed", { message: "No se ha podido subir." })] });
      await h.wait(500);
      h.expect((await toast(h).count()) === 0, "detrás no se dice nada");
      await hide(false);
      await toast(h).waitFor();
      h.expect((await toast(h).textContent()).startsWith("1 foto subida. 1 no se ha subido"), "al volver, cómo ha ido");
      await h.shot();
      // Lo que se subió hace un momento puede tardar en salir: se mira otra vez.
      const before = (await h.calls("home_overview")).length;
      await h.page.waitForFunction((count) => window.__harness.calls.filter((call) => call.cmd === "home_overview").length > count, before, { timeout: 25_000 });
    },
  },
];
