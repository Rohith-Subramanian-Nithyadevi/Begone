// Fetch bar: the pill on the desktop. Type to find files, folders and apps;
// Enter opens, Ctrl+Enter shows it in its folder, Esc puts the bar away.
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
  window.addEventListener("error", (e) => log(`bar error: ${e.message} at ${e.filename}:${e.lineno}`));

  // In a browser (no app), a little sample data so the bar can be looked at.
  const demo = {
    bar_info: () => ({ shortcut: "Ctrl+Alt+Space", onDesktop: true, copilotKey: false }),
    search_status: () => ({ state: "ready", files: 1204332, live: true }),
    search_query: ({ query }) => ({
      query, total: 3, micros: 2100,
      apps: /no/i.test(query) ? [{ name: "Notepad", id: "notepad" }] : [],
      hits: [
        { name: `${query} notes.txt`, path: `C:\\Users\\you\\Documents\\${query} notes.txt`, folder: "C:\\Users\\you\\Documents", dir: false, kind: "document" },
        { name: `${query}`, path: `D:\\Projects\\${query}`, folder: "D:\\Projects", dir: true, kind: "folder" },
      ],
    }),
    bar_fit: () => false,
  };

  const KIND_MARK = { folder: "▰", document: "≡", picture: "◩", media: "▶", program: "◆", code: "{}", file: "·" };
  const st = { rows: [], sel: 0, seq: 0, info: null, status: null, menu: false, shot: false };

  const q = $("q");
  const drop = $("drop");
  const results = $("results");
  const status = $("status");
  const menu = $("menu");
  const more = $("more");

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

  // ---------- size: the window grows to fit what the bar shows

  async function fit() {
    const open = !drop.hidden;
    const height = open ? Math.ceil($("shell").getBoundingClientRect().height) : 84;
    try {
      const up = await call("bar_fit", { height });
      $("shell").classList.toggle("up", Boolean(up) && open);
    } catch { /* window sizing is best-effort */ }
    shape();
  }

  // ---------- shape: Windows draws only the pill and the results, nothing
  // of the rectangle around them.

  let lastShape = "";
  function piece(node) {
    const r = parseFloat(getComputedStyle(node).borderTopLeftRadius) || 0;
    return { x: node.offsetLeft, y: node.offsetTop, w: node.offsetWidth, h: node.offsetHeight, r: Math.min(r, node.offsetHeight / 2) };
  }
  function shape() {
    if (!inApp) return;
    const pieces = [piece($("pill"))];
    if (!drop.hidden) pieces.push(piece(drop));
    const key = JSON.stringify(pieces);
    if (key === lastShape) return;
    lastShape = key;
    call("bar_shape", { pieces }).catch(() => { lastShape = ""; });
  }
  if (window.ResizeObserver) new ResizeObserver(() => shape()).observe($("shell"));
  window.addEventListener("resize", () => shape());

  function showDrop(on) {
    drop.hidden = !on;
    fit();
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
    closeMenu();
    if (!text) { st.rows = []; render(); showDrop(false); return; }
    try {
      const r = await call("search_query", { query: text, kind: "all" });
      if (seq !== st.seq) return;
      st.rows = [
        ...r.apps.slice(0, 3).map((a) => ({ app: true, name: a.name, id: a.id })),
        ...r.hits.slice(0, 8),
      ];
      st.total = r.total;
      st.sel = 0;
      render();
      showDrop(true);
      return r;
    } catch (e) {
      st.rows = [];
      status.textContent = e.message;
      results.replaceChildren();
      showDrop(true);
    }
    return null;
  }

  function render() {
    const text = q.value.trim();
    results.replaceChildren(...st.rows.map((row, i) => el("li", {
      class: "row", role: "option", id: `row-${i}`, "aria-selected": String(i === st.sel),
      onmousemove: () => { if (st.sel !== i) { st.sel = i; mark(); } },
      onclick: (e) => openRow(row, e.ctrlKey),
    },
    row.app
      ? el("span", { class: "glyph app", "aria-hidden": "true" }, row.name.slice(0, 1).toUpperCase())
      : el("span", { class: `glyph k-${row.kind}`, "aria-hidden": "true" }, KIND_MARK[row.kind] || "·"),
    el("span", { class: "text" },
      el("span", { class: "name" }, ...marked(row.name, text)),
      el("span", { class: "where" }, el("bdi", {}, row.app ? "App" : row.folder))),
    el("span", { class: "hint" }, row.app ? "Open" : row.dir ? "Open folder" : "Open"))));
    const s = st.status;
    if (!st.rows.length) {
      status.replaceChildren(s && s.state === "building"
        ? "Still reading your drives. Results show up as each one is read."
        : `Nothing called “${text}”. Try fewer letters, or another part of the name.`);
    } else if (s && s.state === "building") {
      status.textContent = "Still reading your drives, so more may turn up.";
    } else {
      status.replaceChildren(
        "Enter opens. Ctrl+Enter shows it in its folder. ",
        st.total > st.rows.length ? el("button", { type: "button", onclick: () => call("bar_open_main", { view: "fetch" }) }, `See all ${st.total.toLocaleString()} in Begone`) : null);
    }
  }

  function mark() {
    for (const r of results.children) r.setAttribute("aria-selected", String(r.id === `row-${st.sel}`));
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
      status.textContent = e.message;
    }
  }

  function putAway(clear) {
    if (clear) { q.value = ""; document.body.classList.remove("typing"); st.rows = []; render(); }
    showDrop(false);
    closeMenu();
    call("bar_dismiss").catch(() => {});
  }

  q.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); st.sel = Math.min(st.rows.length - 1, st.sel + 1); mark(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); st.sel = Math.max(0, st.sel - 1); mark(); }
    else if (e.key === "Enter") { e.preventDefault(); const row = st.rows[st.sel]; if (row) openRow(row, e.ctrlKey); }
    else if (e.key === "Escape") {
      e.preventDefault();
      if (st.menu) closeMenu();
      else if (q.value) { q.value = ""; document.body.classList.remove("typing"); run(); }
      else putAway(false);
    }
  });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && document.activeElement !== q) { e.preventDefault(); if (st.menu) closeMenu(); else putAway(false); }
  });

  // ---------- menu

  function openMenu() {
    st.menu = true;
    more.setAttribute("aria-expanded", "true");
    results.hidden = true;
    status.hidden = true;
    menu.hidden = false;
    $("menu-desktop").textContent = st.info && st.info.onDesktop ? "Remove from my desktop" : "Keep on my desktop";
    showDrop(true);
    menu.querySelector("button").focus();
  }
  function closeMenu() {
    if (!st.menu) return;
    st.menu = false;
    more.setAttribute("aria-expanded", "false");
    menu.hidden = true;
    results.hidden = false;
    status.hidden = false;
    if (!st.rows.length) showDrop(false); else fit();
  }
  more.addEventListener("click", () => (st.menu ? closeMenu() : openMenu()));
  menu.addEventListener("click", async (e) => {
    const act = e.target.closest("button") && e.target.closest("button").dataset.act;
    if (!act) return;
    closeMenu();
    if (act === "open") call("bar_open_main", { view: null });
    else if (act === "settings") call("bar_open_main", { view: "settings" });
    else if (act === "quit") call("quit");
    else if (act === "desktop") {
      const on = !(st.info && st.info.onDesktop);
      try {
        st.info = await call("bar_set", { settings: { ...st.info, onDesktop: on } });
        if (!on) putAway(false);
      } catch (err) { status.textContent = err.message; showDrop(true); }
    }
  });

  // ---------- summoned and put away by Begone

  listen("bar-summon", async (e) => {
    document.body.classList.add("awake");
    document.body.classList.remove("pop");
    void document.body.offsetWidth;
    document.body.classList.add("pop");
    q.focus();
    q.select();
    // The window comes back at the pill's size; give the results their room again.
    fit();
    refresh();
    if (st.shot === false && st.info && st.info.autoscan) await autoscan(e.payload);
  });
  listen("bar-rest", () => {
    document.body.classList.remove("awake");
    closeMenu();
    drop.hidden = true;
    $("shell").classList.remove("up");
    q.blur();
  });
  window.addEventListener("focus", () => { document.body.classList.add("awake"); q.focus(); });
  window.addEventListener("blur", () => document.body.classList.remove("awake"));

  async function refresh() {
    try { st.info = await call("bar_info"); keysHint(); } catch { /* keep the last one */ }
    try { st.status = await call("search_status"); } catch { /* fine */ }
  }

  // CI only: search once, then take a picture of the bar and of the screen.
  async function autoscan(by) {
    st.shot = true;
    log(`bar summoned by ${by}`);
    q.value = "notepad";
    document.body.classList.add("typing");
    for (let i = 0; i < 40; i++) {
      const s = await call("search_status").catch(() => null);
      if (s && s.state === "ready") break;
      await wait(500);
    }
    const r = await run();
    log(`bar fetch ${r ? r.hits.length + r.apps.length : 0} hits`);
    await wait(900);
    await call("capture", { name: "bar" }).catch(() => {});
    await wait(1200);
    await call("bar_screen", { name: "bar-desktop" }).catch(() => {});
    // The Copilot key test comes next; once it has, the empty pill alone.
    await wait(3500);
    q.value = "";
    document.body.classList.remove("typing");
    showDrop(false);
    await wait(700);
    await call("bar_screen", { name: "bar-pill" }).catch(() => {});
    await wait(600);
    log("bar shots done");
  }

  refresh().then(() => {
    if (!inApp) { document.body.classList.add("awake"); keysHint(); }
  });
})();
