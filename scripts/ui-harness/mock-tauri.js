// Simulación del IPC de Tauri para capturar la interfaz en Chrome headless.
//
// Se inyecta con `page.addInitScript` antes que la app, tras definir
// `window.__HARNESS_FIXTURE__` (datos sintéticos, fixture.mjs) y
// `window.__HARNESS_CONFIG__` (lo que cambia cada escenario). Define
// `window.__TAURI_INTERNALS__` (invoke, transformCallback, metadata) y
// `window.__TAURI_EVENT_PLUGIN_INTERNALS__`, y deja en `window.__harness`
// lo que el guion de capturas usa: emitir eventos, ver las llamadas, etc.
//
// Cada comando que la app invoca se contesta con las formas exactas del
// backend (src-tauri/src/types.rs, commands.rs). Un comando sin simular se
// rechaza con un error claro y queda anotado en `__harness.unknown`.

(() => {
  "use strict";
  const F = window.__HARNESS_FIXTURE__;
  const C = Object.assign(
    {
      // "in", "out", or "unreadable" (the keychain refuses the session:
      // `status` fails); a list for each `status` in turn.
      session: "in",
      queue: null,
      delays: {},
      fail: {},
      failOnce: {},
      appUpdate: null,
      cliUpdate: null,
      photosStatus: "authorized",
      emptyTrash: false,
      emptyShares: false,
      libraryCheck: null,
      appCopy: null,
      settings: null,
      latency: 25,
      cameraCount: null,
      // A bigger Photos library than the fixture's 64 items (`photos_list`).
      photoCount: null,
      // A generated folder (by path) with more files than fixture.mjs gives it.
      folderCounts: {},
      emptyCamera: false,
      // CLI 2.3: the session's service, the services the CLI can log in
      // to, face recognition (`faces`) and a session that renews itself.
      service: "o2",
      services: ["o2", "movistar"],
      faces: "on",
      renewing: false,
      // More places than the fixture's: {name, lat, lon, files} (several in
      // the same spot make a marker the map can't take apart).
      extraPlaces: [],
      // Personas: sus nombres, por orden ("" deja a esa sin nombre), y
      // cuántas más que las del fixture.
      peopleNames: [],
      extraPeople: 0,
      // Enlaces: los que no se pueden quitar, con su error, por ID.
      unshareFails: {},
      // Papelera: lo que no se puede restaurar ni borrar, con su error, por `kind:id`.
      trashFails: {},
      // Carpetas (por su ruta) con un listado guardado de antes: pedidas por
      // su ruta y sin `fresh`, sus carpetas, ninguno de sus archivos y `stale`.
      staleListings: [],
      // Carpetas (por su ruta) de las que el backend guarda un listado viejo
      // (sin su último archivo, con `stale`): lo devuelve hasta que se pide de
      // nuevo con `fresh`. `freshFails`: las que, pedidas de nuevo, fallan.
      savedListings: [],
      freshFails: [],
      // Visor: `pdfUnsupported` (el webview no tiene lector de PDF: `navigator.pdfViewerEnabled`
      // es false), `pdfFails` (nombres de PDF que `viewer_pdf` no consigue leer) y
      // `pdfDelay` (ms que tarda en llegar un PDF entero).
      pdfUnsupported: false,
      pdfFails: [],
      pdfDelay: 0,
      // Duraciones de vídeo: lo que el backend guardaba de antes (`video_durations` con
      // `cachedOnly`): "none" (nada), "all" o "missing-one" (todos menos el último vídeo de Cámara);
      // `videoLengthsDelay`, lo que tarda `media videos` (ms); `shortVideos`, los tres
      // más nuevos de Cámara duran 1 s y 0,4 s, y el tercero no tiene duración.
      keptVideoLengths: "none",
      videoLengthsDelay: 0,
      shortVideos: false,
      // Lo que contesta el selector nativo de carpetas (`plugin:dialog|open`):
      // una ruta, o null como «Cancelar». `savePath`, el de guardar.
      openPath: null,
      savePath: null,
      // Las listas M3U: lo que devuelve `playlist_read_file`, y dónde van
      // las que se escriben con `playlist_write_file`.
      playlistText: null,
      quality: null,
      // Los álbumes con portada dentro de sus canciones, y la calidad de los
      // que no son MP3 a 320 (song_notes.rs).
      insideCovers: ["Luces de ciudad", "Verano 2025"],
      songQuality: {
        "Luces de ciudad": { format: "MP4/M4A", codec: "ALAC", bits: 16, sample_rate: 44100, bitrate_kbps: 942, channels: 2, lossless: true },
        "Sinfonía en gris": { format: "MP4/M4A", codec: "ALAC", bits: 24, sample_rate: 96000, bitrate_kbps: 2710, channels: 2, lossless: true },
        Norte: { format: "MP4/M4A", codec: "AAC LC", bits: null, sample_rate: 44100, bitrate_kbps: 256, channels: 2, lossless: false },
      },
      // Solo en el móvil. Los archivos enteros (`ios_file`): cuánto tardan
      // en llegar (ms; "never", hasta que se cancelan) y si se cortan una vez.
      iosFileDelay: 0,
      iosFileCut: false,
      // La versión nueva que hay en GitHub: { version, url }.
      iosUpdate: null,
      // El inicio de sesión de iOS: "ok" (se renueva solo), "asks" (hace
      // falta el SMS: callado falla, y enseñado entra) o "closed" (hace falta
      // y se cierra sin entrar). `__harness.config.iosLogin` lo cambia.
      iosLogin: "ok",
      // La sesión, caducada: todo lo que pregunta a O2 falla hasta un login.
      iosSessionEnded: false,
      // Sin conexión: falla lo que pregunta a O2; lo guardado, no.
      offline: false,
      // Guarda cada listado que se da, como el backend, también al recargar.
      keepListings: false,
      // Una discoteca con estas canciones.
      songCount: null,
      // Subir desde el iPhone. Lo que se elige en los selectores (una lista, o
      // cuántas fotos), y las que el acceso limitado no deja leer.
      iosPhotos: 3,
      iosUnreadable: 0,
      iosFiles: null,
      // Lo que se contesta al pedir permiso para ver las fotos.
      photosAnswer: "authorized",
      // La red («wifi», «mobile» o «none»), si iOS ha parado la app, y si se
      // puede subir con datos móviles. `__harness.uploads(…)` los cambia.
      iosNetwork: "wifi",
      iosCut: false,
      iosMobileData: false,
      iosOnce: false,
      /** La copia automática, como la cuenta `ios_backup`. Aparte: lo que
       * concede al pedir permiso (`grants`), lo que encuentra de antes
       * (`found`) y lo que tarda en mirarlo (`slow`, ms por paso). */
      iosBackup: {
        enabled: false, videos: true, live_videos: false, access: "not_determined", looking: null, left: 0,
        waiting: { photos: 0, videos: 0, bytes: 0 }, failed: 0, earlier: 0, up_to_date: null,
        wakes: 0, woken: null, problem: null,
      },
      // La cola sube de verdad, de una en una. null: no se mueve, como en el
      // escritorio. `ms`: lo que tarda cada una; `pace`: en
      // cuántos avisos (4); `hold`: el nombre de una que
      // se queda a medias; `there`, `conflicts` y `fail` ({nombre: mensaje}):
      // las que ya estaban, las que tienen otra versión y las que fallan.
      uploading: null,
    },
    window.__HARNESS_CONFIG__ || {},
  );
  if (!F) throw new Error("harness: falta __HARNESS_FIXTURE__");
  // Lo que un escenario cambia a mitad (`__harness.configure`) sigue al
  // recargar la página, como seguiría lo que simula.
  const CHANGED = "harness.config";
  Object.assign(C, JSON.parse(sessionStorage.getItem(CHANGED) ?? "{}"));
  function configure(change) {
    Object.assign(C, change);
    sessionStorage.setItem(CHANGED, JSON.stringify({ ...JSON.parse(sessionStorage.getItem(CHANGED) ?? "{}"), ...change }));
  }
  for (const [index, place] of C.extraPlaces.entries()) {
    F.labels.places.push({ id: 780_000 + index, name: place.name, location: { lat: place.lat, lon: place.lon }, files: place.files });
  }

  for (let index = 0; index < C.extraPeople; index++) {
    F.labels.people.push({ id: 790_000 + index, name: `Persona ${7 + index}`, files: 8 });
  }
  C.peopleNames.forEach((name, index) => {
    const person = F.labels.people[index];
    if (person) person.name = name || String(person.id);
  });

  // `songCount`: una discoteca grande, con esas canciones inventadas además
  // de las de la cuenta (12 por álbum y 5 álbumes por artista).
  for (let i = F.songs.length; i < (Number(C.songCount) || 0); i++) {
    const album = Math.floor(i / 12);
    const file = { ...F.songs[0].file, name: `Pista ${i}.mp3`, normal_id: 700_000 + i, parts: [] };
    F.songs.push({
      ...F.songs[0],
      file,
      path: `/Música/Grande/${album}/${file.name}`,
      title: `Canción número ${i}`,
      artist: `Grupo ${Math.floor(album / 5)}`,
      album: `Álbum ${album}`,
      track: (i % 12) + 1,
      genre: `Género ${album % 9}`,
    });
  }

  /** Comandos contestándose ahora (sin contar los que no acaban nunca). */
  const state = { pending: 0 };
  const clone = (value) => (value === undefined ? undefined : JSON.parse(JSON.stringify(value)));
  const calls = [];
  const unknown = [];
  const dialogs = [];
  const writtenPlaylists = [];

  // ---------- Imágenes sintéticas (SVG en data URL) ----------

  function rng(seed) {
    let a = seed >>> 0;
    return () => {
      a = (a + 0x6d2b79f5) >>> 0;
      let t = a;
      t = Math.imul(t ^ (t >>> 15), t | 1);
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }
  const svgUrl = (svg) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;

  function hills(r, w, h, base, amp, freq) {
    const phase = r() * Math.PI * 2;
    let d = `M0 ${h}`;
    for (let x = 0; x <= w; x += w / 24) {
      d += ` L${x.toFixed(1)} ${(h * base + Math.sin((x / w) * freq + phase) * h * amp).toFixed(1)}`;
    }
    return `${d} L${w} ${h} Z`;
  }

  /** Una «foto»: cielo, sol y colinas; los vídeos, más oscuros (atardecer). */
  function sceneSvg(seed, w, h, video = false) {
    const r = rng(seed);
    const hue = Math.floor(r() * 360);
    const light = video ? 46 : 80;
    const sx = w * (0.2 + r() * 0.6);
    const sy = h * (0.16 + r() * 0.22);
    return svgUrl(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
        `<defs><linearGradient id="s" x1="0" y1="0" x2="0" y2="1">` +
        `<stop offset="0" stop-color="hsl(${hue} 70% ${light}%)"/>` +
        `<stop offset="1" stop-color="hsl(${(hue + 40) % 360} 60% ${light - 22}%)"/></linearGradient></defs>` +
        `<rect width="${w}" height="${h}" fill="url(#s)"/>` +
        `<circle cx="${sx.toFixed(1)}" cy="${sy.toFixed(1)}" r="${(Math.min(w, h) * 0.08).toFixed(1)}" fill="hsl(${(hue + 20) % 360} 90% ${video ? 70 : 92}%)"/>` +
        `<path d="${hills(r, w, h, 0.62, 0.07, 5)}" fill="hsl(${(hue + 150) % 360} 38% ${video ? 26 : 42}%)"/>` +
        `<path d="${hills(r, w, h, 0.78, 0.05, 8)}" fill="hsl(${(hue + 170) % 360} 45% ${video ? 16 : 30}%)"/>` +
        `</svg>`,
    );
  }

  /** La primera página de un PDF: cabecera de color y líneas de texto. */
  function pdfSvg(seed, w, h) {
    const r = rng(seed);
    const hue = Math.floor(r() * 360);
    let lines = "";
    const margin = w * 0.1;
    for (let y = h * 0.26; y < h * 0.9; y += h * 0.045) {
      const len = (w - margin * 2) * (0.55 + r() * 0.45);
      lines += `<rect x="${margin}" y="${y.toFixed(1)}" width="${len.toFixed(1)}" height="${(h * 0.014).toFixed(1)}" rx="2" fill="#cbd5e1"/>`;
    }
    return svgUrl(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
        `<rect width="${w}" height="${h}" fill="#ffffff"/>` +
        `<rect width="${w}" height="${(h * 0.12).toFixed(1)}" fill="hsl(${hue} 55% 45%)"/>` +
        `<rect x="${margin}" y="${(h * 0.16).toFixed(1)}" width="${(w * 0.5).toFixed(1)}" height="${(h * 0.035).toFixed(1)}" rx="3" fill="#334155"/>` +
        lines +
        `</svg>`,
    );
  }

  /** Una «cara» abstracta para Personas (sin rasgos). */
  function personSvg(seed, w, h) {
    const r = rng(seed);
    const hue = Math.floor(r() * 360);
    return svgUrl(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
        `<rect width="${w}" height="${h}" fill="hsl(${hue} 45% 78%)"/>` +
        `<circle cx="${w / 2}" cy="${h * 0.4}" r="${w * 0.18}" fill="hsl(${hue} 30% 42%)"/>` +
        `<ellipse cx="${w / 2}" cy="${h * 0.98}" rx="${w * 0.34}" ry="${h * 0.3}" fill="hsl(${hue} 30% 42%)"/>` +
        `</svg>`,
    );
  }

  /**
   * La portada grande de una persona (`preview`): una escena con un retrato
   * abstracto (pelo, cara, cuello, ropa; sin rasgos) en un sitio que depende
   * de `seed`, y dónde está su cara (`face`, en fracciones), como la CLI 2.1
   * da `labels --json`. La app la recorta en un círculo.
   */
  function portrait(seed, w, h) {
    const r = rng(seed * 7 + 3);
    const hue = Math.floor(r() * 360);
    const skin = [`hsl(28 52% ${68 + Math.floor(r() * 12)}%)`, "hsl(24 42% 52%)", "hsl(20 38% 38%)", "hsl(30 48% 60%)"][Math.floor(r() * 4)];
    const hair = [`hsl(${Math.floor(r() * 40)} 35% 22%)`, "hsl(40 20% 15%)", "hsl(30 45% 35%)", "hsl(0 0% 70%)"][Math.floor(r() * 4)];
    const shirt = `hsl(${Math.floor(r() * 360)} 45% 45%)`;
    const radius = h * (0.11 + r() * 0.05);
    const cx = w * (0.25 + r() * 0.5);
    const cy = h * (0.3 + r() * 0.15);
    const svg =
      `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
      `<defs><linearGradient id="b" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 45% 82%)"/>` +
      `<stop offset="1" stop-color="hsl(${(hue + 50) % 360} 40% 62%)"/></linearGradient></defs>` +
      `<rect width="${w}" height="${h}" fill="url(#b)"/>` +
      `<path d="${hills(r, w, h, 0.82, 0.04, 6)}" fill="hsl(${(hue + 160) % 360} 30% 45%)" opacity="0.6"/>` +
      `<ellipse cx="${cx}" cy="${cy + radius * 3.1}" rx="${radius * 2.1}" ry="${radius * 1.5}" fill="${shirt}"/>` +
      `<rect x="${cx - radius * 0.38}" y="${cy + radius * 0.6}" width="${radius * 0.76}" height="${radius * 1.2}" rx="${radius * 0.3}" fill="${skin}"/>` +
      `<circle cx="${cx}" cy="${cy}" r="${radius}" fill="${skin}"/>` +
      `<path d="M${cx - radius * 1.02} ${cy - radius * 0.05} A${radius * 1.02} ${radius * 1.1} 0 0 1 ${cx + radius * 1.02} ${cy - radius * 0.05} ` +
      `L${cx + radius * 0.92} ${cy - radius * 0.35} Q${cx} ${cy - radius * 0.62} ${cx - radius * 0.92} ${cy - radius * 0.35} Z" fill="${hair}"/>` +
      `</svg>`;
    return {
      url: svgUrl(svg),
      face: {
        x: +((cx - radius) / w).toFixed(4),
        y: +((cy - radius * 1.1) / h).toFixed(4),
        w: +((radius * 2) / w).toFixed(4),
        h: +((radius * 2.1) / h).toFixed(4),
      },
    };
  }

  /** Una portada de disco (O2 la da de algunos): formas sobre un color. */
  function coverSvg(seed, size) {
    const r = rng(seed);
    const hue = Math.floor(r() * 360);
    let shapes = "";
    for (let i = 0; i < 4; i++) {
      const x = (r() * size).toFixed(1);
      const y = (r() * size).toFixed(1);
      shapes += `<circle cx="${x}" cy="${y}" r="${(size * (0.12 + r() * 0.25)).toFixed(1)}" fill="hsl(${(hue + 40 * i) % 360} 60% ${50 + i * 8}%)" opacity="0.8"/>`;
    }
    return svgUrl(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${size} ${size}">` +
        `<rect width="${size}" height="${size}" fill="hsl(${hue} 35% 22%)"/>${shapes}</svg>`,
    );
  }

  // ---------- Árbol de carpetas y archivos ----------

  const VIDEO = /\.(mov|mp4|m4v|3gp|avi|mkv|webm)$/i;
  const IMAGE = /\.(jpe?g|png|heic|heif|gif|webp|tiff?)$/i;
  const PDF = /\.pdf$/i;
  const AUDIO = /\.(mp3|m4a|flac|wav|aac|ogg)$/i;
  const DOC = /\.(pdf|docx?|xlsx?|pptx?|odt|ods|odp|txt|rtf|epub)$/i;

  /** Todo archivo conocido, por ID: para miniaturas y búsquedas. */
  const files = new Map();
  /** IDs a los que O2 «aún no» ha hecho miniatura. */
  const noThumbnail = new Set();

  function register(list, folderPath) {
    for (const f of list) {
      if (f.normal_id != null) files.set(f.normal_id, { file: f, folderPath });
    }
    return list;
  }

  const folders = new Map(Object.entries(F.folders).map(([id, f]) => [Number(id), f]));
  for (const f of folders.values()) register(f.files, f.path);
  register(F.root.files, "/");

  let generatedId = 300_000;
  const madridIso = (ms) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
  function logicalFile(name, size, date, added = date) {
    return {
      name,
      size,
      date,
      added,
      chunked: false,
      cli_split: false,
      manifest_id: null,
      normal_id: generatedId++,
      parts: [],
      incomplete: false,
    };
  }

  /** El contenido de una carpeta que fixture.mjs solo describe (`gen`). */
  function generated(entry) {
    if (entry.generatedFiles) return entry.generatedFiles;
    const r = rng(entry.id);
    const list = [];
    const start = Date.UTC(2023 + (entry.id % 3), entry.id % 11, 2);
    const count = C.folderCounts[entry.path] ?? entry.count;
    for (let i = 0; i < count; i++) {
      const when = madridIso(start + i * 3_600_000 * (2 + Math.floor(r() * 30)));
      if (entry.gen === "photos") {
        const video = i % 9 === 4;
        const name = video ? `VID_${4400 + entry.id + i}.mp4` : `IMG_${3000 + (entry.id % 900) + i}.jpg`;
        list.push(logicalFile(name, Math.round((video ? 60 + r() * 400 : 2 + r() * 4) * 1024 ** 2), when));
      } else if (entry.gen === "scans") {
        list.push(logicalFile(`Escaneo ${String(i + 1).padStart(3, "0")}.jpg`, Math.round((1 + r() * 3) * 1024 ** 2), when));
      } else if (entry.gen === "slides") {
        const ext = i % 3 === 0 ? "pdf" : "pptx";
        list.push(logicalFile(`Presentación ${String(i + 1).padStart(2, "0")}.${ext}`, Math.round((0.5 + r() * 12) * 1024 ** 2), when));
      } else {
        const ext = ["docx", "pdf", "xlsx", "pdf", "txt"][i % 5];
        list.push(logicalFile(`Documento ${String(i + 1).padStart(2, "0")}.${ext}`, Math.round((20 + r() * 900) * 1024), when));
      }
    }
    entry.generatedFiles = register(list, entry.path);
    return list;
  }

  const filesOf = (entry) => (entry.gen ? generated(entry) : entry.files);

  function folderSize(entry) {
    let size = filesOf(entry).reduce((sum, f) => sum + f.size, 0);
    for (const id of entry.folders) size += folderSize(folders.get(id));
    return size;
  }

  /** Una carpeta como `RemoteFolder`. */
  const remoteFolder = (entry) => ({
    id: entry.id,
    name: entry.name,
    files: filesOf(entry).length,
    size: folderSize(entry),
  });

  // ---------- Cámara ----------

  /** Los años de Cámara: los de fixture.mjs, ninguno con `emptyCamera` o, con `cameraCount`, una
   * cuenta grande (como la de verdad, decenas de miles) repartida de 2012 a 2026. */
  function cameraPlan() {
    if (C.emptyCamera) return [];
    const total = Number(C.cameraCount) || 0;
    if (!total) return F.cameraYears;
    const years = [];
    const weights = [];
    for (let year = 2026; year >= 2012; year--) {
      years.push(String(year));
      weights.push(year >= 2020 ? 3 : year >= 2016 ? 2 : 1);
    }
    const sum = weights.reduce((a, b) => a + b, 0);
    const undated = 60;
    const plan = years.map((year, i) => ({ year, count: Math.floor(((total - undated) * weights[i]) / sum) }));
    plan[0].count += total - undated - plan.reduce((a, b) => a + b.count, 0);
    plan.push({ year: "Sin fecha", count: undated });
    return plan;
  }

  let cameraFiles = null;
  function camera() {
    if (cameraFiles) return cameraFiles;
    cameraFiles = [];
    const r = rng(2026);
    for (const { year, count } of cameraPlan()) {
      for (let i = 0; i < count; i++) {
        const known = year !== "Sin fecha";
        const ms = known ? Date.UTC(Number(year), 0, 1) + Math.floor(r() * 330) * 86_400_000 + Math.floor(r() * 86_400_000) : 0;
        const video = i % 8 === 3;
        const name = video
          ? `VID_${year === "Sin fecha" ? "0000" : year}${String(1000 + i)}.mp4`
          : `IMG_${known ? year.slice(2) : "00"}${String(i + 100).padStart(4, "0")}.jpg`;
        const size = Math.round((video ? 40 + r() * 500 : 1.5 + r() * 5) * 1024 ** 2);
        const date = known ? madridIso(ms) : null;
        cameraFiles.push({ year, file: logicalFile(name, size, date, known ? madridIso(ms + 86_400_000) : madridIso(Date.UTC(2026, 10, 3))) });
      }
    }
    register(cameraFiles.map((c) => c.file), "/");
    return cameraFiles;
  }

  function cameraYears() {
    const all = camera();
    const folder = (key, name, list, kind) => ({
      key,
      name,
      files: list.length,
      size: list.reduce((sum, c) => sum + c.file.size, 0),
      kind,
    });
    return [
      folder("camera/all", "Todo", all, "all"),
      ...cameraPlan().map(({ year }) =>
        folder(year === "Sin fecha" ? "camera/unknown" : `camera/${year}`, year, all.filter((c) => c.year === year), "year"),
      ),
    ];
  }

  // ---------- Música ----------

  const fold = (text) => (text ?? "").toLowerCase();
  const folderOf = (path) => {
    const at = (path ?? "/").lastIndexOf("/");
    return at <= 0 ? "/" : path.slice(0, at);
  };

  /** Como `album_keys` (commands.rs): `<artista>\u001f<álbum>` en minúsculas. */
  function albumKeys(songs) {
    const shelves = new Map();
    for (const song of songs) {
      const album = fold(song.album);
      const artist = fold(song.artist);
      if (!album || !artist) continue;
      const key = `${album}|${folderOf(song.path)}`;
      const shelf = shelves.get(key) ?? { artists: new Set(), tracks: new Map(), two: false };
      shelves.set(key, shelf);
      if (song.track != null) {
        if (!shelf.tracks.has(song.track)) shelf.tracks.set(song.track, artist);
        shelf.two ||= shelf.tracks.get(song.track) !== artist;
      }
      shelf.artists.add(artist);
    }
    return songs.map((song) => {
      const album = fold(song.album);
      if (!album) return "\u001f";
      const shelf = shelves.get(`${album}|${folderOf(song.path)}`);
      let artist = fold(song.artist);
      if (shelf && shelf.artists.size > 1 && !shelf.two) artist = "varios artistas";
      else if (shelf && shelf.artists.size === 1) artist = [...shelf.artists][0];
      return `${artist}\u001f${album}`;
    });
  }

  const songKeys = albumKeys(F.songs);

  function musicAlbums() {
    const albums = new Map();
    F.songs.forEach((song, index) => {
      const key = songKeys[index];
      const [artist, album] = key.split("\u001f");
      const entry = albums.get(key) ?? { key, album, artist, name: null, artistTag: null, files: 0, size: 0 };
      albums.set(key, entry);
      entry.files++;
      entry.size += song.file.size;
      entry.name ??= song.album;
      entry.artistTag ??= song.artist;
    });
    return [...albums.values()]
      .sort((a, b) => Number(!a.album) - Number(!b.album) || (a.album < b.album ? -1 : a.album > b.album ? 1 : 0) || (a.artist < b.artist ? -1 : 1))
      .map((a) => ({
        key: `media:music-album:${a.key}`,
        name: a.name ?? "Sin álbum",
        files: a.files,
        size: a.size,
        kind: "music-album",
        ...(a.album ? { artist: a.artist === "varios artistas" ? "Varios artistas" : a.artistTag ?? undefined } : {}),
        ...(a.name && COVERED.has(a.name) ? { thumbnail: coverSvg(a.name.length * 97 + 11, 320) } : {}),
      }));
  }

  function musicArtists() {
    const artists = new Map();
    F.songs.forEach((song, index) => {
      const key = fold(song.artist);
      const entry = artists.get(key) ?? { key, name: null, files: 0, size: 0, albums: new Set(), cover: null };
      artists.set(key, entry);
      entry.files++;
      entry.size += song.file.size;
      entry.name ??= song.artist;
      if (song.album) entry.albums.add(songKeys[index]);
      entry.cover ??= coverOf(song);
    });
    return [...artists.values()]
      .sort((a, b) => Number(!a.key) - Number(!b.key) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0))
      .map((a) => ({
        key: `media:music-artist:${a.key}`,
        name: a.name ?? "Sin artista",
        files: a.files,
        size: a.size,
        kind: "music-artist",
        albums: a.albums.size,
        ...(!a.key || !a.cover ? {} : { thumbnail: a.cover }),
      }));
  }

  function musicGenres() {
    const genres = new Map();
    for (const song of F.songs) {
      const key = fold(song.genre);
      const entry = genres.get(key) ?? { key, name: null, files: 0, size: 0, artists: new Set(), cover: null };
      genres.set(key, entry);
      entry.files++;
      entry.size += song.file.size;
      entry.name ??= song.genre;
      if (song.artist) entry.artists.add(fold(song.artist));
      entry.cover ??= coverOf(song);
    }
    return [...genres.values()]
      .sort((a, b) => Number(!a.key) - Number(!b.key) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0))
      .map((g) => ({
        key: `media:music-genre:${g.key}`,
        name: g.name ?? "Sin género",
        files: g.files,
        size: g.size,
        kind: "music-genre",
        artists: g.artists.size,
        ...(!g.key || !g.cover ? {} : { thumbnail: g.cover }),
      }));
  }

  function musicFolders() {
    const byFolder = new Map();
    for (const song of F.songs) {
      const folder = folderOf(song.path);
      const entry = byFolder.get(folder) ?? { files: 0, size: 0 };
      byFolder.set(folder, entry);
      entry.files++;
      entry.size += song.file.size;
    }
    return [...byFolder.entries()]
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([folder, entry]) => ({
        key: `media:music-folder:${folder}`,
        name: folder === "/" ? "O2 Cloud (raíz)" : folder.replace(/^\//, ""),
        files: entry.files,
        size: entry.size,
        kind: "music-folder",
      }));
  }

  // Dos álbumes con portada de O2; el resto, sin ella (la app hace una).
  const COVERED = new Set(["Mareas", "Norte"]);
  const coverOf = (song) => (song.album && COVERED.has(song.album) ? coverSvg(song.album.length * 97 + 11, 320) : null);

  // Papelera: lo que ya no está, y lo que hace cada acción (TrashOutcome).
  const trashGone = new Set();
  function trashOutcome(items) {
    const out = { done: [], failed: [], warnings: [] };
    for (const { id, kind } of items) {
      const key = `${kind}:${id}`;
      const name = F.trash.items.find((item) => item.id === id && item.kind === kind)?.name ?? String(id);
      const error = C.trashFails[key];
      if (error) {
        out.failed.push({ id, kind, name, error });
      } else {
        trashGone.add(key);
        out.done.push({ id, kind, name });
      }
    }
    return out;
  }

  /** Lo leído de las canciones, en orden (para el arnés). */
  const musicReads = [];
  window.__musicReads = musicReads;
  /** Una portada como la que lleva dentro una canción: un JPEG. */
  function coverJpeg(seed) {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 480;
    const paint = canvas.getContext("2d");
    const shade = paint.createLinearGradient(0, 0, 480, 480);
    shade.addColorStop(0, `hsl(${seed % 360} 62% 58%)`);
    shade.addColorStop(1, `hsl(${(seed + 70) % 360} 55% 28%)`);
    paint.fillStyle = shade;
    paint.fillRect(0, 0, 480, 480);
    paint.fillStyle = `hsl(${(seed + 180) % 360} 70% 78%)`;
    paint.beginPath();
    paint.arc(160 + (seed % 160), 200, 110, 0, 7);
    paint.fill();
    const text = atob(canvas.toDataURL("image/jpeg", 0.8).split(",")[1]);
    return Uint8Array.from(text, (letter) => letter.charCodeAt(0)).buffer;
  }

  const streamUrl = (id) => `https://media.harness.invalid/stream/${id}.wav`;
  function tracks() {
    return F.songs.map((song, index) => ({
      id: song.file.normal_id,
      name: song.file.name,
      path: song.path,
      duration: song.duration,
      url: streamUrl(song.file.normal_id),
      title: song.title,
      artist: song.artist,
      album: song.album,
      track: song.track,
      genre: song.genre,
      album_key: songKeys[index],
      ...(coverOf(song) ? { thumbnail: coverOf(song) } : {}),
    }));
  }

  // ---------- Recuerdos ----------

  const labelKinds = { moments: "moments", places: "places", people: "people" };
  function labelFolder(kind, label) {
    const folder = {
      key: `label:${label.id}`,
      name: label.name,
      files: label.files,
      size: 0,
      kind: `label-${kind}`,
    };
    folder.thumbnail = kind === "people" ? personSvg(label.id, 320, 320) : sceneSvg(label.id, 480, 320);
    if (kind === "people") {
      // CLI 2.1: the cover, large, and where the face is in it.
      const picture = portrait(label.id, 1440, 1080);
      folder.preview = picture.url;
      folder.face = picture.face;
    }
    if (label.location) folder.location = label.location;
    if (kind === "moments" && label.date) folder.date = `${label.date}T12:00:00Z`;
    return folder;
  }

  function findLabel(id) {
    for (const kind of Object.keys(labelKinds)) {
      const label = F.labels[kind].find((l) => String(l.id) === String(id));
      if (label) return { kind, label };
    }
    return null;
  }

  const labelFileCache = new Map();
  function labelFiles(id) {
    if (labelFileCache.has(id)) return labelFileCache.get(id);
    const found = findLabel(id);
    if (!found) throw "Etiqueta no válida";
    const { label } = found;
    const r = rng(label.id);
    const base = label.date ? Date.parse(`${label.date}T09:00:00Z`) : Date.UTC(2025, 4, 1);
    const list = [];
    for (let i = 0; i < Math.min(label.files, 240); i++) {
      const video = i % 10 === 7;
      const name = video ? `VID_${String(label.id).slice(-3)}${i}.mp4` : `IMG_${5000 + ((label.id * 7) % 3000) + i}.jpg`;
      list.push(logicalFile(name, Math.round((video ? 50 + r() * 300 : 1.8 + r() * 4) * 1024 ** 2), madridIso(base + i * 1_900_000)));
    }
    register(list, "/");
    labelFileCache.set(id, list);
    return list;
  }

  /** `labels remove`: takes those photos out of a person. */
  function takeFromPerson(id, out) {
    const found = findLabel(id);
    if (found?.kind !== "people") throw "Esa persona ya no está. Recarga la vista y vuelve a intentarlo.";
    const gone = new Set(out.map(Number));
    const list = labelFiles(String(id)).filter((f) => !gone.has(f.normal_id));
    labelFileCache.set(String(id), list);
    found.label.files = list.length;
    return null;
  }

  // ---------- Listados ----------

  const listing = (extra) => ({ path: "/", folders: [], files: [], warnings: [], virtual_folders: [], stale: false, ...extra });

  /** Recientes: every file of the account, the newest added first (the
   * same moment, by name), each with its folder, as `home::recent`. */
  function recentFiles(limit = 300) {
    camera();
    for (const entry of folders.values()) filesOf(entry);
    const all = [...files.values()]
      .filter(({ file }) => file.added)
      .map(({ file, folderPath }) => ({ ...file, folder_path: folderPath }));
    all.sort((a, b) => (a.added !== b.added ? (a.added < b.added ? 1 : -1) : fold(a.name).localeCompare(fold(b.name))));
    return all.slice(0, limit);
  }

  /** Inicio: Recientes' first ones and what takes the space, by kind, as
   * `home_overview_of` (home.rs: the kinds as the CLI's `find --type`;
   * Documentos, everything else). */
  const PHOTO_KIND = /\.(jpe?g|jfif|png|gif|webp|hei[cf]|avif|bmp|tiff?|svg|ico|dng|cr[23]|nef|arw|raf|orf|rw2)$/i;
  const VIDEO_KIND = /\.(mp4|m4v|mov|avi|mkv|webm|3gp|3g2|mpe?g|mts|m2ts|wmv|flv|vob|ogv)$/i;
  const MUSIC_KIND = /\.(mp3|m4a|wav|flac|aac|ogg|oga|opus|wma|aiff?|alac|amr|midi?)$/i;
  function homeOverview() {
    if (C.emptyAccount) return { recent: [], kinds: [] };
    const recent = recentFiles(8);
    const kinds = ["photos", "videos", "music", "documents"].map((kind) => ({ kind, bytes: 0, files: 0 }));
    for (const { file } of files.values()) {
      const at = PHOTO_KIND.test(file.name) ? 0 : VIDEO_KIND.test(file.name) ? 1 : MUSIC_KIND.test(file.name) ? 2 : 3;
      kinds[at].bytes += file.size;
      kinds[at].files += 1;
    }
    return { recent, kinds: kinds.filter((kind) => kind.files).sort((a, b) => b.bytes - a.bytes) };
  }

  /** Inicio's folders, as `du`'s `folder_limit`: the account's and those
   * the trash lists (which may hold more). */
  function homeFolders() {
    if (C.homeFolders !== undefined) return C.homeFolders;
    const trashed = C.emptyTrash ? 0 : F.trash.items.filter((item) => item.kind === "folder").length;
    return { used: folders.size + trashed, max: 10_000, account: folders.size, trash: trashed, at_least: trashed > 0 };
  }

  /** Una carpeta con todo lo que tiene dentro: su tamaño, archivos y subcarpetas. */
  function folderStats(entry) {
    let size = filesOf(entry).reduce((sum, f) => sum + f.size, 0);
    let filesCount = filesOf(entry).length;
    let subfolders = 0;
    for (const id of entry.folders) {
      const child = folders.get(id);
      if (!child) continue;
      const stats = folderStats(child);
      size += stats.size;
      filesCount += stats.files;
      subfolders += 1 + stats.folders;
    }
    return { size, files: filesCount, folders: subfolders };
  }

  /** `du -d 1` de la raíz, como `home_du` (home.rs): sus carpetas de primer nivel. */
  function homeDu() {
    if (C.homeDu !== undefined) return C.homeDu;
    if (C.emptyAccount) return { path: "/", bytes: 0, files: 0, folders: 0, rows: [] };
    const rows = F.root.folders
      .map((id) => folders.get(id))
      .filter(Boolean)
      .map((entry) => {
        const stats = folderStats(entry);
        return { id: entry.id, name: entry.name, path: entry.path, folderid: F.root.id, size: stats.size, files: stats.files, folders: stats.folders, depth: 1 };
      })
      .sort((a, b) => b.size - a.size || a.name.localeCompare(b.name, "es"));
    const bytes = rows.reduce((sum, row) => sum + row.size, 0) + F.root.files.reduce((sum, f) => sum + f.size, 0);
    const filesCount = rows.reduce((sum, row) => sum + row.files, 0) + F.root.files.length;
    return { path: "/", bytes, files: filesCount, folders: rows.length, rows };
  }

  function listDir({ folderId, path, virtualPath, fresh }) {
    const v = virtualPath ?? null;
    if (v?.startsWith("labels:")) {
      const kind = v.slice("labels:".length);
      // With face recognition off, the service has no people.
      const labels = kind === "people" && facesNow !== "on" ? [] : (F.labels[kind] ?? []);
      return listing({ virtual_folders: labels.map((label) => labelFolder(kind, label)) });
    }
    if (v?.startsWith("label:")) return listing({ files: labelFiles(v.slice("label:".length)) });
    // Música's listings come with their songs' tags (`tracks`), as the backend's.
    if (v?.startsWith("media:music-folder:")) {
      const folder = v.slice("media:music-folder:".length);
      const inFolder = F.songs.filter((s) => folderOf(s.path) === folder);
      const ids = new Set(inFolder.map((s) => s.file.normal_id));
      return listing({ files: inFolder.map((s) => s.file), tracks: tracks().filter((t) => ids.has(t.id)) });
    }
    if (v?.startsWith("media:music-album:")) {
      const key = v.slice("media:music-album:".length);
      const inAlbum = F.songs.filter((_, i) => songKeys[i] === key);
      inAlbum.sort((a, b) => (a.track ?? 1e9) - (b.track ?? 1e9) || fold(a.file.name).localeCompare(fold(b.file.name)));
      return listing({ files: inAlbum.map((s) => s.file), tracks: tracks().filter((t) => t.album_key === key) });
    }
    if (v?.startsWith("media:music-artist:")) {
      const key = v.slice("media:music-artist:".length);
      const inArtist = F.songs.filter((s) => fold(s.artist) === key);
      inArtist.sort((a, b) => {
        const [aa, ab] = [fold(a.album), fold(b.album)];
        return (
          Number(!aa) - Number(!ab) ||
          (aa < ab ? -1 : aa > ab ? 1 : 0) ||
          (a.track ?? 1e9) - (b.track ?? 1e9) ||
          fold(a.file.name).localeCompare(fold(b.file.name))
        );
      });
      return listing({ files: inArtist.map((s) => s.file), tracks: tracks().filter((t) => fold(t.artist) === key) });
    }
    if (v?.startsWith("media:music-genre:")) {
      const key = v.slice("media:music-genre:".length);
      const inGenre = F.songs.filter((s) => fold(s.genre) === key);
      inGenre.sort((a, b) => {
        const [aa, ab] = [fold(a.artist), fold(b.artist)];
        const [ba, bb] = [fold(a.album), fold(b.album)];
        return (
          Number(!aa) - Number(!ab) ||
          (aa < ab ? -1 : aa > ab ? 1 : 0) ||
          Number(!ba) - Number(!bb) ||
          (ba < bb ? -1 : ba > bb ? 1 : 0) ||
          (a.track ?? 1e9) - (b.track ?? 1e9) ||
          fold(a.file.name).localeCompare(fold(b.file.name))
        );
      });
      return listing({ files: inGenre.map((s) => s.file), tracks: tracks().filter((t) => fold(t.genre) === key) });
    }
    if (v === "media:music") {
      return listing({
        files: F.songs.map((s) => s.file),
        virtual_folders: [...musicAlbums(), ...musicArtists(), ...musicGenres(), ...musicFolders()],
        tracks: tracks(),
      });
    }
    if (v === "media:documents") {
      // Each with the folder it is in (Documentos' «Ubicación»).
      const docs = [];
      for (const { file, folderPath } of files.values()) if (DOC.test(file.name)) docs.push({ ...file, folder_path: folderPath });
      return listing({ files: docs });
    }
    if (v === "recent") return listing({ files: recentFiles() });
    // Cámara: its years (the list) and all its photos (the grid).
    if (v === "camera") return listing({ virtual_folders: cameraYears(), files: camera().map((c) => c.file) });
    if (v?.startsWith("camera/")) {
      const year = v.slice("camera/".length);
      const all = camera();
      const chosen = year === "all" ? all : all.filter((c) => c.year === (year === "unknown" ? "Sin fecha" : year));
      return listing({ files: chosen.map((c) => c.file) });
    }
    if (v) throw `Vista desconocida: ${v}`;
    if (folderId == null && (!path || path === "/")) {
      const virtual = [];
      if (settings.group_camera) {
        const all = camera();
        virtual.push({ key: "camera", name: "Cámara", files: all.length, size: all.reduce((s, c) => s + c.file.size, 0), kind: "camera" });
      }
      return listing({
        folders: F.root.folders.map((id) => remoteFolder(folders.get(id))),
        files: F.root.files,
        virtual_folders: virtual,
      });
    }
    // Por su ID, o por su ruta (`ls /Viajes`: las carpetas del camino a una fijada).
    const entry =
      folderId == null ? [...folders.values()].find((f) => f.path === path) : folders.get(Number(folderId));
    if (!entry) throw `No existe la carpeta ${folderId ?? path}`;
    // Lo que «Mostrar en su carpeta» encontró el 10 dic 2026: el listado que
    // el backend guardaba por la ruta de una carpeta nueva (vacía, con la
    // subcarpeta hecha en ella), aparte del que tenía por su ID.
    if (folderId == null && !fresh && C.staleListings.includes(entry.path)) {
      return listing({ path: entry.path, folders: entry.folders.map((id) => remoteFolder(folders.get(id))), stale: true });
    }
    if (C.savedListings.includes(entry.path)) {
      if (fresh) {
        if (C.freshFails.includes(entry.path)) throw "No se ha podido conectar con O2 Cloud. Comprueba la conexión.";
        refreshedListings.add(entry.path);
      } else if (!refreshedListings.has(entry.path)) {
        return listing({
          path: entry.path,
          folders: entry.folders.map((id) => remoteFolder(folders.get(id))),
          files: filesOf(entry).slice(0, -1),
          stale: true,
        });
      }
    }
    return listing({
      path: entry.path,
      folders: entry.folders.map((id) => remoteFolder(folders.get(id))),
      files: filesOf(entry),
    });
  }
  /** Las carpetas de `savedListings` ya pedidas de nuevo con éxito. */
  const refreshedListings = new Set();

  const normalize = (text) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();

  /** `find` con sus filtros, como `search_account`: texto y opciones. */
  function searchAccount({ filters }) {
    const f = filters ?? {};
    const needle = normalize(String(f.query ?? "").trim());
    const pattern = String(f.name ?? "").trim();
    const patternRe = pattern
      ? new RegExp(
          `^${normalize(pattern)
            .replace(/[.+^${}()|[\]\\]/g, "\\$&")
            .replace(/\*/g, ".*")
            .replace(/\?/g, ".")}$`,
        )
      : null;
    const sizeOf = (text) => {
      const match = /^(\d+(?:\.\d+)?)\s*([kmgt]?)i?b?$/i.exec(String(text ?? "").trim());
      if (!match) return null;
      const factor = { "": 1, k: 1024, m: 1024 ** 2, g: 1024 ** 3, t: 1024 ** 4 }[match[2].toLowerCase()];
      return Number(match[1]) * factor;
    };
    const minSize = sizeOf(f.min_size);
    const maxSize = sizeOf(f.max_size);
    const types = [...(f.types ?? [])];
    const kindOf = (name) => {
      if (PHOTO_KIND.test(name)) return "photo";
      if (VIDEO_KIND.test(name)) return "video";
      if (MUSIC_KIND.test(name)) return "music";
      return "document";
    };
    const orderOf = (value) => (value == null ? null : String(value).slice(0, 10));
    const within = String(f.within ?? "").trim();
    const withinPath = within && !/^\d+$/.test(within) ? within.replace(/\/+$/, "") || "/" : null;
    const nameOk = (name) => {
      const norm = normalize(name);
      return (!needle || norm.includes(needle)) && (!patternRe || patternRe.test(norm));
    };
    const fileOk = (file) => {
      const kind = kindOf(file.name);
      if (types.length && !types.includes(kind)) return false;
      if (minSize != null && file.size < minSize) return false;
      if (maxSize != null && file.size > maxSize) return false;
      if (f.after && orderOf(file.date) && orderOf(file.date) < f.after) return false;
      if (f.before && orderOf(file.date) && orderOf(file.date) > f.before) return false;
      if (f.added_after && orderOf(file.added) && orderOf(file.added) < f.added_after) return false;
      if (f.added_before && orderOf(file.added) && orderOf(file.added) > f.added_before) return false;
      return true;
    };
    const found = { folders: [], files: [], truncated: false };
    const includeFolders = types.length === 0 || types.includes("folder");
    const filesOnly =
      types.length > 0 && !types.includes("folder") ||
      minSize != null || maxSize != null || !!f.after || !!f.before || !!f.added_after || !!f.added_before;
    if (includeFolders && !filesOnly) {
      for (const entry of folders.values()) {
        if (entry.path === "/") continue;
        if (withinPath && !(entry.path === withinPath || entry.path.startsWith(`${withinPath}/`))) continue;
        if (nameOk(entry.name)) found.folders.push({ id: entry.id, name: entry.name, path: entry.path });
      }
    }
    found.folders.sort((a, b) => a.path.toLowerCase().localeCompare(b.path.toLowerCase()));
    const byFolder = new Map();
    for (const { file, folderPath } of files.values()) {
      if (withinPath && !(folderPath === withinPath || folderPath.startsWith(`${withinPath}/`))) continue;
      if (!nameOk(file.name) || !fileOk(file)) continue;
      const list = byFolder.get(folderPath) ?? [];
      byFolder.set(folderPath, list);
      list.push({ ...file, folder_path: folderPath });
    }
    found.files = [...byFolder.keys()].sort().flatMap((key) => byFolder.get(key));
    const sortKey = f.sort || "name";
    const sign = f.reverse ? -1 : 1;
    const cmp = (a, b) => {
      if (sortKey === "size") return sign * (a.size - b.size);
      if (sortKey === "date") return sign * String(a.date ?? "").localeCompare(String(b.date ?? ""));
      if (sortKey === "added") return sign * String(a.added ?? "").localeCompare(String(b.added ?? ""));
      return sign * fold(a.name).localeCompare(fold(b.name));
    };
    if (!filesOnly) found.folders.sort((a, b) => sign * fold(a.name).localeCompare(fold(b.name)));
    found.files.sort(cmp);
    // Como el backend: solo los primeros, y se dice que hay más.
    if (C.searchLimit && found.files.length > C.searchLimit) {
      found.files.length = C.searchLimit;
      found.truncated = true;
    }
    return found;
  }

  /** Every ID asked for with `file_thumbnails`, in order (for the harness). */
  const thumbnailIds = [];
  function fileThumbnails({ ids }) {
    thumbnailIds.push(...ids);
    const out = [];
    for (const id of ids) {
      const known = files.get(id);
      if (!known || noThumbnail.has(id)) continue;
      const name = known.file.name;
      const portrait = id % 5 === 2;
      if (PDF.test(name)) {
        out.push({ id, type: "file", thumbnail: pdfSvg(id, 240, 320), preview: pdfSvg(id, 1080, 1440) });
      } else if (VIDEO.test(name)) {
        out.push({ id, type: "video", thumbnail: sceneSvg(id, 320, 180, true), preview: sceneSvg(id, 1440, 810, true) });
      } else if (IMAGE.test(name)) {
        out.push({
          id,
          type: "picture",
          thumbnail: portrait ? sceneSvg(id, 240, 320) : sceneSvg(id, 320, 240),
          preview: portrait ? sceneSvg(id, 1080, 1440) : sceneSvg(id, 1440, 1080),
        });
      }
    }
    return out;
  }

  // Un vídeo recién subido y una foto: O2 aún no tiene su miniatura.
  for (const { file } of files.values()) {
    if (file.name === "IMG_2066.MOV" || file.name === "IMG_2082.HEIC") noThumbnail.add(file.normal_id);
  }

  // ---------- Estado que cambia ----------

  const settings = Object.assign(clone(F.settings), clone(C.settings) ?? {});
  // Ajustes › Caché: invented figures, or the scenario's.
  let cacheUsage = Object.assign(
    { listings: 1_380_000, transfers: 412_000_000, photos: 0, zips: 0, library: 24_000, pending: 380_000_000, webview: 96_500_000 },
    clone(C.cacheUsage) ?? {},
  );
  // A logout lasts when the window loads again (the app reloads after
  // one), until a login: as the CLI's session would.
  const LOGGED_OUT = "harness.loggedOut";
  const loggedOut = () => sessionStorage.getItem(LOGGED_OUT) === "1";
  let sessionCalls = 0;
  function session() {
    const sequence = Array.isArray(C.session) ? C.session : [C.session];
    const now = loggedOut() ? "out" : sequence[Math.min(sessionCalls++, sequence.length - 1)];
    if (now === "in") return signedIn(C.service);
    if (now === "unreadable") throw KEYCHAIN_REFUSED;
    return {
      logged_in: false,
      raw: "",
      phone: null,
      since: null,
      session: null,
      renews_silently: false,
      login: null,
      stored: null,
      profile: null,
      storage: null,
      service: null,
      services: clone(C.services),
      app_login: true,
    };
  }

  /** The backend's words when the keychain won't give the CLI the session
   * (cli_schema.rs, `message_for_app`). */
  const KEYCHAIN_REFUSED =
    "El llavero del sistema no ha dejado leer la sesión de O2: se denegó el permiso o está bloqueado. " +
    "Vuelve a intentarlo y, si el sistema pregunta, pulsa «Permitir siempre»; o cierra sesión y vuelve a entrar.";

  /** The session of `service`, as `status` says it (SessionStatus,
   * types.rs). `renewing`: the CLI's app login, expired; the next command
   * renews it, so the backend counts it as logged in. */
  function signedIn(service) {
    const session = { ...clone(F.session), service, services: clone(C.services), app_login: true };
    if (C.renewing) Object.assign(session, { session: "expired", renews_silently: true, login: "app", storage: null });
    return session;
  }

  // Face recognition (`faces --json`): `set_faces` changes it as the CLI
  // would, and turning it off without the user's yes is refused, as the
  // backend does.
  let facesNow = C.faces;
  const FACES_STATUS = { on: "active", off: "activatable", turning_on: "activating", not_offered: "notactivatable" };
  const facesState = (changed = null) => ({ state: facesNow, status: FACES_STATUS[facesNow] ?? facesNow, changed });
  function setFaces({ on, confirmed }) {
    if (!on && !confirmed) throw "harness: faces off sin confirmar";
    const before = facesNow;
    facesNow = on ? (before === "on" ? "on" : "turning_on") : "off";
    return facesState(before !== facesNow);
  }

  const SERVICE_NAMES = { o2: "O2 Cloud", movistar: "Movistar Cloud" };
  let queue = clone(C.queue) ?? { jobs: [], paused: null };
  // As the backend has it once a `status` said the session's service.
  queue.jobs = settled(queue.jobs);

  function photoMatches({ assets }) {
    return assets.map((asset, index) => {
      const n = Number(asset.name.match(/\d+/)?.[0] ?? index);
      const elsewhere = n % 5 === 0;
      const here = n % 7 === 0;
      return {
        asset_id: asset.id,
        sha256: null,
        in_target: here,
        copies:
          elsewhere || here
            ? [
                {
                  folder_id: here ? null : 1000,
                  folder_path: here ? "/" : "/Viajes",
                  remote_id: 80_000 + n,
                  remote_name: asset.name,
                  display_name: asset.name,
                },
              ]
            : [],
      };
    });
  }

  /** The fixture's items, and with `photoCount` as many more as it says
   * (named on from theirs, a day apart, every third one a photo). */
  let photoLibrary = null;
  function photoAssets() {
    if (photoLibrary) return photoLibrary;
    photoLibrary = [...F.photos.assets];
    const last = photoLibrary[photoLibrary.length - 1];
    for (let i = photoLibrary.length; i < (Number(C.photoCount) || 0); i++) {
      const video = i % 3 !== 1;
      const n = 4100 + i;
      photoLibrary.push({
        id: `ASSET-${String(i).padStart(5, "0")}/L0/001`,
        name: video ? `IMG_${n}.MOV` : `IMG_${n}.HEIC`,
        size: video ? 20_000_000 + (i % 50) * 3_000_000 : 1_500_000 + (i % 30) * 100_000,
        date: last.date - (i - F.photos.assets.length + 1) * 86_400_000,
        duration: video ? 10 + (i % 120) : 0,
        media_type: video ? "video" : "photo",
        width: video ? 1920 : 4032,
        height: video ? 1080 : 3024,
      });
    }
    return photoLibrary;
  }

  function photosList(args) {
    let list = photoAssets();
    if (args.mediaType === "video") list = list.filter((a) => a.media_type === "video");
    else if (args.mediaType === "photo") list = list.filter((a) => a.media_type === "photo");
    if (args.albumId) list = list.filter((_, i) => i % 4 === 1);
    if (args.favoritesOnly) list = list.filter((_, i) => i % 6 === 0);
    if (args.startMs != null) list = list.filter((a) => a.date >= args.startMs);
    if (args.endMs != null) list = list.filter((a) => a.date <= args.endMs);
    const page = list.slice(args.offset ?? 0, (args.offset ?? 0) + (args.limit ?? 300));
    return { assets: page, total: list.length, truncated: (args.offset ?? 0) + page.length < list.length };
  }

  // ---------- Eventos ----------

  const callbacks = new Map();
  let nextCallback = 1;
  const listeners = new Map();
  const viewMenu = { sidebar: "Ocultar barra lateral", activity: "Mostrar Actividad" };
  let nextEventId = 1;

  function transformCallback(callback, once = false) {
    const id = nextCallback++;
    callbacks.set(id, { callback, once });
    return id;
  }
  function unregisterCallback(id) {
    callbacks.delete(id);
  }
  function runCallback(id, data) {
    const entry = callbacks.get(id);
    if (!entry) return;
    if (entry.once) callbacks.delete(id);
    entry.callback(data);
  }
  /** El backend cambia la cola: queue_view la devuelve y se avisa. */
  function changeQueue(change) {
    queue = { ...queue, ...clone(change) };
    queue.jobs = settled(queue.jobs);
    emit("queue-changed", clone(queue));
    if (C.uploading) queueMicrotask(moveUploads);
  }

  /** Resume the queue, as the backend does (queue.rs, `resume`). */
  function resumeQueue() {
    changeQueue({
      paused: null,
      pause_reason: null,
      jobs: queue.jobs.map((job) => (job.state === "queued" ? { ...job, message: "" } : job)),
    });
  }

  /** Each job follows the session's service, as the backend's `settle`
   * (src-tauri/src/queue.rs): one of another service, queued or running,
   * waits for a session of its own (`waits_for`); one waiting for this one
   * goes back to its place. A job with no service is O2 Cloud's. */
  function settled(jobs) {
    return jobs.map((job) => {
      const service = job.service ?? "o2";
      const own = service === C.service;
      if (!own && (job.state === "queued" || job.state === "running")) {
        return {
          ...job,
          state: "waiting",
          waits_for: service,
          message: `Espera a una sesión de ${SERVICE_NAMES[service]}: seguirá sola al iniciarla.`,
        };
      }
      if (own && job.state === "waiting" && job.waits_for) {
        const { waits_for: _, ...rest } = job;
        return { ...rest, state: "queued", message: "" };
      }
      return job;
    });
  }

  function emit(event, payload) {
    const list = listeners.get(event) ?? [];
    for (const listener of list) runCallback(listener.handler, { event, id: listener.id, payload: clone(payload) });
    return list.length;
  }

  // ---------- Comandos ----------

  let listenBrainzState = Object.assign(
    { connected: false, username: null, pending: 0, error: null },
    C.listenbrainz ?? {},
  );
  const listenBrainzStatus = () => clone(listenBrainzState);

  const handlers = {
    // Tauri y sus plugins
    "plugin:event|listen": ({ event, handler }) => {
      const id = nextEventId++;
      const list = listeners.get(event) ?? [];
      listeners.set(event, list);
      list.push({ id, handler });
      return id;
    },
    "plugin:event|unlisten": ({ event, eventId }) => {
      const list = listeners.get(event) ?? [];
      listeners.set(event, list.filter((l) => l.id !== eventId));
      return null;
    },
    "plugin:app|version": () => F.appVersion,
    "plugin:path|join": ({ paths }) => paths.join("/").replace(/\/+/g, "/"),
    "plugin:updater|check": () =>
      C.appUpdate
        ? { rid: 1, currentVersion: F.appVersion, version: C.appUpdate, date: "2026-12-06T18:00:00Z", body: "", rawJson: {} }
        : null,
    "plugin:resources|close": () => null,
    "plugin:process|restart": () => null,
    "plugin:process|exit": () => null,
    "plugin:dialog|message": (args) => {
      dialogs.push(args);
      return C.dialogAnswer ?? "Cancel";
    },
    "plugin:dialog|open": (args) => {
      dialogs.push({ open: args.options });
      return C.openPath ?? null;
    },
    "plugin:dialog|save": (args) => {
      dialogs.push({ save: args.options });
      return C.savePath ?? null;
    },

    // La app
    get_cli_info: () => F.cli,
    app_copy_status: () => C.appCopy ?? { renamed: false, old_name: false, other_copy: null },
    // La barra de menús de macOS (app_menu.rs): lo que dirían sus dos opciones.
    sync_view_menu: ({ sidebar, activity }) => {
      viewMenu.sidebar = sidebar ? "Ocultar barra lateral" : "Mostrar barra lateral";
      viewMenu.activity = activity ? "Ocultar Actividad" : "Mostrar Actividad";
      return null;
    },
    get_settings: () => settings,
    cache_usage: () => ({ ...cacheUsage }),
    // What the queue needs stays; the rest of the app's part goes.
    clear_cache: () => {
      cacheUsage = { ...cacheUsage, listings: 0, transfers: cacheUsage.pending, photos: 0, zips: 0, library: 0 };
      return { ...cacheUsage };
    },
    save_settings: ({ settings: next }) => Object.assign(settings, next),
    photos_access_status: () => ({ available: true, status: C.photosStatus }),
    photos_request_access: () => {
      configure({ photosStatus: C.photosAnswer });
      return { available: true, status: C.photosAnswer };
    },
    library_status: () => ({ ...F.library, last_sync: Date.now() - 40 * 60_000 }),
    library_sync: () => ({ ...F.library, last_sync: Date.now() }),
    library_reconcile: () => ({ ...F.library, last_sync: Date.now() }),
    library_forget: () => ({ ...F.library, files: 0, bytes: 0, copies: 0, last_sync: null }),
    library_index_manifests: () => ({ ...F.library, last_sync: Date.now() }),
    library_match_photos: photoMatches,
    library_check_paths: ({ paths }) =>
      C.libraryCheck ??
      paths.map((path, index) => ({
        path,
        sha256: null,
        copies:
          index % 2 === 0
            ? [{ folder_id: 1000, folder_path: "/Viajes", remote_id: 60_000 + index, remote_name: path.split("/").pop(), display_name: path.split("/").pop() }]
            : [],
        in_target: false,
        is_file: true,
      })),
    check_local_files: () => [],
    get_session_status: session,
    get_quota: () => (C.emptyTrash ? { ...F.storage, softdeleted: 0 } : F.storage),
    // A pause for the session ends with a login; one for a session the
    // CLI couldn't read, with a logout too (commands.rs, `Paused`).
    login: ({ service, method, clientId, clientSecret, quiet }) => {
      if (C.iosLogin !== "ok" && quiet) throw "O2 pide que inicies sesión otra vez.";
      if (C.iosLogin === "closed") throw "Has cerrado la ventana de inicio de sesión.";
      if (C.iosSessionEnded) configure({ iosSessionEnded: false });
      if (method === "app" && (!clientId?.trim() || !clientSecret?.trim())) {
        throw "Escribe el client id y el client secret del login de app.";
      }
      sessionStorage.removeItem(LOGGED_OUT);
      if (queue.paused === "session" || queue.paused === "session_unreadable") resumeQueue();
      return signedIn(service ?? "o2");
    },
    logout: () => {
      sessionStorage.setItem(LOGGED_OUT, "1");
      if (queue.paused === "session_unreadable") resumeQueue();
      return null;
    },
    listenbrainz_status: () => listenBrainzStatus(),
    // Any token is valid except "invalido" (to see the error); the user is
    // always the same stand-in.
    listenbrainz_connect: ({ token }) => {
      if (!String(token ?? "").trim()) throw "Pega tu token de usuario de ListenBrainz.";
      if (String(token).trim() === "invalido") {
        throw "ListenBrainz no reconoce ese token. Cópialo otra vez de tu página de ajustes de ListenBrainz.";
      }
      listenBrainzState = { ...listenBrainzState, connected: true, username: "oyente", error: null };
      emit("listenbrainz-changed", listenBrainzStatus());
      return listenBrainzStatus();
    },
    listenbrainz_disconnect: () => {
      listenBrainzState = { ...listenBrainzState, connected: false, username: null, pending: 0, error: null };
      return listenBrainzStatus();
    },
    listenbrainz_now_playing: () => null,
    listenbrainz_listen: () => listenBrainzState.connected,
    listenbrainz_flush: () => null,
    listenbrainz_open_settings: () => null,
    get_faces: () => facesState(),
    set_faces: setFaces,
    check_cli_update: () =>
      C.cliUpdate ?? { current: F.cli.version, latest: F.cli.version, update_available: false, asset_name: null, asset_url: null, notes: null },
    list_dir: listDir,
    home_overview: homeOverview,
    home_folders: homeFolders,
    home_du: homeDu,
    search_account: searchAccount,
    // El `--dry-run` de «Sincronizar carpeta». Con tipos (`ext`) no hay nada
    // que quitar, como en el backend.
    sync_plan: ({ delete: remove, ext }) => {
      if (remove && ext?.length) throw "Al elegir tipos de archivo no se puede quitar nada.";
      return {
        upload: 12,
        update: 2,
        resume: 0,
        unchanged: 40,
        older: 0,
        new_folders: 1,
        delete_files: remove ? 3 : 0,
        delete_folders: 0,
        delete_items: remove ? 3 : 0,
        delete_examples: remove ? ["viejo.txt"] : [],
        beyond_limits: 0,
        duplicates: 0,
        delete_refused: null,
        no_matches: false,
        warnings: [],
        ...C.syncPlan,
      };
    },
    download_plan: ({ folderId, labelId, dest, update, delete: remove }) => {
      if (C.downloadPlan !== undefined) return C.downloadPlan;
      const folder = folderId != null ? folders.get(Number(folderId)) : null;
      const list = folder ? filesOf(folder) : labelFiles(String(labelId ?? ""));
      const examples = list.slice(0, 3).map((f) => (folder ? `${folder.name}/${f.name}` : f.name));
      const download = Math.min(list.length, 3);
      const skipped = Math.max(0, list.length - download);
      return {
        files: list.length,
        download,
        resume: 0,
        update: update ? 1 : 0,
        skipped: update ? Math.max(0, skipped - 1) : skipped,
        delete_files: remove ? 1 : 0,
        delete_folders: 0,
        bytes: list.slice(0, download).reduce((sum, f) => sum + f.size, 0),
        examples,
        delete_examples: remove ? [folder ? `${folder.name}/viejo.txt` : ""] .filter(Boolean) : [],
        failed: [],
        delete_withheld: [],
      };
    },
    file_thumbnails: fileThumbnails,
    label_slides: ({ id }) =>
      labelFiles(String(id))
        .filter((f) => IMAGE.test(f.name))
        .slice(0, 40)
        .map((f) => ({ id: f.normal_id, name: f.name, date: f.date, preview: sceneSvg(f.normal_id, 1440, 1080) })),
    // People changed in the service (people.rs, `labels rename|merge|add|
    // remove|cover`): the fixture's people change as O2 would change them.
    rename_person: ({ id, name }) => {
      const found = findLabel(id);
      if (found?.kind !== "people") throw "Esa persona ya no está. Recarga la vista y vuelve a intentarlo.";
      // Sin nombre, va por su ID, como en O2.
      found.label.name = name.trim().replace(/\s+/g, " ") || String(found.label.id);
      return null;
    },
    merge_people: ({ ids, into }) => {
      const target = findLabel(into);
      if (target?.kind !== "people" || ids.some((id) => findLabel(id)?.kind !== "people")) {
        throw "Una de las dos personas ya no está: puede que ya se hayan fusionado. Recarga para comprobarlo.";
      }
      for (const id of ids) {
        const found = findLabel(id);
        if (found?.kind !== "people" || String(id) === String(into)) continue;
        target.label.files += found.label.files;
        F.labels.people = F.labels.people.filter((l) => l !== found.label);
        labelFileCache.delete(String(id));
      }
      labelFileCache.delete(String(into));
      return null;
    },
    remove_from_person: ({ id, files: out }) => takeFromPerson(id, out),
    move_to_person: ({ from, to, files: moved }) => {
      const target = findLabel(to);
      if (target?.kind !== "people") throw "Esa persona ya no está. Recarga la vista y vuelve a intentarlo.";
      const list = labelFiles(String(to));
      for (const id of moved) {
        const file = files.get(Number(id))?.file;
        if (file && !list.includes(file)) list.push(file);
      }
      target.label.files = list.length;
      return takeFromPerson(from, moved);
    },
    set_person_cover: ({ id }) => {
      if (findLabel(id)?.kind !== "people") throw "Esa persona ya no está. Recarga la vista y vuelve a intentarlo.";
      return null;
    },
    music_tracks: tracks,
    // La calidad del archivo (audio_meta.rs en la app): en el arnés, por la
    // extensión de la canción en los datos sintéticos, o `C.quality`.
    track_quality: ({ url }) => {
      if (C.quality && typeof C.quality === "object") return C.quality;
      if (C.quality === "fail") throw "No se pudo leer el archivo: HTTP 404";
      const id = Number(/\/stream\/(\d+)\./.exec(url)?.[1] ?? 0);
      const found = tracks().find((track) => track.id === id);
      if (/\.m4a$/i.test(found?.name ?? "")) {
        return { format: "MP4/M4A", codec: "AAC LC", bits: null, sample_rate: 44100, bitrate_kbps: 256, channels: 2, lossless: false };
      }
      return { format: "MP3", codec: "MPEG-1 Layer III", bits: null, sample_rate: 44100, bitrate_kbps: 320, channels: 2, lossless: false };
    },
    // Lo que el iPhone lee de cada canción (song_notes.rs). La calidad, como
    // arriba, o la de `C.songQuality` por álbum; la portada, en los álbumes de
    // `C.insideCovers` (en un recopilatorio, una por canción).
    song_quality({ song }) {
      musicReads.push({ kind: "quality", id: song.id });
      const album = tracks().find((track) => track.id === song.id)?.album;
      return C.songQuality?.[album] ?? handlers.track_quality({ url: song.url });
    },
    song_cover({ songs }) {
      musicReads.push({ kind: "cover", id: songs[0].id });
      const at = F.songs.findIndex((song) => songs.some((one) => one.id === song.file.normal_id && C.insideCovers.includes(song.album)));
      if (at < 0) return new ArrayBuffer(0);
      const [artist, album] = songKeys[at].split("\u001f");
      return coverJpeg((artist === "varios artistas" ? songs[0].id : album.length) * 53 + 7);
    },
    // La skin de la vista Winamp (winamp_skin.rs): la de `C.winampSkin`
    // (un .wsz en base64) o ninguna (la de Webamp); elegir otra falla.
    winamp_skin_get: () => {
      if (!C.winampSkin) return new ArrayBuffer(0);
      const bytes = atob(C.winampSkin);
      return Uint8Array.from(bytes, (c) => c.charCodeAt(0)).buffer;
    },
    winamp_skin_set: () => {
      throw "Ese archivo no es una skin de Winamp (.wsz).";
    },
    winamp_skin_clear: () => null,
    playlist_read_file: () => {
      if (C.playlistText == null) throw "No se pudo leer la lista: archivo no encontrado";
      return C.playlistText;
    },
    playlist_write_file: ({ path, contents }) => {
      writtenPlaylists.push({ path, contents });
      return path;
    },
    // `media videos --json`: how long each video lasts (from its ID). Con `cachedOnly`,
    // lo que el backend guardaba de antes, sin preguntar al servicio.
    video_durations: async ({ cachedOnly }) => {
      // Con `shortVideos`, los tres vídeos más nuevos de Cámara duran 1 s, 0,4 s y nada.
      const shortIds = C.shortVideos
        ? camera()
            .filter((c) => VIDEO.test(c.file.name))
            .sort((a, b) => String(b.file.date ?? "").localeCompare(String(a.file.date ?? "")))
            .slice(0, 3)
            .map((c) => c.file.normal_id)
        : [];
      const all = [];
      for (const [id, { file }] of files.entries()) {
        if (!VIDEO.test(file.name)) continue;
        const short = shortIds.indexOf(id);
        all.push({ id, duration: short >= 0 ? [1, 0.4, null][short] : 6 + ((id * 37) % 600) + ((id * 13) % 10) / 10 });
      }
      if (cachedOnly) {
        if (C.keptVideoLengths === "all") return all;
        if (C.keptVideoLengths !== "missing-one") return [];
        // Todos menos el último vídeo de Cámara (uno que llegó después de guardarlas).
        const last = camera().filter((c) => VIDEO.test(c.file.name)).at(-1)?.file.normal_id;
        return all.filter((video) => video.id !== last);
      }
      if (C.videoLengthsDelay) await new Promise((resolve) => setTimeout(resolve, C.videoLengthsDelay));
      return all;
    },
    // Un PDF entero: bytes de un PDF de tres páginas (`ArrayBuffer`, como el backend).
    viewer_pdf: async ({ id }) => {
      if (C.pdfDelay) await new Promise((resolve) => setTimeout(resolve, C.pdfDelay));
      const name = files.get(Number(id))?.file.name ?? "";
      if (C.pdfFails.includes(name)) throw "No se ha podido descargar el archivo: el servicio no contesta.";
      return tinyPdf(["Pagina uno", "Pagina dos", "Pagina tres"]);
    },
    // Los enlaces firmados para ver un vídeo en el visor: el WAV de silencio,
    // que el arnés sirve en una URL inventada (se ve el fotograma de póster).
    video_links: () => {
      const out = [];
      for (const [id, { file }] of files.entries()) {
        if (VIDEO.test(file.name)) out.push({ id, url: `https://media.harness.invalid/video/${id}.wav` });
      }
      return out;
    },
    list_shares: () =>
      C.emptyShares
        ? []
        : F.shares.map(({ thumbnailSeed, ...link }) =>
            thumbnailSeed ? { ...link, thumbnail: sceneSvg(thumbnailSeed, 320, 240) } : link,
          ),
    share_entry: ({ id }) => {
      const folder = folders.get(Number(id));
      return {
        id: 620_000 + (Number(id) % 1000),
        url: `https://cloud.o2online.es/s/${folder ? "Fq7RtW2pXm" : "Kd4nVb8sLz"}`,
        path: folder ? folder.path : null,
        folder: !!folder,
      };
    },
    unshare_link: ({ linkId }) => {
      const why = C.unshareFails[linkId];
      if (why) throw why;
      return null;
    },
    // Lo restaurado o borrado deja de estar en la papelera; lo de `trashFails`
    // (`kind:id` → error) se queda, con su porqué.
    trash_list: () =>
      C.emptyTrash
        ? { items: [], trash_size: 0, trash_expiry_minutes: 86_400, truncated: false }
        : { ...F.trash, items: F.trash.items.filter((item) => !trashGone.has(`${item.kind}:${item.id}`)) },
    trash_restore: ({ items }) => trashOutcome(items),
    trash_delete: ({ items }) => trashOutcome(items),
    trash_empty: () => {
      const left = F.trash.items.filter((item) => !trashGone.has(`${item.kind}:${item.id}`));
      const outcome = trashOutcome(left);
      return { folders: 3, files: 12, freed: F.trash.trash_size, left: outcome.failed.length, purged: 0, not_deleted: outcome.failed };
    },
    // `CreatedFolder`: un `RemoteFolder` (sin ruta) y si se creó.
    create_folder: ({ name }) => ({ folder: { id: 9_001, name, files: 0, size: 0 }, created: true }),
    rename_entry: () => null,
    // O2 no mueve entera una carpeta de más de 1.000 elementos (FOL-1036):
    // el backend deja cada una a un trabajo de la cola que la mueve por
    // partes (src-tauri/src/move_parts.rs) y lo dice en `in_parts`; lo demás
    // se mueve sin más. `moveItems` da a una carpeta (por su ruta) otro
    // número de elementos que el de los datos.
    move_entries: ({ folders: moved = [], to = null }) => {
      const in_parts = [];
      const dest = to == null ? null : folders.get(Number(to));
      for (const id of moved) {
        const entry = folders.get(Number(id));
        if (!entry) continue;
        const items = C.moveItems?.[entry.path] ?? filesOf(entry).length + entry.folders.length;
        if (items <= 1000) continue;
        const job = {
          id: `job-move-${entry.id}`,
          spec: { kind: "move_folder", id: entry.id, name: entry.name, path: entry.path, to_id: to, to_path: dest?.path ?? "/" },
          name: entry.name,
          size: 0,
          // El carril de los movimientos lo empieza enseguida.
          state: "running",
          message: "",
          partials: [],
        };
        changeQueue({ jobs: [...queue.jobs.filter((other) => other.id !== job.id), job] });
        in_parts.push({ job: job.id, id: entry.id, name: entry.name });
      }
      return { in_parts };
    },
    copy_entries: () => null,
    delete_entries: () => null,
    photos_albums: () => ({ albums: F.photos.albums }),
    photos_list: photosList,
    photos_thumbnail: ({ assetId }) => {
      const index = photoAssets().findIndex((a) => a.id === assetId);
      return { data: F.photos.pngs[Math.max(0, index) % F.photos.pngs.length] };
    },
    // La cola cambia como en el backend (src-tauri/src/queue.rs) y lo avisa
    // con queue-changed, para que Actividad lo enseñe; nada se ejecuta.
    queue_view: () => queue,
    queue_add: ({ jobs, service }) => {
      const added = jobs.map((job) => ({ ...job, state: "queued", message: "", partials: [], service: service ?? C.service }));
      changeQueue({ jobs: [...queue.jobs, ...added] });
      return null;
    },
    // Parts sent by a job of another service's account than the session's
    // stay there (only a session there can take them to its trash).
    queue_remove: ({ id }) => {
      const job = queue.jobs.find((other) => other.id === id);
      changeQueue({ jobs: queue.jobs.filter((other) => other.id !== id) });
      const service = job?.service ?? "o2";
      const parts = job?.partials?.length ?? 0;
      if (parts && service !== C.service) return { trashed: 0, kept: parts, kept_in: service };
      return { trashed: 0, kept: 0 };
    },
    queue_remove_many: ({ ids }) => {
      const gone = queue.jobs.filter((job) => ids.includes(job.id));
      changeQueue({ jobs: queue.jobs.filter((job) => !gone.includes(job)) });
      const elsewhere = gone.filter((job) => job.partials?.length && (job.service ?? "o2") !== C.service);
      return { trashed: 0, kept: elsewhere.length, ...(elsewhere.length ? { kept_in: elsewhere[0].service ?? "o2" } : {}) };
    },
    queue_retry: ({ ids }) => {
      const again = queue.jobs.filter((job) => job.state === "failed" && ids.includes(job.id));
      changeQueue({
        jobs: [...queue.jobs.filter((job) => !again.includes(job)), ...again.map((job) => ({ ...job, state: "queued", message: "" }))],
      });
      return null;
    },
    queue_pause: () => {
      changeQueue({
        paused: "user",
        pause_reason: null,
        jobs: queue.jobs.map((job) => (job.state === "running" ? { ...job, state: "queued", message: "En pausa" } : job)),
      });
      return null;
    },
    queue_resume: () => {
      resumeQueue();
      return null;
    },
    queue_clear_finished: () => {
      // Las fallidas se quedan (queue.rs, `clear_finished`).
      const finished = (job) => job.state === "done" && !job.conflicts?.length;
      changeQueue({ jobs: queue.jobs.filter((job) => !finished(job)) });
      return { trashed: 0, kept: 0 };
    },
    queue_conflicts_answered: ({ id }) => {
      changeQueue({ jobs: queue.jobs.map((job) => (job.id === id ? { ...job, conflicts: [] } : job)) });
      return null;
    },
    cli_debug_report: () => "/Users/usuario/Desktop/o2cloud-informe.zip",
    // Solo en iOS (ios_login.rs): cada inicio de sesión, y si hubo que enseñar
    // el login (un SMS) o se renovó sola. Por defecto: un SMS hace tres días y
    // dos renovaciones después.
    ios_logins: () => {
      if (C.iosLogins) return clone(C.iosLogins);
      const now = Math.floor(Date.now() / 1000);
      return [
        { at: now - 3 * 86_400, shown: true },
        { at: now - 2 * 86_400, shown: false },
        { at: now - 5 * 3_600, shown: false },
      ];
    },
  };

  // ---------- Lo que solo hay en el móvil (ios_app.rs) ----------

  /** Lo que contesta sin preguntar a O2. */
  const LOCAL = new Set([
    "get_settings", "cache_usage", "clear_cache", "ios_logins", "ios_about", "ios_file_cancel", "ios_open_page", "logout", "queue_view",
    "queue_add", "queue_remove", "queue_remove_many", "queue_retry", "queue_pause", "queue_resume", "queue_clear_finished", "queue_conflicts_answered",
    "photos_access_status", "photos_request_access", "ios_pick_photos", "ios_pick_files", "ios_discard_files", "ios_open_settings",
    "ios_uploads", "ios_uploads_mobile_data", "ios_backup", "ios_backup_send_earlier",
  ]);
  /** Los listados que el backend guarda en el teléfono, por su carpeta o vista. */
  const keptListings = new Map(Object.entries(JSON.parse(sessionStorage.getItem("harness.listings") ?? "{}")));

  /** Sin conexión o con la sesión caducada, como el backend: `list_dir` da lo
   * guardado (`stale`), y lo demás falla. undefined: contesta `handler`. */
  function troubled(cmd, args) {
    if (cmd.startsWith("plugin:") || LOCAL.has(cmd)) return undefined;
    const why = C.offline
      ? "HTTP request failed: error sending request for url (https://cloud.o2online.es/sapi/media)"
      : C.iosSessionEnded && cmd !== "login" && cmd !== "ios_update"
        ? "La sesión de O2 ha caducado. Vuelve a iniciar sesión."
        : null;
    if (!why) return undefined;
    // La hay, guardada, pero ya no vale.
    if (cmd === "get_session_status" && !C.offline) return { value: { ...signedIn(C.service), logged_in: false, stored: "keychain", storage: null } };
    const kept = cmd === "list_dir" && !args.fresh && keptListings.get(listingKey(args));
    if (kept) return { value: { ...kept, stale: true } };
    return { error: why };
  }
  const listingKey = ({ folderId, path, virtualPath }) => virtualPath ?? (folderId != null ? `#${folderId}` : (path ?? "/"));
  function keepListing(args, listing) {
    if (!C.keepListings) return;
    keptListings.set(listingKey(args), clone(listing));
    sessionStorage.setItem("harness.listings", JSON.stringify(Object.fromEntries(keptListings)));
  }

  let stopFile = null;
  /** `ios_file`: avisa por su Channel de cómo llega el archivo. */
  async function iosFile({ id, size, progress }) {
    if (!files.has(Number(id))) throw `No existe el archivo ${id}`;
    let index = 0;
    const tell = (bytes, again = false) => runCallback(progress.id, { index: index++, message: { bytes, again } });
    const cancelled = new Promise((_, reject) => {
      stopFile = () => reject("Se ha cancelado.");
    });
    const total = C.iosFileDelay === "never" ? 60_000 : Number(C.iosFileDelay) || 0;
    const steps = total ? 6 : 1;
    for (let step = 1; step <= steps; step++) {
      await Promise.race([new Promise((resolve) => setTimeout(resolve, total / steps)), cancelled]);
      if (C.iosFileCut && step === 3) {
        C.iosFileCut = false;
        tell(0, true);
        await Promise.race([new Promise((resolve) => setTimeout(resolve, 400)), cancelled]);
      }
      tell(Math.round((size * step) / steps));
    }
    return null;
  }

  // ---------- Subir desde el iPhone (ios_uploads.rs) ----------

  const uploadsNow = () => {
    const may = C.iosNetwork === "wifi" || (C.iosNetwork === "mobile" && C.iosMobileData);
    return { mobile_data: C.iosMobileData, once: C.iosOnce, network: C.iosNetwork, held: C.iosCut ? "background" : may ? null : "network" };
  };
  /** La copia automática (ios_backup.rs), como la cuenta el backend. */
  function backupNow() {
    const { found, slow, grants, ...backup } = C.iosBackup;
    return clone(backup.enabled ? backup : { ...backup, looking: null, left: 0, waiting: { photos: 0, videos: 0, bytes: 0 }, failed: 0, earlier: 0, up_to_date: null, problem: null });
  }
  function changeBackup(change) {
    Object.assign(C.iosBackup, change);
    emit("ios-backup-changed", backupNow());
  }

  /** Cambia la red, el permiso o si iOS la ha parado, y lo avisa. */
  function changeUploads(change) {
    configure(change);
    emit("ios-uploads-changed", uploadsNow());
    if (C.uploading) moveUploads();
  }

  const isUpload = (job) => /^upload_/.test(job.spec?.kind ?? "");
  const setJob = (id, change) => changeQueue({ jobs: queue.jobs.map((job) => (job.id === id ? { ...job, ...change } : job)) });
  /** Lo que ha llegado a O2, para que salga en los listados. */
  const arrived = [];
  let turn = 0;

  /** El carril de las subidas: empieza la siguiente si puede, y si no puede
   * ninguna, la que iba vuelve a su sitio. */
  function moveUploads() {
    const running = queue.jobs.find((job) => isUpload(job) && job.state === "running");
    if (queue.paused || uploadsNow().held) {
      turn++;
      if (running) setJob(running.id, { state: "queued", message: "" });
      return;
    }
    if (running && running.id === moveUploads.now) return;
    const next = running ?? queue.jobs.find((job) => isUpload(job) && job.state === "queued");
    moveUploads.now = next?.id;
    if (!next) {
      // «Solo por esta vez» era para estas (ios_uploads.rs).
      if (C.iosOnce) changeUploads({ iosMobileData: false, iosOnce: false });
      return;
    }
    if (next.state !== "running") setJob(next.id, { state: "running", message: "" });
    void uploadOne(next, ++turn);
  }

  async function uploadOne(job, mine) {
    const { ms = 400, pace = 0, hold, there = [], conflicts = [], fail = {} } = C.uploading;
    const photo = job.spec.kind === "upload_photo";
    const size = job.size || 2_400_000;
    const gone = () => mine !== turn || !queue.jobs.some((one) => one.id === job.id && one.state === "running");
    const tell = (phase, done, message = "") =>
      emit("transfer-progress", { id: job.id, kind: "upload", name: job.name, phase, current: 1, total: 1, bytes_done: done, bytes_total: size, message });
    const steps = [...(photo ? [["export", 1]] : [["hash", 0]]), ...(pace ? Array.from({ length: pace }, (_, at) => ["upload", (at + 1) / pace]) : [["upload", 0.2], ["upload", 0.45], ["upload", 0.8], ["upload", 1]])];
    for (const [phase, part] of steps) {
      await new Promise((resolve) => setTimeout(resolve, ms / steps.length));
      if (gone()) return;
      tell(phase, Math.round(size * part), phase === "export" ? "Descargando de Fotos…" : "");
      if (hold === job.name && part === 0.45) return;
    }
    moveUploads.now = null;
    if (fail[job.name]) return setJob(job.id, { state: "failed", message: `${job.name}: ${fail[job.name]}` });
    if (!photo && conflicts.includes(job.name) && job.spec.on_conflict !== "overwrite") {
      const conflict = {
        local: job.spec.path, name: job.name, size, modified: "2026-12-06T10:12:00Z",
        cloud: { size: Math.round(size * 0.7), modified: "2026-10-02T09:00:00Z" },
      };
      return setJob(job.id, { state: "done", message: "Hay otra versión en O2: elige qué hacer", conflicts: [conflict] });
    }
    if (there.includes(job.name)) return setJob(job.id, { state: "done", message: "Ya estaba en O2" });
    const now = new Date().toISOString();
    arrived.push({
      name: job.name, size, date: now, added: now, normal_id: 990_000 + arrived.length, parts: [], incomplete: false,
      folder_path: job.spec.folder_path || "/", folder_id: job.spec.folder_id ?? null,
    });
    setJob(job.id, { state: "done", message: "Subido" });
    // Las que han ido bien se olvidan cuando son muchas (queue.rs).
    const done = queue.jobs.filter((one) => one.state === "done" && !one.conflicts?.length);
    if (done.length > 100) {
      const old = new Set(done.slice(0, done.length - 100).map((one) => one.id));
      changeQueue({ jobs: queue.jobs.filter((one) => !old.has(one.id)) });
    }
  }

  /** Un listado, con lo que ha llegado desde el iPhone. */
  function withArrived(args) {
    const listing = listDir(args);
    const here = arrived.filter((file) => {
      if (args.virtualPath === "recent") return true;
      if (args.virtualPath === "camera") return file.folder_path === "/" && /\.(heic|jpe?g|mov|mp4)$/i.test(file.name);
      if (args.virtualPath) return false;
      return args.folderId != null ? file.folder_id === args.folderId : file.folder_path === (args.path || "/");
    });
    return here.length ? { ...listing, files: [...here].reverse().concat(listing.files) } : listing;
  }

  function pickedPhotos() {
    if (Array.isArray(C.iosPhotos)) return clone(C.iosPhotos);
    return Array.from({ length: C.iosPhotos }, (_, index) => {
      const video = index % 5 === 4;
      // Números que `photoMatches` no reconoce: son nuevas.
      const n = 9000 + index * 35 + 1;
      return {
        asset_id: `ELEGIDA-${index}/L0/001`,
        name: `IMG_${n}.${video ? "MOV" : "HEIC"}`,
        size: video ? 48_000_000 + index * 1000 : 2_600_000 + index * 1000,
        kind: video ? "video" : "image",
      };
    });
  }

  Object.assign(handlers, {
    list_dir: withArrived,
    home_overview: () => {
      const overview = homeOverview();
      return { ...overview, recent: [...[...arrived].reverse(), ...overview.recent].slice(0, 8) };
    },
    ios_pick_photos: () => ({ photos: pickedPhotos(), unreadable: C.iosUnreadable }),
    ios_pick_files: () =>
      clone(C.iosFiles) ?? [
        { path: "/ios-picked/1/Presupuesto reforma.pdf", name: "Presupuesto reforma.pdf", size: 1_840_000 },
        { path: "/ios-picked/2/Notas de la reunión.txt", name: "Notas de la reunión.txt", size: 12_400 },
      ],
    ios_discard_files: () => null,
    ios_open_settings: () => null,
    ios_uploads: uploadsNow,
    ios_uploads_mobile_data: ({ allow, once }) => {
      changeUploads({ iosMobileData: allow, iosOnce: allow && !!once });
      return null;
    },
    ios_backup: backupNow,
    ios_backup_set: ({ enabled, videos, liveVideos }) => {
      const was = C.iosBackup.enabled;
      if (enabled && !was && C.iosBackup.access === "not_determined") C.iosBackup.access = C.iosBackup.grants ?? "authorized";
      const on = enabled && (was || C.iosBackup.access === "authorized");
      changeBackup({ enabled: on, videos, live_videos: liveVideos, up_to_date: on && !was ? null : C.iosBackup.up_to_date });
      if (was && !on) changeQueue({ jobs: queue.jobs.filter((job) => !job.spec.auto) });
      return backupNow();
    },
    ios_backup_earlier: async () => {
      const total = C.iosBackup.earlier;
      for (let seen = 0; seen < total && C.iosBackup.slow; seen += Math.ceil(total / 4)) {
        changeBackup({ looking: { seen, total } });
        await new Promise((resolve) => setTimeout(resolve, C.iosBackup.slow));
      }
      changeBackup({ looking: null });
      return clone(C.iosBackup.found);
    },
    ios_backup_send_earlier: () => {
      const { photos, videos, bytes } = C.iosBackup.found;
      changeBackup({ earlier: 0, left: photos + videos, waiting: { photos, videos, bytes } });
      return backupNow();
    },
    ios_file: iosFile,
    ios_file_cancel: () => {
      stopFile?.();
      return null;
    },
    ios_about: () => ({ version: "0.1.0", device: "iPhone 17 · iOS 27.3", cli: F.cli.version }),
    ios_update: () => C.iosUpdate,
    ios_open_page: () => null,
  });

  function invoke(cmd, args = {}, options) {
    calls.push({ cmd, args: summarize(args), at: performance.now() });
    const handler = handlers[cmd];
    if (!handler) {
      unknown.push(cmd);
      console.error(`[harness] comando sin simular: ${cmd}`);
      return Promise.reject(`harness: comando sin simular «${cmd}»`);
    }
    const delay = C.delays[cmd];
    if (delay === "never") return new Promise(() => {});
    const counted = !cmd.startsWith("plugin:event|");
    if (counted) state.pending++;
    return new Promise((resolve, reject) => {
      const run = () => {
        if (counted) state.pending--;
        if (C.failOnce[cmd]) {
          const message = C.failOnce[cmd];
          delete C.failOnce[cmd];
          reject(message);
          return;
        }
        if (C.fail[cmd]) {
          reject(C.fail[cmd]);
          return;
        }
        const trouble = troubled(cmd, args);
        if (trouble) {
          if (trouble.error) reject(trouble.error);
          else resolve(clone(trouble.value));
          return;
        }
        const failed = (error) => reject(typeof error === "string" ? error : String(error));
        try {
          // Un manejador `async` contesta cuando acaba; unos bytes (`ArrayBuffer`) pasan tal cual.
          const result = handler(args, options);
          if (result instanceof Promise) {
            result.then((value) => resolve(value instanceof ArrayBuffer ? value : clone(value)), failed);
          } else {
            if (cmd === "list_dir") keepListing(args, result);
            resolve(result instanceof ArrayBuffer ? result : clone(result));
          }
        } catch (error) {
          failed(error);
        }
      };
      // Los listeners se registran al momento, como en Tauri.
      if (cmd.startsWith("plugin:event|")) run();
      else window.setTimeout(run, typeof delay === "number" ? delay : C.latency);
    });
  }

  function summarize(args) {
    try {
      const text = JSON.stringify(args);
      return text.length > 400 ? `${text.slice(0, 400)}…` : JSON.parse(text);
    } catch {
      return String(args);
    }
  }

  /** Un PDF mínimo con una página por texto (`ArrayBuffer`). */
  function tinyPdf(pages) {
    const objects = [];
    const add = (body) => objects.push(body);
    add("<< /Type /Catalog /Pages 2 0 R >>");
    add(`<< /Type /Pages /Kids [${pages.map((_, i) => `${4 + i * 2} 0 R`).join(" ")}] /Count ${pages.length} >>`);
    add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
    pages.forEach((text, i) => {
      add(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents ${5 + i * 2} 0 R >>`);
      const stream = `BT /F1 48 Tf 80 700 Td (${text}) Tj ET`;
      add(`<< /Length ${stream.length} >>\nstream\n${stream}\nendstream`);
    });
    let out = "%PDF-1.4\n";
    const offsets = [];
    objects.forEach((body, i) => {
      offsets.push(out.length);
      out += `${i + 1} 0 obj\n${body}\nendobj\n`;
    });
    const xref = out.length;
    out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
    for (const offset of offsets) out += `${String(offset).padStart(10, "0")} 00000 n \n`;
    out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF`;
    return new TextEncoder().encode(out).buffer;
  }
  if (C.pdfUnsupported) Object.defineProperty(navigator, "pdfViewerEnabled", { value: false, configurable: true });
  // El lector de PDF de Chrome headless no sirve para capturar (se arrastra errores propios y no se
  // dibuja igual dos veces): un PDF que la página muestra como blob se enseña como una hoja de
  // relleno, también en un `blob:`. Lo que se comprueba es que la página pide el PDF y lo pone en un marco.
  const createObjectURL = URL.createObjectURL.bind(URL);
  URL.createObjectURL = (blob) => {
    if (!(blob instanceof Blob) || blob.type !== "application/pdf") return createObjectURL(blob);
    const page =
      '<!doctype html><meta charset="utf-8"><body style="margin:0;background:#d9d9de;display:grid;place-items:start center;' +
      'padding:24px;font:16px system-ui,sans-serif;color:#222"><div style="background:#fff;width:520px;height:700px;' +
      'box-shadow:0 2px 10px rgba(0,0,0,.25);padding:48px;box-sizing:border-box"><h1 style="font-size:34px;margin:0 0 16px">' +
      "Pagina uno</h1><p>PDF de 3 páginas (hoja de relleno del arnés, " + blob.size + " bytes).</p></div>";
    return createObjectURL(new Blob([page], { type: "text/html" }));
  };

  window.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback,
    unregisterCallback,
    runCallback,
    callbacks,
    convertFileSrc: (path) => path,
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { windowLabel: "main", label: "main" },
    },
    plugins: {},
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, eventId) {
      const list = listeners.get(event) ?? [];
      listeners.set(event, list.filter((l) => l.id !== eventId));
    },
  };

  window.__harness = {
    /** Los títulos de «Visualización» que la app ha pedido (sync_view_menu). */
    viewMenu,
    get pending() {
      return state.pending;
    },
    config: C,
    configure,
    calls,
    unknown,
    dialogs,
    writtenPlaylists,
    thumbnailIds,
    emit,
    events: () => [...listeners.entries()].filter(([, l]) => l.length).map(([e]) => e),
    /** El backend cambia la cola: queue_view la devuelve y se avisa. */
    setQueue(view) {
      queue = clone(view);
      emit("queue-changed", clone(queue));
      if (C.uploading) moveUploads();
    },
    /** Subir desde el iPhone: cambia la red, si iOS la ha parado… y lo avisa. */
    uploads: changeUploads,
    backup: changeBackup,
    /**
     * Progreso de una transferencia en pasos de `every` ms (para su velocidad).
     * Con stable.js, cada evento sale con `performance.now()` en su paso exacto:
     * la velocidad no depende de lo que tarde cada `setTimeout`.
     */
    async progress(item, { to, steps = 6, every = 300 } = {}) {
      const from = item.bytes_done;
      const clock = window.__harnessClock;
      const start = performance.now();
      for (let i = 0; i <= steps; i++) {
        const bytes = Math.round(from + ((to - from) * i) / steps);
        const send = () => emit("transfer-progress", { ...item, bytes_done: bytes });
        if (clock) clock.at(start + i * every, send);
        else send();
        if (i < steps) await new Promise((r) => window.setTimeout(r, every));
      }
    },
  };
})();
