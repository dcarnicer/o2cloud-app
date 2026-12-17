// What Cúmulo sends to Last.fm while a song plays, apart from the page so
// it can be tested (`npm run test:web`): which track data Last.fm needs,
// when a scrobble is due (half the song or 4 minutes, only tracks longer
// than 30 seconds), and the «Escuchando ahora» / scrobble state of one play.

/** Last.fm only scrobbles tracks longer than this (seconds). */
export const SCROBBLE_MIN_SECONDS = 30;
/** A song is scrobbled after half its duration or this many seconds. */
export const SCROBBLE_AFTER_SECONDS = 4 * 60;

/** Track fields as `lastfm.rs`'s `TrackInfo` takes them. */
export interface LastfmTrack {
  artist: string;
  track: string;
  album?: string;
  track_number?: number;
  duration?: number;
}

/** The player's song fields this module reads (main.ts's `Track`). */
export interface TrackFields {
  name: string;
  title: string | null;
  artist: string | null;
  album: string | null;
  track: number | null;
  duration: number | null;
}

export interface LastfmPlayState {
  /** `playToken`: each play (or restart) of a song has its own. */
  token: number;
  announced: boolean;
  scrobbled: boolean;
}

function clean(value: string | null | undefined): string {
  return (value ?? "").trim();
}

/** Last.fm needs an artist and a title. The title is the tag or, as in the
 * player, the file name without its extension; missing optional tags are
 * left out rather than sent blank. `null` when there is no artist or title
 * to scrobble. */
export function lastfmTrack(source: TrackFields, audioDuration?: number | null): LastfmTrack | null {
  const artist = clean(source.artist);
  const title = clean(source.title) || clean(source.name).replace(/\.[^.]+$/, "").trim();
  if (!artist || !title) return null;
  const info: LastfmTrack = { artist, track: title };
  const album = clean(source.album);
  if (album) info.album = album;
  if (source.track != null && Number.isInteger(source.track) && source.track > 0) {
    info.track_number = source.track;
  }
  const duration =
    audioDuration != null && Number.isFinite(audioDuration) && audioDuration > 0
      ? audioDuration
      : source.duration;
  if (duration != null && Number.isFinite(duration) && duration > 0) {
    info.duration = Math.round(duration);
  }
  return info;
}

/** Seconds of playback after which Last.fm wants the scrobble, or `null`
 * for a track Last.fm doesn't scrobble (30 s or shorter, or unknown length). */
export function scrobbleThreshold(duration: number | null | undefined): number | null {
  if (duration == null || !Number.isFinite(duration) || duration <= SCROBBLE_MIN_SECONDS) return null;
  return Math.min(duration / 2, SCROBBLE_AFTER_SECONDS);
}

/** Whether `elapsed` seconds into a song of `duration` seconds is enough to
 * scrobble it. */
export function scrobbleDue(elapsed: number, duration: number | null | undefined): boolean {
  if (!Number.isFinite(elapsed) || elapsed < 0) return false;
  const threshold = scrobbleThreshold(duration);
  return threshold != null && elapsed >= threshold;
}

/** A song starts playing (loaded, restarted, or the next one): nothing sent
 * for this play yet. */
export function lastfmStart(token: number): LastfmPlayState {
  return { token, announced: false, scrobbled: false };
}

/** «Escuchando ahora» is due once per play, when it actually starts
 * playing; pausing and resuming doesn't send it again. `null` if not due. */
export function lastfmNowPlaying(state: LastfmPlayState | null, token: number): LastfmPlayState | null {
  if (!state || state.token !== token || state.announced) return null;
  return { ...state, announced: true };
}

/** The scrobble is due once per play, when the song passes the threshold;
 * seeking or resuming later doesn't scrobble it twice. `null` if not due. */
export function lastfmScrobble(
  state: LastfmPlayState | null,
  token: number,
  elapsed: number,
  duration: number | null | undefined,
): LastfmPlayState | null {
  if (!state || state.token !== token || state.scrobbled) return null;
  if (!scrobbleDue(elapsed, duration)) return null;
  return { ...state, scrobbled: true };
}
