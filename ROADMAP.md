# Roadmap

## Ahora: Cúmulo 1.0.1, publicada (9 dic 2026)

La 1.0.1 solo corrige que Cúmulo es para O2 Cloud, no para Movistar Cloud. Lo que
trajo la 1.0.0:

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

- **Movistar Cloud**, si el CLI llega a soportarlo
  ([o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99)):
  elegir el servicio al iniciar sesión.

- Mejoras que abre la 2.x y aún no usa la app: «Recientes», filtros de `find`,
  `du` (espacio por carpeta y límite de carpetas), espejo O2 → disco
  (`download-dir --update/--delete`), nombrar y juntar personas, enlaces a
  archivos en «Enlaces compartidos».
- Los 12 controles de accesibilidad que aún fallan
  (`scripts/ui-harness/a11y.mjs --strict`) y una pasada con VoiceOver.
- **Visor:** reproducir un vídeo y leer un PDF entero (hoy, un fotograma y la
  primera página). `thumbnails` no da el enlace al archivo; `media videos
  --json` sí, para todos los vídeos a la vez, o el CLI podría añadirlo a
  `thumbnails` (su petición ya se lo pide a O2).
- **La cuadrícula de fotos en las carpetas normales**, no solo en Cámara,
  momentos, lugares y personas.
- **Descargar carpetas:** un paso «qué se descargaría» con `--dry-run` antes de
  una carpeta grande, y descargar un momento o un lugar con
  `download-dir --label`.
- **Música:** una vista por artista, y el género.
- **Fotos (macOS):** contar la fototeca con `PHFetchResult.count` y predicados
  de `PHFetchOptions` en lugar de recorrer todos sus elementos: con 52.000, la
  primera página de «Fotos y vídeos» tarda 1–2 minutos.
- **Biblioteca de subidas:** vaciar de la papelera de O2 las instantáneas viejas
  que deja la compactación.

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
- Notarización de macOS y firma de los instaladores de Windows, si el
  proyecto deja de ser personal.
