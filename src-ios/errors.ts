// Los errores del backend, dichos para quien tiene un teléfono en la mano
// (sin DOM: `npm run test:web`). El backend los explica para el escritorio y
// deja debajo las palabras del CLI: aquí se quedan fuera, y van enteras, sin
// nada de la cuenta, en «Copiar diagnóstico» (log.ts).

import { isSessionError } from "../src/session.ts";
import { PHONE } from "./phone.ts";

/** Lo que dice un inicio de sesión callado cuando hace falta enseñarlo
 * (ios_login.rs: ASKS). */
const ASKS = "O2 pide que inicies sesión otra vez.";
/** Lo que dice una descarga que se ha cancelado (ios_app.rs). */
const CANCELLED = "Se ha cancelado.";
/** Cerró el inicio de sesión sin entrar (ios_login.rs). */
const CLOSED = "Has cerrado la ventana de inicio de sesión.";

/** Lo que se dice cuando la sesión ha caducado y no se va a intentar otra vez. */
export const SESSION_ENDED = "La sesión de O2 ha caducado. Vuelve a iniciar sesión.";

export const asksLogin = (text: string) => text.includes(ASKS);
export const wasCancelled = (text: string) => text.includes(CANCELLED);
export const closedLogin = (text: string) => text.includes(CLOSED);

/** Hace falta entrar otra vez: la sesión ha caducado, y no se ha renovado. */
export const needsLogin = (text: string) => isSessionError(text) || asksLogin(text) || closedLogin(text);

/** Las del CLI (reqwest) y las de iOS (NSURLError, en español), de cuando no
 * se llega a O2. */
const NETWORK =
  /HTTP request failed|error sending request|dns error|connection (?:refused|reset|closed)|network is (?:down|unreachable)|timed out|no se ha podido conectar|conexión a Internet|conexión de red|tiempo de espera|servidor con el nombre de host/i;

/** No se ha llegado a O2: sin red, o con una que no responde. */
export const isOffline = (text: string) => NETWORK.test(text);

/** Los que el backend explica para el escritorio, y aquí se dicen de otra forma. */
const KNOWN: [RegExp, string][] = [
  [
    /FOL-1035/,
    "O2 no deja crear más carpetas: tu cuenta ha llegado al máximo (unas 10.000, contando las de la papelera). Borra las que no necesites y vacía la Papelera, que está en Inicio.",
  ],
  [
    /MED-1000/,
    "O2 no acepta este archivo: suele pasar con los que están dañados. Ábrelo o repáralo en el ordenador.",
  ],
  [/MED-1004/, "No queda espacio en O2 Cloud. Borra algo, vacía la Papelera (está en Inicio) y reinténtalo."],
  [
    /Espacio libre insuficiente|No space left on device|os error 28/,
    `No queda sitio en el ${PHONE} para preparar la subida. Libera espacio y reinténtalo.`,
  ],
  [/MED-1017/, "O2 aún está preparando este archivo. Prueba otra vez dentro de un momento."],
];

/** Una línea que es del CLI, y no una explicación. */
const CLI_LINE = /(?:^|: )(?:API error|HTTP request failed|Configuration error|URL parse error|I\/O error|Not found|Invalid response)\b/;

/** El error `reason`, en una frase o dos para enseñar. */
export function explain(reason: unknown): string {
  const text = String(reason).trim();
  if (needsLogin(text)) return "Tu sesión de O2 ha caducado: entra otra vez.";
  if (isOffline(text)) return `No se llega a O2 Cloud. Comprueba la conexión del ${PHONE}.`;
  for (const [pattern, words] of KNOWN) if (pattern.test(text)) return words;
  const lines = text.split("\n").map((line) => line.trim()).filter(Boolean);
  const said = lines.filter((line) => !CLI_LINE.test(line));
  if (said.length) return said.join("\n");
  // Solo las palabras del CLI: lo que importa es el código de O2, si lo hay.
  const code = /\b[A-Z]{3}-\d{4}\b/.exec(text)?.[0];
  return `O2 no ha podido hacerlo${code ? ` (${code})` : ""}. Prueba otra vez dentro de un momento.`;
}

/** Un error que no cabe en un aviso de unos segundos: se enseña en una hoja. */
export const isLong = (text: string) => text.length > 110;
