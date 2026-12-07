# Sistema de diseño de O2 Cloud: auditoría y base para el rediseño

Auditoría del front tal como está en la rama `cli-v2-ux` (app 0.5.6), hecha el 2026-12-07 con el
enfoque de auditoría de la skill `design:design-system` (tokens → componentes → mantenimiento →
propuesta). No elige dirección visual: describe lo que hay y propone una estructura en la que
encaje cualquier dirección.

**Material analizado**

| Fuente | Tamaño | Qué se ha medido |
| --- | --- | --- |
| `src/styles.css` | 2.315 líneas · 350 selectores · 1.269 declaraciones · 199 clases | Todos los valores, extraídos con un script (no a ojo) |
| `index.html` | 659 líneas · 83 `<button>` · 13 diálogos | Clases usadas, marcado de diálogos, glifos |
| `src/main.ts` | 7.246 líneas · 89 `createElement` · 63 `className =` · 133 `classList.*` · 7 `style.*` | DOM creado en TS, iconos, estilos en línea |
| `design/diagnostico/capturas/*.png` + `axe.json` | 81 capturas, 62 nodos con fallo de contraste | Cómo se ve cada componente; contraste real |
| Arnés (`scripts/ui-harness/`) | Chrome headless con IPC simulado | Alturas y colores **computados** de los controles en claro y oscuro (sección 1.3) y una prueba de capas con el mapa (sección 1.6) |

Las referencias son `archivo:línea`. Los recuentos de CSS salen del archivo sin comentarios.

---

## 0. Resumen de la auditoría

**Componentes revisados:** 26 · **Hallazgos registrados:** 71 (F-01…F-22, C-01…C-34, M-01…M-15) · **Puntuación: 50/100**

| Criterio | Peso | Nota | Por qué |
| --- | --- | --- | --- |
| Tokens de color | 20 | 13 | Hay una base semántica con modo oscuro (14 colores), pero 45 colores literales fuera de ella, 26 mezclas `color-mix()` ad hoc y fallos de contraste en los colores de estado |
| Escalas (tipo, espacio, radio, sombra, capas, movimiento) | 20 | 2 | No existen: 13 tamaños de letra, 21 espaciados, 12 radios, 16 sombras y 9 `z-index`, todos literales |
| Componentes coherentes | 20 | 10 | Familias reconocibles (botones, menús, modales), pero con 8 variantes de botón de icono, 5 estilos de campo y 6 tipos de fila de lista |
| Estados | 15 | 8 | Hover y deshabilitado casi siempre; faltan pulsado, seleccionado en listas con casilla y ocupado; hay 9 tratamientos de foco distintos |
| Modo oscuro | 10 | 7 | Lo cubren los tokens, pero los 24 colores literales no cambian con el tema (unos 9 a propósito, en el visor y el pase) y 3 combinaciones bajan de 4,5:1 solo en oscuro |
| Mantenimiento | 10 | 7 | Casi sin CSS muerto y solo 4 `!important`, pero un único archivo, 14 sobrescrituras por contexto y un bloque responsive inalcanzable |
| Accesibilidad visual | 5 | 3 | Foco visible global, `prefers-reduced-motion`; contraste insuficiente en 5 pares de tokens |

**Cifras clave**

| Fundamento | Distintos | Usos | Tokenizado |
| --- | --- | --- | --- |
| Colores | 32 literales en `:root` (16 por tema) + 24 distintos fuera + 25 recetas `color-mix()` | 231 `var()` de color · 45 literales · 26 `color-mix()` | ~84 % de las referencias de color |
| Tamaños de letra | 13 (9 a 42 px) + 13,33 px del `select` sin estilo | 78 | 0 % |
| Pesos | 7 (400, 500, 550, 600, 650, 700, 800) | 27 | 0 % |
| Interlineados | 5 + `normal` | 7 | 0 % |
| Espaciado (padding/margin/gap) | 21 valores px | 210 | 0 % (solo el 42 % cae en múltiplos de 4) |
| Radios | 12 | 50 | 2 % (`--radius`, 1 uso) |
| Sombras | 16 (4 valores de token + 12 recetas literales) | 18 | 22 % |
| `z-index` | 8 valores en 9 capas | 9 | 0 % |
| Duraciones | 9 | 13 | 0 % |
| Alturas de control medidas | 13 (de 26 a 40 px) | — | — |
| Tratamientos de foco | 9 | — | — |
| Sistemas de iconos | 4 (emoji, glifos Unicode, glifos en CSS, 3 SVG) | más de 100 apariciones | — |

**Las inconsistencias más graves**

1. **El mapa de Lugares se pinta encima de los modales, el menú contextual y el panel de transferencias** (M-11). Los paneles de Leaflet (`z-index` 400–1000) no están aislados y superan a `.modal` (100), `.menu` (80) y `.popover` (60). Comprobado en el arnés: con Lugares en el mapa y Ajustes abierto, los marcadores y los botones de zoom quedan sobre el diálogo.
2. **Cuatro azules para lo mismo** (F-03): `--accent` `#0057ff`, el degradado de la marca `#0067ff→#00a3ff` y `#1d4ed8` fijo en el botón de reproducir, la barra de progreso del reproductor, el icono de los avisos y los marcadores del mapa. En `28-reproductor.png` el botón ▶ del reproductor y «▶ Reproducir» son de azules distintos.
3. **Los colores de estado se usan como texto sobre su propio tinte y no llegan a 4,5:1** (F-06): verde de «Conectado» 2,96:1, ámbar de «incompleto» 2,72:1, rojo de los botones de peligro 4,13:1, gris secundario sobre fila seleccionada 3,90:1 (axe: 62 nodos en 20 pantallas). En oscuro, texto blanco sobre el acento en el menú 3,16:1 y sobre el rojo 2,77:1.
4. **`color-mix()` en 26 sitios y el mínimo declarado es macOS 10.15** (M-12). `color-mix()` llegó a WebKit con Safari 16.2; el último Safari de Catalina es 15.6.1. Ahí se descartarían, entre otros, el fondo de fila seleccionada, los botones de peligro y el chip de sesión. Falta verificarlo en una máquina real.
5. **Ocho variantes de botón de icono (seis tamaños) y cinco estilos de campo** (C-04, C-07): alturas de control medidas de 26, 26,9, 27,4, 29,4, 30, 30,8, 31,4, 32, 32,8, 34, 34,8, 38,3 y 40 px; el `select` de Ajustes queda sin estilo (13,33 px, texto negro, gris del sistema en oscuro) porque el reset solo cubre `button, input`.
6. **Cuatro sistemas de iconos mezclados** (C-33): emoji en color (que ignoran `color` y cambian entre macOS, Windows y Linux), glifos Unicode monocromos, glifos generados en CSS y solo 3 iconos SVG. En la barra lateral, «O2 Cloud» (☁ sin selector de variación) toma el color activo y el resto no.
7. **La fila de la tabla cambia de alto y de sangría según tenga miniatura** (C-18): 41 px y icono de 22 px frente a 43 px y miniatura de 28 px; el nombre se desplaza 6 px (se ve en `04-carpeta.png`).
8. **Cada diálogo resuelve a su manera el cierre, el orden de botones y dónde va `role="dialog"`** (C-12): 3 de 11 tienen ✕, el de login pone el botón primario a la izquierda y el resto a la derecha, y `role="dialog"` está en el contenedor en 6 y en la tarjeta en 5.
9. **El bloque responsive de 760 px es inalcanzable** (M-06): la ventana tiene `minWidth: 900` (`src-tauri/tauri.conf.json:19`) y la app no permite zoom.
10. **Escalas inexistentes**: cada componente elige sus valores (p. ej. 10 radios entre 5 y 16 px, 13 niveles de tinte del acento).

**Estructura propuesta (detalle en la sección 4)**

- Tres niveles de tokens: **primitivos** (paletas y escalas, sin tema) → **semánticos** (superficie, texto, borde, acento, selección, estado × {fg, bg, border, solid, on-solid}, foco, elevación, capa, movimiento; con valores claro/oscuro) → **de componente** solo donde haga falta un ajuste (altura de botón, alto de fila, anchos de diálogo). Los tintes se precalculan en los tokens: ningún componente usa `color-mix()` ni colores literales.
- 26 componentes base: Button, IconButton, SegmentedControl, TextField/SearchField, Select, Checkbox, Slider, Field, Badge/StatusChip/Counter, Menu, Popover, Dialog, Toast, InlineMessage, DataTable, ListRow + ListBox, NavItem, Breadcrumbs + PageTitle, MediaCard, Progress/Spinner/Meter, EmptyState, Icon/FileTypeIcon, Thumbnail, PlayerBar, MediaViewer/Slideshow, MapMarker, DropOverlay, Kbd.
- CSS en archivos por capa (`@layer reset, vendor, tokens, base, components, patterns, utilities`), Leaflet en la capa `vendor`, estados por atributos ARIA/`data-*`, `hidden` nativo en lugar de `.hidden`, y en TS un `el()` + fábricas de componentes que solo ponen clases y variables CSS.
- Migración en 4 fases; la base (fases 0–3) son unos **6–8,5 días** de trabajo antes de aplicar la dirección visual.

**Acciones prioritarias**

1. Aislar el mapa (`isolation: isolate` en `.map-wrap`) y definir una escala de capas: es un fallo visible hoy.
2. Crear los tokens semánticos con los valores actuales, tintes precalculados y pares texto/fondo que pasen AA; sustituir los 45 literales y las 26 mezclas.
3. Decidir el mínimo de macOS (o añadir un paso de PostCSS), porque condiciona `color-mix()` y `@layer`.
4. Unificar botones, botones de icono y campos con una escala de alturas de control.
5. Un solo sistema de iconos SVG (incluidos los tipos de archivo) servido desde TS.

### Coherencia de nombres

| Problema | Dónde | Recomendación |
| --- | --- | --- |
| `.login-status.error` es el mensaje de error de 6 diálogos que no son de login | `index.html:238, 251, 265, 282, 305, 314`; `styles.css:1265` | Componente `InlineMessage` / `.field__error` |
| `.cli-details` muestra datos de la app, el CLI, la biblioteca y la sesión | `index.html:399, 418, 443, 469`; `styles.css:1323` | `.info-block` (o `.code-block` si sigue en monoespaciada) |
| La papelera reutiliza `.shares-list`, `.share-item`, `.share-path` de Enlaces compartidos | `index.html:304`; `main.ts:5951-5962`; `styles.css:2307` | `ListBox` + `ListRow` genéricos |
| `.library-conflict-list` también sirve al diálogo de conflicto de subida | `index.html:613` | `.conflict-list` o `ListBox` |
| `.place`/`.places` son los elementos de la barra lateral, y `.place-marker` el marcador del mapa de **Lugares** | `styles.css:388-434, 1932-1952` | `NavItem` para la barra lateral; `MapMarker` para el mapa |
| Cuatro «badges» distintos: chip de sesión (`.badge`), contador (`.count-badge`), etiqueta (`.pill`) y otra etiqueta igual (`.photos-badge`) | `styles.css:153, 260, 790, 1543` | `StatusChip`, `Counter`, `Badge` (uno solo para etiquetas) |
| Botones con nombres de cada sitio: `primary-btn`, `icon-btn`, `link-btn`, `row-action`, `player-play`, `viewer-nav`, `queue-more` | `styles.css` passim | Familia `Button` / `IconButton` con modificadores |
| Vocabulario de estado mezclado: `.active`, `.selected`, `.current`, `.shown`, `.loaded`, `.off`, `.leaving`, `.trashing`, `.asc/.desc`, `.done/.error/.indeterminate`, `.elsewhere`; y en 2 sitios atributos ARIA | `styles.css` passim; `main.ts:836-870, 1129-1130, 2025` | Estados por ARIA (`aria-current`, `aria-selected`, `aria-pressed`, `aria-expanded`, `aria-sort`, `aria-busy`) o `data-state` |
| Texto secundario con 7 nombres: `.muted`, `.subtitle`, `.help`, `.name-meta`, `.queue-detail`, `.photos-meta`, `.trash-meta` (11, 12 o 13 px) | `styles.css:103, 533, 783, 1052, 1317, 1529, 2311` | Roles tipográficos `caption` / `body-sm` + color `text-secondary` |
| Clases que salen de datos del backend: `queue-item ${item.phase}` | `main.ts:2832` | Mapa explícito de fases a `data-phase` |

### Cobertura de tokens

| Categoría | Tokens definidos | Usos por token | Valores literales |
| --- | --- | --- | --- |
| Color | 14 (+14 en oscuro) | 231 referencias `var()` a colores (incluidas las de 26 `color-mix()`) | 45 apariciones de 24 colores fuera de `:root` |
| Tipografía | 0 | 0 | 78 tamaños (13 distintos), 27 pesos (7), 7 interlineados (5), 9 espaciados de letra (7), 2 familias + una tercera en `font:` |
| Espaciado | 0 | 0 | 210 valores px en padding/margin/gap (21 distintos) |
| Radios | 1 (`--radius`) | 1 | 50 declaraciones (12 valores) |
| Sombras | 2 (+2 en oscuro) | 4 | 14 apariciones literales (12 recetas) |
| Capas | 0 | 0 | 9 |
| Movimiento | 0 | 0 | 9 duraciones, 3 curvas |
| Medidas de layout | 1 (`--topbar`) | 1 | `210px` de barra lateral, `440/620/720px` de diálogos, etc. |

### Completitud de componentes

| Componente | Estados | Variantes | Docs | Nota |
| --- | --- | --- | --- | --- |
| Botón de texto | Parcial (sin pulsado en secundario/peligro, sin ocupado) | Parcial (tamaño pequeño por contexto ×2) | No | 5/10 |
| Botón de icono | Parcial | No (8 variantes) | No | 3/10 |
| Campo de texto / select | Parcial (foco distinto en cada uno) | No (5 estilos + 1 sin estilo) | No | 3/10 |
| Casilla | Parcial | No (4 tamaños) | No | 4/10 |
| Control segmentado | Sí | Sí | No | 8/10 |
| Badge / pill | No aplica | Parcial (duplicado) | No | 5/10 |
| Menú | Sí (hover, foco, deshabilitado, peligro) | Sí | No | 7/10 |
| Popover | Parcial | Una instancia | No | 5/10 |
| Diálogo | Parcial | Parcial (3 anchos, cierre y orden variables) | No | 4/10 |
| Toast | Sí | Parcial (sin aviso) | No | 6/10 |
| Tabla de archivos | Parcial (sin `aria-sort`, alto variable) | Sí | No | 6/10 |
| Filas de lista | Parcial (sin seleccionado) | No (6 patrones) | No | 3/10 |
| Barra lateral | Sí | Sí | No | 7/10 |
| Migas | Parcial (sin `aria-current`) | Parcial (reutilizadas como título en un diálogo) | No | 5/10 |
| Tarjeta | Parcial (sin hover) | Una (solo Momentos) | No | 4/10 |
| Reproductor | Parcial (sin hover en ▶) | Una | No | 4/10 |
| Progreso | Sí | No (4 alturas, 2 velocidades) | No | 5/10 |
| Estado vacío | Parcial | No (5 patrones) | No | 3/10 |
| Iconos | No | No (4 sistemas) | No | 2/10 |

---

## 1. Inventario de fundamentos

### 1.1 Color

**Tokens que existen** (`styles.css:1-44`). `color-scheme: light dark` en `:root`.

| Token | Claro | Oscuro | Usos `var()` | Notas |
| --- | --- | --- | --- | --- |
| `--bg` | `#f4f7fb` | `#0b1220` | 2 | Fondo de la ventana |
| `--panel` | `#ffffff` | `#111a2e` | 24 | Superficie elevada; también base de 10 `color-mix()` |
| `--panel-2` | `#f8fafc` | `#0f1728` | 19 | Superficie hundida: cabecera de tabla, inputs, listas |
| `--text` | `#0f172a` | `#e5edf8` | 22 | |
| `--muted` | `#64748b` | `#94a3b8` | 36 | 4,43:1 sobre `--bg` claro (axe lo marca 20 veces) |
| `--border` | `#e2e8f0` | `#1f2b44` | 45 | El token más usado; 1,23:1 sobre `--panel` |
| `--border-strong` | `#cbd5e1` | `#33415c` | 6 | Bordes de input y separador de migas |
| `--accent` | `#0057ff` | `#5b8cff` | 41 | |
| `--on-accent` | `#fff` | `#0b1020` | **1** | Solo `.primary-btn`; otros 4 sitios ponen `#fff` sobre el acento (F-05) |
| `--accent-soft` | `#e8efff` | `#16264a` | 6 | |
| `--danger` | `#dc2626` | `#f87171` | 14 | |
| `--success` | `#16a34a` | `#4ade80` | 7 | |
| `--warning` | `#d97706` | `#fbbf24` | 7 | |
| `--download` | `#8b5cf6` | `#a78bfa` | 1 | Barra de las descargas (`.queue-item.download`, `styles.css:1076`) |

**Colores literales fuera de `:root`: 45 apariciones, 24 valores** (23 si se cuenta que `rgba(255,255,255,.12)` y `rgb(255 255 255/.12)` son el mismo).

| Valor | Usos | Dónde (`styles.css`) |
| --- | --- | --- |
| `#fff` | 16 | `.count-badge` 271, `.drop-overlay-inner` 916, `.menu-item:hover` 1163, `.menu-item.danger:hover` 1173, `.toast::before` 1678, `.card-text` 1900, `.place-marker` 1940-1941, `.slideshow-title` 1970, `.slideshow-controls .icon-btn` 2012/2023, `.player-play` 2056, `.viewer-head` 2121, `.viewer-close:hover` 2148, `.viewer-nav` 2191/2210 |
| `#1d4ed8` | 4 | `.toast::before` 1677, `.place-marker` 1939, `.player-play` 2055, `.player-progress input` 2090 |
| `rgb(0 0 0 / .18)` | 2 | `.segmented [aria-pressed]` 1856, `.player` 2042 |
| `#000` | 2 | `.place-marker:focus-visible` 1950, `.slideshow` 1958 |
| `rgba(255,255,255,.12)` / `rgb(255 255 255 / .12)` | 3 | `.viewer-close:hover` 2146, `.viewer-nav` 2190, `.slideshow-controls .icon-btn` 2013 |
| `#0067ff`, `#00a3ff`, `white`, `rgba(0,103,255,.35)` | 4 | `.brand-mark` 139-144 |
| `rgba(2,6,23,.45)` | 1 | Fondo del modal 1203 |
| `rgba(0,0,0,.28)` | 1 | Sombra de `.modal-card` 1215 |
| `#15803d`, `#b91c1c` | 2 | Icono de toast de éxito 1685 y de error 1691 |
| `#1e293b` | 1 | `.card` sin portada 1883 |
| `rgb(0 0 0 / .78)`, `rgb(0 0 0 / .35)` | 2 | Degradado de `.card-text` 1903; sombra del marcador 1942 |
| `#ddd` | 1 | `.slide-caption` 2001 |
| `rgba(10,12,16,.94)` | 1 | Fondo del visor 2105 |
| `rgba(255,255,255,.7/.78/.85)`, `rgba(255,255,255,.22)` | 4 | Textos y hover del visor 2136, 2142, 2172, 2197 |
| `rgba(0,0,0,.5)` | 1 | Sombra de la imagen del visor 2166 |

**Mezclas `color-mix()`: 26 apariciones, 25 recetas distintas, ninguna con nombre.**

| Base | Porcentajes usados | Para qué |
| --- | --- | --- |
| `--accent` (13) | 4, 10, 10, 13, 14, 16, 17, 28, 28, 30, 40, 55, 60 | Hover de fila 4 %, seleccionada 13 %, seleccionada+hover 17 % (722-730); anillos de foco 14 % y 16 % (509, 1262); contorno de foco 60 % (91); borde de búsqueda con foco 55 % (508); sombra del primario 28 % (316); borde de la barra de selección 28 % (547); borde del botón de transferencias abierto 30 % (256); fondo de arrastre 10 % sobre `--bg` (907); hover de «Mover a…» 10 % sobre transparente (2259); sombra del arrastre 40 % (918) |
| `--danger` (5) | 8, 10, 16, 35, 35 | Chip «Sin sesión» (186-187), botón de peligro y su hover (339-345) |
| `--warning` (5) | 9, 14, 15, 40, 80 | Caja de avisos (565-568), `.pill.warning` (802), `.photos-badge.elsewhere` (1554) |
| `--success` (3) | 10, 18, 35 | Chip «Conectado» (175-181) |

Hallazgos de color:

- **F-01** Los tintes de estado se mezclan unas veces con `--panel`, otras con `--border` y otras con `transparent`: `.pill.warning` usa `warning 15 % / --panel` (802) y `.photos-badge.elsewhere` `warning 14 % / transparent` (1554) para lo mismo.
- **F-02** Dos sintaxis de color: `rgba(r, g, b, a)` (13 veces) y `rgb(r g b / a)` (7 veces).
- **F-03** Cuatro azules: `--accent`, el degradado de la marca, `#1d4ed8` (4 sitios) y el `#5b8cff` del acento oscuro. El comentario de `styles.css:1938` justifica `#1d4ed8` en el marcador («white on it is 6.7:1»); en el reproductor y el toast no hay justificación.
- **F-04** `--on-accent` existe precisamente para el contraste en oscuro (comentario en `styles.css:34`), pero `.count-badge`, `.menu-item:hover` y `.drop-overlay-inner` siguen con `#fff`.
- **F-05** En oscuro, el texto del botón primario es oscuro (`--on-accent`) y el del contador, el menú y la zona de arrastre es blanco: dos convenciones sobre el mismo acento (se ve en `04-carpeta-dark.png`).
- **F-06** Contraste (axe en claro, 62 nodos en 20 pantallas; cálculo propio en oscuro):

| Par | Claro | Oscuro | Dónde |
| --- | --- | --- | --- |
| `--success` sobre su tinte 10 % | **2,96** | 8,14 | Chip «Conectado» (`#session-text`, 16 pantallas) |
| `--warning` sobre su tinte 15 % | **2,72** | 7,59 | `.pill.warning`, `.photos-badge.elsewhere` |
| `--danger` sobre su tinte 10 % | **4,13** | 5,49 | `.danger-btn` (6 botones) |
| `--muted` sobre `--bg` | **4,43** | 7,30 | `#folder-subtitle`, migas no actuales |
| `--muted` sobre fila seleccionada (13 %) | **3,90** | 5,61 | Tamaño y fechas de filas seleccionadas |
| `#fff` sobre `--accent` | 5,52 | **3,16** | Hover del menú, contador, arrastre |
| `#fff` sobre `--danger` | 4,83 | **2,77** | Hover de «Mover a la papelera» en el menú |
| `--border` sobre `--panel` | 1,23 | 1,23 | Borde de controles (WCAG 1.4.11 pide 3:1 si el borde es lo único que delimita el control) |
| `--border-strong` sobre `--panel-2` | 1,42 | 1,75 | Borde de los inputs |

  La causa común: un solo token por color de estado sirve a la vez de texto, de relleno y de base del tinte. La propuesta separa `fg`, `bg`, `border`, `solid` y `on-solid` (sección 4.2).

### 1.2 Tipografía

**Familias** (`styles.css:59-61, 1331, 1679, 1945`)

| Pila | Dónde | Resultado por plataforma |
| --- | --- | --- |
| `-apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", Roboto, Helvetica, Arial, sans-serif` | `body` | macOS: SF Pro; Windows: Segoe UI (estática: 400/600/700); Linux: Roboto si está instalada, si no Helvetica/Arial o la que resuelva fontconfig |
| `ui-monospace, SFMono-Regular, Menlo, Consolas, monospace` | `.cli-details`, `.update-result` | |
| `system-ui, sans-serif` (dentro de `font:`) | `.toast::before`, `.place-marker span` | Tercera declaración de familia, igual en la práctica pero escrita aparte |

**Tamaños: 13 valores px en 78 declaraciones**

| Tamaño | Usos | Para qué (ejemplos) |
| --- | --- | --- |
| 9 px | 1 | Flecha de orden ▲▼ (653) |
| 10 px | 4 | Contador (272), etiqueta de sección lateral (382), `.pill` (796), `.photos-badge` (1549) |
| 10,5 px | 1 | `.cli-details` (1332) |
| 11 px | 12 + 2 en `font:` | Cabecera de tabla (626), metadatos, detalle de cola, ayuda, iconos de toast y marcador |
| 12 px | 30 | El más usado: textos secundarios, toasts, botones pequeños, Fotos |
| 13 px | 12 | Celdas, botones, menú, barra lateral, inputs de Ajustes |
| 14 px | 4 + `body` | Cuerpo por defecto, migas, título del visor, título de tarjeta |
| 15 px | 2 | Separador de migas (492), ▶ del reproductor (2057) |
| 16 px | 4 | Nombre de marca (149), `.icon-btn.small` (241), icono de fila (758), título del pase (1971) |
| 17 px | 2 | `.icon-btn` (235), **título de la página** `.crumb.current` (484) |
| 18 px | 2 | Título de diálogo (1224), controles del pase (2016) |
| 30 px | 1 | ‹ › del visor (2192) |
| 42 px | 1 | Icono de estado vacío (873) |

- **F-07** El cuerpo de texto existe a 14 px (`body`, `.text-input`) y a 13 px (celdas, menú, barra lateral, botones): dos «cuerpos».
- **F-08** Los `h2` se ven a 10, 14, 16 y 18 px según el sitio (etiqueta lateral, visor, pase, diálogo); el nivel semántico no corresponde a un rol visual.
- **F-09** El título de la página es la última miga (`.crumb.current`, 17 px/700), y la misma clase se reutiliza dentro del diálogo «Mover a…» (`main.ts:5677`), donde parece un segundo título (`41-modal-mover-casa.png`).

**Pesos: 7 valores** — 400 (1), 500 (1), **550** (2: `.badge`, `.crumb`), 600 (12), **650** (2: `.brand-name`, cabecera de tabla), 700 (7), 800 (1). Más el `bold` implícito de los `h2` de diálogo. **F-10** 550 y 650 solo existen en fuentes variables (SF Pro); con Segoe UI estática se redondean a 600 y 700, así que la jerarquía cambia en Windows.

**Interlineados: 5** — 1 (contador, ‹ › del visor), 1,3 (segmentado), 1,4 (etiqueta lateral), 1,45 (`body`, toast), 1,55 (`.cli-details`); el `select` sin estilo usa `normal`.

**Espaciado de letra: 7** — −0,5 px (marca), −0,2 px (×3: marca, título, diálogo), −0,02 em (marcador), 0,02 em (`.pill`), 0,05 em (cabecera de tabla), 0,09 em (etiqueta lateral), `inherit`.

**Cifras tabulares** (`font-variant-numeric: tabular-nums`) en 9 reglas, bien aplicadas a tamaños, fechas y tiempos.

### 1.3 Espaciado y tamaños

**Padding, margin y gap: 210 valores px, 21 distintos.** Solo 89 (42 %) son múltiplos de 4.

```
1×4  2×7  3×3  4×18  5×7  6×24  7×9  8×34  9×5  10×42  11×1
12×18  14×10  16×11  18×7  20×1  22×2  24×4  28×1  60×1  72×1
```

Los más usados son 10 px (42), 8 px (34) y 6 px (24). Hay 56 combinaciones de `padding` distintas; 47 aparecen una sola vez.

- **F-11** El relleno de las filas de lista cambia sin motivo: `9px 4px` (cola), `8px 10px` (Fotos, conflictos), `8px 12px` (Mover, Enlaces, Papelera), `7px 12px` (tabla), `6px 10px` (menú), `6px 8px` (barra lateral).
- **F-12** El relleno de las superficies también: diálogo 22 px, popover 11×14 px, toast 10×14 px, barra lateral 16×10 px, contenido 12×18 px, reproductor 10×16 px.

**Alturas de control medidas en el arnés** (Chrome, 1280×800; iguales en claro y oscuro)

| Control | Alto | Ancho | Letra | Radio |
| --- | --- | --- | --- | --- |
| `.row-action` (acciones de fila) | 26 | 28 | — | 7 |
| `.segmented button` | 26,9 | — | 13/500 | 7 |
| `.badge` (chip de sesión) | 27,4 | — | 12/550 | 999 |
| `.selection-bar .secondary-btn` / `.danger-btn` | 29,4 | — | 12/600 | 9 |
| `.icon-btn.small` | 30 | 30 | 16 | 9 |
| `.place` (barra lateral) | 30,8 | 189 | 13 | 8 |
| `.photos-date input` | 31,4 | 125 | 12 | 7 |
| `.photos-select` | 32 | 117 | 12 | 7 |
| `.search`, `.photos-search`, `.field input` | 32,8 | 240 / 210 / 120 | 14 / 14 / 13 | 9 / 9 / 7 |
| `.icon-btn` | 34 | 34 | 17 | 9 |
| `.primary-btn`, `.secondary-btn`, `.danger-btn` | 34,8 | — | 13/600 | 9 |
| `.text-input` | 38,3 | — | 14 | 8 |
| `.player-play` | 40 | 40 | 15 | 50 % |
| `select#slideshow-music` (sin clase) | **19** | 216 | **13,33** | 0 |
| Fila de tabla con icono / con miniatura | 41 / 43 | — | 13 | — |
| Cabecera de tabla | 34 | — | 11/650 | — |

**F-13** Trece alturas distintas entre 26 y 40 px para controles que conviven en la misma barra (en la barra de acciones: botón 34,8, segmentado 33 con su pista, búsqueda 32,8, botón de icono 30).

**Tamaños de icono**: 16 px (SVG de fila), 18 px (`.place-icon`, `.photos-icon`), 22 px (`.row-icon`), 28 px (miniaturas), 42 px (estado vacío); los glifos de los botones de icono van de 12 a 30 px de `font-size`.

### 1.4 Radios

**12 valores en 50 declaraciones**

| Valor | Usos | Dónde |
| --- | --- | --- |
| 5 px | 2 | Miniaturas (772, 1510) |
| 6 px | 3 | Miga (470), `.menu-item` (1152), imagen del visor (2165) |
| 7 px | 5 | `.row-action`, `.field input`, `.photos-select`, `.photos-date input`, botón segmentado |
| 8 px | 4 | Marca, `.place`, `.text-input`, `.cli-details` |
| 9 px | 4 | `.icon-btn`, botones de texto, `.search`, lista de conflictos |
| 10 px | 8 | Avisos, `.menu`, permiso de Fotos, lista de Fotos, toast, pista segmentada, `.viewer-nav`, listas de Mover/Enlaces |
| 11 px | 1 | `.selection-bar` |
| 12 px | 1 + `--radius` | `#map` (literal) y `.table-wrap` (token) |
| 14 px | 3 | `.popover`, `.card`, `.player` |
| 16 px | 2 | Zona de arrastre, `.modal-card` |
| 999 px | 10 | Chips, pills, barras de progreso, contador |
| 50 % | 4 | Punto de estado, spinner, icono de toast, `.player-play` |

**F-14** `--radius` (12 px) existe pero se usa una vez; `#map` repite 12 px a mano. Los contenedores con borde de lista usan 9, 10, 10 y 12 px.

### 1.5 Sombras y elevación

| Sombra | Dónde | Nivel que representa |
| --- | --- | --- |
| `--shadow` (`0 10px 30px` 8 % / oscuro `0 16px 40px` 35 %) | `.table-wrap`, `.toast` | Una superficie en reposo y una flotante comparten sombra |
| `--shadow-pop` (`0 18px 50px` 18 % / oscuro 55 %) | `.popover`, `.menu` | Flotante |
| `0 24px 70px rgba(0,0,0,.28)` | `.modal-card` (1215) | Modal (no cambia en oscuro) |
| `0 0 0 1px var(--border), 0 6px 20px rgb(0 0 0/.18)` | `.player` (2042) | Elevación propia |
| `0 4px 14px` acento 28 % | `.primary-btn` (316) | Resplandor del botón |
| `0 4px 14px rgba(0,103,255,.35)` | `.brand-mark` (144) | |
| `0 10px 30px` acento 40 % | `.drop-overlay-inner` (918) | |
| `0 1px 3px rgb(0 0 0/.18), 0 0 0 1px var(--border)` | Opción pulsada del segmentado (1856) | |
| `0 2px 6px rgb(0 0 0/.35)` | Marcador del mapa (1942) | |
| `0 10px 40px rgba(0,0,0,.5)` | Imagen del visor (2166) | |
| `inset 0 0 0 1px var(--border)` (×3) | `.quota-bar`, `.progress`, `.segmented` | Borde interior |
| `0 0 0 3px …` (×3) | Anillo de foco de `.search` (14 %) y `.text-input` (16 %); halo del punto «Conectado» (18 %) | Anillos |

**F-15** No hay escala de elevación: 4 niveles implícitos (reposo, flotante, modal, reproductor) con 4 recetas distintas y el modal fuera de los tokens.

### 1.6 Capas (`z-index`)

| Valor | Elemento | Línea |
| --- | --- | --- |
| 2 | Cabecera fija de la tabla | 620 |
| 3 | `.refresh-line` | 595 |
| 20 | `.drop-overlay` | 902 |
| 55 | `.viewer` | 2104 |
| 60 | `.popover` (transferencias) | 925 |
| 60 | `.slideshow` | 1957 |
| 80 | `.menu` | 1135 |
| 100 | `.modal` | 1199 |
| 200 | `.toast-container` | 1643 |
| 400–1000 | Paneles y controles de Leaflet (`node_modules/leaflet/dist/leaflet.css:100-141`) | — |

- **F-16** El panel de transferencias y el pase de fotos empatan en 60, y el visor (55) queda por debajo del panel de transferencias y del menú.
- **F-17** (detalle en M-11) Leaflet no está aislado: comprobado con `elementFromPoint` en el arnés, el botón de zoom queda encima del menú contextual, del panel de transferencias y de Ajustes; y en una captura con Lugares abierto y Ajustes encima, los marcadores numerados se pintan sobre el diálogo.

### 1.7 Puntos de corte y preferencias del sistema

| Consulta | Línea | Qué hace | Observación |
| --- | --- | --- | --- |
| `prefers-color-scheme: dark` | 24 | Redefine 16 tokens | Único mecanismo de tema; no se puede forzar desde la app |
| `prefers-reduced-motion: reduce` | 1737 y 2026 | Quita animaciones de progreso, spinner, popover, menú, toast y transición del pase | Partido en dos bloques; no cubre las transiciones de botones, progreso ni la salida del toast |
| `max-width: 900px` | 1755 | Oculta la cuota, búsqueda a 180 px | Con `minWidth: 900` solo se aplica con la ventana exactamente a 900 px |
| `max-width: 760px` | 1765 | Barra lateral de iconos (64 px), oculta fechas y metadatos de Fotos | **Inalcanzable** (M-06) |

**F-18** No hay `forced-colors`, `prefers-contrast` ni consultas de altura (la ventana mínima es 900×600). No hay ningún gancho de plataforma en CSS, aunque `main.ts:13-14` ya detecta macOS y Windows.

### 1.8 Movimiento

| Duración | Dónde |
| --- | --- |
| 0,05 s | `transform` de los botones de texto (310) |
| 0,1 s | Entrada del menú (1142) |
| 0,14 s | Entrada del popover (932) |
| 0,15 s | Fondo y borde de los botones de texto (308-309) |
| 0,2 s | Entrada y salida del toast (1663, 1723 — esta con `transition: all`) |
| 0,25 s | Ancho de las barras de progreso (293, 1093) |
| 0,8 s | Spinner (888) |
| 1,2 s | Línea de recarga (607); fundido del pase (1990) |
| 1,4 s | Progreso indeterminado (1108) |

Curvas: `ease` (10), `ease-in-out` (2), `linear` (1). Animaciones: `spin`, `progress-indeterminate` (a 1,2 y a 1,4 s), `pop-in` (a 0,1 y a 0,14 s), `toast-in`. **F-19** Nueve duraciones sin escala; las mismas animaciones a dos velocidades; ningún hover de fila, barra lateral o menú tiene transición y los botones de texto sí.

### 1.9 Bordes y foco

Bordes: `1px solid var(--border)` (13), `border-bottom` con `--border` (11), `--border-strong` en inputs (4), 2 px en el carril de la cola, `2px dashed` en el arrastre, 3 px en el spinner, `2px solid #fff` en el marcador.

**F-20** Nueve tratamientos de foco distintos:

| Tratamiento | Dónde |
| --- | --- |
| Contorno 2 px acento 60 %, separación 1 px | Global `:focus-visible` (90) |
| Contorno 2 px acento sólido, separación 1 px | `.segmented button` (1858) |
| Contorno 3 px acento, separación 2 px | `.card` (1909), `.player-play` (2060) |
| Contorno 3 px negro | `.place-marker` (1950) |
| Contorno 3 px blanco | Controles del pase (2023) |
| Contorno 2 px blanco | Visor (2210) |
| Anillo `box-shadow` 3 px al 14 % + borde 55 % | `.search:focus-within` (507) |
| Anillo 3 px al 16 % + borde acento (con `:focus`, no `:focus-visible`) | `.text-input` (1260) |
| Sin contorno: relleno del acento | `.menu-item:focus-visible` (1160) |

`.field input`, `.photos-select` y `.photos-date input` no tienen foco propio y caen en el global.

### 1.10 Cobertura del modo oscuro

| Se adapta (por tokens) | No se adapta |
| --- | --- |
| Superficies, texto, bordes, acento, estados, `--download`, `--shadow`, `--shadow-pop` (16 de 18 propiedades) | `--radius` y `--topbar` (no son de color: correcto) |
| Controles nativos (casillas, barras de desplazamiento, fechas) por `color-scheme` | **`select#slideshow-music`**: sin clase, el WebView lo pinta con el gris del sistema (`rgb(59,59,59)`) sobre `--panel` (`50-modal-ajustes-1-dark.png`) |
| | Blanco fijo sobre el acento claro: contador, hover del menú, zona de arrastre (3,16:1) |
| | `#1d4ed8` del reproductor y su barra: más oscuro que el acento oscuro `#5b8cff`, se ve como otro color |
| | Iconos de toast `#1d4ed8` / `#15803d` / `#b91c1c` |
| | Fondo y sombra del modal; sombras del segmentado y del reproductor |
| | Placeholder de tarjeta `#1e293b` (oscuro a propósito) |
| | Visor y pase: siempre oscuros, a propósito |
| | Mapa: teselas y controles de Leaflet (botones de zoom blancos) |
| | Emoji: no cambian con el tema |

**F-21** El tema oscuro se definió solo para los 14 colores con nombre: todo lo que se escribió con literales queda igual en los dos temas. **F-22** No hay forma de elegir tema en la app ni de forzarlo para pruebas, salvo emulando `prefers-color-scheme` (el arnés lo hace).

---

## 2. Inventario de componentes

Formato de cada ficha: dónde está definido, variantes que existen, inconsistencias (C-xx) y estados que faltan.

### 2.1 Botones de texto

**Definición** `styles.css:298-359` (`.primary-btn`, `.secondary-btn`, `.danger-btn`, `.link-btn`) y base `button` en 81-88. **Uso**: 16 primarios, 24 secundarios, 6 de peligro y 7 de enlace en `index.html`; en TS, `secondary-btn` en el toast (`main.ts:546`) y en Enlaces (`5868`), `danger-btn` en Enlaces (`5880`) y `link-btn` en la cola (`2782, 2798, 2809`).

| Variante | Alto | Letra | Hover | Pulsado | Deshabilitado |
| --- | --- | --- | --- | --- | --- |
| Primario | 34,8 | 13/600 | `filter: brightness(1.06)` | `translateY(1px)` | opacidad 0,5 (global) |
| Secundario | 34,8 | 13/600 | borde fuerte + `--panel` | — | 0,5 |
| Peligro | 34,8 | 13/600 | tinte 16 % | — | 0,5 |
| Enlace | (texto) | 12/600 | subrayado | — | 0,5 |
| «Pequeño» en la barra de selección | 29,4 | 12/600 | heredado | — | — |
| «Pequeño» en el toast | ~27 | 12/600 | heredado | — | — |

- **C-01** El tamaño pequeño no es una variante: se define dos veces por contexto (`.selection-bar .secondary-btn` 556-560 con `5px 10px`; `.toast-body .secondary-btn` 1708-1711 con `4px 10px`), con rellenos distintos. Igual con el enlace pequeño: `.queue-cancel/.queue-repair/.queue-retry` (1033-1037) y `.photos-summary-row .link-btn` (1462) a 11 px.
- **C-02** La transición incluye `transform` para las tres variantes, pero solo el primario tiene `:active`.
- **C-03** El estado ocupado se hace cambiando el texto y deshabilitando (19 `disabled = true` en `main.ts`; p. ej. «Creando…» 6116, «Renombrando…» 5582, «Comprobando…» 5217): no hay indicador visual ni `aria-busy`.
- Falta: pulsado (secundario, peligro, enlace), ocupado, foco propio, tamaño como modificador, botón «fantasma» (lo imitan `.crumb`, `.queue-more`, `.sort`).
- El chip de sesión (`#session-badge`, `index.html:19`) es un `<button>` con aspecto de `.badge` y **sin hover**.

### 2.2 Botones de icono

| Implementación | Tamaño | Definido en | Notas |
| --- | --- | --- | --- |
| `.icon-btn` | 34×34, glifo 17 px | 224-248 | Ajustes, transferencias, reproductor, cierres de diálogo |
| `.icon-btn.small` | 30×30, glifo 16 px | 238 | Atrás, recargar, deseleccionar |
| `.toast .toast-close` | 24×24, glifo 12 px | 1713 | |
| `.slideshow-controls .icon-btn` | mín. 40×40, glifo 18 px, blanco | 2011-2025 | Variante «sobre medios» por contexto |
| `.viewer .viewer-close` | 34×34, blanco 85 % | 2141-2149 | Otra variante «sobre medios», con especificidad (0,4,0) para ganar a la base |
| `.row-action` | 28×26, SVG 16 px | 825-850 | Botón de icono aparte, con hover de color acento y `.danger` |
| `.player-play` | 40×40 redondo, `#1d4ed8` | 2049-2062 | Sin hover |
| `.viewer-nav` | 44×64, glifo 30 px | 2182-2212 | |

- **C-04** Ocho variantes y seis tamaños para el mismo componente. El hover de `.icon-btn` (fondo `--panel-2` + borde) no coincide con el de `.row-action` (borde + fondo `--panel` + color acento).
- **C-05** El estado «activo» del botón de transferencias se expresa de dos maneras: `.transfers-btn.active` (color acento, 250) y `[aria-expanded="true"]` (fondo, 254). El de silenciar el pase usa `.off` con tachado (2018) además de `aria-pressed`.
- **C-06** `.count-badge` y la mini barra `.transfers-progress` (260-294) van posicionados con números mágicos (`top:-3px; right:-4px`, `right/left: 6px; bottom: 4px`).

### 2.3 Control segmentado

`styles.css:1829-1861`; `index.html:99-107` (Lugares: Lista/Mapa; Música: Canciones/Álbumes/Carpetas). Estado por `aria-pressed` (`main.ts:1686, 1695`): **el único componente con estado en ARIA y foco propio**. Pista 33 px con botones de 26,9 px. Bien resuelto; solo falta llevar sus valores a tokens.

### 2.4 Campos, selects, casillas y deslizador

| Estilo | Definido en | Relleno | Borde | Radio | Letra | Foco |
| --- | --- | --- | --- | --- | --- | --- |
| `.text-input` | 1250-1263 | 8×10 | `--border-strong` | 8 | 14 | anillo 16 % (`:focus`) |
| `.field input` | 1301-1309 | 6×8 | `--border-strong` | 7 | 13 | global |
| `.search` + `input` | 495-521 | 0×10 / 6×0 | `--border` | 9 | 13 (input) | anillo 14 % (`:focus-within`) |
| `.photos-date input` | 1430-1437 | 5×7 | `--border-strong` | 7 | 12 | global |
| `.photos-select` | 1413-1420 | 7×10 | `--border-strong` | 7 | 12 | global |
| `select#slideshow-music` | — | nativo | nativo | 0 | 13,33 | nativo |

- **C-07** Cinco estilos de campo y uno sin estilo, con tres bordes (`--border` en la búsqueda, `--border-strong` en el resto), tres radios y tres tamaños de letra.
- **C-08** Causa del `select` sin estilo: el reset hace `button, input { font: inherit }` (`styles.css:76-79`) y no incluye `select` ni `textarea`.
- **C-09** Casillas a cuatro tamaños: 15 px (tabla, 674), 16 px (Fotos, 1448 y 1494), 18 px (Ajustes, 1311) y el nativo (13 px) en Papelera y conflictos; `accent-color` solo en las tres primeras. `.field input` también da relleno y borde a las casillas de Ajustes (`.checkbox-field` solo corrige ancho y alto).
- **C-10** El deslizador del reproductor usa `accent-color: #1d4ed8` (2090), no el acento.
- Faltan: estado de error del campo (el error va en un `div.login-status.error` aparte), deshabilitado, campo con etiqueta asociada (axe: `#rename-name` sin etiqueta, `40-modal-renombrar`), y la estructura etiqueta + control + ayuda + error como componente (`.field` + `.help` se usan sueltos).

### 2.5 Badges, pills, chips y contadores

| Clase | Definido | Medidas | Variantes |
| --- | --- | --- | --- |
| `.badge` (chip de sesión) | 153-192 | 4×10, 12/550, 999 | `.online`, `.offline` (+ `.dot`) |
| `.count-badge` | 260-275 | 17 px, 10/700 | — |
| `.pill` | 790-804 | 2×7, 10/700, 0,02 em | `.warning` |
| `.photos-badge` | 1543-1556 | 2×7, 10/700 | `.elsewhere` |
| `.queue-paused` | 1039-1046 | 1×6, 11 px, `--panel` | — |

- **C-11** `.photos-badge` es una copia de `.pill` (mismo relleno, tamaño, peso y color) sin el espaciado de letra; su variante de aviso usa otro tinte (14 % sobre transparente frente a 15 % sobre `--panel`). «En pausa» es un tercer chip con otras medidas. Las variantes ámbar no pasan contraste (F-06).

### 2.6 Menús

`.menu`, `.menu-item`, `.menu-hint`, `.menu-separator` (`styles.css:1133-1192`), un solo `#menu` (`index.html:207`) que se rellena en `main.ts:2524-2559` para el menú contextual, el de «＋ Subir ▾» y el del fondo. Navegación con flechas (`main.ts:2573, 6810`).

- Variantes: normal, `.danger`, deshabilitado; pista de atajo.
- Hover y foco con relleno sólido del acento y texto blanco (estilo macOS): en oscuro 3,16:1, y en el de peligro 2,77:1 (F-06).
- No hay submenús, casillas ni iconos en los elementos (si el rediseño los quiere, hay que preverlos); `gap: 18px` entre texto y atajo es un valor suelto.
- Faltan: estado marcado (`menuitemcheckbox`) y grupo con título.

### 2.7 Popover

`.popover`, `.popover-head` (`styles.css:923-942`), una sola instancia: Transferencias (`index.html:195-205`), posición calculada en TS (`main.ts:3701-3702`).

- **C-13** La cabecera no tiene `gap`: «Transferencias» queda pegado a «Pausar», y «Reintentar fallidos (2)» y «Limpiar terminadas» se parten en dos líneas (`30-transferencias.png`). Solo hay `margin-left: 12px` entre enlaces consecutivos (1048).
- Falta: flecha o anclaje visual, cabecera y cuerpo reutilizables, foco inicial definido.

### 2.8 Diálogos (modales)

Base `.modal`, `.modal-card` (+ `.wide`, `.photos-card`), `.modal-head`, `.modal-actions` (+ `.left`) en `styles.css:1196-1248`.

| Diálogo | `role="dialog"` en | Ancho | ✕ | Botones, en orden |
| --- | --- | --- | --- | --- |
| Conecta con O2 Cloud | tarjeta (`index.html:211`) | 440 | no | **Primario** «Iniciar sesión» · secundario «Ahora no» |
| Nueva carpeta | contenedor (226) | 440 | no | Cancelar · **Crear** |
| Renombrar | contenedor (246) | 440 | no | Cancelar · **Renombrar** |
| Mover a… | contenedor (259) | 620 | no | Cancelar · **Mover aquí** |
| Enlace para compartir | contenedor (273) | 440 | no | Dejar de compartir (peligro) · **Hecho** |
| Papelera | contenedor (290) | 620 | sí | Acciones arriba (Restaurar, Borrar, Vaciar); sin pie |
| Enlaces compartidos | contenedor (309) | 620 | no | **Cerrar** (primario) |
| Ajustes | tarjeta (323) | 620 | sí | «Guardar» por sección, alineado a la izquierda (2) |
| Subir desde Fotos | tarjeta (496) | 720 × 86vh | sí | Cancelar · **Subir seleccionados** |
| Ya está en O2 | tarjeta (594) | 440 | no | Cancelar · Subir todos · **Saltar todos** |
| Otra versión en O2 | tarjeta (609) | 440 | no | Sobrescribir todos · **Ignorar todos** |

- **C-12** Tres criterios de cierre (✕ en la cabecera, botón primario «Cerrar»/«Hecho», o solo Esc), orden de botones invertido en el login, y `role="dialog"` en el contenedor en 6 diálogos y en la tarjeta en 5.
- **C-14** La sombra del diálogo es literal y no cambia en oscuro (1215); el radio (16) y el relleno (22) no se usan en ninguna otra superficie.
- **C-15** El título usa el `bold` del navegador (no hay `font-weight`), 18 px; el de Ajustes, Papelera y Fotos está en `.modal-head` con el ✕ y el resto no.
- Faltan: tamaños con nombre (hoy `440 / .wide 620 / .photos-card 720`), pie fijo cuando el cuerpo hace scroll (en Ajustes el «Guardar» se va con el scroll), y variante de confirmación destructiva (hoy se usan diálogos nativos, 2.9).

### 2.9 Diálogos nativos del sistema

`confirm()` y `message()` de `@tauri-apps/plugin-dialog`: **12 llamadas** (`main.ts:3086, 3345, 4121, 4129, 4243, 4248, 4476, 4481, 5448, 6045, 6057, 6386`), más 7 `open()`/`save()` de archivos. Quedan fuera del CSS, pero son parte del sistema: la confirmación de mover a la papelera o de vaciarla tiene un aspecto distinto del resto de diálogos. **C-16** El rediseño tiene que decidir qué confirmaciones siguen siendo nativas.

### 2.10 Avisos (toasts)

`styles.css:1639-1735`; construidos en `main.ts:519-563`. Variantes `info`, `success`, `error`; con acción (`.actionable` + `.toast-body` + botón + ✕).

- **C-17** El icono redondo (`::before`) usa colores fijos que no son los tokens de estado (`#1d4ed8`, `#15803d`, `#b91c1c` frente a `--accent`, `--success`, `--danger`). No hay variante de aviso, aunque existe `--warning`.
- Comparte `--shadow` con la tabla (superficie en reposo). Sale con `transition: all`.
- Bien: errores con `role="alert"`, contenedor `aria-live`, toasts con acción que no caducan.

### 2.11 Tabla de archivos

`styles.css:580-857`; filas en `main.ts:1125-1265`.

| Parte | Medidas | Estados |
| --- | --- | --- |
| `thead th` | 34 px, 11/650 mayúsculas 0,05 em, `--panel-2`, fija | — |
| `.sort` | Flecha ▲▼ en `::after`, 9 px | `.asc`, `.desc`, hover |
| `tbody td` | 7×12, 13 px | — |
| `.row` | 41 o 43 px | hover 4 %, `.selected` 13 %, seleccionada+hover 17 %, `.trashing` opacidad 0,4, `.virtual-row` (nombre en acento 600) |
| `.row-actions` | Aparecen con hover, selección o foco dentro | — |
| Columnas | `.col-check` 38, `.col-size` 104, `.col-date`/`.col-added` 150, `.col-actions` 76 | — |

- **C-18** El icono de fila mide 22 px y la miniatura 28 px (`.row-icon.has-thumb`, 762): las filas con miniatura miden 43 px y el nombre empieza 6 px más a la derecha (en `04-carpeta.png` se ve entre una carpeta y un vídeo).
- **C-19** `.col-check` y `.col-size` necesitan `!important` para ganar a `.file-table thead th` / `tbody td` (671, 688).
- **C-20** El orden se indica solo con clases y un glifo: no hay `aria-sort` en las cabeceras. La selección es una clase: no hay `aria-selected`.
- **C-21** La fila virtual («Cámara») se pinta como un enlace (acento + 600) y lleva un `.pill` «virtual»: un estilo de fila que no existe en el resto de listas.
- Faltan: fila con foco de teclado distinguible del seleccionado (el cursor de teclado `state.cursor` no tiene estilo), fila deshabilitada distinta de «en la papelera», densidad.

### 2.12 Otras filas de lista

Seis patrones para «una fila con algo a la izquierda, un título, metadatos y algo a la derecha»:

| Patrón | Definido | Relleno | Hover | Seleccionada | Contenedor |
| --- | --- | --- | --- | --- | --- |
| `.queue-item` | 957-1078 | 9×4 (archivo de carpeta 7×4×7×10 con carril de 2 px) | — | — | `.queue-list` (sin borde) |
| `.photos-row` | 1476-1541 | 8×10 | `--accent-soft` | **no** (solo la casilla) | `.photos-list` radio 10 |
| `.conflict-item` | 1586-1619 | 8×10 | — | **no** | `.library-conflict-list` radio 9 |
| `.move-item` | 2239-2265 | 8×12 | acento 10 % | — | `.move-list` radio 10 |
| `.share-item` (Enlaces y Papelera) | 2273-2287 | 8×12 | — | **no** (Papelera tiene casillas) | `.shares-list` radio 10 |
| `.menu-item` | 1145 | 6×10 | acento sólido | — | `.menu` |

- **C-22** Cuatro contenedores con borde casi iguales (radios 9, 10, 10 y el 12 de la tabla) y fondo `--panel-2` frente al `--panel` de la tabla.
- **C-23** Las listas con casillas (Fotos, conflictos, Papelera) no marcan la fila seleccionada; no hay ninguna regla `:checked` ni `:has(:checked)` en el CSS.
- **C-24** El estado vacío de `.move-list` y `.shares-list` es texto generado con `content: attr(data-empty)` (2231-2237), con un `var(--muted, inherit)` innecesario: el lector de pantalla no lo anuncia de forma fiable.
- **C-25** Mover y Papelera meten el emoji dentro del texto (`📁 ${folder.name}`, `main.ts:5710, 5963`): no se puede estilar, alinear ni ocultar al lector de pantalla.

### 2.13 Barra lateral

`.sidebar`, `.sidebar-label`, `.places`, `.place`, `.place-icon`, `.place-label` (`styles.css:369-434`); elementos en `main.ts:774-845`.

- Hover `--panel-2`; activo `--accent-soft` + acento + 600 + `aria-current="page"` (bien). Etiquetas de sección como `h2` de 10 px/700.
- **C-26** El color activo solo tiñe los iconos que son glifos de texto (☁ de «O2 Cloud»); los emoji en color no cambian (se ve en `03-raiz.png` frente a `04-carpeta.png`). El icono no lleva `aria-hidden`, así que el lector lee «cámara de fotos Cámara».
- El modo compacto (64 px, solo iconos) está en el bloque de 760 px, que nunca se aplica (M-06).

### 2.14 Migas de pan y título de página

`.pathbar`, `.crumb`, `.crumb.current`, `.crumb-sep` (`styles.css:455-493`); `main.ts:852-872` y, para «Mover a…», `5660-5684`.

- **C-27** La miga actual hace de título de página (17 px/700) y no hay un componente `PageTitle`; el separador › está a 15 px en `--border-strong` (1,4:1, decorativo). Sin `aria-current` en la miga actual. Las migas anteriores no pasan contraste sobre `--bg` (4,43:1, axe).

### 2.15 Tarjetas

`.cards`, `.card`, `.card-text` (`styles.css:1863-1911`); `main.ts:1727-1761`. Solo **Momentos** usa tarjetas (4:3, radio 14, rejilla `minmax(200px,1fr)` con hueco de 14). Personas y los álbumes de Música son filas de tabla (`21-personas.png`, `25-musica-albumes.png`).

- **C-28** Sin hover ni pulsado (solo foco); placeholder `#1e293b` y velo `rgb(0 0 0/.78)` fijos; texto blanco de 12 y 14 px. Si el rediseño quiere tarjetas para Personas o álbumes, el componente tiene que aceptar portada cuadrada o circular y no solo 4:3.

### 2.16 Mapa (Lugares)

`.map-wrap`, `#map`, `.map-note`, `.place-marker` (`styles.css:1913-1952`); marcadores en `main.ts:1790-1810`.

- **C-29** El ancho del marcador se calcula en TS (`Math.max(28, 12 + count.length * 7)`, `main.ts:1794`) en lugar de con CSS (`min-width` + relleno). Necesita `display: flex !important` para ganar a Leaflet (1934). Colores fijos (`#1d4ed8`, borde y texto blancos).
- Los controles de Leaflet (zoom, atribución) se ven con su estilo por defecto y en blanco también en oscuro, y se pintan sobre modales y menús (M-11).

### 2.17 Reproductor

`.player` y hermanos (`styles.css:2034-2097`); `index.html:174-190`; título en `main.ts:2251-2260`.

- **C-30** El botón ▶/❚❚ y la barra usan `#1d4ed8` en lugar del acento; ⏮ ⏭ son glifos Unicode en `.icon-btn`, mientras el ▶ de las filas es SVG. Sombra propia. No es fijo: va en el flujo, debajo de la tabla.
- Faltan: hover del botón principal, estado deshabilitado de anterior/siguiente, volumen.

### 2.18 Visor y pase de fotos

`.viewer*` (`styles.css:2101-2212`) y `.slideshow*` (1954-2030). Superficie siempre oscura con 8 blancos con transparencia escritos a mano. **C-31** Dos implementaciones de la misma idea (superficie inversa a pantalla completa con título, contador y ‹ ›): el visor usa `.viewer-nav` de 44×64 y el pase `.icon-btn` de 40×40, con focos distintos (2 px y 3 px blancos). El pase empata en `z-index` con el panel de transferencias (F-16).

### 2.19 Progreso, carga y cuota

| Indicador | Alto | Definido | Notas |
| --- | --- | --- | --- |
| `.refresh-line` (recarga) | 2 px | 592-608 | Indeterminado 1,2 s |
| `.transfers-progress` (en el botón) | 3 px | 277-294 | Ancho por `style.width` (`main.ts:2913`) |
| `.quota-bar` | 4 px × 110 | 206-222 | Ancho por `style.width` (`main.ts:756`), `min-width: 3px` |
| `.progress` (cola) | 5 px | 1080-1118 | `.done`, `.error`, `.indeterminate` 1,4 s; descargas en `--download` |
| `.spinner` | 26 px | 881-895 | Borde 3 px |
| `input[type=range]` del reproductor | nativo | 2088 | `#1d4ed8` |

**C-32** Cuatro alturas de barra, dos velocidades para la misma animación indeterminada y un `translateX(290%)` (1116) que depende del ancho de cada barra (30 % y 35 %). Ninguna barra tiene `role="progressbar"` con valores.

### 2.20 Estados vacíos y de carga

| Patrón | Dónde |
| --- | --- |
| `.empty-state` con emoji de 42 px al 50 % | Tabla vacía ☁ y carga con spinner (`index.html:157-167`) |
| `.photos-card .empty-state` (relleno 24×10) | Fotos vacío 🖼 y cargando (`index.html:567-576`) |
| `.queue-empty` (texto 12 px) | Cola sin transferencias (`main.ts:3006`) |
| `:empty::after` con `data-empty` | Mover, Enlaces, Papelera |
| `.viewer-empty` | Visor sin imagen |

Además, la ventana sin sesión no muestra ningún estado (`02-sin-sesion-ventana.png`). **C-34** Cinco patrones; el rediseño necesita uno con tamaños (página / dentro de un diálogo / en línea) y con acción opcional.

### 2.21 Mensajes en línea y bloques de información

| Clase | Uso |
| --- | --- |
| `.warnings` | Caja ámbar con lista de avisos del listado (562-576; `main.ts:1268-1283`) |
| `.login-status` (+ `.error`) | Estado del login y **error de 6 diálogos más** (1265-1275) |
| `.help` | Ayuda de Ajustes, 11 px (1317) |
| `.cli-details`, `.update-result` | Bloques monoespaciados de 10,5 px (1323-1341) |
| `.photos-permission` | Caja de permiso (1390) |
| `.map-note` | Nota bajo el mapa |

No hay variantes informativa/éxito/aviso/error de un mismo componente: cada caja tiene su clase y sus colores.

### 2.22 Iconos

| Sistema | Qué | Dónde | Apariciones |
| --- | --- | --- | --- |
| Emoji en color | 🖼️ 🎬 🎵 🗜️ 📕 📄 🧩 📁 💿 📷 🗓️ 🗂️ (tipos de archivo); ☁ 📷 📁 ✨ 📍 👤 🎵 📄 🔗 🗑 (barra lateral); 🎬 🖼 (Fotos); 📁 🖼 🎬 🎵 📄 (Papelera, Mover); ☁ 🖼 (estados vacíos) | `main.ts:778-828, 1081-1098, 4725, 5710, 5963`; `index.html:164, 573` | ~35 |
| Glifos Unicode monocromos | ⇅ ⚙ ‹ › ↻ ⌕ ＋ ▾ ▶ ❚❚ ⏮ ⏭ ✕ ♪; prefijos de la cola ↑ ↓ ⌫ ☁ ⚙ → ⧉; atajos ⌘ ⇧ ↩ ⌫ ← → ↑ ↓ | `index.html` (36), `main.ts:863, 1984, 2291, 2833-2847, 5672` | ~60 |
| Glifos en CSS (`content`) | ▲ ▼ (orden), i ✓ ! (toast) | `styles.css:657, 661, 1670-1691` | 5 |
| SVG en línea | `download`, `trash`, `play` (24×24, trazo 1,8) | `main.ts:1038-1058` | 3 iconos, solo en acciones de fila |
| Leaflet | + − de zoom en texto | `leaflet.css` | — |

**C-33** Problemas:
- Los emoji salen de la fuente de cada sistema (Apple Color Emoji, Segoe UI Emoji, Noto Color Emoji): el aspecto de la app cambia entre plataformas y no se puede controlar.
- Los emoji en color ignoran `color`: no pueden marcar activo, hover, peligro ni adaptarse al modo oscuro.
- Selector de variación inconsistente: 🖼 va con `U+FE0F` en `main.ts:1082` y sin él en `index.html:573` y `main.ts:4725, 5963`; ☁ (U+2601), ⚙ y 🗑 van sin él, así que se pintan como glifo de texto o como emoji según la fuente.
- Un mismo concepto con dos iconos: reproducir es ▶ (glifo) en botones y reproductor y SVG en la fila; descargar y papelera son SVG en la fila y texto en los menús.
- ⌕ (U+2315, «grabador telefónico») hace de lupa; ❚❚ son dos U+275A.
- Los iconos dentro de `textContent` (cola, Mover, Papelera) y los de `.place-icon`/`.row-icon` los lee el lector de pantalla.

---

## 3. Problemas de mantenimiento

| ID | Problema | Dónde | Impacto |
| --- | --- | --- | --- |
| **M-01** | `!important` para ganar especificidad: `.col-check { padding-right: 0 !important }`, `.col-size { text-align: right !important }` | `styles.css:671, 688` | Las columnas no se pueden ajustar sin otro `!important` |
| **M-02** | `.hidden { display: none !important }` como único mecanismo de visibilidad: 104 operaciones en TS, 44 en `index.html`, 3 en `className` | `styles.css:96` | Fuerza `!important`; el atributo `hidden` nativo haría lo mismo sin pelear |
| **M-03** | `display: flex !important` contra Leaflet | `styles.css:1934` | Se arregla con una capa `vendor` por debajo |
| **M-04** | 11 selectores con ID: `#app`, `#quota-fill`, `#transfers-progress-fill`, `#loading-retry`, `#photos-browser` (+ 4 con `>`), `.selection-bar #selection-text`, `#map` | `styles.css:107, 216, 288, 868, 1376-1388, 1801, 1920` | Especificidad (1,x,x) imposible de sobrescribir sin otro ID |
| **M-05** | 14 sobrescrituras por contexto: `.selection-bar .secondary-btn/.danger-btn`, `.toast-body .secondary-btn`, `.toast .toast-close`, `.slideshow-controls .icon-btn` (×3), `.viewer .viewer-close` (×3), `.photos-summary-row .link-btn`, `.popover-head .link-btn + .link-btn`, `.photos-card .empty-state`, `.trash-list .share-item` | `styles.css:556, 1048, 1462, 1633, 1708, 1713, 2011-2022, 2141-2149, 2209, 2307` | Variantes escondidas en el sitio donde se usan; 37 selectores con peso de clase ≥ 3 |
| **M-06** | CSS muerto. De 199 clases, 198 aparecen en `index.html` o en literales de `main.ts` (`virtual-row` sale de `` `${entry.kind}-row` ``; las fases de la cola, del backend). **Muerta: `.conflict-more`** (1621-1625). **Inalcanzable: el bloque `@media (max-width: 760px)`** (1765-1804, 40 líneas), porque `minWidth` es 900 y no hay zoom; el de 900 px solo actúa a 900 px justos | `styles.css`; `src-tauri/tauri.conf.json:19` | El modo compacto de la barra lateral nunca se ha visto en la app |
| **M-07** | Declaraciones redundantes: `.photos-list { max-height: none }` (1469), `.queue-more { font: inherit; cursor: pointer }` (987, 990), `.sort { font: inherit }` (641), `.move-item { cursor: pointer }` (2250), `.trash-tools .spacer { flex: 1 }` (2297, ya está en `.spacer` 99), `var(--muted, inherit)` (2235), `.move-item:disabled { opacity: .45 }` frente al 0,5 global | `styles.css` | Ruido; señales de que se copió sin mirar la base |
| **M-08** | Reglas duplicadas: el triple `overflow/text-overflow/white-space` 12 veces; `.pill` ≈ `.photos-badge`; 4 reglas de tamaño de casilla; 5 de campo; 4 de contenedor de lista; `prefers-reduced-motion` en dos bloques (1737, 2026); `pop-in` y `progress-indeterminate` a dos velocidades | `styles.css` | Cada cambio de diseño hay que hacerlo en N sitios |
| **M-09** | Orden: `.sr-only` y `h1.brand` después del bloque responsive (1806-1824); el color de `.col-date/.col-added/.col-size` (806) lejos de sus anchos (686-700); un solo archivo de 2.315 líneas ordenado por pantalla, con 15 secciones | `styles.css` | Difícil encontrar dónde vive un componente |
| **M-10** | Números mágicos: `top:-3px; right:-4px` (contador), `margin-bottom:-2px` (línea de recarga), `margin:-4px 0 0` (cierre del toast), `max-width:55%` (nombre en la cola), `translateX(290%)`, `padding: 0 72px` del visor acoplado a los 44+14 px de sus flechas, `max-height` de 46vh, 60vh, 86vh y 220 px, `min-height: 320px` del mapa, `max-width: 220px` de la miga | `styles.css:262-263, 597, 1716, 1011, 1116, 2158, 2224, 945, 1209, 1578, 1917, 464` | Medidas que dependen unas de otras sin decirlo |
| **M-11** | Capas: sin escala, empates (60/60), visor por debajo de popover y menú, y **Leaflet por encima de modales, menús y popover**. Arreglo mínimo: `isolation: isolate` (o `z-index: 0` + `position: relative`) en `.map-wrap` | `styles.css:902-2104`; `leaflet.css:100-141` | Fallo visible hoy (sección 1.6) |
| **M-12** | Compatibilidad con el mínimo declarado (`minimumSystemVersion: 10.15`, `tauri.conf.json:31`): `color-mix()` (26 usos) requiere WebKit de Safari 16.2 y Catalina se queda en Safari 15.6.1; `:has()` (1 uso, 974) requiere 15.4; `content: "x" / ""` requiere 17.4 (tiene alternativa declarada antes, bien). **Por verificar en una máquina con 10.15 u 11** | `styles.css` | En esos sistemas se perderían selección de filas, chips, botones de peligro, foco de la búsqueda |
| **M-13** | Reset incompleto: `font: inherit` solo para `button, input`; `user-select: text` solo para `input` | `styles.css:71-79` | `select` a 13,33 px y en negro (C-08) |
| **M-14** | Estilo desde TS: 7 escrituras de `style` (`main.ts:756, 2557-2558, 2857, 2913, 3701-3702`), todas de geometría (bien), pero como propiedades sueltas; la fórmula del marcador (1794); ~30 sitios que eligen un emoji o glifo en TS; clases a partir de `item.phase` (2832), un contrato implícito con las fases que emite Rust (`upload`, `download`, `hash`, `export`, `queued`, `starting`, `running`, `done`, `error`) | `src/main.ts` | Cambiar una fase en Rust rompe el estilo sin aviso |
| **M-15** | Ganchos de comportamiento atados a clases de estilo: `.modal` (`main.ts:649, 695`), `.file-table` (1719), `.photos-row` (4660), `.leaflet-marker-icon` (6772). El resto de búsquedas son por ID (353 `$("#…")`) | `src/main.ts` | Renombrar esas 4 clases rompe comportamiento; el resto se puede renombrar con seguridad |

Lo que está bien y conviene conservar: tokens semánticos con modo oscuro desde el principio, `:focus-visible` global, `prefers-reduced-motion`, `font-variant-numeric: tabular-nums` en cifras, el control segmentado con `aria-pressed`, los toasts con `role="alert"` y sin caducidad cuando tienen acción, casi nada de CSS muerto y estilos en línea solo para geometría.

---

## 4. Propuesta de base para el rediseño

### 4.1 Principios

1. **Tres niveles de tokens**: primitivos (valores sin significado ni tema) → semánticos (roles; lo único que cambia entre claro y oscuro) → de componente (solo los ajustes que un componente expone). Los componentes **solo** leen semánticos o de componente.
2. **La dirección visual cambia valores, no nombres**: quien proponga la dirección rellena las paletas, la escala tipográfica, los radios, las sombras y el mapeo semántico; los componentes no se tocan.
3. **Sin mezclas en el sitio de uso**: los tintes (hover, seleccionado, fondos de estado, anillos) son tokens con valor propio en cada tema. Así se verifica el contraste par a par y se evita `color-mix()` en WebKit antiguos (M-12). Si se quiere seguir derivando con `color-mix()`, que sea solo dentro del archivo de tokens y con un valor literal declarado antes como alternativa.
4. **Pares texto/fondo garantizados**: cada color de estado tiene `fg` (texto AA sobre `bg` y sobre `surface`), `bg`, `border`, `solid` y `on-solid`.
5. **Estados por atributos**: ARIA donde hay semántica (`aria-current`, `aria-selected`, `aria-pressed`, `aria-expanded`, `aria-sort`, `aria-busy`, `aria-invalid`), pseudoclases nativas (`:hover`, `:active`, `:disabled`, `:checked`, `:focus-visible`) y `data-state` para lo demás.
6. **Ganchos de plataforma y tema**: `:root[data-platform="mac|windows|linux"]` y `:root[data-theme="light|dark"]` desde TS (ya existen `IS_MAC`/`IS_WINDOWS`), para la pila de fuentes y pequeñas convenciones, sin bifurcar componentes.

### 4.2 Estructura de tokens

Prefijo `--o2-` para no chocar con Leaflet ni con estilos de terceros. Los valores del ejemplo son **los actuales**, para la migración sin cambio visual (fase 1); la dirección visual los sustituye.

**Primitivos** (`tokens/primitives.css`, sin tema)

| Grupo | Nombres | Notas |
| --- | --- | --- |
| Paletas | `--o2-neutral-{0,50,100,…,950,1000}`, `--o2-blue-{…}`, `--o2-red-{…}`, `--o2-green-{…}`, `--o2-amber-{…}`, `--o2-violet-{…}` | La mayoría de los colores actuales (grises, rojos, verdes, ámbar, violetas y `#1d4ed8`) son de las paletas Slate/Red/Green/Amber/Violet/Blue de Tailwind; el acento y los fondos oscuros son propios |
| Transparencias | `--o2-black-a{8,18,28,35,45,50,55,78,94}`, `--o2-white-a{12,22,70,78,85}` | Recogen las 16 transparencias literales |
| Familias | `--o2-font-sans`, `--o2-font-mono` | La pila cambia con `data-platform` |
| Tamaños de letra | `--o2-font-size-{2xs,xs,sm,md,lg,xl,2xl,display}` | 8 pasos para sustituir los 13 actuales: 10, 11, 12, 13, 14, 16, 18 y uno grande para estados vacíos y el visor |
| Pesos | `--o2-font-weight-{regular,medium,semibold,bold}` | Sin 550/650 (F-10) |
| Interlineados | `--o2-line-height-{tight,snug,normal,relaxed}` | 1 · 1,3 · 1,45 · 1,55 |
| Espaciado de letra | `--o2-tracking-{tight,normal,caps}` | Cubre −0,2 px, 0 y las mayúsculas 0,05–0,09 em |
| Espacio | `--o2-space-{0,0-5,1,1-5,2,3,4,5,6,8,12,16}` = 0, 2, 4, 6, 8, 12, 16, 20, 24, 32, 48, 64 px | Base 4 con medios pasos de 2 y 6; 9, 10, 11, 14, 18 y 22 px se redondean (cambio de ±1–2 px, se verifica con el arnés) |
| Radios | `--o2-radius-{xs,sm,md,lg,xl,full}` | 6 pasos para los 12 actuales (5–6, 7–8, 9–10, 12, 14–16, 999) |
| Duraciones | `--o2-duration-{instant,fast,normal,slow,ambient}` | ~50, 100–150, 200–250, 800–1.400 ms |
| Curvas | `--o2-ease-{standard,enter,exit,linear}` | |

**Semánticos** (`tokens/semantic.css`; claro por defecto, oscuro en `@media (prefers-color-scheme: dark) { :root:not([data-theme="light"]) … }` y en `:root[data-theme="dark"]`)

| Rol | Tokens | Sustituye a |
| --- | --- | --- |
| Superficies | `--o2-surface-app`, `-raised`, `-sunken`, `-overlay`, `-inverse`, `--o2-backdrop` | `--bg`, `--panel`, `--panel-2`; fondo del modal; visor y pase |
| Texto | `--o2-text-primary`, `-secondary`, `-tertiary`, `-disabled`, `-inverse`, `-link`, `-on-media` | `--text`, `--muted`, blancos del visor y de las tarjetas |
| Bordes | `--o2-border-subtle`, `-default`, `-strong`, `-control` | `--border`, `--border-strong`; `-control` con contraste ≥ 3:1 si es el único límite del campo |
| Acento | `--o2-accent-solid`, `-solid-hover`, `-solid-active`, `-on-solid`, `-subtle-bg`, `-subtle-fg`, `-subtle-border` | `--accent`, `--on-accent`, `--accent-soft`, los 13 tintes del acento y los cuatro azules (F-03) |
| Interacción | `--o2-hover-bg`, `--o2-pressed-bg`, `--o2-selected-bg`, `--o2-selected-bg-hover`, `--o2-selected-fg-secondary` | Hover 4 %, seleccionado 13/17 %, y el gris sobre fila seleccionada que hoy no pasa |
| Estados × 4 (`info`, `success`, `warning`, `danger`) | `--o2-{estado}-fg`, `-bg`, `-border`, `-solid`, `-on-solid` | `--success`, `--warning`, `--danger`, sus 13 tintes y los colores fijos de los toasts |
| Transferencias | `--o2-transfer-upload`, `--o2-transfer-download` | `--accent` y `--download` en barras |
| Foco | `--o2-focus-color`, `--o2-focus-color-on-media`, `--o2-focus-width`, `--o2-focus-offset` | Los 9 tratamientos (F-20) → 2 (normal y sobre medios) |
| Elevación | `--o2-elevation-raised`, `-overlay`, `-modal`, `-toast`, `--o2-shadow-control` | `--shadow`, `--shadow-pop` y 12 recetas literales |
| Medios | `--o2-media-placeholder`, `--o2-media-scrim` | `#1e293b` y el velo de las tarjetas |
| Capas | `--o2-layer-sticky` (10), `-dropzone` (20), `-popover` (300), `-menu` (400), `-viewer` (500), `-modal` (600), `-toast` (700) | Los 9 `z-index`; con espacio entre capas y el mapa aislado |

**De componente** (en el archivo de cada componente, con valor por defecto que apunta a semánticos o primitivos)

```
--o2-control-height-{sm,md,lg}     /* p. ej. 28 / 32 / 36: sustituye las 11 alturas medidas */
--o2-control-radius, --o2-control-padding-x-{sm,md}
--o2-icon-size-{sm,md,lg}          /* 16 / 20 / 24 */
--o2-row-height, --o2-row-padding-x /* tabla y listas; base para un modo compacto */
--o2-topbar-height, --o2-sidebar-width
--o2-dialog-width-{sm,md,lg}       /* 440 / 620 / 720 hoy */
```

Ejemplo de la forma (sin valores de dirección visual):

```css
@layer tokens {
  :root {
    color-scheme: light;
    --o2-surface-app: var(--o2-neutral-50);
    --o2-text-secondary: var(--o2-neutral-500);
    --o2-success-fg: var(--o2-green-700);     /* AA sobre --o2-success-bg y sobre superficies */
    --o2-success-bg: var(--o2-green-50);
    --o2-selected-bg: var(--o2-blue-100);
  }
  @media (prefers-color-scheme: dark) {
    :root:not([data-theme="light"]) { color-scheme: dark; /* … */ }
  }
  :root[data-theme="dark"] { color-scheme: dark; /* mismo bloque */ }
}
```

Regla para quien elija la dirección visual: cada par `*-fg`/`*-bg`, `*-on-solid`/`*-solid` y `text-*`/`surface-*` se comprueba en los dos temas antes de darlo por bueno (el arnés ya ejecuta axe; habría que añadir el oscuro).

### 4.3 Componentes base

| # | Componente | Sustituye a | Variantes y tamaños | Estados obligatorios | Notas |
| --- | --- | --- | --- | --- | --- |
| 1 | **Button** | `primary-btn`, `secondary-btn`, `danger-btn`, `link-btn`, `queue-more`, sobrescrituras de tamaño | `primary`, `secondary`, `danger`, `ghost`, `link`; `sm`, `md`; con icono inicial | hover, active, focus-visible, disabled, busy (`aria-busy` + spinner) | Un solo componente para C-01…C-03 |
| 2 | **IconButton** | `icon-btn`, `.small`, `toast-close`, `row-action`, `viewer-close`, `viewer-nav`, controles del pase, `player-play` | `ghost`, `solid` (el ▶ del reproductor), `on-media`; `sm`, `md`, `lg`; `danger` | ídem + `aria-pressed` | Siempre con `aria-label`; tooltip con `title` |
| 3 | **SegmentedControl** | `.segmented` | `sm`, `md` | `aria-pressed` | Ya casi está |
| 4 | **TextField** / **SearchField** | `text-input`, `field input`, `search`, `photos-search`, `photos-date input` | `sm`, `md`; con icono; tipo texto, número, fecha | focus-visible, invalid (`aria-invalid`), disabled, readonly | Mismo alto que Button |
| 5 | **Select** | `photos-select`, `select` sin estilo | `sm`, `md` | ídem | `select` nativo estilado (`appearance`), no uno a medida |
| 6 | **Checkbox** | 4 tamaños actuales | un tamaño | checked, indeterminate, disabled, focus | `accent-color` del token |
| 7 | **Slider** | rango del reproductor | — | ídem | |
| 8 | **Field** | `.field`, `.checkbox-field`, `.help`, `.login-status.error` | horizontal (Ajustes), vertical (diálogos) | error, deshabilitado | Etiqueta asociada siempre (axe `label`) |
| 9 | **Badge**, **StatusChip**, **Counter** | `pill`, `photos-badge`, `queue-paused`; `badge`; `count-badge` | tonos `neutral`, `accent`, `success`, `warning`, `danger`; `subtle`/`solid` | — (el chip de sesión: hover si es botón) | |
| 10 | **Menu** | `.menu*` | elemento, peligro, separador, atajo, (casilla, título de grupo) | hover/foco, deshabilitado, marcado | Roles `menu`/`menuitem*` |
| 11 | **Popover** | `.popover*` | cabecera + cuerpo + pie | abierto (`aria-expanded` en el disparador) | Cabecera con `gap` y que no parta acciones (C-13) |
| 12 | **Dialog** | `.modal*` | `sm`, `md`, `lg`, `tall`; cabecera con ✕ opcional; pie fijo | foco inicial y de vuelta (ya existe en TS) | Un criterio de cierre y de orden de botones (C-12); `role="dialog"` siempre en la tarjeta |
| 13 | **Toast** | `.toast*` | `info`, `success`, `warning`, `error`; con acción | entrada, salida, reducido | Colores de estado del token (C-17) |
| 14 | **InlineMessage** | `.warnings`, `.login-status`, `.update-result`, `.photos-permission` | 4 tonos; con lista; con acción | — | |
| 15 | **DataTable** | `.file-table`, `.row`, `.col-*`, `.sort` | celdas: casilla, nombre (icono/miniatura + texto + meta + badges), número, fecha, acciones | hover, `aria-selected`, cursor de teclado, deshabilitado, virtual; cabecera con `aria-sort` | Alto de fila fijo e icono y miniatura del mismo ancho (C-18) |
| 16 | **ListRow** + **ListBox** | `queue-item`, `photos-row`, `conflict-item`, `move-item`, `share-item`, `.photos-list`, `.library-conflict-list`, `.move-list`, `.shares-list` | ranuras: inicio (casilla/icono/miniatura), título, meta, fin (tamaño/badge/acciones); contenedor con borde o sin él | hover, seleccionada (`:has(:checked)` o `aria-selected`), deshabilitada | C-22…C-25 |
| 17 | **NavItem** + **NavSection** | `.place*`, `.sidebar-label` | normal, compacto (solo icono) | hover, `aria-current` | Icono SVG que toma el color activo (C-26) |
| 18 | **Breadcrumbs** + **PageTitle** | `.pathbar`, `.crumb*` | migas pequeñas; título separado | `aria-current="location"` | Separar título de miga (C-27) |
| 19 | **MediaCard** | `.card*` | proporción 4:3, 1:1, circular | hover, focus, pulsado | Para Momentos y, si se quiere, Personas y álbumes (C-28) |
| 20 | **Progress**, **Spinner**, **Meter** | `.progress*`, `.refresh-line`, `.transfers-progress`, `.quota-bar`, `.spinner` | lineal `xs`/`sm`/`md`; determinado/indeterminado; tonos | — | Valor por variable CSS `--o2-progress`; `role="progressbar"` |
| 21 | **EmptyState** | `.empty-state`, `.queue-empty`, `:empty::after`, `.viewer-empty` | `page`, `panel`, `inline`; con acción | cargando, vacío, error, sin sesión | Texto en el DOM, no en `content` (C-24, C-34) |
| 22 | **Icon** + **FileTypeIcon** | emoji, glifos, 3 SVG | `sm`/`md`/`lg`; hereda `currentColor` | — | Un solo juego SVG; `aria-hidden` por defecto (C-33) |
| 23 | **Thumbnail** | `.row-thumb`, `.photos-thumb` | tamaños del icono | cargando, sin miniatura | Mismo ancho que el icono al que sustituye |
| 24 | **PlayerBar** | `.player*` | — | reproduciendo, en pausa, sin anterior/siguiente | Usa IconButton y Slider |
| 25 | **MediaViewer** (visor y pase) | `.viewer*`, `.slideshow*` | visor, pase | — | Superficie inversa y foco sobre medios compartidos (C-31) |
| 26 | **MapMarker**, **DropOverlay**, **Kbd** | `.place-marker`, `.drop-overlay*`, `.shortcuts` | — | foco | Marcador dimensionado por CSS (C-29) |

Patrones que se montan con estos componentes y quedan como CSS de pantalla (`patterns/`): barra superior, barra de acciones y de selección, panel de transferencias, Ajustes, selector de Fotos, conflictos, Papelera, Mover a…, Lugares.

### 4.4 Arquitectura CSS sin framework

```
src/styles/
  index.css                 ← orden de capas + @import de todo
  reset.css                 ← box-sizing, font: inherit en button/input/select/textarea, [hidden]
  vendor/leaflet.css        ← copia o @import de leaflet.css dentro de @layer vendor
  tokens/primitives.css
  tokens/semantic.css       ← claro, oscuro, data-theme, data-platform
  base/typography.css       ← roles: .o2-text-{caption,body-sm,body,title-sm,title,…}
  base/focus.css            ← :focus-visible único
  components/button.css, icon-button.css, field.css, menu.css, dialog.css, … (26)
  patterns/topbar.css, file-table.css, transfers.css, settings.css, photos-picker.css, …
  utilities.css             ← .o2-truncate, .o2-sr-only, .o2-spacer, .o2-tabular
```

```css
/* index.css */
@layer reset, vendor, tokens, base, components, patterns, utilities;
@import "./reset.css" layer(reset);
@import "./vendor/leaflet.css" layer(vendor);
/* … */
```

- **Capas**: con Leaflet en `vendor` (por debajo de `components`) desaparecen los `!important` de M-01 y M-03 y las guerras de especificidad (M-05). Ojo: lo que quede **fuera** de capas gana a todo lo que esté dentro, así que la CSS de Leaflet no puede seguir importándose sin capa desde `main.ts:6`. Si `@import … layer()` no se respeta en el build de Vite, copiar `leaflet.css` dentro de un `@layer vendor { }`.
- **Compatibilidad** (M-12): `@layer` requiere WebKit de Safari 15.4. Con macOS 10.15 de mínimo hay dos opciones: subir el mínimo, o añadir `@csstools/postcss-cascade-layers` (y, si se mantienen mezclas, precalcular colores) en un `postcss.config.js` que Vite ya lee. Es una decisión para el dueño de la app, antes de la fase 2.
- **Nombres**: clase de componente con prefijo y modificadores con doble guion (`.o2-button`, `.o2-button--danger`, `.o2-button--sm`), partes con doble guion bajo (`.o2-list-row__meta`), estados por ARIA/`data-state`. Se buscan bien con `grep` y se escriben bien en plantillas de TS.
- **Aislar terceros**: `.o2-map { isolation: isolate; }` (arregla M-11).
- **Un solo foco**: `:focus-visible { outline: var(--o2-focus-width) solid var(--o2-focus-color); outline-offset: var(--o2-focus-offset); }` y, dentro de superficies inversas, `--o2-focus-color: var(--o2-focus-color-on-media)`: los componentes cambian la variable, no la regla.

### 4.5 El DOM que construye TS

Hoy TS ya hace lo correcto en lo esencial (clases, casi ningún estilo en línea). Lo que falta es que no repita decisiones de diseño:

1. **Un ayudante `el()`** para crear nodos con clase, atributos, `dataset` y texto, y **fábricas por componente** que devuelvan el nodo con las clases y atributos correctos:

   ```ts
   function el<K extends keyof HTMLElementTagNameMap>(
     tag: K,
     props: { class?: string; attrs?: Record<string, string>; data?: Record<string, string>; text?: string } = {},
     ...children: (Node | string)[]
   ): HTMLElementTagNameMap[K];

   button({ label, variant: "secondary", size: "sm", icon?: "download", onClick })
   iconButton({ icon: "close", label: "Cerrar aviso", size: "sm" })
   badge({ text: "incompleto", tone: "warning" })
   listRow({ leading, title, meta, trailing, selected })
   icon("folder", { size: "md" })   // SVG desde un sprite o un mapa de paths, aria-hidden
   ```

   Sustituyen los 89 `createElement` y los 63 `className =` que hoy repiten combinaciones de clases a mano; `svgIcon()` y `ICON_PATHS` (`main.ts:1038-1058`) son el embrión de `icon()`.
2. **Geometría por variables CSS**, no por propiedades sueltas: `fill.style.setProperty("--o2-progress", String(ratio))` y en CSS `transform: scaleX(var(--o2-progress))` (o `width: calc(var(--o2-progress) * 100%)`); el menú y el popover con `--o2-x`/`--o2-y`. El marcador del mapa sin fórmula en TS: `min-width` + relleno.
3. **`hidden` nativo** en lugar de `.hidden`: `el.hidden = !visible`. Cambio mecánico de 104 + 44 + 3 sitios; el reset pone `[hidden] { display: none !important }` (el único `!important` que se queda).
4. **Estados con atributos**: `aria-selected` en filas, `aria-sort` en cabeceras, `aria-current` en migas y barra lateral, `aria-busy` en botones ocupados, `data-phase` en la cola con un conjunto conocido de fases (M-14).
5. **Iconos como datos, no como texto**: `FILE_ICONS` y `entryIcon()` devuelven un nombre de icono, no un emoji; los prefijos de la cola (↑ ↓ ⌫ …) pasan a un `icon()` con `aria-hidden`; Mover y Papelera dejan de concatenar el emoji al nombre.
6. **No tocar** los ganchos de comportamiento sin cambiar a la vez el TS: `.modal`, `.file-table`, `.photos-row`, `.leaflet-marker-icon` (M-15). Mejor aún, moverlos a `data-js="…"` o a IDs.
7. **Guardia automática** (fase 0): stylelint con una regla de valores estrictos (`color`, `font-size`, `border-radius`, `z-index`, `box-shadow` solo con `var(--o2-…)` fuera de `tokens/`) y un script como el usado en esta auditoría que compare las clases de los CSS con las de `index.html` y `main.ts` en las dos direcciones.

### 4.6 Estrategia de migración y esfuerzo

Cada fase acaba con el arnés: `node scripts/ui-harness/capture.mjs` (con `--no-build` tras un `npm run build`) y comparación con la línea base de `design/diagnostico/capturas/`. Las fases 1 y 2 buscan **cero cambio visual** salvo los arreglos que se acepten explícitamente.

| Fase | Contenido | Esfuerzo | Riesgo |
| --- | --- | --- | --- |
| **0. Red de seguridad y decisiones** | Comparación de capturas píxel a píxel en el arnés; axe también en oscuro; stylelint + script de clases; decidir mínimo de macOS / PostCSS (M-12); arreglo inmediato del mapa (M-11) | 0,5–1 día | Bajo |
| **1. Tokens sin cambio visual** | `tokens/primitives.css` y `semantic.css` con los valores actuales; sustituir 45 literales, 26 `color-mix()`, 78 tamaños, 27 pesos, 50 radios, 18 sombras, 9 `z-index`, 13 duraciones; espaciado a la escala (con diferencias de ±1–2 px revisadas); arreglar el `select` (M-13) | 1,5–2 días | Medio: el espaciado redondeado mueve píxeles |
| **2. Estructura** | Partir en archivos, `@layer`, Leaflet en `vendor`; quitar 3 `!important`, 11 selectores con ID y las 14 sobrescrituras por contexto; borrar `.conflict-more`/el bloque de 760 px o rehacerlo como modo compacto real; `hidden` nativo (151 sitios); un solo bloque de movimiento reducido | 1–1,5 días | Medio: el orden de la cascada cambia; se cubre con el arnés |
| **3. Componentes** | CSS de los 26 componentes con sus estados; `el()` y fábricas en TS; migrar los 83 botones de `index.html` y los 89 `createElement`; juego de iconos SVG (falta elegirlo: parte de la dirección visual, con licencia válida en Windows y Linux, lo que descarta SF Symbols) | 3–4 días | Medio-alto: toca casi todo `main.ts`; conviene hacerlo por componente con capturas entre medias |
| **Base (0–3)** | | **6–8,5 días** | |
| **4. Dirección visual** | Cambiar primitivos y mapeo semántico, ajustar CSS de componentes y patrones, revisar las 81 capturas en 900/1280/1440 y claro/oscuro, axe | 3–6 días según la dirección | Depende del alcance del rediseño |

Las estimaciones suponen a alguien que ya conoce el código, trabajando con el arnés y sin cambios de comportamiento.

**Hecho: tokens y capas sin cambio visual** (las fases 1 y 2 de esta tabla, sin renombrar clases ni tocar el TS). Los tokens llevan el prefijo `--ui-`, no `--o2-`, porque la app pasa a llamarse Cúmulo. El CSS está partido en `src/styles/` y en capas, con Leaflet en `vendor`, sin `!important` y sin `color-mix()` en los componentes. Las 83 capturas salen iguales píxel a píxel. Cómo está organizado, cómo se nombran los tokens, dónde va el CSS nuevo y qué valores casi iguales quedan por fusionar: [`src/styles/README.md`](../../src/styles/README.md). Las referencias `styles.css:línea` de este documento son del archivo anterior.

**Decisiones abiertas para quien proponga la dirección visual** (no se resuelven aquí):

- Qué juego de iconos SVG (con iconos de tipo de archivo) y si los tipos de archivo llevan color.
- Menú con relleno sólido del acento al estilo macOS o con tinte suave, y si cambia por plataforma.
- `cursor: pointer` en botones (hoy sí, 8 reglas) o la flecha de las apps nativas de macOS.
- Qué confirmaciones siguen siendo diálogos nativos (2.9).
- Si las tarjetas se extienden a Personas y álbumes.
- Si existe un modo compacto de barra lateral (hoy está escrito pero no se puede ver) y una densidad compacta de filas.
- Si la app ofrece elegir tema (el gancho `data-theme` lo permite).
