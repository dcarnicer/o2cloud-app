# Plan: CLI 2.0 y remozado de la app

Rama `cli-v2-ux`, creada desde `main` después de `b88bc06` (CLI 1.9.1 y
columna «Añadido»). La 1.x sigue siendo la versión que usa la app hasta que
termine la migración.

> **Cambio de plan (dic 2026):** sin transición. La app pasa directamente a
> la 2.0.1 y deja de leer la 1.x (`SUPPORTED_MAJOR = 2`): volver atrás es
> instalar la versión anterior de la app, que trae su propio CLI. Las fases
> de abajo quedan como inventario; el estado está en
> [`ROADMAP.md`](ROADMAP.md).

## Objetivo

1. Leer el esquema 2 del CLI sin romper la app durante la transición.
2. Aprovechar el cambio para revisar la UX y la UI, no solo para cambiar
   parsers.
3. Poder volver a 1.9.1 en cualquier momento: cada fase deja la app usable.

## Lo que cambia la 2.0

- Un único objeto JSON por ejecución:
  `{"schema":2,"command","run","items":[…],"summary":{…},"error"?}`.
- `--format json` y `--format jsonl` en todos los comandos; los alias
  `--json` y `--json-lines` se mantienen.
- `ids` siempre es una lista; desaparecen `id` y `parts`.
- `path` es siempre la ruta de la nube; la local es `local` (absoluta) y
  `rel` (dentro del directorio transferido).
- Las acciones de simulación usan las mismas palabras que la ejecución real;
  lo omitido pasa a `skipped` + `reason`.
- Los errores por archivo son objetos (`code`, `message`, `retryable`,
  `status`, `sapi_code`); el error de la ejecución va al final.
- Eventos: `file` → `item`; `summary`/`error` → `end`; `phase` sustituye a
  `zipping`/`zipped`/`zip_kept`; `progress` usa `rel` o `local`.
- Cancelar (SIGTERM/Ctrl-C) cierra la salida con `cancelled` y código 130.
- `capabilities --json` dice esquema, comandos y formatos.
- `-j` pasa a 4 por defecto y `upload` también lo acepta.

Referencias: issue [#93](https://github.com/danielperez9430/o2cloud-cli/issues/93),
`MIGRATING.es.md` y `docs/SCHEMA.md` de la rama `v2/cache-once`.

## Estrategia

### 1. Adaptador, no reescritura

Crear un módulo de salida (`cli_schema` o similar) que:

- detecte el esquema con `capabilities --json` al descubrir el CLI;
- exponga tipos comunes para listados, items, errores y eventos;
- tenga dos decodificadores: 1.x (el actual) y 2.0;
- permita pasar de uno a otro sin tocar la lógica de cola, biblioteca,
  cámara o UI.

Así la migración se prueba por dominios y se puede comparar la misma
operación contra 1.9.1 y 2.0.

### 2. Orden de migración

| Fase | Qué | Riesgo |
|---|---|---|
| 0 | Plan, fixtures de ejemplo y banco de pruebas con ambos esquemas | bajo |
| 1 | `capabilities`, detección y adaptador; `status`, `quota` | bajo |
| 2 | Lecturas: `ls`, `ls -a`, `find`, `media`, `labels`, `thumbnails` | medio |
| 3 | Papelera: `trash list`, `restore`, `rm`, `empty` | medio |
| 4 | Enlaces: `share`, `shares`, `unshare` | bajo |
| 5 | Acciones: `mkdir`, `cp`, `mv`, `rename`, `rm`, `fix` | medio |
| 6 | Transferencias: `upload`, `upload-zip`, `upload-dir`, `download-dir` | alto |
| 7 | Quitar la compatibilidad 1.x y exigir 2.0 | bajo |

La fase 6 es la crítica: cola persistente, reanudación, progreso, esperas por
O2, cancelación y limpieza de partes comparten el mismo flujo de eventos.

### 3. Inventario actual

| Comando | Dónde se usa | Lo que lee hoy |
|---|---|---|
| `status` | `commands.rs` | objeto plano `logged_in`, `phone`, `storage`… |
| `quota` | `commands.rs` | objeto plano |
| `ls` | `commands.rs`, `transfer.rs` | `path` + `folders` + `files` |
| `ls -a` | `commands.rs` | lista de archivos |
| `find` | `commands.rs` | `folders` + `files` |
| `media` | `commands.rs` | lista de pistas/archivos |
| `labels` | `commands.rs` | lista de etiquetas / archivos |
| `thumbnails` | `commands.rs` | lista con `id`, `thumbnail`, `preview` |
| `trash` | `commands.rs` | listas y contadores propios |
| `share` / `shares` / `unshare` | `commands.rs` | objetos de enlace |
| `mkdir` / `cp` / `mv` / `rename` / `rm` | `commands.rs`, `library.rs`, `transfer.rs` | `id`, `created`, `action`… |
| `upload` / `upload-zip` | `transfer.rs` | eventos `start`, `progress`, `file`, `summary`, `error` |
| `upload-dir` | `sync_dir.rs` | los mismos eventos, con `--dry-run` |
| `download-dir` | `download_dir.rs` | los mismos eventos |
| `fix` | `commands.rs` | lista de problemas locales |
| `debug-report` | `commands.rs` | ruta del informe |
| `login` / `logout` | `commands.rs` | texto/estado |

## UX/UI: oportunidades que abre la 2.0

- **Recientes:** una vista de cuenta completa con `ls -s added -r`, usando
  la fecha «Añadido» que ya muestra la lista. Es el complemento natural de
  la columna nueva.
- **Filtros de búsqueda:** `find` con nombre, tipo, tamaño, fechas y carpeta,
  en lugar de solo nombre.
- **Tamaños y límite:** `du` para ver qué ocupa cada carpeta y cuánto queda
  de las 10.000 carpetas, sin `find ""` manual.
- **Espejo O2 → disco:** `download-dir --update`/`--delete` para bajar una
  carpeta como se sincroniza al subir.
- **Transferencias:** aprovechar `end`, `item` y `phase` para un panel más
  claro; cancelar con código 130 y reintentos con `retry` tipado.
- **Sesión y perfiles:** mostrar dónde está la sesión (`stored`) y preparar
  perfiles múltiples cuando el CLI los exponga.
- **Rediseño visual:** revisar densidad de la tabla, jerarquía de la barra
  superior, panel de transferencias, estados vacíos, menús contextuales y
  comportamiento a 900–1100 px; la cuarta columna ya aprieta el nombre en
  ventanas pequeñas.

No todo entra en la primera iteración. La idea es que la migración no sea
solo invisible: cada fase puede dejar una mejora de uso concreta.

## Pruebas

- Fixtures de los dos esquemas para cada comando, sin red.
- Pruebas de contrato: la misma operación contra 1.9.1 y 2.0 debe producir
  el mismo modelo interno.
- Tests en vivo con una cuenta real para listados, papelera, enlaces y
  transferencias; los `live_*` actuales se adaptan.
- Pruebas de eventos: `item`, `end`, `progress` con `rel`, `phase`,
  cancelación 130 y errores por archivo.
- Comprobaciones de UI: teclado, foco, lectores de pantalla y axe-core.

## Decisiones pendientes

- ¿Mantenemos la ventana estilo Finder o cambiamos la navegación?
- ¿Qué priorizamos después de la migración: Recientes, filtros, `du` o
  espejo al disco?
- ¿La 0.6 exige ya 2.0, o convive una release con ambos esquemas?
- ¿Rama única `cli-v2-ux` o una rama por fase con PRs pequeños?
