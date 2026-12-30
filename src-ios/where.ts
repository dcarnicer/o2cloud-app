// Dónde se estaba: la pestaña y las pantallas abiertas en cada una. iOS cierra
// la app en segundo plano cuando necesita memoria, y al volver se espera
// encontrarla como se dejó (sin DOM: `npm run test:web`).

import type { Place } from "./backend.ts";
import type { VirtualEntry } from "./files.ts";

export type TabKey = "home" | "files" | "photos" | "music";
export const TAB_KEYS: readonly TabKey[] = ["home", "files", "photos", "music"];

/** Cómo volver a abrir una pantalla. */
export type Route =
  | { screen: "folder"; place: Place }
  | { screen: "recents" | "documents" | "shares" | "trash" }
  | { screen: "label"; entry: VirtualEntry; name: string }
  | { screen: "group"; entry: VirtualEntry }
  | { screen: "music-folder"; path: string };

export interface Visited {
  /** null: la primera de la pestaña, o una que no se vuelve a abrir (Buscar). */
  route: Route | null;
  scroll: number;
}

export interface Where {
  at: number;
  tab: TabKey;
  stacks: Partial<Record<TabKey, Visited[]>>;
}

const KEY = "cumulo.ios.where";
/** Pasado un día, se empieza por Inicio. */
const KEPT_MS = 24 * 3_600_000;

/** Lo que se guarda de una pestaña: hasta la primera pantalla que no se
 * vuelve a abrir, y sin los enlaces firmados, que caducan. */
export function keepable(stack: Visited[]): Visited[] {
  const kept: Visited[] = [];
  for (const [at, visited] of stack.entries()) {
    if (at > 0 && !visited.route) break;
    const { route } = visited;
    if (route && "entry" in route) {
      const { thumbnail: _, preview: __, face: ___, ...entry } = route.entry;
      kept.push({ ...visited, route: { ...route, entry } });
    } else kept.push(visited);
  }
  return kept;
}

/** Lo guardado, si vale todavía. */
export function parseWhere(raw: string | null, now = Date.now()): Where | null {
  try {
    const where = JSON.parse(raw ?? "null") as Where | null;
    if (!where || !TAB_KEYS.includes(where.tab) || typeof where.stacks !== "object") return null;
    if (!(now - where.at < KEPT_MS)) return null;
    const stacks: Where["stacks"] = {};
    for (const key of TAB_KEYS) {
      const stack = where.stacks[key];
      if (Array.isArray(stack) && stack.length) stacks[key] = stack.map(({ route, scroll }) => ({ route: route ?? null, scroll: Number(scroll) || 0 }));
    }
    return { at: where.at, tab: where.tab, stacks };
  } catch {
    return null;
  }
}

/** Lee lo guardado y lo quita: si abrirlo cerrara la app, la siguiente vez
 * empezaría de cero. Se vuelve a guardar al usarla. */
export function takeWhere(): Where | null {
  try {
    const where = parseWhere(localStorage.getItem(KEY));
    localStorage.removeItem(KEY);
    return where;
  } catch {
    return null;
  }
}

export function saveWhere(where: Omit<Where, "at">) {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...where, at: Date.now() }));
  } catch {
    // Sin sitio: se empezará por Inicio.
  }
}

export function forgetWhere() {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nada guardado.
  }
}
