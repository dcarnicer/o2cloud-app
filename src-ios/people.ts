// Personas: ponerles nombre y juntar dos que son la misma. Aquí, lo que se
// decide y lo que se dice, sin pantalla (`npm run test:web`); las reglas y
// las palabras son las del escritorio (src/main.ts, `openMergePeople`).

import { plural } from "../src/counts.ts";
import type { VirtualEntry } from "./files.ts";

/** Lo más que O2 guarda de un nombre, en caracteres (people.rs, `MAX_NAME`). */
const MAX_NAME = 100;

export const personId = (entry: Pick<VirtualEntry, "key">) => entry.key.slice("label:".length);

/** Una persona sin nombre va por su ID, que no se enseña nunca. */
export const isUnnamed = (entry: VirtualEntry) => !entry.name || entry.name === personId(entry);

export const personName = (entry: VirtualEntry) => (isUnnamed(entry) ? "Sin nombre" : entry.name);

export const photoCount = (count: number) => plural(count, "foto", "fotos");

/** Lo que dice de una persona el lector de pantalla. */
export const personSpeech = (entry: VirtualEntry) => `${personName(entry)}, ${photoCount(entry.files)}`;

/** El nombre como se manda: sin espacios de más. */
export const cleanName = (text: string) => text.trim().replace(/\s+/g, " ");

export function personNameProblem(name: string): string | null {
  return [...name].length > MAX_NAME ? `El nombre puede tener como mucho ${MAX_NAME} caracteres.` : null;
}

export interface Merge {
  /** La que desaparece. */
  from: VirtualEntry;
  /** La que se queda. */
  into: VirtualEntry;
}

/** La que tiene nombre se queda (la elegida, si las dos lo tienen o no lo
 * tiene ninguna): así no se pierde un nombre sin querer. */
export function mergePlan(person: VirtualEntry, other: VirtualEntry): Merge {
  return !isUnnamed(person) && isUnnamed(other) ? { from: other, into: person } : { from: person, into: other };
}

/** Lo que se lee antes de juntar: qué queda, con qué nombre, qué nombre se
 * pierde y que no hay vuelta atrás. */
export function mergeText({ from, into }: Merge): { result: string; lost: string | null; final: string } {
  const name = isUnnamed(into) ? "sin nombre" : `«${into.name}»`;
  return {
    result: `Quedará una sola persona, ${name}, con ${photoCount(from.files + into.files)}.`,
    lost: !isUnnamed(from) && from.name !== into.name ? `El nombre «${from.name}» se pierde.` : null,
    final: "O2 no permite deshacerlo.",
  };
}

export function mergedText(person: VirtualEntry, other: VirtualEntry): string {
  if (!isUnnamed(person) && !isUnnamed(other)) return `«${person.name}» y «${other.name}» ya son la misma persona`;
  const { into } = mergePlan(person, other);
  return isUnnamed(into) ? "Las dos ya son la misma persona" : `Ya son la misma persona: «${into.name}»`;
}

export function renamedText(before: string, name: string): string {
  if (!name) return `«${before}» ya no tiene nombre`;
  return before ? `«${before}» ahora se llama «${name}»` : `Ahora se llama «${name}»`;
}

const plain = (text: string) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();

/** Con quién juntar a `id`: las demás, las que tienen nombre primero y, entre
 * iguales, las que más fotos tienen. */
export function otherPeople(entries: VirtualEntry[], id: string): VirtualEntry[] {
  return entries
    .filter((entry) => entry.kind === "label-people" && personId(entry) !== id)
    .sort((a, b) => Number(isUnnamed(a)) - Number(isUnnamed(b)) || b.files - a.files);
}

export function peopleNamed(entries: VirtualEntry[], query: string): VirtualEntry[] {
  const wanted = plain(query.trim());
  return wanted ? entries.filter((entry) => plain(personName(entry)).includes(wanted)) : entries;
}

/** Con más de estas, un campo para buscar por nombre. */
export const SEARCH_OVER = 8;

/** Un cambio que ha podido hacerse, o sobre alguien que ya no está: hay que
 * volver a leer las personas (people.rs: `MAYBE_DONE`, `MERGED_ALREADY`). */
export const reloadToCheck = (message: string) =>
  /recarga (para comprobarlo|la vista y vuelve a intentarlo)\.$/i.test(message.split("\n")[0]);

export type PeopleChange =
  | { renamed: { key: string; name: string } }
  | { merged: { from: string; into: string; files: number } }
  /** Como las da O2 ahora. */
  | { listed: VirtualEntry[] };

/** Lo que de `entries` queda después de `change`, sin esperar a O2. */
export function applyChange(entries: VirtualEntry[], change: PeopleChange): VirtualEntry[] {
  if ("listed" in change) return change.listed;
  if ("renamed" in change) {
    const { key, name } = change.renamed;
    return entries.map((entry) => (entry.key === key ? { ...entry, name: name || personId(entry) } : entry));
  }
  const { from, into, files } = change.merged;
  return entries
    .filter((entry) => entry.key !== from)
    .map((entry) => (entry.key === into ? { ...entry, files: entry.files + files } : entry));
}
