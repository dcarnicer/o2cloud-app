# Cúmulo en el iPhone

Solo para iPhone, con iOS 17 o posterior, y solo para cuentas de O2 Cloud. La
primera versión pública es la 1.0.0. El código está en la rama `ios`, con los otros
archivos que aquí se citan.

Entra en O2 Cloud y enseña la cuenta con una interfaz propia del teléfono:
cuatro pestañas (Inicio, Archivos, Fotos y Música), ver fotos y vídeos, oír la
música, con sus portadas y su calidad, abrir documentos y PDF, guardar o compartir
archivos, y ordenar: mover, copiar, renombrar, crear carpetas y la papelera. Y sube las fotos y los archivos
que se elijan, y solas las fotos nuevas si se activa: ver [Subir](#subir) y
[La copia automática](#la-copia-automática).

Falta por saber **cada cuánto pide el SMS** con una cuenta de verdad: ver
[La prueba de la sesión](#la-prueba-de-la-sesión).

## Cómo está hecho

- **Backend:** el mismo de escritorio. En iOS, `cli::run_inner` llama al CLI
  dentro del proceso (`src-tauri/src/embedded.rs`) en vez de lanzarlo; el resto
  de los comandos no se entera. Ver `src-tauri/vendor/README.md`.
- **Interfaz:** propia, en `src-ios/`. Es también la de Android, que se cuenta en
  [ANDROID.md](ANDROID.md): lo que cambia lo dice `phone.ts`. Comparte con `src/` los colores, los
  iconos, la cuadrícula de fotos (`photo-grid.ts`) y la lógica sin pantalla
  (la cola del reproductor, los plurales, la sesión).
- **Login:** `src-tauri/src/ios_login.rs` y `login_ios.m`. Una vista web que
  recuerda el inicio de sesión de Telefónica, como un navegador. Primero prueba
  oculta; si Telefónica pide algo, se enseña. La interfaz también puede pedirlo
  callado (`quiet`): entonces falla en vez de enseñarse. Qué hacer en cada
  momento lo decide `Progress`, aparte de la vista web, para probarlo en
  cualquier sistema. WebKit pierde las cookies «de sesión» cuando iOS cierra la
  app, así que se guardan aparte (`ios-sign-in.plist`, que no entra en las copias
  de seguridad). Cerrar sesión lo borra todo.
- **La sesión:** la guarda el CLI, con sus secretos en el llavero de iOS. Tanto el
  llavero como `ios-sign-in.plist` se leen con el iPhone bloqueado, si se ha
  desbloqueado desde que se encendió: la música lo necesita.
- **Lo que se le pide a iOS:** `src-tauri/src/ios_app.rs` y `ios_app.m`.
  - `ios_file` trae un archivo entero y lo enseña con Quick Look o abre la hoja
    de compartir. Lo que Quick Look no sabe enseñar, se comparte. Antes mira si
    cabe (deja 200 MB libres). Si la descarga se corta, la intenta tres veces
    más. Mientras baja, la pantalla no se apaga, e iOS deja seguir un rato si se
    sale de la app. `ios_file_cancel` la para. Se guarda un solo archivo, el
    último, en la caché, y se borra al volver a abrir la app.
  - `ios_update` busca en GitHub una release `ios-v…` más nueva, también entre
    las marcadas como preliminares, como la 0.1.0 y la 0.2.0. `ios_open_page` abre
    las páginas del proyecto, y ninguna otra.
  - `ios_about` da la versión, el modelo de iPhone y el CLI de dentro.
  - Subir está aparte, en `ios_uploads.rs` y `uploads_ios.m`: ver
    [Subir](#subir).
  - Al arrancar, dice a iOS que el sonido es música (para que siga con el
    teléfono bloqueado) y pinta la vista web del color de la pantalla de
    arranque. La página no se enseña hasta que sabe dónde están la isla y el
    borde de abajo: si no, da un salto al abrirse.
- **Configuración:** `src-tauri/tauri.ios.conf.json` (con la versión de la app
  del iPhone, aparte de la de escritorio) y el proyecto de Xcode en
  `src-tauri/gen/apple`. `src-tauri/Info.ios.plist` se mezcla en el `Info.plist`
  al compilar: las escenas, la música en segundo plano, los permisos para leer
  Fotos y para guardar en ellas, y la tarea con la que siguen las subidas. La
  ventana la crea `lib.rs` (no la configuración): ver
  [Lo que pide WebKit](#lo-que-pide-webkit).

## La interfaz

Abajo, cuatro pestañas; cada una guarda su pila de pantallas (se vuelve con el
botón de arriba o arrastrando desde el borde izquierdo, y tocar la pestaña en la
que se está lleva a su principio).

| Pestaña | Qué tiene |
| --- | --- |
| **Inicio** | Buscar (con Filtros), el espacio y las carpetas usadas, Recientes, Documentos, Enlaces compartidos, Papelera, qué ocupa sitio y Ajustes (el engranaje, con un punto si hay versión nueva). |
| **Archivos** | Las carpetas de la cuenta: lista o cuadrícula, orden, buscar dentro, nueva carpeta. |
| **Fotos** | Cámara por años, meses o días, Momentos, Lugares (lista, sin mapa) y Personas, donde se pone o se cambia su nombre y se junta con otra. |
| **Música** | Canciones, Carpetas, Álbumes, Artistas y Géneros, con el reproductor pequeño sobre las pestañas y el grande al tocarlo. Ver [La música](#la-música). |

Al tocar un archivo:

- **Una foto, un vídeo o un PDF** se abren en el visor: deslizar para pasar,
  pellizcar o tocar dos veces para ampliar, deslizar hacia abajo para cerrar. El
  vídeo se ve sin descargarlo. Del PDF sale la primera página, y «Ver el PDF
  entero» lo abre con Quick Look.
- **Una canción** suena, con las demás de la carpeta detrás.
- **Un documento** se descarga y se abre con Quick Look.
- **Lo demás** abre su menú.

El menú es el mismo en «⋯» y al mantener pulsado: Guardar o compartir, Compartir
enlace, Renombrar, Mover a, Copiar a, Mostrar en su carpeta, Información y Mover
a la papelera. Los documentos llevan también Abrir. Una carpeta no se puede
guardar ni compartir como archivo, solo su enlace.

- **Guardar o compartir** descarga el archivo y abre la hoja de iOS. A partir de
  300 MB pregunta antes, y se puede cancelar.
- **Mover y copiar** eligen la carpeta en una hoja, que empieza en la última
  usada y deja crear otra. Si O2 no deja, lo dice ahí mismo. Una carpeta de más
  de 1.000 elementos se mueve por partes, con la app abierta.
- **La papelera** restaura, borra para siempre y se vacía.

### La música

O2 dice de cada canción su título, su artista, su álbum y lo que dura, por sus
etiquetas. Solo cuenta como música los MP3, M4A y WAV: un FLAC sale en Archivos, no
aquí.

**Carpetas** es la música por las carpetas de la cuenta, sin las que no tienen
ninguna canción (`music-folders.ts`). Empieza en la primera donde hay algo que elegir:
si todo está en «Música», en lo que hay dentro. Una carpeta con las canciones de un
solo álbum se enseña como un álbum.

**La portada y la calidad** no las da O2: la app las lee del archivo de cada canción,
sin descargarlo (`song_pictures.rs` y `audio_meta.rs`).

- La portada es la que lleva dentro la canción (las etiquetas ID3 de un MP3, o las de
  un M4A), hasta 8 MB. Si no lleva, la imagen de su carpeta que se llame `cover`,
  `folder`, `front`, `portada`… Si tampoco, el nombre del álbum sobre un color. También
  sale en la pantalla de bloqueo.
- La calidad es una etiqueta en cada fila («MP3 320», «ALAC», y con más que un CD «ALAC
  24/96»), entera en el reproductor. En un álbum va en su cabecera, y si es la misma en
  todas, no se repite en cada canción.
- Se lee solo de lo que está a la vista: unos 32 KB por canción, más la portada, una vez
  por álbum. Una canción se lee una vez, y también con datos móviles.
- Queda en la caché, en `music/`: las portadas a 640 px, 120 MB como mucho, y al pasar de
  ahí se van las más antiguas. «Vaciar la caché» y cerrar sesión las borran. Si una
  canción no tiene portada, se vuelve a mirar a los siete días.

### Subir

Con «+» en Inicio, en Fotos o en una carpeta. Lo que sigue vale también para lo que
sube [la copia automática](#la-copia-automática).

- **Las fotos y los vídeos** van a la raíz, como los que sincroniza el móvil, y así
  salen con ellos en Cámara. Sube el original, con la fecha en que se hizo, y de
  una Live Photo también su vídeo.
- **Los archivos** van a la carpeta abierta; desde Inicio se pregunta cuál.
- **Antes de subir** mira si ya están en O2. Los que ya están en su sitio no se
  repiten, y si hay copias en otra carpeta se puede elegir.
- **La cola es la del escritorio** (`queue.rs`): de una en una, sigue tras cerrar la
  app, reintenta lo que se corta, y los de más de 4 GB van en partes. En la hoja
  «Subidas» se pausa, se quita, se reintenta y se contesta cuando O2 ya tiene otra
  versión. Se abre desde Inicio o desde el indicador que sale sobre las pestañas.
- **Con datos móviles** no sube, salvo que se diga: para siempre en Ajustes, o solo
  para lo que hay en la cola.
- **Sin red o sin sesión** esperan en su sitio y siguen solas. No cuenta como fallo.
- **Al salir de la app**, desde iOS 26 siguen mientras duren, con su progreso en la
  pantalla de bloqueo (`BGContinuedProcessingTask`). Con un iOS anterior, o si no lo
  concede, iOS da más o menos medio minuto: después vuelven a la cola y siguen al
  abrir la app.

Para subir una foto hace falta el permiso de Fotos: el selector de iOS, sin él, no da
el original ni con qué saber si ya está en O2. Con acceso solo a algunas fotos se
puede elegir cualquiera, pero las demás no se pueden leer, y se dice cuántas son.

De los archivos, iOS da una copia, que ocupa sitio en el iPhone hasta que está
arriba. Se guardan en `ios-picked`, en los datos de la app y fuera de las copias de
seguridad.

### La copia automática

Apagada, hasta que se activa en Ajustes: «Subir las fotos nuevas». Pide el permiso de
Fotos entero (con algunas no se sabe cuáles son nuevas). Está en `ios_backup.rs`.

- **Qué sube:** las fotos y los vídeos que lleguen al iPhone desde ese momento, a la
  raíz, como la app de O2. «Subir también las anteriores» mira cuáles faltan, dice
  cuántas son y lo que ocupan, y pregunta. Los vídeos se pueden dejar fuera. El vídeo
  de las Live Photos no sube si no se pide, y nunca suelto si la foto ya estaba. Lo que
  se elige a mano pasa delante en la cola.
- **No repite nada:** mira la cuenta entera antes de poner algo en la cola, y otra vez
  antes de subirlo, lo haya subido quien lo haya subido. Ver
  [Los duplicados](#los-duplicados).
- **No borra nada**, ni en O2 ni en el iPhone. Lo que se borra en O2 después de subir no
  vuelve a subir, ni lo que se quita de «Subidas».
- **Cuándo:** al abrir la app, al volver a ella y al haber otra red. Con la app cerrada,
  iOS la despierta cuando quiere: unos segundos (`BGAppRefreshTask`) o unos minutos,
  casi siempre cargando y sin usarse (`BGProcessingTask`). No hay hora fija, y si se
  cierra deslizándola en el selector de apps, puede no hacerlo hasta abrirla otra vez.
- **Con qué red:** con Wi‑Fi, o con datos móviles si se permiten siempre en Ajustes.
  «Subir ahora» con datos vale para lo elegido a mano, no para la copia.
- **De quién es:** de la cuenta con la que se activó. Con otra sale apagada, y al volver
  a entrar con la primera, sigue. Tras restaurar el iPhone desde una copia, las fotos
  cambian de identificador y las reconoce.
- **Lo que falla** se intenta tres veces más, con una hora entre medias, y después queda
  en «Subidas».

Lo que recuerda (qué fotos ya ha mirado) está en `ios-backup.json`, en los datos de la
app. Si se pierde, solo tiene que mirar otra vez.

#### Los duplicados

Las reglas están en `same_photo.rs`, y sirven igual en «Subir desde Fotos» del
escritorio. O2 no da la huella de un archivo, solo su nombre, su tamaño y su fecha, y
la fecha es la hora local como si fuera UTC. Una foto ya está si:

- la subió Cúmulo, en este aparato o en otro (la biblioteca de subidas);
- hay un archivo del mismo tamaño exacto con su nombre, aunque lleve ` (1)`, otra
  extensión o la fecha detrás; o con su mismo momento, salvo la zona horaria;
- hay uno del mismo tamaño y nada más en común, y al descargarlo es idéntico (hasta 64
  MB y cuatro archivos);
- hay otra versión: el mismo nombre y momento con otro tamaño, que es lo que pasa al
  editarla en el iPhone. La app de O2 la sube otra vez. Si el iPhone tiene dos fotos de
  ese mismo momento, sí se sube: no se sabe cuál de las dos es la que está.

Si O2 se queda una foto pero su respuesta se pierde, se espera antes de reintentar y se
busca primero en la cuenta. Lo que no se puede evitar: que la app de O2 suba una foto a
la vez que Cúmulo. Conviene desactivar su copia, y la app lo dice al activar esta.

Un RAW con su JPEG son dos archivos: si solo está el JPEG, el RAW sigue sin comprobarse.

### Lo demás

Todo lo que borra pregunta antes, en una hoja de la propia app: iOS no tiene
aquí los diálogos nativos del escritorio (`capabilities/ios.json` solo da
`core:default`). En la cuadrícula de Fotos, pellizcar cambia el tamaño de las
miniaturas.

**Buscar** tiene el botón «Filtros», junto al campo. Abre una hoja con el tamaño (más
de 10 MB, 100 MB, 1 GB o 4 GB), la fecha (última semana, último mes, este año, o entre
dos fechas; la del archivo o la de cuando se añadió a O2), el nombre (un patrón, como
`IMG_*.heic`) y el orden. Cada filtro puesto sale como una etiqueta que se quita. Con
filtros se puede buscar sin escribir nada. El CLI cuenta los días en UTC. Un patrón
como `*.mp4` no encuentra los archivos que están en partes.

**Personas**, en Fotos: en el menú «⋯» de la pantalla de cada una (o al mantener
pulsada su tarjeta), «Poner nombre» o «Cambiar nombre», y «Es la misma persona que…»,
que deja elegir otra y enseña las dos caras («Desaparece» y «Se queda») antes de
«Fusionar». O2 no permite deshacer la fusión, y se dice antes. La fusión se manda una
sola vez y nunca se repite sola; si falla a medias, se vuelven a leer las personas y
se dice.

**La bienvenida** dice por qué esta app y no la oficial. Solo lleva lo que se puede
comprobar: lo que hace Cúmulo y, de la otra, lo que ocupa. De su
[ficha de la App Store](https://apps.apple.com/es/app/o2-cloud/id6449032183), el 30 de
diciembre de 2026: 378,8 MB, la versión 4.0.5. Cúmulo ocupa 12,8 MB instalada. Los dos
números están escritos en `main.ts`: se miran otra vez en cada versión.

**Ajustes:** la cuenta, el tema (automático, claro u oscuro), la sesión, la copia
automática, subir con datos móviles, lo que ocupa la caché y vaciarla, la versión,
buscar una nueva, las licencias y «Copiar diagnóstico»: la versión, el iPhone, cómo va
la copia automática, cuántas veces la ha despertado iOS y los últimos errores, sin
nombres, rutas, enlaces ni teléfono.

**Cuando algo falla:**

- **Sin conexión**, un aviso fijo lo dice y se ve lo último guardado. La app
  prueba cada 15 segundos, y al volver pone al día lo que se ve. La música espera
  y sigue sola.
- **Con la sesión caducada**, se renueva sola y se repite lo que se pidió. Si hace
  falta el SMS, sale la página de Telefónica. Si se cierra sin entrar, queda un
  aviso con «Entrar» y no vuelve a salir hasta que se pide algo.
- **Los errores de O2** se dicen con palabras del teléfono (`errors.ts`).

**Al volver:** si iOS cerró la app, se abre en la pestaña, la pantalla y la
altura de antes, durante 24 horas; Buscar no se vuelve a abrir. Pasados diez
minutos fuera, lo que se ve se recarga.

**Lo que no hace todavía:** subir o descargar carpetas enteras, actuar sobre varios archivos a la vez, abrir o cambiar los que
están en partes (se ven, pero se llevan desde el ordenador), el mapa de Lugares, el
panel de Actividad, ListenBrainz y Movistar Cloud.

| En `src-ios/` | Qué es |
| --- | --- |
| `main.ts` | El arranque: la bienvenida, las pestañas, los avisos de conexión y de sesión, y volver a la app. |
| `shell.ts`, `sheets.ts`, `dom.ts` | El armazón (pestañas, pilas de pantallas, barra), las hojas, menús y avisos, y lo mínimo para crear elementos. |
| `backend.ts` | Las llamadas al backend: la sesión y la conexión, los listados, las miniaturas en tandas y los enlaces de vídeo. |
| `load.ts` | Cómo se carga una vista: lo guardado, lo de ahora, el fallo y reintentar; y las listas largas, por tandas. |
| `errors.ts` | Los errores del backend, dichos para el teléfono. |
| `where.ts` | Dónde se estaba, para volver ahí. |
| `log.ts` | Los últimos errores, sin nada de la cuenta, para «Copiar diagnóstico». |
| `home.ts`, `browse.ts`, `search.ts`, `more.ts` | Inicio; las carpetas y lo que se hace con un archivo; Buscar; Enlaces compartidos y Papelera. |
| `search-filters.ts`, `search-sheet.ts` | Los Filtros de Buscar: lo que se elige y se manda, y la hoja. |
| `move.ts` | «Mover a…» y «Copiar a…»: elegir la carpeta. |
| `handoff.ts` | Traer un archivo entero para abrirlo o compartirlo, con su progreso. |
| `pick.ts` | Elegir qué subir, el permiso de Fotos y lo que se pregunta antes. |
| `uploads.ts`, `uploads-sheet.ts` | Seguir la cola, el indicador y el aviso del final; la hoja «Subidas». |
| `queue.ts` | La lógica sin pantalla de las subidas: por cuál va, cuánto queda y qué se dice en cada estado. |
| `backup.ts`, `backup-text.ts` | La copia automática en Ajustes, y cómo se dice cómo va. |
| `settings.ts` | Ajustes, el tema y el aviso de versión nueva. |
| `licences.ts` | Las licencias de lo que lleva la app, para Ajustes. |
| `photos.ts`, `viewer.ts` | Fotos y el visor. |
| `people.ts`, `people-sheets.ts` | Personas: poner o cambiar un nombre, y juntarla con otra. |
| `music.ts`, `player.ts` | Música y el reproductor, con los mandos de la pantalla de bloqueo. |
| `music-folders.ts` | La música por carpetas: el árbol que hacen las rutas de las canciones. |
| `song-info.ts` | La portada y la calidad de cada canción: qué se pide y cuándo. |
| `files.ts` | La lógica sin pantalla (tipos, orden, fechas, grupos de fotos). |
| `ios.css`, `styles/` | Los estilos: medidas del iPhone, zonas seguras, claro y oscuro. |

`files.ts`, `queue.ts`, `errors.ts`, `log.ts`, `where.ts`, `people.ts`,
`music-folders.ts` y `search-filters.ts` no tocan la pantalla: sus pruebas son `tests/web/ios-*.test.ts`
(`npm run test:web`).

Para verla sin teléfono ni simulador, con datos inventados:

```sh
node scripts/ui-harness/ios.mjs      # capturas en scripts/ui-harness/out/ios/
```

Compila `src-ios`, la abre en Chrome con la pantalla de un iPhone y recorre cada
pantalla, también los gestos y lo que cada acción le manda al backend (ver
`scripts/ui-harness/README.md`). Chrome no es el WebKit del iPhone: lo que
depende de él se prueba [en el simulador](#en-el-simulador) o en el teléfono.

### Lo que pide WebKit

Lo que en Chrome no se ve y en el iPhone sí; cada cosa está donde se dice:

- **Pellizcar no amplía la app.** `user-scalable=no` en `index.html` y
  `touch-action: pan-x pan-y` en `styles/base.css`. Solo el visor y la
  cuadrícula de fotos hacen algo con dos dedos, y la cuadrícula descarta el
  toque con el que WebKit acaba el gesto (`photos.ts`).
- **El foco no deja un marco.** Una hoja o el visor se quedan ellos con el foco
  al abrirse (`show` en `sheets.ts`): si lo recibe su primer botón, iOS lo
  rodea con el marco de teclado.
- **El teclado sale con el toque.** Buscar enfoca su campo dentro del toque que
  abre la pantalla; un foco que llega después, por su cuenta, no lo saca. Sin
  la barra de flechas que iOS pone encima del teclado en una vista web: por
  eso la ventana se crea en `lib.rs` (`with_input_accessory_view_builder`) y
  en `tauri.ios.conf.json` lleva `create: false`. Arrastrar los resultados lo
  esconde.
- **Girado, los márgenes de la isla.** Sin `UIApplicationSceneManifest`
  (`src-tauri/Info.ios.plist`) la ventana gira pero `env(safe-area-inset-*)`
  se queda con los valores de estar de pie.
- **Compartir un enlace pide otro toque.** iOS solo abre su hoja desde un toque,
  y crear el enlace tarda: primero se enseña y después se comparte (`linkSheet`
  en `browse.ts`). La de un archivo la abre `ios_app.m` y no tiene ese límite.
- **La página puede morir sola.** iOS cierra su proceso cuando necesita memoria,
  y se quedaría en blanco: `lib.rs` la recarga (`on_web_content_process_terminate`)
  y `where.ts` la devuelve a donde estaba.
- **Los mandos de música, con la música sonando.** Registrados antes, WebKit no
  se los pasa a iOS, que en vez de «anterior» y «siguiente» pone saltos de 15
  segundos (`takeControls` en `player.ts`).
- **Una columna de cuadrícula, con su ancho dicho.** Con `auto`, y dentro algo que
  mide un tanto por ciento de ella, al girar se ensancha más que la pantalla
  (`.sheet-content` en `styles/sheets.css`).
- **La letra del sistema.** Todo crece con el tamaño de letra de iOS menos lo
  que tiene un alto fijo (las barras, las pestañas, el mes de la cuadrícula),
  que crece hasta donde cabe: `min(rem, px)`.

## Compilar

Hace falta Xcode con la plataforma iOS (`xcodebuild -downloadPlatform iOS`),
CocoaPods, libimobiledevice y los targets de Rust `aarch64-apple-ios` y
`aarch64-apple-ios-sim`.

```sh
npm install
src-tauri/vendor/fetch-cli.sh
npx tauri ios dev "iPhone 17"     # en el simulador
```

En un iPhone conectado, con el modo desarrollador activado y el equipo de
desarrollo de Apple en el entorno (no se guarda en el repo). Así la app lleva
todo dentro y funciona sin el Mac:

```sh
APPLE_DEVELOPMENT_TEAM=XXXXXXXXXX npx tauri ios build --export-method debugging
xcrun devicectl list devices
xcrun devicectl device install app --device <identificador> src-tauri/gen/apple/build/arm64/*.ipa
```

El equipo es el `OU` del certificado «Apple Development», no el código que
lleva en el nombre. La compilación lo escribe en
`gen/apple/o2cloud-app.xcodeproj/project.pbxproj`: se deshace antes de
confirmar (`git checkout -- …`).

La primera vez falla con «Your team has no devices»: ese comando no registra el
iPhone en la cuenta. Se registra una vez, con el iPhone conectado y la cuenta
iniciada en Xcode (Settings → Accounts), y después ya compila:

```sh
cd src-tauri/gen/apple
xcodebuild -project o2cloud-app.xcodeproj -scheme o2cloud-app_iOS -configuration release \
  -destination "id=<identificador>" -allowProvisioningUpdates -allowProvisioningDeviceRegistration build
```

(Acaba con error en el paso de Rust, que necesita a `tauri ios build` en
marcha; para entonces el iPhone ya está registrado y el permiso, creado.)

Con una cuenta de Apple gratuita, el permiso dura 7 días (después la app no
abre y hay que reinstalarla; los datos se conservan) y antes de abrirla por
primera vez hay que confiar en el desarrollador en el iPhone: Ajustes → General
→ VPN y gestión de dispositivos.

Los 7 días cuentan desde que se creó el permiso, no desde que se instala: Xcode
reutiliza el que tiene mientras dure. Para que dé uno nuevo, antes de compilar se
aparta el suyo de `~/Library/Developer/Xcode/UserData/Provisioning Profiles`.

Sin firmar, para Feather, que lo firma con el certificado de cada uno, o para
AltStore y SideStore, que usan su cuenta de Apple:

```sh
npx tauri ios build --target aarch64 --no-sign
```

## En el simulador

```sh
node scripts/ios-sim/sim.mjs build      # la app de pruebas
node scripts/ios-sim/sim.mjs up         # un iPhone 17 sin ventana, y la instala
node scripts/ios-sim/sim.mjs open real  # el backend de verdad, contra un O2 de mentira
node scripts/ios-sim/sim.mjs open mock  # datos inventados: fotos y música
node scripts/ios-sim/sim.mjs down
```

Con la app abierta se le dan toques de verdad (arrastrar, pellizcar, girar, el
teclado, la hoja de compartir), se hacen capturas y se corta la red, la sesión o
una descarga. La pasada que hay que repetir antes de cada versión está en
`scripts/ios-sim/README.md`.

El O2 de mentira es el interruptor de pruebas del CLI (`O2CLOUD_TEST_SERVER`,
solo a 127.0.0.1, y `O2CLOUD_TEST_DIR`), que una compilación de depuración
obedece; el login también. Sus enlaces no son de O2, y la app solo los acepta en esa
compilación (`is_test_url` en `service.rs`): así se ven sus miniaturas y suena su
música. Con `open mock` hay más de todo.

La ventana del simulador la abre Xcode (en Xcode 27, la app DeviceHub: ya no hay
Simulator.app). Para verla ahí, con recarga: `npx tauri ios dev "iPhone 17"`.

Comprobado el 28 de diciembre de 2026 (iPhone 17, iOS 27.3), con datos inventados:

- **Archivos:** un PDF de tres páginas y un Word se abren enteros; «Guardar
  imagen» y «Guardar vídeo» dejan en Fotos el mismo contenido, y «Guardar en
  Archivos», el archivo; cancelar borra lo que iba a medias, y una descarga
  cortada se reintenta sola.
- **Mover y copiar**, y un rechazo de O2: lo dice en la misma hoja y se puede
  repetir.
- **La sesión:** el login a la vista y el callado; si vuelve a preguntar, el aviso
  con «Entrar»; cancelar.
- **Sin red:** lo guardado y el aviso, sin inicio de sesión.
- **Volver** al mismo sitio, tras cerrar la app y tras morir solo la página.
- **La música** sigue con la app fuera y la pantalla bloqueada, pasa a la
  siguiente, y a iOS le llegan todos sus mandos.
- **Las portadas y la calidad** (30 de diciembre): la portada de dentro de un M4A y la
  que hay en la carpeta de un MP3, y la calidad de un ALAC, un MP3 y un AAC, leyendo
  uno o dos trozos de 32 a 64 KB de cada uno. Las carpetas, y la que es un álbum.
- **El arranque**, en claro y en oscuro, sin destello ni salto.
- **La auditoría de accesibilidad de iOS**, limpia en Inicio, Archivos, Música y
  Buscar; en Fotos, Ajustes, el reproductor y el visor avisa de textos pequeños
  para tocarlos, que casi siempre son rótulos.
- **Subir:** fotos, una Live Photo, un vídeo y archivos llegan byte a byte, con su
  fecha. El permiso de Fotos entero, solo para algunas y denegado; lo repetido se
  reconoce. Un vídeo de 4,7 GB sigue por la parte en la que iba. Pausar, cancelar,
  «Quitar todo», y cerrar la app y abrirla. Sin red, con la sesión caducada, con O2
  rechazando un archivo y con una subida cortada, que se reintenta al minuto. Al salir
  de la app siguen unos 30 segundos, y lo que quede, al volver.
- **La copia automática:** sube solo lo que falta, reconoce lo que subió otra app, y no
  repite nada tras reinstalar, con subidas cortadas ni si la respuesta de O2 se pierde.
  Abierta por detrás, sin pantalla, mira, renueva la sesión y sube. Lo que se probó, en
  `PENDING_TESTS.md` §52.
- **Buscar con Filtros y Personas:** el calendario de iOS en los Filtros, y fusionar
  dos personas.
- **La app compilada:** las cookies del login y `ios-logins.json` no entran en las
  copias.

Y en una pasada anterior, con la primera versión de la interfaz: el visor y sus
gestos, el vídeo, tirar para recargar, volver desde el borde, el teclado, la letra
grande y el giro.

El simulador no cifra con el bloqueo, no pinta el reproductor en la pantalla
bloqueada, y no tiene AirDrop ni datos móviles. Tampoco da la tarea con la que siguen
las subidas desde iOS 26 ni las que despiertan la app para la copia automática: **ese
código no se ha ejecutado nunca**. Eso, y la cuenta y el login de verdad, están en
`PENDING_TESTS.md` §49 y §52.

## La prueba de la sesión

Ajustes dice de cuándo es la última sesión y si pidió el SMS, cuántas veces se ha
renovado sola desde entonces, cuánto ha llegado a durar y, si lo volvió a pedir,
al cabo de cuánto. Basta con abrir la app a
ratos durante una semana. Se apunta en el iPhone (`ios-logins.json`: la hora y
si hubo que enseñar el login), y no sale de él.

## Lo que falta por ver

La primera versión pública, la 1.0.0, salió con esta lista (30 de diciembre de 2026).
Marcado: hecho y visto funcionar con datos inventados, en el simulador o en el arnés.
Sin marcar: falta algo que solo se puede ver con un iPhone, con la cuenta de verdad o
con la app publicada. La app ya se usa en un iPhone, pero **los pasos de
`PENDING_TESTS.md` §49, §52 y §53 están sin repasar**.

### 1. Antes de nada

- [x] **Confirmar el trabajo de la rama.**
- [ ] **Primera pasada en el iPhone con la cuenta de verdad.** Lo que nunca se
      ha visto: el login por SMS, subir, y las fotos, el vídeo y la música a través
      del backend de verdad. Pasos en `PENDING_TESTS.md` §49.
- [ ] **La prueba de la sesión**, una semana (ver arriba). Si pide el SMS cada
      día, lo que se deje subiendo se quedará a medias. Con una cuenta de Apple
      gratuita hay que reinstalar antes de que caduque el permiso, a los 7 días.

### 2. Que aguante

- [x] **Sin red o con mala red.** El aviso, reintentar, volver solo, y abrir la app
      con lo guardado. La primera vez, «Abriendo tu sesión…» dura 12 segundos como
      mucho. En el escritorio, quedarse sin red todavía se toma por una sesión
      caducada (`refused_session` en `commands.rs`): cambiarlo allí pide tocar la
      cola, que se pausa con ese error.
- [x] **Volver del segundo plano y que iOS cierre la app.** Vuelve a la pestaña, la
      pantalla y la altura.
- [x] **La sesión caduca a mitad de uso.** Se renueva sola, y el login sale desde
      cualquier pantalla y se puede dejar para luego.
- [ ] **Una cuenta grande.** *Medida en Chrome, con el procesador cuatro veces más
      lento:* 40.000 fotos, 12.000 archivos en una carpeta y 8.000 canciones, sin
      esperas de más de 0,25 s. Falta en el teléfono, con lo que ocupa la caché.
- [x] **Los errores de O2, con sus palabras.** El límite de carpetas, el archivo
      dañado y el que O2 aún prepara tienen texto propio; el movimiento rechazado
      usa el del escritorio.
- [ ] **La música con el teléfono bloqueado.** *En el simulador sigue sonando y pasa
      de canción,* y la sesión ya se guarda para leerse con el teléfono bloqueado.
      Falta en un iPhone: que el enlace se renueve bloqueado, la pantalla de
      bloqueo y los auriculares.
- [ ] **VoiceOver.** *En el código:* los nombres, los avisos y botones para lo
      que solo se hace deslizando, y «Reducir movimiento»; axe y la auditoría de iOS
      no encuentran nada sin nombre. Falta el recorrido en el teléfono.
- [x] **iPad: decidido, solo iPhone** (`TARGETED_DEVICE_FAMILY = 1`). En un iPad
      se abriría como una app de iPhone.
- [x] **Diagnóstico desde Ajustes:** «Copiar diagnóstico».
- [ ] **Dónde queda la sesión en un iPhone de verdad.** En el simulador, el llavero
      la guarda solo para ese dispositivo y las cookies del login no entran en las
      copias. Falta saber si Telefónica deja algo más en el almacén de WebKit del
      login, que sí entra (`Library/WebKit`).
- [x] **La pasada del simulador, en el repositorio:** `scripts/ios-sim`.
- [x] **Pruebas de lo propio de iOS** y todas las del escritorio en esta rama.

### 3. Qué entra

En la primera versión:

- [x] **Guardar o compartir el archivo**, y no solo su enlace.
- [x] **Mover y copiar a otra carpeta.**
- [x] **El PDF entero y los documentos**, con Quick Look.
- [ ] **Subir las fotos y los archivos** que se elijan. *En el simulador, entero* (ver
      [arriba](#en-el-simulador)). Falta en un iPhone: la cuenta de verdad, seguir con
      la app fuera y el teléfono bloqueado, los datos móviles, las fotos que solo están
      en iCloud y quedarse sin sitio.
- [ ] **Aviso de versión nueva.** *En el código:* lo mira una vez al día, pone un
      punto en Ajustes y abre la página de la release. Con la 1.0.0 publicada, una 0.2.0
      instalada tiene que decirlo.
- [x] **La música con sus portadas, su calidad y por carpetas** (1.0.0). *En el
      simulador,* ver [La música](#la-música). Falta en un iPhone, con una biblioteca de
      verdad: `PENDING_TESTS.md` §53.
- [x] **Subir solas las fotos nuevas**, sin repetir ninguna (0.2.0). *En el simulador,*
      ver [arriba](#en-el-simulador). Falta en un iPhone: que iOS la despierte, el
      teléfono bloqueado y una cuenta con miles de fotos de la app de O2.

Más adelante: actuar sobre varios archivos a la vez, descargar carpetas, el mapa de
Lugares, los archivos en partes, Actividad y ListenBrainz.

### 4. Acabado

- [x] **El icono de Cúmulo**, a sangre y sin esquinas (`design/icono/`,
      `png/c-ventana-ios-1024.png`).
- [x] **La pantalla de arranque**, del color de la app, en claro y en oscuro.
- [ ] **Versión y «Acerca de».** La versión, la del CLI y las licencias ya están en
      Ajustes. La numeración va aparte de la de escritorio
      (`tauri.ios.conf.json`).
- [x] **Los textos de la bienvenida y del login.** La bienvenida dice qué
      hace la app mejor, que se entra en la página de O2 con un SMS y que no es de O2.

### 5. Publicarla

- [ ] **El CLI dentro de la app.** Va con un parche propio
      (`src-tauri/vendor/`): escribir a su autor para que lo acepte, o asumir
      mantenerlo en cada versión del CLI.
- [x] **Que la rama no estorbe al escritorio.** Cargo pide `vendor/o2cloud-cli`
      en todas las plataformas: `release.yml`, `app.sh` y `app.ps1` lo traen antes
      con `fetch-cli.sh`, que no hace nada si ya está bien. En Windows y Linux solo
      se verá en la primera compilación de GitHub.
- [x] **El IPA, compilado en GitHub Actions** y sin firmar, para Feather, AltStore
      o SideStore. *En el código:* `.github/workflows/ios.yml`, con etiqueta
      `ios-v…` y nunca «latest» (de esa release lee `latest.json` el actualizador de
      escritorio). Comprueba que el IPA no lleve firma,
      extensiones ni rutas de quien lo compiló. La 0.1.0 se compiló
      así y se publicó el 29 dic 2026.
- [ ] **Probar ese IPA instalado con Feather**, con el certificado propio (decidido
      el 29 dic 2026: de momento se instala así), y con AltStore Classic o SideStore:
      lo firma otro certificado, y de eso dependen el llavero y la sesión guardada.
      AltStore PAL, la de la Unión Europea, no sirve: solo instala apps notarizadas.
- [x] **Documentación:** la sección del iPhone en `README.md`, `README.es.md` y
      la página web, y `PENDING_TESTS.md` §49. Las tres primeras dicen cómo se
      instala, y están también en `main`, que publica la página.
- [x] **Los pasos de iOS en `RELEASING.md`.**
- [x] **La fuente de apps** para Feather, AltStore y SideStore, con todas las
      versiones: `scripts/altstore-source.mjs` la escribe a partir de un IPA
      publicado, y se añade con
      `https://dcarnicer.github.io/o2cloud-app/altstore.json`.
