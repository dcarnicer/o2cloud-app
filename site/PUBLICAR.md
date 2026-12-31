# Publicar la página web

La página de Cúmulo es `site/`: HTML y CSS sin dependencias ni JavaScript. La
publica en GitHub Pages el flujo `.github/workflows/pages.yml`, pero solo cuando
Pages está activado con la fuente «GitHub Actions»: hasta entonces, cada
ejecución dice que Pages no está activado y no hace nada más. Este archivo no se
publica (el flujo lo quita antes de subir la página).

Dirección prevista: **https://dcarnicer.github.io/o2cloud-app/**

## 0. Verla en local

```sh
python3 -m http.server 8000 -d site
```

y abre http://localhost:8000/. Las capturas son las de `docs/screenshots/`
(datos inventados, del arnés de la interfaz) en WebP. Si cambian, rehaz las
imágenes de la página, también `img/social.png` y los iconos:

```sh
npm --prefix scripts/ui-harness install   # la primera vez
node scripts/ui-harness/site-images.mjs
```

La página no dice ningún número de versión, así que una versión nueva no obliga
a tocarla (salvo que cambien las funciones o los requisitos).

**El iPhone.** `site/altstore.json` es la fuente que se añade a Feather, AltStore
o SideStore: la escribe `scripts/altstore-source.mjs` con cada versión
(`RELEASING.md`), y su dirección no puede cambiar. La página habla de la app sobre
todo en tres sitios: la fila «Cúmulo en el iPhone» (`#iphone`), el recuadro de debajo
de las descargas y la pregunta «¿Hay app para el iPhone?». Sus versiones no salen en
`releases/latest`, que es la del escritorio. Lo que ocupa la app oficial es de su
ficha de la App Store, con la fecha al lado: se mira otra vez al tocar esa fila. La
imagen la hace `scripts/ui-harness/ios-docs-shots.mjs`, antes que `site-images.mjs`.

**Android.** Lo mismo, en la fila «Cúmulo en Android» (`#android`), en su recuadro y en
«¿Hay app para Android?». El enlace baja el `.apk` de una versión: hay que cambiarlo en cada
una, como dice su RELEASING.md. La imagen la hace `scripts/android-sim/docs-shots.mjs` (rama
`android`), también antes que `site-images.mjs`.

## 1. Activar GitHub Pages

1. Con `site/` y `.github/workflows/pages.yml` ya en `main`, ve a
   **Settings › Pages › Build and deployment › Source** y elige
   **«GitHub Actions»** (no «Deploy from a branch»).

   Lo mismo desde la terminal:

   ```sh
   gh api -X POST repos/dcarnicer/o2cloud-app/pages -f build_type=workflow
   ```

2. El push que llevó `site/` a `main` se hizo con Pages desactivado, así que no
   publicó nada. Lánzalo a mano: **Actions › pages › Run workflow** (rama
   `main`), o `gh workflow run pages.yml --ref main`.
3. Cuando termine en verde, abre https://dcarnicer.github.io/o2cloud-app/.
   Desde entonces, cada push a `main` que toque `site/` la vuelve a publicar.

GitHub crea solo el entorno `github-pages`, que solo acepta despliegues desde
`main`.

## 2. Google Search Console

Con la página ya publicada:

1. **Añade la propiedad.** En https://search.google.com/search-console, «Añadir
   propiedad» › **«Prefijo de la URL»** ›
   `https://dcarnicer.github.io/o2cloud-app/`. (No «Dominio»: el DNS de
   `github.io` no es tuyo.)
2. **Verifícala con la etiqueta HTML.** Elige el método «Etiqueta HTML» y copia
   el código que va en `content="…"`. En `site/index.html`, busca el comentario
   «Google Search Console» y cambia la línea comentada que hay debajo por la
   etiqueta sin comentar:

   ```html
   <meta name="google-site-verification" content="EL-CÓDIGO-DE-SEARCH-CONSOLE">
   ```

   Haz commit y push a `main`; el flujo la publica. Comprueba que ya está:

   ```sh
   curl -s https://dcarnicer.github.io/o2cloud-app/ | grep google-site-verification
   ```

   y pulsa «Verificar». No quites la etiqueta después: Google la vuelve a
   comprobar.
3. **Envía el sitemap.** En la propiedad, «Sitemaps» › «Añadir un sitemap
   nuevo» › `sitemap.xml` › «Enviar».
4. **Pide la indexación.** «Inspección de URLs», pega
   `https://dcarnicer.github.io/o2cloud-app/` y pulsa «Solicitar indexación».

Google tarda de días a semanas; `site:dcarnicer.github.io/o2cloud-app` en Google
dice si ya está. Para comprobar los datos estructurados (JSON-LD), la prueba de
resultados enriquecidos (https://search.google.com/test/rich-results) o el
validador de schema.org (https://validator.schema.org/). Bing: en Bing Webmaster
Tools, «Importar» desde Search Console.

**`robots.txt` en `github.io`:** los buscadores solo leen el de la raíz del
dominio (`https://dcarnicer.github.io/robots.txt`), que no es de este
repositorio, así que `site/robots.txt` solo cuenta con un dominio propio. Sin él
se puede rastrear todo igual; por eso el sitemap se envía a mano.

## 3. Dominio propio (opcional)

1. **Verifica el dominio en GitHub** antes de nada, para que nadie más pueda
   usarlo con Pages: en los ajustes de tu cuenta (no del repositorio),
   **Pages › Add a domain**, y crea el registro TXT que pide
   (`_github-pages-challenge-dcarnicer.<dominio>`).
2. **DNS.** Para un subdominio (`cumulo.example.es`, `www.example.es`): un
   `CNAME` a `dcarnicer.github.io`. Para el dominio raíz (`example.es`): registros
   `A` a `185.199.108.153`, `185.199.109.153`, `185.199.110.153` y
   `185.199.111.153`, y `AAAA` a `2606:50c0:8000::153`, `2606:50c0:8001::153`,
   `2606:50c0:8002::153` y `2606:50c0:8003::153`.
3. **En el repositorio**, Settings › Pages › **Custom domain**: escríbelo,
   «Save», espera a que compruebe el DNS y marca **«Enforce HTTPS»**. Publicando
   con Actions no hace falta ningún archivo `CNAME`.
4. **Una línea:** en `.github/workflows/pages.yml`, cambia
   `SITE_URL: https://dcarnicer.github.io/o2cloud-app/` por la dirección nueva
   (con `https://` y la barra final). El flujo la escribe en el canonical, Open
   Graph, el JSON-LD, `sitemap.xml` y `robots.txt` al publicar, y avisa si no
   coincide con la de Pages. Como ese cambio no toca `site/`, lanza el flujo a
   mano (paso 1.2).
5. **Search Console:** añade la propiedad del dominio nuevo (aquí sí sirve
   «Dominio», con un TXT), y envía otra vez el sitemap. Las direcciones de
   `github.io` redirigen solas al dominio. Cambia también la web del
   repositorio (abajo).

## 4. Cambios propuestos en el repositorio

Propuestas, sin aplicar. Ahora mismo la descripción es «Unofficial desktop
client for O2 Cloud / Movistar Cloud, built with Tauri and o2cloud-cli.», no
hay web y los temas son `cloud-storage`, `desktop-app`, `macos`, `rust`,
`tauri`, `telefonica`, `movistar-cloud` y `o2cloud`.

- **Descripción, bilingüe:** «Cúmulo: programa de escritorio no oficial para O2
  Cloud (y Movistar Cloud, en pruebas) en macOS, Windows y Linux. Unofficial
  desktop client for O2 Cloud, built with Tauri and o2cloud-cli.»
- **Web (homepage):** `https://dcarnicer.github.io/o2cloud-app/`
- **Temas nuevos:** `windows`, `linux`, `backup`, `o2-cloud`, `spain` y
  `cross-platform`.
- **Imagen social:** Settings › General › **Social preview** › Edit › «Upload an
  image…» › `site/img/social.png` (1200 × 630, PNG, menos de 1 MB). Es la que
  sale al compartir el enlace del repositorio. GitHub la muestra en 2:1, así que
  puede recortar unos píxeles arriba y abajo, donde solo hay fondo.

Con la terminal (la imagen social solo se sube desde la web):

```sh
gh repo edit dcarnicer/o2cloud-app \
  --description "Cúmulo: programa de escritorio no oficial para O2 Cloud (y Movistar Cloud, en pruebas) en macOS, Windows y Linux. Unofficial desktop client for O2 Cloud, built with Tauri and o2cloud-cli." \
  --homepage "https://dcarnicer.github.io/o2cloud-app/" \
  --add-topic windows,linux,backup,o2-cloud,spain,cross-platform
```

Y un enlace a la web al principio de `README.es.md` y `README.md`.

## 5. Dónde conseguir enlaces

Los enlaces de otras páginas son lo que más ayuda a que Google la encuentre.
Siempre diciendo que es un proyecto no oficial, y sin datos de tu cuenta.

- **El autor de `o2cloud-cli`.** Pídele que mencione Cúmulo en el README del CLI
  (por ejemplo, en una sección de apps hechas con él), con un enlace a la web.
  Algo así: «Hola, Daniel: Cúmulo, la app de escritorio hecha sobre
  o2cloud-cli, ya tiene página: https://dcarnicer.github.io/o2cloud-app/. Si te
  parece bien, ¿la enlazarías en el README del CLI? Allí ya te damos el crédito
  del CLI. ¡Gracias!»
- **AlternativeTo** (https://alternativeto.net): da de alta Cúmulo (gratis, de
  código abierto, macOS, Windows y Linux) con la web y el repositorio, y como
  alternativa a las apps de O2 Cloud y Movistar Cloud si están.
- **Comunidad Movistar** (https://comunidad.movistar.es): responde en los hilos
  que ya preguntan por Movistar Cloud en el ordenador o por archivos de más de
  4 GB, con una respuesta corta y honesta (no oficial; Movistar Cloud, en
  pruebas), según las normas del foro sobre autopromoción.
- **Homebrew (macOS).** El repositorio oficial de casks pide apps que pasen
  Gatekeeper (firmadas y notarizadas), y Cúmulo no está notarizada: comprueba
  las normas vigentes antes de mandar el cask. Si no lo aceptan, un tap propio
  (`dcarnicer/homebrew-tap`, con `brew install --cask dcarnicer/tap/cumulo`).
- **winget (Windows).** Un pull request a `microsoft/winget-pkgs` con
  `wingetcreate new <URL del .msi o del -setup.exe de la versión>`. Cada versión
  necesita su manifiesto (`wingetcreate update`, que se podría añadir a
  `release.yml`). Los instaladores sin firmar pasan antes la validación de
  Microsoft, que puede tardar o pararlos.
