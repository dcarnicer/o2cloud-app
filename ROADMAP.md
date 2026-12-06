# Roadmap

## Ahora

- **0.5.6 publicada** (6 dic 2026): CLI **1.9.1**, columna ordenable
  **«Añadido»** (`added` en `ls`/`find --json`; un renombrado o un
  movimiento no cambia la fecha) y un solo `o2cloud` universal, sin
  componente solo-Intel (el aviso de macOS 28).
- Validar 1.9.1 en una cuenta real, en Windows, en Linux y en un Mac Intel;
  comprobar también la actualización desde la app. Lo que queda está en
  [`PENDING_TESTS.md`](PENDING_TESTS.md).

## Después: CLI 2.0 y remozado de la app

La migración al **esquema 2** del CLI y la revisión de UX/UI van juntas,
pero **no se empiezan todavía**. La app seguirá en 1.9.x mientras tanto y
rechaza 2.x a propósito (`SUPPORTED_MAJOR = 1`), así que Ajustes no ofrecerá
la 2.0.

Cuando arranque:

- adaptador para leer esquema 1.x y 2.0 durante la transición;
- migración por dominios: listados, papelera, enlaces, acciones y
  transferencias;
- mejoras de uso que abre la 2.0: «Recientes», filtros de `find`, `du` y
  espejo O2 → disco;
- revisión general de la ventana, densidad, barra superior, panel de
  transferencias, estados vacíos y accesibilidad.

El plan detallado, el inventario de comandos y las fases están en
[`V2_PLAN.md`](V2_PLAN.md).

## Más adelante

- Validación completa en Windows y Linux nativo.
- Sincronización de la biblioteca entre dos equipos físicos.
- Notarización de macOS y firma de los instaladores de Windows, si el
  proyecto deja de ser personal.
