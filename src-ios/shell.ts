// El armazón: la barra de pestañas de abajo y, en cada pestaña, su pila de
// pantallas (se entra hacia la derecha y se vuelve con el botón de arriba o
// arrastrando desde el borde izquierdo, como en cualquier app del iPhone).

import { button, el, icon, iconButton, reducedMotion, type IconName } from "./dom.ts";

export type TabKey = "home" | "files" | "photos" | "music";

export interface Screen {
  tab: TabKey;
  title: string;
  root: HTMLElement;
  /** Lo que se desplaza. */
  body: HTMLElement;
  /** Dentro de `body`, debajo del título grande: lo que cada vista pone. */
  content: HTMLElement;
  setTitle(title: string): void;
  /** Los botones de la derecha de la barra. */
  setActions(...nodes: HTMLElement[]): void;
  /** Lo que va fijo bajo la barra y no se desplaza: las partes de Fotos o de Música. */
  setSubbar(node: HTMLElement | null): void;
  /** Cargando: la línea bajo la barra. */
  busy(on: boolean): void;
  /** Tirar hacia abajo desde arriba del todo. */
  onRefresh: (() => Promise<unknown>) | null;
  /** Vuelve a estar a la vista: al volver de otra pantalla o de otra pestaña. */
  onShow: (() => void) | null;
  /** Se va de la pila: lo que haya que soltar. */
  onLeave: (() => void)[];
}

interface Tab {
  key: TabKey;
  label: string;
  icon: IconName;
  /** Su primera pantalla, la primera vez que se enseña. */
  start: () => void;
  pane: HTMLElement;
  button: HTMLButtonElement;
  stack: Screen[];
}

const tabs = new Map<TabKey, Tab>();
let current: TabKey | null = null;
let shell: HTMLElement | null = null;
let dock: HTMLElement | null = null;

export const currentTab = () => current;

/** La pantalla de arriba de una pestaña (la que se ve, si es la actual). */
export function topScreen(tab: TabKey | null = current): Screen | null {
  return (tab && tabs.get(tab)?.stack.at(-1)) || null;
}

/** Monta el armazón en `app`. `dockContent`: lo que va fijo sobre la barra
 * de pestañas (el reproductor). */
export function buildShell(app: HTMLElement, list: { key: TabKey; label: string; icon: IconName; start: () => void }[]) {
  tabs.clear();
  current = null;
  const panes = el("div", "panes");
  const bar = el("nav", "tabbar");
  bar.setAttribute("role", "tablist");
  bar.setAttribute("aria-label", "Secciones");
  for (const item of list) {
    const pane = el("div", "pane");
    pane.id = `pane-${item.key}`;
    pane.setAttribute("role", "tabpanel");
    pane.setAttribute("aria-label", item.label);
    pane.hidden = true;
    const tabButton = button("tab", item.label, () => showTab(item.key), icon(item.icon, "lg"), el("span", "tab-label", item.label));
    tabButton.setAttribute("role", "tab");
    tabButton.setAttribute("aria-controls", pane.id);
    tabButton.setAttribute("aria-selected", "false");
    tabs.set(item.key, { ...item, pane, button: tabButton, stack: [] });
    panes.append(pane);
    bar.append(tabButton);
  }
  dock = el("div", "dock");
  shell = el("div", "shell", panes, dock, bar);
  app.replaceChildren(shell);
}

/** Lo que va fijo sobre la barra de pestañas; `null` lo quita. El contenido
 * de las pantallas deja su sitio (`--dock`). */
export function setDock(node: HTMLElement | null) {
  if (!dock || !shell) return;
  dock.replaceChildren(...(node ? [node] : []));
  shell.classList.toggle("has-dock", !!node);
}

/** Enseña una pestaña. Pulsar la que ya está vuelve a su primera pantalla y,
 * estando en ella, arriba del todo. */
export function showTab(key: TabKey) {
  const tab = tabs.get(key);
  if (!tab) return;
  if (current === key) {
    if (tab.stack.length > 1) {
      while (tab.stack.length > 1) popScreen(key, false);
    } else {
      tab.stack[0]?.body.scrollTo({ top: 0, behavior: reducedMotion() ? "auto" : "smooth" });
    }
    return;
  }
  for (const other of tabs.values()) {
    other.pane.hidden = other.key !== key;
    other.button.setAttribute("aria-selected", String(other.key === key));
  }
  current = key;
  if (!tab.stack.length) tab.start();
  else tab.stack.at(-1)!.onShow?.();
}

/** Una pantalla nueva encima de la pila de `tab`. `large`: con el título
 * grande que se recoge al desplazar (las primeras de cada pestaña). */
export function openScreen(tab: TabKey, options: { title: string; large?: boolean }): Screen {
  const owner = tabs.get(tab)!;
  const below = owner.stack.at(-1);
  const body = el("div", "body");
  const content = el("div", "content");
  const title = el(options.large ? "div" : "h1", "bar-title", options.title);
  const lead = el("div", "bar-lead");
  const trail = el("div", "bar-trail");
  const bar = el("header", "bar", lead, title, trail);
  const pull = el("div", "pull", icon("rotate-cw", "md"));
  pull.setAttribute("aria-hidden", "true");
  const root = el("section", options.large ? "screen screen--large" : "screen", bar, pull, body);
  let largeTitle: HTMLElement | null = null;
  if (options.large) {
    title.setAttribute("aria-hidden", "true");
    largeTitle = el("h1", "large-title", options.title);
    body.append(largeTitle);
  }
  body.append(content);

  const screen: Screen = {
    tab,
    title: options.title,
    root,
    body,
    content,
    setTitle(text) {
      screen.title = text;
      title.textContent = text;
      if (largeTitle) largeTitle.textContent = text;
    },
    setActions(...nodes) {
      trail.replaceChildren(...nodes);
    },
    setSubbar(node) {
      root.querySelector(":scope > .subbar")?.remove();
      if (node) bar.after(el("div", "subbar", node));
    },
    busy(on) {
      if (on) root.setAttribute("aria-busy", "true");
      else root.removeAttribute("aria-busy");
    },
    onRefresh: null,
    onShow: null,
    onLeave: [],
  };

  if (below) {
    const short = below.title.length <= 12 ? below.title : "Atrás";
    const back = button("bar-back", `Volver a ${below.title}`, () => popScreen(tab), icon("chevron-left", "lg"), short);
    back.setAttribute("aria-label", `Volver a ${below.title}`);
    lead.append(back);
    below.root.inert = true;
    owner.stack.at(-2)?.root.classList.add("is-buried");
    root.classList.add("arrives");
    backSwipe(screen);
  }

  // El título pequeño de la barra aparece cuando el grande ya no se ve, y la
  // línea de la barra, cuando hay algo debajo de ella.
  body.addEventListener(
    "scroll",
    () => {
      root.classList.toggle("is-scrolled", body.scrollTop > (largeTitle ? largeTitle.offsetHeight - 8 : 2));
      pull.style.opacity = String(Math.max(0, Math.min(1, -body.scrollTop / 64)));
      pull.style.transform = `rotate(${-body.scrollTop * 3}deg)`;
    },
    { passive: true },
  );
  // Tirar y soltar: en el iPhone la lista cede por arriba (scrollTop negativo).
  body.addEventListener(
    "touchend",
    () => {
      if (body.scrollTop < -64 && screen.onRefresh && !root.hasAttribute("aria-busy")) void screen.onRefresh();
    },
    { passive: true },
  );

  owner.stack.push(screen);
  owner.pane.append(root);
  return screen;
}

/** Quita la pantalla de arriba de `tab` (la primera se queda). */
export function popScreen(tab: TabKey | null = current, animate = true) {
  const owner = tab && tabs.get(tab);
  if (!owner || owner.stack.length < 2) return;
  const screen = owner.stack.pop()!;
  const below = owner.stack.at(-1)!;
  below.root.inert = false;
  below.root.classList.remove("is-buried");
  owner.stack.at(-2)?.root.classList.remove("is-buried");
  for (const leave of screen.onLeave) leave();
  screen.root.style.transform = "";
  screen.root.classList.remove("arrives");
  const gone = () => screen.root.remove();
  if (!animate || reducedMotion()) gone();
  else {
    screen.root.classList.add("leaves");
    screen.root.addEventListener("animationend", gone, { once: true });
    window.setTimeout(gone, 400);
  }
  below.onShow?.();
}

/** Quita `screen` si sigue en su pila y encima no hay otra (lo que enseñaba ya no existe). */
export function closeScreen(screen: Screen) {
  if (tabs.get(screen.tab)?.stack.at(-1) === screen) popScreen(screen.tab);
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
    if (moved > window.innerWidth / 3) popScreen(screen.tab);
    else screen.root.style.transform = "";
  };
  screen.root.addEventListener("touchend", end);
  screen.root.addEventListener("touchcancel", end);
}

/** Un mensaje a media pantalla: vacío, cargando, un error con su botón. */
export function message(name: IconName, title: string, text: string, action?: HTMLElement): HTMLElement {
  const node = el("div", "message", icon(name, "lg"), el("h2", "", title), text ? el("p", "", text) : null);
  if (name === "loader-circle") node.classList.add("is-loading");
  if (action) node.append(action);
  return node;
}

/** El botón «⋯» de la barra. */
export function moreButton(label: string, open: () => void): HTMLButtonElement {
  return iconButton("ellipsis", label, open);
}

/** Todas las pantallas fuera: al cerrar sesión. */
export function clearShell() {
  for (const tab of tabs.values()) {
    for (const screen of tab.stack.splice(0)) for (const leave of screen.onLeave) leave();
  }
  tabs.clear();
  current = null;
  shell = null;
  dock = null;
}

/** Un control por partes («Cámara · Momentos · …»): una elegida cada vez. */
export function segmented<T extends string>(
  label: string,
  items: readonly { key: T; label: string }[],
  current: T,
  onChange: (key: T) => void,
): HTMLElement {
  const group = el("div", "segmented");
  group.setAttribute("role", "tablist");
  group.setAttribute("aria-label", label);
  for (const item of items) {
    const part = button("segment", item.label, () => {
      if (part.getAttribute("aria-selected") === "true") return;
      for (const other of group.children) other.setAttribute("aria-selected", String(other === part));
      onChange(item.key);
    });
    part.setAttribute("role", "tab");
    part.setAttribute("aria-selected", String(item.key === current));
    group.append(part);
  }
  return group;
}
