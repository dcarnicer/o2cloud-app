# Pruebas pendientes

Estado a 19 nov 2026. Entorno probado: macOS 27, Apple Silicon, una sola máquina.
La sincronización real entre dos Macs queda pendiente por falta de un segundo equipo;
el merge entre dispositivos se ha simulado con un snapshot y un `device_id` distintos.

## Ya validado (contexto)

- [x] Conflicto al subir a la raíz un archivo que ya estaba en otra carpeta.
- [x] Opción **Subir copias**: dos copias en O2 y entrada en la biblioteca.
- [x] Merge de un snapshot de un segundo dispositivo simulado (2 entradas / 2 dispositivos).
- [x] Reconciliación: poda de una copia fantasma y republicación del snapshot limpio.
- [x] Vista de Fotos: permiso, listado de 2.617 vídeos, badges y contador de ya subidos.
- [x] Creación y subida de snapshots a `/.o2cloud-gui/library/`.
- [x] Subida real desde Fotos, incluyendo un original que solo estaba en iCloud.
- [x] Subida de una carpeta con `.txt`, imagen y subcarpeta; estructura, tamaños y hashes.
- [x] Conflicto por archivo: dos duplicados, se sube solo el marcado.
- [x] Borrar `.o2cloud-gui` y comprobar que la app la recrea con una subida nueva.
- [x] Reconciliar desde la UI tras borrar copias en O2.
- [x] Periodo de gracia de la poda: las entradas recientes se conservan y las antiguas se podan.
- [x] Conflicto por archivo con dos vídeos de Fotos y con un PNG local.
- [x] Caché en disco del listado: raíz visible en 2 s con aviso de actualización.
- [x] Snapshots por delta y compactación: dos deltas y un snapshot completo final.
- [x] Olvidar biblioteca con snapshot real y reconstruirla con una subida nueva.
- [x] Indexar manifiestos antiguos: 3 vídeos grandes recuperados por hash.
- [x] Hash preflight opcional de archivos no multimedia y duplicados renombrados.
- [x] Filtros de Fotos por álbum, favoritos y rango de fechas.
- [x] Paginación de Fotos con páginas de 300 y «Mostrar más».
- [x] Miniaturas de Fotos bajo demanda en la lista.

## Pendiente

### 1. Subida real desde Fotos (UI) — validada 28 oct 2026

- [x] Abrir la app y conceder permiso de Fotos si macOS lo pide.
- [x] Abrir «＋ Subir» → «Desde Fotos…».
- [x] Elegir un vídeo pequeño de prueba y seleccionarlo.
- [x] Pulsar «Subir seleccionados».
- [x] Verificar:
  - [x] aparece en Transferencias y termina en «Subido».
  - [x] el archivo está en la carpeta destino de O2.
  - [x] la biblioteca local registra una fuente `photos` con `captured_at`.
  - [x] se sube un snapshot nuevo a `.o2cloud-gui/library`.

Resultado: `ScreenRecording_01-01-2026 10-00-00_1.mp4`, 33.850.613 bytes,
subido a `/__Test3__` y con el mismo tamaño en O2 (id 1551013127).

Notas:

- Tras recompilar la app, macOS puede volver a pedir el permiso de Fotos. Es una
  limitación de la firma ad-hoc, no un fallo de la app. `app.sh` firma el bundle
  completo para que TCC pueda atribuir el permiso.
- El diálogo de privacidad de macOS no acepta clics ni teclas sintéticas: hay que
  concederlo manualmente.
- No usar un vídeo personal sin querer subirlo de verdad.

### 2. Original solo en iCloud — validada 28 oct 2026

- [x] Elegir un vídeo que no esté descargado localmente.
- [x] Subirlo desde Fotos.
- [x] Verificar que la app espera la descarga de iCloud y termina correctamente.
- [x] Comprobar el tamaño y que el original llega a O2.
- [x] Comprobar el espacio libre: se necesitaba aproximadamente su tamaño libre.

Resultado: `00000000-0000-0000-0000-000000000001.mp4`, 21.823.721 bytes.
No estaba entre los originales locales de la fototeca. La descarga fue rápida y
no dio tiempo a capturar la fase «Descargando de Fotos…», pero el archivo llegó
completo y con el tamaño correcto.

### 3. Carpetas y archivos no multimedia — validada

- [x] Crear una carpeta local pequeña con un `.txt` y una foto o vídeo.
- [x] Subirla con «＋ Subir» → «Carpeta…».
- [x] Verificar la estructura remota.
- [x] Confirmar que las carpetas siguen usando solo nombre + tamaño en la carpeta
      destino, sin preflight de hash: una segunda subida de la misma carpeta se
      omitió por nombre+tamaño y el contenido remoto conservó la versión antigua.
- [x] Subir un archivo no multimedia individual y comprobar que su hash se registra
      después: `nuevo.txt` (41 B) quedó con `sha256: 2100e7e3…` y
      `source: "file"` en la biblioteca.
- [x] Hash preflight opcional de no multimedia: con «Hashear otros archivos
      antes de subir» activado, `original.txt` (1.800 B, `f31dcd34…`) subido a
      `/__HashTestA__` se detectó como `renamed.txt` al intentar subirlo a
      `/__HashTestB__`; el diálogo mostró la copia de A y «Saltar» no subió
      nada. Sin la opción se mantiene la comprobación por nombre+tamaño.

Resultado de la carpeta original: `/__Prueba3__/o2-prueba/` con `nota.txt`,
`icono.png` y `sub/otra.txt`; tamaños y hashes coinciden. La biblioteca registró
los tres como `source: "file"`. En la repetición,
`/__FolderTest__/o2-recreate/recrear.txt` se omitió por nombre+tamaño y
`nuevo.txt` individual registró su hash correctamente.

### 4. Sincronización real entre dos Macs

- [ ] En el Mac A, subir un archivo y sincronizar la biblioteca.
- [ ] En el Mac B, iniciar sesión y sincronizar.
- [ ] Comprobar que aparece el snapshot de A y que el `device_id` es distinto.
- [ ] Abrir Fotos en B y verificar que el archivo coincide por huella/hash.
- [ ] Intentar subir el mismo archivo en B y comprobar el diálogo de conflicto.
- [ ] Comprobar que los snapshots de ambos dispositivos se conservan.

### 5. Casos de biblioteca

- [x] Probar «Saltar duplicados» con un caso real de Fotos.
- [x] Borrar copias en O2 y ejecutar «Reconciliar con O2» desde la UI.
- [x] Borrar `.o2cloud-gui` y comprobar que la app la recrea con una subida nueva.
- [x] Snapshots incrementales/compactación: cada lote sube un delta; tras 8
      snapshots propios se sube uno completo y se borran los antiguos. Los IDs
      antiguos también se limpian del mapa local. Probados dos deltas (746 y
      747 B) y la compactación a un snapshot de 1.370 B. Falta validarlo con
      dos equipos.
- [x] Olvidar/reconstruir la biblioteca: probado con un snapshot real. Olvidar
      dejó 0 entradas, `folder_id: null` y la carpeta remota vacía; una subida
      nueva recreó el snapshot y la entrada.
- [x] Elección por archivo en el conflicto: probado con dos vídeos de Fotos y
      con un PNG local; se subió solo el marcado.
- [x] Indexar hashes de manifiestos `.o2manifest.json` antiguos: encontrados
      `IMG_0002.MOV` (6,58 GB), `IMG_0005.MOV` (7,23 GB) y `IMG_0006.MOV`
      (4,40 GB) en `/Videos`, con `source: "manifest"` y snapshot nuevo.
- [ ] Concurrencia: dos dispositivos subiendo a la vez (requiere dos equipos).
- [x] Periodo de gracia de la poda y reloj desajustado: probado con una copia
      reciente, otra con fecha futura y otra antigua; las dos primeras se
      conservan y la antigua se poda.
- [ ] Limpieza de snapshots antiguos en la papelera de O2: el CLI no puede
      vaciarla; queda como paso manual desde la web.

### 6. Fotos: pulido

- [x] Miniaturas: 64 px bajo demanda para las filas visibles, con el icono
      como respaldo si PhotoKit no tiene una miniatura local.
- [x] Cancelar una descarga de iCloud: botón «Cancelar» en la fila mientras
      PhotoKit exporta. No se pudo ver la fase con un original grande porque
      los probados ya estaban en caché; falta una prueba con descarga real.
- [x] Comprobar espacio libre antes de descargar un original: la app exige el
      tamaño del vídeo más 128 MB y falla la transferencia con un mensaje claro
      si no hay sitio. No se ha forzado un disco lleno en la prueba real.
- [x] Filtros por álbum, favoritos y rango de fechas: «Berlín» mostró 0 vídeos,
      «Solo favoritos» 9, y del 25/10/2026 al 25/10/2026 quedaron 3 vídeos
      (180 MB, 1 ya en O2). Al abrir Fotos, el rango se precarga del 29/09/2026
      al 29/10/2026; la casilla «Por fecha» filtra a 14 vídeos y «Limpiar»
      vuelve a los 300 de 2.619.
- [x] Paginación real: páginas de 300 desde PhotoKit; probado 300 → 600 con
      2.619 vídeos. Con «Fotos y vídeos» (52.017 elementos) se forzó una página
      de 10.100 y «Mostrar más» subió a 20.200 de 52.017, así que el offset
      >10.000 funciona. La carga inicial tarda ~1-2 min porque PhotoKit recorre
      toda la biblioteca para contar el total.
- [ ] Optimizar el conteo de Fotos: usar `PHFetchResult.count` y predicados en
      vez de recorrer los 52.017 elementos; hoy la primera página tarda ~1-2 min.

### 7. CLI, upstream y distribución

- [x] PR #8 revisada y mergeada, y release 0.8.0 con el fix de fechas negativas.
- [x] Sustituir el binario incluido por 0.8.0, borrar el parche y actualizar el README.
- [x] Issue #9 (salida JSON) implementada; la app usa `--json` en `status`, `upload`, `mkdir` y `quota`.
- [x] Probar con una cuenta real la migración a JSON: estado, cuota, crear carpeta,
      subir un archivo y publicar un snapshot de la biblioteca con CLI 0.8.0.
      Probado el 30 oct 2026: la app mostró 983 GB de 10,0 TB, creó una carpeta,
      subió un archivo (id 1553708755) y publicó un snapshot; los elementos de
      prueba se borraron después.
- [ ] Firma con Apple Developer ID y notarización.
- [ ] Builds y pruebas en Windows/Linux; CI.

### 8. Comprobaciones nuevas

- [ ] Subida de un vídeo de varios GB desde un disco externo lento: el hash
      previo se omite si no hay otro archivo del mismo tamaño, y la fila
      muestra el troceado con porcentaje en vez de quedarse parada.
- [ ] Archivo grande con otro del mismo tamaño en O2: sí se hashea, con
      progreso visible, para detectar el duplicado renombrado.
- [x] Evitar que un `ls` colgado deje la app en «Cargando…»: timeout de 90 s
      en el listado, timeout de 100 s en el frontend y drenaje de
      stdout/stderr con 10 s de gracia tras salir el CLI. Probado con un CLI
      falso que deja `ls` colgado: a los ~90 s aparece «O2 está tardando
      demasiado…» y no se queda esperando.
- [x] Conservar las filas ya mostradas cuando falla un refresco: con un CLI
      falso que devuelve error, la raíz sigue visible y el error aparece en
      Avisos.
- [x] Refrescos rápidos: 12 pulsaciones de ⌘R seguidas no lanzan varios `ls`
      en paralelo; solo hay uno en vuelo por vista y los siguientes se
      colapsan.
- [x] Evitar que macOS suspenda la app mientras lista: actividad
      `NSActivityUserInitiatedAllowingIdleSystemSleep` durante la vida del
      proceso. La instancia atascada del 22 nov tenía la caché escrita y el
      backend inactivo, pero la vista seguía en «Cargando…»; al reactivarla no
      se recuperó y una instancia nueva cargó en 12 s.
- [x] Botón «Reintentar» en el estado de carga, que recarga la vista sin
      cerrar la app.
- [x] Arranque con un solo listado fresco (`fresh: true`): se evita mostrar
      una caché obsoleta y lanzar después una segunda petición grande, que a
      veces no llegaba a la vista. Probado con la caché envejecida a mano: la
      raíz cargó sin aviso y el backend registró el retorno del listado.
- [ ] Reproducir un refresco manual justo después del arranque y comprobar
      que la respuesta no se pierde; si se pierde, el timeout y «Reintentar»
      deben sacar la vista del estado de carga.
- [ ] Reproducir el cuelgue original dejando la app en segundo plano y
      confirmar que la actividad de App Nap evita que se repita.
- [ ] Reproducir el cuelgue original con el CLI real y confirmar que, si
      vuelve, termina con error claro en vez de esperar indefinidamente.
- [x] Caché en disco del listado: el listado guardado apareció en 2 s, mostró
      «Mostrando el último listado guardado. Actualizando…» y lanzó el `ls` en
      segundo plano.
- [x] Conflicto por archivo con archivos locales: `app-icon.png` detectado en
      `/__LocalConflict__` y copiado solo a `/__LocalConflict2__` al marcarlo.
- [x] «Subir todos» y «Saltar todos» probados en la UI: marcar y desmarcar
      cambia la casilla, y «Continuar» sin marcar no sube nada.
- [x] Olvidar biblioteca desde Ajustes con snapshot real y volver a sincronizar.
- [x] Sesión caducada: con un CLI simulado, crear carpeta devolvió
      `SESSION_EXPIRED` al instante, abrió el login y no ejecutó `mkdir`.
- [x] Ventana de login propia: se abre con el formulario de O2 y pulsar fuera
      (en la ventana principal) ya no la cierra; cerrarla muestra
      «Has cerrado la ventana de inicio de sesión.».
- [ ] Inicio de sesión completo con la ventana propia: SMS real y que el CLI
      valide las cookies y guarde la sesión.
- [ ] Sesión caducada con la app abierta: recargar una carpeta o la cuota no
      abre la ventana de login del CLI ni lo hace crashear; la app pide iniciar
      sesión con su propia ventana.

### 9. CLI 0.9.0–0.12.0 — validación macOS (18/19 nov 2026)

- [x] Revisar el diff `v0.8.0..v0.9.0` y comprobar que los comandos y el JSON
      que usa la app no cambian (`ls`, `status`, `quota`, `mkdir`, `upload`).
      `upload --json` añade `skipped` y devuelve `parts` en vez de `id` solo
      cuando el CLI trocea un archivo de más de 4 GB; la app lo parsea de forma
      defensiva y sigue esperando un único `id`.
- [x] Sustituir el binario incluido `src-tauri/bin/macos-aarch64/o2cloud` por
      los assets oficiales `v0.9.0`, `v0.10.0` y finalmente `v0.12.0`;
      comprobar `o2cloud --version` → `0.12.0`.
- [x] `cargo test`: 59 tests, 0 fallos (incluye el parseo de la respuesta
      troceada de 0.9, la respuesta normal con `skipped`, el límite de
      troceado, los errores reintentables de descarga, la agrupación de splits
      del CLI y del formato antiguo, el layout/hashing del híbrido y la
      lectura de ambos manifiestos por la biblioteca).
- [x] Contra una cuenta real, con 0.9.0: `status --json`, `quota --json`,
      crear una carpeta, subir un archivo de 64 KB, descargarlo byte a byte y
      borrarlo. Pasó el 18 nov 2026.
- [x] Borrar un archivo recién subido por ID con 0.9.0: funciona (0.9 consulta
      el ID aparte de la lista). Pasó en el mismo smoke test.
- [x] Split del CLI con `--part-size 10000`: un archivo de 25.000 bytes se
      subió en 3 partes `split.bin.001..003`, se unió con
      `download /carpeta/split.bin` y el SHA-256 coincidió. Tras borrar la
      parte 2, `upload --skip-existing` subió solo esa parte y el join volvió a
      coincidir.
- [x] 0.10.0 en la misma cuenta (~46.577 archivos): `download`/`rm` por ID
      conocida = **3 peticiones (~0.4 s)**, frente a ~12 s con 0.9.0; join de
      3 partes = **8 peticiones (~0.7 s)**. Flujo tipo app (manifiesto + 2
      partes) = **1,05 s / 9 peticiones** de descarga y **1,17 s / 9** de
      borrado. Comentado en el issue #18.
- [x] 0.12.0: primera lista completa `ls --json` = **5,63 s / 59 peticiones**;
      segunda = **0,29 s / 2 peticiones**; `ls -a --json` = **0,30 s /
      2 peticiones**; `ls --json --folder-only /` = 0,28 s y
      `--folder-only /carpeta` = 0,26 s; `--no-folder` = 0,38 s. La caché
      `~/Library/Caches/o2cli/media-cache.json` ocupa 6,8 MB.
- [x] App con 0.12.0: primera carga en frío de la raíz ~12 s (incluye
      arranque, `status` y la primera lista), refresco posterior <2 s desde
      caché. Confirmado en la app el 19 nov 2026.
- [x] Subida híbrida >4 GB: probada con 0.10.0 (el troceado no cambia en
      0.11/0.12); el CLI crea `name.NNN`, la app publica `name.o2split.json`,
      la descarga une y verifica el SHA-256, y el borrado elimina partes +
      manifiesto.
- [ ] Archivo subido con el CLI 1.4.1 en partes `name.001`: comprobar la
      agrupación en la app (Fase 1) y la descarga unida.
- [ ] Flujo de actualización en Windows de 0.8.0/0.9.0 a 1.4.1, con sesión
      activa y sin ella.
- [ ] Linux/WSL2: comprobar que el asset 0.13.3+ pide GLIBC 2.39 y que el build
      desde fuente con `v1.4.1` funciona en 22.04.
- [x] Subir `MIN_VERSION` a **1.2.0** (PR #2). La app solo ofrece
      actualizaciones dentro de 1.x; las releases incluyen 1.4.1.

### 10. Soporte de splits del CLI — Fase 1 hecha, Fase 2 híbrida en prueba

- [x] Fase 1: agrupar `name.001..NNN` + `name.o2split.json`, descargar con un
      solo `o2cloud download <base>`, verificar SHA-256 y borrar todas las
      partes. Implementado, cubierto con tests unitarios y probado desde la UI.
- [x] Probar la Fase 1 en la app con el split de prueba
      `__O2CLI_SPLIT_READ_1795001063__`: una sola fila `split-read.bin` con
      «trozos», descarga unida, SHA-256 `184fb7ac…` correcto y borrado de todas
      las partes. Pasó el 18 nov 2026; la carpeta se eliminó después.
- [x] Fase 2 (prototipo): los archivos nuevos >4 GB usan `upload
      --skip-existing` nativo del CLI; la app calcula el layout de partes,
      hashea el archivo una vez y publica `name.o2split.json` con SHA-256 total
      y por parte. Los archivos ≤4 GB se suben como un archivo único; `.o2part`
      queda para los archivos antiguos y el fallback. Tests unitarios de layout
      y hashing en verde.
- [x] Subida real >4 GB con el híbrido: archivo disperso de 4,5 GiB; el CLI
      creó `hybrid-big.bin.001` (4.194.304.000 B) y `.002` (629.145.600 B), la
      app publicó `hybrid-big.bin.o2split.json` con SHA-256 total
      `00a0b490…` y la biblioteca registró el hash y el manifiesto como
      `remote_name`. Pasó el 18 nov 2026 con 0.10.0; no se repitió con 0.12
      porque el path de split no cambió.
- [x] Descarga real del archivo de 4,5 GiB desde la app: el CLI unió las dos
      partes, la app verificó el SHA-256 y el archivo descargado coincidió
      byte a byte (`00a0b490…`). Pasó el 18 nov 2026.
- [x] Reanudación: se borraron el manifiesto y la última parte; al volver a
      subir, la parte 1 conservó su ID (`1597359191`), el CLI subió solo la
      parte 2 (`1597377929`) y la app regeneró el manifiesto
      (`1597379331`) con el mismo SHA-256. Pasó el 18 nov 2026.
- [ ] Comparar con un `.o2part` antiguo: disco temporal, tiempo de
      subida/descarga y comportamiento al reintentar.
- [ ] Fase 3 (tras evaluar): retirar el path de subida `.o2part` de fallback;
      mantener la lectura/descarga de los archivos antiguos.
- [x] Medir 0.10.0: flujo tipo app de 3 llamadas ~1,05 s de descarga y
      ~1,17 s de borrado; el join del CLI de 3 partes es ~0,7 s.
- [x] Compatibilidad: subir un `.o2part` antiguo a la misma carpeta,
      comprobar que se ve como un solo archivo, se descarga con SHA-256
      `734c350e…` correcto y se borra con su manifiesto. Pasó el 18 nov 2026.
- [x] Smoke del CLI 0.10.0 en la cuenta real: `status`, `quota`, `mkdir`,
      subida/descarga/borrado pequeño, split con `--part-size 10000`,
      join por SHA-256 y reanudación con `--skip-existing`; `ALL CHECKS PASSED`.
- [x] Quitar el selector de tamaño de fragmento de Ajustes y de
      `AppSettings`; la app compila y los tests pasan.
- [x] Conservar la caché de listados tras una subida y marcarla obsoleta en
      vez de borrarla; la raíz debe aparecer al instante y actualizarse en
      segundo plano.
- [ ] Carpeta mixta con un `.o2part`, un split del CLI y un archivo normal:
      las tres filas se muestran y se operan por separado.
- [ ] Indexar la biblioteca con `.o2manifest.json` y `.o2split.json`: ambos
      recuperan el SHA-256; el botón ya no dice «antiguos».
- [ ] Subir un archivo nuevo >4 GB en una carpeta con `.o2part` antiguos y
      comprobar que no toca ni renombra ninguno.

### 11. Pipeline de releases — v0.1.0 validada 19 nov 2026

- [x] Crear el tag `v0.1.0` y comprobar que el workflow crea un borrador con
      macOS universal (`.dmg`), Windows x64 (`.msi` y `.exe`) y Linux x64
      (`.AppImage` y `.deb`). Resultado: los tres builds y `create-release`
      verdes, siete assets y release publicada.
- [x] Verificar que cada instalador de `v0.1.0` incluye `o2cloud` 0.12.0:
      macOS con las dos arquitecturas, Windows en NSIS y MSI, y Linux en
      `.deb`/`.AppImage`.
- [x] Verificar que la release `v0.2.1` incluye `o2cloud` 1.3.1 en las tres
      plataformas.
- [ ] Instalar cada artefacto en una máquina limpia y comprobar el aviso de
      Gatekeeper/SmartScreen y que la app arranca.
- [ ] Comprobar que la CLI incluida lista la cuenta y que Ajustes muestra
      `source: bundled` (o `managed` si se actualizó después).
- [ ] Re-ejecutar un job fallido y confirmar que reemplaza el asset del mismo
      nombre sin duplicarlo.
- [ ] Probar el rechazo de un tag que no coincide con la versión de la app.
- [x] Descargar `SHA256SUMS.txt` y verificar los instaladores con
      `sha256sum -c` / `shasum -a 256 -c`. En `v0.1.0` se subió a mano porque
      el job de checksums se añadió después de crear el tag.
- [x] Probar `npm run release:version -- X.Y.Z` en una rama de prueba y
      comprobar que los cinco archivos de versión quedan sincronizados.
- [ ] Comprobar que el `.deb` y el `.AppImage` de Linux solo incluyen la CLI
      Linux, sin la binaria de macOS. Los paquetes de `v0.1.0` sí la incluyen;
      corregido en el workflow para la siguiente release.

### 12. OTA de la GUI — pendiente

- [ ] Elegir el mecanismo (Tauri updater) y el endpoint de releases.
- [ ] Firmar y notarizar macOS; firmar Windows; paquetes Linux.
- [ ] Publicar `latest.json` y artefactos por plataforma y canal (stable/beta).
- [ ] Actualizar de la versión anterior a la nueva en macOS, Windows y Linux.
- [ ] Probar corte de red, descarga interrumpida, firma inválida y downgrade.
- [ ] Actualizar con una transferencia activa: no interrumpirla; aplicar al
      reiniciar.
- [ ] Conservar ajustes, biblioteca, caché de listados y sesión de O2.
- [ ] GUI y CLI: actualizaciones independientes, versión mínima compatible y
      rollback a la versión anterior.

### 15. CLI 1.x + PRs del mantenedor — validación 0.2.0 (26 nov 2026)

- [x] Revisar y fusionar los PRs #1 (`cli-1.0`) y #2 (`moments-a11y`) del
      mantenedor: CLI 1.x con `--json-lines`, conflictos, momentos/lugares/
      personas, mapa, pase, música, documentos, accesibilidad y CLI 1.2.1.
- [x] `cargo test --locked`: 66 tests, 0 fallos (2 live tests ignorados).
      `npx tsc --noEmit` y `npm run build` limpios.
- [x] CLI 1.2.1 contra la cuenta real (26 nov 2026): `status`, `quota`, `ls`
      (12,1 s en frío con 106.608 archivos; 24,6 s con 0.12; 0,5 s después),
      `ls -a` (0,72 s en caliente), `mkdir`, subida/descarga/borrado con
      SHA-256, split de 25 KB con join y reanudación, `--on-conflict
      duplicate/fail/skip`, `.jpg` vacío (exit 2) y errores JSON (exit 3/5).
- [x] App con CLI 1.2.1: Settings muestra la versión y el tipo de sesión;
      listado, crear carpeta, subir, descargar (hash igual), borrar archivo y
      carpeta; actualización desde Ajustes de managed 0.12.0 a 1.2.1
      (descarga, prueba con `ls`, `current.json`); nombres con emoji sin
      duplicar (`app-emoji 😀.txt` → `app-emoji .txt`).
- [x] `live_labels` con 1.2.1: 119 momentos, 268 lugares, 0 personas (sin
      reconocimiento facial), 898 canciones y 28.880 documentos.
- [x] `live_cli` con 1.2.1: todo pasó salvo sobrescribir un archivo subido
      segundos antes (O2 devolvía `MED-1017` al borrar la copia antigua y
      quedaban las dos; [o2cloud-cli#55](https://github.com/danielperez9430/o2cloud-cli/issues/55)).
      CLI 1.2.2 lo corrige; re-ejecutar con 1.4.1 (secciones 16 y 17).
- [x] Release **v0.2.0** publicada el 26 nov 2026: macOS universal
      `.dmg`/`.app.tar.gz`, Windows `.msi`/`.exe`, Linux `.deb`/`.AppImage`
      y `SHA256SUMS.txt`; las 6 sumas verificadas. El job de checksums falló
      porque `gh release download` necesita un checkout (arreglado en `main`
      añadiendo `GH_REPO`), así que el fichero se subió y verificó a mano.
- [ ] Probar la app nueva en Windows y Linux, y los instaladores de la release.
- [ ] Caducidad de sesión a mitad de transferencia y error JSON en la UI.

### 16. CLI 1.2.2–1.3.1 — pendiente (27 nov 2026)

- [x] `live_cli` con 1.4.2 (sección 20): el caso de sobrescribir un archivo subido
      segundos antes debe pasar (CLI 1.2.2 espera a O2; la app trata los
      eventos `waiting` como actividad y no los confunde con un atasco).
      Pendiente: la sesión de O2 está caducada.
- [ ] Comprobar que una sobrescritura lenta no dispara el watchdog de 3 min
      y que la fila muestra «O2 está comprobando una copia reciente…».
- [x] La release **v0.2.1** incluye `o2cloud` 1.3.1 en macOS, Windows y Linux
      (los dos binarios del `.dmg` universal responden `o2cloud 1.3.1`).
- [ ] Linux 22.04: compilar `v1.3.1` desde fuente y comprobar que el
      instalador resultante no pide GLIBC 2.39.
- [x] Revisado: la GUI no llama a `upload-dir --update --delete`; los comandos
      existentes (`upload`, `ls`, `download`…) no cambian con 1.3.1.
- [x] Release **v0.2.1** publicada el 27 nov 2026: macOS universal
      `.dmg`/`.app.tar.gz`, Windows `.msi`/`.exe`, Linux `.deb`/`.AppImage`
      y `SHA256SUMS.txt`; las 6 sumas verificadas. El `.dmg` montado declara
      la app 0.2.1, es universal (arm64 + x86_64) y lleva el CLI 1.3.1 en las
      dos arquitecturas. La descarga pública del `.exe` y de `SHA256SUMS.txt`
      también coincide.
- [ ] Probar los instaladores de `v0.2.1` en Windows y Linux.

### 17. CLI 1.4.0–1.4.1 — pendiente (27 nov 2026)

- [x] Revisado: la GUI no usa `fix`/`fix-jpeg`, `upload-dir` ni `upload-zip`;
      los eventos JSON, los errores, los exit codes y los flags de `upload`,
      `ls`, `download`, `mkdir` y `rm` no cambian. Los assets de la release
      se llaman igual, así que Ajustes puede ofrecer e instalar 1.4.1.
- [x] Binario local `src-tauri/bin/macos-aarch64/o2cloud` actualizado a 1.4.1
      (seguía en 1.2.1 aunque las releases llevaban 1.3.1).
- [ ] Subir una foto HEIC renombrada a `.jpg`: O2 la rechaza (`MED-1050`) y
      la fila debe decir «O2 no lo acepta: es una imagen HEIC, aunque su
      nombre acabe en .jpg…», con el texto del CLI al pasar el ratón.
- [ ] Descargar un archivo troceado (`name.001`…) nada más subirlo, antes de
      que O2 lo liste (10–60 s): la descarga por ruta debe encontrarlo en vez
      de fallar con «Not found».
- [x] `live_cli` con 1.4.2 (sección 20), incluido el caso de sobrescritura de
      la sección 16.
- [x] Release **v0.2.2** publicada el 27 nov 2026: macOS universal
      `.dmg`/`.app.tar.gz`, Windows `.msi`/`.exe`, Linux `.deb`/`.AppImage`
      y `SHA256SUMS.txt`; las 6 sumas verificadas. El `.dmg` montado declara
      la app 0.2.2, es universal (arm64 + x86_64) y lleva el CLI 1.4.1 en las
      dos arquitecturas; los logs de Windows y Linux responden
      `o2cloud 1.4.1`. La descarga pública del `.dmg` coincide con
      `SHA256SUMS.txt`.
- [ ] Linux 22.04: comprobar que el instalador de `v0.2.2` (CLI compilado
      desde `v1.4.1`) no pide GLIBC 2.39.
- [ ] Probar los instaladores de `v0.2.2` en Windows y Linux.
- [x] Instalada la 0.2.2 en `/Applications`: conecta y lista la raíz, pero
      ejecutaba la CLI gestionada 1.2.1 (`…/cli/versions/1.2.1/o2cloud`) en
      vez de la 1.4.1 incluida, porque la gestionada siempre ganaba. Pasaba
      igual con la 0.2.1. Corregido en 0.2.3: gana la más nueva de las dos.
- [x] Release **v0.2.3** publicada el 27 nov 2026: las 6 sumas de
      `SHA256SUMS.txt` verificadas, `.dmg` universal con la app 0.2.3 y el CLI
      1.4.1 en las dos arquitecturas, y `o2cloud 1.4.1` en los logs de Windows
      y Linux. La descarga pública del `.dmg` coincide. Instalada en
      `/Applications` (una sola copia) sustituyendo a la 0.2.2.
- [x] macOS, 0.2.3 instalada: con la CLI gestionada 1.2.1 ejecuta la incluida
      (`Contents/Resources/bin/macos-aarch64/o2cloud`, 1.4.1); con la
      gestionada 1.4.1 (empate) ejecuta la gestionada. Conecta y lista la raíz.
- [ ] Windows/Linux: con una CLI gestionada más antigua que la incluida, la
      app debe usar la incluida (Ajustes muestra «bundled» y su versión).

### 18. Aviso de CLI nueva y pase de vídeos — 0.2.4 (27 nov 2026)

- [x] Al arrancar con una CLI más antigua que la última de GitHub (build de
      desarrollo con la gestionada 1.2.1 y sin la incluida) sale el aviso
      «Hay una versión nueva del CLI de O2 Cloud: 1.4.1 (tienes la 1.2.1).»,
      que no se va solo y tiene «Abrir Ajustes para actualizar» y ✕.
- [x] El botón del aviso abre Ajustes con «Actualizar CLI a 1.4.1» listo;
      tras actualizar, el botón desaparece (antes seguía activo).
- [x] Pase: el momento «Un día como hoy, hace 7 años» (4 `.mov`) decía «No
      hay fotos que mostrar aquí». El botón ya no se ofrece donde todo son
      vídeos (comprobados los nombres; 39 de 40 momentos revisados tienen
      fotos y su pase).
- [x] Release **v0.2.4** publicada el 27 nov 2026: las 6 sumas verificadas,
      `.dmg` universal con la app 0.2.4 y el CLI 1.4.1 en las dos
      arquitecturas, `o2cloud 1.4.1` en los logs de Windows y Linux; la
      descarga pública coincide. Instalada en `/Applications` (una sola
      copia); arranca con la CLI 1.4.1 y lista la cuenta.
- [ ] Ver en la app instalada que ese momento no muestra «Ver como pase» y
      que uno con fotos sí.
- [ ] Sin conexión o con GitHub caído, el arranque no muestra nada ni se
      retrasa.

### 19. Actualizaciones de la app (OTA) — 0.2.5 (27 nov 2026)

- [x] Clave de firma del updater creada en `~/.tauri/o2cloud-app-updater.key`
      (contraseña en el Llavero); la pública va en `tauri.conf.json`.
- [x] El job `updater-json` (probado en local con firmas reales) escribe las
      8 claves de `latest.json`, rechaza una firma hecha con otra clave y
      falla si falta la de algún instalador.
- [x] Secrets `TAURI_SIGNING_PRIVATE_KEY` y `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`
      en el repo (sin ellos `create-release` falla).
- [x] Release **v0.2.5** publicada el 27 nov 2026: todos los jobs en verde
      (incluido `updater-json`); 12 assets en `SHA256SUMS.txt`, todos OK; un
      `.sig` por instalador y `latest.json` con la 0.2.5 y 8 entradas. Las 5
      firmas verifican con la clave pública de la app (`minisign-verify`, el
      mismo crate del updater) y una copia alterada no. El `.dmg` lleva la
      app 0.2.5 universal y el CLI 1.4.1 en las dos arquitecturas. La URL
      pública `releases/latest/download/latest.json` devuelve la 0.2.5.
- [x] Instalada a mano en `/Applications` (una sola copia); arranca con la
      CLI 1.4.1 y lista la cuenta.
- [x] **OTA real en macOS, 28 nov 2026:** la 0.2.5 instalada se actualizó
      desde la app a la 0.2.6 y se reinició sola; en `/Applications` queda
      solo la 0.2.6, con la firma (ad-hoc) válida, y lista la cuenta.
- [ ] Con una subida en curso, el botón no actualiza y lo dice.
- [ ] Tras actualizar en macOS: ¿vuelve a pedir el permiso de Fotos?
- [ ] Windows (NSIS y MSI) y Linux (AppImage y `.deb`): la actualización usa
      el mismo instalador y no deja dos instalaciones.

### 20. Carpetas, Música por carpeta, Lugares y CLI 1.4.2 — 0.2.6 (28 nov 2026)

- [x] CLI 1.4.2 empaquetada: hashes de macOS y Windows iguales a los que
      publica GitHub, commit de Linux `cfa201b`, binario local `o2cloud
      1.4.2`. La GUI no usa nada que cambie salvo `download-dir`.
- [x] Tests: eventos de `download-dir --json-lines` (progreso, fallos,
      manifiestos) y unión de partes `.o2part` (SHA-256 por parte y total,
      parte dañada, ya unido, nombre de parte fuera de la carpeta).
- [x] Música por carpeta: test de agrupación por ruta (raíz, subcarpetas,
      ocultas fuera).
- [x] `live_download_dir` (nuevo, opt-in) contra la cuenta real con la CLI
      1.4.2, el 28 nov 2026: en `/o2app-live-dl` sube un archivo normal, uno
      con emoji, uno troceado por el CLI (`split.bin.001`…) y dos en partes
      de la app con su manifiesto; `download-dir --json-lines` leído con
      `Progress`: 8 de 8 sin fallos y bytes completos; contenido correcto byte
      a byte y sin restos. La segunda vez salta 3 (también el del emoji) y
      limpia las partes que vuelven a bajar. Carpeta de prueba a la papelera.
- [x] Hallazgo: el CLI toma por suyas unas partes si la primera mide entre su
      tamaño de parte y 64 bytes menos, y las baja unidas como
      `name.o2part`. Con las de la app (3500 MiB frente a 4000 MiB) no pasa;
      aun así la app verifica ese `name.o2part` con el manifiesto y lo
      renombra. Cubierto en el test (un caso de cada).
- [x] `live_cli` con 1.4.2: subida, conflicto, **sobrescribir un archivo
      subido segundos antes** (`MED-1017`, pendiente desde 0.2.1), troceado,
      partes de otra versión y eventos de progreso. `live_labels`: 121
      momentos, 268 lugares, 0 personas, 914 canciones, 29.137 documentos.
- [ ] Descargar una carpeta desde la app instalada (fila de transferencias y
      aviso final).
- [ ] Música «Carpetas»: abrir una, reproducir y que siguiente/anterior se
      queden en esa carpeta; la elección se recuerda al reiniciar.
- [ ] Lugares abre en el mapa; con «Lista», al reiniciar sigue en lista.
- [x] Release **v0.2.6** publicada el 28 nov 2026: todos los jobs en verde,
      12 assets OK en `SHA256SUMS.txt`, `latest.json` con la 0.2.6 y sus 8
      entradas a esta release, las 5 firmas válidas con la clave de la app,
      `.dmg` universal con el CLI 1.4.2 (también en Windows y Linux).
- [x] OTA real: la 0.2.5 instalada pasó a la 0.2.6 sin dejar dos copias
      (sección 19). El aviso de CLI nueva de la 0.2.4+ también funcionó con
      una versión real: instaló la 1.4.2 desde Ajustes.

### 21. Firma propia en macOS, permiso de Fotos y música — 0.2.7 (28 nov 2026)

- [x] Diagnóstico: tras el OTA a la 0.2.6, Fotos «denegado». La firma ad-hoc
      tiene como requisito el `cdhash` de cada compilación, y TCC guarda el
      permiso contra él; además las releases llevan hardened runtime
      (`flags=adhoc,runtime`) sin el entitlement de fototeca, mientras que
      `app.sh` (donde Fotos se probó en octubre) firma sin hardened runtime.
- [x] `tccutil reset Photos es.dabi.o2cloud` ejecutado en el Mac (solo el
      permiso de Fotos de esta app).
- [x] Certificado autofirmado «O2 Cloud self-signed (dcarnicer)» (hasta 2036)
      en `~/.tauri`, contraseña en el Llavero, secrets
      `MACOS_SIGNING_CERTIFICATE(_PASSWORD)`. Prueba con una copia: firma
      aunque no sea de confianza y el requisito queda `identifier
      "es.dabi.o2cloud" and certificate leaf = H"…"`.
- [x] Build release local (arm64) firmado como en CI, desde un llavero
      temporal: `flags=0x10000(runtime)`, entitlement
      `com.apple.security.personal-information.photos-library`, requisito
      `identifier "es.dabi.o2cloud" and certificate leaf = H"c3dcfb53…"`, y
      `codesign --verify --deep --strict` correcto. Llavero y build borrados.
- [x] Release **v0.2.7** publicada el 28 nov 2026: jobs en verde (macOS
      firmado con «O2 Cloud self-signed (dcarnicer)»), checksums OK,
      `latest.json` con la 0.2.7, 5 firmas de actualización válidas. El
      `.app` del `.dmg` y el del paquete del actualizador llevan
      `flags=runtime`, el entitlement de fototeca y el requisito con el
      certificado; `codesign --verify --deep --strict` correcto.
- [x] 0.2.7 instalada por OTA desde la 0.2.6, con el requisito del
      certificado: macOS pidió el permiso de Fotos, se concedió y la
      biblioteca carga (28 nov 2026).
- [x] Con la 0.2.8 el permiso de Fotos sigue concedido (sección 22).
- [x] Música: carpetas con 💿, nombre propio y «N canciones · ruta», ▶ en la
      fila; en Ubicaciones, doble clic en una canción la reproduce y
      siguiente/anterior siguen en esa carpeta. Ajustes: 0.2.7 al día y CLI
      1.4.3 instalada desde el aviso. Todo comprobado en la app.

### 22. CLI 1.4.3 (28 nov 2026)

- [x] Revisado: solo cambia `download-dir` (nombres con U+0080–U+009F, `\` y
      tabuladores, #24); los eventos `--json-lines` que lee la app no cambian.
- [x] Empaquetada: hashes de macOS, Windows y Linux iguales a los de GitHub,
      commit de Linux `69198f5`, binario local `o2cloud 1.4.3`.
- [x] `live_download_dir` con 1.4.3 contra la cuenta: pasa, sin restos.
- [x] Release **v0.2.8** publicada el 28 nov 2026 con la 1.4.3: jobs en
      verde, 13 assets OK, `latest.json` con la 0.2.8, 5 firmas válidas;
      `.dmg` universal con la 1.4.3 en las dos arquitecturas y el **mismo
      requisito de firma** que la 0.2.7 instalada.
- [x] Actualizada de la 0.2.7 a la 0.2.8 desde la app: Fotos carga **sin
      volver a pedir permiso**. La firma propia resuelve el problema.

### 23. Fotos: vídeos guardados en partes «no subidos» — 0.2.9 (28 nov 2026)

- [x] Fallo: Fotos daba por no subido `IMG_0002.MOV` (6,58 GB), que está en
      `/Videos` en dos partes de la app (`.o2part.001/.002` +
      manifiesto). El índice de toda la cuenta (`ls -a`) busca por nombre y
      tamaño, y ahí solo estaban las partes.
- [x] Arreglo: `RemoteIndex` agrupa por carpeta las partes (de la app y del
      CLI) y añade el archivo entero con su nombre y tamaño, como la vista de
      carpeta. Test con el caso real y otro opt-in, `live_whole_files`, contra
      la cuenta: los 38 archivos en partes de la app se encuentran enteros
      (IMG_0002.MOV con 6.584.080.220 bytes; hasta 28 GB).
- [x] Release **v0.2.9** publicada el 28 nov 2026: jobs en verde, 13 assets
      OK, `latest.json` con la 0.2.9, 5 firmas válidas, `.dmg` universal con
      la 1.4.3 y el mismo requisito de firma que la app instalada.
- [x] En la 0.2.9 (actualizada desde la app), Fotos marca `IMG_0002.MOV` como
      ya en O2. Resuelto.

### 24. Vistas previas y CLI 1.5.0 — 0.3.0 (28 nov 2026)

- [x] CLI 1.5.0 empaquetada (subagente; hashes y commit `18430db` comprobados
      contra GitHub). Versión mínima de la app: 1.5.0.
- [x] `live_thumbnails`: 5 fotos, 5 vídeos y 5 PDF reales, 15 de 15 con
      miniatura y vista previa en ~0,5 s. Las URLs abren como JPEG con un
      `User-Agent` de navegador (16 KB / 129 KB una foto, 5 KB / 20 KB un PDF)
      y dan 403 sin él, como avisó Daniel; un `<img>` siempre lo envía.
- [x] Los 5 tests en vivo pasan con la 1.5.0 (labels, thumbnails, archivos en
      partes, descarga de carpetas, subidas); sin restos en la cuenta.
- [x] En la app (0.3.0, actualizada desde la 0.2.9): miniaturas al
      desplazarse y visor con Espacio y ← →. Comprobado por el usuario.
- [x] Música por álbum (subagente, en un worktree; incorporado sin
      conflictos): «Canciones / Álbumes / Carpetas», etiquetas leídas de
      forma tolerante, recopilatorios como «Varios artistas», «Sin álbum» al
      final, orden por pista. Tests nuevos: `groups_music_by_album`,
      `albums_without_tags`, `song_tags_read_leniently`.
- [x] Con los datos reales (`live_labels` y la 1.5.0): 914 canciones, 667 con
      artista, 567 con álbum, 558 con pista; 133 álbumes de 131 nombres; 347
      sin álbum (sobre todo pistas sueltas de una carpeta de audio y de UVR).
- [x] Release **v0.3.0** publicada el 28 nov 2026: jobs en verde, 13 assets
      OK, `latest.json` con la 0.3.0, 5 firmas válidas, `.dmg` universal con
      la CLI 1.5.0 (también Windows y Linux) y el mismo requisito de firma que
      la app instalada.
- [x] En la app: «Álbumes», abrir y reproducir uno; el reproductor con
      «Título · Artista»; «Carpetas» con 📁; Fotos sigue sin pedir permiso
      tras actualizar. Comprobado por el usuario el 28 nov 2026.

### 25. Reintentar transferencias fallidas — 0.3.1 (29 nov 2026)

- [x] Cada subida (archivos, carpetas, desde Fotos) y descarga (archivo,
      carpeta) guarda cómo repetirse; las filas con error muestran
      «Reintentar», y con dos o más, «Reintentar fallidos» en la cabecera.
      Un archivo fallido de una carpeta reintenta la carpeta (lo que ya está
      se salta). Compila (`tsc`); sin tests de interfaz.
- [ ] En la app: provocar un fallo (p. ej. cortar la red durante una
      subida), pulsar «Reintentar» y ver que vuelve a subir solo lo que
      faltaba; lo mismo con una descarga y con «Reintentar fallidos».

### 26. CLI 1.5.1 y subidas que se cortaban — 0.3.2 (29 nov 2026)

- [x] Release **v0.3.1** (reintentar) verificada y publicada: checksums,
      `latest.json`, 5 firmas, mismo requisito de firma macOS.
- [x] Caso real: `big.img` (en `/backup/copias`) falló «4
      veces» y en O2 quedaron **dos `.001`** iguales (4.000 MiB) más la
      `.002`. Causa probable: tras enviar una parte de 4 GB, la CLI espera la
      respuesta de O2 (hasta 10 min en la 1.5.1) y la app la cortaba a los 3
      min sin progreso; el reintento volvía a subir la parte, aún sin listar.
      Con una parte repetida la CLI no reanuda («… differs; delete them
      first»), y la app decía «de otro tamaño», que no era el caso.
- [x] Cambios: el vigilante de subidas ya no corta a los 3 min (solo a los
      15, como último recurso; la CLI 1.5.1 abandona sola una conexión muerta
      a los 2 min); el error «stalled» de la 1.5.1 se reintenta; mensaje
      nuevo para partes que no cuadran. Versión mínima 1.5.1, empaquetada
      (hashes comprobados contra GitHub, commit `f57ad28`).
- [x] Los 5 tests en vivo pasan con la 1.5.1, con el mensaje nuevo.
- [x] Release **v0.3.2** publicada el 29 nov 2026: jobs en verde, 13 assets
      OK, `latest.json` con la 0.3.2, 5 firmas válidas, `.dmg` universal con
      la CLI 1.5.1 y el mismo requisito de firma que la app instalada.
- [x] Con permiso del usuario, la `.001` repetida (id 1621622295) está en la
      papelera de O2; quedan la `.001` (1621611172) y la `.002`. El original
      (`/Volumes/Disco/copias/`, 32 GB, 8 partes) puede
      seguir desde la `.003`. Pedido a la CLI que se recupere sola de una
      parte repetida:
      [o2cloud-cli#69](https://github.com/danielperez9430/o2cloud-cli/issues/69).
- [x] `big.img`, con la cola de la 0.4.1 al conectar el disco externo
      (30 nov): siguió desde la `.003`; están las 8 partes con su tamaño
      (`.001` 1621611172 y `.002` de antes, `.003`–`.008` nuevas).
- [ ] Una subida grande troceada no vuelve a dejar partes repetidas.

### 27. Cola de transferencias persistente y CLI 1.6.0 — 0.4.0 (29 nov 2026)

Pedido por el usuario: la cola sobrevive a cerrar la app, se gestiona y, al
quitar una subida troceada a medias, sus partes van solas a la papelera.
Decisiones suyas: sigue sola al abrir; estrictamente en orden de añadido.

- [x] Backend (`queue.rs`): trabajos guardados en `queue.json`, dos carriles
      (subidas y descargas), pausa, quitar, reintentar al final, espera de
      disco, pausa por sesión caducada, historial acotado (100). Tests:
      orden, pausa, sesión, disco, reintentar/quitar, reinicio, historial,
      partes en uso por otro trabajo, fallida conserva sus partes.
- [x] Limpieza de partes (`parts_to_trash`): solo las que no estaban antes;
      ninguna si suman el archivo entero; nunca si otro trabajo pendiente
      puede seguir desde ellas (mismo trabajo, misma ruta y carpeta, o un
      trabajo que las está subiendo). Segunda pasada a los 90 s con la misma
      comprobación. Test con partes CLI, `.o2part` y manifiesto.
- [x] Carpeta que no se puede leer entera (p. ej. «Viaje»): dice
      cuántos archivos no se intentaron y «Reintentar» los sube.
- [x] Al cerrar la app se paran los procesos de la CLI (`stop_children`)
      sin guardar sus errores como resultado; al actualizar, la cola se pausa
      (y no se puede reanudar) antes de descargar, y sigue tras reiniciar.
- [x] Revisión independiente del código (subagente), corregido: no tirar
      un archivo que otro trabajo terminó (se mira el archivo entero, y un
      manifiesto nuevo); un trabajo quitado o pausado justo al empezar se
      para; uno que acaba justo al pausar no se repite; las filas de un
      trabajo quitado no vuelven; los conflictos se guardan en el trabajo
      («Elegir…», también tras reiniciar); sin bucle de sesión; cambios de
      la cola guardados en orden; `queue.json` ilegible se aparta, no se
      pisa; una carpeta en cola que subirá a esa subcarpeta protege sus
      partes.
- [x] CLI **1.6.0** (publicada el 29 nov a las 18:52) empaquetada y mínima:
      hashes de los 3 assets iguales a los de GitHub, commit `c9c5328` para
      Linux. Reanuda con una parte repetida (o2cloud-cli#69, cerrada) y la
      fila lo dice; los conflictos de partes nuevos salen en español;
      una carpeta sin nombre se ve como «(sin nombre)». `--bwlimit`, sin usar.
- [x] `cargo test --locked` (89), `tsc` y `npm run build` pasan.
- [x] Release **v0.4.0** publicada el 29 nov 2026: jobs en verde, 13 assets
      OK, `latest.json` con la 0.4.0 y las 8 plataformas apuntando a sus
      assets, 5 firmas del updater válidas, `.dmg` universal con la CLI 1.6.0
      (idéntica a la oficial en los dos slices), entitlement de Fotos y el
      mismo requisito de firma que la app instalada.
- [x] Con la 0.4.1 instalada y la pantalla bloqueada (sin clics: cola
      escrita en `queue.json` con la app cerrada, 29 nov 21:19), contra una
      carpeta de prueba en O2 ya borrada: la cola sigue sola al abrir; las
      descargas (archivo y carpeta) van a la vez que las subidas; cerrar la
      app a media subida para la CLI, deja el trabajo «en curso» (no fallido)
      y al reabrir lo vuelve a subir entero, una sola vez en O2.
- [ ] En la app: que se vea «Retomando la cola» al abrir, y un archivo
      troceado que sigue desde sus partes tras cerrar y abrir.
- [ ] «Pausar» y «Reanudar»: lo que subía vuelve a «En pausa» en su sitio y
      sigue después; la cabecera muestra «En pausa».
- [ ] «Cancelar» una subida troceada a media parte 2: pide confirmación, la
      fila desaparece y la `.001` (y su manifiesto si lo había) está en la
      papelera de O2; las partes de otras versiones siguen.
- [ ] «Quitar» un trabajo en cola y «Ver todas» con más de 3 en cola.
- [x] Disco que no está (una imagen de disco desmontada): sus subidas quedan
      «Esperando: no se encuentra … (¿disco desconectado?)», las demás
      siguen, y al montarlo vuelven a la cola en su sitio y se suben (un
      archivo y una carpeta con su contenido).
- [ ] Un fallo, «Reintentar» (va al final de la cola) y que «Reintentar»
      siga tras reiniciar la app.
- [ ] Actualizar la app (a la siguiente versión) con la cola en marcha: se
      pausa, reinicia y sigue.
- [ ] Con la 1.6.0, `big.img` sigue desde la `.003` (y si
      quedara una parte repetida, la CLI la manda a la papelera).
- [x] Cola del disco externo cargada en la 0.4.1 (29 nov 21:22): 30 elementos
      de `queue-snapshot-2026-11-29.md` a la raíz, empezando por `backup`
      (como iba), esperando a que se conecte el disco. Fuera: `Viaje 2` (completa) y `Viaje` (sus 1.612 archivos ya están en
      `/Fotos/2024/Viaje/`; subirla los duplicaría).
- [x] Al conectar el disco externo, la cola siguió sola con `backup`;
      `big.img` desde la `.003`, con la nota de partes correcta
      (`before` = `.001` y `.002`).

### 28. Límite de velocidad — 0.4.1 (29 nov 2026)

Pedido por el usuario: el ajuste de `--bwlimit` de la CLI 1.6.0 en el menú.

- [x] Ajustes › «Velocidad de las transferencias»: límite de subida y de
      descarga en MB/s (vacío o 0, sin límite; mínimo 0,02). Se guarda en
      `settings.json` y la app añade `--bwlimit <bytes>B` a cada `upload`,
      `download` y `download-dir` desde la siguiente ejecución; el resto de
      comandos van sin él. Test de los argumentos.
- [x] Release **v0.4.1** publicada el 29 nov 2026: jobs en verde, 13 assets
      OK, `latest.json` con la 0.4.1, 5 firmas válidas, `.dmg` universal con
      la CLI 1.6.0, entitlement de Fotos y el mismo requisito de firma.
- [x] Con `upload_limit` 1.000.000 en `settings.json`, la subida se lanza
      con `--bwlimit 1000000B` y 60 MB tardan algo más de un minuto; las
      descargas, sin límite, van sin la opción. Quitado después.
- [ ] En la app (pantalla): poner el límite desde Ajustes, ver ~1 MB/s en la
      fila, pausar y reanudar para aplicarlo a la que está en curso.
- [ ] Lo mismo con una descarga, a la vez que una subida.

### 29. CLI 1.6.1 — 0.4.2 (30 nov 2026)

- [x] CLI **1.6.1** (29 nov, 21:22) empaquetada y mínima: hashes de los 3
      assets iguales a los de GitHub, commit `9316408` para Linux.
- [x] Una parte que está dos veces y cuyas copias no son todas de este
      archivo llega como `action: "conflict"` con `error` (código 5): la app
      ya no lo trata como «otra versión» (cuyo «sobrescribir» reemplazaba
      todas las partes con la 1.6.0), sino como error con el mensaje en
      español (qué parte, cuántas veces, IDs). Test con el evento real.
- [x] Los 5 tests en vivo pasan con la 1.6.1 (`live_labels`,
      `live_thumbnails`, `live_whole_files`, `live_download_dir`, `live_cli`).
- [x] Release **v0.4.2** publicada el 30 nov 2026: jobs en verde, 13 assets
      OK, `latest.json` con la 0.4.2, 5 firmas válidas, `.dmg` universal con
      la CLI 1.6.1 (idéntica a la oficial), entitlement de Fotos y el mismo
      requisito de firma que la app instalada.
- [ ] Al actualizar a la 0.4.2 con la cola del disco externo en marcha: la cola
      se pausa para reiniciar y sigue sola después.

### 30. Rechazos de O2 y límite de carpetas — 0.4.3 (1 dic 2026)

El usuario veía muchos «Upload rejected» subiendo `backup` del disco externo (app
0.4.1, CLI 1.6.0). Según los logs de la CLI, había 155 rechazos entre las 11:28 y las 11:32,
todos en `copias/antiguas/Mis documentos`. 151 eran MED-1050 de las carpetas
`_vti_cnf` de FrontPage: ficheros de texto de 180 B que se llaman como la
imagen (`.gif`, `.jpg`). Los otros 4 eran MED-1000 de `.tmp` (temporales de Word `~WRL*.tmp`).
Desde las 11:40, O2 no dejaba crear carpetas (`FOL-1035: Maximum folder count
reached for user`) y los 25 trabajos restantes de la cola fallaron en un minuto.

- [x] Al subir carpetas, la app se salta `_vti_cnf` (no las crea en O2) y los
      `.tmp`, como los ocultos. Los cuenta como «omitidos» y no como fallos: la fila
      dice «Carpeta completada (N archivos; M omitidos)», con el motivo
      al pasar el ratón, y el aviso final también lo dice. Una `_vti_cnf` o un
      `.tmp` elegidos a mano sí se suben. Test con una carpeta de prueba.
- [x] MED-1050 y MED-1000 sin tipo detectado (y el perfil de color dañado)
      se explican en castellano: «… Reintentarlo no servirá». Test con los
      textos reales de la CLI 1.6.0.
- [x] `FOL-1035` se explica en castellano (límite de ~10.000 carpetas, la
      papelera cuenta, vaciarla desde la web o subir en .zip). Si no se
      puede crear una subcarpeta, la fila dice «N de M archivos sin subir:
      O2 no ha dejado crear sus carpetas», no «¿se desconectó el disco?».
- [x] La cuenta tenía 9.884 carpetas: 4.792 en `Copias/Fotos`, 1.779
      en `fotos/catalogo`, 1.481 en `backup` y 965 en `musica`. Hice hueco
      con las 957 carpetas sin ningún archivo dentro (805 subárboles, muchas
      de previsualizaciones de un catálogo de fotos) y las mandé a la papelera. Archivos antes y
      después: 124.816. Lista en
      `~/Library/Application Support/es.dabi.o2cloud/carpetas-vacias-a-la-papelera-2026-12-01.tsv`.
      Con 8.927 carpetas, `mkdir` seguía dando `FOL-1035`: **las de la
      papelera cuentan** hasta que se vacía.
- [x] CLI **1.6.4** empaquetada y mínima (la última; 1.6.2–1.6.4 traen avisos
      en `upload` que la app ignora). Los hashes de los 3 assets coinciden con los de
      GitHub; para Linux, commit `a63cdfc`.
- [x] Tests en vivo con la 1.6.4: `live_labels`, `live_thumbnails` y
      `live_whole_files` pasan. `live_cli` y `live_download_dir` fallan
      al crear su carpeta (`FOL-1035`).
- [ ] El usuario vacía la papelera de O2 desde la web; entonces `mkdir`
      funciona y pasan los 5 tests en vivo.
- [ ] Sale en la **0.5.0** (la 0.4.3 no se publicó; ver sección 31).
- [ ] En la app: «Reintentar» en `backup` ya no sube los `_vti_cnf` ni los
      `.tmp` y queda «Carpeta completada (…; N omitidos)».

### 31. Organizar, buscar, compartir y subir como .zip — 0.5.0 (1 dic 2026)

Pedido por el usuario: las funciones de la CLI que faltaban en la app y que le sirven
(«Subir como .zip», «Renombrar y mover», «Buscar», «Enlaces para compartir»),
y la papelera, que la CLI no tiene: pedida en
[o2cloud-cli#79](https://github.com/danielperez9430/o2cloud-cli/issues/79).

- [x] Subidos con la CLI 1.6.4 a la raíz, como `.zip`: `Copia-mac` (1.499
      carpetas, 1,36 GB) y `consola-copia`. `Mensajeria` y
      `Consola` estaban en marcha.
- [x] **Zip propio** (decisión del usuario tras los 504 de O2): la app hace el
      zip (`zipper.rs`) en su caché, sin recomprimir fotos/vídeos/archivos,
      con las carpetas vacías y los ocultos, idéntico si se rehace (tests:
      mismos bytes y fecha, abre bien, guarda/deflate según el tipo, cancela);
      lo guarda hasta subirlo y lo sube como un archivo normal (partes que se
      retoman). Comprueba el espacio libre antes. `live_organize` pasa con él.
      Antes, con `upload-zip` de la CLI: `Proyecto` falló 3 veces (504 al
      acabar la parte de 4 GB; zip borrado; otra fecha → conflicto). Con zip
      guardado y `upload --on-conflict skip` cada 10 min entró al 4.º intento.
- [x] «Subir › Carpeta como .zip…» (y en el menú del fondo): es un trabajo de la
      cola (`upload_path` con `zip: true`) que hereda la espera por disco
      desconectado. La fila dice «Comprimiendo…» hasta que empieza la subida,
      y el vigilante de 15 min solo cuenta desde ahí. Un `.zip` de otro tamaño
      ya en la carpeta se pregunta como cualquier conflicto y se reenvía
      como zip. `--bwlimit` también se aplica. Tests de los argumentos y del
      campo `zip` en `queue.json`.
- [x] «Renombrar…», «Mover a…» y «Compartir enlace…» en el menú de la
      selección. Mover: selector de carpeta desde la raíz que no deja meter
      una carpeta en sí misma; las filas se van al momento y vuelven si O2
      dice que no. Un archivo partido por la CLI va por su ruta (la CLI mueve o
      renombra todas sus partes); los `.o2part` antiguos no se renombran ni
      comparten. Errores en castellano: ya hay uno con ese nombre,
      dentro de sí misma, `FOL-1036`, `FOL-1035`.
- [x] Intro en la búsqueda busca en toda la cuenta (`find`): carpetas y
      archivos (partes agrupadas) con su ruta al lado, sin la carpeta oculta
      de la app, hasta 2.000 de cada. Las descargas usan la carpeta del archivo.
- [x] «Enlaces compartidos» en la barra lateral (`shares`/`unshare`): copiar
      y quitar. Los enlaces a archivos sueltos no se pueden listar.
- [x] `live_organize` pasa con la 1.6.4: zip a la raíz con sus eventos, `find`
      lo encuentra en `/`, `rename`, `share` (enlace https), `mv` a `/` y
      `shares --json`; el zip acaba en la papelera.
- [x] Un zip de más de 4 GB cortado deja su primera parte en O2: `Proyecto.zip` (6,5 GB) falló con un 504 de O2 tras enviar la `.001`, que
      apareció un minuto después; el reintento (zip nuevo, otra fecha) dio
      conflicto, como debe. En la app eso es la pregunta de «otra versión»;
      «Sobrescribir» la reemplaza. A mano: la parte a la papelera y repetir.
- [x] Mientras la CLI comprime, la sesión se mantiene viva con un `quota` cada
      5 min: con la CLI a pelo, `Consola` (76,5 GB) tardó 1 h 40 min en
      comprimirse y la sesión había caducado al empezar la subida.
- [x] Ajustes › «No crear carpetas vacías al subir» (activado por defecto;
      decisión del usuario: que se pueda elegir): no se crean en O2 las
      subcarpetas sin nada que subir (vacías, o solo con ocultos, `.tmp` o
      `_vti_cnf`). La fila lo dice al pasar el ratón. En `backup` hay al menos
      267 vacías. Test del recorrido con una carpeta de prueba.
- [x] Acentos (decisión del usuario: arreglarlo solo en la app): al subir, los
      nombres se comparan en NFC, y una subcarpeta que ya está con su nombre
      (acentos de una u otra forma) se reutiliza en vez de `mkdir -p`, que
      hacía una gemela. Caso real: `pueblo` (NFD en el disco) frente a
      `/Fotos/pueblo` (NFC en O2): con la CLI habrían sido 2.377 archivos
      duplicados en 105 carpetas; comparando bien, no faltaba nada que O2
      acepte. Comprobado que O2 guarda los nombres NFD tal cual. Tests.
- [x] Reintentos más largos (1, 2, 4, 8, 15 y 15 min) para que una subida
      grande sobreviva a los 504 de O2 retomando sus partes.
- [ ] En la app (pantalla): subir una carpeta como .zip y ver «Comprimiendo…»
      y luego el progreso; renombrar un archivo y una carpeta; mover varios
      elementos a otra carpeta; buscar y abrir una carpeta de los
      resultados; compartir una carpeta, copiar el enlace, verla en
      «Enlaces compartidos» y quitarla.
- [x] Papelera (CLI 1.7.0, respuesta al #79): lista, restaura, borra para
      siempre y vacía. `trash empty` dejó 66 archivos (`left: 66`), casi todos
      partes de 4 GB; `trash rm` los borró, y la app hace lo mismo si quedan.
      Con la papelera vacía, `mkdir` volvió a funcionar (8.280 carpetas);
      confirmado al mantenedor en el #79. `live_trash` pasa.
- [x] Los 7 tests en vivo pasan con la 1.7.0, incluidos `live_cli` y
      `live_download_dir` (crean carpeta).
- [x] Release **v0.5.0** publicada el 1 dic 2026. El primer intento falló en
      Windows (un test exigía saber el espacio libre, que en Windows no se
      sabe): se borraron el borrador y la etiqueta, se arregló y se volvió a
      etiquetar. En el segundo, GitHub canceló el job de macOS sin arrancarlo;
      `gh run rerun --failed` lo completó. Resultado: 13 assets, checksums OK,
      `latest.json` con la 0.5.0 y sus 8 firmas iguales a los `.sig`, `.dmg`
      con el mismo requisito de firma que la app instalada (`c3dcfb53…`),
      entitlement de Fotos, `codesign --verify` OK, y la CLI 1.7.0 idéntica a
      la oficial. El feed del actualizador ya da la 0.5.0.
- [x] Actualizada desde la app a la 0.5.0 (2 dic 2026), y la CLI a la 1.8.1
      desde Ajustes. Con las dos pasan los 7 tests en vivo y los 105
      unitarios de la 0.5.0.
- [ ] Probar en pantalla lo de arriba y la Papelera.

### 32. CLI 1.7.1–1.8.1, «Copiar a…» e informe de fallo — 0.5.1 (2 dic 2026)

Pedido por el usuario: adaptar la app a lo nuevo de la CLI (respuestas del
mantenedor al #79) y ver qué funciones de la CLI faltan en la app.

- [x] **1.8.1, subida sin respuesta:** tras un `502`/`504` o una conexión
      muerta con la parte ya enviada, la CLI la busca en la carpeta (2 min
      más 4 por GB, hasta 20) y avisa con un evento `waiting`
      (`reason: "unanswered"`, `patience_s`). La app lo distingue del de
      `MED-1017`, lo dice en la fila («O2 no ha contestado al recibirlo;
      esperando a que aparezca (hasta N min)…») y amplía el vigilante a esa
      espera más 5 min (antes cortaba a los 15, y una parte de 4 GB puede
      esperar 18). Si no aparece, o el vigilante corta la espera, el error lo
      dice y el reintento espera al menos 10 min (no con la sesión caducada,
      que sigue pausando la cola). Tests de los eventos y de los plazos.
- [x] `live_unanswered` (nuevo): CLI 1.8.1 compilada en debug con
      `O2CLOUD_FAKE_UNANSWERED=1` contra la cuenta: evento `waiting` con
      `patience_s: 120`, el archivo aparece a los 12,6 s y la app lo da por
      subido. Carpeta de prueba borrada para siempre.
- [x] **1.7.1, vaciar papelera:** la CLI borra una a una lo que deja el
      «vaciar» de O2 y sale con 6 y `not_deleted` si queda algo. La app lee
      el JSON también con el 6 y dice qué queda y por qué; ya no repite el
      `trash rm` por su cuenta. Tests con los dos casos y sesión caducada.
- [x] **Límite de carpetas antes de subir una carpeta** (como `upload-dir`
      desde la 1.7.1; la app sube carpetas a su manera): cuenta las carpetas
      que crearía (nombres comparados en NFC, sin las vacías si el ajuste
      está activo) frente a las de la cuenta (`find ""`, 0,9 s con 8.404) y
      las de la papelera; si no caben, no empieza y la fila dice cuántas
      necesita y cuántas hay, y sugiere el .zip. Si no se puede listar la
      cuenta, sube como antes. Tests; `live_folder_room` (nuevo) con la
      cuenta real: `/copias/antiguas/fotos` y `fiesta` en NFD
      cuentan como existentes, solo la carpeta nueva cuenta.
- [x] **«Copiar a…»** (CLI `cp`, en O2, sin descargar): en el menú de una
      selección de archivos (no carpetas ni `.o2part`), con el selector de
      «Mover a…». En su misma carpeta, la copia se llama «nombre (copia)».
      Un nombre ocupado da «Ya hay un archivo con ese nombre allí».
      `live_organize` copia el zip con `--name` y comprueba el rechazo.
- [x] **Ajustes › «Crear informe de fallo…»** (CLI `debug-report -o`):
      .zip con versión, sistema, ajustes sin claves y registros de las
      últimas ejecuciones con los nombres cambiados; no se envía. Probado
      a mano: no lleva el teléfono de la cuenta.
- [x] Revisión independiente del código (subagente), corregido: la nota de
      «no contestó» tapaba la sesión caducada (la cola no se pausaba) y se
      quedaba tras una espera que sí encontró la parte; un corte del
      vigilante durante la espera no alargaba el reintento; `trash empty`
      puede dar `freed`/`left`/`purged` a `null`; la sesión caducada en la
      comprobación de carpetas no pausaba la cola; el informe no se podía
      guardar encima de otro (la CLI no sobrescribe: se escribe al lado y
      se renombra). Queda: desde Cámara o Momentos, copiar a la carpeta del
      propio archivo da «ya hay uno con ese nombre» en vez de «(copia)».
- [x] CLI 1.8.1 incluida y mínima (`MIN_VERSION`, `release.yml`: hashes de
      macOS y Windows, commit `95552fb` para Linux; binario arm64 del repo
      igual al oficial, `1b531fb1…`).
- [x] Los tests en vivo dejaban sus carpetas en la papelera (cuentan para el
      límite): borradas para siempre, y ahora todos los que crean algo lo
      borran también de la papelera.
- [x] **Cámara = todo lo que viene de una sincronización de fotos**
      (pedido por el usuario el 2 dic: dos fotos `@alguien_story_….jpg`
      que sincronizó el móvil y el `.mp4` subido desde Fotos no salían en
      Cámara, porque las reglas por nombre quitan lo que empieza por «@»).
      Ahora Cámara tiene lo que sincroniza el móvil (sin carpeta: lo que
      está en la raíz y no en `ls / --folder-only`) y lo subido desde Fotos
      (biblioteca: fuente `photos`, copia en «/», por ID o nombre), sea cual
      sea el nombre; el resto de la carpeta raíz (los `.mkv`) se queda en la
      raíz. Las subidas desde Fotos van siempre a la raíz, abras la carpeta
      que abras. Si no se puede listar la carpeta raíz, se usan los nombres
      como antes. Datos reales: de 46.718 archivos del móvil, los nombres
      quitaban 3; de la carpeta raíz quedan los 4 vídeos de Fotos (el `.mp4`, nuevo) y salen 9
      `.mkv`. Tests del filtro y de la biblioteca.
- [ ] En la app (pantalla): ver en Cámara › 2026 las dos fotos y el vídeo
      `@alguien_story_…`; subir algo desde Fotos con una carpeta abierta y
      verlo en Cámara.
- [ ] En la app (pantalla): «Copiar a…» a otra carpeta y a la misma;
      «Crear informe de fallo…»; vaciar la papelera.
- [ ] Una subida grande real con los 504 de O2, para contarlo en el #79.
- [x] Release **v0.5.1** publicada el 2 dic 2026. GitHub volvió a cancelar el
      job de macOS sin arrancarlo («not acquired by Runner… capacity
      constraints»); `gh run rerun --failed` lo completó. Resultado: 13
      assets, checksums OK, `latest.json` con la 0.5.1 y sus 8 firmas
      iguales a los `.sig`, la app (y la del `.dmg`) con el mismo requisito
      de firma que la instalada (`c3dcfb53…`), entitlement de Fotos,
      `codesign --verify` OK, y las CLI 1.8.1 arm64 e Intel idénticas a las
      oficiales. El feed del actualizador ya da la 0.5.1.
- [ ] Actualizar desde la app (0.5.0 instalada) y probar en pantalla lo de
      arriba.

### 33. Comprobar con `fix` y «Sincronizar carpeta» — 0.5.2 (3 dic 2026)

Decisiones del usuario (3 dic, una a una en diálogos): `fix` «comprobar y
preguntar»; sincronización «como se comporte la CLI»; la app no sincroniza si
el ensayo crearía gemelas por los acentos, y issue en la CLI (abierta como
[o2cloud-cli#84](https://github.com/danielperez9430/o2cloud-cli/issues/84),
en español a petición suya). #69 cerrada con comentario; #79 espera a la
subida real del disco externo.

- [x] Antes de subir archivos o carpetas, `fix --json` (solo lee) y, si
      encuentra algo, «Reparar y subir» / «Subir sin reparar» / «Cancelar».
      Medido: 4.670 archivos multimedia de las 4 carpetas pendientes del
      disco externo en 40 s, nada que reparar; `backup` (12.536) en 1 min 43 s,
      13 extensiones equivocadas (8 BMP y 3 TIFF como `.jpg`, un GIF y un
      PNG cambiados). De los 369 rechazos de `backup`, el resto no es cosa de
      `fix`.
- [x] «Reparar…» en una subida fallida que O2 rechazó por su contenido:
      la misma comprobación y pregunta, y vuelve a subirla (con su nombre
      nuevo si cambia). Tests de lectura del JSON de `fix` (formas reales de
      la 1.8.1: PNG como `.jpg`, nombre entre comillas, `damaged`).
- [x] «Sincronizar carpeta…» (`upload-dir --update [--delete --delete-max
      N] --json-lines`): ensayo primero; gemelas por acentos detectadas con
      `find ""` y rechazadas; con borrados, pregunta si quitarlos; trabajo
      de cola (`sync` en `queue.json`). `live_sync` (nuevo) contra la
      cuenta: el ensayo NFD marca la gemela; un archivo nuevo, uno cambiado
      y uno borrado dan subir 1, actualizar 1 y quitar 1, y la ejecución lo
      hace. Carpeta de prueba borrada para siempre.
- [x] Revisión independiente del código (subagente), corregido: `fix` sale
      con 2 (no 6) si algo no se pudo reparar, con su lista: la app la leía
      como error y cancelaba la subida tras renombrar; y lo que eliges tú no
      lo renombra nunca (se dice «renómbralo tú»). Una sincronización rompía
      los avisos de fin de las demás subidas (su resultado no es un resumen
      de subida). Borrados que la CLI retiene (`delete_withheld`) salían
      como «Sincronizada»: ahora lo dice y queda como fallida. El ensayo con
      `--delete` lo rechaza la CLI en carpetas vacías, con nombres que O2
      cambia o raíces de disco: ahora se ensaya sin él y se dice por qué.
      La sincronización pasa antes la comprobación de `fix`; las gemelas
      también se buscan sin emoji (O2 los quita); se avisa de las copias
      repetidas que `--delete` también tira; se cuentan bien carpetas
      borradas y borrados fallidos; un disco que se va a mitad deja el
      trabajo esperando.
- [x] Los 10 tests en vivo pasan con la 1.8.1 (con `live_sync`), en paralelo
      a la subida del disco externo; 116 unitarios.
- [ ] En la app (pantalla): subir una carpeta con un PNG llamado `.jpg` y ver
      la pregunta; «Sincronizar carpeta…» con algo cambiado y algo borrado.
- [x] Release **v0.5.2** publicada el 3 dic 2026, a la primera: 13 assets,
      checksums OK, `latest.json` con la 0.5.2 y sus firmas iguales a los
      `.sig`, la app (y la del `.dmg`) con el requisito de firma `c3dcfb53…`,
      entitlement de Fotos, `codesign --verify` OK, CLI 1.8.1 oficiales. El
      feed del actualizador ya da la 0.5.2.
- [x] O2 respondió `408 Request Timeout` («Server timeout waiting for the
      HTTP request from the client») a 42 de 109 archivos de
      `juegos` (CLI `upload-dir`, 2 a la vez), a los
      pocos segundos de empezar cada uno; en el segundo intento a 22. Nada
      quedó guardado. Ni la CLI ni la app lo reintentaban: la app sí desde
      ahora (siguiente versión).

### 34. CLI 1.8.2 y reintento de los 408 — 0.5.3 (3 dic 2026)

El mantenedor respondió a la #84 con la 1.8.2 (en una hora): `upload`,
`upload-dir` y su `--delete`, y las rutas de la nube, emparejan los nombres
sea cual sea la codificación de sus acentos; y arregla que renombrar un
archivo con tildes o «ñ» lo corrompía (`maÃ±ana`), lo que afectaba a
«Renombrar…» de la app.

- [x] Buscado en la cuenta `Ã` y `Â`: ningún nombre corrompido.
- [x] Con la 1.8.2 mínima, la app ya no busca gemelas por los acentos antes
      de sincronizar (lo hace la CLI): fuera `twins` y su `find ""`.
      `live_sync`: la carpeta en NFD frente a la de O2 en NFC sale igual
      (0 por subir, 0 carpetas nuevas; con su misma fecha, si no `--update`
      la ve más nueva, como debe).
- [x] La app reintenta los `408 Request Timeout` de O2 (sección 33).
- [x] CLI 1.8.2 incluida y mínima (`release.yml`: hashes de macOS y Windows,
      commit `bffbd09`; binario arm64 del repo igual al oficial, `2a4296c6…`).
      115 unitarios y los 10 en vivo pasan con la 1.8.2 (`live_unanswered`
      con la 1.8.2 en debug).
- [x] Release **v0.5.3** publicada el 3 dic 2026, a la primera: 13 assets,
      checksums OK, `latest.json` con la 0.5.3 y sus firmas iguales a los
      `.sig`, la app (y la del `.dmg`) con el requisito de firma `c3dcfb53…`,
      entitlement de Fotos, `codesign --verify` OK, CLI 1.8.2 arm64 e Intel
      idénticas a las oficiales. El feed del actualizador ya da la 0.5.3.
- [x] #84 contestada (texto aprobado por el usuario) y cerrada.
- [ ] Actualizar desde la app y probar en pantalla «Sincronizar carpeta…» y
      la comprobación antes de subir (sección 33).

### 35. «Saltar todos» de una vez — 0.5.4 (4 dic 2026)

Al subir una tarjeta de cámara con muchos archivos ya en O2, «Saltar todos»
solo desmarcaba las casillas y había que pulsar «Continuar» después; y el
botón de transferencias (que cuenta solo lo que sube) parecía contar
también los saltados. Comprobado con la cola guardada: los que esperaban
eran justo los que no estaban en O2 (ni por nombre y tamaño ni por hash).

- [x] «Ya está en O2»: «Saltar todos» (botón principal) y «Subir todos»
      cierran y lo hacen; al marcar alguno el principal pasa a «Subir el
      marcado» / «Subir los N marcados»; «Marcar todos» marca todos, a medias
      sale indeterminada y se oculta con un solo archivo («Saltar» /
      «Subir otra copia»). «Cancelar» y Escape no encolan nada.
- [x] El texto dice cuántos otros van a la cola igualmente, y al cerrar un
      aviso: «N archivos a la cola; M saltados porque ya estaban en O2.»
- [x] «Otra versión en O2»: «Ignorar todos» (principal), «Sobrescribir
      todos» y «Sobrescribir los marcados»; Escape ignora todos. En todos
      los casos se avisa a la cola (`queue_conflicts_answered`).
- [x] Escape cierra el diálogo antes que el panel de transferencias que la
      comprobación de duplicados abre detrás (antes hacían falta dos).
      Sin diálogo, Escape sigue cerrando el panel.
- [x] Probado en Chrome headless contra `vite preview`, con el IPC de Tauri
      simulado (soltar archivos → `library_check_paths` → diálogo →
      `queue_add`), sin tocar la app instalada, que estaba subiendo.
      115 unitarios pasan.
- [x] Release **v0.5.4** publicada el 4 dic 2026, a la primera: 13 assets,
      checksums OK (y la descarga pública igual), `latest.json` con la 0.5.4
      y sus firmas iguales a los `.sig`, la app (y la del `.dmg`) con el
      requisito de firma `c3dcfb53…`, entitlement de Fotos, `codesign
      --verify` OK, universal, CLI 1.8.2 arm64 e Intel idénticas a las
      oficiales. El feed del actualizador ya da la 0.5.4.
- [ ] Actualizar desde la app y ver el diálogo con una subida real que
      tenga duplicados.

### 36. CLI 1.9.1 y «Añadido» — 0.5.5 (6 dic 2026)

La 1.9.0 añade `added` a `ls` y `find --json` (cuándo se añadió el archivo a
la cuenta; un renombrado o un movimiento no lo cambia) y hace que
`upload-dir --update` diga qué cambió. La 1.9.1 arregla la pila en Windows y
la espera por el bloqueo de sesión. La app exige la 1.9.1 y muestra
«Añadido» como columna ordenable.

- [x] `cargo test` (127, 10 en vivo ignorados) y `npm run build` con la 1.9.1.
- [x] Un listado viejo sin `added` se sigue leyendo; los archivos en partes
      toman la fecha de alta de su primera parte.
- [x] Release **v0.5.5** publicada el 6 dic 2026, a la primera: 13 assets,
      checksums OK (y la descarga pública igual), `latest.json` con la 0.5.5
      y las URLs de la release, universal arm64/x86_64 con CLI 1.9.1 en las
      dos rebanadas, `codesign --verify` OK y entitlement de Fotos. El feed
      del actualizador ya da la 0.5.5.
- [ ] En una cuenta real: ordenar por «Añadido», comprobar que un renombrado
      no cambia la fecha y que una copia sí.
- [ ] Repasar el listado de un archivo subido en partes y la caché de 1.8.2
      tras actualizar.
- [ ] Probar la 1.9.1 en Windows (pila y bloqueo de sesión).
- [ ] Actualizar desde la app y comprobar que el aviso ofrece la 0.5.5.

### 37. macOS 28 y el CLI Intel — 0.5.6 (6 dic 2026)

macOS 27 avisa de que el soporte para apps Intel termina en macOS 28
([Apple 102527](https://support.apple.com/es-es/102527)). En la 0.5.5 el
único Mach-O solo-Intel del bundle era el CLI x86_64 que se empaquetaba
junto al arm64; la app y el resto de componentes ya eran universales.

- [x] Los dos binarios oficiales de `o2cloud` se combinan con `lipo` en un
      único `src-tauri/bin/macos/o2cloud` universal.
- [x] La app busca `bin/macos/o2cloud`; el bundle de prueba no contiene
      ningún ejecutable solo-Intel (solo el `.app` universal y el CLI
      universal).
- [x] `cargo test` (128) y `npm run build` con el CLI universal.
- [x] Release **v0.5.6** publicada el 6 dic 2026, a la primera: 13 assets,
      checksums OK (y la descarga pública igual), `latest.json` con la 0.5.6,
      app universal y CLI universal 1.9.1, sin ningún Mach-O solo-Intel;
      `codesign --verify` OK y entitlement de Fotos. El feed del actualizador
      ya da la 0.5.6.
- [ ] Instalar la 0.5.6 y comprobar que macOS 27 ya no la marca en
      Ajustes › General › Información › Apps para Intel.
- [ ] Probar el CLI universal en un Mac Intel.

### 38. CLI 2.2.0, la sesión en el llavero y el nombre Cúmulo — rama `cli-v2-ux` (7 dic 2026)

La app lee el esquema 2 del CLI y exige e incluye la 2.2.0; la 1.x ya no
sirve. La 2.x guarda los secretos de la sesión en el llavero del sistema
(Llavero de macOS, Administrador de credenciales de Windows, Secret Service
en Linux) y el resto en `auth.json`; su primera ejecución mueve sola la
sesión de la 1.x, y desde entonces una 0.5.x ya no la lee. La release deja
al CLI usar el llavero (la app ya no fuerza `O2CLOUD_KEYCHAIN=0`, que queda
para un NAS, un servidor o tareas sin escritorio). La rama sale entera como
**Cúmulo 1.0.0** (el renombre, al final de esta sección).

- [x] 156 salidas reales de la 2.2.0 contra el O2 simulado del CLI (92 de
      lecturas y acciones, 64 de transferencias), ninguna escrita a mano: un
      test las lee todas con `cli_schema` y las transferencias pasan por los
      mismos lectores que usa la app.
- [x] `cargo test` (179, 10 en vivo ignorados) y `npm run build` con la
      2.2.0. Una cola y una caché de listados de la 0.5.6 se siguen leyendo.
- [x] `src-tauri/bin/macos/o2cloud`: universal 2.2.0 hecho con `lipo` de los
      dos binarios oficiales, comprobados con el `SHA256SUMS` de la release y
      con `gh attestation verify` (hechos por el release.yml del CLI en
      `v2.2.0`, `634f0cc`). Cada rebanada es idéntica a la oficial;
      `--version` da `o2cloud 2.2.0` en las dos y `capabilities --json` el
      esquema 2 con `keychain`.
- [x] `release.yml`: hashes de la 2.2.0 en macOS y Windows. En Linux, el
      binario oficial `x86_64-unknown-linux-gnu` en vez de compilar el CLI:
      lo que exige de glibc llega a `GLIBC_2.34` (sus dos referencias a 2.39
      son débiles), así que arranca en Ubuntu 22.04, y el paso lo comprueba.
      Los 183 símbolos de GTK, WebKit y GLib que pide son los mismos que los
      de la 1.9.1, que ya arrancaba en el runner de 22.04.
- [x] Firma: el CLI incluido va como recurso y Tauri no lo vuelve a firmar
      (la firma de la app solo sella sus bytes). La rebanada arm64 oficial
      lleva la firma ad hoc del enlazador (`cdhash 1ca0860e…`, sin
      TeamIdentifier) y la x86_64 ninguna: para el Llavero, cada binario del
      CLI es un programa distinto.
- [x] Llavero en un Mac real (7 dic, Apple Silicon): la 2.2.0 oficial movió
      la sesión de `auth.json` al llavero sin preguntar (`stored:
      keychain`). La 2.1.0 oficial, al leerla, hizo salir dos diálogos de
      contraseña (con «Permitir», uno por acceso). Firmadas la 2.2.0 y la
      2.1.0 con una misma identidad y el identificador
      `es.dabi.o2cloud.cli`: dos diálogos la primera vez («Permitir
      siempre»), y después la 2.1.0, la 2.2.0 y la universal (arm64 y x86_64
      por Rosetta) leen la sesión sin preguntar. Por eso CI firma el CLI
      incluido con el certificado de la app («Sign the bundled o2cloud CLI
      (macOS)»); el mismo comando se probó aquí con otra identidad.
- [x] Tests en vivo con la 2.2.0 (universal, firmada como en CI) contra la
      cuenta real, con la sesión en el llavero: `live_folder_room`,
      `live_labels`, `live_organize`, `live_thumbnails`, `live_trash`,
      `live_whole_files`, `live_download_dir`, `live_sync` y `live_cli`, 9 de
      9 en 227 s (`live_unanswered` necesita un CLI de depuración).
- [x] La app de la rama (`tauri dev`) con la 0.5.6 cerrada: carga la cola y
      la biblioteca de la 0.5.6, entra sola con las cookies de su ventana de
      acceso (la 2.2.0 guarda la sesión en el llavero, sin diálogos) y se usa
      con normalidad.
- [x] CLI 2.2.1 (8 dic), exigida e incluida: solo dependencias (serde_json
      1.0.157 por RUSTSEC-2026-0650, sha2, zip), mismo esquema y comandos.
      Los cuatro archivos, comprobados con `SHA256SUMS`, los digest de la
      API de GitHub y `gh attestation verify` (`v2.2.1`, `0e844e3`); cada
      rebanada de la universal idéntica a la oficial, `--version` 2.2.1,
      `capabilities` con el esquema 2 y Linux hasta `GLIBC_2.34`. No cambia
      nada de comportamiento: lo probado arriba con la 2.2.0 sigue valiendo.
- [ ] Llavero con la release: la app publicada (CLI firmado en CI con el
      certificado propio) al actualizar desde la 0.5.6 mueve la sesión sin
      volver a entrar y sin preguntar; tras una segunda release con otro CLI,
      sigue sin preguntar. «Denegar»: qué ve la app (mensaje en castellano).
- [ ] Ajustes en macOS: sin «Buscar actualización» del CLI ni aviso de CLI
      nueva al arrancar; un CLI gestionado de antes no se usa. En Windows y
      Linux, Ajustes sigue ofreciendo e instalando la 2.x más nueva.
- [ ] Volver a la 0.5.6 después: pide entrar de nuevo, y la 2.x vuelve a
      mover la sesión al llavero.
- [ ] Windows: la 2.2.1 incluida, la sesión en el Administrador de
      credenciales, una subida y una descarga.
- [ ] Linux: el binario oficial en Ubuntu 22.04 y 24.04 (`.deb` y AppImage),
      con Secret Service y sin él (todo en `auth.json`).
- [ ] Mac Intel: el CLI universal (rebanada x86_64 sin firma) y el llavero.
- [ ] Actualizar desde la 0.5.6 con una cola pendiente: sigue sola, sin
      volver a entrar.
- [ ] `download-dir` de una carpeta enorme en un disco lento (hasta 3 min sin
      eventos al empezar): que no se corte por falta de actividad.
- [ ] «Enlaces compartidos» cuando falla el listado de enlaces a archivos de
      O2 (`shares` depende ahora también de él).
- [ ] Una sesión de tipo app «caducada» que el CLI renovaría solo (ya pasaba
      en la 0.5.6), ahora con la renovación en el llavero.
- [ ] `O2CLOUD_KEYCHAIN=0` en el entorno de la app: la sesión vuelve a
      `auth.json` y se queda allí.
- [ ] macOS 11 como mínimo (antes 10.15; decidido para el rediseño, que usa
      CSS moderno sin PostCSS): `minimumSystemVersion` 11.0 en
      `tauri.conf.json`, que Tauri lleva al `LSMinimumSystemVersion` del
      `Info.plist` y al `MACOSX_DEPLOYMENT_TARGET` del build. Comprobar en la
      `.app` de la release que dice 11.0, que abre en un Mac con macOS 11 si
      hay uno a mano (con «Subir desde Fotos») y que en uno con 10.15 macOS
      no la deja abrir.

#### Renombre a Cúmulo

La app pasa de «O2 Cloud» a **Cúmulo** («Cliente para O2 Cloud y Movistar
Cloud») con el icono C «Ventana». Se quedan el identificador
`es.dabi.o2cloud`, el ejecutable `o2cloud-app`, el CLI, el certificado, las
claves `o2cloud.*` del `localStorage` y `/.o2cloud-gui`. Plan y motivos:
`design/renombre/PLAN.md`. Lo que no se puede probar sin instaladores va con
los pasos exactos; las pruebas que imitan al actualizador se hacen con el
borrador, antes de publicar.

- [x] `rename.rs`: 12 tests con carpetas temporales (nunca `/Applications`):
      renombra `O2 Cloud.app` a `Cúmulo.app` y abre la copia renombrada;
      deja cualquier otro nombre; no pisa un `Cúmulo.app` que ya esté (ni
      en NFD); deshace el cambio si la copia renombrada no abre; sigue con el
      nombre viejo si no puede renombrar (carpeta de solo lectura); avisa de
      una segunda copia solo si es esta app (identificador en su
      `Info.plist`). En builds de depuración (`tauri dev`) no hace nada.
- [x] `npx tauri inspect wix-upgrade-code`: «Application Upgrade Code
      override: fa59e285-d8c6-5eeb-93d8-d82a57b568c7» (el derivado de
      «Cúmulo» sería `f9a14048-…`); el paso nuevo de `release.yml` lo
      comprueba igual.
- [x] Ninguna «ú» en NFD:
      `LC_ALL=C grep -rn $'u\xcc\x81' --exclude-dir=node_modules --exclude-dir=target --exclude-dir=.git .`
      no encuentra nada.
- [x] `releaseAssetNamePattern` leído en el código de `tauri-action@v1`
      (`createArtifact`, `getAssetName`, `ghAssetName`): da
      `Cumulo_<v>_universal.dmg`, `…_universal.app.tar.gz`,
      `…_x64-setup.exe`, `…_x64.msi`, `…_amd64.deb`, `…_amd64.AppImage` y sus
      `.sig`; GitHub no los cambia (solo letras, cifras, `_`, `-` y puntos).
- [x] `src-tauri/windows/hooks.nsh` revisado contra la plantilla de NSIS de
      `tauri-bundler` 2.10.4 (no hay `makensis` aquí): se incluye antes de los
      `!define` y se expande al final de la sección `Install`.
      `SetLnkAppUserModelId` usa `$0`–`$5`, así que el indicador del acceso
      del escritorio va en `$R9` (el boceto del plan lo perdía).
- [x] `cargo test` (191, 10 en vivo ignorados), `cargo clippy --all-targets`
      sin avisos nuevos y `npm run build`.
- [x] Arnés: frente a la línea base anterior cambian 79 de 83 capturas, todas
      por el nombre: la marca y «Cúmulo» en la barra superior (el chip de
      sesión se desplaza), el diálogo de inicio de sesión (marca, nombre y
      descripción), Ajustes (sección «Cúmulo» con la descripción y la ruta
      real del CLI incluido, que desplaza lo de debajo), el aviso de versión
      nueva y el permiso de Fotos («Cúmulo necesita permiso…»). Las 4 iguales
      son el visor y el pase, que tapan la barra. Línea base rehecha; una
      segunda comparación da 83 de 83 iguales. `axe.json` pierde el fallo de
      contraste del distintivo «O2» (un degradado); `a11y.mjs --baseline`: 0
      empeoran, 0 mejoran. Los avisos de renombrado y de copia duplicada se
      miraron con un escenario temporal (no está en el arnés).

Antes de etiquetar, en el Mac:

- [ ] `./app.sh build` → `src-tauri/target/release/bundle/macos/Cúmulo.app`.
      `plutil -p …/Cúmulo.app/Contents/Info.plist`: `CFBundleName` y
      `CFBundleDisplayName` = `Cúmulo`, `CFBundleExecutable` = `o2cloud-app`,
      `CFBundleIdentifier` = `es.dabi.o2cloud`, `NSPhotoLibraryUsageDescription`
      = «Cúmulo necesita acceso a tu biblioteca de Fotos… a O2 Cloud.».
      El icono del Finder es el nuevo.
- [ ] Renombrado en local: **cierra antes la app instalada** (las dos copias
      compartirían `queue.json`) y deja la cola vacía o en pausa.
      `mkdir -p /tmp/renombre && cp -R src-tauri/target/release/bundle/macos/Cúmulo.app "/tmp/renombre/O2 Cloud.app" && open "/tmp/renombre/O2 Cloud.app"`
      → queda solo `/tmp/renombre/Cúmulo.app`, la app se abre una sola vez y
      avisa «O2 Cloud ahora se llama Cúmulo…». Ciérrala.
- [ ] Sin poder renombrar: borra `/tmp/renombre/Cúmulo.app`, vuelve a
      copiar la app como `/tmp/renombre/O2 Cloud.app`, `chmod a-w /tmp/renombre`
      y ábrela: arranca con el nombre viejo, sin errores, y Ajustes › Cúmulo
      dice que no ha podido cambiar el nombre. Ciérrala,
      `chmod u+w /tmp/renombre && rm -rf /tmp/renombre` (una sola copia
      instalada).
- [ ] La ventana se titula «Cúmulo»; la de inicio de sesión de O2, «Iniciar
      sesión en O2 Cloud».

Borrador de la release:

- [x] 11 archivos `Cumulo_<v>_…` (ASCII) más `latest.json` y
      `SHA256SUMS.txt`; `shasum -a 256 -c SHA256SUMS.txt` da OK.
- [x] `latest.json`: la versión y las 8 plataformas apuntan a esos archivos
      (`gh release download vX --pattern latest.json --output - | jq '.version, (.platforms | map_values(.url))'`).
- [x] Título de la release «Cúmulo vX».
- [x] `.deb`: `dpkg-deb -f Cumulo_<v>_amd64.deb Package Conflicts Replaces Description`
      → `cumulo`, `o2-cloud`, `o2-cloud`, «Cliente para O2 Cloud y Movistar
      Cloud»; `dpkg-deb -c` contiene `usr/share/applications/Cumulo.desktop`
      (con `Name=Cúmulo`) y `usr/lib/Cumulo/bin/linux-x86_64/o2cloud`.

1.0.1 (9 dic): Cúmulo dejaba de decir «Cliente para O2 Cloud y Movistar Cloud»: nunca
pudo iniciar sesión en Movistar Cloud, que es otro servicio de Telefónica (cuentas y
servidores propios); el CLI solo se conecta a `cloud.o2online.es`. Ahora dice «Cliente
para O2 Cloud» en el inicio de sesión, Ajustes, la descripción del paquete y la
documentación; los README dicen que Movistar Cloud no se puede usar. Pregunta al CLI
por Movistar Cloud: [o2cloud-cli#99](https://github.com/danielperez9430/o2cloud-cli/issues/99).

- [x] Publicada el 9 dic: el `latest.json` público da la 1.0.1; borrador verificado
      (13 archivos con sus sumas, firmas, `.deb` «Cliente para O2 Cloud»).
- [ ] Actualizar desde la app de 1.0.0 a 1.0.1 con el actualizador de verdad: sin
      segunda copia, la cola y la sesión siguen, sin pedir el llavero (mismo CLI).
- [x] `cargo test` (219), `npm run build`; arnés: cambian solo el inicio de sesión
      y Ajustes (el texto), y el diálogo de Fotos, que salía distinto también sin
      este cambio (una fila de filtros desplazada unos píxeles; el código no ha
      cambiado: es el entorno de Chrome); `a11y.mjs --baseline`: 0 empeoran.

Publicada (9 dic 2026, 10:12 UTC): `gh release edit v1.0.0 --draft=false --latest`.
El `latest.json` público (`releases/latest/download/latest.json`, el que mira la
0.5.6) da la 1.0.0; una descarga pública coincide con `SHA256SUMS.txt`. Cuarto
borrador: los tres anteriores se rehicieron por el aviso del nombre (tapado por el
diálogo del llavero, luego sin ✕) y por las fotos editadas.

- [ ] Una 0.5.6 en otro equipo ofrece la 1.0.0 al arrancar y «Actualizar y
      reiniciar» deja Cúmulo sin segunda copia (macOS, Windows NSIS y MSI, Linux).

Fotos editadas (9 dic): 6 subidas desde Fotos fallaron como «Ya hay un
FullSizeRender.jpeg de otro tamaño en O2»: PhotoKit llama a la versión editada de
una foto o un vídeo `FullSizeRender.<ext>`, la app subía con ese nombre y la
segunda editada chocaba con la primera (sobrescribir habría perdido una foto). Ya
pasaba en la 0.5.6. Ahora sube con el nombre del original y la extensión de la
editada (`IMG_1234.HEIC` editada → `IMG_1234.jpeg`), como Fotos al exportar.

- [x] `photos.rs`: `upload_name` con tests (editadas distintas, sin original, sin
      extensión, varios puntos, un original que es solo `.HEIC`); el listado y la
      ficha de un elemento lo aplican; el front no recibe el nombre original.
- [x] Con el borrador de la 1.0.0 (9 dic, `8d608ed`): «Reintentar» en las 6
      subidas que chocaron; se subieron sin conflicto como `IMG_….jpeg`, una
      `R….jpeg` y una `IMG_….heic` (el nombre de cada original, con los mismos
      tamaños). En Actividad siguen como `FullSizeRender.*` porque la cola guardó
      ese nombre al añadirlas, antes del arreglo; las nuevas ya llevan el bueno.
      Las dos que ya subieron como `FullSizeRender.*` se quedan así (renombrarlas a
      mano si se quiere).

macOS, 0.5.6 → 1.0.0 imitando el actualizador. Con la app cerrada, copia de
seguridad de `/Applications/O2 Cloud.app`; `mkdir -p /tmp/x /tmp/backup &&
tar -xzf Cumulo_<v>_universal.app.tar.gz -C /tmp/x`; cambia el **contenido**
manteniendo la ruta vieja (`mv "/Applications/O2 Cloud.app" /tmp/backup/ &&
mv /tmp/x/*.app "/Applications/O2 Cloud.app"`) y abre «O2 Cloud». Después
de publicar, otra vez con el actualizador de verdad.

- [x] Queda **una sola** app, `/Applications/Cúmulo.app`; no hay
      `O2 Cloud.app`. (8 dic, borrador de la 1.0.0: se renombró sola y volvió a
      abrirse con `--renamed-from-o2-cloud`.) El aviso «O2 Cloud ahora se llama
      Cúmulo…» no se vio: duraba 10 s y salía mientras macOS pedía la contraseña
      del llavero para el CLI nuevo; ahora se queda hasta cerrarlo. Con el
      borrador rehecho (9 dic, `34328bc`): renombrada otra vez desde
      «O2 Cloud.app» y el aviso seguía en pantalla a los 30 s; la cola (18
      subidas desde Fotos en espera) siguió sola con la versión nueva.
- [ ] Finder, Dock (también si estaba fijada), Launchpad y Spotlight dicen
      Cúmulo; la barra de menús, «Acerca de Cúmulo», «Ocultar Cúmulo» y
      «Salir de Cúmulo» también.
- [x] El icono nuevo se ve en el Dock y en el Finder (si no, `touch` del
      bundle). (8 dic)
- [x] La vista Fotos lista sin volver a pedir permiso (8 dic); en Ajustes del
      Sistema › Privacidad › Fotos aparece «Cúmulo».
- [x] La sesión sigue (8 dic: `status` con el CLI de la release, `active`,
      `stored: keychain`). macOS pidió **una vez** la contraseña del llavero:
      el CLI de la release va firmado con el certificado del proyecto, y la
      sesión la había guardado una copia firmada con otro (la de desarrollo).
      Quien venga de la 0.5.6 con la sesión aún en `auth.json` no lo verá
      hasta que el CLI la mueva; las notas ya dicen que puede preguntar una vez.
- [ ] La cola se reanuda si estaba en marcha al actualizar
      (`o2cloud.resumeQueueAfterUpdate`); Ajustes muestra el CLI incluido en
      `…/Cúmulo.app/Contents/Resources/bin/macos/o2cloud`.
- [x] `codesign -d -r- /Applications/Cúmulo.app` → el mismo requisito (8 dic, igual que la 0.5.6)
      (`identifier "es.dabi.o2cloud" and certificate leaf = H"c3dcfb53…"`).
- [ ] Copia duplicada: con `O2 Cloud.app` (0.5.6) y `Cúmulo.app` instaladas,
      abrir Cúmulo → aviso «En Aplicaciones queda una copia vieja de la app,
      «O2 Cloud»…» y la misma línea en Ajustes; no toca ninguna de las dos.
- [x] Un `.dmg` nuevo montado se llama «Cúmulo» y contiene `Cúmulo.app`. (8 dic)

Windows NSIS: 0.5.6 instalada con el `-setup.exe` → 1.0.0. Imitando el
actualizador: `Cumulo_<v>_x64-setup.exe /P /UPDATE /R`; después, con el
actualizador de verdad.

- [ ] Existe `%LOCALAPPDATA%\Cúmulo\o2cloud-app.exe`;
      `%LOCALAPPDATA%\O2 Cloud` ya no existe.
- [ ] En Inicio está «Cúmulo» y no «O2 Cloud». Si había acceso en el
      escritorio, ahora es «Cúmulo».
- [ ] En «Aplicaciones instaladas» solo está «Cúmulo» (editor «dabi»); en el
      registro no quedan `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\O2 Cloud`
      ni `HKCU\Software\dabi\O2 Cloud`.
- [ ] La app se abre sola tras instalar, con la cola, los ajustes y la
      sesión (Administrador de credenciales) intactos;
      `%APPDATA%\es.dabi.o2cloud` intacto.
- [ ] El Administrador de tareas muestra «Cúmulo». El anclaje a la barra de
      tareas se ha perdido: anclar Cúmulo otra vez (dicho en las notas).
- [ ] Instalación manual (doble clic, sin `/UPDATE`) encima de «O2 Cloud»: el
      mismo resultado.
- [ ] Instalación limpia, sin «O2 Cloud»: el hook no hace nada (un solo
      acceso «Cúmulo» en Inicio).

Windows MSI: 0.5.6 instalada con el `.msi` → 1.0.0. Imitando el
actualizador: `msiexec /i Cumulo_<v>_x64.msi /passive /promptrestart AUTOLAUNCHAPP=True`.

- [ ] Solo «Cúmulo» en «Aplicaciones instaladas»; existe
      `C:\Program Files\Cúmulo` y no `C:\Program Files\O2 Cloud`; accesos
      «Cúmulo».
- [ ] Datos, cola y sesión intactos.

Linux:

- [ ] `.deb`: con `o2-cloud` 0.5.6 instalado, `sudo dpkg -i Cumulo_<v>_amd64.deb`
      (lo que hace el actualizador con `pkexec`) → «will remove o2-cloud in
      favour of cumulo»; `dpkg -l | grep -E 'o2-cloud|cumulo'` muestra solo
      `cumulo`; el menú dice «Cúmulo» (y lo encuentra «O2»); la app arranca
      (`/usr/bin/o2cloud-app`) y Ajustes encuentra el CLI incluido en
      `/usr/lib/Cumulo/…`. Después, con el actualizador de verdad.
- [ ] AppImage: actualizar desde la app reemplaza el archivo en su sitio y
      arranca.

Después de publicar:

- [ ] Actualizar de verdad desde la 0.5.6 en el Mac (el flujo de siempre) y
      repetir lo de macOS.
- [ ] `gh repo edit --description "Cúmulo: unofficial desktop client for O2 Cloud and Movistar Cloud (Tauri + o2cloud-cli)."`;
      la página de la release y el README dicen «Cúmulo» y mantienen el
      aviso de no afiliación.

#### Rediseño, fase 3B: la barra de título unificada

La barra superior se va: la de herramientas del contenido es también la barra de título
en macOS (`titleBarStyle: "Overlay"`, `hiddenTitle`, `trafficLightPosition` 20, 28 en
`tauri.conf.json`), con los semáforos sobre la franja de arriba de la barra lateral y
`data-tauri-drag-region` donde nada coge el clic. Además: iconos en lugar de emoji y
glifos, la selección en una barra de estado abajo, la lista y sus menús con el teclado,
la barra lateral como cajón en estrecho y el zoom de la vista web (`zoomHotkeysEnabled`).
Qué cambia y por qué: `design/fase3/README.md` (3B). Los permisos nuevos de
`capabilities/default.json`: `core:window:allow-start-dragging` (arrastrar) y
`core:webview:allow-set-webview-zoom` (el zoom en macOS y Linux).

- [x] `npm run build`; `cargo test` (193, 10 en vivo ignorados) con la configuración nueva,
      que `tauri-build` valida con los permisos.
- [x] Arnés: frente a la línea base de 3A cambian las 99 capturas, todas a propósito, y hay
      15 nuevas (Windows y Linux, 900 px, la ventana estrecha con el cajón, el menú de una
      fila con Mayús+F10, el ⋯ de la barra de estado, Cámara con el teclado). Línea base
      rehecha; una segunda ejecución da 114 de 114 iguales.
- [x] `a11y.mjs --baseline`: 0 empeoran, 23 mejoran (124 de 136, antes 101), entre ellas
      los dos bloqueantes y `zoom-permitido`; axe sin violaciones en claro (44 pantallas y
      diálogos) ni en oscuro (16).

Arreglos tras la prueba en la app del 7 dic (lo de «por comprobar otra vez», abajo):

- [x] `npm run build`; `cargo test` (197, 10 en vivo ignorados), con 4 nuevos de la barra de
      menús (`app_menu.rs`): los menús y sus títulos en español, cada orden del front una vez
      y en `MENU_COMMANDS` de main.ts, los atajos se leen como los lee Tauri y no chocan con
      los del sistema, y los títulos de Mostrar/Ocultar.
- [x] Arnés: frente a la línea base cambian 11 capturas, todas a propósito (Ajustes sin el
      foco en «Límite de subida», ⌥⌘L en la lista de atajos, Recargar en la barra a 550 px) y
      hay 3 nuevas (Actividad acoplada a 1280 y a 1100, la ventana al 160 %). Línea base
      rehecha; una segunda ejecución da 117 de 117 iguales.
- [x] `a11y.mjs --baseline`: 0 empeoran; 52 comprobaciones nuevas, todas bien (176 de 188):
      `columnas-y-barra` (Recargar, las columnas y la barra con Actividad acoplada a 1280 y
      1100, superpuesta a 900, a 900, 550, 450, con el zoom de la vista al 160 % y con
      `zoom: 1.6`), `atajos-menu` (⌥⌘L, ⌃⌘F para el menú, ⌘+ tomado, las órdenes del menú
      simuladas) y, en `dialogos`, el foco de Ajustes en su título (también con ⌘,), Esc
      desde «Límite de subida» y el foco de Renombrar. axe sin violaciones (también la
      ventana al 160 %).

En `tauri dev`, en el Mac (comprobado por el orquestador el 7 dic con la app real, WKWebView
en macOS 27):

- [x] La ventana se arrastra desde la franja de arriba de la barra lateral y desde los huecos
      de la barra de herramientas.
- [ ] Y desde el título de la vista y la cabecera de Actividad; con un diálogo abierto,
      desde su fondo; con el visor abierto, desde su fila de arriba.
- [x] Los botones de la barra (‹ › Subir, Recargar, Actividad, el cajón), la ruta, el
      buscador y Lista/Mapa responden al clic y no arrastran, también en su parte de arriba.
- [x] Doble clic en un hueco de la barra: la ventana se amplía, y otro doble clic la
      devuelve.
- [x] Pantalla completa con el botón verde: los semáforos se van y, al salir, vuelven a su
      sitio.
- [x] ⌘+ hasta que la barra lateral pasa a cajón: el botón de la izquierda lo abre y funciona.
- [x] ⌘, abre Ajustes; Mayús+F10 en una fila abre su menú con el foco dentro.
- [ ] Al fallar en esa prueba (⌥⌘0, los semáforos altos, las columnas con zoom, el foco de
      Ajustes, sin barra de menús, Recargar con Actividad acoplada), arreglado así; por
      comprobar otra vez (al cambiar `src-tauri`, `tauri dev` vuelve a compilar y abre la
      ventana de nuevo):
  - [x] **Semáforos** (`y` 24 → 28): su centro, a ≈ 26 pt del borde de arriba, a la altura
        del título de la vista y de ‹ › (antes 21,7). A unos 20 px del borde izquierdo.
      Comprobado en la app real el 8 dic (CLI 2.2.1 firmada, osascript): centro de los semáforos a 25,75 pt, el del título a 25,5 pt.
  - [x] **⌥⌘L** abre y cierra Actividad, sin tocar el zoom, también con el foco en el
        buscador; ⌥⌘0 ya no hace nada de Actividad. El botón dice «Actividad (⌥⌘L)» y
        Ajustes › Atajos de teclado, ⌥⌘L.
      Comprobado en la app real el 8 dic (CLI 2.2.1 firmada, osascript): ⌥⌘L cierra y abre Actividad sin tocar el zoom.
  - [x] **Columnas con zoom**: ventana de 1100×720, ⌘+ hasta 160 % (cajón), «Viajes» o una
        carpeta con nombres largos: sin «Añadido»; a 200 %, sin «Fecha» tampoco si la lista
        baja de 520 px; los nombres, enteros o casi. ⌘0 y todo vuelve.
      Comprobado en la app real el 8 dic (CLI 2.2.1 firmada, osascript): a 160 % sale el cajón, sin «Añadido», nombres enteros; ⌘0 vuelve.
  - [x] **Recargar siempre**: con Actividad acoplada a 1100 (y a 1280), a 900 con Actividad
        superpuesta y con ⌘+ hasta 200 %, el botón ↻ sigue en la barra. Al estrecharse,
        primero se estrecha el buscador, luego «Subir» se queda en su icono y luego la ruta se
        pliega en «…».
      Comprobado en la app real el 8 dic (CLI 2.2.1 firmada, osascript): a 1100 con Actividad acoplada, ↻ y «Subir» con texto; el buscador se estrecha; a 160 %, también.
  - [x] **Ajustes y diálogos**: ⌘, abre Ajustes arriba del todo con el foco en su título (no
        en «Límite de subida»); Tab va a sus controles; Esc lo cierra desde cualquier campo
        (también con el foco en «Límite de subida») y el foco vuelve a donde estaba. Con
        un desplegable de Ajustes abierto, Esc cierra solo el desplegable. Nueva carpeta y
        Renombrar siguen empezando en su campo.
      Comprobado en la app real el 8 dic (CLI 2.2.1 firmada, osascript): ⌘, abre arriba sin el foco en «Límite de subida»; con el foco en ese campo, Esc (tecla 53) lo cierra. (`cliclick kp:esc` no vale para probarlo: no manda un Esc que WebKit entienda; el fallo del 7 dic venía de ahí.)
  - [x] **Barra de menús en español**: Cúmulo (Acerca de Cúmulo, Ajustes… ⌘,, Servicios,
        Ocultar Cúmulo ⌘H, Ocultar otros ⌥⌘H, Mostrar todo, Salir de Cúmulo ⌘Q), Edición
        (Deshacer, Rehacer, Cortar, Copiar, Pegar, Seleccionar todo; y lo que añade el
        sistema), Visualización (Ocultar barra lateral ⌃⌘S, Mostrar Actividad ⌥⌘L, Ampliar
        ⌘+, Reducir ⌘-, Tamaño real ⌘0, Entrar en pantalla completa ⌃⌘F), Ventana (Cerrar ⌘W,
        Minimizar ⌘M, Zoom, Traer todo al frente y la lista de ventanas) y Ayuda (el buscador
        del sistema y «Cúmulo en GitHub», que abre el repositorio en el navegador). Anotar
        lo que salga en inglés o con un atajo raro (Ampliar usa la tecla «+» del teclado
        numérico para mostrar ⌘+).
      Comprobado en la app real el 8 dic (CLI 2.2.1 firmada, osascript): Cúmulo, Edición, Visualización, Ventana y Ayuda, todo en castellano; «Mostrar Actividad» sigue el estado del panel.
  - [ ] Cada orden del menú con el ratón: Ajustes… abre Ajustes (foco en el título);
        Mostrar Actividad / Ocultar Actividad y Ocultar barra lateral / Mostrar barra lateral
        cambian de título según estén; en ancho, Ocultar barra lateral la deja en cajón (con
        su botón en la barra; se recuerda al volver a abrir) y Mostrar la devuelve; en
        cajón, abre y cierra el cajón. Ampliar, Reducir y Tamaño real cambian el zoom un paso
        cada vez y siguen el mismo nivel que ⌘+ ⌘− ⌘0.
  - [ ] Las teclas no hacen las cosas dos veces: ⌘, abre Ajustes una vez, ⌥⌘L abre Actividad
        (no la abre y la cierra), ⌘+ amplía un solo paso. ⌃⌘F entra y sale de pantalla
        completa (antes iba al buscador) y ⌃⌘S oculta y muestra la barra lateral.
      8 dic: ⌃⌘F entra y sale de pantalla completa y la ventana vuelve a su sitio (lo demás, por comprobar).
  - [ ] ⌘C, ⌘V, ⌘X, ⌘Z y ⌘A en el buscador y en los campos de Ajustes funcionan; ⌘A fuera
        de un campo selecciona todo de la lista.
  - [ ] Salir de Cúmulo (⌘Q, o el menú) con una subida en curso: la app se cierra y en la
        siguiente apertura la cola sigue (el CLI se paró al salir, como antes). ⌘W cierra la
        ventana y la app, igual.
  - [ ] Los diálogos nativos (abrir, guardar, confirmar) y lo que añade el sistema a los menús
        salen en español (`Info.plist`: `CFBundleDevelopmentRegion` y
        `CFBundleLocalizations` «es»).
- [ ] ⌘− y ⌘0 vuelven del zoom (el nivel de zoom no se recuerda al volver a abrir); a 200 %
      la barra de herramientas empieza justo después de los semáforos.
- [ ] ⌘[ y ⌘] van atrás y adelante.
- [ ] El nombre de la foto del visor no queda debajo de los semáforos.
- [ ] En oscuro, la barra y la franja como en `design/diagnostico/capturas/03-raiz-dark.png`.

En Windows y Linux, con la release:

- [ ] La barra de título del sistema, con «Cúmulo»; debajo, la barra de herramientas, sin
      semáforos ni hueco a su izquierda; no arrastra la ventana ni la maximiza con doble
      clic. La barra lateral, sólida. Sin barra de menús (como antes).
- [ ] Ctrl+más, Ctrl+menos y Ctrl+0 amplían y reducen (Windows: el zoom de WebView2;
      Linux: el de Tauri); Ctrl+, abre Ajustes; Alt+← y Alt+→ van atrás y adelante;
      Ctrl+Alt+L abre Actividad sin cambiar el zoom, también desde el buscador.

#### Mover por partes (FOL-1036)

O2 no mueve de una vez una carpeta con más de 1.000 elementos (`quota`:
`folder_move_items: 1000`; el 7 dic una carpeta con 1.160 archivos sueltos dio
FOL-1036 y otra con 1.034 en subcarpetas se movió). «Mover a…» ya no falla: si O2
rechaza la carpeta entera (por su `sapi_code`), la app la mueve por partes sin
preguntar, como un trabajo de la cola en un carril propio (`move_parts.rs`): crea
«Destino/Carpeta», mueve sus subcarpetas una a una (una también demasiado grande,
igual, por partes) y sus archivos de dos en dos, y cuando un listado nuevo la ve
vacía la lleva a la papelera (`rm` sin `-r`, que se niega si queda algo) y la borra
para siempre de ella (`trash rm folder:<id>`), solo a ella, para que no cuente en las
10.000 carpetas. Se reanuda tras pausa, cierre, sesión caducada o «Reintentar»: vuelve
a listar origen y destino y sigue con lo que quede. Un archivo cuyo nombre ya está en
el destino se queda donde estaba y va a «Necesita tu atención»; nunca se sobrescribe.

- [x] `cargo test` (209, 10 en vivo ignorados): el algoritmo contra un O2 simulado que
      contesta como las salidas reales de la 2.2.0 (`ls`, `mv`, `mkdir`, `rm`,
      `trash rm`): carpeta entera, por partes con una subcarpeta también grande,
      reanudar tras cortarse (archivos ya en el destino), nombre ocupado, sesión
      caducada a mitad, una carpeta con ese nombre que no hizo el trabajo, borrar para
      siempre solo lo vaciado, reintentos (504, 408) y esperar a las subidas pendientes
      a esa carpeta. Una `queue.json` de la 0.5.6 se sigue leyendo y un trabajo de
      mover guardado vuelve igual.
- [x] Arnés: escenario `mover-por-partes` (aviso, «340 de 1.160» con su barra en «En
      curso» y el fallo en «Necesita tu atención» con «Reintentar»).

En el Mac, con la release (o `tauri dev`) y la cuenta real:

- [x] Mover a otra carpeta la carpeta de 1.160 archivos que dio FOL-1036 el 7 dic
      (8 dic, `tauri dev`, CLI 2.2.0): el primer `mv` dio FOL-1036, salió el aviso
      «Moviendo por partes…» y el trabajo en Actividad; `mkdir -p`, 1.160 `mv` sin un
      solo error en unos 11 minutos, `rm` de la carpeta vacía y `trash rm` solo de
      ella. Comprobado con la CLI: el destino tiene los 1.160 archivos con los mismos
      nombres, tamaños e IDs (movidos, no copiados) y los mismos 18,1 GB; el origen ya
      no existe ni está en la papelera (que sigue igual); `du` da el mismo total de
      archivos, carpetas y bytes que antes.
- [ ] Pausar a mitad y reanudar; cerrar la app a mitad y volver a abrirla: sigue sola
      donde estaba, sin crear otra carpeta ni duplicar archivos.
- [ ] Si estaba fijada en la barra lateral, la fijación lleva a la carpeta nueva.
- [x] Que O2 aguante dos movimientos a la vez sin 408/429: 1.160 sin un error (8 dic).
- [x] Borrar no necesita ir por partes, al menos con 1.001 archivos sueltos (8 dic):
      una carpeta de prueba con 1.001 archivos de texto, `rm <id> -r -y` (lo que hace
      «Mover a la papelera»): O2 la aceptó entera (8 peticiones, sin FOL-1036), la
      papelera la mostró como **una sola entrada** (una carpeta; los archivos sueltos de
      la papelera, igual), y `trash restore folder:<id>` la trajo de vuelta con sus
      1.001 archivos. Mover una carpeta de 1.160 archivos sí da FOL-1036: el límite de
      O2 afecta a mover, no a llevar a la papelera. Después se borró para siempre solo
      esa carpeta; la cuenta y la papelera quedaron como antes. Si alguna vez llegara
      FOL-1036 al borrar (carpetas mucho mayores), la app lo explica en castellano.

#### Rediseño, fase 4: Fotos y Biblioteca

Cámara, un momento, un lugar y una persona como cuadrícula de fotos por meses (con
Lista/Galería en la barra), Personas con caras, Música por sus etiquetas con álbumes en
portadas y el reproductor a lo ancho de la ventana, Documentos con «Ubicación»
(`design/fase4/README.md`).

- [x] `cargo test` (217, 10 en vivo ignorados): Cámara con sus fotos y sus años, las
      personas con `face` y `preview` de `labels-people.json` (solo enlaces de O2 y solo
      una cara dentro de su foto), las etiquetas y portadas en los listados de Música, la
      carpeta de cada documento de `media-documents.json` y la duración de los vídeos de
      `media videos`.
- [x] Arnés: 19 capturas nuevas y 11 rehechas (solo las vistas rediseñadas, más 5 con las
      miniaturas que ahora sí salen al volver a dibujar la lista); `camara-50000` mide la
      cuadrícula con 50.000 fotos (celdas en la página, tiempo por fotograma y miniaturas
      pedidas solo de lo que se ve) y la comprobación `cuadricula-fotos` el teclado y los
      nombres.

En el Mac, con `tauri dev` y la cuenta real (~46.800 archivos en Cámara):

- [ ] Abrir Cámara: cuánto tarda en salir la cuadrícula (el listado entero llega de una
      vez por IPC, unos 10 MB; antes «Todo» hacía lo mismo) y que la ventana no se queda
      sin responder mientras. Si WKWebView pierde la respuesta (como ya pasó con dos
      listados grandes seguidos), anotarlo.
- [ ] Desplazar de arriba abajo con el trackpad y arrastrando la barra: que vaya suave y
      que las miniaturas salgan al parar (en el registro del CLI, `thumbnails` con como
      mucho 100 ID cada vez y dos a la vez; ninguna tanda mientras se arrastra rápido).
- [ ] Dejar Cámara abierta más de una hora y volver a desplazar: las miniaturas con el
      enlace caducado se vuelven a pedir solas (si no, salen grises).
- [ ] El raíl de años y «Sin fecha»; el deslizador de tamaño (se recuerda al volver a
      abrir la app); Lista/Galería (se recuerda por Cámara, momentos, lugares y personas).
- [ ] Teclado en la cuadrícula: ← → ↑ ↓ (de un mes a otro), ⇧ para ampliar, Espacio para
      la vista previa, Intro, Mayús+F10, ⌘A, ⌘⌫; y que el foco no se pierde al desplazar.
- [ ] VoiceOver en la cuadrícula: dice el nombre de la foto, si es vídeo y su duración, y
      la fecha; «seleccionado»; y el mes (la cabecera de columna) al cambiar de mes.
- [ ] Los vídeos dicen su duración (de `media videos --json`; si esa orden no existe en
      la CLI, salen con ▶ solo y conviene pedirla).
- [ ] Subir desde Fotos con Cámara abierta: las fotos salen arriba en «Subiendo a O2
      Cloud» con su miniatura y su porcentaje, y pasan a su mes al terminar.
- [ ] Personas: las caras recortadas de la portada grande caen en la cara (no en un
      hombro); sin `face`, la portada pequeña entera.
- [ ] Música: Canciones con # · Título · Artista · Álbum · Duración y orden por artista;
      Álbumes con portada si O2 la da (anotar si alguna canción trae `thumbnail`); un
      álbum con su cabecera; el reproductor a lo ancho con su portada, y la canción que
      suena marcada en la lista.
- [ ] Documentos: «Ubicación» de cada uno (y Renombrar o Compartir un PDF en partes ya no
      dice «Ábrelo desde su carpeta»).

### 39. CLI 2.3.0, Movistar Cloud (en pruebas), reconocimiento de caras y sesiones que se renuevan solas — 1.1.0 (9 dic 2026)

Lo que trae (decidido por el dueño): el CLI 2.3.0 exigido e incluido; Movistar Cloud
como servicio experimental en el diálogo de inicio de sesión; el interruptor
«Reconocimiento de caras» en Ajustes › Personas, con aviso antes de desactivarlo; y las
sesiones del login de app del CLI, que se renuevan solas, ya no se toman por cerradas al
caducar.

El CLI 2.3.0 (`RELEASING.md`, «Changing the bundled CLI»), en un directorio temporal
nuevo:

- [x] Los cuatro archivos que usa la release (macOS arm64 y x86_64, Windows x64, Linux
      x64 gnu) coinciden con el `SHA256SUMS` de la release y con el `digest` de la API
      de GitHub, y `gh attestation verify -R danielperez9430/o2cloud-cli` dice de cada
      uno que lo hizo el flujo de release del CLI desde la etiqueta `v2.3.0` (commit
      `185e744`).
- [x] `src-tauri/bin/macos/o2cloud` rehecho con `lipo` (x86_64 y arm64), cada mitad
      idéntica al binario oficial, sin volver a firmar (en CI se firma); `--version` da
      2.3.0 y `capabilities --json` trae `faces` y la función `services`.
- [x] Linux: lo que exige de glibc sin contar las referencias débiles acaba en
      `GLIBC_2.34` (las de `GLIBC_2.39` siguen siendo débiles): vale para Ubuntu 22.04.
- [x] `release.yml` con la versión y los hashes de la 2.3.0; `MIN_VERSION = "2.3.0"`.

Comprobado sin cuenta:

- [x] Salidas reales del CLI 2.3.0 grabadas con su propio arnés (servidor simulado,
      `O2CLOUD_KEYCHAIN=0`, directorios temporales; nunca O2 ni Movistar):
      `scripts/cli2-fixtures/services.rs`, 23 nuevas en `src-tauri/tests/fixtures/cli2/`
      (`status` y `login` con `service`, `capabilities` con `services`, los estados de
      `faces`, `faces on`/`off`, y una sesión de app caducada, renovada y con la
      renovación rechazada). Dos ejecuciones dan los mismos bytes.
- [x] `cargo test` (232, 10 en vivo ignorados), sin avisos nuevos de clippy, `npm run
      build`. Pruebas nuevas: la versión mínima 2.3.0; `status`/`login` con `service`;
      las URL, la ventana y las cookies del inicio de sesión de cada servicio (las de su
      propio host, nunca las de `apiseg.telefonica.es`, `t3.movistar.es` ni las del
      otro servicio); `--service` en el login (y, tras los arreglos de abajo, en cada
      orden de un trabajo de la cola y de la biblioteca); `faces` y que `faces off` solo lleva
      `-y` si el usuario lo confirmó; la biblioteca y los trabajos de la cola de cada
      servicio; y la sesión que se renueva sola (se usa caducada; tras una renovación
      rechazada, se pide el login).
- [x] Arnés: cambian solo el diálogo de login (01, 38, 53: la elección del servicio y la
      descripción «Cliente para O2 Cloud y Movistar Cloud (experimental)») y Ajustes
      (50-2 a 50-4: la descripción, la sección «Personas» y las líneas de «Sesión»).
      Nuevas: el login con Movistar Cloud elegido (74), la ventana con sesión de
      Movistar Cloud y su búsqueda (75), Ajustes › Personas y tras desactivarlo (76),
      Personas sin reconocimiento de caras y al activarlo (77) y Ajustes con una sesión
      que se renueva sola (78). `a11y.mjs --baseline`: 0 empeoran; axe sin
      violaciones en las pantallas nuevas.

Con una cuenta **real de Movistar Cloud** (nadie la ha probado con Cúmulo; el autor del
CLI sí, con el CLI):

- [ ] Inicio de sesión: elegir «Movistar Cloud (experimental)» abre
      `micloud.movistar.es/sapi/oauth/pkce/authorize?platform=web&deviceid=web-…`, que
      lleva a la página de Telefónica para Movistar (`t3.movistar.es`); al terminar, la
      app toma `JSESSIONID` y `validationKey` de `micloud.movistar.es` y el CLI
      (`--service movistar login`) los acepta. Si la página se queda en blanco o da un
      error de CloudFront (el CLI carga antes la portada de `micloud.movistar.es` para
      tener sesión; la ventana de la app no), anotarlo. Un inicio rechazado acaba en su
      `ui/html/oauth.html` y la app dice «Movistar Cloud ha rechazado…».
- [ ] Con la sesión: la raíz, la ruta, el buscador, Ajustes y los avisos dicen Movistar
      Cloud; listar, miniaturas y vistas previas (la CSP admite `micloud.movistar.es`),
      Música (que suene), el pase de fotos, Momentos, Lugares, Personas.
- [ ] Subir y descargar un archivo pequeño y uno de más de 4 GB en partes; subir una
      carpeta; mover, copiar, compartir, la papelera. Anotar si los límites (4 GB, unas
      10.000 carpetas, días de la papelera) son los de O2, y los mensajes del CLI que aún
      digan O2 Cloud.
- [ ] La biblioteca de subidas: se crea `library-movistar.json` y su carpeta oculta en
      la cuenta de Movistar; la de O2 (`library.json`) no cambia.
- [ ] Cerrar sesión y entrar en O2 Cloud (y al revés): la ventana se recarga con la otra
      cuenta; sus carpetas fijadas; los trabajos de la cola de la otra cuenta esperan
      (ver «Arreglos tras la revisión» abajo).
- [ ] El reconocimiento de caras en Movistar Cloud (leerlo; activarlo/desactivarlo solo
      en una cuenta de prueba).

Con una cuenta **real de O2 Cloud**:

- [ ] Sin cambios para O2: el login (ahora con `--service o2`), la ventana y los textos
      como en 1.0.1.
- [ ] Ajustes › Personas lee el estado real (`faces`). **Desactivarlo borra las personas
      y sus nombres en O2 y no se puede deshacer**: probarlo solo en una cuenta de prueba
      (o no probarlo). Con una cuenta de prueba: desactivar (la confirmación nativa dice
      lo que borra; «Cancelar» no cambia nada), Personas lo dice con su botón, activar
      (sale «Activándose»; las personas aparecen al rato).
- [ ] Una sesión que se renueva sola: hecha con el login de app del CLI en una terminal
      (`o2cloud login --oauth-client-id … --oauth-client-secret …`, con un cliente que
      ponga quien prueba; la app nunca lo pide ni lo guarda). Con la sesión caducada
      (`o2cloud status` dice `expired` y que se renovará), abrir la app: no pide entrar,
      lista, la cola sigue, y Ajustes dice «Sesión caducada: se renueva sola…» y, tras
      lo primero que se haga, «Sesión activa» y «Se renueva sola…». Si la renovación
      falla (el token revocado), la app pide entrar una vez, sin bucle.

En los tres sistemas: arrancar con el CLI 2.3.0 de la release (Linux: en Ubuntu 22.04);
en macOS, si el llavero pide permiso para el CLI nuevo firmado en CI.

#### Arreglos tras la revisión independiente (9 dic 2026)

Principio: un cambio del servicio de la sesión nunca hace fallar ni olvida trabajos, ni
deja que el trabajo de una cuenta toque la otra. Cada trabajo es del servicio con el que
se añadió (sin servicio, de antes de 1.1: O2 Cloud).

Arreglado y comprobado sin cuenta:

- [x] **Cambiar de servicio ya no hace fallar la cola** (antes fallaba cada trabajo
      pendiente y `forget_old` dejaba solo 100). Con una sesión de otro servicio, un
      trabajo espera («Espera a una sesión de O2 Cloud: seguirá sola al iniciarla», en
      «Necesita tu atención», sin «Reintentar»), se guarda en `queue.json` y vuelve a su
      sitio solo en cuanto un `status` dice su servicio (`QueueView::settle`). `forget_old`
      nunca quita uno que espera a su servicio, ni uno con partes, conflictos o un
      movimiento por partes a medias. Lo que 1.1.0 hubiera dejado fallido por eso espera
      al arrancar. Prueba: 150 trabajos de 1.0.x sin servicio y más de 100 terminados con
      una sesión de Movistar Cloud: ninguno falla ni se pierde, sobreviven a guardar y
      cargar, y al volver a O2 Cloud se ejecutan todos, en su orden.
- [x] **Cambiar de servicio con un trabajo en marcha lo para y espera** (como una pausa:
      SIGTERM, sus partes guardadas) en cuanto cualquier `status` lo ve (el diálogo de la
      app o `o2cloud --service movistar login` en una terminal), y la ventana se recarga
      (evento `service-changed`; también si el primer listado aún no ha llegado).
      **Cada orden del CLI de un trabajo y de la biblioteca lleva `--service <el suyo>`**:
      el CLI 2.3.0 rechaza la sesión del otro servicio antes de enviar nada
      (`auth_failed`, código 4) y la deja como está (comprobado con su arnés:
      `ls-other-service*.json`, `status-other-service.json`); la app lo lee como «la
      sesión es de otro servicio», no como sesión caducada, y el trabajo espera. Cada
      `ensure_session` de un trabajo compara también el servicio. `status` nunca lleva
      `--service` (con el otro diría que no hay sesión).
- [x] **La biblioteca**: lo que sube un trabajo va a la biblioteca de su servicio
      aunque la sesión haya cambiado (si no es la cargada, a su archivo, con su
      instantánea pendiente para su próxima sincronización); sincronizar, conciliar,
      indexar manifiestos y comparar fotos van con el servicio de la biblioteca, bajo su
      cerrojo, y la biblioteca cambia de servicio bajo ese cerrojo. Podar la biblioteca
      solo con la lista de archivos de su propio servicio.
- [x] **Quitar un trabajo de otro servicio deja sus partes** en su cuenta (y no las
      vuelve a buscar a los 90 s): la confirmación nombra el servicio del trabajo, y el
      aviso dice que se quedan en O2 Cloud y que solo con una sesión allí se pueden
      llevar a su papelera.
- [x] **Mensajes**: los que ya nombran un servicio (Movistar Cloud, o el rechazo del CLI
      «the session is for…») no se reescriben; la espera de un trabajo nombra su
      servicio, no el de la sesión.
- [x] **Cachés**: los listados (en memoria y `listings.json`, que guarda el servicio; el
      de antes de 1.1 es de O2 Cloud), el listado de toda la cuenta y los archivos de la
      raíz llevan su servicio y no se usan con el otro; un listado empezado con la sesión
      de otro servicio no se guarda.
- [x] **Cookies del login**: solo las del host del servicio o, si el host no tiene
      ninguna con ese nombre, las de todo el dominio (`o2online.es`, `movistar.es`); nunca
      las de `t3.…` ni `apiseg.…`. Con la del host aún vacía sigue esperando, como 1.0.1.
- [x] **Un login fallido** ya no da por terminada una sesión que se renueva sola.
- [x] Textos: «N ya en O2» de «Subir desde Fotos» sigue al servicio; el servicio
      elegido se recuerda solo si el login sale bien; la cola sigue tras el login desde
      el backend (la recarga por cambio de servicio ya no la corta).
- [x] `cargo test` (245, 10 en vivo ignorados; 13 pruebas nuevas: los 150 trabajos, el
      cambio con un trabajo en marcha, lo que su ejecución descubre, lo añadido o
      reintentado para otro servicio, lo que dejó 1.1.0, el rechazo del CLI por servicio
      y un login fallido con sus salidas grabadas, la biblioteca del servicio del
      trabajo, las partes que se quedan, las cachés por servicio, `--service` en cada
      orden de un trabajo y las cookies de host, dominio, `t3` y `apiseg`), sin avisos
      nuevos de clippy, `npm run build`. Salidas nuevas del CLI 2.3.0 con su arnés
      (`a_run_for_the_other_service` en `services.rs`): 4 en `tests/fixtures/cli2/`, dos
      ejecuciones dan los mismos bytes. Arnés de capturas: 146 de 146 iguales y 2 nuevas
      (79: Actividad con trabajos de O2 Cloud esperando con sesión de Movistar Cloud, y
      tras quitar uno con partes); con la base rehecha, 148 de 148 iguales. axe sin
      violaciones en la nueva; `a11y.mjs --baseline`: 0 empeoran, 0 mejoran.

Con cuentas **reales** (O2 Cloud y Movistar Cloud):

- [ ] Con una subida de carpeta en marcha en O2 Cloud, iniciar sesión en Movistar Cloud
      (desde Ajustes › Sesión, y otra vez con `o2cloud --service movistar login` en una
      terminal): la subida se para sin error, espera («Espera a una sesión de O2 Cloud»),
      la ventana se recarga con Movistar Cloud, y en la cuenta de Movistar no aparece
      nada de esa subida (ni carpetas ni archivos ni la biblioteca).
- [ ] Con varios trabajos de O2 Cloud en la cola, entrar en Movistar Cloud: ninguno
      falla; uno nuevo de Movistar Cloud sí se ejecuta. Cerrar la app y abrirla: siguen
      esperando. Volver a O2 Cloud: siguen solos, en su orden, y la subida cortada
      continúa desde sus partes.
- [ ] Con sesión de Movistar Cloud, quitar un trabajo de O2 Cloud que dejó partes: la
      confirmación dice que es de O2 Cloud y que sus partes se quedan allí; después, en
      O2 Cloud, las partes siguen en su carpeta (no en la papelera de nadie) y se pueden
      quitar desde la web o volviendo a subir el archivo.
- [ ] Un login a Movistar Cloud que falla (cancelar la ventana, o un código erróneo) con
      una sesión de O2 Cloud que se renueva sola: la app sigue con O2 Cloud, sin pedir
      login.

### 40. Funciones de la PR #4 (danielperez9430), rehechas sobre Cúmulo — 1.2.0

Todo se ha probado con el arnés (datos inventados) y con salidas reales del CLI
2.3.0 y 2.5.0 contra su O2 de pruebas; nada con una cuenta real. Usar solo
archivos de prueba propios (`o2app-live-*`) y dejarlo todo como estaba.

**CLI 2.6.0, exigido e incluido** (`RELEASING.md`, «Changing the bundled CLI»)

- [x] Los cuatro archivos que usa la release coinciden con el `SHA256SUMS` de la 2.6.0 y
      con los resúmenes de GitHub, y `gh attestation verify` dice de cada uno que lo hizo
      su `release.yml` desde la etiqueta `v2.6.0` (commit `29241a7`). `release.yml` con
      esos hashes; `MIN_VERSION = "2.6.0"`.
- [x] `src-tauri/bin/macos/o2cloud` rehecho con `lipo`, cada mitad idéntica al binario
      oficial (la de arm64, firmada ad hoc por el enlazador); `--version` da 2.6.0. Linux:
      lo que exige de glibc sin las referencias débiles sigue acabando en `GLIBC_2.34`.
- [x] De la 2.5.0 a la 2.6.0 solo cambia el login de la app móvil (`login_native`, ahora
      también para Movistar Cloud, y comprueba el `state`) y la ventana de login del CLI
      en macOS, que ya no se cierra al perder el foco. La app entra con su propia ventana
      y las cookies (`login_manual`), y el JSON de los demás comandos no cambia: no hay
      salidas nuevas que grabar.
- [x] `cargo test --locked`, `npm run build`, `npm run test:web`; el arnés, sin cambios
      salvo la versión del CLI en Ajustes (cuatro capturas).
- [ ] Una sesión de Movistar Cloud hecha con el login de app del CLI (`--service
      movistar --oauth-client-id …`) se renueva sola en la app, como la de O2: Ajustes
      dice «Se renueva sola». Solo si alguien tiene ese cliente; la app no lo pide.

**CLI 2.5.0, exigido e incluido** (`RELEASING.md`, «Changing the bundled CLI»)

- [x] Los cuatro archivos que usa la release (macOS arm64 y x86_64, Windows x64, Linux
      x64 gnu) coinciden con el `SHA256SUMS` de la release, y `gh attestation verify -R
      danielperez9430/o2cloud-cli` dice de cada uno que lo hizo su `release.yml` desde la
      etiqueta `v2.5.0` (commit `f4960a1`). `release.yml` con esos hashes; `MIN_VERSION
      = "2.5.0"`.
- [x] `src-tauri/bin/macos/o2cloud` rehecho con `lipo`, cada mitad idéntica al binario
      oficial, sin firma propia (como el anterior; en CI se firma); `--version` da 2.5.0.
- [x] Linux: lo que exige de glibc sin las referencias débiles acaba en `GLIBC_2.34`
      (las de `GLIBC_2.39`, `pidfd_spawnp` y `pidfd_getpid`, siguen siendo débiles).
- [x] Salidas reales del CLI 2.5.0 grabadas con su arnés (servidor simulado,
      `O2CLOUD_KEYCHAIN=0`; nunca O2 ni Movistar): 30 nuevas (IDs con tipo en `rm`, `mv`,
      `rename`, `cp`, `share`, `ls`, `unshare`, `upload`, `download` y `download-dir`;
      una carpeta que va a la papelera solo en parte; un `status` con el archivo de la
      sesión dañado; los `.tmp`, un nombre con punto delante, `MED-1048` de Movistar
      Cloud; un 503 que el CLI busca antes de reintentar). Cada prueba nueva se ha visto
      fallar rompiendo una vez el código que prueba.
- [x] `cargo test --locked`, `npm run build`, `npm run test:web`; el arnés sin cambios
      salvo la versión del CLI en Ajustes, y la accesibilidad igual que la línea base.
- [x] **IDs con tipo.** Con la cuenta real, en una carpeta de prueba (10 dic, en `tauri
      dev`): mandar a la papelera, mover, renombrar, copiar, compartir y descargar un
      archivo; mover, renombrar y compartir una carpeta; dejar de compartir el enlace de
      un archivo (el de su carpeta siguió) y el de una carpeta. Todo fue a lo suyo.
- [ ] Lo mismo con un archivo en partes (más de 4 GB).
- [ ] Si se encuentra un archivo cuyo ID tenga también una carpeta (los IDs salen en
      el registro del CLI, o con `o2cloud ls --json`): borrarlo, moverlo y renombrarlo
      afectan al archivo, nunca a la carpeta.
- [ ] Dejar de compartir un enlace que ya se quitó en la web: «Ese enlace ya no
      existe.» y la lista se recarga, sin tocar ningún otro.
- [ ] Mover por partes una carpeta grande (más de 1.000 elementos) con la 2.5.0: acaba
      igual que con la 2.3.0.
- [ ] **Una sesión que no se puede leer no es un cierre de sesión.** Con la app
      cerrada y algo en la cola, bloquear el llavero (Acceso a Llaveros › Bloquear) y
      abrir la app: sale el aviso del llavero en español una sola vez (no otra por cada
      carpeta abierta), no la ventana de inicio de sesión; la cola se pausa y Actividad
      dice por qué, con «Reanudar», sin dar ninguna por fallida. Al desbloquearlo,
      «Reanudar» la sigue y «Recargar» lo demás. (No tocar `auth.json` de la cuenta
      real; el archivo dañado solo se ha probado con el arnés del CLI.)
- [ ] **`MED-1048` en Movistar Cloud** (si vuelve a pasar tras subir mucho): la fila
      dice «Movistar Cloud limita por ahora el tamaño de las subidas de esta cuenta…»,
      y una subida que se atasca lo explica igual.
- [ ] Un `.tmp` en una carpeta que se sube o se sincroniza: se deja fuera y se dice;
      con «Sincronizar y quitar lo borrado», el diálogo avisa de que no se quitará nada
      mientras quede, y al acabar lo dice.

**Personas (con el reconocimiento de caras activado)**
- [ ] Cambiar el nombre a una persona sin nombre y a otra con nombre; dejarlo
      vacío: ¿O2 la deja sin nombre?
- [ ] «Es la misma persona que…» entre una con nombre y otra sin él: queda una, con el
      nombre y las fotos de las dos. ¿Qué portada se queda?
- [ ] «Es otra persona…» con 2 fotos: salen de esta y están en la otra (recargar las
      dos). ¿Acepta O2 añadir a una persona una foto en la que no vio su cara?
- [ ] «No es esta persona» con 1 foto; «Usar como foto principal»: ¿cambia la cara
      en Personas al recargar?
- [ ] Doble clic o Intro dos veces en «Fusionar…» y en «Mover»: una sola fusión o
      movimiento (mirarlo en la web de O2).
- [ ] Con sesión de Movistar Cloud: lo mismo, o el error que dé.

**Lugares**
- [ ] Mapa: grupos y su número, una tarjeta, «Ver fotos», «Ver como pase», «Ver
      todos», Esc con el teclado; en el tema oscuro, las teselas reales; con
      cientos de lugares, ¿va fluido al hacer zoom?
- [ ] Los lugares, momentos o personas vacíos que salían antes ya no salen.

**Enlaces, vídeo y papelera**
- [ ] Enlaces compartidos: aparecen los enlaces a archivos, con su miniatura;
      «En partes» en uno de un archivo en partes; dejar de compartir uno y varios
      (siempre pregunta); uno que ya se quitó en la web: la app lo dice y no toca
      ningún otro.
- [ ] Vídeo en el visor, en O2 y en Movistar: un .mp4 y un .mov HEVC; avanzar y
      retroceder; tras un buen rato con el visor abierto (enlace caducado); la música
      se pausa y sigue al cerrar.
- [ ] Mandar a la papelera 300 archivos a la vez: lotes de 200, cuánto tarda, y qué
      pasa si uno falla. Un archivo en partes: las partes antes que el manifiesto.
- [ ] Papelera: restaurar o borrar con uno que falle; el aviso sigue tras recargar;
      «Se borra» en ámbar a 3 días o menos.

**Inicio, Recientes, Iconos y Cámara**
- [ ] Inicio: «Carpetas» coincide con las de la cuenta, las de la papelera incluidas;
      cuánto tarda `du` con la cuenta real; el tamaño de la papelera coincide con
      Papelera; cada tarjeta abre lo suyo.
- [ ] Recientes: lo subido aparece al recargar; «Mostrar en su carpeta» con un archivo
      de una carpeta y con una foto del móvil (debe abrir Cámara con ella elegida).
- [ ] Iconos: una carpeta de cientos de archivos (miniaturas al desplazarse, ⌘A, ⌘⌫,
      el menú, soltar archivos encima).
- [ ] Cámara por «Años», «Meses» y «Días» con la fototeca real; la elección sigue
      tras reiniciar.

**Ajustes, sesión y rapidez**
- [ ] Tema «Claro» con el sistema en oscuro, y «Oscuro» con el sistema en claro: nada
      parpadea al abrir; la barra de título, los menús y los diálogos nativos siguen
      el tema elegido (en Windows, la barra de título).
- [ ] «Cerrar sesión» recarga la ventana sin nada de la cuenta y pide entrar;
      Actividad y la cola siguen bien.
- [ ] Ajustes › Caché con una subida en partes en pausa: «Vaciar caché» no borra sus
      partes y la subida sigue al reanudar; tampoco las de un trabajo del otro servicio
      que espera.
- [ ] Cerrar la app a mitad de una subida en partes, quitar el trabajo y volver a
      abrirla: sus partes ya no están en la caché.
- [ ] El botón de escuchar la música en Ajustes suena en la app real y pausa la
      canción de Música.
- [ ] Varias órdenes seguidas en menos de 45 s: no hay un `status` antes de cada una;
      si la sesión caduca a mitad, la orden lo nota y se pide entrar.
- [ ] Momentos, Lugares, Personas y Documentos: volver antes de 90 s no los vuelve a
      pedir; «Recargar» sí.

**«Mostrar en su carpeta» y «Mover a…» (arreglos tras la prueba del 10 dic 2026)**
- [ ] En una carpeta de prueba hecha con «Nueva carpeta» y con una subcarpeta hecha
      igual: subir archivos, renombrar, mover, copiar y mandar a la papelera otras cosas
      de ella y de sus subcarpetas; luego Recientes › «Mostrar en su carpeta» de un
      archivo de esa carpeta: se abre con el archivo elegido y a la vista. Si lo guardado
      no lo tenía, la carpeta se lista otra vez sola, sin pulsar Recargar, y no queda el
      aviso del listado guardado.
      *11 dic, en `tauri dev` con la cuenta real:* tras subir tres archivos a una carpeta
      nueva, «Mostrar en su carpeta» desde Recientes la abre con el archivo elegido
      seleccionado. Falta con copias y papelera en las subcarpetas antes.
- [ ] Renombrar una subcarpeta y abrir «Mover a…» y «Copiar a…»: sale con el nombre
      nuevo, sin recargar nada. Mover una carpeta a otra y abrir el destino en «Mover
      a…»: ya está ahí.
      *11 dic:* «Mover a…» sí, con el nombre nuevo sin recargar; falta «Copiar a…» y
      mover una carpeta a otra.
- [x] «Mover a…» de una carpeta: no se puede elegir ni entrar en ella (tampoco recién
      renombrada); «Mover» está apagado en la carpeta donde ya está. *11 dic: sí.*
- [ ] «Mover a…» y «Copiar a…» se abren en la carpeta en la que se está, también en una
      abierta con «Mostrar en su carpeta»; mover a otra y copiar a esa misma («(copia)»)
      van a donde dicen (mirarlo en la web de O2). El diálogo no cambia de alto al ir de
      una carpeta a otra.
      *11 dic:* se abre en la carpeta en que se está; mover un archivo a una subcarpeta
      lo deja ahí (Recientes lo dice); el alto es el mismo con la subcarpeta vacía. Falta
      «Copiar a…» y abrirlo desde una carpeta abierta con «Mostrar en su carpeta».

**Arreglos de la prueba a mano del 10 dic** (arnés y `npm run test:web`; esto, en la app)

- [ ] Las confirmaciones nativas dicen en castellano lo que hacen, ninguna «OK» ni
      «Cancel»: «Mover a la papelera» / «Cancelar», «Borrar para siempre» / «Cancelar»,
      «Vaciar papelera» / «Cancelar», «Olvidar biblioteca» / «Cancelar»; y «Aceptar» en
      «Reparar» de una subida fallida sin nada que reparar. Esc y «Cancelar» no hacen
      nada; el botón de la acción, sí.
      *11 dic:* «Mover a la papelera» / «Cancelar» y «Borrar para siempre» / «Cancelar»
      sí, y su botón hace la acción; faltan las otras.
- [ ] Visor de fotos y vídeos: el nombre empieza después de los botones de la ventana,
      con aire, ni debajo ni pegado (desde macOS 26 son más anchos: acaban a 80 pt). Con
      ⌘+ hasta el cajón, la barra de herramientas también empieza después de ellos; el
      título de un pase con un nombre largo no llega a ellos.
      *11 dic:* el nombre de una foto empieza después de los botones; falta con ⌘+ y un
      pase.
- [x] Cerrar el visor con Esc y hacer un solo clic en la barra lateral («Lugares»): se
      abre (*11 dic: sí, también tras cerrar «Mover a…» con Esc*). No se ha podido reproducir el clic perdido: en Chrome y en un WKWebView de
      macOS 27 con la app compilada (clics y teclas simulados) el primer clic va siempre.
      Si vuelve a pasar, anotar qué se tocó antes de Esc (¿la fila de arriba del visor,
      que arrastra la ventana?) y si la ventana se movió con el ratón. Tras Esc, ↑ ↓
      siguen en la lista, también si la lista se volvió a dibujar con el visor abierto.
- [x] Ajustes desde la rueda y Esc sin tocar nada: se cierra; también tras un clic en un
      hueco del diálogo, en una casilla o en «Tema». Tampoco se ha podido reproducir (en
      el mismo WKWebView, Esc lo cierra en todos esos casos): si vuelve a pasar, anotar
      qué se tocó antes (¿el fondo oscuro, fuera del diálogo, que arrastra la ventana?) y
      si otras teclas (↑ ↓, ⌘F) respondían. La vez que pasó: filtro de la Papelera
      vaciado con su ⊗, rueda de Ajustes y luego rueda del ratón dentro del diálogo.
      *11 dic: se cierra, también con esa secuencia.* Lo del 10 dic venía de cómo se
      mandaban las teclas en la prueba: el script activaba la ventana (AXRaise) antes de
      cada tecla, y así ni Esc ni Intro llegan; mandadas con System Events, sí.
- [ ] Papelera: borrar para siempre un elemento dice «1 elemento borrado para siempre»;
      restaurar uno, «1 elemento restaurado». Personas con el reconocimiento de caras
      desactivado: la barra de abajo no dice «0 archivos» (no dice nada); un filtro sin
      resultados en Personas o Lugares, «0 personas · de 6». Enlaces compartidos vacío
      acaba en «› Compartir enlace…», sin punto de más. Subir una carpeta con un solo
      archivo: «0 de 1 archivo» y «Carpeta completada (1 archivo)».
      *11 dic:* «1 elemento borrado para siempre», Personas sin pie y Enlaces sin punto,
      sí; falta restaurar, los filtros y la carpeta de un archivo.

**Mantener viva la sesión web** (`cargo test` y el escenario 112 del arnés; esto, en la app)

- [x] Con una sesión web (la de la ventana de login de la app), dejar Cúmulo abierto
      sin tocarlo más de una hora, sin que el Mac se duerma: al volver, abrir una carpeta
      y «Recargar» lista sin pedir el login ni el SMS. El informe de fallo (Ajustes)
      lleva las últimas órdenes del CLI: mientras no se hizo nada, un `status` cada unos
      20 minutos; ninguno mientras iba una transferencia.
      *11 dic, en `tauri dev` con la cuenta real:* sin tocar la app desde las 22:49, un
      `status` a las 23:10, 23:31, 23:52 y 00:13 (vistos en la lista de procesos), y a
      las 00:18 O2 Cloud y «Recargar» listan sin pedir nada. El 10 dic, sin esto, una
      sesión web se cerró en menos de 50 minutos. Falta mirarlo con una transferencia.
- [ ] Con una sesión que se renueva sola (Ajustes dice «Se renueva sola»), dejar la app
      abierta sin usarla más de 20 minutos: el informe de fallo no tiene ningún `status`
      de ese rato.
- [ ] Con una sesión web, dormir el Mac unas horas, hasta que O2 la haya cerrado: al
      despertarlo, sin tocar nada, en un minuto o dos la barra lateral dice «Sin sesión»
      y Ajustes «No hay sesión iniciada», sin que se abra el diálogo de login; lo
      siguiente que se haga lo pide. Si la red tarda en volver, no sale ningún error.
- [ ] El diálogo de login ya no dice que la sesión dura 24 horas: «O2 cierra la sesión
      si pasa un rato sin usarse; mientras Cúmulo está abierto, la mantiene activa.», y
      con Movistar Cloud elegido, lo mismo con «Movistar».

**Publicación**

- [x] Publicada el 11 dic: el `latest.json` público da la 1.2.0; borrador verificado
      (13 archivos con sus sumas, CLI 2.6.0 universal firmado con el certificado de la
      app como el anterior, `.deb` `cumulo` que reemplaza a `o2-cloud`).
- [ ] Con la release: actualizar desde la app (en el Mac del dueño, desde la 1.0.1): la
      sesión sigue, y anotar si macOS pide la contraseña del llavero por el CLI nuevo.

### 41. Revisión de toda la app y CLI 2.7.0 — 1.3.0 (13 dic 2026)

Los arreglos de una revisión de toda la app, probados con `cargo test`, el arnés
(datos inventados) y, lo que se dejaba, en la app de verdad con la cuenta del
dueño, solo en carpetas de prueba que después se vaciaron.

**CLI 2.7.0, exigido e incluido** (`RELEASING.md`, «Changing the bundled CLI»)

- [x] Los cuatro archivos que usa la release coinciden con el `SHA256SUMS` de la 2.7.0 y
      con los resúmenes de GitHub, y `gh attestation verify` dice de cada uno que lo hizo
      su `release.yml` desde la etiqueta `v2.7.0` (commit `87ba05a`). `release.yml` con
      esos hashes; `MIN_VERSION = "2.7.0"`.
- [x] `src-tauri/bin/macos/o2cloud` rehecho con `lipo`, cada mitad idéntica al binario
      oficial (la de arm64, firmada ad hoc por el enlazador); `--version` da 2.7.0. Linux:
      lo que exige de glibc sin las referencias débiles sigue acabando en `GLIBC_2.34`.
- [x] De la 2.6.0 a la 2.7.0 solo cambia `cp`: con `-r` copia una carpeta entera, y sin
      él dice que se use `-r`; la app solo copia archivos. El aviso del límite de
      carpetas (`FOL-1035`) cambia una palabra («Take fewer folders»); la app no lo lee
      por su texto. El JSON de lo demás no cambia: no hay salidas nuevas que grabar.

**En la app de verdad, en el Mac** (12 dic, la app de la rama, con la cuenta del dueño)

- [x] Abrirla otra vez con una ya abierta: la segunda sale enseguida y la ventana
      abierta pasa al frente; un solo proceso.
- [x] Subir una carpeta desde la vista de una carpeta que entretanto se mandó a la
      papelera: falla con «La carpeta de destino ya no está en O2…» y no la crea de
      nuevo. `ls folder:<id>` de una carpeta en la papelera da `not_found`.
- [x] Mover una carpeta que O2 rechaza con `FOL-1010`: el aviso, en castellano, la
      nombra, y la carpeta sigue donde estaba (`docs/how-it-works.md`, «Moving big
      folders in parts»).
- [x] Sin sesión, abrir la app con `O2CLOUD_LOGIN_WINDOW=1` en el entorno: no se abre la
      ventana de login del CLI, los CLI que lanza la app no llevan la variable, y se
      entra con la ventana de la app.
- [x] Desde Fotos, dos Live Photos subieron cada una con su `.MOV` (el mismo nombre con
      fecha) y dos fotos normales solas. La fecha del nombre va en UTC, a propósito.
- [ ] Un RAW+JPEG desde Fotos sube los dos archivos (no había ninguno en la fototeca).
- [ ] La ventana de login se abre sobre la de la app, en su pantalla y al frente, también
      con la app en un segundo monitor (antes se abría donde no se veía; ahora solo
      con pruebas unitarias). Hace falta cerrar sesión y el SMS.
- [ ] «Subir» en Inicio, Recientes, Música y Documentos: subir una carpeta, una como
      `.zip` y desde Fotos; todo va a la raíz (probado en el arnés, escenario 113).

**En la app de verdad, en Windows** (12 dic, build de release en un PC del dueño)

- [x] Cancelar una subida desde Actividad: el CLI acaba `cancelled` en menos de medio
      segundo, sin procesos que se queden, y la carpeta de prueba, vacía.
- [x] Salir a mitad de una subida: la app sale en menos de un segundo y la cola sigue
      al volver a abrirla.
- [x] Matar la app (`taskkill /F`): su CLI acaba con ella al momento. El registro de esa
      ejecución del CLI queda vacío (lo escribe al final; es cosa del CLI).
- [x] Abrirla otra vez: trae al frente la ventana abierta; un solo proceso.

**Conocido, sin arreglar:** la vista de una carpeta borrada entretanto muestra en Avisos
el error del CLI en inglés («Not found: there is no folder with the ID …»).

**Publicación**

- [x] Publicada el 13 dic: el `latest.json` público da la 1.3.0; borrador verificado (13
      archivos con sus sumas, CLI 2.7.0 universal firmado con el certificado de la app y
      los mismos requisitos de firma que la 1.2.0, `.deb` `cumulo` que reemplaza a
      `o2-cloud`). El primer intento falló en Windows por un test: buscaba el `.exe` de la
      app donde lo dejaba el Cargo anterior; en el runner, el Ctrl+C sí paraba el proceso.
      Arreglado el test (`56f033c`), se borró el borrador y se volvió a etiquetar.
- [ ] Con la release: actualizar desde la app (en el Mac del dueño, desde la 1.2.0) con
      «Actualizar y reiniciar»: vuelve a abrirse una sola Cúmulo, la nueva, con la
      sesión; anotar si macOS pide la contraseña del llavero por el CLI nuevo.

### 42. Listados al día solos, PDF entero y duraciones de vídeo — rama `feat/listados-visor`

Hecho (harness, tests y un WKWebView de verdad de macOS, sin la cuenta ni la app):

- [x] Un listado guardado (más viejo que 5 min, o marcado así por una subida, un
      movimiento, una copia o un renombrado) se pide solo de nuevo a los 1,5 s de
      estar a la vista, solo el de la vista abierta, sin aviso mientras tanto; si
      falla, queda «Mostrando el último listado guardado: no se ha podido
      actualizar…» con el motivo, y no se vuelve a pedir solo hasta pasado un minuto
      (escenario `listado-guardado-se-renueva`, `tests/web/saved-listing.test.ts`).
- [x] Un PDF en un `<iframe>` con una URL `blob:` lo enseña un WKWebView de macOS
      (probado aparte, fuera de la app, con un PDF de tres páginas): vale el enfoque.

Falta, en la app de verdad:

- [x] **macOS (en `tauri dev`):** probado el 17 dic 2026 con la cuenta real y un PDF
      de 3 páginas: el visor muestra primero su primera página y luego el PDF entero con
      el lector del sistema (se pasan las 3 páginas); ← → y volver a uno ya leído
      (`segundo.pdf`) lo muestra entero al momento, sin volver a bajarlo; cerrar el
      visor no deja nada en `~/Library/Caches/es.dabi.o2cloud/o2cloud/viewer/`. Un PDF
      de 65 MB deja la primera página y avisa «Pesa 66 MB, demasiado para leerlo aquí:
      descárgalo para leerlo entero.».
- [x] **macOS, app empaquetada:** probado el 17 dic 2026 con `tauri build --debug
      --bundles app`: `Cúmulo.app` muestra el PDF entero con el lector del sistema
      (se pasa a la página 2), así que la CSP (`frame-src blob:`) deja verlo.
- [ ] **Windows:** lo mismo con el lector de WebView2 (Edge).
- [ ] **Linux:** WebKitGTK no trae lector de PDF: debe quedarse la primera página y
      decir que se descargue (`navigator.pdfViewerEnabled` false).
- [x] **Vídeo de un segundo:** en macOS (`tauri dev`), un `clip-1s.mp4` de 1,0 s se
      reproduce y la nota dice «Se reproduce desde O2, sin descargarlo (dura 0:01).
      Espacio lo pausa.»; los controles nativos marcan 00:01/00:01. Un `.MOV` real de
      iPhone de 3 s (`IMG_0647_2026-12-12_221843.MOV`) también: la nota dice
      «(dura 0:03)» desde el visor y los controles 00:02/00:03.
- [ ] **Cámara › Meses:** probado el 17 dic 2026 en macOS: la primera vez creó
      `video-durations.json` (5.424 vídeos) con `media videos`; al cerrar y abrir la
      app las duraciones salen al momento (0:03 en los vídeos) y el archivo no cambia;
      un vídeo fuera de la caché hizo una sola petición más y la reescribió; cambiar de
      vista después ya no la pidió. Queda sin probar en la app real que cerrar sesión
      borre ese archivo (cubierto por tests; no se cerró la sesión real).

### 43. Reproductor de música y accesibilidad — ramas `feat/reproductor` y `fix/accesibilidad` (17 dic 2026)

En la app real (macOS, `tauri dev`, cuenta real; archivos y cola de prueba borrados):

- [x] Reproductor con canciones reales: suena y avanza el tiempo; pausar/reanudar;
      anterior/siguiente; volumen y silenciar/activar; Aleatorio y Repetir (no → lista →
      esta canción → no) con su estado e icono; «A continuación»: añadir desde el menú
      de la canción («Reproducir a continuación», «Añadir a «A continuación»»), panel
      con subir/quitar/vaciar y contador; Siguiente saca de la cola, y al llegar al
      final (probado saltando cerca del final) pasa sola a la siguiente; recargar la
      app reabre la canción en pausa en el segundo guardado y con la cola; Espacio
      pausa/reanuda con la lista enfocada; cerrar el reproductor para y limpia la cola.
- [x] VoiceOver en macOS (con el panel de subtítulos y el árbol AX): anuncia cabecera
      (Atrás, Adelante, Ruta, Carpetas de más arriba, «ubicación actual, nivel de
      encabezamiento 1», Ver como, Lista/Galería, Subir, Recargar, Buscar), barra
      lateral, Ajustes, «Nueva carpeta» con el campo Nombre y el error «Escribe un
      nombre.», «Mover a…» con su lista (DCIM, etc.), avisos (F6 enfoca «Cerrar aviso» y
      VO+Espacio lo cierra volviendo al contenido) y controles del reproductor
      (Aleatorio, Repetir: no, Canción anterior/siguiente, Reproducir/Pausar, Posición
      en la canción, A continuación: 2 canciones, Volumen, Silenciar, Cerrar el
      reproductor). En la cuadrícula de Cámara el árbol AX ya exponía los nombres,
      pero al recorrerla con la navegación de tablas de VoiceOver (VO+flechas) las
      celdas se oían como «vacío»; corregido: el texto de la celda va ahora en un
      hijo `.sr-only` (y la cabecera visible queda aria-hidden), así que VoiceOver lee
      nombre, tipo, duración y fecha también con VO+flechas; comprobado en Cámara, en
      Iconos de O2 Cloud y en Álbumes de Música (Personas está desactivado en la cuenta).
- [ ] Windows/Linux: mismas comprobaciones de VoiceOver y reproductor.
- [x] Publicada el 17 dic: el `latest.json` público da la 1.4.0; borrador verificado
      (13 archivos con sus sumas, firmas, CLI 2.7.0 universal firmado con el
      certificado de la app y los mismos requisitos que la 1.3.0, `.deb` `cumulo` que
      reemplaza a `o2-cloud`). El primer intento falló en los tests de Windows al
      cargar el binario (`STATUS_ENTRYPOINT_NOT_FOUND`: `comctl32.dll` v5 sin
      `TaskDialogIndirect`): el manifiesto Common-Controls de `tauri-build` iba solo a
      los ejecutables. Ahora `build.rs` lo deja fuera del recurso y lo incrusta en
      todos los destinos con `/MANIFEST:EMBED` y `/MANIFESTINPUT` (`8360d35`); se
      borraron borrador y etiqueta y se volvió a etiquetar.
- [ ] Con la release: actualizar desde la app (en el Mac del dueño) con «Actualizar y
      reiniciar»: vuelve a abrirse una sola Cúmulo, la nueva, con la sesión; anotar si
      macOS pide la contraseña del llavero.

### 44. Reproductor tipo Winamp, calidad del archivo y listas propias — en `main` (17 dic 2026)

Comprobado en el worktree, sin cuenta real de O2 (arnés con IPC simulado y tests):

- [x] `npm run build` y `npm run test:web` (127 tests, incluidos `playlists.test.ts` y
      `audio-quality.test.ts`).
- [x] `cargo test --locked --manifest-path src-tauri/Cargo.toml`: 458 pasan, 10
      ignorados (incluidos los parsers de `audio_meta.rs`: MP3 con ID3v2 y Xing, FLAC,
      Ogg Vorbis/Opus, WAV, AAC ADTS, MP4/M4A AAC y ALAC; y los archivos M3U de
      `playlists.rs`).
- [x] Arnés visual y axe: escenarios nuevos `reproductor-retro`, `reproductor-calidad`
      y `listas-reproduccion` (sin violaciones ni incompletos de axe); la vista retro se
      probó a 1280, 900 y 550 px y en claro/oscuro.
- [x] `a11y.mjs --no-build --out ... --baseline design/diagnostico/a11y.json`: 0 fallos,
      0 empeoran, 0 mejoran.
- [x] En la app real (macOS 1.6.2, cuenta real de O2, 25 dic 2026): calidad de MP3
      (320 kbps, 48 kHz, MPEG-1 Layer III) y de M4A/ALAC (`Glamour Punks`, 44,1 kHz,
      16 bits, 1165 kbps; `太陽を目指してる`, 706 kbps; `noise`, 722 kbps) leída de las
      cabeceras. La carpeta «[CD FLAC]» tenía en realidad `.m4a` ALAC (comprobado con
      `file` y `ffprobe` al descargar `noise.m4a`), así que sus pistas no eran FLAC. La
      ventana de Winamp recorta a 3 cifras la tasa (1165 kbps); la línea del reproductor
      normal la muestra entera.
- [ ] FLAC, Ogg/Opus y WAV reales en reproducción: O2 no trata los `.flac` como música
      (al pulsar uno en `/musica/Fennel - Mixed up ... [WEB FLAC]`, Cúmulo avisa «O2 no
      trata estas canciones como música (por ejemplo .flac u .ogg)… Descárgalas para
      oírlas»), así que no se pueden escuchar desde Música; los parsers están cubiertos
      por tests. Tampoco se probó en vivo un enlace caducado (requiere esperar su
      caducidad) ni un formato no soportado; los tests cubren el reintento.
- [ ] VoiceOver con las listas y el selector de lista (y con Webamp, §45); y las mismas
      comprobaciones en Windows y Linux.
- [x] En la app real (macOS 1.6.2): «Exportar M3U…» con el selector nativo guarda un
      `.m3u8` con `#EXTINF`, `#CUMULO-ID` y rutas; «Importar M3U…» con un archivo que
      tenía una canción de la cuenta y una inexistente crea la lista con 1 canción y
      avisa «1 entrada omitida». Crear, añadir canciones, renombrar, reordenar,
      reproducir en el orden de la lista y borrar con confirmación, probados; las
      listas y el orden sobreviven a cerrar y abrir la app. Queda probar en real el
      borrado al cerrar sesión (habría que cerrar la sesión de O2; cubierto por tests)
      y los selectores en Windows/Linux.

### 45. Vista Winamp (Webamp) y ListenBrainz en lugar de Last.fm — en `main` (18 dic 2026)

Comprobado sin la app real (tests, arnés con IPC simulado y una app de prueba aparte):

- [x] `npm run build`; `npm run test:web` (139 tests, incluidos `winamp.test.ts` y
      `listenbrainz.test.ts`).
- [x] `cargo test --locked`: 471 pasan, 10 ignorados (incluidos `media_proxy.rs`:
      rangos, trozos de 2 MB, servidor que ignora `Range`, errores del servicio,
      CORS y solo enlaces de O2/Movistar; `winamp_skin.rs`; y los de ListenBrainz).
- [x] En macOS (WKWebView de Tauri 2.12), con una app de prueba desechable: audio por
      un protocolo propio con `Access-Control-Allow-Origin`, servido en trozos de
      256 KB con `206`, llega a un `AnalyserNode` (RMS 0,346 de un seno de 0,49) y se
      puede saltar a mitad.
- [x] Arnés: escenario `reproductor-winamp` (1280 y 900) con la CSP de la app y un
      tono: lista de Webamp = la del reproductor, calidad real (320 kbps, 44 kHz),
      espectro con sonido, Siguiente, Aleatorio y Repetir sincronizados, «A
      continuación» detrás de la canción, ecualizador guardado, expulsar abre las
      listas, cerrar vuelve al reproductor normal sin parar la música; axe sin
      violaciones en la tira.
- [x] En la app real (macOS 1.6.2, cuenta real de O2, 25 dic 2026): abrir la vista
      Winamp con una canción sonando (siguió desde donde iba, 3:34→3:38, y pasó sola a
      la siguiente), tiempo, título, lista y tasa/frecuencia en sus ventanas, y el
      espectro moviéndose entre capturas. Ecualizador (60 Hz a +12 dB) y balance (a la
      izquierda) aplicados y guardados en `o2cloud.winamp` (no se comprobó de oído el
      cambio de tono/balance; el espectro siguió moviéndose; luego se dejaron planos).
      Saltar a mitad de una canción (MP3 de 4:55 a 2:16; ALAC de 3:29 a 1:37), pasar de
      canción sola con precarga varias veces y una lista propia de 2 canciones
      reproduciéndose en el orden de la lista (la lista de Webamp la refleja). Queda
      sin probar en vivo el enlace caducado (haría falta esperar su caducidad).
- [x] Skin real `.wsz` del Winamp Skin Museum (`Winamp5_Classified_v5.5.wsz`): elegida
      con el selector nativo, aplicada, copiada a `…/es.dabi.o2cloud/winamp/skin.wsz`,
      seguía tras cerrar y abrir la app, y «Skin original de Webamp» la quita y vuelve
      la de Webamp. La vista Winamp, la canción restaurada en pausa y la lista propia
      también siguieron tras reabrir.
- [ ] Windows (WebView2, `http://cumulo-media.localhost`) y Linux (WebKitGTK): que
      suene y que el espectro se mueva en la vista Winamp.
- [ ] ListenBrainz con una cuenta real: conectar con el token, «Escuchando ahora», una
      escucha al pasar la mitad, la cola sin red y el botón que abre los ajustes de
      ListenBrainz.
- [x] Publicada el 18 dic como 1.5.0: el `latest.json` público da la 1.5.0; borrador
      verificado (13 archivos con sus sumas, `latest.json` apuntando a los de la
      1.5.0, app y CLI universales firmados con el certificado de la app y los mismos
      requisitos que la 1.4.0, CLI 2.7.0 idéntico al de la 1.4.0 sin la firma, `.deb`
      `cumulo` que reemplaza a `o2-cloud`).
- [ ] Con la release: actualizar desde la app (en el Mac del dueño) con «Actualizar y
      reiniciar» y hacer las pruebas de arriba en la app real.

Nota: la línea base de capturas de `design/diagnostico/capturas` es anterior a la
1.4.0 y a Chrome 159 (faltan login de app y Música por artistas/géneros, entre otros);
`compare.mjs` muestra esas diferencias antiguas además de las de esta rama. Dos
escenarios que no tocan el reproductor (`102-inicio` y `125-camara-video-corto`) ya
fallan en el arnés por selectores de la cuadrícula de Cámara.

### 46. Listas largas al bajar y toda la fototeca en «Subir desde Fotos» — 1.6.0 (18 dic 2026)

Hecho (arnés y pruebas):
- [x] Rust: 477 pruebas, entre ellas las de `photo_cache` (solo se leen los nuevos o
      editados, se guarda entre arranques, escribe cada 10 s o al acabar, un archivo
      dañado o de otra versión no cuenta, una lectura entera olvida lo que salió de la
      fototeca). Web: 139 pruebas. Clippy sin avisos en lo tocado.
- [x] Arnés `fotos-biblioteca-entera` (2.600 elementos, lotes de 700 ms): «Seleccionar
      pendientes» pulsado mientras lee dice «Seleccionando pendientes…» y al acabar elige
      los 1.782 pendientes de toda la fototeca; al bajar salen más filas; axe sin fallos.
- [x] Arnés `lista-larga-al-bajar` (carpeta de 1.300): 500 filas, al bajar las 1.300,
      ⌘A elige las 1.300. Los escenarios de listas, búsqueda, selección, Papelera,
      Enlaces, Música, Cámara y Fotos siguen pasando.
- [x] Medido en el arnés: con 40.000 trabajos en la cola, cada `queue-changed` costaba
      ~150 ms en la página (10.000: ~34 ms; 2.000: ~9 ms), la mayor parte del arnés al
      pasarla; el perfil da ~20-40 ms de la app. La cola guardada ocupa ~11 MB (se
      serializa en ~10 ms en release) y se escribía en cada cambio.
- [x] Colas de 1.000 trabajos o más: se escriben y se cuentan a la ventana como mucho
      una vez por segundo (pruebas `a_big_queue_is_told_at_most_every_pause_as_it_is_then`
      y `a_big_queue_is_written_at_most_every_pause_but_a_flush_writes_at_once`: la
      ventana recibe la cola de ese momento, el disco la más nueva, y cerrar la app
      escribe sin esperar). Las colas pequeñas, igual que antes.

Pendiente en la app real (macOS, fototeca de ~52.000 elementos):
- [ ] Abrir «Subir desde Fotos» con «Fotos y vídeos»: la primera página sale enseguida;
      anotar cuánto tarda en leerla entera la primera vez y la segunda (con
      `photos-details.json`); que el progreso avanza y la ventana se puede usar mientras.
- [ ] «Seleccionar pendientes» antes de acabar: selecciona al terminar, y el número
      cuadra con lo que falta por subir. Subir unos pocos y comprobar que van bien.
- [ ] Editar una foto en Fotos y volver a abrir: sale con el nombre y tamaño nuevos.
- [ ] Ajustes › Caché cuenta `photos-details.json` con los listados; «Vaciar caché» lo borra.
- [ ] Una carpeta o vista con más de 500 elementos: al bajar salen todos; Fin y ⌘A.
- [ ] Subir unos miles de elementos de Fotos de una vez: Actividad avanza y la app no
      va pesada; cerrar la app a mitad y volver a abrirla: la cola sigue donde iba.
- [x] Publicada el 18 dic como 1.6.0: el `latest.json` público da la 1.6.0; borrador
      verificado (13 archivos con sus sumas, `latest.json` apuntando a los de la 1.6.0,
      app y CLI universales firmados con el certificado de la app y los mismos requisitos
      que la 1.5.0, CLI 2.7.0 idéntico sin la firma, `.deb` `cumulo` que reemplaza a
      `o2-cloud`).
- [ ] Con la release: actualizar desde la app con «Actualizar y reiniciar» y hacer las
      pruebas de arriba en la app real.

### 47. CLI 2.7.1: archivos enteros hasta 4 GiB — 1.6.1 (22 dic 2026)

**CLI 2.7.1, exigido e incluido** (`RELEASING.md`, «Changing the bundled CLI»)
- [x] Los cuatro archivos que usa la release coinciden con el `SHA256SUMS` de la 2.7.1 y
      pasan `gh attestation verify`. `release.yml` con esos hashes; `MIN_VERSION = "2.7.1"`.
- [x] El universal de macOS del repo lleva las dos arquitecturas idénticas a las
      oficiales; `--version` da 2.7.1. Linux: pide GLIBC_2.34.
- [x] El JSON no cambia (`docs/SCHEMA.md`, igual que en la 2.7.0).

**Qué va en partes** (`transfer::goes_in_parts`)
- [x] Salidas de la 2.7.1 grabadas con su servidor simulado y los tamaños de verdad
      (`cli271_`): 4 GiB exactos ya subidos, un ID; 4000 MiB + 1000 bytes en partes de
      otra versión, los IDs de las partes; con solo la primera, sigue desde ella; entero
      junto a un `.001` ajeno, un ID. La app decide lo mismo en los cuatro casos.
- [x] Límites: 4000 MiB, 4 GiB exactos y un byte más; partes unos bytes menores (tamaño
      múltiplo exacto); manifiesto sin partes; acentos NFD/NFC.
- [x] Volúmenes de 4 GiB (`split -b 4G -d`) y de 4092 MiB (7-Zip) no se juntan; las
      partes del CLI sin manifiesto, sí.

Pendiente con una cuenta real (sube 4 GiB o más; ojo con los límites de O2 a las subidas
grandes, no hacerlo solo por probar):
- [ ] Un archivo de entre 4000 MiB y 4 GiB: sube entero, Actividad lo da por hecho y la
      biblioteca guarda su SHA-256; volver a subirlo dice que ya estaba.
- [ ] Uno de más de 4 GiB: en partes con su manifiesto, y se descarga unido.
- [x] Publicada el 22 dic como 1.6.1: el `latest.json` público da la 1.6.1; borrador
      verificado (13 archivos con sus sumas, las cinco firmas del actualizador válidas con
      la clave de la app y las mismas del `latest.json`, app y CLI universales firmados
      con los mismos requisitos que la 1.6.0, CLI 2.7.1 con el código del oficial, `.deb`
      `cumulo` que reemplaza a `o2-cloud`, con el CLI de Linux idéntico al oficial).
      macOS se compiló al tercer intento: GitHub no asignaba máquina.
- [ ] `live_cli` con el CLI firmado de la release (archivos pequeños): no se pudo, la
      sesión web de la cuenta estaba caducada (`session_expired` en el primer paso).
- [ ] Con la release: actualizar desde la app con «Actualizar y reiniciar»; Ajustes dice
      CLI 2.7.1 y la sesión sigue sin que macOS pida la contraseña del llavero.

### 48. CLI 2.8.0: descargas de Linux renombradas — 1.6.2 (23 dic 2026)

- [x] De la 2.7.1 a la 2.8.0 no cambia nada en `src/`, `docs/` ni `tests/` del CLI: solo
      los nombres de los archivos de Linux (`linux-desktop`, `linux-headless`).
- [x] Los cuatro archivos que usa la release coinciden con el `SHA256SUMS` de la 2.8.0 y
      pasan `gh attestation verify` para la etiqueta `v2.8.0`. El universal del repo, con
      las dos arquitecturas idénticas a las oficiales. Linux: pide GLIBC_2.34.
- [x] La app y `release.yml` usan los mismos nombres y la misma versión (prueba
      `settings_installs_the_same_files_the_releases_bundle`).
- [x] Ajustes con un CLI más nuevo sin archivo para el sistema: lo dice en vez de «Estás
      al día» (`tests/web/cli-release.test.ts`).
- [x] Publicada el 23 dic como 1.6.2: el `latest.json` público da la 1.6.2; borrador
      verificado (13 archivos con sus sumas, las cinco firmas del actualizador válidas y
      las mismas del `latest.json`, app y CLI universales firmados con los mismos
      requisitos que la 1.6.1, CLI 2.8.0 con el código del oficial, `.deb` `cumulo` que
      reemplaza a `o2-cloud`, con el CLI de Linux idéntico al oficial).
- [ ] `live_cli` con el CLI firmado de la release: pendiente desde la 1.6.1, la sesión web
      de la cuenta sigue caducada.
- [ ] En Linux, con un CLI posterior a la 2.8.0 publicado: Ajustes lo ofrece y lo instala.

### 49. Cúmulo en el iPhone — rama `ios` (28 dic 2026)

Lo que solo puede probar una persona, con un iPhone (iOS 17 o posterior) y su cuenta de
O2. Lo demás se mira en el arnés y en el simulador (`IOS.md`). Nada de esto se ha hecho
aún. Para mover, renombrar y borrar, usar una carpeta de prueba. Si algo falla: Ajustes ›
«Copiar diagnóstico» justo después, y apuntar la hora y qué se hacía.

**Login por SMS**

- [ ] Instalar la app y abrirla: sale la bienvenida, con «Entrar en O2 Cloud». Tocarlo:
      en unos segundos aparece la página de Telefónica dentro de la app, con «O2 Cloud»
      arriba. Escribir el número y el código del SMS: la página se cierra sola y se ve
      Inicio con el espacio, lo último y las carpetas de la cuenta.
- [ ] Mientras se escribe: el teclado no tapa el campo, y se puede ir a Mensajes a por el
      código y volver sin perder la página. Anotar si iOS ofrece el código solo.
- [ ] Cerrar esa página con «Cancelar» y, otra vez, arrastrándola hacia abajo: vuelve la
      bienvenida, sin error, y se puede entrar de nuevo.
- [ ] Ajustes › Cerrar sesión: pide confirmación y vuelve la bienvenida. Al entrar otra
      vez, pide el número y el SMS (no entra solo).

**Una semana de sesión**

- [ ] Durante siete días, abrir la app varias veces al día y usarla un minuto. Cada noche,
      apuntar lo que dice Ajustes › Sesión: «Última sesión», «Renovada sin SMS», «Ha
      llegado a durar» y, si sale, «Volvió a pedir el SMS a».
- [ ] Apuntar cada vez que salga la página de Telefónica: cuándo, qué se estaba haciendo y
      si pedía el número y el SMS o se cerró sola.
- [ ] Con una cuenta gratuita de Apple, renovar el permiso antes del séptimo día. Después
      de renovarlo, la sesión y lo que dice Ajustes siguen ahí.

**Música con el teléfono bloqueado**

- [ ] Poner un álbum y bloquear: sigue sonando, también con el interruptor de silencio. La
      pantalla de bloqueo enseña título, artista y portada; van pausa, anterior, siguiente
      y mover la barra. Lo mismo en el Centro de control.
- [ ] Sin desbloquear, dejar que acabe la canción: empieza la siguiente. Dejarlo sonar más
      de una hora bloqueado y anotar si se para y en qué momento: los enlaces de las
      canciones caducan, y es cuando la app tiene que leer la sesión, y quizá
      renovarla, con el teléfono bloqueado.
- [ ] Con auriculares: pausa, seguir y siguiente desde ellos. Al quitárselos o
      desconectarlos, se para y no sale por el altavoz.
- [ ] Recibir una llamada con música: se para. Al colgar, anotar si sigue sola o hay que
      darle, y que el botón de la app diga la verdad.
- [ ] Con música de otra app sonando, abrir Cúmulo: la otra no se corta hasta que se pone
      aquí una canción.

**VoiceOver** (Ajustes de iOS › Accesibilidad)

- [ ] Recorrer las cuatro pestañas deslizando: cada botón, fila y foto dice qué es, en
      orden, y nada se queda sin nombre. Al entrar en una carpeta dice cuántas cosas hay.
- [ ] Abrir una foto y pasar a otra con «Siguiente» y «Anterior», que solo encuentra
      VoiceOver; cerrarla devuelve a la misma foto.
- [ ] En una lista larga, llegar al final: «Ver más» trae el resto.
- [ ] Abrir las «Acciones de…» de un archivo, moverlo a la carpeta de prueba y borrarlo: se
      oyen las hojas, los avisos y los errores, y no se puede tocar lo que queda detrás.
- [ ] Manejar el reproductor grande, también la barra de la canción.
- [ ] Con «Reducir movimiento», las pantallas cambian sin deslizarse.

**Abrir, guardar y compartir**

- [ ] Un PDF de varias páginas: el visor enseña la primera y «Ver el PDF entero» lo abre
      completo. Un Word y un Excel se abren al tocarlos. Al cerrar, se vuelve a donde se
      estaba.
- [ ] «Guardar o compartir…» en un documento › Guardar en Archivos: está en Archivos, con
      su nombre, y se abre.
- [ ] Con una foto › «Guardar imagen», y con un vídeo › «Guardar vídeo»: la primera vez
      iOS pide permiso para añadir a Fotos, la app no se cierra, y el original está en
      Fotos con su fecha. Repetirlo tras decir que no: tampoco se cierra.
- [ ] Mandar un archivo por AirDrop o a otra app: llega entero.
- [ ] Un vídeo de más de 300 MB: pregunta antes de descargar. «Cancelar» a mitad la corta,
      sin error. Otra vez, salir de la app a mitad y volver: anotar si termina.
- [ ] «Compartir enlace…» › Compartir…: el enlace se abre en otro dispositivo sin sesión.
      Quitarlo luego en Enlaces compartidos: deja de abrirse.

**Buscar con Filtros y Personas** (juntar dos personas no se puede deshacer)

- [x] Buscar con Filtros: el calendario de iOS en «Entre dos fechas». *En el simulador, con datos inventados.*
- [x] Fusionar dos personas. *En el simulador, con datos inventados.*
- [ ] Buscar con Filtros en el iPhone y con la cuenta de verdad: tamaño, fecha, nombre y orden; tocar
      una etiqueta la quita y «Quitar filtros» las quita todas.
- [ ] Poner un nombre a una persona sin nombre, y cambiarlo después.
- [ ] Juntar dos personas que de verdad son la misma: «Desaparece» y «Se queda» dicen lo que
      pasa, y después de «Fusionar» no hay vuelta atrás. Anotar qué nombre queda.
- [ ] La hoja de Filtros con VoiceOver y con la letra más grande de iOS.

**Subir** (pocas cosas, y a una carpeta de prueba los archivos)

- [ ] Fotos › «+»: iOS pide permiso para leer Fotos. Elegir tres fotos y un vídeo corto:
      sale el indicador, un aviso al acabar, y están en Cámara, aquí y en la web de O2, con
      la fecha en que se hicieron. Elegir las mismas otra vez: no se repiten.
- [ ] Una Live Photo: en O2 están la foto y su vídeo.
- [ ] Una foto o un vídeo que solo esté en iCloud (con «Optimizar espacio»): dice que lo
      trae de Fotos y lo sube.
- [ ] Una carpeta de prueba › «+» › Subir archivos: uno del iPhone y otro de iCloud Drive.
      Están en la carpeta y se abren. Subir uno con el mismo nombre y otro contenido: se
      puede sobrescribir u omitir.
- [ ] **Con la app fuera** (iOS 26 o posterior): subir un vídeo de varios cientos de MB,
      salir de la app y bloquear. En la pantalla de bloqueo sale el progreso, avanza y
      acaba. Anotar si no sale, y cuánto sube. Repetirlo parándolo desde ahí: al abrir la
      app, continúa.
- [ ] Con Wi‑Fi, dejar el teléfono bloqueado media hora con varias subiendo: anotar por
      cuál va al volver, y que ninguna haya fallado.
- [ ] **Con datos móviles** (Wi‑Fi apagada): al elegir, pregunta. «Esperar a la Wi‑Fi»: no
      sube nada hasta encenderla, y entonces empieza sola. «Subir ahora»: sube, y la vez
      siguiente vuelve a preguntar.
- [ ] Apagar la Wi‑Fi a mitad de un vídeo: se para, y no sigue con datos móviles.
- [ ] Permiso solo para algunas fotos: elegir una permitida y otra que no. Sube la primera
      y dice cuántas no ha podido leer; «Ajustes» lleva a cambiarlo.
- [ ] Pausar, cerrar la app del todo, abrirla y seguir. Quitar una a medias.
- [ ] Un vídeo de más de 4 GB (con sitio de sobra): sube en partes. Cerrar la app a la
      mitad y abrirla: no vuelve a mandar las partes que ya estaban, aunque la barra
      empiece de cero.
- [ ] Con poco sitio libre, elegir un archivo que no quepa: lo dice y no deja nada.

**Modo avión y mala red**

- [ ] Con la app abierta, activar el modo avión: sale «Sin conexión: ves lo último
      guardado». Las carpetas ya vistas se abren, las otras ofrecen «Reintentar», y nada
      se queda cargando para siempre.
- [ ] Cerrar la app del todo y abrirla en modo avión: se ve Inicio con lo último, no
      «Abriendo tu sesión…» ni la bienvenida.
- [ ] Quitar el modo avión: el aviso se va solo en menos de medio minuto y lo que se ve se
      pone al día. Con música: se para cuando se acaba lo que ya había llegado, y sigue
      sola al volver la red.
- [ ] Usarla un rato con mala cobertura: anotar qué tarda y qué error sale.

**Volver al día siguiente**

- [ ] Dejar abierta una carpeta a media lista, usar otras apps y volver antes de 24 horas:
      está en la misma carpeta y a la misma altura, aunque iOS haya cerrado la app.
- [ ] Volver pasadas más de 24 horas, con la app cerrada por iOS: empieza en Inicio.
- [ ] En los dos casos, anotar si la sesión se renueva sola o sale la página de Telefónica.
      Si sale, cancelarla: se sigue viendo lo guardado, con «Tu sesión de O2 ha caducado» y
      «Entrar», y no vuelve a salir sola.

**Cuenta grande** (miles de fotos, una carpeta de miles de archivos, mucha música)

- [ ] Cámara: anotar cuánto tarda la primera vez y la segunda. Bajar deprisa hasta el
      final, cambiar entre años, meses y días y pellizcar: va fluido y las miniaturas
      llegan.
- [ ] Abrir la carpeta de miles de archivos y Música, y llegar al final de las listas.
- [ ] Pasar quince minutos entre fotos y vídeos: la app no se cierra ni se queda en
      blanco. Anotar si el teléfono se calienta.
- [ ] Ajustes › Espacio en el iPhone: anotar lo que ocupa y compararlo con lo que dice iOS
      (General › Almacenamiento). «Vaciar la caché» lo baja, y todo se vuelve a cargar.
- [ ] Mover una carpeta de prueba de más de 1.000 elementos con la app abierta: dice que va
      por partes y avisa al acabar. Está entera en su sitio nuevo.

**El IPA con Feather** (cuando haya una release `ios-v…`)

- [ ] Añadir la fuente `https://dcarnicer.github.io/o2cloud-app/altstore.json`: sale
      Cúmulo, con su icono y la versión de la release.
- [ ] Descargarla, firmarla con el certificado propio sin cambiar el identificador e
      instalarla. Si iOS no deja instalarla encima de la que puso Xcode, borrar antes esa.
- [ ] Entrar con el SMS, cerrar la app del todo y abrirla: sigue dentro.
- [ ] Subir varias fotos y salir de la app: siguen, con el aviso de iOS 26. Si no, mirar
      si Feather ha cambiado el identificador.
- [ ] Con la versión siguiente: Feather la ofrece, se instala encima y la sesión sigue.
- [ ] En «Version History» de Feather está también la anterior, y se descarga.

**El IPA con AltStore Classic o SideStore** (cuando haya una release `ios-v…`)

- [ ] Instalar el IPA de la release, sin pasar por Xcode: se abre, con su icono y su
      nombre, y Ajustes dice la versión de la release.
- [ ] Entrar con el SMS, cerrar la app del todo y abrirla: sigue dentro. La firma otra
      cuenta, y de eso dependen el llavero y la sesión guardada.
- [ ] Renovarla desde AltStore o SideStore: la sesión, lo que dice Ajustes › Sesión y las
      preferencias siguen. Lo mismo al instalar encima una versión más nueva.
- [ ] Dejar pasar los 7 días sin renovar: no se abre. Renovarla: se abre y sigue dentro.
- [ ] Borrar la app e instalarla de nuevo: anotar si empieza en la bienvenida o encuentra
      algo de la sesión anterior.
- [ ] Con una versión más nueva publicada: en el engranaje de Inicio sale un punto y
      Ajustes dice «Hay una versión nueva». Al tocarlo se abre su página en el navegador.

### 50. CLI 2.9.1 y carpetas grandes en varios `.zip` — 1.7.0 (28 dic 2026)

**CLI 2.9.1, exigido e incluido** (`RELEASING.md`, «Changing the bundled CLI»)
- [x] Los archivos de la release coinciden con el `SHA256SUMS` de la 2.9.1 y pasan
      `gh attestation verify` para la etiqueta `v2.9.1`. El universal del repo, con las
      dos arquitecturas idénticas a las oficiales; `--version` da 2.9.1. Linux: pide
      GLIBC_2.34 (los símbolos de la 2.39 son opcionales).
- [x] `capabilities --json` da los mismos comandos y funciones que la 2.8.0. El JSON de
      `upload` no cambia; el mensaje del límite de carpetas de `upload-dir`, sí, y la app
      lo reconoce (`explains_the_folder_limit_in_spanish`). Visto en el código del CLI: el
      binario publicado no se puede dirigir a un servidor simulado.
- [x] `zbus` 5.19.1 en el `Cargo.lock` de la app (RUSTSEC-2026-0724, solo Linux).

**Carpetas grandes en varios `.zip`** (`zipper::volumes`, `commands::send_zips`)
- [x] Con los tamaños de O2 (11,5 GiB, prueba `a_folder_over_4_gib_goes_up_in_zips_under_it`,
      que se lanza aparte): cuatro `.zip`, tres por debajo de 4 GiB y el de un archivo de
      5 GiB, que va en partes; solo uno en el disco cada vez.
- [x] Si uno falla, «Reintentar» sigue por él sin rehacer los anteriores; también tras
      quedarse sin sesión o sin sitio. Los que O2 tiene en otra versión no paran al resto y
      se preguntan al final, con una sola casilla por carpeta.
- [x] Un `.zip` nunca ocupa más de lo calculado (con datos que no se comprimen); un archivo
      de más de 4 GiB sin ZIP64 da error, y con él no.
- [x] Arnés `transferencias-zip`: «Comprimiendo · x de y» en un `.zip` solo y en el segundo
      de varios, el fallo a medias y la pregunta de conflictos.

**Sobrescribir un archivo de una subcarpeta** (`UploadConflict::folder_id`,
`conflictFolder`)
- [x] Cada pregunta guarda la carpeta de su archivo, y sobrescribir va a ella
      (`a_conflict_inside_an_uploaded_folder_keeps_the_folder_it_was_going_to`, y la prueba
      web «a file inside an uploaded folder goes back to its own subfolder»). Una guardada
      por la 1.6.2, sin su subcarpeta, no se sube, y se dice.
- [ ] Con una cuenta real: subir otra vez una carpeta con un archivo cambiado en una
      subcarpeta, y otro del mismo nombre en la de arriba. «Sobrescribir» cambia el de la
      subcarpeta y deja el otro como estaba.

Pendiente con una cuenta real (sube más de 4 GB; ojo con los límites de O2 a las subidas
grandes, no hacerlo solo por probar):
- [ ] Una carpeta de más de 4 GiB como `.zip`: suben `Nombre.001.zip`, `Nombre.002.zip`…,
      Actividad acaba en «Subido en N .zip» y en el disco no se acumulan. Descargar uno
      desde la web de O2 y abrirlo.
- [ ] Pausar o cerrar la app a mitad del segundo: al seguir, no vuelve a hacer el primero.
- [ ] Una pequeña: sigue siendo un solo `Nombre.zip`.
- [ ] Una subida de un `.zip` de más de 4 GiB empezada con la 1.6.2: con la 1.7.0 sigue
      desde sus partes.

- [x] Publicada el 29 dic como 1.7.0: el `latest.json` público da la 1.7.0; borrador
      verificado (13 archivos con sus sumas, las firmas del `latest.json` son las de cada
      archivo, app y CLI universales firmados con los mismos requisitos que la 1.6.2, CLI
      2.9.1, `.deb` `cumulo` que reemplaza a `o2-cloud`).

Pendiente con la release:
- [ ] `live_cli` con el CLI firmado (pendiente desde la 1.6.1: la sesión web de la cuenta
      estaba caducada).
- [ ] Actualizar desde la app con «Actualizar y reiniciar»; Ajustes dice CLI 2.9.1 y la
      sesión sigue sin que macOS pida la contraseña del llavero.
- [ ] En Linux: la app arranca, abrirla otra vez trae la ventana que ya estaba (D-Bus,
      `zbus` 5.19.1) y el CLI lee la sesión del llavero. En Windows: subir una carpeta
      grande como `.zip`.

### 51. Conservar las dos, dos subidas a la vez y tipos de archivo — rama cumulo-1.8 (28 dic 2026)

**Sin cuenta: pruebas y arnés** (no es una prueba con O2 de verdad)
- [x] Rust: 530 pruebas (`cargo test --lib`) y web: 164 (`test:web`); `npm run build`.
- [x] Arnés completo, 139 escenarios, con axe sin problemas. Nuevos:
      `transferencias-dos-a-la-vez`, `sincronizar-tipos`, `descargar-tipos`; ampliado
      `modal-conflicto`.
- [x] Dos escenarios (`inicio`, `camara-video-corto`) buscaban el nombre de una foto
      que ya no está donde esperaban: se corrigieron ellos, no la app.
- [x] El arnés admite `config.syncPlan` (`scripts/ui-harness/mock-tauri.js`), para el
      ensayo de «Sincronizar carpeta…».

Pendiente con una cuenta real, o en Windows y Linux:
- [ ] «Conservar las dos» con un archivo suelto y con uno de una subcarpeta: en O2
      quedan los dos; pausar y seguir a mitad.
- [ ] Veinte fotos seguidas: van de dos en dos, ninguna se repite, Actividad y el pie
      dicen lo mismo. Con un límite de velocidad, de una en una. Cerrar la app con dos a
      medias y abrirla.
- [ ] Sincronizar con «Fotos y vídeos» una carpeta mezclada; una sin ninguna foto (lo
      dice, no falla); descargar con tipos un archivo de más de 4 GB (se une, se
      comprueba y no deja el `.o2split.json`).
- [ ] Buscar «más de 4 GB» y «Vídeos»: sale un vídeo que esté en partes.
- [ ] El selector de carpetas del sistema después de la ventana nueva, en macOS,
      Windows y Linux.

### 52. La copia automática de las fotos en el iPhone — 0.2.0 (29 dic 2026)

**Sin iPhone ni cuenta de verdad: pruebas, arnés y simulador**
- [x] Rust (587), web (239), arnés del iPhone y el de escritorio, con axe sin problemas.
      Escenarios nuevos: `copia-activar`, `copia-sin-permiso`, `copia-sesion`,
      `copia-subidas`.
- [x] En el simulador, con el O2 de mentira (`sim there` pone lo que dejaría la app de
      O2): de seis elementos nuevos suben solo los dos que faltaban. Se reconocen la que
      tiene la hora corrida, la que lleva ` (1)`, la renombrada y la editada, y sube la que
      pesa lo mismo que otra sin serlo.
- [x] Desinstalar e instalar otra vez: no repite nada. Con dos subidas cortadas y tres
      cuya respuesta se pierde, cada foto queda una vez. La misma foto dos veces en el
      iPhone sube una vez.
- [x] Cerrar la app a mitad de una subida, quitar una de la cola, quedarse sin red y la
      sesión caducada: sigue donde iba, y lo quitado no vuelve.
- [x] iOS abre la app por detrás, sin pantalla (un aviso silencioso, con una copia de la
      app que los admite): encuentra la foto nueva y la sube, también renovando la sesión.
      Las tareas de iOS que la despiertan de verdad no existen en el simulador.
- [x] De paso, un fallo de la lista rápida de Fotos: `truncated` llegaba como un número y
      Rust la rechazaba. En el escritorio, desde la 1.6.0, «Desde Fotos» usaba siempre la
      lista lenta, sin decirlo.

Pendiente en un iPhone, con la cuenta de verdad (antes, desactivar la copia automática
de la app de O2):
- [ ] Instalar la 0.2.0 con Feather encima de la 0.1.0: sigue la sesión, y Ajustes trae
      «Copia automática», apagada.
- [ ] Activarla: explica qué hace, iOS pide el permiso de Fotos y, con «Acceso total», se
      queda activada. Con «Seleccionar fotos…» o «No permitir» lo dice y sigue apagada.
- [ ] Hacer una foto y volver a Cúmulo: sube sola, y sale en Cámara con su hora buena.
- [ ] «Subir también las anteriores» con el carrete entero, sin confirmar: anotar cuánto
      tarda en mirarlas, cuántas faltan y si el número es creíble. Lo que ya subió la app
      de O2 no puede estar entre ellas. Después, subirlas y buscar repetidas en Cámara.
- [ ] Editar una foto que ya está en O2: no vuelve a subir. Una captura, una foto
      guardada de una conversación y una ráfaga: suben una vez cada una.
- [ ] Con la app cerrada (sin deslizarla en el selector) y el iPhone cargando por la
      noche: por la mañana, sin abrirla, anotar si lo del día anterior está en O2 y a qué
      hora subió. «Copiar diagnóstico» dice cuántas veces la ha despertado iOS y cuándo
      fue la última. Igual sin cargar.
- [ ] Deslizar la app en el selector, hacer una foto y esperar unas horas: anotar si sube
      antes de abrirla.
- [ ] Sin Wi‑Fi: no sube nada solo. Elegir una foto a mano y «Subir ahora»: sube esa, y lo
      automático espera.
- [ ] Una foto que solo está en iCloud: baja, sube y no deja ocupado su sitio.
- [ ] Borrar de O2 una foto ya copiada, y quitar otra de «Subidas»: ninguna vuelve.
- [ ] Cerrar sesión y entrar otra vez: sigue activada y no repite nada.
- [ ] Una semana: anotar la batería que dice iOS para Cúmulo, y si alguna vez ha pedido el
      SMS y ha dejado de copiar.

### 53. La música del iPhone: portadas, calidad y carpetas — 1.0.0 (30 dic 2026)

**Sin iPhone ni cuenta de verdad: pruebas, arnés y simulador**
- [x] Rust (601), web (247), el arnés del iPhone y el de escritorio (139), con axe sin
      problemas. Escenarios nuevos: `musica-carpetas`, `musica-calidad`.
- [x] En el simulador, con el O2 de mentira: la portada de dentro de un M4A y el
      `cover.jpg` de la carpeta de un MP3; las calidades de un ALAC, un MP3 y un AAC, con
      uno o dos trozos de 32 a 64 KB de cada archivo; las carpetas, la que es un álbum y
      las etiquetas del reproductor. La portada le llega a iOS para la pantalla de bloqueo.
- [x] La calidad la lee el mismo código que la del reproductor del escritorio, que ahora
      pide menos de cada archivo: sus pruebas pasan igual.
- [x] Publicada el 30 dic: el IPA que compiló GitHub, con sus sumas, sin firma ni rutas;
      `releases/latest` sigue siendo la 1.7.0 del escritorio, y su `latest.json` responde.

Pendiente en un iPhone, con la cuenta de verdad:
- [ ] Instalar la 1.0.0 con Feather encima de la 0.2.0: sigue la sesión, y Ajustes dice
      1.0.0. En una 0.2.0 sin actualizar, Ajustes avisa de la nueva.
- [ ] Música › Canciones y Álbumes: salen las portadas. Anotar un álbum que la lleve en
      los archivos y no salga, y con qué programa se hizo.
- [ ] Bajar deprisa por una lista larga: no se atasca, y lo que queda a la vista se rellena
      antes que lo de arriba. Al volver a abrir la app, ya están.
- [ ] La etiqueta de una canción de cada tipo (MP3, AAC, ALAC) coincide con lo que dice el
      reproductor del escritorio.
- [ ] Carpetas: están todas las que tienen música, con sus canciones en orden, y
      Reproducir sigue ese orden.
- [ ] La pantalla de bloqueo y el Centro de control enseñan la portada.
- [ ] Con datos móviles, recorrer la biblioteca entera y anotar lo que gasta, en Ajustes de
      iOS › Datos móviles, y lo que ocupa la caché en Ajustes de Cúmulo.
- [ ] La bienvenida (tras cerrar sesión), en el iPhone más pequeño que haya y con la letra
      grande: se lee entera y «Entrar en O2 Cloud» no se tapa.

En el escritorio, en la próxima versión:
- [ ] Reproducir un MP3 y un M4A con portada: la calidad del reproductor es la de antes.

## Cómo limpiar después de una prueba

- Borrar el archivo o la carpeta de prueba de O2.
- Borrar los snapshots de prueba de `.o2cloud-gui/library`.
- Si se quiere dejar la biblioteca vacía, borrar:
  - `~/Library/Application Support/es.dabi.o2cloud/library.json` (y `library-movistar.json`, la de Movistar Cloud)
  - `~/Library/Caches/es.dabi.o2cloud/o2cloud/library/`
- Las carpetas de prueba en la papelera cuentan para el límite de 10.000: borrarlas
  para siempre (Papelera de la app, o `o2cloud trash rm folder:<id>`).

Segunda revisión independiente (9 dic) de `d384abb`: para quien solo usa O2, la cola se
comporta igual que en la 1.0.1 (400 secuencias aleatorias comparadas con la cola de la
1.0.1: mismos estados, mensajes y resultados); `--service o2` no rompe sesiones de la
1.0.x ni las que se renuevan solas. Arreglado después de ella:

- [x] El inicio de sesión de O2 toma las cookies exactamente como en la 1.0.1 (si el
      host no las ha puesto, la primera de `o2online.es`); el criterio estricto (host o
      todo el dominio, nunca las páginas de inicio de sesión) solo para Movistar.
- [x] Una subida terminada se apunta en la biblioteca al momento, como en la 1.0.1, no
      después de esperar a otra tarea larga de la biblioteca; si el servicio cambió
      mientras esperaba, su instantánea queda pendiente en la biblioteca de su servicio.
- [x] Un trabajo apartado al cambiar de servicio que termina con la sesión caducada ya
      no pausa la cola del otro servicio, y uno que terminó justo al cambiar cuenta como
      hecho (test `an_end_after_the_switch_doesnt_pause_the_new_service_and_counts`).
- [x] `note_service` actualiza el servicio de la app antes que el de la cola.
- [x] Publicada el 9 dic: el `latest.json` público da la 1.1.0; borrador verificado
      (13 archivos con sus sumas, firmas, CLI 2.3.0 firmado como la 2.2.1, `.deb`
      «Cliente para O2 Cloud y Movistar Cloud»). Comentado en o2cloud-cli#99 pidiendo
      a quien tenga cuenta de Movistar Cloud que lo pruebe.
- [ ] Con la release: iniciar sesión en O2 (la de cada día) sigue igual, y la
      actualización desde la app no pide la contraseña del llavero.
