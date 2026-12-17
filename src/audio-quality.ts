// What a song's headers say, formatted for the player and tested with
// `npm run test:web`. The backend reads the headers (`audio_meta.rs`);
// nothing here guesses from the file extension.

export interface TrackQuality {
  format: string | null;
  codec: string | null;
  bits: number | null;
  sample_rate: number | null;
  bitrate_kbps: number | null;
  channels: number | null;
  lossless: boolean | null;
}

function optionalString(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function optionalPositive(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : null;
}

/** Read the backend's answer defensively: anything missing is `null`, never
 * filled in from the extension. */
export function parseTrackQuality(raw: unknown): TrackQuality | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const value = raw as Record<string, unknown>;
  const quality: TrackQuality = {
    format: optionalString(value.format),
    codec: optionalString(value.codec),
    bits: optionalPositive(value.bits),
    sample_rate: optionalPositive(value.sample_rate),
    bitrate_kbps: optionalPositive(value.bitrate_kbps),
    channels: optionalPositive(value.channels),
    lossless: typeof value.lossless === "boolean" ? value.lossless : null,
  };
  if (Object.values(quality).every((field) => field === null)) return null;
  return quality;
}

/** 44100 → «44,1 kHz»; 48000 → «48 kHz»; 22050 → «22,05 kHz». */
export function formatSampleRate(hz: number | null): string | null {
  if (hz == null || !Number.isFinite(hz) || hz <= 0) return null;
  const kHz = hz / 1000;
  const fixed = kHz.toFixed(2).replace(/0+$/, "").replace(/\.$/, "");
  return `${fixed.replace(".", ",")} kHz`;
}

function bitDepthText(quality: TrackQuality): string {
  if (quality.bits != null) return `${quality.bits} bits`;
  if (quality.lossless === false) return "sin bits (con pérdida)";
  return "profundidad desconocida";
}

/** The visible line in the player: format, codec, bit depth, sampling rate
 * and bitrate, each shown (or honestly marked unknown). */
export function qualitySummary(quality: TrackQuality | null): string {
  if (!quality) return "Calidad no disponible";
  const parts: string[] = [];
  if (quality.format) {
    parts.push(quality.codec && quality.codec.toLowerCase() !== quality.format.toLowerCase()
      ? `${quality.format} · ${quality.codec}`
      : quality.format);
  } else if (quality.codec) {
    parts.push(`formato desconocido · ${quality.codec}`);
  } else {
    parts.push("formato desconocido");
  }
  const rate = formatSampleRate(quality.sample_rate);
  parts.push(rate ?? "frecuencia desconocida");
  if (quality.bits != null) parts.push(`${quality.bits} bits`);
  else if (quality.lossless === false) parts.push("sin bits");
  else parts.push("profundidad desconocida");
  parts.push(quality.bitrate_kbps != null ? `${quality.bitrate_kbps} kbps` : "tasa de bits desconocida");
  return parts.join(" · ");
}

/** The same, worded for a screen reader and the `title` tooltip. */
export function qualityLabel(quality: TrackQuality | null): string {
  if (!quality) return "Calidad del archivo no disponible";
  const rate = formatSampleRate(quality.sample_rate);
  return [
    `Formato: ${quality.format ?? "desconocido"}`,
    `códec: ${quality.codec ?? "desconocido"}`,
    `profundidad: ${bitDepthText(quality)}`,
    `frecuencia de muestreo: ${rate ?? "desconocida"}`,
    `tasa de bits: ${quality.bitrate_kbps != null ? `${quality.bitrate_kbps} kbps` : "desconocida"}`,
  ].join("; ");
}
