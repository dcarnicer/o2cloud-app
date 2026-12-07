#!/usr/bin/env node
// Contraste de los acentos propuestos para cada concepto del icono, con los mismos pares y
// mínimos que design/prototipo/herramientas/contraste.mjs usa para el azul de hoy:
//
//   node design/icono/herramientas/contraste.mjs [--md]
//
// Sale con 1 si algún par no llega a su mínimo. Las superficies son las de
// design/prototipo/tokens.css (claro y oscuro); la barra lateral translúcida va ya compuesta
// sobre el escritorio simulado (el extremo más desfavorable de la tabla del prototipo).
import { fileURLToPath } from "node:url";

/** Acentos propuestos: relleno y texto en claro (uno solo), relleno y texto en oscuro. */
export const ACENTOS = {
  azul: {
    nombre: "Azul de hoy (A y C)",
    claro: "#0A64E0",
    claroHover: "#0957C4",
    oscuroRelleno: "#1A6FE8",
    oscuroHover: "#1563D4",
    oscuroTexto: "#4C9AFF",
  },
  indigo: {
    nombre: "Índigo (B)",
    claro: "#4F49D6",
    claroHover: "#433DC0",
    oscuroRelleno: "#6360EB",
    oscuroHover: "#5753DC",
    oscuroTexto: "#A4A1FF",
  },
  verdeAzulado: {
    nombre: "Verde azulado (alternativa de C)",
    claro: "#0F7480",
    claroHover: "#0B6570",
    oscuroRelleno: "#14808C",
    oscuroHover: "#10727D",
    oscuroTexto: "#4FC3CF",
  },
};

/** Qué acento va con cada concepto (y la alternativa, si la hay). */
export const ACENTO_DE = {
  "a-nube": ["azul"],
  "b-monton": ["indigo"],
  "c-ventana": ["azul", "verdeAzulado"],
};

const S = {
  blanco: "#FFFFFF",
  contenido: "#FFFFFF",
  cebra: "#F5F5F7",
  inspector: "#F7F7F8",
  lateral: "#ECE9EA", // surface-sidebar-vibrant sobre el escritorio (extremo bajo)
  contenidoOscuro: "#1E1E1E",
  cebraOscura: "#262627",
  inspectorOscuro: "#232324",
  controlOscuro: "#48484A",
  lateralOscuro: "#282727",
};

/** Pares [descripción, primer plano, fondo, mínimo] para un acento. */
export function pares(a) {
  return [
    ["Claro · texto blanco sobre el relleno (fila seleccionada, botón)", S.blanco, a.claro, 4.5],
    ["Claro · texto blanco sobre el relleno con el ratón encima", S.blanco, a.claroHover, 4.5],
    ["Claro · enlace / texto de acento sobre el contenido", a.claro, S.contenido, 4.5],
    ["Claro · texto de acento sobre Actividad («Ver todo»)", a.claro, S.inspector, 4.5],
    ["Claro · fila seleccionada frente a la cebra", a.claro, S.cebra, 3],
    ["Claro · icono de acento en la barra lateral translúcida", a.claro, S.lateral, 3],
    ["Oscuro · texto blanco sobre el relleno", S.blanco, a.oscuroRelleno, 4.5],
    ["Oscuro · texto blanco sobre el relleno con el ratón encima", S.blanco, a.oscuroHover, 4.5],
    ["Oscuro · fila seleccionada frente a una normal", a.oscuroRelleno, S.contenidoOscuro, 3],
    ["Oscuro · fila seleccionada frente a la cebra", a.oscuroRelleno, S.cebraOscura, 3],
    ["Oscuro · texto de acento sobre el contenido", a.oscuroTexto, S.contenidoOscuro, 4.5],
    ["Oscuro · texto de acento sobre Actividad", a.oscuroTexto, S.inspectorOscuro, 4.5],
    ["Oscuro · icono de acento sobre un botón con borde", a.oscuroTexto, S.controlOscuro, 3],
    ["Oscuro · icono de acento en la barra lateral translúcida", a.oscuroTexto, S.lateralOscuro, 3],
  ];
}

function luminance(hex) {
  const c = [1, 3, 5]
    .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}

export function contraste(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

export const coma = (n) => n.toFixed(2).replace(".", ",");

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const md = process.argv.includes("--md");
  let fallos = 0;
  if (md) {
    console.log("| Par | Mín. | " + Object.values(ACENTOS).map((a) => a.nombre).join(" | ") + " |");
    console.log("| --- | --- | " + Object.keys(ACENTOS).map(() => "---").join(" | ") + " |");
  }
  const filas = pares(ACENTOS.azul).map(([desc, , , min], i) => {
    const celdas = Object.values(ACENTOS).map((a) => {
      const [, fg, bg] = pares(a)[i];
      const r = contraste(fg, bg);
      if (r < min) fallos++;
      return `${fg.toLowerCase()} / ${bg.toLowerCase()} **${coma(r)}** ${r >= min ? "✓" : "✗"}`;
    });
    return md
      ? `| ${desc} | ${String(min).replace(".", ",")} | ${celdas.join(" | ")} |`
      : `${desc} (mín. ${min})\n    ${celdas.join("\n    ").replaceAll("**", "")}`;
  });
  console.log(filas.join("\n"));
  if (fallos) {
    console.error(`\n${fallos} pares no llegan a su mínimo`);
    process.exit(1);
  }
}
