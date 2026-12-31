# Arnés de capturas de la interfaz

Captura cada pantalla y estado del front de Cúmulo en Chrome headless, con el
IPC de Tauri simulado y datos sintéticos. Sirve de línea base para el rediseño
y, después, para comprobarlo: se vuelve a ejecutar y se comparan las capturas
píxel a píxel con `compare.mjs` (ver [Cada cambio de la interfaz](#cada-cambio-de-la-interfaz)).
También hace las capturas del README (ver
[Las capturas de la documentación](#las-capturas-de-la-documentación-docs-shotsmjs)).

Nunca abre la app real, ni `tauri dev`, ni el CLI, ni toca
`~/Library/Application Support/es.dabi.o2cloud` (la cola, la sesión): todo lo que
la app pide al backend lo contesta `mock-tauri.js`.

## Uso

Requisitos: Node 22 o posterior y Google Chrome instalado (se usa el del sistema;
no se descarga ningún navegador).

```sh
npm --prefix scripts/ui-harness install      # la primera vez
node scripts/ui-harness/capture.mjs          # todas las capturas y axe.json
```

Opciones:

| Opción | Qué hace |
| --- | --- |
| `--only nombre[,nombre…]` | Solo esos escenarios: por nombre (`carpeta`), por número (`04`) o por parte del nombre (`modal`). |
| `--width 1100` | Captura cada escenario elegido solo a ese ancho (alto: 360 para 550 —la ventana por defecto al 200 %—, 700 para 900, 720 para 1100 —la ventana por defecto—, 800 para 1280, 900 para 1440; si no, ancho × 0,625; o `--height`). Añade `-1100` al nombre. Desde 400. |
| `--height 750` | Alto con `--width`. |
| `--platform linux` | Captura todo como si la app corriera en `windows` o `linux` (por defecto, `mac`): ver [La ventana de cada sistema](#la-ventana-de-cada-sistema). Las capturas se llaman igual que las de macOS: mejor con `--out`. |
| `--scale 2` | Capturas a 2× (retina). Por defecto, 1×. |
| `--out carpeta` | Escribe las capturas, `INDEX.md`, `notas.json` y `axe.json` en esa carpeta en lugar de en `design/diagnostico/` (para compararlas con la línea base sin tocarla). |
| `--no-build` | No ejecuta `npm run build`: usa el `dist/` que haya. |
| `--no-axe` | No ejecuta axe-core. |
| `--osm-tiles` | El mapa de Lugares con las teselas reales de `tile.openstreetmap.org` en lugar de las de relleno. Para mirarlo, no para comparar: dependen de la red y de cuándo se pidan. |
| `--scenarios archivo.mjs` | Otros escenarios en lugar de los de `scenarios.mjs`: un módulo que exporte `scenarios` (y, si quiere, `NOT_CAPTURED`) con la misma forma. Lo usa `docs-shots.mjs` con `docs-scenarios.mjs`. Mejor con `--out`, para no mezclarlos con la línea base. |
| `--list` | Lista los escenarios con su número. |
| `--headed` | Abre Chrome con ventana (para depurar un escenario). |
| `--port 5199` | Puerto del `vite preview` (5199 por defecto). Si ya hay un servidor contestando en él, lo reutiliza sin mirar de qué copia del repo es: con varias copias (worktrees) capturando a la vez, dale a cada una su puerto. |

Ejemplo para revisar el rediseño de una pantalla a un ancho intermedio:

```sh
node scripts/ui-harness/capture.mjs --only carpeta,busqueda --width 1100
```

Lo que hace, en orden:

1. `npm run build` en la raíz del repo (salvo `--no-build`).
2. `npx vite preview --port 5199 --strictPort` en segundo plano (si ya hay uno
   respondiendo en el 5199, lo reutiliza). El 1420 es el de `tauri dev`: no se toca.
3. Abre el Chrome del sistema con `playwright-core` (`channel: "chrome"`, headless).
4. Para cada escenario y variante, un contexto nuevo (sin `localStorage` de antes)
   en español y con la hora de Madrid. Antes de la app se inyectan los datos
   (`fixture.mjs`), la configuración del escenario, `stable.js` (reloj fijo) y
   `mock-tauri.js`.
5. La red está cortada: solo pasa la página servida. Las teselas de
   `tile.openstreetmap.org` (el mapa de Lugares) se contestan con una de relleno
   (`media.mjs`; las reales, con `--osm-tiles`) y la URL inventada del audio, con
   un WAV de silencio.
6. Cada captura se hace con las animaciones paradas (`animations: "disabled"` de
   Playwright): las finitas, en su final; las infinitas (indicadores de carga,
   barras indeterminadas), en su inicio. El cursor de texto no sale.

## Salida

- `design/diagnostico/capturas/NN-nombre[-parte][-ancho][-dark].png`: 1280×800 en
  claro siempre; algunos escenarios también a 900×700, 1440×900 o en oscuro.
- `design/diagnostico/capturas/INDEX.md`: una fila por captura (qué muestra, cómo se
  llega, advertencias) y lo que no se puede capturar. Se rehace en cada ejecución
  con lo que haya en la carpeta.
- `design/diagnostico/capturas/notas.json`: notas que un escenario añade al
  ejecutarse (p. ej. «las teselas no cargaron»); `INDEX.md` las incluye.
- `design/diagnostico/axe.json`: violaciones de axe-core (`wcag2a`, `wcag2aa`,
  `wcag21aa`) por pantalla y por diálogo abierto: regla, impacto, ayuda, selectores,
  número de elementos y, para el contraste, colores y proporción. Las pantallas
  principales se analizan enteras; los diálogos, solo dentro de su elemento.

Con `--out carpeta`, todo eso (`axe.json` incluido) va a esa carpeta y la línea base
no se toca. Una ejecución completa borra antes los PNG de la carpeta; con `--only` o `--width`
solo se reescriben los de esos escenarios y `axe.json` se combina con el anterior.
Si un escenario falla, deja `NN-nombre-ERROR.png` y el proceso acaba con código 1.

## Archivos

| Archivo | Qué es |
| --- | --- |
| `capture.mjs` | El programa: compila, sirve, abre Chrome, recorre los escenarios, escribe PNG, `INDEX.md` y `axe.json`. |
| `compare.mjs` | Compara dos carpetas de capturas píxel a píxel y escribe el informe. |
| `scenarios.mjs` | Un escenario por pantalla o estado, y la lista de lo no capturado. |
| `mock-tauri.js` | El IPC de Tauri simulado (se ejecuta en la página). |
| `stable.js` | Reloj fijo y `performance.now()` controlable (se ejecuta en la página, antes que el mock). |
| `fixture.mjs` | La cuenta sintética: carpetas, archivos, música, recuerdos, papelera, enlaces, Fotos. |
| `media.mjs` | Imágenes PNG (miniaturas de Fotos, tesela de relleno del mapa) y el WAV de silencio, generados sin dependencias. |
| `docs-shots.mjs` | Las capturas del README: hace las de `docs-scenarios.mjs` con `capture.mjs`, les pone el marco de ventana y las deja en `docs/screenshots/`. |
| `ios-docs-shots.mjs` | La imagen del iPhone (`docs/screenshots/iphone.png`): tres capturas de `ios.mjs`, cada una en su teléfono. |
| `docs-scenarios.mjs` | Qué captura `docs-shots.mjs`: una ventana por captura, casi todas reutilizando un escenario de `scenarios.mjs`. |
| `a11y.mjs`, `a11y-page.js` | Las comprobaciones de accesibilidad y sus utilidades en la página. |
| `ios.mjs`, `ios-scenarios.mjs`, `ios-uploads.mjs`, `ios-helpers.mjs` | Lo mismo para la interfaz del móvil (`src-ios`), con los escenarios de subir desde el iPhone aparte: ver [La interfaz del móvil](#la-interfaz-del-móvil-iosmjs). |

## Los datos

Una cuenta mediana inventada: 12 carpetas en la raíz (una vacía, «Escaneos»),
«Viajes» con 3 subcarpetas y 61 archivos (fotos, vídeos, PDF, música, documentos,
un .zip, un archivo en partes y otro incompleto), Cámara con 557 fotos y vídeos en
5 años, 34 canciones en 5 álbumes y «Sin álbum», 20 momentos, 15 lugares,
6 personas («Persona 1…6»), 15 elementos en la papelera, 4 enlaces compartidos,
64 elementos en Fotos y la cuota al 40 %. En la barra lateral hay tres carpetas
fijadas (Viajes, Facturas 2025 y Trabajo; `config.settings` lo cambia). El
teléfono es +34600000000 y las rutas locales, `/Users/usuario/…` y
`/Volumes/Externo/…`. Las miniaturas son degradados SVG (filas, vista previa,
momentos, pase) y PNG (Fotos) generados aquí. Desde la fase 4, cada persona trae
además su portada grande (`preview`, una escena de 1440×1080 con un retrato abstracto,
sin rasgos, en un sitio distinto) y dónde está su cara (`face`), como la CLI 2.1; los
listados de Música traen las etiquetas de sus canciones (`tracks`), «Mareas» y «Norte»
traen portada, los documentos su carpeta (`folder_path`) y `video_durations` la duración
de cada vídeo. Con `config.cameraCount` Cámara tiene esa cantidad de fotos y vídeos
(de 2012 a 2026 y 60 «Sin fecha»): el escenario `camara-50000` usa 50.000.

No pongas nombres reales (de personas, carpetas o archivos de nadie) en los datos.

## El mock (`mock-tauri.js`)

Define `window.__TAURI_INTERNALS__` (`invoke`, `transformCallback`,
`metadata.currentWindow/currentWebview`) y `window.__TAURI_EVENT_PLUGIN_INTERNALS__`.
`invoke` contesta cada comando de `src/main.ts` con las formas de
`src-tauri/src/types.rs` y `commands.rs`, y los de los plugins (`event`, `app`,
`path`, `dialog`, `process`, `updater`, `resources`). Un comando sin simular se
rechaza con «harness: comando sin simular «x»», queda en `__harness.unknown` y la
ejecución lo da como fallo: al añadir un `invoke` nuevo a la app, simúlalo aquí.

Los diálogos nativos (`plugin:dialog|message/open/save`) no se pueden dibujar:
se anotan en `__harness.dialogs` y contestan «Cancel» (o `config.dialogAnswer`, el
texto del botón que se pulsa: «Mover a la papelera», «Fusionar»…). Una confirmación o
un mensaje sin botones propios (`src/dialogs.ts`) los tendría en inglés, «OK» y
«Cancel»: la ejecución lo da como fallo.

Lo que un escenario puede configurar (`config`):

| Clave | Efecto |
| --- | --- |
| `session` | `"in"` (por defecto), `"out"`, `"unreadable"` (`get_session_status` falla con el aviso del llavero, como desde el CLI 2.3.2), o una secuencia por llamada a `get_session_status`, p. ej. `["in", "out"]`. |
| `queue` | El `QueueState` que devuelve `queue_view` al arrancar. Después, `queue_add`, `queue_remove`, `queue_retry`, `queue_pause`, `queue_resume`, `queue_clear_finished` y `queue_conflicts_answered` (y `login` o `logout`, que siguen una cola en pausa por la sesión) la cambian como el backend (`src-tauri/src/queue.rs`) y emiten `queue-changed`; nada se ejecuta. |
| `delays` | `{ comando: ms }`, o `"never"` para que no conteste nunca (estados de carga). |
| `fail` / `failOnce` | `{ comando: "mensaje" }`: lo rechaza siempre / una vez. |
| `appUpdate` | Versión que devuelve el updater (aviso de versión nueva). |
| `cliUpdate` | El `CliRelease` de `check_cli_update`. |
| `photosStatus` | Permiso de Fotos: `authorized`, `not_determined`, `denied`, `restricted`. |
| `emptyTrash`, `emptyShares` | Papelera o enlaces vacíos (`emptyTrash` también deja a 0 el tamaño de la papelera en `get_quota`, para Inicio). |
| `emptyAccount`, `emptyCamera` | Una cuenta sin archivos (Inicio vacío) o una Cámara vacía. |
| `extraPlaces` | Más lugares que los de la cuenta sintética: `[{ name, lat, lon, files }]`. Varios en el mismo punto dan un marcador que el mapa no puede separar. |
| `unshareFails` | `{ id: "error" }`: los enlaces que `unshare_link` no puede quitar. |
| `trashFails` | `{ restore \| delete \| empty: [kind:id…] o true }`: lo que no se puede restaurar, borrar o vaciar en la Papelera, por elemento o la acción entera. |
| `settings` | Lo que cambia de los ajustes de la cuenta sintética (`get_settings`), p. ej. `{ pinned_folders: [] }` para la barra lateral sin carpetas fijadas. |
| `libraryCheck` | Lo que devuelve `library_check_paths` (por defecto, un archivo de cada dos ya está en `/Viajes`). |
| `latency` | Milisegundos de cada respuesta (25 por defecto). |
| `appCopy` | Lo que devuelve `app_copy_status` en macOS (`{ renamed, old_name, other_copy }`): el aviso de «O2 Cloud ahora se llama Cúmulo» o el de una segunda copia de la app. Por defecto, nada que decir. |
| `cameraCount` | Cuántas fotos y vídeos tiene Cámara (por defecto, las 557 de `fixture.mjs`): para medir la cuadrícula con una cuenta como la de verdad. |
| `photoCount` | Cuántos elementos tiene la fototeca de «Subir desde Fotos» (por defecto, los 64 de `fixture.mjs`; los demás se inventan siguiendo sus nombres, un día más viejo cada uno): para verla leer entera por lotes. |
| `folderCounts` | `{ ruta: n }`: los archivos de una carpeta que `fixture.mjs` genera (`gen`), en vez de los suyos: para una lista larga. |
| `service` | El servicio de la sesión (`"o2"` por defecto, o `"movistar"`): lo que dice `status` (`service`), y lo que la ventana nombra (CLI 2.3). La cola lo sigue como el backend (`settle` de `queue.rs`): un trabajo de otro servicio (sin `service`, de O2 Cloud) espera a una sesión del suyo (`state: "waiting"`, `waits_for`), y `queue_remove` de uno así con partes contesta que se quedan en su cuenta (`kept_in`). |
| `services` | Los servicios en los que el CLI puede iniciar sesión (por defecto `["o2", "movistar"]`, como la 2.3 con `services` en `capabilities`); con `["o2"]` el diálogo de login no ofrece elegir. |
| `faces` | El reconocimiento de caras (`get_faces`): `on` (por defecto), `off`, `turning_on` o `not_offered`. `set_faces` lo cambia como el CLI (activarlo deja `turning_on`) y rechaza desactivarlo sin `confirmed`; sin él activado, Personas no tiene personas. |
| `renewing` | La sesión es la del login de app del CLI y ha caducado (`renews_silently`, `session: "expired"`): la app la usa igual, porque la siguiente orden la renueva. |
| _(personas)_ | `rename_person`, `merge_people`, `remove_from_person`, `move_to_person` y `set_person_cover` cambian las personas de la cuenta sintética como O2, y cada llamada queda en `__harness.calls` (los escenarios comprueban que se envía una sola vez). |
| `staleListings` | `[ruta…]`: carpetas con un listado guardado de antes. `list_dir` por su ruta y sin `fresh` da sus carpetas, ninguno de sus archivos y `stale` (lo que encontró «Mostrar en su carpeta» el 10 dic 2026); con `fresh`, el listado entero. |
| `moveItems` | `{ ruta: n }`: los elementos que tiene esa carpeta al moverla. `move_entries` deja la de más de 1.000 a un trabajo `move_folder` de la cola (en curso), como el backend cuando O2 contesta FOL-1036, y la nombra en `in_parts`; las demás se mueven sin más. |
| `openPath` | Ruta que contesta el selector nativo de carpetas (`plugin:dialog\|open`): p. ej. `/Users/usuario/Downloads` para los escenarios de descarga; sin ella, «Cancelar». |
| `homeDu` | Lo que devuelve `home_du` (`du -d 1`): por defecto, las carpetas de primer nivel de la cuenta sintética con su tamaño, archivos y subcarpetas. |
| `downloadPlan` | Lo que devuelve `download_plan` (el `--dry-run`): por defecto, un plan de ejemplo con lo que descargaría, actualizaría y apartaría la carpeta o etiqueta elegida. |
| `syncPlan` | Lo que devuelve `sync_plan` (el `--dry-run` de «Sincronizar carpeta…»): las claves de `SyncPlan` (`src/main.ts`) se mezclan sobre el plan de ejemplo, p. ej. `{ no_matches: true }` para una carpeta sin archivos de los tipos elegidos. |
| `tone` | El audio de las canciones es un tono de 440 Hz en lugar del silencio (para ver el espectro de la vista Winamp). Se sirve siempre con rangos y `Access-Control-Allow-Origin`, como lo sirve la app a esa vista (`cumulo-media://`). |
| `songCount` | Una discoteca con esas canciones: las de la cuenta sintética y las que falten, inventadas (12 por álbum, 5 álbumes por artista). |
| `offline` | Sin conexión: falla todo lo que pregunta a O2; un listado guardado sale con `stale`. |
| `keepListings` | Guarda cada listado que da `list_dir`, como el backend, y sigue ahí al recargar (con `offline` o `iosSessionEnded`). |
| `iosSessionEnded` | La sesión ha caducado: todo lo que pregunta a O2 falla hasta un `login` que entre. |
| `iosLogin` | El inicio de sesión del iPhone: `"ok"` (se renueva solo, por defecto), `"asks"` (hace falta el SMS: con `quiet` falla, y enseñado entra) o `"closed"` (se cierra sin entrar). |
| `iosFileDelay`, `iosFileCut` | Lo que tarda `ios_file` en traer un archivo entero, avisando por su `Channel` (ms, o `"never"` hasta `ios_file_cancel`); y si se corta una vez y vuelve a empezar. |
| `iosUpdate` | Lo que devuelve `ios_update`: `{ version, url }`, o `null` si no hay versión nueva (por defecto). |
| `photosAnswer` | Lo que contesta el iPhone al pedir permiso para ver las fotos (con `photosStatus: "not_determined"`). |
| `iosPhotos`, `iosUnreadable`, `iosFiles` | Lo que se elige al subir desde el iPhone: cuántas fotos (3) o la lista entera, cuántas no se pueden leer con el acceso limitado, y los archivos. |
| `iosNetwork`, `iosCut`, `iosMobileData` | La red (`"wifi"`, `"mobile"` o `"none"`), si iOS ha parado las subidas, y si pueden usar los datos móviles. |
| `uploading` | La cola sube de una en una, y lo que llega sale en los listados: `{ ms, pace, hold, there, conflicts, fail }` (lo que tarda cada una, en cuántos avisos, la que se queda a medias, las que ya estaban, las que tienen otra versión y las que fallan, `{ nombre: mensaje }`). Sin ella no se mueve, como en el escritorio. |

Y lo que deja en `window.__harness` para el guion:

| Miembro | Para qué |
| --- | --- |
| `emit(evento, payload)` | Emite un evento a la app: `transfer-progress`, `queue-changed`, `tauri://drag-enter`, `tauri://drag-drop`, y `menu` con el id de una opción de la barra de menús de macOS (`settings`, `toggle-sidebar`, `toggle-activity`, `zoom-in`…: `src-tauri/src/app_menu.rs`)… |
| `progress(item, { to, steps, every })` | Varios `transfer-progress` espaciados en el tiempo, para que la app calcule velocidad y tiempo restante. Cada uno sale con `performance.now()` fijado en su paso exacto (`stable.js`), así que la velocidad es siempre la misma. |
| `setQueue(view)` | Cambia la cola y emite `queue-changed`. |
| `uploads(cambio)` | Cambia `iosNetwork`, `iosCut` o `iosMobileData` y emite `ios-uploads-changed`: la cola simulada se para o sigue. |
| `configure(cambio)` | Cambia `config` a mitad del escenario (quedarse sin conexión, que algo empiece a fallar); sigue cambiado si la página se recarga. |
| `pending` | Comandos contestándose ahora (el guion espera a que sea 0). |
| `calls`, `unknown`, `dialogs` | Registro de llamadas, comandos sin simular y diálogos nativos pedidos. |
| `thumbnailIds` | Cada ID pedido con `file_thumbnails`, en orden: `camara-50000` comprueba que la cuadrícula solo pide las miniaturas de lo que se ve. |
| `viewMenu` | Lo que dirían «Mostrar/Ocultar barra lateral» y «Mostrar/Ocultar Actividad» del menú (lo que la app pide con `sync_view_menu`). |

## Añadir un escenario

En `scenarios.mjs`, un objeto más en `scenarios` (el número sale de su posición,
así que mejor al final para no renumerar los demás):

```js
{
  name: "mi-estado",
  title: "Qué muestra la captura",
  how: "Cómo llega un usuario a ese estado.",
  caveat: "En qué difiere de la app real, si en algo.",
  widths: [900, 1440],   // variantes de ancho, opcional
  dark: true,            // variante en oscuro, opcional
  platforms: ["linux"],  // variantes en Windows o Linux, opcional (-linux, -windows)
  size: { width: 550, height: 360 }, // otro tamaño de ventana para todas, opcional
  variant: { dark: true },  // una sola ventana: sin las demás variantes ni las partes, opcional
  csp: true,             // la página con la CSP de la app (tauri.conf.json), opcional
  config: { emptyTrash: true },
  async run(h) {
    await h.ready();                       // arranque terminado
    await h.sidebar("Papelera", "more");    // barra lateral (files, photos, library, more)
    await h.shot();                        // NN-mi-estado.png
    await h.axe("#content");               // axe dentro de ese elemento (sin argumento: la página)
  },
},
```

Ayudas de `h`: `ready()` (la sesión comprobada: `body[data-session]` deja de ser
`checking`, y la vista cargada), `listed()` (la vista cargó), `settle()` (sin comandos
pendientes e imágenes cargadas), `sidebar(nombre, sección)` (en una ventana estrecha
abre antes el cajón), `showSidebar()`, `row(nombre)`, `open(nombre)`,
`emit(evento, payload)`, `shot(parte)`, `axe(selector)`, `note(texto)`, `wait(ms)`,
`page` (la de Playwright) y `base` (true solo en la variante principal en claro). Antes
de cada captura el ratón se aparta a la franja vacía de arriba de la barra lateral (o al
borde izquierdo de la ventana si es estrecha), para no dejar estados `:hover` por
accidente.

## La ventana de cada sistema

La app mira `navigator.userAgent` para saber en qué sistema está (`IS_MAC`,
`PLATFORM` en `src/main.ts`) y lo pone en `<html data-platform>`. Chrome en el Mac ya dice
«Macintosh»: por defecto las capturas son las de macOS, donde la barra de herramientas es
también la de título y los botones de la ventana van sobre la franja de arriba de la barra
lateral. Como el arnés solo dibuja la vista web, esos tres semáforos los pinta él, donde
los pone `trafficLightPosition` de `tauri.conf.json` (su centro, 2,3 px por encima de la
`y`, como se midió en la app) y como el prototipo (`TRAFFIC_LIGHTS` en `capture.mjs`; no
son de la app). La barra de menús de macOS tampoco se dibuja: sus órdenes se simulan con
`__harness.emit("menu", id)` (`a11y.mjs`, `atajos-menu`). Para Windows y Linux (`platforms` de un escenario, o `--platform`) el
contexto cambia el agente de usuario: la app deja su barra de título al sistema (que el
arnés no dibuja), no deja sitio a los semáforos y muestra los atajos con Ctrl. Las fuentes
siguen siendo las del Mac.

## Las capturas de la documentación (`docs-shots.mjs`)

Las capturas de `README.md` y `README.es.md` (`docs/screenshots/`) salen de aquí, con los
mismos datos inventados: ninguna cuenta real, nunca. Se rehacen en cada versión que cambie
la interfaz (`RELEASING.md`, paso 3):

```sh
node scripts/ui-harness/docs-shots.mjs              # compila, captura, enmarca
node scripts/ui-harness/docs-shots.mjs --only camera,people --no-build
```

| Opción | Qué hace |
| --- | --- |
| `--only nombre[,nombre…]` | Solo esas capturas (por su nombre en `docs-scenarios.mjs`: `main-window`, `activity`…). |
| `--no-build` | No ejecuta `npm run build`. |
| `--no-capture` | No vuelve a capturar: enmarca lo que haya en `out/docs/` (para retocar el marco). |
| `--scale 2` | La escala de las capturas (2 por defecto, como una pantalla retina). |

Lo que hace:

1. Ejecuta `capture.mjs --scenarios docs-scenarios.mjs --scale 2 --no-axe --out
   scripts/ui-harness/out/docs` (más `--only` y `--no-build` si se piden). Cada escenario de
   `docs-scenarios.mjs` tiene `variant`: se captura una sola ventana (macOS en claro, o la que
   diga: `{ dark: true }`, `{ platform: "windows" }`), sin las variantes ni las partes que
   tenga en `scenarios.mjs`. Si alguno falla, no toca `docs/screenshots/`.
2. Pone cada captura en una página con el marco de una ventana y la captura con Chrome, con el
   fondo transparente: esquinas redondeadas (12 px en macOS, 8 en Windows), un borde fino (y
   el claro de dentro en las oscuras) y una sombra suave, como una captura de ventana de macOS.
   A la de Windows le dibuja la barra de título de Windows 11 (icono de la app, «Cúmulo» y los
   tres botones), que el arnés no pinta. La página no sale a la red.
3. Recomprime el PNG con `pngjs` (zlib al máximo y el mejor filtro por línea; sin pérdida) y lo
   deja en `docs/screenshots/<nombre>.png`. Avisa de las que pasen de 600 KB o, entre todas,
   de 5 MB (el 9 dic 2026: 7 capturas, 2,6 MB, la mayor 491 KB).

Las capturas son de 1280×800 a 2× (Personas, de 1024×640: con seis caras, la ventana
grande queda casi en blanco), y con el marco miden unos 2800×1800 px. Para añadir una: un
escenario más en `docs-scenarios.mjs` (con `reuse("nombre", { name: … })` si ya hay uno en
`scenarios.mjs`), y su imagen y su texto alternativo, en inglés y en castellano, en los dos
README. Antes de hacer commit, mírala entera: solo datos de `fixture.mjs`.

### Las imágenes de la página web (`site-images.mjs`)

```sh
node scripts/ui-harness/site-images.mjs
```

Hace con Chrome headless las imágenes de `site/img/` a partir de esas capturas y de
`app-icon.png`: cada captura que usa `site/index.html` en WebP a 1392 y 720 px, los
iconos (`icon-32.png`, `icon-96.png`, `apple-touch-icon.png`) y `social.png`, la imagen
de 1200×630 al compartir un enlace. Se rehace después de `docs-shots.mjs`, de
`ios-docs-shots.mjs` y de `scripts/android-sim/docs-shots.mjs`; la lista de capturas está
al principio del script. Cómo se publica la página: `site/PUBLICAR.md`.

## La interfaz del móvil (`ios.mjs`)

```sh
node scripts/ui-harness/ios.mjs [--only nombre[,nombre…]] [--out carpeta] [--no-build] [--axe] [--list] [--port 5198] [--jobs 5]
```

Compila `src-ios` (`npm run build:ios`), sirve `dist-ios` y la abre en Chrome
con la pantalla de un iPhone (393×852 a 3×, táctil), con el mismo `stable.js`,
`mock-tauri.js` y la misma cuenta inventada. Deja los PNG en `out/ios/` (fuera
de git) o en `--out`, y acaba con error si un escenario falla, si la página
escribe un error en la consola o si pide un comando sin simular. Van varios
escenarios a la vez, cada uno en su página (`--jobs`). Uno que falla dice la
línea de su guion y deja una captura de cómo estaba la pantalla,
`nombre[-oscuro]-FALLO.png`.

Las zonas seguras del iPhone (la isla y la barra de inicio) no existen en
Chrome: `src-ios/styles/base.css` las toma de `env()` en `--safe-top`,
`--safe-bottom`, `--safe-left` y `--safe-right`, y el arnés las fija en
`<html>` (de pie, o de lado con `safe: "landscape"` en el escenario).

Un escenario de `ios-scenarios.mjs` es `{ name, title, run(h) }`, con `dark:
true` para repetirlo en oscuro, `config` (el de `mock-tauri.js`), `size` y
`safe`. `run` recibe:

| En `h` | Qué es |
| --- | --- |
| `page`, `fixture`, `dark` | La página de Playwright, la cuenta inventada y si esta pasada es la oscura. |
| `settle()`, `wait(ms)` | Esperar a que el backend simulado no tenga nada pendiente y carguen las imágenes; o un tiempo fijo. |
| `shot(parte)` | Una captura: `nombre[-parte][-oscuro].png`. |
| `swipe(desde, hasta)` | Arrastra un dedo entre dos puntos (por CDP: Playwright solo sabe tocar). |
| `calls(comando)`, `called(comando, argumentos)` | Las llamadas al backend; y comprobar que la última llevó esos argumentos. |
| `configure(cambio)` | Cambia lo que simula el backend a mitad del escenario (`config` del mock). |
| `reload()` | Recarga la página, como cuando iOS cierra la app y se vuelve a abrir. |
| `mediaDown` | A `true`, los enlaces de la música y los vídeos no abren. |
| `expect(condición, texto)` | Anota un fallo si no se cumple. |
| `note(texto)` | Una línea más en lo que se dice del escenario: una medida. |

Varios no son solo capturas, sino pruebas: `gestos` y `acciones` (pasar fotos,
cerrar el visor, volver desde el borde, y lo que cada acción le manda al
backend), `abrir` (el progreso, cancelar, que no quepa, que esté en partes),
`mover`, `sin-conexion`, `musica-sin-conexion`, `sesion` (que caduque y se
renueve sola o con el SMS), `volver` (la app cerrada por iOS), `errores`,
`ajustes-app` y `foco` (dónde queda al abrir y cerrar hojas).

Los de subir desde el iPhone están en `ios-uploads.mjs` (`--only subi` los pasa
todos). Los `subir-…` van de los botones a lo que se le manda al backend: fotos,
una sola, archivos, desde Inicio, las que ya están, con datos móviles y sin
permiso. Los `subidas-…` son la hoja y el aviso sobre las pestañas: cada estado,
los conflictos, el tiempo que queda, la letra grande, de lado y ponerse al día al
acabar. `subidas-miles` abre una cola de 4.000: falla si las pinta todas o si
cada cambio repinta la hoja, y dice la tarea más larga.

`cuenta-grande` mide: 40.000 fotos, carpetas de 12.000 archivos y 8.000
canciones con el procesador cuatro veces más lento. Dice los nodos de la
página y la tarea más larga de cada pantalla, y falla si se disparan.

Con `--axe`, pasa axe-core (WCAG 2.1 A y AA) en cada captura, sobre la hoja
abierta o sobre la página; lo que encuentra se lista al final y queda en
`axe.json`, sin hacer fallar la pasada. Sin la regla `meta-viewport`: la app no
se amplía pellizcando, como cualquier app del iPhone, y su letra sigue el
tamaño del sistema.

No compara con una línea base, como hace `capture.mjs`. Y Chrome no es el
WebKit del iPhone: sirve para la composición y el comportamiento, no para dar
por buena la app (ver «En el simulador» en `IOS.md`).

## Comparar capturas (`compare.mjs`)

```sh
node scripts/ui-harness/compare.mjs <base> <nuevas> [--threshold 0] [--color 0.1]
     [--include-aa] [--partial] [--exclude patrón[,patrón…]] [--report carpeta]
```

Empareja los PNG de las dos carpetas por nombre y los compara con
[pixelmatch](https://github.com/mapbox/pixelmatch). Las dos ejecuciones tienen
que ser del mismo Chrome y la misma escala.

| Opción | Qué hace |
| --- | --- |
| `--threshold 0.5` | Porcentaje de píxeles distintos que se tolera en una captura antes de darla por cambiada. Por defecto 0: cualquier píxel distinto cuenta (dos ejecuciones sin cambios dan 0). |
| `--color 0.1` | Sensibilidad de pixelmatch a la diferencia de color de un píxel (0 a 1; más bajo, más estricto). |
| `--include-aa` | Cuenta también los píxeles que pixelmatch toma por suavizado de bordes (por defecto no cuentan). |
| `--partial` | Solo compara las capturas que hay en `<nuevas>` (tras un `capture.mjs --only …`): no da por faltantes las demás. |
| `--exclude 19-,*-dark.png` | No compara esas capturas (parte del nombre, o patrón con `*`); salen como excluidas en el informe. |
| `--report carpeta` | Dónde dejar el informe (por defecto, `<nuevas>/comparacion/`). |

Deja en la carpeta del informe:

- `informe.md`: resultado, umbral, y las listas de **cambiadas** (píxeles distintos,
  porcentaje y el rectángulo que los encierra), **faltan** (en la base y no en
  las nuevas: un escenario que ya no llega a su captura), **sin base** (nuevas,
  p. ej. un escenario añadido o un `-ERROR.png`) y excluidas.
- `informe.json`: lo mismo, para leerlo desde un programa.
- Por cada captura cambiada, una imagen con el mismo nombre: base, nueva y las
  diferencias (en rojo sobre la base apagada; en amarillo, el suavizado), en ese
  orden, una al lado de otra.

Sale con código 0 si no hay cambios por encima del umbral ni faltan capturas, 1 si
los hay y 2 si los argumentos están mal.

### Qué se hace estable

Dos ejecuciones seguidas sin cambiar nada dan las mismas capturas, píxel a píxel
(comprobado el 7 dic 2026: dos ejecuciones completas, 82 de 82 iguales; y otra
posterior frente a la línea base, 83 de 83; con Actividad, 99 de 99; con la fase 3B, 114
de 114; con sus arreglos tras la prueba en la app, 117 de 117; con la fase 4, 138 de 138). Lo que variaba y cómo se
fija:

| Qué | Por qué variaba | Cómo se fija |
| --- | --- | --- |
| Mapa de Lugares | Teselas de la red: cuáles han llegado y con qué fundido al capturar, y los cambios de OpenStreetMap. | Tesela de relleno local (`placeholderTile` en `media.mjs`); `--osm-tiles` para ver las reales. |
| Velocidad y tiempo restante de las transferencias | La app los calcula con `performance.now()` entre eventos que el arnés espacia con `setTimeout` (300 ms ± lo que tarde). | `__harness.progress` emite cada evento con `performance.now()` fijado en su paso exacto (`stable.js`). |
| Posición del reproductor | La canción sigue sonando entre el salto a 1:04 y la captura (1:04 o 1:05, y la barra). | El escenario pone `playbackRate = 0` antes de saltar: sigue «sonando» (botón de pausa), quieta en 1:04. |
| Indicadores de carga, barras indeterminadas, aparición de avisos y menús, fundido del pase de fotos | Animaciones a medias al capturar. | Capturas con las animaciones paradas (ver arriba). |
| Lo que depende de «hoy» (filtro de fechas de «Subir desde Fotos», «hace 40 min») | El día en que se ejecuta. | `Date` empieza siempre el 7 dic 2026 a las 15:20 (Madrid) y avanza con la página (`stable.js`). |

No queda ningún escenario excluido. Si alguno vuelve a variar, se puede dejar fuera
con `--exclude` mientras se arregla (y anotarlo aquí). Lo que no se fija: el Chrome
instalado. Al actualizarse puede cambiar el dibujo de las letras en todas las
capturas; entonces se rehace la línea base entera en un commit aparte, sin cambios
de la interfaz (`INDEX.md` dice con qué Chrome se hizo).

## Cada cambio de la interfaz

Antes de dar por bueno un cambio del front (CSS, HTML o `main.ts`), las tres cosas,
desde la raíz del repo (`scripts/ui-harness/out/` está en `.gitignore`):

```sh
# 1. Capturas nuevas, sin tocar la línea base
node scripts/ui-harness/capture.mjs --out scripts/ui-harness/out/capturas --no-axe

# 2. Comparación con la línea base
node scripts/ui-harness/compare.mjs design/diagnostico/capturas scripts/ui-harness/out/capturas

# 3. Accesibilidad: nada de lo que pasaba puede fallar ahora
node scripts/ui-harness/a11y.mjs --no-build --out scripts/ui-harness/out/a11y \
     --baseline design/diagnostico/a11y.json
```

- Si `compare.mjs` da 0 cambiadas y 0 faltan, el cambio no se ve (lo que pide,
  por ejemplo, la fase 1 del rediseño: tokens y capas sin cambio visual).
- Si hay cambiadas, se mira cada imagen de `out/capturas/comparacion/`. Las que
  cambian a propósito se rehacen en la línea base y van en el mismo commit que el
  cambio: `node scripts/ui-harness/capture.mjs --only nombre[,nombre…]` (escribe en
  `design/diagnostico/capturas/`); después se repiten 1 y 2 hasta que no quede nada
  sin explicar. Las que no se esperaban son un fallo del cambio.
- Si `a11y.mjs --baseline` dice que algo empeora, es un fallo del cambio. Si algo
  mejora, se rehace la base con `node scripts/ui-harness/a11y.mjs` y va en el commit.
- Para revisar solo unas pantallas mientras se trabaja:
  `capture.mjs --only carpeta,busqueda --out scripts/ui-harness/out/parcial` y
  `compare.mjs design/diagnostico/capturas scripts/ui-harness/out/parcial --partial`.

Un escenario puede además comprobar algo y fallar si no se cumple (después de su
captura, para que se vea): `lugares-mapa-encima` falla si algún punto del mapa de
Lugares queda por encima de «Ajustes» o de Actividad superpuesta (a 900 px),
`transferencias-sesion-caducada`, si el diálogo de login se abre solo al pausarse la
cola por la sesión, y `sesion-web-caducada-sola`, si se abre solo cuando el `status`
que manda el backend para mantener viva la sesión la encuentra caducada.

## Comprobaciones de accesibilidad (`a11y.mjs`)

Recorre la interfaz con el teclado y la mide, con el mismo mock y los mismos datos
que las capturas. Cada comprobación anota afirmaciones de lo que debería cumplirse
(«ok» / «FALLO») y datos medidos («·»): sirven de lista de requisitos para el
rediseño, que debería pasarlas. El diagnóstico que las usa está en
`design/diagnostico/accesibilidad.md`.

```sh
node scripts/ui-harness/a11y.mjs              # compila y pasa todas
node scripts/ui-harness/a11y.mjs --no-build --only menu,dialogos
node scripts/ui-harness/a11y.mjs --list       # las comprobaciones
```

| Opción | Qué hace |
| --- | --- |
| `--only nombre[,nombre…]` | Solo esas comprobaciones (por nombre o parte del nombre); el resto de `a11y.json` se conserva. |
| `--no-build` | Usa el `dist/` que haya. |
| `--port 5198` | Puerto del `vite preview` propio (5198 por defecto, para no chocar con `capture.mjs`). |
| `--strict` | Sale con código 1 si alguna afirmación falla (para usarlo como prueba del rediseño). |
| `--baseline a11y.json` | Compara con esa base: lista lo que pasaba y ahora falla (o ya no se comprueba) y lo que fallaba y ahora pasa, y sale con código 1 si algo empeora. Es la puerta de cada cambio mientras `--strict` no pueda pasar. |
| `--out carpeta` | Escribe `a11y.json`, `axe-oscuro.json` y `accesibilidad/` en esa carpeta en lugar de en `design/diagnostico/`. |
| `--headed` | Chrome con ventana. |

Salida:

- `design/diagnostico/a11y.json`: por comprobación, sus afirmaciones (`ok`: true/false, o null si es un dato) con el texto y los datos (paradas de Tab, nombres accesibles, medidas).
- `design/diagnostico/axe-oscuro.json`: axe-core (`wcag2a`, `wcag2aa`, `wcag21aa`) en modo oscuro, por pantalla y estado.
- `design/diagnostico/accesibilidad/*.png`: capturas de apoyo (zoom, foco, menús en oscuro) y `ERROR-*.png` si una comprobación falla al ejecutarse.

Qué comprueba:

| Comprobación | Qué mira |
| --- | --- |
| `tab-raiz` | Orden de Tab en la raíz, paradas hasta la lista y el indicador de foco de cada parada, medido en píxeles (con foco frente a sin foco: cuántos píxeles cambian con contraste ≥ 3:1 frente al perímetro). Deja recortes del foco (`foco-*.png`). |
| `tab-lista` | Cuántos Tab cuesta atravesar la lista de «Viajes» (se espera una sola parada con flechas dentro), y que la cabecera sea una parada con → ← entre sus botones de orden. |
| `lista-teclado` | Barra lateral con Intro, ↓/↑, Intro, ⌘↑, Espacio (vista previa), el visor (Tab, Espacio en un botón, Esc) y dónde queda el foco tras cada paso. |
| `filas-virtuales` | Si Cámara (en lista), Álbumes, Carpetas de música, Personas y Lugares (lista) se abren con el teclado. |
| `cuadricula-fotos` | La cuadrícula de Cámara: `grid` con nombre, multiselección y tamaño (`aria-rowcount`, `aria-colcount`), una sola parada de Tab, ← → ↑ ↓ y ⇧ con el foco y la selección, el nombre de cada celda («IMG_….jpg, foto, 7 nov 2026»), Espacio (vista previa) y Mayús+F10 (menú) con el foco de vuelta en la celda, Tab fuera, el raíl, Lista/Galería y el deslizador con nombre; y las caras de Personas, que se abren con ↓ e Intro. |
| `menu-contextual-teclado` | Shift+F10 / tecla de menú y si Renombrar, Mover, Copiar y Compartir tienen otro camino sin ratón. |
| `menu-subir` | `aria-haspopup`/`aria-expanded`, foco al abrir, ↓, Fin, Tab y Esc (y adónde vuelve el foco). |
| `dialogos`, `dialogo-login` | Foco al abrir (en Ajustes, su título; también con ⌘,) y al cerrar, Esc desde un campo de Ajustes, Tab atrapado, nombres de los campos, errores anunciados (región viva o `aria-describedby`), roles de la lista de «Mover a…» (`listbox`/`option`), el foco tras entrar en una carpeta y sus flechas (← sube con el foco en la carpeta de la que sale). |
| `transferencias` | Actividad: nombre del botón de la barra con la cuenta, `aria-expanded`, el foco al abrir, el panel como región `complementary` con nombre, Tab hasta su primer botón, `role=progressbar` con valor y texto, botones que nombran su archivo, los errores enteros (no solo en `title`), la región viva de los hitos (Pausar sí, el progreso no), Esc (acoplado: el foco vuelve al botón; superpuesto a 900 px: además lo cierra) y F6 entre barra lateral, contenido y Actividad. |
| `avisos` | Región viva, `role=alert` en errores, Tab (o F6) hasta el botón de un aviso, cuánto duran en pantalla (≥ 10 s; los errores, ≥ 20 s) y que se pausen con el ratón encima o el foco dentro y se vayan al dejarlos. |
| `orden-columnas` | `aria-sort` en la cabecera ordenada. |
| `nombres` | Controles sin nombre, nombres con emoji, botones repetidos, landmarks, encabezados y los nombres de la barra lateral cuando se estrecha. |
| `objetivos` | WCAG 2.5.8 (24×24 o separados) en raíz, selección, menú, Actividad, Ajustes, Papelera, Fotos y reproductor. |
| `contraste-no-texto`, `contraste-no-texto-oscuro` | 1.4.11: bordes de campos y buscador, fila seleccionada, anillo de foco, segmentado, pistas de progreso (su contorno, si lo tienen, frente al panel; el relleno frente a su interior), separador de la ruta. El fondo de una fila se mide en su celda del nombre (desde la fase 3A lo pintan las celdas, para poder redondear la selección) y el anillo, con el color que toma donde se pinta (dentro de una fila seleccionada, el blanco). |
| `axe-estados`, `axe-oscuro` | axe en estados que `capture.mjs` no cubre (menú con foco, insignia, arrastrar) y todas las pantallas principales en oscuro. |
| `zoom` | `zoomHotkeysEnabled` en `tauri.conf.json`, y la interfaz a 640×400, 550×360 y 450×300 (200 % de 1280×800, de la ventana por defecto y de la mínima): controles cortados, textos recortados, barra lateral solo con iconos (con el cajón abierto); espaciado de texto de 1.4.12. |
| `columnas-y-barra` | Sin `@container` en el CSS; y con Actividad acoplada (1280, 1100, Papelera a 1100), superpuesta a 900, a 900, 550×360, 450×300, con el zoom de la vista a 160 % (como el de WKWebView: 688×450 de vista con `Emulation.setDeviceMetricsOverride`) y con `zoom: 1.6` en `<html>`: Recargar a la vista y sin tapar, las columnas que tocan por el ancho medido de la lista (Añadido por debajo de 720, Fecha de 520; en Papelera, Borrado antes que Se borra) con el nombre ≥ 240 px, y la barra sin controles cortados. |
| `atajos-menu` | ⌥⌘L (también desde el buscador; ⌥⌘0 ya no), ⌃⌘F sin tomar (es del menú), ⌘F, ⌘= ⌘− ⌘0 tomadas (para que el menú no amplíe otra vez), y las órdenes de la barra de menús simuladas: Actividad, Ajustes… (foco y Esc), la barra lateral en ancho y en cajón (y lo que dice el menú), nada con un diálogo abierto, Ampliar, y la misma orden por tecla y por menú una sola vez. |
| `colores-forzados` | Con `forced-colors: active` (contraste alto de Windows): foco de los elementos de menú, fila seleccionada, lugar activo y segmentado. |
| `movimiento-reducido` | Con `prefers-reduced-motion: reduce`, animaciones que siguen (infinitas o no). |

Las utilidades que se inyectan en la página (contraste, fondo efectivo, área visible,
objetivos y su tamaño, textos recortados) están en `a11y-page.js`. Los nombres y
estados salen del árbol de accesibilidad de Chrome (CDP), no de los atributos: lo que
recibiría un lector de pantalla en Chrome; VoiceOver con WKWebView puede diferir.
Las comprobaciones localizan elementos por los `id` de hoy: si el rediseño los
cambia, hay que actualizar los selectores, no las afirmaciones.
