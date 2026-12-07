// Lo que hace que dos ejecuciones del arnés den los mismos píxeles.
//
// Se inyecta con `page.addInitScript` antes que mock-tauri.js y que la app.
//
// - Reloj: `Date` empieza siempre el 7 dic 2026 a las 15:20 (Madrid) y avanza
//   con el tiempo real de la página. Lo que depende de «hoy» (el filtro de
//   fechas de «Subir desde Fotos», «hace 40 min») sale igual se ejecute el día
//   que se ejecute, y los temporizadores y animaciones siguen como siempre.
// - `performance.now()`: `__harnessClock.at(ms, fn)` lo fija mientras corre
//   `fn`. El mock emite así el progreso de las transferencias a intervalos
//   exactos, y la velocidad y el tiempo restante que calcula la app no
//   dependen de cuánto tarde cada `setTimeout`.

(() => {
  "use strict";
  const ANCHOR = Date.UTC(2026, 11, 7, 14, 20);
  const RealDate = Date;
  const realPerf = performance.now.bind(performance);
  const start = realPerf();
  const now = () => ANCHOR + Math.floor(realPerf() - start);

  function HarnessDate(...args) {
    if (!new.target) return new RealDate(now()).toString();
    return Reflect.construct(RealDate, args.length ? args : [now()], new.target);
  }
  HarnessDate.prototype = RealDate.prototype;
  HarnessDate.now = now;
  HarnessDate.parse = RealDate.parse;
  HarnessDate.UTC = RealDate.UTC;
  Object.defineProperty(HarnessDate, "name", { value: "Date" });
  window.Date = HarnessDate;

  let fixedPerf = null;
  performance.now = () => fixedPerf ?? realPerf();

  window.__harnessClock = {
    anchor: ANCHOR,
    /** Ejecuta `fn` con `performance.now()` en `ms`. */
    at(ms, fn) {
      fixedPerf = ms;
      try {
        return fn();
      } finally {
        fixedPerf = null;
      }
    },
  };
})();
