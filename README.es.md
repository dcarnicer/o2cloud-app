<p align="center"><img src="app-icon.png" alt="Icono de Cúmulo: una nube con una puesta de sol sobre unas colinas dentro" width="112"></p>

<h1 align="center">Cúmulo</h1>

<p align="center">
  <b>Cliente para O2 Cloud y, en pruebas, Movistar Cloud.</b><br>
  macOS · Windows · Linux · <a href="#en-el-iphone">iPhone</a> · <a href="#en-android">Android</a><br>
  <a href="https://dcarnicer.github.io/o2cloud-app/">Web</a> · <a href="README.md">Read in English</a>
</p>

<p align="center">
  <a href="https://github.com/dcarnicer/o2cloud-app/releases/latest"><img src="https://img.shields.io/github/v/release/dcarnicer/o2cloud-app?label=versi%C3%B3n" alt="Última versión"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-MIT-blue" alt="Licencia: MIT"></a>
</p>

> **Proyecto no oficial.** Cúmulo no está afiliado a Telefónica, O2, Movistar ni
> Synchronoss, ni cuenta con su respaldo ni su soporte. Úsalo solo con tu propia
> cuenta y de acuerdo con las condiciones del servicio.

<p align="center"><img src="docs/screenshots/main-window.png" alt="Ventana principal de Cúmulo en macOS: la barra lateral con Archivos, Fotos y Biblioteca; la carpeta «Viajes» con miniaturas de las fotos, tamaños y fechas; y a la derecha el panel Actividad, con una subida y una descarga en curso y cinco subidas en cola" width="900"></p>

Cúmulo es una app nativa para tu almacenamiento de **O2 Cloud** (Telefónica
España), en el ordenador, [en el iPhone](#en-el-iphone) y [en
Android](#en-android): recórrelo como una carpeta de tu ordenador, sube y descarga
con una cola que sobrevive a los reinicios, y mira tus fotos, tu música y tus
documentos. O2 Cloud da 10 TB, pero
rechaza cualquier archivo de más de 4 GB; Cúmulo los sube en partes que se pueden
verificar.

Está hecha con Tauri 2 y Rust sobre
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), que va
incluido. Hasta la 0.5.6 se llamaba «O2 Cloud». La interfaz está en castellano.

**Movistar Cloud, en pruebas.** Desde la 1.1 (CLI 2.3.0) Cúmulo también puede
iniciar sesión en Movistar Cloud, la misma plataforma de Telefónica con sus
propias cuentas y servidores: elígelo en el diálogo de inicio de sesión. Es
experimental: el autor del CLI lo ha probado con una cuenta real, pero con
Cúmulo aún no se ha probado. Si lo usas, cuéntanos cómo va en
[o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99) o en
los [issues](https://github.com/dcarnicer/o2cloud-app/issues) de este repositorio.

**También en el móvil.** Cúmulo para [iPhone](#en-el-iphone) y para
[Android](#en-android) copia solas tus fotos nuevas a O2, sin repetir ninguna, y lleva
tus carpetas, tus fotos y tu música. No está en la App Store ni en Google Play: la
instalas tú.

## Qué hace

- **Inicio y Recientes.** La app se abre en Inicio: el espacio usado, las
  carpetas frente al límite de 10.000 de O2, la papelera, lo último y qué ocupa
  espacio (por tipo y por carpeta de primer nivel). Recientes muestra lo último
  que se ha añadido en toda la cuenta.
- **Inicio de sesión.** La ventana de O2 (teléfono y SMS), o el login de app
  del CLI desde el diálogo o Ajustes con el client id y el secret OAuth que
  escribas: su sesión se renueva sola unos 60 días sin SMS.
- **Archivos y carpetas.** Recorre la cuenta en lista o en iconos, con
  miniaturas; ordena por nombre, tamaño, fecha o cuándo se añadió cada archivo,
  y previsualiza fotos, PDF y vídeos (en streaming desde O2). Busca en una carpeta o en toda la cuenta. Descarga archivos o carpetas
  enteras, renombra, mueve, copia dentro de O2 (sin descargar nada) y fija
  carpetas en la barra lateral.
- **Fotos.** Cámara junta lo que sincroniza el móvil y lo que subes desde Fotos
  en una cuadrícula por años, meses o días. Los Momentos, Lugares (en un mapa,
  con los lugares cercanos agrupados) y Personas (con caras, a las que puedes
  cambiar el nombre, juntar o corregir en O2; el reconocimiento de caras se
  activa o desactiva en Ajustes, con un aviso antes de que borre las personas)
  de O2, y pases de fotos. En macOS, sube
  directamente desde la fototeca, también los originales que solo están en
  iCloud, sin repetir lo que ya está en O2.
- **Música y documentos.** Música por título, artista, álbum, artista o género,
  con portadas y un reproductor a lo ancho de la ventana (volumen y silencio,
  aleatorio, repetir, cola «A continuación», teclas multimedia), o las ventanas
  de Winamp sobre la app (Webamp, con ecualizador, espectro y skins `.wsz`
  clásicas). ListenBrainz
  opcional con tu token de usuario (guardado en el llavero del sistema) y cola
  offline. Documentos lista todos los documentos y la carpeta en la que está
  cada uno.
- **Transferencias y el panel Actividad.** Cada subida y cada descarga es un
  trabajo de una cola que sobrevive al cierre de la app: sigue donde se quedó,
  espera a un disco que no está conectado o a que vuelvas a iniciar sesión, se
  pausa y se reintenta. Actividad enseña primero lo que te necesita, con el
  mensaje entero y un botón, y después lo que está en marcha, con su velocidad y
  el tiempo que falta. Límites de velocidad de subida y de bajada.
- **Archivos de más de 4 GB.** Se suben en partes con un manifiesto SHA-256, se
  comprueban enteros al descargarlos y, si se cortan, siguen desde las partes que
  ya están en O2.
- **Carpetas grandes.** O2 no mueve de una vez una carpeta con más de 1.000
  elementos: Cúmulo la mueve por partes, sola. Comprueba el límite de unas
  10.000 carpetas de O2 antes de subir una carpeta, y puede subir una carpeta
  como `.zip` (una grande, en varios de menos de 4 GB que se abren por separado).
- **Comprobaciones antes de subir.** Nada se sube dos veces (una biblioteca de
  huellas SHA-256, guardada en tu propia cuenta, reconoce los duplicados entre
  tus equipos), si O2 tiene otra versión de un archivo, tú decides si la
  sobrescribes, la ignoras o conservas las dos, y los archivos que O2 rechazaría
  (una extensión equivocada, un JPEG que no sabe leer) se detectan antes y se
  pueden reparar.
- **Sincronizar.** «Sincronizar carpeta…» pone al día en O2 una carpeta de tu
  disco, enseña antes lo que va a hacer y solo quita lo que borraste si se lo
  dices. También puedes sincronizar solo algunos tipos de archivo, como fotos y
  vídeos.
- **Papelera y enlaces.** Papelera para restaurar, borrar para siempre o vaciar
  la papelera de O2; enlaces públicos para compartir un archivo o una carpeta, y
  Enlaces compartidos para copiarlos o quitarlos, de uno en uno o varios a la
  vez.
- **Teclado y accesibilidad.** Todo se puede hacer con el teclado (Mayús+F10
  para el menú de una fila, flechas en listas y cuadrículas, F6 entre zonas),
  con nombres y avisos para lectores de pantalla, zoom, y temas claro y oscuro
  con el contraste medido.
- **macOS, Windows y Linux.** Una ventana al estilo del Mac con barra de menús
  en castellano en macOS, y la barra de título del sistema en Windows y Linux.
  Se actualiza sola, y solo instala actualizaciones firmadas con su propia
  clave.

Todo con detalle (en inglés): [docs/features.md](docs/features.md).

## Capturas

Todas hechas con datos inventados (ninguna cuenta real) por el
[arnés de la interfaz](scripts/ui-harness/README.md).

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Inicio: tres tarjetas con el espacio usado (201 GB de 500 GB), las carpetas (31 de 10.000, tres de ellas en la papelera) y la papelera (3,4 GB, 15 elementos); debajo, los ocho últimos archivos con dónde están y cuándo se añadieron, y qué ocupa espacio: vídeos, documentos, fotos y música, cada uno con su tamaño y una barra"><br><sub><b>Inicio:</b> donde se abre la app.</sub></td>
    <td width="50%"><img src="docs/screenshots/recent.png" alt="Recientes: los últimos archivos añadidos en toda la cuenta, lo más nuevo primero, con su ubicación, tamaño, fecha y cuándo se añadieron"><br><sub><b>Recientes:</b> lo último que se ha añadido, esté donde esté.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/activity.png" alt="El panel Actividad junto a la raíz de la cuenta: cuatro elementos que necesitan atención, cada uno con su mensaje y un botón (Elegir…, Reintentar, Reparar…), después dos transferencias en curso con su velocidad y el tiempo que falta, y cinco subidas en cola"><br><sub><b>Actividad:</b> primero lo que te necesita, después lo que está en marcha.</sub></td>
    <td width="50%"><img src="docs/screenshots/camera.png" alt="Cámara como cuadrícula de fotos por meses: tres fotos camino de O2 desde Fotos, una al 60 %, y después noviembre y octubre de 2026, con la duración de los vídeos y el raíl de años a la derecha"><br><sub><b>Cámara:</b> las fotos del móvil, por meses.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/people.png" alt="Personas: seis caras redondas, de «Persona 1» a «Persona 6», cada una con el número de fotos en las que sale"><br><sub><b>Personas:</b> la gente que O2 ha reconocido.</sub></td>
    <td><img src="docs/screenshots/music-dark.png" alt="Música en modo oscuro: seis portadas de álbumes y el reproductor en la parte de abajo de la ventana, con «Mar de fondo», de «Los Ejemplos», en el minuto 1:04 de 3:50"><br><sub><b>Música</b> en modo oscuro, con el reproductor.</sub></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/trash.png" alt="La vista Papelera: quince archivos y carpetas borrados con su tamaño, cuándo se borraron y cuánto falta para que O2 los borre para siempre, y el botón «Vaciar papelera»"><br><sub><b>Papelera:</b> restaurar, borrar para siempre o vaciar.</sub></td>
    <td><img src="docs/screenshots/windows.png" alt="Cúmulo en Windows 11, con la barra de título del sistema: la carpeta «Viajes» con cinco elementos seleccionados y la barra de abajo con Descargar, Mover a…, la papelera y más acciones"><br><sub><b>Windows:</b> la misma app, con la barra de título del sistema.</sub></td>
  </tr>
</table>

## Instalación

Descarga el archivo de tu sistema de la
**[última versión](https://github.com/dcarnicer/o2cloud-app/releases/latest)**:

| Sistema | Archivo |
| --- | --- |
| macOS 11 (Big Sur) o posterior, Apple Silicon o Intel | `Cumulo_<versión>_universal.dmg` (o el archivo `.app.tar.gz`) |
| Windows 10 u 11, x64 | `Cumulo_<versión>_x64-setup.exe` (se instala para tu usuario) o `Cumulo_<versión>_x64.msi` (para todo el equipo) |
| Linux x64: Ubuntu 22.04 o posterior, o una distribución parecida | `Cumulo_<versión>_amd64.AppImage` o `Cumulo_<versión>_amd64.deb` |

El CLI `o2cloud` va incluido, así que no hay que instalar nada más. Puedes
comprobar la descarga con el `SHA256SUMS.txt` de la misma versión
(`shasum -a 256 -c SHA256SUMS.txt` en macOS, `sha256sum -c SHA256SUMS.txt` en
Linux).

**Las compilaciones no están firmadas por Apple ni por Microsoft.** Cúmulo es un
proyecto personal y gratuito, así que no paga certificados de firma de código, y
el sistema avisará la primera vez:

- **macOS:** la app va firmada con el certificado propio del proyecto, pero sin
  notarizar. Ábrela una vez con clic derecho › Abrir, o permítela en Ajustes del
  Sistema › Privacidad y seguridad.
- **Windows:** SmartScreen puede detener el instalador: elige Más información ›
  Ejecutar de todas formas.
- **Linux:** los paquetes no van firmados. Haz ejecutable el AppImage
  (`chmod +x`) y ábrelo, o instala el `.deb`
  (`sudo apt install ./Cumulo_<versión>_amd64.deb`).

A partir de ahí, Cúmulo se actualiza sola: ofrece cada versión nueva al arrancar
y en Ajustes («Actualizar y reiniciar»), y solo la instala si va firmada con la
clave propia de la app. Notas de cada sistema: [`WINDOWS.md`](WINDOWS.md) y
[`LINUX.md`](LINUX.md).

## Primeros pasos

1. **Inicia sesión.** Abre Cúmulo y pulsa «Iniciar sesión»: se abre una ventana
   de O2 en la que escribes tu número de teléfono y el código que O2 te envía
   por SMS. O2 cierra la sesión si pasa un rato sin usarse; mientras Cúmulo
   está abierto, la mantiene activa.
2. **Permite el llavero una vez (macOS).** La sesión se guarda en el llavero del
   sistema (el Llavero de macOS, el Administrador de credenciales de Windows, o
   GNOME Keyring / KWallet en Linux). En macOS, la primera vez, el sistema puede
   pedirte la contraseña de inicio de sesión para que `o2cloud` use su elemento
   del llavero: escríbela y elige **«Permitir siempre»**. Sirve también para las
   actualizaciones.
3. **Úsala.** Arrastra archivos o carpetas a la ventana, o usa «Subir»; abre
   Actividad desde la barra de herramientas (⌥⌘L, o Ctrl+Alt+L) para seguir las
   transferencias. Los atajos están en Ajustes (⌘, en macOS).

En macOS, «Subir › Desde Fotos…» pide la primera vez permiso para leer la
fototeca.

## En el iPhone

<p align="center"><img src="docs/screenshots/iphone.png" alt="Cúmulo en tres iPhone: Fotos, con una cuadrícula de fotos y vídeos por meses; Ajustes, con la copia automática de las fotos nuevas activada y al día; y un álbum en Música, con su portada, su calidad (MP3, 44,1 kHz, 320 kbps) y sus canciones" width="800"></p>

Cúmulo para iPhone es una app aparte, con una interfaz propia, para cuentas de
O2 Cloud. La instalas tú ([cómo](#instalarla-en-el-iphone)). Pide iOS 17 o
posterior y es solo para iPhone, no para iPad.

Qué hace:

- **Copiar solas las fotos nuevas**, si lo activas en Ajustes. No sube ninguna que
  ya esté en tu cuenta, aunque la subiera la app de O2, y nunca borra nada, ni en
  O2 ni en el iPhone. Lo hace al abrir la app y, de vez en cuando, cuando iOS
  decide despertarla.
- **Ver lo que tienes.** Tus carpetas, en lista o en cuadrícula; tus fotos
  (Cámara, Momentos, Lugares y Personas, donde puedes poner nombres y juntar
  personas); los vídeos, en streaming desde O2; y buscar, en una carpeta o en toda
  la cuenta, con filtros.
- **La música**, en streaming desde O2, por canciones, carpetas, álbumes, artistas o
  géneros, con las portadas que llevan dentro las canciones (o las que haya en su
  carpeta) y la calidad de cada una: «MP3 320», «ALAC 24/96». Sigue sonando con el
  iPhone bloqueado.
- **Abrir documentos y PDF enteros** con el visor del propio iPhone (Quick Look).
  El archivo se descarga para enseñarlo.
- **Guardar y compartir.** Un archivo, con la hoja de compartir del iPhone: en
  otra app o con «Guardar en Archivos». O su enlace público.
- **Subir** las fotos, los vídeos y los archivos que elijas. De las fotos sube el
  original, y salen en Cámara. Lo que ya está en O2 no se repite, y espera a la
  Wi‑Fi si no permites los datos móviles. Si sales de la app siguen mientras iOS las
  deje, y el resto al volver a abrirla.
- **Ordenar.** Crear carpetas; renombrar, mover y copiar; y la papelera, para
  restaurar, borrar para siempre o vaciarla.

Qué no hace todavía: subir o descargar carpetas enteras, abrir o cambiar archivos
en partes, enseñar Lugares en un mapa, el panel Actividad, ListenBrainz ni
Movistar Cloud.

Se entra en la página de O2, con tu número de teléfono y el código del SMS. La
sesión se queda en el iPhone, con sus secretos en el llavero. La app solo pide
acceso a tus fotos cuando vas a subirlas. Aparte de O2, solo pregunta a GitHub si
hay una versión nueva.

Las primeras versiones se han probado más en el simulador que en iPhones de verdad:
si algo falla, cuéntalo en los
[issues](https://github.com/dcarnicer/o2cloud-app/issues), con lo que da «Copiar
diagnóstico» en Ajustes (no lleva nombres, rutas ni teléfono).

### Instalarla en el iPhone

No está en la App Store. Sus versiones están en las
[releases](https://github.com/dcarnicer/o2cloud-app/releases) con etiqueta
`ios-v…`, aparte de las de escritorio, cada una con un IPA sin firmar. Lo firma y
lo instala otra app del iPhone. Añádele esta fuente y verás ahí todas las
versiones:

```
https://dcarnicer.github.io/o2cloud-app/altstore.json
```

- **[Feather](https://github.com/claration/Feather)**, si tienes tu propio
  certificado de firma: en Fuentes, «Add Source»; descarga la versión que quieras
  y fírmala. No cambies el identificador, `es.dabi.o2cloud`: con otro, para iOS es
  otra app, que empieza sin tu sesión. La app dura lo que dure el certificado.
- **[AltStore Classic](https://faq.altstore.io/altstore-classic/your-altstore) o
  [SideStore](https://docs.sidestore.io/docs/installation/prerequisites)**, que la
  firman con tu cuenta de Apple y necesitan un ordenador la primera vez. Con una
  cuenta gratuita dura 7 días: después no se abre hasta que se renueva. Lo
  intentan en segundo plano, y también se puede hacer a mano. Con una cuenta
  gratuita, además, solo caben tres apps instaladas así a la vez. AltStore PAL, la
  de la Unión Europea, no sirve: solo instala apps notarizadas por Apple.

**No se actualiza sola:** iOS no lo permite. Ajustes dice cuándo hay una versión
nueva, que se instala igual, encima de la anterior. Si iOS no deja porque la
anterior se firmó con otro certificado u otra cuenta, bórrala antes; habrá que
volver a entrar.

## En Android

<p align="center"><img src="docs/screenshots/android.png" alt="Cúmulo en tres teléfonos Android: Inicio, con el espacio usado (201 GB de 500 GB), las carpetas y lo último que se ha añadido; Ajustes, con la copia automática de las fotos nuevas activada y al día; y Música, con las canciones, sus portadas y la calidad de cada una" width="800"></p>

Cúmulo para Android es la app del [iPhone](#en-el-iphone), también para cuentas de O2
Cloud. Pide Android 10 o posterior y un teléfono de 64 bits. Hace lo mismo que la del
iPhone, y esto a su manera:

- **Las fotos nuevas suben con la app cerrada**, si lo activas en Ajustes: Android
  despierta a Cúmulo al poco de hacerlas. Solo sube lo de la carpeta de la cámara, sin
  chats ni capturas de pantalla, y ninguna que ya esté en tu cuenta.
- **Las subidas siguen al salir de la app**, con un aviso que dice por dónde van.
- **Guardar un archivo** lo deja en Descargas. Los documentos y los PDF enteros se abren
  con la app que tenga tu teléfono.
- **Las canciones ALAC no suenan todavía:** la vista web de Android no las sabe leer. La
  app lo dice y pasa a la siguiente.

La sesión se queda en el teléfono, en la carpeta de la app, que las demás no pueden leer
y que no entra en las copias de seguridad. Aparte de O2, la app solo pregunta a GitHub si
hay una versión nueva.

**Es una primera versión**, probada en un emulador, también con una cuenta de verdad,
pero no en un teléfono. Algunos fabricantes (Xiaomi, Huawei, Samsung, OnePlus…) cierran
apps para ahorrar batería: si las fotos solo suben al abrir Cúmulo, quítale la
optimización de batería. Si algo falla, cuéntalo en los
[issues](https://github.com/dcarnicer/o2cloud-app/issues), con lo que da «Copiar
diagnóstico» en Ajustes (no lleva nombres, rutas ni teléfono).

### Instalarla en Android

No está en Google Play. En el teléfono:

1. [Descarga el `.apk`](https://github.com/dcarnicer/o2cloud-app/releases/download/android-v0.1.0/Cumulo_0.1.0_android.apk).
   Está en su versión, con etiqueta `android-v…`, junto a su `SHA256SUMS.txt`.
2. Ábrelo. La primera vez, Android pide permiso para que el navegador instale apps, y
   puede avisar de que no conoce a quien la ha hecho.

**No se actualiza sola.** Ajustes dice cuándo hay una versión nueva, que se instala igual,
encima de la anterior, sin perder nada.

## Si vienes de O2 Cloud 0.5.x

Cúmulo 1.0 es la misma app con otro nombre: actualiza desde la app («Actualizar
y reiniciar») o instálala encima de la anterior, y conservas los ajustes, la
cola de transferencias, la biblioteca de subidas y la sesión. En macOS la app se
renombra sola a «Cúmulo» en Aplicaciones; en Windows el instalador sustituye a
«O2 Cloud» (vuelve a anclarla a la barra de tareas); en Linux el paquete
`cumulo` sustituye a `o2-cloud`. Búscala como «Cúmulo», no como «O2», en
Spotlight, el menú Inicio o tu lanzador.

La primera vez que se abre, la sesión pasa al llavero del sistema, y desde
entonces una 0.5.x ya no la puede leer: volver a ella obliga a iniciar sesión de
nuevo. Los detalles de cada sistema (en inglés):
[Renamed from O2 Cloud](docs/how-it-works.md#renamed-from-o2-cloud).

## Privacidad

- **Tus archivos y tu sesión solo van a O2.** La app habla con O2 a través del
  CLI. Aparte de O2, solo pregunta a GitHub si hay una versión nueva (de la app
  y, en Windows y Linux, del CLI) y carga las teselas de OpenStreetMap si abres
  Lugares en el mapa (OpenStreetMap ve qué zonas se miran, nunca tus fotos;
  «Lista» enseña los lugares sin el mapa). Sin analítica ni telemetría.
- **La sesión** se queda en tu ordenador: sus secretos en el llavero del
  sistema y el resto en el `auth.json` del CLI. La app no guarda ninguna
  contraseña.
- **La biblioteca de subidas** (el SHA-256 de lo que subes, para reconocer
  duplicados) se guarda en una carpeta oculta de tu propia cuenta de O2,
  `/.o2cloud-gui/`.
- **Los informes de fallo no salen de tu equipo.** Ajustes › «Crear informe de
  fallo…» guarda un `.zip` con las versiones, el sistema y los últimos registros
  del CLI, con los nombres de archivos y carpetas cambiados y sin claves. No se
  envía nada: revísalo y adjúntalo tú a un issue. Mira también
  [`SECURITY.md`](SECURITY.md).

## Documentación

La documentación técnica está en inglés:

- [Funciones con detalle](docs/features.md)
- [Cómo funciona](docs/how-it-works.md): el CLI, los archivos en partes, la
  cola, la sesión y el llavero, las limitaciones conocidas
- [Desarrollo](docs/development.md): compilar, ejecutar, probar, el arnés de la
  interfaz, la estructura del proyecto
- [Lo probado](docs/tested.md): lo comprobado con una cuenta real
- La [app del iPhone](IOS.md) y la [de Android](ANDROID.md): cómo están hechas y qué les
  falta (en castellano)
- [Hoja de ruta](ROADMAP.md) y [pruebas pendientes](PENDING_TESTS.md)
- [Publicar una versión](RELEASING.md)

## Créditos

Esta app no existiría sin
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), de
**[Daniel Pérez Fernández (@danielperez9430)](https://github.com/danielperez9430)**,
publicado con licencia MIT. El CLI implementa el acceso a O2 Cloud (su API
SAPI), el inicio de sesión, las subidas en partes, las operaciones rápidas por
ID, el `ls` lineal y la caché de listados. Cúmulo es la capa de interfaz,
verificación, Fotos y biblioteca compartida que va encima.

Gracias también por los arreglos rápidos y el trabajo detallado de la 0.10 a la
1.2, por los comandos de etiquetas y multimedia en los que se apoyan las vistas
de fotos y música, y por atender las incidencias de rendimiento, subidas en
partes y conflictos que han dado forma a este cliente. Y por la
[PR #4](https://github.com/dcarnicer/o2cloud-app/pull/4), de la que viene casi
todo lo nuevo de Cúmulo 1.2: Inicio y Recientes, editar personas, el mapa de
lugares, los enlaces a archivos, los vídeos en el visor y más.

Los issues y los pull requests son bienvenidos: mira
[development.md](docs/development.md#contributing).

## Marcas

O2 Cloud y Movistar Cloud son marcas de Telefónica. Cúmulo es un cliente no
oficial, no afiliado a Telefónica, O2, Movistar ni Synchronoss, ni respaldado ni
soportado por ellos. Usa la misma API no oficial que el CLI, y el servicio puede
cambiar en cualquier momento. Úsalo solo con tu propia cuenta y de acuerdo con
las condiciones del servicio.

## Licencia

El código de la app es MIT; mira [`LICENSE`](LICENSE). El `o2cloud-cli` incluido
también es MIT, y el mapa, los iconos y la música del pase de fotos tienen sus
propios avisos: mira [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
