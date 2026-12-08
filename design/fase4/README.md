# Fase 4 del rediseño: Fotos y Biblioteca

La fase 4 del [diagnóstico](../diagnostico/README.md) lleva a la app la cuadrícula de fotos
de la dirección «Finder de hoy» (con el préstamo de «Cuarto oscuro»,
[crítica §4](../diagnostico/critica.md)) y resuelve los hallazgos R1–R6 de la crítica
(§2.4): Cámara y los recuerdos eran tablas de `IMG_…`, Personas no tenía caras, Música era
una tabla de archivos y Documentos no decía dónde estaba cada uno. Sigue el
[prototipo](../prototipo/README.md) (`camara.html`, `personas.html`, `musica.html`) y lo
que la [fase 3](../fase3/README.md) dejó hecho (los tokens `--ui-`, las capas, los iconos
de Lucide, la barra de estado con la selección y el teclado de la lista).

## Antes y después

Una hoja por pantalla: la captura del arnés de antes a la izquierda y la de ahora a la
derecha (1280×800 salvo la 02; mismos datos inventados).

| Hoja | Qué enseña |
| --- | --- |
| [01-camara](antes-despues/01-camara.png) | Cámara: de sus años en una tabla a la cuadrícula por meses, con el raíl de años, la duración de los vídeos y lo que se está subiendo |
| [02-camara-1100](antes-despues/02-camara-1100.png) | Cámara en la ventana por defecto (1100×720) |
| [03-camara-ano](antes-despues/03-camara-ano.png) | Las fotos: antes, nombres con una miniatura de 20 px; ahora, las fotos, con la selección (✓) y sus acciones abajo |
| [04-camara-teclado](antes-despues/04-camara-teclado.png) | Con el teclado: las flechas en dos dimensiones |
| [05-camara-tamano](antes-despues/05-camara-tamano.png) | El tamaño de las fotos, con el deslizador de la barra de estado |
| [06-momento](antes-despues/06-momento.png) | Un momento abierto: de una lista de nombres a su cuadrícula |
| [07-personas](antes-despues/07-personas.png) | Personas: caras redondas recortadas de la portada |
| [08-musica-canciones](antes-despues/08-musica-canciones.png) | Música: # · Título · Artista · Álbum · Duración, de las etiquetas |
| [09-musica-albumes](antes-despues/09-musica-albumes.png) | Música › Álbumes como portadas |
| [10-musica-album](antes-despues/10-musica-album.png) | Un álbum abierto, con su cabecera |
| [11-reproductor](antes-despues/11-reproductor.png) | El reproductor a lo ancho de la ventana |
| [12-documentos](antes-despues/12-documentos.png) | Documentos con «Ubicación» |
| [13-miniaturas-al-ordenar](antes-despues/13-miniaturas-al-ordenar.png) | De paso, un fallo: al volver a dibujar una lista, las miniaturas ya conocidas salían como icono |

Lo demás, en la [línea base del arnés](../diagnostico/capturas/INDEX.md): Cámara a 1440 y
en oscuro (`67-camara-cuadricula-*`), la selección y su menú (`69`), el teclado con la vista
previa y Mayús+F10 (`70`), las fotos al mínimo (`68-…-pequenas`), Cámara con 50.000 fotos
(`71`), un lugar y una persona abiertos (`72`, `73`), y Personas, Canciones, Álbumes y el
reproductor en oscuro (`21`, `24`, `25`, `28-…-dark`; el reproductor también a 900 px).

## Qué ha cambiado

**Cámara es una cuadrícula** (lo de serie). Todas sus fotos y vídeos seguidos, de lo más
nuevo a lo más viejo, por meses: «Noviembre de 2026 · 11 fotos», con la cabecera del mes
fija arriba mientras pasan sus fotos (la del siguiente la empuja). A la derecha, un raíl
con los años para saltar; el año que se ve, en el acento. «Sin fecha» va al final, en la
cuadrícula y en el raíl. Celdas cuadradas a sangre, 2 px de separación, de 112 px por
defecto (siete u ocho columnas a 1100–1280 px); el deslizador de la barra de estado las
cambia de 72 a 240 px y se recuerda. Los vídeos llevan ▶ y su duración; lo que se está
subiendo desde Fotos sale arriba, en «Subiendo a O2 Cloud», con su miniatura de Fotos,
atenuado y con «Subiendo… 60 %» y su barra («En cola», «Esperando»), y pasa a su mes al
terminar. La barra dice «557 fotos y vídeos».

**Lista o Galería**, en la barra de herramientas, donde hay fotos: Cámara, un momento, un
lugar y una persona. Se recuerda para cada una de esas cuatro clases de vista. La lista de
Cámara son sus años, como antes (y un año abierto, su lista de archivos).

**Seleccionar, como en la lista.** Clic, ⇧-clic (un rango, en el orden de la cuadrícula) y
⌘-clic; ⌘A; un anillo de acento de 3 px y un ✓; la barra de estado con «5 seleccionados de
557 · 19,1 MB», Descargar, Mover a…, la papelera y ⋯ (Renombrar, Compartir enlace, Copiar
a…). El clic derecho y Mayús+F10, el menú de siempre. Doble clic, Intro y Espacio, la
vista previa (con ← → por las fotos de la vista).

**Con el teclado**, la cuadrícula es una sola parada de Tab (la celda del cursor) y las
flechas van en dos dimensiones: ← → de foto en foto (también de un mes a otro), ↑ ↓ a la
misma columna de la fila de arriba o de abajo (o a la última celda de una fila más
corta), Inicio y Fin, Re Pág y Av Pág; con ⇧, amplían la selección. El anillo de foco es el
de la app, con una línea blanca por dentro para que se vea sobre cualquier foto.

**Un momento, un lugar y una persona abiertos**, la misma cuadrícula, con «Ver como pase».
**Momentos** siguen en tarjetas y **Lugares** en mapa o lista, como antes.

**Personas** son caras redondas de 112 px con su nombre y cuántas fotos tiene. La CLI 2.1
da en `labels --json` la portada grande de cada persona (`preview`, ~1440 px) y dónde está
su cara en ella (`face`, en fracciones); la app recorta un círculo alrededor de la cara
(1,8 veces su tamaño, para que entren el pelo y la barbilla) sin salirse de la foto. Si no
hay cara o la portada grande no abre (un enlace caducado), la portada pequeña entera; si
no hay ninguna, un icono. Una persona sin nombre se llama «Sin nombre». La barra: «6
personas · 469 fotos».

**Música**, por sus etiquetas. «Canciones» es una tabla # · Título · Artista · Álbum ·
Duración, ordenada por artista (y dentro, por álbum y número de pista), como en Música;
se ordena también por título, álbum o duración, y se recuerda. Buscar encuentra también
por título, artista y álbum. La canción que suena va en el acento con un altavoz en lugar
de su número. «Álbumes» es una cuadrícula de portadas: la de O2 si alguna canción la trae
(`thumbnail` de `media music`) y si no una hecha con el nombre del álbum sobre uno de seis
tintes (el mismo álbum, el mismo tinte; blanco encima ≥ 5,9:1). Un álbum abierto tiene su
cabecera (portada, nombre, artista, «7 canciones · 26 min · Pop») y sus canciones por
número de pista. «Reproducir» sigue siendo el único botón principal de la vista.
«Carpetas», como estaba.

**El reproductor** va a lo ancho de la ventana, también bajo la barra lateral, con la
portada, el título y «Artista — Álbum» a la izquierda, los controles y la posición en el
centro y cerrar a la derecha. En una ventana estrecha (o con zoom) pierde la portada.

**Documentos** tiene la columna «Ubicación» (la carpeta de cada uno: «Trabajo/Proyectos»,
«O2 Cloud» en la raíz). De paso, un PDF en partes de Documentos ya se puede renombrar o
compartir (antes decía «Ábrelo desde su carpeta»).

**Un fallo de antes**, arreglado: al volver a dibujar una lista (ordenar, filtrar,
Lista/Galería), las miniaturas que ya se tenían salían como icono, porque la fila aún no
estaba en la página. Se veía en `05-orden-anadido`, `37`, `58` y `66`, y en algunas capturas de apoyo de `accesibilidad/` (columnas, zoom), que también cambian por eso.

## Decisiones

Las preguntas abiertas del prototipo (README, 10 y 14), como se pidieron:

- Agrupar **por mes**, con cabecera fija, y **raíl de años**; «Sin fecha» al final.
- Tamaño de serie **112 px**, con deslizador (72–240 px), recordado.
- Celdas **cuadradas** (la cuadrícula justificada necesitaría el ancho y el alto de cada
  foto, que `ls` no da).
- O2 sí da una portada por persona y dónde está la cara: Personas con caras.
- Lo que se sube a Cámara va **arriba**, en su propio grupo: hasta que O2 lo lista no se
  sabe en qué mes caería, y así se ve todo junto.

## Escala: cuadrícula virtual y miniaturas

La cuenta real tiene unos 46.800 archivos en Cámara. La cuadrícula (`src/photo-grid.ts`,
reutilizable: Cámara, momentos, lugares, personas, Personas y Álbumes) calcula dónde va
cada fila en una pasada (arrays tipados) y solo pone en la página las filas que cruzan la
vista, más una arriba y otra abajo; el resto es la altura de un lienzo vacío. Las filas
que salen se quitan (con lo que sus celdas habían pedido) salvo la del cursor, que se
queda para que la cuadrícula conserve su parada de Tab y el foco. Al cambiar el ancho o el
tamaño, la foto de arriba se queda donde estaba.

Las **miniaturas** siguen yendo por el `thumbnails` de la CLI, en tandas, y con la misma
caché que las filas de la lista (`requestThumbnail` en `main.ts`):

- Una celda pide la suya al entrar en la página; si sale antes de que su tanda se envíe, la
  retira y nunca se pide.
- Las tandas juntan lo pedido en 80 ms (250 ms como mucho mientras se desplaza), van de
  100 en 100 y con dos ejecuciones de la CLI a la vez como mucho; lo demás espera turno,
  y lo que se aleja mientras tanto sale de la cola.
- Los enlaces son firmados y caducan: si una miniatura no abre, se olvida y se pide otra
  vez (una vez por celda). La vista previa y el pase ya lo hacían.
- La duración de los vídeos sale de `media videos --json` (nueva orden `video_durations`
  del backend), una vez por sesión; `ls` no la da. Sin ella, ▶ solo.

**Medido en el arnés** (`71-camara-50000`: una Cámara de 50.000 fotos y vídeos, Chrome
headless, 1280×800):

| | |
| --- | --- |
| En la página al abrir | 8 filas, 56 celdas: 384 elementos en toda la cuadrícula (depende de la ventana y del tamaño, no de cuántas fotos haya) |
| Desplazarla entera en 240 pasos, uno por fotograma | fotograma medio 16,6 ms (60 por segundo), p95 18,4 ms, el peor 30–40 ms |
| Miniaturas pedidas al abrir | 56: las 48 celdas a la vista y la fila de abajo; ninguna de fuera |
| Al recorrer las 50.000 de un tirón | 979 (lo que había a la vista cuando salía cada tanda), no 50.000 |
| Al saltar a 2019 desde el raíl | 64, todas de lo que se ve |

El escenario falla si la cuadrícula pasa de 1.500 elementos, si pide una miniatura de algo
que no está a la vista (ni en la fila de arriba o de abajo) o si recorrerla entera pide más
de 4.000. Lo que no se ha medido: el listado de Cámara llega entero de una vez por IPC
(unos 10 MB con 46.800 archivos, como «Todo» antes); ver PENDING_TESTS.md §38.

## Backend

Todo opcional y omitido si va vacío: un front de antes y los listados guardados leen igual.

- `list_dir("camera")` trae sus años **y** sus fotos (la cuadrícula las enseña por meses;
  la lista, sus años).
- Las personas, con `face` y `preview` (solo enlaces de O2, y solo una cara dentro de su
  foto).
- Los listados de Música (todas, un álbum, una carpeta) traen `tracks`: las etiquetas,
  duración, enlace y portada de cada canción, así que el reproductor ya no vuelve a
  preguntar a la CLI; un álbum trae la portada de su primera canción que la tenga.
- Documentos, con la carpeta de cada archivo (`folder_path`).
- `video_durations`: la duración de cada vídeo (`media videos --json`).

`cargo test`: 217 pruebas (10 en vivo ignoradas), cuatro nuevas con las salidas reales de
la 2.2.0 (`labels-people.json`, `media-documents.json`, `media-photos.json`) y entradas
hechas a mano para lo que no tiene salida guardada.

## Accesibilidad

| | Fase 3B | Fase 4 |
| --- | --- | --- |
| Comprobaciones de `a11y.mjs` que pasan | 176 de 188 | 185 de 197 (ninguna empeora) |
| axe en claro y en oscuro | 0 violaciones | 0 violaciones (también Cámara, su selección y su menú, un lugar) |

La comprobación nueva, `cuadricula-fotos`: la cuadrícula es un `grid` con el nombre de la
vista, multiselección y su tamaño (`aria-rowcount`, `aria-colcount`, aunque casi ninguna
fila esté en la página); una parada de Tab; las flechas llevan el foco y la selección; cada
celda se llama por su archivo, si es foto o vídeo (y cuánto dura) y su fecha («IMG_260108.jpg,
foto, 7 nov 2026»); Espacio abre la vista previa y Esc devuelve el foco a la celda; Mayús+F10
abre su menú con el foco en la primera orden y vuelve; Tab sale; el raíl, Lista/Galería y
el deslizador tienen nombre; y las caras de Personas se abren con ↓ e Intro. La cabecera
de cada mes es una fila con un `columnheader` que la cruza; la copia fija de arriba es
decoración (`aria-hidden`). En colores forzados la selección y el foco van con `Highlight`
y `CanvasText`. `filas-virtuales` comprueba Cámara en su lista (sus años).

## Cómo rehacerlo

```sh
# Capturas y comparación (ver scripts/ui-harness/README.md)
node scripts/ui-harness/capture.mjs --out scripts/ui-harness/out/capturas --no-axe
node scripts/ui-harness/compare.mjs design/diagnostico/capturas scripts/ui-harness/out/capturas
node scripts/ui-harness/a11y.mjs --no-build --out scripts/ui-harness/out/a11y --baseline design/diagnostico/a11y.json
# Las hojas: <antes> es la línea base anterior a esta fase (git), <después> la de ahora
node design/fase4/herramientas/antes-despues.mjs <antes> design/diagnostico/capturas
```

Con la fase 4 la línea base tiene 138 capturas: 19 nuevas, 11 rehechas de las vistas
rediseñadas (13, 14, 21, 22, 24, 25, 27, 28, 29 y las dos 63, que ahora pasan por «Lista»)
y 5 con las miniaturas que ya salen al ordenar (05, 37, 58 y las dos 66). Las demás, iguales
píxel a píxel; una segunda ejecución da 138 de 138 iguales.

## Lo que queda

- Probarlo en la app con la cuenta real: PENDING_TESTS.md §38, «Rediseño, fase 4».
- Que `media videos` exista en la CLI 2.2.0 está documentado en el README de la app, pero no
  hay salida guardada de esa orden en `src-tauri/tests/fixtures/cli2/`: si no existe, los
  vídeos salen con ▶ solo (la app sigue).
- La duración de los vídeos se pide una vez por sesión: los que se suban después no la
  tienen hasta volver a abrir la app.
- Una cuadrícula justificada (con las proporciones de cada foto) necesitaría el ancho y el
  alto, que la CLI no da en `ls`.
- Del prototipo, sin hacer: «Importar desde Fotos» como botón propio de Cámara (sigue en
  «Subir › Desde Fotos…»), «Aleatorio», el volumen y «A continuación» en el reproductor,
  la vista de Artistas y el filtro por tipo de Documentos (crítica R6).
- La cuadrícula también para las carpetas con fotos (el prototipo pone Lista/Galería en
  «Viajes»).
