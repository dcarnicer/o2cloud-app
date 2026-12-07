# Crítica de diseño — O2 Cloud 0.5.6 (línea base antes del rediseño)

Material: las 81 capturas de `capturas/` (ver `capturas/INDEX.md`) y 10 capturas extra en
`capturas/extra/` a **1100×720, el tamaño con el que se abre la ventana** (`tauri.conf.json`:
1100×720, mínimo 900×600), que la línea base no tenía. Método: el marco de `design-critique`
(primera impresión, usabilidad, jerarquía, consistencia; accesibilidad solo donde cambia la UX,
porque hay una auditoría aparte, igual que para los tokens CSS). Las miniaturas son degradados
del arnés y el render es de Chrome, no de WKWebView: nada de lo que sigue depende de eso.

Severidad: **alta** = confunde o bloquea una tarea diaria, o hay riesgo de error; **media** =
fricción frecuente o tarea ocasional mal resuelta; **baja** = pulido.

Las referencias a capturas son nombres de archivo sin `.png`; las de `extra/` llevan el prefijo.

---

## Primera impresión (2 segundos)

- **Lo primero que se ve** es la barra lateral: una columna larga de carpetas con emoji, y a la
  derecha una tabla blanca en una tarjeta. Lo que no se ve: si algo se está subiendo, la papelera
  y los enlaces (por debajo del borde en la ventana por defecto).
- **Reacción:** «panel de administración web», no «app de Mac». Correcta y completa, pero con
  el lenguaje visual de un dashboard genérico (grises pizarra de Tailwind, azul saturado con
  halo, cabeceras en mayúsculas, emoji como iconos).
- **¿Se entiende para qué es?** Sí como explorador de archivos; no como fototeca, aunque la
  cuenta sea sobre todo fotos (Cámara: 557 elementos en el arnés, decenas de miles en una real).

## Lo que funciona (conservar)

- **Momentos** (`18-momentos`, `extra/18-momentos-1100`): la mejor pantalla de la app. Portadas
  grandes, título y fecha legibles, ritmo regular. Es la prueba de que el contenido visual pide
  cuadrícula.
- **Arrastrar y soltar** (`48-arrastrar-soltar`): claro y dice el destino («Suelta para subir a
  Viajes»).
- **Textos honestos y concretos**: «Cualquiera con el enlace puede abrirlo, sin iniciar sesión»
  (`42`), los diálogos dicen dónde actúan («En O2 Cloud», «Mover a «Casa»»), los conflictos
  enseñan los dos tamaños y fechas (`47`).
- **Teclado de Finder**: ⌘A, ⇧/⌘-clic, Espacio para la vista previa con ← →, ⌘⌫; el menú
  contextual enseña los atajos (`07-menu-contextual`).
- **Reproductor y pase de fotos** (`28`, `23`): mínimos, sin ruido.
- **Velocidad y tiempo restante por transferencia** (`30-transferencias`): el dato existe; el
  problema es cómo se presenta.
- Números tabulares y tamaños alineados a la derecha; modo oscuro completo.

---

## 1. Resumen: los 8 problemas que más importan

| # | Problema | Por qué importa | Capturas | Sev. |
| --- | --- | --- | --- | --- |
| 1 | **Las transferencias no se entienden.** Viven en un popover detrás de un glifo ⇅; lista plana sin secciones ni total; la causa de los errores se corta («No se ha podido descar…»); fallidas y terminadas llevan barras llenas (rojas/verdes) que no son progreso; lo que pide una decisión («Elegir…») sale al final entre lo terminado; la cabecera se rompe («TransferenciasPausar», botones partidos en dos líneas) en todos los anchos. | Es la función que el dueño usa a diario con archivos de GB y horas de cola. No saber qué pasa ni por qué falló es el peor fallo de visibilidad de la app. | `30-transferencias`, `-final`, `-todas`, `-900`, `-1440`, `31`, `32`, `extra/30-transferencias-1100` | alta |
| 2 | **La barra lateral no escala y esconde lo importante.** Las carpetas raíz (sin límite y en el orden de O2, no alfabético) empujan Recuerdos y Biblioteca; Papelera queda fuera de la vista a 1280×800 y, en la ventana por defecto, también Música, Documentos y Enlaces. Papelera y Enlaces están bajo «Biblioteca» y abren modales; «Música» sale dos veces. | Lo que se busca de vez en cuando (papelera, enlaces) debe estar siempre en el mismo sitio. Hoy depende de cuántas carpetas haya en la raíz. | `03-raiz`, `extra/03-raiz-1100`, `37-aviso-exito`, `43`, `45` | alta |
| 3 | **La lista se rompe en ventanas pequeñas.** Las columnas fijas suman 518 px; a 900 px (el mínimo permitido) el nombre se queda en «L», «C…» o desaparece (resultados de búsqueda y Cámara sin nombre). La regla que oculta las fechas y pliega la barra lateral está a 760 px, por debajo del mínimo de la ventana: nunca actúa (la de 900 px solo oculta la cuota). | El nombre es el dato principal de un explorador. Una ventana pequeña junto a Finder es un uso normal. | `03-raiz-900`, `04-carpeta-900`, `09-busqueda-900`, `30-transferencias-900` | alta |
| 4 | **Las fotos se tratan como archivos.** Cámara son filas de años con emoji y, dentro, 212 filas «IMG_250100.jpg» con miniaturas de 28 px; un momento abierto vuelve a ser una tabla; Personas y Lugares (lista) son tablas con emoji de carpeta y columnas vacías. No hay vista en cuadrícula en ningún sitio. | La colección más grande de la cuenta tiene la vista menos visual. Reconocer una foto por su nombre de archivo es imposible. | `13`, `14`, `extra/14-camara-2025-1100`, `20`, `21`, `22` | alta |
| 5 | **Aspecto de panel web genérico, no de app de Mac.** Emoji y glifos Unicode como iconos (cambian por completo en Windows/Linux), paleta pizarra + #0057FF, tabla en tarjeta con sombra sobre fondo azulado, botones con halo, mayúsculas, modo oscuro azul marino, doble cabecera (barra nativa + barra propia con logotipo). | Es la queja «anticuado, poco pulido». Además el cromo come espacio: solo ~12 filas visibles en la ventana por defecto. | `03-raiz`, `03-raiz-dark`, `04-carpeta`, `extra/04-carpeta-1100`, `45` | media |
| 6 | **Acciones escondidas y selección pobre.** La barra de selección aparece arriba a la derecha, lejos de las filas, con solo Descargar y un «Mover a la papelera» rojo (reversible 60 días); Mover a…, Copiar a…, Compartir y Renombrar solo en el menú contextual; casillas siempre visibles en todas las filas; dos botones primarios a la vez («Subir» y «Reproducir»). | Lo que más se hace al organizar (mover, compartir) no se ve; lo reversible se pinta como peligroso. | `04-carpeta`, `06-seleccion`, `07-menu-contextual`, `07-menu-contextual-varios` | media |
| 7 | **Búsqueda con dos modos invisibles.** Escribir filtra la carpeta; Intro busca en toda la cuenta. La instrucción está en un placeholder recortado («Buscar (Intro: en toda la cuenta» sin cerrar) que desaparece al escribir; una letra + Intro da un aviso de error rojo. | Reconocer antes que recordar: el ámbito de búsqueda tiene que verse. | `09-busqueda`, `11-filtro-carpeta`, `36-aviso-error` | media |
| 8 | **Música y Documentos son tablas de archivos.** Canciones por nombre de fichero («01 Brisa.mp3», todas las pistas 01 juntas), con Tamaño/Fecha/Añadido en lugar de Título/Artista/Álbum/Duración; álbumes sin portada; Documentos sin decir dónde está cada uno. | No corresponden a cómo se piensa en música o en documentos; la información útil ya existe (etiquetas, ruta). | `24`–`27`, `29` | media |

---

## 2. Hallazgos por área

### 2.1 Ventana y navegación

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| N1 | Barra lateral sin límite: 12 carpetas raíz antes de Recuerdos; a 1280×800 Papelera no se ve, a 1100×720 se corta en «Biblioteca». Una carpeta nueva se añade al final y lo empuja todo (`37`). Orden de O2, distinto del alfabético de la tabla. `03-raiz`, `extra/03-raiz-1100`, `37-aviso-exito` | Memoria espacial / reconocer antes que recordar: las secciones fijas cambian de sitio según el contenido. | alta | Secciones fijas por tarea (§3). Carpetas raíz como «Favoritas» que fija el usuario; la lista completa vive en la vista raíz. Orden alfabético. |
| N2 | Papelera y Enlaces compartidos son entradas de la barra lateral que abren **modales**: sin estado activo, sin ordenar, sin vista previa, sin buscar. Y están clasificadas bajo «Biblioteca». `43-modal-enlaces`, `45-modal-papelera` | Consistencia y estándares: una entrada de la barra lateral es un lugar. | alta | Vistas de pleno derecho con la misma tabla (Papelera: Borrado, «Se borra en N días»; Enlaces: Carpeta, Ubicación, Copiar). Sección propia, posición fija. |
| N3 | Lo de fotos está en tres sitios: Cámara (en «Ubicaciones», aunque es una colección), Momentos/Lugares/Personas («Recuerdos») y «Subir › Desde Fotos…». «Música» aparece dos veces (carpeta raíz y Biblioteca) con significados distintos. `03-raiz`, `08-menu-subir`, `24` | Correspondencia con el modelo mental (regla del dueño: todo lo de una sincronización de fotos va junto). | media | Sección **Fotos**: Cámara, Momentos, Lugares, Personas, con «Importar desde Fotos» como acción de la sección. Biblioteca solo con Música y Documentos. |
| N4 | Mucho cromo: barra de título nativa + barra propia (logotipo, «Conectado», cuota, ⇅, ⚙) + fila de ruta y búsqueda + fila de acciones + cabecera de tabla: ~190 px del webview más la barra nativa antes de la primera fila. ~12 filas visibles a 1100×720. `extra/04-carpeta-1100` | Estética minimalista; eficiencia en ventanas pequeñas. | media | Barra de herramientas unificada en la barra de título (semáforos dentro de la barra lateral, como Finder). Ruta, Subir, vista y búsqueda en una sola fila. Logotipo fuera del cromo. |
| N5 | Lo más dinámico de la app (transferencias) es un glifo ⇅ de 16 px con un contador; la cuota es una barra de 110 px que desaparece a ≤900 px. `03-raiz`, `03-raiz-900`, `30-transferencias` | Visibilidad del estado del sistema. | media | Resumen de actividad y cuota fijos en el pie de la barra lateral (§3). |
| N6 | Búsqueda: dos modos sin señal (filtrar vs Intro = toda la cuenta); placeholder recortado en todos los anchos; en resultados siguen «Subir» y «Nueva carpeta», que actúan sobre la raíz. `09-busqueda`, `11-filtro-carpeta`, `11-filtro-carpeta-nada`, `09-busqueda-900` | Visibilidad; prevención de errores. | media | Placeholder «Buscar en Viajes». Al escribir, una fila fija arriba: «Buscar «factura» en todo O2 Cloud ↵». En resultados, ámbito como control segmentado («Viajes \| Todo O2 Cloud»), como Finder. Sin «Nueva carpeta» en resultados. |
| N7 | Solo hay «carpeta superior» (‹, ⌘↑); no hay atrás/adelante por historial. Tras abrir un resultado de búsqueda no se vuelve a los resultados. `09-busqueda` | Control y libertad del usuario. | baja | Historial ‹ › (⌘[ / ⌘]) como Finder; los resultados son un paso del historial. |
| N8 | «Conectado» ocupa el sitio más visible para un estado que casi nunca cambia, y al pulsarlo abre Ajustes. En cambio la sesión de O2 dura ~24 h (lo dice el login): caducar es un evento diario que pausa la cola. `03-raiz`, `01-login-sin-sesion` | Visibilidad del estado relevante, no del irrelevante. | baja | Nada si todo va bien. Al caducar, una barra en la ventana: «La sesión de O2 ha caducado; la cola está en pausa · Iniciar sesión». Si el CLI expone la caducidad (por verificar), avisar antes. |

### 2.2 Lista de archivos (densidad, columnas, miniaturas, selección, acciones, 900–1440 px)

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| L1 | A 900 px el nombre desaparece: casilla 38 + tamaño 104 + fecha 150 + añadido 150 + acciones 76 = 518 px fijos; el nombre se queda ~130 px y el contador («46 archivos») y las píldoras no encogen, así que el nombre se reduce a una letra o a nada. La regla que oculta Fecha/Añadido está a 760 px (< mínimo 900): nunca se aplica. A 1100 cabe; a 1440 sobra espacio a la derecha. `03-raiz-900`, `04-carpeta-900`, `09-busqueda-900`, `extra/04-carpeta-1100`, `04-carpeta-1440` | El nombre es la información primaria; truncarlo primero invierte la prioridad. | alta | Prioridad de columnas: el nombre no baja de ~240 px. Por debajo de ~1100 px se oculta Añadido, luego Fecha, luego el contador; píldoras y ruta encogen o pasan a tooltip antes que el nombre. |
| L2 | Dos columnas de fecha de 150 px (en documentos suelen coincidir) vacías en todas las carpetas; columna de acciones de 76 px reservada aunque solo se ve al pasar. `04-carpeta`, `05-orden-anadido`, `03-raiz` | Relación señal/ruido. | media | Una columna «Fecha» por defecto; menú de columnas con clic derecho en la cabecera (como Finder) para «Añadido». «Añadidos recientemente» como orden o vista, no como columna fija. Acciones de fila superpuestas al pasar, sin columna propia. |
| L3 | Densidad baja y ritmo irregular: filas de 41 px (carpetas) y 43 px (miniaturas); el nombre empieza en x distintas según sea emoji o miniatura (310 vs 316 px). Miniaturas de 28 px: pequeñas para reconocer una foto, grandes para una lista densa. `04-carpeta`, `14-camara-2025` | Estética; eficiencia (Finder enseña casi el doble de filas a igual altura). | media | Dos modos: **Lista** (28 px, icono o miniatura de 20 px en caja fija) y **Galería** (miniaturas 120–240 px con control de tamaño). Recordar el modo por carpeta; Galería por defecto en carpetas casi solo de fotos. |
| L4 | Selección: casillas siempre visibles en cada fila; la barra de selección sustituye al contador arriba a la derecha, lejos de las filas; solo Descargar y «Mover a la papelera» (en rojo). Mover a…, Copiar a…, Compartir, Renombrar: solo menú contextual. `06-seleccion`, `07-menu-contextual`, `07-menu-contextual-varios` | Reconocer antes que recordar; el rojo para algo reversible quita fuerza al rojo de lo irreversible. | media | Casillas al pasar o en modo selección. Barra contextual que sustituye a la fila de acciones: Descargar · Mover a… · Compartir enlace · ⋯ · Papelera (icono neutro). Rojo solo para «Borrar para siempre». |
| L5 | Dos primarios a la vez: «＋ Subir» y «▶ Reproducir» (este aparece en cualquier carpeta con un audio, p. ej. Viajes). `04-carpeta`, `24-musica-canciones` | Jerarquía visual: un solo foco por vista. | media | Un primario por vista. Reproducir como botón normal fuera de Música. |
| L6 | Filas «virtuales» (Cámara en la raíz, años, lugares, álbumes) en azul negrita como enlaces, con píldoras «virtual» u «O2» que no significan nada para el usuario; sin casilla, desalinean la columna. `03-raiz`, `13-camara-anos`, `20-lugares-lista`, `25-musica-albumes` | Correspondencia con el mundo real (jerga de implementación). | media | Mismo estilo que una carpeta con icono propio; sin píldoras. Si hace falta, una línea en la cabecera de la vista («Agrupado por año; no mueve nada en O2»). |
| L7 | «Subir» y «Nueva carpeta» visibles en Cámara y en resultados de búsqueda, donde actúan sobre la raíz sin decirlo hasta abrir el diálogo. `13`, `14`, `09` | Prevención de errores. | media | Que el botón diga el destino («Subir a O2 Cloud») o no mostrarlo; en Cámara, «Importar desde Fotos». |
| L8 | Iconos de tipo con emoji: pinza 🗜 para .zip, puzzle 🧩 para «en partes», libro rojo 📕 para PDF mientras carga y luego una miniatura de página ilegible a 28 px. `04-carpeta`, `37-aviso-exito` | Reconocimiento; consistencia entre plataformas. | baja | Set de iconos de tipo propio (carpeta, imagen, vídeo, audio, PDF, texto, hoja, comprimido), monocromo, con la extensión; miniatura solo para imagen y vídeo en lista. |
| L9 | «incompleto» y «trozos» son píldoras sin qué hacer. `04-carpeta-final` | Ayudar a reconocer y recuperarse. | baja | Icono de estado + detalle al pasar o en el inspector: «Faltan 2 de 5 partes · Reanudar subida». |
| L10 | Paginación «Mostrar más» cada 500 filas (`PAGE = 500` en `main.ts`). | Eficiencia; sensación de web. | baja | Lista virtualizada. |

### 2.3 Transferencias

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| T1 | Escondidas: popover desde ⇅ que se cierra al seguir trabajando. Cerrado, solo un contador azul y una barrita de 2 px bajo el icono: no hay señal de pausa, de error ni de «necesita tu decisión». `30-transferencias`, `32-transferencias-en-pausa`, `extra/30-transferencias-1100` | Visibilidad del estado del sistema. | alta | Panel «Actividad» persistente y resumen siempre visible en el pie de la barra lateral (§3): en curso (progreso global, tiempo), en pausa, esperando disco/sesión, **atención (n)**. Notificación del sistema al terminar o fallar con la app en segundo plano. |
| T2 | Sin estructura ni total: se mezclan subidas y descargas, en curso, en cola, fallidas y terminadas. El conflicto de «Lisboa» («2 tienen otra versión… Elegir…») sale al final, entre lo terminado y con barra verde; «Esperando: no se encuentra /Volumes/Externo/…» en medio, como si estuviera en cola. `30-transferencias-final`, `30-transferencias` | Visibilidad; prioridad de lo accionable. | alta | Secciones con contador: **Necesita tu atención · En curso · En cola · Terminadas**. Cabecera con lo pendiente: «8 archivos · 14,2 GB · ~25 min · 11,6 MB/s». |
| T3 | La causa de los errores se corta: «No se ha podido descar…», «O2 no acepta el arc…», «O2 no ha contestado al recibirlo; esper…»; el texto completo solo en tooltip. `30-*`, `31-transferencias-esperando-o2` | Ayudar a reconocer, diagnosticar y recuperarse de errores. | alta | Mensaje en una segunda línea bajo el nombre, entero (2 líneas máx.): causa + qué hacer. «Detalles» desplegable con el texto técnico. |
| T4 | Barras que no son progreso: fallida = barra roja llena, terminada = barra verde llena; en cola, sin barra; filas de alturas distintas. `30-transferencias-final` | Consistencia; una barra llena dice «100 %». | media | Barra solo con progreso real. Estados finales con icono y texto (✓ Subido, ! Falló, ‖ En pausa). |
| T5 | Cabecera rota en todos los anchos cuando hay tres acciones: «TransferenciasPausar» pegado; «Reintentar fallidos (2)» y «Limpiar terminadas» en dos líneas. `30-transferencias`, `-900`, `-1440`, `extra/30-transferencias-1100` | Estética; parece roto. | media | Título + un botón Pausar/Reanudar + menú ⋯ (Reintentar fallidos, Limpiar terminadas). |
| T6 | Acciones de fila como enlaces azules del mismo peso y apretados: Cancelar, Quitar, Reintentar, Reparar…, Elegir…; cancelar una subida de 9,6 GB está a un clic, igual de visible que reintentar. `30-transferencias` | Prevención de errores; jerarquía. | media | Una acción principal visible por fila (la que resuelve: Elegir…, Reparar…, Reintentar); Quitar/Cancelar en ⋯ o como icono ⏹ en filas en curso. |
| T7 | Lenguaje de implementación: «Subiendo fragmento 2/3», «Descargando Timelapse puerto.…» (repite el nombre), «O2 no ha contestado al recibirlo». `30`, `31` | Correspondencia con el mundo real. | media | Estado en palabras («Subiendo · parte 2 de 3», «Confirmando con O2… puede tardar unos minutos con archivos grandes»); el detalle técnico al desplegar. |
| T8 | Pausa: solo un «En pausa» gris dentro del popover; cada fila repite «En pausa». `32-transferencias-en-pausa` | Visibilidad. | baja | Pausa en la cabecera del panel y en el resumen de la barra lateral, con «Reanudar» destacado; las filas no repiten el estado. |
| T9 | Vacío: «No hay transferencias ni operaciones.» con «Limpiar terminadas» deshabilitado a la vista. `33-transferencias-vacio` | Estética. | baja | Sin acciones si no hay nada; enseñar lo último terminado (historial del día). |
| T10 | Morado para descargas y azul para subidas sin leyenda; flechas ↑ ↓ como texto. `30-transferencias` | Consistencia del color. | baja | Dirección con icono; color solo para estado. |

### 2.4 Recuerdos y Biblioteca

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| R1 | Cámara es una tabla: años como filas (emoji de calendario, píldora «virtual», columnas Fecha/Añadido vacías) y, dentro, filas de nombres «IMG_…» con miniatura de 28 px. `13-camara-anos`, `14-camara-2025`, `extra/14-camara-2025-1100` | Correspondencia con el mundo real: una fototeca se recorre con los ojos. | alta | Cuadrícula continua agrupada por año y mes con cabeceras fijas y salto por años (como Fotos). La lista queda como alternativa. |
| R2 | Momentos en tarjetas, pero un momento abierto es otra vez una tabla de nombres (`22`); Personas y Lugares (lista) son tablas con emoji de carpeta, «—» en Tamaño y fechas vacías; Personas sin caras. `20`, `21`, `22` | Consistencia dentro de la misma sección; reconocimiento (una persona se reconoce por la cara). | alta | Cuadrícula para cualquier colección de fotos. Personas con caras redondas (portada de O2 si la API la da; si no, la primera foto: por verificar). Lugares en lista con miniatura y número de fotos. |
| R3 | Lugares en mapa funciona; la nota de privacidad de OpenStreetMap ocupa una línea fija bajo el mapa siempre. París sale como «999+». `19-lugares-mapa` | Estética; ruido repetido. | baja | La nota una vez (primera visita) y luego tras un ⓘ. Contadores abreviados («1,2 mil»). |
| R4 | Música como tabla de archivos: «01 Brisa.mp3», ordenado por nombre de fichero (todas las pistas 01 juntas); Tamaño/Fecha/Añadido en lugar de Título/Artista/Álbum/Duración; álbumes con emoji de disco; «Carpetas» con rutas. `24`, `25`, `26`, `27` | Correspondencia con el mundo real. Las etiquetas ya se leen (álbumes, reproductor). | media | Columnas Título · Artista · Álbum · Duración. Álbumes en cuadrícula con portada (si hay arte incrustado) o una tapa tipográfica generada. |
| R5 | El reproductor vive dentro del área de contenido y tapa las últimas filas; no se ve la cola. `28-reproductor` | Estética; control. | baja | Barra a lo ancho de la ventana (también bajo la barra lateral) o mini reproductor en el pie de la barra lateral; «A continuación» desplegable. |
| R6 | Documentos: 85 documentos de toda la cuenta sin ubicación ni filtro por tipo; miniaturas de PDF ilegibles. `29-documentos` | Reconocer antes que recordar. | media | Columna «Ubicación» (como en la búsqueda) y filtro por tipo (PDF, texto, hojas, presentaciones). |
| R7 | «Subir» en Música y Documentos sube a la raíz («O2 los archiva por tipo»); el botón no lo dice. `24`, `29` | Visibilidad. | baja | «Subir a O2 Cloud» o una línea de ayuda en el menú. |

### 2.5 Diálogos y Ajustes

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| D1 | Lugares enteros metidos en modales sobre la app difuminada: Papelera, Enlaces, Ajustes, Subir desde Fotos. `43`, `45`, `50-modal-ajustes-1`, `51-modal-fotos` | Consistencia: un modal es para una decisión puntual, no para un sitio donde se trabaja. | media | Papelera y Enlaces como vistas; Ajustes como ventana de preferencias (⌘,); Fotos como hoja grande o vista de la sección Fotos. |
| D2 | Ajustes: un scroll largo con 7 secciones; dos modelos de guardado («Guardar» por sección frente a acciones inmediatas); bloques monoespaciados con datos de depuración («Origen: bundled», ruta del binario); jerga («Hashear», SHA-256, snapshots, «Reconciliar», «Indexar manifiestos»); «Olvidar biblioteca» y «Cerrar sesión» en la misma fila que acciones inocuas; atajos escondidos al final. `50-modal-ajustes-1..4` y `-dark` | Estética minimalista; correspondencia con el mundo real; prevención de errores. | media | Pestañas: General · Transferencias · Fotos y biblioteca · Cuenta · Avanzado (CLI, informe de fallo, manifiestos). Guardado inmediato. Una línea por opción con «Más información». Destructivas separadas al final de su pestaña. Atajos en los menús nativos. |
| D3 | Orden de botones inconsistente: login con el principal a la izquierda («Iniciar sesión \| Ahora no»), el resto a la derecha; «Dejar de compartir» (rojo) pegado a «Hecho». `01-login-sin-sesion`, `39`, `42-modal-compartir`, `49` | Consistencia y estándares (HIG de macOS: principal a la derecha, cancelar a su izquierda, destructiva aparte). | media | Unificar con el orden de macOS. |
| D4 | Conflictos: texto denso («Aquí: 5,2 MB, 13/06/2024, 20:20 · En O2: 4,7 MB, …»), sin miniaturas; casillas + «Sobrescribir todos»/«Ignorar todos»: no queda claro qué hace cada botón si has marcado algunas. `47-modal-conflicto-subida`, `49-modal-conflicto-biblioteca` | Reconocer antes que recordar; prevención de errores. | media | Comparación en dos columnas (Este Mac \| O2) con miniatura, tamaño y fecha, y la más reciente marcada; por fila: Mantener la de O2 / Sustituir / Subir copia; un botón «Aplicar». |
| D5 | Subir desde Fotos: lista con miniaturas de 28 px para elegir fotos; 7 filtros en tres filas; las fechas parecen activas aunque «Por fecha» esté desmarcado; «Ya en O2» (naranja) frente a «Ya aquí» (azul) poco claros; columnas de fecha desalineadas. `51-modal-fotos`, `51-modal-fotos-todo` | Reconocimiento visual; estética. | media | Cuadrícula con selección por arrastre y ⇧; filtros como chips en una fila; insignia ✓ sobre la miniatura («ya en O2»); fechas solo al activar el filtro. |
| D6 | Mover a…: lista navegable sin búsqueda, sin «Nueva carpeta» y sin recientes. `41-modal-mover`, `41-modal-mover-casa` | Eficiencia. | baja | Árbol con flechas, búsqueda, «Nueva carpeta» y destinos recientes. |
| D7 | Enlaces compartidos: solo rutas, no se puede abrir la carpeta; cuatro botones rojos «Quitar». `43-modal-enlaces` | Jerarquía; estética. | baja | Vista con ubicación, doble clic abre la carpeta, «Copiar enlace» como acción principal, «Quitar» en menú. |
| D8 | Papelera: cuándo la borra O2 para siempre solo en tooltip; iconos emoji; acciones de selección arriba. `45-modal-papelera` | Visibilidad del estado. | baja | Columna «Se borra en N días», ordenable; aviso si algo se borra esta semana. |

### 2.6 Estados vacíos, carga, error y sin sesión

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| E1 | Sin sesión (tras «Ahora no»): tabla vacía con cabeceras y nada más; solo la píldora roja «Sin sesión» arriba. `02-sin-sesion-ventana` | Visibilidad; ayuda. | alta | Estado vacío en el contenido: «No has iniciado sesión en O2 Cloud» + «Iniciar sesión» + qué pasa con la cola (en pausa hasta entonces). |
| E2 | Sesión caducada: tres mensajes a la vez (aviso naranja en la página, toast rojo y diálogo). `38-sesion-caducada` | Estética; ruido. | media | Uno solo: el diálogo, o una barra persistente si se cierra, diciendo que la cola sigue al volver a entrar. |
| E3 | Cargando: «Reintentar» al lado del spinner desde el primer instante; tabla vacía en lugar de filas esqueleto; barra lateral sin carpetas. `54-cargando` | Visibilidad; ofrecer reintentar mientras carga confunde. | media | Filas esqueleto; «Reintentar» solo pasados ~15 s, con «O2 está tardando más de lo normal». |
| E4 | Validación como error: una letra + Intro da un toast rojo mientras la lista ya está filtrada. `36-aviso-error` | Prevención de errores (no castigar). | baja | Pista en línea bajo el campo: «Escribe 2 letras para buscar en toda la cuenta». |
| E5 | El mismo icono de nube gris para carpeta vacía, búsqueda sin resultados y filtro sin coincidencias; el filtro vacío no ofrece buscar en toda la cuenta. `10`, `11-filtro-carpeta-nada`, `12-carpeta-vacia` | Ayuda contextual. | baja | Icono y acción por caso: Subir / «Buscar «listazz» en todo O2 Cloud» / Limpiar filtro. |
| E6 | Aviso de versión nueva: «Abrir Ajustes para actualizar» (un paso de más). `35-aviso-actualizacion` | Eficiencia. | baja | «Actualizar y reiniciar» directo (o «Cuando acaben las transferencias»). |

### 2.7 Consistencia visual

| ID | Qué y dónde | Por qué molesta (heurística) | Sev. | Recomendación |
| --- | --- | --- | --- | --- |
| V1 | Tres familias de iconos: emoji en color (📁 📷 ✨ 📍 👤 🎵 📄 🔗 🗑 🖼 🎬 🧩 📕 🗜 💿 🗓), glifos Unicode de texto (☁ ⇅ ⚙ ↻ ⌕ ‹ ✕ ＋ ▾ ▶ ❚❚ ⏮ ⏭) y SVG (acciones de fila, cerrar). El ☁ de «O2 Cloud» es un glifo negro junto a emoji en color. En Windows y Linux los emoji son otros (Segoe, Noto). `03-raiz`, `04-carpeta`, `45`, `28` | Consistencia; la app cambia de aspecto entre plataformas. | media | Un único set de iconos SVG de línea (16/20 px, trazo 1,5) con variante rellena para lo activo. |
| V2 | Paleta de «panel web»: grises pizarra de Tailwind, azul #0057FF saturado, fondo azulado con la tabla en tarjeta blanca con sombra, primarios con halo azul, cabeceras en mayúsculas espaciadas; modo oscuro azul marino (#0B1220), no el gris neutro de macOS. `03-raiz`, `03-raiz-dark`, `04-carpeta-dark`, `50-modal-ajustes-1-dark` | Estética; explica «anticuado y poco pulido». | media | Ver §4 (dirección recomendada). |
| V3 | Píldoras con el mismo color para cosas distintas: azul = «virtual», «O2», «trozos», «Ya aquí»; naranja = «incompleto» (aviso) y «Ya en O2» (solo información); verde «Conectado» igual que «Descargado». `03-raiz`, `04-carpeta-final`, `20`, `51-modal-fotos` | Consistencia del código de color. | media | Color = significado (información, aviso, error, éxito) y muchas menos píldoras. |
| V4 | Cinco estilos de botón (primario con halo, normal con borde, peligro rosa relleno, enlace azul, segmentado) en tres alturas; el rosa de peligro se usa también para lo reversible (Mover a la papelera, Cerrar sesión). `06-seleccion`, `43`, `45`, `50-modal-ajustes-3` | Jerarquía; el peligro pierde señal. | baja | Tres niveles (principal, normal, sin borde) + destructivo solo para lo irreversible. Tokens: ver la auditoría del sistema de diseño. |
| V5 | Tipografía sin escala: 11 tamaños distintos entre 9 y 18 px en `styles.css`; el título de la carpeta (17 px) apenas destaca del contenido (13 px); mayúsculas en cabeceras de la barra lateral y de la tabla. `04-carpeta` | Jerarquía visual. | baja | Escala corta (11/13/15/20/26). Título de vista grande, como en Finder y Fotos. Sin mayúsculas. |

---

## 3. Modelo de navegación

### Opciones

| | A. Finder refinado (mantener) | B. Barra lateral por tareas + Actividad persistente | C. Fotos primero (galería) |
| --- | --- | --- | --- |
| Idea | La estructura de hoy ordenada: «Ubicaciones» plegable, Recuerdos, Biblioteca, Papelera abajo; transferencias siguen en el botón de la barra. | Secciones fijas por lo que se hace: **Archivos · Fotos · Biblioteca · Compartido · Papelera**, con las carpetas raíz como favoritas fijables, y la actividad siempre visible. | La app abre en una línea de tiempo de fotos; los archivos son una sección más. |
| A favor | Lo conoce; poco trabajo; sigue siendo «como Finder». | Cada cosa en un sitio fijo, haya 12 o 120 carpetas en la raíz. Fotos juntas (regla de Cámara). Papelera y Enlaces como vistas. Las transferencias dejan de estar escondidas. Mantiene la lista, el teclado y la vista previa de Finder. | Lo más bonito para una fototeca grande; destaca Momentos, Personas, Lugares. |
| En contra | No arregla el fondo: la lista de carpetas raíz sigue empujando; fotos y transferencias siguen siendo de segunda. | Un clic más para llegar a una carpeta raíz no fijada. Más trabajo (vistas nuevas). | Lo que el dueño hace a diario (subidas grandes, sincronizar, zips, cola) queda en segundo plano; mucho trabajo (cuadrícula virtualizada, miniaturas grandes, caché). |
| Trabajo | S | M–L | L |

Sobre dónde van las transferencias (dentro de B):

| Ubicación | A favor | En contra |
| --- | --- | --- |
| **Panel derecho acoplable («Actividad») + resumen en el pie de la barra lateral** | Se ve mientras se navega; ancho fijo (~320 px) que no roba altura; como el inspector de Finder o las descargas de Safari. | Resta ancho: por debajo de ~1100 px debe superponerse en vez de encoger la lista. |
| Panel inferior (como Xcode) | Tabla ancha con columnas. | Resta altura, justo lo que falta a 720 px. |
| Ventana aparte | Ideal con dos pantallas. | Se pierde detrás de otras ventanas. |
| Popover actual | Nada que construir. | Se cierra al trabajar; no informa cerrado. |

### Recomendación: B, con panel derecho «Actividad»

```
┌─────────────────────┬────────────────────────────────────────────────┬───────────────────────────┐
│ ● ● ●               │ ‹ ›  Viajes            [Lista|Galería] [Subir] [Buscar en Viajes   ] │ Actividad      [Pausar] ⋯ │
├─────────────────────┼────────────────────────────────────────────────┤ 8 archivos · 14,2 GB      │
│ ARCHIVOS            │ Nombre                       Tamaño  Fecha     │ ~25 min · 11,6 MB/s       │
│   O2 Cloud          │ > Lisboa 2024                1,7 GB            │                           │
│   Viajes        (*) │ > Pirineo 2025               728 MB            │ NECESITA TU ATENCIÓN  3   │
│   Facturas 2025 (*) │   Atardecer Belém.mov        1,2 GB  16 jun    │ ! Lisboa · 2 con otra     │
│ FOTOS               │   Billetes tren….pdf         214 KB  20 may    │   versión en O2  [Elegir] │
│   Cámara            │   …                                            │ ! IMG_0457.jpg · O2 no    │
│   Momentos          │                                                │   acepta su perfil de     │
│   Lugares           │                                                │   color       [Reparar…]  │
│   Personas          │                                                │ ‖ Fotos 2019 · esperando  │
│ BIBLIOTECA          │                                                │   al disco «Externo»      │
│   Música            │                                                │ EN CURSO                  │
│   Documentos        │                                                │ ↑ Ruta en bici 4K.mp4     │
│ Enlaces compartidos │                                                │   ▬▬▬▬▬▭▭▭ 4,3/9,6 GB 8 min│
│ Papelera        15  │                                                │ ↓ Timelapse puerto.mov    │
│─────────────────────│                                                │ EN COLA  5        ver todo│
│ ↑ 2 en curso · 8 min│                                                │ TERMINADAS  12   Limpiar  │
│ ! 3 necesitan algo  │                                                │                           │
│ 201 GB de 500 GB    │                                                │                           │
└─────────────────────┴────────────────────────────────────────────────┴───────────────────────────┘
(*) carpetas fijadas por el usuario
```

- **Archivos**: «O2 Cloud» (raíz, con la lista completa de carpetas) y debajo las carpetas que el
  usuario fije («Añadir a la barra lateral» o arrastrándolas). Al migrar, fijar unas pocas para no
  perder accesos.
- **Fotos**: Cámara (cuadrícula por año/mes), Momentos, Lugares, Personas; «Importar desde Fotos»
  como botón de la sección. Las subidas desde Fotos siguen yendo a la raíz, con Cámara.
- **Biblioteca**: Música y Documentos, cada una con su vista propia (R4, R6).
- **Enlaces compartidos** y **Papelera**: vistas con la tabla de siempre; posición fija al final.
- **Pie fijo**: resumen de actividad (en curso, pausa, atención) que abre el panel, y la cuota.
- **Búsqueda** en la barra unificada con ámbito visible (N6).

Trabajo que implica:

| Pieza | Qué supone | Tamaño |
| --- | --- | --- |
| Barra lateral nueva | Secciones fijas, carpetas fijadas (ajuste persistente), orden alfabético, pie de actividad | S–M |
| Papelera y Enlaces como vistas | Reusar la tabla con columnas propias; retirar los modales | M |
| Panel Actividad | Agrupar estados, total pendiente, acciones por fila, comportamiento a <1100 px | M |
| Cuadrícula de fotos | Componente virtualizado, miniaturas más grandes por lotes, cabeceras por fecha; reusado en Cámara, Momentos, Lugares, Personas | L |
| Música como biblioteca | Columnas desde etiquetas, cuadrícula de álbumes | M |
| Barra de título unificada | Tauri: `titleBarStyle`/`hiddenTitle`, región de arrastre; vibrancy opcional | S–M (src-tauri) |
| Ajustes como ventana | Segunda ventana o vista con pestañas | M |

---

## 4. Direcciones visuales

Las tres parten de lo que es la app: un cliente personal de una nube española, usado a diario en
un Mac, con una fototeca grande y una cola de transferencias pesada (partes de 4 GB, verificación
SHA-256, reintentos ante los 504 de O2).

### Dirección 1 — «Finder de hoy» (nativa y sobria)

- **Idea:** que parezca hecha por Apple para O2. El contenido manda; el cromo es translúcido y
  callado.
- **Principios:** convenciones de macOS antes que inventar; una sola fila de herramientas; color
  solo para selección y estado; densidad de Finder; nada de tarjetas, sombras ni halos.
- **Tipografía:** fuente del sistema (SF Pro en Mac; Segoe UI Variable en Windows), 13 px base y
  11 px secundaria; títulos de vista de 20–22 px semibold (como Música o Fotos); números
  tabulares; sin mayúsculas.
- **Color:** grises neutros del sistema (fondo blanco / #1E1E1E en oscuro), barra lateral
  translúcida, separadores finos; acento = color de acento del sistema, con un azul O2 sobrio
  por defecto fuera de macOS. Rojo solo para errores e irreversibles; ámbar para esperas.
- **Densidad:** lista de 28 px (tamaño ajustable en «Ver»), iconos de 16 px; galería con
  deslizador de tamaño.
- **Iconografía:** un set libre de línea (p. ej. Phosphor o Lucide) dibujado al estilo de SF
  Symbols, 16/20 px; no SF Symbols directamente por su licencia fuera de plataformas Apple.
- **Referencias:** Finder y Fotos de macOS, Música, descargas de Safari, Transmit 5.
- **Ventana principal:** semáforos dentro de la barra lateral; barra unificada (‹ › · título ·
  Lista/Galería · Subir · búsqueda); lista a sangre, sin tarjeta; inspector opcional (⌘I).
- **Transferencias:** panel derecho «Actividad» como un inspector: secciones, filas de dos líneas,
  barras finas solo con progreso real; resumen en el pie de la barra lateral; notificaciones del
  sistema.
- **Riesgos y coste:** el menos costoso (CSS, iconos, configuración de ventana en Tauri). Riesgo
  de parecer «otra app de Mac» sin identidad: se compensa con el icono de la app, el azul O2 en
  el acento por defecto y el cuidado en Fotos. En Linux no hay translucidez: fondo sólido.

### Dirección 2 — «Cuarto oscuro» (fotos primero, imagen a sangre)

- **Idea:** la cuenta es sobre todo una fototeca; la interfaz se aparta para que mande la imagen.
- **Principios:** imagen a sangre, sin bordes; controles flotantes translúcidos sobre el
  contenido; títulos grandes, editoriales; vistas de fotos en oscuro aunque el sistema esté en
  claro.
- **Tipografía:** SF Pro Display 28–34 px para títulos de colección («Lisboa · 14 jun 2024»),
  13 px para la interfaz; pies de foto en gris.
- **Color:** carbón neutro (#121212 / #1C1C1E) en galerías; en Momentos, el acento se toma de la
  portada; el azul O2 solo en controles.
- **Densidad:** baja en Fotos (miniaturas de 160–240 px en cuadrícula justificada); media en
  Archivos, con iconos grandes por defecto.
- **Iconografía:** pocos iconos, rellenos, en botones redondos flotantes (como Fotos o Apple TV).
- **Referencias:** Fotos de macOS, Google Fotos, Lightroom (Biblioteca), Plex.
- **Ventana principal:** barra lateral oscura con miniaturas (caras en Personas, un minimapa en
  Lugares); Cámara como línea de tiempo con rascador de años; Momentos como portadas grandes;
  Archivos en iconos grandes.
- **Transferencias:** una píldora flotante abajo en el centro (como una Live Activity) con la
  miniatura de lo que sube y el progreso global; al pulsarla, una hoja grande con secciones; se
  oculta sola sin actividad.
- **Riesgos y coste:** lo que el dueño hace a diario (archivos, cola, sincronizar) pasa a segundo
  plano; la píldora tapa contenido; el más caro (cuadrículas grandes = más miniaturas pedidas a
  O2 y más caché).

### Dirección 3 — «Taller» (herramienta precisa, densa, de teclado)

- **Idea:** honesta con lo que la app es: un cliente potente sobre un CLI que sube GB por partes,
  verifica SHA-256 y sobrevive a los 504. Que se vea el trabajo.
- **Principios:** densidad alta; todo con atajo y paleta de comandos (⌘K); color de estado
  estricto; datos técnicos disponibles en el inspector, no en la lista; nada decorativo.
- **Tipografía:** SF Pro 12–13 px; SF Mono para tamaños, velocidades, hashes y rutas; cabeceras
  pequeñas en gris, sin mayúsculas.
- **Color:** casi monocromo en grises cálidos y un azul O2 profundo y sobrio como acento;
  semánticos estrictos: azul en curso, ámbar esperando, rojo error, verde solo un instante.
- **Densidad:** filas de 22–24 px con cebra suave; tres zonas (barra lateral compacta, lista,
  inspector).
- **Iconografía:** iconos de 14 px monocromo; la dirección de cada transferencia como columna.
- **Referencias:** Transmit 5, ForkLift 4, Linear, Raycast, Monitor de Actividad, el área inferior
  de Xcode.
- **Ventana principal:** lista densa e inspector derecho con todo (ruta, tamaño exacto, partes,
  SHA-256, enlace, origen en Fotos); ⌘K para Mover a…, Sincronizar carpeta…, Copiar enlace.
- **Transferencias:** un dock inferior tipo gestor de descargas, siempre visible y redimensionable:
  tabla Archivo · Dirección · Destino · Progreso · Velocidad · Restante · Estado, agrupada por
  estado, con filtros (Todo, Subidas, Descargas, Errores) y selección múltiple para acciones en
  lote.
- **Riesgos y coste:** Fotos, Recuerdos y Música pierden encanto; intimida a otra persona de casa;
  el dock resta altura a 720 px. Coste medio.

### Recomendación: Dirección 1 «Finder de hoy», con dos préstamos acotados

1. **De la 2**, la cuadrícula de fotos para la sección Fotos (Cámara, Momentos, Lugares,
   Personas), pero dentro del mismo lenguaje: claro u oscuro según el sistema, sin píldora
   flotante.
2. **De la 3**, la disciplina de estados para el panel Actividad (secciones, color semántico,
   detalle técnico al desplegar) y un inspector opcional con los datos técnicos.

Por qué:

- **macOS es el destino principal** y el dueño usa la app a diario junto a Finder y Fotos: las
  mismas convenciones son menos que aprender y se notan «pulidas».
- **Lo que hoy suena anticuado es el aspecto de panel web** (tarjeta, pizarra, halo, emoji,
  mayúsculas). La dirección 1 lo quita de raíz; la 2 y la 3 lo sustituyen por otro estilo con
  personalidad, pero no resuelven la sensación de «no es de aquí».
- **La densidad nativa resuelve las ventanas pequeñas** (problema 3) sin trucos.
- **Es la que menos arriesga en Windows y Linux** (fuente del sistema, iconos SVG, fondos sólidos
  donde no hay translucidez) y la más barata, lo que deja trabajo para lo que más se nota:
  Actividad y Fotos.
- **No relega ni los archivos ni las fotos**: la 2 sacrifica la cola y la 3 los recuerdos.

---

## 5. Quick wins (no dependen de la dirección)

Ordenados por impacto/esfuerzo. Entre paréntesis, el hallazgo que atacan.

| # | Cambio | Ataca | Esfuerzo |
| --- | --- | --- | --- |
| 1 | Prioridad de columnas: subir la regla de 760 px a ~1100 px (ocultar Añadido, luego Fecha) y que contador, píldoras y ruta encojan antes que el nombre. | L1, L2 | XS |
| 2 | Transferencias: cabecera sin pegados ni saltos (Pausar + ⋯) y orden por secciones con «Necesita tu atención» arriba; el conflicto con «Elegir…» fuera de «Terminadas». | T2, T5 | S |
| 3 | Mensajes de transferencia en una segunda línea, enteros (2 líneas máx.), en vez de truncados al lado del nombre. | T3 | XS |
| 4 | Sin barras llenas para fallidas ni terminadas: icono y texto. | T4 | XS |
| 5 | El botón de transferencias enseña el estado: icono de pausa, punto ámbar/rojo si algo necesita decisión o falló. | T1, T8 | XS |
| 6 | Barra lateral: Papelera y Enlaces fuera de «Biblioteca», en una posición fija visible (arriba o fija abajo); carpetas raíz en orden alfabético como la tabla. | N1, N2 | XS |
| 7 | Quitar las píldoras «virtual» y «O2» y el estilo de enlace azul de las filas virtuales. | L6, V3 | XS |
| 8 | Búsqueda: placeholder corto con ámbito («Buscar en Viajes»), fila «Buscar en todo O2 Cloud ↵» al escribir y la pista de 2 letras en línea, no como error. | N6, E4 | S |
| 9 | Sin sesión: estado vacío con «Iniciar sesión» en el contenido; sesión caducada con un solo mensaje que diga que la cola está en pausa. | E1, E2 | S |
| 10 | Un solo primario por vista: «Reproducir» como botón normal fuera de Música. | L5 | XS |
| 11 | Barra de selección con «Mover a…» y ⋯ (Copiar a…, Compartir, Renombrar); «Mover a la papelera» en estilo normal. | L4 | S |
| 12 | Orden de botones del diálogo de login como el resto (principal a la derecha). | D3 | XS |
| 13 | Cargando: «Reintentar» solo pasados ~15 s. | E3 | XS |
| 14 | Papelera: «Se borra en N días» visible en cada fila. | D8 | XS |
| 15 | Documentos: ubicación de cada archivo (como en la búsqueda). Música: título y artista de las etiquetas en «Canciones». | R6, R4 | S |
| 16 | Ajustes: guardado inmediato (sin los dos «Guardar») y textos sin jerga («Hashear otros archivos…» → «Detectar duplicados también en documentos»). | D2 | S |
| 17 | Aviso de versión nueva con «Actualizar y reiniciar». | E6 | XS |

---

## Decisiones pendientes para el dueño

1. Carpetas raíz en la barra lateral: ¿solo las que fije, o todas en una sección plegable?
2. Actividad: ¿panel derecho acoplable (recomendado) o ventana aparte?
3. Cámara: ¿cuadrícula por defecto, con la lista como alternativa?
4. Dirección visual: 1 (recomendada), 2 o 3.
5. Ajustes: ¿ventana de preferencias aparte (⌘,)?

## Capturas extra (`capturas/extra/`, 1100×720, ventana por defecto, modo claro)

`03-raiz-1100`, `04-carpeta-1100`, `04-carpeta-final-1100`, `09-busqueda-1100`,
`14-camara-2025-1100`, `18-momentos-1100`, `24-musica-canciones-1100`, `30-transferencias-1100`,
`30-transferencias-final-1100`, `30-transferencias-todas-1100`. Hechas con una copia del arnés que
escribe en `extra/` (`--no-build --no-axe`), para no tocar la línea base, su `INDEX.md` ni
`axe.json`.
