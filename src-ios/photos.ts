// Fotos: Cámara como cuadrícula por meses (la misma que el escritorio, que
// solo tiene en la página lo que se ve: vale para decenas de miles), y los
// Momentos, Lugares y Personas de O2.

import { formatClipTime } from "../src/clip-time.ts";
import { plural } from "../src/counts.ts";
import { PhotoGrid, type GridLayout } from "../src/photo-grid.ts";
import { call, listDir, loadVideoLengths, videoLength, wantThumbnail } from "./backend.ts";
import { KIND_ICONS, fileMenu, type Context } from "./browse.ts";
import { button, el, icon, loadImage, remembered, say } from "./dom.ts";
import {
  formatDay,
  kindOf,
  photoGroups,
  photosText,
  previewId,
  sortPhotos,
  type FileEntry,
  type Grouping,
  type VirtualEntry,
} from "./files.ts";
import { actionSheet } from "./sheets.ts";
import { message, moreButton, openScreen, segmented, type Screen, type TabKey } from "./shell.ts";
import { openViewer } from "./viewer.ts";

type Part = "camera" | "moments" | "places" | "people";

const PARTS: { key: Part; label: string }[] = [
  { key: "camera", label: "Cámara" },
  { key: "moments", label: "Momentos" },
  { key: "places", label: "Lugares" },
  { key: "people", label: "Personas" },
];

const GROUPINGS: { key: Grouping; label: string }[] = [
  { key: "years", label: "Años" },
  { key: "months", label: "Meses" },
  { key: "days", label: "Días" },
];

/** El lado mínimo de una foto: salen 3, 4 o 6 por fila en un iPhone de pie. */
const SIZES: { key: string; label: string; size: number }[] = [
  { key: "large", label: "Grandes", size: 120 },
  { key: "medium", label: "Medianas", size: 90 },
  { key: "small", label: "Pequeñas", size: 60 },
];

const partChoice = remembered<Part>("cumulo.ios.photos", PARTS.map((part) => part.key), "camera");
const groupingChoice = remembered<Grouping>("cumulo.ios.grouping", GROUPINGS.map((g) => g.key), "months");
const sizeChoice = remembered("cumulo.ios.photo-size", SIZES.map((size) => size.key), "medium");

const sizeNow = () => SIZES.find((size) => size.key === sizeChoice.get())!.size;
const layoutNow = (): GridLayout => ({ size: sizeNow(), gap: 2, caption: 0, stretch: true, grouped: true, selectable: false });

// ---------- La cuadrícula de fotos ----------

interface Photos {
  grid: PhotoGrid;
  files: FileEntry[];
  set(files: FileEntry[], grouping: Grouping, label: string): void;
  relayout(): void;
}

/** Una cuadrícula de fotos en `root`, que se desplaza con `scroller`. */
function photoGrid(root: HTMLElement, scroller: HTMLElement, context: Context): Photos {
  const waits = new WeakMap<HTMLElement, () => void>();
  const photos: Photos = {
    files: [],
    grid: new PhotoGrid(
      root,
      scroller,
      {
        renderCell(index, cell) {
          const file = photos.files[index];
          const kind = kindOf(file.name);
          cell.classList.add("photo-cell");
          const id = previewId(file);
          const length = kind === "video" && id != null ? videoLength(id) : undefined;
          const clip = length ? formatClipTime(length) : "";
          cell.setAttribute("aria-label", [kind === "video" ? "Vídeo" : "Foto", file.name, formatDay(file.date), clip].filter(Boolean).join(", "));
          cell.append(el("span", "photo-cell__icon", icon(KIND_ICONS[kind], "lg")));
          if (id != null) {
            waits.set(
              cell,
              wantThumbnail(id, (found) => {
                const url = found?.thumbnail ?? found?.preview;
                if (!url) return;
                const image = loadImage(url, () => image.parentElement === cell && cell.classList.add("has-image"));
                image.className = "photo-cell__image";
                cell.append(image);
              }),
            );
          }
          if (kind === "video") cell.append(el("span", "photo-cell__badge", icon("play", "xs"), clip));
        },
        releaseCell(_index, cell) {
          waits.get(cell)?.();
          waits.delete(cell);
          cell.classList.remove("has-image");
        },
        isSelected: () => false,
        cursor: () => -1,
        click: (index) => openViewer({ files: photos.files, index, opener: photos.grid.cellOf(index), context }),
        open: () => {},
        menu: (index) => fileMenu(photos.files[index], context),
      },
      layoutNow(),
    ),
    set(files, grouping, label) {
      photos.files = files;
      photos.grid.set(files.length, photoGroups(files, grouping), label, layoutNow());
    },
    relayout() {
      photos.grid.setSize(sizeNow());
    },
  };
  // El raíl de años, quieto, solo tapa fotos: se enseña al desplazar y un
  // momento después (a VoiceOver no se le quita).
  let still = 0;
  scroller.addEventListener(
    "scroll",
    () => {
      if (root.hidden || !root.isConnected) return;
      root.classList.add("is-moving");
      window.clearTimeout(still);
      still = window.setTimeout(() => root.classList.remove("is-moving"), 1800);
    },
    { passive: true },
  );
  // Mantener pulsada una foto: su menú. Pellizcar la cuadrícula: fotos más
  // grandes o más pequeñas, como en Fotos de iOS (y no abre la de debajo de
  // un dedo, que es lo que WebKit hace con un pellizco que nadie atiende).
  let timer = 0;
  let from = { x: 0, y: 0 };
  let held = false;
  let pinch = 0;
  // Hasta el siguiente toque de un dedo: al cambiar de tamaño la celda tocada
  // desaparece, y con ella el final de este gesto.
  let pinched = false;
  const spread = (touches: TouchList) => Math.hypot(touches[0].clientX - touches[1].clientX, touches[0].clientY - touches[1].clientY);
  root.addEventListener(
    "touchstart",
    (event) => {
      window.clearTimeout(timer);
      held = false;
      pinch = event.touches.length === 2 ? spread(event.touches) : 0;
      pinched = event.touches.length > 1;
      const index = event.touches.length === 1 ? photos.grid.indexOf(event.target) : -1;
      if (index < 0) return;
      from = { x: event.touches[0].clientX, y: event.touches[0].clientY };
      timer = window.setTimeout(() => {
        held = true;
        fileMenu(photos.files[index], context);
      }, 450);
    },
    { passive: true },
  );
  root.addEventListener(
    "touchmove",
    (event) => {
      if (event.touches.length === 2) {
        window.clearTimeout(timer);
        pinched = true;
        const now = spread(event.touches);
        // El segundo dedo llegó después, o empezó fuera de la cuadrícula.
        if (!pinch) pinch = now;
        const step = now > pinch * 1.3 ? -1 : now < pinch / 1.3 ? 1 : 0;
        if (!step) return;
        pinch = now;
        const next = SIZES[SIZES.findIndex((size) => size.key === sizeChoice.get()) + step];
        if (!next) return;
        sizeChoice.set(next.key);
        photos.relayout();
        return;
      }
      if (Math.hypot(event.touches[0].clientX - from.x, event.touches[0].clientY - from.y) > 10) window.clearTimeout(timer);
    },
    { passive: true },
  );
  root.addEventListener("touchend", (event) => {
    window.clearTimeout(timer);
    if (event.touches.length < 2) pinch = 0;
    if (held) event.preventDefault();
  });
  root.addEventListener(
    "click",
    (event) => {
      if (!pinched) return;
      pinched = false;
      event.stopPropagation();
      event.preventDefault();
    },
    true,
  );
  root.addEventListener("touchcancel", () => window.clearTimeout(timer));
  return photos;
}

/** El menú de la cuadrícula: cómo se agrupa y de qué tamaño son las fotos. */
function gridMenu(title: string, options: { grouping?: (next: Grouping) => void; resize: () => void; reload: () => void }) {
  actionSheet({
    title,
    actions: [
      options.grouping ? "Agrupar" : null,
      ...(options.grouping
        ? GROUPINGS.map((one) => ({
            label: `Por ${one.label.toLowerCase()}`,
            icon: "calendar" as const,
            checked: groupingChoice.get() === one.key,
            run: () => {
              groupingChoice.set(one.key);
              options.grouping!(one.key);
            },
          }))
        : []),
      "Tamaño",
      ...SIZES.map((one) => ({
        label: `Fotos ${one.label.toLowerCase()}`,
        icon: "image" as const,
        checked: sizeChoice.get() === one.key,
        run: () => {
          sizeChoice.set(one.key);
          options.resize();
        },
      })),
      "",
      { label: "Recargar", icon: "rotate-cw", run: options.reload },
    ],
  });
}

// ---------- La pestaña ----------

interface View {
  root: HTMLElement;
  loaded: boolean;
  scroll: number;
  load(fresh: boolean): Promise<void>;
  menu?: () => void;
}

export function startPhotos(tab: TabKey) {
  const screen = openScreen(tab, { title: "Fotos" });
  const context: Context = { tab, reload: () => void views[shown].load(true) };
  let shown: Part = partChoice.get();

  const views: Record<Part, View> = {
    camera: cameraView(screen, context),
    moments: labelsView(screen, "moments"),
    places: labelsView(screen, "places"),
    people: labelsView(screen, "people"),
  };
  for (const view of Object.values(views)) {
    view.root.hidden = true;
    screen.content.append(view.root);
  }

  const show = (part: Part) => {
    views[shown].scroll = screen.body.scrollTop;
    views[shown].root.hidden = true;
    shown = part;
    partChoice.set(part);
    const view = views[part];
    view.root.hidden = false;
    screen.body.scrollTop = view.scroll;
    screen.setActions(...(view.menu ? [moreButton("Opciones", view.menu)] : []));
    if (!view.loaded) void view.load(false);
  };
  screen.setSubbar(segmented("Qué fotos", PARTS, shown, show));
  screen.onRefresh = () => views[shown].load(true);
  show(shown);
}

function cameraView(screen: Screen, context: Context): View {
  const root = el("div", "part");
  const holder = el("div", "");
  const status = el("div", "part-status");
  root.append(status, holder);
  let photos: Photos | null = null;
  let seq = 0;
  const view: View = {
    root,
    loaded: false,
    scroll: 0,
    async load(fresh) {
      const mine = ++seq;
      screen.busy(true);
      if (!view.loaded) status.replaceChildren(message("loader-circle", "Cargando tus fotos…", ""));
      try {
        const listing = await listDir({ id: null, path: "/", virtual: "camera" }, fresh);
        if (mine !== seq) return;
        const files = sortPhotos(listing.files);
        view.loaded = true;
        if (!files.length) {
          holder.hidden = true;
          status.replaceChildren(
            message("camera", "Sin fotos todavía", "Aquí salen las fotos y los vídeos que el móvil sincroniza con O2 Cloud."),
          );
          return;
        }
        status.replaceChildren();
        holder.hidden = false;
        photos ??= photoGrid(holder, screen.body, context);
        photos.set(files, groupingChoice.get(), "Cámara");
        say(`Cámara: ${photosText(files.length, files.filter((file) => kindOf(file.name) === "video").length)}`);
        void loadVideoLengths(() => photos?.grid.redraw());
        if (listing.stale && !fresh) return view.load(true);
      } catch (error) {
        if (mine !== seq) return;
        if (view.loaded) return;
        status.replaceChildren(
          message("circle-alert", "No se pudo abrir Cámara", String(error), button("primary", "Reintentar", () => void view.load(true))),
        );
      } finally {
        if (mine === seq) screen.busy(false);
      }
    },
    menu: () =>
      gridMenu("Cámara", {
        grouping: (next) => {
          if (!photos) return;
          screen.body.scrollTop = 0;
          photos.set(photos.files, next, "Cámara");
        },
        resize: () => photos?.relayout(),
        reload: () => void view.load(true),
      }),
  };
  return view;
}

// ---------- Momentos, Lugares y Personas ----------

const LABELS: Record<Exclude<Part, "camera">, { title: string; one: string; many: string; empty: [Parameters<typeof icon>[0], string, string] }> = {
  moments: { title: "Momentos", one: "momento", many: "momentos", empty: ["sparkles", "Sin momentos todavía", "O2 los hace solo con tus fotos, por fechas y sitios."] },
  places: { title: "Lugares", one: "lugar", many: "lugares", empty: ["map-pin", "Sin lugares todavía", "O2 agrupa aquí las fotos que guardan dónde se hicieron."] },
  people: { title: "Personas", one: "persona", many: "personas", empty: ["users-round", "Sin personas todavía", "O2 agrupa aquí las fotos por las caras que reconoce."] },
};

/** Una persona sin nombre va por su ID: «Sin nombre». */
function labelName(entry: VirtualEntry): string {
  return entry.kind === "label-people" && entry.name === entry.key.slice("label:".length) ? "Sin nombre" : entry.name;
}

/** Recorta la cara de la foto grande de una persona: como el escritorio (main.ts, cutFace). */
function cutFace(image: HTMLImageElement, box: NonNullable<VirtualEntry["face"]>) {
  const width = image.naturalWidth;
  const height = image.naturalHeight;
  if (!width || !height) return;
  const side = Math.min(width, height, Math.max(box.w * width, box.h * height) * 1.8);
  const clamp = (value: number, max: number) => Math.max(0, Math.min(value, max));
  const left = clamp((box.x + box.w / 2) * width - side / 2, width - side);
  const top = clamp((box.y + box.h / 2) * height - side / 2, height - side);
  image.style.width = `${(width / side) * 100}%`;
  image.style.height = `${(height / side) * 100}%`;
  image.style.left = `${(-left / side) * 100}%`;
  image.style.top = `${(-top / side) * 100}%`;
  image.classList.add("is-cut");
}

function face(entry: VirtualEntry): HTMLElement {
  const slot = el("span", "face", icon("user-round", "lg"));
  const cut = !!(entry.face && entry.preview);
  const url = cut ? entry.preview : entry.thumbnail;
  if (!url) return slot;
  const show = (image: HTMLImageElement, cutIt: boolean) => {
    if (cutIt) cutFace(image, entry.face!);
    slot.replaceChildren(image);
  };
  loadImage(
    url,
    (image) => show(image, cut),
    // La grande no abrió (un enlace caducado): la pequeña, entera.
    () => cut && entry.thumbnail && loadImage(entry.thumbnail, (image) => show(image, false)),
  );
  return slot;
}

const covers = new IntersectionObserver(
  (entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      const slot = entry.target as HTMLElement;
      covers.unobserve(slot);
      loadImage(slot.dataset.url!, (image) => slot.replaceChildren(image));
    }
  },
  { rootMargin: "400px" },
);

function labelsView(screen: Screen, part: Exclude<Part, "camera">): View {
  const root = el("div", "part");
  const { title, one, many, empty } = LABELS[part];
  let seq = 0;
  const open = (entry: VirtualEntry) => openLabel(screen.tab, entry, labelName(entry));
  const view: View = {
    root,
    loaded: false,
    scroll: 0,
    async load(fresh) {
      const mine = ++seq;
      screen.busy(true);
      if (!view.loaded) root.replaceChildren(message("loader-circle", "Cargando…", ""));
      try {
        const listing = await listDir({ id: null, path: "/", virtual: `labels:${part}` }, fresh);
        if (mine !== seq) return;
        view.loaded = true;
        const entries = listing.virtual_folders;
        if (!entries.length) {
          let text = empty[2];
          if (part === "people") text = await facesNote(text);
          if (mine !== seq) return;
          root.replaceChildren(message(empty[0], empty[1], text));
          return;
        }
        const list = el("div", part === "people" ? "faces" : "cards");
        for (const entry of entries) {
          const name = labelName(entry);
          const count = plural(entry.files, "foto", "fotos");
          if (part === "people") {
            list.append(button("face-card", name, () => open(entry), face(entry), el("strong", "card-name", name), el("span", "card-detail", count)));
            continue;
          }
          const cover = el("span", "card-cover", icon(part === "places" ? "map-pin" : "sparkles", "lg"));
          if (entry.thumbnail) {
            cover.dataset.url = entry.thumbnail;
            covers.observe(cover);
          }
          const detail = [part === "moments" ? formatDay(entry.date) : "", count].filter(Boolean).join(" · ");
          list.append(button("card", name, () => open(entry), cover, el("strong", "card-name", name), el("span", "card-detail", detail)));
        }
        root.replaceChildren(list, el("p", "count", plural(entries.length, one, many)));
        say(`${title}: ${entries.length}`);
        if (listing.stale && !fresh) return view.load(true);
      } catch (error) {
        if (mine !== seq || view.loaded) return;
        root.replaceChildren(
          message("circle-alert", `No se pudo abrir ${title}`, String(error), button("primary", "Reintentar", () => void view.load(true))),
        );
      } finally {
        if (mine === seq) screen.busy(false);
      }
    },
  };
  return view;
}

/** Por qué no hay personas: el reconocimiento de caras puede estar apagado. */
async function facesNote(fallback: string): Promise<string> {
  try {
    const faces = await call<{ state: string }>("get_faces");
    if (faces.state === "off") return "El reconocimiento de caras está desactivado en tu cuenta. Se activa desde Cúmulo en el ordenador.";
    if (faces.state === "turning_on") return "O2 está reconociendo las caras de tus fotos: puede tardar unas horas.";
    if (faces.state === "not_offered") return "Tu cuenta no tiene reconocimiento de caras.";
  } catch {
    // Sin saberlo: lo de siempre.
  }
  return fallback;
}

/** Las fotos de un momento, un lugar o una persona, por meses. */
export function openLabel(tab: TabKey, entry: VirtualEntry, name: string) {
  const screen = openScreen(tab, { title: name });
  const holder = el("div", "");
  const status = el("div", "part-status");
  screen.content.append(status, holder);
  let photos: Photos | null = null;
  let seq = 0;
  let loaded = false;
  const context: Context = { tab, reload: () => void load(true) };
  async function load(fresh: boolean): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    if (!loaded) status.replaceChildren(message("loader-circle", "Cargando…", ""));
    try {
      const listing = await listDir({ id: null, path: "/", virtual: entry.key }, fresh);
      if (mine !== seq) return;
      loaded = true;
      const files = sortPhotos(listing.files);
      if (!files.length) {
        holder.hidden = true;
        status.replaceChildren(message("images", "Sin fotos", "Aquí ya no queda ninguna."));
        return;
      }
      status.replaceChildren();
      holder.hidden = false;
      photos ??= photoGrid(holder, screen.body, context);
      photos.set(files, "months", name);
      void loadVideoLengths(() => photos?.grid.redraw());
      if (listing.stale && !fresh) return load(true);
    } catch (error) {
      if (mine !== seq || loaded) return;
      status.replaceChildren(message("circle-alert", "No se pudo abrir", String(error), button("primary", "Reintentar", () => void load(true))));
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }
  screen.setActions(moreButton("Opciones", () => gridMenu(name, { resize: () => photos?.relayout(), reload: () => void load(true) })));
  screen.onRefresh = () => load(true);
  screen.onLeave.push(() => {
    seq++;
  });
  void load(false);
  return screen;
}
