// Dónde se deja lo que la pasada del simulador genera (nada, en el
// repositorio) y por dónde se habla con la app.

import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const HERE = fileURLToPath(new URL(".", import.meta.url));
export const REPO = join(HERE, "..", "..");
export const WORK = process.env.CUMULO_SIM_DIR ?? "/tmp/cumulo-ios-sim";
export const DRIVER_PORT = Number(process.env.CUMULO_SIM_PORT ?? 8787);
export const O2_PORT = DRIVER_PORT + 1;
export const APP = "es.dabi.o2cloud";
/** El iPhone del simulador: uno sin ventana, para no molestar. */
export const DEVICE = process.env.CUMULO_SIM_DEVICE ?? "iPhone 17";
