# Cúmulo en el iPhone

Rama `ios`, en pruebas y sin publicar. Solo para iPhone, con iOS 17 o posterior,
y solo para cuentas de O2 Cloud.

Entra en O2 Cloud y enseña la cuenta con una interfaz propia del teléfono:
cuatro pestañas (Inicio, Archivos, Fotos y Música), ver fotos y vídeos, oír la
música, abrir documentos y PDF, guardar o compartir archivos, y ordenar: mover,
copiar, renombrar, crear carpetas y la papelera. No sube: ver
[La interfaz](#la-interfaz).

Falta por saber **cada cuánto pide el SMS** con una cuenta de verdad: ver
[La prueba de la sesión](#la-prueba-de-la-sesión).

## Cómo está hecho

- **Backend:** el mismo de escritorio. En iOS, `cli::run_inner` llama al CLI
  dentro del proceso (`src-tauri/src/embedded.rs`) en vez de lanzarlo; el resto
  de los comandos no se entera. Ver `src-tauri/vendor/README.md`.
- **Interfaz:** propia, en `src-ios/`. Comparte con `src/` los colores, los
  iconos, la cuadrícula de fotos (`photo-grid.ts`) y la lógica sin pantalla
  (la cola del reproductor, los plurales, la sesión).
- **Login:** `src-tauri/src/ios_login.rs` y `login_ios.m`. Una vista web que
  recuerda el inicio de sesión de Telefónica, como un navegador. Primero prueba
  oculta; si Telefónica pide algo, se enseña. La interfaz también puede pedirlo
  callado (`quiet`): entonces falla en vez de enseñarse. Qué hacer en cada
  momento lo decide `Progress`, aparte de la vista web, para probarlo en
  cualquier sistema. WebKit pierde las cookies «de sesión» cuando iOS cierra la
  app, así que se guardan aparte (`ios-sign-in.plist`: no se lee con el iPhone
  bloqueado ni entra en las copias de seguridad). Cerrar sesión lo borra todo.
- **La sesión:** la guarda el CLI, con sus secretos en el llavero de iOS.
- **Lo que se le pide a iOS:** `src-tauri/src/ios_app.rs` y `ios_app.m`.
  - `ios_file` trae un archivo entero y lo enseña con Quick Look o abre la hoja
    de compartir. Lo que Quick Look no sabe enseñar, se comparte. Antes mira si
    cabe (deja 200 MB libres). Si la descarga se corta, la intenta tres veces
    más. Mientras baja, la pantalla no se apaga, e iOS deja seguir un rato si se
    sale de la app. `ios_file_cancel` la para. Se guarda un solo archivo, el
    último, en la caché, y se borra al volver a abrir la app.
  - `ios_update` busca en GitHub una release `ios-v…` más nueva, también entre
    las marcadas como preliminares. `ios_open_page` abre las páginas del
    proyecto, y ninguna otra.
  - `ios_about` da la versión, el modelo de iPhone y el CLI de dentro.
  - Al arrancar, dice a iOS que el sonido es música (para que siga con el
    teléfono bloqueado) y pinta la vista web del color de la pantalla de
    arranque.
- **Configuración:** `src-tauri/tauri.ios.conf.json` (con la versión de la app
  del iPhone, aparte de la de escritorio) y el proyecto de Xcode en
  `src-tauri/gen/apple`. `src-tauri/Info.ios.plist` se mezcla en el `Info.plist`
  al compilar: las escenas, la música en segundo plano y el permiso para guardar
  en Fotos. El de leer Fotos es de la app de macOS, y un paso del proyecto lo
  quita. La ventana la crea `lib.rs` (no la configuración): ver
  [Lo que pide WebKit](#lo-que-pide-webkit).

## La interfaz

Abajo, cuatro pestañas; cada una guarda su pila de pantallas (se vuelve con el
botón de arriba o arrastrando desde el borde izquierdo, y tocar la pestaña en la
que se está lleva a su principio).

| Pestaña | Qué tiene |
| --- | --- |
| **Inicio** | Buscar, el espacio y las carpetas usadas, Recientes, Documentos, Enlaces compartidos, Papelera, qué ocupa sitio y Ajustes (el engranaje, con un punto si hay versión nueva). |
| **Archivos** | Las carpetas de la cuenta: lista o cuadrícula, orden, buscar dentro, nueva carpeta. |
| **Fotos** | Cámara por años, meses o días, Momentos, Lugares (lista, sin mapa) y Personas. |
| **Música** | Canciones, Álbumes, Artistas y Géneros, con el reproductor pequeño sobre las pestañas y el grande al tocarlo. |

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

Todo lo que borra pregunta antes, en una hoja de la propia app: iOS no tiene
aquí los diálogos nativos del escritorio (`capabilities/ios.json` solo da
`core:default`). En la cuadrícula de Fotos, pellizcar cambia el tamaño de las
miniaturas.

**Ajustes:** la cuenta, el tema (automático, claro u oscuro), la sesión, lo que
ocupa la caché y vaciarla, la versión, buscar una nueva, las licencias y «Copiar
diagnóstico»: la versión, el iPhone y los últimos errores, sin nombres, rutas,
enlaces ni teléfono.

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

**Lo que no hace todavía:** subir, descargar carpetas enteras, elegir varios
archivos a la vez, abrir o cambiar los que están en partes (se ven, pero se
llevan desde el ordenador), editar personas, el mapa de Lugares, el panel de
Actividad, ListenBrainz y Movistar Cloud.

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
| `move.ts` | «Mover a…» y «Copiar a…»: elegir la carpeta. |
| `handoff.ts` | Traer un archivo entero para abrirlo o compartirlo, con su progreso. |
| `settings.ts` | Ajustes, el tema y el aviso de versión nueva. |
| `photos.ts`, `viewer.ts` | Fotos y el visor. |
| `music.ts`, `player.ts` | Música y el reproductor, con los mandos de la pantalla de bloqueo. |
| `files.ts` | La lógica sin pantalla (tipos, orden, fechas, grupos de fotos). |
| `ios.css`, `styles/` | Los estilos: medidas del iPhone, zonas seguras, claro y oscuro. |

`files.ts`, `errors.ts`, `log.ts` y `where.ts` no tocan la pantalla: sus pruebas
son `tests/web/ios-*.test.ts` (`npm run test:web`).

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

Sin firmar, para AltStore o SideStore, que lo firman con la cuenta de cada uno:

```sh
npx tauri ios build --target aarch64 --no-sign
```

## En el simulador

```sh
npx tauri ios build --debug --target aarch64-sim --ci
xcrun simctl boot "iPhone 17"
xcrun simctl install booted src-tauri/gen/apple/build/arm64-sim/*.app
xcrun simctl launch booted es.dabi.o2cloud
```

La ventana del simulador la abre Xcode (en Xcode 27, la app DeviceHub: ya no
hay Simulator.app). Sin ella también funciona: `xcrun simctl io booted
screenshot` saca la pantalla, `xcrun simctl ui booted appearance dark` y
`content_size` cambian el tema y el tamaño de letra, y los toques de verdad
(arrastrar, pellizcar, girar, el teclado) se dan desde una prueba de XCUITest.

Sin cuenta: una compilación de depuración obedece al interruptor de pruebas del
CLI (`O2CLOUD_TEST_SERVER`, solo a 127.0.0.1, y `O2CLOUD_TEST_DIR`; con
`simctl launch` van con el prefijo `SIMCTL_CHILD_`), así que la app habla con
un O2 de mentira. Sus enlaces no son de O2 y la app los rechaza a propósito:
fotos, vídeo y música solo se ven con el backend simulado del arnés o con una
cuenta de verdad.

Comprobado así el 28 de diciembre de 2026 (iPhone 17, iOS 27.3), con datos
inventados y la primera versión de la interfaz: las cuatro pestañas, las hojas, el visor y sus gestos, el vídeo y el
audio, tirar para recargar, volver desde el borde, mantener pulsado, renombrar y
buscar con el teclado, compartir con la hoja de iOS y copiar el enlace, el modo
oscuro, la letra grande y el giro; y el backend de verdad contra el O2 de
mentira (Inicio, carpetas, buscar, Papelera, Enlaces). Lo que se hizo después
no pasó por ahí: abrir y compartir archivos, mover y copiar, los avisos de
conexión y de sesión, volver a donde se estaba, Ajustes y la pantalla de
arranque. Tampoco se ha comprobado un iPhone de verdad con la cuenta de verdad y
su login: los pasos están en `PENDING_TESTS.md` §49.

## La prueba de la sesión

Ajustes dice de cuándo es la última sesión y si pidió el SMS, cuántas veces se ha
renovado sola desde entonces, cuánto ha llegado a durar y, si lo volvió a pedir,
al cabo de cuánto. Basta con abrir la app a
ratos durante una semana. Se apunta en el iPhone (`ios-logins.json`: la hora y
si hubo que enseñar el login), y no sale de él.

## Lo que falta para la primera versión

A 28 de diciembre de 2026. Está marcado solo lo que ya está cerrado. **En el
código** quiere decir que está hecho, pero que nadie lo ha visto funcionar en el
simulador ni en un iPhone.

### 1. Antes de nada

- [x] **Confirmar el trabajo de la rama.**
- [ ] **Primera pasada en el iPhone con la cuenta de verdad.** Lo que nunca se
      ha visto: el login por SMS, y las fotos, el vídeo y la música a través del
      backend de verdad. Pasos en `PENDING_TESTS.md` §49.
- [ ] **La prueba de la sesión**, una semana (ver arriba). Si pide el SMS cada
      día, la app se queda en visor; si aguanta, tiene sentido seguir con las
      subidas. Con una cuenta de Apple gratuita hay que reinstalar antes de
      que caduque el permiso, a los 7 días.

### 2. Que aguante

- [ ] **Sin red o con mala red.** *En el código:* el aviso, reintentar, volver
      solo, y abrir la app con lo guardado. La primera vez, «Abriendo tu sesión…»
      dura 12 segundos como mucho.
- [ ] **Volver del segundo plano y que iOS cierre la app.** *En el código:*
      vuelve a la pestaña, la pantalla y la altura.
- [ ] **La sesión caduca a mitad de uso.** *En el código:* se renueva sola, y el
      login sale desde cualquier pantalla y se puede dejar para luego.
- [ ] **Una cuenta grande.** *En el código:* las listas por tandas y un tope de
      miniaturas en memoria. Sin medir con miles de fotos y archivos, ni lo que
      ocupa la caché.
- [ ] **Los errores de O2, con sus palabras.** *En el código:* el límite de
      carpetas, el archivo dañado y el que O2 aún prepara tienen texto propio; el
      movimiento rechazado usa el del escritorio.
- [ ] **La música con el teléfono bloqueado.** *En el código:* el segundo plano,
      los mandos y la portada. Solo se ve en un iPhone. Ojo: el llavero y
      `ios-sign-in.plist` pueden no leerse con el teléfono bloqueado, así que un
      enlace que caduque entonces quizá no se pueda renovar.
- [ ] **VoiceOver.** *En el código:* los nombres, los avisos y botones para lo
      que solo se hace deslizando, y «Reducir movimiento». Falta el recorrido en
      el teléfono: axe solo ve lo de Chrome.
- [x] **iPad: decidido, solo iPhone** (`TARGETED_DEVICE_FAMILY = 1`). En un iPad
      se abriría como una app de iPhone.
- [ ] **Diagnóstico desde Ajustes.** *En el código:* «Copiar diagnóstico».
- [ ] **Dónde queda la sesión en un iPhone de verdad.** Comprobar el llavero y
      que `ios-sign-in.plist` no entra en las copias. El permiso de leer Fotos ya
      lo quita el proyecto: falta mirarlo en la app compilada.
- [ ] **La pasada del simulador, en el repositorio** (`scripts/ios-sim`), para
      repetirla antes de cada versión. La del 28 de diciembre encontró siete
      fallos que Chrome no enseña.
- [ ] **Pruebas de lo propio de iOS.** `ios_login.rs`, `ios_app.rs` y
      `embedded.rs` ya tienen las suyas. Falta pasar todas las del escritorio en
      esta rama.

### 3. Qué entra

Decidido. En la primera versión:

- [ ] **Guardar o compartir el archivo**, y no solo su enlace. *En el código.*
- [ ] **Mover y copiar a otra carpeta.** *En el código.*
- [ ] **El PDF entero y los documentos**, con Quick Look. *En el código.*
- [ ] **Aviso de versión nueva.** *En el código:* lo mira una vez al día, pone un
      punto en Ajustes y abre la página de la release. No se puede ver entero
      hasta que haya una release `ios-v…`.

Después, y no en la primera:

- **Subir** fotos del carrete o archivos: con el resultado de la prueba de la
  sesión, y contando con que O2 bloquea las subidas masivas de apps no oficiales.
- El mapa de Lugares, editar personas, los archivos en partes, Actividad y
  ListenBrainz.

### 4. Acabado

- [x] **El icono de Cúmulo**, a sangre y sin esquinas (`design/icono/`,
      `png/c-ventana-ios-1024.png`).
- [ ] **La pantalla de arranque.** *En el código:* del color de la app, en claro
      y en oscuro.
- [ ] **Versión y «Acerca de».** *En el código:* la versión, la del CLI y las
      licencias, en Ajustes. La numeración va aparte de la de escritorio
      (`tauri.ios.conf.json`, hoy 0.1.0): falta decidir con cuál se publica.
- [ ] **Los textos de la bienvenida y del login.** *En el código:* la bienvenida
      dice qué es la app, que se entra en la página de O2 con un SMS y que no es
      de O2.

### 5. Publicarla

- [ ] **El CLI dentro de la app.** Va con un parche propio
      (`src-tauri/vendor/`): escribir a su autor para que lo acepte, o asumir
      mantenerlo en cada versión del CLI.
- [ ] **Que la rama no estorbe al escritorio.** Cargo pide `vendor/o2cloud-cli`
      en todas las plataformas: hacerlo solo de iOS o añadir `fetch-cli.sh` a
      `release.yml`, antes de fusionar en `main`.
- [ ] **El IPA, compilado en GitHub Actions** y sin firmar, para AltStore o
      SideStore: uno hecho en un Mac lleva dentro las rutas de su carpeta de
      usuario. Con etiqueta `ios-v…` y nunca marcado como «latest» (el
      actualizador de escritorio lee `latest.json` de esa release). Sin
      extensiones: con una cuenta gratuita de Apple cada una gasta un
      identificador.
- [ ] **Probar ese IPA instalado con AltStore Classic o SideStore**: lo firma
      otra cuenta, y de eso dependen el llavero y la sesión guardada. AltStore
      PAL, la de la Unión Europea, no sirve: solo instala apps notarizadas.
- [x] **Documentación:** la sección del iPhone en `README.md`, `README.es.md` y
      la página web, y `PENDING_TESTS.md` §49. Las tres primeras dicen que aún no
      hay nada que descargar: hay que cambiarlas con la primera release
      (`site/PUBLICAR.md`).
- [ ] **Los pasos de iOS en `RELEASING.md`.**
- [ ] Una fuente de AltStore, para que avise de las versiones nuevas
      (opcional).
