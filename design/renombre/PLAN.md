# Renombrar la app: «O2 Cloud» → «Cúmulo»

> **Decidido por el dueño (7 dic 2026):** la app pasa a llamarse **Cúmulo** con el icono
> **C «Ventana»** (`design/icono/c-ventana.svg`) y el acento azul actual. No habrá 0.5.7:
> el cambio de nombre e icono se hace en la rama `cli-v2-ux` y sale todo junto (CLI 2.x,
> llavero, rediseño, nombre e icono) como **Cúmulo 1.0.0**, sin versiones RC; la
> actualización desde la 0.5.6 se prueba con borradores sin publicar, con los pasos que
> ejecuta el actualizador (ver «Comprobaciones»). `main` sigue en 0.5.x solo para arreglos.

> **Implementado en `cli-v2-ux` (7 dic 2026).** Lo que se hizo distinto de este plan, o lo
> corrige:
>
> - **Hook de NSIS (§3):** el boceto guardaba en `$3` si había acceso en el escritorio,
>   pero `SetLnkAppUserModelId` (`utils.nsh`) usa `$0`–`$5`, así que al crear el acceso de
>   Inicio se perdía y el del escritorio no se creaba nunca. Va en `$R9` (y se guardan
>   `$0`–`$5`). Además borra `HKCU\Software\dabi\O2 Cloud` tras desinstalar: el
>   desinstalador solo la quita con la casilla de borrar datos, y §8 espera que no quede.
>   El boceto de §3 ya está corregido.
> - **Renombrado en macOS (§3):** `open` se espera (`status()`, como Tauri) en lugar de
>   `spawn()`, para deshacer el cambio si falla; la copia renombrada recibe
>   `--renamed-from-o2-cloud` y el front avisa «O2 Cloud ahora se llama Cúmulo…» (el toast
>   opcional de §4.B). Nada en builds de depuración. La «otra copia» solo cuenta si su
>   `Info.plist` lleva `es.dabi.o2cloud`, y el aviso sale en un toast al arrancar y en
>   Ajustes mientras exista (no una sola vez). Si no ha podido renombrarse, lo dice
>   Ajustes, sin toast. El comando es `app_copy_status`.
> - **Marca en la interfaz:** el «O2» de la barra superior pasa a ser la marca C
>   (`marca-c.svg`, en línea, color del acento) con «Cúmulo», y el diálogo de inicio de
>   sesión lleva encima la marca, «Cúmulo» y la descripción. Por eso, en el arnés (§4.C)
>   cambian **todas** las capturas (la barra superior sale en todas), no solo Ajustes y la
>   ruta del CLI; también el aviso de versión nueva («…de Cúmulo»).
> - **Ventana de inicio de sesión de O2:** «Iniciar sesión en O2 Cloud» (la opción [opc]
>   de §4.B): «O2 Cloud — …» parecía el nombre de la app.
> - **Iconos:** `icon.ico`, `Square*Logo.png` y `StoreLogo.png` salen de la variante a
>   sangre (`design/icono/README.md`); el resto, del PNG con margen.
> - Las versiones de §0 y §7 (0.5.7 desde `main`) quedan superadas por la decisión de
>   arriba: todo sale como 1.0.0. Las comprobaciones de §8 están, con los pasos exactos, en
>   `PENDING_TESTS.md` §38.


Plan de trabajo (7 dic 2026, rama `cli-v2-ux` @ `ae1a182`). Los números de línea
son de esa revisión; en `main` pueden variar (búscalos con `git grep`).

**Motivo.** «O2» es una marca de Telefónica. La app pasa a llamarse **Cúmulo**,
con la descripción **«Cliente para O2 Cloud y Movistar Cloud»**, y mantiene el
aviso de que no está afiliada a Telefónica, O2 ni Movistar.

**Decisiones fijas.** Se queda el identificador `es.dabi.o2cloud` (de él
dependen la carpeta de datos con `queue.json` y `library.json`, el permiso de
Fotos de macOS y los elementos del llavero). También se queda el CLI
(`o2cloud`, `o2cloud-cli`). Donde la interfaz habla del **servicio**
(«Conecta con O2 Cloud», «la raíz de O2 Cloud») puede seguir nombrándolo. El
**nombre y la imagen de la app** pasan a ser Cúmulo.

---

## 0. Resumen

- **Nombre recomendado:** `productName` **«Cúmulo»** en macOS y Windows. En
  Linux, **«Cumulo»** con `tauri.linux.conf.json`, porque un paquete `.deb` no
  admite la «ú». En el `.desktop` de Linux se muestra «Cúmulo» con una
  plantilla propia. Los archivos de la release tienen nombres ASCII
  (`Cumulo_<versión>_…`), fijados con `releaseAssetNamePattern` de
  `tauri-action`. El ejecutable sigue siendo `o2cloud-app` (no se fija
  `mainBinaryName`).
- **Actualizar sin dejar una segunda copia** exige preparar cada plataforma en
  la misma release que cambia el nombre:
  - **macOS:** el updater instala la versión nueva **en la ruta vieja**
    (`/Applications/O2 Cloud.app`). No crea una segunda copia, pero el Finder
    sigue mostrando «O2 Cloud». La app nueva se renombra sola a `Cúmulo.app`
    la primera vez que arranca, y se vuelve a abrir.
  - **Windows NSIS:** sin hacer nada se instala **al lado**
    (`%LOCALAPPDATA%\Cúmulo`), sin acceso en Inicio, y la copia vieja se queda.
    Un *hook* de NSIS desinstala la copia vieja y crea los accesos.
  - **Windows MSI:** sin hacer nada también se instala al lado, porque el
    `UpgradeCode` sale del nombre. Hay que **fijar el código viejo**
    (`fa59e285-d8c6-5eeb-93d8-d82a57b568c7`), y no cambiarlo nunca más.
  - **Linux .deb:** el paquete pasa de `o2-cloud` a `cumulo`. Con
    `Conflicts` + `Replaces: o2-cloud`, `dpkg` quita el viejo. Sin ellos la
    instalación falla, porque los dos paquetes traen `/usr/bin/o2cloud-app`.
  - **Linux AppImage:** se sobrescribe en su sitio. No hace falta nada.
- **El icono actual pone «O2»** en grande, sobre azul. Es el uso de la marca más
  visible y tiene que cambiar con el nombre. El icono nuevo se está diseñando
  aparte (`design/icono/`); aquí solo se explica cómo integrarlo.
- **Orden recomendado:** una release propia del renombre, la **0.5.7 desde
  `main`**, solo con el renombre y el icono, validada en las tres plataformas
  actualizando desde la 0.5.6. Después se hace merge en `cli-v2-ux`. Así la
  migración del nombre no coincide con la del llavero de la 2.x.
- **Recuento:** unos 60 puntos de cambio obligatorios: 50 líneas en 23
  archivos, 3 claves nuevas en `tauri.conf.json`, 2 en `release.yml`, 4
  archivos nuevos, el juego de iconos y entradas nuevas en ROADMAP y
  PENDING_TESTS. Hay unos 20 opcionales. Unas 35 menciones nombran al
  servicio y se quedan como están (§4).

---

## 1. Qué controla cada nombre

Versiones en uso: `@tauri-apps/cli` 2.12.4, que lleva **tauri-bundler
2.10.4**; `tauri` 2.12.5; `tauri-plugin-updater` 2.14.1; `tauri-action@v1`.
Lo que sigue sale del código de esas versiones.

| Ajuste | Hoy | Qué controla |
|---|---|---|
| `productName` (`tauri.conf.json:3`) | `O2 Cloud` | **macOS:** el nombre del `.app` (`bundle/macos/app.rs:58`), `CFBundleDisplayName` y `CFBundleName` (`app.rs:220-237`, salvo `bundle.macOS.bundleName` o un `Info.plist` propio que los pise), el `.dmg` y su volumen, y el `.app.tar.gz` del updater. Lo usan también el menú de la app y «Acerca de» (`tauri/src/menu/menu.rs:142-195`, `PackageInfo.name`). **Windows NSIS:** `PRODUCTNAME`, es decir el nombre del instalador, la carpeta por defecto `%LOCALAPPDATA%\<nombre>` (instalación por usuario, la que se usa), las claves `HKCU\…\Uninstall\<nombre>` y `HKCU\Software\dabi\<nombre>`, los accesos `<nombre>.lnk` y el nombre en «Aplicaciones instaladas». **MSI:** el nombre del producto, `C:\Program Files\<nombre>`, los accesos y el **UpgradeCode por defecto**: `uuid5(DNS, "<nombre>.exe.app.x64")` (`msi/mod.rs:623-633`). **Recursos del `.exe`:** `ProductName` y `FileDescription` (`tauri-build` `lib.rs:833-853`), que es lo que muestra el Administrador de tareas. **Linux:** el `Package:` del `.deb` (`heck::AsKebabCase`, `debian.rs:172`), `/usr/lib/<nombre>` (recursos, y también `resource_dir()` en ejecución, `tauri-utils platform.rs:315-333`), `<nombre>.desktop` y su `Name=`, el AppImage y su AppDir. **Todas:** los nombres de los artefactos y el prefijo de la carpeta temporal del updater en Windows. |
| `mainBinaryName` | sin fijar: `o2cloud-app` (el bin de Cargo) | `CFBundleExecutable`, `o2cloud-app.exe`, `/usr/bin/o2cloud-app`, y `Exec`, `Icon` y `StartupWMClass` del `.desktop`. **No se toca** (ver §5). |
| `app.windows[0].title` (`tauri.conf.json:16`) | `O2 Cloud` | Título de la ventana: barra de título, botón en la barra de tareas de Windows, Alt-Tab y Linux. |
| `identifier` | `es.dabi.o2cloud` | Datos y caché de la app, datos del WebView (con el `localStorage`), requisito de firma (TCC, llavero), AUMID de Windows y GUID de paquete MSI. **No se toca.** |
| `bundle.shortDescription` (hoy no existe), si no la `description` de `Cargo.toml:4` | `O2 Cloud desktop client` | `Comment=` del `.desktop` y descripción del `.deb`. |
| `<title>` de `index.html:7` | `O2 Cloud` | Título del documento. La ventana no lo usa, pero el arnés de UI lo comprueba. |

La app instalada hoy lo confirma (`plutil -p "/Applications/O2 Cloud.app/Contents/Info.plist"`):
`CFBundleName`/`CFBundleDisplayName` = `O2 Cloud`, `CFBundleExecutable` =
`o2cloud-app`, `CFBundleIdentifier` = `es.dabi.o2cloud`. Los artefactos de la
0.5.6 en GitHub se llaman `O2.Cloud_0.5.6_…`: GitHub cambia el espacio por un
punto, y la etiqueta conserva el nombre original.

---

## 2. La «ú»: qué aguanta cada formato y recomendación

### Evidencia

| Dónde | ¿«Cúmulo» funciona? | Por qué |
|---|---|---|
| macOS `.app`, `Info.plist`, `.dmg`, `codesign`, `tar` | Sí | Todo es UTF-8. El updater descarta el primer componente del tar (`updater.rs`: `entry.path()?.iter().skip(1)`), así que el nombre de dentro del `.app.tar.gz` le da igual. |
| NSIS | Sí | NSIS 3 Unicode; el `.nsi` se escribe en UTF-8 con BOM (`nsis/mod.rs`, `write_utf8_with_bom`). |
| MSI (WiX 3) | Sí | El MSI en `en-US` usa la página de códigos 1252 (`msi/languages.json`), que incluye la «ú». El error conocido de WiX (LGHT0311) solo sale con caracteres fuera de esa página. |
| Recursos del `.exe` | Sí | `tauri-winres` escribe el `.rc` con `#pragma code_page(65001)`. |
| **`.deb`** | **No** | `Package:` sale de `heck::AsKebabCase(productName)`. Comprobado con heck 0.5.0: «O2 Cloud» da `o2-cloud`, **«Cúmulo» da `cúmulo`** y «Cumulo» da `cumulo`. Un nombre de paquete solo puede tener `[a-z0-9+.-]` (Debian Policy §5.6.1), y `dpkg` rechaza `cúmulo`. Tauri escribe el `.deb` sin pasar por `dpkg-deb`, así que el fallo no saldría en CI: saldría al instalarlo. |
| `.desktop`, `/usr/lib/<nombre>`, AppImage | Funcionaría, pero mejor en ASCII | Rutas y nombres de archivo en Linux. Como el `.deb` obliga a usar ASCII en Linux, todo queda en ASCII. |
| **Nombres de los archivos en GitHub** | **Imprevisible** | GitHub cambia los nombres de los archivos subidos y no documenta cómo. `tauri-action` #860: con un `productName` acentuado («Generátor Ponúk») no se generaba `latest.json`; el arreglo suponía que GitHub quita las tildes. En #1187 los caracteres chinos desaparecían. La v1 pone el nombre real en la *label* (PR #1189) y supone que GitHub cambia `[^a-zA-Z0-9_-]` por `.`. Nuestro `latest.json` toma los nombres reales de los `.sig` descargados, así que funcionaría igual, pero el nombre de descarga no estaría bajo nuestro control. |
| URL de `latest.json` | No aplica si los nombres son ASCII | Con un nombre no ASCII, `reqwest`/`url` codifica la ruta con `%` por su cuenta. Con nombres ASCII no hay nada que codificar. |

### Recomendación

**`productName` «Cúmulo»** (en NFC, U+00FA) en `tauri.conf.json`, que es lo que
usan macOS y Windows. Allí el nombre se ve en el Finder, el Dock, el Launchpad,
«Acerca de», los menús «Ocultar/Salir de Cúmulo», Inicio, «Aplicaciones
instaladas» y el Administrador de tareas. **En Linux, `productName` «Cumulo»**
en `src-tauri/tauri.linux.conf.json`, que Tauri y `tauri-action` combinan solos
con la configuración base (`tauri-utils config/parse.rs:54-56`;
`tauri-action` `config.ts`, `mergePlatformConfig`), con una plantilla
`.desktop` que pone `Name=Cúmulo`. **Artefactos con nombre ASCII** gracias a
`releaseAssetNamePattern`.

Alternativa descartada: «Cumulo» en todas partes, con «Cúmulo» solo como
nombre visible. En Windows no hay forma de separar el nombre visible de
`PRODUCTNAME` sin copiar y mantener las plantillas de NSIS y WiX. En macOS el
Finder mostraría «Cumulo» salvo que se localice el nombre (`InfoPlist.strings`
y `LSHasLocalizedDisplayName`), que es frágil. Lo único que aporta, nombres ASCII
en los archivos de la release, ya se consigue con el patrón.

### Configuración exacta por plataforma

`src-tauri/tauri.conf.json` (base; macOS y Windows):

```jsonc
{
  "productName": "Cúmulo",                       // línea 3
  "app": { "windows": [ { "title": "Cúmulo", … } ] },   // línea 16
  "bundle": {
    "shortDescription": "Cliente para O2 Cloud y Movistar Cloud",
    "longDescription": "Cliente de escritorio no oficial para O2 Cloud y Movistar Cloud. No está afiliado a Telefónica, O2 ni Movistar.",
    "windows": {
      // El de «O2 Cloud»: sin él el MSI de Cúmulo se instala al lado. NO CAMBIARLO NUNCA.
      "wix": { "upgradeCode": "fa59e285-d8c6-5eeb-93d8-d82a57b568c7" },
      "nsis": { "installerHooks": "./windows/hooks.nsh" }
    },
    …lo que ya hay…
  }
}
```

(`fa59e285-…` lo ha dado `npx tauri inspect wix-upgrade-code` con la
configuración actual: «Default WiX Upgrade Code, derived from O2 Cloud». Para
«Cúmulo» saldría `f9a14048-…`, que es justo lo que hay que evitar.)

`src-tauri/tauri.linux.conf.json` (nuevo):

```json
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "Cumulo",
  "bundle": {
    "linux": {
      "deb": {
        "conflicts": ["o2-cloud"],
        "replaces": ["o2-cloud"],
        "desktopTemplate": "./linux/cumulo.desktop"
      }
    }
  }
}
```

`src-tauri/linux/cumulo.desktop` (nuevo; plantilla Handlebars que usan el
`.deb` y el AppImage, porque el AppImage pasa por `debian::generate_data`):

```ini
[Desktop Entry]
Categories={{categories}}
{{#if comment}}
Comment={{comment}}
{{/if}}
Exec={{exec}}
StartupWMClass={{exec}}
Icon={{icon}}
Name=Cúmulo
Keywords=O2;Movistar;Cloud;nube;
Terminal=false
Type=Application
```

(`Keywords` sirve para que quien busque «O2» en el lanzador encuentre la app.
Es opcional.)

Resultado por plataforma:

| | macOS | Windows NSIS | Windows MSI | Linux |
|---|---|---|---|---|
| Nombre visible | Cúmulo (Finder, Dock, menús, Fotos en Privacidad) | Cúmulo (Inicio, Aplicaciones, Administrador de tareas) | Cúmulo | Cúmulo (`Name=` del `.desktop`) |
| Ruta | `/Applications/Cúmulo.app` | `%LOCALAPPDATA%\Cúmulo` | `C:\Program Files\Cúmulo` | `/usr/bin/o2cloud-app`, `/usr/lib/Cumulo/…` |
| Ejecutable | `Contents/MacOS/o2cloud-app` | `o2cloud-app.exe` | `o2cloud-app.exe` | `o2cloud-app` |
| Paquete / identidad | `es.dabi.o2cloud` | `Uninstall\Cúmulo` | UpgradeCode `fa59e285-…` | paquete `cumulo` (sustituye a `o2-cloud`) |
| Archivo de la release | `Cumulo_<v>_universal.dmg`, `…_universal.app.tar.gz` | `Cumulo_<v>_x64-setup.exe` | `Cumulo_<v>_x64.msi` | `Cumulo_<v>_amd64.deb`, `…_amd64.AppImage` |

---

## 3. Instalaciones existentes: cómo pasan a Cúmulo

Ninguna plataforma necesita una release previa de preparación. Toda la
migración va en los instaladores nuevos y en la app nueva. La app vieja (0.5.x)
solo tiene que encontrar la release, y la encuentra: mismo endpoint, mismo
`latest.json` y mismas claves (`darwin-*-app`, `windows-x86_64-nsis|msi`,
`linux-x86_64-appimage|deb`).

### macOS (`.app.tar.gz` del updater)

**Qué hace el updater** (`tauri-plugin-updater` 2.14.1, `updater.rs`):
`extract_path_from_executable` saca la ruta del bundle del ejecutable en marcha
(`/Applications/O2 Cloud.app`). `install_inner` descomprime el tar **sin su
primer componente** (`skip(1)`) en una carpeta temporal del mismo volumen y la
**intercambia** con esa ruta (`renamex_np(…, RENAME_SWAP)`; si el sistema de
archivos no lo admite, dos `rename`). Al final hace `touch` del bundle. Por
tanto:

- **No hay segunda copia.** Cúmulo queda **en `/Applications/O2 Cloud.app`**.
- El permiso de Fotos y el llavero siguen igual: el requisito de firma es
  `identifier "es.dabi.o2cloud" and certificate leaf = H"c3dcfb53…"`
  (`codesign -d -r-`) y no depende de la ruta. Los datos están en
  `~/Library/Application Support/es.dabi.o2cloud` y el `localStorage` del
  WebView también va por el identificador. La marca
  `o2cloud.resumeQueueAfterUpdate` llega intacta y la cola se reanuda.
- **Pero el Finder, el Dock, el Launchpad y Spotlight muestran el nombre del
  archivo, «O2 Cloud».** El bundle no tiene nombre localizado, así que no
  muestran `CFBundleDisplayName`. La barra de menús usa `CFBundleName` y
  mostraría «Cúmulo». «Ocultar/Salir de …» usa
  `NSRunningApplication.localizedName` (muda 0.20, `macos/util.rs`) y
  probablemente diga «O2 Cloud». La mezcla hay que comprobarla a mano.

**Propuesta: la app se renombra sola al arrancar.** Se hace una vez, falla sin
romper nada y va antes de crear el `Builder`, porque `setup()` arranca la cola
enseguida (`lib.rs:45-53`):

1. Si el ejecutable está en `…/O2 Cloud.app/Contents/MacOS/` y junto a él **no**
   hay un `Cúmulo.app`, hace `rename("…/O2 Cloud.app", "…/Cúmulo.app")`. Luego
   abre la copia renombrada con `/usr/bin/open -n "…/Cúmulo.app"`, como hace
   Tauri en `process::restart_macos_app`, y el proceso termina sin arrancar
   nada.
2. Si el `rename` falla, se sigue con el nombre viejo. Puede fallar por falta de
   permiso (bundle de otro usuario), por ser de solo lectura (DMG montado, App
   Translocation) o por no poder abrir la copia (en ese caso se deshace el
   cambio). La app puede avisar en Ajustes: «Puedes cambiar el nombre de
   “O2 Cloud” a “Cúmulo” en Aplicaciones».
3. **Copias duplicadas** (alguien instaló el `.dmg` nuevo a mano y conservó la
   app vieja). Si la app corre desde `Cúmulo.app` y al lado hay un
   `O2 Cloud.app`, avisa una vez con un toast: «Hay una copia vieja, “O2 Cloud”,
   en Aplicaciones. Ciérrala y arrástrala a la Papelera». Opcionalmente puede
   moverla ella a la Papelera con `NSFileManager trashItemAtURL`, que se puede
   deshacer; hacen falta las *features* `NSFileManager`, `NSURL` y `NSError`
   de `objc2-foundation`, ya presente. Si corre desde `O2 Cloud.app` y existe
   `Cúmulo.app`, no toca nada y avisa igual.

Esquema (archivo nuevo `src-tauri/src/rename.rs`; se llama en la primera línea
de `run()` con `#[cfg(target_os = "macos")] if rename::rename_and_relaunch() { return; }`):

```rust
//! «O2 Cloud» se llama «Cúmulo» desde la 0.5.7. El updater cambia el contenido
//! del bundle pero conserva su ruta, así que la primera vez que la app nueva
//! arranca desde «O2 Cloud.app» se renombra a «Cúmulo.app» y vuelve a abrirse.
use std::path::PathBuf;

pub const OLD_BUNDLE: &str = "O2 Cloud.app";
pub const NEW_BUNDLE: &str = "Cúmulo.app"; // NFC

/// El .app que contiene el ejecutable, si la app corre desde uno.
pub fn current_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then(|| bundle.to_path_buf())
}

/// true si ha renombrado el bundle y abierto la copia renombrada: este
/// proceso tiene que terminar sin arrancar nada (ni la cola ni el CLI).
pub fn rename_and_relaunch() -> bool {
    let Some(bundle) = current_bundle() else { return false };
    if bundle.file_name() != Some(OLD_BUNDLE.as_ref()) {
        return false;
    }
    let target = bundle.with_file_name(NEW_BUNDLE);
    // APFS no distingue NFC de NFD al buscar: encuentra «Cúmulo.app» en ambas formas.
    if std::fs::symlink_metadata(&target).is_ok() {
        return false; // dos copias: lo dice el front
    }
    if std::fs::rename(&bundle, &target).is_err() {
        return false; // sin permiso, solo lectura, translocada…
    }
    match std::process::Command::new("/usr/bin/open").arg("-n").arg(&target).spawn() {
        Ok(_) => true,
        Err(_) => {
            let _ = std::fs::rename(&target, &bundle);
            false
        }
    }
}
```

Y un comando para el front (`legacy_app_copy` o similar) que devuelve la ruta
de la otra copia, si existe, para el toast del punto 3. Este código se queda
mientras pueda haber instalaciones 0.5.x, que pueden saltar directamente a
cualquier versión posterior. Es barato mantenerlo.

**Riesgos en macOS:**

- *App Management*: cambiar el nombre de un bundle en `/Applications`. El
  updater ya lo hace desde el propio proceso y con la misma firma, así que
  debería funcionar igual. Comprobar.
- El Dock: un icono fijado apunta con un *bookmark* que normalmente sigue el
  cambio de nombre. Comprobar.
- El llavero del CLI: el CLI pasa a estar en `…/Cúmulo.app/Contents/Resources/bin/macos/o2cloud`.
  La ACL va por el requisito de firma del CLI (`es.dabi.o2cloud.cli` + el
  certificado), no por la ruta, así que no debería volver a pedir la
  contraseña. Comprobar.
- Si hay dos copias abiertas a la vez, comparten `queue.json`. Por eso el
  renombrado hace `exit` antes de construir la app.

### Windows NSIS (`-setup.exe`, la instalación por defecto)

**Qué pasa si no se hace nada:**

1. El updater ejecuta el `setup.exe` nuevo con `/P /UPDATE /R` (y `/ARGS …`).
   Pasa los argumentos sin `/D` (`updater.rs`, `updater_parameters`;
   `config.rs`, `nsis_args`).
2. El instalador busca `HKCU\Software\dabi\Cúmulo` para la carpeta y
   `…\Uninstall\Cúmulo` para la versión anterior. No encuentra ninguna de las
   dos e **instala en `%LOCALAPPDATA%\Cúmulo`, al lado** de
   `%LOCALAPPDATA%\O2 Cloud`.
3. En modo actualización **no crea el acceso de Inicio**
   (`CreateOrUpdateStartMenuShortcut` sale si `$UpdateMode = 1`; solo
   actualiza un `Cúmulo.lnk` que no existe). Lo que queda en Inicio es
   «O2 Cloud», que abre la copia vieja.
4. Resultado: dos apps en «Aplicaciones instaladas». El acceso de siempre abre
   la vieja, que vuelve a ofrecer la actualización, y las dos comparten
   `%APPDATA%\es.dabi.o2cloud` (`queue.json`) y el WebView2 de
   `%LOCALAPPDATA%\es.dabi.o2cloud`.

**Arreglo: `src-tauri/windows/hooks.nsh`** (`bundle.windows.nsis.installerHooks`).
Después de instalar Cúmulo, si existe la instalación de «O2 Cloud», ejecuta su
desinstalador en silencio y en su sitio (`_?=`, como hace la plantilla de Tauri
en `PageLeaveReinstall`). Luego crea los accesos que el modo actualización no
crea:

```nsis
; Cúmulo se llamaba «O2 Cloud» hasta la 0.5.6. Con otro nombre de producto, el
; instalador de Tauri no ve aquella instalación (otra clave de desinstalación y
; otra carpeta), así que la quita aquí, después de instalar la nueva. Los datos
; (%APPDATA%\es.dabi.o2cloud, %LOCALAPPDATA%\es.dabi.o2cloud) y la sesión no se
; tocan: el desinstalador solo los borra si se marca su casilla, y en /S no la hay.
; SetLnkAppUserModelId (utils.nsh) usa $0-$5: el indicador va en $R9.
!macro NSIS_HOOK_POSTINSTALL
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $R9
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\O2 Cloud" "UninstallString"
  ReadRegStr $2 HKCU "Software\${MANUFACTURER}\O2 Cloud" ""
  ${If} $1 != ""
  ${AndIf} $2 != ""
  ${AndIf} $2 != $INSTDIR
    StrCpy $R9 0
    ${If} ${FileExists} "$DESKTOP\O2 Cloud.lnk"
      StrCpy $R9 1
    ${EndIf}
    ClearErrors
    ExecWait '$1 /S _?=$2' $0
    ${IfThen} ${Errors} ${|} StrCpy $0 2 ${|}
    ${If} $0 = 0
      ; En su sitio (_?=) el desinstalador no puede borrarse a sí mismo
      Delete "$2\uninstall.exe"
      RMDir "$2"
      ; Sin la casilla de borrar datos, el desinstalador deja esta clave
      DeleteRegKey HKCU "Software\${MANUFACTURER}\O2 Cloud"
    ${EndIf}
    ${If} $NoShortcutMode <> 1
      ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
        CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      ${EndIf}
      ${If} $R9 = 1
      ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
        CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $R9
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend
```

Notas:

- Las claves de registro se escriben a mano. El archivo se incluye en la línea
  36 de la plantilla, antes de los `!define`, y las macros se expanden al
  insertarse, cuando `MANUFACTURER`, `PRODUCTNAME` y `MAINBINARYNAME` ya
  existen.
- Se usa `HKCU` porque la instalación es por usuario (`installMode` por
  defecto). El desinstalador viejo, sin `/UPDATE`, también quita los accesos
  «O2 Cloud», los desancla y borra su clave de desinstalación. Su
  `DeleteAppUserModelId` vacía la *jump list* del AUMID `es.dabi.o2cloud`, que
  la app no usa.
- Si la app vieja sigue abierta (instalación manual), el desinstalador en `/S`
  la cierra a la fuerza (`CheckIfAppIsRunning`). Cuando viene del updater, la
  app ya salió (`std::process::exit(0)`) y antes pausó la cola.
- **Lo que no se recupera:** el **anclaje a la barra de tareas** de «O2 Cloud»
  queda roto o quitado. Hay que volver a anclar Cúmulo; decirlo en las notas.
- El hook se queda para siempre. Si no hay «O2 Cloud» instalado, no hace nada.

### Windows MSI

`UpgradeCode` = `uuid5(DNS, "<productName>.exe.app.x64")`. Con «Cúmulo» cambia
(`f9a14048-…`), y Windows trata el MSI como **otro producto: se instala al
lado**. Con **`bundle.windows.wix.upgradeCode` =
`fa59e285-d8c6-5eeb-93d8-d82a57b568c7`**, el `MajorUpgrade`
(`Schedule="afterInstallInitialize"`) desinstala «O2 Cloud» y su carpeta
`C:\Program Files\O2 Cloud` e instala «Cúmulo» en `C:\Program Files\Cúmulo`,
con accesos nuevos. El updater lo ejecuta como
`msiexec /i … /passive /promptrestart AUTOLAUNCHAPP=True`. **Este código no
puede cambiar nunca.** Conviene añadir una comprobación en CI (§4.A).

### Linux `.deb`

El paquete viejo es `o2-cloud` y el nuevo será `cumulo`, que para `dpkg` es
otro paquete. Los dos traen `/usr/bin/o2cloud-app`, así que **sin más,
`dpkg -i` falla** por conflicto de archivos. El updater hace exactamente
`pkexec dpkg -i package.deb` (`updater.rs`, `install_deb`). Con
**`Conflicts: o2-cloud` y `Replaces: o2-cloud`**, que es como Debian sustituye
un paquete entero (Policy §7.6.2), `dpkg` quita `o2-cloud` («considering
removing o2-cloud in favour of cumulo… yes») e instala `cumulo`. Tauri no pone
scripts `prerm`/`postrm`, así que no hay nada más que hacer. Después el
updater reinicia `/usr/bin/o2cloud-app`, que **existe porque el ejecutable no
cambia de nombre**. Los recursos pasan de `/usr/lib/O2 Cloud` a
`/usr/lib/Cumulo`, y la app los encuentra porque `PackageInfo.name` sale de la
misma configuración.

Riesgos: el anclaje en el dock de GNOME apuntaba a `O2 Cloud.desktop`, que
desaparece; hay que volver a anclar. Con `apt install ./Cumulo_….deb`, apt
pide confirmación para quitar `o2-cloud`.

### Linux AppImage

`install_appimage` sobrescribe el archivo en la ruta actual (`$APPIMAGE`). No
hay duplicados; el archivo conserva su nombre viejo (`O2.Cloud_0.5.x_amd64.AppImage`)
hasta que el usuario lo cambie. Si se integró en el escritorio (AppImageLauncher
o un `.desktop` hecho a mano), esa entrada sigue llamándose como antes.

### Instalación manual del instalador nuevo encima de la versión vieja

- **macOS:** arrastrar `Cúmulo.app` desde el `.dmg` deja dos copias. Lo cubre
  el punto 3 del renombrado.
- **Windows NSIS:** el hook se ejecuta igual (no depende de `/UPDATE`). En una
  instalación normal Tauri ya crea el acceso de Inicio antes del hook.
- **Windows MSI:** `MajorUpgrade` por el UpgradeCode fijado.
- **`.deb`:** `Conflicts`/`Replaces`.
- **AppImage:** el usuario borra el archivo viejo.

---

## 4. Cambios por área

Leyenda: **[app]** se cambia por Cúmulo; **[servicio]** se queda; **[opc]**
opcional.

### A. Configuración, empaquetado y CI

| Archivo:línea | Hoy | Cambio |
|---|---|---|
| `src-tauri/tauri.conf.json:3` | `"productName": "O2 Cloud"` | `"Cúmulo"` [app] |
| `src-tauri/tauri.conf.json:16` | `"title": "O2 Cloud"` | `"Cúmulo"` [app] |
| `src-tauri/tauri.conf.json` `bundle` | (no existe) | añadir `shortDescription` y `longDescription` (§2) |
| `src-tauri/tauri.conf.json` `bundle.windows.wix.upgradeCode` | (no existe) | `fa59e285-d8c6-5eeb-93d8-d82a57b568c7` (obligatorio) |
| `src-tauri/tauri.conf.json` `bundle.windows.nsis.installerHooks` | (no existe) | `./windows/hooks.nsh` |
| `src-tauri/tauri.linux.conf.json` | (nuevo) | §2 |
| `src-tauri/linux/cumulo.desktop` | (nuevo) | §2 |
| `src-tauri/windows/hooks.nsh` | (nuevo) | §3 |
| `src-tauri/Info.plist:6` | `O2 Cloud necesita acceso … a O2 Cloud.` | `Cúmulo necesita acceso a tu biblioteca de Fotos para subir los vídeos y fotos que elijas a O2 Cloud.` (la primera mención es la app, la segunda el servicio) |
| `src-tauri/Cargo.toml:4` | `description = "O2 Cloud desktop client"` | `"Cliente para O2 Cloud y Movistar Cloud"`. El `name = "o2cloud-app"` **no cambia**: de él dependen `bump-version.mjs:65,71` y la comprobación de versión de `release.yml`. |
| Iconos: `app-icon.png` y `src-tauri/icons/*` (52 archivos) | «O2» sobre azul | icono nuevo (`design/icono/`). Regenerar con `npx tauri icon <png de 1024>`, que sobrescribe `src-tauri/icons/` (también `ios/` y `android/`). |
| `.github/workflows/release.yml:106` | `--title "O2 Cloud $TAG"` | `--title "Cúmulo $TAG"` |
| `.github/workflows/release.yml` (paso *Build and upload*, `with:`) | (no existe) | `releaseAssetNamePattern: "Cumulo_[version]_[arch][setup][ext]"`. Resultado: `Cumulo_<v>_universal.dmg`, `…_universal.app.tar.gz(.sig)`, `…_x64-setup.exe(.sig)`, `…_x64.msi(.sig)` (sin `_en-US`; solo hay un idioma), `…_amd64.deb(.sig)`, `…_amd64.AppImage(.sig)`. Los sufijos que busca `updater-json` (`_universal.app.tar.gz`, `-setup.exe`, `.msi`, `.AppImage`, `.deb`) siguen sirviendo. |
| `.github/workflows/release.yml` (paso *Check tag and version*) | — | recomendado: que falle si `bundle.windows.wix.upgradeCode` no es `fa59e285-…` |
| `.github/workflows/release.yml:269` | `IDENTITY: O2 Cloud self-signed (dcarnicer)` | **No cambia.** Es el nombre del certificado. Uno nuevo cambiaría la firma, y todos perderían el permiso de Fotos y el «Permitir siempre» del llavero del CLI (`RELEASING.md` §«The macOS signing certificate»). Solo se ve en `codesign -dv`. |
| `.github/release-body.md:1-3` | «A native desktop client for **O2 Cloud / Movistar Cloud**…» | «**Cúmulo** is a native desktop client for **O2 Cloud and Movistar Cloud** (Telefónica España)…» |
| `.github/release-body.md:67-69` | «…is not affiliated with O2 or Telefónica.» | «Cúmulo is an independent GUI layer and is not affiliated with Telefónica, O2 or Movistar.» |
| `.github/release-body.md` (release del renombre) | — | sección «New name» con lo que pasa en cada plataforma (§7) |

### B. Código: textos y comportamiento

| Archivo:línea | Hoy | Cambio |
|---|---|---|
| `index.html:7` | `<title>O2 Cloud</title>` | `<title>Cúmulo</title>` [app] (se cambia a la vez que el arnés, §C) |
| `index.html:398` | `<h3>App O2 Cloud</h3>` | `<h3>Cúmulo</h3>` [app], con un `<p class="help">`: «Cliente para O2 Cloud y Movistar Cloud. No oficial: no está afiliado a Telefónica, O2 ni Movistar.» (recomendado; hoy el aviso solo está en la documentación) |
| `src/main.ts:5019` | «O2 Cloud necesita permiso para leer tu biblioteca…» | «Cúmulo necesita permiso…» [app] |
| `src/main.ts:6593` | «Hay una versión nueva de O2 Cloud: …» | «…de Cúmulo: …» [app] |
| `src/main.ts:6670` | «…Se usará al volver a abrir O2 Cloud.» | «…al volver a abrir Cúmulo.» [app] |
| `src-tauri/src/photos.m:233,261,321,416,447` | `@"O2 Cloud no tiene permiso para leer Fotos."` | `@"Cúmulo no tiene permiso para leer Fotos."` [app] (ya hay literales con tilde, p. ej. `:271`) |
| `src-tauri/src/lib.rs:25` | `"O2 Cloud listing and transfers"` | `"Cúmulo listing and transfers"` [app] (motivo de la actividad contra App Nap) |
| `src-tauri/src/lib.rs:34-36` + `src-tauri/src/rename.rs` (nuevo) | — | renombrado del bundle en macOS (§3) |
| `src-tauri/build.rs:5` (comentario) | «Photos permission to O2 Cloud itself» | «…to Cúmulo itself» |
| `src/main.ts` (nuevo, opcional) | — | toast único tras el renombrado: «O2 Cloud ahora se llama Cúmulo. Tus datos, la sesión y la cola siguen igual.» (marca en `localStorage`), y el aviso de copia duplicada |
| `src/main.ts:5337`, `src-tauri/src/commands.rs:5249` | `o2cloud-informe-…zip` | [opc] `cumulo-informe-…zip` |
| `src-tauri/src/cli.rs:22` | `USER_AGENT = "o2cloud-desktop/0.1"` | [opc] `concat!("cumulo/", env!("CARGO_PKG_VERSION"))`. Solo lo ve la API de GitHub; nada depende del valor. |
| `src-tauri/src/commands.rs:257` | `.title("O2 Cloud — Iniciar sesión")` | [servicio] Es la ventana de inicio de sesión **de O2**. Puede quedarse; [opc] «Iniciar sesión en O2 Cloud». |
| `src-tauri/src/photos.m:517` | dominio `@"O2CloudPhotos"` | [opc] interno |
| «CLI de O2 Cloud»: `index.html:417`, `src/main.ts:6515,7238`, `src-tauri/src/cli.rs:163,170,302,356`, `src-tauri/src/cli_schema.rs:478` | «El CLI de O2 Cloud…» | [servicio] Es «el CLI para O2 Cloud» (`o2cloud-cli`) y puede quedarse. [opc] unificar como «el CLI o2cloud», y entonces cambiar también `scenarios.mjs:979`. |

**Se quedan (nombran al servicio):** `src/main.ts:363` (raíz «O2 Cloud» de
la ruta), `:778` (lugar «O2 Cloud» en la barra lateral, la raíz de la cuenta,
como «iCloud Drive»), `:878`, `:881`, `:1202`, `:1372`, `:1382`, `:2267`
(álbum por defecto en la sesión multimedia), `:4422`, `:4871`, `:4920`,
`:5158`, `:5446`, `:5689`, `:5748`, `:5774` y los comentarios `:805`, `:855`,
`:1703`; `index.html:59` («Suelta para subir a O2 Cloud»), `:212` («Conecta
con O2 Cloud»); `src-tauri/src/commands.rs:226`, `:339` (O2 rechaza el
inicio de sesión), `:1573` («O2 Cloud (raíz)»), los tests `:5716`, `:6679`,
`:6685` y los comentarios `:277-279`; `src-tauri/src/transfer.rs:3107`
(test); los fixtures de `src-tauri/tests/fixtures/cli2/*` (salida del CLI). Son
unas 35. Para usuarios de **Movistar Cloud** quizá convenga un nombre neutro
(«tu nube») en la barra lateral y los diálogos. Es otra decisión; no forma
parte del renombre.

**Tests de Rust:** ninguno comprueba el nombre de la app. Los que comprueban
textos del servicio (`commands.rs:5716,6685`) no cambian.

### C. Arnés de UI (`scripts/ui-harness`, solo en `cli-v2-ux`)

| Archivo:línea | Cambio |
|---|---|
| `capture.mjs:99` y `a11y.mjs:139` | comprueban `"<title>O2 Cloud</title>"` para saber que el servidor es el de la app: pasar a `"<title>Cúmulo</title>"`, **en el mismo commit** que `index.html:7` |
| `fixture.mjs:475` | `path: "/Applications/O2 Cloud.app/Contents/MacOS/o2cloud"` → `"/Applications/Cúmulo.app/Contents/Resources/bin/macos/o2cloud"` (la ruta real del CLI incluido) |
| `scenarios.mjs:979` | «App O2 Cloud» → «Cúmulo» |
| `capture.mjs:2`, `a11y.mjs:2`, `package.json:5`, `README.md:3` | «…de O2 Cloud» → «…de Cúmulo» (comentarios y descripciones) |
| Se quedan | `fixture.mjs:1,103`, `mock-tauri.js:317`, `scenarios.mjs:237,264`, `a11y.mjs:668` (`t.sidebar("O2 Cloud")`): servicio. `capture.mjs:399`: describe la línea base anterior. |
| Capturas | volver a capturar y comparar (`compare.mjs`). Las diferencias esperadas son el encabezado de Ajustes y la ruta del CLI; con la marca nueva en la barra superior (nota del principio), cambian todas. |

### D. Scripts

| Archivo:línea | Cambio |
|---|---|
| `app.sh:2` | comentario «…the Cúmulo desktop app…» |
| `app.sh:7` | `APP_PATH="src-tauri/target/release/bundle/macos/Cúmulo.app"` |
| `app.ps1:2` | comentario. `:8` (`o2cloud-app.exe`) no cambia. |
| `scripts/bump-version.mjs` | nada (el paquete de Cargo sigue siendo `o2cloud-app`) |

### E. Documentación

| Archivo:línea | Cambio |
|---|---|
| `README.md:1` | `# Cúmulo` |
| `README.md:3` | «**Cúmulo** is a native, cross-platform desktop client for **O2 Cloud and Movistar Cloud**… (formerly «O2 Cloud Desktop»)» |
| `README.md:7` | mantener el aviso: «**Unofficial project.** Cúmulo is not affiliated with…» |
| `README.md:186-187` | `bundle/macos/Cúmulo.app`, `bundle/dmg/Cúmulo_<version>_aarch64.dmg` (los builds locales llevan la tilde; solo los de la release son `Cumulo_*`) |
| `README.md:194-195` | `Cúmulo_<version>_x64-setup.exe`, `Cúmulo_<version>_x64_en-US.msi` |
| `README.md:216` | `git tag -a v0.2.0 -m "Cúmulo 0.2.0"` |
| `README.md:234` | «(**Cúmulo → Actualizar y reiniciar**)» |
| `README.md:666` | «O2 Cloud and Movistar Cloud are trademarks of Telefónica. Cúmulo is an unofficial client, not affiliated…» |
| `README.md` (nuevo) | párrafo «Renamed from O2 Cloud»: qué pasa al actualizar en cada plataforma |
| Se quedan | `README.md:14,130,660` (servicio) y `:110` (ventana del CLI) |
| `RELEASING.md:1` | `# Releasing Cúmulo` |
| `RELEASING.md:132,274` | `-m "Cúmulo 0.2.0"` |
| `RELEASING.md:424-425` | `"/Volumes/Cúmulo/Cúmulo.app"` |
| `RELEASING.md` §6 y §7, checklist | nombres `Cumulo_<v>_…`; añadir la comprobación del UpgradeCode y la tabla de §8 en la release del renombre |
| Se quedan | `RELEASING.md:107,393,400-403,434-457`: nombre del certificado y de los secretos/archivos locales (`~/.tauri/o2cloud-app-*`). Añadir una línea que explique por qué el certificado sigue llamándose «O2 Cloud self-signed». |
| `WINDOWS.md:1` | `# Cúmulo en Windows` |
| `WINDOWS.md:158-159` | salidas `Cúmulo_…` |
| Se quedan | `WINDOWS.md:176` (ventana del CLI) y `:201-202` (registro de una prueba de la 0.1.0) |
| `LINUX.md:1` | `# Cúmulo en Linux (WSL2)`. Añadir: el paquete `.deb` se llama `cumulo` (sustituye a `o2-cloud`) y los recursos van en `/usr/lib/Cumulo`. Las rutas `~/o2cloud-app-linux` son del clon del repo y solo cambian si se renombra el repo. |
| `SECURITY.md:22-23` | «Cúmulo is a personal, unofficial client. It is not affiliated…» (`:17`, servicio, se queda) |
| `ROADMAP.md` | entrada del renombre |
| `PENDING_TESTS.md` | sección «Renombre a Cúmulo» con la lista de §8 |
| `design/prototipo/*.html` (títulos `:6` de los 5 HTML), `README.md:3`, `prototipo.css:2`, `tokens.css:2` | «— O2 Cloud» → «— Cúmulo» al implementar el rediseño. El elemento «O2 Cloud» de la barra lateral es el servicio. El prefijo CSS `o2-` es interno y puede quedarse. [opc] |
| `design/diagnostico/*` | **no se toca**: es el registro del estado anterior |
| Descripción del repo en GitHub (manual) | `gh repo edit --description "Cúmulo: unofficial desktop client for O2 Cloud and Movistar Cloud (Tauri + o2cloud-cli)."` |

---

## 5. Otros nombres ligados a «o2cloud»: qué se queda y por qué

| Qué | Dónde | Decisión |
|---|---|---|
| Identificador `es.dabi.o2cloud` | config | se queda (decisión fija) |
| Ejecutable `o2cloud-app` (`mainBinaryName` sin fijar, `name` de Cargo) | macOS `Contents/MacOS`, `.exe`, `/usr/bin` | **se queda.** Cambiarlo rompería el reinicio tras actualizar un `.deb` (se relanza `/usr/bin/o2cloud-app`), el `StartupWMClass` y los anclajes de Windows, sin ganar casi nada (se ve en `ps` y en la pestaña Detalles). Si algún día se cambia, que sea en una release aparte; NSIS sabe migrarlo (`OldMainBinaryName`). |
| Elemento del llavero del CLI `o2cloud-cli` | CLI | **no le afecta.** El nombre es del CLI y la app no lo toca. El acceso va por la firma del CLI (`--identifier es.dabi.o2cloud.cli` y el certificado del proyecto, `release.yml`), no por el nombre ni la ruta de la app. |
| Certificado «O2 Cloud self-signed (dcarnicer)» | firma de macOS | **se queda** (ver §4.A). Cambiarlo cuesta el permiso de Fotos y el «Permitir siempre» de todos. Si se quiere cambiar, mejor con la notarización (ROADMAP «Más adelante»), que ya obliga a cambiar la firma. |
| Clave del updater, secretos, `~/.tauri/o2cloud-app-*` | release | se quedan (son internos) |
| Esquemas de URL (`o2cloud://`, enlaces profundos) | — | **no hay** (no hay `deep-link` ni `CFBundleURLTypes`) |
| User-Agent `o2cloud-desktop/0.1` | `cli.rs:22` | [opc] cambiar (§4.B) |
| Archivos de log | — | la app no escribe logs propios (no usa `app_log_dir`). Los del CLI son suyos. |
| Caché `<cache>/es.dabi.o2cloud/o2cloud/` | `transfer.rs:2890-2897` | **se queda.** Tiene las partes de transferencias en curso, zips, miniaturas y listados; si se cambia se pierden. |
| Claves de `localStorage` `o2cloud.*` | `main.ts:380-382,3171` | **se quedan**, sobre todo `o2cloud.resumeQueueAfterUpdate`. La versión vieja la escribe antes de actualizar y la nueva tiene que leerla para reanudar la cola. |
| Carpeta oculta `/.o2cloud-gui` en la cuenta | `library.rs:22` | **se queda.** La comparten todos los equipos y versiones; cambiarla rompe la biblioteca. |
| Etiqueta de la ventana de login `o2cloud-login` | `commands.rs:235` | se queda (interna) |
| Nombre del repo `o2cloud-app` | GitHub | ver §6 |

---

## 6. ¿Renombrar el repo de GitHub?

**Recomendación: no hacerlo ahora.** Si se hace, que sea después del renombre
y de forma separada.

- **Por qué conviene esperar:** todas las versiones instaladas tienen el
  endpoint del updater fijo:
  `https://github.com/dcarnicer/o2cloud-app/releases/latest/download/latest.json`.
  Tras renombrar el repo dependerían de la redirección de GitHub. GitHub
  documenta que redirige «toda la información» y las operaciones de git, pero
  **no menciona expresamente las descargas de releases**, y la redirección se
  pierde **para siempre si alguna vez se crea otro repo `o2cloud-app`** en la
  cuenta. Además habría que cambiar enlaces (README, `release-body.md`,
  `THIRD_PARTY_NOTICES`, `LINUX.md`), remotos locales
  (`git remote set-url`) y la ruta de clonado de `LINUX.md`. También conviene
  cerrar antes cualquier trámite abierto con GitHub sobre este repo.
- **Por qué podría convenir:** «o2cloud» sigue en la URL. Es un uso
  descriptivo, como `o2cloud-cli`, mucho menos visible que el nombre y el
  icono de la app.
- **Si se hace:** renombrar el repo; comprobar con
  `curl -sIL https://github.com/dcarnicer/o2cloud-app/releases/latest/download/latest.json`
  que llega al repo nuevo; publicar una release con
  `"endpoints": [<nuevo>, <viejo>]` (el updater prueba los endpoints en orden).
  No reutilizar nunca el nombre viejo. El paquete de Cargo y el ejecutable no
  cambian.

---

## 7. Orden de trabajo y qué va en cada release

### Recomendado: release propia del renombre (0.5.7 desde `main`)

Motivos: separa la migración del nombre (identidad de instalación en las tres
plataformas) de la del llavero que trae la 2.x. Saca antes el arreglo de la
marca. La matriz de pruebas es pequeña: 0.5.6 → 0.5.7. La alternativa es
meterlo en la primera release de `cli-v2-ux` (0.6.0): un solo lanzamiento
«Cúmulo 0.6», pero con dos migraciones en el primer arranque.

1. **Icono** (`design/icono/` → PNG de 1024 → `npx tauri icon` →
   `app-icon.png` y `src-tauri/icons/`). Sin icono nuevo no conviene publicar:
   el «O2» del icono es lo más visible.
2. **Configuración** (§4.A): `productName`, `title`, descripciones,
   `upgradeCode`, `installerHooks`, `hooks.nsh`, `tauri.linux.conf.json`,
   `cumulo.desktop`, `Info.plist` y `Cargo.toml`.
3. **Renombrado en macOS** (`rename.rs` y la llamada en `run()`), y en el front
   el aviso de copia duplicada y el toast «ahora se llama Cúmulo».
4. **Textos** (§4.B), `app.sh`, `app.ps1`.
5. **CI**: título de la release, `releaseAssetNamePattern` y comprobación del
   UpgradeCode.
6. **Docs** (§4.E) y `release-body.md` con la sección «New name»:
   - *macOS:* «The app renames itself from “O2 Cloud” to “Cúmulo” in
     Applications the first time it starts; if it can't, rename it yourself.»
   - *Windows:* «The installer removes “O2 Cloud” and installs “Cúmulo”; pin
     it to the taskbar again.»
   - *Linux:* «The `.deb` package is now `cumulo` and replaces `o2-cloud`; the
     AppImage keeps its file name.»
   - *Todas:* «Your data, settings, queue and session are kept. Search for
     “Cúmulo”, not “O2”.»
7. **Comprobaciones locales** (§8, «Antes de etiquetar»), commit en `main`
   (sin PR), `npm run release:version -- 0.5.7`, tag y CI.
8. **Borrador** y pruebas de actualización 0.5.6 → 0.5.7 en las tres
   plataformas antes de publicar (§8). Imitan lo que hace el updater, así que
   no hace falta publicar para probar.
9. **Publicar** y cambiar la descripción del repo (`gh repo edit`).
10. **Merge de `main` en `cli-v2-ux`**. Los conflictos esperados están en
    `release-body.md`, README, RELEASING, ROADMAP y `release.yml` (pin del CLI).
    En la rama, en el mismo commit: arnés (§4.C) y nuevas capturas. Prototipo
    (§4.E) cuando se implemente.

### Qué tiene que ir en la release del renombre y qué se queda después

| Pieza | En la release del renombre | Después |
|---|---|---|
| `upgradeCode` fijado `fa59e285-…` | **obligatoria** | **para siempre** |
| Hook NSIS | **obligatoria** | se queda (no hace nada si no hay «O2 Cloud») |
| `Conflicts`/`Replaces: o2-cloud` | **obligatoria** | se queda (no molesta) |
| `productName` Linux «Cumulo» | **obligatoria** | se queda |
| Renombrado en macOS al arrancar | muy recomendable | se queda mientras pueda haber 0.5.x (una 0.5.x salta directa a la última) |
| `releaseAssetNamePattern` | recomendada | se queda |
| Icono | recomendado (mismo cambio de marca) | — |
| Repo renombrado y endpoints [nuevo, viejo] | **no** | opcional, release aparte (§6) |
| `mainBinaryName` | **no** | mejor no tocarlo (§5) |

No hace falta una release de preparación: la app vieja solo descarga y
ejecuta el instalador nuevo, y la migración entera viaja en él y en la app
nueva.

---

## 8. Comprobaciones manuales

### Antes de etiquetar (en el Mac)

- [ ] `npx tauri inspect wix-upgrade-code` informa del código fijado
      `fa59e285-d8c6-5eeb-93d8-d82a57b568c7` (override), no de uno derivado de «Cúmulo».
- [ ] Ninguna «ú» descompuesta (NFD):
      `LC_ALL=C grep -rn $'u\xcc\x81' --exclude-dir=node_modules --exclude-dir=target --exclude-dir=.git .`
      no encuentra nada.
- [ ] `npm run build`, `cargo test --locked` y, en `cli-v2-ux`, el arnés
      (captura y comparación; solo cambian el título, Ajustes y la ruta del CLI).
- [ ] `./app.sh build` → `src-tauri/target/release/bundle/macos/Cúmulo.app`;
      `plutil -p …/Info.plist`: `CFBundleName` y `CFBundleDisplayName` =
      Cúmulo, `CFBundleExecutable` = `o2cloud-app`, `CFBundleIdentifier` =
      `es.dabi.o2cloud`, y el texto de `NSPhotoLibraryUsageDescription`.
- [ ] Renombrado en local: **cierra antes la app instalada** (las dos copias
      compartirían `queue.json`) y deja la cola vacía o en pausa.
      `cp -R ".../Cúmulo.app" "/tmp/renombre/O2 Cloud.app" && open "/tmp/renombre/O2 Cloud.app"`
      → queda `/tmp/renombre/Cúmulo.app` y la app se abre una sola vez.
      Ciérrala y borra `/tmp/renombre` (una sola copia instalada).

### Borrador de la release

- [ ] Todos los archivos se llaman `Cumulo_<v>_…` (ASCII) y hay 11 más
      `latest.json` y `SHA256SUMS.txt`. `shasum -a 256 -c SHA256SUMS.txt` da OK.
- [ ] `latest.json`: versión y 8 plataformas que apuntan a esos archivos
      (`gh release download vX --pattern latest.json --output - | jq …`).
- [ ] Título de la release «Cúmulo vX».
- [ ] `.deb`: `dpkg-deb -f Cumulo_<v>_amd64.deb Package Conflicts Replaces Description`
      → `cumulo`, `o2-cloud`, `o2-cloud`, «Cliente para O2 Cloud y Movistar Cloud»;
      `dpkg-deb -c` contiene `usr/share/applications/Cumulo.desktop`
      (`Name=Cúmulo`) y `usr/lib/Cumulo/bin/linux-x86_64/o2cloud`.

### macOS: 0.5.6 → nueva (imitando el updater)

Con la app cerrada: copia de seguridad de `/Applications/O2 Cloud.app`;
`tar -xzf Cumulo_<v>_universal.app.tar.gz -C /tmp/x`; sustituye el
**contenido** manteniendo la ruta vieja
(`mv "/Applications/O2 Cloud.app" /tmp/backup/ && mv "/tmp/x/Cúmulo.app" "/Applications/O2 Cloud.app"`);
abre «O2 Cloud». Después de publicar, repetirlo con el updater de verdad.

- [ ] Queda **una sola** app: `/Applications/Cúmulo.app`; no hay `O2 Cloud.app`.
- [ ] Finder, Dock (también si estaba fijada), Launchpad y Spotlight dicen Cúmulo;
      la barra de menús, «Acerca de Cúmulo», «Ocultar Cúmulo» y «Salir de Cúmulo» también.
- [ ] El icono nuevo se ve en el Dock y en el Finder (si no, `touch` del bundle).
- [ ] La vista Fotos lista sin volver a pedir permiso; en Ajustes del Sistema →
      Privacidad → Fotos aparece «Cúmulo».
- [ ] La sesión sigue sin pedir la contraseña del llavero (`o2cloud` / `o2cloud-cli`).
- [ ] La cola se reanuda si estaba en marcha al actualizar; Ajustes muestra el
      CLI incluido en `…/Cúmulo.app/Contents/Resources/bin/macos/o2cloud`.
- [ ] `codesign -d -r- /Applications/Cúmulo.app` → mismo requisito
      (`identifier "es.dabi.o2cloud" and certificate leaf = H"c3dcfb53…"`).
- [ ] Copia duplicada: con `O2 Cloud.app` (0.5.6) y `Cúmulo.app` instaladas,
      abrir Cúmulo → avisa (o mueve la vieja a la Papelera, según lo elegido).
- [ ] Un `.dmg` nuevo montado se llama «Cúmulo» y contiene `Cúmulo.app`.

### Windows NSIS: 0.5.6 instalada con `-setup.exe` → nueva

Imitando el updater: `Cumulo_<v>_x64-setup.exe /P /UPDATE /R` (después, con
el updater de verdad).

- [ ] Existe `%LOCALAPPDATA%\Cúmulo\o2cloud-app.exe`; `%LOCALAPPDATA%\O2 Cloud` ya no existe.
- [ ] En Inicio está «Cúmulo» y no «O2 Cloud». Si había acceso en el
      escritorio, ahora es «Cúmulo».
- [ ] En «Aplicaciones instaladas» solo está «Cúmulo» (editor «dabi»); en el
      registro no quedan `HKCU\…\Uninstall\O2 Cloud` ni `HKCU\Software\dabi\O2 Cloud`.
- [ ] La app se abre sola tras instalar, con la cola, los ajustes y la sesión
      (Administrador de credenciales) intactos; `%APPDATA%\es.dabi.o2cloud` intacto.
- [ ] El Administrador de tareas muestra «Cúmulo». Hay que volver a anclar la
      app a la barra de tareas (anotarlo).
- [ ] Instalación manual (doble clic, sin `/UPDATE`) encima de «O2 Cloud»: el
      resultado es el mismo.

### Windows MSI: 0.5.6 instalada con `.msi` → nueva

Imitando el updater: `msiexec /i Cumulo_<v>_x64.msi /passive /promptrestart AUTOLAUNCHAPP=True`.

- [ ] Solo «Cúmulo» en «Aplicaciones instaladas»; `C:\Program Files\Cúmulo`
      existe y `C:\Program Files\O2 Cloud` no; accesos «Cúmulo».
- [ ] Datos, cola y sesión intactos.

### Linux

- [ ] `.deb`: con `o2-cloud` 0.5.6 instalado, `sudo dpkg -i Cumulo_<v>_amd64.deb`
      (lo mismo que hace el updater con `pkexec`) → «will remove o2-cloud in favour of cumulo»;
      `dpkg -l | grep -E 'o2-cloud|cumulo'` muestra solo `cumulo`; el menú dice
      «Cúmulo»; la app arranca (`/usr/bin/o2cloud-app`) y Ajustes encuentra el
      CLI incluido en `/usr/lib/Cumulo/…`. Después, con el updater de verdad.
- [ ] AppImage: actualizar desde la app reemplaza el archivo en su sitio y arranca.

### Después de publicar

- [ ] Actualizar de verdad desde la app 0.5.6 en el Mac (el flujo de siempre)
      y repetir lo de macOS.
- [ ] `gh repo edit --description …`; la página de la release y el README
      dicen «Cúmulo» y mantienen el aviso de no afiliación.
- [ ] Anotar los resultados en `PENDING_TESTS.md`.

---

## 9. Recuento

| Área | Obligatorio | Opcional | Servicio (se queda) |
|---|---|---|---|
| Configuración, empaquetado y CI (§4.A) | 13 (2 líneas + 3 claves en `tauri.conf.json`; `Info.plist`; `Cargo.toml`; 3 en `release.yml`; 2 en `release-body.md`; iconos) + 3 archivos nuevos | — | — |
| Código (§4.B) | 12 líneas (`index.html` 2, `main.ts` 3, `photos.m` 5, `lib.rs` 1, `build.rs` 1) + `rename.rs` | ~14 (informe ×2, UA, título del login, dominio de error, «CLI de O2 Cloud» ×8, toast) | ~35 |
| Arnés (§4.C) | 8 (4 funcionales + 4 de texto) + capturas | — | 6 |
| Scripts (§4.D) | 3 | — | — |
| Documentación (§4.E) | 22 (README 10, RELEASING 5, WINDOWS 3, LINUX 1, SECURITY 1, ROADMAP, PENDING_TESTS) | prototipo ~9, descripción del repo | — |
| **Total** | **≈ 62** (50 líneas en 23 archivos existentes + 3 claves nuevas de config + 2 claves nuevas de CI + 4 archivos nuevos + iconos + 2 entradas de docs) | **≈ 20** | **≈ 35** |

---

## Anexo: fuentes consultadas

- `tauri-bundler` 2.10.4 (dependencia exacta de `tauri-cli` 2.12.4, descargada de crates.io):
  `bundle/macos/app.rs` (nombre del `.app`, `Info.plist` y su mezcla con el del usuario),
  `bundle/windows/nsis/installer.nsi` (claves, `INSTDIR`, accesos en modo actualización, hooks,
  `PageLeaveReinstall`), `bundle/windows/msi/mod.rs` y `main.wxs` (UpgradeCode, `MajorUpgrade`),
  `bundle/linux/debian.rs` (`Package`, `Conflicts`/`Replaces`, `/usr/lib/<nombre>`),
  `bundle/linux/freedesktop/mod.rs` (`.desktop`, plantilla), `bundle/linux/appimage/linuxdeploy.rs`.
- `tauri-cli` 2.12.4: `src/inspect.rs` (`wix-upgrade-code`), `src/interface/rust/desktop.rs`
  (`rename_app` solo con `mainBinaryName`), `config.schema.json`.
- `tauri-plugin-updater` 2.14.1 (`~/.cargo/registry`): `updater.rs` (instalación en macOS,
  Windows, `.deb` y AppImage) y `config.rs` (argumentos de NSIS y MSI).
- `tauri` 2.12.5 (`menu/menu.rs`, `process.rs`), `tauri-utils` 2.10.2 (`platform.rs`,
  `config/parse.rs`), `tauri-build` 2.7.4, `tauri-winres` 0.3.7, `muda` 0.20.0, `heck` 0.5.0
  (probado: «Cúmulo» → `cúmulo`).
- `tauri-action` (main): `src/upload-release-assets.ts`, `src/utils.ts` (`ghAssetName`,
  `releaseAssetNamePattern`), `src/build.ts`, `src/config.ts`; issues #860 y #1187 y PR #1189.
- GitHub Docs, «Renaming a repository».
- Debian Policy §5.6.1 (nombre de paquete) y §7.6.2 (sustituir un paquete entero).
