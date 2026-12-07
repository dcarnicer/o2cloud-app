# Roadmap

## Ahora

- **0.5.6 publicada** (6 dic 2026): CLI **1.9.1**, columna ordenable
  **«Añadido»** (`added` en `ls`/`find --json`; un renombrado o un
  movimiento no cambia la fecha) y un solo `o2cloud` universal, sin
  componente solo-Intel (el aviso de macOS 28).
- Validar 1.9.1 en una cuenta real, en Windows, en Linux y en un Mac Intel;
  comprobar también la actualización desde la app. Lo que queda está en
  [`PENDING_TESTS.md`](PENDING_TESTS.md).

## En curso: CLI 2.x y remozado de la app

La migración al **esquema 2** del CLI (objetivo: 2.2.0) y la revisión de
UX/UI van juntas, en la rama `cli-v2-ux` (desde el 7 dic 2026). `main`
sigue en 1.9.x para los arreglos y rechaza 2.x a propósito
(`SUPPORTED_MAJOR = 1`), así que Ajustes no ofrecerá la 2.x.

En la rama:

- solo esquema 2, sin compatibilidad con 1.x: la app exige e incluye la
  **2.2.0** en las tres plataformas (en Linux, ahora el binario oficial, que
  funciona desde Ubuntu 22.04);
- la sesión pasa al llavero del sistema (Llavero de macOS, Administrador de
  credenciales de Windows, Secret Service en Linux) en la primera ejecución;
  una 0.5.x ya no la lee, y volver a ella obliga a entrar de nuevo.
  `O2CLOUD_KEYCHAIN=0` la deja en `auth.json`;
- primero el backend, por dominios: listados, papelera, enlaces, acciones y
  transferencias; después el front;
- mejoras de uso que abre la 2.x: «Recientes», filtros de `find`, `du`,
  espejo O2 → disco, nombrar y juntar personas, enlaces a archivos;
- revisión general de la ventana, densidad, barra superior, panel de
  transferencias, estados vacíos y accesibilidad;
- **nombre nuevo: Cúmulo** («Cliente para O2 Cloud y Movistar Cloud»), con el
  icono C «Ventana» y su marca en la interfaz, para no usar la marca de
  Telefónica como nombre ni como logo. Las instalaciones 0.5.x pasan a Cúmulo
  al actualizar, sin dejar una segunda copia: en macOS la app se renombra sola
  en Aplicaciones, en Windows el instalador quita «O2 Cloud» y en Linux el
  paquete `cumulo` sustituye a `o2-cloud`. Se conservan datos, cola, ajustes
  y sesión. Plan: [`design/renombre/PLAN.md`](design/renombre/PLAN.md);
  pruebas: [`PENDING_TESTS.md`](PENDING_TESTS.md) §38.

Todo sale junto como **Cúmulo 1.0.0**, sin versiones RC; la actualización
desde la 0.5.6 se prueba con borradores de la release.

El plan detallado, el inventario de comandos y las fases están en
[`V2_PLAN.md`](V2_PLAN.md).

## Más adelante

- Validación completa en Windows y Linux nativo.
- Sincronización de la biblioteca entre dos equipos físicos.
- Notarización de macOS y firma de los instaladores de Windows, si el
  proyecto deja de ser personal.
