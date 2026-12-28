// Los filtros de Buscar, sin pantalla (`npm run test:web`): lo que se elige,
// lo que se le manda a `search_account` y cómo se dice.

import type { SortKey } from "./files.ts";

export type SizeKey = "" | "10M" | "100M" | "1G" | "4G";
export type DateKey = "" | "week" | "month" | "year" | "range";
/** De qué fecha se trata: la del archivo o la de cuando se añadió a O2. */
export type DateField = "file" | "added";
export type OrderKey = "" | Exclude<SortKey, "auto">;

export interface Filters {
  size: SizeKey;
  date: DateKey;
  field: DateField;
  /** «Entre dos fechas», como las da `<input type="date">`: `AAAA-MM-DD` o "". */
  from: string;
  to: string;
  /** Un patrón con `*` y `?` sobre el nombre entero. */
  pattern: string;
  order: OrderKey;
}

export const NO_FILTERS: Readonly<Filters> = { size: "", date: "", field: "file", from: "", to: "", pattern: "", order: "" };

export const SIZES: readonly { key: SizeKey; label: string }[] = [
  { key: "", label: "Cualquiera" },
  { key: "10M", label: "Más de 10 MB" },
  { key: "100M", label: "Más de 100 MB" },
  { key: "1G", label: "Más de 1 GB" },
  { key: "4G", label: "Más de 4 GB" },
];

export const DATES: readonly { key: DateKey; label: string }[] = [
  { key: "", label: "Cualquiera" },
  { key: "week", label: "Última semana" },
  { key: "month", label: "Último mes" },
  { key: "year", label: "Este año" },
  { key: "range", label: "Entre dos fechas" },
];

export const ORDERS: readonly { key: OrderKey; label: string }[] = [
  { key: "", label: "Por defecto" },
  { key: "name", label: "Nombre" },
  { key: "size", label: "Tamaño" },
  { key: "date", label: "Fecha" },
  { key: "added", label: "Añadido" },
];

const two = (value: number) => String(value).padStart(2, "0");
/** El día de `date` en la hora del teléfono, como `AAAA-MM-DD`. */
const day = (date: Date) => `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;

/** Los días (incluidos los dos) entre los que se busca. El CLI los cuenta en
 * UTC: el día «hasta» entra entero. */
export function bounds(filters: Filters, today: Date): { from?: string; to?: string } {
  const [year, month, date] = [today.getFullYear(), today.getMonth(), today.getDate()];
  switch (filters.date) {
    case "week":
      return { from: day(new Date(year, month, date - 7)) };
    case "month": {
      // El 31 de marzo, un mes antes es el último de febrero, no el 3 de marzo.
      const last = new Date(year, month, 0).getDate();
      return { from: day(new Date(year, month - 1, Math.min(date, last))) };
    }
    case "year":
      return { from: `${year}-01-01` };
    case "range":
      return { ...(filters.from ? { from: filters.from } : {}), ...(filters.to ? { to: filters.to } : {}) };
    default:
      return {};
  }
}

/** Qué le pasa a lo elegido en la hoja, si le pasa algo: el backend lo
 * rechazaría con sus palabras, o no filtraría nada. */
export function problem(filters: Filters): string | null {
  if (filters.date !== "range") return null;
  const { from, to } = filters;
  if (!from && !to) return "Elige al menos una de las dos fechas.";
  for (const value of [from, to]) {
    if (value && (!/^\d{4}-\d{2}-\d{2}$/.test(value) || value < "1970-01-01")) {
      return "Elige fechas a partir de 1970.";
    }
  }
  if (from && to && from > to) return "«Desde» es posterior a «Hasta».";
  return null;
}

const dated = (filters: Filters) => filters.date !== "" && (filters.date !== "range" || !!(filters.from || filters.to));

export type PillKey = "size" | "date" | "pattern" | "order";

const shortDay = (value: string) => {
  const [year, month, date] = value.split("-").map(Number);
  return new Date(year, month - 1, date).toLocaleDateString("es-ES", { day: "numeric", month: "short", year: "numeric" });
};

function dateText(filters: Filters): string {
  const added = filters.field === "added";
  let text = DATES.find((one) => one.key === filters.date)!.label;
  if (filters.date === "range") {
    const { from, to } = filters;
    if (from && to) text = from === to ? shortDay(from) : `${shortDay(from)} – ${shortDay(to)}`;
    else text = from ? `Desde ${shortDay(from)}` : `Hasta ${shortDay(to)}`;
  }
  return added ? `Añadido: ${text.charAt(0).toLowerCase()}${text.slice(1)}` : text;
}

/** Lo puesto, una pastilla por cosa. El orden no filtra, pero también se ve
 * y se quita. */
export function pills(filters: Filters): { key: PillKey; label: string }[] {
  const list: { key: PillKey; label: string }[] = [];
  if (filters.size) list.push({ key: "size", label: SIZES.find((one) => one.key === filters.size)!.label });
  if (dated(filters)) list.push({ key: "date", label: dateText(filters) });
  if (filters.pattern.trim()) list.push({ key: "pattern", label: `Nombre: ${filters.pattern.trim()}` });
  if (filters.order) {
    const label = ORDERS.find((one) => one.key === filters.order)!.label;
    list.push({ key: "order", label: `Orden: ${label.toLowerCase()}` });
  }
  return list;
}

/** Cuántos filtros hay puestos (el orden no es uno). */
export const active = (filters: Filters) => pills(filters).filter((pill) => pill.key !== "order").length;

export function without(filters: Filters, key: PillKey): Filters {
  if (key === "date") return { ...filters, date: "", field: "file", from: "", to: "" };
  return { ...filters, [key]: "" };
}

/** Las carpetas no tienen tamaño ni fecha: el CLI rechaza pedirlas así. */
export const foldersWithFileFilters = (type: string, filters: Filters) => type === "folder" && (!!filters.size || dated(filters));

/** Lo que se le pide a `search_account`, o `null` si no hay qué buscar: ni
 * dos letras ni ningún filtro. */
export function searchRequest(options: {
  query: string;
  type: string;
  within: string | null;
  filters: Filters;
  today: Date;
}): Record<string, unknown> | null {
  const { query, type, within, filters, today } = options;
  if ([...query].length < 2 && !active(filters)) return null;
  const { from, to } = bounds(filters, today);
  const added = filters.field === "added";
  const pattern = filters.pattern.trim();
  return {
    query,
    ...(type ? { types: [type] } : {}),
    ...(within ? { within } : {}),
    ...(pattern ? { name: pattern } : {}),
    ...(filters.size ? { min_size: filters.size } : {}),
    ...(from ? { [added ? "added_after" : "after"]: from } : {}),
    ...(to ? { [added ? "added_before" : "before"]: to } : {}),
    // De mayor a menor y lo más nuevo primero: el CLI ordena al revés.
    ...(filters.order ? { sort: filters.order, reverse: filters.order !== "name" } : {}),
  };
}
