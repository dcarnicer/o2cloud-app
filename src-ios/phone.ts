// En qué teléfono se está, y las palabras que cambian con él. Sin nada de la
// página: también lo usan las piezas que se prueban solas.

export const ANDROID = /Android/.test(globalThis.navigator?.userAgent ?? "");

/** El teléfono: «el iPhone», «este teléfono». Los dos, masculinos. */
export const PHONE = ANDROID ? "teléfono" : "iPhone";

/** Su sistema, que es quien para y despierta. */
export const SYSTEM = ANDROID ? "Android" : "iOS";

/** Para qué es la app, al nombrarla: «Cúmulo para iPhone». */
export const FOR = ANDROID ? "Android" : "iPhone";
