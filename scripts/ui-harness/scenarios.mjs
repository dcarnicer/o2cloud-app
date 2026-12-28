// Los escenarios de captura: uno por pantalla o estado. Cada uno prepara el
// mock (`config`, ver mock-tauri.js), llega a la pantalla como lo haría
// alguien con el ratón y el teclado, espera a que se asiente y guarda la
// captura. `title`, `how` y `caveat` van a INDEX.md; `parts`, a las capturas
// con parte (`NN-nombre-parte.png`); `widths` y `dark`, a sus variantes.

import { buildFixture } from "./fixture.mjs";

const FIXTURE = buildFixture();
const folderAt = (path) => {
  const folder = Object.values(FIXTURE.folders).find((f) => f.path === path);
  if (!folder) throw new Error(`No hay carpeta ${path} en los datos`);
  return { id: folder.id, path: folder.path };
};

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const SESSION_EXPIRED = "La sesión de O2 ha caducado. Vuelve a iniciar sesión.";

// ---------- Trabajos de la cola (QueueJob, src-tauri/src/queue.rs) ----------

function upload(id, local, folder, state, { size, message = "", partials = [], conflicts } = {}) {
  return {
    id,
    spec: { kind: "upload_path", path: local, folder_id: folder.id, folder_path: folder.path, on_conflict: null, known_sha256: null },
    name: local.split("/").pop(),
    size,
    state,
    message,
    partials,
    ...(conflicts ? { conflicts } : {}),
  };
}

/** Una carpeta «Como .zip». */
function zipUpload(...args) {
  const job = upload(...args);
  return { ...job, name: `${job.name}.zip`, spec: { ...job.spec, zip: true } };
}

function download(id, name, size, state, message = "") {
  return {
    id,
    spec: {
      kind: "download",
      args: {
        id: 51_000 + id.length,
        name,
        dest: `/Users/usuario/Downloads/${name}`,
        chunked: false,
        cliSplit: false,
        manifestId: null,
        parts: [],
        size,
        folderId: folderAt("/Viajes").id,
        folderPath: "/Viajes",
        overwrite: true,
      },
    },
    name,
    size,
    state,
    message,
    partials: [],
  };
}

const VIAJES = folderAt("/Viajes");
const FACTURAS = folderAt("/Facturas 2025");
const ROOT = { id: null, path: "/" };

const conflict = (name, size, cloudSize, day) => ({
  local: `/Users/usuario/Pictures/Lisboa/${name}`,
  // Dentro de la carpeta subida: la subcarpeta de O2 a la que iba.
  folder_id: folderAt("/Viajes").id,
  folder_path: "/Viajes",
  name,
  size,
  modified: `2024-06-${day}T18:20:00Z`,
  cloud: { size: cloudSize, modified: `2024-06-${day}T16:02:00Z` },
});

/** La cola mezclada: subida y descarga en curso, en espera, en cola, hechas, fallidas y un conflicto. */
const MIXED_QUEUE = {
  paused: null,
  jobs: [
    upload("job-up-run", "/Users/usuario/Movies/Ruta en bici 4K.mp4", VIAJES, "running", {
      size: Math.round(9.6 * GB),
      partials: [{ name: "Ruta en bici 4K.mp4", folder_id: VIAJES.id, folder_path: VIAJES.path, before: [], size: Math.round(9.6 * GB) }],
    }),
    download("job-down-run", "Timelapse puerto.mov", Math.round(3.8 * GB), "running"),
    upload("job-up-wait", "/Volumes/Externo/Fotos 2019", ROOT, "waiting", {
      size: 0,
      message: "Esperando: no se encuentra /Volumes/Externo/Fotos 2019 (¿disco desconectado?). Seguirá al volver.",
    }),
    ...[4131, 4132, 4133, 4134, 4135].map((n) =>
      upload(`job-up-q${n}`, `/Users/usuario/Pictures/Exportadas/IMG_${n}.MOV`, VIAJES, "queued", { size: Math.round((120 + (n % 7) * 90) * MB) }),
    ),
    upload("job-up-conflict", "/Users/usuario/Pictures/Lisboa", VIAJES, "done", {
      size: Math.round(96 * MB),
      message: "Subidos 14; 2 tienen otra versión en O2: elige qué hacer",
      conflicts: [conflict("IMG_2047.jpg", 5_412_220, 4_980_112, 13), conflict("IMG_2052.jpg", 6_001_004, 3_120_550, 14)],
    }),
    upload("job-up-fail", "/Users/usuario/Pictures/IMG_0457.jpg", FACTURAS, "failed", {
      size: Math.round(3.2 * MB),
      message: "O2 no acepta el archivo (MED-1000): su perfil de color no se puede leer.",
    }),
    download("job-down-fail", "Manual lavadora.pdf", Math.round(4.2 * MB), "failed", "No se ha podido descargar: O2 cortó la conexión (timeout). «Reintentar» sigue donde se quedó."),
    upload("job-up-done", "/Users/usuario/Documents/Factura luz octubre.pdf", FACTURAS, "done", { size: 182_400, message: "Subido" }),
    download("job-down-done", "Reserva hotel Alfama.pdf", 497_664, "done", "Descargado"),
    {
      id: "job-folder-done",
      spec: { kind: "download_folder", id: folderAt("/Recetas").id, name: "Recetas", dest: "/Users/usuario/Downloads" },
      name: "Recetas",
      size: Math.round(160 * MB),
      state: "done",
      message: "Descargada",
      partials: [],
    },
  ],
};

/** Carpetas «Como .zip»: una grande en varios, una en uno, una a medias y otra con versiones distintas en O2. */
const ZIP_QUEUE = {
  paused: null,
  jobs: [
    zipUpload("job-zip-run", "/Volumes/Externo/Fotos 2019", ROOT, "running", { size: Math.round(14.6 * GB) }),
    zipUpload("job-zip-one", "/Users/usuario/Pictures/Porto", VIAJES, "running", { size: Math.round(640 * MB) }),
    zipUpload("job-zip-fail", "/Volumes/Externo/Vídeos boda", ROOT, "failed", {
      size: Math.round(9.1 * GB),
      message: "1 de 3 .zip ya está en O2; «Reintentar» sigue por el que ha fallado.\nO2 cortó la conexión (timeout).",
    }),
    zipUpload("job-zip-conflict", "/Users/usuario/Pictures/Lisboa", VIAJES, "done", {
      size: Math.round(7.9 * GB),
      message: "Subidos 1; 2 tienen otra versión en O2: elige qué hacer",
      conflicts: [1, 2].map((n) => ({
        ...conflict(`Lisboa.00${n}.zip`, Math.round(3.8 * GB), Math.round((3.1 + n / 10) * GB), 12 + n),
        local: "/Users/usuario/Pictures/Lisboa",
        zip: true,
      })),
    }),
  ],
};

const UP_PROGRESS = {
  id: "job-up-run",
  kind: "upload",
  name: "Ruta en bici 4K.mp4",
  phase: "upload",
  current: 1,
  total: 3,
  bytes_done: Math.round(4.31 * GB),
  bytes_total: Math.round(9.6 * GB),
  message: "Subiendo fragmento 2/3",
};
const DOWN_PROGRESS = {
  id: "job-down-run",
  kind: "download",
  name: "Timelapse puerto.mov",
  phase: "download",
  current: 0,
  total: 0,
  bytes_done: Math.round(1.12 * GB),
  bytes_total: Math.round(3.8 * GB),
  message: "Descargando Timelapse puerto.mov",
};

/** La cola en pausa por el usuario: tres en cola y una hecha. */
const PAUSED_QUEUE = {
  paused: "user",
  jobs: [
    ...[4140, 4141, 4142].map((n) => upload(`job-p${n}`, `/Users/usuario/Pictures/Exportadas/IMG_${n}.MOV`, ROOT, "queued", { size: Math.round(300 * MB) })),
    upload("job-p-done", "/Users/usuario/Documents/Factura agua T2.pdf", FACTURAS, "done", { size: 180_224, message: "Subido" }),
  ],
};

/** La sesión caduca a media cola: antes (una subida en curso, cuatro en
 * cola y una hecha) y después (todo en cola, en pausa por la sesión). */
const SESSION_QUEUE = (() => {
  const queued = [4150, 4151, 4152, 4153].map((n) =>
    upload(`job-s${n}`, `/Users/usuario/Pictures/Exportadas/IMG_${n}.MOV`, ROOT, "queued", { size: Math.round(380 * MB) }),
  );
  const first = (state, message = "") =>
    upload("job-s4149", "/Users/usuario/Pictures/Exportadas/IMG_4149.MOV", ROOT, state, { size: Math.round(420 * MB), message });
  const done = upload("job-s-done", "/Users/usuario/Documents/Factura agua T2.pdf", FACTURAS, "done", { size: 180_224, message: "Subido" });
  return {
    running: { paused: null, jobs: [first("running"), ...queued, done] },
    paused: { paused: "session", jobs: [first("queued", "Esperando a que inicies sesión en O2"), ...queued, done] },
  };
})();

/** Lo que dice el backend cuando el llavero no da la sesión al CLI
 * (cli_schema.rs, `message_for_app`; el mismo texto que el arnés). */
const KEYCHAIN_REFUSED =
  "El llavero del sistema no ha dejado leer la sesión de O2: se denegó el permiso o está bloqueado. " +
  "Vuelve a intentarlo y, si el sistema pregunta, pulsa «Permitir siempre»; o cierra sesión y vuelve a entrar.";

/** El llavero no deja leer la sesión al arrancar, con la cola a medias:
 * antes (cuatro en cola y una hecha) y después (en pausa, con el porqué;
 * la primera, que lo encontró, otra vez en su sitio; ninguna fallida). */
const UNREADABLE_QUEUE = (() => {
  const queued = [4160, 4161, 4162, 4163].map((n) =>
    upload(`job-k${n}`, `/Users/usuario/Pictures/Exportadas/IMG_${n}.MOV`, ROOT, "queued", { size: Math.round(400 * MB) }),
  );
  const done = upload("job-k-done", "/Users/usuario/Documents/Factura agua T2.pdf", FACTURAS, "done", { size: 180_224, message: "Subido" });
  return {
    waiting: { paused: null, jobs: [...queued, done] },
    paused: { paused: "session_unreadable", pause_reason: KEYCHAIN_REFUSED, jobs: [...queued, done] },
  };
})();

// ---------- Ayudas comunes ----------

/** Abre Actividad con su botón de la barra (cerrado al empezar: cada
 * escenario empieza sin `localStorage`). */
async function openActivity(h) {
  await h.page.click("#activity-btn");
  await h.page.waitForSelector("#activity:not(.hidden)");
  await h.wait(250);
}

/** Un botón de Actividad por su nombre accesible (las acciones nombran su archivo). */
async function activityButton(h, name) {
  await h.page.locator(`#activity button[aria-label="${name}"]`).first().click();
  await h.wait(200);
}

/** Un .wsz mínimo (solo MAIN.BMP, 275×116 en magenta), en base64: la skin
 * «guardada» de `reproductor-winamp-skin`. */
const WINAMP_TEST_SKIN =
  "UEsDBBQAAAAIAKlSkl2l9lk/cwEAAGZ3AQAIAAAATUFJTi5CTVDt07ENwjAQQFGnpkzDCJRUDECfNTIBEuMHE4kB+PU7vZNlu/7PbX8v4zuPube567y+5rmM6/l+n//rZZz7m2McwL+0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONNqBRjvQaAca7UCjHWi0A412oNEONLOdD1BLAQIUAxQAAAAIAKlSkl2l9lk/cwEAAGZ3AQAIAAAAAAAAAAAAAACAAQAAAABNQUlOLkJNUFBLBQYAAAAAAQABADYAAACZAQAAAAA=";

async function closeToasts(h) {
  for (const close of await h.page.locator(".toast .toast-close").all()) await close.click().catch(() => {});
  await h.page.waitForFunction(() => !document.querySelector(".toast"), null, { timeout: 12000 }).catch(() => {});
}

async function menuItem(h, label) {
  await h.page.locator("#menu .menu-item", { hasText: label }).first().click();
}

/** «Mover a…» abierto: de la carpeta en la que se abre a la raíz, por la
 * primera carpeta de su ruta. */
async function moveToRoot(h) {
  await h.page.waitForFunction(() => document.querySelector("#move-list").dataset.empty !== "Cargando carpetas…");
  await h.page.locator("#move-path .crumb").first().click();
  await h.page.waitForFunction(() => document.querySelector("#move-path .crumb.current") === document.querySelector("#move-path .crumb"));
  await h.page.waitForSelector("#move-list .move-item");
}

/** Música → «▶ Reproducir», y la canción quieta en 1:04 (sigue «sonando»). */
async function startFrozen(h) {
  await h.page.click("#play-music-btn");
  await h.page.waitForSelector("#player:not(.hidden)");
  await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused && document.querySelector("#player-audio").readyState >= 1, null, { timeout: 10000 });
  await h.page.evaluate(
    () =>
      new Promise((resolve) => {
        const audio = document.querySelector("#player-audio");
        audio.playbackRate = 0;
        audio.addEventListener("seeked", resolve, { once: true });
        audio.currentTime = 64;
      }),
  );
}

async function contextMenu(h, name) {
  // Desplazar la lista cierra el menú (como en la app): primero a la vista.
  await h.row(name).scrollIntoViewIfNeeded();
  await h.wait(250);
  await h.row(name).click({ button: "right" });
  await h.page.waitForSelector("#menu:not(.hidden)");
  await h.wait(150);
}

/** El tema de la página: el elegido (`data-theme`), el guardado para el
 * próximo arranque (public/theme.js) y el que resulta. */
function themeNow(h) {
  return h.page.evaluate(() => ({
    chosen: document.documentElement.dataset.theme ?? null,
    kept: localStorage.getItem("o2cloud.theme"),
    scheme: getComputedStyle(document.documentElement).colorScheme,
    surface: getComputedStyle(document.documentElement).getPropertyValue("--ui-surface-app").trim(),
  }));
}

function expectTheme(now, chosen, scheme, when) {
  if (now.chosen !== chosen || now.scheme !== scheme) {
    throw new Error(`${when}: tema ${JSON.stringify(now)}, se esperaba ${chosen} (${scheme})`);
  }
}

async function search(h, text) {
  await h.page.click("#search");
  await h.page.keyboard.type(text, { delay: 20 });
  await h.page.keyboard.press("Enter");
}

async function viewer(h, name) {
  await h.sidebar("Viajes", "files");
  await h.row(name).click();
  await h.page.keyboard.press(" ");
  await h.page.waitForSelector("#viewer:not(.hidden)");
  await h.page.waitForFunction(() => !document.querySelector("#viewer-image").classList.contains("hidden") || /no tiene/.test(document.querySelector("#viewer-empty").textContent));
  await h.settle(300);
}

/** Lista/Galería en la barra: «Lista» (se recuerda para esa clase de vista). */
async function asList(h) {
  await h.page.click('#layout-toggle button[data-layout="list"]');
  await h.listed();
}

/** La celda de la cuadrícula cuyo nombre (para el lector) empieza por `name`. */
function cell(h, name) {
  return h.page.locator(`.photo-grid__cell[aria-label^="${name},"]`).first();
}

/** Subidas desde Fotos a la raíz (Cámara): una en curso y dos en cola. */
const CAMERA_UPLOADS = {
  paused: null,
  jobs: [1, 4, 7].map((index, n) => {
    const asset = FIXTURE.photos.assets[index];
    return {
      id: `job-photo-${index}`,
      spec: { kind: "upload_photo", asset_id: asset.id, folder_id: null, folder_path: "/" },
      name: asset.name,
      size: asset.size,
      state: n === 0 ? "running" : "queued",
      message: "",
      partials: [],
    };
  }),
};

/** Fotos de 9 MB que suben a la raíz de dos en dos, con `done` ya subidas. */
const PHOTO_PAIRS = 24;
function photoPairs(done) {
  return {
    paused: null,
    jobs: Array.from({ length: PHOTO_PAIRS }, (_, n) => ({
      id: `job-pair-${n}`,
      spec: { kind: "upload_photo", asset_id: `pair-${n}`, folder_id: null, folder_path: "/" },
      name: `IMG_${5201 + n}.HEIC`,
      size: 9 * MB,
      state: n < done ? "done" : n < done + 2 ? "running" : "queued",
      message: n < done ? "Subido" : "",
      partials: [],
    })),
  };
}

/** Ajustes, with its «Caché» box measured: it grows from «Midiendo…» to a
 * line per kind, which moves what is under it (scroll only after that). */
async function settingsMeasured(h) {
  await h.page.waitForFunction(() => {
    const box = document.querySelector("#settings-cache");
    return box && !/Midiendo/.test(box.textContent ?? "");
  });
}

/** «Nueva carpeta…», en el menú de Subir (ya no tiene botón propio). */
async function newFolder(h) {
  await h.page.click("#upload-btn");
  await h.page.locator("#menu .menu-item", { hasText: "Nueva carpeta…" }).click();
  await h.page.waitForSelector("#folder-modal:not(.hidden)");
}

async function waitToast(h, type) {
  await h.page.waitForSelector(`.toast.${type}`, { timeout: 10000 });
  await h.wait(450);
}

/**
 * Puntos del mapa de Lugares que se dibujan por encima de `selector` (un diálogo
 * o un panel abierto): una rejilla sobre la zona en que se solapan, más el centro
 * de los botones de zoom y de cada marcador que caiga dentro. Vacío si el mapa
 * queda debajo, como debe. Las teselas de Leaflet no reciben el ratón
 * (`pointer-events: none`) y `elementFromPoint` las atravesaría: mientras se
 * mide, todo el mapa lo recibe, y así el punto da lo que está pintado encima.
 */
async function mapAbove(h, selector) {
  return h.page.evaluate((selector) => {
    const probe = document.createElement("style");
    probe.textContent = "#map, #map * { pointer-events: auto !important; }";
    document.head.append(probe);
    try {
      const map = document.querySelector("#map").getBoundingClientRect();
      const box = document.querySelector(selector).getBoundingClientRect();
      const left = Math.max(map.left, box.left);
      const right = Math.min(map.right, box.right);
      const top = Math.max(map.top, box.top);
      const bottom = Math.min(map.bottom, box.bottom);
      if (right - left < 4 || bottom - top < 4) throw new Error(`${selector} no se solapa con el mapa`);
      const points = [];
      for (let i = 1; i < 12; i++) {
        for (let j = 1; j < 8; j++) points.push({ x: left + ((right - left) * i) / 12, y: top + ((bottom - top) * j) / 8, what: "mapa" });
      }
      for (const el of document.querySelectorAll("#map .leaflet-control a, #map .place-marker")) {
        const r = el.getBoundingClientRect();
        const x = r.left + r.width / 2;
        const y = r.top + r.height / 2;
        if (x > left && x < right && y > top && y < bottom) points.push({ x, y, what: el.className.split(" ")[0] });
      }
      return points
        .filter((p) => document.elementFromPoint(p.x, p.y)?.closest(".leaflet-container"))
        .map((p) => `${p.what} (${Math.round(p.x)}, ${Math.round(p.y)})`);
    } finally {
      probe.remove();
    }
  }, selector);
}

// ---------- Escenarios ----------

const songByTitle = (title) => FIXTURE.songs.find((song) => song.title === title);
const songByFile = (name) => FIXTURE.songs.find((song) => song.file.name === name);
const marDeFondo = songByTitle("Mar de fondo");
const faro = songByTitle("Faro");
const maqueta = songByFile("Maqueta ensayo.mp3");
const importedM3u = [
  "#EXTM3U",
  `#EXTINF:${Math.round(marDeFondo.duration)},Los Ejemplos - Mar de fondo`,
  `#CUMULO-ID:${marDeFondo.file.normal_id}`,
  marDeFondo.path,
  `#EXTINF:${Math.round(faro.duration)},Los Ejemplos - Faro`,
  faro.path,
  "#EXTINF:120,Maqueta ensayo",
  `D:\\Musica\\Maqueta ensayo.mp3`,
  "#EXTINF:90,No existe",
  "/Música/No existe.mp3",
  "",
].join("\n");

export const scenarios = [
  {
    name: "login-sin-sesion",
    title: "Arranque sin sesión: diálogo «Conecta con O2 Cloud»",
    how: "Abrir la app sin sesión de O2 (get_session_status → logged_in: false).",
    config: { session: "out" },
    async run(h) {
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      await h.ready();
      await h.shot();
      await h.axe("#login-modal");
    },
  },
  {
    name: "sin-sesion-ventana",
    title: "Ventana principal sin sesión, tras «Ahora no»",
    how: "Arranque sin sesión → «Ahora no» en el diálogo de login.",
    caveat: "Sin sesión la app no pide ningún listado: la lista queda vacía, sin texto de estado.",
    config: { session: "out" },
    async run(h) {
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      await h.ready();
      await h.page.click("#login-cancel");
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "raiz",
    platforms: ["windows", "linux"],
    title: "Raíz de O2 Cloud: Cámara (virtual), 12 carpetas y archivos sueltos",
    how: "Abrir la app con sesión.",
    caveat:
      "En la barra lateral, «O2 Cloud» y las carpetas fijadas en los ajustes del arnés (Viajes, Facturas 2025 y Trabajo); la raíz entera está en la tabla.",
    widths: [900, 1440],
    dark: true,
    async run(h) {
      await h.ready();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "carpeta",
    title: "Carpeta «Viajes»: 3 subcarpetas y 61 archivos mezclados con miniaturas",
    how: "Barra lateral → «Viajes».",
    caveat: "Miniaturas: degradados SVG del arnés en lugar de las fotos de O2. Una foto y un vídeo quedan sin miniatura a propósito (O2 aún procesándolos).",
    parts: { final: "final de la lista: archivo en partes («trozos»), «incompleto», vídeos" },
    widths: [900, 1440],
    dark: true,
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.shot();
      await h.axe();
      if (h.base) {
        await h.page.evaluate(() => {
          const wrap = document.querySelector("#table-wrap");
          wrap.scrollTop = wrap.scrollHeight;
        });
        await h.settle();
        await h.shot("final");
      }
    },
  },
  {
    name: "orden-anadido",
    title: "«Viajes» ordenada por «Añadido» (más recientes primero)",
    how: "Barra lateral → «Viajes» → cabecera «Añadido».",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.page.click('.sort[data-sort="added"]');
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "seleccion",
    title: "Varias filas seleccionadas: la barra de estado con la selección y sus acciones (Descargar, Mover a…, papelera, ⋯)",
    how: "«Viajes» → clic en una fila, Mayús+clic tres más abajo, ⌘+clic en otra.",
    widths: [900],
    platforms: ["windows"],
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.row("Billetes tren Madrid-Lisboa.pdf").click();
      await h.row("Entradas museo.pdf").click({ modifiers: ["Shift"] });
      await h.row("IMG_2042.jpg").click({ modifiers: ["Meta"] });
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "menu-contextual",
    title: "Menú contextual de un archivo",
    how: "«Viajes» → clic derecho en una foto.",
    parts: { varios: "menú contextual con varios elementos seleccionados (carpeta incluida)" },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await contextMenu(h, "IMG_2042.jpg");
      await h.shot();
      await h.axe("#menu");
      await h.page.keyboard.press("Escape");
      await h.row("Lisboa 2024").click();
      await h.row("Atardecer Belém.mov").click({ modifiers: ["Shift"] });
      await contextMenu(h, "Atardecer Belém.mov");
      await h.shot("varios");
    },
  },
  {
    name: "menu-subir",
    title: "Menú «＋ Subir ▾»",
    how: "Raíz → botón «＋ Subir ▾».",
    async run(h) {
      await h.ready();
      await h.page.click("#upload-btn");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot();
    },
  },
  {
    name: "busqueda",
    title: "Búsqueda en toda la cuenta: «factura»",
    how: "Escribir «factura» en el buscador y pulsar Intro.",
    widths: [900, 1440],
    async run(h) {
      await h.ready();
      await search(h, "factura");
      await h.listed();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "busqueda-sin-resultados",
    title: "Búsqueda en toda la cuenta sin resultados",
    how: "Escribir «zzxq» en el buscador y pulsar Intro.",
    async run(h) {
      await h.ready();
      await search(h, "zzxq");
      await h.listed();
      await h.shot();
    },
  },
  {
    name: "filtro-carpeta",
    title: "Filtro dentro de la carpeta (sin Intro): «lista»",
    how: "«Viajes» → escribir «lista» en el buscador, sin pulsar Intro.",
    parts: { nada: "filtro sin coincidencias en la carpeta" },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.page.click("#search");
      await h.page.keyboard.type("lista", { delay: 20 });
      await h.settle();
      await h.shot();
      await h.page.keyboard.type("zz", { delay: 20 });
      await h.settle();
      await h.shot("nada");
    },
  },
  {
    name: "carpeta-vacia",
    title: "Carpeta vacía («Escaneos»)",
    how: "Raíz → doble clic en «Escaneos» (no está fijada en la barra lateral).",
    parts: { "menu-fondo": "menú contextual del fondo (subir, nueva carpeta, recargar)" },
    async run(h) {
      await h.ready();
      await h.open("Escaneos");
      await h.shot();
      await h.axe();
      await h.page.click("#empty-state", { button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot("menu-fondo");
    },
  },
  {
    name: "camara-anos",
    title: "Cámara como lista: sus años (la alternativa a la cuadrícula, que es lo de serie)",
    how: "Barra lateral → «Cámara» → «Lista» en la barra (se recuerda).",
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      await asList(h);
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "camara-2025",
    title: "Cámara › 2025 como lista: 212 fotos y vídeos con miniatura",
    how: "Barra lateral → «Cámara» → «Lista» → fila «2025».",
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      await asList(h);
      await h.row("2025").click();
      await h.listed();
      await h.shot();
    },
  },
  {
    name: "vista-previa-foto",
    title: "Vista previa (Quick Look) de una foto",
    how: "«Viajes» → seleccionar «IMG_2045.jpg» → Espacio.",
    caveat: "La «foto» es un degradado SVG del arnés.",
    async run(h) {
      await viewer(h, "IMG_2045.jpg");
      await h.shot();
      await h.axe("#viewer");
      // En macOS el nombre empieza después de los botones de la ventana. Los de
      // verdad son más anchos que los que dibuja el arnés: desde macOS 26 miden 14 pt
      // y van cada 23 desde `trafficLightPosition` (x 20), así que acaban a 80.
      if (h.variant.platform === "mac") {
        const left = await h.page.evaluate(() => document.querySelector("#viewer-title").getBoundingClientRect().left);
        if (left < 86) throw new Error(`El nombre de la foto empieza a ${left} px, junto a los botones de la ventana o debajo (acaban a 80)`);
      }
      // La lista se vuelve a dibujar con el visor abierto (p. ej., acaba una subida a
      // esta carpeta): Esc lo cierra y el foco vuelve a la lista, no a Cerrar, oculto.
      await h.page.evaluate(() => document.querySelector("#refresh-btn").click());
      await h.settle(100);
      await h.page.keyboard.press("Escape");
      const focused = await h.page.evaluate(() => document.activeElement?.id || document.activeElement?.tagName);
      if (focused !== "table-wrap") throw new Error(`Tras Esc, el foco está en «${focused}», no en la lista`);
    },
  },
  {
    name: "vista-previa-pdf",
    title: "Vista previa de un PDF: su primera página, mientras llega el PDF entero",
    how: "«Viajes» → seleccionar «Itinerario.pdf» → Espacio.",
    caveat:
      "La primera página es un dibujo SVG del arnés; el PDF entero, una hoja de relleno (el lector de PDF del sistema no se " +
      "captura): ver `visor-pdf-entero`. Esta captura es la primera página con «Cargando el PDF entero…», antes de que llegue.",
    config: { pdfDelay: 60_000 },
    async run(h) {
      await viewer(h, "Itinerario.pdf");
      await h.shot();
    },
  },
  {
    name: "vista-previa-video",
    title: "Vista previa de un vídeo: su fotograma, con ▶ para verlo aquí",
    how: "«Viajes» → seleccionar «Tranvía 28.mp4» → Espacio.",
    async run(h) {
      await viewer(h, "Tranvía 28.mp4");
      await h.shot();
    },
  },
  {
    name: "momentos",
    title: "Fotos › Momentos: 20 tarjetas con portada",
    how: "Barra lateral → «Momentos».",
    caveat: "Portadas: degradados SVG del arnés (en la app son URL firmadas de O2).",
    async run(h) {
      await h.ready();
      await h.sidebar("Momentos", "photos");
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "lugares-mapa",
    title: "Fotos › Lugares en el mapa (15 lugares)",
    how: "Barra lateral → «Lugares» (el mapa es la vista por defecto).",
    caveat:
      "Teselas de relleno del arnés (cuadrícula), para que la captura no dependa de la red ni de los cambios de OpenStreetMap; " +
      "con `--osm-tiles` salen las de tile.openstreetmap.org (si no cargan, el mapa sale gris y se anota aquí).",
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await h.ready();
      await h.sidebar("Lugares", "photos");
      const loaded = await h.page
        .waitForFunction(() => document.querySelectorAll(".leaflet-tile-loaded").length >= 4, null, { timeout: 15000 })
        .then(() => true)
        .catch(() => false);
      if (!loaded) h.note("Las teselas de OpenStreetMap no cargaron: mapa gris.");
      await h.settle(800);
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "lugares-lista",
    title: "Fotos › Lugares como lista",
    how: "Barra lateral → «Lugares» → «Lista».",
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await h.ready();
      await h.sidebar("Lugares", "photos");
      await h.page.click('#view-toggle button[data-view="list"]');
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "personas",
    title: "Fotos › Personas (6): caras redondas, recortadas de la portada grande donde O2 dice que está la cara",
    how: "Barra lateral → «Personas».",
    caveat:
      "Nombres «Persona 1…6» y retratos abstractos del arnés (sin rasgos), cada uno en otro sitio de una escena de 1440×1080; " +
      "la app recorta la cara con el `face` que da `labels --json` (CLI 2.1).",
    dark: true,
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "momento-abierto",
    title: "Un momento abierto («Lisboa», 96 fotos y vídeos): la misma cuadrícula que Cámara, con su mes y «Ver como pase»",
    how: "Barra lateral → «Momentos» → tarjeta «Lisboa».",
    async run(h) {
      await h.ready();
      await h.sidebar("Momentos", "photos");
      await h.page.locator("#cards .card", { hasText: "Lisboa" }).first().click();
      await h.listed();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "pase-de-fotos",
    title: "Pase de fotos de un momento",
    how: "Momentos → «Lisboa» → «▶ Ver como pase».",
    caveat: "Fotos SVG del arnés; la música del pase suena (sin altavoz en headless).",
    async run(h) {
      await h.ready();
      await h.sidebar("Momentos", "photos");
      await h.page.locator("#cards .card", { hasText: "Lisboa" }).first().click();
      await h.listed();
      await h.page.click("#slideshow-btn");
      await h.page.waitForSelector("#slideshow:not(.hidden) .slide.shown", { timeout: 10000 });
      await h.wait(1500);
      await h.shot();
      await h.axe("#slideshow");
    },
  },
  {
    name: "musica-canciones",
    title: "Biblioteca › Música: canciones (34) por sus etiquetas: # · Título · Artista · Álbum · Duración",
    how: "Barra lateral → «Música» (Biblioteca).",
    dark: true,
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "musica-albumes",
    title: "Biblioteca › Música: álbumes como portadas (las de O2 o una hecha con su nombre)",
    how: "Música → «Álbumes».",
    caveat: "«Mareas» y «Norte» traen portada (dibujos del arnés); los demás, la que hace la app.",
    dark: true,
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click('#music-toggle button[data-view="albums"]');
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "musica-carpetas",
    title: "Biblioteca › Música: carpetas",
    how: "Música → «Carpetas».",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click('#music-toggle button[data-view="folders"]');
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "musica-album",
    title: "Un álbum abierto («Mareas · Los Ejemplos»): su portada y duración, las canciones por número de pista",
    how: "Música → «Álbumes» → «Mareas».",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click('#music-toggle button[data-view="albums"]');
      await h.settle();
      await h.page.locator(".album-cell", { hasText: "Mareas" }).first().click();
      await h.listed();
      await h.shot();
    },
  },
  {
    name: "reproductor",
    title: "Reproductor de música sonando: a lo ancho de la ventana, con la portada; la canción, marcada en la lista",
    dark: true,
    widths: [900],
    how: "Música → «▶ Reproducir»; el arnés adelanta la canción a 1:04.",
    caveat:
      "El audio es un WAV de silencio de 3:50 servido por el arnés; su duración sustituye a la de la canción. " +
      "Sigue «sonando» a velocidad 0 para que la posición no avance entre ejecuciones.",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click("#play-music-btn");
      await h.page.waitForSelector("#player:not(.hidden)");
      await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused && document.querySelector("#player-audio").readyState >= 1, null, { timeout: 10000 });
      await h.page.evaluate(
        () =>
          new Promise((resolve) => {
            const audio = document.querySelector("#player-audio");
            // Sin pausarla (el botón sigue en «Pausa», como sonando), pero quieta en 1:04.
            audio.playbackRate = 0;
            audio.addEventListener("seeked", resolve, { once: true });
            audio.currentTime = 64;
          }),
      );
      await h.settle(600);
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "documentos",
    title: "Biblioteca › Documentos, con «Ubicación» (la carpeta de cada uno)",
    how: "Barra lateral → «Documentos».",
    async run(h) {
      await h.ready();
      await h.sidebar("Documentos", "library");
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "transferencias",
    title:
      "Actividad: necesita tu atención (conflicto, rechazado, fallido, esperando al disco), en curso (velocidad y tiempo), en cola y terminadas",
    how: "Arranque con esa cola (queue_view) y eventos transfer-progress del arnés → botón de Actividad de la barra superior.",
    caveat:
      "Velocidad y tiempo restante salen de eventos emitidos por el arnés cada 300 ms, con `performance.now()` fijado en cada paso " +
      "(siempre la misma velocidad). Se cierra antes el aviso «Retomando la cola…» del arranque. A 1280 y 1440 el panel se acopla " +
      "junto a la lista; a 900 se superpone a ella.",
    parts: {
      final: "«Terminadas» abierta y el panel bajado hasta el final",
      todas: "«Ver todo»: toda la cola",
      detalles: "«Detalles» de la descarga fallida: el mensaje entero y el dato técnico",
      cerrado: "el panel cerrado: el botón de la barra con la cuenta y el punto rojo, y el pie de la barra lateral",
    },
    widths: [900, 1440],
    dark: true,
    config: { queue: MIXED_QUEUE },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await h.page.evaluate(
        ([up, down]) =>
          Promise.all([
            window.__harness.progress(up, { to: up.bytes_done + 21 * 1024 ** 2, steps: 6, every: 300 }),
            window.__harness.progress(down, { to: down.bytes_done + 42 * 1024 ** 2, steps: 6, every: 300 }),
          ]),
        [UP_PROGRESS, DOWN_PROGRESS],
      );
      await openActivity(h);
      await h.shot();
      await h.axe("#activity");
      if (h.base) {
        await h.page.click("#activity [aria-controls='activity-list-done']");
        await h.page.evaluate(() => {
          const body = document.querySelector("#activity-body");
          body.scrollTop = body.scrollHeight;
        });
        await h.wait(200);
        await h.shot("final");
        await h.page.click("#activity [aria-controls='activity-list-done']");
        await activityButton(h, "Ver toda la cola");
        await h.page.evaluate(() => document.querySelector("#activity [data-section='queued']").scrollIntoView());
        await h.wait(200);
        await h.shot("todas");
        await h.page.click("#activity [aria-controls='activity-list-queued']");
        await activityButton(h, "Detalles de Manual lavadora.pdf");
        await h.shot("detalles");
        await h.page.click("#activity-close");
        await h.page.waitForSelector("#activity.hidden", { state: "attached" });
        await h.wait(200);
        await h.shot("cerrado");
      }
    },
  },
  {
    name: "transferencias-esperando-o2",
    title: "Actividad: subida enviada, «Confirmando con O2» (sin barra), y la siguiente en cola",
    how: "Cola con una subida en curso cuyo progreso dice «O2 no ha contestado al recibirlo…».",
    config: {
      queue: {
        paused: null,
        jobs: [
          upload("job-up-wait-o2", "/Users/usuario/Movies/IMG_4120.MOV", ROOT, "running", { size: Math.round(1.3 * GB) }),
          upload("job-up-next", "/Users/usuario/Movies/IMG_4121.MOV", ROOT, "queued", { size: Math.round(640 * MB) }),
        ],
      },
    },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      const total = Math.round(1.3 * GB);
      await h.emit("transfer-progress", {
        id: "job-up-wait-o2",
        kind: "upload",
        name: "IMG_4120.MOV",
        phase: "upload",
        current: 0,
        total: 1,
        bytes_done: total,
        bytes_total: total,
        message: "O2 no ha contestado al recibirlo; esperando a que aparezca (hasta 20 min)…",
      });
      await openActivity(h);
      await h.shot();
    },
  },
  {
    name: "transferencias-en-pausa",
    title: "Actividad: cola en pausa por el usuario, dicho una vez en la cabecera con «Reanudar»",
    how: "Arranque con la cola en pausa (paused: \"user\") → botón de Actividad.",
    config: { queue: PAUSED_QUEUE },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await openActivity(h);
      await h.shot();
    },
  },
  {
    name: "transferencias-vacio",
    title: "Actividad sin nada: «Todo al día»",
    how: "Botón de Actividad con la cola vacía.",
    async run(h) {
      await h.ready();
      await openActivity(h);
      await h.shot();
    },
  },
  {
    name: "aviso-info",
    title: "Aviso informativo: «Aquí no se puede subir…»",
    how: "Momentos → soltar un archivo sobre la ventana (evento tauri://drag-drop del arnés).",
    async run(h) {
      await h.ready();
      await h.sidebar("Momentos", "photos");
      await h.emit("tauri://drag-drop", { paths: ["/Users/usuario/Pictures/IMG_9001.jpg"], position: { x: 640, y: 400 } });
      await waitToast(h, "info");
      await h.shot();
      await h.axe("#toast-container");
    },
  },
  {
    name: "aviso-actualizacion",
    title: "Aviso con botón: hay una versión nueva de la app",
    how: "Arranque con el updater devolviendo la 0.5.7.",
    config: { appUpdate: "0.5.7" },
    async run(h) {
      await h.ready();
      await h.page.waitForSelector(".toast.actionable");
      await h.wait(450);
      await h.shot();
      await h.axe("#toast-container");
    },
  },
  {
    name: "aviso-error",
    title: "Aviso de error: búsqueda de una sola letra",
    how: "Escribir «a» en el buscador y pulsar Intro.",
    async run(h) {
      await h.ready();
      await search(h, "a");
      await waitToast(h, "error");
      await h.shot();
    },
  },
  {
    name: "aviso-exito",
    title: "Aviso de éxito: carpeta creada",
    how: "Raíz → Subir › Nueva carpeta… → «Presupuestos 2026» → Intro.",
    async run(h) {
      await h.ready();
      await newFolder(h);
      await h.page.keyboard.type("Presupuestos 2026", { delay: 15 });
      await h.page.keyboard.press("Enter");
      await waitToast(h, "success");
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "sesion-caducada",
    title: "Sesión caducada: aviso de error y diálogo de login",
    how: "Arranque con sesión, pero Inicio y el listado fallan con «La sesión de O2 ha caducado…»; la sesión ya no está.",
    config: { session: ["in", "out"], fail: { list_dir: SESSION_EXPIRED, home_overview: SESSION_EXPIRED } },
    async run(h) {
      await h.page.waitForSelector("#login-modal:not(.hidden)", { timeout: 15000 });
      await waitToast(h, "error");
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "modal-nueva-carpeta",
    title: "Diálogo «Nueva carpeta»",
    how: "Raíz → Subir › Nueva carpeta… → escribir un nombre.",
    async run(h) {
      await h.ready();
      await newFolder(h);
      await h.page.keyboard.type("Presupuestos 2026", { delay: 15 });
      await h.wait(200);
      await h.shot();
      await h.axe("#folder-modal");
    },
  },
  {
    name: "modal-renombrar",
    title: "Diálogo «Renombrar archivo»",
    how: "«Viajes» → clic derecho en «Notas del viaje.docx» → «Renombrar…».",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await contextMenu(h, "Notas del viaje.docx");
      await menuItem(h, "Renombrar…");
      await h.page.waitForSelector("#rename-modal:not(.hidden)");
      await h.wait(200);
      await h.shot();
      await h.axe("#rename-modal");
    },
  },
  {
    name: "modal-mover",
    title: "Diálogo «Mover a…» con el árbol de carpetas, abierto en la carpeta en la que se está («Viajes»: «Mover» apagado, ya están ahí)",
    how: "«Viajes» → seleccionar 4 fotos → clic derecho → «Mover a…».",
    parts: { casa: "tras subir a la raíz y entrar en «Casa» dentro del diálogo (ruta y subcarpeta)" },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.row("IMG_2041.jpg").click();
      await h.row("IMG_2044.jpg").click({ modifiers: ["Shift"] });
      await contextMenu(h, "IMG_2044.jpg");
      await menuItem(h, "Mover a…");
      await h.page.waitForSelector("#move-list .move-item");
      await h.settle(200);
      await h.shot();
      await h.axe("#move-modal");
      const at = await h.page.locator("#move-path .crumb.current").innerText();
      if (at !== "Viajes") throw new Error(`«Mover a…» debía abrirse en «Viajes»: ${at}`);
      if (!(await h.page.locator("#move-ok").isDisabled())) throw new Error("«Mover» a la carpeta en la que ya están no debía poder pulsarse");
      await moveToRoot(h);
      await h.page.locator("#move-list .move-item", { hasText: "Casa" }).click();
      await h.page.waitForFunction(() => document.querySelector("#move-ok").textContent.includes("Casa"));
      await h.settle(200);
      await h.shot("casa");
    },
  },
  {
    name: "modal-compartir",
    title: "Diálogo «Enlace para compartir» de una carpeta",
    how: "«Viajes» → clic derecho en «Lisboa 2024» → «Compartir enlace…».",
    caveat: "El enlace es inventado.",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await contextMenu(h, "Lisboa 2024");
      await menuItem(h, "Compartir enlace…");
      await h.page.waitForSelector("#share-modal:not(.hidden)");
      await h.settle(200);
      await h.shot();
      await h.axe("#share-modal");
    },
  },
  {
    name: "enlaces",
    title:
      "Vista «Enlaces compartidos» (4 carpetas y 3 enlaces a archivos: varias fotos con miniatura, un PDF y un vídeo en partes): " +
      "Nombre · Ruta · Usos · Creado",
    how: "Barra lateral → «Enlaces compartidos».",
    caveat:
      "Los enlaces son inventados; la miniatura es un degradado SVG del arnés. O2 no dice ni la ruta ni los usos de un enlace a archivos, " +
      "ni cuándo se creó el de una carpeta. Antes era un diálogo (43-modal-enlaces).",
    parts: { seleccion: "una fila seleccionada: «Copiar enlace» y «Dejar de compartir» en la barra de selección" },
    async run(h) {
      await h.ready();
      await h.sidebar("Enlaces compartidos", "more");
      await h.page.waitForSelector("#file-list .share-row");
      await h.page.waitForSelector("#file-list .share-row .row-icon.has-thumb");
      await h.settle(200);
      await h.shot();
      await h.axe();
      await h.row("Reforma cocina").click();
      await h.wait(150);
      await h.shot("seleccion");
    },
  },
  {
    name: "enlaces-vacio",
    title: "Vista «Enlaces compartidos» sin enlaces",
    how: "Barra lateral → «Enlaces compartidos» (list_shares → []).",
    config: { emptyShares: true },
    async run(h) {
      await h.ready();
      await h.sidebar("Enlaces compartidos", "more");
      await h.settle(300);
      await h.shot();
    },
  },
  {
    name: "papelera",
    title: "Vista «Papelera» con 15 elementos: Nombre · Tamaño · Borrado · Se borra (en ámbar, lo que O2 borra en 3 días o menos)",
    how: "Barra lateral → «Papelera».",
    caveat: "Antes era un diálogo (45-modal-papelera). «Se borra» cuenta desde el reloj fijo del arnés (7 dic 2026).",
    parts: { seleccion: "con dos elementos marcados: «Restaurar» y «Borrar para siempre» en la barra de selección" },
    async run(h) {
      await h.ready();
      await h.sidebar("Papelera", "more");
      await h.page.waitForSelector("#file-list .trash-row");
      await h.settle(200);
      await h.shot();
      await h.axe();
      const boxes = h.page.locator("#file-list input[type=checkbox]");
      await boxes.nth(1).check();
      await boxes.nth(3).check();
      await h.wait(150);
      await h.shot("seleccion");
    },
  },
  {
    name: "papelera-vacia",
    title: "Vista «Papelera» vacía",
    how: "Barra lateral → «Papelera» (trash_list sin elementos).",
    config: { emptyTrash: true },
    async run(h) {
      await h.ready();
      await h.sidebar("Papelera", "more");
      await h.settle(300);
      await h.shot();
    },
  },
  {
    name: "modal-conflicto-subida",
    title: "Diálogo «Otra versión en O2» (conflicto de subida)",
    how: "Arranque con una subida terminada que dejó 2 archivos con otro tamaño en O2 y nada más en cola hacia esa carpeta.",
    dark: true,
    config: {
      queue: {
        paused: null,
        jobs: [MIXED_QUEUE.jobs.find((job) => job.id === "job-up-conflict")],
      },
    },
    async run(h) {
      await h.page.waitForSelector("#upload-conflict-modal:not(.hidden)", { timeout: 15000 });
      await h.ready();
      await h.shot();
      await h.axe("#upload-conflict-modal");
    },
  },
  {
    name: "modal-conflicto-subida-mezcla",
    title: "Diálogo «Otra versión en O2» con archivos que no se pueden conservar",
    how: "Como el anterior, con dos archivos enteros, uno en partes y un .zip de carpeta; después, marcando uno de cada.",
    dark: true,
    config: {
      queue: {
        paused: null,
        jobs: [
          upload("job-up-mixed", "/Users/usuario/Pictures/Lisboa", VIAJES, "done", {
            size: Math.round(96 * MB),
            message: "4 tienen otra versión en O2: elige qué hacer",
            conflicts: [
              conflict("IMG_2047.jpg", 5_412_220, 4_980_112, 13),
              conflict("notas del viaje.txt", 4_100, 3_900, 14),
              { ...conflict("Ruta en bici 4K.mp4", Math.round(9.6 * GB), Math.round(9.1 * GB), 15), cloud: { size: Math.round(9.1 * GB), modified: "2024-06-15T16:02:00Z", ids: [31, 32, 33] } },
              { ...conflict("Lisboa.zip", Math.round(96 * MB), Math.round(90 * MB), 16), local: "/Users/usuario/Pictures/Lisboa", zip: true },
            ],
          }),
        ],
      },
    },
    async run(h) {
      await h.page.waitForSelector("#upload-conflict-modal:not(.hidden)", { timeout: 15000 });
      await h.ready();
      await h.shot();
      const boxes = h.page.locator("#upload-conflict-list input");
      await boxes.nth(0).check();
      await boxes.nth(2).check();
      await h.wait(100);
      await h.shot("marcados");
      await h.axe("#upload-conflict-modal");
    },
  },
  {
    name: "arrastrar-soltar",
    title: "Arrastrando archivos sobre la ventana: «Suelta para subir…»",
    how: "Raíz → evento tauri://drag-enter del arnés.",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.emit("tauri://drag-enter", { paths: ["/Users/usuario/Pictures/IMG_9001.jpg"], position: { x: 640, y: 400 } });
      await h.wait(300);
      await h.shot();
    },
  },
  {
    name: "modal-conflicto-biblioteca",
    title: "Diálogo «Ya está en O2» (duplicados en otras carpetas)",
    how: "Raíz → soltar 4 archivos (tauri://drag-drop); la comprobación de la biblioteca encuentra 2 ya subidos en /Viajes.",
    caveat: "Detrás queda abierta Actividad con «Comprobando duplicados», como en la app.",
    async run(h) {
      await h.ready();
      await h.emit("tauri://drag-drop", {
        paths: [
          "/Users/usuario/Pictures/Lisboa/IMG_2043.jpg",
          "/Users/usuario/Pictures/Lisboa/IMG_2090.jpg",
          "/Users/usuario/Pictures/Lisboa/IMG_2045.jpg",
          "/Users/usuario/Pictures/Lisboa/IMG_2091.jpg",
        ],
        position: { x: 640, y: 400 },
      });
      await h.page.waitForSelector("#library-conflict-modal:not(.hidden)", { timeout: 10000 });
      await h.settle(250);
      await h.shot();
      await h.axe("#library-conflict-modal");
    },
  },
  {
    name: "modal-ajustes",
    title: "Diálogo «Ajustes»",
    how: "Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes.",
    caveat: "macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI.",
    parts: {
      1: "arriba: «Subidas y vista» y «Velocidad de las transferencias»",
      2: "«Cúmulo» y «CLI de O2 Cloud»",
      3: "«Biblioteca de subidas» y «Sesión»",
      4: "final: «Sesión» y «Atajos de teclado»",
      5: "quinta pantalla",
      6: "sexta pantalla",
    },
    dark: true,
    async run(h) {
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.settle(200);
      await h.shot("1");
      await h.axe("#settings-modal");
      for (let part = 2; part <= 6; part++) {
        const moved = await h.page.evaluate(() => {
          const card = document.querySelector("#settings-modal .modal-card");
          const before = card.scrollTop;
          card.scrollTop = before + card.clientHeight * 0.85;
          return card.scrollTop > before;
        });
        if (!moved) break;
        await h.wait(200);
        await h.shot(String(part));
      }
    },
  },
  {
    name: "modal-fotos",
    title: "Diálogo «Subir desde Fotos»",
    how: "Raíz → «＋ Subir ▾» → «Desde Fotos…».",
    caveat: "Miniaturas PNG generadas por el arnés; «Ya en O2» / «Ya aquí» según library_match_photos simulado.",
    parts: { "": "con el filtro por defecto («Vídeos»)", todo: "«Fotos y vídeos» con «Seleccionar pendientes»" },
    async run(h) {
      await h.ready();
      await h.page.click("#upload-btn");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await menuItem(h, "Desde Fotos…");
      await h.page.waitForSelector("#photos-list .photos-row");
      await h.settle(300);
      await h.shot();
      await h.axe("#photos-modal");
      await h.page.selectOption("#photos-media", "all");
      await h.page.waitForSelector("#photos-list .photos-row");
      await h.settle(200);
      await h.page.click("#photos-select-pending");
      await h.settle(300);
      await h.shot("todo");
    },
  },
  {
    name: "modal-fotos-permiso",
    title: "Diálogo «Subir desde Fotos» pidiendo permiso",
    how: "Raíz → «＋ Subir ▾» → «Desde Fotos…» sin permiso todavía (not_determined).",
    config: { photosStatus: "not_determined" },
    async run(h) {
      await h.ready();
      await h.page.click("#upload-btn");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await menuItem(h, "Desde Fotos…");
      await h.page.waitForSelector("#photos-permission:not(.hidden)");
      await h.settle(200);
      await h.shot();
      await h.axe("#photos-modal");
    },
  },
  {
    name: "modal-login",
    title: "Diálogo de login abierto desde Ajustes",
    how: "Sin sesión, «Ahora no» → ⚙ → «Iniciar sesión» (sección Sesión).",
    caveat: "Ajustes ofrece «Iniciar sesión» solo sin sesión (con sesión, «Cerrar sesión»).",
    parts: { abriendo: "tras pulsar «Iniciar sesión»: esperando la ventana de O2" },
    config: { session: "out", delays: { login: "never" } },
    async run(h) {
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      await h.ready();
      await h.page.click("#login-cancel");
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      const shown = await h.page.evaluate(() =>
        ["#settings-login", "#settings-logout"].map((id) => !document.querySelector(id).classList.contains("hidden")),
      );
      if (shown.join() !== "true,false") throw new Error(`Sin sesión, Ajustes ofrece (login, logout) = ${shown}`);
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.page.click("#settings-login");
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      await h.settle(200);
      await h.shot();
      await h.axe("#login-modal");
      await h.page.click("#login-btn");
      await h.wait(250);
      await h.shot("abriendo");
    },
  },
  {
    name: "cargando",
    title: "Cargando la cuenta (primer listado)",
    how: "Arranque con list_dir sin contestar → «O2 Cloud» en la barra lateral.",
    caveat: "El listado no acaba nunca a propósito. La app abre en Inicio (que tiene su escenario «inicio-cargando»): la raíz se abre a mano.",
    config: { delays: { list_dir: "never" } },
    async run(h) {
      await h.page.waitForFunction(() => window.__harness && (document.body.dataset.session ?? "checking") !== "checking", null, { timeout: 15000 });
      await h.page.locator('.sidebar .place[data-key="root"]').first().click();
      await h.page.waitForSelector("#loading-state:not(.hidden)", { timeout: 15000 });
      await h.settle(300);
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "lugares-mapa-encima",
    title: "Lugares en el mapa con «Ajustes» abierto: el diálogo tapa el mapa",
    how: "Barra lateral → «Lugares» (mapa) → ⚙; luego Esc y el botón de Actividad (cola en pausa).",
    caveat:
      "Vigila que el mapa (Leaflet, capas con z-index 400–1000) quede debajo de diálogos y paneles: " +
      "`.map-wrap` lo aísla con `isolation: isolate`. Si algún punto del mapa queda encima, el escenario falla tras la captura. " +
      "A 1280 Actividad se acopla junto al mapa (no se solapan); la parte «superpuesta» lo mira a 900, con el panel encima.",
    parts: {
      transferencias: "Actividad abierta junto al mapa",
      superpuesta: "a 900×700, Actividad superpuesta al mapa",
    },
    config: { queue: PAUSED_QUEUE },
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await h.sidebar("Lugares", "photos");
      await h.page.waitForFunction(() => document.querySelectorAll(".leaflet-tile-loaded").length >= 4, null, { timeout: 15000 });
      await h.settle(400);
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.settle(200);
      await h.shot();
      const overDialog = await mapAbove(h, "#settings-modal");
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#settings-modal.hidden", { state: "attached" });
      await openActivity(h);
      await h.shot("transferencias");
      // Superpuesta (por debajo de 1100 px), el panel tapa parte del mapa.
      await h.page.setViewportSize({ width: 900, height: 700 });
      await h.settle(400);
      await h.shot("superpuesta");
      const overPanel = await mapAbove(h, "#activity");
      const problems = [
        overDialog.length && `encima de «Ajustes»: ${overDialog.length} puntos (${overDialog.slice(0, 3).join(", ")}…)`,
        overPanel.length && `encima de Actividad: ${overPanel.length} puntos (${overPanel.slice(0, 3).join(", ")}…)`,
      ].filter(Boolean);
      if (problems.length) throw new Error(`el mapa se dibuja ${problems.join("; ")}`);
    },
  },
  {
    name: "barra-lateral-fijadas",
    title: "Barra lateral con cinco carpetas fijadas (una dentro de otra y una que ya no está) y una de ellas abierta",
    how: "Ajustes del arnés con 5 carpetas fijadas → barra lateral → «Lisboa 2024».",
    caveat:
      "«Proyecto antiguo» no existe en los datos: el listado de la raíz la marca como que no se encuentra. " +
      "Las capturas no ven el ratón encima: el botón de fijar de una fila se ve con la fila seleccionada.",
    parts: {
      menu: "menú contextual de una carpeta fijada (abrir, ordenar, quitar)",
      fila: "«Viajes» con «Roma 2023» seleccionada: su botón para fijarla, junto a «Mover a la papelera»",
    },
    widths: [1100],
    config: {
      settings: {
        pinned_folders: [
          { ...folderAt("/Viajes"), name: "Viajes" },
          { ...folderAt("/Viajes/Lisboa 2024"), name: "Lisboa 2024" },
          { ...folderAt("/Facturas 2025"), name: "Facturas 2025" },
          { ...folderAt("/Trabajo"), name: "Trabajo" },
          { id: 999_999, name: "Proyecto antiguo", path: "/Proyecto antiguo" },
        ],
      },
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Lisboa 2024", "files");
      await h.shot();
      await h.axe();
      if (h.base) {
        await h.page
          .locator("#nav-files .place", { has: h.page.locator(".place-label", { hasText: /^Trabajo$/ }) })
          .click({ button: "right" });
        await h.page.waitForSelector("#menu:not(.hidden)");
        await h.wait(150);
        await h.shot("menu");
        await h.page.keyboard.press("Escape");
        await h.sidebar("Viajes", "files");
        await h.row("Roma 2023").click();
        await h.wait(150);
        await h.shot("fila");
      }
    },
  },
  {
    name: "barra-lateral-sin-fijadas",
    title: "Barra lateral sin carpetas fijadas: la pista para fijarlas",
    how: "Ajustes sin carpetas fijadas → raíz; clic derecho en «Viajes» → «Añadir a la barra lateral».",
    parts: {
      menu: "menú contextual de una carpeta con «Añadir a la barra lateral»",
      fijada: "tras «Añadir a la barra lateral»: «Viajes» en Archivos",
    },
    config: { settings: { pinned_folders: [] } },
    async run(h) {
      await h.ready();
      await h.shot();
      await h.axe(".sidebar");
      await contextMenu(h, "Viajes");
      await h.shot("menu");
      await menuItem(h, "Añadir a la barra lateral");
      await h.settle(200);
      await h.shot("fijada");
    },
  },
  {
    name: "busqueda-ambito",
    title: "Buscador con su ámbito: «Buscar en Papelera» y, al escribir, «Buscar «img» en todo O2 Cloud ↵»",
    how: "Barra lateral → «Papelera» → escribir «img» en el buscador, sin pulsar Intro.",
    parts: { "una-letra": "con una sola letra en «Viajes»: la pista de 2 letras en lugar de la opción" },
    async run(h) {
      await h.ready();
      await h.sidebar("Papelera", "more");
      await h.page.click("#search");
      await h.page.keyboard.type("img", { delay: 20 });
      await h.settle();
      await h.shot();
      await h.axe();
      await h.sidebar("Viajes", "files");
      await h.page.click("#search");
      await h.page.keyboard.type("f", { delay: 20 });
      await h.settle();
      await h.shot("una-letra");
    },
  },
  {
    name: "transferencias-sesion-caducada",
    title: "Actividad: la sesión caduca con la cola a medias; un solo mensaje, en la cabecera, con «Iniciar sesión…»",
    how:
      "Cola con una subida en curso → el backend la pausa por la sesión (queue-changed con paused: \"session\", " +
      "la subida otra vez en cola con «Esperando a que inicies sesión en O2»).",
    caveat:
      "El diálogo de login no se abre solo (critica.md E2): lo abre «Iniciar sesión…». El escenario falla si sale. " +
      "La sesión del arnés sigue «Conectado»: la app no la vuelve a mirar por esto.",
    parts: { cerrado: "el panel cerrado: la llave y el punto ámbar en el botón, y el pie de la barra lateral" },
    config: { queue: SESSION_QUEUE.running },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await openActivity(h);
      await h.page.evaluate((queue) => window.__harness.setQueue(queue), SESSION_QUEUE.paused);
      await h.settle(300);
      await h.shot();
      await h.axe("#activity");
      if (await h.page.locator("#login-modal:not(.hidden)").count()) {
        throw new Error("el diálogo de login se ha abierto solo al pausarse la cola por la sesión");
      }
      if (h.base) {
        await h.page.click("#activity-close");
        await h.page.waitForSelector("#activity.hidden", { state: "attached" });
        await h.wait(200);
        await h.shot("cerrado");
      }
    },
  },
  {
    name: "ventana-estrecha",
    title: "La ventana por defecto al 200 % (550×360): la barra lateral es un cajón que se abre desde la barra de herramientas",
    how: "Ventana de 1100×720 con ⌘+ hasta 200 % (o una ventana estrecha) → «Viajes», con una foto elegida; el botón de la barra lateral abre el cajón.",
    caveat:
      "En macOS los semáforos no crecen con el zoom: la app les guarda menos sitio cuanto más zoom (main.ts, applyPlatformChrome); " +
      "aquí, sin zoom de verdad, el sitio de 100 %.",
    size: { width: 550, height: 360 },
    dark: true,
    platforms: ["linux"],
    parts: { cajon: "el cajón abierto con el teclado: el foco en el lugar actual y el resto de la ventana inerte" },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.row("IMG_2042.jpg").click();
      await h.settle();
      await h.shot();
      await h.axe();
      await h.page.focus("#sidebar-toggle");
      await h.page.keyboard.press("Enter");
      await h.page.waitForSelector("html.drawer-open");
      await h.wait(200);
      await h.shot("cajon");
      await h.axe("#sidebar", "cajon");
    },
  },
  {
    name: "menu-fila-teclado",
    title: "El menú de una fila desde el teclado (Mayús+F10), con el foco en su primera orden",
    how: "«Viajes» → ↓ con el foco en la lista hasta «IMG_2042.jpg» → Mayús+F10 (o la tecla de menú).",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.page.focus("#table-wrap");
      for (let i = 0; i < 30; i++) {
        await h.page.keyboard.press("ArrowDown");
        const name = await h.page.evaluate(() => document.activeElement?.querySelector?.(".name-text")?.textContent);
        if (name === "IMG_2042.jpg") break;
      }
      await h.page.keyboard.press("Shift+F10");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot();
      await h.axe("#menu", "menu");
    },
  },
  {
    name: "seleccion-mas",
    title: "La barra de estado con una selección y su ⋯: Renombrar, Compartir enlace y Copiar a",
    how: "«Viajes» → clic en un documento → ⋯ en la barra de estado.",
    widths: [900],
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.row("Notas del viaje.docx").scrollIntoViewIfNeeded();
      await h.row("Notas del viaje.docx").click();
      await h.page.click("#selection-more");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot();
      await h.axe("#menu", "menu");
    },
  },
  {
    name: "camara-teclado",
    title: "Cámara por años con el teclado: ↓ lleva el foco y el cursor a un año; Intro lo abre",
    how: "Cámara → «Lista» → ↓ ↓ (el foco en el segundo año) → Intro.",
    parts: { abierto: "tras Intro: el año abierto" },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      await asList(h);
      await h.page.focus("#table-wrap");
      await h.page.keyboard.press("ArrowDown");
      await h.page.keyboard.press("ArrowDown");
      await h.wait(150);
      await h.shot();
      await h.page.keyboard.press("Enter");
      await h.listed();
      await h.shot("abierto");
    },
  },
  {
    name: "actividad-acoplada",
    title: "Actividad acoplada junto a «Viajes»: la barra estrecha su buscador y deja «Subir» en icono, pero Recargar sigue",
    how: "«Viajes» → el botón de Actividad (o ⌥⌘L). Desde 1100 px Actividad va acoplada, no encima.",
    widths: [1100],
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await openActivity(h);
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "ventana-160",
    title: "La ventana por defecto con ⌘+ al 160 %: cajón, la lista sin «Añadido» y Recargar en la barra",
    how: "Ventana de 1100×720 con ⌘+ tres veces (160 %: la vista mide 688×450) → «Viajes».",
    caveat:
      "Aquí a 1×: en la app, el mismo ancho en px de CSS con más píxeles. Los semáforos, con el sitio de 100 % " +
      "(en la app, menos: ver «ventana-estrecha»).",
    size: { width: 688, height: 450 },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "mover-por-partes",
    title:
      "«Mover a…» con una carpeta de más de 1.000 elementos: aviso «Moviendo por partes» y el trabajo en curso en Actividad, " +
      "con «340 de 1.160» y su barra",
    how:
      "«Viajes» → clic derecho en «Roma 2023» → «Mover a…» → «Casa» → «Mover a «Casa»»; el backend no puede moverla entera " +
      "(FOL-1036) y la deja a un trabajo de la cola.",
    caveat:
      "El mock da a «Roma 2023» 1.160 elementos (`moveItems`) y contesta `move_entries` con el trabajo, como el backend; el " +
      "progreso lo emite el arnés (nada se mueve).",
    parts: {
      atencion:
        "el mismo trabajo terminado con dos nombres que ya estaban en el destino: «Necesita tu atención», el mensaje entero y «Reintentar»",
    },
    config: { moveItems: { "/Viajes/Roma 2023": 1160 } },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await contextMenu(h, "Roma 2023");
      await menuItem(h, "Mover a…");
      await moveToRoot(h);
      await h.page.locator("#move-list .move-item", { hasText: "Casa" }).click();
      await h.page.waitForFunction(() => document.querySelector("#move-ok").textContent.includes("Casa"));
      await h.page.click("#move-ok");
      await waitToast(h, "info");
      const job = "job-move-" + folderAt("/Viajes/Roma 2023").id;
      await h.emit("transfer-progress", {
        id: job,
        kind: "move",
        name: "Roma 2023",
        phase: "move",
        current: 340,
        total: 1160,
        bytes_done: 0,
        bytes_total: 0,
        message: "Moviendo «Roma 2023» a «Casa» · 340 de 1.160",
      });
      await h.settle(200);
      await h.shot();
      await h.axe("#activity");
      const row = h.page.locator("#activity li", { hasText: "Moviendo «Roma 2023» a «Casa»" });
      if (!(await row.filter({ hasText: "340 de 1.160" }).count()) || !(await row.locator("[role=progressbar]").count())) {
        throw new Error("Actividad no enseña el movimiento por partes en curso, con «340 de 1.160» y su barra");
      }
      if (h.base) {
        await closeToasts(h);
        const view = await h.page.evaluate(() => window.__TAURI_INTERNALS__.invoke("queue_view"));
        const failed = view.jobs.map((each) =>
          each.id === job
            ? {
                ...each,
                state: "failed",
                message:
                  "2 elementos no se han movido: en «/Casa/Roma 2023» ya hay otros con su nombre. Siguen en «Roma 2023»: " +
                  "cámbiales el nombre y pulsa «Reintentar». (Roma 2023/IMG_3060.jpg, Roma 2023/IMG_3071.jpg)\n" +
                  "Lo demás ya está en «/Casa/Roma 2023».",
              }
            : each,
        );
        await h.page.evaluate((queue) => window.__harness.setQueue(queue), { ...view, jobs: failed });
        await h.settle(300);
        await h.shot("atencion");
        await h.axe("#activity", "atencion");
      }
    },
  },
  {
    name: "camara-cuadricula",
    title:
      "Fotos › Cámara como cuadrícula (lo de serie): por meses con la cabecera fija, el raíl de años, los vídeos con su duración, " +
      "lo que se está subiendo desde Fotos y el tamaño en la barra de estado",
    how: "Barra lateral → «Cámara». Tres fotos de Fotos van camino de O2 Cloud (una al 60 %).",
    caveat:
      "Fotos: degradados del arnés; las de «Subiendo a O2 Cloud», las miniaturas de Fotos del arnés. Las duraciones salen de " +
      "`media videos` (una vez por sesión).",
    widths: [1100, 1440],
    dark: true,
    config: { queue: CAMERA_UPLOADS },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      const asset = FIXTURE.photos.assets[1];
      await h.emit("transfer-progress", {
        id: "job-photo-1",
        kind: "upload",
        name: asset.name,
        phase: "upload",
        current: 0,
        total: 0,
        bytes_done: Math.round(asset.size * 0.6),
        bytes_total: asset.size,
        message: "",
      });
      // «Retomando la cola…» (the queue carries on by itself at start): seen, closed.
      await closeToasts(h);
      await h.settle();
      await h.shot();
      await h.axe();
      if (!(await h.page.locator(".photo-cell.is-uploading").count())) throw new Error("Cámara no enseña lo que se está subiendo");
      if (!(await h.page.locator(".photo-cell__badge", { hasText: ":" }).count())) throw new Error("Los vídeos no dicen cuánto duran");
    },
  },
  {
    name: "camara-tamano",
    title: "Cámara con las fotos más grandes y más pequeñas: el deslizador de la barra de estado (se recuerda)",
    how: "Cámara → el deslizador de la barra de estado a la derecha (más grandes) o a la izquierda (más pequeñas).",
    parts: { pequenas: "el deslizador al mínimo: 72 px" },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      const slider = h.page.locator("#grid-size-input");
      await slider.focus();
      for (let i = 0; i < 22; i++) await h.page.keyboard.press("ArrowRight");
      await h.settle();
      await h.shot();
      await h.page.keyboard.press("Home");
      await h.settle();
      await h.shot("pequenas");
      const saved = await h.page.evaluate(() => localStorage.getItem("o2cloud.gridSize"));
      if (saved !== "72") throw new Error(`El tamaño no se recuerda (${saved})`);
    },
  },
  {
    name: "camara-seleccion",
    title: "Varias fotos elegidas en la cuadrícula (clic, ⇧-clic, ⌘-clic): ✓ y anillo, y sus acciones en la barra de estado",
    how: "Cámara → clic en una foto → ⇧-clic tres más allá → ⌘-clic en otra; después, clic derecho en una elegida.",
    parts: { menu: "el menú de lo elegido (clic derecho)" },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      const cells = h.page.locator(".photo-grid__cell.photo-cell");
      await cells.nth(1).click();
      await cells.nth(4).click({ modifiers: ["Shift"] });
      await cells.nth(9).click({ modifiers: ["Meta"] });
      await h.settle();
      await h.shot();
      await h.axe("#content");
      const text = await h.page.locator("#status-text").textContent();
      if (!/5 seleccionados de 557/.test(text ?? "")) throw new Error(`La barra de estado dice «${text}»`);
      await cells.nth(4).click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot("menu");
    },
  },
  {
    name: "camara-teclado-cuadricula",
    title: "La cuadrícula con el teclado: ← → ↑ ↓ en dos dimensiones (de un mes a otro), ⇧ amplía, Espacio abre la vista previa",
    how: "Cámara → Tab hasta la cuadrícula (una parada) → → → ↓ → ⇧→ ⇧→; después, Espacio; Esc; Mayús+F10.",
    parts: {
      "vista-previa": "Espacio sobre la foto del cursor: la vista previa",
      menu: "Mayús+F10: el menú de la foto, con el foco en su primera orden",
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      await h.page.focus("#table-wrap");
      for (const key of ["ArrowRight", "ArrowRight", "ArrowDown", "Shift+ArrowRight", "Shift+ArrowRight"]) {
        await h.page.keyboard.press(key);
      }
      await h.settle();
      await h.shot();
      const focused = await h.page.evaluate(() => document.activeElement?.getAttribute("role"));
      if (focused !== "gridcell") throw new Error(`El foco no está en una celda (${focused})`);
      await h.page.keyboard.press("ArrowLeft");
      await h.page.keyboard.press(" ");
      await h.page.waitForSelector("#viewer:not(.hidden)");
      await h.page.waitForFunction(() => !document.querySelector("#viewer-image").classList.contains("hidden"));
      await h.settle(300);
      await h.shot("vista-previa");
      await h.page.keyboard.press("Escape");
      await h.wait(150);
      await h.page.keyboard.press("Shift+F10");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot("menu");
      await h.axe("#menu", "menu");
    },
  },
  {
    name: "camara-50000",
    title:
      "Cámara con 50.000 fotos y vídeos: la cuadrícula solo tiene en la página las filas que se ven y solo pide sus miniaturas; " +
      "el raíl salta a 2019",
    how: "Una cuenta como la de verdad (decenas de miles en Cámara) → «Cámara» → se desplaza de arriba abajo → «2019» en el raíl.",
    caveat:
      "Mide (y falla si no se cumple): celdas en la página, miniaturas pedidas frente a las que se ven, y el tiempo de cada " +
      "fotograma al desplazar. Los números de tiempo salen por la consola, no en INDEX.md (cambian de una vez a otra).",
    config: { cameraCount: 50_000 },
    async run(h) {
      await h.ready();
      // What the root's rows asked for before doesn't count.
      const before = await h.page.evaluate(() => window.__harness.thumbnailIds.length);
      await h.sidebar("Cámara", "photos");
      await h.settle();
      const start = await gridStats(h, before);
      // Scroll down the whole of it, a step per frame, timing each frame.
      const frames = await h.page.evaluate(async () => {
        const scroller = document.querySelector("#table-wrap");
        const times = [];
        const steps = 240;
        const height = scroller.scrollHeight - scroller.clientHeight;
        let last = performance.now();
        for (let i = 1; i <= steps; i++) {
          scroller.scrollTop = Math.round((height * i) / steps);
          await new Promise((resolve) => requestAnimationFrame(resolve));
          const now = performance.now();
          times.push(now - last);
          last = now;
        }
        times.sort((a, b) => a - b);
        const mean = times.reduce((a, b) => a + b, 0) / times.length;
        return { mean, p95: times[Math.floor(times.length * 0.95)], max: times[times.length - 1], steps };
      });
      await h.settle();
      const end = await gridStats(h, start.total);
      await h.page.locator(".photo-grid__year", { hasText: "2019" }).click();
      await h.settle();
      await h.shot();
      const jump = await gridStats(h, end.total);
      console.log(
        `    50.000: ${start.cells} celdas y ${start.nodes} elementos en la cuadrícula (${start.rows} filas en la página); ` +
          `fotograma medio ${frames.mean.toFixed(1)} ms, p95 ${frames.p95.toFixed(1)} ms, máx. ${frames.max.toFixed(1)} ms ` +
          `(${frames.steps} pasos); miniaturas pedidas: ${start.asked} al abrir (${start.inView} celdas a la vista), ` +
          `${end.asked} al recorrerla entera, ${jump.asked} tras saltar a 2019 (${jump.inView} a la vista)`,
      );
      h.note(
        `Al abrir: ${start.cells} celdas en la página (${start.rows} filas) de 50.000; miniaturas pedidas: las ${start.asked} de ` +
          "lo que se ve (más una fila arriba y otra abajo).",
      );
      if (start.nodes > 1500) throw new Error(`La cuadrícula tiene ${start.nodes} elementos en la página`);
      if (start.outside.length) throw new Error(`Pidió miniaturas de lo que no se ve: ${start.outside.slice(0, 5).join(", ")}…`);
      if (jump.outside.length) throw new Error(`Tras saltar, pidió miniaturas de lo que no se ve: ${jump.outside.slice(0, 5).join(", ")}…`);
      if (end.asked > 4000) throw new Error(`Recorrerla entera pidió ${end.asked} miniaturas: debería pedir solo las que se paran a la vista`);
    },
  },
  {
    name: "lugar-abierto",
    title: "Un lugar abierto («Lisboa»): su cuadrícula; Lista/Galería se recuerda aparte para lugares",
    how: "Lugares → «Lista» → «Lisboa».",
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await h.ready();
      await h.sidebar("Lugares", "photos");
      await h.page.click('#view-toggle button[data-view="list"]');
      await h.settle();
      await h.row("Lisboa").click();
      await h.listed();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "persona-abierta",
    title: "Una persona abierta («Persona 2»): sus fotos en la cuadrícula",
    how: "Personas → «Persona 2».",
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.page.locator(".person-cell", { hasText: "Persona 2" }).click();
      await h.listed();
      await h.shot();
    },
  },
  // ---------- 1.1: Movistar Cloud (experimental), faces, sessions that renew ----------
  {
    name: "login-movistar",
    title: "Diálogo de login con «Movistar Cloud (experimental)» elegido",
    how: "Arranque sin sesión → en «Servicio», «Movistar Cloud (experimental)».",
    caveat: "El CLI 2.3 dice `services` en `capabilities`: el diálogo ofrece los dos servicios (O2 Cloud, por defecto, o el último usado).",
    config: { session: "out" },
    async run(h) {
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      await h.ready();
      await h.page.locator('#login-service input[value="movistar"]').check();
      await h.settle(200);
      await h.shot();
      await h.axe("#login-modal");
    },
  },
  {
    name: "raiz-movistar",
    title: "Con sesión de Movistar Cloud: la raíz, la ruta y el buscador dicen «Movistar Cloud»",
    how: "Arranque con una sesión de Movistar Cloud (`status` dice `service: movistar`); luego escribir «img» en el buscador.",
    parts: { busqueda: "el buscador con «img»: «Buscar «img» en todo Movistar Cloud»" },
    config: { service: "movistar" },
    async run(h) {
      await h.ready();
      await h.shot();
      await h.axe();
      await h.page.click("#search");
      await h.page.keyboard.type("img", { delay: 20 });
      await h.settle();
      await h.shot("busqueda");
    },
  },
  {
    name: "ajustes-personas",
    title: "Ajustes › Personas: el interruptor «Reconocimiento de caras»",
    how: "⚙ → bajar hasta «Personas»; luego desactivarlo (el arnés contesta «Desactivar y borrar» a la confirmación nativa).",
    caveat: "La confirmación es una hoja nativa (plugin-dialog): no sale en la captura; el arnés la contesta.",
    parts: { desactivado: "tras desactivarlo: «Desactivado», y el aviso de que se borraron las personas" },
    config: { dialogAnswer: "Desactivar y borrar" },
    async run(h) {
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.page.waitForFunction(() => !document.querySelector("#faces-switch").disabled);
      await h.page.evaluate(() => document.querySelector("#faces-switch").scrollIntoView({ block: "center" }));
      await h.settle(200);
      await h.shot();
      await h.axe("#settings-modal");
      await h.page.click("#faces-switch");
      await h.page.waitForFunction(() => {
        const input = document.querySelector("#faces-switch");
        return !input.checked && !input.disabled;
      });
      await h.settle(200);
      await h.shot("desactivado");
    },
  },
  {
    name: "personas-sin-caras",
    title: "Personas con el reconocimiento de caras desactivado: lo dice, con el botón que lo activa",
    how: "Arranque con `faces` desactivado → Barra lateral → «Personas»; luego «Activar el reconocimiento de caras».",
    parts: { activandose: "tras activarlo: O2 está buscando caras" },
    config: { faces: "off" },
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.page.waitForSelector("#faces-notice:not(.hidden) #faces-notice-btn:not(.hidden)");
      await h.settle(200);
      await h.shot();
      await h.axe();
      await h.page.click("#faces-notice-btn");
      await h.page.waitForSelector("#faces-notice-btn.hidden", { state: "attached" });
      await h.listed();
      await h.settle(200);
      await h.shot("activandose");
    },
  },
  {
    name: "ajustes-sesion-renovable",
    title: "Ajustes › Sesión con una sesión que se renueva sola, caducada: no pide login",
    how: "Arranque con la sesión del login de app del CLI caducada (`renews_silently`, `session: expired`) → ⚙ → «Sesión».",
    caveat: "La app lista como siempre: el CLI la renueva con la siguiente orden. Solo si la renovación falla pide el login.",
    config: { renewing: true },
    async run(h) {
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await settingsMeasured(h);
      await h.page.evaluate(() => document.querySelector("#settings-session").scrollIntoView({ block: "center" }));
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "actividad-espera-servicio",
    title:
      "Actividad con sesión de Movistar Cloud: los trabajos de O2 Cloud esperan a una sesión de O2 Cloud (sin «Reintentar»), y el de Movistar Cloud sigue",
    how:
      "Arranque con una sesión de Movistar Cloud y una cola con trabajos de O2 Cloud (de 1.0.x, sin servicio) y uno de Movistar Cloud → botón de Actividad; " +
      "luego «Quitar» la subida de O2 Cloud que dejó partes (el arnés contesta «Quitar» a la confirmación nativa).",
    caveat:
      "La confirmación es una hoja nativa (plugin-dialog): no sale en la captura; el guion comprueba que nombra O2 Cloud, el servicio del trabajo. " +
      "Las partes se quedan en O2 Cloud: con la sesión de Movistar Cloud no se pueden llevar a su papelera.",
    parts: { quitada: "tras quitar la subida de O2 Cloud: el aviso de que sus partes se quedan en O2 Cloud" },
    config: {
      service: "movistar",
      dialogAnswer: "Quitar",
      queue: {
        paused: null,
        jobs: [
          {
            ...upload("job-mv-run", "/Users/usuario/Documents/Presupuesto reforma.pdf", ROOT, "running", { size: Math.round(2.1 * MB) }),
            service: "movistar",
          },
          upload("job-o2-big", "/Users/usuario/Movies/Ruta en bici 4K.mp4", VIAJES, "queued", {
            size: Math.round(9.6 * GB),
            partials: [{ name: "Ruta en bici 4K.mp4", folder_id: VIAJES.id, folder_path: VIAJES.path, before: [], size: Math.round(9.6 * GB) }],
          }),
          upload("job-o2-folder", "/Users/usuario/Pictures/Exportadas", VIAJES, "queued", { size: 0 }),
          download("job-o2-down", "Reserva hotel Alfama.pdf", 497_664, "queued"),
        ],
      },
    },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await openActivity(h);
      await h.shot();
      await h.axe("#activity");
      const waiting = await h.page.locator("#activity .activity-item", { hasText: "Espera a una sesión de O2 Cloud" }).count();
      if (waiting !== 3) throw new Error(`Esperaban 3 trabajos de O2 Cloud; se ven ${waiting}`);
      if (await h.page.locator("#activity button", { hasText: "Reintentar" }).count()) {
        throw new Error("Un trabajo que espera a su servicio no debe ofrecer «Reintentar»");
      }
      if (!h.base) return;
      await activityButton(h, "Quitar Ruta en bici 4K.mp4");
      await h.page.waitForSelector(".toast");
      await h.settle(200);
      await h.shot("quitada");
      const asked = await h.page.evaluate(() => JSON.stringify(window.__harness.dialogs.at(-1) ?? {}));
      if (!asked.includes("Es de O2 Cloud, y la sesión es de Movistar Cloud") || !asked.includes("se quedan en O2")) {
        throw new Error(`La confirmación no nombra el servicio del trabajo: ${asked}`);
      }
      const toast = await h.page.locator(".toast").first().innerText();
      if (!/se quedan (por ahora )?en O2 Cloud/.test(toast)) throw new Error(`El aviso no dice dónde quedan las partes: ${toast}`);
    },
  },
  // ---------- People changed in the service (from danielperez9430's PR #4) ----------
  {
    name: "persona-menu",
    title: "El menú de una persona en Personas: «Cambiar el nombre…» y «Es la misma persona que…»; el nombre se guarda en O2",
    how: "Personas → clic derecho en «Persona 3» → «Cambiar el nombre…» → «Ana» → Intro.",
    parts: {
      nombre: "el diálogo de Renombrar, para la persona: dice que se guarda en O2 y que vacío se queda sin nombre",
      nombrada: "tras Intro: «Ana» en la cuadrícula, y el aviso",
    },
    config: { delays: { rename_person: 400 } },
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.page.locator(".person-cell", { hasText: "Persona 3" }).click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot();
      await h.axe("#menu", "menu");
      await menuItem(h, "Cambiar el nombre…");
      await h.page.waitForSelector("#rename-modal:not(.hidden)");
      await h.page.fill("#rename-name", "  Ana  ");
      await h.settle(150);
      await h.shot("nombre");
      await h.axe("#rename-modal", "nombre");
      await h.page.keyboard.press("Enter");
      await h.page.keyboard.press("Enter");
      await waitToast(h, "success");
      await h.settle();
      await h.shot("nombrada");
      const id = FIXTURE.labels.people.find((p) => p.name === "Persona 3").id;
      const sent = await peopleCalls(h, "rename_person");
      if (sent.length !== 1 || String(sent[0].id) !== String(id) || sent[0].name !== "Ana") {
        throw new Error(`rename_person: ${JSON.stringify(sent)}`);
      }
      if (!(await h.page.locator(".person-cell", { hasText: "Ana" }).count())) throw new Error("La cuadrícula no dice «Ana»");
    },
  },
  {
    name: "persona-fusionar",
    title: "«Es la misma persona que…»: elegir a quién, con el teclado; lo que quedará; una confirmación; y una sola fusión",
    how:
      "Personas → clic derecho en «Persona 5» → «Es la misma persona que…» → ↓ (el foco entra en la lista) → Intro, Intro y clic en «Fusionar…» " +
      "(el arnés contesta «Fusionar» a la confirmación nativa y tarda en fusionar).",
    caveat: "La confirmación es una hoja nativa (plugin-dialog): no sale en la captura; el guion comprueba que se pidió una vez y que se fusionó una vez.",
    parts: {
      elegida: "con «Persona 2» elegida: lo que quedará, y que O2 no permite deshacerlo",
      fusionando: "mientras fusiona: «Fusionando…», nada se puede pulsar",
      fusionada: "tras fusionar: cinco personas, «Persona 2» con las fotos de las dos",
    },
    dark: true,
    config: { dialogAnswer: "Fusionar", delays: { merge_people: 900 } },
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.page.locator(".person-cell", { hasText: "Persona 5" }).click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await menuItem(h, "Es la misma persona que…");
      await h.page.waitForSelector("#person-list .person-option");
      await h.settle(150);
      await h.shot();
      await h.axe("#person-modal");
      const focus = await h.page.evaluate(() => document.activeElement?.closest(".person-option")?.textContent ?? document.activeElement?.id);
      if (!focus?.startsWith("Persona 1")) throw new Error(`El foco no entra en la lista: ${focus}`);
      await h.page.keyboard.press("ArrowDown");
      await h.settle(150);
      await h.shot("elegida");
      const outcome = await h.page.locator("#person-outcome").innerText();
      if (!outcome.includes("«Persona 2»") || !outcome.includes("no permite deshacerlo")) throw new Error(`Bajo la lista: «${outcome}»`);
      await h.page.keyboard.press("Enter");
      await h.page.keyboard.press("Enter");
      await h.page.locator("#person-ok").click({ force: true, timeout: 1000 }).catch(() => {});
      await h.page.waitForFunction(() => document.querySelector("#person-ok").textContent.includes("Fusionando"));
      await h.shot("fusionando");
      await waitToast(h, "success");
      await h.listed();
      await h.shot("fusionada");
      const people = FIXTURE.labels.people;
      const from = people.find((p) => p.name === "Persona 5").id;
      const into = people.find((p) => p.name === "Persona 2").id;
      const sent = await peopleCalls(h, "merge_people");
      if (sent.length !== 1 || String(sent[0].ids) !== String(from) || String(sent[0].into) !== String(into)) {
        throw new Error(`merge_people: ${JSON.stringify(sent)}`);
      }
      const asked = await h.page.evaluate(() => window.__harness.dialogs.length);
      if (asked !== 1) throw new Error(`Se pidió confirmación ${asked} veces`);
      if ((await h.page.locator(".person-cell").count()) !== 5) throw new Error("Personas no se quedó con cinco");
      const merged = await h.page.locator(".person-cell", { hasText: "Persona 2" }).innerText();
      if (!merged.includes("158 fotos")) throw new Error(`«Persona 2» dice «${merged}»`);
    },
  },
  {
    name: "persona-fotos",
    title: "Dentro de una persona, con fotos elegidas: «Es otra persona…» y «No es esta persona» en la barra de estado; la de una foto, en su menú",
    how:
      "Personas → «Persona 2» → clic en una foto → ⌘-clic en otra; luego «Es otra persona…» → «Persona 4» → «Mover»; " +
      "después, clic derecho en una foto → «No es esta persona».",
    parts: {
      elegir: "«Es otra persona»: a quién pasan las dos fotos",
      movidas: "tras moverlas: dos fotos menos en «Persona 2», y el aviso",
      menu: "el menú de una sola foto: «Usar como foto principal», «Es otra persona…», «No es esta persona»",
    },
    dark: true,
    widths: [900],
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.page.locator(".person-cell", { hasText: "Persona 2" }).click();
      await h.listed();
      const cells = h.page.locator(".photo-grid__cell.photo-cell");
      await cells.nth(1).click();
      await cells.nth(3).click({ modifiers: ["Meta"] });
      await h.settle();
      await h.shot();
      await h.axe("#statusbar", "barra");
      await h.page.click("#selection-other-person");
      await h.page.waitForSelector("#person-list .person-option");
      await h.page.locator("#person-list .person-option", { hasText: "Persona 4" }).click();
      await h.settle(150);
      await h.shot("elegir");
      await h.page.click("#person-ok");
      await waitToast(h, "success");
      await h.listed();
      await h.shot("movidas");
      const people = FIXTURE.labels.people;
      const from = people.find((p) => p.name === "Persona 2").id;
      const to = people.find((p) => p.name === "Persona 4").id;
      const moved = await peopleCalls(h, "move_to_person");
      if (moved.length !== 1 || String(moved[0].from) !== String(from) || String(moved[0].to) !== String(to) || moved[0].files.length !== 2) {
        throw new Error(`move_to_person: ${JSON.stringify(moved)}`);
      }
      const text = await h.page.locator("#status-text").textContent();
      if (!/130/.test(text ?? "")) throw new Error(`Tras mover, la barra de estado dice «${text}»`);
      if (!h.base) return;
      await closeToasts(h);
      await cells.nth(0).click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot("menu");
      await menuItem(h, "No es esta persona");
      await waitToast(h, "success");
      await h.listed();
      const removed = await peopleCalls(h, "remove_from_person");
      if (removed.length !== 1 || String(removed[0].id) !== String(from) || removed[0].files.length !== 1) {
        throw new Error(`remove_from_person: ${JSON.stringify(removed)}`);
      }
    },
  },
  {
    name: "persona-mover-falla",
    title: "«Es otra persona…» cuando O2 no las quita de esta: el diálogo lo dice y las fotos vuelven a la vista",
    how: "Personas → «Persona 2» → clic en una foto → «Es otra persona…» → «Persona 4» → «Mover» (el arnés hace fallar el cambio).",
    caveat: "El error es el que da people.rs cuando la foto ya está en la otra persona pero no se ha podido quitar de esta.",
    config: {
      fail: { move_to_person: "Lo elegido ya está también en la otra persona, pero no se ha podido quitar de esta: No se ha podido conectar con O2." },
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Personas", "photos");
      await h.page.locator(".person-cell", { hasText: "Persona 2" }).click();
      await h.listed();
      await h.page.locator(".photo-grid__cell.photo-cell").nth(2).click();
      await h.page.click("#selection-other-person");
      await h.page.waitForSelector("#person-list .person-option");
      await h.page.locator("#person-list .person-option", { hasText: "Persona 4" }).click();
      await h.page.click("#person-ok");
      await h.page.waitForFunction(() => document.querySelector("#person-error").textContent.length > 0);
      await h.listed();
      await h.shot();
      await h.axe("#person-modal");
      const text = await h.page.locator("#status-text").textContent();
      if (!/1 seleccionado de 132/.test(text ?? "")) throw new Error(`Tras fallar, la barra de estado dice «${text}»: la foto no volvió elegida`);
    },
  },
  // ---------- The map of places (from danielperez9430's PR #4) ----------
  {
    name: "lugares-mapa-tarjeta",
    title: "Un lugar del mapa abierto: su tarjeta con la portada, «Ver fotos» y «Ver como pase»; su nombre no asoma detrás",
    how:
      "Lugares (mapa) → clic en «Lisboa»; luego, con el teclado: Esc (el foco vuelve a su marcador), Intro (la tarjeta, con el foco en «Ver fotos»), " +
      "Tab e Intro en «Ver como pase».",
    caveat: "Teselas de relleno del arnés; en oscuro, oscurecidas con el mismo filtro que las de OpenStreetMap.",
    parts: { pase: "«Ver como pase» desde la tarjeta: el pase de «Lisboa» sin entrar en el lugar" },
    dark: true,
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await openMap(h);
      const lisboa = placeMarker(h, "Lisboa");
      await lisboa.click();
      await h.page.waitForSelector("#map .place-card");
      const tipShown = await h.page.evaluate(() =>
        [...document.querySelectorAll(".leaflet-tooltip")].some((tip) => getComputedStyle(tip).display !== "none"),
      );
      if (tipShown) throw new Error("El nombre del lugar asoma detrás de su tarjeta");
      await h.settle(300);
      await h.shot();
      await h.axe("#map .place-card", "tarjeta");
      if (!h.base) return;
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#map .place-card", { state: "detached" });
      if (!(await focusedPlaces(h)).includes(placeKey("Lisboa"))) throw new Error("Esc no devuelve el foco al marcador de «Lisboa»");
      await h.page.keyboard.press("Enter");
      await h.page.waitForSelector("#map .place-card");
      const first = await h.page.evaluate(() => document.activeElement?.textContent);
      if (first !== "Ver fotos") throw new Error(`Al abrir la tarjeta con Intro el foco está en «${first}»`);
      await h.page.keyboard.press("Tab");
      await h.page.keyboard.press("Enter");
      await h.page.waitForSelector("#slideshow:not(.hidden) .slide.shown", { timeout: 10000 });
      await h.settle(300);
      await h.shot("pase");
      const asked = await peopleCalls(h, "label_slides");
      if (asked.length !== 1 || String(asked[0].id) !== String(placeId("Lisboa"))) throw new Error(`label_slides: ${JSON.stringify(asked)}`);
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#slideshow.hidden", { state: "attached" });
      if (!(await focusedPlaces(h)).includes(placeKey("Lisboa"))) throw new Error("Al cerrar el pase el foco no vuelve al marcador de «Lisboa»");
    },
  },
  {
    name: "lugares-mapa-grupo",
    title: "Lugares cercanos juntos en un marcador (Madrid, Toledo y Salamanca: 443 fotos); Intro acerca el mapa y se separan; «Ver todos» los junta otra vez",
    how: "Lugares (mapa) → el foco en el marcador de 443 fotos → Intro; luego «Ver todos».",
    parts: { cerca: "tras Intro: el mapa más cerca, cada lugar con su marcador y el foco en el de Madrid" },
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await openMap(h);
      const madrid = placeKey("Madrid");
      const together = await placeMarker(h, "Madrid").getAttribute("data-places");
      if (!together.includes(placeKey("Toledo")) || !together.includes(placeKey("Salamanca"))) {
        throw new Error(`Madrid no está con Toledo y Salamanca: ${together}`);
      }
      await placeMarker(h, "Madrid").focus();
      await h.page.keyboard.press("Enter");
      await h.page.waitForFunction(
        ([madrid, toledo]) => {
          const marker = document.querySelector(`#map .place-marker[data-places~="${madrid}"]`);
          return marker && !marker.dataset.places.includes(toledo);
        },
        [madrid, placeKey("Toledo")],
        { timeout: 10000 },
      );
      await h.settle(800);
      if ((await focusedPlaces(h))[0] !== madrid) throw new Error("Tras acercar, el foco no está en el marcador de Madrid");
      await h.shot("cerca", { keepMouse: true });
      await h.page.click("#map .map-fit-all");
      await h.page.waitForFunction(
        ([madrid, toledo]) => document.querySelector(`#map .place-marker[data-places~="${madrid}"]`)?.dataset.places.includes(toledo),
        [madrid, placeKey("Toledo")],
        { timeout: 10000 },
      );
      await h.settle(800);
      await h.shot();
    },
  },
  {
    name: "lugares-mapa-mismo-sitio",
    title: "Dos lugares en el mismo sitio: el mapa no puede separarlos, así que su marcador abre la lista de los dos",
    how: "Lugares (mapa) con dos lugares más en el mismo punto («Centro» y «Puerto») → clic en su marcador; luego «Puerto».",
    caveat: "Los dos lugares los añade el escenario (`extraPlaces`), en A Coruña.",
    parts: { puerto: "tras elegir «Puerto»: su tarjeta" },
    config: {
      extraPlaces: [
        { name: "Centro", lat: 43.3623, lon: -8.4115, files: 14 },
        { name: "Puerto", lat: 43.3623, lon: -8.4115, files: 6 },
      ],
    },
    allow: ["Failed to load resource", "tile.openstreetmap.org"],
    async run(h) {
      await openMap(h);
      await placeMarker(h, "Centro").click();
      await h.page.waitForSelector("#map .place-card.is-list");
      await h.settle(300);
      await h.shot();
      await h.axe("#map .place-card", "lista");
      const items = await h.page.locator("#map .place-card__item").allInnerTexts();
      if (items.length !== 2) throw new Error(`La lista tiene ${items.length} lugares`);
      await h.page.locator("#map .place-card__item", { hasText: "Puerto" }).click();
      await h.page.waitForSelector("#map .place-card:not(.is-list)");
      await h.settle(300);
      await h.shot("puerto");
    },
  },
  {
    name: "sesion-cerrada",
    title: "Tras «Cerrar sesión»: la ventana vuelve a cargar sin nada de la cuenta, con el login y el aviso «Sesión cerrada»",
    how: "«Viajes» con «IMG» en el buscador → ⚙ → «Cerrar sesión» (sección Sesión).",
    caveat: "La ventana vuelve a cargar de verdad: el arnés recuerda la sesión cerrada (sessionStorage) hasta un login, como el CLI.",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.page.fill("#search", "IMG");
      await h.settle(200);
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      const shown = await h.page.evaluate(() =>
        ["#settings-login", "#settings-logout"].map((id) => !document.querySelector(id).classList.contains("hidden")),
      );
      if (shown.join() !== "false,true") throw new Error(`Con sesión, Ajustes ofrece (login, logout) = ${shown}`);
      await Promise.all([h.page.waitForEvent("load"), h.page.click("#settings-logout")]);
      await h.ready();
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      await h.page.waitForSelector(".toast");
      const left = await h.page.evaluate(() => ({
        rows: document.querySelectorAll("#file-list tr").length,
        search: document.querySelector("#search").value,
        path: document.querySelector("#breadcrumbs")?.textContent ?? "",
        quota: document.querySelector("#quota").classList.contains("hidden"),
        toast: document.querySelector(".toast")?.textContent ?? "",
      }));
      if (left.rows || left.search || left.path.includes("Viajes") || !left.quota) {
        throw new Error(`Queda algo de la cuenta tras cerrar sesión: ${JSON.stringify(left)}`);
      }
      if (!left.toast.includes("Sesión cerrada")) throw new Error(`Falta el aviso «Sesión cerrada»: ${left.toast}`);
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "filtro-pausa",
    title: "El filtro espera a que dejes de escribir; Intro sigue buscando en toda la cuenta y Esc sigue vaciando",
    how: "«Viajes» → escribir «lista» deprisa; Esc; escribir «img» e Intro enseguida.",
    caveat: "Comprueba tiempos (150 ms de pausa): la captura es la búsqueda que deja Intro.",
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      const rows = () => h.page.evaluate(() => document.querySelectorAll("#file-list tr").length);
      const all = await rows();
      await h.page.click("#search");
      await h.page.keyboard.type("lista", { delay: 20 });
      const typing = await rows();
      if (typing !== all) throw new Error(`Filtra antes de la pausa: ${typing} de ${all} filas`);
      await h.page.waitForFunction((all) => document.querySelectorAll("#file-list tr").length < all, all);
      await h.page.keyboard.press("Escape");
      const cleared = await rows();
      const box = await h.page.inputValue("#search");
      if (cleared !== all || box) throw new Error(`Esc no vacía al momento: ${cleared} de ${all} filas, «${box}»`);
      await h.page.keyboard.type("img", { delay: 20 });
      await h.page.keyboard.press("Enter");
      await h.listed();
      await h.wait(400);
      const after = await h.page.evaluate(() => ({
        box: document.querySelector("#search").value,
        path: document.querySelector("#breadcrumbs").textContent,
        rows: document.querySelectorAll("#file-list tr").length,
      }));
      if (after.box || !after.path.includes("img") || !after.rows) {
        throw new Error(`Intro no deja la búsqueda en toda la cuenta: ${JSON.stringify(after)}`);
      }
      await h.settle();
      await h.shot();
    },
  },
  {
    name: "ajustes-velocidad-numeros",
    title: "Ajustes › Velocidad: los límites solo aceptan un número de MB/s, con coma",
    how: "⚙ → «Límite de subida»: escribir «2.5 MB/s»; «Límite de descarga»: pegar «velocidad: 1234567,891» y escribir una «x» en medio.",
    caveat: "El punto pasa a coma; letras, espacios y signos no entran; cinco cifras antes de la coma y dos después.",
    async run(h) {
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await settingsMeasured(h);
      await h.page.evaluate(() => document.querySelector("#upload-limit").scrollIntoView({ block: "center" }));
      await h.page.click("#upload-limit");
      await h.page.keyboard.type("2.5 MB/s", { delay: 10 });
      await h.page.click("#download-limit");
      await h.page.keyboard.insertText("velocidad: 1234567,891");
      await h.page.keyboard.press("ArrowLeft");
      await h.page.keyboard.press("ArrowLeft");
      await h.page.keyboard.type("x");
      const got = await h.page.evaluate(() => {
        const download = document.querySelector("#download-limit");
        return {
          upload: document.querySelector("#upload-limit").value,
          download: download.value,
          caret: download.selectionStart,
        };
      });
      if (got.upload !== "2,5" || got.download !== "12345,89" || got.caret !== 6) {
        throw new Error(`Los límites dejan pasar otra cosa: ${JSON.stringify(got)}`);
      }
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "ajustes-musica-escuchar",
    title: "Ajustes › Música del pase de fotos: «Escuchar la música» suena y pasa a «Pausar la música»",
    how: "⚙ → botón ▶ junto a «Música del pase de fotos»; luego «Sin música»; luego cerrar Ajustes.",
    caveat: "Chrome sin cabeza la reproduce de verdad (sin altavoces). Con «Sin música» el botón queda apagado; al cerrar Ajustes se calla.",
    parts: { "sin-musica": "con «Sin música» elegida: el botón apagado" },
    async run(h) {
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      const button = "#slideshow-music-preview";
      const label = () => h.page.getAttribute(button, "aria-label");
      if ((await label()) !== "Escuchar la música") throw new Error(`Al abrir: ${await label()}`);
      await h.page.click(button);
      await h.page.waitForFunction((b) => document.querySelector(b).getAttribute("aria-label") === "Pausar la música", button);
      await h.page.hover(button);
      await h.settle(200);
      await h.shot();
      await h.axe("#settings-modal");
      await h.page.selectOption("#slideshow-music", "none");
      const off = await h.page.evaluate((b) => {
        const node = document.querySelector(b);
        return { disabled: node.disabled, label: node.getAttribute("aria-label") };
      }, button);
      if (!off.disabled || off.label !== "Sin música") throw new Error(`Con «Sin música»: ${JSON.stringify(off)}`);
      await h.page.mouse.move(0, 0);
      await h.wait(150);
      await h.shot("sin-musica");
      await h.page.selectOption("#slideshow-music", "bluebonnet");
      await h.page.click(button);
      await h.page.waitForFunction((b) => document.querySelector(b).getAttribute("aria-label") === "Pausar la música", button);
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#settings-modal.hidden", { state: "attached" });
      const after = await label();
      if (after !== "Escuchar la música") throw new Error(`Sigue sonando al cerrar Ajustes: ${after}`);
    },
  },
  {
    name: "tema-oscuro-elegido",
    title: "Ajustes › Apariencia: «Oscuro» elegido con el sistema en claro, también desde el arranque",
    how: "Ajustes con «Oscuro» y el sistema en claro; recargar (con los ajustes lentos en llegar); ⚙ → «Apariencia» → «Automático».",
    caveat:
      "La barra de título y los diálogos nativos los pone el backend (set_theme): aquí solo se ve la página. " +
      "Al recargar, public/theme.js aplica el tema guardado antes de que lleguen los ajustes (get_settings tarda 600 ms).",
    parts: { ajustes: "⚙ → «Apariencia»: «Oscuro» elegido" },
    config: { settings: { theme: "dark" }, delays: { get_settings: 600 } },
    async run(h) {
      await h.ready();
      const dark = await themeNow(h);
      expectTheme(dark, "dark", "dark", "Con «Oscuro»");
      if (dark.kept !== "dark") throw new Error(`No queda guardado para el próximo arranque: ${dark.kept}`);
      await h.settle();
      await h.shot();
      await h.axe();
      await h.page.reload({ waitUntil: "domcontentloaded" });
      expectTheme(await themeNow(h), "dark", "dark", "Al arrancar otra vez, antes de los ajustes");
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      const shown = await h.page.inputValue("#theme");
      if (shown !== "dark") throw new Error(`Ajustes muestra el tema «${shown}»`);
      await h.settle(200);
      await h.shot("ajustes");
      await h.axe("#settings-modal");
      await h.page.selectOption("#theme", "auto");
      await h.wait(100);
      const auto = await themeNow(h);
      expectTheme(auto, null, "light dark", "Con «Automático» y el sistema en claro");
      if (auto.kept !== "auto" || auto.surface === dark.surface) throw new Error(`«Automático» no vuelve al claro: ${JSON.stringify(auto)}`);
    },
  },
  {
    name: "tema-claro-elegido",
    title: "Ajustes › Apariencia: «Claro» elegido con el sistema en oscuro; luego «Oscuro»",
    how: "Ajustes con «Claro» y el sistema en oscuro; ⚙ → «Apariencia» → «Oscuro».",
    caveat: "Solo con el sistema en oscuro: el claro elegido manda, también en los controles nativos (color-scheme: light).",
    parts: { oscuro: "tras elegir «Oscuro» en Ajustes" },
    variant: { dark: true },
    config: { settings: { theme: "light" } },
    async run(h) {
      await h.ready();
      const light = await themeNow(h);
      expectTheme(light, "light", "light", "Con «Claro» y el sistema en oscuro");
      await h.settle();
      await h.shot();
      await h.axe();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.page.selectOption("#theme", "dark");
      await h.wait(100);
      const dark = await themeNow(h);
      expectTheme(dark, "dark", "dark", "Tras elegir «Oscuro»");
      if (dark.kept !== "dark" || dark.surface === light.surface) throw new Error(`«Oscuro» no cambia la página: ${JSON.stringify(dark)}`);
      await h.settle(200);
      await h.shot("oscuro");
    },
  },
  {
    name: "ajustes-cache",
    title: "Ajustes › Caché: lo que la app guarda por tipo, y «Vaciar caché», que deja lo que necesita la cola",
    how: "⚙ → «Caché» (cifras inventadas del arnés: 412 MB de fragmentos, 380 MB de ellos de la cola) → «Vaciar caché».",
    caveat: "El backend mide y borra de verdad (local_cache.rs, con sus pruebas); el arnés deja lo de la cola, como él.",
    parts: { vaciada: "tras «Vaciar caché»: quedan los fragmentos de la cola y la caché del sistema" },
    async run(h) {
      await h.ready();
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.page.waitForFunction(() => document.querySelector("#settings-cache").children.length > 3);
      await settingsMeasured(h);
      await h.page.evaluate(() => document.querySelector("#settings-clear-cache").scrollIntoView({ block: "center" }));
      await h.settle(200);
      await h.shot();
      await h.axe("#settings-modal");
      await h.page.click("#settings-clear-cache");
      await h.page.waitForSelector(".toast");
      const after = await h.page.evaluate(() => ({
        lines: [...document.querySelectorAll("#settings-cache div")].map((line) => line.textContent),
        toast: document.querySelector(".toast").textContent,
      }));
      if (!after.toast.includes("liberados") || !after.lines.some((line) => line.startsWith("Listados de carpetas: 0 B"))) {
        throw new Error(`«Vaciar caché» no dice lo liberado: ${JSON.stringify(after)}`);
      }
      if (!after.lines.some((line) => line.startsWith("Lo necesita la cola"))) {
        throw new Error(`Tras vaciar, falta lo que necesita la cola: ${JSON.stringify(after.lines)}`);
      }
      await h.settle(200);
      await h.shot("vaciada");
    },
  },
  {
    name: "aviso-detalles",
    title: "Aviso de error largo: su primera línea, el resto tras «Ver detalles»; abierto, no se va",
    how: "Raíz → menú contextual de «Léeme.pdf» → «Compartir enlace…» (share_entry falla con un error de varias líneas).",
    caveat: "Mientras se lee el detalle, el aviso no caduca: la línea del tiempo que le queda está llena y quieta.",
    parts: { abierto: "tras «Ver detalles»" },
    dark: true,
    config: {
      fail: {
        share_entry:
          "No se ha podido crear el enlace de «Léeme.pdf».\n" +
          "El CLI respondió: HTTP 500 (Internal Server Error)\n" +
          "POST /sapi/link/create\nrequest-id: 4c1f-90ab-77e2",
      },
    },
    async run(h) {
      await h.ready();
      await contextMenu(h, "Léeme.pdf");
      await menuItem(h, "Compartir enlace…");
      await waitToast(h, "error");
      const closed = await h.page.evaluate(() => {
        const notice = document.querySelector(".toast.error");
        return {
          text: notice.querySelector(".toast-text").textContent,
          details: notice.querySelector(".toast-details").hidden,
          timer: !!notice.querySelector(".toast-timer"),
        };
      });
      if (closed.text !== "No se ha podido crear el enlace de «Léeme.pdf»." || !closed.details || !closed.timer) {
        throw new Error(`El aviso no resume el error: ${JSON.stringify(closed)}`);
      }
      await h.shot();
      await h.axe("#toast-container");
      await h.page.click(".toast.error .toast-more");
      await h.page.mouse.move(120, 30);
      await h.wait(200);
      const open = await h.page.evaluate(() => {
        const notice = document.querySelector(".toast.error");
        return {
          expanded: notice.querySelector(".toast-more").getAttribute("aria-expanded"),
          shown: !notice.querySelector(".toast-details").hidden,
          held: notice.classList.contains("held"),
        };
      });
      if (open.expanded !== "true" || !open.shown || !open.held) throw new Error(`«Ver detalles» no abre ni retiene: ${JSON.stringify(open)}`);
      await h.page.evaluate(() => document.activeElement.blur());
      await h.wait(200);
      await h.shot("abierto");
      await h.axe("#toast-container");
    },
  },
  {
    name: "avisos-limite",
    title: "Muchos avisos: cuatro a la vez, sin echar nunca el que pide una respuesta",
    how: "Arranque con una versión nueva de la app (aviso con botón) → crear cuatro carpetas seguidas (cuatro avisos de éxito).",
    caveat: "El quinto echa al más antiguo de los que no piden nada; el de la actualización se queda arriba.",
    config: { appUpdate: "0.5.7" },
    async run(h) {
      await h.ready();
      await h.page.waitForSelector(".toast.actionable");
      for (const name of ["Notas", "Facturas 2026", "Escaneos viejos", "Para imprimir"]) {
        await newFolder(h);
        await h.page.keyboard.type(name);
        await h.page.keyboard.press("Enter");
        await h.page.waitForFunction((n) => [...document.querySelectorAll(".toast")].some((t) => t.textContent.includes(n)), name);
      }
      await h.wait(400);
      const shown = await h.page.evaluate(() =>
        [...document.querySelectorAll(".toast:not(.leaving)")].map((t) => ({
          actionable: t.classList.contains("actionable"),
          text: t.querySelector(".toast-text")?.textContent ?? t.className,
        })),
      );
      if (shown.length !== 4 || !shown[0].actionable || shown.some((t) => t.text.includes("«Notas»"))) {
        throw new Error(`Avisos a la vez: ${JSON.stringify(shown)}`);
      }
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "columnas-sin-datos",
    title: "Columnas que ninguna fila usa, fuera: Cámara (años) sin «Fecha» ni «Añadido»; la raíz, con todas",
    how: "Barra lateral → «Cámara» (vista de años); luego «O2 Cloud» y «Música».",
    caveat: "Cuentan las filas a la vista; sin filas (carpeta vacía) se ven todas. «#», la casilla y las acciones no se quitan nunca.",
    async run(h) {
      await h.ready();
      const empty = () => h.page.evaluate(() => document.querySelector(".file-table").dataset.empty ?? "");
      const heads = () => h.page.evaluate(() => [...document.querySelectorAll(".file-table thead th")].filter((th) => getComputedStyle(th).display !== "none").map((th) => th.dataset.col ?? th.className));
      const root = await empty();
      if (root) throw new Error(`En la raíz se quitan columnas: «${root}»`);
      await h.sidebar("Cámara", "photos");
      await asList(h);
      const camera = await empty();
      const shown = await heads();
      if (camera !== "date added" || shown.includes("date") || shown.includes("added") || !shown.includes("size")) {
        throw new Error(`Cámara: se quitan «${camera}», se ven ${JSON.stringify(shown)}`);
      }
      await h.settle();
      await h.shot();
      await h.sidebar("Música", "library");
      const music = await empty();
      if (music) throw new Error(`Música (canciones) quita columnas: «${music}»`);
    },
  },
  {
    name: "enlaces-dejar-de-compartir",
    title: "Enlaces compartidos: dejar de compartir dos enlaces; uno no se puede quitar y se queda, seleccionado, con el porqué",
    how:
      "«Enlaces compartidos» → clic en «Recetas», ⌘+clic en «IMG_2042.jpg» → «Dejar de compartir» de la barra (el arnés contesta " +
      "«Dejar de compartir»; unshare_link tarda 1,5 s y falla para «Recetas»).",
    caveat: "La confirmación es una hoja nativa (plugin-dialog): no sale en la captura; el guion comprueba que se pide siempre, también para uno solo.",
    parts: { hecho: "al terminar: «IMG_2042.jpg» ya no está; «Recetas» sigue, seleccionada, con el error en ámbar" },
    widths: [900],
    dark: true,
    config: {
      dialogAnswer: "Dejar de compartir",
      delays: { unshare_link: 1500 },
      unshareFails: { 610001: "O2 no ha podido quitar el enlace. Inténtalo de nuevo en un momento." },
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Enlaces compartidos", "more");
      await h.page.waitForSelector("#file-list .share-row");
      await h.row("Recetas").click();
      await h.row("IMG_2042.jpg").click({ modifiers: ["Meta"] });
      await h.page.click("#selection-unshare");
      await h.page.waitForSelector("#file-list .share-row .pill.working");
      // Mientras va (no `settle`: esperaría a que acabe).
      await h.wait(300);
      await h.shot();
      await h.page.waitForSelector("#file-list .share-row .pill.warning", { timeout: 10000 });
      await waitToast(h, "error");
      await h.settle(200);
      await h.shot("hecho");
      await h.axe();
      if (await h.page.locator("#file-list .share-row", { hasText: "IMG_2042.jpg" }).count()) {
        throw new Error("El enlace quitado sigue en la lista");
      }
      const selected = await h.page.locator("#file-list tr.selected").allInnerTexts();
      if (selected.length !== 1 || !selected[0].includes("Recetas")) {
        throw new Error(`El que no se pudo quitar debía quedar seleccionado: ${JSON.stringify(selected)}`);
      }
      // Uno solo también se confirma: un enlace quitado no se recupera.
      const asked = await h.page.evaluate(() => window.__harness.dialogs.length);
      await h.page.locator('#file-list .share-row button[aria-label="Dejar de compartir Recetas"]').click({ force: true });
      await h.wait(300);
      const next = await h.page.evaluate((asked) => JSON.stringify(window.__harness.dialogs.slice(asked)), asked);
      if (!next.includes("no se puede recuperar")) throw new Error(`Dejar de compartir uno no preguntó: ${next}`);
    },
  },
  {
    name: "visor-video",
    title: "Un vídeo reproduciéndose en el visor, desde su enlace firmado, mientras la música espera",
    how:
      "Música → «▶ Reproducir»; luego «Viajes» → seleccionar «Tranvía 28.mp4» → Espacio (vista previa) → Espacio (▶). " +
      "Al cerrar con Esc, la música sigue.",
    caveat:
      "El «vídeo» es el WAV de silencio del arnés (sin imagen): se ve su póster, el fotograma de la vista previa, con los " +
      "controles de Chrome; en la app son los de WebKit. Quieto en 0:00 (velocidad 0) para que la captura no cambie.",
    parts: { error: "un vídeo que no se puede ver aquí (su enlace no abre, tampoco el nuevo): el porqué y «Descargar»" },
    dark: true,
    allow: ["the server responded with a status of 403"],
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click("#play-music-btn");
      await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused, null, { timeout: 10000 });
      await viewer(h, "Tranvía 28.mp4");
      await h.page.keyboard.press(" ");
      await h.page.waitForSelector("#viewer-video:not(.hidden)", { timeout: 10000 });
      await h.page.evaluate(() => {
        const video = document.querySelector("#viewer-video");
        video.playbackRate = 0;
      });
      const state = await h.page.evaluate(() => ({
        music: document.querySelector("#player-audio").paused,
        video: document.querySelector("#viewer-video").paused,
        play: document.querySelector("#viewer-play").classList.contains("hidden"),
        src: document.querySelector("#viewer-video").getAttribute("src"),
      }));
      if (!state.music || state.video || !state.play || !/media\.harness\.invalid\/video\//.test(state.src ?? "")) {
        throw new Error(`El vídeo debía sonar con la música en pausa: ${JSON.stringify(state)}`);
      }
      await h.settle(300);
      await h.shot();
      await h.axe("#viewer");
      // Espacio lo pausa, como en cualquier reproductor.
      await h.page.keyboard.press(" ");
      if (!(await h.page.evaluate(() => document.querySelector("#viewer-video").paused))) {
        throw new Error("Espacio no pausó el vídeo");
      }
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#viewer", { state: "hidden" });
      await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused, null, { timeout: 5000 }).catch(() => {
        throw new Error("La música no siguió al cerrar el visor");
      });
      if (await h.page.evaluate(() => document.querySelector("#viewer-video").getAttribute("src"))) {
        throw new Error("El vídeo siguió cargado al cerrar el visor");
      }
      // Uno que no se puede ver: su enlace no abre (dos veces).
      await h.page.evaluate(() => {
        const audio = document.querySelector("#player-audio");
        audio.pause();
      });
      await h.page.route("**/video/**", (route) => route.fulfill({ status: 403, body: "" }));
      await viewer(h, "Tranvía 28.mp4");
      await h.page.keyboard.press(" ");
      await h.page.waitForFunction(() => /no se puede reproducir/.test(document.querySelector("#viewer-empty").textContent), null, {
        timeout: 10000,
      });
      const asked = await h.page.evaluate(() => window.__harness.calls.filter((call) => call.cmd === "video_links").length);
      if (asked < 2) throw new Error(`Un enlace que no abre se pide de nuevo una vez; video_links: ${asked}`);
      await h.settle(200);
      await h.shot("error");
    },
  },
  {
    name: "papelera-acciones",
    title: "Papelera: restaurando tres elementos; al acabar, el que no se pudo se queda, seleccionado, con el porqué",
    how:
      "«Papelera» → clic en «IMG_1988.jpg», ⌘+clic en «Factura duplicada.pdf» y en «Canción demo.mp3» → «Restaurar» " +
      "(trash_restore tarda 1,5 s; «Factura duplicada.pdf» falla con el error de O2). Luego «Borrar para siempre» (el arnés " +
      "contesta «Borrar para siempre»), y trash_delete falla entero.",
    caveat: "La confirmación de «Borrar para siempre» es una hoja nativa (plugin-dialog): no sale en la captura.",
    parts: {
      hecho: "al terminar: los dos restaurados ya no están; el que falló sigue seleccionado, con el error de O2 en ámbar",
      error: "«Borrar para siempre» falla entero: el porqué sigue en Avisos tras volver a leer la papelera",
    },
    dark: true,
    config: {
      dialogAnswer: "Borrar para siempre",
      delays: { trash_restore: 1500 },
      trashFails: { "file:900003": "API error: Restore failed: Unable to retrieve media with given id (MED-1005)" },
      failOnce: { trash_delete: "O2 no responde (error 503). Inténtalo de nuevo en un momento." },
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Papelera", "more");
      await h.page.waitForSelector("#file-list .trash-row");
      await h.row("IMG_1988.jpg").click();
      await h.row("Factura duplicada.pdf").click({ modifiers: ["Meta"] });
      await h.row("Canción demo.mp3").click({ modifiers: ["Meta"] });
      await h.page.click("#selection-restore");
      await h.page.waitForSelector("#file-list .trash-row .pill.working");
      // Mientras va (no `settle`: esperaría a que acabe).
      await h.wait(300);
      await h.shot();
      const busy = await h.page.locator("#selection-restore").innerText();
      if (!busy.includes("Restaurando…")) throw new Error(`El botón no dice lo que hace: ${busy}`);
      await h.page.waitForSelector("#file-list .trash-row .pill.warning", { timeout: 10000 });
      await waitToast(h, "error");
      await h.settle(200);
      await h.shot("hecho");
      await h.axe();
      for (const gone of ["IMG_1988.jpg", "Canción demo.mp3"]) {
        if (await h.page.locator("#file-list .trash-row", { hasText: gone }).count()) throw new Error(`«${gone}» sigue en la papelera`);
      }
      const selected = await h.page.locator("#file-list tr.selected").allInnerTexts();
      if (selected.length !== 1 || !selected[0].includes("Factura duplicada.pdf") || !selected[0].includes("MED-1005")) {
        throw new Error(`El que falló debía quedar seleccionado, con su porqué: ${JSON.stringify(selected)}`);
      }
      // Falla entero: el porqué sigue tras volver a leer la papelera.
      await closeToasts(h);
      await h.page.click("#selection-delete");
      await h.page.waitForFunction(() => /503/.test(document.querySelector("#warnings")?.textContent ?? ""), null, { timeout: 10000 });
      // Sus botones dicen lo que hacen, en castellano (no «OK» y «Cancel»).
      const buttons = await h.page.evaluate(() => JSON.stringify(window.__harness.dialogs.at(-1)?.buttons));
      if (buttons !== JSON.stringify({ OkCancelCustom: ["Borrar para siempre", "Cancelar"] })) {
        throw new Error(`Los botones de «Borrar para siempre» no son los suyos: ${buttons}`);
      }
      await closeToasts(h);
      await h.settle(200);
      await h.shot("error");
      const still = await h.page.locator("#file-list tr.selected").allInnerTexts();
      if (still.length !== 1 || !still[0].includes("Factura duplicada.pdf")) {
        throw new Error(`Tras el fallo, la selección debía seguir: ${JSON.stringify(still)}`);
      }
    },
  },
  {
    name: "papelera-mientras-borra",
    title: "Mover a la papelera no quita la selección hecha mientras iba",
    how:
      "«Viajes» → seleccionar «Entradas museo.pdf» → Supr (el arnés contesta «Mover a la papelera»; delete_entries tarda 1,5 s) → " +
      "mientras, clic en «IMG_2042.jpg».",
    caveat: "La confirmación es una hoja nativa (plugin-dialog): no sale en la captura.",
    config: { dialogAnswer: "Mover a la papelera", delays: { delete_entries: 1500 } },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.row("Entradas museo.pdf").click();
      await h.page.keyboard.press("Delete");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "delete_entries"));
      await h.row("IMG_2042.jpg").click();
      await waitToast(h, "success");
      await closeToasts(h);
      await h.settle(200);
      await h.shot();
      const selected = await h.page.locator("#file-list tr.selected").allInnerTexts();
      if (selected.length !== 1 || !selected[0].includes("IMG_2042.jpg")) {
        throw new Error(`La selección hecha mientras borraba debía quedar: ${JSON.stringify(selected)}`);
      }
      // Y no solo pintada: Supr la lleva a la papelera.
      const asked = await h.page.evaluate(() => window.__harness.dialogs.length);
      await h.page.keyboard.press("Delete");
      await h.wait(300);
      const next = await h.page.evaluate((asked) => JSON.stringify(window.__harness.dialogs.slice(asked)), asked);
      if (!next.includes("IMG_2042.jpg")) throw new Error(`Supr no pidió mover la selección que quedó: ${next}`);
      if (!next.includes(JSON.stringify({ OkCancelCustom: ["Mover a la papelera", "Cancelar"] }))) {
        throw new Error(`Los botones de «Mover a la papelera» no son los suyos: ${next}`);
      }
    },
  },
  {
    name: "recientes",
    title: "Recientes: lo último que se añadió a la cuenta, esté donde esté, con su «Ubicación»; lo más nuevo primero",
    how: "Barra lateral → «Recientes»; luego clic derecho en un archivo de una carpeta → «Mostrar en su carpeta».",
    caveat: "Los archivos de Cámara se añadieron hace poco en la cuenta inventada: llenan casi toda la vista.",
    dark: true,
    widths: [900],
    parts: { carpeta: "«Mostrar en su carpeta» de una factura de Recientes: su carpeta, abierta con ella elegida" },
    async run(h) {
      await h.ready();
      await h.sidebar("Recientes", "home");
      const first = await h.page.locator("#file-list tr.row .name-text").first().innerText();
      const sorted = await h.page.locator('th[data-col="added"]').getAttribute("aria-sort");
      if (sorted !== "descending") throw new Error(`Recientes debería ir por «Añadido», lo más nuevo primero: ${sorted}`);
      await h.shot();
      await h.axe();
      if (!h.base) return;
      if (!first) throw new Error("Recientes está vacía");
      // A file of a folder of the fixture: its folder, with it chosen.
      await h.page.locator("#search").fill("factura");
      await h.settle(200);
      const row = h.page.locator("#file-list tr.row").first();
      const name = await row.locator(".name-text").innerText();
      await row.click({ button: "right" });
      await h.page.locator("#menu .menu-item", { hasText: "Mostrar en su carpeta" }).click();
      await h.listed();
      await h.settle(200);
      const chosen = await h.page.locator("#file-list tr.row.selected .name-text").allInnerTexts();
      if (chosen.length !== 1 || chosen[0] !== name) throw new Error(`«Mostrar en su carpeta» debía elegir «${name}»: ${chosen.join(", ")}`);
      await h.shot("carpeta");
    },
  },
  {
    name: "inicio",
    title: "Inicio: el espacio, las carpetas del límite de O2 y la papelera; lo último añadido y qué ocupa espacio",
    how: "Barra lateral → «Inicio»; luego clic en la primera foto de «Recientes».",
    caveat: "Las fotos de Cámara se añadieron hace poco en la cuenta inventada: llenan «Recientes».",
    dark: true,
    widths: [900],
    parts: { camara: "Una foto de la raíz desde Inicio: Cámara, con ella elegida" },
    async run(h) {
      await h.ready();
      await h.sidebar("Inicio", "home");
      await h.page.waitForSelector("#home:not(.hidden) .home-row:not(.is-skeleton)");
      await h.settle(200);
      const folders = await h.page.locator("#home-folders-value").innerText();
      if (!/^\d+ de 10\.000$/.test(folders)) throw new Error(`Carpetas debería decir cuántas de 10.000: «${folders}»`);
      const recent = await h.page.locator("#home-recent .home-row").count();
      if (recent !== 8) throw new Error(`Inicio debería enseñar 8 recientes: ${recent}`);
      if (await h.page.locator("#home .is-loading, #home .is-skeleton").count()) throw new Error("Inicio sigue con formas grises");
      await h.shot();
      await h.axe();
      if (!h.base) return;
      // A photo of the root: Cámara, where the root gathers it, with it chosen.
      const first = h.page.locator("#home-recent .home-row", { hasText: /^IMG_/ }).first();
      const name = await first.locator(".home-row-name").innerText();
      await first.click();
      await h.listed();
      await h.settle(300);
      const chosen = await h.page.locator('.photo-grid__cell[aria-selected="true"] > .sr-only').textContent();
      if (!chosen?.startsWith(`${name},`)) throw new Error(`Desde Inicio, Cámara debía elegir «${name}»: ${chosen}`);
      await h.shot("camara");
    },
  },
  {
    name: "inicio-cargando",
    title: "Inicio mientras lee la cuenta: formas grises donde irán sus datos",
    how: "Barra lateral → «Inicio», con home_overview sin contestar.",
    caveat: "El listado de la cuenta no acaba nunca a propósito; el espacio y la papelera sí llegan (get_quota).",
    dark: true,
    config: { delays: { home_overview: "never" } },
    async run(h) {
      await h.ready();
      await h.sidebar("Inicio", "home");
      await h.page.waitForSelector("#home:not(.hidden) .home-row.is-skeleton");
      await h.settle(200);
      if ((await h.page.locator("#home").getAttribute("aria-busy")) !== "true") throw new Error("Inicio debería estar aria-busy");
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "inicio-vacio",
    title: "Inicio de una cuenta sin archivos: qué hacer",
    how: "Barra lateral → «Inicio», con la cuenta y la papelera vacías.",
    config: { emptyAccount: true, emptyTrash: true, homeFolders: { used: 0, max: 10000, account: 0, trash: 0, at_least: false } },
    async run(h) {
      await h.ready();
      await h.sidebar("Inicio", "home");
      await h.page.waitForSelector("#home-recent-empty:not(.hidden)");
      await h.settle(200);
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "iconos",
    title: "Una carpeta como iconos: sus subcarpetas y archivos con su miniatura, su nombre y su tamaño",
    how: "Barra lateral → «Viajes» → «Iconos» en la barra; luego clic en un archivo, ⇧→ y clic derecho; luego «O2 Cloud».",
    caveat: "Miniaturas: degradados SVG del arnés en lugar de las fotos de O2.",
    dark: true,
    widths: [900],
    parts: {
      seleccion: "Dos elegidos (clic y ⇧→) y el menú del segundo",
      raiz: "La raíz también como iconos (se recuerda): sus carpetas y Cámara",
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.page.click('#layout-toggle button[data-layout="grid"]');
      await h.listed();
      if ((await h.page.locator('#layout-toggle button[data-layout="grid"]').getAttribute("aria-label")) !== "Iconos") {
        throw new Error("En una carpeta, el botón se llama «Iconos»");
      }
      if (!(await h.page.locator(".file-cell").count())) throw new Error("Viajes no está como iconos");
      await h.shot();
      await h.axe();
      if (!h.base) return;
      // A file (its subfolders come first), then the next one with ⇧→.
      const file = h.page.locator(".file-cell:not(.is-folder)").first();
      await file.click();
      await h.page.keyboard.press("Shift+ArrowRight");
      await h.settle(150);
      const chosen = h.page.locator('.file-cell[aria-selected="true"]');
      if ((await chosen.count()) !== 2) throw new Error(`⇧→ debía elegir dos: ${await chosen.count()}`);
      await chosen.nth(1).click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot("seleccion", { keepMouse: true });
      await h.page.keyboard.press("Escape");
      await h.sidebar("O2 Cloud", "files");
      if (!(await h.page.locator(".file-cell").count())) throw new Error("La raíz debía recordar «Iconos»");
      await h.shot("raiz");
    },
  },
  {
    name: "camara-agrupar",
    title: "Cámara por años o por días (Años, Meses, Días en la barra de la vista; se recuerda)",
    how: "Barra lateral → «Cámara» → «Años»; luego «Días»; luego «Momentos» y vuelta a «Cámara».",
    caveat: "Fotos: degradados del arnés.",
    dark: true,
    parts: { dias: "por días, recordado al volver a Cámara" },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      const pressed = () => h.page.locator('#camera-grouping button[aria-pressed="true"]').innerText();
      if ((await pressed()) !== "Meses") throw new Error(`Cámara va por meses de serie: ${await pressed()}`);
      await h.page.click('#camera-grouping button[data-grouping="years"]');
      await h.settle(200);
      const header = await h.page.locator(".photo-grid__canvas .photo-grid__title").first().innerText();
      if (!/^2026/.test(header)) throw new Error(`Por años, la cabecera es el año: «${header}»`);
      await h.shot();
      await h.axe();
      if (!h.base) return;
      await h.page.click('#camera-grouping button[data-grouping="days"]');
      await h.settle(200);
      await h.sidebar("Momentos", "photos");
      await h.sidebar("Cámara", "photos");
      if ((await pressed()) !== "Días") throw new Error(`Cámara debía recordar «Días»: ${await pressed()}`);
      const day = await h.page.locator(".photo-grid__canvas .photo-grid__title").first().innerText();
      if (!/^[A-ZÁÉÍÓÚ][a-záéíóú]+, \d+ de [a-z]+ de 2026/.test(day)) throw new Error(`Por días, la cabecera es el día: «${day}»`);
      await h.shot("dias");
    },
  },
  {
    name: "camara-vacia",
    title: "Cámara vacía: qué hay ahí y el botón para subir desde Fotos",
    how: "Cuenta sin fotos en la raíz → barra lateral → «Cámara».",
    config: { emptyCamera: true },
    dark: true,
    parts: { filtro: "un filtro sin coincidencias, con «Quitar el filtro»" },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      await h.page.waitForSelector("#empty-state:not(.hidden)");
      const action = await h.page.locator("#empty-action").innerText();
      if (action !== "Subir desde Fotos…") throw new Error(`Cámara vacía ofrece subir desde Fotos: «${action}»`);
      await h.shot();
      await h.axe();
      if (!h.base) return;
      await h.sidebar("Música", "library");
      await h.page.click("#search");
      await h.page.keyboard.type("zz", { delay: 20 });
      await h.settle();
      if ((await h.page.locator("#empty-action").innerText()) !== "Quitar el filtro") throw new Error("Un filtro sin nada ofrece quitarlo");
      await h.shot("filtro");
      await h.page.click("#empty-action");
      await h.settle();
      if (await h.page.locator("#search").inputValue()) throw new Error("«Quitar el filtro» vacía el buscador");
      if (await h.page.locator("#empty-state").isVisible()) throw new Error("Sin filtro, Música tiene canciones");
    },
  },
  {
    name: "abre-en-inicio",
    title: "La app abre en Inicio, marcado en la barra lateral; «O2 Cloud» lleva a la raíz",
    how: "Arrancar la app con sesión; luego «O2 Cloud» en la barra lateral.",
    parts: { raiz: "tras «O2 Cloud»: la raíz de la cuenta" },
    async run(h) {
      await h.ready({ home: true });
      await h.page.waitForSelector("#home:not(.hidden) .home-row:not(.is-skeleton)");
      const current = await h.page.evaluate(() => document.querySelector(".sidebar .place[aria-current]")?.dataset.key ?? "");
      if (current !== "home") throw new Error(`Al abrir, la barra lateral marca «${current}», no Inicio`);
      await h.settle(200);
      await h.shot();
      await h.page.locator('.sidebar .place[data-key="root"]').first().click();
      await h.listed();
      if (!(await h.page.locator("#home").evaluate((el) => el.classList.contains("hidden")))) throw new Error("«O2 Cloud» no sale de Inicio");
      if (!(await h.row("Viajes").isVisible())) throw new Error("«O2 Cloud» no lleva a la raíz");
      await h.shot("raiz");
    },
  },
  {
    name: "transferencias-sesion-ilegible",
    title: "Actividad: el llavero no deja leer la sesión; la cola en pausa, con el porqué y «Reanudar», sin el diálogo de login",
    how:
      "Arranque con la cola a medias y `status` fallando porque el llavero deniega la sesión (CLI 2.3.2+) → el aviso sale una vez, " +
      "no otra por cada carpeta abierta; la primera subida lo encuentra y el backend pausa la cola " +
      "(queue-changed con paused: \"session_unreadable\" y pause_reason), sin dar ninguna por fallida.",
    caveat:
      "«Reanudar» la sigue (aquí el arnés no la vuelve a pausar: no corre los trabajos). " +
      "El escenario falla si sale el diálogo de login, si el aviso se repite al abrir carpetas o si «Reanudar» no sigue la cola.",
    parts: { cerrado: "el panel cerrado: la llave y el punto ámbar en el botón, y el pie de la barra lateral" },
    config: { session: "unreadable", queue: UNREADABLE_QUEUE.waiting },
    async run(h) {
      await h.ready();
      const notices = () => h.page.locator(".toast.error", { hasText: "El llavero del sistema" }).count();
      if ((await notices()) !== 1) throw new Error(`el aviso del llavero sale ${await notices()} veces al arrancar, no una`);
      await closeToasts(h);
      // Cada carpeta abierta sin sesión vuelve a preguntar a `status`.
      await h.page.evaluate(() => {
        window.__toastsAdded = 0;
        new MutationObserver((records) => {
          for (const record of records) {
            for (const node of record.addedNodes) if (node.classList?.contains("toast")) window.__toastsAdded++;
          }
        }).observe(document.querySelector("#toast-container"), { childList: true });
      });
      await h.sidebar("Viajes", "files");
      await h.sidebar("Facturas 2025", "files");
      const asked = await h.page.evaluate(() => window.__harness.calls.filter((call) => call.cmd === "get_session_status").length);
      if (asked < 3) throw new Error(`se esperaba que abrir carpetas volviera a mirar la sesión (${asked} veces)`);
      if (await h.page.evaluate(() => window.__toastsAdded)) throw new Error("el aviso del llavero se repite al abrir cada carpeta");
      await openActivity(h);
      await h.page.evaluate((queue) => window.__harness.setQueue(queue), UNREADABLE_QUEUE.paused);
      await h.settle(300);
      await h.shot();
      await h.axe("#activity");
      if (await h.page.locator("#login-modal:not(.hidden)").count()) {
        throw new Error("el diálogo de login se ha abierto al pausarse la cola por el llavero");
      }
      if (!(await h.page.locator("#activity-totals").innerText()).includes("El llavero del sistema no ha dejado leer la sesión")) {
        throw new Error("Actividad no dice por qué está en pausa la cola");
      }
      if (h.base) {
        await h.page.click("#activity-close");
        await h.page.waitForSelector("#activity.hidden", { state: "attached" });
        await h.wait(200);
        await h.shot("cerrado");
        await openActivity(h);
      }
      await h.page.locator("#activity-pause", { hasText: "Reanudar" }).click();
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "queue_resume"));
      await h.page.waitForFunction(() => document.querySelector("#activity-totals")?.dataset.state === "");
      if (await h.page.evaluate(() => window.__harness.calls.some((call) => call.cmd === "login"))) throw new Error("«Reanudar» ha pedido un login");
    },
  },
  {
    name: "mover-carpeta",
    title:
      "«Mover a…» de una carpeta: se abre en la carpeta en la que está, sin poder entrar en ella ni moverla donde ya está; el " +
      "diálogo no cambia de alto al ir de una carpeta a otra",
    how: "«Viajes» → clic derecho en «Roma 2023» → «Mover a…»; luego «Lisboa 2024» y subir a la raíz por la ruta.",
    parts: { raiz: "tras subir a la raíz: «Viajes» se puede elegir, y el diálogo mide lo mismo" },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await contextMenu(h, "Roma 2023");
      await menuItem(h, "Mover a…");
      await h.page.waitForSelector("#move-list .move-item");
      await h.settle(200);
      const height = () => h.page.evaluate(() => document.querySelector("#move-modal .modal-card").getBoundingClientRect().height);
      const tall = await height();
      const at = await h.page.locator("#move-path .crumb.current").innerText();
      if (at !== "Viajes") throw new Error(`«Mover a…» debía abrirse en «Viajes»: ${at}`);
      const itself = h.page.locator("#move-list .move-item", { hasText: "Roma 2023" });
      if (!(await itself.isDisabled())) throw new Error("«Roma 2023» no debía ofrecerse como destino de sí misma");
      if (!(await h.page.locator("#move-ok").isDisabled())) throw new Error("«Mover» a donde ya está no debía poder pulsarse");
      await h.shot();
      await h.axe("#move-modal");
      await h.page.locator("#move-list .move-item", { hasText: "Lisboa 2024" }).click();
      await h.page.waitForFunction(() => document.querySelector("#move-ok").textContent.includes("Lisboa 2024"));
      await h.settle(200);
      if (await h.page.locator("#move-ok").isDisabled()) throw new Error("«Mover a «Lisboa 2024»» debía poder pulsarse");
      const empty = await height();
      await moveToRoot(h);
      await h.settle(200);
      const root = await height();
      if (Math.abs(empty - tall) > 0.5 || Math.abs(root - tall) > 0.5) {
        throw new Error(`el diálogo cambia de alto: ${tall} en «Viajes», ${empty} en «Lisboa 2024», ${root} en la raíz`);
      }
      if (await h.page.locator("#move-list .move-item", { hasText: "Viajes" }).isDisabled()) throw new Error("«Viajes» debía poder elegirse");
      await h.shot("raiz");
    },
  },
  {
    name: "mostrar-en-su-carpeta-guardado",
    title:
      "«Mostrar en su carpeta» cuando lo guardado de la carpeta no tiene el archivo: se vuelve a listar sola y el archivo sale " +
      "elegido, sin el aviso del listado guardado",
    how:
      "Barra lateral → «Recientes» → buscar «caldera» → clic derecho en la factura → «Mostrar en su carpeta». Después, clic " +
      "derecho en ella → «Copiar a…»: se abre en esa carpeta.",
    caveat:
      "El mock contesta el listado de «Casa» pedido por su ruta sin `fresh` como el que guardaba el backend (su subcarpeta, " +
      "ningún archivo y `stale`), y el pedido de nuevo, entero.",
    parts: { copiar: "«Copiar a…» desde la carpeta abierta por su ruta: en esa carpeta, con «Copiar» a ella" },
    config: { staleListings: ["/Casa"] },
    async run(h) {
      await h.ready();
      await h.sidebar("Recientes", "home");
      await h.page.locator("#search").fill("caldera");
      await h.settle(200);
      const row = h.page.locator("#file-list tr.row").first();
      const name = await row.locator(".name-text").innerText();
      const asked = await h.page.evaluate(() => window.__harness.calls.length);
      await row.click({ button: "right" });
      await h.page.locator("#menu .menu-item", { hasText: "Mostrar en su carpeta" }).click();
      await h.page.waitForFunction(
        (name) => [...document.querySelectorAll("#file-list tr.row.selected .name-text")].some((el) => el.textContent === name),
        name,
        { timeout: 15000 },
      );
      await h.listed();
      const chosen = await h.page.locator("#file-list tr.row.selected .name-text").allInnerTexts();
      if (chosen.length !== 1 || chosen[0] !== name) throw new Error(`«Mostrar en su carpeta» debía elegir «${name}»: ${chosen.join(", ")}`);
      const listings = await h.page.evaluate(
        (asked) => window.__harness.calls.slice(asked).filter((call) => call.cmd === "list_dir").map((call) => call.args),
        asked,
      );
      const byPath = listings.filter((args) => args.path === "/Casa" && args.folderId == null);
      if (byPath.length !== 2 || byPath[0].fresh || !byPath[1].fresh) {
        throw new Error(`se esperaba el listado guardado y otro pedido de nuevo: ${JSON.stringify(listings)}`);
      }
      if ((await h.page.locator("#warnings").innerText()).includes("último listado guardado")) {
        throw new Error("sigue el aviso del listado guardado tras listarla de nuevo");
      }
      await h.shot();
      if (!h.base) return;
      // Abierta por su ruta (sin su ID): «Copiar a…» la busca en la raíz y copia a ella por su ID.
      await h.row(name).click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await menuItem(h, "Copiar a…");
      await h.page.waitForFunction(() => document.querySelector("#move-ok")?.textContent.includes("«Casa»"));
      await h.settle(200);
      if (await h.page.locator("#move-ok").isDisabled()) throw new Error("«Copiar» a su propia carpeta debía poder pulsarse («(copia)»)");
      await h.shot("copiar");
      await h.page.click("#move-ok");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "copy_entries"));
      const to = await h.page.evaluate(() => window.__harness.calls.find((call) => call.cmd === "copy_entries").args.to);
      if (to !== folderAt("/Casa").id) throw new Error(`se copió a ${to}, no a «Casa» por su ID`);
    },
  },
  {
    name: "sesion-web-caducada-sola",
    title: "La sesión web caduca con la app abierta y sin usar: Ajustes y la ventana lo dicen, sin el diálogo de login",
    how:
      "Arranque con sesión → ⚙ (sección Sesión) → el backend avisa de que el `status` que manda para mantener viva la sesión web " +
      "la ha encontrado caducada (`session-ended`, keep_alive.rs), sin los servicios del CLI (como si no hubiera podido leerlos).",
    caveat:
      "El diálogo de login no se abre solo: lo pide lo siguiente que se haga. El escenario falla si sale, si la app vuelve a pedir " +
      "`status`, si Ajustes o la ventana siguen con sesión, o si el login ya no ofrece Movistar Cloud.",
    parts: { cerrado: "Ajustes cerrado: la ventana sin sesión" },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await settingsMeasured(h);
      await h.page.evaluate(() => document.querySelector("#settings-session").scrollIntoView({ block: "center" }));
      const asked = await h.page.evaluate(() => window.__harness.calls.length);
      await h.emit("session-ended", {
        logged_in: false,
        raw: "",
        phone: "+34600000000",
        since: "2026-12-07T08:12:00Z",
        session: "expired",
        renews_silently: false,
        login: "web",
        stored: "keychain",
        profile: null,
        storage: null,
        service: "o2",
        services: [],
      });
      await h.settle(200);
      await h.shot();
      const seen = await h.page.evaluate((asked) => ({
        session: document.body.dataset.session,
        settings: document.querySelector("#settings-session").textContent,
        login: !document.querySelector("#settings-login").classList.contains("hidden"),
        logout: !document.querySelector("#settings-logout").classList.contains("hidden"),
        modal: !document.querySelector("#login-modal").classList.contains("hidden"),
        status: window.__harness.calls.slice(asked).filter((call) => call.cmd === "get_session_status").length,
      }), asked);
      if (seen.modal) throw new Error("el diálogo de login se ha abierto solo al caducar la sesión sin usarla");
      if (seen.status) throw new Error(`la app ha vuelto a pedir status (${seen.status}) en vez de usar el del aviso`);
      if (seen.session !== "out" || !seen.settings.includes("No hay sesión") || !seen.login || seen.logout) {
        throw new Error(`la ventana o Ajustes siguen con sesión: ${JSON.stringify(seen)}`);
      }
      if (!h.base) return;
      await h.page.click("#settings-close");
      await h.page.waitForSelector("#settings-modal.hidden", { state: "attached" });
      await h.settle(200);
      await h.shot("cerrado");
      // Lo siguiente pide el login, que sigue ofreciendo Movistar Cloud.
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await h.page.click("#settings-login");
      await h.page.waitForSelector("#login-modal:not(.hidden)");
      if (await h.page.locator("#login-service.hidden").count()) {
        throw new Error("tras el aviso, el diálogo de login ya no ofrece Movistar Cloud");
      }
    },
  },
  {
    name: "menu-subir-inicio",
    title: "Menú «Subir» en Inicio: lo mismo que en una carpeta, todo a la raíz",
    how: "Inicio → botón «Subir». Comprueba también Recientes, Música, Documentos y Cámara, y el menú del fondo de la lista.",
    async run(h) {
      await h.ready();
      const uploads = ["Archivos…", "Carpeta…", "Carpeta como .zip…", "Sincronizar carpeta…", "Desde Fotos…"];
      const labels = () => h.page.locator("#menu:not(.hidden) .menu-item .menu-label").allInnerTexts();
      const subir = async () => {
        await h.page.click("#upload-btn");
        await h.page.waitForSelector("#menu:not(.hidden)");
        const shown = await labels();
        await h.page.keyboard.press("Escape");
        await h.page.waitForSelector("#menu.hidden", { state: "attached" });
        return shown;
      };
      // The views that are no folder: every upload of a folder, none of its «Nueva carpeta…»
      // but in Cámara (which made it in the root before).
      for (const [view, section, newFolder] of [
        ["Recientes", "home", false],
        ["Música", "library", false],
        ["Documentos", "library", false],
        ["Cámara", "photos", true],
      ]) {
        await h.sidebar(view, section);
        const shown = await subir();
        const expected = newFolder ? [...uploads, "Nueva carpeta…"] : uploads;
        if (shown.join("|") !== expected.join("|")) throw new Error(`«Subir» en ${view}: ${shown.join(", ")}`);
        // The list's background menu offers the same uploads (Cámara's grid has none).
        if (view === "Cámara") continue;
        await h.page.evaluate(() => {
          const wrap = document.querySelector("#table-wrap");
          const box = wrap.getBoundingClientRect();
          wrap.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: box.left + 40, clientY: box.bottom - 40 }));
        });
        await h.page.waitForSelector("#menu:not(.hidden)");
        const background = await labels();
        await h.page.keyboard.press("Escape");
        const wanted = ["Subir archivos…", "Subir carpeta…", "Subir carpeta como .zip…", "Sincronizar carpeta…", "Subir desde Fotos…", "Recargar"];
        if (background.join("|") !== wanted.join("|")) throw new Error(`El fondo de ${view}: ${background.join(", ")}`);
      }
      await h.sidebar("Inicio", "home");
      await h.page.click("#upload-btn");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.wait(150);
      await h.shot();
      const shown = await labels();
      if (shown.join("|") !== uploads.join("|")) throw new Error(`«Subir» en Inicio: ${shown.join(", ")}`);
    },
  },
  {
    name: "copiar-carpeta",
    title: "«Copiar a…» de una carpeta: `cp -r` en O2; en su propia carpeta se llamará «Viajes (copia)»",
    how: "«O2 Cloud» → clic derecho en «Viajes» → «Copiar a…». Luego «Copiar a O2 Cloud».",
    async run(h) {
      await h.ready();
      await contextMenu(h, "Viajes");
      await menuItem(h, "Copiar a…");
      await h.page.waitForSelector("#move-modal:not(.hidden)");
      await h.page.waitForFunction(() => document.querySelector("#move-ok")?.textContent.includes("O2 Cloud"));
      await h.settle(200);
      if (await h.page.locator("#move-ok").isDisabled()) throw new Error("«Copiar» a la raíz (su propia carpeta) debía poder pulsarse");
      await h.shot();
      await h.axe("#move-modal");
      await h.page.click("#move-ok");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "copy_entries"));
      const copied = await h.page.evaluate(() =>
        window.__harness.calls.find((call) => call.cmd === "copy_entries").args.entries,
      );
      const folder = copied?.[0];
      if (!folder?.folder || !folder.same_folder || folder.id !== folderAt("/Viajes").id) {
        throw new Error(`«Copiar a…» debía copiar la carpeta como «(copia)»: ${JSON.stringify(copied)}`);
      }
    },
  },
  {
    name: "buscar-con-filtros",
    title: "Búsqueda en toda la cuenta con filtros de `find`: tipo, tamaño y fechas en un diálogo",
    how: "Arranque → buscar «IMG» con Intro → «Filtros…» → tipo «Fotos», tamaño mínimo «1M» → «Aplicar filtros».",
    async run(h) {
      await h.ready();
      await search(h, "IMG");
      await h.listed();
      await h.page.waitForSelector("#search-filters-btn:not(.hidden)");
      await h.page.click("#search-filters-btn");
      await h.page.waitForSelector("#search-filters-modal:not(.hidden)");
      await h.page.selectOption("#search-filter-type", "photo");
      await h.page.fill("#search-filter-min-size", "1M");
      await h.settle(150);
      await h.shot("modal");
      await h.axe("#search-filters-modal");
      await h.page.click("#search-filters-ok");
      await h.listed();
      const asked = await h.page.evaluate(() => {
        const calls = window.__harness.calls.filter((call) => call.cmd === "search_account");
        return calls.at(-1)?.args?.filters;
      });
      if (asked?.types?.[0] !== "photo" || asked?.min_size !== "1M") {
        throw new Error(`La búsqueda no llevaba los filtros: ${JSON.stringify(asked)}`);
      }
      await h.shot();
    },
  },
  {
    name: "descargar-espejo",
    title: "Descargar una carpeta como espejo de O2: `--update --delete`, con la vista previa de `--dry-run`",
    how: "«O2 Cloud» → «Viajes» → «Descargar» → «Espejo: actualizar y quitar lo que ya no está» → «Elegir carpeta…» → «Descargar».",
    config: { openPath: "/Users/usuario/Downloads" },
    async run(h) {
      await h.ready();
      await h.row("Viajes").click();
      await h.page.click("#selection-download");
      await h.page.waitForSelector("#download-modal:not(.hidden)");
      await h.page.check('input[name="download-mode"][value="mirror"]');
      await h.settle(150);
      await h.shot();
      await h.axe("#download-modal");
      await h.page.click("#download-submit");
      await h.page.waitForSelector("#download-plan:not(.hidden)");
      await h.settle(200);
      const plan = await h.page.locator("#download-plan").innerText();
      if (!/Se descargarán/.test(plan) || !/\.o2cloud-trash/.test(plan)) {
        throw new Error(`La vista previa no dice qué se descargaría y qué se apartaría: ${plan}`);
      }
      await h.shot("vista-previa");
      await h.page.click("#download-submit");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "queue_add"));
      const job = await h.page.evaluate(() => window.__harness.calls.find((call) => call.cmd === "queue_add").args.jobs[0]);
      if (job?.spec?.kind !== "download_folder" || !job.spec.update || !job.spec.delete) {
        throw new Error(`El trabajo no es un espejo: ${JSON.stringify(job)}`);
      }
    },
  },
  {
    name: "descargar-grupo",
    title: "Descargar todo un grupo de O2 (un momento, lugar, persona o álbum) con `download-dir --label`",
    how: "«Momentos» → «Lisboa» → «Descargar todo…» → «Elegir carpeta…» → «Descargar».",
    config: { openPath: "/Users/usuario/Downloads" },
    async run(h) {
      await h.ready();
      await h.sidebar("Momentos", "photos");
      await h.page.locator("#cards .card", { hasText: "Lisboa" }).first().click();
      await h.listed();
      await h.page.click("#download-label-btn");
      await h.page.waitForSelector("#download-modal:not(.hidden)");
      await h.settle(150);
      await h.shot();
      await h.axe("#download-modal");
      await h.page.click("#download-submit");
      await h.page.waitForSelector("#download-plan:not(.hidden)");
      await h.settle(200);
      await h.shot("vista-previa");
      await h.page.click("#download-submit");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "queue_add"));
      const job = await h.page.evaluate(() => window.__harness.calls.find((call) => call.cmd === "queue_add").args.jobs[0]);
      if (job?.spec?.kind !== "download_label" || job.spec.label !== String(FIXTURE.labels.moments.find((m) => m.name === "Lisboa").id)) {
        throw new Error(`El trabajo no descarga la etiqueta: ${JSON.stringify(job)}`);
      }
    },
  },
  {
    name: "reproductor-a-continuacion",
    title: "Reproductor: «A continuación» abierto, con una canción y un álbum añadidos; después, lo que sigue de la lista",
    dark: true,
    how:
      "Música → «▶ Reproducir»; clic derecho en «Faro» → «Añadir a «A continuación»»; «Álbumes» → clic derecho en «Norte» → " +
      "«Reproducir a continuación»; botón «A continuación» del reproductor.",
    caveat: "El audio es el WAV de silencio del arnés, quieto (velocidad 0).",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await startFrozen(h);
      await contextMenu(h, "Faro");
      await menuItem(h, "Añadir a «A continuación»");
      await h.page.click('#music-toggle button[data-view="albums"]');
      await h.settle();
      await h.page.locator(".album-cell", { hasText: "Norte" }).first().click({ button: "right" });
      await h.page.waitForSelector("#menu:not(.hidden)");
      await menuItem(h, "Reproducir a continuación");
      await h.page.waitForFunction(() => document.querySelectorAll("#player-queue-list li").length === 0 && /7 canciones/.test(document.querySelector("#player-queue-btn").getAttribute("aria-label")));
      await closeToasts(h);
      await h.page.click("#player-queue-btn");
      await h.page.waitForSelector("#player-queue:not(.hidden)");
      await h.settle(200);
      const queue = () => h.page.$$eval("#player-queue-list li .player-queue-song span:first-child", (spans) => spans.map((s) => s.textContent));
      const first = await queue();
      if (first.length !== 7 || first[0] !== "Niebla" || first[5] !== "Invierno" || first[6] !== "Faro") {
        throw new Error(`«A continuación» no tiene el álbum antes que la canción: ${first.join(", ")}`);
      }
      if ((await h.page.getAttribute("#player-queue-btn", "aria-expanded")) !== "true") throw new Error("El botón no dice que está abierto");
      await h.shot();
      await h.axe("#player");
      // Bajar «Niebla»: la segunda; el foco sigue en su botón.
      await h.page.click('#player-queue-list button[aria-label="Bajar «Niebla»"]');
      const moved = await queue();
      if (moved[0] !== "Montaña" || moved[1] !== "Niebla") throw new Error(`Bajar no la movió: ${moved.join(", ")}`);
      const focus = await h.page.evaluate(() => document.activeElement?.getAttribute("aria-label"));
      if (focus !== "Bajar «Niebla»") throw new Error(`El foco no siguió a la canción movida: ${focus}`);
      // Quitar «Faro»: quedan 6, y el foco en la lista.
      await h.page.click('#player-queue-list button[aria-label="Quitar «Faro»"]');
      const removed = await queue();
      if (removed.length !== 6 || removed.includes("Faro")) throw new Error(`Quitar no la quitó: ${removed.join(", ")}`);
      if (!(await h.page.evaluate(() => document.querySelector("#player-queue").contains(document.activeElement)))) {
        throw new Error("El foco salió del panel al quitar una canción");
      }
      // «Siguiente»: suena la primera de la cola, y sale de ella.
      await h.page.click("#player-next");
      await h.page.waitForFunction(() => document.querySelector("#player-title").textContent === "Montaña");
      if ((await queue()).length !== 5) throw new Error("La canción que suena sigue en «A continuación»");
      // Esc lo cierra, con el foco de vuelta en su botón.
      await h.page.focus('#player-queue-list button[aria-label^="Quitar"]');
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#player-queue.hidden", { state: "attached" });
      if ((await h.page.evaluate(() => document.activeElement?.id)) !== "player-queue-btn") throw new Error("Esc no devolvió el foco al botón");
      // Vaciar.
      await h.page.click("#player-queue-btn");
      await h.page.click("#player-queue-clear");
      if ((await queue()).length !== 0 || !(await h.page.isVisible("#player-queue-empty"))) throw new Error("Vaciar no la vació");
    },
  },
  {
    name: "reproductor-modos",
    title: "Reproductor con aleatorio y «repetir esta canción» activados y el volumen al 40 %; después de cerrar y abrir la app, en pausa donde estaba",
    how:
      "Música → «▶ Reproducir»; los botones de aleatorio y repetir (dos veces) y el volumen; la barra espaciadora; la ventana " +
      "cargada otra vez (como al volver a abrir la app).",
    caveat: "El audio es el WAV de silencio del arnés, quieto (velocidad 0). Recargar la página hace de cerrar y abrir la app.",
    parts: { restaurado: "la app abierta otra vez: la misma canción, en pausa en 1:04, con su cola y sus modos" },
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await startFrozen(h);
      const audio = () =>
        h.page.evaluate(() => {
          const a = document.querySelector("#player-audio");
          return { paused: a.paused, volume: a.volume, muted: a.muted, time: a.currentTime, track: a.dataset.track };
        });
      // Aleatorio y repetir: estado visible y guardado.
      await h.page.click("#player-shuffle");
      await h.page.click("#player-repeat");
      if ((await h.page.getAttribute("#player-repeat", "aria-label")) !== "Repetir: la lista") throw new Error("Repetir no pasó a la lista");
      await h.page.click("#player-repeat");
      const modes = await h.page.evaluate(() => ({
        shuffle: document.querySelector("#player-shuffle").getAttribute("aria-pressed"),
        repeat: document.querySelector("#player-repeat").getAttribute("aria-label"),
        pressed: document.querySelector("#player-repeat").getAttribute("aria-pressed"),
        icon: document.querySelector("#player-repeat").dataset.icon,
        kept: JSON.parse(localStorage.getItem("o2cloud.player")),
      }));
      if (modes.shuffle !== "true" || modes.repeat !== "Repetir: esta canción" || modes.pressed !== "true" || modes.icon !== "repeat-1") {
        throw new Error(`Los modos no se ven: ${JSON.stringify(modes)}`);
      }
      if (!modes.kept?.shuffle || modes.kept.repeat !== "one") throw new Error(`Los modos no se guardaron: ${JSON.stringify(modes.kept)}`);
      // Volumen al 40 % y silenciar.
      await h.page.locator("#player-volume").fill("40");
      if ((await audio()).volume !== 0.4) throw new Error("El volumen no llega al audio");
      await h.page.click("#player-mute");
      if (!(await audio()).muted || (await h.page.getAttribute("#player-mute", "aria-pressed")) !== "true") throw new Error("Silenciar no silencia");
      await h.page.click("#player-mute");
      // Espacio: en la lista (una canción seleccionada) pausa y sigue.
      await h.row("Azotea").click();
      await h.page.keyboard.press("Space");
      if (!(await audio()).paused) throw new Error("Espacio en la lista no pausó la música");
      await h.page.keyboard.press("Space");
      await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused);
      // En un botón, Espacio es del botón (aleatorio), no de la música.
      await h.page.focus("#player-shuffle");
      await h.page.keyboard.press("Space");
      if ((await audio()).paused || (await h.page.getAttribute("#player-shuffle", "aria-pressed")) !== "false") {
        throw new Error("Espacio en un botón tocó la música en lugar del botón");
      }
      await h.page.keyboard.press("Space");
      // En el buscador se escribe.
      await h.page.focus("#search");
      await h.page.keyboard.press("Space");
      if ((await audio()).paused) throw new Error("Espacio en el buscador pausó la música");
      await h.page.keyboard.press("Escape");
      // Con un menú abierto, nada.
      await contextMenu(h, "Azotea");
      await h.page.keyboard.press("Space");
      if ((await audio()).paused) throw new Error("Espacio con un menú abierto pausó la música");
      await h.page.keyboard.press("Escape");
      // Con una foto seleccionada, Espacio es su vista previa, como siempre.
      await h.sidebar("Viajes", "files");
      await h.page.locator("#file-list tr.row").filter({ hasText: /\.jpe?g/i }).first().click();
      await h.page.keyboard.press("Space");
      await h.page.waitForSelector("#viewer:not(.hidden)");
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#viewer.hidden", { state: "attached" });
      await h.sidebar("Música", "library");
      // Una canción en la cola, para ver que vuelve.
      await contextMenu(h, "Neón");
      await menuItem(h, "Añadir a «A continuación»");
      await closeToasts(h);
      await h.settle(300);
      await h.shot();
      await h.axe("#player");
      const before = await audio();
      const title = await h.page.textContent("#player-title");
      // Lo guardado mientras suena: canción, posición, cola.
      await h.page.evaluate(() => window.dispatchEvent(new Event("pagehide")));
      await h.page.reload();
      await h.ready();
      await h.page.waitForSelector("#player:not(.hidden)", { timeout: 10000 });
      await h.page.waitForFunction(() => document.querySelector("#player-audio").readyState >= 1 && document.querySelector("#player-audio").currentTime > 60, null, { timeout: 10000 });
      const after = await audio();
      const restored = await h.page.evaluate(() => ({
        title: document.querySelector("#player-title").textContent,
        queue: document.querySelector("#player-queue-btn").getAttribute("aria-label"),
        button: document.querySelector("#player-toggle").getAttribute("aria-label"),
        shuffle: document.querySelector("#player-shuffle").getAttribute("aria-pressed"),
        repeat: document.querySelector("#player-repeat").getAttribute("aria-label"),
        volume: document.querySelector("#player-volume").value,
      }));
      if (!after.paused || restored.button !== "Reproducir") throw new Error("Al volver a abrir, la música sonó sola");
      if (restored.title !== title || after.track !== before.track || Math.floor(after.time) !== 64) {
        throw new Error(`No volvió a la misma canción y posición: ${JSON.stringify({ title, restored, before, after })}`);
      }
      if (!/1 canción/.test(restored.queue) || restored.shuffle !== "true" || restored.repeat !== "Repetir: esta canción" || restored.volume !== "40") {
        throw new Error(`No volvieron la cola o los modos: ${JSON.stringify(restored)}`);
      }
      await h.settle(300);
      await h.shot("restaurado");
      // Cerrar el reproductor lo olvida.
      await h.page.click("#player-close");
      if (await h.page.evaluate(() => localStorage.getItem("o2cloud.playback"))) throw new Error("Cerrar el reproductor no olvidó lo que sonaba");
    },
  },
  {
    name: "reproductor-siguiente-precargada",
    title: "La siguiente canción se carga antes de que acabe la que suena, y entra sin esperar (una sola vez)",
    how: "Música → «▶ Reproducir»; el arnés salta a los últimos segundos de la canción.",
    caveat: "El audio es el WAV de silencio del arnés (3:50). No se ve ninguna diferencia: la captura es la de la segunda canción.",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click("#play-music-btn");
      await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused && document.querySelector("#player-audio").readyState >= 1, null, { timeout: 10000 });
      const first = await h.page.evaluate(() => {
        const a = document.querySelector("#player-audio");
        a.dataset.harnessFirst = "1";
        window.__titles = [];
        new MutationObserver(() => window.__titles.push(document.querySelector("#player-title").textContent)).observe(
          document.querySelector("#player-title"),
          { childList: true, characterData: true, subtree: true },
        );
        return { title: document.querySelector("#player-title").textContent, track: a.dataset.track };
      });
      // A 20 s del final: la siguiente empieza a cargarse en el otro.
      await h.page.evaluate(() => {
        const a = document.querySelector("#player-audio");
        a.currentTime = a.duration - 20;
      });
      await h.page.waitForFunction(() => {
        const next = document.querySelector("#player-audio-next");
        return !!next.dataset.track && !!next.getAttribute("src");
      }, null, { timeout: 10000 });
      const ahead = await h.page.evaluate(() => document.querySelector("#player-audio-next").dataset.track);
      // Al final: entra la cargada, en el otro elemento, una vez.
      await h.page.evaluate(() => {
        const a = document.querySelector("#player-audio");
        a.currentTime = a.duration - 0.3;
      });
      await h.page.waitForFunction((track) => document.querySelector("#player-audio").dataset.track === track, ahead, { timeout: 10000 });
      await h.wait(1500);
      const now = await h.page.evaluate(() => {
        const a = document.querySelector("#player-audio");
        return { swapped: !a.dataset.harnessFirst, paused: a.paused, titles: window.__titles, title: document.querySelector("#player-title").textContent };
      });
      if (!now.swapped) throw new Error("La siguiente no entró desde el elemento que la cargó antes");
      if (now.paused) throw new Error("La siguiente no sonó");
      if (now.titles.length !== 1 || now.title === first.title) throw new Error(`Avanzó más de una vez o ninguna: ${JSON.stringify(now.titles)}`);
      // Repetir esta canción: al acabar, la misma otra vez.
      await h.page.click("#player-repeat");
      await h.page.click("#player-repeat");
      await h.page.evaluate(() => {
        const a = document.querySelector("#player-audio");
        a.currentTime = a.duration - 0.3;
      });
      await h.page.waitForFunction(() => document.querySelector("#player-audio").currentTime < 5 && !document.querySelector("#player-audio").paused, null, { timeout: 10000 });
      const again = await h.page.evaluate(() => window.__titles.length);
      if (again !== 1) throw new Error("Repetir esta canción pasó a otra");
      await h.page.evaluate(() => {
        const a = document.querySelector("#player-audio");
        a.playbackRate = 0;
      });
      await h.page.evaluate(() => new Promise((resolve) => {
        const a = document.querySelector("#player-audio");
        a.addEventListener("seeked", resolve, { once: true });
        a.currentTime = 64;
      }));
      await h.settle(300);
      await h.shot();
    },
  },
  {
    name: "listado-guardado-se-renueva",
    title:
      "Una carpeta con listado guardado (de antes de subir, mover o renombrar) se pide sola de nuevo y se actualiza, sin " +
      "«Recargar» y sin aviso; si falla, queda el aviso",
    how:
      "«Casa» (su listado guardado no tiene el último archivo) → se actualiza sola. «Recetas» (se pide de nuevo y falla) → " +
      "el aviso del listado guardado con lo que falló. Volver a «Recetas» enseguida: el aviso, sin pedirlo otra vez. " +
      "«Coche» abierta y dejada a los pocos instantes: no se pide.",
    caveat:
      "El mock contesta el listado de esas carpetas sin `fresh` como el que guardaba el backend (sin su último archivo y con " +
      "`stale`) hasta que se pide con `fresh`. El escenario falla si «Casa» no gana su archivo sin pulsar «Recargar», si el " +
      "aviso sale mientras se actualiza o después, si se piden listados de más, o si un fallo de fondo sale como error.",
    config: { savedListings: ["/Casa", "/Recetas", "/Coche"], freshFails: ["/Recetas"] },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      const listCalls = (since, folder) =>
        h.page.evaluate(
          ([since, folder]) =>
            window.__harness.calls
              .slice(since)
              .filter((call) => call.cmd === "list_dir" && call.args.path === folder)
              .map((call) => (call.args.fresh ? "fresh" : "saved")),
          [since, folder],
        );
      const mark = () => h.page.evaluate(() => window.__harness.calls.length);
      const rows = () => h.page.locator("#file-list tr.row .name-text").allInnerTexts();
      const warnings = () => h.page.locator("#warnings").innerText();
      const SAVED = "último listado guardado";

      // Casa: lo guardado no tiene «Manual lavadora.pdf»; sale solo, y sin aviso.
      let since = await mark();
      await h.row("Casa").dblclick();
      await h.page.waitForFunction(() => document.querySelector("#file-list tr.row .name-text")?.textContent && !document.querySelector("#refresh-line").classList.contains("hidden"));
      if ((await rows()).includes("Manual lavadora.pdf")) throw new Error("«Casa» debía empezar con el listado guardado, sin su último archivo");
      if ((await warnings()).includes(SAVED)) throw new Error("El aviso del listado guardado sale mientras se actualiza");
      await h.shot("guardado");
      await h.listed();
      if (!(await rows()).includes("Manual lavadora.pdf")) throw new Error("«Casa» no se ha actualizado sola");
      if ((await warnings()).includes(SAVED)) throw new Error("«Casa» sigue con el aviso del listado guardado");
      let asked = await listCalls(since, "/Casa");
      if (asked.join() !== "saved,fresh") throw new Error(`«Casa»: se esperaba un listado guardado y otro de nuevo, y se pidió ${asked.join()}`);
      await h.shot("al-dia");
      await h.axe();

      // Volver a «Casa»: lo pedido de nuevo ya está guardado, no se pide más.
      await h.page.click("#back-btn");
      await h.listed();
      since = await mark();
      await h.row("Casa").dblclick();
      await h.listed();
      await h.page.waitForTimeout(2200);
      asked = await listCalls(since, "/Casa");
      if (asked.join() !== "saved") throw new Error(`«Casa» ya al día no debía pedirse otra vez: ${asked.join()}`);

      // Recetas: se pide de nuevo y falla; lo guardado sigue, con el aviso y lo que falló, sin ventana de error.
      await h.page.click("#back-btn");
      await h.listed();
      await closeToasts(h);
      since = await mark();
      await h.row("Recetas").dblclick();
      await h.listed();
      asked = await listCalls(since, "/Recetas");
      if (asked.join() !== "saved,fresh") throw new Error(`«Recetas»: se esperaba un listado guardado y otro de nuevo, y se pidió ${asked.join()}`);
      if (await h.page.locator(".toast.error").count()) throw new Error("Un fallo al actualizar solo debía salir en los avisos de la lista");
      let said = await warnings();
      if (!said.includes("no se ha podido actualizar") || !said.includes("Comprueba la conexión")) {
        throw new Error(`«Recetas» debía decir que no se ha podido actualizar y por qué: ${said}`);
      }
      if ((await rows()).includes("Pan casero.mp4")) throw new Error("«Recetas» debía seguir con lo guardado");
      await h.shot("fallo");
      await h.axe();

      // Otra vez enseguida: el aviso de siempre, sin pedirlo de nuevo.
      await h.page.click("#back-btn");
      await h.listed();
      since = await mark();
      await h.row("Recetas").dblclick();
      await h.listed();
      await h.page.waitForTimeout(2200);
      asked = await listCalls(since, "/Recetas");
      if (asked.join() !== "saved") throw new Error(`«Recetas» no debía pedirse otra vez tan pronto: ${asked.join()}`);
      said = await warnings();
      if (!said.includes(SAVED) || !said.includes("Pulsa Recargar")) throw new Error(`«Recetas» debía decir que es un listado guardado: ${said}`);
      await h.shot("aviso");

      // Una carpeta que se deja a los pocos instantes no se pide: solo la que se queda a la vista.
      await h.page.click("#back-btn");
      await h.listed();
      since = await mark();
      await h.row("Coche").dblclick();
      await h.page.waitForSelector("#file-list tr.row");
      await h.page.click("#back-btn");
      await h.page.waitForTimeout(2600);
      asked = await listCalls(since, "/Coche");
      if (asked.join() !== "saved") throw new Error(`«Coche», dejada enseguida, no debía pedirse de nuevo: ${asked.join()}`);
    },
  },
  {
    name: "visor-pdf-entero",
    title: "Un PDF en el visor se lee entero (con el lector del sistema), no solo su primera página; los que se pasan de largo no se piden",
    how:
      "«Facturas 2025» → «Factura agua T1.pdf» → Espacio: su primera página y «Cargando el PDF entero…»; llega y se ve el PDF. → dos " +
      "veces seguidas (pasa por «T2» y para en «Factura gas invierno.pdf»); ← dos veces, a la primera.",
    caveat:
      "El mock contesta `viewer_pdf` con un PDF de tres páginas inventado, y lo enseña el lector de Chrome headless (el de la app " +
      "es el del sistema: PDFKit en macOS, el de Edge en Windows, ninguno en WebKitGTK). El escenario falla si se piden más PDF " +
      "de los que se leen o si uno ya leído se vuelve a pedir.",
    config: { pdfDelay: 600 },
    async run(h) {
      await h.ready();
      await h.sidebar("Facturas 2025", "files");
      await h.row("Factura agua T1.pdf").click();
      const mark = () => h.page.evaluate(() => window.__harness.calls.length);
      const pdfCalls = (since) =>
        h.page.evaluate((since) => window.__harness.calls.slice(since).filter((call) => call.cmd === "viewer_pdf").map((call) => call.args), since);
      const note = () => h.page.locator("#viewer-note").innerText();
      const since = await mark();
      await h.page.keyboard.press(" ");
      await h.page.waitForSelector("#viewer:not(.hidden)");
      await h.page.waitForFunction(() => !document.querySelector("#viewer-image").classList.contains("hidden"));
      if (!(await note()).includes("Cargando el PDF entero")) throw new Error(`La nota debía decir que carga el PDF entero: ${await note()}`);
      await h.settle(100);
      await h.shot("cargando");
      await h.page.waitForSelector("#viewer-pdf", { timeout: 8000 });
      await h.settle(400);
      const frame = await h.page.evaluate(() => {
        const el = document.querySelector("#viewer-pdf");
        return { src: el.getAttribute("src"), title: el.title, image: document.querySelector("#viewer-image").classList.contains("hidden") };
      });
      if (!frame.src.startsWith("blob:")) throw new Error(`El PDF debía mostrarse desde un blob: ${frame.src}`);
      if (!frame.image) throw new Error("La primera página sigue a la vista con el PDF entero");
      if (!frame.title.includes("Factura agua T1.pdf")) throw new Error(`El marco no dice qué PDF es: ${frame.title}`);
      if (!(await note()).includes("El PDF entero")) throw new Error(`La nota debía decir que es el PDF entero: ${await note()}`);
      let asked = await pdfCalls(since);
      if (asked.length !== 1 || typeof asked[0].id !== "number" || !(asked[0].size > 0)) {
        throw new Error(`Se esperaba un solo PDF pedido, con su ID y su tamaño: ${JSON.stringify(asked)}`);
      }
      await h.shot();
      await h.axe("#viewer");

      // Pasar de largo: «T2» no se pide; «Factura gas invierno.pdf», donde se para, sí.
      await h.page.keyboard.press("ArrowRight");
      await h.page.waitForTimeout(100);
      await h.page.keyboard.press("ArrowRight");
      await h.page.waitForSelector("#viewer-pdf", { timeout: 8000 });
      await h.page.waitForFunction(() => document.querySelector("#viewer-title").textContent === "Factura gas invierno.pdf");
      await h.page.waitForFunction(() => document.querySelector("#viewer-note").textContent.includes("El PDF entero"), null, { timeout: 8000 });
      asked = await pdfCalls(since);
      if (asked.length !== 2) throw new Error(`«T2», que se pasó de largo, no debía pedirse: ${JSON.stringify(asked)}`);

      // Volver a «T1»: ya leído, no se pide otra vez y sale sin esperar.
      await h.page.keyboard.press("ArrowLeft");
      await h.page.keyboard.press("ArrowLeft");
      await h.page.waitForFunction(() => document.querySelector("#viewer-title").textContent === "Factura agua T1.pdf");
      await h.page.waitForSelector("#viewer-pdf", { timeout: 4000 });
      await h.page.waitForTimeout(900);
      asked = await pdfCalls(since);
      if (asked.length !== 2) throw new Error(`«T1» ya leído no debía pedirse otra vez: ${JSON.stringify(asked)}`);

      await h.page.keyboard.press("Escape");
      if (await h.page.locator("#viewer-pdf").count()) throw new Error("El PDF sigue en la ventana tras cerrar el visor");
    },
  },
  {
    name: "visor-pdf-no-se-lee",
    title: "Un PDF que no se consigue leer entero: se queda su primera página, y la nota dice que no se ha podido y qué hacer",
    how: "«Facturas 2025» → «Factura agua T1.pdf» → Espacio (el servicio no contesta cuando se pide el PDF entero).",
    config: { pdfFails: ["Factura agua T1.pdf"] },
    async run(h) {
      await h.ready();
      await h.sidebar("Facturas 2025", "files");
      await h.row("Factura agua T1.pdf").click();
      await h.page.keyboard.press(" ");
      await h.page.waitForSelector("#viewer:not(.hidden)");
      await h.page.waitForFunction(() => document.querySelector("#viewer-note").textContent.includes("No se ha podido"), null, { timeout: 8000 });
      const state = await h.page.evaluate(() => ({
        note: document.querySelector("#viewer-note").textContent,
        frame: !!document.querySelector("#viewer-pdf"),
        image: !document.querySelector("#viewer-image").classList.contains("hidden"),
        toasts: document.querySelectorAll(".toast.error").length,
      }));
      if (state.frame || !state.image) throw new Error(`Debía quedarse la primera página: ${JSON.stringify(state)}`);
      if (!state.note.includes("el servicio no contesta") || !state.note.includes("Descárgalo")) throw new Error(`La nota no dice por qué ni qué hacer: ${state.note}`);
      if (state.toasts) throw new Error("Un PDF que no se lee entero no debía sacar un error aparte");
      await h.shot();
      await h.axe("#viewer");
    },
  },
  {
    name: "visor-pdf-sin-lector",
    title: "Un sistema cuyo webview no muestra PDF (WebKitGTK en Linux): la primera página, sin pedir el PDF, y la nota lo dice",
    how: "«Facturas 2025» → «Factura agua T1.pdf» → Espacio.",
    caveat: "El mock pone `navigator.pdfViewerEnabled` a false. El escenario falla si se pide el PDF entero.",
    config: { pdfUnsupported: true },
    async run(h) {
      await h.ready();
      await h.sidebar("Facturas 2025", "files");
      await h.row("Factura agua T1.pdf").click();
      await h.page.keyboard.press(" ");
      await h.page.waitForSelector("#viewer:not(.hidden)");
      await h.page.waitForFunction(() => !document.querySelector("#viewer-image").classList.contains("hidden"));
      await h.page.waitForTimeout(1200);
      const state = await h.page.evaluate(() => ({
        note: document.querySelector("#viewer-note").textContent,
        frame: !!document.querySelector("#viewer-pdf"),
        asked: window.__harness.calls.filter((call) => call.cmd === "viewer_pdf").length,
      }));
      if (state.frame || state.asked) throw new Error(`Sin lector no debía pedirse ni mostrarse el PDF: ${JSON.stringify(state)}`);
      if (!state.note.includes("no muestra PDF dentro de la app") || !state.note.includes("descárgalo")) throw new Error(`La nota no lo dice: ${state.note}`);
      await h.shot();
    },
  },
  {
    name: "camara-video-corto",
    title: "Cámara: un vídeo de un segundo, o de menos, dice 0:01 (no 0:00) en su miniatura y en el visor",
    how: "Barra lateral → «Cámara» (sus tres vídeos más nuevos duran 1 s, 0,4 s y no tienen duración) → clic y Espacio en el de 1 s.",
    caveat:
      "Duraciones inventadas por el mock (`shortVideos`): lo que cuenta es que la app no las redondea a 0:00 ni las pierde. Lo que " +
      "marcan los controles del reproductor del sistema (el «00:00/00:00» que se vio) lo calcula el webview, no la app.",
    config: { shortVideos: true },
    async run(h) {
      await h.ready();
      await h.sidebar("Cámara", "photos");
      await h.page.waitForFunction(() => document.querySelectorAll(".photo-cell__badge").length > 0);
      await h.page.waitForFunction(() => [...document.querySelectorAll(".photo-cell__badge")].some((badge) => badge.textContent.includes(":")), null, { timeout: 8000 });
      await h.settle(300);
      const badges = await h.page.evaluate(() =>
        [...document.querySelectorAll(".photo-cell.is-video")].slice(0, 3).map((cell) => ({
          text: cell.querySelector(".photo-cell__badge")?.textContent ?? "",
          label: cell.querySelector(":scope > .sr-only")?.textContent ?? "",
        })),
      );
      if (badges.length < 3) throw new Error(`Se esperaban los tres vídeos más nuevos a la vista: ${JSON.stringify(badges)}`);
      // Dos dicen 0:01 (el de 1 s y el de 0,4 s) y el que no tiene duración no dice ninguna.
      const texts = badges.map((badge) => badge.text).sort();
      if (texts.join("|") !== "|0:01|0:01") throw new Error(`Se esperaba 0:01, 0:01 y ninguna, y salió: ${JSON.stringify(badges)}`);
      for (const badge of badges) {
        const spoken = badge.label.includes(" de 0:01,");
        if (spoken !== (badge.text === "0:01") || badge.label.includes("de 0:00")) throw new Error(`Lo que dice el lector de pantalla no sigue a la miniatura: ${JSON.stringify(badge)}`);
      }
      await h.shot();
      await h.page.locator(".photo-cell.is-video", { has: h.page.locator(".sr-only", { hasText: " de 0:01," }) }).first().click();
      await h.page.keyboard.press(" ");
      await h.page.waitForSelector("#viewer:not(.hidden)");
      await h.page.waitForFunction(() => document.querySelector("#viewer-note").textContent.includes("Pulsa Espacio"));
      const note = await h.page.locator("#viewer-note").innerText();
      if (!note.includes("(dura 0:01)")) throw new Error(`El visor debía decir que dura 0:01: ${note}`);
      await h.shot("visor");
    },
  },
  {
    name: "camara-duraciones-guardadas",
    title:
      "Cámara: las duraciones guardadas de antes salen al instante; `media videos` se pide solo por un vídeo que no estaba, una vez",
    how: "Barra lateral → «Cámara» (el backend guardaba las duraciones de todos los vídeos menos el último; `media videos` tarda 3 s).",
    caveat:
      "El mock contesta `video_durations` con `cachedOnly` al momento y sin él a los 3 s. El escenario falla si las duraciones no " +
      "salen antes de que acabe la petición larga, si se pide más de una vez, o si se vuelve a pedir al entrar otra vez.",
    config: { keptVideoLengths: "missing-one", videoLengthsDelay: 3000 },
    async run(h) {
      await h.ready();
      const calls = () =>
        h.page.evaluate(() => window.__harness.calls.filter((call) => call.cmd === "video_durations").map((call) => !!call.args.cachedOnly));
      await h.sidebar("Cámara", "photos");
      const started = Date.now();
      await h.page.waitForFunction(() => [...document.querySelectorAll(".photo-cell__badge")].some((badge) => badge.textContent.includes(":")), null, { timeout: 8000 });
      const waited = Date.now() - started;
      if (waited > 2200) throw new Error(`Las duraciones guardadas tardaron ${waited} ms: debían salir sin esperar a \`media videos\``);
      let asked = await calls();
      if (asked.join() !== "true,false") throw new Error(`Se esperaba lo guardado y después \`media videos\`: ${asked.join()}`);
      await h.shot("guardadas");
      await h.page.waitForTimeout(3300);
      // Otra vez a Cámara: todo lo que hay está contado, no se pide nada más.
      await h.sidebar("Inicio", "files").catch(() => {});
      await h.sidebar("Cámara", "photos");
      await h.page.waitForTimeout(600);
      asked = await calls();
      if (asked.join() !== "true,false") throw new Error(`Al volver a Cámara no se debía pedir más: ${asked.join()}`);
    },
  },
  {
    name: "musica-artistas",
    title: "Biblioteca › Música: artistas con su portada, canciones y álbumes (y «Sin artista» al final)",
    how: "Música → «Artistas».",
    caveat: "Las portadas de O2 son las de sus álbumes; las demás, la que hace la app con el nombre del artista.",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click('#music-toggle button[data-view="artists"]');
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "musica-generos",
    title: "Biblioteca › Música: géneros con su portada, canciones y artistas (y «Sin género» al final)",
    how: "Música → «Géneros».",
    caveat: "Las portadas de O2 son las de sus canciones; las demás, la que hace la app con el nombre del género.",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click('#music-toggle button[data-view="genres"]');
      await h.settle();
      await h.shot();
      await h.axe();
    },
  },
  {
    name: "reproductor-winamp",
    title: "Reproductor en vista Winamp: las ventanas de Webamp (principal, ecualizador y lista) sobre la app, con la tira del reproductor",
    widths: [900],
    how: "Música → «▶ Reproducir»; botón «Vista Winamp» del reproductor; el arnés adelanta la canción a 1:04 para la captura.",
    caveat:
      "El audio es un tono de 440 Hz del arnés (para ver el espectro), servido con CORS como lo sirve la app (`cumulo-media://`), " +
      "y la página lleva la CSP de la app. La calidad la devuelve el mock de `track_quality` (MP3 320 kbps, 44,1 kHz). " +
      "La skin es la de Webamp (el mock no tiene una guardada).",
    csp: true,
    config: { tone: true },
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click("#play-music-btn");
      await h.page.waitForSelector("#player:not(.hidden)");
      await h.page.waitForFunction(() => !document.querySelector("#player-audio").paused, null, { timeout: 10000 });
      await closeToasts(h);
      await h.page.click("#player-winamp-btn");
      await h.page.waitForSelector("#webamp #main-window", { timeout: 15000 });
      await h.page.waitForFunction(() => document.querySelector("#webamp #kbps")?.textContent === "320", null, { timeout: 10000 });
      const state = () =>
        h.page.evaluate(() => {
          const cells = [...document.querySelectorAll("#webamp .track-cell")];
          return {
            pressed: document.querySelector("#player-winamp-btn").getAttribute("aria-pressed"),
            kept: localStorage.getItem("o2cloud.playerView"),
            strip: document.querySelector("#player").classList.contains("player-winamp"),
            skinButton: !document.querySelector("#player-skin-btn").classList.contains("hidden"),
            title: document.querySelector("#player-title").textContent,
            rows: cells.length,
            current: document.querySelector("#webamp .track-cell.current")?.textContent.trim() ?? null,
            afterCurrent: cells[cells.findIndex((c) => c.classList.contains("current")) + 1]?.textContent.trim() ?? null,
            kbps: document.querySelector("#webamp #kbps")?.textContent,
            khz: document.querySelector("#webamp #khz")?.textContent,
            webampShuffle: document.querySelector("#webamp #shuffle")?.classList.contains("selected"),
            shuffle: document.querySelector("#player-shuffle").getAttribute("aria-pressed"),
            repeat: document.querySelector("#player-repeat").getAttribute("aria-label"),
            playing: !document.querySelector("#player-audio").paused,
          };
        });
      const fail = (what, value) => {
        throw new Error(`${what}: ${JSON.stringify(value)}`);
      };
      let now = await state();
      if (now.pressed !== "true" || now.kept !== "winamp" || !now.strip || !now.skinButton) fail("La vista Winamp no se activó", now);
      if (now.rows < 2 || !now.current?.includes(now.title)) fail("La lista de Webamp no es la del reproductor", now);
      if (now.kbps !== "320" || now.khz !== "44") fail("Webamp no muestra la calidad del archivo", now);
      // El espectro se mueve con el sonido (pasa por Web Audio).
      const frames = await h.page.evaluate(async () => {
        const canvas = document.querySelector("#webamp #visualizer");
        const grab = () => {
          const data = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
          let lit = 0;
          for (let i = 0; i < data.length; i += 4) if (data[i] + data[i + 1] + data[i + 2] > 60) lit += 1;
          return lit;
        };
        const first = grab();
        await new Promise((resolve) => setTimeout(resolve, 400));
        return [first, grab()];
      });
      if (Math.max(...frames) < 20) fail("El espectro de Webamp no recibe el sonido", frames);
      // «Siguiente» de Webamp: el del reproductor.
      const before = now.title;
      await h.page.click("#webamp #next");
      await h.page.waitForFunction((title) => document.querySelector("#player-title").textContent !== title, before);
      now = await state();
      if (!now.current?.includes(now.title)) fail("Webamp no sigue a la canción siguiente", now);
      // Aleatorio y Repetir de Webamp: los del reproductor, y al revés.
      await h.page.click("#webamp #shuffle");
      await h.wait(100);
      now = await state();
      if (now.shuffle !== "true" || !now.webampShuffle) fail("El aleatorio de Webamp no es el del reproductor", now);
      await h.page.click("#webamp #shuffle");
      await h.page.click("#webamp #repeat");
      await h.wait(100);
      now = await state();
      if (now.shuffle !== "false" || now.webampShuffle || now.repeat !== "Repetir: la lista") fail("Aleatorio o Repetir no siguen", now);
      // «A continuación» va detrás de la que suena, en la lista de Webamp.
      await contextMenu(h, "Neón");
      await h.page.locator("#menu").getByRole("menuitem", { name: /Reproducir a continuación/ }).click();
      await h.wait(150);
      now = await state();
      if (!/Neón/.test(now.afterCurrent ?? "")) {
        const debug = await h.page.evaluate(() => ({
          queue: document.querySelector("#player-queue-btn").getAttribute("aria-label"),
          cells: [...document.querySelectorAll("#webamp .track-cell")].slice(0, 5).map((c) => c.textContent),
          menu: [...document.querySelectorAll("#menu [role=menuitem]")].map((m) => m.textContent),
        }));
        fail("«A continuación» no aparece tras la canción en Webamp", { now, debug });
      }
      // El ecualizador se guarda (60 Hz arriba del todo).
      const band = await h.page.locator("#webamp #band-60").boundingBox();
      await h.page.mouse.click(band.x + band.width / 2, band.y + 2);
      await h.wait(100);
      const kept = await h.page.evaluate(() => JSON.parse(localStorage.getItem("o2cloud.winamp") ?? "null"));
      if (!kept || kept.bands[0] < 90) fail("El ecualizador no se guarda", kept);
      // Expulsar abre las listas de Cúmulo.
      await h.page.click("#webamp #eject");
      await h.page.waitForSelector("#playlists-modal:not(.hidden)");
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#playlists-modal.hidden", { state: "attached" });
      await closeToasts(h);
      // Para la captura: quieta en 1:04.
      await h.page.evaluate(
        () =>
          new Promise((resolve) => {
            const audio = document.querySelector("#player-audio");
            audio.playbackRate = 0;
            audio.addEventListener("seeked", resolve, { once: true });
            audio.currentTime = 64;
          }),
      );
      await h.settle(300);
      await h.shot();
      await h.axe("#player");
      // Cerrar Webamp (×): vuelve el reproductor normal, y la música sigue.
      await h.page.click("#webamp #main-window #close");
      await h.page.waitForFunction(() => !document.querySelector("#player").classList.contains("player-winamp"));
      now = await state();
      const gone = await h.page.evaluate(() => !document.querySelector("#webamp #main-window"));
      if (now.pressed !== "false" || now.kept !== "modern" || !gone || !now.playing) fail("Cerrar Webamp no vuelve al reproductor normal", { ...now, gone });
    },
  },
  {
    name: "reproductor-calidad",
    title: "Reproductor: calidad sin pérdida leída de las cabeceras (FLAC, 24 bits, 96 kHz y su tasa de bits)",
    how: "Música → «▶ Reproducir» con la respuesta de `track_quality` de un FLAC de 24 bits / 96 kHz.",
    caveat: "El audio es el WAV de silencio del arnés; la calidad es la que devuelve el mock de `track_quality`, como la del backend.",
    config: {
      quality: { format: "FLAC", codec: "FLAC", bits: 24, sample_rate: 96000, bitrate_kbps: 2304, channels: 2, lossless: true },
    },
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await startFrozen(h);
      await closeToasts(h);
      await h.settle(200);
      const quality = await h.page.textContent("#player-quality");
      if (quality !== "FLAC · 96 kHz · 24 bits · 2304 kbps") throw new Error(`Calidad inesperada: ${JSON.stringify(quality)}`);
      await h.shot();
      await h.axe("#player");
    },
  },
  {
    name: "listas-reproduccion",
    title:
      "Listas de reproducción propias: crear, añadir desde el menú y desde la lista, importar M3U con entradas inválidas, renombrar, reordenar, quitar, exportar y reproducir",
    dark: true,
    config: {
      savePath: "/Users/usuario/Documentos/Lista viaje.m3u8",
      openPath: "/Users/usuario/Documentos/Lista viaje.m3u8",
      playlistText: importedM3u,
      dialogAnswer: "Borrar lista",
    },
    how:
      "Música → «▶ Reproducir»; botón «Listas de reproducción» → crear «Mis favoritas»; clic derecho en «Faro» → «Añadir a " +
      "lista de reproducción…»; en la lista, «Añadir canciones…» → «Mar de fondo»; «Importar M3U…» → «Lista viaje» " +
      "(se renombra, se reordena, se quita una, se exporta, se borra y se reproduce «Mis favoritas»).",
    caveat:
      "Los selectores nativos de abrir/guardar son del arnés (contestan las rutas de `config`); `playlist_read_file` devuelve el " +
      "M3U de prueba con tres canciones de la cuenta y una entrada que no existe.",
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await startFrozen(h);
      await closeToasts(h);
      await h.page.click("#player-playlists-btn");
      await h.page.waitForSelector("#playlists-modal:not(.hidden)");
      await h.page.fill("#playlist-new-name", "Mis favoritas");
      await h.page.click("#playlist-create-btn");
      await h.page.waitForFunction(() => document.querySelectorAll("#playlist-list .playlist-pick").length === 1);
      if ((await h.page.textContent("#playlist-detail-title")) !== "Mis favoritas") throw new Error("La lista nueva no se abrió");
      await closeToasts(h);
      // Cerrar y añadir «Faro» desde el menú contextual de la canción.
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#playlists-modal.hidden", { state: "attached" });
      await contextMenu(h, "Faro");
      await menuItem(h, "Añadir a lista de reproducción…");
      await h.page.waitForSelector("#playlist-pick-modal:not(.hidden)");
      await h.settle(150);
      await h.shot("elegir");
      await h.axe("#playlist-pick-modal");
      await h.page.locator("#playlist-pick-list .playlist-pick", { hasText: "Mis favoritas" }).click();
      await h.page.waitForSelector("#playlist-pick-modal.hidden", { state: "attached" });
      await closeToasts(h);
      // Reabrir y añadir otra desde la propia lista.
      await h.page.click("#player-playlists-btn");
      await h.page.waitForSelector("#playlists-modal:not(.hidden)");
      await h.page.click("#playlist-add-btn");
      await h.page.waitForSelector("#playlist-add-panel:not(.hidden)");
      await h.page.fill("#playlist-add-search", "Mar de fondo");
      await h.page.locator('#playlist-add-list button[aria-label="Añadir «Mar de fondo» a la lista"]').click();
      await h.page.waitForFunction(() => document.querySelectorAll("#playlist-tracks .playlist-track-item").length === 2);
      await closeToasts(h);
      // Importar M3U: tres canciones válidas (por ID, por ruta y por nombre de archivo) y una inválida.
      await h.page.click("#playlist-import-btn");
      await h.page.waitForFunction(() => document.querySelector("#playlist-detail-title")?.textContent === "Lista viaje");
      await h.page.waitForFunction(() => document.querySelectorAll("#playlist-tracks .playlist-track-item").length === 3);
      const imported = await h.page.evaluate(() => ({
        lists: [...document.querySelectorAll("#playlist-list .playlist-pick")].map((b) => b.textContent),
        tracks: [...document.querySelectorAll("#playlist-tracks .playlist-track-song > span:first-child")].map((s) => s.textContent),
        toast: [...document.querySelectorAll(".toast")].map((t) => t.textContent).join(" "),
      }));
      if (imported.tracks.join("|") !== "Mar de fondo|Faro|Maqueta ensayo") {
        throw new Error(`El M3U importado no tiene las canciones esperadas: ${JSON.stringify(imported.tracks)}`);
      }
      if (!/1 entrada omitida/.test(imported.toast)) throw new Error(`No se avisó de la entrada inválida: ${JSON.stringify(imported.toast)}`);
      const saved = await h.page.evaluate(() => JSON.parse(localStorage.getItem("o2cloud.playlists") ?? "null"));
      if (saved?.playlists?.length !== 2 || saved.playlists[1].tracks.length !== 3) throw new Error("Las listas no se guardaron");
      await closeToasts(h);
      await h.settle(200);
      await h.shot();
      await h.axe("#playlists-modal");
      // Renombrar.
      await h.page.click("#playlist-rename-btn");
      await h.page.fill("#playlist-rename-name", "Viaje en coche");
      await h.page.click("#playlist-rename-save");
      await h.page.waitForFunction(() => document.querySelector("#playlist-detail-title")?.textContent === "Viaje en coche");
      // Reordenar: bajar la primera; quitar la última (Maqueta ensayo).
      const order = () =>
        h.page.$$eval("#playlist-tracks .playlist-track-song > span:first-child", (spans) => spans.map((s) => s.textContent));
      await h.page.click('#playlist-tracks .playlist-track-item:nth-child(1) button[data-action="down"]');
      await h.page.waitForFunction(() => document.querySelector("#playlist-tracks .playlist-track-item .playlist-track-song > span:first-child")?.textContent === "Faro");
      await h.page.click('#playlist-tracks .playlist-track-item:nth-child(3) button[data-action="remove"]');
      await h.page.waitForFunction(() => document.querySelectorAll("#playlist-tracks .playlist-track-item").length === 2);
      if ((await order()).join("|") !== "Faro|Mar de fondo") throw new Error(`Reordenar/quitar falló: ${(await order()).join("|")}`);
      // Exportar: escribe un M3U8 con #EXTM3U, #EXTINF, el ID de O2 y la ruta.
      await h.page.click("#playlist-export-btn");
      await h.page.waitForFunction(() => window.__harness.writtenPlaylists.length === 1);
      const written = await h.page.evaluate(() => window.__harness.writtenPlaylists[0]);
      if (written.path !== "/Users/usuario/Documentos/Lista viaje.m3u8") throw new Error(`Ruta de exportación inesperada: ${written.path}`);
      if (!/^#EXTM3U\n#EXTINF:/.test(written.contents) || !written.contents.includes(`#CUMULO-ID:${faro.file.normal_id}`) || !written.contents.includes(faro.path)) {
        throw new Error(`M3U exportado inesperado: ${written.contents}`);
      }
      if (!written.contents.includes("/Música/Maqueta ensayo.mp3") && written.contents.includes("Maqueta ensayo")) {
        throw new Error("La canción quitada sigue en el M3U exportado");
      }
      await closeToasts(h);
      // Borrar la lista importada (el diálogo nativo contesta «Borrar lista»).
      await h.page.click("#playlist-delete-btn");
      await h.page.waitForFunction(() => document.querySelectorAll("#playlist-list .playlist-pick").length === 1);
      const asked = await h.page.evaluate(() => JSON.stringify(window.__harness.dialogs.at(-1)?.buttons ?? null));
      if (!/Borrar lista/.test(asked)) throw new Error(`La confirmación no tiene el botón en castellano: ${asked}`);
      // Reproducir «Mis favoritas»: el reproductor normal la usa como lista (y «A continuación» la nombra).
      await h.page.locator("#playlist-list .playlist-pick", { hasText: "Mis favoritas" }).click();
      await h.page.click("#playlist-play");
      await h.page.waitForSelector("#playlists-modal.hidden", { state: "attached" });
      await h.page.waitForFunction(() => document.querySelector("#player-title")?.textContent === "Faro", null, { timeout: 10000 });
      await h.page.click("#player-queue-btn");
      await h.page.waitForSelector("#player-queue:not(.hidden)");
      const then = await h.page.textContent("#player-queue-then");
      if (!/la lista «Mis favoritas»/.test(then ?? "")) throw new Error(`El reproductor no nombra la lista: ${JSON.stringify(then)}`);
      // Al cerrar sesión, las listas se borran del equipo como el resto de datos de la cuenta.
      await h.page.click("#settings-btn");
      await h.page.waitForSelector("#settings-modal:not(.hidden)");
      await Promise.all([h.page.waitForEvent("load"), h.page.click("#settings-logout")]);
      await h.ready();
      const cleared = await h.page.evaluate(() => localStorage.getItem("o2cloud.playlists"));
      if (cleared !== null) throw new Error(`Las listas siguen en localStorage tras cerrar sesión: ${cleared}`);
    },
  },
  {
    name: "reproductor-winamp-skin",
    title: "Vista Winamp con una skin .wsz guardada (la ventana principal, de la skin) y vuelta a la de Webamp",
    how: "Con una skin elegida antes: botón «Vista Winamp»; luego, botón de la skin → «Skin original de Webamp».",
    caveat: "La skin es un .wsz mínimo del arnés (solo MAIN.BMP, magenta); lo demás sale de la de Webamp, como con cualquier skin incompleta.",
    csp: true,
    config: { winampSkin: WINAMP_TEST_SKIN },
    async run(h) {
      await h.ready();
      await h.sidebar("Música", "library");
      await h.page.click("#play-music-btn");
      await h.page.waitForSelector("#player:not(.hidden)");
      await closeToasts(h);
      await h.page.click("#player-winamp-btn");
      await h.page.waitForSelector("#webamp #main-window", { timeout: 15000 });
      // El color de la imagen de fondo de la ventana principal (la de la skin).
      const mainColor = () =>
        h.page.evaluate(async () => {
          const url = /url\("?(.*?)"?\)/.exec(getComputedStyle(document.querySelector("#webamp #main-window")).backgroundImage)?.[1];
          if (!url) return null;
          const image = new Image();
          image.src = url;
          await image.decode();
          const canvas = document.createElement("canvas");
          canvas.width = image.width;
          canvas.height = image.height;
          const context = canvas.getContext("2d");
          context.drawImage(image, 0, 0);
          return [...context.getImageData(40, 60, 1, 1).data.slice(0, 3)];
        });
      await h.page.waitForFunction(() => /url\(/.test(getComputedStyle(document.querySelector("#webamp #main-window")).backgroundImage));
      const kept = await mainColor();
      if (JSON.stringify(kept) !== "[255,0,255]") throw new Error(`La skin guardada no se usa: ${JSON.stringify(kept)}`);
      await h.shot();
      await h.page.click("#player-skin-btn");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await h.page.locator("#menu").getByRole("menuitem", { name: "Skin original de Webamp" }).click();
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "winamp_skin_clear"));
      await h.wait(300);
      const back = await mainColor();
      if (!back || JSON.stringify(back) === "[255,0,255]") throw new Error(`No vuelve la skin de Webamp: ${JSON.stringify(back)}`);
    },
  },
  {
    name: "fotos-biblioteca-entera",
    title:
      "«Subir desde Fotos» con una fototeca grande: se lee entera en segundo plano y «Seleccionar pendientes» elige los de toda ella",
    how:
      "Raíz → «＋ Subir ▾» → «Desde Fotos…» → «Fotos y vídeos»; «Seleccionar pendientes» mientras aún lee; al acabar, " +
      "bajar por la lista hasta el final.",
    caveat:
      "2.600 elementos inventados por el mock (`photoCount`), y cada lote de `photos_list` tarda 700 ms para verlo leer; «Ya en O2» " +
      "según library_match_photos simulado (los números múltiplos de 5 o de 7). El escenario falla si la selección no es la de " +
      "todos los pendientes de la fototeca o si al bajar no salen más filas.",
    config: { photoCount: 2600, delays: { photos_list: 700 } },
    parts: {
      leyendo: "«Seleccionar pendientes» pulsado mientras aún lee: espera a tenerla entera",
      "": "leída entera, con los pendientes de toda ella elegidos, tras bajar por la lista",
    },
    async run(h) {
      await h.ready();
      await h.page.click("#upload-btn");
      await h.page.waitForSelector("#menu:not(.hidden)");
      await menuItem(h, "Desde Fotos…");
      await h.page.waitForSelector("#photos-list .photos-row");
      await h.page.selectOption("#photos-media", "all");
      await h.page.waitForFunction(() => /leyendo Fotos/.test(document.querySelector("#photos-summary")?.textContent ?? ""));
      await h.page.click("#photos-select-pending");
      const waiting = await h.page.textContent("#photos-select-pending");
      if (!/Seleccionando pendientes/.test(waiting ?? "")) throw new Error(`«Seleccionar pendientes» no espera: «${waiting}»`);
      // Not `settle`: it would wait for the read to end.
      await h.wait(150);
      await h.shot("leyendo");

      await h.page.waitForFunction(
        () =>
          !/leyendo|se seleccionarán/.test(document.querySelector("#photos-summary")?.textContent ?? "") &&
          !/Seleccionando/.test(document.querySelector("#photos-select-pending")?.textContent ?? ""),
        null,
        { timeout: 30_000 },
      );
      let expected = 0;
      for (let i = 0; i < 2600; i++) if ((4100 + i) % 5 && (4100 + i) % 7) expected++;
      const selection = (await h.page.textContent("#photos-selection")) ?? "";
      const chosen = Number(selection.match(/^([\d.]+) seleccionados/)?.[1].replace(/\./g, ""));
      if (chosen !== expected) throw new Error(`Seleccionados ${chosen} (${selection}); deberían ser los ${expected} pendientes`);

      const rows = () => h.page.locator("#photos-list .photos-row").count();
      const before = await rows();
      for (let i = 0; i < 4; i++) {
        await h.page.locator("#photos-list").evaluate((list) => list.scrollTo(0, list.scrollHeight));
        await h.wait(120);
      }
      const after = await rows();
      if (after <= before) throw new Error(`Al bajar no salen más filas (${before} → ${after})`);
      await h.settle(200);
      await h.shot();
      await h.axe("#photos-modal");
    },
  },
  {
    name: "lista-larga-al-bajar",
    title: "Una carpeta de 1.300 archivos: las filas siguientes salen al bajar, sin «Mostrar más»",
    how: "«Viajes» → «Roma 2023» (con 1.300 archivos); bajar por la lista hasta el final; ⌘A.",
    caveat:
      "El mock da a «Roma 2023» 1.300 fotos (`folderCounts`). La lista se dibuja de 500 en 500 filas; el escenario falla si al " +
      "bajar no salen las 1.300 o si ⌘A no elige las 1.300.",
    config: { folderCounts: { "/Viajes/Roma 2023": 1300 } },
    async run(h) {
      await h.ready();
      await h.sidebar("Viajes", "files");
      await h.open("Roma 2023");
      const rows = () => h.page.locator("#file-list tr").count();
      const first = await rows();
      if (first !== 500) throw new Error(`Primero deberían dibujarse 500 filas, no ${first}`);
      for (let i = 0; i < 12 && (await rows()) < 1300; i++) {
        await h.page.locator("#table-wrap").evaluate((wrap) => wrap.scrollTo(0, wrap.scrollHeight));
        await h.wait(120);
      }
      const all = await rows();
      if (all !== 1300) throw new Error(`Al bajar hasta el final hay ${all} filas, no 1.300`);
      await h.page.locator("#file-list tr").last().click();
      await h.page.keyboard.press(process.platform === "darwin" ? "Meta+a" : "Control+a");
      await h.wait(150);
      const status = (await h.page.textContent("#status-text")) ?? "";
      if (!/1\.?300 seleccionados/.test(status)) throw new Error(`⌘A no elige las 1.300: «${status}»`);
      await h.settle(200);
      await h.shot();
    },
  },
  {
    name: "transferencias-zip",
    title: "Actividad: carpetas subidas como .zip, una grande en varios (el segundo, «Comprimiendo»), otra en uno, y una a medias que falló",
    how: "Cola con carpetas «Como .zip» y los eventos de la app: el de la carpeta (1 de 4) y los de cada .zip (`<id>/<n>`).",
    caveat: "Velocidades de los eventos del arnés, cada 300 ms.",
    parts: { conflicto: "varios .zip de una carpeta con otra versión en O2: una sola casilla, porque se vuelven a subir juntos" },
    dark: true,
    config: { queue: ZIP_QUEUE },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      const progress = (id, name, phase, done, total, message) => ({
        id, kind: "upload", name, phase, current: 0, total: 1, bytes_done: done, bytes_total: total, message,
      });
      await h.emit("transfer-progress", {
        ...progress("job-zip-run", "Fotos 2019.zip", "upload", 0, 0, "1 de 4 archivos"),
        current: 1,
        total: 4,
      });
      const rows = [
        progress("job-zip-run/2", "Fotos 2019.002.zip", "zip", Math.round(1.2 * GB), Math.round(3.8 * GB), "Comprimiendo"),
        progress("job-zip-one", "Porto.zip", "zip", Math.round(210 * MB), Math.round(640 * MB), "Comprimiendo"),
      ];
      await h.page.evaluate(
        (rows) =>
          Promise.all(rows.map((row) => window.__harness.progress(row, { to: row.bytes_done + 90 * 1024 ** 2, steps: 6, every: 300 }))),
        rows,
      );
      await openActivity(h);
      await h.shot();
      await h.axe("#activity");
      if (h.base) {
        await activityButton(h, "Elegir qué hacer con 2 archivos de Lisboa.zip");
        await h.page.waitForSelector("#upload-conflict-modal:not(.hidden)", { timeout: 15000 });
        await h.wait(200);
        await h.shot("conflicto");
        await h.axe("#upload-conflict-modal");
      }
    },
  },
  {
    name: "transferencias-dos-a-la-vez",
    title: "Actividad: dos fotos subiendo a la vez, con la velocidad y el tiempo de las dos juntas",
    how:
      "Cola de fotos de 9 MB: doce segundos de subidas de dos en dos (cada una, un segundo enviando y otro esperando a que O2 " +
      "conteste), y botón de Actividad.",
    caveat:
      "Los doce segundos pasan de golpe, con `performance.now()` en cada paso. Falla si, pasados los primeros momentos, la " +
      "velocidad de la cabecera se pierde o salta de una foto a otra, o si el lector de pantalla oye más de un aviso.",
    parts: { videos: "dos vídeos largos a la vez: la velocidad es la suma, y el pie de la barra lateral dice lo que falta para los dos" },
    dark: true,
    config: { queue: photoPairs(0) },
    async run(h) {
      await h.ready();
      await closeToasts(h);
      const spoken = h.page.locator("#activity-announcer");
      const said = await h.page.evaluate(
        async ({ queues, bytes }) => {
          const said = [];
          const announcer = document.querySelector("#activity-announcer");
          new MutationObserver(() => announcer.textContent && said.push(announcer.textContent)).observe(announcer, { childList: true });
          const { emit, setQueue } = window.__harness;
          const row = (id, name, phase, sent) =>
            emit("transfer-progress", {
              id,
              kind: "upload",
              name,
              phase,
              current: 0,
              total: 1,
              bytes_done: Math.round(sent * bytes),
              bytes_total: bytes,
              message: phase === "done" ? "Subido" : `Subiendo ${name}`,
            });
          const TICKS = 125;
          const start = performance.now() - TICKS * 100;
          const speeds = [];
          for (let tick = 0; tick <= TICKS; tick++) {
            window.__harnessClock.at(start + tick * 100, () => {
              // La foto `n` empieza un segundo después que la anterior.
              for (let n = 0; n * 10 <= tick; n++) {
                const { id, name } = queues[0].jobs[n];
                const step = tick - n * 10;
                if (step === 20) {
                  row(id, name, "done", 1);
                  setQueue(queues[n + 1]);
                } else if (step < 20) row(id, name, "upload", Math.min(step / 10, 1));
              }
            });
            speeds.push(document.querySelector("#activity-totals").textContent);
          }
          await new Promise((resolve) => window.setTimeout(resolve, 700));
          return { said, speeds };
        },
        { queues: Array.from({ length: PHOTO_PAIRS }, (_, done) => photoPairs(done)), bytes: 9 * MB },
      );
      const speeds = said.speeds.slice(30).map((text) => Number(/([\d,]+) MB\/s/.exec(text)?.[1].replace(",", ".") ?? 0));
      if (Math.min(...speeds) < 7 || Math.max(...speeds) > 11) throw new Error(`La velocidad salta: ${speeds.join(" ")}`);
      if (said.said.length !== 1) throw new Error(`Un solo aviso al lector de pantalla: ${JSON.stringify(said.said)}`);
      if (!/^\d+ transferencias terminadas\.$/.test(await spoken.textContent())) throw new Error(`Aviso: ${await spoken.textContent()}`);
      await openActivity(h);
      await h.shot();
      await h.axe("#activity");
      const videos = [4201, 4202].map((n) =>
        upload(`job-video-${n}`, `/Users/usuario/Movies/IMG_${n}.MOV`, ROOT, "running", { size: Math.round(1.6 * GB) }),
      );
      await h.page.evaluate(
        ({ queue, rows }) => {
          // Una pausa entre medias: lo que iban las fotos ya no cuenta.
          window.__harness.setQueue({ paused: "user", jobs: [] });
          window.__harness.setQueue(queue);
          return Promise.all(
            rows.map((row) => window.__harness.progress(row, { to: row.bytes_done + 9 * 1024 ** 2, steps: 6, every: 300 })),
          );
        },
        {
          queue: { paused: null, jobs: videos },
          rows: videos.map((job, n) => ({
            ...UP_PROGRESS,
            id: job.id,
            name: job.name,
            current: 0,
            total: 1,
            bytes_done: Math.round((0.3 + 0.5 * n) * GB),
            bytes_total: job.size,
            message: `Subiendo ${job.name}`,
          })),
        },
      );
      await h.shot("videos");
    },
  },
  {
    name: "sincronizar-tipos",
    title: "«Sincronizar carpeta…» eligiendo los tipos: todos, fotos y vídeos, y otras extensiones con su error",
    how: "«Viajes» → «Subir» → «Sincronizar carpeta…» → «Qué archivos» → «Elegir carpeta…» → «Sincronizar».",
    caveat: "El selector de carpetas y el resumen con su confirmación son nativos: el arnés los anota.",
    config: { openPath: "/Users/usuario/Pictures/Escapada", dialogAnswer: "Sincronizar" },
    widths: [550],
    dark: true,
    async run(h) {
      await h.ready();
      const open = async () => {
        await h.page.click("#upload-btn");
        await h.page.waitForSelector("#menu:not(.hidden)");
        await h.page.locator("#menu .menu-item", { hasText: "Sincronizar carpeta…" }).click();
        await h.page.waitForSelector("#sync-modal:not(.hidden)");
        await h.settle(150);
      };
      await open();
      // Quien quiere todo: un Intro, sin tocar nada.
      const focused = await h.page.evaluate(() => document.activeElement?.id);
      if (focused !== "sync-submit") throw new Error(`El foco no está en «Elegir carpeta…»: ${focused}`);
      await h.shot();
      await h.axe("#sync-modal");
      await h.page.selectOption("#sync-types", "media");
      await h.shot("fotos");
      await h.page.selectOption("#sync-types", "custom");
      await h.page.fill("#sync-ext", "pdf, a/b");
      await h.page.press("#sync-ext", "Enter");
      const error = await h.page.locator("#sync-error").innerText();
      if (!/«a\/b» no es una extensión/.test(error)) throw new Error(`Sin el error de la extensión: ${error}`);
      await h.shot("error");
      await h.axe("#sync-modal");
      await h.page.keyboard.press("Escape");
      await h.page.waitForSelector("#sync-modal.hidden", { state: "attached" });
      await open();
      await h.page.selectOption("#sync-types", "custom");
      await h.page.fill("#sync-ext", "pdf, .EPUB");
      await h.page.click("#sync-submit");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "queue_add"));
      const { plan, job, summary } = await h.page.evaluate(() => ({
        plan: window.__harness.calls.find((call) => call.cmd === "sync_plan").args,
        job: window.__harness.calls.find((call) => call.cmd === "queue_add").args.jobs[0],
        summary: window.__harness.dialogs.find((dialog) => dialog.message)?.message,
      }));
      const sync = job.spec.sync;
      if (plan.delete || sync.delete || sync.ext.join() !== "pdf,epub" || plan.ext.join() !== "pdf,epub") {
        throw new Error(`El trabajo no es lo ensayado: ${JSON.stringify({ plan, job })}`);
      }
      if (!/Solo archivos \.pdf, \.epub: lo demás no se sube/.test(summary)) throw new Error(`El resumen: ${summary}`);
      // Actividad se abre sola con el primer trabajo; si no, se abre.
      await h.settle(300);
      if (!(await h.page.locator("#activity").isVisible())) await openActivity(h);
      await h.settle(200);
      const activity = await h.page.locator("#activity").innerText();
      if (!/Solo archivos \.pdf, \.epub/.test(activity)) throw new Error(`Actividad no dice los tipos: ${activity}`);
      await h.shot("actividad");
    },
  },
  {
    name: "descargar-tipos",
    title: "Descargar una carpeta eligiendo los tipos: el espejo desactivado y la vista previa",
    how: "«Viajes» → «Descargar» → «Qué archivos» → «Elegir carpeta…» → «Descargar».",
    config: { openPath: "/Users/usuario/Downloads" },
    widths: [550],
    dark: true,
    async run(h) {
      await h.ready();
      await h.row("Viajes").click();
      await h.page.click("#selection-download");
      await h.page.waitForSelector("#download-modal:not(.hidden)");
      await h.settle(150);
      await h.shot();
      await h.page.check('input[name="download-mode"][value="mirror"]');
      await h.page.selectOption("#download-types", "media");
      const mirror = await h.page.evaluate(() => ({
        disabled: document.querySelector('input[name="download-mode"][value="mirror"]').disabled,
        mode: document.querySelector('input[name="download-mode"]:checked').value,
      }));
      if (!mirror.disabled || mirror.mode !== "missing") throw new Error(`El espejo: ${JSON.stringify(mirror)}`);
      await h.shot("fotos");
      await h.axe("#download-modal");
      await h.page.selectOption("#download-types", "custom");
      await h.page.fill("#download-ext", "*");
      await h.page.click("#download-submit");
      const error = await h.page.locator("#download-error").innerText();
      if (!/no es una extensión/.test(error)) throw new Error(`Sin el error de la extensión: ${error}`);
      await h.page.locator("#download-error").scrollIntoViewIfNeeded();
      await h.shot("error");
      await h.axe("#download-modal");
      await h.page.selectOption("#download-types", "custom");
      await h.page.fill("#download-ext", "pdf, epub");
      await h.page.click("#download-submit");
      await h.page.waitForSelector("#download-plan:not(.hidden)");
      await h.settle(200);
      await h.shot("vista-previa");
      await h.page.click("#download-submit");
      await h.page.waitForFunction(() => window.__harness.calls.some((call) => call.cmd === "queue_add"));
      const { plan, job } = await h.page.evaluate(() => ({
        plan: window.__harness.calls.find((call) => call.cmd === "download_plan").args,
        job: window.__harness.calls.find((call) => call.cmd === "queue_add").args.jobs[0],
      }));
      if (plan.delete || job.spec.delete || job.spec.ext.join() !== "pdf,epub" || plan.ext.join() !== "pdf,epub") {
        throw new Error(`El trabajo no es lo ensayado: ${JSON.stringify({ plan, job })}`);
      }
      // Actividad se abre sola con el primer trabajo; si no, se abre.
      await h.settle(300);
      if (!(await h.page.locator("#activity").isVisible())) await openActivity(h);
      await h.settle(200);
      const activity = await h.page.locator("#activity").innerText();
      if (!/Solo archivos \.pdf, \.epub/.test(activity)) throw new Error(`Actividad no dice los tipos: ${activity}`);
      await h.shot("actividad");
    },
  },
];

/** What the app asked of `cmd` (people.rs's commands), in order. */
async function peopleCalls(h, cmd) {
  return h.page.evaluate((cmd) => window.__harness.calls.filter((call) => call.cmd === cmd).map((call) => call.args), cmd);
}

/** Lugares, on the map, with its tiles. */
async function openMap(h) {
  await h.ready();
  await closeToasts(h);
  await h.sidebar("Lugares", "photos");
  await h.page.waitForFunction(() => document.querySelectorAll(".leaflet-tile-loaded").length >= 4, null, { timeout: 15000 });
  await h.settle(400);
}

const placeId = (name) => FIXTURE.labels.places.find((place) => place.name === name)?.id ?? 780_000 + ["Centro", "Puerto"].indexOf(name);
const placeKey = (name) => `label:${placeId(name)}`;

/** The marker on the map that has the place `name`. */
function placeMarker(h, name) {
  return h.page.locator(`#map .place-marker[data-places~="${placeKey(name)}"]`);
}

/** The places of the marker with the focus. */
async function focusedPlaces(h) {
  return h.page.evaluate(() => document.activeElement?.dataset?.places?.split(" ") ?? []);
}

/** La cuadrícula ahora: celdas y elementos en la página, miniaturas pedidas
 * desde `since` (su número en `__harness.thumbnailIds`) y, de esas, las de
 * celdas que no se ven (ni en la fila de arriba o de abajo, que también dibuja). */
async function gridStats(h, since = 0) {
  return h.page.evaluate((since) => {
    const root = document.querySelector("#photo-grid");
    const view = document.querySelector("#table-wrap").getBoundingClientRect();
    const cells = [...root.querySelectorAll(".photo-grid__cell")];
    const near = new Set();
    let inView = 0;
    for (const cell of cells) {
      const r = cell.getBoundingClientRect();
      if (r.bottom > view.top && r.top < view.bottom) inView++;
      if (r.bottom > view.top - r.height - 4 && r.top < view.bottom + r.height + 4 && cell.dataset.thumbnailId) {
        near.add(cell.dataset.thumbnailId);
      }
    }
    const asked = window.__harness.thumbnailIds.slice(since);
    return {
      cells: cells.length,
      inView,
      rows: root.querySelectorAll(".photo-grid__row").length,
      nodes: root.getElementsByTagName("*").length,
      total: window.__harness.thumbnailIds.length,
      asked: asked.length,
      outside: [...new Set(asked.filter((id) => !near.has(String(id))))],
    };
  }, since);
}

/** Lo que el arnés no puede dibujar, y por qué. */
export const NOT_CAPTURED = [
  {
    what: "Diálogos nativos (plugin-dialog)",
    why:
      "«Mover a la papelera», «Vaciar papelera», «Borrar para siempre», «Olvidar biblioteca», «Limpiar terminadas» con partes, " +
      "«Cancelar transferencia» / «Quitar de la cola», «Antes de subir» (reparar), «Reparar», «Es la misma persona» (fusionar), el resumen de «Sincronizar carpeta» y los " +
      "selectores de archivos y carpetas son hojas nativas de macOS, no HTML. El arnés registra la llamada (`__harness.dialogs`) y contesta «Cancelar».",
  },
  {
    what: "Ventana de login de O2",
    why: "La abre el CLI (`o2cloud login`) fuera de la app; el arnés nunca llama al CLI.",
  },
  {
    what: "Instalación de una actualización (progreso de descarga de la app)",
    why: "Llega por un Channel del updater; no simulado. Sí está el aviso de «versión nueva».",
  },
  {
    what: "Barra de título y marco de la ventana",
    why:
      "Las capturas son solo el contenido del webview. En macOS la barra de herramientas es la de título: sus semáforos se " +
      "simulan como en el prototipo (tres círculos donde los pone trafficLightPosition); que arrastren, el doble clic y la " +
      "pantalla completa solo se ven en la app (PENDING_TESTS.md §38). En Windows y Linux falta la barra de título del sistema.",
  },
  {
    what: "Barras de desplazamiento",
    why: "Chrome headless las oculta; en macOS suelen ser superpuestas y tampoco se ven hasta desplazar.",
  },
  {
    what: "Windows y Linux, salvo las variantes -windows y -linux",
    why:
      "Chrome en macOS hace que la app se crea en Mac (atajos con ⌘, «Desde Fotos…» disponible). Las variantes con " +
      "`platforms` cambian el agente de usuario: la ventana sin semáforos, con atajos de Ctrl, pero con las fuentes del Mac.",
  },
  {
    what: "Permiso de Fotos denegado o restringido",
    why: "Solo se captura el estado «sin decidir»; los otros cambian solo el texto del mismo panel.",
  },
];

// Para las capturas de la documentación (docs-scenarios.mjs).
export { DOWN_PROGRESS, MIXED_QUEUE, UP_PROGRESS, closeToasts, openActivity };
