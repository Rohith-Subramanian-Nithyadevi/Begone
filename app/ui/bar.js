// Fetch bar: a frosted pill with four round buttons. Type to find files,
// folders and apps, grouped by kind; Enter opens, Ctrl+Enter shows it in its
// folder, Tab moves between kinds, Esc puts the bar away.
"use strict";

(() => {
  const tauri = window.__TAURI__;
  const inApp = Boolean(tauri && tauri.core);
  const $ = (id) => document.getElementById(id);
  const call = async (name, args = {}) => {
    if (!inApp) return demo[name] ? demo[name](args) : null;
    try { return await tauri.core.invoke(name, args); } catch (e) { throw new Error(typeof e === "string" ? e : (e && e.message) || String(e)); }
  };
  const listen = (name, cb) => (inApp && tauri.event ? tauri.event.listen(name, cb) : Promise.resolve());
  const log = (message) => { if (inApp) tauri.core.invoke("log_event", { message }).catch(() => {}); };
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const frame = () => new Promise((r) => requestAnimationFrame(() => r()));
  window.addEventListener("error", (e) => log(`bar error: ${e.message} at ${e.filename}:${e.lineno}`));

  // In a browser (no app), a little sample data so the bar can be looked at.
  const now = Math.floor(Date.now() / 1000);
  const demo = {
    bar_info: () => ({ shortcut: "Ctrl+Alt+Space", onDesktop: true, copilotKey: false, zoom: 1 }),
    search_status: () => ({ state: "ready", files: 1204332, live: true }),
    search_query: ({ query, kind }) => {
      const hits = [
        { name: `${query} notes.txt`, path: `C:\\Users\\you\\Documents\\${query} notes.txt`, folder: "C:\\Users\\you\\Documents", dir: false, kind: "document", modified: now - 3600 },
        { name: `${query} plan.docx`, path: `C:\\Users\\you\\Documents\\Work\\${query} plan.docx`, folder: "C:\\Users\\you\\Documents\\Work", dir: false, kind: "document", modified: now - 86400 * 3 },
        { name: `${query}`, path: `D:\\Projects\\${query}`, folder: "D:\\Projects", dir: true, kind: "folder" },
        { name: `${query}-icon.png`, path: `D:\\Projects\\${query}\\${query}-icon.png`, folder: `D:\\Projects\\${query}`, dir: false, kind: "picture", modified: now - 86400 * 40 },
        { name: `${query}.rs`, path: `D:\\Projects\\${query}\\src\\${query}.rs`, folder: `D:\\Projects\\${query}\\src`, dir: false, kind: "code", modified: now - 86400 },
      ].filter((h) => kind === "all" || KIND_BY_KEY[kind].hit === h.kind);
      return { query, total: hits.length, micros: 2100, apps: kind === "all" ? [{ name: "Notepad", id: "notepad" }, { name: "Notepad++", id: "npp" }] : [], hits };
    },
    bar_fit: () => ({ up: false, room: 600 }),
  };

  // The kinds, in the order the results show them: apps first, then documents.
  const KINDS = [
    { key: "apps", label: "Apps", limit: 4 },
    { key: "documents", label: "Documents", hit: "document", query: "documents", limit: 5 },
    { key: "folders", label: "Folders", hit: "folder", query: "folders", limit: 4 },
    { key: "pictures", label: "Pictures", hit: "picture", query: "pictures", limit: 3 },
    { key: "media", label: "Music and video", hit: "media", query: "media", limit: 3 },
    { key: "code", label: "Code", hit: "code", query: "code", limit: 3 },
    { key: "programs", label: "Programs", hit: "program", query: "programs", limit: 3 },
    { key: "archives", label: "Archives", hit: "archive", limit: 3 },
    { key: "other", label: "Other files", hit: "file", limit: 3 },
  ];
  const KIND_BY_KEY = Object.fromEntries(KINDS.map((k) => [k.key, k]));
  const KIND_BY_HIT = Object.fromEntries(KINDS.filter((k) => k.hit).map((k) => [k.hit, k]));
  const SHOWN_ONE_KIND = 60;

  // Small white drawings for the result tiles; static markup, no user text.
  const TILE = {
    document: '<path d="M6 3h5l3 3v11H6z"/><path d="M11 3v3h3M8.5 10.5h3M8.5 13h3"/>',
    folder: '<path d="M3 6.5c0-.8.6-1.5 1.4-1.5h3.3l1.5 1.6h6.4c.8 0 1.4.6 1.4 1.4v6.6c0 .8-.6 1.4-1.4 1.4H4.4c-.8 0-1.4-.6-1.4-1.4z"/>',
    picture: '<rect x="3.5" y="4.5" width="13" height="11" rx="2"/><path d="M5.5 13.5l3.5-4 2.5 3 1.5-1.5 2 2.5"/>',
    media: '<path d="M8 6.5v7l6-3.5z"/>',
    code: '<path d="M8 6l-4 4 4 4M12 6l4 4-4 4"/>',
    program: '<rect x="3.5" y="4.5" width="13" height="11" rx="2"/><path d="M3.5 8h13"/>',
    archive: '<rect x="4" y="4" width="12" height="12" rx="2"/><path d="M10 4v6M9 6h2M9 8h2"/>',
    file: '<path d="M6 3h5l3 3v11H6z"/><path d="M11 3v3h3"/>',
  };

  const st = {
    filter: null, groups: [], rows: [], sel: 0, seq: 0, present: [], total: 0,
    info: null, status: null, menu: false, shot: false,
    win: { x: 0, y: 0 }, zoom: 1, room: 600, backdrop: null, mode: "hidden", opens: 0,
  };

  const shell = $("shell");
  const q = $("q");
  const body = $("body");
  const chips = $("chips");
  const list = $("list");
  const foot = $("foot");
  const menu = $("menu");
  const more = $("more");
  const tag = $("tag");
  const orbs = [...document.querySelectorAll(".orb[data-kind]")];

  function el(tag, attrs, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v == null || v === false) continue;
      if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
      else e.setAttribute(k, v === true ? "" : v);
    }
    for (const k of kids.flat()) if (k != null) e.append(k);
    return e;
  }

  function marked(name, text) {
    const i = name.toLowerCase().indexOf(text.toLowerCase());
    if (!text || i < 0) return [name];
    return [name.slice(0, i), el("mark", {}, name.slice(i, i + text.length)), name.slice(i + text.length)];
  }

  function keysHint() {
    const s = st.info && st.info.shortcut;
    $("keys").replaceChildren(...(s ? s.split("+").map((k) => el("kbd", {}, k)) : []));
  }

  // Where a node sits in the page, ignoring the open and close motion.
  function at(node) {
    let x = 0;
    let y = 0;
    for (let n = node; n; n = n.offsetParent) { x += n.offsetLeft; y += n.offsetTop; }
    return { x, y };
  }

  // ---------- glass: the blurred screen behind, lined up with the screen

  const BLEED = 90; // how far .frost reaches past its piece (see bar.css)

  async function useBackdrop(b) {
    if (!b || !b.url) return;
    const img = new Image();
    img.src = b.url;
    try { await img.decode(); } catch { return; }
    st.backdrop = b;
    document.documentElement.style.setProperty("--frost", `url("${b.url}")`);
    for (const f of document.querySelectorAll(".frost")) f.style.backgroundImage = "var(--frost)";
    document.body.classList.toggle("light", Boolean(b.light));
    document.body.classList.toggle("dark", !b.light);
  }

  function paintGlass() {
    const b = st.backdrop;
    document.body.classList.toggle("no-frost", !b);
    if (!b) return;
    const z = st.zoom || 1;
    for (const g of document.querySelectorAll(".glass")) {
      const f = g.querySelector(":scope > .frost");
      if (!f) continue;
      const p = at(g);
      f.style.backgroundSize = `${b.w / z}px ${b.h / z}px`;
      f.style.backgroundPosition = `${(b.x - st.win.x) / z - p.x + BLEED}px ${(b.y - st.win.y) / z - p.y + BLEED}px`;
    }
  }

  // ---------- size: the window grows to fit what the bar shows

  // The list gets shorter when the screen has less room than the bar wants.
  const LIST_MOST = 392;
  function fitList(room) {
    list.style.maxHeight = "";
    const other = shell.offsetHeight - list.offsetHeight;
    const cap = Math.max(120, Math.floor(room - other));
    if (cap < LIST_MOST) list.style.maxHeight = `${cap}px`;
  }

  async function fit(again) {
    const open = !body.hidden;
    if (open) fitList(st.room);
    const height = open ? Math.ceil(shell.offsetHeight) : 96;
    try {
      const r = await call("bar_fit", { height });
      if (r) {
        document.body.classList.toggle("up", Boolean(r.up) && open);
        const room = r.room || 600;
        const changed = Math.abs(room - st.room) > 1;
        st.room = room;
        if (open && !again && (changed || height > room + 1)) return fit(true);
      }
    } catch { /* window sizing is best-effort */ }
    shape();
    paintGlass();
  }

  // ---------- shape: Windows draws only the glass pieces and their shadows

  // The shape is exactly the glass: Windows shows nothing around it.
  const GROW = { side: 0, top: 0, bottom: 0 };
  let lastShape = "";
  function piece(node) {
    const p = at(node);
    const h = node.offsetHeight + GROW.top + GROW.bottom;
    const r = (parseFloat(getComputedStyle(node).borderTopLeftRadius) || 0) + GROW.side;
    return { x: p.x - GROW.side, y: p.y - GROW.top, w: node.offsetWidth + 2 * GROW.side, h, r: Math.min(r, h / 2) };
  }
  function shape() {
    if (!inApp) return;
    const pieces = [piece($("card"))];
    if (body.hidden) for (const o of document.querySelectorAll(".orb")) pieces.push(piece(o));
    const key = JSON.stringify(pieces);
    if (key === lastShape) return;
    lastShape = key;
    call("bar_shape", { pieces }).catch(() => { lastShape = ""; });
  }
  if (window.ResizeObserver) new ResizeObserver(() => { shape(); paintGlass(); }).observe(shell);
  window.addEventListener("resize", () => { shape(); paintGlass(); });

  function showBody(on) {
    const was = !body.hidden;
    body.hidden = !on;
    document.body.classList.toggle("open", on);
    if (on && !was) {
      body.classList.add("fresh");
      setTimeout(() => body.classList.remove("fresh"), 260);
    }
    fit();
  }

  // ---------- kinds: chips, the round buttons, and the tag in the pill

  function setFilter(key) {
    st.filter = key && KIND_BY_KEY[key] ? key : null;
    const k = st.filter && KIND_BY_KEY[st.filter];
    tag.hidden = !k;
    tag.textContent = k ? k.label : "";
    q.placeholder = k ? `Fetch ${k.label.toLowerCase()}` : "Fetch a file, folder or app";
    for (const o of orbs) o.setAttribute("aria-pressed", String(o.dataset.kind === st.filter));
    if (q.value.trim()) run(); else showBody(false);
    q.focus();
  }

  function chipKeys() {
    const keys = [null, ...st.present];
    if (st.filter && !keys.includes(st.filter)) keys.push(st.filter);
    return keys;
  }

  // ---------- search

  let timer = 0;
  q.addEventListener("input", () => {
    document.body.classList.toggle("typing", q.value.length > 0);
    clearTimeout(timer);
    timer = setTimeout(run, 30);
  });

  async function run() {
    const text = q.value.trim();
    const seq = ++st.seq;
    closeMenu(false);
    if (!text) { st.rows = []; st.groups = []; render(); showBody(false); return null; }
    const k = st.filter && KIND_BY_KEY[st.filter];
    const kind = (k && k.query) || "all";
    try {
      const r = await call("search_query", { query: text, kind });
      if (seq !== st.seq) return null;
      if (kind === "all") {
        const seen = new Set(r.hits.map((h) => h.kind));
        st.present = KINDS.filter((x) => (x.key === "apps" ? r.apps.length > 0 : seen.has(x.hit))).map((x) => x.key);
      }
      group(r);
      render();
      showBody(true);
      return r;
    } catch (e) {
      st.rows = [];
      st.groups = [];
      render();
      foot.textContent = e.message;
      showBody(true);
    }
    return null;
  }

  function group(r) {
    const app = (a) => ({ app: true, name: a.name, id: a.id, kind: "app" });
    const groups = [];
    const f = st.filter;
    if (!f) {
      if (r.apps.length) groups.push({ kind: KIND_BY_KEY.apps, items: r.apps.slice(0, KIND_BY_KEY.apps.limit).map(app) });
      for (const k of KINDS) {
        if (!k.hit) continue;
        const items = r.hits.filter((h) => h.kind === k.hit).slice(0, k.limit);
        if (items.length) groups.push({ kind: k, items });
      }
    } else if (f === "apps") {
      groups.push({ kind: KIND_BY_KEY.apps, items: r.apps.slice(0, SHOWN_ONE_KIND).map(app) });
    } else {
      const k = KIND_BY_KEY[f];
      groups.push({ kind: k, items: r.hits.filter((h) => h.kind === k.hit).slice(0, SHOWN_ONE_KIND) });
    }
    st.groups = groups.filter((g) => g.items.length);
    st.rows = st.groups.flatMap((g) => g.items);
    st.total = f === "apps" ? r.apps.length : r.total + (f ? 0 : r.apps.length);
    st.sel = 0;
  }

  function when(sec) {
    if (!sec) return "";
    const d = new Date(sec * 1000);
    const today = new Date();
    const start = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
    const day = 86400000;
    if (d.getTime() >= start) return d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    if (d.getTime() >= start - day) return "Yesterday";
    if (d.getTime() >= start - 6 * day) return d.toLocaleDateString([], { weekday: "long" });
    if (d.getFullYear() === today.getFullYear()) return d.toLocaleDateString([], { day: "numeric", month: "short" });
    return d.toLocaleDateString([], { day: "numeric", month: "short", year: "numeric" });
  }

  // File types that get their own tile: a colour and a short mark, by extension.
  const MD_MARK = '<svg viewBox="0 0 20 20"><path d="M3 13.5v-7l3 3.5 3-3.5v7"/><path d="M14 6.5v7M11.5 11l2.5 2.5 2.5-2.5"/></svg>';
  const TYPE = {
    pdf: { c: "pdf", t: "PDF" },
    doc: { c: "word", t: "W", big: true }, docx: { c: "word", t: "W", big: true }, odt: { c: "word", t: "W", big: true }, rtf: { c: "word", t: "RTF" }, pages: { c: "word", t: "W", big: true },
    xls: { c: "excel", t: "X", big: true }, xlsx: { c: "excel", t: "X", big: true }, ods: { c: "excel", t: "X", big: true }, numbers: { c: "excel", t: "X", big: true }, csv: { c: "excel", t: "CSV" },
    ppt: { c: "slides", t: "P", big: true }, pptx: { c: "slides", t: "P", big: true }, odp: { c: "slides", t: "P", big: true }, key: { c: "slides", t: "P", big: true },
    md: { c: "md", svg: MD_MARK },
    txt: { c: "text", t: "TXT" },
    epub: { c: "book", t: "EPUB", small: true },
    js: { c: "js", t: "JS" }, jsx: { c: "js", t: "JSX" }, ts: { c: "ts", t: "TS" }, tsx: { c: "ts", t: "TSX" },
    py: { c: "py", t: "PY" }, ipynb: { c: "py", t: "IPY" }, rs: { c: "rs", t: "RS" }, go: { c: "go", t: "GO" },
    java: { c: "java", t: "JAVA", small: true }, kt: { c: "java", t: "KT" }, c: { c: "cpp", t: "C" }, h: { c: "cpp", t: "H" }, cpp: { c: "cpp", t: "C++" }, hpp: { c: "cpp", t: "H++" }, cs: { c: "cs", t: "C#" },
    html: { c: "html", t: "HTML", small: true }, css: { c: "css", t: "CSS" }, json: { c: "data", t: "{ }" }, toml: { c: "data", t: "TOML", small: true }, yaml: { c: "data", t: "YML" }, yml: { c: "data", t: "YML" },
    sql: { c: "data", t: "SQL" }, sh: { c: "shell", t: "SH" }, ps1: { c: "shell", t: "PS" }, bat: { c: "shell", t: "BAT" }, cmd: { c: "shell", t: "CMD" }, swift: { c: "swift", t: "SW" },
  };
  const extOf = (name) => { const i = name.lastIndexOf("."); return i > 0 ? name.slice(i + 1).toLowerCase() : ""; };

  // Apps' own icons: asked for once each, kept for as long as the bar runs.
  // Until one arrives the tile shows the app's first letter.
  const icons = new Map();
  const asking = new Set();
  function iconImg(url) {
    const img = el("img", { alt: "", draggable: "false", decoding: "async" });
    img.src = url;
    return img;
  }
  async function fetchIcons() {
    const want = [...new Set(st.rows.filter((r) => r.app && !icons.has(r.id) && !asking.has(r.id)).map((r) => r.id))];
    if (!want.length || !inApp) return;
    for (const id of want) asking.add(id);
    let got = {};
    try { got = (await call("app_icons", { ids: want })) || {}; } catch { /* letters stay */ }
    for (const id of want) { asking.delete(id); icons.set(id, got[id] || null); }
    for (const t of list.querySelectorAll(".tile[data-app]")) {
      const url = icons.get(t.dataset.app);
      if (url && !t.classList.contains("has-icon")) { t.replaceChildren(iconImg(url)); t.classList.add("has-icon", "fresh"); }
    }
  }

  function tile(row) {
    if (row.app) {
      const url = icons.get(row.id);
      const t = el("span", { class: `tile t-app${url ? " has-icon" : ""}`, "aria-hidden": "true", "data-app": row.id });
      if (url) t.append(iconImg(url));
      else t.textContent = row.name.slice(0, 1).toUpperCase();
      return t;
    }
    const type = !row.dir && TYPE[extOf(row.name)];
    if (type) {
      const t = el("span", { class: `tile ft ft-${type.c}`, "aria-hidden": "true" });
      if (type.svg) t.innerHTML = type.svg;
      else t.append(el("span", { class: type.big ? "mk big" : type.small ? "mk small" : "mk" }, type.t));
      return t;
    }
    const t = el("span", { class: `tile t-${row.kind || "file"}`, "aria-hidden": "true" });
    t.innerHTML = `<svg viewBox="0 0 20 20">${TILE[row.kind] || TILE.file}</svg>`;
    return t;
  }

  function render() {
    const text = q.value.trim();
    chips.replaceChildren(...chipKeys().map((key) => {
      const k = key && KIND_BY_KEY[key];
      return el("button", {
        type: "button", class: "chip", role: "tab", "aria-selected": String(st.filter === key), tabindex: "-1",
        onclick: () => setFilter(key),
      }, k ? k.label : "All");
    }));
    let i = 0;
    const nodes = [];
    for (const g of st.groups) {
      if (!st.filter) nodes.push(el("h3", { class: "grp" }, g.kind.label));
      for (const row of g.items) {
        const n = i++;
        nodes.push(el("div", {
          class: "item", role: "option", id: `row-${n}`, "aria-selected": String(n === st.sel),
          onmousemove: () => { if (st.sel !== n) { st.sel = n; mark(); } },
          onclick: (e) => openRow(row, e.ctrlKey),
        },
        tile(row),
        el("span", { class: "txt" },
          el("span", { class: "nm" }, ...marked(row.name, text)),
          el("span", { class: "sub" }, el("bdi", {}, row.app ? "App" : row.folder))),
        el("span", { class: "when" }, row.app ? "" : when(row.modified))));
      }
    }
    list.replaceChildren(...nodes);
    fetchIcons();
    const s = st.status;
    const k = st.filter && KIND_BY_KEY[st.filter];
    if (!st.rows.length) {
      foot.replaceChildren(s && s.state === "building"
        ? "Still reading your drives. Results show up as each one is read."
        : k ? `No ${k.label.toLowerCase()} called “${text}”. Try All, or fewer letters.`
          : `Nothing called “${text}”. Try fewer letters, or another part of the name.`);
    } else if (s && s.state === "building") {
      foot.textContent = "Still reading your drives, so more may turn up.";
    } else {
      foot.replaceChildren(
        "Enter opens. Ctrl+Enter shows it in its folder. Tab moves between kinds. ",
        st.total > st.rows.length ? el("button", { type: "button", onclick: () => call("bar_open_main", { view: "fetch" }) }, `See all ${st.total.toLocaleString()} in Begone`) : null);
    }
  }

  function mark() {
    for (const r of list.querySelectorAll(".item")) r.setAttribute("aria-selected", String(r.id === `row-${st.sel}`));
    const r = $(`row-${st.sel}`);
    if (r) r.scrollIntoView({ block: "nearest" });
  }

  async function openRow(row, inFolder) {
    try {
      if (row.app) await call("open_app", { id: row.id });
      else if (inFolder) await call("show_in_explorer", { path: row.path });
      else await call("open_path", { path: row.path });
      putAway(true);
    } catch (e) {
      foot.textContent = e.message;
    }
  }

  function clearQuery() {
    q.value = "";
    document.body.classList.remove("typing");
    st.rows = [];
    st.groups = [];
    render();
  }

  // Esc, an opened result, or the menu: the pop-up goes away; the bar on the
  // desktop just folds its results.
  function putAway(clear) {
    if (clear) clearQuery();
    closeMenu(false);
    if (st.mode === "rest") {
      showBody(false);
      q.blur();
      return;
    }
    call("bar_dismiss").catch(() => {});
  }

  q.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); st.sel = Math.min(st.rows.length - 1, st.sel + 1); mark(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); st.sel = Math.max(0, st.sel - 1); mark(); }
    else if (e.key === "Enter") { e.preventDefault(); const row = st.rows[st.sel]; if (row) openRow(row, e.ctrlKey); }
    else if (e.key === "Tab" && !body.hidden && !st.menu) {
      e.preventDefault();
      const keys = chipKeys();
      const i = keys.indexOf(st.filter);
      setFilter(keys[(i + (e.shiftKey ? -1 : 1) + keys.length) % keys.length]);
    }
    else if (e.key === "Backspace" && !q.value && st.filter) { e.preventDefault(); setFilter(null); }
    else if (e.key === "Escape") {
      e.preventDefault();
      if (st.menu) closeMenu(true);
      else if (q.value) { clearQuery(); run(); }
      else if (st.filter) setFilter(null);
      else putAway(false);
    }
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && document.activeElement !== q) {
      e.preventDefault();
      if (st.menu) closeMenu(true); else putAway(false);
    }
  });

  tag.addEventListener("click", () => setFilter(null));
  for (const o of orbs) o.addEventListener("click", () => setFilter(st.filter === o.dataset.kind ? null : o.dataset.kind));

  // ---------- menu

  function openMenu() {
    st.menu = true;
    more.setAttribute("aria-expanded", "true");
    chips.hidden = true;
    list.hidden = true;
    foot.hidden = true;
    menu.hidden = false;
    $("menu-desktop").textContent = st.info && st.info.onDesktop ? "Remove from my desktop" : "Keep on my desktop";
    showBody(true);
    menu.querySelector("button").focus();
  }
  function closeMenu(refit) {
    if (!st.menu) return;
    st.menu = false;
    more.setAttribute("aria-expanded", "false");
    menu.hidden = true;
    chips.hidden = false;
    list.hidden = false;
    foot.hidden = false;
    if (refit) { if (!st.rows.length) showBody(false); else fit(); q.focus(); }
  }
  more.addEventListener("click", () => (st.menu ? closeMenu(true) : openMenu()));
  menu.addEventListener("click", async (e) => {
    const b = e.target.closest("button");
    const act = b && b.dataset.act;
    if (!act) return;
    if (act === "bigger" || act === "smaller") { await zoomBy(act === "bigger" ? 0.1 : -0.1); return; }
    closeMenu(true);
    if (act === "open") call("bar_open_main", { view: null });
    else if (act === "settings") call("bar_open_main", { view: "settings" });
    else if (act === "quit") call("quit");
    else if (act === "desktop") {
      const on = !(st.info && st.info.onDesktop);
      try {
        st.info = await call("bar_set", { settings: { ...st.info, onDesktop: on } });
      } catch (err) { foot.textContent = err.message; showBody(true); }
    }
  });

  // ---------- size and width

  let zooming = false;
  async function zoomBy(step) {
    if (zooming || !inApp) return;
    zooming = true;
    try { st.zoom = await call("bar_zoom", { zoom: (st.zoom || 1) + step }); } catch { /* keep the old size */ }
    await frame();
    await fit();
    zooming = false;
  }
  window.addEventListener("wheel", (e) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    zoomBy(e.deltaY < 0 ? 0.05 : -0.05);
  }, { passive: false });

  for (const edge of document.querySelectorAll(".edge")) {
    edge.addEventListener("pointerdown", async (e) => {
      if (!inApp || e.button !== 0) return;
      e.preventDefault();
      edge.setPointerCapture(e.pointerId);
      await call("bar_edge_start", { fromLeft: edge.dataset.edge === "left" }).catch(() => {});
      let busy = false;
      let again = false;
      const follow = async () => {
        if (busy) { again = true; return; }
        busy = true;
        await call("bar_edge_move").catch(() => {});
        busy = false;
        if (again) { again = false; follow(); }
      };
      edge.onpointermove = follow;
      edge.onpointerup = edge.onpointercancel = () => {
        edge.onpointermove = null;
        edge.onpointerup = null;
        edge.onpointercancel = null;
        follow();
      };
    });
  }

  // ---------- opening and closing, led by Begone

  function enter() {
    if (document.body.classList.contains("in")) return;
    frame().then(() => {
      document.body.classList.add("in");
      if (st.mode === "pop") { q.focus(); q.select(); }
    });
  }

  function reset() {
    closeMenu(false);
    if (st.mode === "pop") {
      clearQuery();
      st.filter = null;
      tag.hidden = true;
      q.placeholder = "Fetch a file, folder or app";
      for (const o of orbs) o.setAttribute("aria-pressed", "false");
    }
    showBody(false);
  }

  let outGen = 0;
  listen("bar-out", async (e) => {
    const gen = e.payload;
    outGen = gen;
    closeMenu(false);
    document.body.classList.remove("in");
    await Promise.race([
      new Promise((r) => shell.addEventListener("transitionend", function done(ev) {
        if (ev.target === shell && ev.propertyName === "opacity") { shell.removeEventListener("transitionend", done); r(); }
      })),
      wait(200),
    ]);
    // Let the faded frame reach the screen before the window goes.
    await frame();
    await frame();
    if (outGen !== gen) return;
    call("bar_out_done", { gen }).catch(() => {});
    reset();
  });

  listen("bar-in", async (e) => {
    const a = e.payload;
    outGen = 0;
    st.mode = a.mode;
    st.win = { x: a.x, y: a.y };
    document.body.classList.add("snap");
    document.body.classList.remove("in");
    document.body.classList.toggle("rest-mode", a.mode === "rest");
    void shell.offsetWidth;
    document.body.classList.remove("snap");
    if (a.backdrop) await useBackdrop(a.backdrop);
    paintGlass();
    shape();
    const shown = await call("bar_in_ready", { gen: a.gen }).catch(() => false);
    if (shown) enter();
    if (a.mode === "pop") {
      st.opens += 1;
      await refresh();
      if (st.info && st.info.autoscan && !st.shot) autoscan(a.by);
    }
  });
  listen("bar-shown", (e) => {
    if (e.payload) st.mode = e.payload;
    enter();
  });
  listen("bar-rest", () => {
    closeMenu(false);
    showBody(false);
    document.body.classList.remove("up");
    q.blur();
  });
  listen("bar-moved", (e) => {
    const [x, y] = e.payload || [0, 0];
    st.win = { x, y };
    paintGlass();
  });
  listen("bar-backdrop", async (e) => {
    await useBackdrop(e.payload);
    paintGlass();
  });
  window.addEventListener("focus", () => {
    q.focus();
    if (q.value.trim() && body.hidden) run();
  });

  async function refresh() {
    try {
      st.info = await call("bar_info");
      if (st.info && st.info.zoom) st.zoom = st.info.zoom;
      keysHint();
    } catch { /* keep the last one */ }
    try { st.status = await call("search_status"); } catch { /* fine */ }
  }

  // CI only: search once, then take pictures of the bar and of the screen,
  // all while this first opening lasts.
  async function autoscan(by) {
    st.shot = true;
    log(`bar summoned by ${by}`);
    for (let i = 0; i < 40; i++) {
      const s = await call("search_status").catch(() => null);
      if (s && s.state === "ready") break;
      await wait(500);
    }
    q.value = "notepad";
    document.body.classList.add("typing");
    const r = await run();
    log(`bar fetch ${r ? r.hits.length + r.apps.length : 0} hits`);
    for (let i = 0; i < 12 && st.rows.some((x) => x.app && !icons.has(x.id)); i++) await wait(100);
    await wait(500);
    const apps = st.rows.filter((x) => x.app);
    log(`bar icons ${apps.filter((x) => icons.get(x.id)).length} of ${apps.length}`);
    await call("capture", { name: "bar" }).catch(() => {});
    q.value = "readme";
    await run();
    log(`bar types ${[...new Set(st.rows.filter((x) => !x.app && !x.dir).map((x) => extOf(x.name)))].join(" ")}`);
    await wait(500);
    await call("capture", { name: "bar-types" }).catch(() => {});
    q.value = "notepad";
    await run();
    await wait(300);
    await wait(300);
    await call("bar_screen", { name: "bar-desktop" }).catch(() => {});
    clearQuery();
    showBody(false);
    await wait(600);
    await call("bar_screen", { name: "bar-pill" }).catch(() => {});
    await wait(400);
    log("bar shots done");
  }

  // Start: catch up with whatever Begone did before this page listened.
  (async () => {
    await refresh();
    if (!inApp) {
      st.mode = "pop";
      document.body.classList.add("in");
      return;
    }
    const s = await call("bar_state").catch(() => null);
    if (!s) return;
    st.zoom = s.zoom || st.zoom;
    st.win = { x: s.x, y: s.y };
    st.mode = s.mode;
    document.body.classList.toggle("rest-mode", s.mode === "rest");
    if (s.backdrop) await useBackdrop(s.backdrop);
    paintGlass();
    shape();
    if (s.shown) enter();
  })();
})();
