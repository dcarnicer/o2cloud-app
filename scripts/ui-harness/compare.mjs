#!/usr/bin/env node
// Compara dos carpetas de capturas píxel a píxel (las de capture.mjs).
//
//   node scripts/ui-harness/compare.mjs <base> <nuevas> [--threshold 0] [--color 0.1]
//        [--include-aa] [--partial] [--exclude patrón[,patrón…]] [--report <carpeta>]
//
// Empareja los PNG por nombre. De cada par con diferencias deja una imagen
// «base | nueva | diferencias» y escribe informe.md e informe.json en
// <nuevas>/comparacion/ (o --report). Sale con código 1 si alguna captura cambia
// más que el umbral o falta en <nuevas>; con 2 si los argumentos están mal.

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";

// ---------- Argumentos ----------

function usage(message) {
  if (message) console.error(message);
  console.error(readFileSync(fileURLToPath(import.meta.url), "utf8").split("\n").slice(1, 6).join("\n"));
  process.exit(2);
}

function parseArgs(argv) {
  const args = { dirs: [], threshold: 0, color: 0.1, includeAA: false, partial: false, exclude: [], report: null };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const value = () => {
      const next = argv[++i];
      if (next === undefined) usage(`Falta el valor de ${arg}`);
      return next;
    };
    if (arg === "--threshold") args.threshold = Number(value());
    else if (arg === "--color") args.color = Number(value());
    else if (arg === "--include-aa") args.includeAA = true;
    else if (arg === "--partial") args.partial = true;
    else if (arg === "--exclude") args.exclude.push(...value().split(",").map((s) => s.trim()).filter(Boolean));
    else if (arg === "--report") args.report = value();
    else if (arg === "--help" || arg === "-h") usage();
    else if (arg.startsWith("--")) usage(`Argumento desconocido: ${arg}`);
    else args.dirs.push(arg);
  }
  if (args.dirs.length !== 2) usage("Hacen falta dos carpetas: <base> <nuevas>.");
  if (!(args.threshold >= 0 && args.threshold <= 100)) usage("--threshold es un porcentaje entre 0 y 100.");
  if (!(args.color >= 0 && args.color <= 1)) usage("--color va de 0 a 1.");
  for (const dir of args.dirs) if (!existsSync(dir)) usage(`No existe ${dir}`);
  return args;
}

const args = parseArgs(process.argv.slice(2));
const BASE = resolve(args.dirs[0]);
const NEW = resolve(args.dirs[1]);
const REPORT = resolve(args.report ?? join(NEW, "comparacion"));

// ---------- Imágenes ----------

const readPng = (path) => PNG.sync.read(readFileSync(path));
const pngs = (dir) => readdirSync(dir).filter((f) => f.endsWith(".png")).sort();

/** Un patrón de --exclude: con `*` como comodín, o parte del nombre. */
function excluded(file) {
  return args.exclude.find((pattern) => {
    if (!pattern.includes("*")) return file.includes(pattern);
    const re = new RegExp(`^${pattern.split("*").map((s) => s.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join(".*")}$`);
    return re.test(file);
  });
}

/** «base | nueva | diferencias» en una sola imagen, separadas por 8 px grises. */
function triptych(a, b, diff) {
  const gap = 8;
  const panels = [a, b, diff].filter(Boolean);
  const width = panels.reduce((sum, p) => sum + p.width, 0) + gap * (panels.length - 1);
  const height = Math.max(...panels.map((p) => p.height));
  const out = new PNG({ width, height });
  out.data.fill(0x80);
  let x0 = 0;
  for (const panel of panels) {
    for (let y = 0; y < panel.height; y++) {
      panel.data.copy(out.data, (y * width + x0) * 4, y * panel.width * 4, (y + 1) * panel.width * 4);
    }
    x0 += panel.width + gap;
  }
  return out;
}

function compare(file) {
  const a = readPng(join(BASE, file));
  const b = readPng(join(NEW, file));
  if (a.width !== b.width || a.height !== b.height) {
    return { file, pixels: null, percent: 100, box: null, size: `${a.width}×${a.height} → ${b.width}×${b.height}`, image: triptych(a, b, null) };
  }
  const { width, height } = a;
  const options = { threshold: args.color, includeAA: args.includeAA };
  const mask = new PNG({ width, height });
  const pixels = pixelmatch(a.data, b.data, mask.data, width, height, { ...options, diffMask: true, aaColor: [0, 0, 0] });
  if (!pixels) return { file, pixels: 0, percent: 0 };
  // La zona que cambia: el rectángulo que encierra los píxeles distintos (rojos en la máscara).
  let [x1, y1, x2, y2] = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const o = (y * width + x) * 4;
      if (mask.data[o + 3] && mask.data[o] === 255 && mask.data[o + 1] === 0) {
        if (x < x1) x1 = x;
        if (x > x2) x2 = x;
        if (y < y1) y1 = y;
        if (y > y2) y2 = y;
      }
    }
  }
  const diff = new PNG({ width, height });
  pixelmatch(a.data, b.data, diff.data, width, height, { ...options, alpha: 0.25 });
  return {
    file,
    pixels,
    percent: (pixels / (width * height)) * 100,
    box: { x: x1, y: y1, width: x2 - x1 + 1, height: y2 - y1 + 1 },
    image: triptych(a, b, diff),
  };
}

// ---------- Informe ----------

const pct = (n) => `${n < 0.01 && n > 0 ? n.toFixed(4) : n.toFixed(2)} %`.replace(".", ",");
const link = (path) => relative(REPORT, path).split("\\").join("/");
/** Ruta relativa a la carpeta actual si está dentro; si no, absoluta. */
const shown = (path) => {
  const rel = relative(process.cwd(), path);
  return rel.startsWith("..") ? path : rel || ".";
};

function writeReport(result) {
  const { changed, below, missing, added, skipped, same } = result;
  const lines = [
    "# Comparación de capturas",
    "",
    `- Base: \`${shown(BASE)}\` (${result.baseCount} capturas)`,
    `- Nuevas: \`${shown(NEW)}\` (${result.newCount} capturas)`,
    `- Umbral: ${pct(args.threshold)} de píxeles distintos por captura · sensibilidad de color ${args.color}` +
      ` · antialias ${args.includeAA ? "contado" : "no contado"}${args.partial ? " · parcial (solo las que hay en «nuevas»)" : ""}`,
    `- Fecha: ${result.generated}`,
    "",
    result.ok
      ? `**Sin cambios**: ${same.length} iguales${below.length ? `, ${below.length} por debajo del umbral` : ""}.`
      : `**Hay cambios**: ${changed.length} cambiadas, ${missing.length} faltan (${same.length} iguales).`,
    "",
  ];
  const table = (title, rows) => {
    lines.push(`## ${title} (${rows.length})`, "");
    if (!rows.length) return lines.push("Ninguna.", "");
    lines.push("| Captura | Píxeles distintos | % | Zona (x, y, ancho × alto) | Base · nueva · diferencias |", "| --- | ---: | ---: | --- | --- |");
    for (const r of rows) {
      const zone = r.size ? `tamaño ${r.size}` : `${r.box.x}, ${r.box.y}, ${r.box.width} × ${r.box.height}`;
      lines.push(
        `| [${r.file}](${link(join(NEW, r.file))}) | ${r.pixels ?? "—"} | ${pct(r.percent)} | ${zone} | [${r.file}](${link(join(REPORT, r.file))}) |`,
      );
    }
    lines.push("");
  };
  table("Cambiadas", changed);
  if (args.threshold > 0) table("Por debajo del umbral", below);
  lines.push(`## Faltan en «nuevas» (${missing.length})`, "", ...(missing.length ? missing.map((f) => `- [${f}](${link(join(BASE, f))})`) : ["Ninguna."]), "");
  lines.push(
    `## Sin base (${added.length})`,
    "",
    ...(added.length ? added.map((f) => `- [${f}](${link(join(NEW, f))})${f.includes("-ERROR") ? " — el escenario falló" : ""}`) : ["Ninguna."]),
    "",
  );
  if (skipped.length) {
    lines.push(`## Excluidas (${skipped.length})`, "", ...skipped.map((s) => `- ${s.file} (--exclude ${s.pattern})`), "");
  }
  writeFileSync(join(REPORT, "informe.md"), lines.join("\n"));
  const strip = ({ image, ...rest }) => rest;
  writeFileSync(
    join(REPORT, "informe.json"),
    `${JSON.stringify(
      {
        generated: result.generated,
        base: BASE,
        nuevas: NEW,
        options: { threshold: args.threshold, color: args.color, includeAA: args.includeAA, partial: args.partial, exclude: args.exclude },
        ok: result.ok,
        summary: { iguales: same.length, bajoUmbral: below.length, cambiadas: changed.length, faltan: missing.length, sinBase: added.length, excluidas: skipped.length },
        changed: changed.map(strip),
        below: below.map(strip),
        missing,
        added,
        excluded: skipped,
      },
      null,
      2,
    )}\n`,
  );
}

// ---------- Principal ----------

function main() {
  const baseFiles = pngs(BASE).filter((f) => !f.includes("-ERROR"));
  const newFiles = pngs(NEW);
  const newSet = new Set(newFiles);
  const baseSet = new Set(baseFiles);
  const skipped = [];
  const keep = (file) => {
    const pattern = excluded(file);
    if (pattern && !skipped.some((s) => s.file === file)) skipped.push({ file, pattern });
    return !pattern;
  };
  const both = baseFiles.filter((f) => newSet.has(f) && keep(f));
  const missing = args.partial ? [] : baseFiles.filter((f) => !newSet.has(f) && keep(f));
  const added = newFiles.filter((f) => !baseSet.has(f) && keep(f));

  // El informe anterior, fuera: solo quedan las diferencias de esta comparación.
  if (existsSync(REPORT)) {
    for (const file of readdirSync(REPORT)) if (file.endsWith(".png") || file.startsWith("informe.")) rmSync(join(REPORT, file));
  }
  mkdirSync(REPORT, { recursive: true });

  const changed = [];
  const below = [];
  const same = [];
  for (const file of both) {
    const r = compare(file);
    if (!r.pixels && r.pixels !== null) {
      same.push(file);
      continue;
    }
    const over = r.pixels === null || r.percent > args.threshold;
    (over ? changed : below).push(r);
    r.image && writeFileSync(join(REPORT, file), PNG.sync.write(r.image));
    process.stdout.write(`  ${over ? "≠" : "≈"} ${file}  ${r.size ? `tamaño ${r.size}` : `${r.pixels} px (${pct(r.percent)})`}\n`);
  }
  const ok = !changed.length && !missing.length;
  const result = {
    generated: new Date().toISOString().slice(0, 16).replace("T", " "),
    baseCount: baseFiles.length,
    newCount: newFiles.length,
    changed,
    below,
    missing,
    added,
    skipped,
    same,
    ok,
  };
  writeReport(result);
  for (const f of missing) console.log(`  ✗ falta ${f}`);
  for (const f of added) console.log(`  + sin base ${f}`);
  console.log(
    `\n${both.length} comparadas: ${same.length} iguales, ${changed.length} cambiadas` +
      (below.length ? `, ${below.length} por debajo del umbral` : "") +
      `; ${missing.length} faltan, ${added.length} sin base${skipped.length ? `, ${skipped.length} excluidas` : ""}.` +
      `\nInforme: ${shown(join(REPORT, "informe.md"))}`,
  );
  if (!ok) process.exitCode = 1;
}

main();
