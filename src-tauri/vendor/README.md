# El CLI como biblioteca (iOS y Android)

iOS no deja que una app lance otro programa, y Android casi tampoco, así que en los
teléfonos el CLI va dentro de la app. `./fetch-cli.sh` baja la versión fijada de
[o2cloud-cli](https://github.com/danielperez9430/o2cloud-cli) (MIT, de Daniel
Pérez Fernández), comprueba su commit y le aplica `o2cloud-cli-embed.patch`.
Lo deja en `o2cloud-cli/`, que no se guarda en git.

Cargo pide la carpeta en **todas** las plataformas, aunque solo los teléfonos la usen: sin
ella no compila nada. Por eso lo ejecutan solos `app.sh`, `app.ps1`,
`release.yml` e `ios.yml`; a mano solo hace falta antes de usar Cargo o
`npx tauri` directamente. Necesita Git y, si hay algo que bajar, red. En Windows
va con el `sh` de Git.

La carpeta lleva dentro una marca, `.fetch-cli`, con la etiqueta, el commit y el
hash del parche con los que se hizo. Si coinciden con los del script, no hace
nada; si cambia algo, la rehace. Lo que no hace es borrar una carpeta editada a
mano con cambios que no están en el parche: avisa y para.

Qué cambia el parche:

- Lo que era global al proceso (salida, servicio, perfil, ajustes, límite de
  velocidad, cachés) pasa a ser de cada ejecución: `src/run.rs`. El programa
  `o2cloud` es una ejecución, como siempre. También es de la suya lo que se
  sube, aunque lo lea el cliente HTTP en una tarea aparte (`carried_stream`):
  sin eso, una subida ni diría cuánto lleva ni respetaría el límite.
- `Embedded::start(args, salida)` lanza una dentro de otro programa, en un hilo
  propio; soltarla la para. Puede haber varias a la vez (`tests/embedded*.rs`).
- En iOS la sesión se guarda en el llavero del sistema, y se puede leer con el
  iPhone bloqueado (una vez desbloqueado desde que se encendió): la música sigue
  entonces, y el enlace de la siguiente canción puede pedir que se renueve. No
  pasa a otro dispositivo con una copia de seguridad. En Android va en un archivo
  de la carpeta de la app.

Para cambiarlo: editar `o2cloud-cli/`, pasar sus pruebas, rehacer el parche con
un `git diff` contra la etiqueta (sin `.fetch-cli`) y volver a ejecutar el
script, que comprueba que el parche da justo esa carpeta.

Para pasar a otra versión del CLI: cambiar `TAG` y `COMMIT` en `fetch-cli.sh`
(el commit, con `git ls-remote`) y, si el parche ya no aplica, rehacerlo.
