// Imágenes y audio sintéticos, generados aquí: nada sale de la red.
//
// - PNG pequeños (degradados con «colinas») para las miniaturas de Fotos,
//   que la app recibe en base64 (`photos_thumbnail`).
// - Un WAV de silencio para el reproductor de música: lo sirve
//   `page.route` en una URL inventada, como el enlace firmado de O2.

import { crc32, deflateSync } from "node:zlib";

/** Generador pseudoaleatorio con semilla (mulberry32): mismas capturas cada vez. */
export function seeded(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function hsl(h, s, l) {
  s /= 100;
  l /= 100;
  const k = (n) => (n + h / 30) % 12;
  const a = s * Math.min(l, 1 - l);
  const f = (n) => l - a * Math.max(-1, Math.min(k(n) - 3, Math.min(9 - k(n), 1)));
  return [Math.round(f(0) * 255), Math.round(f(8) * 255), Math.round(f(4) * 255)];
}

function chunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body) >>> 0);
  return Buffer.concat([length, body, crc]);
}

/** Codifica RGB (3 bytes por píxel) como PNG. */
export function encodePng(width, height, rgb) {
  const raw = Buffer.alloc((width * 3 + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (width * 3 + 1)] = 0;
    rgb.copy(raw, y * (width * 3 + 1) + 1, y * width * 3, (y + 1) * width * 3);
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bits por canal
  header[9] = 2; // RGB
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** Un «paisaje» de 64×64: cielo en degradado, sol y dos colinas. */
export function scenePng(seed, size = 64) {
  const rnd = seeded(seed);
  const hue = Math.floor(rnd() * 360);
  const sky1 = hsl(hue, 70, 78);
  const sky2 = hsl((hue + 40) % 360, 60, 58);
  const hill1 = hsl((hue + 150) % 360, 38, 42);
  const hill2 = hsl((hue + 170) % 360, 45, 30);
  const sun = hsl((hue + 20) % 360, 90, 88);
  const sx = 0.2 + rnd() * 0.6;
  const sy = 0.2 + rnd() * 0.2;
  const p1 = rnd() * Math.PI * 2;
  const p2 = rnd() * Math.PI * 2;
  const rgb = Buffer.alloc(size * size * 3);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const u = x / size;
      const v = y / size;
      const h1 = 0.62 + 0.08 * Math.sin(u * 5 + p1);
      const h2 = 0.78 + 0.06 * Math.sin(u * 8 + p2);
      let c;
      if (v > h2) c = hill2;
      else if (v > h1) c = hill1;
      else if ((u - sx) ** 2 + (v - sy) ** 2 < 0.012) c = sun;
      else c = sky1.map((a, i) => Math.round(a + (sky2[i] - a) * v));
      const at = (y * size + x) * 3;
      rgb[at] = c[0];
      rgb[at + 1] = c[1];
      rgb[at + 2] = c[2];
    }
  }
  return encodePng(size, size, rgb);
}

/**
 * Tesela de relleno del mapa (256×256): papel claro con una cuadrícula. Sustituye
 * a las de OpenStreetMap para que las capturas no dependan de la red ni de los
 * cambios del mapa (todas las teselas son la misma).
 */
export function placeholderTile(size = 256) {
  const paper = [238, 240, 234];
  const grid = [226, 229, 221];
  const edge = [212, 216, 206];
  const rgb = Buffer.alloc(size * size * 3);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const c = x === 0 || y === 0 ? edge : x % 32 === 0 || y % 32 === 0 ? grid : paper;
      rgb.set(c, (y * size + x) * 3);
    }
  }
  return encodePng(size, size, rgb);
}

/** WAV de silencio (8 kHz, 8 bits, mono) de `seconds` segundos. */
export function silentWav(seconds) {
  const rate = 8000;
  const samples = Math.round(seconds * rate);
  const header = Buffer.alloc(44);
  header.write("RIFF", 0, "ascii");
  header.writeUInt32LE(36 + samples, 4);
  header.write("WAVE", 8, "ascii");
  header.write("fmt ", 12, "ascii");
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20); // PCM
  header.writeUInt16LE(1, 22); // mono
  header.writeUInt32LE(rate, 24);
  header.writeUInt32LE(rate, 28);
  header.writeUInt16LE(1, 32);
  header.writeUInt16LE(8, 34);
  header.write("data", 36, "ascii");
  header.writeUInt32LE(samples, 40);
  return Buffer.concat([header, Buffer.alloc(samples, 128)]);
}

/** A WAV of `seconds` of a 440 Hz tone (8 kHz, 8 bits, mono): for the
 * scenarios that look at the spectrum (`config.tone`). */
export function toneWav(seconds) {
  const wav = silentWav(seconds);
  for (let i = 44; i < wav.length; i++) {
    wav[i] = 128 + Math.round(90 * Math.sin((2 * Math.PI * 440 * (i - 44)) / 8000));
  }
  return wav;
}
