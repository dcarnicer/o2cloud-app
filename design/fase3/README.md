# Fase 3 del rediseño: el aspecto del prototipo en la app

La fase 3 lleva a la app de verdad lo que se aprobó en el [prototipo](../prototipo/README.md)
(«Finder de hoy»). Va en dos pasos:

- **3A** (este): colores, tipos, espacios y controles del prototipo en claro y en oscuro, la
  lista de archivos como la del prototipo y la prioridad de columnas. No cambia lo que hace
  la app ni dónde están las cosas.
- **3B** (el siguiente): la barra de título unificada con los semáforos, iconos en lugar de
  emoji en filas y menús, la barra lateral como cajón en ventanas estrechas.

## Antes y después

Una hoja por pantalla, la captura del arnés de antes a la izquierda y la de ahora a la
derecha (1280×800 salvo la de 900 px; mismos datos inventados).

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

## Lo que queda para 3B

- Barra de título unificada con los semáforos de macOS dentro de la barra lateral (sin la
  barra superior de ahora) y la barra lateral translúcida.
- Iconos de Lucide en lugar de emoji y glifos en filas, menús y botones (📁, 🖼, ⚙, ↻, ‹, ▶…).
- La barra lateral como cajón con nombres cuando la ventana es estrecha o con zoom.
- La selección y sus acciones en una barra de estado abajo, como en el prototipo (hoy, en
  ventanas estrechas, la fila de acciones pasa a una segunda línea al seleccionar).

## Cómo rehacer las hojas

```sh
# <antes>: la línea base anterior; <después>: capturas con el cambio
node design/fase3/herramientas/antes-despues.mjs <antes> <después>
```
