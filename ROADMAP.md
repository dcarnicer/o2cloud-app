# Roadmap

## Ahora

- **0.5.6 publicada** (6 dic 2026): CLI **1.9.1**, columna ordenable
  **«Añadido»** (`added` en `ls`/`find --json`; un renombrado o un
  movimiento no cambia la fecha) y un solo `o2cloud` universal, sin
  componente solo-Intel (el aviso de macOS 28).
- Validar 1.9.1 en una cuenta real, en Windows, en Linux y en un Mac Intel;
  comprobar también la actualización desde la app. Lo que queda está en
  [`PENDING_TESTS.md`](PENDING_TESTS.md).

## En curso: CLI 2.0 y remozado de la app

La app pasa a leer solo el **esquema 2** del CLI: exige la 2.0.1 o
posterior dentro de 2.x (`SUPPORTED_MAJOR = 2`) y la incluye en las
releases. Sin adaptador para la 1.x: quien necesite volver atrás instala la
versión anterior de la app, que trae su CLI.

- Hecho: todos los comandos leídos como `items`/`summary`/`error` y los
  eventos `item`/`end`; cancelar una transferencia termina el CLI con
  SIGTERM (`cancelled`, salida 130) antes de matarlo; los errores de cada
  archivo con su código de O2; Ajustes dice dónde se guarda la sesión.
- Después, en el mismo PR: el rediseño de Inicio, Archivos y Fotos, en
  oscuro, con lo que abre la 2.0 («Recientes», `du`, filtros de `find`).

El plan original, el inventario de comandos y las fases están en
[`V2_PLAN.md`](V2_PLAN.md).

## Más adelante

- Validación completa en Windows y Linux nativo.
- Sincronización de la biblioteca entre dos equipos físicos.
- Notarización de macOS y firma de los instaladores de Windows, si el
  proyecto deja de ser personal.
