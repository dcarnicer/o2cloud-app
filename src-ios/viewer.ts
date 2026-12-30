// El visor a pantalla completa: fotos (con zoom), vídeos (en streaming desde
// O2) y la primera página de los PDF (enteros, con lo que tiene iOS para
// verlos). Se pasa de uno a otro deslizando, y se cierra arrastrando hacia
// abajo.

import { formatClipTime } from "../src/clip-time.ts";
import { dressBars } from "./android.ts";
import { forgetThumbnail, thumbnailOf, videoLength, videoUrl } from "./backend.ts";
import { KIND_ICONS, fileInfo, fileMenu, share, trash, type Context } from "./browse.ts";
import { button, el, icon, iconButton, loadImage, reducedMotion, say } from "./dom.ts";
import { explain } from "./errors.ts";
import { cantChange, formatDay, formatSize, isPdf, kindOf, pictureId, type FileEntry } from "./files.ts";
import { fetchFile } from "./handoff.ts";
import { ANDROID } from "./phone.ts";
import { applyTheme } from "./settings.ts";
import { toast } from "./sheets.ts";
import { message } from "./shell.ts";

const MAX_ZOOM = 5;

export function openViewer(options: { files: FileEntry[]; index: number; opener: HTMLElement | null; context: Context }) {
  const files = [...options.files];
  let at = Math.max(0, options.index);
  const app = document.querySelector<HTMLElement>("#app")!;

  const title = el("span", "viewer-title");
  const detail = el("span", "viewer-detail");
  const track = el("div", "viewer-track");
  const close = () => {
    document.removeEventListener("keydown", onKey);
    stopVideo();
    viewer.remove();
    applyTheme();
    app.inert = false;
    if (options.opener?.isConnected) options.opener.focus({ preventScroll: true });
  };
  const closer = iconButton("x", "Cerrar", close, "viewer-button");
  const more = iconButton("ellipsis", "Más acciones", () => fileMenu(files[at], options.context, [], removed), "viewer-button");
  const top = el("div", "viewer-bar", closer, el("div", "viewer-text", title, detail), more);
  const tool = (name: Parameters<typeof icon>[0], label: string, run: () => void) =>
    button("viewer-tool", label, run, icon(name, "lg"), el("span", "", label));
  const linkTool = tool("link", "Enlace", () => {
    const blocked = cantChange(files[at]);
    if (blocked) toast(blocked, { error: true });
    else void share(files[at].normal_id ?? 0, false, files[at].name);
  });
  const bottom = el(
    "div",
    "viewer-tools",
    ANDROID && tool("download", "Guardar", () => void fetchFile(files[at], "save")),
    tool("upload", "Compartir", () => void fetchFile(files[at], "share")),
    linkTool,
    tool("info", "Información", () => fileInfo(files[at])),
    tool("trash-2", "Papelera", () => void trash({ file: files[at] }, options.context, removed)),
  );
  // Con VoiceOver no se desliza: dos botones que solo él encuentra.
  const step = (label: string, by: number) => button("visually-hidden", label, () => go(by, true));
  const viewer = el("div", "viewer", track, top, step("Anterior", -1), step("Siguiente", 1), bottom);
  viewer.setAttribute("role", "dialog");
  viewer.setAttribute("aria-modal", "true");
  viewer.setAttribute("aria-label", "Vista previa");

  /** El archivo que se veía ya no está (a la papelera): el siguiente, o fuera. */
  function removed() {
    files.splice(at, 1);
    if (!files.length) return close();
    at = Math.min(at, files.length - 1);
    draw();
  }

  // ---------- Vídeo ----------

  let playing: HTMLVideoElement | null = null;

  function stopVideo() {
    if (!playing) return;
    playing.pause();
    playing.removeAttribute("src");
    playing.load();
    playing = null;
  }

  async function playVideo(node: HTMLElement, file: FileEntry, fresh = false) {
    const id = file.normal_id!;
    const spinner = el("span", "slide-wait", icon("loader-circle", "lg"));
    node.querySelector(".slide-play")?.replaceWith(spinner);
    let url: string | null = null;
    let problem = "O2 no ha dado un enlace para este vídeo.";
    try {
      url = await videoUrl(id, fresh);
    } catch (error) {
      problem = explain(error);
    }
    if (files[at] !== file || !node.isConnected) return;
    if (!url) {
      node.replaceChildren(message("circle-alert", "No se puede reproducir", problem));
      return;
    }
    const video = el("video", "slide-video");
    video.controls = true;
    video.playsInline = true;
    video.autoplay = true;
    video.preload = "metadata";
    const poster = node.querySelector("img");
    if (poster) video.poster = poster.src;
    video.addEventListener("error", () => {
      if (playing !== video) return;
      stopVideo();
      // Un enlace caducado: una vez más, con enlaces nuevos.
      if (!fresh) void playVideo(node, file, true);
      else node.replaceChildren(message("circle-alert", "No se puede reproducir", "Prueba otra vez dentro de un momento."));
    });
    video.src = url;
    playing = video;
    node.replaceChildren(video);
    viewer.classList.add("is-playing");
    void video.play().catch(() => {});
  }

  // ---------- Diapositivas ----------

  const slide = (index: number) => {
    const node = el("div", "slide");
    const file = files[index];
    if (!file) return node;
    const id = pictureId(file);
    if (id == null) {
      node.append(message(KIND_ICONS[kindOf(file.name)], "Sin vista previa", "O2 no enseña este archivo sin descargarlo."));
      return node;
    }
    const kind = kindOf(file.name);
    node.append(el("span", "slide-wait", icon("loader-circle", "lg")));
    void thumbnailOf(id).then((found) => {
      const low = found?.thumbnail;
      const high = found?.preview ?? low;
      if (!high) {
        node.replaceChildren(message(KIND_ICONS[kind], "Sin vista previa", "O2 aún no tiene una de este archivo."));
        return;
      }
      const extras = (): (HTMLElement | null)[] => {
        if (kind === "video") {
          const length = videoLength(id);
          const play = button("slide-play", `Reproducir ${file.name}`, () => void playVideo(node, file), icon("play", "lg"));
          return [play, length ? el("span", "slide-length", formatClipTime(length)) : null];
        }
        if (isPdf(file.name)) {
          return [button("slide-open", "Ver el PDF entero", () => void fetchFile(file, "open"), icon("file-text", "md"), el("span", "", "Ver el PDF entero"))];
        }
        return [];
      };
      const show = (image: HTMLImageElement) => {
        if (node.querySelector("video")) return;
        image.alt = file.name;
        image.className = "slide-image";
        node.replaceChildren(image, ...extras().filter((extra): extra is HTMLElement => !!extra));
      };
      // La pequeña ya está (la de la lista); la grande la sustituye al llegar.
      if (low && low !== high) loadImage(low, (image) => !node.querySelector(".slide-image.is-full") && show(image));
      loadImage(
        high,
        (image) => {
          show(image);
          image.classList.add("is-full");
        },
        () => {
          forgetThumbnail(id);
          if (!node.querySelector(".slide-image")) {
            node.replaceChildren(message("circle-alert", "No se pudo cargar", "Comprueba la conexión."));
          }
        },
      );
    });
    return node;
  };

  let zoom = { scale: 1, x: 0, y: 0 };

  const currentImage = () => track.children[1]?.querySelector<HTMLImageElement>(".slide-image") ?? null;

  function applyZoom(animate = false) {
    const image = currentImage();
    if (!image) return;
    image.style.transition = animate && !reducedMotion() ? "transform 200ms ease-out" : "none";
    image.style.transform = zoom.scale === 1 ? "" : `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.scale})`;
    viewer.classList.toggle("is-zoomed", zoom.scale > 1);
  }

  /** Hasta dónde se puede mover la foto ampliada sin dejar hueco. */
  function clampZoom() {
    const image = currentImage();
    if (!image || zoom.scale <= 1) {
      zoom = { scale: 1, x: 0, y: 0 };
      return;
    }
    const box = viewer.getBoundingClientRect();
    const fit = Math.min(box.width / (image.naturalWidth || 1), box.height / (image.naturalHeight || 1));
    const maxX = Math.max(0, (image.naturalWidth * fit * zoom.scale - box.width) / 2);
    const maxY = Math.max(0, (image.naturalHeight * fit * zoom.scale - box.height) / 2);
    zoom.x = Math.max(-maxX, Math.min(maxX, zoom.x));
    zoom.y = Math.max(-maxY, Math.min(maxY, zoom.y));
  }

  const draw = () => {
    stopVideo();
    viewer.classList.remove("is-playing");
    zoom = { scale: 1, x: 0, y: 0 };
    viewer.classList.remove("is-zoomed");
    const file = files[at];
    title.textContent = file.name;
    detail.textContent = [`${at + 1} de ${files.length}`, formatDay(file.date ?? file.added), formatSize(file.size)].filter(Boolean).join(" · ");
    linkTool.classList.toggle("is-blocked", !!cantChange(file));
    linkTool.setAttribute("aria-disabled", String(!!cantChange(file)));
    track.style.transition = "none";
    track.style.transform = "";
    const slides = [slide(at - 1), slide(at), slide(at + 1)];
    // Las de los lados están solo para pasar a ellas: sus botones no se tocan.
    slides[0].inert = true;
    slides[2].inert = true;
    track.replaceChildren(...slides);
  };

  const go = (step: number, aloud = false) => {
    track.style.transition = "";
    if (!step || !files[at + step]) {
      track.style.transform = "";
      return;
    }
    track.style.transform = `translateX(${-step * 100}%)`;
    at += step;
    window.setTimeout(draw, reducedMotion() ? 0 : 220);
    if (aloud) say(`${files[at].name}, ${at + 1} de ${files.length}`);
  };

  const onKey = (event: KeyboardEvent) => {
    if (document.querySelector("dialog[open]")) return;
    if (event.key === "Escape") close();
    if (event.key === "ArrowLeft") go(-1);
    if (event.key === "ArrowRight") go(1);
  };

  // ---------- Gestos ----------

  type Gesture =
    | { kind: "none" }
    | { kind: "swipe"; x: number; y: number; dx: number; dy: number; at: number }
    | { kind: "pan"; x: number; y: number; fromX: number; fromY: number }
    | { kind: "pinch"; distance: number; scale: number };
  let gesture: Gesture = { kind: "none" };
  let lastTap = { at: 0, x: 0, y: 0 };
  let tapTimer = 0;

  const distanceOf = (touches: TouchList) =>
    Math.hypot(touches[0].clientX - touches[1].clientX, touches[0].clientY - touches[1].clientY);
  /** Lo que no es la foto (las barras, los controles del vídeo) lleva sus propios toques. */
  const onChrome = (target: EventTarget | null) => !!(target as HTMLElement | null)?.closest?.("button, video, .viewer-bar, .viewer-tools");

  viewer.addEventListener(
    "touchstart",
    (event) => {
      if (onChrome(event.target)) {
        gesture = { kind: "none" };
        return;
      }
      if (event.touches.length === 2 && currentImage()) {
        gesture = { kind: "pinch", distance: distanceOf(event.touches), scale: zoom.scale };
      } else if (event.touches.length === 1) {
        const { clientX: x, clientY: y } = event.touches[0];
        gesture = zoom.scale > 1 ? { kind: "pan", x, y, fromX: zoom.x, fromY: zoom.y } : { kind: "swipe", x, y, dx: 0, dy: 0, at: Date.now() };
      }
    },
    { passive: true },
  );
  viewer.addEventListener(
    "touchmove",
    (event) => {
      if (gesture.kind === "none") return;
      event.preventDefault();
      if (gesture.kind === "pinch" && event.touches.length === 2) {
        zoom.scale = Math.max(1, Math.min(MAX_ZOOM, (gesture.scale * distanceOf(event.touches)) / gesture.distance));
        clampZoom();
        applyZoom();
      } else if (gesture.kind === "pan") {
        zoom.x = gesture.fromX + event.touches[0].clientX - gesture.x;
        zoom.y = gesture.fromY + event.touches[0].clientY - gesture.y;
        clampZoom();
        applyZoom();
      } else if (gesture.kind === "swipe") {
        gesture.dx = event.touches[0].clientX - gesture.x;
        gesture.dy = event.touches[0].clientY - gesture.y;
        const down = Math.abs(gesture.dy) > Math.abs(gesture.dx);
        track.style.transition = "none";
        track.style.transform = down ? `translateY(${Math.max(0, gesture.dy)}px)` : `translateX(${gesture.dx}px)`;
        viewer.style.setProperty("--fade", down ? String(Math.max(0.3, 1 - Math.max(0, gesture.dy) / 400)) : "1");
      }
    },
    { passive: false },
  );
  const end = (event: TouchEvent) => {
    const done = gesture;
    gesture = { kind: "none" };
    viewer.style.removeProperty("--fade");
    if (done.kind === "pinch" || done.kind === "pan") {
      if (zoom.scale < 1.05) zoom = { scale: 1, x: 0, y: 0 };
      clampZoom();
      applyZoom(true);
      if (done.kind === "pinch") return;
    }
    const moved = done.kind === "swipe" ? Math.hypot(done.dx, done.dy) : done.kind === "pan" ? Math.hypot(zoom.x - done.fromX, zoom.y - done.fromY) : 99;
    if (done.kind === "swipe" && moved >= 10) {
      if (done.dy > 110 && done.dy > Math.abs(done.dx)) return close();
      if (Math.abs(done.dx) > 50 && Math.abs(done.dx) > Math.abs(done.dy)) return go(done.dx < 0 ? 1 : -1);
      return go(0);
    }
    if (done.kind === "none" || moved >= 10) return;
    go(0);
    // Un toque: enseña u oculta las barras. Dos seguidos: amplía o vuelve.
    const touch = event.changedTouches[0];
    const now = Date.now();
    if (now - lastTap.at < 300 && Math.hypot(touch.clientX - lastTap.x, touch.clientY - lastTap.y) < 40 && currentImage()) {
      window.clearTimeout(tapTimer);
      lastTap.at = 0;
      if (zoom.scale > 1) zoom = { scale: 1, x: 0, y: 0 };
      else {
        const box = viewer.getBoundingClientRect();
        zoom = { scale: 2.5, x: (box.width / 2 - touch.clientX) * 1.5, y: (box.height / 2 - touch.clientY) * 1.5 };
        clampZoom();
      }
      applyZoom(true);
      return;
    }
    lastTap = { at: now, x: touch.clientX, y: touch.clientY };
    tapTimer = window.setTimeout(() => viewer.classList.toggle("is-bare"), 300);
  };
  viewer.addEventListener("touchend", end);
  viewer.addEventListener("touchcancel", () => {
    gesture = { kind: "none" };
    viewer.style.removeProperty("--fade");
    go(0);
  });
  // Con ratón (el simulador, un iPad con ratón): un clic en la foto, las barras.
  viewer.addEventListener("click", (event) => {
    if (event.detail && !("ontouchstart" in window) && !onChrome(event.target)) viewer.classList.toggle("is-bare");
  });

  app.inert = true;
  // Es oscuro en los dos temas: las barras de Android, con él.
  dressBars("dark");
  // Un aviso de lo anterior taparía lo de abajo.
  document.querySelector(".toast")?.remove();
  document.body.append(viewer);
  document.addEventListener("keydown", onKey);
  draw();
  // El foco, en el visor y no en «Cerrar»: abierto con el dedo, WebKit le
  // pintaría el aro de quien llega con teclado.
  viewer.tabIndex = -1;
  viewer.focus({ preventScroll: true });
}
