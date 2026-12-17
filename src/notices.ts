// What the notices (main.ts's `toast`) show and which give way to a new
// one (from PR #4).

/** An error longer than this, or of several lines, shows its first line
 * and the rest behind «Ver detalles». */
export const NOTICE_SUMMARY = 160;

/** How long a notice stays on screen at least, unless it stays until it's
 * closed (a timeout of 0): an error twice as long, to be read
 * (accesibilidad.md M7, WCAG 2.2.1). It doesn't go meanwhile while the
 * pointer or the focus is on it (main.ts `toast`). */
export const NOTICE_MIN_MS = { info: 10_000, success: 10_000, error: 20_000 } as const;

/** The time a notice of `type` asked to stay `timeout` ms is shown: never
 * less than `NOTICE_MIN_MS`; 0 (until closed) stays 0. */
export function noticeTimeout(type: keyof typeof NOTICE_MIN_MS, timeout: number): number {
  if (timeout <= 0) return 0;
  return Math.max(timeout, NOTICE_MIN_MS[type]);
}

/** At most this many notices at once, unless more stay (`noticesToClose`). */
export const NOTICES_SHOWN = 4;

/** An error's text as its notice shows it: `summary` always, `details`
 * behind «Ver detalles» (none if the summary says it all). */
export function noticeText(message: string): { summary: string; details: string | null } {
  const text = message.trim();
  const [first, ...rest] = text.split("\n");
  const line = first.trim();
  const more = rest.join("\n").trim();
  if (line.length <= NOTICE_SUMMARY) return { summary: line, details: more || null };
  // A long first line: cut at a space, and all of it in the details.
  const cut = line.slice(0, NOTICE_SUMMARY - 1);
  const space = cut.lastIndexOf(" ");
  const summary = `${(space > NOTICE_SUMMARY / 2 ? cut.slice(0, space) : cut).trimEnd()}…`;
  return { summary, details: text };
}

/** Which notices close (their indexes, oldest first) so that at most
 * `shown` stay, given which of them `stay` (they need an answer, stay
 * until closed, or are being read): those never close for another, nor
 * does the newest, the last. */
export function noticesToClose(stay: readonly boolean[], shown = NOTICES_SHOWN): number[] {
  let over = stay.length - shown;
  const close: number[] = [];
  for (let index = 0; index < stay.length - 1 && over > 0; index++) {
    if (stay[index]) continue;
    close.push(index);
    over--;
  }
  return close;
}
