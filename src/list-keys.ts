// What Space does in the window, with no viewer or dialog over it
// (`main.ts`'s `onKeyDown`), apart from the page so it can be tested
// (`npm run test:web`).

/** Where Space was pressed: a control the focus is on (a button, a link, a
 * select or a checkbox of the toolbar, the sidebar, the status bar…), the
 * list (a row, a cell of the grid or the list as a whole; a row's own
 * checkbox and buttons are their row's: they aren't Tab stops), or
 * elsewhere (nothing in particular has the focus). */
export type ListSpaceTarget = "control" | "list" | "other";

/** What Space does: left alone (the control presses, as everywhere; with
 * the focus nowhere, whatever the browser does), a preview as Quick
 * Look's, or nothing at all (in the list it never scrolls). */
export type ListSpaceAction = "own" | "preview" | "nothing";

/** What Space does, pressed on `target`, when there is one file to preview
 * (the focused row's or cell's, or the only one selected) or none. A
 * control comes first, as with Intro: tabbed to «Descargar» with a photo
 * selected, Space presses the button, it doesn't open the photo. */
export function listSpace(target: ListSpaceTarget, previewable: boolean): ListSpaceAction {
  if (target === "control") return "own";
  if (previewable) return "preview";
  return target === "list" ? "nothing" : "own";
}
