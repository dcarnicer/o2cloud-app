#!/usr/bin/env node
// Renders y hojas de contactos de los conceptos del icono, con el Playwright del arnés y el
// Chrome del sistema (sin red), y sips de macOS para reducir:
//
//   node design/icono/herramientas/hojas.mjs
//
// 1. Cada SVG de concepto → png/<id>-1024.png (lienzo transparente, cuadrícula de macOS),
//    png/<id>-sin-margen-1024.png (el cuerpo a sangre y sin sombra, para Windows) y
//    png/<id>-ios-1024.png (a sangre y cuadrado, sin esquinas ni transparencia: iOS las
//    recorta él).
// 2. Reduce el PNG de 1024 a 256, 128, 64, 32 y 16 con sips, como se reduce al generar el
//    .icns (`tauri icon` parte del mismo PNG): lo que se ve en las hojas es lo que vería macOS,
//    no el SVG pintado a cada tamaño.
// 3. Hojas de contactos en hojas/: una por concepto y una comparativa. Se capturan a 1× para
//    que cada píxel de las reducciones sea un píxel de la hoja.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { ACENTOS, ACENTO_DE, coma, contraste } from "./contraste.mjs";
import { squircle } from "./squircle.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..");
const PNG = join(ROOT, "png");
const HOJAS = join(ROOT, "hojas");
const require = createRequire(join(HERE, "..", "..", "..", "scripts", "ui-harness", "package.json"));
const { chromium } = require("playwright-core");

const CONCEPTOS = [
  {
    id: "a-nube",
    letra: "A",
    nombre: "Nube",
    idea: "Un cúmulo de buen tiempo, alto y con volumen, sobre un cielo azul: la nube, sin más.",
    marca: "marca-a.svg",
  },
  {
    id: "b-monton",
    letra: "B",
    nombre: "Montón",
    idea: "Tres piezas blandas echadas una encima de otra cuyo contorno es un cúmulo: «cúmulo» como montón de lo que guardas.",
    marca: "marca-b.svg",
  },
  {
    id: "c-ventana",
    letra: "C",
    nombre: "Ventana",
    idea: "Un hueco con forma de nube en una placa clara y, a través de él, una foto: la nube es donde están tus fotos.",
    marca: "marca-c.svg",
  },
];

const ESCALAS = [256, 128, 64, 32, 16];
const ESCALAS_WIN = [48, 32, 24, 16];
const FONDOS = {
  claro: {
    nombre: "Escritorio claro",
    fondo: "linear-gradient(160deg, #dbe5f3 0%, #f1ebe4 55%, #e6e0f0 100%)",
    texto: "#1d1d1f",
    secundario: "#55555a",
    dock: "background: rgba(255,255,255,.38); border: 1px solid rgba(255,255,255,.6); box-shadow: 0 8px 30px rgba(0,0,0,.12);",
    punto: "#1d1d1f",
  },
  oscuro: {
    nombre: "Escritorio oscuro",
    fondo: "linear-gradient(160deg, #18202f 0%, #251f2b 55%, #12161d 100%)",
    texto: "#ebebed",
    secundario: "#a1a1a6",
    dock: "background: rgba(40,40,44,.55); border: 1px solid rgba(255,255,255,.14); box-shadow: 0 8px 30px rgba(0,0,0,.35);",
    punto: "#ebebed",
  },
};

mkdirSync(PNG, { recursive: true });
mkdirSync(HOJAS, { recursive: true });
const TMP = mkdtempSync(join(tmpdir(), "cumulo-icono-"));

const leer = (f) => readFileSync(join(ROOT, f), "utf8");
const datos = (buf, tipo) => `data:${tipo};base64,${Buffer.from(buf).toString("base64")}`;
const pngDatos = (ruta) => datos(readFileSync(ruta), "image/png");

/** El mismo SVG con el cuerpo a sangre: viewBox recortado al cuerpo y sin la sombra. */
function sinMargen(svg) {
  return svg
    .replace('viewBox="0 0 1024 1024"', 'viewBox="100 100 824 824"')
    .replace(/(<svg[^>]*>)/, "$1<style>#sombra{display:none}</style>");
}

/** Para iOS: a sangre y además sin el recorte de las esquinas, que pone el sistema. Un
 * icono de iOS no lleva transparencia: se pinta sobre blanco. */
function paraIos(svg) {
  const sinRecorte = sinMargen(svg).replace('<g id="icono" clip-path="url(#recorte)">', '<g id="icono">');
  if (sinRecorte === sinMargen(svg)) throw new Error("el SVG no tiene el recorte del cuerpo donde se esperaba");
  return sinRecorte;
}

const browser = await chromium.launch({ channel: "chrome", headless: true });
try {
  // 1. Renders a 1024 ------------------------------------------------------------------
  const render = async (svg, salida, opaco = false) => {
    const page = await browser.newPage({ viewport: { width: 1024, height: 1024 }, deviceScaleFactor: 1 });
    await page.setContent(
      `<style>html,body{margin:0;background:${opaco ? "#fff" : "transparent"}}</style><img src="${datos(svg, "image/svg+xml")}" width="1024" height="1024" style="display:block">`,
    );
    await page.waitForFunction(() => document.images[0].complete);
    await page.screenshot({ path: salida, omitBackground: !opaco });
    await page.close();
  };
  for (const c of CONCEPTOS) {
    const svg = leer(`${c.id}.svg`);
    c.png = join(PNG, `${c.id}-1024.png`);
    c.pngSinMargen = join(PNG, `${c.id}-sin-margen-1024.png`);
    await render(svg, c.png);
    await render(sinMargen(svg), c.pngSinMargen);
    await render(paraIos(svg), join(PNG, `${c.id}-ios-1024.png`), true);
    // 2. Reducciones con sips (ImageIO de macOS)
    c.escalas = {};
    for (const n of ESCALAS) {
      const out = join(TMP, `${c.id}-${n}.png`);
      execFileSync("sips", ["-z", String(n), String(n), c.png, "--out", out], { stdio: "ignore" });
      c.escalas[n] = pngDatos(out);
    }
    c.escalasWin = {};
    for (const n of ESCALAS_WIN) {
      const out = join(TMP, `${c.id}-win-${n}.png`);
      execFileSync("sips", ["-z", String(n), String(n), c.pngSinMargen, "--out", out], { stdio: "ignore" });
      c.escalasWin[n] = pngDatos(out);
    }
    c.d1024 = pngDatos(c.png);
    c.marcaSvg = leer(c.marca).replace(/<title>.*?<\/title>/s, "").replace(/<!--.*?-->/gs, "");
    console.log(`✓ png/${c.id}-1024.png · png/${c.id}-sin-margen-1024.png · png/${c.id}-ios-1024.png`);
  }

  // 3. Hojas -------------------------------------------------------------------------------
  const hoja = async (html, ancho, salida) => {
    const page = await browser.newPage({ viewport: { width: ancho, height: 800 }, deviceScaleFactor: 1 });
    await page.setContent(html);
    await page.evaluate(() => Promise.all([...document.images].map((i) => i.decode())));
    await page.screenshot({ path: salida, fullPage: true });
    await page.close();
    console.log(`✓ ${salida.slice(ROOT.length + 1)}`);
  };

  for (const c of CONCEPTOS) await hoja(hojaConcepto(c), 2264, join(HOJAS, `${c.id}.png`));
  await hoja(hojaComparativa(), 3368, join(HOJAS, "comparativa.png"));
} finally {
  await browser.close();
  rmSync(TMP, { recursive: true, force: true });
}

// --- Piezas de las hojas ---------------------------------------------------------------------

function css() {
  return `<style>
  * { box-sizing: border-box; }
  body { margin: 0; padding: 40px; background: #f5f5f7; color: #1d1d1f;
         font: 15px/1.4 -apple-system, BlinkMacSystemFont, "Helvetica Neue", sans-serif; }
  h1 { font-size: 30px; margin: 0 0 4px; font-weight: 700; }
  h2 { font-size: 19px; margin: 0 0 14px; font-weight: 600; }
  .idea { margin: 0 0 28px; color: #55555a; font-size: 17px; }
  .fila { display: flex; gap: 24px; align-items: flex-start; }
  .panel { border-radius: 14px; padding: 28px; }
  .etq { font-size: 12px; text-align: center; margin-top: 6px; font-variant-numeric: tabular-nums; }
  .escalera { display: flex; gap: 36px; align-items: flex-end; flex-wrap: wrap; }
  .escalera img { display: block; margin: 0 auto; }
  .lupa img { image-rendering: pixelated; display: block; margin: 0 auto; }
  .dock { display: inline-flex; gap: 10px; padding: 8px 10px 10px; border-radius: 22px;
          backdrop-filter: blur(20px); align-items: flex-end; }
  .dock .app { position: relative; width: 64px; height: 64px; }
  .dock .app img, .dock .app svg { display: block; width: 64px; height: 64px; }
  .dock .app.abierta::after { content: ""; position: absolute; left: 30px; bottom: -7px; width: 4px;
          height: 4px; border-radius: 50%; background: var(--punto); }
  .seccion { background: #fff; border-radius: 14px; padding: 28px; margin-top: 24px; }
  .nota { font-size: 13px; color: #55555a; margin: 10px 0 0; }
  .marcas { display: flex; gap: 24px; flex-wrap: wrap; }
  .sup { border-radius: 10px; padding: 18px 20px; display: flex; gap: 22px; align-items: center; }
  .sup svg { display: block; }
  .acerca { border-radius: 12px; width: 300px; padding: 22px; text-align: center;
            box-shadow: 0 10px 40px rgba(0,0,0,.18), 0 0 0 .5px rgba(0,0,0,.2); }
  .acerca b { display: block; font-size: 18px; margin-top: 6px; }
  .acerca small { display: block; font-size: 12px; margin-top: 2px; }
  .login { border-radius: 12px; width: 300px; padding: 22px;
           box-shadow: 0 10px 40px rgba(0,0,0,.18), 0 0 0 .5px rgba(0,0,0,.2); }
  .login .cab { display: flex; gap: 10px; align-items: center; font-size: 22px; font-weight: 700; }
  .login p { margin: 8px 0 14px; font-size: 13px; }
  .login .btn { border-radius: 6px; padding: 5px 0; text-align: center; color: #fff; font-size: 13px; font-weight: 500; }
  .ui { border-radius: 10px; overflow: hidden; width: 340px; font-size: 13px; }
  .ui .r { height: 28px; display: flex; align-items: center; gap: 8px; padding: 0 12px; }
  .ui .r span:last-child { margin-left: auto; font-variant-numeric: tabular-nums; }
  .ui .pie { padding: 10px 12px; display: flex; gap: 12px; align-items: center; }
  .ui .boton { border-radius: 6px; padding: 3px 12px; color: #fff; font-weight: 500; }
  .ratios { font-size: 12px; margin-top: 8px; line-height: 1.6; font-variant-numeric: tabular-nums; }
  .taskbar { display: flex; gap: 18px; align-items: flex-end; padding: 10px 18px; border-radius: 8px; }
  .taskbar .t { display: flex; flex-direction: column; align-items: center; }
</style>`;
}

/** Iconos neutros de relleno para el Dock (placa y una figura simple en gris). */
function relleno(i) {
  const placas = ["#ffffff", "#d7dae0", "#8d929a", "#3b3e44", "#f0f0f3", "#b6bac2", "#5d626a", "#e4e5e9"];
  const figuras = ["#9aa0a8", "#ffffff", "#e9ebee", "#c4c8ce", "#b0b5bc", "#ffffff", "#d6d9de", "#7d838c"];
  const formas = [
    `<circle cx="512" cy="512" r="210"/>`,
    `<rect x="322" y="322" width="380" height="380" rx="70"/>`,
    `<path d="M512 300 L740 700 L284 700 Z"/>`,
    `<rect x="290" y="440" width="444" height="144" rx="72"/>`,
    `<circle cx="512" cy="512" r="250" fill="none" stroke-width="70" stroke="${figuras[4]}"/>`,
    `<rect x="330" y="300" width="364" height="424" rx="40"/>`,
    `<path d="M300 620 L512 360 L724 620 Z"/>`,
    `<rect x="300" y="300" width="190" height="190" rx="40"/><rect x="534" y="534" width="190" height="190" rx="40"/>`,
  ];
  const k = i % placas.length;
  return `<svg viewBox="0 0 1024 1024" aria-hidden="true"><defs><filter id="ps${i}" x="-10%" y="-10%" width="120%" height="130%"><feGaussianBlur stdDeviation="14"/></filter></defs>
    <path d="${squircle(100, 100, 824, 824, 185.4)}" transform="translate(0 12)" opacity=".25" filter="url(#ps${i})"/>
    <path d="${squircle(100, 100, 824, 824, 185.4)}" fill="${placas[k]}"/>
    <g fill="${figuras[k]}">${formas[k]}</g></svg>`;
}

function dock(apps, fondo) {
  const f = FONDOS[fondo];
  return `<div class="dock" style="${f.dock} --punto:${f.punto}">${apps
    .map((a) => `<div class="app${a.abierta ? " abierta" : ""}">${a.html}</div>`)
    .join("")}</div>`;
}

function appsDock(conceptos) {
  const apps = [];
  let r = 0;
  apps.push({ html: relleno(r++) }, { html: relleno(r++), abierta: true }, { html: relleno(r++) });
  for (const c of conceptos) {
    apps.push({ html: `<img src="${c.escalas[64]}" alt="">`, abierta: true });
    apps.push({ html: relleno(r++) });
  }
  apps.push({ html: relleno(r++) }, { html: relleno(r++) });
  return apps;
}

function escalera(c, fondo) {
  const f = FONDOS[fondo];
  return `<div class="escalera">${ESCALAS.map(
    (n) => `<div><img src="${c.escalas[n]}" width="${n}" height="${n}" alt=""><div class="etq" style="color:${f.secundario}">${n} px</div></div>`,
  ).join("")}
    <div class="lupa"><img src="${c.escalas[32]}" width="128" height="128" alt=""><div class="etq" style="color:${f.secundario}">32 px × 4</div></div>
    <div class="lupa"><img src="${c.escalas[16]}" width="64" height="64" alt=""><div class="etq" style="color:${f.secundario}">16 px × 4</div></div>
  </div>`;
}

function marca(c, tam, color) {
  return c.marcaSvg
    .replace('width="24" height="24"', `width="${tam}" height="${tam}" style="color:${color}"`)
    .replaceAll('id="marca-', `id="m${tam}${color.slice(1)}-`)
    .replaceAll('url(#marca-', `url(#m${tam}${color.slice(1)}-`)
    .replaceAll('href="#marca-', `href="#m${tam}${color.slice(1)}-`);
}

function seccionMarca(c) {
  const a = ACENTOS[ACENTO_DE[c.id][0]];
  const sup = (bg, fg, acc) =>
    `<div class="sup" style="background:${bg}">${[20, 24, 28].map((t) => marca(c, t, fg)).join("")}<span style="width:8px"></span>${[20, 24, 28]
      .map((t) => marca(c, t, acc))
      .join("")}</div>`;
  const acerca = (bg, fg, sec) =>
    `<div class="acerca" style="background:${bg};color:${fg}"><img src="${c.escalas[128]}" width="96" height="96" style="image-rendering:auto" alt=""><b>Cúmulo</b><small style="color:${sec}">Versión 1.0</small><small style="color:${sec}">Cliente no oficial de O2 Cloud</small></div>`;
  const login = (bg, fg, sec, acc, relleno) =>
    `<div class="login" style="background:${bg};color:${fg}"><div class="cab">${marca(c, 28, acc)}Cúmulo</div><p style="color:${sec}">Inicia sesión para ver tus archivos y tus fotos.</p><div class="btn" style="background:${relleno}">Iniciar sesión…</div></div>`;
  return `<div class="seccion"><h2>Marca pequeña (20 · 24 · 28 px, a una tinta) y en uso</h2>
    <div class="marcas">
      <div>${sup("#ffffff", "#1d1d1f", a.claro)}<div style="height:10px"></div>${sup("#ececef", "#1d1d1f", a.claro)}</div>
      <div>${sup("#1e1e1e", "#ebebed", a.oscuroTexto)}<div style="height:10px"></div>${sup("#2c2c2e", "#ebebed", a.oscuroTexto)}</div>
      ${acerca("#ececec", "#1d1d1f", "#636368")}${acerca("#2a2a2b", "#ebebed", "#a1a1a6")}
      ${login("#ffffff", "#1d1d1f", "#636368", a.claro, a.claro)}${login("#2a2a2b", "#ebebed", "#a1a1a6", a.oscuroTexto, a.oscuroRelleno)}
    </div>
    <p class="nota">La marca es un SVG de 24 × 24 con <code>currentColor</code> (${c.marca}); aquí, en el texto principal y en el acento de cada tema. «Acerca de» usa el icono de 128 px.</p></div>`;
}

function carpeta(color) {
  return `<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M1.5 4.2c0-.9.7-1.6 1.6-1.6h3l1.4 1.5h5.4c.9 0 1.6.7 1.6 1.6v6.1c0 .9-.7 1.6-1.6 1.6H3.1c-.9 0-1.6-.7-1.6-1.6z" fill="none" stroke="${color}" stroke-width="1.3" stroke-linejoin="round"/></svg>`;
}

function muestraAcento(clave) {
  const a = ACENTOS[clave];
  const r = (x, y) => coma(contraste(x, y));
  const claro = `<div class="ui" style="background:#fff;color:#1d1d1f;box-shadow:0 0 0 1px #e5e5e7">
      <div class="r">${carpeta(a.claro)}<span>Viajes</span><span style="color:#636368">1,7 GB</span></div>
      <div class="r" style="background:#f5f5f7">${carpeta(a.claro)}<span>Facturas 2025</span><span style="color:#636368">728 MB</span></div>
      <div class="r" style="background:${a.claro};color:#fff"><span style="width:16px"></span><span>IMG_2046.jpg</span><span>2,4 MB</span></div>
      <div class="pie" style="background:#f7f7f8"><span style="color:${a.claro};font-weight:500">Ver todo</span><span class="boton" style="background:${a.claro}">Reanudar</span></div></div>`;
  const oscuro = `<div class="ui" style="background:#1e1e1e;color:#ebebed;box-shadow:0 0 0 1px #3a3a3c">
      <div class="r">${carpeta(a.oscuroTexto)}<span>Viajes</span><span style="color:#a1a1a6">1,7 GB</span></div>
      <div class="r" style="background:#262627">${carpeta(a.oscuroTexto)}<span>Facturas 2025</span><span style="color:#a1a1a6">728 MB</span></div>
      <div class="r" style="background:${a.oscuroRelleno};color:#fff"><span style="width:16px"></span><span>IMG_2046.jpg</span><span>2,4 MB</span></div>
      <div class="pie" style="background:#232324"><span style="color:${a.oscuroTexto};font-weight:500">Ver todo</span><span class="boton" style="background:${a.oscuroRelleno}">Reanudar</span></div></div>`;
  return `<div><div style="font-weight:600;margin-bottom:10px">${a.nombre}</div><div class="fila">${claro}${oscuro}</div>
    <div class="ratios">Claro <b>${a.claro}</b>: blanco encima ${r("#ffffff", a.claro)}:1 · como texto sobre blanco ${r(a.claro, "#ffffff")}:1, sobre #F7F7F8 ${r(a.claro, "#f7f7f8")}:1<br>
    Oscuro relleno <b>${a.oscuroRelleno}</b>: blanco encima ${r("#ffffff", a.oscuroRelleno)}:1 · frente a #1E1E1E ${r(a.oscuroRelleno, "#1e1e1e")}:1 · texto <b>${a.oscuroTexto}</b> sobre #1E1E1E ${r(a.oscuroTexto, "#1e1e1e")}:1</div></div>`;
}

function seccionAcento(c) {
  return `<div class="seccion"><h2>Acento de la interfaz</h2><div class="fila" style="gap:48px">${ACENTO_DE[c.id]
    .map(muestraAcento)
    .join("")}</div>
    <p class="nota">Pares completos y mínimos en <code>node design/icono/herramientas/contraste.mjs --md</code> (mismos pares que el prototipo).</p></div>`;
}

function seccionWindows(c) {
  const barra = (bg, fg, borde) =>
    `<div class="taskbar" style="background:${bg};box-shadow:0 0 0 1px ${borde}">${ESCALAS_WIN.map(
      (n) => `<div class="t"><img src="${c.escalasWin[n]}" width="${n}" height="${n}" alt=""><div class="etq" style="color:${fg}">${n}</div></div>`,
    ).join("")}<div class="t lupa"><img src="${c.escalasWin[16]}" width="64" height="64" alt="" style="image-rendering:pixelated"><div class="etq" style="color:${fg}">16 × 4</div></div></div>`;
  return `<div class="seccion"><h2>Windows y Linux: variante a sangre (png/${c.id}-sin-margen-1024.png)</h2>
    <div class="fila">${barra("#f3f3f3", "#55555a", "#e0e0e0")}${barra("#202020", "#a1a1a6", "#333")}</div>
    <p class="nota">El mismo SVG con el cuerpo a sangre y sin sombra: en la barra de tareas de Windows el margen de 100 px de macOS deja el icono al 80 % y con una sombra cortada.</p></div>`;
}

function hojaConcepto(c) {
  const panel = (fondo) => {
    const f = FONDOS[fondo];
    return `<div class="panel" style="background:${f.fondo};color:${f.texto};width:1080px">
      <div style="font-weight:600;margin-bottom:8px">${f.nombre}</div>
      <img src="${c.d1024}" width="1024" height="1024" style="display:block" alt="">
      <div class="etq" style="color:${f.secundario};margin-bottom:22px">1024 px</div>
      ${escalera(c, fondo)}
      <div style="margin-top:30px">${dock(appsDock([c]), fondo)}</div>
      <div class="etq" style="color:${f.secundario};text-align:left;margin-top:10px">Dock a 64 px entre iconos neutros de relleno</div>
    </div>`;
  };
  return `<!doctype html><html lang="es"><meta charset="utf-8">${css()}<body>
    <h1>Cúmulo · concepto ${c.letra} «${c.nombre}»</h1><p class="idea">${c.idea}</p>
    <div class="fila">${panel("claro")}${panel("oscuro")}</div>
    ${seccionMarca(c)}${seccionAcento(c)}${seccionWindows(c)}
  </body></html>`;
}

function hojaComparativa() {
  const col = (contenido) => `<div style="width:1080px">${contenido}</div>`;
  const filaCols = (fn) => `<div class="fila">${CONCEPTOS.map((c) => col(fn(c))).join("")}</div>`;
  const panelEscalera = (fondo) =>
    filaCols((c) => {
      const f = FONDOS[fondo];
      return `<div class="panel" style="background:${f.fondo};color:${f.texto};margin-top:24px"><div style="font-weight:600;margin-bottom:12px">${c.letra} · ${f.nombre}</div>${escalera(c, fondo)}</div>`;
    });
  const docks = (fondo) => {
    const f = FONDOS[fondo];
    return `<div class="panel" style="background:${f.fondo};color:${f.texto};margin-top:24px;text-align:center">
      ${dock(appsDock(CONCEPTOS), fondo)}<div class="etq" style="color:${f.secundario};margin-top:10px">${f.nombre}: Dock a 64 px con A, B y C (de izquierda a derecha) entre iconos neutros</div></div>`;
  };
  const marcas = filaCols((c) => {
    const a = ACENTOS[ACENTO_DE[c.id][0]];
    return `<div class="seccion" style="display:flex;gap:16px;align-items:center">
      <div class="sup" style="background:#fff;box-shadow:0 0 0 1px #e5e5e7">${[20, 24, 28].map((t) => marca(c, t, "#1d1d1f")).join("")}${[20, 24, 28].map((t) => marca(c, t, a.claro)).join("")}</div>
      <div class="sup" style="background:#1e1e1e">${[20, 24, 28].map((t) => marca(c, t, "#ebebed")).join("")}${[20, 24, 28].map((t) => marca(c, t, a.oscuroTexto)).join("")}</div></div>`;
  });
  const acentos = filaCols((c) => `<div class="seccion">${ACENTO_DE[c.id].slice(0, 1).map(muestraAcento).join("")}</div>`);
  return `<!doctype html><html lang="es"><meta charset="utf-8">${css()}<body>
    <h1>Cúmulo · comparativa de los tres conceptos</h1>
    <p class="idea">A «Nube» · B «Montón» · C «Ventana». El 1024 sobre medio escritorio claro y medio oscuro; debajo, las reducciones como las haría macOS desde ese PNG.</p>
    ${filaCols(
      (c) => `<div class="panel" style="background:linear-gradient(90deg, #e3e8f1 50%, #1b202b 50%);padding:28px">
        <div style="display:flex;justify-content:space-between;font-weight:600;margin-bottom:8px"><span>${c.letra} «${c.nombre}»</span><span style="color:#ebebed">${c.letra} «${c.nombre}»</span></div>
        <img src="${c.d1024}" width="1024" height="1024" style="display:block" alt=""></div>
        <p style="margin:10px 4px 0;color:#55555a">${c.idea}</p>`,
    )}
    ${panelEscalera("claro")}${panelEscalera("oscuro")}
    <div class="fila"><div style="flex:1">${docks("claro")}</div><div style="flex:1">${docks("oscuro")}</div></div>
    ${marcas}${acentos}
  </body></html>`;
}
