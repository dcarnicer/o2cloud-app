# Accesibilidad de O2 Cloud: diagnóstico antes del rediseño

**Norma:** WCAG 2.1 AA (y 2.5.8 de WCAG 2.2 como referencia para el tamaño de los objetivos) · **Fecha:** 2026-12-07 · **App:** 0.5.6, rama `cli-v2-ux`

**Método.** Todo se hizo sobre el front compilado en Chrome headless (158) con el IPC de Tauri simulado y los datos inventados del arnés (`scripts/ui-harness/`), sin abrir la app real:

- **axe-core 4.14** (`wcag2a`, `wcag2aa`, `wcag21aa`): en claro, de la línea base (`axe.json`); en oscuro y en estados que la línea base no cubre (menú con foco, insignia, arrastrar), nuevos (`axe-oscuro.json` y `a11y.json`).
- **Recorridos con el teclado y mediciones** con `scripts/ui-harness/a11y.mjs`, un guion nuevo que se puede volver a ejecutar. Hace 20 comprobaciones con 130 afirmaciones: hoy salen 54 «ok» y 76 «fallo». Los resultados están en `a11y.json` y las capturas de apoyo en `accesibilidad/`. Roles, nombres y estados salen del árbol de accesibilidad de Chrome (CDP). El indicador de foco se mide en píxeles: el mismo elemento con foco y sin foco.
- **Inspección** de `src/main.ts`, `src/styles.css`, `index.html` y `src-tauri/tauri.conf.json`.

**No verificado:**

- Lectores de pantalla reales: VoiceOver con WKWebView, NVDA o Narrador con WebView2 y Orca con WebKitGTK.
- Los diálogos nativos (hojas de macOS), que el arnés no dibuja.
- El aspecto exacto de WKWebView.

Lo que aquí se dice que «anuncia» un lector es lo que Chrome expone. Antes de dar por bueno el rediseño, conviene una pasada con VoiceOver.

---

## 1. Resumen

**Nivel global: no cumple WCAG 2.1 AA.** Lo que axe mide sale casi limpio: en oscuro, las pantallas principales no tienen ninguna violación, y en claro quedan el contraste y dos fallos de semántica. La base es correcta:

- `lang="es"`.
- Diálogos con `aria-modal` y nombre, y Tab atrapado dentro.
- Avisos en una región viva, con `role=alert` para los errores.
- `prefers-reduced-motion` respetado.
- Botones de icono con `aria-label`.
- Reproductor con `aria-valuetext`.

Lo que falla es lo que axe no ve: **el modelo de teclado y la gestión del foco**. La lista de archivos no es un control de teclado y varias órdenes solo existen con el ratón. El foco se pierde a menudo y su indicador no llega a 3:1. La app tampoco se puede ampliar. La frase del README «the key views were checked with axe-core with no violations left» ya no es cierta: la línea base tiene violaciones de contraste en 20 pantallas, un campo sin etiqueta y un `listbox` sin opciones.

**Hallazgos: 25.** 2 bloqueantes, 7 de prioridad alta, 10 media y 6 baja.

Lo que bloquea o más pesa, por orden:

1. **Bloqueante: Renombrar, Mover a…, Copiar a… y Compartir enlace solo se abren con el clic derecho.** En macOS no hay ningún camino con el teclado (B1).
2. **Bloqueante: Cámara por años, los álbumes y carpetas de Música, Personas y Lugares en lista no se abren con el teclado.** Esas filas no tienen ningún control enfocable y las flechas las saltan (B2).
3. **Alta: la lista no es un control de teclado.** El foco no va a la fila, la selección no se expone y atravesar «Viajes» cuesta 197 Tabs. Intro abre la fila solo si el foco se ha perdido antes (A1).
4. **Alta: el foco se pierde (vuelve a `body`).** Pasa al navegar por la barra lateral o la ruta, al cerrar menús, al cerrar tres diálogos, el visor y el panel de transferencias, y al entrar en una carpeta dentro de «Mover a…» (A2).
5. **Alta: no se puede ampliar.** `zoomHotkeysEnabled` no está activado, el texto va de 10 a 13 px fijos y no hay otro modo de agrandarlo (A4).
6. **Alta: el indicador de foco no llega a 3:1 en ningún sitio** (2,4–2,9:1) y en la miga actual de la raíz no se ve (A3).
7. **Alta: contraste de texto.** En claro: «Conectado» 2,95:1, «incompleto» 2,71:1, «Ya en O2» 2,63:1, botones de peligro 4,12:1, metadatos de la fila seleccionada 3,89:1. En oscuro: el menú con foco 3,16:1 y su elemento peligroso 2,76:1 (A5).
8. **Alta: el panel de transferencias.** El primer botón está a 69 Tabs, el foco no entra al abrirlo y las barras de progreso no se exponen. El botón ⇅ no dice cuántas transferencias quedan (A6).
9. **Alta: los errores de los diálogos no se anuncian, y el campo de Renombrar no tiene nombre** (A7).

---

## 2. Hallazgos

Cada hallazgo lleva:

- su criterio WCAG y su severidad;
- dónde ocurre: pantalla, selector y captura de `capturas/` o `accesibilidad/`;
- cómo se verificó: el `id` de la comprobación de `a11y.mjs`, axe o la inspección del código;
- el arreglo que vale la pena hacer **ahora** en la interfaz actual, y el **requisito** que el rediseño debe cumplir.

### Bloqueantes

#### B1 · Renombrar, mover, copiar y compartir solo con el ratón
- **WCAG:** 2.1.1 Teclado (A).
- **Dónde:** cualquier carpeta, en el menú contextual (`#menu`, `selectionMenu()` y `onRowContextMenu()` en `main.ts`). Capturas `07-menu-contextual.png` y `accesibilidad/oscuro-menu-enfocado.png`.
- **Verificado:** `menu-contextual-teclado`. Con una fila seleccionada no hay ningún control visible, fuera del menú, que lleve a Renombrar, Mover a, Copiar a o Compartir. El menú solo se abre con el evento `contextmenu`. En Chrome lo dispara la tecla Menú, pero no Mayús+F10. En macOS, que es el destino principal, no hay tecla que lo abra. La barra de selección solo ofrece Descargar, Mover a la papelera y Deseleccionar.
- **Ahora:**
  - Un botón «Más acciones…» (⋯) en la barra de selección, y otro en cada fila, que abra `selectionMenu()` con el foco en su primer elemento.
  - Abrir el mismo menú con Mayús+F10 o la tecla Menú cuando la lista tenga el foco.
- **Rediseño:** toda orden del menú contextual tiene un camino con el teclado y sin él: una barra o un panel de acciones para la selección, más un menú de fila con botón. El menú contextual es un atajo, no el único camino.

#### B2 · Filas que solo se abren con doble clic
- **WCAG:** 2.1.1 Teclado (A).
- **Dónde:** Cámara por años (`13-camara-anos.png`), Música › Álbumes y Música › Carpetas (`25-`, `26-`), Personas (`21-`) y Lugares › Lista (`20-`). Momentos (tarjetas) y los marcadores del mapa sí funcionan.
- **Verificado:** `filas-virtuales`. En las 5 vistas, ↓ seguido de Intro no hace nada, porque `selectableKeys()` deja fuera las filas `virtual`. Esas filas no tienen casilla ni botón. En los álbumes y las carpetas de música solo hay «Reproducir X», que reproduce pero no abre.
- **Ahora:** incluir las filas virtuales en el cursor del teclado, de modo que ↑↓ e Intro las abran. Otra opción es poner su nombre dentro de un `<button>` o enlace.
- **Rediseño:** todas las filas, sean del tipo que sean, se recorren y se abren igual con el teclado.

### Alta

#### A1 · La lista de archivos no es un control de teclado
- **WCAG:** 2.1.1 (A), 2.4.3 Orden del foco (A), 2.4.7 Foco visible (AA) y 4.1.2 Nombre, función y valor (A).
- **Dónde:** `#file-list` (`renderRow`, `moveSelection` y `onKeyDown` en `main.ts`).
- **Verificado:** `lista-teclado` y `tab-lista`.
  - ↓ selecciona una fila, pero el foco no se mueve: sigue en `body` o en el control que lo tenía. La fila se expone como `row` sin nombre ni estado seleccionado, así que un lector de pantalla no anuncia nada.
  - Intro abre la fila elegida solo si el foco no está en un botón. Con el foco en «Recargar», ↓ elige «Lisboa 2024» e Intro pulsa «Recargar».
  - Atravesar las 64 filas de «Viajes» con Tab cuesta **197 pulsaciones**: casilla, Descargar y Mover a la papelera por fila.
  - La cabecera de la tabla es la parada n.º 31 y la primera fila, la n.º 35 (`tab-raiz`). Antes van 3 botones de la barra superior, 21 lugares de la barra lateral y la barra de herramientas. No hay atajo para saltarlos; solo los landmarks, que no sirven a quien usa solo el teclado.
- **Ahora:**
  - Que la fila del cursor reciba el foco (`tabindex` itinerante en `<tr>`, con `aria-selected`).
  - Que la casilla y las acciones de fila salgan del orden de Tab (`tabindex=-1`): se siguen pudiendo pulsar.
  - Que Intro y ⌘↓ abran la fila enfocada.
- **Rediseño:** ver la lista de archivos en §3.3 y §3.5: una sola parada de Tab, flechas dentro y el estado expuesto.

#### A2 · El foco se pierde y vuelve a `body`
- **WCAG:** 2.4.3 Orden del foco (A).
- **Dónde y verificado:**

  | Acción | Dónde queda el foco | Causa | Comprobación |
  | --- | --- | --- | --- |
  | Intro en un lugar de la barra lateral | `body` | `fillPlaces()` vuelve a crear los botones | `lista-teclado` › `foco-tras-navegar` |
  | Intro en una miga de la ruta | `body` | `renderPathbar()` vuelve a crear las migas | `foco-tras-ruta` |
  | Esc en el menú «Subir» | `body` | el menú no devuelve el foco | `menu-subir` |
  | Esc en «Nueva carpeta», «Renombrar» o «Mover a…» | `body` | `manageDialogFocus` guarda el foco después de que `createFolder`, `openRename` u `openMove` lo hayan llevado al campo, y lo devuelve a ese campo ya oculto | `dialogos` |
  | Intro en una carpeta dentro de «Mover a…» | `body` | `renderMoveTarget()` vacía la lista enfocada | `dialogos` |
  | Cerrar el visor | `body` | el que lo abrió era `body`: las filas no se enfocan | `lista-teclado` |
  | Esc en el panel de transferencias | `body` | `closeTransfers()` no devuelve el foco | `transferencias` |

  Sí funcionan: Ajustes (vuelve a ⚙) y el login (el foco entra).
- **Ahora:**
  - Guardar el que abrió un diálogo antes de mostrarlo, por ejemplo con un `focusin` que recuerde el último foco fuera de los `.modal`.
  - Al volver a dibujar la barra lateral o la ruta, enfocar el elemento equivalente o la lista.
  - Que Esc en el menú y en el panel devuelva el foco al botón que los abrió.
  - En «Mover a…», enfocar la primera subcarpeta o la ruta del diálogo.
- **Rediseño:** ver el foco en §3.2 y la navegación en §3.3. Ninguna acción deja el foco en `body`.

#### A3 · Indicador de foco por debajo de 3:1, e invisible en la ruta
- **WCAG:** 2.4.7 Foco visible (AA) y 1.4.11 Contraste no textual (AA).
- **Dónde:** la regla global `:focus-visible { outline: 2px solid color-mix(in srgb, var(--accent) 60%, transparent) }` en `styles.css`. Recortes en `accesibilidad/foco-*.png`.
- **Verificado:**
  - `tab-raiz` (píxeles): 24 de las 25 paradas medidas no tienen ni un perímetro de 1 px a ≥ 3:1. El máximo es 2,75:1, y en el buscador 2,3:1.
  - `contraste-no-texto`: el anillo da 2,75:1 sobre el panel, 2,65:1 sobre el fondo y 2,40:1 sobre la fila seleccionada. En oscuro, 2,81, 2,89 y 2,47:1.
  - En la raíz, la miga actual «O2 Cloud» no cambia nada al enfocarla: `.pathbar { overflow: hidden }` recorta el contorno.
  - Las casillas de las filas (2,75:1) y las cabeceras de orden tampoco llegan.
  - Sí llegan: los elementos de menú (fondo de acento), las tarjetas y el segmentado (contorno sólido), y las acciones de fila, que aparecen al enfocarlas.
- **Ahora:** `outline: 2px solid var(--accent)` sin la mezcla al 60 %, con `outline-offset: 2px`. Da 5,5:1 sobre blanco y 4,2:1 sobre la fila seleccionada en claro, y 5,5:1 y 4,3:1 en oscuro. En `.pathbar`, un contorno hacia dentro (`outline-offset: -2px`) o quitar el `overflow: hidden`.
- **Rediseño:** ver §3.2.

#### A4 · La app no se puede ampliar
- **WCAG:** 1.4.4 Cambio de tamaño del texto (AA). Para el rediseño, también 1.4.10 Reflow (AA).
- **Dónde:** `src-tauri/tauri.conf.json`: sin `zoomHotkeysEnabled`, que en Tauri 2 vale `false` por defecto, y sin menú «Ver». Ventana de 1100×720 y mínima de 900×600.
- **Verificado:** `zoom`.
  - Tamaños de letra en uso: 10 px (4 elementos), 11 px (17), 12 px (45) y 13 px (81). Son fijos en px.
  - Simulado el 200 % (640×400, 550×360 y 450×300 en CSS), ningún control se sale de la ventana. Pero:
    - por debajo de 760 px la barra lateral se queda **solo en iconos**: los 21 lugares, todas las carpetas con el mismo 📁 y nombres accesibles «📁» (`nombres` › `barra-estrecha-nombres`);
    - a 450×300 los nombres de archivo se ven al 6–7 % («L…», «P…») y el recuento al 4 %;
    - «Ver todas» del panel de transferencias queda cortado (`zoom-450x300-carpeta.png`).
  - Ajustes se puede desplazar a cualquier tamaño.
- **Ahora:** activar `zoomHotkeysEnabled: true`, o un menú Ver con ⌘+, ⌘− y ⌘0 que llame a `setZoom`, y recordar el nivel elegido. Comprobar la vista estrecha (§3.7): hoy esconde los nombres.
- **Rediseño:** ver §3.7.

#### A5 · Contraste de texto insuficiente
- **WCAG:** 1.4.3 Contraste mínimo (AA).
- **Verificado:** con axe, en claro (`axe.json`) y en oscuro (`axe-oscuro.json`); el detalle, en la tabla de contraste de esta sección. Lo más visible:
  - En claro: la insignia «Conectado» de la barra superior (2,95:1, en todas las pantallas) y el subtítulo y las migas (4,42:1).
  - En oscuro: el elemento de menú enfocado o bajo el ratón, porque `.menu-item:focus-visible` pinta `#fff` en vez de `--on-accent`.
- **Ahora:**
  - `--muted` claro a `#5b6779` (5,3:1 sobre el fondo y 4,7:1 sobre la fila seleccionada) o a `#475569`.
  - El texto de éxito de la insignia a `#166534` (6,4:1) y el aviso a `#92400e` (6,1:1).
  - El texto de peligro en claro a `#b91c1c` (5,5:1).
  - En oscuro, `color: var(--on-accent)` para el menú con foco, el overlay de arrastrar y la insignia de ⇅, y un `--on-danger` oscuro (`#0b1020` sobre `#f87171` da 6,8:1).
- **Rediseño:** ver §3.1.

#### A6 · Panel de transferencias: lejos, sin semántica de progreso y sin contexto
- **WCAG:** 2.4.3 (A), 4.1.2 (A), 2.4.6 Encabezados y etiquetas (AA) y 1.3.1 Información y relaciones (A).
- **Dónde:** `#transfers-btn` y `#transfers-popover` (`createQueueRow` y `updateQueueRow`). Capturas `30-transferencias*.png` y `accesibilidad/transferencias.png`.
- **Verificado:** `transferencias`.
  - Al abrir con Intro el foco se queda en ⇅. El panel está al final del documento: **69 Tabs** hasta su primer botón.
  - Esc lo cierra y deja el foco en `body`.
  - Las 11 barras no tienen `role=progressbar` ni valores, así que el progreso no existe para un lector de pantalla.
  - El botón se llama «Transferencias» aunque muestra «8».
  - Hay botones repetidos sin decir de qué archivo: «Quitar» ×6, «Cancelar» ×2 y «Reintentar» ×2.
  - La dirección solo la da una flecha (↑/↓) pegada al nombre.
  - Los errores se cortan con «…» y el texto completo solo está en `title` (al pasar el ratón): «No se ha podido descar…», «O2 no acepta el arc…».
- **Ahora:**
  - Al abrir, foco al panel (o a su primer botón); al cerrar, devolverlo a ⇅.
  - `role="progressbar"` con `aria-valuenow` y `aria-valuetext` («4,3 de 9,6 GB, quedan 8 min»).
  - `aria-label` del botón con la cuenta («Transferencias, 8 pendientes»).
  - Nombres de botón como «Quitar IMG_4131.MOV».
  - Mensajes de error que se puedan desplegar.
- **Rediseño:** ver transferencias en §3.6.

#### A7 · Errores de formulario no anunciados y campo sin nombre
- **WCAG:** 3.3.1 Identificación de errores (A), 4.1.3 Mensajes de estado (AA), 4.1.2 (A) y 3.3.2 Etiquetas o instrucciones (A).
- **Dónde:** `#folder-error`, `#rename-error`, `#move-error`, `#share-error`, `#trash-error` y `#login-status`; `#rename-name` (`40-modal-renombrar.png`).
- **Verificado:**
  - `dialogos`: «Escribe un nombre.» y «El nombre no puede llevar «/».» aparecen sin región viva, sin `aria-describedby` y sin `aria-invalid`.
  - axe (`label`, crítico) y `dialogos`: el campo de Renombrar no tiene nombre accesible.
  - El de «Nueva carpeta» solo tiene el texto de ejemplo, que desaparece al escribir.
- **Ahora:**
  - `role="alert"` (o `aria-live="assertive"`) en los contenedores de error.
  - `aria-invalid` y `aria-describedby` en el campo.
  - `aria-labelledby` del campo apuntando al texto «Nombre» o al título del diálogo.
- **Rediseño:** todo campo tiene una etiqueta visible y persistente. Los errores van junto al campo, se anuncian y se asocian a él.

### Media

#### M1 · Menús «Subir» y contextual: foco, estado y teclas
- **WCAG:** 2.4.3 (A), 4.1.2 (A) y 2.1.1 (A).
- **Verificado:** `menu-subir` e inspección de `showMenu()` y `moveMenuFocus()`.
  - Al abrirse, el foco no entra.
  - `#upload-btn` tiene `aria-haspopup`, pero no `aria-expanded`.
  - Esc lo cierra y deja el foco en `body`.
  - Inicio y Fin no funcionan.
  - ↑ con el menú recién abierto va al **penúltimo** elemento: con el índice −1, el cálculo da `n−2`.
  - Todos los elementos son paradas de Tab, y el menú solo se cierra con el ratón, al hacer scroll o cuando la ventana pierde el foco.
  - Al abrirlo con el ratón, el foco se queda en `body`.
  - Los atajos van pegados al nombre: «Mover a la papelera⌘⌫», «Descargar…↩».
- **Ahora:**
  - Foco al primer elemento al abrir (al último con ↑).
  - `aria-expanded` en el botón que lo abre.
  - Esc y Tab cierran y devuelven el foco al botón que lo abrió.
  - Inicio y Fin.
  - Elementos con `tabindex=-1`.
  - El atajo en un `<span aria-hidden>` y en `aria-keyshortcuts`.
- **Rediseño:** ver menús en §3.3.

#### M2 · «Mover a…»: `listbox` hecho de botones
- **WCAG:** 4.1.2 (A).
- **Dónde:** `#move-list` (`41-modal-mover.png`).
- **Verificado:** axe (`aria-required-children`, crítico) y `dialogos`: un lector anuncia «cuadro de lista» y luego botones «📁 Casa».
- **Ahora:** quitar `role="listbox"` (o usar `<ul>` con botones), y `aria-hidden` en el emoji.
- **Rediseño:** un árbol (`role=tree`) o una lista de botones con la ruta como `nav`, con el foco gestionado al entrar o salir de una carpeta.

#### M3 · Visor: Espacio en un botón cierra el visor
- **WCAG:** 2.1.1 (A).
- **Dónde:** `viewerKey()` (`15-vista-previa-foto.png`).
- **Verificado:** `lista-teclado` › `visor-espacio-en-boton`. Con el foco en «Descargar», Espacio cierra el visor sin descargar; Intro sí funciona. Además, al cerrar, el foco vuelve a `body` (A2).
- **Ahora:** que Espacio cierre el visor solo si el foco no está en un botón, igual que ya hace el pase de fotos.
- **Rediseño:** los atajos de una sola tecla nunca anulan la activación del control que tiene el foco.

#### M4 · Bordes y estados por debajo de 3:1
- **WCAG:** 1.4.11 Contraste no textual (AA).
- **Verificado:** `contraste-no-texto` y `contraste-no-texto-oscuro`.
  - Borde de los campos (`.text-input`, Ajustes): 1,48:1 en claro y 1,69:1 en oscuro.
  - Borde del buscador: 1,15:1 y 1,33:1.
  - Pista de las barras de progreso: 1,05:1 y 1,03:1.
  - Segmentado: la opción elegida frente a la otra, 1,05:1 y 1,03:1 de fondo; solo cambian el peso y el tono del texto.
  - La cuota sí llega: 5,3:1 y 5,7:1.
- **Ahora:**
  - `--border-strong` de los campos a `#7c8799` o más oscuro (3,6:1 sobre blanco, 3,4:1 sobre el fondo), y su equivalente en oscuro (`#6b7a96`, 4,0:1).
  - Un borde de 1 px con ese token en las pistas de progreso.
  - La opción elegida del segmentado con el fondo de acento o un borde a ≥ 3:1.
- **Rediseño:** ver §3.1.

#### M5 · Columnas ordenables sin `aria-sort`
- **WCAG:** 1.3.1 (A) y 4.1.2 (A).
- **Verificado:** `orden-columnas`. Ningún `th` tiene `aria-sort`. El botón se anuncia «NOMBRE ▲»: la flecha es un `::after`, y Chrome expone el texto en mayúsculas por `text-transform`.
- **Ahora:** `aria-sort="ascending|descending"` en el `th` ordenado, y la flecha como `aria-hidden` (en un `<span>`, no en el `::after`).
- **Rediseño:** las cabeceras exponen el orden con `aria-sort`, y su nombre es el de la columna.

#### M6 · Nombres con emoji y acciones repetidas sin contexto
- **WCAG:** 2.4.6 Encabezados y etiquetas (AA) y 1.1.1 Contenido no textual (A).
- **Verificado:** `nombres`.
  - 22 nombres llevan emoji. La barra lateral se anuncia «📁 Viajes», «✨ Momentos», «📍 Lugares»…, que VoiceOver lee como «carpeta de archivos Viajes», «destellos Momentos», «chincheta redonda Lugares». También «▶ Reproducir».
  - Botones repetidos sin el nombre del archivo: «Descargar» ×62, «Mover a la papelera» ×65 y «Reproducir» ×4.
  - El icono de la fila (🖼️, 🎬, 🧩…) se lee dentro de la celda del nombre.
- **Ahora:**
  - `aria-hidden="true"` en `.place-icon`, `.row-icon` y los iconos de cola, del menú y de las filas de Mover y Papelera.
  - `aria-label` de las acciones con el archivo: «Descargar IMG_2045.jpg».
- **Rediseño:** los iconos son decorativos y el tipo de elemento va como texto. Las acciones dicen sobre qué actúan.

#### M7 · Avisos breves y botón lejano
- **WCAG:** 2.2.1 Tiempo ajustable (A) y 2.1.1 (A).
- **Verificado:** `avisos`.
  - Un aviso de éxito y uno de error (el de la búsqueda de una letra) duran 5,3 s.
  - No se pausan al pasar el ratón: el contenedor tiene `pointer-events: none`.
  - El botón del aviso «hay una versión nueva» está a **71 Tabs**, aunque ese aviso sí se queda.
  - Bien: el contenedor es `role=status` y `aria-live=polite`, y los errores llevan `role=alert`.
- **Ahora:** al menos 10 s para los avisos de información y éxito, y los errores hasta que se cierren. Pausa al pasar el ratón o al enfocar.
- **Rediseño:** ver §3.6.

#### M8 · Cambios de estado sin anunciar
- **WCAG:** 4.1.3 Mensajes de estado (AA).
- **Verificado:** `transferencias` › `regiones-vivas`. Solo hay cuatro regiones vivas: avisos, título del reproductor, pie del pase y estado del visor. No se anuncian:
  - «Cargando…» (`#loading-state`);
  - la carpeta abierta y su recuento (`#folder-subtitle`, «3 carpetas · 61 archivos»);
  - los resultados de una búsqueda o del filtro, ni «sin resultados»;
  - el recuento de la selección (`#selection-text`).
- **Ahora:** una región viva oculta (`.sr-only`, `aria-live=polite`) que diga «Viajes: 64 elementos», «12 resultados para «factura»» o «3 seleccionados».
- **Rediseño:** ver §3.6.

#### M9 · Ajustes empieza a mitad de diálogo
- **WCAG:** 2.4.3 (A).
- **Verificado:** `dialogos` › `ajustes-foco-inicial`. El foco entra en «Límite de subida», el primer `input` que no es casilla, en la segunda sección. El diálogo se desplaza y salta la primera sección (`zoom-450x300-ajustes.png`).
- **Ahora:** en Ajustes, foco al título (`tabindex=-1`) o al botón de cerrar.
- **Rediseño:** al abrir un diálogo, el foco va a su primer control o a su título, nunca a mitad.

#### M10 · Colores forzados (contraste alto de Windows)
- **WCAG:** 2.4.7 (AA), 1.4.11 (AA) y 1.4.1 Uso del color (A).
- **Verificado:** `colores-forzados` (`accesibilidad/forzados-menu.png` y `forzados-seleccion.png`).
  - El elemento de menú con foco no se distingue: `outline: 0` y un fondo que desaparece.
  - La fila seleccionada (solo la casilla la marca), el lugar activo (solo el peso de la letra) y la opción del segmentado se ven igual que los demás.
- **Ahora:** en `@media (forced-colors: active)`, `outline: 2px solid Highlight` en los elementos de menú, y `Highlight`/`HighlightText` en las filas seleccionadas y el lugar activo.
- **Rediseño:** ver §3.2.

### Baja

#### L1 · Estructura y orientación
- **WCAG:** 1.3.1 (A), 2.4.6 (AA) y 2.4.2 Titulado de páginas (A).
- **Verificado:** `nombres` e inspección.
  - `<aside>` (complementary) está dentro de `<main>`.
  - Ningún encabezado dice dónde se está: «Viajes» es un botón de la ruta, y solo hay `h1` «O2 Cloud» y los `h2` de la barra lateral.
  - La miga actual no tiene `aria-current`.
  - El `<title>` es siempre «O2 Cloud».
  - Los títulos de sección se exponen en mayúsculas («UBICACIONES») por `text-transform`.
- **Ahora:** sacar `aside` de `main`, añadir un `h2` (puede ser `.sr-only`) con la carpeta actual y `aria-current="location"` en la última miga.
- **Rediseño:** ver §3.5.

#### L2 · Objetivos pequeños
- **WCAG:** 2.5.8 Tamaño del objetivo (AA en WCAG 2.2; no exigible en 2.1).
- **Verificado:** `objetivos`. Casi todo pasa por la excepción de espaciado. Los objetivos de menos de 24 px son:
  - las casillas de las filas y «Seleccionar todo», de 15×15 (la de «Seleccionar todo» choca con la de la primera fila);
  - los botones de orden, de 16 px de alto;
  - los enlaces del panel de transferencias (Cancelar, Quitar, Reintentar, Reparar, Pausar) y de Fotos (Todo, Seleccionar pendientes), de 16–17 px de alto.
- **Rediseño:** ver §3.4.

#### L3 · «Nueva carpeta» sin etiqueta visible
- **WCAG:** 3.3.2 (A).
- **Dónde:** `#folder-name`, que solo tiene texto de ejemplo.
- **Ahora y rediseño:** una etiqueta «Nombre» visible. Ver también A7.

#### L4 · Textos de Leaflet en inglés
- **WCAG:** 3.1.2 Idioma de las partes (AA).
- **Dónde:** controles de zoom del mapa, «Zoom in» y «Zoom out» (`19-lugares-mapa.png`).
- **Ahora:** `L.control.zoom({ zoomInTitle: "Acercar", zoomOutTitle: "Alejar" })`.

#### L5 · Selección marcada solo con un tinte
- **WCAG:** 1.4.11 (AA). No es exigible porque la casilla da el estado.
- **Verificado:** `contraste-no-texto`. La fila seleccionada frente a una normal da 1,30:1 en claro y 1,28:1 en oscuro. El separador «›» de la ruta, decorativo, da 1,38:1 y 1,83:1.
- **Rediseño:** la selección lleva además un indicador ≥ 3:1. Ver §3.1.

#### L6 · Bloques que saltar
- **WCAG:** 2.4.1 Evitar bloques (A). Se cumple con los landmarks (`banner`, `main`, tres `navigation`, ruta).
- **Verificado:** `tab-raiz`. Para quien usa solo el teclado hay 34 paradas antes de la primera fila.
- **Rediseño:** ver §3.3: F6 y una parada por región.

### Lo que ya cumple (verificado)

- **Página y diálogos:**
  - `lang="es"`.
  - Diálogos con `role=dialog`, `aria-modal` y nombre por `aria-labelledby`, y Tab atrapado (`dialogos` › `nueva-tab-atrapado`).
  - El login recibe el foco al arrancar sin sesión.
  - Ajustes devuelve el foco a ⚙.
  - Los campos de Ajustes y de Fotos tienen nombre.
- **Avisos:** van en región viva, con los errores en `role=alert`. Los que tienen botón no caducan.
- **Barra lateral y botones:** la barra lateral marca el lugar activo con `aria-current="page"`. Los botones de icono de la barra superior, el visor, el pase y el reproductor tienen `aria-label`, y el segmentado usa `aria-pressed`.
- **Mapa:** los marcadores son enfocables, `role=button`, con nombre («Abrir Lisboa: 96 fotos») y se abren con Intro o Espacio.
- **Movimiento y audio:**
  - `prefers-reduced-motion`: ninguna animación infinita queda en marcha (`movimiento-reducido`).
  - El pase tiene pausa y silencio (2.2.2, 1.4.2).
- **Espaciado y oscuro:**
  - Con el espaciado de texto de 1.4.12 no se corta ningún control.
  - axe en oscuro no encuentra nada en la raíz, la selección, Ajustes, Papelera, Enlaces, Compartir, Fotos, el reproductor ni Momentos.
- **Confirmaciones:** las destructivas son hojas nativas del sistema, accesibles por el SO.

### Tabla de contraste

**Texto (1.4.3, mínimo 4,5:1).** Fuente: axe (`axe.json`, `axe-oscuro.json`) y cálculo a partir de los tokens.

| Elemento | Selector | Claro | Oscuro |
| --- | --- | --- | --- |
| «Conectado» | `#session-text` (`.badge.online`) | #16a34a / #e8f6ed **2,95** ✗ | ✓ |
| «Sin sesión» | `#session-text` (`.badge.offline`) | #dc2626 / #fceeee **4,27** ✗ | ✓ |
| Subtítulo y migas no actuales | `#folder-subtitle`, `.crumb` | #64748b / #f4f7fb **4,42** ✗ | ✓ |
| Tamaño, Fecha y Añadido en fila seleccionada | `tr.selected .col-*` | #64748b / #dee9ff **3,89** ✗ | ✓ |
| Botones de peligro (barra de selección, Vaciar papelera, Dejar de compartir) | `.danger-btn` | #dc2626 / #fbe9e9 **4,12** ✗ | ✓ |
| Pastilla «incompleto» | `.pill.warning` | #d97706 / #f9ebda **2,71** ✗ | ✓ |
| «Ya en O2» en Fotos | `.photos-badge.elsewhere` | #d97706 / #f4e8da **2,63** ✗ | ✓ |
| Elemento de menú con foco o ratón | `.menu-item:focus-visible` | #fff / #0057ff 5,52 ✓ | #fff / #5b8cff **3,16** ✗ |
| «Mover a la papelera» con foco | `.menu-item.danger:focus-visible` | #fff / #dc2626 4,83 ✓ | #fff / #f87171 **2,76** ✗ |
| «Suelta para subir…» | `#drop-text` | 5,52 ✓ | **3,16** ✗ |
| Cuenta de ⇅ (10 px) | `.count-badge` | 5,52 ✓ | **3,16** ✗ (calculado; axe no lo marcó) |
| Botón primario | `.primary-btn` | 5,52 ✓ | #0b1020 / #5b8cff 5,99 ✓ |
| Texto secundario sobre el panel | `--muted` / `--panel` | 4,76 ✓ | 6,76 ✓ |

**No textual (1.4.11, mínimo 3:1).** Fuente: `contraste-no-texto` y `contraste-no-texto-oscuro`.

| Elemento | Claro | Oscuro |
| --- | --- | --- |
| Anillo de foco sobre el panel, el fondo y la fila seleccionada | **2,75 / 2,65 / 2,40** ✗ | **2,81 / 2,89 / 2,47** ✗ |
| Borde de los campos de texto | **1,48** ✗ | **1,69** ✗ |
| Borde del buscador | **1,15** ✗ | **1,33** ✗ |
| Pista de las barras de progreso | **1,05** ✗ | **1,03** ✗ |
| Segmentado: opción elegida frente a la otra | **1,05** ✗ | **1,03** ✗ |
| Fila seleccionada frente a una normal (la casilla también lo dice) | 1,30 | 1,28 |
| Relleno de la cuota | 5,27 ✓ | 5,66 ✓ |

### Teclado, elemento por elemento

| Elemento | Tab | Intro / Espacio | Esc | Flechas |
| --- | --- | --- | --- | --- |
| Barra lateral | 21 paradas | Abre, pero el foco se pierde (A2) | — | Mueven la selección de la lista, no la barra |
| Lista de archivos | ~3 paradas por fila: 197 en «Viajes» | Intro abre solo si el foco no está en un botón; Espacio abre la vista previa | Deselecciona | ↑↓ y Mayús+↑↓ mueven la selección, no el foco |
| Filas virtuales (B2) | Ninguna | No hacen nada | — | Las saltan |
| Menú «Subir» | El botón; luego un elemento por parada | Abre, pero el foco no entra | Cierra con el foco en `body` | ↓ entra; ↑ va al penúltimo; sin Inicio/Fin |
| Menú contextual (B1) | — | Solo con el clic derecho o la tecla Menú (no en macOS) | Cierra | Como «Subir» |
| Diálogos | Atrapado | ✓ | Cierra; el foco solo vuelve desde Ajustes | — |
| Visor | Atrapado (3 botones) | Intro ✓; Espacio en un botón cierra el visor | Cierra con el foco en `body` | ← → pasan de foto |
| Panel de transferencias | A 69 Tabs | ✓ | Cierra con el foco en `body` | — |
| Aviso con botón | A 71 Tabs | ✓ | — | — |
| Marcadores del mapa | Sí | Abren ✓ | — | Las de Leaflet |

### Lector de pantalla (árbol de Chrome)

| Elemento | Se anuncia como | Problema |
| --- | --- | --- |
| Fila de la lista | `row` sin nombre | Ni nombre ni selección; solo la casilla «Seleccionar X» |
| Lugar de la barra lateral | «📁 Viajes, botón» | Emoji en el nombre; a menos de 760 px, solo «📁» |
| Acciones de fila | «Descargar, botón» ×62 | Sin el archivo |
| Cabecera de columna | «NOMBRE ▲, botón» | Sin `aria-sort` |
| Botón ⇅ | «Transferencias, botón, contraído» | Sin la cuenta ni el progreso |
| Fila de transferencia | Texto suelto «↑ Ruta en bici 4K.mp4…» | Sin `progressbar`; «Quitar» ×6 |
| Menú | «Mover a la papelera⌘⌫, elemento de menú» | El atajo, pegado al nombre |
| «Mover a…» | «Carpetas, cuadro de lista» con botones | `listbox` sin opciones |
| Campo de Renombrar | «campo de texto» sin nombre | axe: `label` |
| Error de formulario | Nada | No es región viva ni está asociado al campo |
| Avisos | Educado; los errores, como alerta | ✓ |
| Diálogos | «Conecta con O2 Cloud, diálogo» | ✓ |

---

## 3. Requisitos de accesibilidad para el rediseño

Lista que el nuevo sistema de diseño debe cumplir. Entre paréntesis, la comprobación de `a11y.mjs` que la vigila. Con `--strict`, el rediseño debería salir sin fallos.

### 3.1 Color y contraste (claro y oscuro)
- [ ] **Texto normal ≥ 4,5:1 y grande ≥ 3:1** (24 px, o 18,7 px en negrita) en los dos temas, sobre todos los fondos donde aparece:
  - panel y fondo de la app;
  - fila bajo el ratón y fila seleccionada;
  - fondos tintados de insignias, pastillas y botones de peligro;
  - elementos de menú con foco o bajo el ratón;
  - avisos;
  - el overlay de arrastrar.

  Meta propia: ≥ 7:1 para el texto principal. (`axe-oscuro`, `axe-estados` y `axe.json`)
- [ ] **El texto secundario también ≥ 4,5:1**, también sobre la fila seleccionada. Hoy `--muted` da 4,42:1 sobre el fondo y 3,89:1 sobre la selección. Referencias en claro: `#5b6779` (5,3 y 4,7:1) o `#475569` (7,0 y 6,2:1).
- [ ] **Un token «sobre» por cada color de relleno y por tema:** `--on-accent`, `--on-danger`, `--on-success` y `--on-warning`. Nunca `#fff` fijo: en oscuro, el blanco sobre `#5b8cff` da 3,16:1.
- [ ] **Componentes e indicadores de estado ≥ 3:1** frente a lo que tienen al lado: bordes de campos y buscador, casillas, pistas de progreso, segmentados e interruptores, separadores que significan algo y el indicador de selección. Referencias: borde de campo ≥ `#7c8799` en claro y ≥ `#6b7a96` en oscuro. (`contraste-no-texto*`)
- [ ] **Ningún estado solo por un tinte de fondo o por color:**
  - selección, lugar activo y opción elegida llevan un indicador ≥ 3:1 (barra de 3 px, borde, marca);
  - error y éxito llevan icono con nombre y texto;
  - subida y descarga, en texto.

### 3.2 Foco
- [ ] **Un token `--focus-ring` por tema** que dé ≥ 3:1 sobre el fondo, el panel, la fila seleccionada y los rellenos de acento. Por ejemplo, `outline: 2px solid` `#0057ff` en claro (5,5 y 4,2:1) y `#5b8cff` en oscuro (5,5 y 4,3:1), con `outline-offset: 2px`. Sobre el acento, un anillo doble: color de foco más 2 px del color de fondo. (`tab-raiz` › `foco-contraste-3`)
- [ ] **Todo lo enfocable cambia de forma visible** al recibir el foco: filas, migas, casillas, elementos de menú, tarjetas y marcadores. Ningún contenedor con `overflow: hidden` recorta el anillo. (`foco-visible`)
- [ ] **En `forced-colors: active`**, el foco usa `outline` con `Highlight`, nunca solo un fondo, y la selección usa `Highlight`/`HighlightText`. (`colores-forzados`)
- [ ] **El foco nunca queda tapado** por la cabecera fija de la tabla, los avisos o el reproductor (2.4.11 de WCAG 2.2).
- [ ] **El foco nunca acaba en `body`:**
  - al abrir o cerrar un diálogo, un menú o un panel;
  - al navegar;
  - al borrar, mover o renombrar: va a la fila siguiente o a la renombrada;
  - al cerrar el visor: vuelve a la fila. (`foco-tras-navegar`, `foco-tras-ruta`, `*-devuelve-foco`, `mover-foco-tras-entrar`)

### 3.3 Modelo de teclado
- [ ] **Regiones con una parada de Tab cada una:** barra superior, barra lateral, barra de herramientas y acciones, lista y panel de detalles o selección. Además, **F6 / Mayús+F6** para pasar de una región a otra (como en Finder y el Explorador), que incluya el panel de transferencias y los avisos con botón. (`paradas-hasta-la-lista`, `llegar-al-panel`, `boton-del-aviso`)
- [ ] **Barra lateral:** una parada; ↑↓ entre lugares e Intro abre. El foco itinerante sobrevive a que se vuelva a dibujar.
- [ ] **Lista de archivos:** una parada, con el foco itinerante en la fila. (`lista-una-parada`, `foco-sigue-al-cursor`)

  | Tecla | Qué hace |
  | --- | --- |
  | ↑ ↓ | Mueven el foco y la selección |
  | Mayús+↑↓ | Amplía la selección |
  | Inicio / Fin, Re Pág / Av Pág | Van al principio, al final o una página |
  | ⌘A / Ctrl+A | Selecciona todo |
  | Intro, ⌘↓ | Abre la fila con foco, sea del tipo que sea, filas virtuales incluidas (`filas-virtuales`, `intro-con-foco-en-boton`) |
  | ⌘↑ | Sube a la carpeta superior |
  | Espacio | Vista previa |
  | Teclear | Salta al nombre (opcional) |
  | Esc | Deselecciona |
  | Mayús+F10, tecla Menú y botón «⋯» | Menú de acciones (`acciones-sin-menu`) |

  La casilla de cada fila se puede pulsar, pero no es parada de Tab.
- [ ] **Menús**, con el patrón de botón de menú de ARIA (`menu-subir`):
  - `aria-haspopup` y `aria-expanded` en el botón que lo abre;
  - al abrir con el teclado, el foco va al primer elemento, o al último con ↑;
  - ↑↓ dan la vuelta; Inicio y Fin; una letra salta al elemento que empieza por ella;
  - Intro y Espacio activan;
  - Esc cierra y devuelve el foco al botón; Tab cierra;
  - elementos con `tabindex=-1`; los no disponibles, con `aria-disabled`;
  - atajos en `aria-keyshortcuts`, fuera del nombre.
- [ ] **Diálogos:**
  - foco al primer campo o al título, nunca a mitad (`ajustes-foco-inicial`);
  - Tab atrapado y el fondo `inert`;
  - Esc cancela;
  - al cerrar, el foco vuelve a quien lo abrió o, si ya no existe, a la fila afectada.
- [ ] **Paneles no modales** (transferencias): con el teclado, el foco entra al abrir; Esc, o Tab al salir, lo cierran y devuelven el foco al botón.
- [ ] **Los atajos de una tecla no anulan el control enfocado:** Espacio e Intro en un botón lo pulsan, también en el visor y el pase (`visor-espacio-en-boton`). Los atajos se documentan en Ajustes con las teclas de cada sistema.

### 3.4 Tamaño de los objetivos
- [ ] **≥ 24×24 px de área pulsable en todo** (2.5.8). Para los controles frecuentes (botones de icono, acciones de fila, casillas por su celda o su etiqueta), **28–32 px**. (`objetivos`)
- [ ] **Separación:** ≥ 8 px entre objetivos pequeños, o que cumplan la excepción de espaciado.
- [ ] **Las acciones de texto del panel** (Cancelar, Quitar, Reintentar, Reparar, Pausar) son botones de ≥ 24 px de alto, no enlaces de 16 px.

### 3.5 Semántica de la lista y de la navegación
- [ ] **La lista** es un `grid` (o `treegrid`) con `aria-multiselectable` (o un `listbox` multiselección):
  - filas con `aria-selected`, y con un nombre que es el del archivo más tipo, tamaño y fecha;
  - `aria-rowcount` y `aria-rowindex` si pagina («Mostrar más») o virtualiza;
  - `columnheader` con `aria-sort` y nombre limpio (`aria-sort`, `fila-seleccionada-expuesta`).
- [ ] **Acciones de fila** con el objeto en el nombre: «Descargar IMG_2045.jpg» (`acciones-con-contexto`).
- [ ] **Iconos y emoji** `aria-hidden`. El tipo de elemento se dice con texto («Carpeta», «Foto», «En partes», «Incompleto»). (`sin-emoji-en-nombres`)
- [ ] **Orientación:**
  - un encabezado `h2` con la carpeta o vista actual (`encabezado-de-la-carpeta`);
  - la ruta como `nav` con `aria-current="location"` en la última miga;
  - la barra lateral fuera de `main` y con `aria-current` en el lugar activo (`aside-fuera-de-main`);
  - el título de la ventana con la vista actual («Viajes — O2 Cloud»).
- [ ] **Campos con etiqueta visible y persistente.** Los errores van junto al campo, con `aria-invalid`, `aria-describedby` y `role=alert`. (`nueva-*`, `renombrar-*`)

### 3.6 Anuncios (transferencias y estado)
- [ ] **Botón de transferencias** con el estado en el nombre: «Transferencias: 8 pendientes, 45 %». (`boton-nombre-con-cuenta`)
- [ ] **Cada transferencia:**
  - nombre del archivo, dirección en texto y estado;
  - `role=progressbar` con `aria-valuenow` y `aria-valuetext` («4,3 de 9,6 GB, quedan 8 min»);
  - botones que nombran el archivo;
  - el mensaje de error entero, accesible sin ratón (desplegable), no solo en `title`. (`barras-progressbar`, `botones-con-contexto`)
- [ ] **Una región viva educada** para hitos, no para cada actualización: empieza la cola, cada fallo, la cola en pausa o esperando sesión, y el final («3 subidas terminadas, 1 fallida»). Como mucho un mensaje cada 10–15 s.
- [ ] **Mensajes de estado al cambiar de vista:** «Viajes, 64 elementos», «Cargando…», «12 resultados para «factura»», «Sin resultados», «3 seleccionados».
- [ ] **Avisos:**
  - información y éxito ≥ 10 s, con pausa al pasar el ratón o al enfocar;
  - errores y avisos con acción hasta que se cierren;
  - un historial donde releerlos (el panel de transferencias o un registro);
  - errores con `role=alert` y el resto con `role=status`.

### 3.7 Zoom, reflow y texto
- [ ] **Zoom de la app activado:** ⌘+, ⌘− y ⌘0, o un menú Ver, y recordado. (`zoom-permitido`)
- [ ] **Sin pérdida de contenido ni de funciones al 200 % de la ventana por defecto** (≈ 550×360 CSS px) **y de la mínima** (450×300):
  - la barra lateral colapsa a un cajón con nombres, no a iconos iguales;
  - las columnas secundarias se ocultan antes que el nombre, que se ve al menos al 50 %;
  - las barras de herramientas pasan a un menú «Más»;
  - los paneles se pueden desplazar. (`reflow-*`, `textos-truncados-*`, `lateral-con-texto-*`)
- [ ] **Letra en `rem`:** cuerpo de 13–14 px; nada esencial por debajo de 12 px (hoy hay texto de 10 y 11 px). Soporta el espaciado de 1.4.12. (`espaciado-texto`)
- [ ] **Un nombre recortado con «…»** se puede leer entero sin ratón: en el foco, en el panel de detalles o desplegable.

### 3.8 Movimiento
- [ ] **Con `prefers-reduced-motion: reduce`:**
  - ni desplazamientos ni escalas al abrir menús, paneles o avisos (como mucho un fundido ≤ 150 ms);
  - ninguna animación infinita: las barras indeterminadas y los spinners pasan a un estado estático con texto;
  - el pase, sin fundidos. (`movimiento-reducido`)
- [ ] **Siempre:**
  - nada que se mueva solo más de 5 s sin pausa visible (el pase la tiene);
  - nada que parpadee más de 3 veces por segundo;
  - el audio automático, con control para silenciarlo.

### 3.9 Comprobación del rediseño
- [ ] `node scripts/ui-harness/a11y.mjs --strict` sin fallos. Las afirmaciones se mantienen; si cambian los `id`, se actualizan los selectores.
- [ ] `capture.mjs` (axe en claro) y `a11y.mjs` (axe en oscuro y en estados) sin violaciones.
- [ ] Una pasada manual con **VoiceOver en la app real**: lista, menús, diálogos y transferencias. Si se puede, también con NVDA (Windows) y Orca (Linux).
