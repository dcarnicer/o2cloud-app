# Plan: CLI 2.x y remozado de la app

Rama `cli-v2-ux`, creada el 7 dic 2026 desde `main` en `b876d9b` (0.5.6,
CLI 1.9.1). `main` sigue en 1.9.1 y recibe los arreglos urgentes mientras
dure la migración.

CLI objetivo: **2.2.0** (2.0.0 y 2.0.1 del 6 dic, 2.1.0 y 2.2.0 del 7 dic).

## Objetivo

1. Pasar la app al esquema 2 del CLI.
2. Aprovechar el cambio para revisar la UX y la UI, no solo para cambiar
   parsers.
3. Primero el backend (Rust), después el front: cada fase deja la rama
   compilando y con los tests en verde.

## Decisiones tomadas

- **Solo 2.x** (7 dic): la rama exige la 2.2.0 (`MIN_VERSION = "2.2.0"`,
  `SUPPORTED_MAJOR = 2`) y lee solo el esquema 2. Sin adaptador 1.x: la 2.x
  mueve la sesión al llavero y una 1.x ya no la lee, así que volver a 1.9.1
  no sería gratis de todos modos. Un arreglo urgente se hace en `main`.
- **Rama única** `cli-v2-ux`, sin PRs por fase.

## Lo que cambia de 1.9.1 a 2.2.0

### Salida JSON (2.0, lo que rompe)

- Un único objeto por ejecución:
  `{"schema":2,"command","run","dry_run"?,"items":[…],"summary":{…},"error"?}`.
  `quota` y `capabilities` solo tienen `summary` (`softdeleted` → `trash`).
- `--format json|jsonl` en todos los comandos; `--json` y `--json-lines`
  siguen como alias y ahora son globales. Salida compacta.
- `ids` siempre es una lista; desaparecen `id`, `parts`, `source`,
  `source_parts` (`source_ids`), `folder_id` (`folderid`), `foldername`
  (`name`), `mediatype` (`type`), `deleted_ms`/`expires_ms` (`deleted`,
  `expires` en ISO 8601), `folder: true` (`kind: "folder"`), el `kind` de
  una etiqueta (`label_kind`) y `skipped: true/false` (lo dice `action`).
- `path` es siempre la ruta de la nube; la local es `local` (absoluta) y
  `rel` (dentro del directorio transferido). El objeto `cloud` de un
  conflicto pasa a `existing` (`ids`, `size`, `modified`).
- `ls`/`find`: `items` con `kind` (primero carpetas); el `path` de `ls`
  va en `summary`. `trash`: `items` con `kind` y `action`.
- Acciones: `differs`/`older`/`empty`/«ya estaba» → `skipped` + `reason`
  (`differs`, `older`, `empty`, `same`); una simulación usa las palabras de
  la ejecución real y lo dice una vez arriba (`dry_run: true`);
  `trash rm` dice `purged`; `mkdir` da un elemento por carpeta de la ruta
  (`created`/`exists`).
- Errores: el de la ejecución va al final, después de los elementos, y
  añade `status` y `sapi_code`; el de cada archivo es un objeto (`code`,
  `message`, `retryable`, `status`, `sapi_code`). Código nuevo de elemento:
  `not_done`. Un error en la línea de comandos es `invalid` en JSON.
- Eventos: `file` → `item`; `summary`/`error` → `end` (siempre la última
  línea, también si falla antes de empezar o se cancela); `phase` sustituye
  a `zipping`/`zipped`/`zip_kept`; `progress` usa `rel` o `local`; `retry`
  con una sola forma (`reason`, `attempt`, `wait_ms`, `status`,
  `sapi_code`); `waiting` con `sapi_code`.
- Cancelar (SIGTERM/Ctrl-C) o responder que no a una confirmación cierra la
  salida con `cancelled` y código 130.
- `-j` es 4 por defecto en `upload-dir` y `download-dir`, y `upload` también
  lo acepta: los items de `upload` llegan según acaba cada archivo (hay que
  emparejarlos por `local`) y llegan `progress` de 4 archivos a la vez.
- Quitado: `upload --skip-existing`, `download-dir --skip-existing`,
  `fix-jpeg`, `ls -s uploaded`, `login --phone`. **La app no usa ninguno.**

### Funciones nuevas

- 2.0: `capabilities`; filtros de `find` (`-n`, `--type`, tamaños, fechas
  de captura y de subida, `--in`, `-s/-r/-l/--limit`); `du` con
  `folder_limit` (carpetas usadas de las 10.000, papelera incluida);
  `download-dir --update`/`--delete` (espejo O2 → disco, lo sustituido va a
  `.o2cloud-trash/<fecha>/`); `config.toml` (`jobs`, `bwlimit`,
  `on_conflict`) y `--profile`; `download -o <carpeta>`; `rename` al mismo
  nombre dice `skipped`.
- 2.1: `labels rename` (poner nombre a una persona), `labels merge`
  (sin vuelta atrás en O2), `labels add`/`remove`/`cover`; `labels --json`
  trae `face` (dónde está la cara en la portada) y `preview` (~1440 px).
- 2.2: `shares` lista también los enlaces a archivos (`target_kind`,
  `count`, `created`, `name`, `cover`, `thumbnail`; el resumen añade
  `folders` y `files`); `unshare <ID de enlace>` los quita.

### Sesión y caché (2.0)

- Los secretos de la sesión pasan al llavero del sistema (Llavero de macOS,
  Administrador de credenciales de Windows, Secret Service en Linux) y el
  resto se queda en `auth.json`. La primera ejecución de una 2.x mueve sola
  una sesión de la 1.x. **Una 1.x no puede leer una sesión movida.**
  `O2CLOUD_KEYCHAIN=0` deja (y devuelve) la sesión en `auth.json`. `status`
  dice dónde está (`stored`).
- Caché nueva (`media-cache.json` + `media-list.json`): la 2.x ignora la
  antigua y vuelve a listar la cuenta una vez.

Referencias: `MIGRATING.es.md`, `docs/SCHEMA.md` y `CHANGELOG.md` del CLI
en `v2.2.0`; issue [#93](https://github.com/danielperez9430/o2cloud-cli/issues/93).

## Riesgos y reglas durante el desarrollo

- **La sesión es compartida.** La app usa el directorio de configuración
  por defecto del CLI, el mismo que la 0.5.6 instalada. Cualquier
  ejecución de una 2.x en este Mac (tests en vivo, `tauri dev`, un
  `o2cloud` de terminal) movería la sesión al llavero y la app instalada
  (CLI 1.9.1) pediría volver a entrar. Regla: **toda ejecución de la 2.x
  en esta rama lleva `O2CLOUD_KEYCHAIN=0`** hasta que se decida qué hace la
  release.
- **Llavero y firma.** El acceso al Llavero de macOS va ligado a la firma
  del binario: hay que comprobar si cada actualización del CLI desde
  Ajustes provoca un aviso «o2cloud quiere acceder al llavero».
- **`-j 4` por defecto.** La cola, el progreso y la reanudación de
  `transfer.rs` suponen hoy un archivo a la vez en `upload`. En la fase 6
  hay que decidir si se pasa `-j 1` explícito o se adapta el progreso.
- **Fixtures sin red.** El CLI trae un O2 simulado (`tests/common`) que solo
  usan sus builds de depuración (`O2CLOUD_TEST_SERVER`, solo loopback): sirve
  para sacar salidas reales del esquema 2 sin tocar la cuenta.

## Estrategia

### 1. Un módulo de salida

Crear `cli_schema.rs` con:

- el sobre (`schema`, `command`, `run`, `dry_run`, `items`, `summary`,
  `error`) y los eventos `jsonl` (`start`, `item`, `progress`, `retry`,
  `waiting`, `phase`, `end`);
- tipos comunes para items, errores (`CliError` con `code`, `status`,
  `sapi_code`, `retryable`, `exit_code`) y acciones;
- el resto de módulos (`commands`, `transfer`, `sync_dir`, `download_dir`,
  `library`, `queue`, `camera`) leen esos tipos, no JSON suelto.

### 2. Orden de migración

| Fase | Qué | Riesgo |
|---|---|---|
| 0 | Fixtures del esquema 2 (con el O2 simulado del CLI) y banco de pruebas | bajo |
| 1 | `cli_schema`, versión mínima 2.2.0, `capabilities`; `status`, `quota` | bajo |
| 2 | Lecturas: `ls`, `ls -a`, `find`, `media`, `labels`, `thumbnails` | medio |
| 3 | Papelera: `trash list`, `restore`, `rm`, `empty` | medio |
| 4 | Enlaces: `share`, `shares` (ahora también de archivos), `unshare` | bajo |
| 5 | Acciones: `mkdir`, `cp`, `mv`, `rename`, `rm`, `fix`, `debug-report` | medio |
| 6 | Transferencias: `upload`, `upload-zip`, `upload-dir`, `download`, `download-dir` | alto |
| 7 | Tests en vivo, `live_*`, release.yml, docs y la descarga del CLI desde Ajustes | medio |

La fase 6 es la crítica: cola persistente, reanudación, progreso, esperas por
O2, cancelación (ahora 130) y limpieza de partes comparten el mismo flujo de
eventos.

Las funciones nuevas (`du`, filtros de `find`, espejo al disco, edición de
etiquetas, enlaces a archivos) no entran en estas fases: se exponen desde el
backend cuando las pida el rediseño.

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

## UX/UI: oportunidades que abre la 2.x

- **Recientes:** una vista de cuenta completa con `ls -s added -r`, usando
  la fecha «Añadido» que ya muestra la lista.
- **Filtros de búsqueda:** `find` con nombre, tipo, tamaño, fechas y carpeta,
  en lugar de solo nombre.
- **Tamaños y límite:** `du` para ver qué ocupa cada carpeta y cuánto queda
  de las 10.000 carpetas (`folder_limit`), sin contarlas a mano.
- **Espejo O2 → disco:** `download-dir --update`/`--delete`, como la
  sincronización al subir.
- **Personas y álbumes:** poner nombre a una persona, juntar dos que son la
  misma (sin vuelta atrás: confirmar), elegir portada, añadir o quitar fotos
  y mostrar la cara recortada con `face`.
- **Enlaces:** la vista de enlaces incluye los de archivos, con su miniatura.
- **Transferencias:** aprovechar `end`, `item` y `phase` para un panel más
  claro; cancelar con código 130 y reintentos con `retry` tipado.
- **Sesión y perfiles:** mostrar dónde está la sesión (`stored`) y, más
  adelante, varias cuentas con `--profile`.
- **Rediseño visual:** densidad de la tabla, jerarquía de la barra superior,
  panel de transferencias, estados vacíos, menús contextuales y
  comportamiento a 900–1100 px (la columna «Añadido» ya aprieta el nombre).

## Herramientas para el rediseño

Skills disponibles en este entorno, por momento del trabajo:

1. **Diagnóstico** de la app actual, con capturas en Chrome sin ventana e IPC
   simulado (nunca una segunda instancia de la app):
   - `design:design-critique`: usabilidad, jerarquía y consistencia, pantalla
     a pantalla;
   - `design:accessibility-review`: auditoría WCAG 2.1 AA (contraste,
     teclado, foco, tamaños, lector de pantalla);
   - `design:design-system`: inventario de `styles.css` (2.300 líneas):
     valores sueltos, nombres incoherentes, componentes y variantes.
2. **Dirección visual:** `frontend-design` (de
   [anthropics/skills](https://github.com/anthropics/skills), no instalada):
   dirección estética, tipografía y paleta con criterio propio, para no
   acabar en una plantilla genérica.
3. **Contenido:** `design:ux-copy` para los textos en español: botones,
   errores, confirmaciones (p. ej. «juntar personas» no se puede deshacer)
   y estados vacíos.
4. **Antes de implementar cada pantalla:** `design:design-handoff` para
   fijar tokens, estados, interacciones y casos límite.
5. **Gráficos:** `dataviz` para la cuota, `du` y el límite de carpetas.
6. **Opcional:** `design:user-research` si queremos preguntar a quien la usa
   (p. ej. los usuarios del issue #24 del CLI).

Figma está disponible como conector pero necesita autorización; solo hace
falta si queremos diseñar allí en lugar de iterar sobre HTML.

## Pruebas

- Fixtures del esquema 2 para cada comando, sin red.
- Tests en vivo con la cuenta real para listados, papelera, enlaces y
  transferencias; los `live_*` actuales se adaptan (siempre con
  `O2CLOUD_KEYCHAIN=0` mientras la 0.5.6 siga instalada).
- Pruebas de eventos: `item`, `end`, `progress` con `rel`, `phase`,
  cancelación 130 y errores por archivo.
- Comprobaciones de UI: teclado, foco, lectores de pantalla y axe-core.

## Decisiones pendientes

- ¿La release usa el llavero o `O2CLOUD_KEYCHAIN=0`? Depende de los avisos
  de macOS al actualizar el CLI y de Windows/Linux.
- ¿`-j` en `upload`: 1 explícito o progreso de varios archivos a la vez?
- ¿Mantenemos la ventana estilo Finder o cambiamos la navegación?
- ¿Qué priorizamos después de la migración: Recientes, filtros, `du`,
  personas o espejo al disco?
