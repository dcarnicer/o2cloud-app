// Los últimos errores, para «Copiar diagnóstico» (Ajustes): en el teléfono no
// hay consola que mirar. Se guardan sin nada de la cuenta: ni nombres de
// archivos, ni rutas, ni enlaces, ni el teléfono (sin DOM: `npm run test:web`).

import { FOR } from "./phone.ts";

export interface Entry {
  at: number;
  /** Qué se estaba haciendo: el comando del backend, o de dónde sale. */
  what: string;
  text: string;
}

const KEY = "cumulo.ios.log";
const KEPT = 40;
const LONGEST = 400;

/** `text` sin lo que diga algo de la cuenta. */
export function redact(text: string): string {
  return (
    text
      .replace(/\b[a-z][a-z0-9+.-]*:\/\/[^\s)"'»]+/gi, "<enlace>")
      .replace(/[^\s@«"']+@[^\s@»"']+\.[a-z]{2,}/gi, "<correo>")
      // Los nombres van entre comillas, y una ruta puede llevar espacios:
      // hasta los dos puntos, o el código de O2, que la separan del error.
      .replace(/«[^»]*»/g, "«…»")
      .replace(/"[^"\n]*"/g, '"…"')
      .replace(/(^|[\s(:])\/[^\n:]*?(?=\s*\([A-Z]{3}-\d{4}\)|:|\n|$)/g, "$1<ruta>")
      .replace(/[^\s:]+\.[a-z0-9]{2,5}(?=[\s:,;)]|\.?$)/gi, (name) => (/^\d+(\.\d+)+$/.test(name) ? name : "<archivo>"))
      // Los códigos de O2 llevan cuatro cifras; un teléfono o un ID, más.
      .replace(/\+?\d[\d ]{6,}\d/g, "<número>")
      .slice(0, LONGEST)
  );
}

let entries: Entry[] | null = null;

function read(): Entry[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(kept) ? (kept as Entry[]).slice(-KEPT) : [];
  } catch {
    return [];
  }
}

/** Apunta un error. El mismo, seguido, una vez. */
export function note(what: string, reason: unknown, now = Date.now()) {
  entries ??= read();
  const text = redact(String(reason));
  const last = entries.at(-1);
  if (last?.what === what && last.text === text) last.at = now;
  else entries.push({ at: now, what, text });
  entries = entries.slice(-KEPT);
  try {
    localStorage.setItem(KEY, JSON.stringify(entries));
  } catch {
    // Sin sitio: valen mientras la app siga abierta.
  }
}

export function noted(): Entry[] {
  return (entries ??= read());
}

export function forgetNoted() {
  entries = [];
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nada guardado.
  }
}

/** El texto que se copia: los datos de la app y los errores, el último al final. */
export function report(facts: [string, string][], list: Entry[]): string {
  const moment = (at: number) => new Date(at).toISOString().replace("T", " ").slice(0, 19);
  return [
    `Cúmulo para ${FOR} — diagnóstico`,
    ...facts.map(([name, value]) => `${name}: ${value}`),
    "",
    list.length ? "Últimos errores (UTC):" : "Sin errores apuntados.",
    ...list.map((entry) => `${moment(entry.at)}  ${entry.what}: ${entry.text}`),
  ].join("\n");
}
