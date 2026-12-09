// The theme chosen in Ajustes, on the page before it first paints (from
// PR #4): a light one doesn't start dark while the settings are read.
// main.ts (applyTheme) keeps the choice here; the backend's settings are
// what count, and come right after. A classic script: the CSP allows no
// inline one, and a module would run after the first paint.
try {
  const theme = localStorage.getItem("o2cloud.theme");
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
} catch {
  // The system's until the settings come.
}
