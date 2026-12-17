# CSS de la app

Fase 1 del rediseño (`design/diagnostico/sistema.md` §4): el CSS partido en archivos, en
capas (`@layer`) y con todos los valores en tokens, sin cambio visual. Fase 3A: los tokens
tienen los valores de `design/prototipo/tokens.css` («Finder de hoy», claro y oscuro), la
lista es la del prototipo (a sangre, filas de 28 px con cebra, selección en bloque de
acento, prioridad de columnas por el ancho de la lista) y los controles salen de una escala
de alturas, sin halos. Fase 3B: sin barra superior (la de herramientas es la de título en
macOS), barra de estado con la selección, iconos en todo, la barra lateral como cajón en
estrecho y la escala de letra en `rem` (`design/fase3/README.md`). Los nombres de clase son
los de antes (cambiarlos es la fase 1b).

`index.html` carga `src/styles/index.css`, que fija el orden de las capas e importa el
resto. El CSS de Leaflet también se importa ahí, no desde `main.ts`.

## Capas

```
@layer reset, vendor, tokens, base, components, patterns, utilities;
```

Lo que está en una capa posterior gana a lo de las anteriores **sea cual sea su
especificidad**; dentro de una capa mandan, como siempre, la especificidad y el orden.

| Capa | Archivos | Qué va |
| --- | --- | --- |
| `reset` | `reset.css` | Lo que se quita o se iguala de los estilos del navegador. |
| `vendor` | `leaflet/dist/leaflet.css` | CSS de terceros, por debajo de todo lo nuestro. |
| `tokens` | `tokens/primitives.css`, `tokens/semantic.css`, `tokens/components.css` | Solo propiedades personalizadas en `:root`. |
| `base` | `base.css` | Elementos sin clase: `body`, botones, el foco global. |
| `components` | `components/*.css` | Piezas reutilizables: iconos (`icon.css`, con `src/icons.ts`), botones, campos, menú, diálogo, tabla, avisos, visor, la marca… |
| `patterns` | `patterns/*.css` | Zonas concretas de la app hechas con esas piezas: la ventana (`app-shell.css`), la barra lateral (con su franja de arriba, su pie y el cajón), la barra de herramientas con la ruta y la barra de algunas vistas (`toolbar.css`), la barra de estado (`statusbar.css`), la lista de una carpeta (también la de Papelera y Enlaces), el panel Actividad, Ajustes, inicio de sesión, Fotos, Lugares (con el mapa), Personas (`people.css`), Inicio (`home.css`), Mover; y el bloque de movimiento reducido, el último. |
| `utilities` | `utilities.css` | `.hidden`, `.spacer`, `.muted`, `.sr-only`: ganan a todo sin `!important`. |

Reglas:

- **Nada sin capa.** Una regla fuera de `@layer` gana a todas las de dentro. Por eso no se
  importa CSS desde TS (ni el de Leaflet): todo entra por `index.css`.
- **Sin `!important`.** Los cuatro que había ya no hacen falta: `.hidden` está en la última
  capa, las columnas de la lista (`.col-check`, `.col-size`) en `patterns`, por encima de las
  celdas de la tabla, y el marcador del mapa por encima de Leaflet.
- **El orden de `index.css` cuenta.** Dentro de una capa, un archivo importado después gana
  los empates de especificidad. Algunas reglas están donde están por eso (lo dice un
  comentario): los controles del pase de fotos van con `.icon-btn` porque su `:hover` les
  gana; los colores del texto secundario de una fila seleccionada van en
  `patterns/file-list.css`, por encima de los de las columnas; el botón del cajón
  (`.sidebar-toggle`) y el sitio de los semáforos en estrecho van en `toolbar.css`, después
  de `sidebar.css`.
- **La plataforma**, en `<html data-platform="mac|windows|linux">` (main.ts,
  `applyPlatformChrome`): solo macOS deja sitio a los semáforos (en el cajón y en el visor).
  El cajón lo decide main.ts (`drawerQuery`, por debajo de 760 px, o la barra lateral oculta
  desde el menú): pone `sidebar-drawer` en `<html>` y el CSS va por esa clase.
- **Los anchos** (las columnas de la lista, los pasos de la barra de herramientas y de la de
  estado) no son *container queries*: con el zoom de WKWebView (⌘+) WebKit medía el
  contenedor como al 100 % y no se aplicaban. main.ts mide `#table-wrap` y `#content` en px
  de CSS (`observeWidthSteps`) y pone `data-below="880 720 …"` con los pasos que no alcanza;
  el CSS va por `:where(.table-wrap[data-below~="720"]) …`, que no cambia la especificidad.
  Un umbral nuevo va en las dos partes: la lista de pasos de main.ts y la regla.

## Tokens

Prefijo `--ui-` en todos (neutro: no depende del nombre de la app). Tres niveles, como en
sistema.md §4.2 y en `design/prototipo/tokens.css`:

1. **Primitivos** (`tokens/primitives.css`): valores sin significado ni tema. Grises
   neutros (`--ui-neutral-0…1000`: el oscuro es gris, ≈ #1e1e1e, no azul marino), el azul
   O2 (`--ui-blue-*`), rojo, ámbar y verde, transparencias (`--ui-black-a9`,
   `--ui-white-a12`…), familias, la escala de tipo, pesos, interlineados, espacio, radios,
   duraciones, curvas y capas (`z-index`). **Los componentes no los leen.**
2. **Semánticos** (`tokens/semantic.css`): roles (`--ui-surface-app`,
   `--ui-text-secondary`, `--ui-border-control`, `--ui-accent-solid`, `--ui-selected-bg`,
   `--ui-danger-bg`, `--ui-focus-color`, `--ui-elevation-menu`…). Es lo único que cambia
   entre claro y oscuro: el oscuro va con `@media (prefers-color-scheme: dark)` salvo con
   `<html data-theme="light">`, y se fuerza con `data-theme="dark"` (Ajustes › Apariencia,
   desde la 1.2). Los dos bloques oscuros tienen que ser iguales, y
   `tests/web/theme.test.ts` lo comprueba: un token nuevo del oscuro va en los dos. Todos los tintes son
   literales por tema, sin `color-mix()` ni `light-dark()` (el WebKit de macOS 11 no los
   tiene), y cada par de texto y fondo está medido en los dos temas: la tabla de contraste
   de `design/prototipo/README.md`.
3. **De componente** (`tokens/components.css`): medidas y colores de una sola pieza
   (`--ui-row-height`, `--ui-control-height-md`, `--ui-dialog-width-md`,
   `--ui-map-marker-bg`…), que apuntan a primitivos o semánticos.

Las escalas (las del prototipo):

| Escala | Pasos |
| --- | --- |
| Tipo (`--ui-font-size-*`, en `rem` desde 3B) | `xs` 11 (solo etiquetas y contadores) · `sm` 12 · `md` 13 (el cuerpo) · `lg` 15 (títulos de panel y diálogo) · `xl` 20 (título de la vista) |
| Pesos | `regular` 400 · `medium` 500 · `semibold` 600 · `bold` 700 |
| Interlineado | `tight` 1,2 · `snug` 1,3 · `normal` 1,4 · `relaxed` 1,5 |
| Espacio (`--ui-space-*`, el número es el múltiplo de 4 px) | `0-5` 2 · `1` 4 · `1-5` 6 · `2` 8 · `3` 12 · `4` 16 · `5` 20 · `6` 24 · `8` 32 · `16` 64 |
| Radios | `xs` 3 (miniaturas) · `sm` 5 (filas, lugares, menús) · `md` 6 (controles) · `lg` 8 (menús, avisos, listas) · `xl` 12 (diálogos, tarjetas) · `full` |
| Duraciones | `fast` 120 · `normal` 200 · `ambient` 1200 ms |
| Capas | `sticky` 10 · `sticky-over` 11 · `dropzone` 20 · `panel` 100 (Actividad encima) · `drawer-scrim` 150 · `drawer` 160 (el cajón) · `menu` 400 · `viewer` 500 · `slideshow` 550 · `modal` 600 · `toast` 700 |
| Ventana | barra de herramientas 52 · barra de una vista 44 · barra de estado 36 · barra lateral 208 · cajón 240 · semáforos 86 (dividido por el zoom) · Actividad 320 |
| Controles | alturas `sm` 24 (fila, panel, aviso) · `md` 28 (barra, campos, diálogos) · `lg` 32 (▶ del reproductor); radio `md` |
| Lista | fila 28 · sangrado 10 · caja del icono o miniatura 20 (miniatura 20×15) |

Algunos roles que conviene conocer:

- **Selección**: `--ui-selected-bg`/`-fg` (acento con blanco, también el texto
  secundario) con la lista enfocada; `--ui-selected-inactive-bg`/`-fg-secondary` (gris) con
  el foco en la barra lateral, el buscador o Actividad. Dentro de una fila seleccionada
  `--ui-focus-color` pasa a ser el blanco (el anillo de su casilla y sus acciones).
- **Lugar actual** de la barra lateral: `--ui-nav-selected-bg` (gris translúcido, como
  Finder).
- **Estados**: azul = en curso o seleccionado (acento); ámbar = esperando
  (`--ui-warning-*`); rojo = error e irreversible (`--ui-danger-*`); gris = terminado o en
  pausa (`--ui-muted-solid`). El verde solo queda en el punto de «Conectado».
- **Pistas de progreso y segmentado ≥ 3:1** (antes, una excepción a propósito de 1,3:1;
  `a11y.mjs` › `contraste-no-texto*`): la pista lleva un contorno de 1 px en
  `--ui-progress-track-border` frente al panel y el relleno se mide frente a su interior
  (`--ui-progress-track`); la opción elegida del segmentado va en el acento con el texto en
  blanco (`--ui-segmented-selected-bg`/`-fg`), no en blanco en relieve como decía la
  decisión 7 del prototipo.

### Lo que se fusionó o se borró en la fase 3A

Los candidatos que la fase 1 dejó apuntados, uno por uno:

- **Azules**: un solo acento (`--ui-accent-solid` #0A64E0 en claro; en oscuro #1A6FE8 para
  rellenos y `--ui-accent-text` #4C9AFF para texto e iconos). El `--ui-blue-700` del
  reproductor, el icono de los avisos y el marcador ya no existe: el reproductor y los
  avisos usan el acento; el marcador, `--ui-blue-600` fijo en los dos temas.
- **Texto sobre el acento**: `--ui-accent-on-solid`, blanco en los dos temas (4,7:1 en
  oscuro). Fuera `--ui-counter-fg`, `--ui-counter-bg`, `--ui-dropzone-pill-fg`,
  `--ui-dropzone-pill-bg`, `--ui-dropzone-border`, `--ui-player-*` y `--ui-toast-icon-*`.
- **Selección y hover**: de siete tokens a `--ui-hover-bg` (translúcido, vale sobre la
  cebra), `--ui-pressed-bg` y los de selección de arriba. Fuera `--ui-row-hover-bg`,
  `--ui-row-selected-bg(-hover)`, `--ui-hover-bg-raised`, `--ui-list-hover-bg(-opaque)`.
- **Tintes**: `--ui-accent-subtle-border(-strong)`, `--ui-accent-glow(-strong)`,
  `--ui-danger-bg-subtle`, `--ui-warning-bg-strong`, `--ui-warning-bg-translucent`,
  `--ui-warning-fg-strong` y `--ui-success-fg/-bg/-border/-halo` se juntan en el `-bg` y el
  `-fg` de cada estado.
- **Foco**: un anillo, `--ui-focus-color` de 2 px (`--ui-focus-width`) a 2 px
  (`--ui-focus-offset`), o por dentro (`calc(-1 * width)`) donde un contenedor lo
  recortaría. Fuera `--ui-focus-color-strong`, `--ui-focus-width-thick`,
  `--ui-focus-offset-wide`, `--ui-halo-width`, `--ui-focus-halo(-strong)`,
  `--ui-focus-border(-strong)`.
- **Blancos sobre medios**: `--ui-text-on-media` y `--ui-text-on-media-secondary`; fuera
  `-tertiary`, `-caption` y `--ui-icon-on-media`.
- **Campos**: `--ui-field-bg` y `--ui-border-control` para todos (buscador, campos,
  selects, fechas); fuera `--ui-search-bg`. Casillas y selects, iguales en toda la app
  (`base.css`).
- **Superficies y sombras**: la tabla ya no es una tarjeta (fuera `--ui-elevation-raised`);
  los avisos usan `--ui-elevation-menu` (fuera `-toast`); fuera `--ui-elevation-player`,
  `--ui-shadow-track`, `--ui-shadow-primary`, `--ui-shadow-dropzone`,
  `--ui-control-bg-selected`, `--ui-progress-track-strong` y `--ui-dropzone-bg`.
- **Escalas**: cada uso fuera de escala pasó a un paso (9, 10 y 10,5 px → `xs`; 14 → `md`;
  16–18 → `lg`, o un tamaño de icono si es un glifo; 30 y 42 → tamaños de icono; 550 y 650
  → `medium` y `semibold`; 1, 1,45 y 1,55 → `tight`, `normal` y `relaxed`; radios 7–16 y
  `circle` → la escala; 100/150, 250 y 800 ms → `fast`, `normal` y `ambient`; espacios de
  1, 3, 5, 7, 9, 10, 14, 18, 22, 28, 60 y 72 px → el paso más cercano). Los tokens con el
  valor en el nombre ya no existen.
- **Capas**: con hueco entre ellas; el visor y el pase, por encima del menú y por debajo de
  los diálogos y los avisos; Actividad encima del contenido, por debajo de todo eso.
- **Anchos de diálogo**: fuera `--ui-dialog-width-lg` (no se veía: `.wide` le ganaba).

Nuevos: `--ui-row-alt-bg`, `--ui-selected-inactive-*`, `--ui-nav-selected-*`,
`--ui-accent-solid-hover`, `--ui-pressed-bg`, `--ui-control-bg-active`,
`--ui-muted-solid`/`-on-solid`, `--ui-media-outline`, `--ui-control-height-*`,
`--ui-control-radius`, `--ui-control-padding-x-*`, `--ui-checkbox-size`, `--ui-row-*`,
`--ui-content-padding-x` y `--ui-font-size-xl`.

### Lo que cambió en la fase 3B

- Fuera `--ui-topbar-height` (y `patterns/topbar.css`), `--ui-sidebar-width-compact` (la
  barra lateral en iconos por debajo de 760 px: ahora es un cajón con nombres) y los estilos
  del chip de sesión (`.badge`).
- Nuevos: `--ui-toolbar-height`, `--ui-viewbar-height`, `--ui-statusbar-height`,
  `--ui-drawer-width`, `--ui-traffic-lights-width` (main.ts lo divide por el zoom: los
  semáforos son del sistema), `--ui-elevation-drawer`, `--ui-scrim` (claro y oscuro) y las
  capas `--ui-layer-drawer-scrim` y `--ui-layer-drawer`. `--ui-activity-header-height` apunta
  a `--ui-toolbar-height`: la cabecera de Actividad va en la fila de la barra.
- La escala de letra en `rem` (los mismos píxeles con el tamaño de letra de serie).
- Iconos: `span[data-icon]` (los huecos de index.html que llena `hydrateIcons`), la columna
  de iconos de los menús (`.menu-icon`), el icono de los avisos (`.toast-icon`, en lugar
  del círculo con «i», «✓» o «!»), el de las filas (`.row-icon`, gris; `.is-folder`, en el
  acento) y el del estado vacío (`.empty-icon .icon`).
- La fila del cursor del teclado: un anillo por dentro que pintan sus celdas (`box-shadow`
  inset; sobre el acento, blanco y a 1 px del borde), y `outline` en colores forzados.

### Lo que cambió en la fase 4

`design/fase4/README.md`: la cuadrícula de fotos, Personas con caras, Música por
etiquetas y el reproductor a lo ancho de la ventana.

- Nuevos: `patterns/photo-grid.css` (la cuadrícula de `src/photo-grid.ts`: filas
  colocadas con `transform`, la cabecera del mes fija, el raíl de años, las celdas de
  foto, cara y portada, la cabecera de un álbum y el deslizador de la barra de estado) y
  `components/slider.css` (el deslizador, como el de Finder).
- `photo-grid.ts` mide la celda y pone `--grid-cell`, `--grid-cell-height`,
  `--grid-cols`, `--grid-gap`, `--grid-caption` y `--grid-header` en la cuadrícula:
  son de ella, no tokens.
- Tokens nuevos: `--ui-photo-placeholder` (claro y oscuro), `--ui-cover-tint-0…5`,
  `--ui-cover-fg` y `--ui-cover-shade` (las portadas hechas con el nombre de un álbum;
  iguales en los dos temas, el blanco encima ≥ 5,9:1) con sus primitivos
  `--ui-cover-teal…ochre`, y de componente `--ui-grid-rail-width`, `--ui-face-size`,
  `--ui-album-header-cover`, `--ui-player-height` y `--ui-player-art`.
- `components/player.css`: el reproductor sale de `.content` y va a lo ancho de la
  ventana, debajo de `.layout` (también bajo la barra lateral), en tres zonas; por debajo
  de 760 px de ventana, sin la portada.
- `patterns/file-list.css`: las columnas de Música (`.col-track`, `.col-artist`,
  `.col-album`, `.col-duration`; el álbum se va por debajo de 720 px de lista y el
  artista de 520) y la de Documentos (`.col-path` con `data-kind="documents"` en la
  tabla, «Ubicación»); `.file-table.in-grid` la quita cuando la vista es una cuadrícula.

## Dónde va lo nuevo

- **Una pieza reutilizable** (o una variante de una que ya existe): en su archivo de
  `components/`; si es nueva, un archivo nuevo y su `@import … layer(components)` en
  `index.css`.
- **Una zona o pantalla**: en `patterns/`, en el archivo de esa zona o en uno nuevo.
- **Un valor**: siempre un token. Un color nuevo es un primitivo y un semántico con su
  valor en claro **y** en oscuro; nada de `color-mix()` ni de colores, tamaños, radios,
  sombras, `z-index` o duraciones literales en `components/` y `patterns/`.
- Lo que sigue literal a propósito: medidas propias de una pieza (anchos de columna, los
  40 px de los botones del pase, los 44×64 de las flechas del visor, `86vh` del diálogo…),
  grosores de borde, opacidades, `transform` de las animaciones, desenfoques y los
  umbrales de `data-below` (los cálculos van en un comentario junto a cada uno).

## Comprobar un cambio

Con el arnés (`scripts/ui-harness/README.md`):

```sh
node scripts/ui-harness/capture.mjs --out scripts/ui-harness/out/capturas --no-axe
node scripts/ui-harness/compare.mjs design/diagnostico/capturas scripts/ui-harness/out/capturas
node scripts/ui-harness/a11y.mjs --no-build --out scripts/ui-harness/out/a11y --baseline design/diagnostico/a11y.json
```

Las capturas no ven los estados `:hover` ni `:focus`: si se mueve una regla de capa o de
archivo, hay que mirar también qué otras reglas tocan el mismo elemento con más
especificidad.
