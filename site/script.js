// Begone landing page. Plain script, no libraries.
// Every folder, file and number in here is an example for the page, written in
// the same words the app uses. Nothing on the visitor's PC is read or touched.
(() => {
  const still = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const $ = (s, el = document) => el.querySelector(s);
  const $$ = (s, el = document) => [...el.querySelectorAll(s)];
  const el = (tag, cls, text) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  };

  const KINDS = {
    leftover: { name: 'Leftover', c: 'var(--leftover)' },
    cache: { name: 'Cache', c: 'var(--cache)' },
    shader: { name: 'Shader cache', c: 'var(--cache)' },
    logs: { name: 'Logs', c: 'var(--logs)' },
    crash: { name: 'Crash reports', c: 'var(--logs)' },
    temp: { name: 'Temporary files', c: 'var(--temp)' },
    unused: { name: 'Unused app', c: 'var(--unused)' },
    never: { name: 'Never suggested', c: 'var(--never)' },
  };

  const U = 'C:\\Users\\you\\';
  const FOLDERS = {
    oldgame: { label: 'OldGame', path: U + 'AppData\\Local\\OldGame', kind: 'leftover', gb: 2.3, conf: 85,
      reason: 'No installed app matches “OldGame”. Nothing inside has changed in 1 year 4 months. 2.3 GB in 412 files.' },
    discord: { label: 'discord\\Cache', path: U + 'AppData\\Roaming\\discord\\Cache', kind: 'cache', gb: 1.1, conf: 93,
      reason: 'Cache for “Discord”: 1.1 GB in 9,214 files, newest change 2 days ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.' },
    dx: { label: 'NVIDIA\\DXCache', path: U + 'AppData\\Local\\NVIDIA\\DXCache', kind: 'shader', gb: 0.84, conf: 90,
      reason: 'Shader cache for “NVIDIA”: 840 MB in 312 files, newest change 3 days ago. Games and drivers rebuild shaders on the next launch; expect a short stutter the first time.' },
    installer: { label: 'Windows\\Installer', path: 'C:\\Windows\\Installer', kind: 'never',
      reason: 'Installer folders are never suggested, whatever their size.' },
    oldshooter: { label: 'My Games\\OldShooter', path: U + 'Documents\\My Games\\OldShooter', kind: 'leftover', gb: 0.096, conf: 75,
      reason: 'No installed app matches “OldShooter”. Nothing inside has changed in 2 years 1 month. 96 MB in 40 files.',
      warn: 'It may hold saved games or other files you made. Look inside before moving it.' },
    logs: { label: 'SomeLauncher\\logs', path: U + 'AppData\\Roaming\\SomeLauncher\\logs', kind: 'logs', gb: 0.22, conf: 88,
      reason: 'Log files for “SomeLauncher”: 220 MB in 1,140 files, newest change 1 day ago. Logs only matter when you are troubleshooting this app.' },
    somegame: { label: 'common\\SomeGame', path: 'C:\\Program Files (x86)\\Steam\\steamapps\\common\\SomeGame', kind: 'unused', gb: 38, conf: 74,
      reason: 'You last opened “SomeGame” 1 year 2 months ago, from Steam’s last-played record. It takes 38.0 GB, including 1.2 GB of its data in AppData and similar folders.',
      warn: 'Uninstall it from Steam. Saves synced to Steam Cloud stay online if the game supports it.',
      hint: 'Begone suggests uninstalling it from Steam.' },
    temp: { label: 'Local\\Temp', path: U + 'AppData\\Local\\Temp', kind: 'temp', gb: 3.6, conf: 90,
      reason: 'Temporary files older than a week: 3.6 GB in 18,402 files. Windows Storage Sense can clear these now; Begone will clear them file by file in a later version.',
      hint: 'Clear these with Storage Sense for now.' },
    store: { label: 'Packages\\SomeStoreApp', path: U + 'AppData\\Local\\Packages\\SomeStoreApp_8wekyb3d8bbwe', kind: 'leftover', gb: 0.31, conf: 80,
      reason: 'No installed app matches “SomeStoreApp”. Nothing inside has changed in 8 months. 310 MB in 1,204 files. It belongs to the Store package “SomeStoreApp”, which is not installed for you any more.' },
    pip: { label: 'pip\\cache', path: U + 'AppData\\Local\\pip\\cache', kind: 'cache', gb: 1.6, conf: 91,
      reason: 'Cache for “pip”: 1.6 GB in 3,120 files, newest change 6 days ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.' },
    crash: { label: 'SomeEditor\\crashpad', path: U + 'AppData\\Local\\SomeEditor\\crashpad', kind: 'crash', gb: 0.46, conf: 89,
      reason: 'Crash reports for “SomeEditor”: 460 MB in 58 files, newest change 5 months ago. Crash reports only matter if you plan to send them to the developer.' },
    office: { label: 'Microsoft Office', path: 'C:\\Program Files\\Microsoft Office', kind: 'never',
      reason: 'Microsoft folders are never suggested, whatever their size.' },
    code: { label: 'Code\\CachedData', path: U + 'AppData\\Roaming\\Code\\CachedData', kind: 'cache', gb: 0.54, conf: 92,
      reason: 'Cache for “Visual Studio Code”: 540 MB in 2,310 files, newest change 1 day ago. The app rebuilds it when needed, so the first launch afterwards may be a little slower.' },
    driverstore: { label: 'System32\\DriverStore', path: 'C:\\Windows\\System32\\DriverStore', kind: 'never',
      reason: 'Windows and driver folders are never suggested, whatever their size.' },
  };

  const gbText = gb => gb >= 1 ? gb.toFixed(1) + ' GB' : Math.round(gb * 1000) + ' MB';

  /* ---------------- Hero: the fog of folders ---------------- */
  (() => {
    const fog = $('#fog');
    const wrap = $('.fog-wrap');
    const card = $('#reason-card');
    if (!fog || !card) return;

    // Hand-placed so labels never collide: [id, x%, y%, far?]
    const WIDE = [
      ['oldgame', 13, 14], ['discord', 37, 10, 1], ['dx', 61, 15], ['installer', 86, 11, 1],
      ['oldshooter', 23, 38], ['logs', 50, 35, 1], ['somegame', 77, 39],
      ['temp', 9, 62, 1], ['store', 35, 63], ['pip', 62, 60, 1], ['crash', 88, 64],
      ['office', 22, 87, 1], ['code', 50, 86], ['driverstore', 79, 88, 1],
    ];
    // Beside the headline on wide screens: three staggered columns
    const SIDE = [
      ['oldgame', 20, 8], ['discord', 50, 19, 1], ['dx', 80, 7],
      ['oldshooter', 22, 31], ['logs', 52, 43, 1], ['somegame', 78, 30],
      ['temp', 19, 55, 1], ['store', 50, 66], ['crash', 81, 54],
      ['office', 22, 79, 1], ['code', 51, 91], ['installer', 80, 78, 1],
    ];
    const NARROW = [
      ['oldgame', 28, 8], ['discord', 72, 15, 1],
      ['somegame', 30, 27], ['dx', 70, 35],
      ['installer', 28, 47, 1], ['oldshooter', 68, 55],
      ['temp', 27, 66], ['logs', 72, 75, 1],
      ['crash', 30, 86], ['office', 72, 94, 1],
    ];

    const planFor = w => w < 560 ? NARROW : w < 960 ? SIDE : WIDE;
    let chips = [];
    let current = null;

    function layout() {
      const plan = planFor(fog.clientWidth);
      $$('.chip', fog).forEach(c => c.remove());
      chips = plan.map(([id, x, y, far], i) => {
        const f = FOLDERS[id];
        const k = KINDS[f.kind];
        const b = el('button', 'chip' + (far ? ' far' : '') + (f.kind === 'never' ? ' never' : ''));
        b.type = 'button';
        b.dataset.id = id;
        b.style.setProperty('--x', x + '%');
        b.style.setProperty('--y', y + '%');
        b.style.setProperty('--c', k.c);
        b.style.setProperty('--d', (7 + (i * 37) % 6) + 's');
        b.style.setProperty('--dl', (-(i * 1.3) % 5) + 's');
        b.style.setProperty('--dx', ((i % 3) - 1) * 7 + 'px');
        b.style.setProperty('--dy', (i % 2 ? 8 : -8) + 'px');
        b.setAttribute('aria-label', f.label + ': ' + k.name);
        b.append(el('span', 'chip-name', f.label));
        if (f.gb) b.append(el('span', 'chip-size', gbText(f.gb)));
        b.addEventListener('click', () => show(id, b, true));
        b.addEventListener('focus', () => show(id, b));
        b.addEventListener('pointerenter', e => { if (e.pointerType === 'mouse') show(id, b); });
        fog.append(b);
        return b;
      });
    }

    function place(chip) {
      if (getComputedStyle(card).position !== 'absolute') return;
      const wr = wrap.getBoundingClientRect();
      const cr = chip.getBoundingClientRect();
      const w = card.offsetWidth, h = card.offsetHeight;
      const pad = 12;
      let left = cr.left - wr.left + cr.width / 2 - w / 2;
      left = Math.max(pad, Math.min(left, wr.width - w - pad));
      // below the chip if there's room inside the field, else above it
      let top = cr.bottom - wr.top + 12;
      if (top + h > fog.offsetTop + fog.offsetHeight + 40) top = cr.top - wr.top - h - 12;
      top = Math.max(0, top);
      card.style.transform = `translate(${Math.round(left)}px, ${Math.round(top)}px)`;
    }

    function show(id, chip) {
      if (!chip.classList.contains('known')) return;
      const f = FOLDERS[id];
      const k = KINDS[f.kind];
      chips.forEach(c => c.classList.toggle('on', c === chip));
      current = chip;
      card.style.setProperty('--c', k.c);
      const kind = $('#rc-kind');
      kind.textContent = k.name;
      kind.style.setProperty('--c', k.c);
      $('#rc-size').textContent = f.gb ? gbText(f.gb) : '';
      $('#rc-path').textContent = f.path;
      $('#rc-reason').textContent = f.reason;
      const warn = $('#rc-warn');
      warn.hidden = !f.warn;
      warn.textContent = f.warn || '';
      $('#rc-foot').hidden = !f.conf;
      if (f.conf) {
        $('#rc-conf').textContent = f.conf + '%';
        const m = $('#rc-meter');
        m.style.setProperty('--c', k.c);
        m.style.setProperty('--v', f.conf + '%');
      }
      const first = card.hidden;
      card.hidden = false;
      if (first && !still) {
        card.classList.add('enter');
        place(chip);
        requestAnimationFrame(() => requestAnimationFrame(() => card.classList.remove('enter')));
      } else {
        place(chip);
      }
    }

    function reveal(instant) {
      const w = fog.clientWidth;
      fog.style.setProperty('--fog-w', w + 'px');
      if (instant) {
        chips.forEach(c => c.classList.add('known'));
        show('oldgame', chips[0]);
        return;
      }
      fog.classList.add('scanning');
      const sweep = 2400;
      chips.forEach(c => {
        const x = c.offsetLeft / w;
        // the sweep eases out, so chips on the right light up a little later
        const t = 1 - Math.pow(1 - x, 1.6);
        setTimeout(() => c.classList.add('known'), 150 + (1 - Math.pow(1 - t, 0.62)) * sweep * 0.92);
      });
      setTimeout(() => show('oldgame', chips[0]), sweep + 200);
    }

    layout();
    let revealed = false;
    const start = () => { if (!revealed) { revealed = true; reveal(still); } };
    if (document.fonts && document.fonts.ready) document.fonts.ready.then(() => setTimeout(start, 250));
    setTimeout(start, 1200);

    let lastPlan = planFor(fog.clientWidth);
    window.addEventListener('resize', () => {
      const plan = planFor(fog.clientWidth);
      if (plan !== lastPlan) {
        lastPlan = plan;
        layout();
        chips.forEach(c => c.classList.add('known'));
        show('oldgame', chips[0]);
      } else if (current && !card.hidden) {
        place(current);
      }
    });

    // Stop the drift while the hero is off screen.
    if ('IntersectionObserver' in window) {
      new IntersectionObserver(([e]) => fog.classList.toggle('paused', !e.isIntersecting)).observe(fog);
    }
  })();

  /* ---------------- How it decides: the case file follows the steps ---------------- */
  (() => {
    const file = $('#case-file');
    const steps = $$('.steps li');
    if (!file || !steps.length || !('IntersectionObserver' in window)) return;
    file.dataset.step = '0';
    const io = new IntersectionObserver(entries => {
      entries.forEach(e => {
        if (!e.isIntersecting) return;
        steps.forEach(s => s.classList.toggle('on', s === e.target));
        file.dataset.step = e.target.dataset.step;
      });
    }, { rootMargin: '-45% 0px -45% 0px' });
    steps.forEach(s => io.observe(s));
  })();

  /* ---------------- Try it: findings and the holding area ---------------- */
  (() => {
    const list = $('#findings');
    const hold = $('#hold');
    if (!list || !hold) return;
    const holdList = $('#hold-list');
    const holdSum = $('#hold-sum');
    const holdEmpty = $('#hold-empty');
    const holdFoot = $('#hold-foot');
    const holdDone = $('#hold-done');
    const purge = $('#purge');
    const confirm = $('#confirm');
    const freeEl = $('#free-gb');
    const segApps = $('#seg-apps');
    const segHeld = $('#seg-held');
    const dbar = $('#dbar');

    const TOTAL = 476, APPS = 141, FREE = 64;
    const ORDER = ['oldgame', 'discord', 'somegame', 'temp'];
    const state = { held: [], deleted: 0, free: FREE };
    const cards = {};

    function makeCard(id) {
      const f = FOLDERS[id];
      const k = KINDS[f.kind];
      const c = el('article', 'fcard');
      c.style.setProperty('--c', k.c);
      c.dataset.id = id;
      const inner = el('div', 'in');
      const row = el('div', 'fc-row');
      const kind = el('span', 'kind', k.name);
      kind.style.setProperty('--c', k.c);
      row.append(kind, el('span', 'fc-size', gbText(f.gb)));
      inner.append(row, el('p', 'fc-path', f.path), el('p', 'fc-reason', f.reason));
      if (f.warn) inner.append(el('p', 'fc-warn', f.warn));
      const foot = el('div', 'fc-foot');
      const sure = el('span', 'sure', 'How sure ');
      const meter = el('span', 'meter');
      const bar = el('span');
      bar.style.setProperty('--v', f.conf + '%');
      bar.style.setProperty('--c', k.c);
      meter.append(bar);
      sure.append(meter, el('b', null, f.conf + '%'));
      foot.append(sure);
      if (f.hint) {
        foot.append(el('span', 'fc-hint', f.hint));
      } else {
        const b = el('button', 'btn btn-primary fc-remove', 'Remove');
        b.type = 'button';
        b.setAttribute('aria-label', 'Remove ' + f.label + ' to the holding area');
        b.addEventListener('click', () => remove(id));
        foot.append(b);
      }
      inner.append(foot);
      c.append(inner);
      return c;
    }

    function build() {
      list.replaceChildren();
      ORDER.forEach(id => { cards[id] = makeCard(id); list.append(cards[id]); });
    }

    const heldGb = () => state.held.reduce((s, id) => s + FOLDERS[id].gb, 0);

    function paintBar() {
      const held = heldGb();
      segApps.style.setProperty('--w', ((APPS - held - state.deleted) / TOTAL * 100).toFixed(3) + '%');
      segHeld.style.setProperty('--w', (held / TOTAL * 100).toFixed(3) + '%');
      segHeld.style.marginLeft = held ? '' : '0';
      dbar.setAttribute('aria-label', `Example drive, 476 GB, with ${state.free.toFixed(1)} GB free` + (held ? ` and ${gbText(held)} in the holding area.` : '.'));
    }

    function paintHold() {
      const n = state.held.length;
      const held = heldGb();
      holdSum.textContent = n ? `${n} ${n === 1 ? 'item' : 'items'}, ${gbText(held)}` : 'Empty';
      holdEmpty.hidden = n > 0;
      holdFoot.hidden = n === 0;
      purge.textContent = n ? `Delete for good (${gbText(held)})` : 'Delete for good';
      if (!n) { confirm.hidden = true; purge.hidden = false; }
      paintBar();
    }

    function holdRow(id) {
      const f = FOLDERS[id];
      const li = el('li');
      li.dataset.id = id;
      li.append(el('span', 'hl-name', f.label), el('span', 'hl-size', gbText(f.gb)));
      const back = el('button', 'hl-back', 'Put back');
      back.type = 'button';
      back.setAttribute('aria-label', 'Put back ' + f.label);
      back.addEventListener('click', () => restore(id));
      li.append(back);
      return li;
    }

    function fly(from, to, color, done) {
      const a = from.getBoundingClientRect();
      const b = to.getBoundingClientRect();
      const inView = b.top < window.innerHeight && b.bottom > 0;
      if (still || !inView) { done(); return; }
      const f = el('div', 'flyer');
      f.style.cssText = `left:${a.left}px;top:${a.top}px;width:${a.width}px;height:${a.height}px;--c:${color}`;
      document.body.append(f);
      const sx = Math.min(1, b.width / a.width);
      const tx = b.left - a.left;
      const ty = b.top + Math.min(b.height - 40, 60) - a.top;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        f.style.transform = `translate(${tx}px, ${ty}px) scale(${sx}, ${36 / a.height})`;
        f.style.opacity = '0.2';
      }));
      setTimeout(() => { f.remove(); done(); }, 560);
    }

    function remove(id) {
      if (state.held.includes(id)) return;
      holdDone.textContent = '';
      const c = cards[id];
      fly(c, hold, KINDS[FOLDERS[id].kind].c, () => {
        state.held.push(id);
        holdList.append(holdRow(id));
        hold.classList.add('pulse');
        setTimeout(() => hold.classList.remove('pulse'), 500);
        paintHold();
      });
      c.classList.add('gone');
      c.setAttribute('aria-hidden', 'true');
      $$('button', c).forEach(b => b.tabIndex = -1);
      // move focus somewhere sensible
      const next = ORDER.map(x => cards[x]).find(x => !x.classList.contains('gone') && $('.fc-remove', x));
      if (next && document.activeElement && c.contains(document.activeElement)) $('.fc-remove', next).focus();
    }

    function restore(id) {
      state.held = state.held.filter(x => x !== id);
      const li = $(`li[data-id="${id}"]`, holdList);
      if (li) { li.classList.add('leaving'); setTimeout(() => li.remove(), still ? 0 : 340); }
      const c = cards[id];
      c.classList.remove('gone');
      c.removeAttribute('aria-hidden');
      $$('button', c).forEach(b => b.removeAttribute('tabindex'));
      paintHold();
    }

    function countTo(from, to) {
      if (still) { freeEl.textContent = to.toFixed(1) + ' GB'; return; }
      const t0 = performance.now(), dur = 1100;
      freeEl.classList.add('gain');
      const tick = now => {
        const p = Math.min(1, (now - t0) / dur);
        const e = 1 - Math.pow(1 - p, 3);
        freeEl.textContent = (from + (to - from) * e).toFixed(1) + ' GB';
        if (p < 1) requestAnimationFrame(tick);
        else setTimeout(() => freeEl.classList.remove('gain'), 1200);
      };
      requestAnimationFrame(tick);
    }

    purge.addEventListener('click', () => {
      const n = state.held.length;
      $('#confirm-q').textContent = `Delete ${n === 1 ? 'this item' : 'these ' + n + ' items'} for good? You can’t put ${n === 1 ? 'it' : 'them'} back after this.`;
      purge.hidden = true;
      confirm.hidden = false;
      $('#purge-no').focus();
    });
    $('#purge-no').addEventListener('click', () => { confirm.hidden = true; purge.hidden = false; purge.focus(); });
    $('#purge-yes').addEventListener('click', () => {
      const gb = heldGb();
      const before = state.free;
      state.deleted += gb;
      state.free = FREE + state.deleted;
      state.held = [];
      $$('li', holdList).forEach(li => li.classList.add('leaving'));
      setTimeout(() => holdList.replaceChildren(), still ? 0 : 340);
      paintHold();
      countTo(before, state.free);
      holdDone.textContent = `${gbText(gb)} is free again.`;
      $('#demo-reset').focus({ preventScroll: true });
    });
    $('#demo-reset').addEventListener('click', () => {
      state.held = []; state.deleted = 0; state.free = FREE;
      holdList.replaceChildren();
      holdDone.textContent = '';
      freeEl.textContent = FREE.toFixed(1) + ' GB';
      build();
      paintHold();
    });

    build();
    paintHold();
  })();

  /* ---------------- Fetch: search the example files ---------------- */
  (() => {
    const input = $('#fetch-q');
    const out = $('#results');
    if (!input || !out) return;

    const GROUPS = [
      ['app', 'Programs', 'var(--g-system)'],
      ['folder', 'Folders', 'var(--leftover)'],
      ['doc', 'Documents', 'var(--logs)'],
      ['pic', 'Pictures', 'var(--unused)'],
      ['code', 'Code', 'var(--cache)'],
    ];
    const FILES = [
      ['app', 'Notepad', 'Windows'], ['app', 'Visual Studio Code', 'Programs'], ['app', 'Discord', 'Programs'],
      ['app', 'Steam', 'Program Files (x86)'], ['app', 'OBS Studio', 'Program Files'], ['app', 'Spotify', 'Programs'],
      ['app', 'Calculator', 'Windows'], ['app', 'Paint', 'Windows'], ['app', 'Terminal', 'Windows'], ['app', 'Firefox', 'Program Files'],
      ['folder', 'Invoices 2026', 'D:\\Accounts'], ['folder', 'Screenshots', 'Pictures'], ['folder', 'Projects', 'C:\\Users\\you'],
      ['folder', 'Old photos', 'D:\\Backup'], ['folder', 'Notes', 'Documents'], ['folder', 'Steam', 'C:\\Program Files (x86)'],
      ['folder', 'Lecture slides', 'Documents\\College'],
      ['doc', 'invoice_march.pdf', 'Downloads'], ['doc', 'Invoice template.docx', 'Documents\\Work'],
      ['doc', 'Budget 2026.xlsx', 'Documents'], ['doc', 'Lease agreement.pdf', 'Documents\\Home'],
      ['doc', 'Meeting notes.docx', 'Desktop'], ['doc', 'Trip plan.pdf', 'Downloads'], ['doc', 'Tax receipts.pdf', 'Documents\\Home'],
      ['doc', 'Project report final v3.docx', 'Documents\\College'], ['doc', 'Week 4 slides.pptx', 'Downloads'],
      ['doc', 'Notes from the call.txt', 'Desktop'], ['doc', 'Resume.pdf', 'Documents'],
      ['pic', 'Screenshot 2026-12-02.png', 'Pictures\\Screenshots'], ['pic', 'Holiday beach.jpg', 'Pictures\\2025'],
      ['pic', 'Wallpaper aurora.jpg', 'Pictures'], ['pic', 'Profile photo.png', 'Pictures'],
      ['pic', 'Invoice scan.jpg', 'Downloads'], ['pic', 'Diagram draft.png', 'Desktop'], ['pic', 'Steam deck setup.jpg', 'Pictures'],
      ['code', 'app.js', 'Projects\\site'], ['code', 'index.html', 'Projects\\site'], ['code', 'styles.css', 'Projects\\site'],
      ['code', 'invoice_parser.py', 'Projects\\scripts'], ['code', 'notes.md', 'Projects\\site'], ['code', 'Cargo.toml', 'Projects\\tool'],
      ['code', 'main.rs', 'Projects\\tool\\src'],
    ];
    let filter = 'all';
    let typing = null;

    function render() {
      const q = input.value.trim().toLowerCase();
      out.replaceChildren();
      if (!q) {
        out.append(el('p', 'no-hit', 'Type a name, like invoice, notes or steam.'));
        return;
      }
      const hits = FILES
        .filter(([t, name]) => (filter === 'all' || t === filter) && name.toLowerCase().includes(q))
        .map(f => ({ f, starts: f[1].toLowerCase().startsWith(q) || f[1].toLowerCase().includes(' ' + q) }));
      if (!hits.length) {
        out.append(el('p', 'no-hit', `Nothing called “${input.value.trim()}” in the example files.`));
        return;
      }
      let shown = 0, i = 0;
      GROUPS.forEach(([t, title, color]) => {
        const g = hits.filter(h => h.f[0] === t).sort((a, b) => b.starts - a.starts);
        if (!g.length || shown >= 8) return;
        out.append(el('p', 'group', title));
        g.slice(0, Math.max(1, 8 - shown)).forEach(({ f: [type, name, where] }) => {
          const row = el('div', 'hit');
          row.style.setProperty('--i', i++);
          const ico = el('span', 'hit-ico' + (type === 'folder' ? ' folder' : ''));
          ico.style.setProperty('--ic', color);
          const n = el('span', 'hit-name');
          const at = name.toLowerCase().indexOf(q);
          n.append(name.slice(0, at), el('mark', null, name.slice(at, at + q.length)), name.slice(at + q.length));
          row.append(ico, n, el('span', 'hit-where', where));
          out.append(row);
          shown++;
        });
      });
    }

    function stopTyping() { if (typing) { clearInterval(typing); typing = null; } }

    input.addEventListener('input', () => { stopTyping(); render(); });
    input.addEventListener('focus', stopTyping);
    $$('.chip-f').forEach(b => b.addEventListener('click', () => {
      stopTyping();
      filter = b.dataset.f;
      $$('.chip-f').forEach(x => x.setAttribute('aria-pressed', x === b));
      render();
    }));

    render();
    // Type a first search once the section comes into view, until the visitor takes over.
    if ('IntersectionObserver' in window) {
      const io = new IntersectionObserver(([e]) => {
        if (!e.isIntersecting) return;
        io.disconnect();
        if (input.value || document.activeElement === input) return;
        if (still) { input.value = 'invoice'; render(); return; }
        const word = 'invoice';
        let n = 0;
        setTimeout(() => {
          typing = setInterval(() => {
            input.value = word.slice(0, ++n);
            render();
            if (n >= word.length) stopTyping();
          }, 110);
        }, 400);
      }, { threshold: 0.15 });
      io.observe(out);
    }
  })();

  /* ---------------- Screens: a tab list that swaps one screenshot ---------------- */
  (() => {
    const tabs = $$('.tabs [role="tab"]');
    const panel = $('#p-screen');
    const img = $('#screen-img');
    const say = $('#screen-say');
    if (!tabs.length || !img) return;

    window.addEventListener('load', () => {
      setTimeout(() => tabs.forEach(t => { const i = new Image(); i.src = t.dataset.src; }), 1500);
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

  /* ---------------- Get: the mark draws itself once ---------------- */
  (() => {
    const get = $('#get');
    if (!get || still || !('IntersectionObserver' in window)) return;
    get.classList.add('armed');
    const io = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      io.disconnect();
      get.classList.add('drawn');
      get.classList.remove('armed');
    }, { threshold: 0.4 });
    io.observe(get);
  })();
})();

/* Theme switch: flips between light and dark and remembers the choice. */
(() => {
  const btn = document.getElementById('theme-btn');
  if (!btn) return;
  const root = document.documentElement;
  const current = () => root.dataset.theme || (matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark');
  const say = () => btn.setAttribute('aria-label', current() === 'light' ? 'Switch to dark' : 'Switch to light');
  say();
  btn.addEventListener('click', () => {
    const next = current() === 'light' ? 'dark' : 'light';
    root.dataset.theme = next;
    try { localStorage.setItem('begone-theme', next); } catch (e) {}
    const meta = document.querySelectorAll('meta[name="theme-color"]');
    meta.forEach((m) => m.setAttribute('content', next === 'light' ? '#f5efe3' : '#0a0c0a'));
    say();
  });
})();

/* Downloads: the button links straight to the newest installer
   (releases/latest/download/Begone-setup.exe), so it works without GitHub's
   API. The API only adds the version and the download count, and its answer is
   kept for 30 minutes, since GitHub allows 60 lookups an hour per visitor. */
(() => {
  const btn = document.getElementById('dl-btn');
  if (!btn) return;
  const show = (d) => {
    if (d.tag) document.getElementById('dl-ver').textContent = d.tag;
    if (d.total > 0) {
      document.getElementById('dl-n').textContent = d.total.toLocaleString();
      document.getElementById('dl-count').hidden = false;
    }
  };
  const KEY = 'begone-downloads';
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) || 'null');
    if (saved && Date.now() - saved.at < 30 * 60 * 1000) { show(saved); return; }
    if (saved) show(saved);
  } catch (e) { /* storage off: just ask */ }
  if (!window.fetch) return;
  fetch('https://api.github.com/repos/Rohith-Subramanian-Nithyadevi/Begone/releases?per_page=100')
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((releases) => {
      // Each download counted once: the versioned installer and the zip (the
      // fixed-name installer copy is counted too, as it's a separate download).
      const apps = (r) => (r.assets || []).filter((a) => /(setup\.exe|\.zip)$/i.test(a.name));
      const total = releases.reduce((n, r) => n + apps(r).reduce((m, a) => m + (a.download_count || 0), 0), 0);
      const latest = releases.find((r) => !r.draft && !r.prerelease && apps(r).length);
      const d = { at: Date.now(), tag: latest ? latest.tag_name : '', total };
      try { localStorage.setItem(KEY, JSON.stringify(d)); } catch (e) { /* fine */ }
      show(d);
    })
    .catch(() => { /* offline or rate-limited: the button still downloads */ });
})();

/* Feedback: stars and a review, sent as a GitHub issue marked feedback. */
(() => {
  const form = document.getElementById('fb');
  if (!form) return;
  const text = document.getElementById('fb-text');
  const send = document.getElementById('fb-send');
  const stars = () => Number((form.querySelector('input[name="stars"]:checked') || {}).value || 0);
  const update = () => { send.disabled = !stars(); };
  form.addEventListener('change', update);
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    const n = stars();
    if (!n) return;
    const review = text.value.trim();
    const title = `Feedback: ${'★'.repeat(n)}${'☆'.repeat(5 - n)}${review ? ' ' + review.split('\n')[0].slice(0, 60) : ''}`;
    const body = `**Rating:** ${n} of 5\n\n${review || '(no review written)'}\n\n_Sent from the Begone website._`;
    const url = 'https://github.com/Rohith-Subramanian-Nithyadevi/Begone/issues/new'
      + '?labels=feedback&title=' + encodeURIComponent(title) + '&body=' + encodeURIComponent(body);
    window.open(url, '_blank', 'noopener');
    document.getElementById('fb-note').textContent = 'Opened on GitHub. Press Submit there to post it. Thank you!';
  });
})();

/* Try it: let the holding area sit just under the pinned drive bar. */
(() => {
  const top = document.getElementById('demo-top');
  const demo = document.getElementById('demo');
  if (!top || !demo || !window.ResizeObserver) return;
  new ResizeObserver(() => demo.style.setProperty('--demo-top', top.offsetHeight + 'px')).observe(top);
})();

/* Star count beside "Star on GitHub". */
(() => {
  const n = document.getElementById('star-n');
  if (!n || !window.fetch) return;
  fetch('https://api.github.com/repos/Rohith-Subramanian-Nithyadevi/Begone')
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((repo) => {
      if (repo.stargazers_count > 0) { n.textContent = repo.stargazers_count.toLocaleString(); n.hidden = false; }
    })
    .catch(() => {});
})();
