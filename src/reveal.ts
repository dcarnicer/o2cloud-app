// «Mostrar en su carpeta»: what is done with each listing of the folder
// the file is in, apart from the page so it can be tested (`npm run
// test:web`).

/** What a listing of the view the file is looked for in says, and what was
 * done before for it. */
export interface RevealSeen {
  /** The listing has it. */
  found: boolean;
  /** The view is the root, and it has Cámara (where a photo of the root may be). */
  camera: boolean;
  /** A photo or a video, by its name. */
  media: boolean;
  /** This listing was asked for afresh (not one kept). */
  fresh: boolean;
  /** The view has been asked for afresh for the file already. */
  askedFresh: boolean;
  /** It was said that the file isn't there. */
  told: boolean;
}

/**
 * - `select`: chosen, and the reveal is over.
 * - `camera`: on to Cámara, to look for it there.
 * - `again`: the listing may be one kept from before the file got there
 *   (uploaded, moved or copied since): the view is listed afresh.
 * - `wait`: a listing afresh is on its way, or «Recargar» may bring it.
 * - `missing`: not there, listed afresh: said once (it's still chosen if a
 *   «Recargar» brings it).
 */
export type RevealStep = "select" | "camera" | "again" | "wait" | "missing";

export function revealStep(seen: RevealSeen): RevealStep {
  if (seen.found) return "select";
  // A photo of the root that the root doesn't list is in Cámara; anything
  // else, only when the root has been listed afresh.
  if (seen.camera && (seen.media || seen.fresh)) return "camera";
  if (!seen.fresh) return seen.askedFresh ? "wait" : "again";
  return seen.told ? "wait" : "missing";
}
