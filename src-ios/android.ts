// Lo que en Android va de otra manera y WebKit da hecho en el iPhone: los
// márgenes de las barras del sistema, el botón «Atrás» y los mandos de música
// de fuera. Al otro lado, MainActivity.kt y Music.kt. En el iPhone no hace nada.
//
// Se importa lo primero: lo demás mira si hay `mediaSession` al cargarse.

import { ANDROID } from "./phone.ts";

/** Lo que MainActivity.kt deja llamar desde la página. */
interface Bridge {
  /** Los márgenes de ahora, en JSON. */
  insets(): string;
  /** Lo que suena, en JSON. */
  music(state: string): void;
  /** Cómo se ven las barras del sistema: «auto», «light» o «dark». */
  theme(theme: string): void;
}

interface Insets {
  top: number;
  bottom: number;
  left: number;
  right: number;
  keyboard: boolean;
}

interface Controls {
  action: MediaSessionAction;
  seekTime?: number;
}

declare global {
  interface Window {
    cumuloPhone?: Bridge;
    cumuloInsets?: (insets: Partial<Insets>) => void;
    cumuloBack?: () => boolean;
    cumuloMusic?: (controls: Controls) => void;
  }
}

const root = document.documentElement;

// ---------- Los márgenes ----------

/** Lo que tapan las barras de Android y la muesca. Con el teclado, la página
 * encoge (lo hace MainActivity.kt) y lo fijo de abajo se quita de en medio. */
function takeInsets(insets: Partial<Insets>) {
  for (const side of ["top", "bottom", "left", "right"] as const) root.style.setProperty(`--safe-${side}`, `${insets[side] ?? 0}px`);
  root.classList.toggle("has-keyboard", !!insets.keyboard);
  // Lo que se está escribiendo, a la vista: Android no lo acerca solo.
  if (insets.keyboard) window.requestAnimationFrame(() => document.activeElement?.scrollIntoView({ block: "nearest" }));
}

// ---------- Atrás ----------

/** Un paso atrás: cierra lo de encima, vuelve a la pantalla de antes o, desde
 * otra pestaña, a Inicio. Falso si no hay a dónde: la app se aparta. */
function goBack(shell: Pick<typeof import("./shell.ts"), "canPop" | "popScreen" | "currentTab" | "showTab">): boolean {
  const dialog = [...document.querySelectorAll<HTMLDialogElement>("dialog[open]")].at(-1);
  if (dialog) {
    if (dialog.dispatchEvent(new Event("cancel", { cancelable: true }))) dialog.close();
    return true;
  }
  const closer = document.querySelector<HTMLElement>(".viewer .viewer-button");
  if (closer) {
    closer.click();
    return true;
  }
  if (shell.canPop()) {
    shell.popScreen();
    return true;
  }
  const tab = shell.currentTab();
  if (!tab || tab === "home") return false;
  shell.showTab("home");
  return true;
}

// ---------- Los mandos de música ----------

/** `navigator.mediaSession`, que la vista web de Android no trae: lo que la
 * página cuenta va a Music.kt, y lo que se pulsa fuera vuelve por aquí. */
function giveMediaSession(bridge: Bridge) {
  const handlers = new Map<MediaSessionAction, MediaSessionActionHandler>();
  let metadata: MediaMetadata | null = null;
  let playbackState: MediaSessionPlaybackState = "none";
  let position: MediaPositionState = {};
  let told = "";
  let waiting = false;
  // Lo que cambia a la vez se cuenta una vez.
  const tell = () => {
    if (waiting) return;
    waiting = true;
    queueMicrotask(() => {
      waiting = false;
      const now = JSON.stringify(
        metadata && playbackState !== "none"
          ? {
              state: playbackState,
              title: metadata.title,
              artist: metadata.artist,
              album: metadata.album,
              artwork: metadata.artwork[0]?.src ?? "",
              duration: position.duration ?? 0,
              position: position.position ?? 0,
            }
          : { state: "none" },
      );
      if (now === told) return;
      told = now;
      bridge.music(now);
    });
  };
  const session = {
    get metadata() {
      return metadata;
    },
    set metadata(next) {
      // Otra canción: su barra no empieza por donde iba la de antes.
      if (next?.title !== metadata?.title) position = {};
      metadata = next;
      tell();
    },
    get playbackState() {
      return playbackState;
    },
    set playbackState(next) {
      playbackState = next;
      tell();
    },
    setPositionState(next: MediaPositionState = {}) {
      position = next;
      tell();
    },
    setActionHandler(action: MediaSessionAction, handler: MediaSessionActionHandler | null) {
      if (handler) handlers.set(action, handler);
      else handlers.delete(action);
    },
  };
  Object.defineProperty(navigator, "mediaSession", { value: session, configurable: true });
  window.MediaMetadata ??= class {
    title: string;
    artist: string;
    album: string;
    artwork: readonly MediaImage[];
    constructor({ title = "", artist = "", album = "", artwork = [] }: MediaMetadataInit = {}) {
      this.title = title;
      this.artist = artist;
      this.album = album;
      this.artwork = artwork;
    }
  } as typeof MediaMetadata;
  window.cumuloMusic = (controls) => handlers.get(controls.action)?.(controls);
}

// ---------- Al empezar ----------

/** Las barras del sistema, del tema elegido en Ajustes. */
export const dressBars = (theme: string) => window.cumuloPhone?.theme(theme);

if (ANDROID) {
  root.dataset.phone = "android";
  const bridge = window.cumuloPhone;
  window.cumuloInsets = takeInsets;
  // Lo que hace la vista web al mantener pulsado (y que corta el toque a
  // medias): los menús de la app los abre ella.
  document.addEventListener("contextmenu", (event) => {
    if (!(event.target as Element).closest("input, textarea")) event.preventDefault();
  });
  if (bridge) {
    takeInsets(JSON.parse(bridge.insets()) as Partial<Insets>);
    if (!("mediaSession" in navigator)) giveMediaSession(bridge);
  }
}

/** Lo que hace el botón «Atrás» de Android, cuando ya hay pantallas. */
export function takeBack(shell: Parameters<typeof goBack>[0]) {
  if (ANDROID) window.cumuloBack = () => goBack(shell);
}
