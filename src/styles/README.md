# CSS de la app

Fase 1 del rediseño (`design/diagnostico/sistema.md` §4): el CSS de siempre, partido en
archivos, en capas (`@layer`) y con todos los valores en tokens. **No cambia nada de lo que
se ve**: las 83 capturas del arnés salen iguales píxel a píxel. Los nombres de clase son
los de antes (cambiarlos es la fase 1b); la fase 3 dará a los tokens los valores de
`design/prototipo/tokens.css`.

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
| `patterns` | `patterns/*.css` | Zonas concretas de la app hechas con esas piezas: barra superior, barra lateral (con su pie), lista de una carpeta (también la de Papelera y Enlaces), el panel Actividad, Ajustes, inicio de sesión, Fotos, Lugares, Mover; y el bloque de movimiento reducido, el último. |
| `utilities` | `utilities.css` | `.hidden`, `.spacer`, `.muted`, `.sr-only`: ganan a todo sin `!important`. |

Reglas:

- **Nada sin capa.** Una regla fuera de `@layer` gana a todas las de dentro. Por eso no se
  importa CSS desde TS (ni el de Leaflet): todo entra por `index.css`.
- **Sin `!important`.** Los cuatro que había ya no hacen falta: `.hidden` está en la última
  capa, las columnas de la lista (`.col-check`, `.col-size`) en `patterns`, por encima de las
  celdas de la tabla, y el marcador del mapa por encima de Leaflet.
- **El orden de `index.css` cuenta.** Dentro de una capa, un archivo importado después gana
  los empates de especificidad. Algunas reglas están donde están por eso (lo dice un
  comentario): `.photos-card` va con los diálogos porque lleva también `.wide`, que hoy le
  gana el ancho; los controles del pase de fotos van con `.icon-btn` porque su `:hover` les
  gana; `h1.brand` le quita a `.brand` el margen derecho.

## Tokens

Prefijo `--ui-` en todos (neutro: no depende del nombre de la app). Tres niveles, como en
sistema.md §4.2 y en `design/prototipo/tokens.css`:

1. **Primitivos** (`tokens/primitives.css`): valores sin significado ni tema. Paletas
   (`--ui-neutral-*`, `--ui-navy-*` del tema oscuro, `--ui-blue-*`, `--ui-red-*`…),
   transparencias (`--ui-black-a35`, `--ui-white-a12`…), familias, tamaños, pesos,
   interlineados, espaciado de letra, espacio, radios, duraciones, curvas y capas
   (`z-index`). **Los componentes no los leen.**
2. **Semánticos** (`tokens/semantic.css`): roles (`--ui-surface-raised`,
   `--ui-text-secondary`, `--ui-border-control`, `--ui-accent-solid`,
   `--ui-danger-bg`, `--ui-focus-color`, `--ui-elevation-menu`…). Es lo único que cambia
   entre claro y oscuro: el bloque oscuro va en `@media (prefers-color-scheme: dark)`, como
   antes. Los tintes (hover, selección, fondos y bordes de estado, anillos de foco,
   sombras de color) se mezclaban con `color-mix()` en cada regla; ahora cada uno es un
   token con nombre (`--ui-row-selected-bg`, `--ui-danger-border`, `--ui-focus-halo`…) y la
   mezcla está solo en este archivo, sobre los demás tokens, así que sigue sola al tema.
   Se probó a escribir el valor ya calculado: cambia una unidad de color en los bordes
   suavizados (el navegador mezcla en coma flotante y el minificador redondea el alfa a
   8 bits) y en WebKit podría redondear distinto. La fase 3 los cambiará por los valores
   literales por tema del prototipo. Ningún componente usa `color-mix()`.
3. **De componente** (`tokens/components.css`): medidas y colores de una sola pieza
   (`--ui-topbar-height`, `--ui-dialog-width-md`, `--ui-map-marker-bg`…), que apuntan a
   primitivos o semánticos.

Nombres de las escalas:

- Donde el valor de hoy coincide con la escala del prototipo, el nombre es el del
  prototipo: `--ui-font-size-xs/sm/md/lg` = 11/12/13/15 px, `--ui-space-3` = 12 px (el
  número es el múltiplo de 4 px; `--ui-space-2-5` = 10 px), `--ui-radius-sm/md/lg/xl/full`
  = 5/6/8/12/999 px, `--ui-duration-instant/normal/ambient` = 50/200/1200 ms.
- Los valores que hoy existen y no están en esa escala llevan el valor en el nombre:
  `--ui-font-size-14`, `--ui-font-weight-650`, `--ui-line-height-1-45`, `--ui-radius-9`,
  `--ui-duration-150`, y en espacio los pasos fuera del prototipo (`--ui-space-2-25` = 9 px).
  Son los que la fase 3 tiene que llevar a un paso de la escala, uso por uso; cuando no
  quede ninguno, el token se borra.
- Hay semánticos con el mismo valor hoy y nombres distintos (`--ui-border-subtle` y
  `--ui-border-default`; `--ui-surface-toolbar`, `-sidebar` y `-raised`;
  `--ui-elevation-raised` y `-toast`): separan usos que el prototipo pinta distinto, para
  que la fase 3 cambie valores sin tocar los componentes.

## Candidatos a fusionar en la fase 3

Valores que hoy son distintos (y se ven distintos, aunque sea poco) y que la escala del
prototipo junta. No se han fusionado para no mover píxeles:

- **Azules**: el acento (`--ui-blue-600` / `-400` en oscuro, también el de la marca) y el
  `--ui-blue-700` fijo del reproductor (`--ui-player-*`), el icono de los avisos
  (`--ui-toast-icon-info`) y el marcador del mapa (`--ui-map-marker-bg`).
- **Texto sobre el acento**: `--ui-accent-on-solid` (oscuro en tema oscuro) frente al blanco
  fijo de `--ui-counter-fg`, `--ui-dropzone-pill-fg` y `--ui-selected-fg` (3,16:1 en
  oscuro).
- **Selección y hover**: `--ui-row-hover-bg`, `--ui-row-selected-bg(-hover)`,
  `--ui-selected-bg` (menú), `--ui-hover-bg`, `--ui-hover-bg-raised`, `--ui-list-hover-bg`,
  `--ui-list-hover-bg-opaque`.
- **Tintes casi iguales**: `--ui-accent-subtle-border` (28 %) y `-strong` (30 %);
  `--ui-danger-bg` (10 %) y `-subtle` (8 %); `--ui-warning-bg-strong` (15 %, opaco) y
  `--ui-warning-bg-translucent` (14 %, con alfa), que pintan lo mismo (`.pill.warning` y
  `.photos-badge.elsewhere`).
- **Foco**: `--ui-focus-color` (acento al 60 %) y `--ui-focus-color-strong`; grosores 2 y 3 px
  y separaciones 1 y 2 px; los anillos de `box-shadow` de los campos (`--ui-focus-halo`,
  `-strong`, `--ui-focus-border`, `-strong`) frente al contorno del prototipo.
- **Blancos sobre medios**: `--ui-text-on-media-secondary` (78 %), `-tertiary` (70 %),
  `-caption` (#ddd) y `--ui-icon-on-media` (85 %).
- **Campos**: `--ui-search-bg` y `--ui-field-bg`; el borde del buscador es
  `--ui-border-default` y el de los demás campos `--ui-border-control`.
- **Iconos de los avisos** (`--ui-toast-icon-*`, fijos) frente a los `*-solid` de cada estado.
- **Escalas**: tamaños 9, 10 y 10,5 → `xs`; 14 → `md` o `lg`; 16, 17 y 18 → `lg` o un
  `xl`; 30 y 42 son glifos (pasarán a tamaños de icono). Pesos 550 y 650. Interlineados
  1, 1,45 y 1,55. Radios 7, 9, 10, 11, 14 y 16, y `circle` frente a `full`. Duraciones
  100/150, 250 y 800. Espacios de 1, 3, 5, 7, 9, 10, 14, 18, 22, 28, 60 y 72 px.
- **Capas**: Actividad, cuando se superpone al contenido (por debajo de 1100 px), está en
  30 (`--ui-layer-panel`): por debajo del visor (55), del pase (60), del menú, los
  diálogos y los avisos. El visor sigue por debajo del menú (sistema.md F-16).
- **Anchos de diálogo**: `--ui-dialog-width-lg` (720) no se ve hoy: `.photos-card` lleva
  también `.wide`, que le gana (620).

## Dónde va lo nuevo

- **Una pieza reutilizable** (o una variante de una que ya existe): en su archivo de
  `components/`; si es nueva, un archivo nuevo y su `@import … layer(components)` en
  `index.css`.
- **Una zona o pantalla**: en `patterns/`, en el archivo de esa zona o en uno nuevo.
- **Un valor**: siempre un token. Un color nuevo es un primitivo y un semántico con su
  valor en claro **y** en oscuro; nada de `color-mix()` ni de colores, tamaños, radios,
  sombras, `z-index` o duraciones literales en `components/` y `patterns/`.
- Lo que sigue literal a propósito: medidas propias de una pieza (34 px del botón de
  icono, anchos de columna, `86vh` del diálogo…), grosores de borde, desplazamientos
  negativos que colocan algo (el contador del botón de Actividad, la línea de recarga), opacidades,
  `transform` de las animaciones y desenfoques. Pasarán a tokens de componente cuando la
  fase 3 rehaga cada pieza.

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
