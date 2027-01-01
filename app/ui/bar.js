// Fetch bar: one glass pill, like a launcher. Type to find files,
// folders and apps, grouped by kind; Enter opens, Ctrl+Enter shows it in its
// folder, Right looks inside a folder and Left comes back, Tab moves between
// kinds, Esc puts the bar away.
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
    bar_info: () => ({ shortcut: "Ctrl+Space", onDesktop: true, copilotKey: false, zoom: 1, web: { searchOn: true, search: "google", aiOn: true, ai: "chatgpt" } }),
    search_status: () => ({ state: "ready", files: 1204332, live: true }),
    search_inside: ({ folder, query }) => {
      const hits = [["Invoices", true], ["Photos from Goa", true], ["Setup.exe", false], ["ticket.pdf", false], ["ubuntu-24.04.iso", false]]
        .filter(([n]) => n.toLowerCase().includes(query.toLowerCase()))
        .map(([name, dir]) => ({ name, dir, path: `${folder}\\${name}`, folder, kind: dir ? "folder" : "file", modified: now - 86400 * 2 }));
      return { query, total: hits.length, micros: 300, apps: [], hits };
    },
    search_query: ({ query, kind }) => {
      if (query === "zzz") return { query, total: 0, micros: 900, apps: [], hits: [] };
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
    { key: "videos", label: "Videos", hit: "video", query: "videos", limit: 3 },
    { key: "audio", label: "Music and audio", hit: "audio", query: "audio", limit: 3 },
    { key: "code", label: "Code", hit: "code", query: "code", limit: 3 },
    { key: "programs", label: "Programs", hit: "program", query: "programs", limit: 3 },
    { key: "archives", label: "Archives", hit: "archive", limit: 3 },
    { key: "other", label: "Other files", hit: "file", limit: 3 },
  ];
  const KIND_BY_KEY = Object.fromEntries(KINDS.map((k) => [k.key, k]));
  const KIND_BY_HIT = Object.fromEntries(KINDS.filter((k) => k.hit).map((k) => [k.hit, k]));
  const SHOWN_ONE_KIND = 60;

  // Result tiles and file-type tiles, shared with the Fetch screen.
  const { extOf, fileTile } = window.BegoneTypes;

  const st = {
    inside: [], back: [], filter: null, groups: [], rows: [], sel: 0, seq: 0, present: [], total: 0,
    info: null, status: null, menu: false, shot: false,
    zoom: 1, room: 600, blur: false, mode: "hidden", opens: 0,
  };

  const shell = $("shell");
  const q = $("q");
  const body = $("body");
  const chips = $("chips");
  const list = $("list");
  const foot = $("foot");
  const menu = $("menu");
  const tag = $("tag");
  const crumb = $("crumb");
  const HINT = "Fetch a file, folder or app";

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
    $("keys").replaceChildren(...(s ? s.split("+").map((k) => el("kbd", {}, k === "Super" ? "Win" : k)) : []));
  }

  // Where a node sits in the page, ignoring the open and close motion.
  function at(node) {
    let x = 0;
    let y = 0;
    for (let n = node; n; n = n.offsetParent) { x += n.offsetLeft; y += n.offsetTop; }
    return { x, y };
  }

  // ---------- glass: Windows blurs the screen behind, live
  //
  // The blur sits under the page, where a CSS fade can't reach it. So the
  // bar fades in on a solid tint, then the glass is turned on beneath it and
  // the tint thins out; going away, the glass goes first, then the fade.

  function glass(on) {
    const live = on && st.blur;
    document.body.classList.toggle("glass-on", live);
    if (inApp && st.blur) call("bar_glass", { on: live }).catch(() => {});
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
    const height = open ? Math.ceil(shell.offsetHeight) : 56;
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
  }

  // ---------- shape: the window is exactly the bar; Windows rounds it

  function shape() { /* nothing to cut: Windows' rounded corners shape the bar */ }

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
    q.placeholder = k ? `Fetch ${k.label.toLowerCase()}` : HINT;
    if (q.value.trim()) run(); else showBody(false);
    q.focus();
  }

  // ---------- looking inside a folder, and back out

  const here = () => st.inside[st.inside.length - 1];
  function showInside() {
    const at = here();
    const k = st.filter && KIND_BY_KEY[st.filter];
    crumb.hidden = !at;
    crumb.textContent = at ? `${st.inside.slice(-2).map((x) => x.name).join(" › ")} ›` : "";
    tag.hidden = Boolean(at) || !k;
    q.placeholder = at ? "Filter this folder" : k ? `Fetch ${k.label.toLowerCase()}` : HINT;
  }
  async function goInside(row) {
    st.back.push({ text: q.value, sel: st.sel });
    st.inside.push({ path: row.path, name: row.name });
    q.value = "";
    showInside();
    await run();
    q.focus();
  }
  async function goOut() {
    if (!st.inside.length) return;
    st.inside.pop();
    const b = st.back.pop() || { text: "", sel: 0 };
    q.value = b.text;
    document.body.classList.toggle("typing", q.value.length > 0);
    showInside();
    await run();
    if (q.value === b.text) { st.sel = Math.min(b.sel, Math.max(0, st.rows.length - 1)); mark(); }
    q.focus();
  }
  crumb.addEventListener("click", goOut);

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
    const at = here();
    if (!text && !at) { st.rows = []; st.groups = []; render(); showBody(false); return null; }
    const k = st.filter && KIND_BY_KEY[st.filter];
    const kind = (k && k.query) || "all";
    try {
      const r = at ? await call("search_inside", { folder: at.path, query: text }) : await call("search_query", { query: text, kind });
      if (seq !== st.seq) return null;
      if (at) {
        st.groups = r.hits.length ? [{ kind: null, items: r.hits }] : [];
        st.rows = r.hits;
        st.total = r.total;
        st.sel = 0;
        render();
        showBody(true);
        return r;
      }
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
      // Apps first, then the kinds with something opened lately, latest first.
      const lately = (g) => { const i = g.items[0].app ? -1 : r.hits.findIndex((h) => h.opened && h.kind === g.kind.hit); return i === -1 && !g.items[0].app ? Infinity : i; };
      groups.sort((a, b) => { const x = lately(a), y = lately(b); return x === y ? 0 : x - y; });
    } else if (f === "apps") {
      groups.push({ kind: KIND_BY_KEY.apps, items: r.apps.slice(0, SHOWN_ONE_KIND).map(app) });
    } else {
      const k = KIND_BY_KEY[f];
      groups.push({ kind: k, items: r.hits.filter((h) => h.kind === k.hit).slice(0, SHOWN_ONE_KIND) });
    }
    st.groups = groups.filter((g) => g.items.length);
    // The web and AI rows come last, so they're first when nothing matches.
    st.local = st.groups.reduce((a, g) => a + g.items.length, 0);
    const web = f ? [] : window.BegoneWeb.rows(st.info && st.info.web);
    if (web.length) st.groups.push({ kind: { label: "Web and AI" }, items: web });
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

  function appLabel(id) {
    const s = String(id);
    if (s.startsWith("profile:")) return "Browser profile";
    if (s.startsWith("lnk:")) return "Shortcut";
    return "App";
  }

  function tile(row) {
    if (row.web) {
      const t = el("span", { class: "tile fi", "aria-hidden": "true" });
      t.innerHTML = row.ai
        ? '<svg viewBox="0 0 16 16"><path d="M2.5 3h11v8h-6l-3 2.5V11h-2z"/></svg>'
        : '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.5"/><path d="M2.5 8h11M8 2.5c-4 3.5-4 7.5 0 11M8 2.5c4 3.5 4 7.5 0 11"/></svg>';
      return t;
    }
    if (row.app) {
      const url = icons.get(row.id);
      const t = el("span", { class: `tile t-app${url ? " has-icon" : ""}`, "aria-hidden": "true", "data-app": row.id });
      if (url) t.append(iconImg(url));
      else t.textContent = row.name.slice(0, 1).toUpperCase();
      return t;
    }
    return fileTile(row, "tile");
  }

  function render() {
    const text = q.value.trim();
    const at = here();
    const kinds = chipKeys();
    chips.hidden = Boolean(at) || st.menu || kinds.length < 2;
    chips.replaceChildren(...kinds.map((key) => {
      const k = key && KIND_BY_KEY[key];
      return el("button", {
        type: "button", class: "chip", role: "tab", "aria-selected": String(st.filter === key), tabindex: "-1",
        onclick: () => setFilter(key),
      }, k ? k.label : "All");
    }));
    let i = 0;
    const nodes = [];
    for (const g of st.groups) {
      if (!st.filter && g.kind) nodes.push(el("h3", { class: "grp" }, g.kind.label));
      for (const row of g.items) {
        const n = i++;
        nodes.push(el("div", {
          class: "item", role: "option", id: `row-${n}`, "aria-selected": String(n === st.sel),
          onmousemove: () => { if (st.sel !== n) { st.sel = n; mark(); } },
          onpointerdown: (e) => watchDrag(e, row),
          onclick: (e) => { if (!st.dragged) openRow(row, e.ctrlKey); },
        },
        tile(row),
        el("span", { class: "txt" },
          el("span", { class: "nm" }, ...(row.web ? [`${row.label}: “${text}”`] : marked(row.name, text))),
          el("span", { class: "sub" }, el("bdi", {}, row.web ? "Opens in your browser" : row.app ? appLabel(row.id) : row.folder))),
        el("span", { class: "when" },
          row.dir ? el("button", { class: "into", type: "button", tabindex: "-1", onclick: (e) => { e.stopPropagation(); goInside(row); } }, el("kbd", {}, "→"), " look inside") : null,
          el("span", { class: "date", title: row.opened ? "When you last opened it" : "Last changed" },
            row.app || row.web ? "" : row.opened ? `Opened ${when(row.opened)}` : when(row.modified)))));
      }
    }
    list.replaceChildren(...nodes);
    fetchIcons();
    const loading = st.status && (st.status.state === "building" || st.status.state === "idle");
    if (loading) untilReady();
    const k = st.filter && KIND_BY_KEY[st.filter];
    if (at) {
      foot.replaceChildren(st.rows.length
        ? `${st.total > st.rows.length ? `The first ${st.rows.length} of ${st.total.toLocaleString()}. Type to narrow it down.` : "Enter opens."} ← goes back.`
        : `${text ? `Nothing called “${text}” in ${at.name}.` : `${at.name} is empty.`} ← goes back.`);
    } else if (st.rows.length && !st.local && !loading) {
      foot.textContent = "Nothing on this PC matches. Your text is sent only when you press Enter.";
    } else if (!st.rows.length) {
      foot.replaceChildren(loading
        ? "Loading your files. Results will show here by themselves."
        : k ? `No ${k.label.toLowerCase()} called “${text}”. Try All, or fewer letters.`
          : `Nothing called “${text}”. Try fewer letters, or another part of the name.`);
    } else if (loading) {
      foot.textContent = "Loading your files, so more will turn up.";
    } else {
      foot.replaceChildren(
        "Enter opens. Ctrl+Enter shows it in its folder. → looks inside a folder. ",
        ...(st.total > st.local ? [el("button", { type: "button", onclick: () => call("bar_open_main", { view: "fetch" }) }, `See all ${st.total.toLocaleString()} in Begone`)] : []));
    }
  }

  function mark() {
    for (const r of list.querySelectorAll(".item")) r.setAttribute("aria-selected", String(r.id === `row-${st.sel}`));
    const r = $(`row-${st.sel}`);
    if (r) r.scrollIntoView({ block: "nearest" });
  }

  // Press on a result and move: Windows takes over and the file (or app)
  // can be dropped into a chat, an upload box, an email or a folder. Begone
  // offers it as a copy, so the original stays where it is.
  function watchDrag(e, row) {
    if (e.button !== 0 || (!row.path && !row.app)) return;
    const x = e.clientX, y = e.clientY;
    const stop = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", stop);
    };
    const move = (m) => {
      if (Math.hypot(m.clientX - x, m.clientY - y) < 6) return;
      stop();
      st.dragged = true;
      call("bar_drag", row.app ? { appId: row.id } : { path: row.path })
        .then((dropped) => { if (dropped) clearQuery(); })
        .catch((err) => { foot.textContent = err.message; })
        .finally(() => setTimeout(() => { st.dragged = false; }, 50));
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", stop);
  }

  async function openRow(row, inFolder) {
    try {
      if (row.web) {
        const note = await window.BegoneWeb.open(call, row, q.value.trim());
        if (note) { foot.textContent = note; await wait(1200); }
      } else if (row.app) await call("open_app", { id: row.id });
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
    st.inside = [];
    st.back = [];
    showInside();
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
    else if (e.key === "ArrowRight" && !e.shiftKey && !e.ctrlKey && !e.altKey && st.rows[st.sel] && st.rows[st.sel].dir
      && q.selectionStart === q.value.length && q.selectionEnd === q.value.length) { e.preventDefault(); goInside(st.rows[st.sel]); }
    else if (st.inside.length && ((e.key === "ArrowLeft" && q.selectionStart === 0 && q.selectionEnd === 0) || (e.key === "Backspace" && !q.value))) { e.preventDefault(); goOut(); }
    else if (e.key === "Tab" && st.inside.length) e.preventDefault();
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
      else if (st.inside.length) goOut();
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

  // ---------- menu

  function openMenu() {
    st.menu = true;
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
    menu.hidden = true;
    chips.hidden = st.inside.length > 0;
    list.hidden = false;
    foot.hidden = false;
    if (refit) { if (!st.rows.length) showBody(false); else fit(); q.focus(); }
  }
  // The bar's menu opens with a right-click anywhere on the bar.
  shell.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    if (st.menu) closeMenu(true); else openMenu();
  });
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
  //
  // Opening: Begone shows the window cloaked (composed, but off the screen)
  // and sends "bar-in"; the page resets and draws, then says it's ready, and
  // Begone uncloaks it and sends "bar-shown". Only then does the bar fade in,
  // so the first frame anyone sees is a fresh one. Closing: the glass goes
  // off, the bar fades out, and Begone cloaks and hides the window.

  const settled = (ms) => Promise.race([frame().then(frame), wait(ms)]);
  const ended = (ms) => Promise.race([
    new Promise((r) => shell.addEventListener("transitionend", function done(ev) {
      if (ev.target === shell && ev.propertyName === "opacity") { shell.removeEventListener("transitionend", done); r(); }
    })),
    wait(ms),
  ]);

  let inGen = 0;
  async function enter() {
    if (document.body.classList.contains("in")) return;
    const gen = ++inGen;
    await frame();
    document.body.classList.add("in");
    if (st.mode === "pop") { q.focus(); q.select(); }
    await ended(260);
    if (gen === inGen && document.body.classList.contains("in")) glass(true);
  }

  function reset() {
    closeMenu(false);
    if (st.mode === "pop") {
      clearQuery();
      st.filter = null;
      showInside();
    }
    showBody(false);
  }

  let outGen = 0;
  listen("bar-out", async (e) => {
    const gen = e.payload;
    outGen = gen;
    inGen++;
    closeMenu(false);
    glass(false);
    document.body.classList.remove("in");
    await ended(160);
    await frame();
    if (outGen !== gen) return;
    call("bar_out_done", { gen }).catch(() => {});
  });

  listen("bar-in", async (e) => {
    const a = e.payload;
    outGen = 0;
    inGen++;
    st.mode = a.mode;
    st.blur = Boolean(a.blur);
    document.body.classList.add("snap");
    document.body.classList.remove("in", "glass-on");
    document.body.classList.toggle("no-blur", !st.blur);
    document.body.classList.toggle("rest-mode", a.mode === "rest");
    reset();
    void shell.offsetWidth;
    document.body.classList.remove("snap");
    shape();
    // Let the reset bar reach the (cloaked) screen before it's uncloaked.
    await settled(80);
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
  window.addEventListener("focus", () => {
    q.focus();
    if ((q.value.trim() || here()) && body.hidden) run();
  });

  // Typed before the saved list was ready: the results come by themselves.
  let waiting = false;
  async function untilReady() {
    if (waiting) return;
    waiting = true;
    while (!document.hidden && q.value.trim()) {
      await wait(150);
      st.status = await call("search_status").catch(() => null);
      if (!st.status || st.status.state !== "building") break;
    }
    waiting = false;
    if (q.value.trim() && !body.hidden) run();
  }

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
    await wait(500); // the picture is taken a moment after the call returns
    q.value = "begone sample";
    await run();
    log(`bar file icons ${window.BegoneTypes.loaded()}`);
    log(`bar types ${[...new Set(st.rows.filter((x) => !x.app && !x.dir).map((x) => extOf(x.name)))].join(" ")}`);
    await wait(500);
    await call("capture", { name: "bar-types" }).catch(() => {});
    await wait(500);
    // Look inside a folder, and come back.
    q.value = "windows";
    await run();
    const folder = st.rows.find((x) => x.dir);
    if (folder) {
      await goInside(folder);
      log(`bar inside ${st.rows.length} of ${folder.name}`);
      await wait(400);
      await call("capture", { name: "bar-inside" }).catch(() => {});
      await wait(500);
      await goOut();
      log(`bar back ${st.inside.length === 0 && q.value === "windows" ? "worked" : "failed"}`);
    }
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
    st.mode = s.mode;
    st.blur = Boolean(s.blur);
    document.body.classList.toggle("no-blur", !st.blur);
    document.body.classList.toggle("rest-mode", s.mode === "rest");
    // Loaded after Begone asked for an opening: get ready and say so now.
    if (s.pending && s.pendingMode) {
      st.mode = s.pendingMode;
      document.body.classList.toggle("rest-mode", st.mode === "rest");
      reset();
      await settled(80);
      const shown = await call("bar_in_ready", { gen: s.pending }).catch(() => false);
      if (shown) enter();
      return;
    }
    if (s.shown) enter();
  })();
})();
