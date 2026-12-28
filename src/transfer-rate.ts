// How fast a transfer goes and how long it has left, apart from the page so
// it can be tested (`npm run test:web`) and the iPhone's interface can say
// it with the same words.

import { plural } from "./counts.ts";

/** A transfer's smoothed speed (`rate`, bytes per second) and where it was
 * when it was last measured (`time`, in milliseconds). */
export interface Rate {
  bytes: number;
  time: number;
  rate: number;
}

/** `last`, now that the transfer has sent `bytes` at `now`. */
export function nextRate(last: Rate | undefined, bytes: number, now: number): Rate {
  // Back to the start: a failed attempt is being tried again.
  if (!last || bytes < last.bytes) return { bytes, time: now, rate: 0 };
  const seconds = (now - last.time) / 1000;
  if (bytes <= last.bytes || seconds < 0.2) return last;
  const instant = (bytes - last.bytes) / seconds;
  return { bytes, time: now, rate: last.rate ? last.rate * 0.7 + instant * 0.3 : instant };
}

export function formatDuration(seconds: number): string {
  if (seconds < 60) return `${Math.max(1, Math.round(seconds))} s`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} min`;
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** The same, in words, for a screen reader. */
export function spokenDuration(seconds: number): string {
  if (seconds < 60) return plural(Math.max(1, Math.round(seconds)), "segundo", "segundos");
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return plural(minutes, "minuto", "minutos");
  const hours = plural(Math.floor(minutes / 60), "hora", "horas");
  return minutes % 60 ? `${hours} y ${plural(minutes % 60, "minuto", "minutos")}` : hours;
}

/** «Unos 11 min», an estimate. */
export function aboutDuration(seconds: number): string {
  if (seconds < 60) return "Menos de un minuto";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `Unos ${minutes} min`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60 ? ` y ${minutes % 60} min` : "";
  return hours === 1 ? `Una hora${rest}` : `Unas ${hours} h${rest}`;
}

/** «4,3 de 9,6 GB»; «500 MB de 9,6 GB» when the units differ. Both sizes
 * as they are written. */
export function amountText(part: string, whole: string): string {
  const unit = whole.slice(whole.lastIndexOf(" "));
  return part.endsWith(unit) ? `${part.slice(0, -unit.length)} de ${whole}` : `${part} de ${whole}`;
}
