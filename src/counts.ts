// Counts in Spanish, with the words that agree with them (`npm run test:web`).

/** The form of a word that agrees with `count`: `one` for 1, `many` for
 * any other (none too: «0 elementos borrados»). */
export function agree(count: number, one: string, many: string): string {
  return count === 1 ? one : many;
}

/** «1 elemento», «2 elementos», «12.345 elementos»: the count as it is
 * written in Spain, and the noun that agrees with it. */
export function plural(count: number, one: string, many: string): string {
  return `${count.toLocaleString("es-ES")} ${agree(count, one, many)}`;
}
