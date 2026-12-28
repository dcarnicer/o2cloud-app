# Plan: CLI 2.x y remozado de la app

Rama `cli-v2-ux`, creada el 7 dic 2026 desde `main` en `b876d9b` (0.5.6,
CLI 1.9.1). `main` sigue en 1.9.1 y recibe los arreglos urgentes mientras
dure la migración.

CLI objetivo: **2.2.1** (2.0.0 y 2.0.1 del 6 dic; 2.1.0, 2.2.0 y 2.2.1 del 7
dic; la 2.2.1 solo actualiza dependencias).

## Objetivo

1. Pasar la app al esquema 2 del CLI.
2. Aprovechar el cambio para revisar la UX y la UI, no solo para cambiar
   parsers.
3. Primero el backend (Rust), después el front: cada fase deja la rama
   compilando y con los tests en verde.

## Decisiones tomadas

- **Solo 2.x** (7 dic): la rama exige la 2.2.1 (`MIN_VERSION = "2.2.1"`,
  `SUPPORTED_MAJOR = 2`) y lee solo el esquema 2. Sin adaptador 1.x: la 2.x
  mueve la sesión al llavero y una 1.x ya no la lee, así que volver a 1.9.1
  no sería gratis de todos modos. Un arreglo urgente se hace en `main`.
- **Rama única** `cli-v2-ux`, sin PRs por fase.
- **Cúmulo 1.0** (7 dic): la app se renombra a «Cúmulo» («Cliente para O2 Cloud y Movistar
  Cloud»), con el icono C «Ventana», para no usar la marca de Telefónica como nombre y logo.
  La rama sale entera como **1.0.0** (CLI 2.x, llavero, rediseño, nombre e icono), sin RC;
  la actualización desde la 0.5.6 se prueba con borradores. Plan: `design/renombre/PLAN.md`.
- **Sesión en el llavero del sistema** (7 dic): la app ya no fuerza
  `O2CLOUD_KEYCHAIN=0`; la 2.x mueve los secretos al Llavero de macOS, al
  Administrador de credenciales de Windows o al Secret Service de Linux, y
  una 0.5.x ya no puede leerlos. Un `O2CLOUD_KEYCHAIN=0` del usuario se sigue
  respetando. Probado en un Mac: con el CLI oficial (firma ad hoc) macOS pide
  la contraseña del llavero cada vez que cambia el binario. Decidido firmar
  el CLI incluido en CI con el certificado de la app y el identificador fijo
  `es.dabi.o2cloud.cli`: así un «Permitir siempre» vale para los siguientes
  (probado con la 2.2.0 y la 2.1.0 firmadas igual). Un CLI actualizado desde
  Ajustes conservaría la firma oficial y preguntaría con cada versión: por
  eso, en macOS, Ajustes ya no instala CLIs (decidido el 7 dic) y el CLI se
  actualiza con la app; en Windows y Linux sigue igual.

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
- **`-j 4` por defecto.** No afecta a `upload`: la app sube un archivo por
  ejecución y así `-j` no se aplica. Sí a `upload-dir` y `download-dir`,
  cuyo progreso hay que llevar por `rel` (hasta 4 archivos a la vez).
- **`config.toml` del CLI.** Un `config.toml` del usuario fija `jobs`,
  `bwlimit` y `on_conflict` cuando falta la opción: la app tiene que pasar
  explícitas todas las opciones de las que depende (p. ej.
  `--on-conflict fail` donde hoy confía en el valor por defecto).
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
| 0 ✅ | Fixtures del esquema 2 (con el O2 simulado del CLI) y banco de pruebas | bajo |
| 1 ✅ | `cli_schema`, versión mínima 2.2.0, `capabilities`; `status`, `quota` | bajo |
| 2 ✅ | Lecturas: `ls`, `ls -a`, `find`, `media`, `labels`, `thumbnails` | medio |
| 3 ✅ | Papelera: `trash list`, `restore`, `rm`, `empty` | medio |
| 4 ✅ | Enlaces: `share`, `shares` (ahora también de archivos), `unshare` | bajo |
| 5 ✅ | Acciones: `mkdir`, `cp`, `mv`, `rename`, `rm`, `fix`, `debug-report` | medio |
| 6 ✅ | Transferencias: `upload`, `upload-zip`, `upload-dir`, `download`, `download-dir` | alto |
| 7 🔄 | Tests en vivo, `live_*`, release.yml, docs y la descarga del CLI desde Ajustes | medio |

La fase 6 es la crítica: cola persistente, reanudación, progreso, esperas por
O2, cancelación (ahora 130) y limpieza de partes comparten el mismo flujo de
eventos.

### Estado (7 dic)

- **Fase 0:** 156 salidas reales de la 2.2.0 generadas contra el O2 simulado
  del CLI, ninguna escrita a mano: 92 de lecturas y acciones
  (`src-tauri/tests/fixtures/cli2/`) y 64 de transferencias (`transfers/`).
  Cada carpeta tiene su `MANIFEST.md` (orden, escenario, código de salida y
  diferencias con `SCHEMA.md`); los generadores están en
  `scripts/cli2-fixtures/`. Un test lee todas con `cli_schema`.
- **Fase 1:** `cli_schema.rs`, mínima 2.2.0, `capabilities` (una vez por CLI,
  fuera del arranque), `status` y `quota` migrados sin cambiar lo que recibe
  el front, y `O2CLOUD_KEYCHAIN=0` en todas las ejecuciones (`cli::command`).
- **Fase 6:** el mapa de lo que lee hoy cada línea de las transferencias y
  dónde está en la 2.2.0 está en
  [`transfers/MAPPING.md`](src-tauri/tests/fixtures/cli2/transfers/MAPPING.md).
  Lo más delicado: `download_dir.rs` detecta los manifiestos por `path`, que
  ahora es la ruta de la nube, y fallaría sin avisar.
- **Fases 2–5** (listados, papelera, enlaces, acciones): todo pasa por
  `run_envelope`; `mv`, `rename`, `rm`, `unshare`, `login`, `logout` y
  `debug-report` usan ya `--json` (errores tipados). Lo que recibe el front no
  cambia. `shares` filtra los enlaces a archivos (la vista solo sabe mostrar
  carpetas; entran con el rediseño). La caché de listados de la 0.5.6 se sigue
  leyendo.
- **Fase 6** (transferencias): eventos tipados; reintentos y rechazos por
  `retryable`/`status`/`sapi_code`, no por el texto; manifiestos de
  `download-dir` por `local`. Opciones explícitas frente a un `config.toml`
  del CLI: `--on-conflict fail`, `-j 2` en `upload-dir`/`download-dir` y
  `--bwlimit 0` cuando no hay límite (ahora `upload-dir` también respeta el
  límite de subida). Pausar, quitar y cerrar la app mandan SIGTERM (fin
  `cancelled`, 130) y matan a los 3 s. La cola de la 0.5.6 se sigue leyendo.
- **Revisión independiente** (dos revisores, transferencias y el resto): sin
  regresiones graves. Seis fallos pequeños corregidos con su test: sesión
  caducada o conflicto tras un reintento (ya pasaba en la 0.5.6), papelera con
  `trash_size` nulo (ídem), Ajustes buscando la 2.x más nueva en vez de la
  «Latest» de GitHub, una CLI arrancada al cerrar la app, la espera a una CLI
  parada y «Enviado; O2 lo está procesando…». Quedan para las pruebas reales:
  `download-dir` de carpetas enormes en discos lentos (3 min sin eventos al
  empezar), `shares` depende ahora también del listado de enlaces a archivos
  (arreglo en el CLI) y una sesión de tipo app «caducada» que el CLI renovaría
  solo (ya pasaba en la 0.5.6).
- **Cúmulo** (7 dic): nombre, icono C y marca en la interfaz hechos, con el
  paso de las instalaciones 0.5.x: el `.app` se renombra solo en macOS
  (`rename.rs`, con tests), hook de NSIS que quita «O2 Cloud», `upgradeCode`
  del MSI fijado (CI lo comprueba), `Conflicts`/`Replaces: o2-cloud` del
  `.deb` y nombres ASCII en la release (`Cumulo_<versión>_…`). Falta probarlo
  con instaladores reales: `PENDING_TESTS.md` §38.
- **CLI 2.2.1** (8 dic): exigida e incluida en lugar de la 2.2.0. Solo cambian
  dependencias (serde_json 1.0.157 por RUSTSEC-2026-0650, sha2 0.11.3, zip
  9.9.0); el esquema, los comandos y `capabilities` son los mismos, así que
  las salidas grabadas con la 2.2.0 siguen valiendo.
- **CLI 2.3.0** (9 dic, ya en `main`, para Cúmulo 1.1.0): exigida e incluida.
  Trae Movistar Cloud (experimental, `--service`) y `faces`; `status` y
  `login` dicen `service`. Sus salidas nuevas se grabaron con su propio arnés
  (`scripts/cli2-fixtures/services.rs`); las de la 2.2.0 siguen valiendo.
- **CLI 2.5.0** (9 dic, para Cúmulo 1.2.0): exigida e incluida. Todo lo que la
  app nombra por su ID lleva su tipo (`file:`, `folder:`, `link:`,
  `src-tauri/src/target.rs`), lo que quita los frenos de la 1.2 en `rm` y
  `unshare`; un `rm -r` a medias dice qué se llevó (2.4.0); `status` ya no
  toma por cerrada una sesión que no puede leer (2.3.2); los `.tmp`, los
  nombres con punto delante y `MED-1048` se explican (2.4.1, 2.4.2). Sus
  salidas nuevas se grabaron con el arnés (los `cli25_`); las de antes siguen
  valiendo.
- **CLI 2.6.0** (10 dic, para Cúmulo 1.2.0): exigida e incluida. El login de
  la app móvil del CLI sirve también para Movistar Cloud (una sesión así se
  renueva sola, como la de O2) y su ventana de login ya no se cierra en macOS
  al perder el foco (la app usa la suya). No cambia nada de lo que lee la app.
- **CLI 2.7.0** (10 dic, para Cúmulo 1.3.0): exigida e incluida. `cp -r` copia
  una carpeta entera en el servidor; la app aún no lo usa («Copiar a…» sigue
  copiando solo archivos). No cambia nada de lo que lee la app.
- **CLI 2.7.1** (21 dic, para Cúmulo 1.6.1): exigida e incluida. Sube enteros
  los archivos de hasta 4 GiB (antes, de hasta 4000 MiB) y deja en partes los
  que otra versión ya partió; la app decide igual (`transfer::goes_in_parts`).
  El JSON no cambia; las salidas nuevas son las `cli271_` del arnés.
- **CLI 2.8.0** (22 dic, para Cúmulo 1.6.2): exigida e incluida. El mismo código
  que la 2.7.1; solo cambian los nombres de las descargas de Linux.
- **CLI 2.9.1** (28 dic, para Cúmulo 1.7.0): exigida e incluida. La 2.9.0 parte
  en varios zips una carpeta grande en `upload-zip`, que la app no usa: hace los
  suyos y ahora también los parte (`zipper::volumes`). La 2.9.1 actualiza `zbus`
  (RUSTSEC-2026-0724, solo Linux). El JSON de lo que usa la app no cambia.
- **Desde la fase 7** la rama incluye el CLI 2.x (hoy la 2.2.1) y arranca con
  él. En `tauri dev`, el CLI del repositorio no está firmado como en CI, así que
  macOS pide la contraseña del llavero; para evitarlo, `O2CLOUD_CLI` apunta a una
  copia firmada con la misma identidad e identificador `es.dabi.o2cloud.cli`.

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

- ¿Mantenemos la ventana estilo Finder o cambiamos la navegación?
- ¿Qué priorizamos después de la migración: Recientes, filtros, `du`,
  personas o espejo al disco?
