# Fase 3 del rediseño: el aspecto del prototipo en la app

La fase 3 lleva a la app de verdad lo que se aprobó en el [prototipo](../prototipo/README.md)
(«Finder de hoy»). Va en dos pasos:

- **3A**: colores, tipos, espacios y controles del prototipo en claro y en oscuro, la
  lista de archivos como la del prototipo y la prioridad de columnas. No cambia lo que hace
  la app ni dónde están las cosas.
- **3B**: la barra de título unificada con los semáforos, iconos en lugar de emoji y glifos,
  la selección en una barra de estado abajo, las filas y sus menús con el teclado (los dos
  bloqueantes de accesibilidad) y la barra lateral como cajón en ventanas estrechas o con
  zoom. Ver [3B](#3b-la-ventana-de-finder).

## Antes y después

Una hoja por pantalla, la captura del arnés de antes a la izquierda y la de ahora a la
derecha (1280×800 salvo la de 900 px; mismos datos inventados). Las de 3A (01–13) comparan
la app de antes de la fase con la de 3A; las de 3B (14–20, [abajo](#antes-y-después-3b)),
la de 3A con la de 3B.

| Hoja | Qué enseña |
| --- | --- |
| [01-raiz](antes-despues/01-raiz.png) | La raíz de O2 Cloud |
| [02-carpeta](antes-despues/02-carpeta.png) | Una carpeta con fotos, documentos y subcarpetas |
| [03-seleccion](antes-despues/03-seleccion.png) | Varias filas seleccionadas |
| [04-busqueda](antes-despues/04-busqueda.png) | Búsqueda en toda la cuenta |
| [05-papelera](antes-despues/05-papelera.png) | Papelera |
| [06-enlaces](antes-despues/06-enlaces.png) | Enlaces compartidos |
| [07-actividad](antes-despues/07-actividad.png) | El panel Actividad acoplado |
| [08-ajustes](antes-despues/08-ajustes.png) | Ajustes |
| [09-musica](antes-despues/09-musica.png) | Música con el reproductor |
| [10-ventana-900](antes-despues/10-ventana-900.png) | La ventana a 900 px, la mínima |
| [11-raiz-oscuro](antes-despues/11-raiz-oscuro.png) | La raíz, en oscuro |
| [12-actividad-oscuro](antes-despues/12-actividad-oscuro.png) | Actividad, en oscuro |
| [13-ajustes-oscuro](antes-despues/13-ajustes-oscuro.png) | Ajustes, en oscuro |

Las 99 capturas de siempre, ya con el aspecto nuevo, están en la
[línea base del arnés](../diagnostico/capturas/INDEX.md); las de antes, en la historia de
git (`design/diagnostico/capturas/` en el commit anterior a esta fase).

## Qué ha cambiado (3A)

**Colores.** Los del prototipo, en claro y en oscuro: grises neutros (el oscuro es gris,
≈ #1E1E1E, ya no azul marino), un solo azul de acento (#0A64E0 en claro; en oscuro #1A6FE8
para rellenos y #4C9AFF para texto e iconos) y el texto secundario más oscuro (#636368)
para que se lea bien en todas partes. El color dice solo el estado: azul, en curso o
seleccionado; ámbar, esperando; rojo, error o algo que no se puede deshacer; gris,
terminado o en pausa. Fuera las sombras y los halos de colores.

**La lista de archivos.** A sangre, sin tarjeta ni sombra alrededor; filas de 28 px (antes
41–43) con cebra suave, así que caben casi el doble; cabecera ligera y sin mayúsculas; el
icono o la miniatura en una caja fija de 20 px, de modo que todos los nombres empiezan en
la misma columna (antes había 6 px de diferencia entre filas con miniatura y sin ella). La
selección es un bloque azul con todo el texto en blanco; si el foco está en otra parte (la
barra lateral, el buscador o Actividad), el bloque pasa a gris, como en Finder. Igual en
todas las vistas: carpetas, Cámara, búsqueda, Papelera, Enlaces, Documentos y Música.

**El nombre siempre tiene sitio.** La lista mira su propio ancho, no el de la ventana, y
nunca deja el nombre por debajo de unos 240 px: primero se va «Añadido», después «Fecha»;
antes que el nombre encogen el recuento («46 archivos») y la ubicación, y las acciones de
fila (Descargar, Papelera…) ya no tienen columna propia: aparecen sobre el final de la fila
al pasar el ratón o al llegar con el teclado. En Papelera se va antes «Borrado» que «Se
borra», para que cada fila siga diciendo cuándo la borra O2.

| Ventana | Columnas | Ancho del nombre |
| --- | --- | --- |
| 900 px (con o sin Actividad encima) | Nombre · Tamaño · Fecha | 400 px |
| 1100 px | Nombre · Tamaño · Fecha · Añadido | 452 px |
| 1100 px con Actividad acoplada | Nombre · Tamaño · Fecha | 280 px |
| 1280 px | las cuatro | 632 px |
| 1280 px con Actividad | las cuatro | 312 px |
| 1440 px | las cuatro | 792 px (472 con Actividad) |

(Antes, a 900 px el nombre se quedaba en ~130 px y se cortaba en una letra.)

**Botones y controles.** Tres alturas (24, 28 y 32 px) y un radio para todo; sin halos ni
sombras de color. Un solo botón principal por vista: «Reproducir» es azul solo en Música
(allí «Subir» pasa a normal); en una carpeta con canciones es un botón normal. Los botones
rojos (Vaciar papelera, Borrar para siempre…) y el chip de sesión ya se leen bien en los
dos temas; «Conectado» es gris con un punto verde. Casillas, campos y selects iguales en
toda la app, con un borde que se ve (antes casi blanco sobre blanco). Un solo anillo de
foco, azul y de 2 px, que se ve en todas las superficies (blanco dentro de la selección).

**Letra.** Una escala corta: 11 px solo para etiquetas y contadores, 12 para segundas
líneas, 13 para el texto, 15 para títulos de panel y diálogo y 20 para el título de la
vista (antes 17, apenas más que el texto). Sin mayúsculas en la barra lateral ni en la
tabla.

**Barra lateral.** Filas de 28 px como las de la lista; el lugar actual en gris y en
seminegrita, como Finder; títulos de sección pequeños y sin mayúsculas.

**Modo oscuro.** Sale de los valores oscuros del prototipo, revisado pantalla a pantalla.

## Accesibilidad

Comprobado con el arnés (`scripts/ui-harness/`): `capture.mjs` (axe en claro) y `a11y.mjs`
(comprobaciones propias y axe en oscuro), frente a la línea base de antes.

| | Antes | Ahora |
| --- | --- | --- |
| Comprobaciones de `a11y.mjs` que pasan | 75 de 136 | 101 de 136 (ninguna empeora) |
| axe en claro: contraste de texto | 68 elementos en 22 pantallas | 0 |
| axe en oscuro: contraste de texto | 3 elementos (menú con foco, «Mover a la papelera» con foco, «Suelta para subir…») | 0 |
| Contraste de bordes, foco y estados (1.4.11), claro y oscuro | 1 de 11 en cada tema | 9 de 11 en cada tema |
| Paradas de Tab con el foco por debajo de 3:1 | 24 de 27 | 0 de 27 |

Dos excepciones, a propósito y ya anotadas en el prototipo: la pista de las barras de
progreso no llega a 3:1 frente al panel (lo que se mide es el relleno, que sí pasa, y el
progreso también va en texto), y el fondo de la opción elegida del segmentado
(Canciones/Álbumes/Carpetas, Lista/Mapa) frente a la otra (1,3:1; la distinguen el peso, el
color del texto y su filo).

Lo que sigue fallando en `a11y.mjs` no es de aspecto: teclado en la lista y en las filas de
Cámara, Álbumes, Personas y Lugares, menús, foco al cerrar diálogos, `aria-sort`, el zoom de
la app. Va en sus propios pasos.

## 3B: la ventana de Finder

### Antes y después (3B)

| Hoja | Qué enseña |
| --- | --- |
| [14-ventana](antes-despues/14-ventana.png) | La ventana: la barra de herramientas es la de título, iconos, barra de estado |
| [15-seleccion](antes-despues/15-seleccion.png) | La selección, en la barra de estado de abajo |
| [16-seleccion-900](antes-despues/16-seleccion-900.png) | La selección a 900 px (antes, la fila de acciones pasaba a dos líneas) |
| [17-menu-contextual](antes-despues/17-menu-contextual.png) | El menú de una fila, con iconos |
| [18-ventana-estrecha](antes-despues/18-ventana-estrecha.png) | La ventana por defecto al 200 % (550 px) |
| [19-cajon](antes-despues/19-cajon.png) | Al 200 %: antes, la barra lateral en iconos iguales; ahora, un cajón con nombres |
| [20-raiz-oscuro](antes-despues/20-raiz-oscuro.png) | La raíz, en oscuro |

La línea base del arnés tiene ahora 114 capturas (99 de antes, todas cambiadas, y 15
nuevas): Windows y Linux (`03-raiz-windows`, `03-raiz-linux`, `06-seleccion-windows`,
`60-ventana-estrecha-550-linux`…), la selección a 900 px, la ventana estrecha con el cajón
(`60-ventana-estrecha-*`), el menú de una fila con Mayús+F10 (`61-menu-fila-teclado`), el ⋯
de la barra de estado (`62-seleccion-mas`) y Cámara con el teclado (`63-camara-teclado`).
Una segunda ejecución da 114 de 114 iguales.

### Qué ha cambiado (3B)

**Una sola barra arriba.** Fuera la barra superior (la marca, «Conectado», ⇅ y ⚙). La fila
de la barra de herramientas del contenido tiene ‹ › (atrás y adelante, ⌘[ ⌘], como Finder;
⌘↑ sigue subiendo a la carpeta de arriba), la ruta con la vista como título de 20 px (las
carpetas de arriba, pequeñas; si no caben, se pliegan en un «…» con menú, así el título
nunca se corta), el segmentado Lista/Mapa en Lugares, «Subir» (un botón sin borde, con
«Nueva carpeta…» ⇧⌘N en su menú), Recargar, el buscador con su ámbito y el botón de
Actividad. La cabecera de Actividad va en la misma fila. En macOS esa fila es también la
barra de título: `titleBarStyle: "Overlay"` y `hiddenTitle` en `tauri.conf.json`, los
semáforos sobre la franja de arriba de la barra lateral (`trafficLightPosition` 20, 28) y
`data-tauri-drag-region` en lo que no coge el clic (la barra, la franja, la cabecera de
Actividad, el fondo de un diálogo y la fila de arriba del visor): arrastra la ventana y el
doble clic la amplía (Tauri llama a `internal_toggle_maximize`, que en macOS es el zoom de
la ventana; no mira el ajuste del sistema «al hacer doble clic en la barra de título»).

**Dónde ha ido cada cosa.** La sesión ya no tiene chip: conectado es lo normal; sin sesión o
con la sesión caducada lo dice el pie de la barra lateral (y lo abre), y quién está
conectado, Ajustes › Sesión y el título de la cuota. Ajustes: un botón ⚙ junto a la cuota,
al pie de la barra lateral, y ⌘, (Ctrl+, fuera del Mac). Actividad: su botón, al final de la
barra (⌥⌘L, como «Mostrar descargas» de Safari; Ctrl+Alt+L fuera del Mac). «Nueva carpeta»: en el menú de «Subir», en el del fondo de la lista y ⇧⌘N.
Lo que solo tienen algunas vistas va en una barra debajo: Canciones/Álbumes/Carpetas y
«Reproducir» en Música, «Reproducir» en una carpeta con canciones, «Ver como pase» en un
grupo de fotos, las reglas de la Papelera y «Vaciar papelera».

**Iconos en lugar de emoji y glifos** (Lucide, 67, en `src/icons.ts`; ver
`THIRD_PARTY_NOTICES.md`): carpetas en el acento; tipos de archivo en gris (foto, vídeo,
audio, PDF y documentos, comprimido, imagen de disco, genérico); «Incompleto» en ámbar y
«En partes» en gris, con su icono y en palabras (antes «incompleto» y «trozos» tras un
🧩); Cámara, los años, álbumes, momentos, lugares y personas; los menús (una columna de
iconos, como los de macOS 26); la barra (‹ › ↻ lupa ⇧ ⋯), el reproductor, el visor, el
pase, los avisos y los estados vacíos. Las miniaturas de fotos y vídeos siguen donde las
hay. Los iconos son `aria-hidden`; cada fila dice su tipo en texto para el lector de
pantalla («, carpeta», «, foto», «, álbum»…).

**La selección, abajo.** Una barra de estado de 36 px: lo que tiene la vista («3 carpetas ·
61 archivos») o, con una selección, «5 seleccionados de 64 · 7,6 GB» con Descargar, Mover
a…, la papelera (un botón normal: se deshace; mejora rápida 11) y ⋯ con Renombrar…,
Compartir enlace…, Copiar a… y Añadir a la barra lateral. En Papelera, Restaurar y Borrar
para siempre; en Enlaces, Copiar enlace y Dejar de compartir. Siempre en una fila: en
estrecho los botones se quedan en su icono y el texto cede (antes, a 900 px, la fila de
acciones pasaba a dos líneas). Los avisos salen encima de ella.

**La lista con el teclado.** Es un `grid` multiselección con el nombre de la vista y una
sola parada de Tab: la fila del cursor. ↑ ↓ mueven el foco y la selección (con ⇧, la
amplían), Inicio/Fin y Re Pág/Av Pág también; Intro y ⌘↓ abren la fila con el foco,
Espacio la previsualiza. Las filas que no se seleccionan (los años de Cámara, los álbumes
y carpetas de Música, Personas, Lugares en lista) están en el mismo recorrido y se abren con
Intro (bloqueante 2). Mayús+F10 o la tecla de menú abren el menú de la fila con el foco en
su primera orden, y al cerrarlo vuelve a la fila; con la barra de estado, Renombrar, Mover
a…, Copiar a… y Compartir tienen además un camino sin menú (bloqueante 1). La casilla y
las acciones de cada fila se pueden pulsar, pero no son paradas de Tab. El anillo de la fila
va por dentro del bloque (blanco y a 1 px del borde sobre el acento). De paso: el menú de
«Subir» y los ⋯ siguen el patrón de botón de menú (`aria-expanded`, el foco entra al
abrirlo con el teclado, ↑ ↓ Inicio Fin, Tab y Esc lo cierran y el foco vuelve al botón),
`aria-sort` en la columna ordenada, la vista como `h1`, el título del documento con la
vista, los diálogos devuelven el foco a lo que lo tenía y Espacio sobre un botón del visor
lo pulsa.

**Ventanas estrechas y zoom.** Por debajo de 760 px (la ventana por defecto al 200 % son
550×360) la barra lateral es un cajón con sus nombres, que se abre con el botón de la
izquierda de la barra de herramientas: tapa el contenido con un velo, el foco entra en el
lugar actual, el resto de la ventana queda inerte, y Esc, un clic fuera o abrir un lugar lo
cierran (el foco vuelve al botón). La barra se adapta, en este orden: el buscador se
estrecha (hasta 104 px), «Subir» se queda en su icono, la ruta se pliega en «…» y solo en lo
más estrecho (la ventana mínima al 200 %) el buscador baja a 80 px y «Subir» pierde su
flecha; › solo sale si hay adónde ir. Recargar se queda siempre. Las columnas y estos pasos
van por el ancho que mide `main.ts` (`observeWidthSteps`, un atributo `data-below`), no por
*container queries*: con el zoom de WKWebView no se aplicaban (ver abajo). ⌘+, ⌘− y ⌘0 amplían (`zoomHotkeysEnabled`; en macOS y Linux con el
permiso `core:webview:allow-set-webview-zoom`, en Windows el del propio WebView2; Tauri no
recuerda el nivel al volver a abrir). La escala de letra está en `rem`.

### La ventana en cada sistema

| | macOS | Windows y Linux |
| --- | --- | --- |
| Barra de título | La de herramientas (Overlay, título oculto) | La del sistema, encima; la de herramientas, debajo |
| Semáforos | Sobre la franja de 52 px de arriba de la barra lateral; en el cajón, la barra de herramientas empieza después (menos sitio cuanto más zoom: no crecen con él) | — (la franja queda, como en el prototipo con `?plataforma=linux`) |
| Arrastrar y doble clic | En la barra, la franja, la cabecera de Actividad, el fondo de un diálogo y el visor | Los del sistema, en su barra |
| Barra lateral | Sólida (ver abajo) | Sólida |
| Atajos que se muestran | ⌘ ⌥ ⇧ | Ctrl, Alt, Mayús; atrás y adelante también con Alt+← → |

**Translucidez: no.** La barra lateral translúcida de macOS pide los efectos de ventana de
Tauri (`windowEffects`), que exigen una ventana transparente, y en macOS eso exige
`macOSPrivateApi` y la característica `macos-private-api` del crate de Tauri. Es de
compilación: la CLI de Tauri la añade o la quita del `Cargo.toml` según la configuración
de cada plataforma, así que un ajuste solo para macOS haría bailar el `Cargo.toml` entre
sistemas; y con la vista web transparente cada superficie (diálogos, visor, Actividad,
menús) tiene que pintar su fondo o se ve el escritorio, sin poder comprobarlo en el arnés.
La barra lateral queda sólida y tintada (`--ui-surface-sidebar`) en todas las plataformas.

### Accesibilidad (3B)

| | 3A | 3B |
| --- | --- | --- |
| Comprobaciones de `a11y.mjs` que pasan | 101 de 136 | 124 de 136 (ninguna empeora) |
| axe en claro (44 pantallas y diálogos) | 2 violaciones (campo de Renombrar sin nombre, «Mover a…» como `listbox` de botones) | 0 |
| axe en oscuro (16 pantallas y estados) | 0 | 0 |
| Paradas de Tab hasta dar la vuelta en la raíz | 64 | 14 |
| Paradas de Tab dentro de «Viajes» (64 filas) | 200 | 5 (las 4 cabeceras de orden y la fila) |
| Objetivos (2.5.8) | 8 de 8 pantallas | 8 de 8 |

Pasan ahora los dos bloqueantes (`filas-virtuales`: Cámara, Álbumes, Carpetas de música,
Personas y Lugares se abren con ↓ e Intro; `acciones-sin-menu`), el zoom (`zoom-permitido`;
el reflujo a 640, 550 y 450 px ya pasaba y sigue pasando, ahora con el cajón con nombres),
`fila-seleccionada-expuesta`, `intro-con-foco-en-boton`, `foco-tras-ruta`, los dos del
visor, los cuatro del menú de «Subir», `aria-sort`, `sin-emoji-en-nombres`,
`acciones-con-contexto`, `encabezado-de-la-carpeta` y tres de los diálogos. Siguen fallando:
`lista-una-parada` (5 paradas: las cabeceras de orden), las etiquetas y errores de «Nueva
carpeta» y «Renombrar», el árbol de «Mover a…», el botón del aviso (14 Tabs, antes 64), la
duración de los avisos y las dos excepciones de contraste a propósito (pista de las barras
y fondo del segmentado).

### Tras la prueba en la app (7 dic 2026)

Lo que la app real (WKWebView en macOS 27) hizo distinto del arnés, y cómo queda:

- **Semáforos**: con `y` 24 su centro quedaba a 21,7 pt del borde, por encima del título de
  la barra (≈ 26). `trafficLightPosition` pasa a 20, 28 (centro ≈ 25,7). El arnés los dibuja
  donde los pone la `y` de `tauri.conf.json` (`capture.mjs`).
- **Actividad pasa a ⌥⌘L** (Ctrl+Alt+L): en WKWebView el script de zoom de Tauri tomaba ⌥⌘0
  por «tamaño real». Funciona también con el foco en un campo, como ⌘, y ⌘F.
- **Columnas y barra sin *container queries***: con el zoom de la vista (⌘+), WebKit medía el
  contenedor como al 100 % y a 160 % seguían «Fecha» y «Añadido» con el nombre cortado.
  `main.ts` mide la lista y el contenido en px de CSS (`clientWidth`, con un
  `ResizeObserver`) y pone `data-below="880 720 …"`; el CSS va por ese atributo, con los
  mismos umbrales. La barra deja Recargar siempre (antes se iba con Actividad acoplada a
  1100 px).
- **Diálogos**: el foco entraba en el primer campo de texto, en Ajustes «Límite de subida»,
  muy abajo. Ahora va a lo que el diálogo marca (`data-initial-focus`: el título de Ajustes)
  o a su primer control; Esc cierra desde cualquier control (en la fase de captura, también
  si el sistema la pasa como otra tecla) y el foco vuelve a quien lo abrió.
- **Barra de menús en español** (macOS; `src-tauri/src/app_menu.rs`): Cúmulo (Acerca de,
  Ajustes… ⌘,, Servicios, Ocultar, Salir ⌘Q por `terminate:`, el camino de siempre), Edición
  (lo que deja copiar y pegar en los campos), Visualización (Mostrar/Ocultar barra lateral
  ⌃⌘S, Mostrar/Ocultar Actividad ⌥⌘L, Ampliar, Reducir, Tamaño real, pantalla completa
  ⌃⌘F), Ventana (Cerrar ⌘W, Minimizar ⌘M, Zoom, Traer todo al frente) y Ayuda (el
  repositorio). Las órdenes que son de la app llegan al front como evento `menu`. En
  WKWebView una tecla llega antes a la página y solo pasa al menú si la página no la toma:
  el front toma las suyas (⌘, ⌥⌘L, y ⌘+ ⌘− ⌘0 para el zoom de Tauri) y deja al menú ⌃⌘S y
  ⌃⌘F (antes ⌃⌘F era el ⌘F del buscador). Ocultar la barra lateral en ancho la deja en
  cajón (se recuerda). `Info.plist` declara el español (`CFBundleDevelopmentRegion`,
  `CFBundleLocalizations`) para que lo que pone el sistema (Servicios, «Salir de pantalla
  completa», los diálogos nativos) salga en español.

### Lo que no se ve en el arnés

El arnés dibuja la vista web, no la ventana: los semáforos se simulan como en el prototipo
(capa del arnés, no de la app) y Windows y Linux se imitan con el agente de usuario. Lo que
hay que mirar en `tauri dev` está en `PENDING_TESTS.md` §38 (fase 3B).

### Lo que queda (fase 4)

- La cuadrícula de fotos (Cámara, momentos abiertos, Lugares, Personas) con su raíl de años y
  el deslizador de tamaño, y con ella el segmentado Lista/Galería de la barra.
- Personas con caras (falta saber si O2 da una portada por persona).
- Música por etiquetas (# · Título · Artista · Álbum · Duración, Artistas) y el reproductor a
  lo ancho de la ventana.
- Lo que sigue fallando en `a11y.mjs` (arriba) y una pasada con VoiceOver en la app real.
- Recordar el nivel de zoom (Tauri no lo guarda).

## Cómo rehacer las hojas

```sh
# <antes>: la línea base anterior; <después>: capturas con el cambio
node design/fase3/herramientas/antes-despues.mjs <antes> <después> [--paso 3a|3b]
```

Las de 3B se hicieron con la línea base de 3A más `06-seleccion-550` y
`06-seleccion-900` de la app de 3A (capturadas con `--width`) como «antes». La herramienta
mide cada hoja en una ventana mayor que ella y la recorta (al cambiar el tamaño de la
ventana justo antes de la captura, Chrome repetía la parte de arriba debajo: las hojas de
3A se rehicieron por eso, con las mismas capturas).
