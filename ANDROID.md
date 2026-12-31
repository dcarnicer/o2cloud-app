# Cúmulo en Android

Para Android 10 o posterior, en teléfonos de 64 bits, y solo para cuentas de O2
Cloud. La primera versión es la 0.1.0. Está probada en el emulador, también con una
cuenta de verdad, pero **no en ningún teléfono**. El código está en la rama
`android`, con los otros archivos que aquí se citan.

## Instalarla

1. En el teléfono, descarga `Cumulo_…_android.apk` de la última release
   [`android-v…`](https://github.com/dcarnicer/o2cloud-app/releases).
2. Ábrelo. La primera vez, Android pide permiso para instalar apps desde el navegador, y
   puede avisar de que no conoce a quien la ha hecho: no está en Google Play.

Las versiones nuevas se instalan encima, sin perder nada. La app avisa en Ajustes cuando
hay una.

Es la app del iPhone: la misma interfaz y el mismo backend, así que lo que hace está en
[IOS.md](IOS.md). Aquí está lo que cambia. Los nombres `ios_*`, `src-ios` y `build:ios`
se quedan, y valen para los dos teléfonos.

## Cómo está hecho

- **Backend:** el mismo. El CLI va dentro de la app, como en el iPhone
  (`src-tauri/src/embedded.rs`).
- **Lo que se le pide a Android:** en Kotlin, en
  `src-tauri/gen/android/app/src/main/java/es/dabi/o2cloud`. Lo que en el iPhone son
  funciones de Objective-C, aquí las da `src-tauri/src/phone_android.rs` con los mismos
  nombres y las mismas formas: quien las llama no sabe en qué teléfono está.

  | Archivo | Qué hace |
  | --- | --- |
  | `CumuloApp.kt` | Lo primero: dice a Rust dónde están sus carpetas y lo carga. |
  | `Phone.kt` | La puerta entre Rust y Kotlin. Archivos: abrir, compartir y guardar. |
  | `MainActivity.kt` | La ventana: barras, teclado, botón de volver, selectores, permisos. |
  | `Login.kt` | El inicio de sesión de O2. |
  | `Photos.kt` | Las fotos del teléfono. |
  | `Uploads.kt` | Los selectores, la red y seguir subiendo fuera de la app. |
  | `Music.kt` | Los mandos de música y seguir sonando fuera de la app. |
  | `Waking.kt` | La copia automática con la app cerrada. |

- **Interfaz:** `src-ios/`. `phone.ts` dice en cuál está, y `android.ts` hace lo que
  en el iPhone hace WebKit: los márgenes de las barras, el botón de volver y los mandos
  de música.
- **La sesión** va en un archivo de la carpeta de la app, que Android no deja leer a las
  demás y cifra. No entra en las copias de seguridad.
- **Configuración:** `src-tauri/tauri.android.conf.json` (con su versión, aparte) y el
  proyecto de Gradle en `src-tauri/gen/android`.

## Lo que cambia

- **El botón de volver** cierra lo que esté encima (una hoja, el visor, una carpeta), va
  a Inicio y, desde ahí, deja la app detrás. No hay gesto propio desde el borde: es el de
  Android.
- **Guardar** deja el archivo en Descargas, sin preguntar. Compartir está aparte. Un
  documento o un PDF entero se abren con la app que tenga el teléfono.
- **Las fotos** salen de la galería, con el original entero (Android lo da sin el lugar
  si no se pide). La copia automática sube **solo lo de la cámara** (`DCIM`): lo de los
  chats, las capturas y otras apps no. No hay Live Photos.
- **La fecha en el nombre:** los de cámara de Android ya la llevan
  (`PXL_20261230_113045123.jpg`), y no se repite detrás.
- **Subir fuera de la app** no tiene límite de medio minuto: sigue con un aviso que dice
  por dónde va, aunque se quite la app de la lista de recientes. La música, en cambio, se
  para al quitarla.
- **ALAC y AIFF no suenan:** la vista web de Android no los sabe leer. La app lo dice y
  pasa a la siguiente. Se arregla descodificándolos en Rust.

### La copia automática con la app cerrada

Mejor que en el iPhone: Android despierta la app cuando entra una foto. En el emulador
está en O2 unos 10 segundos después de hacerla.

`Waking.kt` deja tres encargos a `JobScheduler`:

1. al entrar una foto o un vídeo;
2. si algo se quedó sin subir, a los 15 minutos, y cada vez más tarde;
3. cada 8 horas, por si se escapó algo.

La app se abre sin ventana (`Stand`: Tauri necesita una pantalla para arrancar, y esta no
se enseña nunca), mira, sube y se va. Si la sesión ha caducado, la renueva sola. Si O2
pide el SMS, sale un aviso, «La copia de fotos está parada», como mucho uno al día.

Si se cierra con «Forzar detención», Android no la despierta hasta que se abra. Y algunos
fabricantes (Xiaomi, Huawei, Samsung, OnePlus…) cierran apps para ahorrar batería: ahí
puede hacer falta quitar a Cúmulo la optimización de batería.

### Lo que pide Android

- **La página puede morir sola.** Android cierra su proceso cuando necesita memoria, y si
  no se le dice otra cosa, se lleva la app entera. `MainActivity` hace otra página
  (`Careful`), y lo que se estaba subiendo sigue.
- **El teclado tapa la página.** `MainActivity` la encoge, y las pestañas se esconden.
- **El tamaño de letra** solo lo mira la vista web al crearse: al cambiarlo se le dice.
- **El sonido lo pide la vista web.** Si lo pide también la app, se lo quita y la música
  se para nada más empezar.
- **Compartir** necesita la ruta exacta en `res/xml/file_paths.xml`.
- **Lo que se llama por su nombre desde Rust** hay que decirlo en `proguard-rules.pro`:
  si no, la compilación de publicar lo recorta.

## Compilar

Hace falta el SDK de Android (plataforma 36), el NDK 28, un JDK 17 y el target de Rust
`aarch64-linux-android`. `ANDROID_HOME`, `NDK_HOME` y `JAVA_HOME` dicen dónde están.

```sh
npm install
src-tauri/vendor/fetch-cli.sh
npx tauri android build --apk --target aarch64
```

Sale sin firmar, y así no se instala. Para probarla está el emulador, y para la gente,
[Publicarla](#publicarla).

## En el emulador

```sh
node scripts/android-sim/sim.mjs build      # la app de pruebas
node scripts/android-sim/sim.mjs up         # el emulador, sin ventana, y la instala
node scripts/android-sim/sim.mjs open real  # contra un O2 de mentira
node scripts/android-sim/sim.mjs down
```

`build release` compila la que se publica, recortada y optimizada, pero contra el O2 de
mentira. Lo demás, en `scripts/android-sim/README.md`.

Comprobado el 30 de diciembre de 2026 (Android 16, WebView 133), con datos inventados:

- **Entrar y moverse:** la bienvenida, el login, las cuatro pestañas, buscar con el
  teclado, los menús, el visor, tirar para recargar, girar, el tema oscuro, la letra
  grande y el botón de volver.
- **Archivos:** guardar en Descargas y compartir con otra app.
- **La música** sigue fuera de la app y con la pantalla apagada, pasa sola a la
  siguiente, con sus mandos y su portada en el aviso.
- **Subir:** fotos, un vídeo y archivos llegan byte a byte. Sin red espera, y sigue al
  volver. Con la respuesta de O2 perdida no repite nada.
- **La copia automática:** sube solo lo que falta, y no repite lo que subió otra app. El
  permiso para todas las fotos, para algunas y denegado.
- **Con la app cerrada:** una foto nueva sube sola, también con la sesión caducada. Si O2
  pide el SMS, el aviso lleva a la página de entrar, y al entrar sube lo que faltaba.

Y el 31 de diciembre, en el emulador, la versión de publicar **con una cuenta de verdad**:
entrar con el SMS y usarla, sin fallos a la vista.

## Lo que falta por ver

En un teléfono:

1. Cada cuánto pide el SMS.
2. Las fotos de una cámara de verdad: HEIC, vídeos HEVC, fotos en movimiento, y su fecha
   en O2.
3. Que no duplique lo que ya subió la app de O2 de Android.
4. Que Android la despierte tras una noche sin usarla, y en un Xiaomi o un Samsung.
5. Los mandos de los auriculares y de la pantalla de bloqueo, y que una llamada pare la
   música.
6. Android 10 a 15: en el emulador solo se ha visto el 16.

Para después: ALAC, 32 bits (`armv7`), actuar sobre varios archivos a la vez y descargar
carpetas.

## Publicarla

Los pasos están en `RELEASING.md`, «Releasing the Android app». Es un APK en las releases
de GitHub (`android-v…`), fuera de Google Play. Lo compila GitHub sin firmar
(`.github/workflows/android.yml`) y se firma en el Mac (`scripts/android-sign.sh`).

La **clave de firma** no sale de ese Mac. Android solo deja actualizar una app con otra
firmada con la misma: si se pierde, todos tienen que desinstalar y empezar de cero.
