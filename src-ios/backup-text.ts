// La copia automática de las fotos, sin pantalla (`npm run test:web`): cómo
// está, como lo da el backend (src-tauri/src/ios_backup.rs), y cómo se dice.

import { agree, plural } from "../src/counts.ts";
import { explain, isOffline } from "./errors.ts";
import { formatSize, formatSpan } from "./files.ts";
import { ANDROID, PHONE, SYSTEM } from "./phone.ts";
import { mixCount, mixText, type Beyond, type State } from "./queue.ts";

export interface Backup {
  enabled: boolean;
  videos: boolean;
  live_videos: boolean;
  /** Lo que se deja ver de Fotos: hace falta todo (`authorized`). */
  access: string;
  looking: { seen: number; total: number } | null;
  /** Lo que falta por subir, esté ya en la cola o no. */
  left: number;
  waiting: Beyond;
  failed: number;
  /** De antes de activarla, y sin subir. */
  earlier: number;
  /** Cuándo se quedó sin nada por subir, en milisegundos. */
  up_to_date: number | null;
  /** Cuántas veces la ha despertado iOS, y la última, en milisegundos. */
  wakes: number;
  woken: number | null;
  problem: string | null;
}

/** Lo que falta de antes de activarla (ios_backup.rs: Earlier). */
export interface Earlier {
  photos: number;
  videos: number;
  bytes: number;
  /** Ya estaban en O2. */
  there: number;
}

const many = (count: number) => count.toLocaleString("es-ES");

/** Con menos, mirarlas es cosa de un momento. */
const WORTH_COUNTING = 300;

export function lookingText({ seen, total }: { seen: number; total: number }): string {
  return total < WORTH_COUNTING ? "Mirando tus fotos…" : `Mirando tus fotos… ${many(seen)} de ${many(total)}`;
}

/** Qué la para, según cómo está la cola. */
const HELD: Partial<Record<State, string>> = {
  user: "Las subidas están en pausa",
  session: "Tu sesión de O2 ha caducado: siguen al entrar",
  unreadable: "Las subidas están en pausa",
  offline: "Siguen cuando vuelva la conexión",
  wifi: "Siguen al volver la Wi‑Fi",
};

/** Cómo va, en una o dos frases. `state`: cómo está la cola. */
export function backupLine(backup: Backup, state: State, now: number): string {
  if (!backup.enabled) {
    const what = ANDROID ? "Lo nuevo de la cámara" : "Lo nuevo de Fotos";
    return `${what} sube solo a Cámara, sin repetir lo que ya esté en O2 Cloud. No borra nada, ni aquí ni allí.`;
  }
  if (backup.access !== "authorized") return `Cúmulo ya no ve todas tus fotos: la copia está parada. Dale acceso completo en Ajustes del ${PHONE}.`;
  const parts: string[] = [];
  if (backup.looking) parts.push(lookingText(backup.looking));
  else if (backup.problem) {
    parts.push(isOffline(backup.problem) ? "Sin conexión: mirará tus fotos cuando vuelva" : `No se han podido mirar tus fotos. ${explain(backup.problem)}`);
  }
  if (backup.left) {
    parts.push(`${agree(backup.left, "Falta", "Faltan")} ${many(backup.left)} por subir`);
    const held = HELD[state];
    if (held) parts.push(held);
  }
  if (backup.failed) parts.push(`${many(backup.failed)} no se ${agree(backup.failed, "ha", "han")} podido subir: ${agree(backup.failed, "está", "están")} en Subidas`);
  if (!parts.length) {
    parts.push(backup.up_to_date == null ? "Activada" : `Al día. Miró tus fotos hace ${formatSpan(Math.max(0, now - backup.up_to_date) / 1000)}`);
  }
  return `${parts.map((part) => part.replace(/\.$/, "")).join(". ")}${/…$/.test(parts.at(-1)!) ? "" : "."}`;
}

/** Lo mismo para «Copiar diagnóstico», con lo que en la pantalla sobra. */
export function backupFact(backup: Backup): string {
  if (!backup.enabled) return "apagada";
  const { left, failed, earlier, wakes, woken } = backup;
  const last = woken == null ? "" : `, la última ${new Date(woken).toISOString().replace("T", " ").slice(0, 16)} UTC`;
  return `activada; por subir ${left}, sin poder ${failed}, anteriores ${earlier}; ${SYSTEM} la ha despertado ${plural(wakes, "vez", "veces")}${last}`;
}

/** Lo que se pregunta antes de subir las de antes. `free`: lo que queda en
 * O2, si se sabe. null: no falta ninguna. */
export function earlierText({ photos, videos, bytes, there }: Earlier, free: number | null): { title: string; message: string } | null {
  const mix = { photos, videos, files: 0 };
  if (!mixCount(mix)) return null;
  const parts = [bytes ? `Ocupan ${formatSize(bytes)}` : "", there ? `Las otras ${many(there)} ya están en O2 Cloud y no se repiten` : ""];
  if (free != null && bytes > free) parts.unshift(`No caben: en O2 Cloud quedan ${formatSize(free)}. Subirán hasta llenarlo`);
  else parts.push(ANDROID ? "Van subiendo con Wi‑Fi, también si sales de Cúmulo" : "Van subiendo con Wi‑Fi, cada vez que abras Cúmulo o iOS la deje seguir");
  return { title: `¿Subir también ${mixText(mix)} de antes?`, message: `${parts.filter(Boolean).join(". ")}.` };
}

/** Lo que se dice al acabar de mirar las de antes, si no falta ninguna. */
export const noneEarlier = ({ there }: Earlier) =>
  there ? `Ya ${agree(there, "está", "están")} en O2 Cloud: ${plural(there, "foto", "fotos")}` : "No hay fotos de antes";
