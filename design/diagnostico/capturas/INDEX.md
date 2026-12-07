# Capturas de diagnóstico de la interfaz

Línea base de cada pantalla y estado de O2 Cloud antes del rediseño, hecha con el arnés
`scripts/ui-harness/` (Chrome headless + IPC de Tauri simulado + datos sintéticos). Para
regenerarlas: `node scripts/ui-harness/capture.mjs` (ver `scripts/ui-harness/README.md`).

Última ejecución: 2026-12-07 15:15 · Chrome 158.0.8127.38 · escala 1× · app 0.5.6.
Reloj de la página fijo en el 7 dic 2026, 15:20 (Madrid); animaciones paradas al capturar; teselas del mapa de relleno del arnés.
Todo lo que se ve es inventado: nombres de carpetas y archivos, «Persona N», el teléfono
+34600000000 y las miniaturas (degradados SVG/PNG generados por el arnés).

Salvo que se diga otra cosa, cada captura es a 1280×800 en modo claro. Los nombres siguen
`NN-nombre[-parte][-ancho][-dark].png`. Advertencia común a todas: las fuentes son las del
Chrome del Mac (San Francisco, como WKWebView), pero el render no es idéntico al de la app.

83 capturas.

| Archivo | Qué muestra | Cómo se llega | Advertencias |
| --- | --- | --- | --- |
| [01-login-sin-sesion.png](01-login-sin-sesion.png) | Arranque sin sesión: diálogo «Conecta con O2 Cloud» | Abrir la app sin sesión de O2 (get_session_status → logged_in: false). |  |
| [02-sin-sesion-ventana.png](02-sin-sesion-ventana.png) | Ventana principal sin sesión, tras «Ahora no» | Arranque sin sesión → «Ahora no» en el diálogo de login. | Sin sesión la app no pide ningún listado: la lista queda vacía, sin texto de estado. |
| [03-raiz.png](03-raiz.png) | Raíz de O2 Cloud: Cámara (virtual), 12 carpetas y archivos sueltos | Abrir la app con sesión. | La barra lateral lista las carpetas de la raíz en el orden en que llegan del backend (aquí, el de los datos sintéticos; en la app, el de O2), no por nombre como la tabla. |
| [03-raiz-900.png](03-raiz-900.png) | Raíz de O2 Cloud: Cámara (virtual), 12 carpetas y archivos sueltos (900×700) | Abrir la app con sesión. | La barra lateral lista las carpetas de la raíz en el orden en que llegan del backend (aquí, el de los datos sintéticos; en la app, el de O2), no por nombre como la tabla. |
| [03-raiz-1440.png](03-raiz-1440.png) | Raíz de O2 Cloud: Cámara (virtual), 12 carpetas y archivos sueltos (1440×900) | Abrir la app con sesión. | La barra lateral lista las carpetas de la raíz en el orden en que llegan del backend (aquí, el de los datos sintéticos; en la app, el de O2), no por nombre como la tabla. |
| [03-raiz-dark.png](03-raiz-dark.png) | Raíz de O2 Cloud: Cámara (virtual), 12 carpetas y archivos sueltos (modo oscuro) | Abrir la app con sesión. | La barra lateral lista las carpetas de la raíz en el orden en que llegan del backend (aquí, el de los datos sintéticos; en la app, el de O2), no por nombre como la tabla. |
| [04-carpeta.png](04-carpeta.png) | Carpeta «Viajes»: 3 subcarpetas y 61 archivos mezclados con miniaturas | Barra lateral → «Viajes». | Miniaturas: degradados SVG del arnés en lugar de las fotos de O2. Una foto y un vídeo quedan sin miniatura a propósito (O2 aún procesándolos). |
| [04-carpeta-900.png](04-carpeta-900.png) | Carpeta «Viajes»: 3 subcarpetas y 61 archivos mezclados con miniaturas (900×700) | Barra lateral → «Viajes». | Miniaturas: degradados SVG del arnés en lugar de las fotos de O2. Una foto y un vídeo quedan sin miniatura a propósito (O2 aún procesándolos). |
| [04-carpeta-1440.png](04-carpeta-1440.png) | Carpeta «Viajes»: 3 subcarpetas y 61 archivos mezclados con miniaturas (1440×900) | Barra lateral → «Viajes». | Miniaturas: degradados SVG del arnés en lugar de las fotos de O2. Una foto y un vídeo quedan sin miniatura a propósito (O2 aún procesándolos). |
| [04-carpeta-dark.png](04-carpeta-dark.png) | Carpeta «Viajes»: 3 subcarpetas y 61 archivos mezclados con miniaturas (modo oscuro) | Barra lateral → «Viajes». | Miniaturas: degradados SVG del arnés en lugar de las fotos de O2. Una foto y un vídeo quedan sin miniatura a propósito (O2 aún procesándolos). |
| [04-carpeta-final.png](04-carpeta-final.png) | Carpeta «Viajes»: 3 subcarpetas y 61 archivos mezclados con miniaturas — final de la lista: archivo en partes («trozos»), «incompleto», vídeos | Barra lateral → «Viajes». | Miniaturas: degradados SVG del arnés en lugar de las fotos de O2. Una foto y un vídeo quedan sin miniatura a propósito (O2 aún procesándolos). |
| [05-orden-anadido.png](05-orden-anadido.png) | «Viajes» ordenada por «Añadido» (más recientes primero) | Barra lateral → «Viajes» → cabecera «Añadido». |  |
| [06-seleccion.png](06-seleccion.png) | Varias filas seleccionadas: barra de selección con Descargar / Mover a la papelera | «Viajes» → clic en una fila, Mayús+clic tres más abajo, ⌘+clic en otra. |  |
| [07-menu-contextual.png](07-menu-contextual.png) | Menú contextual de un archivo | «Viajes» → clic derecho en una foto. |  |
| [07-menu-contextual-varios.png](07-menu-contextual-varios.png) | Menú contextual de un archivo — menú contextual con varios elementos seleccionados (carpeta incluida) | «Viajes» → clic derecho en una foto. |  |
| [08-menu-subir.png](08-menu-subir.png) | Menú «＋ Subir ▾» | Raíz → botón «＋ Subir ▾». |  |
| [09-busqueda.png](09-busqueda.png) | Búsqueda en toda la cuenta: «factura» | Escribir «factura» en el buscador y pulsar Intro. |  |
| [09-busqueda-900.png](09-busqueda-900.png) | Búsqueda en toda la cuenta: «factura» (900×700) | Escribir «factura» en el buscador y pulsar Intro. |  |
| [09-busqueda-1440.png](09-busqueda-1440.png) | Búsqueda en toda la cuenta: «factura» (1440×900) | Escribir «factura» en el buscador y pulsar Intro. |  |
| [10-busqueda-sin-resultados.png](10-busqueda-sin-resultados.png) | Búsqueda en toda la cuenta sin resultados | Escribir «zzxq» en el buscador y pulsar Intro. |  |
| [11-filtro-carpeta.png](11-filtro-carpeta.png) | Filtro dentro de la carpeta (sin Intro): «lista» | «Viajes» → escribir «lista» en el buscador, sin pulsar Intro. |  |
| [11-filtro-carpeta-nada.png](11-filtro-carpeta-nada.png) | Filtro dentro de la carpeta (sin Intro): «lista» — filtro sin coincidencias en la carpeta | «Viajes» → escribir «lista» en el buscador, sin pulsar Intro. |  |
| [12-carpeta-vacia.png](12-carpeta-vacia.png) | Carpeta vacía («Escaneos») | Barra lateral → «Escaneos». |  |
| [12-carpeta-vacia-menu-fondo.png](12-carpeta-vacia-menu-fondo.png) | Carpeta vacía («Escaneos») — menú contextual del fondo (subir, nueva carpeta, recargar) | Barra lateral → «Escaneos». |  |
| [13-camara-anos.png](13-camara-anos.png) | Cámara agrupada por año (vista virtual) | Barra lateral → «Cámara». |  |
| [14-camara-2025.png](14-camara-2025.png) | Cámara › 2025: 212 fotos y vídeos con miniatura | Barra lateral → «Cámara» → fila «2025». |  |
| [15-vista-previa-foto.png](15-vista-previa-foto.png) | Vista previa (Quick Look) de una foto | «Viajes» → seleccionar «IMG_2045.jpg» → Espacio. | La «foto» es un degradado SVG del arnés. |
| [16-vista-previa-pdf.png](16-vista-previa-pdf.png) | Vista previa de un PDF (primera página) | «Viajes» → seleccionar «Itinerario.pdf» → Espacio. | La página es un dibujo SVG del arnés. |
| [17-vista-previa-video.png](17-vista-previa-video.png) | Vista previa de un vídeo (un fotograma) | «Viajes» → seleccionar «Tranvía 28.mp4» → Espacio. |  |
| [18-momentos.png](18-momentos.png) | Recuerdos › Momentos: 20 tarjetas con portada | Barra lateral → «Momentos». | Portadas: degradados SVG del arnés (en la app son URL firmadas de O2). |
| [19-lugares-mapa.png](19-lugares-mapa.png) | Recuerdos › Lugares en el mapa (15 lugares) | Barra lateral → «Lugares» (el mapa es la vista por defecto). | Teselas de relleno del arnés (cuadrícula), para que la captura no dependa de la red ni de los cambios de OpenStreetMap; con `--osm-tiles` salen las de tile.openstreetmap.org (si no cargan, el mapa sale gris y se anota aquí). |
| [20-lugares-lista.png](20-lugares-lista.png) | Recuerdos › Lugares como lista | Barra lateral → «Lugares» → «Lista». |  |
| [21-personas.png](21-personas.png) | Recuerdos › Personas (6) | Barra lateral → «Personas». | Nombres «Persona 1…6» y caras abstractas del arnés. La lista no muestra las portadas (solo Momentos usa tarjetas). |
| [22-momento-abierto.png](22-momento-abierto.png) | Un momento abierto como carpeta virtual («Lisboa», 96 fotos) | Barra lateral → «Momentos» → tarjeta «Lisboa». |  |
| [23-pase-de-fotos.png](23-pase-de-fotos.png) | Pase de fotos de un momento | Momentos → «Lisboa» → «▶ Ver como pase». | Fotos SVG del arnés; la música del pase suena (sin altavoz en headless). |
| [24-musica-canciones.png](24-musica-canciones.png) | Biblioteca › Música: canciones (34) | Barra lateral → «Música» (Biblioteca). |  |
| [25-musica-albumes.png](25-musica-albumes.png) | Biblioteca › Música: álbumes | Música → «Álbumes». |  |
| [26-musica-carpetas.png](26-musica-carpetas.png) | Biblioteca › Música: carpetas | Música → «Carpetas». |  |
| [27-musica-album.png](27-musica-album.png) | Un álbum abierto («Mareas · Los Ejemplos»), por número de pista | Música → «Álbumes» → «Mareas». |  |
| [28-reproductor.png](28-reproductor.png) | Reproductor de música sonando (barra inferior) | Música → «▶ Reproducir»; el arnés adelanta la canción a 1:04. | El audio es un WAV de silencio de 3:50 servido por el arnés; su duración sustituye a la de la canción. Sigue «sonando» a velocidad 0 para que la posición no avance entre ejecuciones. |
| [29-documentos.png](29-documentos.png) | Biblioteca › Documentos | Barra lateral → «Documentos». |  |
| [30-transferencias.png](30-transferencias.png) | Transferencias: subida en curso (velocidad y tiempo), descarga, en espera, en cola, conflicto, fallidas y hechas | Arranque con esa cola (queue_view) y eventos transfer-progress del arnés → botón ⇅. | Velocidad y tiempo restante salen de eventos emitidos por el arnés cada 300 ms, con `performance.now()` fijado en cada paso (siempre la misma velocidad). Se cierra antes el aviso «Retomando la cola…» del arranque. |
| [30-transferencias-900.png](30-transferencias-900.png) | Transferencias: subida en curso (velocidad y tiempo), descarga, en espera, en cola, conflicto, fallidas y hechas (900×700) | Arranque con esa cola (queue_view) y eventos transfer-progress del arnés → botón ⇅. | Velocidad y tiempo restante salen de eventos emitidos por el arnés cada 300 ms, con `performance.now()` fijado en cada paso (siempre la misma velocidad). Se cierra antes el aviso «Retomando la cola…» del arranque. |
| [30-transferencias-1440.png](30-transferencias-1440.png) | Transferencias: subida en curso (velocidad y tiempo), descarga, en espera, en cola, conflicto, fallidas y hechas (1440×900) | Arranque con esa cola (queue_view) y eventos transfer-progress del arnés → botón ⇅. | Velocidad y tiempo restante salen de eventos emitidos por el arnés cada 300 ms, con `performance.now()` fijado en cada paso (siempre la misma velocidad). Se cierra antes el aviso «Retomando la cola…» del arranque. |
| [30-transferencias-final.png](30-transferencias-final.png) | Transferencias: subida en curso (velocidad y tiempo), descarga, en espera, en cola, conflicto, fallidas y hechas — la lista bajada hasta el final: fallidas (Reintentar, Reparar…) y hechas | Arranque con esa cola (queue_view) y eventos transfer-progress del arnés → botón ⇅. | Velocidad y tiempo restante salen de eventos emitidos por el arnés cada 300 ms, con `performance.now()` fijado en cada paso (siempre la misma velocidad). Se cierra antes el aviso «Retomando la cola…» del arranque. |
| [30-transferencias-todas.png](30-transferencias-todas.png) | Transferencias: subida en curso (velocidad y tiempo), descarga, en espera, en cola, conflicto, fallidas y hechas — «Ver todas»: toda la cola | Arranque con esa cola (queue_view) y eventos transfer-progress del arnés → botón ⇅. | Velocidad y tiempo restante salen de eventos emitidos por el arnés cada 300 ms, con `performance.now()` fijado en cada paso (siempre la misma velocidad). Se cierra antes el aviso «Retomando la cola…» del arranque. |
| [31-transferencias-esperando-o2.png](31-transferencias-esperando-o2.png) | Transferencias: subida enviada, esperando a que O2 la confirme | Cola con una subida en curso cuyo progreso dice «O2 no ha contestado al recibirlo…». |  |
| [32-transferencias-en-pausa.png](32-transferencias-en-pausa.png) | Transferencias: cola en pausa por el usuario | Arranque con la cola en pausa (paused: "user") → botón ⇅. |  |
| [33-transferencias-vacio.png](33-transferencias-vacio.png) | Transferencias sin nada | Botón ⇅ con la cola vacía. |  |
| [34-aviso-info.png](34-aviso-info.png) | Aviso informativo: «Aquí no se puede subir…» | Momentos → soltar un archivo sobre la ventana (evento tauri://drag-drop del arnés). |  |
| [35-aviso-actualizacion.png](35-aviso-actualizacion.png) | Aviso con botón: hay una versión nueva de la app | Arranque con el updater devolviendo la 0.5.7. |  |
| [36-aviso-error.png](36-aviso-error.png) | Aviso de error: búsqueda de una sola letra | Escribir «a» en el buscador y pulsar Intro. |  |
| [37-aviso-exito.png](37-aviso-exito.png) | Aviso de éxito: carpeta creada | Raíz → «Nueva carpeta» → «Presupuestos 2026» → Intro. |  |
| [38-sesion-caducada.png](38-sesion-caducada.png) | Sesión caducada: aviso de error y diálogo de login | Arranque con sesión, pero el listado falla con «La sesión de O2 ha caducado…»; la sesión ya no está. |  |
| [39-modal-nueva-carpeta.png](39-modal-nueva-carpeta.png) | Diálogo «Nueva carpeta» | Raíz → «Nueva carpeta» → escribir un nombre. |  |
| [40-modal-renombrar.png](40-modal-renombrar.png) | Diálogo «Renombrar archivo» | «Viajes» → clic derecho en «Notas del viaje.docx» → «Renombrar…». |  |
| [41-modal-mover.png](41-modal-mover.png) | Diálogo «Mover a…» con el árbol de carpetas | «Viajes» → seleccionar 4 fotos → clic derecho → «Mover a…». |  |
| [41-modal-mover-casa.png](41-modal-mover-casa.png) | Diálogo «Mover a…» con el árbol de carpetas — tras entrar en «Casa» dentro del diálogo (ruta y subcarpeta) | «Viajes» → seleccionar 4 fotos → clic derecho → «Mover a…». |  |
| [42-modal-compartir.png](42-modal-compartir.png) | Diálogo «Enlace para compartir» de una carpeta | «Viajes» → clic derecho en «Lisboa 2024» → «Compartir enlace…». | El enlace es inventado. |
| [43-modal-enlaces.png](43-modal-enlaces.png) | Diálogo «Enlaces compartidos» (4 carpetas) | Barra lateral → «Enlaces compartidos». |  |
| [44-modal-enlaces-vacio.png](44-modal-enlaces-vacio.png) | Diálogo «Enlaces compartidos» sin enlaces | Barra lateral → «Enlaces compartidos» (list_shares → []). |  |
| [45-modal-papelera.png](45-modal-papelera.png) | Diálogo «Papelera» con 15 elementos | Barra lateral → «Papelera». |  |
| [45-modal-papelera-seleccion.png](45-modal-papelera-seleccion.png) | Diálogo «Papelera» con 15 elementos — con dos elementos marcados («Restaurar 2», «Borrar 2 para siempre») | Barra lateral → «Papelera». |  |
| [46-modal-papelera-vacia.png](46-modal-papelera-vacia.png) | Diálogo «Papelera» vacía | Barra lateral → «Papelera» (trash_list sin elementos). |  |
| [47-modal-conflicto-subida.png](47-modal-conflicto-subida.png) | Diálogo «Otra versión en O2» (conflicto de subida) | Arranque con una subida terminada que dejó 2 archivos con otro tamaño en O2 y nada más en cola hacia esa carpeta. |  |
| [48-arrastrar-soltar.png](48-arrastrar-soltar.png) | Arrastrando archivos sobre la ventana: «Suelta para subir…» | Raíz → evento tauri://drag-enter del arnés. |  |
| [49-modal-conflicto-biblioteca.png](49-modal-conflicto-biblioteca.png) | Diálogo «Ya está en O2» (duplicados en otras carpetas) | Raíz → soltar 4 archivos (tauri://drag-drop); la comprobación de la biblioteca encuentra 2 ya subidos en /Viajes. | Detrás queda abierto el panel de transferencias con «Comprobando duplicados», como en la app. |
| [50-modal-ajustes-1.png](50-modal-ajustes-1.png) | Diálogo «Ajustes» — arriba: «Subidas y vista» y «Velocidad de las transferencias» | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-1-dark.png](50-modal-ajustes-1-dark.png) | Diálogo «Ajustes» — arriba: «Subidas y vista» y «Velocidad de las transferencias» (modo oscuro) | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-2.png](50-modal-ajustes-2.png) | Diálogo «Ajustes» — «App O2 Cloud» y «CLI de O2 Cloud» | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-2-dark.png](50-modal-ajustes-2-dark.png) | Diálogo «Ajustes» — «App O2 Cloud» y «CLI de O2 Cloud» (modo oscuro) | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-3.png](50-modal-ajustes-3.png) | Diálogo «Ajustes» — «Biblioteca de subidas» y «Sesión» | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-3-dark.png](50-modal-ajustes-3-dark.png) | Diálogo «Ajustes» — «Biblioteca de subidas» y «Sesión» (modo oscuro) | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-4.png](50-modal-ajustes-4.png) | Diálogo «Ajustes» — final: «Sesión» y «Atajos de teclado» | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [50-modal-ajustes-4-dark.png](50-modal-ajustes-4-dark.png) | Diálogo «Ajustes» — final: «Sesión» y «Atajos de teclado» (modo oscuro) | Botón ⚙ de la barra superior; se baja por el diálogo para las siguientes partes. | macOS: el CLI va con la app (managed_updates: false), así que no sale «Buscar actualización» del CLI. |
| [51-modal-fotos.png](51-modal-fotos.png) | Diálogo «Subir desde Fotos» — con el filtro por defecto («Vídeos») | Raíz → «＋ Subir ▾» → «Desde Fotos…». | Miniaturas PNG generadas por el arnés; «Ya en O2» / «Ya aquí» según library_match_photos simulado. |
| [51-modal-fotos-todo.png](51-modal-fotos-todo.png) | Diálogo «Subir desde Fotos» — «Fotos y vídeos» con «Seleccionar pendientes» | Raíz → «＋ Subir ▾» → «Desde Fotos…». | Miniaturas PNG generadas por el arnés; «Ya en O2» / «Ya aquí» según library_match_photos simulado. |
| [52-modal-fotos-permiso.png](52-modal-fotos-permiso.png) | Diálogo «Subir desde Fotos» pidiendo permiso | Raíz → «＋ Subir ▾» → «Desde Fotos…» sin permiso todavía (not_determined). |  |
| [53-modal-login.png](53-modal-login.png) | Diálogo de login abierto desde Ajustes | ⚙ → «Iniciar sesión» (sección Sesión). |  |
| [53-modal-login-abriendo.png](53-modal-login-abriendo.png) | Diálogo de login abierto desde Ajustes — tras pulsar «Iniciar sesión»: esperando la ventana de O2 | ⚙ → «Iniciar sesión» (sección Sesión). |  |
| [54-cargando.png](54-cargando.png) | Cargando la cuenta (primer listado) | Arranque con list_dir sin contestar. | El listado no acaba nunca a propósito. |
| [55-lugares-mapa-encima.png](55-lugares-mapa-encima.png) | Lugares en el mapa con «Ajustes» abierto: el diálogo tapa el mapa | Barra lateral → «Lugares» (mapa) → ⚙; luego Esc y ⇅ (cola en pausa). | Vigila que el mapa (Leaflet, capas con z-index 400–1000) quede debajo de diálogos y paneles: `.map-wrap` lo aísla con `isolation: isolate`. Si algún punto del mapa queda encima, el escenario falla tras la captura. |
| [55-lugares-mapa-encima-transferencias.png](55-lugares-mapa-encima-transferencias.png) | Lugares en el mapa con «Ajustes» abierto: el diálogo tapa el mapa — el panel de transferencias abierto sobre el mapa | Barra lateral → «Lugares» (mapa) → ⚙; luego Esc y ⇅ (cola en pausa). | Vigila que el mapa (Leaflet, capas con z-index 400–1000) quede debajo de diálogos y paneles: `.map-wrap` lo aísla con `isolation: isolate`. Si algún punto del mapa queda encima, el escenario falla tras la captura. |

## No capturado

- **Diálogos nativos (plugin-dialog)**: «Mover a la papelera», «Vaciar papelera», «Borrar para siempre», «Olvidar biblioteca», «Limpiar terminadas» con partes, «Cancelar transferencia» / «Quitar de la cola», «Antes de subir» (reparar), «Reparar», el resumen de «Sincronizar carpeta» y los selectores de archivos y carpetas son hojas nativas de macOS, no HTML. El arnés registra la llamada (`__harness.dialogs`) y contesta «Cancelar».
- **Ventana de login de O2**: La abre el CLI (`o2cloud login`) fuera de la app; el arnés nunca llama al CLI.
- **Instalación de una actualización (progreso de descarga de la app)**: Llega por un Channel del updater; no simulado. Sí está el aviso de «versión nueva».
- **Barra de título y marco de la ventana de macOS**: Las capturas son solo el contenido del webview.
- **Barras de desplazamiento**: Chrome headless las oculta; en macOS suelen ser superpuestas y tampoco se ven hasta desplazar.
- **Windows y Linux**: Chrome en macOS hace que la app se crea en Mac (atajos con ⌘, «Desde Fotos…» disponible).
- **Permiso de Fotos denegado o restringido**: Solo se captura el estado «sin decidir»; los otros cambian solo el texto del mismo panel.
