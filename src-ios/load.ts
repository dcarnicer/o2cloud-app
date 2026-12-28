// Cómo se lee y se pinta una vista: cargando, lo guardado y lo de ahora, lo
// que falla y cómo se reintenta; y las listas largas, por tandas.

import { button, el } from "./dom.ts";
import { sayQuietly } from "./sheets.ts";
import { failure, message, type Screen } from "./shell.ts";

export interface Source {
  /** `fresh`: de O2, y no lo guardado. */
  load(fresh: boolean): Promise<void>;
  loaded(): boolean;
  /** Lo que se esté leyendo ya no vale: lo que se ve ha cambiado aquí. */
  drop(): void;
}

/** Una vista de `screen` que se lee con `read` y se pinta con `draw`. Lo
 * guardado (`stale`) se enseña ya y se pide lo de ahora por detrás; si eso
 * falla, lo que se ve se queda. */
export function source<T>(
  screen: Screen,
  options: {
    /** Dónde se pinta. Por defecto, toda la pantalla. */
    host?: HTMLElement;
    wait?: string;
    /** Qué no se ha podido hacer, si falla: «No se pudo abrir Cámara». */
    problem: string;
    read: (fresh: boolean) => Promise<T>;
    draw: (found: T) => void | Promise<void>;
  },
): Source {
  const host = options.host ?? screen.content;
  let seq = 0;
  let loaded = false;
  async function load(fresh: boolean): Promise<void> {
    const mine = ++seq;
    screen.busy(true);
    if (!loaded) host.replaceChildren(message("loader-circle", options.wait ?? "Cargando…", ""));
    try {
      const found = await options.read(fresh);
      if (mine !== seq) return;
      loaded = true;
      screen.retry = null;
      await options.draw(found);
      if (mine !== seq) return;
      screen.settle();
      if (!fresh && (found as { stale?: boolean }).stale) await load(true);
    } catch (error) {
      if (mine !== seq) return;
      const again = () => void load(true);
      screen.retry = again;
      if (loaded) sayQuietly(error);
      else host.replaceChildren(failure(options.problem, error, again));
    } finally {
      if (mine === seq) screen.busy(false);
    }
  }
  screen.onLeave.push(() => {
    seq++;
  });
  const drop = () => {
    if (!loaded) return;
    seq++;
    screen.busy(false);
  };
  return { load, loaded: () => loaded, drop };
}

/** Pinta `count` elementos en `list` por tandas, según se baja: una carpeta o
 * una discoteca pueden tener decenas de miles. Devuelve lo que va en la
 * pantalla; con ello ya puesto, `reach` llega hasta donde se estaba (o hasta
 * `top`, o hasta tener el elemento `index`) y sigue al bajar. `end` va detrás
 * de todo. */
export function paged(options: {
  screen: Screen;
  list: HTMLElement;
  count: number;
  make: (index: number) => HTMLElement;
  end?: HTMLElement;
  size?: number;
}): { nodes: HTMLElement[]; reach: (top?: number, index?: number) => void } {
  const { screen, list, count, make, end, size = 150 } = options;
  const more = el("div", "more");
  // Con VoiceOver no se desplaza como con el dedo: el botón trae más.
  more.append(button("more-button", "Ver más", () => page()));
  let drawn = 0;
  const observer = new IntersectionObserver((entries) => entries.some((entry) => entry.isIntersecting) && page(), {
    root: screen.body,
    rootMargin: "1200px",
  });
  const page = () => {
    const upTo = Math.min(count, drawn + size);
    const batch = document.createDocumentFragment();
    for (; drawn < upTo; drawn++) batch.append(make(drawn));
    list.append(batch);
    if (drawn < count) return;
    observer.disconnect();
    if (end) more.replaceWith(end);
    else more.remove();
  };
  page();
  return {
    nodes: drawn < count ? [list, more] : [list, ...(end ? [end] : [])],
    reach(top = 0, index = -1) {
      const wanted = Math.max(screen.reach(), top + screen.body.clientHeight);
      while (drawn < count && (drawn <= index || list.offsetTop + list.offsetHeight < wanted)) page();
      if (drawn < count) observer.observe(more);
    },
  };
}

// ---------- No perder el sitio ----------

/** Lo primero que se ve de una lista (`data-key`), y a qué altura. */
export interface Anchor {
  key: string;
  top: number;
}

/** Dónde se está en `screen`, por lo que se ve y no por lo que se ha bajado:
 * si al pintarla de nuevo hay algo más encima, no se mueve. Arriba del todo
 * no hay nada que guardar: ahí se quiere ver lo que llega. */
export function anchorOf(screen: Screen): Anchor | null {
  if (screen.body.scrollTop < 8) return null;
  const edge = screen.body.getBoundingClientRect().top;
  const items = screen.content.querySelectorAll<HTMLElement>("[data-key]");
  let low = 0;
  let high = items.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (items[middle].getBoundingClientRect().bottom > edge + 1) high = middle;
    else low = middle + 1;
  }
  const first = items[low];
  return first ? { key: first.dataset.key!, top: first.getBoundingClientRect().top } : null;
}

/** Deja lo de `anchor` a la altura a la que estaba, si sigue ahí. */
export function backTo(screen: Screen, anchor: Anchor | null) {
  if (!anchor) return;
  const find = () => screen.content.querySelector(`[data-key="${CSS.escape(anchor.key)}"]`);
  // Dos veces: lo que no se veía mide lo que se supone hasta que se enseña.
  for (let turn = 0; turn < 2; turn++) {
    const now = find()?.getBoundingClientRect().top;
    if (now != null && Math.abs(now - anchor.top) > 0.5) screen.body.scrollTop += now - anchor.top;
  }
}
