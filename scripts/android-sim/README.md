# La app de Android, en el emulador

Como `scripts/ios-sim`, con el que comparte la página, los servidores y los archivos de
muestra (`shared.mjs`): el O2 de mentira, `open`, `js`, `control`, `there` y `uploads`
son los mismos, y están contados en su README. Todo va a `/tmp/cumulo-android-sim`
(`CUMULO_SIM_DIR`), y los puertos son 8797 y 8798: las dos pasadas pueden ir a la vez.

## La primera vez

Hace falta `ffmpeg`, y del SDK de Android: `platform-tools`, `emulator`,
`platforms;android-36`, `build-tools;36.0.0`, `ndk;28.2.13676358` y una imagen sin nada
de Google. `ANDROID_HOME`, `NDK_HOME` y `JAVA_HOME` (JDK 17) dicen dónde están.

```sh
sdkmanager "system-images;android-36;default;arm64-v8a"
avdmanager create avd -n cumulo -k "system-images;android-36;default;arm64-v8a" -d pixel_7
```

`CUMULO_AVD` es otro nombre de emulador, y `CUMULO_AVD_PORT`, otro puerto que el 5580.

## Lo que es de aquí

```sh
sim() { node scripts/android-sim/sim.mjs "$@"; }

sim build                 # la app de pruebas
sim build release         # recortada y optimizada como la que se publica
sim up                    # enciende el emulador, sin ventana, e instala
sim touch 'touch Fotos
long Bruma
swipe 540,1800 540,600
type hola
key BACK
wait 2
shot fotos'               # toques de verdad; `touch x,y`, en píxeles
sim screen                # los textos que hay a la vista, y dónde
sim log                   # lo que dice la app
sim services              # lo que tiene en marcha, y sus avisos
sim controls              # los mandos de música que ve Android
sim access all            # el permiso de Fotos: all, no o ask
sim originals             # llena la cámara y Descargas; `clear` lo quita
sim down
```

`node scripts/android-sim/docs-shots.mjs`, con el emulador encendido, rehace la imagen de
la documentación (`docs/screenshots/android.png`).

**`build release` es la que hay que pasar antes de publicar.** Android recorta de ella lo
que cree que no se usa, y lo que Rust llama por su nombre puede faltar sin que nada avise
al compilar.

## Qué mirar

Lo del iPhone (`scripts/ios-sim/README.md`, «Qué mirar»), y además:

1. **Volver**: con una hoja encima, en el visor, dentro de una carpeta y en Inicio.
2. **La página muerta**: `adb root` y `kill` a su proceso (`sandboxed_process`). A la
   vista, sale otra; detrás, lo que sube sigue, y al volver está.
3. **La copia con la app cerrada**: `key HOME`, `adb shell am kill es.dabi.o2cloud` y una
   foto nueva en `DCIM/Camera`. En menos de medio minuto está en `sim uploads`, y
   `dumpsys jobscheduler es.dabi.o2cloud` enseña los encargos. Con `expired`, igual; con
   `expired` y `asks`, el aviso.
4. **Sin red**: `adb shell cmd connectivity airplane-mode enable`.
5. **La letra**: `adb shell settings put system font_scale 1.5`, con la app abierta.
6. **En español**: `adb root`, `setprop persist.sys.locale es-ES`, `stop` y `start`.

## Lo que hay que saber

- Cada foto de prueba, con un tamaño distinto: dos iguales son la misma, y no sube.
- `clear` y otra vez `originals` no es una foto nueva: para la app es el mismo teléfono con
  las fotos en otro sitio.
- El reloj del emulador es el del Mac, y las fotos que se dejan llevan la hora de ahora.
- El emulador ocupa unos 3 GB en `~/.android`, y el SDK, unos 6.
