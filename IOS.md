# Cúmulo en el iPhone (prototipo)

Rama `ios`, sin publicar. Sirve para responder a dos preguntas antes de seguir:
si el CLI funciona bien dentro de la app y **cada cuánto pide el SMS**.

Entra en O2 Cloud, recorre las carpetas (también Cámara) y enseña las fotos.
Solo lee: no sube, mueve ni borra. De los vídeos enseña la imagen fija.

## Cómo está hecho

- **Backend:** el mismo de escritorio. En iOS, `cli::run_inner` llama al CLI
  dentro del proceso (`src-tauri/src/embedded.rs`) en vez de lanzarlo; el resto
  de los comandos no se entera. Ver `src-tauri/vendor/README.md`.
- **Interfaz:** propia, en `src-ios/`. Comparte con `src/` los colores, los
  iconos y la lógica sin pantalla.
- **Login:** `src-tauri/src/ios_login.rs` y `login_ios.m`. Una vista web que
  recuerda el inicio de sesión de Telefónica, como un navegador. Primero prueba
  oculta; si Telefónica pide algo, se enseña. WebKit pierde las cookies «de
  sesión» cuando iOS cierra la app, así que se guardan aparte
  (`ios-sign-in.plist`: no se lee con el iPhone bloqueado ni entra en las copias
  de seguridad). Cerrar sesión lo borra todo.
- **Configuración:** `src-tauri/tauri.ios.conf.json` y el proyecto de Xcode en
  `src-tauri/gen/apple`. iOS 17 o posterior.

## Compilar

Hace falta Xcode con la plataforma iOS (`xcodebuild -downloadPlatform iOS`),
CocoaPods, libimobiledevice y los targets de Rust `aarch64-apple-ios` y
`aarch64-apple-ios-sim`.

```sh
npm install
src-tauri/vendor/fetch-cli.sh
npx tauri ios dev "iPhone 17"     # en el simulador
```

En un iPhone conectado, con el modo desarrollador activado y el equipo de
desarrollo de Apple en el entorno (no se guarda en el repo). Así la app lleva
todo dentro y funciona sin el Mac:

```sh
APPLE_DEVELOPMENT_TEAM=XXXXXXXXXX npx tauri ios build --export-method debugging
xcrun devicectl list devices
xcrun devicectl device install app --device <identificador> src-tauri/gen/apple/build/arm64/*.ipa
```

Sin firmar, para AltStore o SideStore, que lo firman con la cuenta de cada uno:

```sh
npx tauri ios build --target aarch64 --no-sign
```

## La prueba de la sesión

Ajustes dice cuándo fue el último SMS, cuántas veces se ha renovado sola la
sesión desde entonces y cuánto ha llegado a durar. Basta con abrir la app a
ratos durante una semana. Se apunta en el iPhone (`ios-logins.json`: la hora y
si hubo que enseñar el login), y no sale de él.

## Si se publica

- Un IPA sin firmar en las releases, para instalar con AltStore o SideStore.
  Compilado en GitHub Actions: uno hecho en un Mac lleva dentro las rutas de su
  carpeta de usuario.
- Etiquetas `ios-v…` y nunca marcada como «latest»: el actualizador de
  escritorio lee `latest.json` de esa release.
- Sin extensiones: con una cuenta gratuita de Apple cada una gasta un
  identificador.
