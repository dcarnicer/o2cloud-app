# Diagnóstico de la interfaz antes del rediseño (7 dic 2026)

Punto de partida del rediseño de la rama `cli-v2-ux`. Lo que molesta hoy al dueño
(uso diario): el aspecto general, la navegación, las transferencias y la densidad de la lista.
El estilo visual queda a propuesta del diagnóstico.

| Documento | Qué tiene |
| --- | --- |
| [`critica.md`](critica.md) | Crítica de diseño: 8 problemas principales, 50 hallazgos por área, modelos de navegación, tres direcciones visuales, 17 mejoras rápidas. |
| [`accesibilidad.md`](accesibilidad.md) | WCAG 2.1 AA: 25 problemas (2 bloqueantes, 7 altos), requisitos para el rediseño. |
| [`sistema.md`](sistema.md) | Auditoría del CSS y los componentes: 71 hallazgos, estructura de tokens y 26 componentes base, plan de migración. |
| [`capturas/`](capturas/INDEX.md) | 138 capturas de 73 escenarios (550, 900, 1100, 1280, 1440 px; claro y oscuro) con datos inventados. Es la línea base con la que `compare.mjs` compara cada cambio; desde la fase 3A, con el aspecto del prototipo ([antes y después](../fase3/README.md)); desde la fase 4, con la cuadrícula de fotos ([antes y después](../fase4/README.md)). |
| `axe.json`, `axe-oscuro.json`, `a11y.json` | Resultados de axe-core (claro y oscuro) y de los 20 controles de accesibilidad (185 de 197 aserciones pasan tras la fase 4; 101 de 136 tras la 3A; antes de ella, 75; en el diagnóstico, 54 de 130). |

Todo se regenera con el arnés de [`scripts/ui-harness/`](../../scripts/ui-harness/README.md)
(Chrome sin ventana, IPC simulada, sin abrir la app ni tocar la cuenta):
`capture.mjs` para las capturas y axe, `a11y.mjs --strict` como puerta de accesibilidad.

## Lo que más pesa

1. **Transferencias ilegibles.** Popover escondido tras ⇅, lista plana sin totales, errores
   cortados (el texto entero solo en un tooltip), barras llenas para fallidas y terminadas, lo
   que necesita decisión mezclado con lo terminado, cabecera rota en todos los anchos; a 69
   tabulaciones de distancia y sin anunciar el progreso.
2. **La barra lateral no escala.** Las carpetas raíz empujan todo: a 1100×720 (la ventana por
   defecto) Música, Documentos, Enlaces y Papelera quedan fuera de la vista; Papelera y Enlaces
   abren diálogos en vez de vistas.
3. **La lista se rompe en ventanas pequeñas.** 518 px de columnas fijas dejan ~130 px al nombre
   a 900 px; la regla que oculta fechas está a 760 px, por debajo del mínimo de la ventana. A
   200 % de zoom (que además está desactivado) no se lee nada.
4. **Las fotos son archivos.** Cámara, Momentos, Personas y Lugares son tablas de `IMG_…` con
   miniaturas de 28 px; no hay vista de cuadrícula.
5. **Aspecto de panel web, no de app de Mac.** Emoji y glifos como iconos (cambian en Windows y
   Linux), cuatro azules distintos, 13 tamaños de letra, 21 espaciados, 13 alturas de control,
   tarjeta con sombra alrededor de la tabla, halos en los botones.
6. **Acciones escondidas y teclado incompleto.** Renombrar, Mover, Copiar y Compartir solo con
   clic derecho (en macOS no hay forma de llegar con teclado); filas de Cámara por años,
   álbumes, Personas y Lugares en lista no se abren con teclado; el foco se pierde al cerrar
   diálogos, menús y el visor; el anillo de foco no llega a 3:1.
7. **Contraste** por debajo de AA en 20 pantallas: «Conectado» 2,95:1, píldoras de estado,
   botones rojos 4,12:1, texto gris en filas seleccionadas 3,89:1; en oscuro, menús 3,16:1.
8. **Búsqueda con dos modos invisibles** (filtrar al escribir, toda la cuenta con Intro).

Fallo real encontrado de paso: el mapa de Lugares (Leaflet) se dibuja **por encima** de los
diálogos, el menú contextual y el panel de transferencias. Arreglado en la fase 0
(`isolation: isolate` en `.map-wrap`); lo vigila el escenario `55-lugares-mapa-encima`.

## Propuesta

- **Navegación (crítica §3):** barra lateral por tareas: **Archivos** (la raíz y las carpetas
  que fijes) · **Fotos** (Cámara, Momentos, Lugares, Personas) · **Biblioteca** (Música,
  Documentos) · **Enlaces compartidos** · **Papelera**, todo como vistas; un pie fijo con la
  actividad y la cuota, y un panel derecho **Actividad** con secciones (Necesita tu atención,
  En curso, En cola, Terminadas).
- **Dirección visual (crítica §4):** «Finder de hoy», nativa y sobria, con la cuadrícula de
  fotos de «Cuarto oscuro» y la disciplina de estados de «Taller» para Actividad.
- **Base técnica (sistema §4):** tokens en tres niveles (primitivos, semánticos claro/oscuro,
  de componente) con prefijo `--o2-`, CSS en capas (`@layer`), 26 componentes con fábricas en
  TS en lugar de estilos en línea, un único set de iconos SVG.
- **Accesibilidad (accesibilidad §3):** requisitos que el sistema nuevo debe cumplir desde el
  principio (contraste en los dos temas, foco ≥ 3:1, modelo de teclado por regiones con F6,
  objetivos ≥ 24 px, semántica de lista y progreso, zoom).

## Fases propuestas

| Fase | Qué | Cambia lo que se ve |
| --- | --- | --- |
| 0. Red de seguridad | Comparación de capturas píxel a píxel en el arnés, `a11y.mjs` como puerta, arreglo del mapa sobre los diálogos | No |
| 1. Base | Tokens, CSS en capas y archivos, componentes y fábricas en TS (sistema §4, ~6–8 días) | Casi nada |
| 2. Navegación | Barra lateral por tareas, Papelera y Enlaces como vistas, panel Actividad | Sí |
| 3. Dirección visual | Barra de título unificada, iconos SVG, densidad, tipografía, color ([3A hecha](../fase3/README.md): color, tipo, densidad, lista y controles) | Sí |
| 4. Fotos y Biblioteca | Cuadrícula de fotos, Personas con caras (`face` de la CLI 2.1), Música por etiquetas ([hecha](../fase4/README.md)) | Sí |

Las mejoras rápidas de la crítica (§5) se reparten entre las fases 2 y 3, salvo que se quieran
antes en la interfaz actual.

## Decisiones

Tomadas por el dueño el 7 dic 2026:

- **Navegación por tareas** (Archivos · Fotos · Biblioteca · Enlaces · Papelera, todo como
  vistas) con el panel derecho **Actividad** y el pie de actividad y cuota.
- **Dirección «Finder de hoy»**, con la cuadrícula de fotos y la disciplina de estados.
- **Carpetas raíz: solo las fijadas** en la barra lateral; «O2 Cloud» abre la raíz con todas.
  Sin fijados automáticos (no hay forma de saber cuáles se usan más): una pista bajo «O2 Cloud»
  explica cómo fijar (menú contextual o el botón de la fila).
- **macOS 11 como mínimo** (antes 10.15): CSS moderno sin PostCSS.

Pendiente: el set de iconos SVG (Lucide o Phosphor, por licencia; no SF Symbols).
