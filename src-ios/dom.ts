// Lo mínimo para hacer la página a mano: elementos, botones y lo que se le
// dice al lector de pantalla.

import { icon, type IconName } from "../src/icons.ts";

export { icon, type IconName };

export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  ...children: (Node | string | null | undefined | false)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  node.append(...children.filter((child): child is Node | string => child != null && child !== false));
  return node;
}

/** Un botón. Con solo un icono dentro, `label` es su nombre; con texto, el texto. */
export function button(
  className: string,
  label: string,
  onClick: (event: MouseEvent) => void,
  ...children: (Node | string)[]
): HTMLButtonElement {
  const node = el("button", className, ...children);
  node.type = "button";
  if (!children.length) node.textContent = label;
  else if (!children.some((child) => typeof child === "string" || child instanceof HTMLElement)) {
    node.setAttribute("aria-label", label);
  }
  node.addEventListener("click", onClick);
  return node;
}

/** Un botón redondo de barra, con un icono. */
export function iconButton(name: IconName, label: string, onClick: (event: MouseEvent) => void, className = "bar-button") {
  return button(className, label, onClick, icon(name, "lg"));
}

const statusLine = () => document.querySelector<HTMLElement>("#status");

/** Lo dice el lector de pantalla, sin enseñarlo. */
export function say(text: string) {
  const line = statusLine();
  if (line) line.textContent = text;
}

// ---------- Con qué se maneja ----------

// El aro del foco es para quien llega con teclado: con el dedo (y con
// VoiceOver, que lleva el suyo) WebKit lo pintaría en lo que la app enfoca.
document.addEventListener("keydown", () => (document.documentElement.dataset.input = "keys"), true);
document.addEventListener("pointerdown", () => delete document.documentElement.dataset.input, true);

let pressed: HTMLElement | null = null;
document.addEventListener(
  "click",
  (event) => {
    pressed = (event.target as Element | null)?.closest?.("button") ?? null;
  },
  true,
);

/** El último botón pulsado, si sigue ahí: a donde vuelve el foco (y con él,
 * VoiceOver) al cerrar lo que abrió. WebKit no enfoca un botón al tocarlo. */
export const lastPressed = () => (pressed?.isConnected ? pressed : null);

export const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Una imagen que se enseña cuando ha cargado: `onLoad` la recibe. Los enlaces
 * de O2 van firmados: sin `Referer`, como en el escritorio. */
export function loadImage(url: string, onLoad: (image: HTMLImageElement) => void, onError?: () => void): HTMLImageElement {
  const image = new Image();
  image.alt = "";
  image.decoding = "async";
  image.draggable = false;
  image.referrerPolicy = "no-referrer";
  image.addEventListener("load", () => onLoad(image), { once: true });
  if (onError) image.addEventListener("error", onError, { once: true });
  image.src = url;
  return image;
}

// ---------- Imágenes de listas largas ----------

/** Cuántas de las que ya no se ven se quedan: al volver un poco atrás siguen
 * ahí, y diez mil fotos no se quedan todas en memoria. */
const KEPT_AWAY = 400;

interface Slot {
  /** Carga lo del hueco; devuelve cómo soltarlo. */
  show: () => () => void;
  release: (() => void) | null;
}

const slots = new WeakMap<Element, Slot>();
/** Las cargadas que se han alejado, la que se fue antes la primera. */
const away = new Set<Element>();

const near = new IntersectionObserver(
  (entries) => {
    for (const { target, isIntersecting } of entries) {
      const slot = slots.get(target);
      if (!slot) continue;
      if (isIntersecting) {
        away.delete(target);
        slot.release ??= slot.show();
      } else if (!target.isConnected) {
        // Su lista ya no está.
        near.unobserve(target);
        away.delete(target);
        slot.release?.();
        slot.release = null;
      } else if (slot.release) away.add(target);
    }
    for (const target of away) {
      if (away.size <= KEPT_AWAY) break;
      away.delete(target);
      const slot = slots.get(target)!;
      slot.release?.();
      slot.release = null;
    }
  },
  // Un poco antes de verse (`scrollMargin`: dentro de lo que se desplaza;
  // donde no lo hay, al entrar en la pantalla).
  { rootMargin: "600px", scrollMargin: "600px" } as IntersectionObserverInit,
);

/** Llama a `show` cuando `node` se acerca a la vista, y a lo que devuelve
 * cuando se ha alejado y hace falta sitio. */
export function whenNear(node: HTMLElement, show: Slot["show"]) {
  slots.set(node, { show, release: null });
  near.observe(node);
}

/** Mantener pulsado, como el menú contextual de iOS: `run` tras 450 ms sin
 * moverse; el toque que lo abre no cuenta después como pulsación. */
export function onLongPress(node: HTMLElement, run: () => void) {
  let timer = 0;
  let fired = false;
  let at = { x: 0, y: 0 };
  const cancel = () => {
    window.clearTimeout(timer);
    timer = 0;
  };
  node.addEventListener(
    "touchstart",
    (event) => {
      if (event.touches.length !== 1) return cancel();
      fired = false;
      at = { x: event.touches[0].clientX, y: event.touches[0].clientY };
      timer = window.setTimeout(() => {
        fired = true;
        pressed = node;
        run();
      }, 450);
    },
    { passive: true },
  );
  node.addEventListener(
    "touchmove",
    (event) => {
      const touch = event.touches[0];
      if (Math.abs(touch.clientX - at.x) > 10 || Math.abs(touch.clientY - at.y) > 10) cancel();
    },
    { passive: true },
  );
  node.addEventListener("touchend", (event) => {
    cancel();
    if (fired) event.preventDefault();
  });
  node.addEventListener("touchcancel", cancel);
  // Con ratón o teclado (el simulador, un teclado en el iPad): el menú de
  // contexto. Android lo manda también con el dedo, a la vez que `timer`.
  node.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    if (fired) return;
    if (timer) {
      cancel();
      fired = true;
      pressed = node;
    }
    run();
  });
}

/** Lo elegido que se recuerda entre una vez y otra (localStorage). */
export function remembered<T extends string>(key: string, allowed: readonly T[], fallback: T) {
  const read = (): T => {
    try {
      const value = localStorage.getItem(key) as T | null;
      return value != null && allowed.includes(value) ? value : fallback;
    } catch {
      return fallback;
    }
  };
  let current = read();
  return {
    get: () => current,
    set(value: T) {
      current = value;
      try {
        localStorage.setItem(key, value);
      } catch {
        // Sin sitio o sin permiso: vale mientras la app siga abierta.
      }
    },
  };
}
