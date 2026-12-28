# Cúmulo en Linux (WSL2)

Esta nota recoge la prueba de la app en Linux x86_64 mediante **WSL2 + WSLg**.
No sustituye a una prueba en un escritorio Linux nativo, pero sirve para
comprobar que el código compila, que los tests pasan y que la interfaz Tauri se
abre y funciona fuera de macOS/Windows.

## Entorno probado

- Windows 11 x86_64 con WSL2 2.1.5.
- Ubuntu 24.04.1 LTS y WSLg 1.0.60.
- Rust 1.99.1 (`x86_64-unknown-linux-gnu`) instalado con rustup.
- Node 22.23.4 y npm 10.9.9.
- WebKitGTK 4.1 y GTK 3.
- CLI `o2cloud 0.8.0` de [`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli)
  compilado desde el código fuente (ver más abajo). Las pruebas de este
  documento se hicieron con 0.8.0. Ahora la app exige e incluye la **2.9.1**
  (esquema 2 del JSON); la 1.x ya no sirve. Las releases llevan el binario
  oficial `x86_64-linux-desktop`, que pide GLIBC 2.34 y funciona desde
  Ubuntu 22.04 (ver [CLI de Linux](#cli-de-linux)).

## Resultado

- `cargo check --all-targets`: correcto.
- `cargo test`: **38 tests, 0 fallos**. En Linux no se ejecuta el test
  específico de Windows, por eso son 38 y no 39.
- `npm run build`: correcto.
- `npm run tauri build -- --debug --no-bundle`: correcto.
- La app se abre bajo WSLg y carga una cuenta real **en modo lectura**: raíz,
  carpetas, búsqueda y navegación por teclado.
- «Subir desde Fotos» no está disponible en Linux, igual que en Windows.
- No se probaron subidas, descargas ni borrados en Linux; esos flujos se
  validaron en Windows y el código es común.

## Dependencias

En Ubuntu 24.04:

```bash
sudo apt update
sudo apt install -y \
  libwebkit2gtk-4.1-dev \
  build-essential \
  curl \
  wget \
  file \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  pkg-config \
  patchelf
```

Rust, sin `sudo`:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
  | sh -s -- -y --profile minimal
source "$HOME/.cargo/env"
```

## Compilar la app

Conviene trabajar en el sistema de archivos de Linux (`~/`), no en `/mnt/c`:
las compilaciones sobre el sistema de archivos de Windows son mucho más lentas.

```bash
git clone https://github.com/dcarnicer/o2cloud-app.git ~/o2cloud-app-linux
cd ~/o2cloud-app-linux
source "$HOME/.cargo/env"
npm install
sh src-tauri/vendor/fetch-cli.sh   # el CLI de la app de iPhone: Cargo pide su carpeta en todas partes
npm run tauri build -- --debug --no-bundle
```

El binario queda en:

```
~/o2cloud-app-linux/src-tauri/target/debug/o2cloud-app
```

Para abrirlo desde una sesión con WSLg:

```bash
cd ~/o2cloud-app-linux
source "$HOME/.cargo/env"
O2CLOUD_CLI="$HOME/o2cloud-app-linux/src-tauri/bin/linux-x86_64/o2cloud" \
  ./src-tauri/target/debug/o2cloud-app
```

No fuerces `GDK_BACKEND=wayland` ni `GDK_BACKEND=x11`: en WSLg, GTK elige el
backend que funciona (X11) si se deja el valor por defecto. Forzar Wayland falla
porque el socket de WSLg no está en `XDG_RUNTIME_DIR`, y forzar X11 puede fallar
al crear la ventana.

## CLI de Linux

Las releases incluyen el binario oficial de la 2.9.1
(`o2cloud-x86_64-linux-desktop.tar.gz`; hasta la 2.7.1 se llamaba
`o2cloud-x86_64-unknown-linux-gnu.tar.gz`), comprobado con el SHA-256 de su
`SHA256SUMS`. Se compila en Ubuntu 24.04, pero lo que exige de glibc acaba en
`GLIBC_2.34`: sus dos referencias a `GLIBC_2.39` (`pidfd_spawnp` y
`pidfd_getpid`, de la biblioteca estándar de Rust) son débiles, y el cargador
las salta si faltan. Así que arranca en Ubuntu 22.04 (2.35) y posteriores. El
flujo de release lo comprueba antes de incluirlo:

```bash
objdump -p o2cloud | awk '$4 ~ /^GLIBC_/ && $2 != "0x02" {print $4}' | sort -uV | tail -1
# GLIBC_2.34   (0x02 marca una referencia débil)
```

Las notas anteriores decían que desde la 0.13 pedía `GLIBC_2.39`; en la
1.9.1, la 2.2.0, la 2.2.1, la 2.3.0, la 2.5.0, la 2.6.0, la 2.7.0,
la 2.7.1, la 2.8.0 y la 2.9.1 esa cifra sale solo de esas referencias débiles.
Hasta la 0.5.x la app compilaba el CLI desde el código fuente en Ubuntu 22.04
por eso.

Los binarios `-headless` (x86_64 y aarch64; antes `-musl`) son estáticos y no piden glibc, pero
no tienen ventana de login ni llavero: son para un NAS o un servidor, no para
la app. La app no se publica para Linux ARM64.

El asset de v0.8.0–v0.12.0 **sí** pedía de verdad `GLIBC_2.43` y no arrancaba
en Ubuntu 24.04 (2.39):

```
o2cloud: /lib/x86_64-linux-gnu/libm.so.6: version `GLIBC_2.43' not found
```

Para compilar el CLI desde el código fuente (en un sistema más antiguo, o
para no depender del binario publicado):

```bash
git clone --depth 1 --branch v2.9.1 \
  https://github.com/danielperez9430/o2cloud-cli.git ~/o2cloud-cli
cd ~/o2cloud-cli
git rev-parse HEAD   # 0fd99c83ba95e450484b0d69bbd810a836101e4a
source "$HOME/.cargo/env"
cargo build --release --locked

mkdir -p ~/o2cloud-app-linux/src-tauri/bin/linux-x86_64
cp target/release/o2cloud \
  ~/o2cloud-app-linux/src-tauri/bin/linux-x86_64/o2cloud
chmod +x ~/o2cloud-app-linux/src-tauri/bin/linux-x86_64/o2cloud

~/o2cloud-app-linux/src-tauri/bin/linux-x86_64/o2cloud --version
```

Con el binario en `bin/linux-x86_64/o2cloud`, el bundle de Linux lo incluye y la
app lo encuentra sin definir `O2CLOUD_CLI`.

La compilación necesita los mismos paquetes que la app (WebKitGTK 4.1 y GTK 3,
por la ventana de login). El llavero de la 2.x no añade ninguno: en Linux usa
el Secret Service por D-Bus con `zbus`, escrito en Rust, sin `libdbus-1-dev`
ni OpenSSL.

## Sesión y llavero

Desde la 2.0 el CLI guarda los secretos de la sesión en el Secret Service del
escritorio (GNOME Keyring, KWallet) y el resto en `~/.config/o2cli/auth.json`.
La primera ejecución de una 2.x mueve allí sola una sesión de la 1.x; después,
una app 0.5.x (CLI 1.x) ya no puede leerla y pide volver a entrar.

- Sin Secret Service (un servidor, WSL sin un llavero en marcha), el CLI lo
  guarda todo en `auth.json`, como antes.
- `O2CLOUD_KEYCHAIN=0` hace lo mismo aunque haya llavero, y devuelve a
  `auth.json` una sesión que ya estaba en él. Sirve para un NAS, para tareas
  sin escritorio (cron por SSH) y para copiar una sesión a otra máquina.
- `o2cloud status` dice dónde está (`stored` en `--json`).

## Login bajo WSLg

La ventana de login del CLI **no funciona en WSLg**:

- En Wayland, `winit` falla con `Could not find wayland compositor`.
- En X11, tras instalar `libxkbcommon-x11-0`, falla con
  `GDK has not been initialized`.

La app Tauri sí funciona; el problema está en la ventana del CLI. Para probar la
cuenta en WSL se puede usar una sesión ya iniciada en otro equipo. Con la 2.x,
el `auth.json` de Windows no lleva los secretos (están en el Administrador de
credenciales): antes hay que devolverlos al archivo allí, en PowerShell, con
`$env:O2CLOUD_KEYCHAIN = "0"; o2cloud status`.

```bash
mkdir -p ~/.config/o2cli
cp /mnt/c/Users/<usuario>/AppData/Roaming/o2cli/auth.json \
  ~/.config/o2cli/auth.json
chmod 600 ~/.config/o2cli/auth.json
```

`auth.json` contiene un token de sesión: bórralo cuando termines de probar. En
un Linux nativo, `o2cloud login` debería abrir su ventana con normalidad.

## Rendimiento y avisos

- El primer `ls --json` sobre una cuenta de ~46.000 archivos tardó unos
  **2,5 minutos** en WSL2. En Windows fue más rápido; en un Linux nativo debería
  acercarse a los tiempos de macOS. Después, la app reutiliza la caché de
  listados.
- WSLg mostró avisos de `libEGL`/DRI3 y `failed to open /dev/dri/renderD128`.
  La app siguió renderizando con la ruta de software. En un escritorio con GPU
  no deberían aparecer.
- La ventana se capturó con X11 (`import -window …`) para comprobar que se
  pintaba correctamente.

## Paquetes: nombre en Linux

En Linux el `productName` es **«Cumulo»**, sin tilde
(`src-tauri/tauri.linux.conf.json`): el nombre del paquete `.deb` sale de él y
no admite la «ú». El lanzador muestra «Cúmulo» con la plantilla
`src-tauri/linux/cumulo.desktop` (`Name=Cúmulo`; `Keywords` incluye «O2»).

- El paquete `.deb` se llama **`cumulo`** y sustituye a **`o2-cloud`** (el de
  la app hasta la 0.5.6) con `Conflicts`/`Replaces: o2-cloud`: `dpkg -i`, lo
  que hace el actualizador con `pkexec`, quita el viejo e instala el nuevo. Sin
  eso fallaría, porque los dos traen `/usr/bin/o2cloud-app`.
- El ejecutable sigue siendo `/usr/bin/o2cloud-app`; los recursos (el CLI
  incluido) pasan de `/usr/lib/O2 Cloud/` a `/usr/lib/Cumulo/`, y la entrada
  del menú, a `Cumulo.desktop`. Un anclaje al dock hay que rehacerlo.
- El AppImage se actualiza en su sitio y conserva el nombre de archivo que
  tuviera.
- Los archivos de la release: `Cumulo_1.0.0_amd64.deb` y
  `Cumulo_1.0.0_amd64.AppImage` (hasta la 0.5.6, `O2.Cloud_…`).

Las rutas `~/o2cloud-app-linux` de esta nota son las del clon del repo, no de
la app.

## Pendiente

- Probar en un escritorio Linux nativo (GNOME/KDE, Wayland y X11).
- Completar el login del CLI en Linux.
- Probar subida, descarga, borrado y troceado en Linux.
- Generar bundles `.deb`/AppImage y revisar iconos/recursos (y la
  actualización de `o2-cloud` 0.5.6 a `cumulo`, `PENDING_TESTS.md` §38).
- Probar el binario oficial 2.9.1 que llevan las releases en Ubuntu 22.04 y
  24.04: login, la sesión en el Secret Service (GNOME Keyring, KWallet) y sin
  él (todo en `auth.json`).
