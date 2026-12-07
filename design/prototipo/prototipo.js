// Ayudas mínimas del prototipo (sin dependencias). Las páginas se ven igual sin
// este archivo; solo añade:
// - ?tema=oscuro | ?tema=claro  → <html data-theme>, para verlas sin cambiar el sistema;
//   ?actividad=cerrada → la ventana con el panel Actividad oculto;
//   ?plataforma=linux | windows → sin translucidez ni semáforos;
// - el deslizador de tamaño de la cuadrícula de fotos;
// - abrir y cerrar las secciones de Actividad y elegir en los segmentados.

(() => {
  const params = new URLSearchParams(location.search);
  const root = document.documentElement;
  const theme = { oscuro: "dark", claro: "light" }[params.get("tema")];
  if (theme) root.dataset.theme = theme;
  const platform = params.get("plataforma");
  if (platform) root.dataset.platform = platform;

  document.addEventListener("DOMContentLoaded", () => {
    // ?actividad=cerrada: el panel oculto y su botón en la barra de herramientas
    const panel = document.querySelector(".o2-window > .o2-activity");
    if (panel && params.get("actividad") === "cerrada") {
      panel.hidden = true;
      for (const b of document.querySelectorAll("[data-activity-toggle]")) b.hidden = false;
      for (const b of document.querySelectorAll(".o2-summary[aria-expanded]")) b.setAttribute("aria-expanded", "false");
    }

    for (const slider of document.querySelectorAll("[data-thumb-slider]")) {
      const target = document.querySelector(slider.dataset.thumbSlider);
      const apply = () => {
        const min = Number(slider.min);
        const max = Number(slider.max);
        const value = Number(slider.value);
        slider.style.setProperty("--_v", String((value - min) / (max - min)));
        target?.style.setProperty("--o2-thumb-size", `${value}px`);
      };
      slider.addEventListener("input", apply);
      apply();
    }

    for (const toggle of document.querySelectorAll("[aria-controls][aria-expanded]")) {
      toggle.addEventListener("click", () => {
        const panel = document.getElementById(toggle.getAttribute("aria-controls"));
        const open = toggle.getAttribute("aria-expanded") !== "true";
        toggle.setAttribute("aria-expanded", String(open));
        if (panel && panel.dataset.collapsible !== undefined) panel.hidden = !open;
      });
    }

    for (const group of document.querySelectorAll(".o2-segmented")) {
      group.addEventListener("click", (event) => {
        const button = event.target.closest("button");
        if (!button) return;
        for (const b of group.querySelectorAll("button")) b.setAttribute("aria-pressed", String(b === button));
      });
    }
  });
})();
