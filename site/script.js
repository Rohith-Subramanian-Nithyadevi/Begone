// Screens: a tab list that swaps one screenshot. Arrow keys move between tabs.
(() => {
  const tabs = [...document.querySelectorAll('.tabs [role="tab"]')];
  const panel = document.getElementById('p-screen');
  const img = document.getElementById('screen-img');
  const say = document.getElementById('screen-say');
  if (!tabs.length || !img) return;

  // Warm the cache once the page has settled, so switching is instant.
  window.addEventListener('load', () => {
    setTimeout(() => tabs.forEach(t => { const i = new Image(); i.src = t.dataset.src; }), 1200);
  });

  function pick(tab, focus) {
    tabs.forEach(t => {
      const on = t === tab;
      t.setAttribute('aria-selected', on);
      t.tabIndex = on ? 0 : -1;
    });
    panel.setAttribute('aria-labelledby', tab.id);
    say.textContent = tab.dataset.say;
    if (img.getAttribute('src') !== tab.dataset.src) {
      img.classList.add('swap');
      const next = new Image();
      next.onload = () => {
        img.src = tab.dataset.src;
        img.alt = tab.dataset.alt;
        img.classList.remove('swap');
      };
      next.src = tab.dataset.src;
    }
    if (focus) tab.focus();
  }

  tabs.forEach((tab, i) => {
    tab.addEventListener('click', () => pick(tab));
    tab.addEventListener('keydown', e => {
      const n = tabs.length;
      let j = null;
      if (e.key === 'ArrowDown' || e.key === 'ArrowRight') j = (i + 1) % n;
      if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') j = (i - 1 + n) % n;
      if (e.key === 'Home') j = 0;
      if (e.key === 'End') j = n - 1;
      if (j !== null) { e.preventDefault(); pick(tabs[j], true); }
    });
  });
})();
