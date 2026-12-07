# Licencias de terceros del prototipo

## Lucide (iconos)

Los iconos SVG incrustados en `archivos.html`, `camara.html`, `actividad.html`,
`personas.html` y `musica.html` (los `<symbol id="i-…">` entre los marcadores
`<!-- iconos:inicio -->` y `<!-- iconos:fin -->`) son de **Lucide**
(<https://lucide.dev>, repositorio `lucide-icons/lucide`), tomados sin cambios de
dibujo; solo se quitan los atributos de trazo del `<svg>` raíz para ponerlos por CSS.
`herramientas/iconos.mjs` los copia desde una copia local del repositorio.

Iconos usados (49): arrow-down, arrow-down-up, arrow-up, camera, check, chevron-down,
chevron-left, chevron-right, chevron-up, circle-alert, cloud, cloud-check, copy,
download, ellipsis, file-archive, file-music, file-text, file-type, folder,
folder-input, hard-drive, image, image-up, key-round, layout-grid, link, list,
list-music, loader-circle, map-pin, music, panel-right-close, panel-right-open, pause,
play, repeat, search, shuffle, skip-back, skip-forward, sparkles, trash-2,
triangle-alert, upload, users-round, volume-1, volume-2, x.

```
ISC License

Copyright (c) 2026 Lucide Icons and Contributors

Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
```

Algunos iconos de Lucide derivan de **Feather** (MIT), según el `LICENSE` de Lucide. De
los usados aquí: arrow-down, arrow-up, check, chevron-down, chevron-left,
chevron-right, chevron-up, download, link, music, search, trash-2, upload, x, y los
que Feather llamaba alert-circle, more-horizontal y alert-triangle (en Lucide,
circle-alert, ellipsis y triangle-alert).

```
The MIT License (MIT) (for the icons derived from Feather)

Copyright (c) 2013-present Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Lo demás

- **Fuentes:** ninguna incluida. Las páginas usan la fuente del sistema
  (`-apple-system` / SF Pro en macOS, Segoe UI Variable en Windows, la de la
  distribución en Linux).
- **Imágenes** (`img/`): generadas por `herramientas/miniaturas.mjs` (paisajes con el
  mismo generador con semilla que el arnés, retratos abstractos y portadas
  geométricas). Datos y nombres inventados, los del arnés (`scripts/ui-harness/fixture.mjs`).
- **Semáforos de macOS**: dibujados con CSS solo para simular la ventana; en la app los
  pone el sistema.
