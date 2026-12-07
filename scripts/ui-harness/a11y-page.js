// Utilidades de accesibilidad que a11y.mjs inyecta en la página (antes que la
// app): colores y contraste, fondo efectivo, área visible, objetivos
// interactivos y su tamaño (WCAG 2.5.8), descripción de un elemento.
// Se usan desde `page.evaluate(() => window.__a11y.…)`.

(() => {
  "use strict";

  /** «rgb(…)», «rgba(…)» o «color(srgb …)» → [r, g, b, a] (0–255, a 0–1). */
  function parse(text) {
    if (!text) return null;
    if (text === "transparent") return [0, 0, 0, 0];
    let m = text.match(/^rgba?\(([^)]+)\)$/);
    if (m) {
      const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
      return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1];
    }
    m = text.match(/^color\(srgb ([^)]+)\)$/);
    if (m) {
      const p = m[1].split(/[\s/]+/).filter(Boolean).map(Number);
      return [p[0] * 255, p[1] * 255, p[2] * 255, p.length > 3 ? p[3] : 1];
    }
    return null;
  }

  /** `top` (con alfa) sobre `bottom` (opaco). */
  function over(top, bottom) {
    const a = top[3];
    return [0, 1, 2].map((i) => top[i] * a + bottom[i] * (1 - a)).concat(1);
  }

  function luminance([r, g, b]) {
    const lin = (c) => {
      const s = c / 255;
      return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  }

  function contrast(a, b) {
    const [l1, l2] = [luminance(a), luminance(b)].sort((x, y) => y - x);
    return Math.round(((l1 + 0.05) / (l2 + 0.05)) * 100) / 100;
  }

  const hex = (c) =>
    c ? `#${c.slice(0, 3).map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")}` : null;

  /** El color de fondo que se ve detrás de `el` (capas de sus antepasados). */
  function background(el) {
    const layers = [];
    let image = false;
    for (let node = el; node && node.nodeType === 1; node = node.parentElement) {
      const style = getComputedStyle(node);
      const color = parse(style.backgroundColor);
      if (style.backgroundImage && style.backgroundImage !== "none") image = true;
      if (color && color[3] > 0) {
        layers.push(color);
        if (color[3] >= 1) break;
      }
    }
    const canvas = matchMedia("(prefers-color-scheme: dark)").matches ? [0, 0, 0, 1] : [255, 255, 255, 1];
    let result = canvas;
    for (const layer of layers.reverse()) result = over(layer, result);
    return { color: result, image };
  }

  /** Color de primer plano de un elemento sobre su fondo. */
  function foreground(el, property = "color") {
    const color = parse(getComputedStyle(el)[property]);
    const bg = background(el).color;
    return color ? over(color, bg) : null;
  }

  /** Fracción del elemento que se ve: dentro de la ventana y de los antepasados que recortan. */
  function visibleFraction(el) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) return 0;
    let left = Math.max(r.left, 0);
    let top = Math.max(r.top, 0);
    let right = Math.min(r.right, innerWidth);
    let bottom = Math.min(r.bottom, innerHeight);
    for (let node = el.parentElement; node && node !== document.documentElement; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.overflowX !== "visible" || style.overflowY !== "visible") {
        const c = node.getBoundingClientRect();
        if (style.overflowX !== "visible") {
          left = Math.max(left, c.left);
          right = Math.min(right, c.right);
        }
        if (style.overflowY !== "visible") {
          top = Math.max(top, c.top);
          bottom = Math.min(bottom, c.bottom);
        }
      }
      if (style.position === "fixed") break;
    }
    const area = Math.max(0, right - left) * Math.max(0, bottom - top);
    return Math.round((area / (r.width * r.height)) * 100) / 100;
  }

  function visible(el) {
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  }

  /** Un selector corto y legible para el informe. */
  function selector(el) {
    if (!el || el === document.body) return "body";
    if (el.id) return `#${el.id}`;
    const cls = [...el.classList].filter((c) => !/^(hidden|active|selected|current)$/.test(c)).slice(0, 2);
    let s = el.tagName.toLowerCase() + (cls.length ? `.${cls.join(".")}` : "");
    const parent = el.closest("[id]");
    if (parent && parent !== el) s = `#${parent.id} ${s}`;
    return s;
  }

  const INTERACTIVE =
    'button, a[href], input:not([type="hidden"]), select, textarea, [role="button"], [role="menuitem"], ' +
    '[role="option"], [role="tab"], [role="checkbox"], [role="slider"], [tabindex]:not([tabindex="-1"]), .leaflet-marker-icon';

  /** La caja que se puede pulsar: el control y su <label> (clic en la etiqueta lo activa). */
  function targetRect(el) {
    let r = el.getBoundingClientRect();
    const label = el.closest("label") ?? (el.id ? document.querySelector(`label[for="${CSS.escape(el.id)}"]`) : null);
    if (label && el.matches("input")) {
      const l = label.getBoundingClientRect();
      r = new DOMRect(
        Math.min(r.left, l.left),
        Math.min(r.top, l.top),
        Math.max(r.right, l.right) - Math.min(r.left, l.left),
        Math.max(r.bottom, l.bottom) - Math.min(r.top, l.top),
      );
    }
    return r;
  }

  /** Objetivos visibles (no deshabilitados) dentro de `root`. */
  function targets(root = document) {
    const scope = typeof root === "string" ? document.querySelector(root) : root;
    if (!scope) return [];
    const seen = new Set();
    const out = [];
    for (const el of scope.querySelectorAll(INTERACTIVE)) {
      if (el.disabled || !visible(el) || visibleFraction(el) < 0.5) continue;
      // Un control dentro de otro (p. ej. un botón dentro de un [tabindex]) cuenta una vez.
      if ([...seen].some((other) => other.contains(el) && other !== el && !other.matches("label"))) continue;
      seen.add(el);
      const r = targetRect(el);
      out.push({ el, rect: r });
    }
    return out;
  }

  /**
   * WCAG 2.5.8 (2.2, AA): 24×24 px como mínimo, o con espacio: un círculo de
   * 24 px de diámetro centrado en el objetivo no toca otro objetivo ni el
   * círculo de otro objetivo pequeño.
   */
  function targetSizes(root = document) {
    const list = targets(root);
    const small = (r) => r.width < 24 - 0.01 || r.height < 24 - 0.01;
    const center = (r) => [r.left + r.width / 2, r.top + r.height / 2];
    const circleHitsRect = ([cx, cy], r) => {
      const x = Math.max(r.left, Math.min(cx, r.right));
      const y = Math.max(r.top, Math.min(cy, r.bottom));
      return (cx - x) ** 2 + (cy - y) ** 2 < 12 ** 2;
    };
    const results = [];
    for (const t of list) {
      if (!small(t.rect)) continue;
      const c = center(t.rect);
      const conflict = list.find(
        (o) =>
          o !== t &&
          !o.el.contains(t.el) &&
          !t.el.contains(o.el) &&
          (circleHitsRect(c, o.rect) ||
            (small(o.rect) && Math.hypot(c[0] - center(o.rect)[0], c[1] - center(o.rect)[1]) < 24)),
      );
      results.push({
        selector: selector(t.el),
        name: (t.el.getAttribute("aria-label") || t.el.textContent || t.el.title || "").trim().slice(0, 50),
        width: Math.round(t.rect.width * 10) / 10,
        height: Math.round(t.rect.height * 10) / 10,
        spacingOk: !conflict,
        conflictWith: conflict ? selector(conflict.el) : null,
      });
    }
    return { total: list.length, undersized: results };
  }

  /** Lo esencial de un elemento para el informe. */
  function describe(el) {
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return {
      selector: selector(el),
      tag: el.tagName.toLowerCase(),
      text: (el.textContent || "").trim().replace(/\s+/g, " ").slice(0, 60),
      rect: { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) },
      visible: visible(el),
      inView: visibleFraction(el),
    };
  }

  /** Elementos interactivos que se salen (en todo o en parte) de lo que se ve. */
  function clipped(root = document, min = 0.98) {
    const scope = typeof root === "string" ? document.querySelector(root) : root;
    const out = [];
    for (const el of scope.querySelectorAll(INTERACTIVE)) {
      if (!el.checkVisibility({ opacityProperty: false, visibilityProperty: true })) continue;
      const r = el.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) continue;
      // Lo que está fuera porque su lista se desplaza en vertical no cuenta.
      const fraction = visibleFraction(el);
      const offscreenX = r.right > innerWidth + 0.5 || r.left < -0.5;
      if (fraction < min && (offscreenX || fraction > 0)) {
        const scroller = el.closest(".table-wrap, .activity-body, .modal-card, .photos-list, .move-list, .shares-list, .library-conflict-list, .cards, .sidebar");
        const verticalOnly = scroller && !offscreenX;
        if (!verticalOnly) out.push({ ...describe(el), fraction });
      }
    }
    return out;
  }

  /** Textos recortados con «…» (text-overflow: ellipsis) y cuánto se ve de cada uno. */
  function truncated(root = document) {
    const scope = typeof root === "string" ? document.querySelector(root) : root;
    const out = [];
    for (const el of scope.querySelectorAll("*")) {
      if (!el.firstChild || el.children.length > 2) continue;
      const style = getComputedStyle(el);
      if (style.textOverflow !== "ellipsis" || !visible(el) || visibleFraction(el) < 0.5) continue;
      if (el.scrollWidth <= el.clientWidth + 1) continue;
      out.push({ selector: selector(el), text: el.textContent.trim().slice(0, 40), shown: Math.round((el.clientWidth / el.scrollWidth) * 100) / 100 });
    }
    return out;
  }

  window.__a11y = { truncated, parse, over, contrast, luminance, hex, background, foreground, visibleFraction, visible, selector, targets, targetSizes, describe, clipped };
})();
