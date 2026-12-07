#!/usr/bin/env node
// Imprime el trazado de un rectángulo de esquina continua (la «squircle» de los iconos de
// Apple), con la aproximación de PaintCode a las esquinas continuas de UIBezierPath.
//
//   node design/icono/herramientas/squircle.mjs [x y lado radio]
//
// Por defecto, el cuerpo de un icono de macOS: 824 × 824 en (100, 100), radio 185,4 (22,5 %).
import { fileURLToPath } from "node:url";

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [x, y, s, r] = process.argv.slice(2).map(Number);
  console.log(squircle(x || 100, y || 100, s || 824, s || 824, r || 185.4));
}

export function squircle(x, y, w, h, r) {
  const L = x, T = y, R = x + w, B = y + h;
  const f = (n) => +n.toFixed(2);
  const p = ([a, b]) => `${f(a)} ${f(b)}`;
  // Cada esquina en coordenadas locales (X a lo largo del lado de entrada, Y hacia dentro)
  const corners = [
    (X, Y) => [R - X * r, T + Y * r], // arriba derecha
    (X, Y) => [R - Y * r, B - X * r], // abajo derecha
    (X, Y) => [L + X * r, B - Y * r], // abajo izquierda
    (X, Y) => [L + Y * r, T + X * r], // arriba izquierda
  ];
  let d = `M ${p([L + 1.52866483 * r, T])}`;
  for (const C of corners) {
    d += ` L ${p(C(1.52866471, 0))}`;
    d += ` C ${p(C(1.08849323, 0))} ${p(C(0.86840689, 0))} ${p(C(0.66993427, 0.065496))}`;
    d += ` L ${p(C(0.63149399, 0.074911))}`;
    d += ` C ${p(C(0.37282392, 0.16905899))} ${p(C(0.16906013, 0.37282401))} ${p(C(0.07491176, 0.63149399))}`;
    d += ` L ${p(C(0.06549569, 0.66993427))}`;
    d += ` C ${p(C(0, 0.86840701))} ${p(C(0, 1.08849299))} ${p(C(0, 1.52866483))}`;
  }
  return `${d} Z`;
}
