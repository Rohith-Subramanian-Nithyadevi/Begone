// Light or dark: follows Windows until you pick one with the switch in the
// sidebar, then remembers your pick. Loaded in <head> so the page never
// flashes the other theme.
(() => {
  const root = document.documentElement;
  try { const t = localStorage.getItem("begone-theme"); if (t) root.dataset.theme = t; } catch (e) { /* storage off */ }
  const current = () => root.dataset.theme || (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark");
  document.addEventListener("DOMContentLoaded", () => {
    const btn = document.getElementById("theme-btn");
    if (!btn) return;
    const say = () => btn.setAttribute("aria-label", current() === "light" ? "Switch to dark" : "Switch to light");
    say();
    btn.addEventListener("click", () => {
      const next = current() === "light" ? "dark" : "light";
      root.dataset.theme = next;
      try { localStorage.setItem("begone-theme", next); } catch (e) { /* storage off */ }
      say();
    });
  });
})();
