// El armazón: la barra de pestañas de abajo y, en cada pestaña, su pila de
// pantallas (se entra hacia la derecha y se vuelve con el botón de arriba o
// arrastrando desde el borde izquierdo, como en cualquier app del iPhone).

import { allowLogin } from "./backend.ts";
import { button, el, icon, iconButton, lastPressed, reducedMotion, type IconName } from "./dom.ts";
import { explain, needsLogin } from "./errors.ts";
import type { FileKind } from "./files.ts";
import { ANDROID } from "./phone.ts";
import { keepable, type Route, type TabKey, type Visited, type Where } from "./where.ts";

export type { TabKey };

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
  /** No se ha podido cargar: cómo volver a intentarlo. Se hace solo al volver
   * a la pantalla y al recuperar la conexión. */
  retry: (() => void) | null;
  /** Lo primero que carga: ya, o cuando se vea (las de debajo, al reabrir la app). */
  whenSeen(load: () => void): void;
  /** Hasta dónde tiene que llegar lo pintado: lo que se ve, o lo que se veía
   * al cerrarse la app. */
  reach(): number;
  /** Ya está pintado: se vuelve a donde se estaba. */
  settle(): void;
  /** Cómo volver a abrirla (where.ts). */
  route: Route | null;
  /** Si lo recién subido sale en ella. Entonces se pone al día sola: ya, si
   * es la que se ve, o al volver a ella. */
  shows: ((news: Uploaded) => boolean) | null;
  /** Vuelve a estar a la vista: al volver de otra pantalla o de otra pestaña. */
  onShow: (() => void) | null;
  /** Se va de la pila: lo que haya que soltar. */
  onLeave: (() => void)[];
}

/** Lo que se acaba de subir: a qué carpetas (sus rutas) y qué es. */
export interface Uploaded {
  paths: ReadonlySet<string>;
  kinds: ReadonlySet<FileKind>;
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

/** Lo que el armazón lleva de una pantalla y no es cosa de las vistas. */
interface Inner {
  /** Su carga, a la espera de que se vea. */
  waiting: (() => void) | null;
  /** Dónde estaba el desplazamiento al cerrarse la app. */
  goal: number | null;
  /** Por dónde va: con su pestaña oculta, `scrollTop` dice 0. */
  scroll: number;
  /** Cuándo se desplazó por última vez. */
  movedAt: number;
  /** Ha cambiado sin estar a la vista: al volver, se lee otra vez. */
  stale: boolean;
  heading: HTMLElement;
  /** Lo que se pulsó para abrirla. */
  opener: HTMLElement | null;
}

const inner = new WeakMap<Screen, Inner>();

const tabs = new Map<TabKey, Tab>();
let current: TabKey | null = null;
let shell: HTMLElement | null = null;
let uploadsSlot: HTMLElement | null = null;
let playerSlot: HTMLElement | null = null;
let noticeSlot: HTMLElement | null = null;
/** Las pantallas de antes de cerrarse la app, de las pestañas aún sin abrir. */
let earlier: Where["stacks"] = {};
let reopen: (tab: TabKey, route: Route) => void = () => {};
let restoring = false;

export const currentTab = () => current;

/** La pantalla de arriba de una pestaña (la que se ve, si es la actual). */
export function topScreen(tab: TabKey | null = current): Screen | null {
  return (tab && tabs.get(tab)?.stack.at(-1)) || null;
}

/** La pantalla de arriba, a la vista: carga lo que esperaba a verse, vuelve a
 * intentar lo que falló, o se pone al día. */
function seen(screen: Screen | undefined) {
  if (!screen) return;
  const { waiting } = inner.get(screen)!;
  if (waiting) {
    inner.get(screen)!.waiting = null;
    waiting();
  } else if (screen.retry) screen.retry();
  else if (inner.get(screen)!.stale) {
    inner.get(screen)!.stale = false;
    update(screen);
  } else screen.onShow?.();
}

/** Vuelve a leer una pantalla porque se ha pedido: tirando, con «Recargar» o
 * con «Reintentar». */
export function refresh(screen: Screen | null = topScreen()) {
  allowLogin();
  reload(screen);
}

/** Lo mismo, pero solo: al volver a la app o al recuperar la conexión. Lo que
 * ya se está leyendo sigue por su cuenta. */
export function update(screen: Screen | null = topScreen()) {
  if (screen?.root.hasAttribute("aria-busy")) return;
  reload(screen);
}

function reload(screen: Screen | null) {
  if (screen?.retry) screen.retry();
  else void screen?.onRefresh?.();
}

/** Ha acabado de subir algo: las pantallas donde sale se ponen al día. Con
 * `later`, ninguna se mueve ahora, y cada una lo hace cuando se vuelva a ella. */
export function noteUploaded(news: Uploaded, later = false) {
  for (const tab of tabs.values()) {
    for (const screen of tab.stack) {
      if (!screen.shows?.(news)) continue;
      if (later || screen !== topScreen()) inner.get(screen)!.stale = true;
      else catchUp(screen);
    }
  }
}

/** Pone al día la que se ve, cuando nadie la está moviendo ni leyendo. */
function catchUp(screen: Screen) {
  const own = inner.get(screen)!;
  if (screen !== topScreen() || document.hidden) own.stale = true;
  else if (Date.now() - own.movedAt < 1200 || screen.root.hasAttribute("aria-busy")) window.setTimeout(() => catchUp(screen), 1200);
  else {
    own.stale = false;
    update(screen);
  }
}

/** Monta el armazón en `app`. `before`: las pantallas que había al cerrarse
 * la app, que `open` vuelve a abrir (las de cada pestaña, al enseñarla). */
export function buildShell(
  app: HTMLElement,
  list: { key: TabKey; label: string; icon: IconName; start: () => void }[],
  before: Where["stacks"],
  open: (tab: TabKey, route: Route) => void,
) {
  tabs.clear();
  current = null;
  earlier = before;
  reopen = open;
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
  uploadsSlot = el("div", "");
  playerSlot = el("div", "");
  noticeSlot = el("div", "");
  // Lo que pasa con la conexión lo dice también VoiceOver, sin mover el foco.
  noticeSlot.setAttribute("role", "status");
  shell = el("div", "shell", panes, el("div", "dock", uploadsSlot, playerSlot, noticeSlot), bar);
  app.replaceChildren(shell);
}

/** El reproductor, fijo sobre la barra de pestañas; `null` lo quita. El
 * contenido de las pantallas deja su sitio (`--dock`). */
export function setDock(node: HTMLElement | null) {
  playerSlot?.replaceChildren(...(node ? [node] : []));
  shell?.classList.toggle("has-player", !!node);
}

/** Cómo van las subidas, encima del reproductor; `null` lo quita. */
export function setUploadsBar(node: HTMLElement | null) {
  uploadsSlot?.replaceChildren(...(node ? [node] : []));
  shell?.classList.toggle("has-uploads", !!node);
}

/** Un aviso que se queda mientras dura lo que dice (sin conexión, la sesión
 * caducada), con lo que se puede hacer; `null` lo quita. */
export function setNotice(notice: { text: string; action: string; run: () => void } | null) {
  noticeSlot?.replaceChildren(
    ...(notice ? [el("div", "notice", el("span", "notice-text", notice.text), button("notice-action", notice.action, notice.run))] : []),
  );
  shell?.classList.toggle("has-notice", !!notice);
}

/** Dónde se está, para volver ahí si iOS cierra la app. */
export function whereNow(): Omit<Where, "at"> | null {
  if (!current) return null;
  const stacks: Where["stacks"] = { ...earlier };
  for (const tab of tabs.values()) {
    if (!tab.stack.length) continue;
    const stack = tab.stack.map((screen): Visited => ({ route: screen.route, scroll: inner.get(screen)!.goal ?? inner.get(screen)!.scroll }));
    stacks[tab.key] = keepable(stack);
  }
  return { tab: current, stacks };
}

/** Abre una pestaña por primera vez: su primera pantalla y, encima, las que
 * tenía al cerrarse la app. Solo carga la que se ve. */
function startTab(tab: Tab) {
  const stack = earlier[tab.key] ?? [];
  delete earlier[tab.key];
  restoring = true;
  tab.start();
  for (const { route } of stack.slice(1)) if (route) reopen(tab.key, route);
  restoring = false;
  stack.forEach(({ scroll }, at) => {
    const screen = tab.stack[at];
    if (screen && scroll > 0) inner.get(screen)!.goal = scroll;
  });
  seen(tab.stack.at(-1));
}

/** Enseña una pestaña. Pulsar la que ya está vuelve a su primera pantalla y,
 * estando en ella, arriba del todo. */
export function showTab(key: TabKey) {
  const tab = tabs.get(key);
  if (!tab) return;
  if (current === key) {
    if (tab.stack.length > 1) {
      while (tab.stack.length > 2) popScreen(key, false, false);
      popScreen(key, false);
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
  if (!tab.stack.length) startTab(tab);
  else seen(tab.stack.at(-1));
}

/** Una pantalla nueva encima de la pila de `tab`. `large`: con el título
 * grande que se recoge al desplazar (las primeras de cada pestaña). */
export function openScreen(tab: TabKey, options: { title: string; large?: boolean; route?: Route }): Screen {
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
    whenSeen(load) {
      if (restoring) own.waiting = load;
      else load();
    },
    reach: () => (own.goal ?? body.scrollTop) + body.clientHeight,
    settle() {
      if (own.goal == null) return;
      body.scrollTop = own.goal;
      own.goal = null;
    },
    onRefresh: null,
    retry: null,
    shows: null,
    onShow: null,
    onLeave: [],
    route: options.route ?? null,
  };
  const heading = largeTitle ?? title;
  heading.tabIndex = -1;
  const own: Inner = { waiting: null, goal: null, scroll: 0, movedAt: 0, stale: false, heading, opener: below ? lastPressed() : null };
  inner.set(screen, own);

  if (below) {
    const short = below.title.length <= 12 ? below.title : "Atrás";
    const back = button("bar-back", `Volver a ${below.title}`, () => popScreen(tab), icon("chevron-left", "lg"), el("span", "bar-back-label", short));
    back.setAttribute("aria-label", short === "Atrás" ? `Atrás: volver a ${below.title}` : `Volver a ${below.title}`);
    lead.append(back);
    below.root.inert = true;
    owner.stack.at(-2)?.root.classList.add("is-buried");
    if (!restoring) root.classList.add("arrives");
    // En Android el borde es de su propio gesto, y acaba en `popScreen` igual.
    if (!ANDROID) backSwipe(screen);
  }

  const showPull = (pulled: number) => {
    pull.style.opacity = String(Math.max(0, Math.min(1, pulled / 64)));
    pull.style.transform = `rotate(${pulled * 3}deg)`;
  };
  // El título pequeño de la barra aparece cuando el grande ya no se ve, y la
  // línea de la barra, cuando hay algo debajo de ella.
  body.addEventListener(
    "scroll",
    () => {
      own.scroll = Math.max(0, body.scrollTop);
      own.movedAt = Date.now();
      root.classList.toggle("is-scrolled", body.scrollTop > (largeTitle ? largeTitle.offsetHeight - 8 : 2));
      if (!ANDROID) showPull(-body.scrollTop);
    },
    { passive: true },
  );
  // Tirar y soltar: en el iPhone la lista cede por arriba (scrollTop negativo);
  // en Android la mueve la app.
  const released = (pulled: number) => {
    if (pulled > 64 && screen.onRefresh && !root.hasAttribute("aria-busy")) refresh(screen);
  };
  if (ANDROID) pullDown(body, () => !!screen.onRefresh, showPull, released);
  else body.addEventListener("touchend", () => released(-body.scrollTop), { passive: true });

  owner.stack.push(screen);
  owner.pane.append(root);
  // VoiceOver sigue al foco: a la pantalla nueva, por su título.
  if (below && !restoring) heading.focus({ preventScroll: true });
  return screen;
}

/** Quita la pantalla de arriba de `tab` (la primera se queda). `last`: la de
 * debajo se queda a la vista, y no se va también. */
export function popScreen(tab: TabKey | null = current, animate = true, last = true) {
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
  if (!last) return;
  // De vuelta a lo que se pulsó para entrar o, si ya no está, al título.
  const { opener } = inner.get(screen)!;
  (opener?.isConnected ? opener : inner.get(below)!.heading).focus({ preventScroll: true });
  seen(below);
}

/** Quita `screen` si sigue en su pila y encima no hay otra (lo que enseñaba ya no existe). */
export function closeScreen(screen: Screen) {
  if (tabs.get(screen.tab)?.stack.at(-1) === screen) popScreen(screen.tab);
}

/** Hay una pantalla debajo de la que se ve. */
export const canPop = () => !!current && tabs.get(current)!.stack.length > 1;

/** Tirar de una lista desde arriba del todo donde el sistema no la deja ceder:
 * baja con el dedo, cada vez menos, y vuelve a su sitio al soltarla. */
function pullDown(body: HTMLElement, wanted: () => boolean, moving: (pulled: number) => void, released: (pulled: number) => void) {
  let from: Touch | null = null;
  let pulled = 0;
  const move = (to: number) => {
    pulled = to;
    body.style.transform = to ? `translateY(${to}px)` : "";
    moving(to);
  };
  body.addEventListener(
    "touchstart",
    (event) => {
      from = event.touches.length === 1 && body.scrollTop <= 0 && wanted() ? event.touches[0] : null;
      body.style.transition = "";
    },
    { passive: true },
  );
  body.addEventListener(
    "touchmove",
    (event) => {
      if (!from) return;
      const down = event.touches[0].clientY - from.clientY;
      const across = Math.abs(event.touches[0].clientX - from.clientX);
      // De lado (una tira de fotos) o hacia arriba: no es tirar, y ya no lo será.
      if (!pulled && (down < 0 || across > down) && Math.max(across, -down) > 6) from = null;
      if (!from || (!pulled && down < 10)) return;
      if (event.cancelable) event.preventDefault();
      const beyond = Math.max(0, down - 10);
      move((beyond * 160) / (beyond + 200));
    },
    { passive: false },
  );
  const end = (done: boolean) => {
    from = null;
    if (!pulled) return;
    const was = pulled;
    body.style.transition = reducedMotion() ? "" : "transform 0.2s var(--ease-out)";
    move(0);
    if (done) released(was);
  };
  body.addEventListener("touchend", () => end(true));
  body.addEventListener("touchcancel", () => end(false));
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

/** Lo que se enseña cuando algo no se ha podido cargar: qué ha pasado y cómo
 * volver a intentarlo. */
export function failure(title: string, reason: unknown, retry: () => void): HTMLElement {
  const login = needsLogin(String(reason));
  const again = button("primary", login ? "Entrar" : "Reintentar", () => {
    allowLogin();
    retry();
  });
  return message(login ? "key-round" : "circle-alert", title, explain(reason), again);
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
  uploadsSlot = null;
  playerSlot = null;
  noticeSlot = null;
  earlier = {};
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
      part.scrollIntoView({ block: "nearest", inline: "nearest" });
      onChange(item.key);
    });
    part.setAttribute("role", "tab");
    part.setAttribute("aria-selected", String(item.key === current));
    group.append(part);
  }
  return group;
}
