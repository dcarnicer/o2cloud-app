// The keys of Papelera's and Enlaces compartidos' rows (selection, row
// errors, what is being worked on), apart from the page so they can be
// tested (`npm run test:web`).

/** A trashed item's: a folder and a file may have the same ID. */
export const trashKey = (item: { kind: string; id: number }) => `trash:${item.kind}:${item.id}`;

/** A public link's: a link to a folder and one to files may have the same
 * ID (O2 numbers them apart), so its kind goes in it as in Papelera's. */
export const shareKey = (link: { folder: boolean; id: number }) =>
  `share:${link.folder ? "folder" : "files"}:${link.id}`;
