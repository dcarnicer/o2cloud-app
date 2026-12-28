// Lo que la pasada del simulador añade a la página (sim.mjs lo mete en la
// compilación de pruebas, nunca en la de verdad): ejecuta lo que se le mande
// con `sim.mjs js`, y unas ayudas cortas para escribirlo.
(() => {
  const DRIVER = window.__SIM__.driver;
  const errors = (window.__errors = []);
  window.addEventListener("error", (e) => errors.push("error: " + (e.message || e.target?.src || e.target?.tagName)), true);
  window.addEventListener("unhandledrejection", (e) => errors.push("rejection: " + String(e.reason)));
  document.addEventListener("securitypolicyviolation", (e) => errors.push(`csp: ${e.violatedDirective} ${e.blockedURI}`));
  const consoleError = console.error.bind(console);
  console.error = (...all) => {
    errors.push("console: " + all.map(String).join(" "));
    consoleError(...all);
  };

  /** Un comando del backend, como lo pide la interfaz. */
  window.ask = (command, args) => window.__CUMULO_IPC__.invoke(command, args).catch((error) => ({ error }));
  /** Apunta en `heard` lo que el backend cuente con ese nombre. */
  window.heard = [];
  window.hear = (event) =>
    ask("plugin:event|listen", {
      event,
      target: { kind: "Any" },
      handler: window.__CUMULO_IPC__.transformCallback(({ payload }) => heard.push({ event, at: Date.now(), payload })),
    });

  window.sleep = (ms) => new Promise((done) => setTimeout(done, ms));
  window.vis = (e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && !e.closest("[hidden],[inert]");
  };
  /** Lo que está encima: la hoja abierta, el visor o la página. */
  window.scope = () => [...document.querySelectorAll("dialog[open]")].pop() || document.querySelector(".viewer") || document;
  const nameOf = (e) => (e.getAttribute("aria-label") || e.innerText || e.placeholder || "").trim().replace(/\s+/g, " ");
  window.find = (text, sel = "button,a,[role=tab],[role=button],input") =>
    [...scope().querySelectorAll(sel)].filter(vis).find((e) => nameOf(e).startsWith(text));
  window.tap = async (text, sel) => {
    const e = find(text, sel);
    if (!e) throw new Error("no encuentro: " + text);
    e.click();
    await sleep(900);
    return true;
  };
  window.tab = async (name) => {
    [...document.querySelectorAll(".tabbar [role=tab]")].find((e) => e.innerText.trim() === name).click();
    await sleep(1200);
    return true;
  };
  window.labels = (sel = "button,a,[role=tab]") =>
    [...scope().querySelectorAll(sel)].filter(vis).map((e) => nameOf(e).slice(0, 40)).filter(Boolean);
  window.titles = () => [...document.querySelectorAll(".pane:not([hidden]) .screen")].map((e) => e.querySelector(".large-title, .bar-title")?.textContent);
  window.cell = (pattern) =>
    [...document.querySelectorAll(".pane:not([hidden]) .photo-grid__cell")].filter(vis).find((e) => pattern.test(e.getAttribute("aria-label")));
  /** Dónde está en pantalla (puntos) lo que hay que tocar con el dedo de verdad. */
  window.at = (text, sel) => {
    const e = typeof text === "string" ? find(text, sel) : text;
    if (!e) throw new Error("no encuentro: " + text);
    const r = e.getBoundingClientRect();
    return [Math.round(r.x + r.width / 2), Math.round(r.y + r.height / 2)];
  };
  window.safeAreas = () => {
    const probe = document.createElement("div");
    probe.style.cssText =
      "position:fixed;visibility:hidden;padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)";
    document.body.append(probe);
    const c = getComputedStyle(probe);
    const areas = [c.paddingTop, c.paddingRight, c.paddingBottom, c.paddingLeft].join(" ");
    probe.remove();
    return { areas, size: [innerWidth, innerHeight] };
  };

  setInterval(async () => {
    try {
      const code = await (await fetch(`${DRIVER}/next`)).text();
      if (!code) return;
      let out;
      try {
        out = await new Function(`return (async () => { ${code} })()`)();
      } catch (error) {
        out = `ERROR ${error}`;
      }
      await fetch(`${DRIVER}/result`, { method: "POST", body: JSON.stringify(out ?? null) });
    } catch {
      // Sin servidor: la app sigue como si nada.
    }
  }, 250);
})();
