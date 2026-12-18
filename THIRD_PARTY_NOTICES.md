# Third-party notices

## o2cloud-cli

This project bundles and uses the `o2cloud` binary from
[`o2cloud-cli`](https://github.com/danielperez9430/o2cloud-cli), by Daniel Pérez
Fernández. It is distributed under the MIT License:

```
MIT License

Copyright (c) 2026 Daniel Pérez Fernández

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

## Leaflet

The map uses [Leaflet](https://leafletjs.com/) 1.9.4, Copyright (c) 2010-2023
Volodymyr Agafonkin and Copyright (c) 2010-2011 CloudMade, distributed under
the BSD 2-Clause License:
<https://github.com/Leaflet/Leaflet/blob/main/LICENSE>.

## Webamp

The player's Winamp view uses [Webamp](https://github.com/captbaritone/webamp)
2.3.1 (the `webamp` npm package), by Jordan Eldredge and its contributors,
distributed under the MIT License
(<https://github.com/captbaritone/webamp/blob/master/LICENSE.txt>), together
with the libraries its bundle includes (React, Redux, JSZip and others, under
their own permissive licences). Its default skin is the classic Winamp base
skin that Webamp ships. Winamp is a trademark of its owners; Cúmulo is not
affiliated with or endorsed by them. Skins (`.wsz`) chosen by the user belong
to their authors and are only kept on the user's computer.

## OpenStreetMap

Map tiles come from [OpenStreetMap](https://www.openstreetmap.org/). The map
data is © OpenStreetMap contributors, available under the Open Database
License: <https://www.openstreetmap.org/copyright>. The tiles are requested
only when the map is opened.

## Lucide icons

All of the app's icons (`src/icons.ts`: the file list and its rows, menus, the
toolbar, the sidebar and its footer, the status bar, the Actividad panel, the
player, the viewer, the slideshow, notices and empty states) are from
[Lucide](https://lucide.dev) (`lucide-icons/lucide`), copied without changes
to their drawing. Lucide is distributed under the ISC License:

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

Some Lucide icons derive from [Feather](https://feathericons.com); of those
the app uses arrow-down, arrow-up, calendar, check, chevron-down,
chevron-left, chevron-right, circle-alert (Feather's alert-circle),
corner-down-left, download, ellipsis (Feather's more-horizontal), info, link,
music, panel-left (Feather's sidebar), search, trash-2, triangle-alert
(Feather's alert-triangle), upload and x, under the MIT License:

```
The MIT License (MIT)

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

## Slideshow music

"Forget Me Not" and "Bluebonnet" by Kistol, from OpenGameArt, are released
under CC0 1.0 (public domain): <https://opengameart.org/content/piano-pack>.

The Rust and JavaScript dependencies keep their own licenses; `Cargo.lock` and
`package-lock.json` pin the versions used to build the app.
