// Fotos: Cámara como cuadrícula por meses (la misma que el escritorio, que
// solo tiene en la página lo que se ve: vale para decenas de miles), y los
// Momentos, Lugares y Personas de O2.

import { formatClipTime } from "../src/clip-time.ts";
import { plural } from "../src/counts.ts";
import { PhotoGrid, type GridLayout } from "../src/photo-grid.ts";
import { call, listDir, loadVideoLengths, videoLength, wantThumbnail } from "./backend.ts";
import { KIND_ICONS, fileMenu, type Context } from "./browse.ts";
import { button, el, icon, iconButton, loadImage, onLongPress, remembered, say, whenNear } from "./dom.ts";
import {
  formatDay,
  kindOf,
  photoGroups,
  photosText,
  previewId,
  printOf,
  sortPhotos,
  type FileEntry,
  type Grouping,
  type VirtualEntry,
} from "./files.ts";
import { uploadPhotos } from "./pick.ts";
import { applyChange, personName, personSpeech, type PeopleChange } from "./people.ts";
import { face, onPeople, personActions, personMenu } from "./people-sheets.ts";
import { actionSheet, type Action } from "./sheets.ts";
import { paged, source, type Source } from "./load.ts";
import { closeScreen, message, moreButton, openScreen, refresh, segmented, type Screen, type TabKey } from "./shell.ts";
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
  /** Lo mismo, dejando a la vista las que se veían: ha llegado alguna más. */
  update(files: FileEntry[], grouping: Grouping, label: string): void;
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
    update(files, grouping, label) {
      const top = scroller.getBoundingClientRect().top;
      const place = (index: number) => photos.grid.cellOf(index)?.getBoundingClientRect().top;
      // Arriba del todo se quiere ver lo que llega.
      const seen = scroller.scrollTop < 8 ? undefined : photos.grid.inView().sort((a, b) => a - b).find((index) => place(index)! > top);
      const before = seen == null ? undefined : { id: photos.files[seen].normal_id, top: place(seen)! };
      photos.set(files, grouping, label);
      const index = before ? files.findIndex((file) => file.normal_id === before.id) : -1;
      if (index < 0) return;
      photos.grid.reveal(index);
      scroller.scrollTop += (place(index) ?? before!.top) - before!.top;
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
function gridMenu(
  title: string,
  options: { first?: Action[]; grouping?: (next: Grouping) => void; resize: () => void; reload: () => void },
) {
  actionSheet({
    title,
    actions: [
      ...(options.first ?? []),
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

interface View extends Source {
  root: HTMLElement;
  scroll: number;
  menu?: () => void;
  /** Personas: algo ha cambiado. */
  change?: (changed: PeopleChange) => void;
}

export function startPhotos(tab: TabKey) {
  const screen = openScreen(tab, { title: "Fotos" });
  const context: Context = { tab, reload: () => void views[shown].load(true) };
  let shown: Part = partChoice.get();
  /** Se ha subido alguna mientras se veía otra parte. */
  let cameraStale = false;
  /** Han cambiado las personas mientras se veía otra parte. */
  let peopleStale = false;

  const people = labelsView(screen, "people");
  const views: Record<Part, View> = {
    camera: cameraView(screen, context),
    moments: labelsView(screen, "moments"),
    places: labelsView(screen, "places"),
    people,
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
    screen.setActions(iconButton("plus", "Subir fotos", uploadPhotos), ...(view.menu ? [moreButton("Opciones", view.menu)] : []));
    // Lo que falló era de la otra parte.
    screen.retry = null;
    if (!view.loaded()) screen.whenSeen(() => void view.load(false));
    else if ((part === "camera" && cameraStale) || (part === "people" && peopleStale)) void view.load(true);
    if (part === "camera") cameraStale = false;
    if (part === "people") peopleStale = false;
  };
  screen.onLeave.push(
    onPeople((changed) => {
      if (shown === "people") people.change!(changed);
      else peopleStale = true;
    }),
  );
  screen.shows = ({ paths, kinds }) => {
    if (!paths.has("/") || !(kinds.has("photo") || kinds.has("video"))) return false;
    if (shown === "camera") return true;
    cameraStale = true;
    return false;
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
  let print = "";
  const view = source(screen, {
    host: status,
    wait: "Cargando tus fotos…",
    problem: "No se pudo abrir Cámara",
    read: (fresh) => listDir({ id: null, path: "/", virtual: "camera" }, fresh),
    draw(listing) {
      const files = sortPhotos(listing.files);
      holder.hidden = !files.length;
      if (!files.length) {
        status.replaceChildren(
          message("camera", "Sin fotos todavía", "Aquí salen las que subas y las que el móvil sincronice con O2 Cloud.", button("primary", "Subir fotos", uploadPhotos)),
        );
        return;
      }
      status.replaceChildren();
      const now = printOf(files);
      // Las mismas: solo faltaba alguna miniatura.
      if (now === print) return photos?.grid.redraw();
      print = now;
      photos ??= photoGrid(holder, screen.body, context);
      photos.update(files, groupingChoice.get(), "Cámara");
      say(`Cámara: ${photosText(files.length, files.filter((file) => kindOf(file.name) === "video").length)}`);
      void loadVideoLengths(() => photos?.grid.redraw());
    },
  });
  return {
    ...view,
    root,
    scroll: 0,
    menu: () =>
      gridMenu("Cámara", {
        grouping: (next) => {
          if (!photos) return;
          screen.body.scrollTop = 0;
          photos.set(photos.files, next, "Cámara");
        },
        resize: () => photos?.relayout(),
        reload: () => refresh(screen),
      }),
  };
}

// ---------- Momentos, Lugares y Personas ----------

const LABELS: Record<Exclude<Part, "camera">, { title: string; one: string; many: string; empty: [Parameters<typeof icon>[0], string, string] }> = {
  moments: { title: "Momentos", one: "momento", many: "momentos", empty: ["sparkles", "Sin momentos todavía", "O2 los hace solo con tus fotos, por fechas y sitios."] },
  places: { title: "Lugares", one: "lugar", many: "lugares", empty: ["map-pin", "Sin lugares todavía", "O2 agrupa aquí las fotos que guardan dónde se hicieron."] },
  people: { title: "Personas", one: "persona", many: "personas", empty: ["users-round", "Sin personas todavía", "O2 agrupa aquí las fotos por las caras que reconoce."] },
};

const labelName = (entry: VirtualEntry) => (entry.kind === "label-people" ? personName(entry) : entry.name);

function labelsView(screen: Screen, part: Exclude<Part, "camera">): View {
  const root = el("div", "part");
  const { title, one, many, empty } = LABELS[part];
  const open = (entry: VirtualEntry) => openLabel(screen.tab, entry, labelName(entry));

  function card(entry: VirtualEntry): HTMLElement {
    const name = labelName(entry);
    const count = plural(entry.files, "foto", "fotos");
    if (part === "people") {
      // Los espacios no se ven (es una rejilla): separan el texto para quien lo compara con el rótulo.
      const node = button("face-card", name, () => open(entry), face(entry), " ", el("strong", "card-name", name), " ", el("span", "card-detail", count));
      node.setAttribute("aria-label", personSpeech(entry));
      node.dataset.key = entry.key;
      onLongPress(node, () => personMenu(entry));
      return node;
    }
    const mark = () => icon(part === "places" ? "map-pin" : "sparkles", "lg");
    const cover = el("span", "card-cover", mark());
    const { thumbnail } = entry;
    if (thumbnail) {
      whenNear(cover, () => {
        loadImage(thumbnail, (image) => cover.replaceChildren(image));
        return () => cover.replaceChildren(mark());
      });
    }
    const detail = [part === "moments" ? formatDay(entry.date) : "", count].filter(Boolean).join(" · ");
    return button("card", name, () => open(entry), cover, el("strong", "card-name", name), el("span", "card-detail", detail));
  }

  let shown: VirtualEntry[] = [];
  let why = empty[2];
  function draw(entries: VirtualEntry[]) {
    shown = entries;
    if (!entries.length) {
      root.replaceChildren(message(empty[0], empty[1], why));
      return;
    }
    // Quien tenía el foco (VoiceOver) lo sigue teniendo al pintarse de nuevo.
    const focused = root.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.key : undefined;
    const pages = paged({
      screen,
      list: el("div", part === "people" ? "faces" : "cards"),
      count: entries.length,
      size: 60,
      make: (index) => card(entries[index]),
      end: el("p", "count", plural(entries.length, one, many)),
    });
    const at = screen.body.scrollTop;
    root.replaceChildren(...pages.nodes);
    pages.reach(at);
    screen.body.scrollTop = at;
    if (focused) root.querySelector<HTMLElement>(`[data-key="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
    say(`${title}: ${entries.length}`);
  }

  const view = source(screen, {
    host: root,
    problem: `No se pudo abrir ${title}`,
    read: async (fresh) => {
      const listing = await listDir({ id: null, path: "/", virtual: `labels:${part}` }, fresh);
      const why = part === "people" && !listing.virtual_folders.length ? await facesNote(empty[2]) : empty[2];
      return { ...listing, why };
    },
    draw(found) {
      why = found.why;
      draw(found.virtual_folders);
    },
  });
  const change = (changed: PeopleChange) => {
    // Aún sin leer: que lea lo de ahora.
    if (!view.loaded()) return void view.load(true);
    view.drop();
    draw(applyChange(shown, changed));
  };
  return { ...view, root, scroll: 0, change };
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
  const person = entry.kind === "label-people";
  const screen = openScreen(tab, { title: name, route: { screen: "label", entry, name } });
  const holder = el("div", "");
  const status = el("div", "part-status");
  screen.content.append(status, holder);
  let photos: Photos | null = null;
  const context: Context = { tab, reload: () => void view.load(true) };
  const view: Source = source(screen, {
    host: status,
    problem: "No se pudo abrir",
    read: (fresh) => listDir({ id: null, path: "/", virtual: entry.key }, fresh),
    draw(listing) {
      const files = sortPhotos(listing.files);
      holder.hidden = !files.length;
      if (!files.length) {
        status.replaceChildren(message("images", "Sin fotos", "Aquí ya no queda ninguna."));
        return;
      }
      status.replaceChildren();
      photos ??= photoGrid(holder, screen.body, context);
      photos.set(files, "months", name);
      void loadVideoLengths(() => photos?.grid.redraw());
    },
  });
  screen.setActions(
    moreButton("Opciones", () =>
      gridMenu(name, { first: person ? personActions(entry) : [], resize: () => photos?.relayout(), reload: () => refresh(screen) }),
    ),
  );
  if (person) {
    screen.onLeave.push(
      onPeople((changed) => {
        const [now] = applyChange([entry], changed).filter((one) => one.key === entry.key);
        // La han juntado con otra: su pantalla ya no es de nadie.
        if (!now) return closeScreen(screen);
        const more = now.files !== entry.files;
        entry = now;
        name = personName(now);
        screen.setTitle(name);
        screen.route = { screen: "label", entry, name };
        if (photos) photos.set(photos.files, "months", name);
        // Le han llegado fotos de la otra.
        if (more && view.loaded()) void view.load(true);
      }),
    );
  }
  screen.onRefresh = () => view.load(true);
  screen.whenSeen(() => void view.load(false));
  return screen;
}
