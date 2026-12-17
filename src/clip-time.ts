// How long a video lasts, as the badge and the viewer say it, apart from the
// page so it can be tested (`npm run test:web`).

/** «0:07», «12:03» or «1:02:03». A video that lasts less than a second says
 * «0:01», not «0:00»: it does last. What isn't a length (none, NaN,
 * infinite, as a stream whose length isn't known says) is «0:00». */
export function formatClipTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "0:00";
  const total = Math.max(1, Math.round(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
}

/** What the player says of the video it plays: its own length if it knows
 * it (a finite number above zero), else the one the service gave, else
 * none. */
export function playedLength(player: number, service: number | undefined): number | null {
  if (Number.isFinite(player) && player > 0) return player;
  return service != null && Number.isFinite(service) && service > 0 ? service : null;
}
