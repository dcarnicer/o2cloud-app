// What Space does in the viewer (`main.ts`'s `viewerKey`), apart from the
// page so it can be tested (`npm run test:web`).

/** Where Space was pressed: the video's own controls, ▶ (the button that
 * starts the video offered), another button (Descargar, Cerrar, ◀, ▶ of
 * the next one), or elsewhere. */
export type SpaceTarget = "video" | "play" | "button" | "other";

/** What Space does: what the control it was pressed on does with it,
 * play or pause the video shown, start the video offered, or close the
 * viewer, as Quick Look's. */
export type SpaceAction = "own" | "toggle" | "start" | "close";

/** What Space does, pressed on `target`, while a video is shown (being
 * played) or offered (its ▶ on show). A focused control comes first: the
 * video's controls take it, and a button presses, as everywhere; only ▶
 * does what Space does anyway. */
export function viewerSpace(target: SpaceTarget, videoShown: boolean, playOffered: boolean): SpaceAction {
  if (target === "video" || target === "button") return "own";
  if (videoShown) return "toggle";
  if (playOffered) return "start";
  return "close";
}
