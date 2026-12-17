// Cómo se cuentan la calidad de una canción y lo que el backend no pudo leer
// (`npm run test:web`).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  formatSampleRate,
  parseTrackQuality,
  qualityLabel,
  qualitySummary,
} from "../../src/audio-quality.ts";

test("the backend's quality is read defensively, keeping unknown fields unknown", () => {
  const lossless = parseTrackQuality({
    format: "FLAC",
    codec: "FLAC",
    bits: 16,
    sample_rate: 44100,
    bitrate_kbps: 850,
    channels: 2,
    lossless: true,
  });
  assert.deepEqual(lossless, {
    format: "FLAC",
    codec: "FLAC",
    bits: 16,
    sample_rate: 44100,
    bitrate_kbps: 850,
    channels: 2,
    lossless: true,
  });
  assert.equal(parseTrackQuality(null), null);
  assert.equal(parseTrackQuality("mp3"), null);
  assert.equal(parseTrackQuality({ bits: 0, sample_rate: -1 }), null);
  const unknown = parseTrackQuality({ format: "Ogg", codec: "Vorbis", bits: null, sample_rate: 44100 });
  assert.equal(unknown?.bits, null);
  assert.equal(unknown?.bitrate_kbps, null);
  assert.equal(unknown?.lossless, null);
});

test("sampling rates use Spanish decimal commas and drop useless zeros", () => {
  assert.equal(formatSampleRate(44100), "44,1 kHz");
  assert.equal(formatSampleRate(48000), "48 kHz");
  assert.equal(formatSampleRate(22050), "22,05 kHz");
  assert.equal(formatSampleRate(null), null);
  assert.equal(formatSampleRate(0), null);
});

test("the summary shows format, codec, depth, rate and bitrate, with lossy and unknown said honestly", () => {
  assert.equal(
    qualitySummary({
      format: "MP3",
      codec: "MPEG-1 Layer III",
      bits: null,
      sample_rate: 44100,
      bitrate_kbps: 320,
      channels: 2,
      lossless: false,
    }),
    "MP3 · MPEG-1 Layer III · 44,1 kHz · sin bits · 320 kbps",
  );
  assert.equal(
    qualitySummary({
      format: "FLAC",
      codec: "FLAC",
      bits: 24,
      sample_rate: 96000,
      bitrate_kbps: 2300,
      channels: 2,
      lossless: true,
    }),
    "FLAC · 96 kHz · 24 bits · 2300 kbps",
  );
  assert.equal(
    qualitySummary({
      format: "Ogg",
      codec: "Vorbis",
      bits: null,
      sample_rate: 44100,
      bitrate_kbps: null,
      channels: 2,
      lossless: false,
    }),
    "Ogg · Vorbis · 44,1 kHz · sin bits · tasa de bits desconocida",
  );
  assert.equal(qualitySummary(null), "Calidad no disponible");
  assert.match(qualityLabel(null), /no disponible/);
  assert.match(
    qualityLabel({
      format: "MP3",
      codec: "MPEG-1 Layer III",
      bits: null,
      sample_rate: 44100,
      bitrate_kbps: 320,
      channels: 2,
      lossless: false,
    }),
    /Formato: MP3; códec: MPEG-1 Layer III; profundidad: sin bits \(con pérdida\); frecuencia de muestreo: 44,1 kHz; tasa de bits: 320 kbps/,
  );
});
