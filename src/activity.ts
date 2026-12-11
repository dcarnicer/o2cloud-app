// What a row of Actividad says of what is running (main.ts's
// `runningItem`), apart from the page so it can be tested (`npm run
// test:web`).

/** The word before how far a transfer is («Subiendo · 3 de 12 archivos»):
 * an upload's or a download's. What else counts what it goes through is
 * no transfer (the duplicate check before an upload, `library`: «2 de 5»
 * are the files it has looked at): none, and its row says its own
 * message. */
export function transferVerb(kind: string): "Subiendo" | "Descargando" | null {
  if (kind === "upload") return "Subiendo";
  if (kind === "download") return "Descargando";
  return null;
}
