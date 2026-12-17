// What is done with a listing that comes from the copy the backend saved
// (`LogicalListing.stale`: older than 5 minutes, or made stale by an upload,
// a move, a copy or a rename), apart from the page so it can be tested
// (`npm run test:web`).
//
// It is shown at once, and asked for again in the background: only the view
// on show, only once it has stayed on show for a moment, and not again
// soon after one that failed. «Recargar» never waits for any of this.

/** How long a saved listing is on show before the one afresh is asked for.
 * Two big listing responses in quick succession can lose the second one in
 * WKWebView (why startup asks for a fresh one at once), and a click through
 * several folders must not ask for each of them. */
export const SAVED_LISTING_WAIT_MS = 1500;

/** How long after an automatic refresh was asked for a view, that view's
 * saved listing is shown with its notice instead of asking again: the
 * reason it failed (no network, a slow account) is probably still there. */
export const SAVED_LISTING_RETRY_MS = 60_000;

/** The notice of a saved listing that is not being refreshed. */
export const SAVED_LISTING_NOTICE = "Mostrando el último listado guardado. Pulsa Recargar para actualizarlo.";

/** The notice of one whose refresh failed. */
export const SAVED_LISTING_FAILED = "Mostrando el último listado guardado: no se ha podido actualizar. Pulsa Recargar para volver a intentarlo.";

/** Whether a notice says a saved listing is on show. */
export function isSavedNotice(warning: string): boolean {
  return warning.startsWith("Mostrando el último listado guardado");
}

/** What to do with a saved listing: `refresh` (ask for it again, and say
 * nothing while that goes on) or `notice` (say it is a saved one). */
export type SavedPlan = "refresh" | "notice";

/**
 * When the automatic refreshes of each view were asked for, to ask for none
 * in a storm: a view is refreshed on its own once a minute at most, and
 * only while someone is looking at it.
 */
export class SavedRefreshes {
  private asked = new Map<string, number>();

  /** What to do with `view`'s saved listing, shown at `now` (ms). */
  plan(view: string, now: number, loggedIn = true): SavedPlan {
    if (!loggedIn) return "notice";
    const last = this.asked.get(view);
    return last == null || now - last >= SAVED_LISTING_RETRY_MS || now < last ? "refresh" : "notice";
  }

  /** `view`'s listing is being asked for again, at `now`. */
  ask(view: string, now: number) {
    this.asked.set(view, now);
    // A long session must not collect every view it ever saw.
    if (this.asked.size > 64) {
      for (const [key, at] of this.asked) {
        if (now - at >= SAVED_LISTING_RETRY_MS) this.asked.delete(key);
      }
    }
  }

  /** `view` has a listing afresh: nothing to hold back for it. */
  done(view: string) {
    this.asked.delete(view);
  }

  /** Nothing is held back: the account is another's, or was left. */
  clear() {
    this.asked.clear();
  }
}
