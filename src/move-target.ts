// Where «Mover a…» and «Copiar a…» can take things, apart from the page so
// it can be tested (`npm run test:web`). Paths are as `normalPath` leaves
// them: «/», «/Viaje/destino».

/** What goes: the folders among it, by ID and by path (nothing can go
 * into them), and the folder all of it is in, if one. */
export interface MoveSource {
  mode: "move" | "copy";
  blockedIds: Set<number>;
  blocked: string[];
  from: string | null;
}

/** Whether the folder `id` at `path` is one that goes, or inside one. By
 * its ID first: the name a kept listing gives may be an old one. */
export function insideMoved(source: MoveSource, id: number | null, path: string): boolean {
  if (id != null && source.blockedIds.has(id)) return true;
  return source.blocked.some((blocked) => path === blocked || path.startsWith(`${blocked}/`));
}

/** Whether it can go to the folder at the end of `stack` (the root first):
 * not into what goes, nor what is in it; nor, moving, where it all is. */
export function canGoTo(source: MoveSource, stack: { id: number | null; path: string }[]): boolean {
  const target = stack[stack.length - 1];
  if (stack.some((crumb) => insideMoved(source, crumb.id, crumb.path))) return false;
  return !(source.mode === "move" && source.from === target.path);
}
