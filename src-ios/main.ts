// Cúmulo en el iPhone (prototipo): entrar, recorrer las carpetas y ver las
// fotos. Solo lee: nada aquí sube, mueve ni borra.

import { invoke } from "@tauri-apps/api/core";
import { icon, type IconName } from "../src/icons.ts";
import { plural } from "../src/counts.ts";
import { isSessionError } from "../src/session.ts";
import {
  type FileEntry,
  type FileKind,
  type FolderEntry,
  type Login,
  type VirtualEntry,
  formatDay,
  formatSize,
  formatSpan,
  kindOf,
  mostlyMedia,
  previewId,
  sortFiles,
  sortFolders,
  summarize,
} from "./files.ts";

interface Listing {
  folders: FolderEntry[];
  files: FileEntry[];
  virtual_folders: VirtualEntry[];
  stale: boolean;
}

interface Status {
  logged_in: boolean;
  phone: string | null;
  /** Dónde está guardada la sesión, aunque haya caducado; null si no hay. */
  stored: string | null;
  storage: { quota: number; used: number; nolimit: boolean } | null;
}

interface Thumbnail {
  id: number;
  thumbnail: string | null;
  preview: string | null;
}

interface Place {
  title: string;
  id: number | null;
  path: string | null;
  virtual: string | null;
}

interface Screen {
  place: Place;
  root: HTMLElement;
  body: HTMLElement;
  /** Lo que se dibuja ahora, en orden. */
  listing: Listing | null;
  files: FileEntry[];
  grid: boolean | null;
  seq: number;
  observer: IntersectionObserver | null;
}

const ROOT: Place = { title: "O2 Cloud", id: null, path: "/", virtual: null };
const PAGE = 150;
const KIND_ICONS: Record<FileKind, IconName> = {
  photo: "file-image",
  video: "file-video-camera",
  music: "file-music",
  document: "file-text",
  archive: "file-archive",
  other: "file",
};

const app = document.querySelector<HTMLElement>("#app")!;
const statusLine = document.querySelector<HTMLElement>("#status")!;
const screens: Screen[] = [];

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children);
  return node;
}

function button(className: string, label: string, onClick: () => void, ...children: (Node | string)[]) {
  const node = el("button", className, ...children);
  node.type = "button";
  if (children.some((child) => typeof child !== "string")) node.setAttribute("aria-label", label);
  else if (!children.length) node.textContent = label;
  node.addEventListener("click", onClick);
  return node;
}

function say(text: string) {
  statusLine.textContent = text;
}

// ---------- La sesión ----------

let loggingIn: Promise<void> | null = null;

/** Un solo inicio de sesión a la vez, lo pida quien lo pida. */
function logIn(): Promise<void> {
  loggingIn ??= invoke("login", { service: "o2", method: "web" })
    .then(() => undefined)
    .finally(() => {
      loggingIn = null;
    });
  return loggingIn;
}

/** `work`, y otra vez con una sesión nueva si la que había ha caducado. */
async function withSession<T>(work: () => Promise<T>): Promise<T> {
  try {
    return await work();
  } catch (error) {
    if (!isSessionError(String(error))) throw error;
  }
  say("Renovando la sesión");
  await logIn();
  return work();
}

// ---------- Miniaturas ----------

const thumbnails = new Map<number, Thumbnail>();
const waiting = new Map<number, ((thumbnail: Thumbnail | null) => void)[]>();
let asking = false;
let timer = 0;

/** La miniatura de `id`, pedida junto con las demás que hacen falta ahora. */
function thumbnailOf(id: number): Promise<Thumbnail | null> {
  const known = thumbnails.get(id);
  if (known) return Promise.resolve(known);
  return new Promise((resolve) => {
    const others = waiting.get(id);
    if (others) others.push(resolve);
    else waiting.set(id, [resolve]);
    if (!asking && !timer) timer = window.setTimeout(askThumbnails, 60);
  });
}

async function askThumbnails() {
  timer = 0;
  // Las últimas pedidas primero: son las que están a la vista.
  const ids = [...waiting.keys()].slice(-60);
  if (!ids.length) return;
  asking = true;
  try {
    for (const found of await withSession(() => invoke<Thumbnail[]>("file_thumbnails", { ids }))) {
      thumbnails.set(found.id, found);
    }
  } catch {
    // Sin red o sin sesión: se queda el icono, y se piden al volver a verse.
  }
  for (const id of ids) {
    for (const resolve of waiting.get(id) ?? []) resolve(thumbnails.get(id) ?? null);
    waiting.delete(id);
  }
  asking = false;
  if (waiting.size) void askThumbnails();
}

const pictures = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      const slot = entry.target as HTMLElement;
      pictures.unobserve(slot);
      void thumbnailOf(Number(slot.dataset.id)).then((found) => {
        const url = found?.thumbnail ?? found?.preview;
        if (!url) return;
        const image = el("img");
        image.alt = "";
        image.decoding = "async";
        image.addEventListener("load", () => slot.replaceChildren(image));
        image.src = url;
      });
    }
  },
  { rootMargin: "300px" },
);

function picture(className: string, file: FileEntry): HTMLElement {
  const slot = el("span", className, icon(KIND_ICONS[kindOf(file.name)], "lg"));
  const id = previewId(file);
  if (id != null) {
    slot.dataset.id = String(id);
    pictures.observe(slot);
  }
  return slot;
}

// ---------- Pantallas ----------

function pushScreen(place: Place) {
  const body = el("div", "body");
  const root = el("section", "screen", body);
  const screen: Screen = { place, root, body, listing: null, files: [], grid: null, seq: 0, observer: null };
  const below = screens.at(-1);
  screens.push(screen);
  drawBar(screen);
  app.append(root);
  if (below) {
    below.root.inert = true;
    root.classList.add("arrives");
    backSwipe(screen);
  }
  void load(screen, false);
}

function popScreen() {
  if (screens.length < 2) return;
  const screen = screens.pop()!;
  screens.at(-1)!.root.inert = false;
  screen.seq++;
  screen.observer?.disconnect();
  screen.root.style.transform = "";
  screen.root.classList.remove("arrives");
  screen.root.classList.add("leaves");
  const gone = () => screen.root.remove();
  screen.root.addEventListener("animationend", gone, { once: true });
  // Con «Reducir movimiento» no hay animación que esperar.
  window.setTimeout(gone, 400);
}

/** Volver arrastrando desde el borde izquierdo. */
function backSwipe(screen: Screen) {
  let from: Touch | null = null;
  let moved = 0;
  screen.root.addEventListener(
    "touchstart",
    (event) => {
      const touch = event.touches[0];
      from = event.touches.length === 1 && touch.clientX < 24 ? touch : null;
      moved = 0;
    },
    { passive: true },
  );
  screen.root.addEventListener(
    "touchmove",
    (event) => {
      if (!from) return;
      moved = Math.max(0, event.touches[0].clientX - from.clientX);
      if (moved > 8) event.preventDefault();
      screen.root.style.transform = `translateX(${moved}px)`;
    },
    { passive: false },
  );
  const end = () => {
    if (!from) return;
    from = null;
    if (moved > window.innerWidth / 3) popScreen();
    else screen.root.style.transform = "";
  };
  screen.root.addEventListener("touchend", end);
  screen.root.addEventListener("touchcancel", end);
}

function drawBar(screen: Screen) {
  screen.root.querySelector(".bar")?.remove();
  const at = screens.indexOf(screen);
  const bar = el("header", "bar");
  if (at > 0) {
    const back = button("bar-button", `Volver a ${screens[at - 1].place.title}`, popScreen, icon("chevron-left", "lg"));
    bar.append(back);
  }
  bar.append(el("h1", "bar-title", screen.place.title));
  const grid = showsGrid(screen);
  if (screen.files.some((file) => previewId(file) != null)) {
    bar.append(
      button(
        "bar-button",
        grid ? "Ver como lista" : "Ver como cuadrícula",
        () => {
          screen.grid = !showsGrid(screen);
          drawBar(screen);
          draw(screen);
        },
        icon(grid ? "list" : "layout-grid", "lg"),
      ),
    );
  }
  bar.append(button("bar-button", "Recargar", () => void load(screen, true), icon("rotate-cw", "lg")));
  if (at === 0) bar.append(button("bar-button", "Ajustes", () => void openSettings(), icon("settings", "lg")));
  screen.root.prepend(bar);
}

function showsGrid(screen: Screen): boolean {
  return screen.grid ?? mostlyMedia(screen.files);
}

function message(name: IconName, title: string, text: string, action?: HTMLElement) {
  const node = el("div", "message", icon(name, "lg"), el("h2", "", title), el("p", "", text));
  if (action) node.append(action);
  return node;
}

async function load(screen: Screen, fresh: boolean): Promise<void> {
  const seq = ++screen.seq;
  const { place } = screen;
  screen.root.setAttribute("aria-busy", "true");
  if (!screen.listing) screen.body.replaceChildren(message("loader-circle", "Cargando…", ""));
  try {
    const listing = await withSession(() =>
      invoke<Listing>("list_dir", {
        folderId: place.id,
        path: place.path,
        virtualPath: place.virtual,
        fresh,
      }),
    );
    if (seq !== screen.seq) return;
    screen.listing = listing;
    screen.files = sortFiles(listing.files);
    drawBar(screen);
    draw(screen);
    say(`${place.title}: ${countOf(screen)}`);
    // Lo guardado se enseña ya, y se pide lo de ahora por detrás.
    if (listing.stale && !fresh) return load(screen, true);
  } catch (error) {
    if (seq !== screen.seq) return;
    const text = String(error);
    say(text);
    // Con algo ya a la vista, se queda.
    if (screen.listing) return;
    screen.body.replaceChildren(
      message(
        "circle-alert",
        "No se pudo abrir",
        text,
        button("primary", "Reintentar", () => void load(screen, true)),
      ),
    );
  } finally {
    if (seq === screen.seq) screen.root.removeAttribute("aria-busy");
  }
}

function countOf(screen: Screen): string {
  const folders = screen.listing!.folders.length + screen.listing!.virtual_folders.length;
  const parts = [];
  if (folders) parts.push(plural(folders, "carpeta", "carpetas"));
  if (screen.files.length) parts.push(plural(screen.files.length, "archivo", "archivos"));
  return parts.join(" y ") || "vacía";
}

function folderRow(name: IconName, title: string, entry: { files: number; size: number }, open: () => void) {
  const detail = entry.files ? `${plural(entry.files, "archivo", "archivos")} · ${formatSize(entry.size)}` : "";
  const text = el("span", "row-text", el("span", "row-name", title));
  if (detail) text.append(el("span", "row-detail", detail));
  const row = el("button", "row", el("span", "row-icon folder", icon(name, "lg")), text, icon("chevron-right"));
  row.type = "button";
  row.addEventListener("click", open);
  return row;
}

function draw(screen: Screen) {
  screen.observer?.disconnect();
  const { listing, files, body } = screen;
  if (!listing) return;
  const at = body.scrollTop;
  body.replaceChildren();
  const folders = el("div", "rows");
  for (const entry of listing.virtual_folders) {
    folders.append(
      folderRow(entry.key.startsWith("camera") ? "camera" : "folder", entry.name, entry, () =>
        pushScreen({ title: entry.name, id: null, path: null, virtual: entry.key }),
      ),
    );
  }
  for (const entry of sortFolders(listing.folders)) {
    folders.append(
      folderRow("folder", entry.name, entry, () =>
        pushScreen({ title: entry.name, id: entry.id, path: null, virtual: null }),
      ),
    );
  }
  if (folders.childElementCount) body.append(folders);
  if (!folders.childElementCount && !files.length) {
    body.append(message("folder-open", "Carpeta vacía", "Aquí no hay nada."));
    return;
  }
  const grid = showsGrid(screen);
  const list = el("div", grid ? "grid" : "rows");
  body.append(list);
  // Por tandas: una raíz sincronizada puede tener decenas de miles.
  let drawn = 0;
  const more = el("div", "more");
  const page = () => {
    const upTo = Math.min(files.length, drawn + PAGE);
    const batch = document.createDocumentFragment();
    for (; drawn < upTo; drawn++) batch.append(grid ? cell(screen, drawn) : fileRow(screen, drawn));
    list.append(batch);
    if (drawn >= files.length) {
      screen.observer?.disconnect();
      more.replaceWith(el("p", "count", countOf(screen)));
    }
  };
  body.append(more);
  screen.observer = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && page(), {
    root: body,
    rootMargin: "800px",
  });
  page();
  // Al recargar, de vuelta a donde se estaba.
  while (drawn < files.length && body.scrollHeight < at + body.clientHeight) page();
  body.scrollTop = at;
  if (drawn < files.length) screen.observer.observe(more);
}

function fileRow(screen: Screen, index: number): HTMLElement {
  const file = screen.files[index];
  const detail = [formatSize(file.size), formatDay(file.date ?? file.added), file.incomplete ? "incompleto" : ""]
    .filter(Boolean)
    .join(" · ");
  const parts = [
    picture("row-icon", file),
    el("span", "row-text", el("span", "row-name", file.name), el("span", "row-detail", detail)),
  ];
  if (previewId(file) == null) return el("div", "row", ...parts);
  const row = el("button", "row", ...parts);
  row.type = "button";
  row.addEventListener("click", () => openViewer(screen, index, row));
  return row;
}

function cell(screen: Screen, index: number): HTMLElement {
  const file = screen.files[index];
  const slot = picture("cell-picture", file);
  if (previewId(file) == null) return el("div", "cell", slot, el("span", "cell-name", file.name));
  const label = `${kindOf(file.name) === "video" ? "Vídeo" : "Foto"} ${file.name}`;
  const node = button("cell", label, () => openViewer(screen, index, node), slot);
  if (kindOf(file.name) === "video") node.append(el("span", "cell-badge", icon("play", "xs")));
  return node;
}

// ---------- Visor ----------

function openViewer(screen: Screen, start: number, opener: HTMLElement) {
  const files = screen.files.filter((file) => previewId(file) != null);
  let at = files.indexOf(screen.files[start]);
  const title = el("span", "viewer-title");
  const detail = el("span", "viewer-detail");
  const track = el("div", "viewer-track");
  const close = () => {
    document.removeEventListener("keydown", onKey);
    viewer.remove();
    app.inert = false;
    opener.focus({ preventScroll: true });
  };
  const closer = button("viewer-close", "Cerrar", close, icon("x", "lg"));
  const viewer = el("div", "viewer", track, el("div", "viewer-bar", el("div", "viewer-text", title, detail), closer));
  viewer.setAttribute("role", "dialog");
  viewer.setAttribute("aria-modal", "true");
  viewer.setAttribute("aria-label", "Vista previa");

  const slide = (index: number) => {
    const node = el("div", "slide");
    const file = files[index];
    if (!file) return node;
    node.append(icon("loader-circle", "lg"));
    void thumbnailOf(previewId(file)!).then((found) => {
      const url = found?.preview ?? found?.thumbnail;
      if (!url) {
        node.replaceChildren(message(KIND_ICONS[kindOf(file.name)], "Sin vista previa", "O2 no tiene una de este archivo."));
        return;
      }
      const image = el("img");
      image.alt = file.name;
      image.addEventListener("load", () => node.replaceChildren(image));
      image.addEventListener("error", () =>
        node.replaceChildren(message("circle-alert", "No se pudo cargar", "Comprueba la conexión.")),
      );
      image.src = url;
    });
    return node;
  };
  const draw = () => {
    const file = files[at];
    title.textContent = file.name;
    const kind = kindOf(file.name) === "video" ? "Vídeo, solo la imagen" : "";
    detail.textContent = [`${at + 1} de ${files.length}`, formatDay(file.date ?? file.added), formatSize(file.size), kind]
      .filter(Boolean)
      .join(" · ");
    track.style.transition = "none";
    track.style.transform = "";
    track.replaceChildren(slide(at - 1), slide(at), slide(at + 1));
  };
  const go = (step: number) => {
    if (!files[at + step]) {
      track.style.transition = "";
      track.style.transform = "";
      return;
    }
    track.style.transition = "";
    track.style.transform = `translateX(${-step * 100}%)`;
    at += step;
    window.setTimeout(draw, matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 220);
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Escape") close();
    if (event.key === "ArrowLeft") go(-1);
    if (event.key === "ArrowRight") go(1);
  };
  let from: { x: number; y: number } | null = null;
  let dx = 0;
  let dy = 0;
  viewer.addEventListener("touchstart", (event) => {
    from = event.touches.length === 1 ? { x: event.touches[0].clientX, y: event.touches[0].clientY } : null;
    dx = dy = 0;
  });
  viewer.addEventListener(
    "touchmove",
    (event) => {
      if (!from) return;
      event.preventDefault();
      dx = event.touches[0].clientX - from.x;
      dy = event.touches[0].clientY - from.y;
      track.style.transition = "none";
      track.style.transform =
        Math.abs(dy) > Math.abs(dx) ? `translateY(${Math.max(0, dy)}px)` : `translateX(${dx}px)`;
    },
    { passive: false },
  );
  viewer.addEventListener("touchend", () => {
    if (!from) return;
    from = null;
    if (dy > 110 && dy > Math.abs(dx)) close();
    else if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy)) go(dx < 0 ? 1 : -1);
    else go(0);
  });
  app.inert = true;
  document.body.append(viewer);
  document.addEventListener("keydown", onKey);
  draw();
  closer.focus({ preventScroll: true });
}

// ---------- Ajustes ----------

function fact(name: string, value: string) {
  return el("div", "fact", el("dt", "", name), el("dd", "", value));
}

async function openSettings() {
  const content = el("div", "sheet-content");
  const sheet = el("dialog", "sheet");
  const draw = async () => {
    const logins = await invoke<Login[]>("ios_logins");
    const summary = summarize(logins);
    const account = el("dl", "facts");
    const session = el("dl", "facts");
    const last = logins.at(-1);
    const now = Date.now() / 1000;
    if (last) {
      session.append(fact("Última sesión", `hace ${formatSpan(now - last.at)}, ${last.shown ? "con SMS" : "sola"}`));
    }
    session.append(fact("Renovada sola desde el último SMS", plural(summary.renewals, "vez", "veces")));
    session.append(fact("Ha llegado a durar", summary.longest == null ? "Sin datos aún" : formatSpan(summary.longest)));
    if (summary.askedAgain.length) {
      session.append(fact("Volvió a pedir el SMS a", summary.askedAgain.slice(-3).map(formatSpan).join(", ")));
    }
    const renew = button("secondary", "Renovar la sesión ahora", () => {
      renew.disabled = true;
      void logIn()
        .then(draw)
        .catch((error) => {
          note.textContent = String(error);
          renew.disabled = false;
        });
    });
    const note = el(
      "p",
      "note",
      "O2 cierra la sesión al rato de no usarla. Cúmulo la renueva sin SMS mientras Telefónica te recuerde: aquí se mide cuánto.",
    );
    const out = button("danger", "Cerrar sesión", async () => {
      out.disabled = true;
      try {
        await invoke("logout");
        sheet.close();
        welcome();
      } catch (error) {
        note.textContent = String(error);
        out.disabled = false;
      }
    });
    content.replaceChildren(el("h3", "", "Cuenta"), account, el("h3", "", "Sesión"), session, note, renew, out);
    account.append(fact("Teléfono", "…"));
    try {
      const status = await invoke<Status>("get_session_status");
      account.replaceChildren(fact("Teléfono", status.phone ?? "—"));
      if (status.storage) {
        const { used, quota, nolimit } = status.storage;
        account.append(fact("Espacio", nolimit ? formatSize(used) : `${formatSize(used)} de ${formatSize(quota)}`));
      }
    } catch (error) {
      account.replaceChildren(fact("Cuenta", String(error)));
    }
  };
  const done = button("sheet-done", "Hecho", () => sheet.close());
  const heading = el("h2", "", "Ajustes");
  heading.id = "sheet-title";
  sheet.setAttribute("aria-labelledby", heading.id);
  sheet.append(el("header", "sheet-bar", heading, done), content);
  sheet.addEventListener("close", () => sheet.remove());
  sheet.addEventListener("click", (event) => event.target === sheet && sheet.close());
  document.body.append(sheet);
  sheet.showModal();
  await draw().catch((error) => content.replaceChildren(el("p", "note", String(error))));
}

// ---------- Entrar ----------

function clear() {
  for (const screen of screens.splice(0)) {
    screen.seq++;
    screen.observer?.disconnect();
  }
  thumbnails.clear();
  app.replaceChildren();
}

function welcome(problem = "") {
  clear();
  const error = el("p", "problem", problem);
  error.setAttribute("role", "alert");
  const enter = button("primary", "Entrar en O2 Cloud", () => {
    enter.disabled = true;
    enter.textContent = "Abriendo O2 Cloud…";
    void logIn().then(home, (reason) => welcome(String(reason)));
  });
  app.append(
    el(
      "main",
      "welcome",
      el("span", "welcome-mark", icon("cloud", "lg")),
      el("h1", "", "Cúmulo"),
      el("p", "", "Tus archivos de O2 Cloud en el iPhone. Es un prototipo: solo se pueden ver."),
      enter,
      error,
      el("p", "note", "Cliente no oficial, sin relación con Telefónica ni O2."),
    ),
  );
}

function home() {
  clear();
  pushScreen(ROOT);
}

async function start() {
  app.append(message("cloud", "Cúmulo", "Abriendo tu sesión…"));
  try {
    const status = await invoke<Status>("get_session_status");
    if (status.logged_in) return home();
    // Nunca ha entrado, o cerró la sesión: que entre cuando quiera.
    if (!status.stored) return welcome();
  } catch (error) {
    if (!isSessionError(String(error))) return welcome(String(error));
  }
  // La sesión guardada ha caducado: muchas veces se renueva sola.
  try {
    await logIn();
    home();
  } catch (error) {
    welcome(String(error));
  }
}

let hiddenAt = 0;
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    hiddenAt = Date.now();
  } else if (Date.now() - hiddenAt > 10 * 60_000) {
    const screen = screens.at(-1);
    if (screen) void load(screen, true);
  }
});

void start();
