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
```

`control` cambia: `offline` (no se llega a O2), `expired` (la sesión no
vale), `asks` (Telefónica pide el SMS), `rate` (bytes por segundo de los
archivos), `cuts` (cuántas descargas se cortan a la mitad) y `refuse` (O2
rechaza el siguiente cambio con ese código). Lo que se le pide queda en
`o2.log`.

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
   reproductor grande abierto: nada queda más ancho que la pantalla.
6. **Arranque**: `simctl ui … appearance dark|light` y grabar con
   `simctl io … recordVideo`: ni destello ni salto.

## Lo que hay que saber

- Los sonidos salen por los altavoces del Mac: los de muestra son mudos.
- El portapapeles es el del Mac: no toques «Copiar».
- Con el O2 de mentira no hay miniaturas ni música: la app solo da a la página
  enlaces de O2. Para eso está `open mock`.
- Al abrirse, la app vuelve a donde estaba: los pasos no empiezan siempre en
  Inicio.
- Con `open real` la sesión va a un archivo, no al llavero: es el modo de
  pruebas del CLI.
- Si cambia `src-tauri/Info*.plist`, la compilación cambia también
  `gen/apple/o2cloud-app_iOS/Info.plist` (Tauri se los junta): se confirma.
- El simulador no cifra con el bloqueo ni pinta el reproductor en la pantalla
  bloqueada: eso, en un iPhone.
