// The rows a view goes on hiding after they were taken out of it here (sent
// to the trash, moved, taken out of a person) while O2's listing catches
// up, apart from the page so it can be tested (`npm run test:web`). A row
// goes by its key in the list: «folder:5», «file:7», or the name of a file
// in parts («cli:a.bin»).

/** A delete can wait for several whole-account CLI listings. */
export const REMOVAL_GRACE_MS = 5 * 60_000;

/** What each view hides: by the view's key, each row's key with the time
 * until which it stays hidden. */
export type Removals = Map<string, Map<string, number>>;

/** Hide `keys` in `view` from `now`, for the grace time. Each row has its
 * own: another one taken out later doesn't hide the first for longer. */
export function rememberRemoved(removals: Removals, view: string, keys: Iterable<string>, now: number): void {
  let hidden = removals.get(view);
  if (!hidden) {
    hidden = new Map();
    removals.set(view, hidden);
  }
  for (const key of keys) hidden.set(key, now + REMOVAL_GRACE_MS);
}

/** `view` shows `keys` again (O2 refused to take them out). */
export function forgetRemoved(removals: Removals, view: string, keys: Iterable<string>): void {
  const hidden = removals.get(view);
  if (!hidden) return;
  for (const key of keys) hidden.delete(key);
  if (hidden.size === 0) removals.delete(view);
}

/** `keys` have been moved somewhere: no view goes on hiding them but
 * `from`, the one they have just left. One of them may be where they went:
 * moved out of a folder by mistake and back, the folder shows them again. */
export function forgetMoved(removals: Removals, keys: Iterable<string>, from: string): void {
  const moved = [...keys];
  for (const view of [...removals.keys()]) {
    if (view !== from) forgetRemoved(removals, view, moved);
  }
}

/** `items` are back from the trash, in the folders they were in: no view
 * goes on hiding them. By their ID (a folder and a file may share one);
 * and with a file among them, also every row that goes by a name: a file
 * in parts comes back as its parts, which have their own IDs and names. */
export function forgetRestored(removals: Removals, items: Iterable<{ id: number | null; kind: string }>): void {
  const back = new Set<string>();
  let files = false;
  for (const item of items) {
    const folder = item.kind === "folder";
    if (!folder) files = true;
    if (item.id != null) back.add(`${folder ? "folder" : "file"}:${item.id}`);
  }
  for (const [view, hidden] of [...removals]) {
    for (const key of [...hidden.keys()]) {
      if (back.has(key) || (files && !/^(folder|file):/.test(key))) hidden.delete(key);
    }
    if (hidden.size === 0) removals.delete(view);
  }
}

/** The rows a listing of `view` leaves out at `now`. Those whose time is
 * up are forgotten: O2 has had long enough to list without them. */
export function removedNow(removals: Removals, view: string, now: number): Set<string> {
  const keys = new Set<string>();
  const hidden = removals.get(view);
  if (!hidden) return keys;
  for (const [key, until] of [...hidden]) {
    if (until <= now) hidden.delete(key);
    else keys.add(key);
  }
  if (hidden.size === 0) removals.delete(view);
  return keys;
}

/** What a move says when O2 refused `refused` of `total` items (`failed`
 * has the named errors: a file in parts can have one per part, so they are
 * not counted): how many went, and each error below it, so the notice shows
 * the first line and the rest behind «Ver detalles». One item alone just
 * gives its error. */
export function partialMoveMessage(total: number, refused: number, failed: readonly string[]): string {
  if (total <= 1) return failed.join("\n");
  const went = Math.max(total - refused, 0);
  const head = went === 0 ? `No se movió ningún elemento de ${total}` : `Se movieron ${went} de ${total} elementos`;
  return `${head}\n${failed.join("\n")}`;
}
