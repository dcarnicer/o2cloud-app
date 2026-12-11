// What the music player does with a song that won't play (main.ts's
// `error` listener), apart from the page so it can be tested (`npm run
// test:web`).

/**
 * - `next`: on with the next song.
 * - `stop`: it stays on this one: the only song, or nothing has played
 *   since a whole round failed.
 * - `none`: with this one, every song has failed in turn: it stops, and
 *   says that none could be played.
 */
export type AfterFailure = "next" | "stop" | "none";

/** What follows a song that failed, its link asked for again: `failed` is
 * how many have failed one after another, this one too, with none playing
 * in between; `songs`, how many the player goes through. It goes on to the
 * next one until they have all failed: one more would be one that failed
 * already, and so on without end (no network, links that don't answer). */
export function afterFailure(failed: number, songs: number): AfterFailure {
  if (failed < songs) return "next";
  return songs > 1 && failed === songs ? "none" : "stop";
}
