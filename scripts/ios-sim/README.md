# La app del iPhone, en el simulador

La pasada con la app de verdad: compilada, instalada en un iPhone del
simulador y tocada con toques de iOS. Lo que se ve en la página sin nada de
iOS se prueba antes, y más deprisa, con `scripts/ui-harness/ios.mjs`.

Hace falta Xcode con un simulador de iPhone, `xcodegen` y `ffmpeg`. Todo lo
que genera va a `/tmp/cumulo-ios-sim` (`CUMULO_SIM_DIR`), nada al
repositorio. Usa un «iPhone 17» sin ventana (`CUMULO_SIM_DEVICE`: otro nombre
o identificador) y los puertos 8787 y 8788 (`CUMULO_SIM_PORT`: el primero).

```sh
sim() { node scripts/ios-sim/sim.mjs "$@"; }

sim build                 # compila la app de pruebas (una para los dos modos)
sim up                    # enciende el iPhone y los servidores, e instala
sim open real             # el backend de verdad contra un O2 de mentira
sim open real fuera       # lo mismo, sin haber entrado
sim open mock             # el IPC simulado del arnés: fotos y música
sim open mock '{"…":1}'   # con otra configuración del arnés
sim down                  # lo para y lo apaga
```

Con la app abierta:

```sh
sim js 'await tab("Fotos"); return labels()'   # ayudas: driver.js
sim shot nombre                                # captura, en shots/
sim touch 'touch Abrir
wait 2
shot abierto'                                  # pasos: touch/Steps/Steps.swift
sim touch 'audit inicio'                       # la auditoría de accesibilidad
sim controls                                   # los mandos de música que ve iOS
sim control '{"offline":true}'                 # cómo se porta el O2 de mentira
sim originals                                  # llena Fotos y «En mi iPhone»
sim access ask                                 # el permiso de Fotos: all, no o ask
sim there                                      # lo que ya subió la app de O2
sim uploads                                    # lo que ha llegado subido
```

En los guiones de `js`, `ask(comando, datos)` llama al backend como la
interfaz, y `hear(evento)` va apuntando en `heard` lo que cuente.

`control` cambia: `offline` (no se llega a O2), `expired` (la sesión no
vale), `asks` (Telefónica pide el SMS), `rate` (bytes por segundo de los
archivos, al bajar y al subir), `cuts` (cuántas descargas o subidas se cortan
a la mitad), `lost` (de cuántas subidas se queda O2 el archivo sin que llegue su
respuesta) y `refuse` (O2 rechaza el siguiente cambio o la siguiente subida
con ese código). Lo que se le pide queda en `o2.log`.

`originals` hace cuatro fotos, una Live Photo, un vídeo y tres archivos, con
sus fechas. `uploads` compara con ellos, byte a byte, lo que ha llegado, y
dice con qué fecha. `there` pone en la cuenta cinco fotos como las dejaría otra
app: con la hora corrida, con ` (1)`, con otro nombre, editada, y una distinta que
pesa lo mismo. La cuenta de mentira empieza de nuevo al arrancar los servidores.

## Qué mirar

1. **Archivos**: abrir un PDF y un documento (Quick Look), compartir, «Guardar
   imagen» (pide permiso: `springboard Permitir`) y «Guardar en Archivos».
   Con `rate`, cancelar; con `cuts` 2, que lo reintente solo.
2. **Sesión**: `open real fuera` y entrar; `expired` y volver a abrir (entra
   sin enseñar nada); `expired` y `asks` (avisa, y «Entrar» lo enseña);
   cancelar.
3. **Sin red**: visitar las pestañas, `offline`, volver a abrir: lo guardado y
   el aviso, sin inicio de sesión. Al volver la red, el aviso se va solo.
4. **Volver**: `touch home`, cerrar y abrir: el mismo sitio. Y matar solo el
   proceso `com.apple.WebKit.WebContent` del simulador: se recarga.
5. **Música** (`open mock`): `home`, `lock`, y que pase a la siguiente;
   `sim controls` lleva «PreviousTrack» y «NextTrack». Girar y volver con el
   reproductor grande abierto: nada queda más ancho que la pantalla. Y con
   `open real`: las portadas y las calidades salen, `o2.log` dice que de cada
   canción solo se piden trozos, y Carpetas abre la que es un álbum como tal.
6. **Arranque**: `simctl ui … appearance dark|light` y grabar con
   `simctl io … recordVideo`: ni destello ni salto.

7. **Subir** (`open real`, tras `originals`): con «Añadir», fotos y archivos,
   y `sim uploads`: los mismos bytes, la fecha del original y, de la Live
   Photo, sus dos archivos. Otra vez las mismas: no se repiten.
   - **Permiso**: con `access ask`, los tres botones (`springboard Seleccionar
     fotos`…); con acceso a algunas, elegir también otra. Con `access no`, el
     aviso lleva a Ajustes. Cerrar los selectores con su botón y deslizando.
   - **A medias**, con `rate`: pausar, quitar, «Quitar todo», cerrar la app y
     abrirla; con `cuts`, que lo reintente (al minuto); `refuse` con
     `MED-1000`; `offline`; `expired` y `asks`, y entrar.
   - **Segundo plano**: `sim touch home` y esperar más de medio minuto. Lo que
     subía vuelve a la cola, sin pausa ni fallo, y sigue solo al volver.
   - **Los archivos elegidos** se copian en `ios-picked`, en los datos de la
     app: ahí no queda nada de lo que ya ha subido o se ha quitado.
8. **La copia automática** (`access all`): con un simulador sin nada de pasadas
   anteriores, activarla en Ajustes (o `ask("ios_backup_set", { enabled: true,
   videos: true, liveVideos: false })`), y después `there` y `originals`. Al volver a
   la app suben solo la foto 3 y el vídeo: `sim uploads`.
   - Abrir otra vez, y desinstalar, instalar y activar: no sube nada más.
   - «Subir también las anteriores», con `cuts` y con `lost`: cada una, una vez.
     Tras una respuesta perdida espera diez minutos.
   - Quitar una de «Subidas», cerrar sesión y volver a entrar, `offline`,
     `expired`: sigue donde iba, sin repetir.

## Lo que hay que saber

- Los sonidos salen por los altavoces del Mac: los de muestra son mudos.
- El portapapeles es el del Mac: no toques «Copiar».
- El O2 de mentira tiene unas pocas fotos y canciones (un M4A con su portada
  dentro, un MP3 con ella en su carpeta): la compilación de pruebas acepta sus
  enlaces. Para una cuenta con de todo está `open mock`.
- Al abrirse, la app vuelve a donde estaba: los pasos no empiezan siempre en
  Inicio.
- Con `open real` la sesión va a un archivo, no al llavero: es el modo de
  pruebas del CLI.
- Si cambia `src-tauri/Info*.plist`, la compilación cambia también
  `gen/apple/o2cloud-app_iOS/Info.plist` (Tauri se los junta): se confirma.
- El simulador no cifra con el bloqueo ni pinta el reproductor en la pantalla
  bloqueada: eso, en un iPhone.
- Tampoco tiene la tarea con la que iOS 26 deja seguir las subidas en segundo
  plano (`BGContinuedProcessingTask`), ni las que despiertan la app para la
  copia automática: ahí se prueban solo los segundos que da a cualquier app. Ni datos móviles: `network_changed(2)`, de
  `ios_uploads.rs`, llamada con `lldb`, hace como si los hubiera.
- Instalar la app puede cambiar de sitio sus datos: `simctl get_app_container`
  otra vez antes de mirarlos.
