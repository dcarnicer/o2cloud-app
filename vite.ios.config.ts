import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";

const host = process.env.TAURI_DEV_HOST;

// La interfaz del iPhone (src-ios), aparte de la del escritorio. `tauri ios
// dev` la sirve al teléfono por la red (TAURI_DEV_HOST).
export default defineConfig({
  root: fileURLToPath(new URL("./src-ios", import.meta.url)),
  publicDir: false,
  clearScreen: false,
  build: { outDir: "../dist-ios", emptyOutDir: true, target: "safari17" },
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
  },
});
