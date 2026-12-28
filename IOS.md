# Cúmulo en el iPhone (prototipo)

Rama `ios`, sin publicar. Sirve para responder a dos preguntas antes de seguir:
si el CLI funciona bien dentro de la app y **cada cuánto pide el SMS**.

Entra en O2 Cloud y enseña la cuenta con una interfaz propia del teléfono:
cuatro pestañas (Inicio, Archivos, Fotos y Música), ver fotos y vídeos, oír la
música y lo justo para ordenar: compartir un enlace, renombrar, crear una
carpeta y la papelera. No sube ni descarga: ver [La interfaz](#la-interfaz).

## Cómo está hecho

- **Backend:** el mismo de escritorio. En iOS, `cli::run_inner` llama al CLI
  dentro del proceso (`src-tauri/src/embedded.rs`) en vez de lanzarlo; el resto
  de los comandos no se entera. Ver `src-tauri/vendor/README.md`.
- **Interfaz:** propia, en `src-ios/`. Comparte con `src/` los colores, los
  iconos, la cuadrícula de fotos (`photo-grid.ts`) y la lógica sin pantalla
  (la cola del reproductor, los plurales, la sesión).
- **Login:** `src-tauri/src/ios_login.rs` y `login_ios.m`. Una vista web que
  recuerda el inicio de sesión de Telefónica, como un navegador. Primero prueba
  oculta; si Telefónica pide algo, se enseña. WebKit pierde las cookies «de
  sesión» cuando iOS cierra la app, así que se guardan aparte
  (`ios-sign-in.plist`: no se lee con el iPhone bloqueado ni entra en las copias
  de seguridad). Cerrar sesión lo borra todo.
- **Configuración:** `src-tauri/tauri.ios.conf.json` y el proyecto de Xcode en
  `src-tauri/gen/apple`. iOS 17 o posterior. `src-tauri/Info.ios.plist` se
  mezcla en el `Info.plist` al compilar, y la ventana la crea `lib.rs` (no la
  configuración): ver [Lo que pide WebKit](#lo-que-pide-webkit).

## La interfaz

Abajo, cuatro pestañas; cada una guarda su pila de pantallas (se vuelve con el
botón de arriba o arrastrando desde el borde izquierdo, y tocar la pestaña en la
que se está lleva a su principio).

| Pestaña | Qué tiene |
| --- | --- |
| **Inicio** | Buscar, el espacio y las carpetas usadas, Recientes, Documentos, Enlaces compartidos, Papelera, qué ocupa sitio y Ajustes (el engranaje). |
| **Archivos** | Las carpetas de la cuenta: lista o cuadrícula, orden, buscar dentro, nueva carpeta. |
| **Fotos** | Cámara por años, meses o días, Momentos, Lugares (lista, sin mapa) y Personas. |
| **Música** | Canciones, Álbumes, Artistas y Géneros, con el reproductor pequeño sobre las pestañas y el grande al tocarlo. |

Una foto, un vídeo o un PDF se abren en el visor (deslizar para pasar, pellizcar
o tocar dos veces para ampliar, deslizar hacia abajo para cerrar; el vídeo se ve
sin descargarlo; del PDF, la primera página). En la cuadrícula de Fotos,
pellizcar cambia el tamaño de las miniaturas. Una canción suena. Lo demás abre su
menú, el mismo de «⋯» y de mantener pulsado: Compartir enlace, Renombrar,
Información y Mover a la papelera. La papelera restaura, borra para siempre y se
vacía. Todo lo que borra pregunta antes, en una hoja de la propia app: iOS no
tiene aquí los diálogos nativos del escritorio (`capabilities/ios.json` solo da
`core:default`).

Lo que no hace todavía: subir, descargar al teléfono, mover o copiar a otra
carpeta, cambiar archivos en partes (se ven, pero se llevan desde el ordenador),
editar personas, el mapa de Lugares, el PDF entero, el panel de Actividad y
ListenBrainz. La música se corta al bloquear el teléfono: falta
`UIBackgroundModes: audio`.

| En `src-ios/` | Qué es |
| --- | --- |
| `main.ts` | El arranque: la sesión, la bienvenida y las pestañas. |
| `shell.ts`, `sheets.ts`, `dom.ts` | El armazón (pestañas, pilas de pantallas, barra), las hojas y menús, y lo mínimo para crear elementos. |
| `backend.ts` | Las llamadas al backend: sesión, listados, miniaturas en tandas y enlaces de vídeo. |
| `home.ts`, `browse.ts`, `search.ts`, `more.ts` | Inicio; las carpetas y lo que se hace con un archivo; Buscar; Enlaces, Papelera y Ajustes. |
| `photos.ts`, `viewer.ts` | Fotos y el visor. |
| `music.ts`, `player.ts` | Música y el reproductor. |
| `files.ts` | La lógica sin pantalla (tipos, orden, fechas, grupos de fotos), con pruebas en `tests/web/ios-files.test.ts`. |
| `ios.css`, `styles/` | Los estilos: medidas del iPhone, zonas seguras, claro y oscuro. |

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
inventados: las cuatro pestañas, las hojas, el visor y sus gestos, el vídeo y el
audio, tirar para recargar, volver desde el borde, mantener pulsado, renombrar y
buscar con el teclado, compartir con la hoja de iOS y copiar el enlace, el modo
oscuro, la letra grande y el giro; y el backend de verdad contra el O2 de
mentira (Inicio, carpetas, buscar, Papelera, Enlaces). Sin comprobar: un iPhone
de verdad, la cuenta de verdad y su login.

## La prueba de la sesión

Ajustes dice cuándo fue el último SMS, cuántas veces se ha renovado sola la
sesión desde entonces y cuánto ha llegado a durar. Basta con abrir la app a
ratos durante una semana. Se apunta en el iPhone (`ios-logins.json`: la hora y
si hubo que enseñar el login), y no sale de él.

## Lo que falta para la primera versión

Hecho a 28 de diciembre de 2026: la interfaz, comprobada en el simulador, y la
app instalada en un iPhone, con su icono. Por orden: lo primero decide lo demás.

### 1. Antes de nada

- [ ] **Confirmar el trabajo de la rama.** La interfaz entera y los arreglos del
      simulador están sin confirmar en `ios`.
- [ ] **Primera pasada en el iPhone con la cuenta de verdad.** Lo que nunca se
      ha visto: el login por SMS (la vista de Telefónica, también con la
      declaración de escena nueva), y las fotos, el vídeo y la música a través
      del backend de verdad. Apuntar lo que falle.
- [ ] **La prueba de la sesión**, una semana (ver arriba). Si pide el SMS cada
      día, la app se queda en visor; si aguanta, tiene sentido seguir con las
      subidas. Con una cuenta de Apple gratuita hay que reinstalar antes de
      que caduque el permiso, a los 7 días.

### 2. Que aguante

- [ ] **Sin red o con mala red.** Qué enseña cada pantalla, que se pueda
      reintentar, y que abrir la app en modo avión no la deje en «Abriendo tu
      sesión…».
- [ ] **Volver del segundo plano y que iOS cierre la app.** Volver a la pestaña
      y la pantalla en las que se estaba; hoy solo se recarga lo que se ve si
      pasaron más de diez minutos (`main.ts`).
- [ ] **La sesión caduca a mitad de uso.** Que se renueve sola y, si hace falta
      el SMS, que el login aparezca desde cualquier pantalla y se pueda dejar
      para luego sin perder lo que se veía.
- [ ] **Una cuenta grande.** Memoria y fluidez con miles de fotos, carpetas de
      miles de archivos y toda la música; cuánto ocupan las miniaturas y qué
      pasa cuando iOS las borra.
- [ ] **Los errores de O2, con sus palabras.** Los avisos que el escritorio ya
      explica (límite de carpetas, archivo dañado, movimiento rechazado), en
      las acciones del teléfono.
- [ ] **La música con el teléfono bloqueado.** `UIBackgroundModes: audio`, los
      mandos de la pantalla de bloqueo y de los auriculares, y las
      interrupciones (una llamada). Hoy se corta al bloquear.
- [ ] **VoiceOver.** Un recorrido en el teléfono: axe solo ve lo de Chrome.
      Y «Reducir movimiento».
- [ ] **iPad: decidir.** El proyecto dice iPhone y iPad (`TARGETED_DEVICE_FAMILY
      = 1,2`) y en iPad no se ha abierto. Propuesta: solo iPhone en la primera.
- [ ] **Diagnóstico desde Ajustes.** En el teléfono no hay consola: un «Copiar
      diagnóstico» con la versión y los últimos errores.
- [ ] **Dónde queda la sesión en un iPhone de verdad.** Comprobar el llavero y
      que `ios-sign-in.plist` no entra en las copias. Quitar del `Info.plist`
      el permiso de Fotos mientras la app no suba nada.
- [ ] **La pasada del simulador, en el repositorio.** El guion de toques
      (XCUITest), el control por JavaScript y el O2 de mentira del 28 de
      diciembre estaban en una carpeta temporal: a `scripts/`, para repetirla
      antes de cada versión. Encontró siete fallos que Chrome no enseña.
- [ ] **Pruebas de lo propio de iOS** en Rust (`ios_login.rs`, `embedded.rs`),
      y que el escritorio pase las suyas en esta rama.

### 3. Qué entra: por decidir

Hoy la app no sube, no descarga y no mueve. Propuesta para la primera versión:

- [ ] **Guardar o compartir el archivo** (no solo su enlace): «Guardar en
      Archivos», abrir en otra app. Lo primero que se echa de menos en un
      visor. *Propuesta: dentro.*
- [ ] **Mover y copiar a otra carpeta.** *Propuesta: dentro.*
- [ ] **El PDF entero y los documentos** (Quick Look de iOS). *Propuesta:
      dentro si sale barato.*
- [ ] **Aviso de versión nueva.** iOS no deja que la app se actualice sola:
      mirar las releases `ios-v…` y decirlo en Ajustes. *Propuesta: dentro.*
- [ ] **Subir** fotos del carrete o archivos. *Propuesta: después*, con el
      resultado de la prueba de la sesión y contando con que O2 bloquea las
      subidas masivas de apps no oficiales.
- [ ] El mapa de Lugares, editar personas, los archivos en partes, Actividad y
      ListenBrainz. *Propuesta: después.*

### 4. Acabado

- [x] **El icono de Cúmulo**, a sangre y sin esquinas (`design/icono/`,
      `png/c-ventana-ios-1024.png`).
- [ ] **La pantalla de arranque**: hoy, lisa. Con el color de la app, también
      en oscuro.
- [ ] **Versión y «Acerca de».** La app dice 0.1.0: decidir su numeración,
      aparte de la de escritorio, y enseñarla en Ajustes con las licencias
      (`THIRD_PARTY_NOTICES.md`).
- [ ] **Los textos de la bienvenida y del login**: qué es la app, por qué pide
      un SMS, que no es de O2.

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
- [ ] **Probar ese IPA instalado con AltStore o SideStore**: lo firma otra
      cuenta, y de eso dependen el llavero y la sesión guardada.
- [ ] **Documentación:** la sección del iPhone en `README.md`, `README.es.md` y
      la página web (cómo se instala, qué hace y qué no, los 7 días de las
      cuentas gratuitas); los pasos de iOS en `RELEASING.md`; un apartado de
      iOS en `PENDING_TESTS.md`.
- [ ] Una fuente de AltStore, para que avise de las versiones nuevas
      (opcional).
