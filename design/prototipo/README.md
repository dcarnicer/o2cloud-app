# Prototipo del rediseño «Finder de hoy» (7 dic 2026)

Prototipo estático, en HTML y CSS, de cómo quedaría O2 Cloud con las decisiones del
[diagnóstico](../diagnostico/README.md): barra lateral por tareas, panel **Actividad** a la
derecha, dirección visual **«Finder de hoy»** con la cuadrícula de fotos de «Cuarto oscuro»
y la disciplina de estados de «Taller». Sirve para ver y corregir el aspecto **antes** de
tocar la app: no cambia nada de `src/`, no usa la red, ni la cuenta, ni el CLI.

Datos inventados, los del arnés (`scripts/ui-harness/fixture.mjs`): «Viajes», «Lisboa
2024», «IMG_2041.jpg», «Persona 1»…

## Cómo verlo

Abrir cualquier `.html` de esta carpeta en Chrome o Safari (`file://`, sin servidor). Siguen
el tema del sistema; para forzarlo, y para otras variantes, se añade a la dirección:

| Parámetro | Qué hace |
| --- | --- |
| `?tema=oscuro` / `?tema=claro` | Fuerza el tema (`<html data-theme>`) |
| `?actividad=cerrada` | La ventana con el panel Actividad oculto (su botón pasa a la barra) |
| `?plataforma=linux` | Sin translucidez ni semáforos (Linux y Windows) |

Las páginas se enlazan entre sí desde la barra lateral (Viajes, Cámara, Personas, Música).
En Cámara el deslizador de abajo cambia de verdad el tamaño de las miniaturas, y en
Actividad las secciones se pliegan.

## Páginas

| Página | Qué enseña | Capturas |
| --- | --- | --- |
| [`archivos.html`](archivos.html) | La ventana principal en **Viajes**: barra lateral por tareas con su pie (actividad y cuota), barra unificada (‹ › · título · Lista/Galería · Subir · «Buscar en Viajes»), lista a sangre de 28 px con cebra, 4 filas seleccionadas (una suelta y un bloque de 3) con el cursor del teclado, un archivo «Incompleto», la barra de estado convertida en barra de selección y el panel **Actividad** acoplado. | `archivos-1100-*`, `archivos-900-*` (panel cerrado: prioridad de columnas), `archivos-900-actividad-*` (panel superpuesto), `archivos-1440-*`, `archivos-linux-claro` |
| [`camara.html`](camara.html) | **Fotos › Cámara** como cuadrícula continua por meses con cabeceras fijas, raíl de años para saltar, vídeos con duración, una foto que aún se está subiendo, una seleccionada, «Importar desde Fotos» y el deslizador de tamaño en la barra de estado (como Finder). | `camara-1100-*` |
| [`actividad.html`](actividad.html) | Hoja de estados del panel: (1) todo a la vez, (2) detalle técnico desplegado, fila bajo el ratón con Cancelar, «Reintentar» con el foco del teclado, «Confirmando con O2» sin barra falsa y cola abierta, (3) en pausa, (4) sesión caducada, (5) todo al día; y las cuatro variantes del pie de la barra lateral. No es una ventana: es una hoja de especificación. | `actividad-1100-*`, `actividad-completa-*` (página entera) |
| [`personas.html`](personas.html) | **Fotos › Personas** con caras redondas (retratos abstractos inventados) en vez de filas con emoji de carpeta. | `personas-1100-*` |
| [`musica.html`](musica.html) | **Biblioteca › Música** con columnas de etiquetas (# · Título · Artista · Álbum · Duración), la canción que suena marcada, «Reproducir» como único botón principal de la vista y el reproductor a lo ancho de la ventana, también bajo la barra lateral. | `musica-1100-*` |

Todas se capturan a 1100×720 (la ventana por defecto) en claro y oscuro; `archivos`
además a 900×600 (mínimo) y 1440×900. Capturas a 2× en [`capturas/`](capturas/), con
`-claro` / `-oscuro` al final del nombre.

## Principios aplicados

1. **Convenciones de macOS antes que inventar.** Semáforos dentro de la barra lateral, una
   sola fila de herramientas en la barra de título, el panel Actividad como un inspector
   con su cabecera en la misma fila, barra de estado abajo como la de Finder, selección en
   bloque azul redondeado (gris cuando la lista no tiene el foco), iconos de la barra
   lateral en el color de acento, cebra suave en la lista.
2. **El contenido manda; el cromo calla.** Lista a sangre: sin tarjeta, sin sombras, sin
   halos, sin mayúsculas. Lo único con sombra de elevación es lo que flota (el panel
   superpuesto por debajo de 1100 px). Del borde de la ventana a la primera fila hay 84 px
   (antes ~190 más la barra de título nativa): caben 21 filas a 1100×720 en vez de ~12.
3. **Color solo para la selección y el estado.** Azul = en curso o seleccionado; ámbar =
   esperando (disco, sesión, conflicto por decidir, archivo incompleto); rojo = error (y
   botón de lo irreversible); el verde no aparece en pantalla: «terminado» es un ✓ gris.
   La dirección de una transferencia se dice con flecha y con texto («Subiendo»,
   «Descargando»), no con color.
4. **Un solo botón principal por vista**, y solo cuando hay una acción clara: «Reproducir»
   en Música, «Reanudar» o «Iniciar sesión…» en Actividad. En la barra de herramientas no
   hay botones azules (como en Finder): Subir es un botón sin borde con texto.
5. **El nombre siempre tiene sitio.** La lista es un contenedor con *container queries*:
   el nombre no baja de 240 px; por debajo de 740 px de lista se va **Añadido** y por
   debajo de 500 px **Fecha** (sistema de prioridad de columnas). A 1100 px con el panel
   acoplado se ven Nombre · Tamaño · Fecha; a 1440 px, las cuatro.
6. **El estado del sistema siempre a la vista.** Pie fijo de la barra lateral («2 en curso ·
   8 min», «3 necesitan algo», cuota) que abre Actividad; en el panel, lo que necesita una
   decisión arriba, con **una** acción por fila (Elegir…, Reparar…, Reintentar) y el
   mensaje **entero** en una segunda línea (2 líneas como mucho); barras finas **solo**
   con progreso real; la pausa se dice una vez, en la cabecera.
7. **Las fotos se miran, no se leen.** Cuadrícula cuadrada con 2 px de separación, cabeceras
   de mes de 20 px, raíl de años, tamaño con deslizador; Personas con caras.
8. **Accesible de serie** (accesibilidad.md §3): contraste comprobado par a par en los dos
   temas (tabla abajo), anillo de foco de 2 px ≥ 3:1 (blanco por dentro sobre el azul),
   objetivos ≥ 24 px (filas y botones de barra 28 px), `role="grid"` con `aria-selected`,
   `aria-sort`, `aria-current`, `role="progressbar"` con `aria-valuetext` («4,3 de 9,6 GB,
   quedan 8 minutos»), botones que nombran su objeto («Reparar IMG_0457.jpg»), iconos
   `aria-hidden` y el tipo de archivo en texto para el lector de pantalla, un `h1` con la
   vista, movimiento reducido (el indicador de «Confirmando» se queda quieto) y colores
   forzados (selección con `Highlight`). axe-core (el del arnés, reglas WCAG 2.1 A y AA)
   no encuentra ninguna violación en las cinco páginas, ni en claro ni en oscuro.

## Tokens ([`tokens.css`](tokens.css))

Pensado para ser la semilla de la fase 1 de la migración (sistema.md §4.2): mismo prefijo
`--o2-`, mismos tres niveles y casi los mismos nombres; lo que cambia son los valores.
`prototipo.css` lo importa dentro de `@layer tokens` con el orden de capas de §4.4.

- **Primitivos**: grises neutros con el ligerísimo tono frío de los del sistema
  (`--o2-neutral-0…1000`), el azul O2 (`--o2-blue-*`), rojo, ámbar y verde, transparencias,
  familias, una escala corta de 6 tamaños (11 · 12 · 13 · 15 · 20 · 26 px, en `rem`),
  pesos, espacio de base 4, 6 radios, duraciones y capas.
- **Semánticos**, comentados uno a uno: superficies (`surface-app`, `-toolbar`,
  `-sidebar`, `-sidebar-vibrant`, `-inspector`, `row-alt-bg`…), texto, bordes, acento,
  controles, interacción (`selected-*`, `selected-inactive-*`, `nav-selected-*`), los
  cuatro estados con `fg`/`bg`/`border`/`solid`/`on-solid`, progreso, foco, elevación y
  medios. Claro por defecto; oscuro con `prefers-color-scheme` salvo
  `data-theme="light"`, y forzado con `data-theme="dark"`. Las dos copias del bloque
  oscuro son idénticas (lo comprueba `contraste.mjs`). Sin `color-mix()` ni
  `light-dark()`: todos los tintes son literales por tema.
- **De componente**: alturas de control 24/28/32, iconos 12/16/20/24, fila 28 px con
  sangrado de 10 px y caja de 20 px para icono o miniatura (el nombre empieza siempre en
  la misma x), barra de herramientas 52 px, barra de estado 36 px, barra lateral 208 px,
  inspector 320 px, miniatura de fotos 112 px.

Decisiones que conviene saber:

- **Acento**: `#0A64E0` en claro (el azul de selección de macOS, a medio camino del azul de
  marca); en oscuro `#1A6FE8` para rellenos y `#4C9AFF` para texto, iconos y barras. Con
  el `#0058D0` de macOS la fila seleccionada en oscuro se quedaba en 2,6:1 frente a una
  normal; `#1A6FE8` da 3,6:1 y el blanco encima 4,7:1.
- **Texto secundario más oscuro que el de macOS** (`#636368` frente a ~`#8A8A8E`): el de
  macOS no llega a 4,5:1 ni sobre blanco ni sobre la barra lateral. En la fila
  seleccionada todo el texto es blanco (un gris claro sobre el azul no pasa) y en la
  selección sin foco el secundario sube a `#3A3A3C`.
- **Barra lateral translúcida**: `surface-sidebar-vibrant` (blanco al 80 %) sobre el
  material del sistema en macOS; `surface-sidebar` sólido en Linux, Windows y con
  «Reducir transparencia». El prototipo simula el escritorio con un degradado detrás
  (capa `simulacion`, que no es de la app) y el contraste se mide en sus dos extremos.
- **11 px solo para etiquetas y contadores** (cabeceras de sección, duración sobre una
  miniatura, años del raíl); toda segunda línea con información es de 12 px
  (accesibilidad §3.7 pide nada esencial por debajo de 12).
- **La pista de las barras no llega a 3:1** frente al fondo (1,3:1): lo que se mide es el
  relleno, que pasa frente a la pista (3,9:1) y frente al fondo (≥ 4,4:1), y el progreso
  también va en texto. Una pista de 3:1 obligaría a un relleno casi negro.

## Componentes y a qué corresponden en la app

Las clases siguen la convención de sistema.md §4.4 (`.o2-componente`, `--variante`,
`__parte`, estados por ARIA o `data-*`). Solo leen tokens semánticos o de componente.

| Pieza del prototipo | Clases | Sustituye en la app de hoy |
| --- | --- | --- |
| Ventana de tres columnas | `.o2-window`, `.o2-main`, `.o2-traffic` (simulado) | `#app` con `.topbar` + `.sidebar` + `#content`; la barra de título nativa pasa a `titleBarStyle: Overlay` y `hiddenTitle` en `tauri.conf.json`, con `data-tauri-drag-region` en la barra |
| Barra lateral por tareas | `.o2-sidebar`, `.o2-nav`, `.o2-nav__label`, `.o2-nav-item` (`aria-current`) | `.sidebar`, `.places`, `#memories`, `#library`, `.sidebar-label`, `renderPlaces()`; carpetas raíz solo las fijadas (ajuste nuevo) |
| Pie de la barra lateral | `.o2-sidebar__footer`, `.o2-summary--{danger,warning,quiet}`, `.o2-quota` | `#transfers-btn`, `#transfers-count`, `#transfers-progress`, `renderTransfersButton()` y `#quota*` de la `.topbar` (que desaparece; `#session-badge` pasa a mostrarse solo cuando hay problema) |
| Barra unificada | `.o2-toolbar`, `.o2-toolbar__title`, `.o2-segmented`, `.o2-search`, `.o2-button--ghost`, `.o2-icon-button` | `.toolbar`, `#back-btn`, `#breadcrumbs`, `#folder-title`, `#upload-btn`, `#search`, `#view-toggle`, `#refresh-btn` (a ⌘R), `#new-folder-btn` (al menú de Subir y ⇧⌘N) |
| Lista (DataTable) | `.o2-list` (contenedor de *container queries*), `.o2-list__head`, `.o2-colhead[aria-sort]`, `.o2-row[aria-selected]`, `.o2-name`, `.o2-thumb`, `.o2-inline-status` | `#table-wrap`, `#file-list`, `renderListing()`, `renderRow()`, `renderSortHeaders()`; las casillas fijas desaparecen y `#load-more` pasa a lista virtualizada |
| Barra de estado / selección | `.o2-statusbar`, `.o2-statusbar__actions` | `#selection-bar`, `#selection-text`, `#selection-download`, `#selection-trash` (que deja de ser rojo); Mover a… sale del menú contextual |
| Panel Actividad | `.o2-activity`, `__header`, `__summary`, `.o2-asection`, `.o2-aitem` (`--compact`, `__msg`, `__details`), `.o2-progress` | `#transfers-popover`, `#queue-list`, `#transfers-pause`, `#transfers-retry`, `#transfers-clear` (al menú ⋯), `renderQueue()`, `createQueueRow()`, `updateQueueRow()`, `toggleQueuePause()` |
| Cuadrícula de fotos | `.o2-photos`, `.o2-photos__header` (fija), `.o2-photo-grid` (un `listbox` multiselección por mes), `.o2-photo` (`option`; `--video`, `--uploading`, `[aria-selected]`), `.o2-years`, `.o2-slider` | `openVirtualFolder()` de Cámara (años como filas) y `renderListing()` con miniaturas de 28 px; se reusaría en Momentos abiertos, Lugares y Personas |
| Personas | `.o2-people`, `.o2-person` | `renderLabelViews()` (filas con emoji); la cara saldría de la portada de O2 o de la primera foto (por verificar con la CLI 2.1 `face`) |
| Música y reproductor | `.o2-list--music`, `.o2-row[data-playing]`, `.o2-viewbar`, `.o2-player` | `#view-toggle`, `#play-music-btn`, `#player`, `#player-*`; columnas desde las etiquetas que ya se leen |
| Iconos | `.o2-icon` (`--xs`, `--md`, `--lg`) + `<use href="#i-…">` | emoji, glifos y los 3 SVG de `ICON_PATHS`; en TS sería `icon("folder")` devolviendo el SVG de un mapa de *paths* |

## Contraste

`node design/prototipo/herramientas/contraste.mjs --md` (lee `tokens.css`, resuelve los
`var()`, compone las transparencias y mide). Mínimos: 7:1 para el texto principal (meta
propia), 4,5:1 para todo texto, 3:1 para iconos, bordes de campo, anillos de foco y barras.
Todos pasan en los dos temas (la última fila es informativa, ver «Decisiones» arriba).

| Par | Tokens | Mín. | Claro | Oscuro |
| --- | --- | --- | --- | --- |
| Texto principal sobre el contenido | `text-primary` / `surface-app` | 7 | #1d1d1f / #ffffff **16,83** ✓ | #ebebed / #1e1e1e **14,00** ✓ |
| Texto principal sobre la fila de cebra | `text-primary` / `row-alt-bg` | 7 | #1d1d1f / #f5f5f7 **15,46** ✓ | #ebebed / #262627 **12,70** ✓ |
| Texto secundario (tamaño, fecha) sobre el contenido | `text-secondary` / `surface-app` | 4,50 | #636368 / #ffffff **5,97** ✓ | #a1a1a6 / #1e1e1e **6,48** ✓ |
| Texto secundario sobre la fila de cebra | `text-secondary` / `row-alt-bg` | 4,50 | #636368 / #f5f5f7 **5,49** ✓ | #a1a1a6 / #262627 **5,88** ✓ |
| Texto secundario sobre la barra de herramientas | `text-secondary` / `surface-toolbar` | 4,50 | #636368 / #ffffff **5,97** ✓ | #a1a1a6 / #2a2a2b **5,57** ✓ |
| Texto secundario sobre Actividad | `text-secondary` / `surface-inspector` | 4,50 | #636368 / #f7f7f8 **5,58** ✓ | #a1a1a6 / #232324 **6,10** ✓ |
| Texto secundario sobre Actividad con el ratón encima | `text-secondary` / `surface-inspector` + `hover-bg` | 4,50 | #636368 / #ededee **5,11** ✓ | #a1a1a6 / #303031 **5,11** ✓ |
| Texto secundario sobre la barra lateral sólida | `text-secondary` / `surface-sidebar` | 4,50 | #636368 / #ececef **5,07** ✓ | #a1a1a6 / #2c2c2e **5,42** ✓ |
| Texto secundario sobre la barra lateral translúcida (arriba) | `text-secondary` / escritorio + `surface-sidebar-vibrant` | 4,50 | #636368 / #e4e7ef **4,84** ✓ | #a1a1a6 / #25272c **5,82** ✓ |
| Texto secundario sobre la barra lateral translúcida (abajo) | `text-secondary` / escritorio + `surface-sidebar-vibrant` | 4,50 | #636368 / #ece9ea **4,95** ✓ | #a1a1a6 / #282727 **5,78** ✓ |
| Lugar actual de la barra lateral | `text-primary` / escritorio + `surface-sidebar-vibrant` + `nav-selected-bg` | 4,50 | #1d1d1f / #d7d4d5 **11,42** ✓ | #ebebed / #3e3d3d **9,14** ✓ |
| Contador del lugar actual (Papelera 15) | `nav-selected-fg-secondary` / escritorio + `surface-sidebar-vibrant` + `nav-selected-bg` | 4,50 | #3a3a3c / #d7d4d5 **7,70** ✓ | #dcdce0 / #3e3d3d **7,96** ✓ |
| Fila seleccionada (lista con foco) | `selected-fg` / `selected-bg` | 4,50 | #ffffff / #0a64e0 **5,37** ✓ | #ffffff / #1a6fe8 **4,68** ✓ |
| Tamaño y fecha en fila seleccionada | `selected-fg-secondary` / `selected-bg` | 4,50 | #ffffff / #0a64e0 **5,37** ✓ | #ffffff / #1a6fe8 **4,68** ✓ |
| Fila seleccionada sin foco | `text-primary` / `selected-inactive-bg` | 4,50 | #1d1d1f / #dcdce0 **12,31** ✓ | #ebebed / #3a3a3c **9,53** ✓ |
| Tamaño y fecha en fila seleccionada sin foco | `selected-inactive-fg-secondary` / `selected-inactive-bg` | 4,50 | #3a3a3c / #dcdce0 **8,30** ✓ | #dcdce0 / #3a3a3c **8,30** ✓ |
| Botón principal | `accent-on-solid` / `accent-solid` | 4,50 | #ffffff / #0a64e0 **5,37** ✓ | #ffffff / #1a6fe8 **4,68** ✓ |
| Botón principal con el ratón encima | `accent-on-solid` / `accent-solid-hover` | 4,50 | #ffffff / #0957c4 **6,62** ✓ | #ffffff / #1563d4 **5,57** ✓ |
| Botón con borde | `text-primary` / `control-bg` | 4,50 | #1d1d1f / #ffffff **16,83** ✓ | #ebebed / #48484a **7,66** ✓ |
| Opción no elegida del segmentado (texto) | `text-secondary` / `control-track` | 4,50 | #636368 / #e5e5e7 **4,75** ✓ | #a1a1a6 / #1e1e1e **6,48** ✓ |
| Botón sin borde azul («Ver todo», «Limpiar») sobre Actividad | `accent-text` / `surface-inspector` | 4,50 | #0a64e0 / #f7f7f8 **5,01** ✓ | #4c9aff / #232324 **5,51** ✓ |
| Enlace sobre el contenido | `text-link` / `surface-app` | 4,50 | #0a64e0 / #ffffff **5,37** ✓ | #4c9aff / #1e1e1e **5,85** ✓ |
| Marcador de posición del buscador | `text-secondary` / `field-bg` | 4,50 | #636368 / #ffffff **5,97** ✓ | #a1a1a6 / #1e1e1e **6,48** ✓ |
| Error sobre el contenido | `danger-fg` / `surface-app` | 4,50 | #c8201e / #ffffff **5,70** ✓ | #ff6b61 / #1e1e1e **5,98** ✓ |
| Error sobre Actividad | `danger-fg` / `surface-inspector` | 4,50 | #c8201e / #f7f7f8 **5,33** ✓ | #ff6b61 / #232324 **5,63** ✓ |
| Error sobre su fondo tintado | `danger-fg` / `danger-bg` | 4,50 | #c8201e / #fdeeed **5,06** ✓ | #ff6b61 / #3a1715 **5,73** ✓ |
| Espera / aviso sobre el contenido | `warning-fg` / `surface-app` | 4,50 | #a15c00 / #ffffff **5,19** ✓ | #f0a53a / #1e1e1e **8,06** ✓ |
| «Incompleto» sobre la fila de cebra | `warning-fg` / `row-alt-bg` | 4,50 | #a15c00 / #f5f5f7 **4,77** ✓ | #f0a53a / #262627 **7,31** ✓ |
| Espera / aviso sobre su fondo tintado | `warning-fg` / `warning-bg` | 4,50 | #a15c00 / #fff4e0 **4,76** ✓ | #f0a53a / #33260f **7,12** ✓ |
| Éxito sobre el contenido | `success-fg` / `surface-app` | 4,50 | #1e7b34 / #ffffff **5,33** ✓ | #5fd17a / #1e1e1e **8,64** ✓ |
| Éxito sobre su fondo tintado | `success-fg` / `success-bg` | 4,50 | #1e7b34 / #eaf6ec **4,80** ✓ | #5fd17a / #16301d **7,38** ✓ |
| Información sobre su fondo tintado | `info-fg` / `info-bg` | 4,50 | #0957c4 / #eef4fe **5,99** ✓ | #8cbcff / #13284a **7,52** ✓ |
| Botón destructivo (solo irreversible) | `danger-on-solid` / `danger-solid` | 4,50 | #ffffff / #c8201e **5,70** ✓ | #ffffff / #d42b22 **5,04** ✓ |
| Texto sobre relleno ámbar | `warning-on-solid` / `warning-solid` | 4,50 | #1d1d1f / #f0a53a **8,13** ✓ | #1d1d1f / #f0a53a **8,13** ✓ |
| Anillo de foco sobre el contenido | `focus-color` / `surface-app` | 3 | #0a64e0 / #ffffff **5,37** ✓ | #4c9aff / #1e1e1e **5,85** ✓ |
| Anillo de foco sobre la cebra | `focus-color` / `row-alt-bg` | 3 | #0a64e0 / #f5f5f7 **4,93** ✓ | #4c9aff / #262627 **5,31** ✓ |
| Anillo de foco sobre la barra de herramientas | `focus-color` / `surface-toolbar` | 3 | #0a64e0 / #ffffff **5,37** ✓ | #4c9aff / #2a2a2b **5,03** ✓ |
| Anillo de foco sobre Actividad | `focus-color` / `surface-inspector` | 3 | #0a64e0 / #f7f7f8 **5,01** ✓ | #4c9aff / #232324 **5,51** ✓ |
| Anillo de foco sobre la barra lateral | `focus-color` / escritorio + `surface-sidebar-vibrant` | 3 | #0a64e0 / #ece9ea **4,44** ✓ | #4c9aff / #282727 **5,22** ✓ |
| Anillo de foco sobre un botón con borde | `focus-color` / `control-bg` | 3 | #0a64e0 / #ffffff **5,37** ✓ | #4c9aff / #48484a **3,20** ✓ |
| Anillo de foco dentro de la fila seleccionada | `focus-color-on-accent` / `selected-bg` | 3 | #ffffff / #0a64e0 **5,37** ✓ | #ffffff / #1a6fe8 **4,68** ✓ |
| Fila seleccionada frente a una normal | `selected-bg` / `surface-app` | 3 | #0a64e0 / #ffffff **5,37** ✓ | #1a6fe8 / #1e1e1e **3,56** ✓ |
| Fila seleccionada frente a la cebra | `selected-bg` / `row-alt-bg` | 3 | #0a64e0 / #f5f5f7 **4,93** ✓ | #1a6fe8 / #262627 **3,23** ✓ |
| Borde del buscador frente a la barra | `border-control` / `surface-toolbar` | 3 | #8a8a8f / #ffffff **3,44** ✓ | #7c7c82 / #2a2a2b **3,46** ✓ |
| Borde del buscador frente al campo | `border-control` / `field-bg` | 3 | #8a8a8f / #ffffff **3,44** ✓ | #7c7c82 / #1e1e1e **4,02** ✓ |
| Relleno de progreso frente a la pista | `progress-fill` / `progress-track` | 3 | #0a64e0 / #dcdce0 **3,93** ✓ | #4c9aff / #3a3a3c **3,98** ✓ |
| Relleno de progreso frente a Actividad | `progress-fill` / `surface-inspector` | 3 | #0a64e0 / #f7f7f8 **5,01** ✓ | #4c9aff / #232324 **5,51** ✓ |
| Relleno de la cuota frente a la barra lateral | `progress-fill` / escritorio + `surface-sidebar-vibrant` | 3 | #0a64e0 / #ece9ea **4,44** ✓ | #4c9aff / #282727 **5,22** ✓ |
| Relleno en pausa frente a la pista | `progress-fill-paused` / `progress-track` | 3 | #7c7c82 / #dcdce0 **3,03** ✓ | #8a8a8f / #3a3a3c **3,30** ✓ |
| Cuota casi llena frente a la pista | `warning-fg` / `progress-track` | 3 | #a15c00 / #dcdce0 **3,80** ✓ | #f0a53a / #3a3a3c **5,48** ✓ |
| Iconos de la barra lateral (acento) | `accent-icon` / escritorio + `surface-sidebar-vibrant` | 3 | #0a64e0 / #ece9ea **4,44** ✓ | #4c9aff / #282727 **5,22** ✓ |
| Icono de error en el pie de la barra lateral | `danger-fg` / escritorio + `surface-sidebar-vibrant` | 3 | #c8201e / #ece9ea **4,72** ✓ | #ff6b61 / #282727 **5,33** ✓ |
| Icono de la opción elegida del segmentado | `accent-text` / `control-bg` | 3 | #0a64e0 / #ffffff **5,37** ✓ | #4c9aff / #48484a **3,20** ✓ |
| Iconos de tipo de archivo | `text-secondary` / `surface-app` | 3 | #636368 / #ffffff **5,97** ✓ | #a1a1a6 / #1e1e1e **6,48** ✓ |
| Carpeta (icono en acento) sobre la cebra | `accent-icon` / `row-alt-bg` | 3 | #0a64e0 / #f5f5f7 **4,93** ✓ | #4c9aff / #262627 **5,31** ✓ |
| Pista de progreso frente a Actividad (no se exige: ver README) | `progress-track` / `surface-inspector` | — | #dcdce0 / #f7f7f8 **1,28** | #3a3a3c / #232324 **1,38** |

Fuera de la tabla, por depender de la imagen: el texto blanco sobre las miniaturas
(duración, «Subiendo…») lleva velo degradado y sombra de texto; el anillo de la foto
seleccionada es de 3 px de acento con una marca ✓ sobre blanco.

## Lo que queda abierto

Para decidir con las capturas delante:

1. **Acento exacto.** `#0A64E0` (azul O2 sobrio) o seguir el color de acento del sistema en
   macOS (por verificar cómo: la palabra clave CSS `AccentColor` de WebKit o una llamada
   nativa); fuera de macOS, el azul O2. Si se sigue el del sistema, hay que volver a medir
   con cada acento posible (el amarillo y el verde de macOS no dan 4,5:1 con texto blanco).
2. **Iconos: Lucide o Phosphor.** Aquí, Lucide (ISC, 49 iconos usados). Phosphor (MIT)
   tiene variantes rellenas y de peso, útiles para marcar lo activo; Lucide solo de línea.
   Los dos valen en Windows y Linux; SF Symbols no.
3. **Título de la vista**: 20 px en la barra (más jerarquía que hoy) o el estilo nativo de
   Finder, 15 px con un subtítulo («64 elementos»).
4. **Cebra** en la lista sí o no. Ayuda a seguir la fila hasta el tamaño y la fecha, pero
   es más ruido.
5. **Acciones de la selección** en la barra de estado de abajo (como aquí: cerca de las
   filas, sitio fijo) o en la barra de herramientas (más Mac, pero no caben con el panel
   acoplado a 1100 px).
6. **Lugar actual de la barra lateral**: gris y en seminegrita, como Finder. El relleno gris
   no llega a 3:1; si se pide 3:1 estricto, la opción nativa es el relleno azul cuando la
   barra lateral tiene el foco (macOS ya lo hace así).
7. **Segmentado Lista/Galería**: la opción elegida se marca con fondo claro y el icono en
   azul (el icono da 5,4:1 en claro y 3,2:1 en oscuro; el fondo solo 1,3:1).
8. **Panel superpuesto por debajo de 1100 px**: aquí tapa también la parte derecha de la
   barra de herramientas (como una hoja lateral); la alternativa es que empiece debajo de
   la barra.
9. **Carpetas en azul** (como Finder) y tipos de archivo en gris, sin color por tipo. ¿Color
   por tipo (PDF, audio, hoja)? Sin rojo ni ámbar, que ya significan error y espera.
10. **Cámara**: agrupar por mes (aquí) o por día; el raíl solo con años (falta decidir dónde
    va «Sin fecha»); tamaño por defecto 112 px (7 columnas a 1100 px).
11. **Textos del pie**: «3 necesitan algo» frente a «3 necesitan tu atención» (no cabe a
    208 px) o un número con icono.
12. **Cursor**: flecha en todo, como las apps nativas (aquí), o la mano en los botones
    (hoy sí).
13. **Compatibilidad**: las *container queries* necesitan el WebKit de Safari 16; en macOS 11
    hay que tener Safari actualizado. Si no se puede garantizar, una regla con `@media`
    sobre el ancho de la ventana (menos precisa con el panel abierto o cerrado).
14. **Por verificar con la CLI**: si O2 da una portada de cara por persona; si avisa antes
    de que caduque la sesión; el número de partes de un archivo incompleto (el título de
    «Incompleto» dice «Faltan 2 de 4 partes»).

Fuera de este prototipo (siguen en la crítica): Papelera y Enlaces como vistas, Ajustes como
ventana (⌘,), menús contextuales, diálogos de conflicto, Momentos y Lugares.

## Cómo regenerar

```sh
# Imágenes inventadas (paisajes, retratos, portadas) → img/
node design/prototipo/herramientas/miniaturas.mjs
# Iconos de Lucide incrustados en cada página (ruta al directorio icons/ de lucide-icons/lucide)
node design/prototipo/herramientas/iconos.mjs /ruta/a/lucide/icons
# Contraste de los tokens (sale con 1 si algún par no llega)
node design/prototipo/herramientas/contraste.mjs [--md]
# Capturas con el Playwright del arnés y el Chrome del sistema → capturas/
node design/prototipo/herramientas/capturas.mjs [--only archivos,camara] [--scale 2]
```

`capturas.mjs` falla si una página da errores, no carga un recurso o usa un icono que no
está en su sprite. Licencias de terceros en [`LICENSES.md`](LICENSES.md).
