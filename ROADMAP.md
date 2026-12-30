# Roadmap

## Después de la 1.7.0, en la rama cumulo-1.8 (sin publicar)

- **«Conservar las dos»:** la tercera salida de «Otra versión en O2». Guarda
  la tuya al lado de la de O2 como «nombre (1)» y no toca la que había. Solo
  para archivos enteros: no para un `.zip` de carpeta ni para uno en partes.
  Reintentar, o cerrar y abrir la app, no deja una segunda copia.
- **Dos subidas a la vez:** archivos sueltos y fotos de menos de 3.500 MiB,
  de dos en dos. Carpetas, `.zip`, sincronizaciones y archivos más grandes
  van solos, y de uno en uno con un límite de velocidad o si O2 pide calma.
- **Solo algunos tipos de archivo** al sincronizar o descargar una carpeta
  («Qué archivos»: fotos y vídeos, música, documentos u otras extensiones).
  Con tipos elegidos nunca se quita nada.
- **Arreglado: Filtros de la búsqueda y archivos en partes.** «Vídeos»,
  «Fotos», «Música» y «más de 4 GB» ya encuentran los de más de 4 GB. Queda
  que un patrón de nombre como `*.mp4` no los encuentra.
- Queda probarlo con una cuenta real (`PENDING_TESTS.md` §51).

## Cúmulo 1.7.0, publicada (29 dic 2026)

- **CLI 2.9.1**, exigido e incluido. La 2.9.0 parte en varios `.zip` las
  carpetas grandes de `upload-zip`; la 2.9.1 actualiza `zbus`
  (RUSTSEC-2026-0724, solo Linux). La app llevaba el mismo `zbus` y también lo
  actualiza.
- **«Carpeta como .zip…» con carpetas grandes:** en vez de un `.zip` de más de
  4 GiB subido en partes, varios de menos (`Fotos.001.zip`…) que se abren por
  separado. Cada uno se hace, se sube y se borra antes del siguiente: en el disco
  solo hace falta sitio para uno. Si uno falla, «Reintentar» sigue por él. La app
  sigue haciendo sus propios zips en vez de llamar a `upload-zip`
  (`docs/how-it-works.md`, «Folders as .zip»): así no se pierden las carpetas
  vacías, hay progreso mientras comprime y una subida cortada sigue donde iba.
- **Arreglado: sobrescribir un archivo de una subcarpeta.** Al subir una carpeta,
  si O2 tenía otra versión de un archivo de una de sus subcarpetas y se elegía
  «Sobrescribir», iba a la carpeta de arriba, y podía mandar a la papelera otro
  del mismo nombre que hubiera allí. Ahora va a la suya. Una pregunta guardada
  por la 1.6.2, si no se sabe su subcarpeta, no sube nada y lo dice.
- **Actividad dice «Comprimiendo»** mientras hace el `.zip`; antes decía
  «Subiendo».
- **El aviso del límite de carpetas** dice que es de toda la cuenta; ya no
  aconseja subir menos a la vez, que no servía.
- Queda probarlo con una cuenta real (`PENDING_TESTS.md` §50).

## Cúmulo 1.6.2, publicada (23 dic 2026)

- **CLI 2.8.0**, exigido e incluido: el mismo código que la 2.7.1, con las
  descargas de Linux renombradas. En Linux, Ajustes vuelve a encontrar las
  versiones nuevas del CLI: hasta la 1.6.1 busca el nombre antiguo.
- **Ajustes ya no dice «Estás al día»** si hay un CLI más nuevo sin archivo
  para el sistema: lo dice, y que llegará con la app.

## Cúmulo 1.6.1, publicada (22 dic 2026)

- **CLI 2.7.1**, exigido e incluido: sube enteros los archivos de hasta 4 GiB
  exactos (antes los partía desde 4000 MiB) y no deja una segunda copia si se
  repite una subida recién hecha.
- **La app decide igual que el CLI qué va en partes:** con la 2.7.1 instalada
  desde Ajustes, la 1.6.0 (Windows y Linux) daba por fallido un archivo de
  entre 4000 MiB y 4 GiB que había subido bien. Los que otra versión ya partió
  se quedan en partes, y una subida a medias sigue desde ellas.
- **Volúmenes ajenos (`.001`, `.002`…)** de 4 GiB, como los de `split -b 4G`:
  se ven como lo que son, no juntos como si los hubiera partido el CLI.

## Cúmulo 1.6.0, publicada (18 dic 2026)

- **Listas largas sin «Mostrar más»:** la lista dibuja 500 filas y las
  siguientes al acercarse al final; el filtro, el orden y ⌘A ya iban por la
  carpeta entera, que O2 da completa.
- **Subir desde Fotos, con toda la fototeca:** la primera página sale al
  momento y el resto se lee en segundo plano en lotes de 1.000, cotejado con
  la biblioteca de subidas; el filtro por nombre, «Solo más de 4 GB»,
  «Ocultar los ya subidos», «Seleccionar pendientes» y «Todo» van por toda
  ella (pulsados antes de acabar, esperan y seleccionan al terminar). Las
  filas salen al bajar. El nombre y el tamaño de cada elemento se guardan en
  `photos-details.json` (caché de la app) por su fecha de modificación: la
  primera vez tarda lo de siempre (1-2 min con ~52.000 elementos), después
  solo se leen los nuevos o editados. «Vaciar caché» lo borra. Queda probarlo
  con la fototeca real.
- **Colas grandes:** con 1.000 trabajos o más (toda una fototeca
  seleccionada), `queue.json` se escribe como mucho una vez por segundo (el
  estado más nuevo; al cerrar la app, al momento) y la ventana recibe la cola
  como mucho una vez por segundo, tal como está entonces. Con 40.000 trabajos
  la cola ocupa ~11 MB y cada trabajo que empieza o acaba la cambiaba.

## Cúmulo 1.5.0, publicada (18 dic 2026)

- **Vista Winamp (Webamp):** sustituye a la vista retro (que solo cambiaba los
  colores de la barra). El botón «Vista Winamp» del reproductor abre las
  ventanas de [Webamp](https://github.com/captbaritone/webamp) (Winamp 2.9 en
  HTML5, MIT) sobre la app: principal, ecualizador de 10 bandas y lista,
  arrastrables, con skins `.wsz` clásicas (se elige una y se guarda; tamaño
  doble) y la tasa de bits y frecuencia reales del archivo. Detrás sigue el
  reproductor de Cúmulo: la lista de Webamp es la suya en el orden en que
  suena, con «A continuación» tras la canción; Anterior, Siguiente, Aleatorio,
  Repetir, volumen y doble clic van a él; ListenBrainz, precarga y
  restauración siguen igual; editar la lista desde Webamp no se deja. El
  ecualizador, el balance y el espectro trabajan sobre el audio real: en esta
  vista las canciones pasan por Web Audio, servidas por la propia app con
  cabeceras CORS (`cumulo-media://`, en trozos de 2 MB con `Range`). Sin
  Milkdrop (necesitaría `unsafe-eval` en la CSP). La barra se queda en una tira
  con la canción, «A continuación», listas, skin y volver.
- **Calidad del archivo:** formato, códec, bits, frecuencia de muestreo y tasa
  de bits leídos de las cabeceras reales (MP3, FLAC, Ogg/Opus, MP4/M4A, WAV,
  AAC ADTS), sin adivinar por la extensión; lo que no se puede leer se dice.
- **Listas de reproducción propias:** guardadas en el equipo por cuenta y
  borradas al cerrar sesión; crear, abrir, renombrar, borrar, reordenar, añadir
  y quitar canciones desde canciones, álbumes, artistas y la propia lista;
  importar y exportar M3U/M3U8 con `#EXTINF` e IDs/rutas de O2, avisando de las
  entradas inválidas. Los detalles, en [`docs/features.md`](docs/features.md).
- **ListenBrainz sustituye a Last.fm:** desde el 1 de diciembre de 2026 Last.fm
  exige una suscripción Pro para crear una clave de API, y la 1.4.0 salió sin
  ninguna, así que «Conectar con Last.fm» no podía conectar. Se quita Last.fm
  entero (ni clave incluida ni clave propia) y se usa ListenBrainz: gratis, sin
  clave de la app, con el token de usuario de cada uno. Ajustes › ListenBrainz
  pide el token (con un botón que abre la página de ajustes de ListenBrainz),
  lo comprueba con `validate-token` y lo guarda solo en el llavero del sistema.
  «Escuchando ahora» al empezar una canción y una escucha al pasar de la mitad
  o de 4 minutos (a los 4 minutos si no se sabe cuánto dura), con la hora en
  que empezó; cola offline persistente con envío en segundo plano (`single`
  para una, `import` en lotes de 50), 400 descarta la escucha, 429 espera lo
  que diga `X-RateLimit-Reset-In`, 401 olvida el token y conserva la cola.
  La cola que dejara Last.fm se borra al arrancar. Queda probarlo con una
  cuenta real de ListenBrainz.

## Cúmulo 1.4.0, publicada (17 dic 2026)

- **Filtros de `find`** en la búsqueda de toda la cuenta: patrón de nombre
  (`*`/`?`), tipo, tamaño mínimo y máximo, fechas de captura y de añadido, y
  carpeta bajo la que buscar; un filtro solo ya busca, sin texto.
- **`du` por carpeta en Inicio:** una tarjeta con lo que ocupa cada carpeta de
  primer nivel, con sus archivos y subcarpetas, de mayor a menor.
- **Espejo O2 → disco:** «Descargar» ofrece actualizar lo cambiado
  (`download-dir --update`) y espejar la carpeta quitando del disco lo que ya
  no está (`--delete`, a `.o2cloud-trash`), con vista previa `--dry-run` antes.
- **Descargar grupos:** «Descargar todo…» en momentos, lugares, personas y
  álbumes (`download-dir --label`).
- **Copiar carpetas:** «Copiar a…» copia carpetas enteras con `cp -r`; en su
  propia carpeta la copia se llama «nombre (copia)».
- **Listados al día solos:** un listado guardado se vuelve a pedir solo en
  segundo plano a los 1,5 s de estar a la vista; si falla, lo dice sin ventana
  de error y lo reintenta más tarde.
- **Visor:** PDF entero con el lector del sistema (hasta 64 MB; en Linux se
  queda la primera página), duración `0:01` para vídeos de menos de un segundo
  y duraciones de Cámara › Meses guardadas en caché.
- **Reproductor:** volumen y silencio, aleatorio, repetir (no / lista / esta
  canción), cola «A continuación» con menús y panel, precarga de la siguiente
  canción, restauración pausada al reabrir y barra espaciadora contextual.
- **Accesibilidad:** resueltos los 12 fallos de `a11y.mjs` (cabecera y lista
  como paradas únicas con flechas, etiquetas y errores anunciados, «Mover a…»
  como listbox, avisos más duraderos con pausa y F6, contraste ≥ 3:1 en
  segmentados y barras). Pasada manual con VoiceOver hecha (17 dic) y corregido
  el punto de la cuadrícula de Cámara (las celdas llevan su texto, no solo
  `aria-label`; `PENDING_TESTS.md` §43).
- **Fotos (macOS):** la primera página de «Fotos y vídeos» cuenta la fototeca
  con `PHFetchResult.count`, filtra con predicados de `PHFetchOptions` y solo
  lee la página pedida; queda probar con una fototeca real de ~52.000 elementos.
- **Last.fm (ya no está: en main lo sustituye ListenBrainz, ver arriba):**
  «Escuchando ahora» y scrobble con cola offline, conectando la cuenta en
  Ajustes con la autorización web de Last.fm. La 1.4.0 salió sin clave de API
  de Last.fm (la CI no la tenía), así que no podía conectar, y desde el 1 de
  diciembre de 2026 Last.fm exige Pro para crear una.
- **Biblioteca de subidas:** al compactar se borran también de la papelera de O2
  las instantáneas viejas de este dispositivo (y las que ya quedaran de
  compactaciones anteriores), en lotes, sin tocar nada ajeno y sin romper la
  compactación si la limpieza falla.
- **Login de app desde Cúmulo:** el diálogo de entrar y Ajustes ofrecen el login
  de app del CLI (sesión que se renueva sola unos 60 días sin SMS), con el
  client id y el secret escritos por el usuario; viajan al CLI por entorno
  (nunca en argv), se redactan en avisos y logs y se limpian al cerrar. La app
  no trae credenciales. Queda probarlo con un cliente OAuth real.
- **Música por artista y género:** pestañas Artistas y Géneros con «Sin
  artista»/«Sin género» al final, cabecera de artista con álbumes, canciones,
  duración y géneros, y columna/orden por Género en Canciones. El reproductor,
  la cola, la búsqueda y la restauración funcionan con esas vistas; el buscador
  encuentra también por género.

## Cúmulo 1.3.0, publicada (13 dic 2026)

Sale de una revisión de toda la app; sus arreglos se probaron en la app de
verdad en macOS y en Windows antes de publicarla ([`PENDING_TESTS.md`](PENDING_TESTS.md) §41).

- **«Subir» ofrece todo donde aparece:** en Inicio, Recientes, Música,
  Documentos y Cámara, también carpeta, carpeta como `.zip`, «Sincronizar
  carpeta…» y Fotos, todo a la raíz. Momentos, Lugares, Personas, búsquedas,
  Papelera y Enlaces siguen sin «Subir».
- **Una sola Cúmulo abierta:** abrirla otra vez trae al frente la ventana que
  ya está.
- **La ventana de login se abre sobre la de la app**, en su pantalla y al
  frente (con la app en un segundo monitor podía abrirse donde no se veía).
- **Fotos:** una Live Photo sube con su vídeo y un RAW+JPEG con los dos; cada
  elemento lleva su fecha de captura (UTC) en el nombre.
- **Dos cuentas del mismo servicio se distinguen por el teléfono:** la cola y
  la biblioteca de subidas son de cada cuenta.
- **Mover carpetas:** el `FOL-1010` de O2 se explica en castellano, con cada
  elemento que falló y cuántos se movieron.
- **La cola, más segura:** se guarda en su propio hilo y solo cuando el disco
  la tiene; un trabajo fallido nunca se olvida solo; «Limpiar terminadas» y
  «Reintentar las fallidas» hacen solo lo que dicen.
- **Parar bien también en Windows** (Ctrl+C y 3 s antes de matar el CLI), y
  los CLI acaban con la app si la matan.
- Carpetas comprobadas por ID, nombres con emojis comparados como los guarda
  O2, archivos en partes que se renombran con sus partes, manifiestos que solo
  nombran sus propias partes, descargas que no salen de su carpeta, el CLI que
  instala Ajustes elegido y comprobado por la app, el plan de borrado de una
  sincronización que caduca a los 3 días, Cámara por hora local, y arreglos
  del reproductor, la Papelera, Inicio y Actividad.
- **CLI 2.7.0**, exigido e incluido: trae `cp -r` (copiar una carpeta entera
  en el servidor), que la app aún no usa.

## Cúmulo 1.2.0, publicada (11 dic 2026)

Lo nuevo viene casi todo de la
[PR #4](https://github.com/dcarnicer/o2cloud-app/pull/4) de Daniel Pérez
(danielperez9430), el autor del CLI. Se hizo sobre la 0.5.6 y no se podía
fusionar con Cúmulo, así que sus funciones se han rehecho sobre el código y el
diseño de Cúmulo, con su crédito en cada commit
([`PENDING_TESTS.md`](PENDING_TESTS.md) §40):

- **Inicio** (espacio, carpetas frente al límite de 10.000, papelera, lo último
  y qué ocupa espacio) y **Recientes**.
- **Personas editables en O2:** cambiar el nombre, «Es la misma persona que…»,
  «Es otra persona…», «No es esta persona» y «Usar como foto principal».
- **Mapa de Lugares** con lugares agrupados, portada y número de fotos, tarjeta
  con «Ver fotos» y «Ver como pase», y «Ver todos».
- **Enlaces a archivos** en Enlaces compartidos, con selección múltiple.
- **Vídeos en el visor**, en streaming, sin guardar nada en disco.
- **Papelera** con lo que está haciendo, lo que falló y por qué, y el aviso de
  los últimos días; a la papelera en lotes de 200 por `rm`.
- **Lista o Iconos** en cualquier carpeta; Cámara por años, meses o días.
- **Ajustes:** tema Automático, Claro u Oscuro; la caché, con «Vaciar caché»;
  escuchar la música del pase; velocidades solo con números.
- **Más rápida:** una sesión comprobada vale 45 s y `labels`/`media` se guardan
  90 s, por servicio; el filtro espera a que dejes de escribir.
- Avisos con el tiempo que les queda y «Ver detalles», columnas vacías ocultas,
  estados vacíos que dicen qué hacer, y cerrar sesión no deja nada de la cuenta.
- **CLI 2.6.0**, exigido e incluido (como siempre, el último). Desde la 2.5.0
  todo lo que la app nombra por su ID lleva su tipo (`file:<id>`, `folder:<id>`,
  `link:<id>`;
  [o2cloud-cli#108](https://github.com/danielperez9430/o2cloud-cli/issues/108)).
  Hasta la 2.4 un número se buscaba antes como carpeta que como archivo, así
  que borrar, mover, renombrar, copiar, compartir o descargar un archivo cuyo
  ID tuviera también una carpeta actuaba sobre la carpeta (ya pasaba en la
  1.1). Con él: una carpeta que va a la papelera solo en parte dice qué se
  llevó; una sesión que el CLI no puede leer (llavero bloqueado, archivo
  dañado) se dice, sin la ventana de entrar, y la cola se pausa por eso en
  vez de fallar cada trabajo; los `.tmp`, los nombres que empiezan por un punto y el
  límite de subidas de Movistar Cloud (`MED-1048`) se explican en español; y
  la corrección del `Referer` (el CLI ya no manda la `validationkey` a una
  redirección). Con la 2.6.0, el login de app del CLI sirve también para
  Movistar Cloud: una sesión así se renueva sola también allí.
- **Arreglos de la prueba con la cuenta real (10 dic):** «Mostrar en su
  carpeta» ya no abre un listado guardado viejo sin el archivo (una carpeta
  hecha con «Nueva carpeta» se guardaba dos veces y una no se renovaba);
  «Mover a…» y «Copiar a…» se abren donde estás, con los nombres de ahora y
  sin ofrecer lo que se mueve; las confirmaciones nativas, en castellano; el
  título del visor, fuera de los botones de la ventana; y los números
  concuerdan («1 elemento borrado»). Comprobados con la cuenta real el 11 dic.
- **La sesión web se mantiene viva mientras Cúmulo está abierto:** O2 la
  cerraba tras un rato sin usarse (el 10 dic, en menos de una hora) y lo
  siguiente pedía otra vez el SMS. Ahora, tras 20 minutos sin que nada la use,
  la app la comprueba (`status`) y eso la mantiene; el 11 dic, hora y media sin
  tocar la app y seguía listando. No puede con el Mac dormido o la app cerrada.
  El diálogo de entrar ya no dice que la sesión dura 24 horas.

## Cúmulo 1.1.0, publicada (9 dic 2026)

- **CLI 2.3.0**, exigido e incluido (el mínimo es siempre el último CLI).
- **Movistar Cloud, en pruebas (experimental):** el diálogo de inicio de sesión
  deja elegir «O2 Cloud» o «Movistar Cloud (experimental)», abre la página de
  inicio de sesión de cada uno y recuerda la elección; con una sesión de
  Movistar Cloud, todo lo que nombra el servicio dice Movistar Cloud. Cada
  servicio tiene su biblioteca de subidas y sus carpetas fijadas, y un trabajo
  de la cola solo va a la cuenta con la que se añadió. El autor del CLI lo ha
  probado con una cuenta real; con Cúmulo falta probarlo
  ([`PENDING_TESTS.md`](PENDING_TESTS.md) §39,
  [o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99)).
- **Reconocimiento de caras** en Ajustes › Personas (`faces` del CLI): activarlo,
  o desactivarlo tras un aviso nativo de que borra las personas y sus nombres; y
  Personas dice cuándo está desactivado, con un botón para activarlo.
- **Sesiones que se renuevan solas** (el inicio de sesión de app del CLI): una
  caducada ya no pausa la cola ni pide entrar; la renueva la siguiente orden, y
  solo si falla se pide el inicio de sesión. Ajustes dice «Se renueva sola».

## Cúmulo 1.0.1, publicada (9 dic 2026)

La 1.0.1 solo corrige que Cúmulo es para O2 Cloud, no para Movistar Cloud
(entonces el CLI no podía conectarse a Movistar Cloud). Lo que trajo la 1.0.0:

La rama `cli-v2-ux` (desde el 7 dic 2026) pasó a `main` y salió entera como
**Cúmulo 1.0.0**. En macOS se probó con el borrador la actualización desde la
0.5.6; en Windows y Linux falta probarla, ya con el actualizador real.

- **Nombre nuevo: Cúmulo** («Cliente para O2 Cloud»), con el
  icono C «Ventana», para no usar la marca de Telefónica como nombre ni como
  logo. Las instalaciones 0.5.x pasan a Cúmulo al actualizar, sin dejar una
  segunda copia: en macOS la app se renombra sola en Aplicaciones, en Windows
  el instalador quita «O2 Cloud» y en Linux el paquete `cumulo` sustituye a
  `o2-cloud`. Se conservan datos, cola, ajustes y sesión
  ([`design/renombre/PLAN.md`](design/renombre/PLAN.md)).
- **CLI 2.2.1** (esquema 2), sin compatibilidad con 1.x; en Linux, el binario
  oficial, que funciona desde Ubuntu 22.04. En macOS el CLI va firmado con el
  certificado de la app y se actualiza con ella.
- **La sesión en el llavero del sistema** (Llavero de macOS, Administrador de
  credenciales de Windows, Secret Service en Linux); una 0.5.x ya no la lee.
  `O2CLOUD_KEYCHAIN=0` la deja en `auth.json`.
- **Rediseño** («Finder de hoy»): barra lateral por tareas con carpetas
  fijadas, Papelera y Enlaces como vistas, panel Actividad, barra de
  herramientas unificada y menú nativo en macOS, cuadrícula de fotos, Personas
  con caras, Música por etiquetas, teclado y lectores de pantalla
  ([`design/diagnostico/README.md`](design/diagnostico/README.md),
  [`design/fase3/`](design/fase3/README.md), [`design/fase4/`](design/fase4/README.md)).
- **Mover por partes** las carpetas de más de 1.000 elementos, como un trabajo
  de la cola.
- **macOS 11** como mínimo.

Lo que falta comprobar (actualizar desde la 0.5.6 en los tres sistemas,
Windows, Linux, Mac Intel, VoiceOver) está en
[`PENDING_TESTS.md`](PENDING_TESTS.md) §38. El plan y la historia de la
migración, en [`V2_PLAN.md`](V2_PLAN.md).

## Después

- **Enlaces compartidos:** O2 no da la ruta ni los usos de un enlace a un
  archivo, ni cuándo se creó uno a una carpeta; si algún día los da, mostrarlos.

## Aparcado

- **Movistar Cloud**, de en pruebas a normal: aparcado el 17 dic 2026 porque no
  hay forma de probarlo con una cuenta real en Cúmulo. No se avanza hasta poder
  probarlo (`PENDING_TESTS.md` §39). Cuando se retome: las dos cuentas a la vez,
  sin volver a iniciar sesión al cambiar (perfiles del CLI, `--profile`).

## Más adelante

- Validación completa en Windows y Linux nativo: además de lo de
  [`PENDING_TESTS.md`](PENDING_TESTS.md) §38, cerrar la app a mitad de una
  subida, una cola de miles de trabajos y un archivo de más de 4 GB (comparando
  el uso de disco, el tiempo de subida y la reanudación con el troceado
  `.o2part` antiguo).
- Sincronización de la biblioteca entre dos equipos físicos.
- **Actualizaciones de la app:** buscarlas de vez en cuando mientras la app
  sigue abierta y descargarlas en segundo plano, para que reiniciar sea la única
  espera; canales estable y beta, y conservar la versión anterior para volver
  atrás; comprobar que la versión nueva lista archivos antes de cambiar a ella.
  Probar el actualizador sin red, con la descarga cortada y con una firma mala.
- **Archivos en partes:** quitar la vía de subida `.o2part` de reserva
  (`PREFER_CLI_SPLIT` en `transfer.rs`), conservando la lectura y la descarga
  de los `.o2part` antiguos; borrar un archivo en partes con un solo `rm` cuando
  el CLI sepa borrar un grupo por su nombre base (hoy, uno por parte).
- **Fotos:** probar a cancelar una descarga real de iCloud sin nada en caché.
- **App para iPhone** (pedida el 12 dic 2026): la primera versión pública es la 1.0.0
  (30 dic 2026). Tiene interfaz propia y lleva el CLI dentro, con un parche. Cómo está
  hecha y qué le falta, en [`IOS.md`](IOS.md); lo que hay que probar a mano, en
  [`PENDING_TESTS.md`](PENDING_TESTS.md) §49, §52 y §53. Decidido:
  - **Solo iPhone**, con iOS 17 o posterior, y fuera de la App Store: un IPA sin
    firmar en las releases `ios-v…`, para Feather, AltStore o SideStore. De momento
    se instala con Feather y el certificado propio, desde una fuente de apps en la
    página web.
  - **En la 0.1.0:** subir las fotos y los archivos que se elijan, guardar
    y compartir archivos, mover y copiar, documentos y PDF enteros con Quick Look, y
    el aviso de versión nueva.
  - **En la 0.2.0:** la copia automática de las fotos nuevas, sin duplicados.
  - **En la 1.0.0:** la música con sus portadas, su calidad y por carpetas.
  - **Después:** actuar sobre varios archivos a la vez, descargar carpetas, el mapa
    de Lugares, los archivos en partes, Actividad y ListenBrainz.
- **App para Android** (pedida el 12 dic 2026), empezada el 30 dic 2026: la del
  iPhone, con lo suyo de Android en Kotlin. Funciona en el emulador, también la copia
  automática con la app cerrada. Sin probar en un teléfono ni con una cuenta de verdad,
  y sin publicar. Cómo está hecha y qué falta, en [ANDROID.md](ANDROID.md).
  - **Fuera de Google Play:** un APK en las releases `android-v…`. Falta crear la clave
    con la que se firma.
  - **Después:** que suenen las canciones ALAC, y lo mismo que falta en el iPhone.
- Notarización de macOS y firma de los instaladores de Windows, si el
  proyecto deja de ser personal.
