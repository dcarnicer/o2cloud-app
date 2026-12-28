# Icono de «Cúmulo» (7 dic 2026)

Tres conceptos para el icono nuevo de la app, que deja de llamarse «O2 Cloud» para no usar
la marca de Telefónica. «Cúmulo» es la nube de buen tiempo y también un montón de cosas, lo
que guardas. Todo lo de esta carpeta es material de trabajo: no toca `app-icon.png` ni
`src-tauri/icons/`.

## Qué mirar primero

1. [`hojas/comparativa.png`](hojas/comparativa.png): los tres a 1024 sobre medio
   escritorio claro y medio oscuro; debajo, la escalera 256 · 128 · 64 · 32 · 16 en claro y
   en oscuro (con 32 y 16 ampliados ×4 para ver los píxeles), un Dock con los tres entre
   iconos neutros, las marcas pequeñas y el acento en una lista de ejemplo.
2. Una hoja por concepto, con todo lo anterior en claro y en oscuro por separado, la marca
   en «Acerca de» y en un inicio de sesión, el acento y la variante para Windows:
   [`hojas/a-nube.png`](hojas/a-nube.png), [`hojas/b-monton.png`](hojas/b-monton.png),
   [`hojas/c-ventana.png`](hojas/c-ventana.png).
3. Los PNG de 1024 de cada uno en [`png/`](png/).

Las hojas se capturan a 1×: cada píxel de las reducciones es un píxel de la hoja, así que
hay que verlas al 100 % (en una pantalla Retina, el icono de 16 pt usa el de 32 px).

## Archivos

| Archivo | Qué es |
| --- | --- |
| `a-nube.svg`, `b-monton.svg`, `c-ventana.svg` | Fuente de cada concepto: SVG escrito a mano, 1024 × 1024, sin imágenes ni tipos de letra; solo trazados, degradados y desenfoques |
| `marca-a.svg`, `marca-b.svg`, `marca-c.svg` | Marca pequeña de cada concepto: 24 × 24, a una tinta con `currentColor` |
| `png/<concepto>-1024.png` | Render del SVG, lienzo transparente con la cuadrícula de macOS (lo que se le daría a `tauri icon`) |
| `png/<concepto>-sin-margen-1024.png` | El mismo SVG con el cuerpo a sangre y sin sombra (para Windows, ver abajo) |
| `png/<concepto>-ios-1024.png` | A sangre y además cuadrado, sin esquinas ni transparencia (para iOS, ver abajo) |
| `hojas/*.png` | Hojas de contactos |
| `herramientas/squircle.mjs` | Trazado de la esquina continua del cuerpo |
| `herramientas/hojas.mjs` | Genera los PNG y las hojas |
| `herramientas/contraste.mjs` | Mide los acentos propuestos (tabla de abajo) |

## Reglas comunes a los tres

- **Cuadrícula de macOS (Big Sur y posteriores).** Lienzo de 1024; cuerpo de 824 × 824
  centrado (100 px de margen) con esquina continua de radio 185,4 (22,5 %), con la
  aproximación de PaintCode a las esquinas continuas de Apple; sombra en dos capas
  (y = 4, σ = 4, negro al 18 % y y = 12, σ = 14, negro al 22 %), que acaba hacia y = 980,
  dentro del lienzo. Es una aproximación a la plantilla de Apple, no una copia.
- **Original y sin marcas ajenas.** Sin texto, sin «O2», sin burbujas (los lóbulos de las
  nubes siempre están fundidos en una silueta con base plana, nunca círculos sueltos), sin
  logotipos ni colores planos de Telefónica, Movistar u O2.
- **Material sin recargar.** Un degradado de cuerpo con un brillo arriba y un leve
  oscurecido abajo, como los iconos actuales de Apple; sombras de contacto suaves; nada de
  biseles, reflejos de cristal ni el trazo blanco interior del icono de hoy.
- **Pequeño primero.** Cada uno se juzga por su silueta a 16 y 32 px: una forma clara y
  grande (74–81 % del ancho del cuerpo) con contraste fuerte contra la placa; los detalles
  (coliflor del cúmulo, sombras de contacto, la foto) son un premio a partir de 64 px y su
  ausencia no cambia la lectura.

## Los tres conceptos

### A «Nube»: el cúmulo, sin más

Un cúmulo de buen tiempo, alto y mullido, con la base plana y la luz del sol entrando por
arriba a la derecha, sobre un cielo que va de azul cobalto a claro. Las bocanadas se pintan
de atrás adelante: el borde iluminado de las de delante se recorta contra la panza en
sombra de las de detrás, y eso dibuja la coliflor sin trazos.

- **Con «Finder de hoy»:** es el más «icono de Apple» de los tres (de la familia de Tiempo
  o de la carpeta azul de Finder) y su cielo es el mismo azul que el acento de la
  interfaz: no pide tocar nada más.
- **Pequeño:** el más legible. A 16 px es una nube blanca sobre azul, a 32 px ya se ve la
  base plana y a 64 la coliflor. Igual de claro en el Dock claro y en el oscuro.
- **Riesgo:** es el más genérico. Nube blanca sobre degradado azul es también el lenguaje
  de iCloud Drive y, de lejos, del icono de hoy (lo que da continuidad a quien actualice,
  pero poca identidad propia).
- **Acento:** se queda `#0A64E0` / `#1A6FE8` / `#4C9AFF`; el cielo ya es ese azul.
- **Marca:** la silueta del cúmulo, maciza. La más limpia de las tres a 20 px.

### B «Montón»: el cúmulo como montón de lo que guardas

Tres piezas blandas, dos abajo y una encima algo torcida (echada, no colocada), cuyo
contorno es el de un cúmulo con la base plana. De lejos es una nube; de cerca, un montón de
cosas apiladas con su sombra de contacto y su sombra en el suelo. Sobre una placa índigo.

- **Con «Finder de hoy»:** gráfico y tranquilo, sin textura; el índigo es un color del
  sistema de Apple (`systemIndigo`) y se separa del azul de Telefónica,
  que es lo que se quiere al cambiar de nombre.
- **Pequeño:** silueta muy sólida (blanco sobre índigo, el contraste más alto de los
  tres); a 16 px se pierde que son tres piezas y queda una nube escalonada, que sigue
  siendo reconocible.
- **Riesgo:** según a quién, las piezas parecen almohadas o nubes de azúcar; es el más
  simpático y el menos sobrio.
- **Acento:** índigo nuevo, `#4F49D6` en claro, `#6360EB` de relleno y `#A4A1FF` de texto
  en oscuro (tabla abajo). Si se quiere el icono B sin cambiar la interfaz, el azul de hoy
  también convive con él.
- **Marca:** las tres piezas a una tinta con tres intensidades (50 %, 75 % y 100 %).
  Probé a separarlas con huecos y los huecos dibujaban una «T» (parecía una seta). Ojo: en
  acento sobre blanco, la pieza al 50 % se queda en 2,3:1. La identifica la pieza opaca,
  pero si se pide 3:1 por pieza hay que subir a 65 % / 85 %.

### C «Ventana»: la nube es donde están tus fotos

Un hueco con forma de cúmulo en una placa clara y, a través de él, una foto: cielo de
tarde, sol y tres colinas, las mismas que enseñan las miniaturas de Cámara del prototipo.
El borde de arriba del hueco hace sombra sobre la foto, así que se lee como una ventana
recortada en la placa, no como una pegatina.

- **Con «Finder de hoy»:** es el que más se parece a la dirección del rediseño. Placa
  neutra como Finder o Vista Previa, y el color solo en el contenido («el contenido manda;
  el cromo calla», «las fotos se miran»). Además une archivos (la placa) y fotos (lo que se
  ve por el hueco), que es lo que hace la app.
- **Pequeño:** a 32 px se ve la nube de color con el sol; a 16 px queda una nube violeta
  sobre blanco, legible pero la más débil de las tres. Por eso la ventana está ampliada un
  10 % sobre su trazado. En el Dock claro la placa blanca se separa del fondo por la
  sombra, como cualquier icono blanco de Apple; en el oscuro destaca mucho.
- **Riesgo:** puede sugerir «app de fotos» más que «tus archivos». Y en la barra de tareas
  clara de Windows la placa blanca casi desaparece (ver abajo).
- **Acento:** se queda el azul de hoy, porque el icono no impone un color: la placa es
  neutra y la foto es de muchos colores. Si se quiere un acento propio, el verde azulado de
  la colina (`#0F7480` / `#14808C` / `#4FC3CF`) pasa todos los pares, pero está a medio
  camino del verde, que en el prototipo se reserva para «terminado».
- **Marca:** el hueco como contorno de 2 unidades, el trazo de los iconos Lucide de la
  interfaz, con el sol y la colina dentro; es la que mejor convive con la barra lateral.
  A 20 px el sol y la colina están al límite; para 16 px o menos, mejor solo el contorno.

## Acento propuesto

Mismos pares y mínimos que el prototipo (`design/prototipo/README.md`, «Contraste»): 4,5:1
para todo texto, 3:1 para iconos, filas seleccionadas y anillos de foco. Lo genera
`node design/icono/herramientas/contraste.mjs --md`, que sale con 1 si algo no llega.

| Par | Mín. | Azul de hoy (A y C) | Índigo (B) | Verde azulado (alternativa de C) |
| --- | --- | --- | --- | --- |
| Claro · texto blanco sobre el relleno (fila seleccionada, botón) | 4,5 | #ffffff / #0a64e0 **5,37** ✓ | #ffffff / #4f49d6 **6,45** ✓ | #ffffff / #0f7480 **5,48** ✓ |
| Claro · texto blanco sobre el relleno con el ratón encima | 4,5 | #ffffff / #0957c4 **6,62** ✓ | #ffffff / #433dc0 **7,87** ✓ | #ffffff / #0b6570 **6,75** ✓ |
| Claro · enlace / texto de acento sobre el contenido | 4,5 | #0a64e0 / #ffffff **5,37** ✓ | #4f49d6 / #ffffff **6,45** ✓ | #0f7480 / #ffffff **5,48** ✓ |
| Claro · texto de acento sobre Actividad («Ver todo») | 4,5 | #0a64e0 / #f7f7f8 **5,01** ✓ | #4f49d6 / #f7f7f8 **6,02** ✓ | #0f7480 / #f7f7f8 **5,12** ✓ |
| Claro · fila seleccionada frente a la cebra | 3 | #0a64e0 / #f5f5f7 **4,93** ✓ | #4f49d6 / #f5f5f7 **5,92** ✓ | #0f7480 / #f5f5f7 **5,04** ✓ |
| Claro · icono de acento en la barra lateral translúcida | 3 | #0a64e0 / #ece9ea **4,45** ✓ | #4f49d6 / #ece9ea **5,35** ✓ | #0f7480 / #ece9ea **4,55** ✓ |
| Oscuro · texto blanco sobre el relleno | 4,5 | #ffffff / #1a6fe8 **4,68** ✓ | #ffffff / #6360eb **4,77** ✓ | #ffffff / #14808c **4,67** ✓ |
| Oscuro · texto blanco sobre el relleno con el ratón encima | 4,5 | #ffffff / #1563d4 **5,57** ✓ | #ffffff / #5753dc **5,71** ✓ | #ffffff / #10727d **5,64** ✓ |
| Oscuro · fila seleccionada frente a una normal | 3 | #1a6fe8 / #1e1e1e **3,56** ✓ | #6360eb / #1e1e1e **3,50** ✓ | #14808c / #1e1e1e **3,57** ✓ |
| Oscuro · fila seleccionada frente a la cebra | 3 | #1a6fe8 / #262627 **3,23** ✓ | #6360eb / #262627 **3,17** ✓ | #14808c / #262627 **3,24** ✓ |
| Oscuro · texto de acento sobre el contenido | 4,5 | #4c9aff / #1e1e1e **5,85** ✓ | #a4a1ff / #1e1e1e **7,24** ✓ | #4fc3cf / #1e1e1e **7,97** ✓ |
| Oscuro · texto de acento sobre Actividad | 4,5 | #4c9aff / #232324 **5,51** ✓ | #a4a1ff / #232324 **6,82** ✓ | #4fc3cf / #232324 **7,51** ✓ |
| Oscuro · icono de acento sobre un botón con borde | 3 | #4c9aff / #48484a **3,20** ✓ | #a4a1ff / #48484a **3,96** ✓ | #4fc3cf / #48484a **4,36** ✓ |
| Oscuro · icono de acento en la barra lateral translúcida | 3 | #4c9aff / #282727 **5,23** ✓ | #a4a1ff / #282727 **6,47** ✓ | #4fc3cf / #282727 **7,12** ✓ |

En oscuro el relleno tiene un margen muy estrecho con cualquier tono: para pasar a la vez
4,5:1 con texto blanco y 3:1 frente a `#262627`, la luminancia tiene que quedar entre 0,158
y 0,183. Los tres rellenos oscuros están ahí. Si se adopta el índigo, cambian los
primitivos `--o2-blue-*` de `design/prototipo/tokens.css` (y con ellos acento, selección,
foco, progreso e iconos de la barra lateral); los fondos tintados de «información» pueden
seguir en azul.

## Windows y Linux

`npx tauri icon` lee por defecto `./app-icon.png` y genera el `.icns`, el `.ico`, los PNG
y los `Square*Logo` desde un solo PNG de 1024. Con el PNG de macOS (con margen y sombra), el
`.ico` sale con el cuerpo al 80 % del cuadro y una sombra que a 16 y 24 px es un borde sucio.
Por eso cada concepto tiene su variante a sangre (`png/<concepto>-sin-margen-1024.png`, el
mismo SVG recortado al cuerpo y sin sombra), y su hoja la enseña en una barra de tareas a
48 · 32 · 24 · 16. Propuesta:

```sh
cp design/icono/png/<concepto>-1024.png app-icon.png
npx tauri icon                                   # macOS (.icns) y PNG de Linux
npx tauri icon design/icono/png/<concepto>-sin-margen-1024.png -o /tmp/icono-windows
cp /tmp/icono-windows/icon.ico /tmp/icono-windows/Square*Logo.png /tmp/icono-windows/StoreLogo.png src-tauri/icons/
```

Para Linux sirve el de macOS: GNOME y KDE también dejan margen alrededor del icono. Por
concepto:

- **A y B:** la variante a sangre funciona tal cual.
- **C:** en la barra de tareas clara de Windows (`#F3F3F3`) la placa blanca casi no se
  distingue del fondo y solo queda la nube; se lee, pero si se elige C, para Windows
  convendría una variante con un filete gris de 1 px en la placa o sin placa (solo la
  nube con su foto).

## iOS

Un icono de iOS va a sangre, cuadrado y sin transparencia: las esquinas las recorta el
sistema. Es la variante `png/<concepto>-ios-1024.png` (el cuerpo a sangre, sin su recorte
y sin sombra). `tauri icon` saca de ella los tamaños; los de iOS se copian a
`src-tauri/icons/ios/` y al proyecto de Xcode, sin el canal alfa que les deja:

```sh
npx tauri icon design/icono/png/c-ventana-ios-1024.png -o /tmp/icono-ios
for f in /tmp/icono-ios/ios/*.png; do
  ffmpeg -loglevel error -y -i "$f" -pix_fmt rgb24 -frames:v 1 "src-tauri/icons/ios/$(basename "$f")"
done
cp src-tauri/icons/ios/*.png src-tauri/gen/apple/Assets.xcassets/AppIcon.appiconset/
```

## Recomendación

**C «Ventana»**, con su marca de contorno en la interfaz y el azul de hoy como acento. Es
el único de los tres que dice lo que hace la app (tus archivos y, dentro de la nube, tus
fotos). Es el que más se parece al rediseño: placa neutra y el color en el contenido. Y en
un Dock lleno de nubes blancas sobre azul (iCloud, Tiempo, el icono de hoy) se distingue
sin depender del color de nadie. A cambio, es el más flojo a 16 px y pide la variante de
Windows con filete.

Si se prefiere lo más seguro y legible, **A**: no pide cambiar nada de la interfaz, pero
se parece a todo lo demás. Si lo que se quiere es una identidad propia fuerte y lejos del
azul de Telefónica, **B** con el índigo, aceptando un tono más desenfadado.

## Cómo regenerar

```sh
# Renders de 1024 (con margen, a sangre y para iOS) y hojas de contactos → png/ y hojas/
node design/icono/herramientas/hojas.mjs
# Contraste de los acentos (sale con 1 si algún par no llega)
node design/icono/herramientas/contraste.mjs [--md]
# Trazado del cuerpo (o de cualquier rectángulo de esquina continua: x y lado radio)
node design/icono/herramientas/squircle.mjs [100 100 824 185.4]
```

`hojas.mjs` usa el Playwright del arnés (`scripts/ui-harness/node_modules`, solo lectura)
con el Chrome del sistema y sin red, y `sips` de macOS para las reducciones. `tauri icon`
también reduce desde el mismo PNG de 1024, aunque con su propio filtro: lo que se ve en
las hojas es equivalente, no idéntico píxel a píxel.
