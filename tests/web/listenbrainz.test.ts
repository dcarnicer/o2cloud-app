// What the player sends to ListenBrainz and when (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  LISTEN_AFTER_SECONDS,
  listenDue,
  listenedAt,
  listenNowPlaying,
  listenStart,
  listenSubmit,
  listenThreshold,
  listenTrack,
} from "../../src/listenbrainz.ts";

// ---------- Track data ----------

const fields = {
  name: "azotea.mp3",
  title: "Azotea",
  artist: "Banda Sintética",
  album: "Luces de ciudad",
  track: 4,
  duration: 215.4,
};

test("a song with tags sends artist, title, album, number and duration", () => {
  assert.deepEqual(listenTrack(fields), {
    artist: "Banda Sintética",
    track: "Azotea",
    album: "Luces de ciudad",
    track_number: 4,
    duration: 215,
  });
});

test("without a title tag the file name (without extension) is the title", () => {
  const track = listenTrack({ ...fields, title: null, name: "Mi canción (en directo).flac" });
  assert.equal(track?.track, "Mi canción (en directo)");
});

test("blank optional tags are left out and the audio duration wins", () => {
  const track = listenTrack({ ...fields, album: "   ", track: null, duration: null }, 301.6);
  assert.deepEqual(track, { artist: "Banda Sintética", track: "Azotea", duration: 302 });
  // Without an audio duration the tag's is used; zero and blank are dropped.
  assert.equal(listenTrack({ ...fields, duration: 0 }, null)?.duration, undefined);
  assert.equal(listenTrack({ ...fields, duration: null }, null)?.duration, undefined);
  assert.equal(listenTrack({ ...fields, duration: 215.4 }, null)?.duration, 215);
  // A stream's endless duration doesn't count as one.
  assert.equal(listenTrack({ ...fields, duration: null }, Number.POSITIVE_INFINITY)?.duration, undefined);
});

test("a song without artist or title can't be submitted", () => {
  assert.equal(listenTrack({ ...fields, artist: null }), null);
  assert.equal(listenTrack({ ...fields, artist: "   " }), null);
  assert.equal(listenTrack({ ...fields, title: " ", name: "  " }), null);
});

// ---------- When a listen is due ----------

test("the threshold is half the song or four minutes, whichever is lower", () => {
  assert.equal(LISTEN_AFTER_SECONDS, 240);
  assert.equal(listenThreshold(30), 15);
  assert.equal(listenThreshold(12), 6);
  assert.equal(listenThreshold(200), 100);
  assert.equal(listenThreshold(480), 240);
  assert.equal(listenThreshold(600), 240);
  assert.equal(listenDue(99.9, 200), false);
  assert.equal(listenDue(100, 200), true);
  assert.equal(listenDue(239.9, 600), false);
  assert.equal(listenDue(240, 600), true);
  assert.equal(listenDue(-1, 200), false);
  assert.equal(listenDue(Number.NaN, 200), false);
});

test("short songs count too: there is no minimum length", () => {
  assert.equal(listenDue(5.9, 12), false);
  assert.equal(listenDue(6, 12), true);
});

test("with an unknown length the listen is due at four minutes", () => {
  for (const unknown of [null, undefined, 0, -3, Number.NaN, Number.POSITIVE_INFINITY]) {
    assert.equal(listenThreshold(unknown), 240);
    assert.equal(listenDue(239, unknown), false);
    assert.equal(listenDue(240, unknown), true);
  }
});

// ---------- One play: «Escuchando ahora» and the listen ----------

test("now playing is sent once at start and not again after a pause", () => {
  const token = 7;
  let state = listenStart(token);
  assert.equal(state.startedAt, null);
  const announced = listenNowPlaying(state, token, 1_800_000_000);
  assert.ok(announced);
  state = announced;
  assert.equal(state.announced, true);
  assert.equal(state.startedAt, 1_800_000_000);
  // Playing again after pause/resume, or another event of the same token.
  assert.equal(listenNowPlaying(state, token, 1_800_000_100), null);
  // A new song (another token) hasn't announced yet.
  assert.equal(listenNowPlaying(state, token + 1, 1_800_000_100), null);
  assert.equal(listenNowPlaying(null, token, 1_800_000_100), null);
});

test("the listen is submitted once when the threshold is crossed", () => {
  const token = 3;
  let state = listenStart(token);
  assert.equal(listenSubmit(state, token, 10, 200), null);
  const submitted = listenSubmit(state, token, 100, 200);
  assert.ok(submitted);
  state = submitted;
  assert.equal(state.submitted, true);
  // Time goes on, or the seek bar moves: never twice in the same play.
  assert.equal(listenSubmit(state, token, 150, 200), null);
  assert.equal(listenSubmit(state, token, 199, 200), null);
  // Another play of the same song (repeat, previous/next) is a new token.
  assert.equal(listenSubmit(state, token + 1, 150, 200), null);
  const replay = listenStart(token + 1);
  assert.ok(listenSubmit(replay, token + 1, 100, 200));
});

test("an unknown-length song is submitted at four minutes, not before", () => {
  const token = 1;
  const state = listenStart(token);
  assert.equal(listenSubmit(state, token, 200, null), null);
  assert.ok(listenSubmit(state, token, 240, null));
  assert.equal(listenSubmit(null, token, 300, 600), null);
});

test("announcing now playing and submitting are independent", () => {
  const token = 9;
  let state = listenStart(token);
  // Due without a play event (shouldn't happen, but it doesn't depend on
  // now playing).
  state = listenSubmit(state, token, 300, 600) ?? state;
  assert.equal(state.submitted, true);
  const announced = listenNowPlaying(state, token, 1_800_000_000);
  assert.ok(announced);
  assert.equal(announced.announced, true);
  assert.equal(announced.submitted, true);
});

test("listened_at is when the play started, or worked out from the position", () => {
  const now = 1_800_000_500;
  const started = listenNowPlaying(listenStart(1), 1, 1_800_000_000);
  assert.ok(started);
  assert.equal(listenedAt(started, 130, now), 1_800_000_000);
  // Never announced: the position says how long ago it started.
  assert.equal(listenedAt(listenStart(2), 130.4, now), 1_800_000_370);
  assert.equal(listenedAt(listenStart(2), Number.NaN, now), now);
});
