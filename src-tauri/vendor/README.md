# El CLI como biblioteca (solo iOS)

iOS no deja que una app lance otro programa, así que en el iPhone el CLI va
dentro de la app. `./fetch-cli.sh` baja la versión fijada de
[o2cloud-cli](https://github.com/danielperez9430/o2cloud-cli) (MIT, de Daniel
Pérez Fernández), comprueba su commit y le aplica `o2cloud-cli-embed.patch`.
Lo deja en `o2cloud-cli/`, que no se guarda en git.

Hay que ejecutarlo una vez antes de compilar **cualquier** plataforma en esta
rama: Cargo pide la carpeta aunque solo iOS la use.

Qué cambia el parche:

- Lo que era global al proceso (salida, servicio, perfil, ajustes, límite de
  velocidad, cachés) pasa a ser de cada ejecución: `src/run.rs`. El programa
  `o2cloud` es una ejecución, como siempre.
- `Embedded::start(args, salida)` lanza una dentro de otro programa, en un hilo
  propio; soltarla la para. Puede haber varias a la vez (`tests/embedded*.rs`).
- En iOS la sesión se guarda en el llavero del sistema.

Para cambiarlo: editar `o2cloud-cli/`, pasar sus pruebas y rehacer el parche
con un `git diff` contra la etiqueta.
