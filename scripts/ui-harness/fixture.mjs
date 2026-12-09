// Datos sintéticos de una cuenta mediana de O2 Cloud, con las formas exactas
// que devuelve el backend (src-tauri/src/types.rs, commands.rs) y que lee el
// front (interfaces de src/main.ts). Todo es inventado: nombres de carpetas
// y archivos genéricos, «Persona N», teléfono +34600000000, rutas locales en
// /Users/usuario y /Volumes/Externo.

import { scenePng, seeded } from "./media.mjs";

const KB = 1024;
const MB = 1024 ** 2;
const GB = 1024 ** 3;

const rnd = seeded(20261207);
const between = (lo, hi) => Math.round(lo + rnd() * (hi - lo));

let nextFileId = 50_000;
let nextFolderId = 1_000;

/** Un archivo normal (`LogicalFile`). */
function file(name, size, date, added = date) {
  return {
    name,
    size: Math.round(size),
    date,
    added,
    chunked: false,
    cli_split: false,
    manifest_id: null,
    normal_id: nextFileId++,
    parts: [],
    incomplete: false,
  };
}

/** Un archivo dividido por el CLI en partes `.001`, `.002`… */
function splitFile(name, size, date, partSize = 4 * GB - 1) {
  size = Math.round(size);
  const parts = [];
  let left = size;
  let index = 1;
  while (left > 0) {
    const part = Math.min(partSize, left);
    parts.push({ id: nextFileId++, name: `${name}.${String(index).padStart(3, "0")}`, size: part });
    left -= part;
    index++;
  }
  return {
    name,
    size,
    date,
    added: date,
    chunked: true,
    cli_split: true,
    manifest_id: nextFileId++,
    normal_id: null,
    parts,
    incomplete: false,
  };
}

/** Un archivo troceado por la app al que le falta el manifiesto. */
function incompleteFile(name, size, date) {
  size = Math.round(size);
  const parts = [1, 2].map((index) => ({
    id: nextFileId++,
    name: `${name}.o2part.${String(index).padStart(3, "0")}`,
    size: Math.round(size / 2),
  }));
  return {
    name,
    size,
    date,
    added: date,
    chunked: true,
    cli_split: false,
    manifest_id: null,
    normal_id: null,
    parts,
    incomplete: true,
  };
}

const iso = (y, m, d, h = 12, min = 0) =>
  new Date(Date.UTC(y, m - 1, d, h - 1, min, between(0, 59))).toISOString().replace(".000", "");

// ---------- Carpetas ----------

/**
 * Cada carpeta: su ID, nombre, ruta, subcarpetas y archivos. `gen` dice
 * qué inventar al abrir una carpeta sin archivos detallados aquí.
 */
const folders = new Map();

function folder(name, parent, { files = [], gen = null, count = 0 } = {}) {
  const id = nextFolderId++;
  const path = parent ? `${parent.path === "/" ? "" : parent.path}/${name}` : `/${name}`;
  const entry = { id, name, path, parent: parent?.id ?? null, folders: [], files, gen, count };
  folders.set(id, entry);
  if (parent) parent.folders.push(id);
  return entry;
}

const root = { id: null, name: "O2 Cloud", path: "/", folders: [], files: [] };

// Viajes: la carpeta con muchos archivos mezclados.
const viajes = folder("Viajes", root);
folder("Lisboa 2024", viajes, { gen: "photos", count: 46 });
folder("Pirineo 2025", viajes, { gen: "photos", count: 31 });
folder("Roma 2023", viajes, { gen: "photos", count: 52 });
{
  const f = viajes.files;
  for (let n = 2041; n <= 2074; n++) {
    const day = 12 + Math.floor((n - 2041) / 7);
    const taken = iso(2024, 6, day, between(9, 21), between(0, 59));
    // Subidas en dos tandas: el día del viaje y en enero, al ordenar el móvil.
    const added = n % 3 === 0 ? iso(2025, 1, 18, 20, 5) : iso(2024, 6, day, 23, 30);
    f.push(file(`IMG_${n}.jpg`, between(2.1 * MB, 6.4 * MB), taken, added));
  }
  for (const n of [2080, 2081, 2082]) {
    f.push(file(`IMG_${n}.HEIC`, between(1.4 * MB, 3.2 * MB), iso(2024, 6, 17, 19), iso(2025, 1, 18, 20, 6)));
  }
  f.push(file("Mapa ruta.png", 1.8 * MB, iso(2024, 6, 2, 22), iso(2024, 6, 2, 22)));
  f.push(file("VID_20240612_101532.mp4", 412 * MB, iso(2024, 6, 12, 10, 15), iso(2024, 6, 12, 23, 40)));
  f.push(file("VID_20240613_184410.mp4", 268 * MB, iso(2024, 6, 13, 18, 44), iso(2024, 6, 13, 23, 50)));
  f.push(file("IMG_2059.MOV", 186 * MB, iso(2024, 6, 14, 11, 2), iso(2025, 1, 18, 20, 7)));
  f.push(file("IMG_2066.MOV", 94 * MB, iso(2024, 6, 15, 17, 30), iso(2025, 1, 18, 20, 7)));
  f.push(file("Tranvía 28.mp4", 731 * MB, iso(2024, 6, 15, 10, 20), iso(2024, 6, 20, 9)));
  f.push(file("Atardecer Belém.mov", 1.2 * GB, iso(2024, 6, 16, 21, 5), iso(2024, 6, 20, 9, 2)));
  f.push(file("Timelapse puerto.mov", 3.8 * GB, iso(2024, 6, 17, 20, 0), iso(2024, 6, 21, 10)));
  f.push(file("Billetes tren Madrid-Lisboa.pdf", 214 * KB, iso(2024, 5, 20, 18), iso(2024, 5, 20, 18)));
  f.push(file("Reserva hotel Alfama.pdf", 486 * KB, iso(2024, 5, 22, 9), iso(2024, 5, 22, 9)));
  f.push(file("Seguro de viaje.pdf", 1.1 * MB, iso(2024, 5, 28, 13), iso(2024, 5, 28, 13)));
  f.push(file("Itinerario.pdf", 132 * KB, iso(2024, 6, 1, 20), iso(2024, 6, 1, 20)));
  f.push(file("Entradas museo.pdf", 98 * KB, iso(2024, 6, 10, 8), iso(2024, 6, 10, 8)));
  f.push(file("Fado de la plaza.mp3", 7.4 * MB, iso(2024, 6, 14, 22), iso(2024, 6, 20, 9, 5)));
  f.push(file("Lista viaje 01.mp3", 5.2 * MB, iso(2024, 5, 30, 19), iso(2024, 5, 30, 19)));
  f.push(file("Lista viaje 02.mp3", 6.1 * MB, iso(2024, 5, 30, 19), iso(2024, 5, 30, 19)));
  f.push(file("Lista viaje 03.m4a", 4.8 * MB, iso(2024, 5, 30, 19), iso(2024, 5, 30, 19)));
  f.push(file("Presupuesto viaje.xlsx", 38 * KB, iso(2024, 4, 18, 21), iso(2024, 4, 18, 21)));
  f.push(file("Notas del viaje.docx", 64 * KB, iso(2024, 6, 22, 11), iso(2024, 6, 22, 11)));
  f.push(file("Lista de equipaje.txt", 2 * KB, iso(2024, 6, 9, 22), iso(2024, 6, 9, 22)));
  f.push(file("Contactos alojamiento.odt", 21 * KB, iso(2024, 5, 22, 9, 30), iso(2024, 5, 22, 9, 30)));
  f.push(file("Fotos móvil.zip", 2.6 * GB, iso(2024, 6, 23, 10), iso(2024, 6, 23, 10)));
  f.push(splitFile("Vídeo viaje completo.mp4", 9.4 * GB, iso(2024, 7, 2, 18)));
  f.push(incompleteFile("Copia tarjeta SD.img", 7.6 * GB, iso(2024, 7, 3, 9)));
}

const facturas = folder("Facturas 2025", root);
{
  const months = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre"];
  months.forEach((month, i) => {
    facturas.files.push(file(`Factura luz ${month}.pdf`, between(90 * KB, 240 * KB), iso(2025, i + 2, 3, 10)));
  });
  facturas.files.push(file("Factura agua T1.pdf", 180 * KB, iso(2025, 4, 8, 9)));
  facturas.files.push(file("Factura agua T2.pdf", 176 * KB, iso(2025, 7, 8, 9)));
  facturas.files.push(file("Factura internet marzo.pdf", 132 * KB, iso(2025, 3, 15, 9)));
  facturas.files.push(file("Factura gas invierno.pdf", 204 * KB, iso(2025, 2, 21, 9)));
}

const trabajo = folder("Trabajo", root);
folder("Proyectos", trabajo, { gen: "docs", count: 24 });
folder("Presentaciones", trabajo, { gen: "slides", count: 9 });
trabajo.files.push(
  file("Informe trimestral.docx", 312 * KB, iso(2025, 10, 3, 17)),
  file("Calendario 2026.xlsx", 48 * KB, iso(2025, 11, 28, 12)),
  file("Plantilla propuesta.pptx", 2.4 * MB, iso(2025, 9, 14, 16)),
);

const musica = folder("Música", root);

const recetas = folder("Recetas", root);
recetas.files.push(
  file("Tarta de queso.pdf", 340 * KB, iso(2023, 11, 2, 19)),
  file("Croquetas.docx", 28 * KB, iso(2024, 2, 11, 13)),
  file("Paella.jpg", 3.1 * MB, iso(2024, 8, 4, 14)),
  file("Gazpacho.txt", 3 * KB, iso(2024, 7, 1, 12)),
  file("Lentejas.pdf", 220 * KB, iso(2024, 1, 20, 13)),
  file("Bizcocho de limón.pdf", 410 * KB, iso(2025, 3, 9, 18)),
  file("Pan casero.mp4", 156 * MB, iso(2025, 2, 16, 10)),
);

const casa = folder("Casa", root);
folder("Reforma cocina", casa, { gen: "photos", count: 18 });
casa.files.push(
  file("Contrato alquiler.pdf", 1.6 * MB, iso(2023, 9, 1, 10)),
  file("Seguro hogar 2025.pdf", 740 * KB, iso(2025, 1, 15, 10)),
  file("Factura reparación caldera.pdf", 160 * KB, iso(2025, 11, 20, 18)),
  file("Inventario.xlsx", 26 * KB, iso(2024, 3, 3, 12)),
  file("Manual lavadora.pdf", 4.2 * MB, iso(2022, 6, 30, 20)),
);

const coche = folder("Coche", root);
coche.files.push(
  file("ITV 2025.pdf", 260 * KB, iso(2025, 5, 12, 9)),
  file("Seguro coche.pdf", 880 * KB, iso(2025, 2, 1, 9)),
  file("Factura taller abril.pdf", 150 * KB, iso(2025, 4, 22, 18)),
  file("Permiso circulación.pdf", 310 * KB, iso(2021, 10, 5, 11)),
);

folder("Fotos antiguas", root, { gen: "scans", count: 40 });

const copias = folder("Copias de seguridad", root);
copias.files.push(
  splitFile("Copia portátil 2025.zip", 12.3 * GB, iso(2025, 12, 30, 22)),
  file("Contactos.vcf", 86 * KB, iso(2026, 1, 3, 10)),
  file("Exportación notas.zip", 14 * MB, iso(2026, 2, 14, 21)),
);

/** La carpeta vacía. */
folder("Escaneos", root);

const administracion = folder("Administración", root);
administracion.files.push(
  file("Declaración renta 2024.pdf", 1.3 * MB, iso(2025, 6, 20, 19)),
  file("Nómina enero.pdf", 96 * KB, iso(2026, 1, 31, 9)),
  file("Nómina febrero.pdf", 97 * KB, iso(2026, 2, 28, 9)),
  file("Certificado empadronamiento.pdf", 210 * KB, iso(2025, 9, 9, 12)),
  file("Factura dentista.pdf", 120 * KB, iso(2025, 10, 14, 17)),
);

const libros = folder("Libros", root);
libros.files.push(
  file("Don Quijote de la Mancha.epub", 1.9 * MB, iso(2023, 4, 23, 20)),
  file("Guía de jardinería.pdf", 18 * MB, iso(2024, 3, 21, 21)),
  file("Manual de fotografía.pdf", 26 * MB, iso(2024, 9, 1, 22)),
);

root.files.push(
  file("Lista de la compra.txt", 1 * KB, iso(2026, 12, 5, 19)),
  file("Presupuesto reforma.xlsx", 44 * KB, iso(2026, 11, 2, 18)),
  file("Plantilla CV.docx", 36 * KB, iso(2026, 3, 8, 11)),
  file("Léeme.pdf", 64 * KB, iso(2022, 1, 1, 12)),
);

// ---------- Música ----------

const albums = [
  {
    artist: "Los Ejemplos",
    album: "Mareas",
    genre: "Pop",
    titles: ["Mar de fondo", "Bajamar", "Faro", "Arena", "Velas", "Puerto", "Marea alta"],
  },
  {
    artist: "Banda Sintética",
    album: "Luces de ciudad",
    genre: "Rock",
    titles: ["Neón", "Autopista", "Azotea", "Medianoche", "Semáforo", "Tráfico"],
  },
  {
    artist: "Cuarteto Ficticio",
    album: "Norte",
    genre: "Folk",
    titles: ["Niebla", "Montaña", "Río frío", "Hoguera", "Camino", "Invierno"],
  },
  {
    artist: "Orquesta de Prueba",
    album: "Sinfonía en gris",
    genre: "Clásica",
    titles: ["I. Allegro", "II. Andante", "III. Scherzo", "IV. Finale"],
  },
  {
    artist: null,
    album: "Verano 2025",
    genre: "Pop",
    titles: ["Brisa", "Chiringuito", "Ola", "Sombrilla"],
    various: ["Los Ejemplos", "Banda Sintética", "Dúo Imaginario", "Coro Inventado"],
  },
];

const songs = [];
for (const entry of albums) {
  const artistFolder = folder(entry.artist ?? "Recopilatorios", musica);
  const albumFolder = folder(entry.album, artistFolder);
  entry.titles.forEach((title, index) => {
    const name = `${String(index + 1).padStart(2, "0")} ${title}.mp3`;
    const duration = between(150, 320);
    const song = file(name, Math.round(duration * 40 * KB), iso(2025, between(1, 11), between(1, 27), 20));
    albumFolder.files.push(song);
    songs.push({
      file: song,
      path: `${albumFolder.path}/${name}`,
      duration,
      title,
      artist: entry.various ? entry.various[index % entry.various.length] : entry.artist,
      album: entry.album,
      track: index + 1,
      genre: entry.genre,
    });
  });
}
// Canciones sueltas, sin etiqueta de álbum: «Sin álbum».
for (const [name, artist] of [
  ["Maqueta ensayo.mp3", null],
  ["Grabación guitarra.m4a", "Dúo Imaginario"],
  ["Nota de voz canción.mp3", null],
]) {
  const duration = between(60, 200);
  const song = file(name, Math.round(duration * 32 * KB), iso(2026, between(1, 10), between(1, 27), 21));
  musica.files.push(song);
  songs.push({ file: song, path: `/Música/${name}`, duration, title: null, artist, album: null, track: null, genre: null });
}
// Las de Viajes también las lista `media music`.
for (const song of viajes.files.filter((f) => /\.(mp3|m4a)$/i.test(f.name))) {
  songs.push({
    file: song,
    path: `/Viajes/${song.name}`,
    duration: between(140, 260),
    title: null,
    artist: null,
    album: null,
    track: null,
    genre: null,
  });
}

// ---------- Cámara (fotos y vídeos de la raíz) ----------

const cameraYears = [
  { year: "2026", count: 64 },
  { year: "2025", count: 212 },
  { year: "2024", count: 180 },
  { year: "2023", count: 95 },
  { year: "Sin fecha", count: 6 },
];

// ---------- Recuerdos: momentos, lugares y personas ----------

let nextLabelId = 700_000;
const moment = (name, date, files) => ({ id: nextLabelId++, name, date, files });
const moments = [
  moment("Un día como hoy", "2025-12-07", 18),
  moment("Navidad en casa", "2025-12-24", 42),
  moment("Fin de semana en la sierra", "2025-11-08", 27),
  moment("Otoño 2025", "2025-10-19", 35),
  moment("Vacaciones de verano", "2025-08-03", 120),
  moment("Playa", "2025-07-20", 64),
  moment("Pirineo", "2025-07-05", 88),
  moment("Cumpleaños", "2025-05-17", 23),
  moment("Semana Santa", "2025-04-13", 31),
  moment("Primavera 2025", "2025-03-29", 19),
  moment("Nieve", "2025-01-25", 22),
  moment("Año nuevo", "2025-01-01", 15),
  moment("Navidad 2024", "2024-12-24", 47),
  moment("Puente de diciembre", "2024-12-06", 29),
  moment("Otoño 2024", "2024-10-26", 21),
  moment("Lisboa", "2024-06-14", 96),
  moment("Excursión al río", "2024-05-11", 17),
  moment("Roma", "2023-09-22", 103),
  moment("Verano 2023", "2023-08-12", 58),
  moment("Un día como hoy", "2023-12-07", 12),
];

const place = (name, lat, lon, files) => ({ id: nextLabelId++, name, location: { lat, lon }, files });
const places = [
  place("Madrid", 40.4168, -3.7038, 412),
  place("Barcelona", 41.3874, 2.1686, 96),
  place("Valencia", 39.4699, -0.3763, 58),
  place("Sevilla", 37.3891, -5.9845, 33),
  place("Granada", 37.1773, -3.5986, 27),
  place("Bilbao", 43.263, -2.935, 41),
  place("Zaragoza", 41.6488, -0.8891, 12),
  place("Santander", 43.4623, -3.8099, 64),
  place("Málaga", 36.7213, -4.4214, 75),
  place("Salamanca", 40.9701, -5.6635, 9),
  place("Toledo", 39.8628, -4.0273, 22),
  place("Lisboa", 38.7223, -9.1393, 96),
  place("Oporto", 41.1579, -8.6291, 38),
  place("Roma", 41.9028, 12.4964, 103),
  place("París", 48.8566, 2.3522, 1240),
];

const people = [1, 2, 3, 4, 5, 6].map((n) => ({
  id: nextLabelId++,
  name: `Persona ${n}`,
  files: [184, 132, 77, 41, 26, 9][n - 1],
}));

// ---------- Papelera, enlaces, Fotos ----------

let nextTrashId = 900_000;
const trashed = (kind, name, mediatype, size, deleted) => {
  const when = new Date(deleted);
  const expires = new Date(when.getTime() + 60 * 86_400_000);
  return {
    id: nextTrashId++,
    kind,
    name,
    mediatype,
    size,
    deleted: when.toISOString().replace(".000", ""),
    expires: expires.toISOString().replace(".000", ""),
  };
};
const trash = {
  items: [
    trashed("folder", "Borradores", null, null, "2026-12-06T18:20:00Z"),
    trashed("file", "IMG_1988.jpg", "picture", 4.2 * MB, "2026-12-06T18:02:00Z"),
    trashed("file", "VID_20250102_183011.mp4", "video", 822 * MB, "2026-12-05T21:14:00Z"),
    trashed("file", "Factura duplicada.pdf", "file", 140 * KB, "2026-12-04T09:41:00Z"),
    trashed("file", "Canción demo.mp3", "audio", 6.3 * MB, "2026-12-02T22:10:00Z"),
    trashed("folder", "Fotos repetidas", null, null, "2026-11-29T12:00:00Z"),
    trashed("file", "Presupuesto v1.xlsx", "file", 41 * KB, "2026-11-27T17:33:00Z"),
    trashed("file", "Notas antiguas.txt", "file", 2 * KB, "2026-11-20T08:15:00Z"),
    trashed("file", "Captura de pantalla 2025-10-02.png", "picture", 1.1 * MB, "2026-11-18T19:45:00Z"),
    trashed("file", "IMG_2003.HEIC", "picture", 2.6 * MB, "2026-11-12T10:05:00Z"),
    trashed("file", "Copia antigua.zip", "file", 1.9 * GB, "2026-11-03T23:50:00Z"),
    trashed("file", "Informe borrador.docx", "file", 280 * KB, "2026-10-30T16:20:00Z"),
    trashed("file", "Escaneo 017.jpg", "picture", 3.4 * MB, "2026-10-21T11:11:00Z"),
    trashed("folder", "Pruebas", null, null, "2026-10-15T20:30:00Z"),
    trashed("file", "Vídeo sin título.mov", "video", 96 * MB, "2026-10-09T13:00:00Z"),
  ],
  trash_size: Math.round(3.4 * GB),
  trash_expiry_minutes: 60 * 24 * 60,
  truncated: false,
};

const shareToken = () =>
  Array.from({ length: 10 }, () => "abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"[between(0, 55)]).join("");
const folderByPath = (path) => [...folders.values()].find((f) => f.path === path);
// `ListedLink` (commands.rs): cuatro carpetas y, desde el CLI 2.2, tres
// enlaces a archivos (varias fotos, un PDF y un vídeo que el CLI subió en
// partes). La miniatura la pone mock-tauri.js (`thumbnailSeed`). Sus
// tokens van fijos, no de `rnd`: así lo que se saca después (Fotos) sigue
// igual que antes de tenerlos.
const noFiles = { count: null, created: null, thumbnail: null, parts: false };
const shares = [
  ...["/Viajes/Lisboa 2024", "/Recetas", "/Casa/Reforma cocina", "/Trabajo/Presentaciones"].map((path, index) => {
    const target = folderByPath(path);
    return {
      id: 610_000 + index,
      url: `https://cloud.o2online.es/s/${shareToken()}`,
      folder: true,
      name: target.name,
      uses: [37, 5, 0, 12][index],
      folderid: target.id,
      path,
      ...noFiles,
    };
  }),
  ...[
    { token: "f7KqW2xPnB", name: "IMG_2042.jpg", count: 6, created: "2026-11-28T19:05:00Z", thumbnailSeed: 2042 },
    { token: "R4tmZ8cHvL", name: "Billetes tren Madrid-Lisboa.pdf", count: 1, created: "2026-12-03T10:20:00Z" },
    { token: "pX9dN3sQeY", name: "Ruta en bici 4K.mp4", count: 3, created: "2026-12-05T17:40:00Z", parts: true },
  ].map(({ token, ...link }, index) => ({
    id: 611_000 + index,
    url: `https://cloud.o2online.es/s/${token}`,
    folder: false,
    uses: null,
    folderid: null,
    path: null,
    ...noFiles,
    ...link,
  })),
];

const photoAlbums = [
  { id: "album-viajes", title: "Viajes" },
  { id: "album-familia", title: "Familia" },
  { id: "album-recetas", title: "Recetas" },
  { id: "album-capturas", title: "Capturas de pantalla" },
  { id: "album-largos", title: "Vídeos largos" },
];

/** Lo que hay en la fototeca del Mac (`PhotoAsset`): vídeos y fotos recientes. */
const photoAssets = [];
{
  const now = Date.UTC(2026, 11, 6, 12);
  for (let i = 0; i < 64; i++) {
    const video = i % 3 !== 1;
    const n = 4100 + i;
    const big = video && i % 11 === 0;
    photoAssets.push({
      id: `ASSET-${String(i).padStart(4, "0")}/L0/001`,
      name: video ? `IMG_${n}.MOV` : `IMG_${n}.HEIC`,
      size: big ? between(4.3 * GB, 7.8 * GB) : video ? between(40 * MB, 1.6 * GB) : between(1.2 * MB, 4.8 * MB),
      date: now - i * between(9, 30) * 3_600_000,
      duration: video ? (big ? between(900, 2400) : between(8, 300)) : 0,
      media_type: video ? "video" : "photo",
      width: video ? 1920 : 4032,
      height: video ? 1080 : 3024,
    });
  }
}

/** Miniaturas PNG (base64) para `photos_thumbnail`; se reparten por asset. */
const photoPngs = Array.from({ length: 16 }, (_, i) => scenePng(4100 + i * 7).toString("base64"));

export function buildFixture() {
  const folderList = [...folders.values()];
  const used = Math.round(201.4 * GB);
  const quota = 500 * GB;
  const storage = { quota, used, free: quota - used, softdeleted: trash.trash_size, nolimit: false };
  return {
    appVersion: "0.5.6",
    cli: {
      // La ruta real del CLI incluido en la app de macOS.
      path: "/Applications/Cúmulo.app/Contents/Resources/bin/macos/o2cloud",
      version: "2.3.0",
      source: "bundled",
      available: true,
      supported: true,
      minimum_version: "2.3.0",
      managed_updates: false,
    },
    settings: {
      group_camera: true,
      hash_non_media: false,
      slideshow_music: "forget-me-not",
      upload_limit: null,
      download_limit: null,
      skip_empty_folders: true,
      // Fijadas en la barra lateral, como en el prototipo.
      pinned_folders: ["/Viajes", "/Facturas 2025", "/Trabajo"].map((path) => {
        const pinned = folderByPath(path);
        return { id: pinned.id, name: pinned.name, path };
      }),
    },
    storage,
    session: {
      logged_in: true,
      raw: "",
      phone: "+34600000000",
      since: "2026-12-07T08:12:00Z",
      session: "active",
      renews_silently: true,
      login: "app",
      stored: "keychain",
      profile: null,
      storage,
    },
    library: {
      files: 18_432,
      bytes: Math.round(168.2 * GB),
      copies: 18_951,
      devices: 2,
      last_sync: null, // la pone el mock: hace 40 minutos
      pending_snapshot: false,
      device_id: "mac-0000-harness",
    },
    root: { folders: root.folders, files: root.files },
    folders: Object.fromEntries(folderList.map((f) => [f.id, f])),
    cameraYears,
    songs,
    labels: { moments, places, people },
    trash,
    shares,
    photos: { albums: photoAlbums, assets: photoAssets, pngs: photoPngs },
  };
}
