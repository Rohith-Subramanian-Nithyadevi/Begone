// Begone desktop app: Fetch (search), Memory, Startup, Mic and camera,
// Pen drives and Settings. Builds on the helpers app.js shares as BegoneApp.
//
// Every change to the PC goes through one path, `change()`: it asks first,
// makes the change, records it in the Changes list, and offers Undo.
"use strict";

(() => {
  const B = window.BegoneApp;
  const { call, listen, logEvent, wait, $, h, bytes, count, plural, age, leaf, toast, confirmBox } = B;
  const D = window.BEGONE_DEMO_TOOLS;
  if (D) B.addDemoCalls(D.calls);

  const nowSecs = () => Math.floor(Date.now() / 1000);
  const debounce = (fn, ms) => { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; };
  const swallow = () => {};
  const visible = (view) => B.state.view === view && document.visibilityState === "visible";

  // A switch: role="switch", reads its state out loud, moves only after the change worked.
  function toggle(on, label, onChange, disabled, title) {
    const b = h("button", {
      class: "switch", role: "switch", "aria-checked": String(Boolean(on)), "aria-label": label,
      disabled, title, type: "button",
      onclick: () => onChange(!on),
    }, h("span", { class: "knob", "aria-hidden": "true" }));
    return b;
  }

  // ---------------------------------------------------------------- Changes and undo

  let changes = [];
  const saveChanges = () => call("save_state", { key: "changes", value: changes.slice(0, 200) }).catch(swallow);

  // Ask, do, record, offer Undo. `undo` is { label, call, args } or null when it can't be undone.
  async function change({ title, body, ok, danger, run, record, undo }) {
    if (!(await confirmBox({ title, body, ok, danger }))) return false;
    try {
      await run();
    } catch (e) {
      toast(e.message);
      return false;
    }
    const entry = { id: Math.random().toString(36).slice(2), at: nowSecs(), text: record, undo: undo || null, undone: false };
    changes.unshift(entry);
    saveChanges();
    toast(record, entry.undo ? { label: "Undo", run: () => undoChange(entry.id) } : null);
    if (B.state.view === "settings") renderSettings();
    return true;
  }

  async function undoChange(id) {
    const entry = changes.find((c) => c.id === id);
    if (!entry || !entry.undo || entry.undone) return;
    try {
      await call(entry.undo.call, entry.undo.args);
      entry.undone = true;
      saveChanges();
      toast(`Undone: ${entry.text}`);
      afterUndo[entry.undo.call] && afterUndo[entry.undo.call](entry.undo.args);
    } catch (e) {
      toast(e.message);
    }
    B.render();
  }
  const afterUndo = {
    startup_set: (args) => {
      // Show the switch where it now is at once, then read the list again quietly.
      const item = startupState.items && startupState.items.find((i) => i.id === args.id);
      if (item) { item.enabled = args.enabled; B.render(); }
      loadStartup(true);
    },
    privacy_set: () => loadPrivacy(),
    start_program: () => tickMemory(),
    memory_efficiency: () => tickMemory(),
  };

  // ---------------------------------------------------------------- Fetch

  const KINDS = [
    ["all", "Everything"], ["folders", "Folders"], ["documents", "Documents"], ["pictures", "Pictures"],
    ["videos", "Videos"], ["audio", "Music and audio"], ["programs", "Programs"], ["code", "Code"],
  ];
  const fetchState = { inside: [], back: [], web: null, kind: "all", seq: 0, results: null, sel: 0, status: null, started: false };
  const { fileTile } = window.BegoneTypes;

  // Apps' own icons, asked for in the background once each; the letter shows
  // until one arrives.
  const appIcons = new Map();
  const askingIcons = new Set();
  function appGlyph(a) {
    const url = appIcons.get(a.id);
    const g = h("span", { class: `app-glyph${url ? " has-icon" : ""}`, "aria-hidden": "true", "data-app": a.id });
    if (url) g.append(h("img", { alt: "", draggable: "false", src: url }));
    else g.textContent = a.name.slice(0, 1).toUpperCase();
    return g;
  }
  async function fetchAppIcons(apps) {
    const want = [...new Set(apps.map((a) => a.id).filter((id) => !appIcons.has(id) && !askingIcons.has(id)))];
    if (!want.length) return;
    for (const id of want) askingIcons.add(id);
    let got = {};
    try { got = (await call("app_icons", { ids: want })) || {}; } catch { /* letters stay */ }
    for (const id of want) { askingIcons.delete(id); appIcons.set(id, got[id] || null); }
    for (const g of document.querySelectorAll("#fetch-apps .app-glyph[data-app], #devices .app-glyph[data-app]")) {
      const url = appIcons.get(g.dataset.app);
      if (url && !g.classList.contains("has-icon")) {
        g.replaceChildren(h("img", { alt: "", draggable: "false", src: url }));
        g.classList.add("has-icon", "fresh");
      }
    }
  }

  function renderKinds() {
    $("fetch-kinds").replaceChildren(...KINDS.map(([k, name]) => h("button", {
      role: "radio", "aria-checked": String(fetchState.kind === k), type: "button",
      onclick: () => { fetchState.kind = k; renderKinds(); runSearch(); $("fetch-q").focus(); },
    }, name)));
  }

  async function startIndex(force) {
    try { fetchState.status = await call("search_start", { force: Boolean(force) }); } catch (e) { toast(e.message); }
    fetchState.started = true;
    renderFetchStatus();
    pollIndex();
  }

  let pollingIndex = false;
  async function pollIndex() {
    if (pollingIndex) return;
    pollingIndex = true;
    while (fetchState.status && (fetchState.status.state === "building" || fetchState.status.checking)) {
      await wait(fetchState.status.checking ? 2000 : 400);
      try { fetchState.status = await call("search_status"); } catch { break; }
      if (B.state.view === "fetch") { renderFetchStatus(); if ($("fetch-q").value.trim()) runSearch(); }
    }
    pollingIndex = false;
    if (B.state.view === "fetch") { renderFetchStatus(); if ($("fetch-q").value.trim()) runSearch(); }
  }

  function renderFetchStatus() {
    const s = fetchState.status;
    const box = $("fetch-status");
    if (!s) { box.replaceChildren(); return; }
    const drives = (s.drives || []).join(", ");
    const parts = [];
    if (s.state === "building") {
      parts.push(h("span", { class: "spinner", "aria-hidden": "true" }),
        h("span", {}, s.files ? `Reading ${drives}: ${count(s.files)} files so far…` : `Getting ${drives || "your drives"} ready…`));
    } else if (s.state === "ready") {
      const secs = s.buildMs / 1000;
      const how = s.restored
        ? `Loaded ${drives} from last time in ${secs < 1 ? `${s.buildMs} ms` : `${secs.toFixed(1)} s`}.`
        : s.method === "fileTable"
          ? `Read ${drives} from the drive’s file table in ${secs.toFixed(1)} s.`
          : `Listed ${drives} folder by folder in ${secs.toFixed(0)} s.`;
      parts.push(h("span", { title: how }, `Searching ${count(s.files)} files and ${plural(s.apps, "app")}${s.live ? ", kept up to date" : ""}.`));
      if (s.checking) parts.push(h("span", { class: "fetch-checking" }, h("span", { class: "spinner", "aria-hidden": "true" }), "Checking for changes made while Begone was closed. Search away meanwhile."));
      parts.push(h("button", { class: "link", type: "button", onclick: () => startIndex(true) }, "Rebuild"));
    } else if (s.state === "failed") {
      parts.push(h("span", { class: "bad" }, s.error || "Fetch couldn’t read your drives."));
      parts.push(h("button", { class: "link", type: "button", onclick: () => startIndex(true) }, "Try again"));
    }
    box.replaceChildren(...parts);
    if (s.method === "folders" && !(B.state.info && B.state.info.elevated)) {
      box.append(h("span", { class: "fetch-admin" },
        "With administrator rights, Fetch catches up on new files faster. ",
        h("button", { class: "link", type: "button", onclick: B.restartAsAdmin }, "Restart as administrator")));
    }
  }

  const runSearch = debounce(async () => {
    const q = $("fetch-q").value.trim();
    const seq = ++fetchState.seq;
    const at = fetchState.inside[fetchState.inside.length - 1];
    if (!q && !at) { fetchState.results = null; renderHits(); return; }
    try {
      const r = at
        ? await call("search_inside", { folder: at.path, query: q })
        : await call("search_query", { query: q, kind: fetchState.kind });
      if (seq !== fetchState.seq) return; // a newer search is on its way
      fetchState.results = r;
      fetchState.sel = 0;
      renderHits();
    } catch (e) { toast(e.message); }
  }, 40);

  // Look inside a folder without leaving the search, and come back.
  function goInside(hit) {
    fetchState.back.push({ q: $("fetch-q").value, sel: fetchState.sel });
    fetchState.inside.push({ path: hit.path, name: hit.name });
    $("fetch-q").value = "";
    showInside();
    runSearch();
  }
  async function goOut() {
    fetchState.inside.pop();
    const b = fetchState.back.pop() || { q: "", sel: 0 };
    $("fetch-q").value = b.q;
    showInside();
    fetchState.seq += 1;
    const seq = fetchState.seq;
    const at = fetchState.inside[fetchState.inside.length - 1];
    try {
      const r = at ? await call("search_inside", { folder: at.path, query: b.q.trim() })
        : b.q.trim() ? await call("search_query", { query: b.q.trim(), kind: fetchState.kind }) : null;
      if (seq !== fetchState.seq) return;
      fetchState.results = r;
      fetchState.sel = b.sel;
      renderHits();
      markSel();
    } catch (e) { toast(e.message); }
  }
  function showInside() {
    const names = fetchState.inside.map((x) => x.name);
    $("fetch-in").hidden = !names.length;
    $("fetch-in").textContent = names.length ? `${names.slice(-2).join(" › ")} ›` : "";
    $("fetch-in").title = names.length ? fetchState.inside[names.length - 1].path : "";
    $("fetch-kinds").hidden = names.length > 0;
    $("fetch-q").placeholder = names.length ? "Filter this folder" : "Find a file, folder or app";
  }

  // The web and AI rows, when they're on in Settings.
  function renderWeb(q) {
    const on = window.BegoneWeb ? window.BegoneWeb.rows(fetchState.web) : [];
    $("fetch-web").replaceChildren(...(q && !fetchState.inside.length ? on : []).map((w) => h("button", {
      class: "btn", type: "button", onclick: () => window.BegoneWeb.open(call, w, q).then((t) => t && toast(t)).catch((e) => toast(e.message)),
    }, w.label)));
  }

  // Bold the part of the name that matched.
  function marked(name, q) {
    const i = name.toLowerCase().indexOf(q.toLowerCase());
    if (!q || i < 0) return [name];
    return [name.slice(0, i), h("mark", {}, name.slice(i, i + q.length)), name.slice(i + q.length)];
  }

  async function openHit(hit) {
    try { await call("open_path", { path: hit.path }); } catch (e) { toast(e.message); }
  }
  async function openApp(app) {
    try { await call("open_app", { id: app.id }); toast(`Opening ${app.name}.`); } catch (e) { toast(e.message); }
  }

  function renderHits() {
    const r = fetchState.results;
    const q = $("fetch-q").value.trim();
    $("fetch-time").textContent = r ? `${count(r.total)} found in ${r.micros < 1000 ? `${r.micros} µs` : `${(r.micros / 1000).toFixed(1)} ms`}` : "";
    $("fetch-apps").replaceChildren(...(r ? r.apps : []).map((a) => h("li", {},
      h("button", { class: "app-hit", type: "button", onclick: () => openApp(a), title: `Open ${a.name}` },
        appGlyph(a),
        h("span", { class: "app-name" }, ...marked(a.name, q))))));
    if (r && r.apps.length) fetchAppIcons(r.apps);
    const hits = r ? r.hits : [];
    $("fetch-hits").replaceChildren(...hits.map((hit, i) => h("li", {
      class: "hit", role: "option", "aria-selected": String(i === fetchState.sel), id: `hit-${i}`,
      ondblclick: () => openHit(hit),
      onclick: () => { fetchState.sel = i; markSel(); },
    },
    fileTile(hit, "hit-kind"),
    h("span", { class: "hit-text" },
      h("span", { class: "hit-name" }, ...marked(hit.name, q)),
      h("span", { class: "hit-folder" }, h("bdi", {}, hit.folder))),
    h("span", { class: "hit-meta" }, hit.dir ? "Folder" : hit.size != null ? bytes(hit.size) : "", hit.modified ? h("small", {}, age(hit.modified)) : null),
    h("span", { class: "hit-actions" },
      hit.dir ? h("button", { class: "btn btn-sm", type: "button", onclick: (e) => { e.stopPropagation(); goInside(hit); $("fetch-q").focus(); } }, "Look inside") : null,
      h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: (e) => { e.stopPropagation(); openHit(hit); } }, "Open"),
      h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: (e) => { e.stopPropagation(); B.openExplorer(hit.path); } }, "Show in File Explorer"),
      h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: (e) => { e.stopPropagation(); B.copy(hit.path); } }, "Copy path")))));
    renderWeb(q);
    const at = fetchState.inside[fetchState.inside.length - 1];
    const empty = $("fetch-empty");
    const building = fetchState.status && fetchState.status.state === "building";
    if (at) {
      empty.hidden = hits.length > 0;
      empty.replaceChildren(h("p", { class: "empty-title" }, q ? `Nothing called “${q}” in ${at.name}` : `${at.name} is empty`), h("p", {}, "Press the left arrow to go back."));
    } else if (!q) {
      empty.hidden = false;
      empty.replaceChildren(h("p", { class: "empty-title" }, "Type part of a name"),
        h("p", {}, "Fetch searches every file and folder on your PC’s own drives, and the apps in your Start menu. Enter opens the selected result. The right arrow looks inside a folder, the left arrow goes back."));
    } else if (!hits.length && !(r && r.apps.length)) {
      empty.hidden = false;
      empty.replaceChildren(h("p", { class: "empty-title" }, building ? "Still reading your drives…" : `Nothing called “${q}”.`),
        h("p", {}, building ? "Results appear as soon as each drive is read." : fetchState.kind === "all" ? "Try fewer letters, or another part of the name." : "Try Everything instead of one kind."));
    } else empty.hidden = true;
  }

  function markSel() {
    for (const el of document.querySelectorAll(".hit")) el.setAttribute("aria-selected", String(el.id === `hit-${fetchState.sel}`));
    const el = $(`hit-${fetchState.sel}`);
    if (el) el.scrollIntoView({ block: "nearest" });
  }

  $("fetch-q").addEventListener("input", runSearch);
  $("fetch-q").addEventListener("keydown", (e) => {
    const hits = fetchState.results ? fetchState.results.hits : [];
    if (e.key === "ArrowDown") { e.preventDefault(); fetchState.sel = Math.min(hits.length - 1, fetchState.sel + 1); markSel(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); fetchState.sel = Math.max(0, fetchState.sel - 1); markSel(); }
    else if (e.key === "Enter") {
      e.preventDefault();
      const apps = fetchState.results ? fetchState.results.apps : [];
      if (fetchState.sel === 0 && apps.length && (!hits.length || apps[0].name.toLowerCase() === $("fetch-q").value.trim().toLowerCase())) openApp(apps[0]);
      else if (hits[fetchState.sel]) openHit(hits[fetchState.sel]);
    } else if (e.key === "ArrowRight" && !e.shiftKey && !e.ctrlKey && hits[fetchState.sel] && hits[fetchState.sel].dir
      && e.target.selectionStart === e.target.value.length && e.target.selectionEnd === e.target.value.length) {
      e.preventDefault();
      goInside(hits[fetchState.sel]);
    } else if (fetchState.inside.length && ((e.key === "ArrowLeft" && e.target.selectionStart === 0 && e.target.selectionEnd === 0) || (e.key === "Backspace" && !e.target.value))) {
      e.preventDefault();
      goOut();
    } else if (e.key === "Escape") {
      if (fetchState.inside.length) goOut();
      else { $("fetch-q").value = ""; runSearch(); }
    }
  });
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && (e.key === "k" || e.key === "K" || (e.key === "f" && B.state.view !== "storage"))) {
      e.preventDefault();
      if (B.state.view !== "fetch") B.show("fetch");
      $("fetch-q").focus();
      $("fetch-q").select();
    }
  });

  B.addView("fetch", {
    enter: () => {
      renderKinds();
      showInside();
      call("bar_info").then((i) => { fetchState.web = i && i.web; renderWeb($("fetch-q").value.trim()); }).catch(swallow);
      if (!fetchState.started) startIndex(false);
      else call("search_status").then((s) => { fetchState.status = s; renderFetchStatus(); if (s.state === "building" || s.checking) pollIndex(); }).catch(swallow);
      renderFetchStatus();
      renderHits();
      $("fetch-q").focus();
    },
  });

  // ---------------------------------------------------------------- Memory

  const memState = { snap: null, timer: null, tab: "all", sig: "" };
  const GROUPS = [
    { key: "app", name: "Apps you have open", note: "They have a window on screen." },
    { key: "background", name: "Running in the background", note: "No window. Some are useful, like sync or your keyboard’s software; others just sit there." },
    { key: "windows", name: "Part of Windows", note: "Windows needs these, so Begone won’t end them." },
  ];

  async function tickMemory() {
    try {
      memState.snap = await call("memory_snapshot");
      if (B.state.view === "memory") renderMemory();
      renderMemNav();
    } catch (e) { if (B.state.view === "memory") toast(e.message); }
  }
  function renderMemNav() {
    const s = memState.snap;
    $("nav-memory").textContent = s ? `${s.load}%` : "";
  }

  // Busy or unused apps with no window: the ones worth a look.
  const called = (a) => !a.protected && Boolean(a.hog || a.flag);
  const inUse = () => memState.snap.total - memState.snap.available;

  // Rows are groups, then apps, then an app's processes.
  function memRoots() {
    const s = memState.snap;
    if (!s) return [];
    if (memState.tab === "look") return s.apps.filter(called);
    return GROUPS.map((g) => {
      const apps = s.apps.filter((a) => a.group === g.key);
      const sum = (get) => apps.reduce((t, a) => t + get(a), 0);
      return { top: g, name: g.name, apps, bytes: sum((a) => a.bytes), cpu: sum((a) => a.cpu), n: sum((a) => a.pids.length) };
    });
  }
  const isProc = (i) => i.pid != null;
  function memNote(i) {
    if (i.top || isProc(i)) return null;
    if (i.hog && !i.protected) return h("span", { class: "warn" }, "Busy in the background");
    if (i.flag && !i.protected) return h("span", { class: "warn" }, "Holding memory, not used lately");
    if (i.efficient) return "Efficiency mode";
    return i.usage && i.usage.lastRun ? age(i.usage.lastRun) : "";
  }
  const memTable = window.BegoneTree($("mem-table"), {
    label: "Apps by memory",
    sort: { key: "bytes", dir: -1 },
    columns: [
      { key: "name", label: "Name", width: "minmax(var(--w-name), 1.3fr)", value: (i) => i.name, cell: (i) => h("span", { title: i.path || "" }, isProc(i) ? `${i.name} (${i.pid})` : i.name) },
      { key: "bytes", label: "Memory", width: "var(--w-num)", num: true, value: (i) => i.bytes, cell: (i) => bytes(i.bytes) },
      { key: "share", label: "Share", width: "minmax(var(--w-share), 1fr)", value: (i) => i.bytes, cell: (i) => {
        const p = Math.min(100, (100 * i.bytes) / Math.max(1, inUse()));
        return h("span", { class: "share" }, h("i", { style: `width:${p.toFixed(1)}%` }), h("span", {}, `${p < 10 ? p.toFixed(1) : Math.round(p)}%`));
      } },
      { key: "cpu", label: "Processor", width: "var(--w-num)", num: true, value: (i) => i.cpu, cell: (i) => (i.cpu >= 0.1 ? `${i.cpu.toFixed(1)}%` : h("span", { class: "dim" }, "0%")) },
      { key: "n", label: "Processes", width: "var(--w-num)", num: true, value: (i) => (i.top ? i.n : isProc(i) ? 0 : i.pids.length), cell: (i) => (isProc(i) ? "" : count(i.top ? i.n : i.pids.length)) },
      { key: "note", label: "Last opened", width: "minmax(110px, 1fr)", value: (i) => (i.usage && i.usage.lastRun) || 0, cell: memNote },
    ],
    roots: memRoots,
    id: (i) => (i.top ? `g:${i.top.key}` : isProc(i) ? `p:${i.pid}` : `a:${i.key}`),
    kids: (i) => (i.top ? i.apps : !isProc(i) && i.procs && i.procs.length > 1 ? i.procs : null),
    icon: (i) => (i.top ? null : fileTile({ name: "app.exe", path: i.path || null, dir: false })),
    onSelect: () => renderMemAbout(),
    rowClass: (i) => (i.top ? "head-row" : ""),
  });
  memTable.open("g:app", "g:background");

  function renderMemory() {
    const s = memState.snap;
    if (!s) { $("mem-table").hidden = true; $("mem-empty").hidden = true; return; }
    $("mem-total").textContent = `${bytes(inUse())} of ${bytes(s.total)} in use`;
    const look = s.apps.filter(called);
    if (!look.length && memState.tab === "look" && !memTable.current()) memState.tab = "all";
    const tabs = [["all", "All apps", null], ["look", "Worth closing", look.length ? bytes(look.reduce((t, a) => t + a.bytes, 0)) : null]];
    const sig = JSON.stringify([memState.tab, tabs]);
    if (memState.tabs !== sig) {
      memState.tabs = sig;
      $("mem-tabs").replaceChildren(...tabs.map(([key, name, note]) => h("button", {
        type: "button", role: "tab", "aria-selected": String(memState.tab === key),
        onclick: () => { memState.tab = key; memTable.rest(); renderMemory(); },
      }, name, note ? h("small", {}, note) : null)));
    }
    const none = memState.tab === "look" && !look.length;
    $("mem-table").hidden = none;
    $("mem-empty").hidden = !none;
    if (none) $("mem-empty").replaceChildren(h("p", { class: "empty-title" }, "Nothing worth closing"), h("p", {}, "No app is sitting in the background unused or keeping the processor busy."));
    memTable.refresh();
    renderMemAbout();
  }

  // The row with the cursor. Its buttons are made again only when they
  // change, so the two-second refresh never takes one away from under a click.
  function renderMemAbout() {
    const box = $("mem-about");
    const i = memState.snap && memTable.current();
    const text = [];
    const acts = [];
    if (!i) text.push(h("p", { class: "muted" }, "Click an app to see more about it or end it. Double-click to show its processes."));
    else if (i.top) text.push(h("b", {}, i.name), h("p", { class: "muted" }, i.top.note));
    else {
      const a = isProc(i) ? memState.snap.apps.find((x) => x.pids.includes(i.pid)) : i;
      if (!a) return;
      const item = startupFor(a.path);
      const u = a.usage;
      text.push(h("b", {}, isProc(i) ? `${i.name}, process ${i.pid} of ${a.name}` : a.name));
      if (a.path) text.push(h("p", { class: "path" }, a.path));
      if (a.hog && !a.protected) {
        const s = memState.snap;
        text.push(h("p", { class: "why" }, a.hog, s.onBattery === true ? ` You’re on battery${s.battery != null ? ` at ${s.battery}%` : ""}, so this shortens how long it lasts.` : ""));
      }
      if (a.flag && !a.protected) text.push(h("p", { class: "why" }, a.flag));
      text.push(h("p", { class: "muted" }, [
        u && u.lastRun ? `Last opened ${age(u.lastRun)}.` : null,
        item && item.enabled ? "Starts when you sign in." : null,
        a.protected ? "Part of Windows or Begone, so Begone won’t end it." : null,
      ].filter(Boolean).join(" ")));
      if (!a.protected) {
        acts.push(["End", "btn btn-sm", () => endApp(a)]);
        if (a.efficient || a.hog || a.group === "background") acts.push([a.efficient ? "Back to normal speed" : "Efficiency mode", "btn btn-sm", () => setEfficiency(a, !a.efficient)]);
      }
      if (item && item.enabled && item.canChange) acts.push(["Stop it starting at sign-in", "btn btn-sm", () => setStartup(item, false)]);
      if (a.path) acts.push(["Open in File Explorer", "btn btn-sm btn-quiet", () => B.openExplorer(a.path)]);
    }
    const sig = `${i ? (i.top ? i.top.key : i.pid || i.key) : ""}|${acts.map((x) => x[0]).join("|")}`;
    let left = box.querySelector(".about-text");
    if (!left || sig !== memState.sig) {
      memState.sig = sig;
      left = h("div", { class: "about-text" });
      box.replaceChildren(left, h("div", { class: "about-acts" }, acts.map(([name, cls, run]) => h("button", { class: cls, type: "button", onclick: run }, name))));
    }
    left.replaceChildren(...text);
  }

  async function setEfficiency(a, on) {
    await change({
      title: on ? `Put ${a.name} in efficiency mode?` : `Return ${a.name} to normal speed?`,
      body: on
        ? [`${a.name} keeps running, at the lowest priority and on the processor’s slowest, most efficient setting. It may take longer to sync or finish what it’s doing.`, "Windows forgets this when the app restarts."]
        : [`${a.name} goes back to normal priority and speed.`],
      ok: on ? "Slow it down" : "Return to normal",
      run: () => call("memory_efficiency", { key: a.key, on }),
      record: on ? `Put ${a.name} in efficiency mode` : `Returned ${a.name} to normal speed`,
      undo: { label: on ? "Back to normal" : "Efficiency mode", call: "memory_efficiency", args: { key: a.key, on: !on } },
    });
    tickMemory();
  }

  async function endApp(a) {
    const body = [
      `${a.name} will close${a.pids.length > 1 ? `, with its ${a.pids.length} processes,` : ""} and free about ${bytes(a.bytes)}. Anything unsaved in it is lost.`,
      a.path ? "You can start it again from the list of changes in Settings." : "Begone can’t start this one again for you.",
    ];
    await change({
      title: `End ${a.name}?`, body, ok: "End it", danger: true,
      run: () => call("memory_end", { key: a.key }),
      record: `Ended ${a.name}`,
      undo: a.path ? { label: "Start again", call: "start_program", args: { path: a.path } } : null,
    });
    tickMemory();
  }

  B.addView("memory", {
    enter: () => {
      renderMemory();
      tickMemory();
      if (!startupState.items) loadStartup(false);
      clearInterval(memState.timer);
      memState.timer = setInterval(() => { if (visible("memory")) tickMemory(); }, 2000);
    },
    leave: () => clearInterval(memState.timer),
    render: renderMemory,
  });

  // ---------------------------------------------------------------- Startup

  const startupState = { items: null, loading: false };
  const lc = (s) => String(s || "").toLowerCase();
  function startupFor(path) {
    if (!path || !startupState.items) return null;
    return startupState.items.find((i) => i.exe && lc(i.exe) === lc(path)) || null;
  }

  async function loadStartup(render) {
    if (startupState.loading) return;
    startupState.loading = true;
    try { startupState.items = await call("startup_list"); } catch (e) { toast(e.message); }
    startupState.loading = false;
    $("nav-startup").textContent = startupState.items ? String(startupState.items.filter((i) => i.enabled).length) : "";
    if (render !== false) B.render();
  }

  // "Sign-in entry, your sign-in list (Run)", without saying "Service" twice.
  const startWhere = (i) => (i.kind === "service" ? i.location : `${KIND_WORD[i.kind] || i.kind}, ${i.location.charAt(0).toLowerCase()}${i.location.slice(1)}`);
  const KIND_WORD = { run: "Sign-in entry", folder: "Startup folder", task: "Scheduled task", service: "Service", policy: "Set by a policy" };

  async function setStartup(item, enabled) {
    const verb = enabled ? "Turn on" : "Stop";
    const body = enabled
      ? [`${item.name} will start again when you sign in.`]
      : [`${item.name} won’t start when you sign in any more. It isn’t uninstalled, and you can still open it yourself.`,
        item.kind === "service" ? "It’s a Windows service, so Begone sets it to start only when something asks for it." : null,
        "You can turn it back on here, or with Undo."];
    await change({
      title: `${verb} ${item.name}${enabled ? " at sign-in" : " starting at sign-in"}?`, body, ok: enabled ? "Turn on" : "Stop it starting",
      run: async () => {
        // Move the switch now; Windows takes a moment, and some entries (tasks,
        // services) take a few seconds. It goes back if Windows refuses.
        const before = item.enabled;
        item.enabled = enabled;
        B.render();
        try {
          Object.assign(item, await call("startup_set", { id: item.id, enabled }));
        } catch (e) {
          item.enabled = before;
          B.render();
          throw e;
        }
      },
      record: `${enabled ? "Turned on" : "Stopped"} ${item.name} at sign-in`,
      undo: { label: "Undo", call: "startup_set", args: { id: item.id, enabled: !enabled } },
    });
    B.render();
  }

  function renderStartup() {
    const items = startupState.items;
    const empty = $("startup-empty");
    if (!items) {
      $("startup-groups").replaceChildren(h("p", { class: "loading-line" }, h("span", { class: "spinner", "aria-hidden": "true" }), "Reading what starts with Windows…"));
      empty.hidden = true;
      return;
    }
    const on = items.filter((i) => i.enabled).length;
    const hidden = items.filter((i) => !i.inSettings);
    $("startup-sub").textContent = `${plural(on, "thing")} start${on === 1 ? "s" : ""} when you sign in. ${count(hidden.length)} of the ${count(items.length)} below aren’t in Windows’ own Startup settings.`;
    const running = new Map();
    for (const a of (memState.snap && memState.snap.apps) || []) if (a.path) running.set(lc(a.path), a);
    const section = (title, note, list) => list.length ? h("section", { class: "section" },
      h("div", { class: "section-head" }, h("h2", {}, title), h("span", { class: "muted num" }, `${list.filter((i) => i.enabled).length} on`)),
      h("p", { class: "fine small" }, note),
      h("ul", { class: "rows" }, ...list.map((i) => {
        const r = i.exe && running.get(lc(i.exe));
        return h("li", { class: `entry sw${i.enabled ? "" : " off"}` },
          toggle(i.enabled, `${i.name} starts at sign-in`, (v) => setStartup(i, v), !i.canChange,
            !i.canChange ? (i.kind === "policy" ? "Set by a policy" : "Needs administrator rights") : null),
          fileTile({ name: "app.exe", path: i.exe || null, dir: false }),
          h("span", { class: "label" },
            h("b", {}, i.name),
            i.missing ? h("span", { class: "note why" }, "Program is gone") : r ? h("span", { class: "note" }, `Running, ${bytes(r.bytes)}`) : null),
          h("span", { class: "from muted" }, `${startWhere(i)}${i.allUsers && !/everyone/i.test(i.location) ? ", for everyone" : ""}`),
          h("span", { class: "real", title: i.command }, i.command));
      }))) : null;
    $("startup-groups").replaceChildren(...[
      section("Shown in Windows Settings", "You can also see these in Settings > Apps > Startup.", items.filter((i) => i.inSettings)),
      section("Not shown in Windows Settings", "Scheduled tasks, services and other places programs add themselves.", hidden),
    ].filter(Boolean));
    empty.hidden = items.length > 0;
    if (!items.length) empty.replaceChildren(h("p", { class: "empty-title" }, "Nothing starts when you sign in."));
  }

  B.addView("startup", {
    enter: () => { renderStartup(); loadStartup(); if (!memState.snap) tickMemory(); },
    render: renderStartup,
  });

  // ---------------------------------------------------------------- Mic and camera

  let devices = null;
  const DEVICE_WORD = { microphone: "microphone", webcam: "camera", location: "location" };
  const deviceWord = (d) => DEVICE_WORD[d.id] || d.name.toLowerCase();
  async function loadPrivacy() {
    try { devices = await call("privacy_list"); } catch (e) { toast(e.message); }
    const live = (devices || []).some((d) => d.apps.some((a) => a.inUse));
    $("nav-privacy").textContent = live ? "In use" : "";
    if (B.state.view === "privacy") renderPrivacy();
  }

  async function setAccess(device, target, allow, label) {
    const what = deviceWord(device);
    const body = target === "device"
      ? [allow ? `Apps you allow below can use your ${what} again.` : `No app on this account can use your ${what} until you turn this back on.`]
      : target === "desktop"
        ? [allow ? `Desktop apps can ask for your ${what} again.` : `Every desktop app (Zoom, Discord, browsers and the like) loses your ${what} together. Windows has one switch for all of them.`]
        : [allow ? `${label} can use your ${what} again.` : `${label} won’t be able to use your ${what}.`];
    body.push("Apps that are using it right now may need to restart to notice.");
    await change({
      title: `${allow ? "Allow" : "Block"} ${target === "device" ? `your ${what}` : `${label}`}?`, body, ok: allow ? "Allow" : "Block",
      run: async () => { devices = await call("privacy_set", { switch: { device: device.id, target, allow } }); },
      record: `${allow ? "Allowed" : "Blocked"} ${target === "device" ? `the ${what}` : `${what} for ${label}`}`,
      undo: { label: "Undo", call: "privacy_set", args: { switch: { device: device.id, target, allow: !allow } } },
    });
    renderPrivacy();
  }

  // One device at a time: a bar across the top picks microphone, camera or location.
  let privacyTab = null;
  // A program that updates into a new folder is listed once per version:
  // show it once, with its latest use.
  function onePerApp(apps) {
    const seen = new Set();
    return apps.filter((a) => {
      if (!a.desktop) return true;
      const key = a.name.toLowerCase();
      if (seen.has(key) || (a.gone && apps.some((x) => !x.gone && x.desktop && x.name.toLowerCase() === key))) return false;
      seen.add(key);
      return true;
    });
  }
  function renderPrivacy() {
    const box = $("devices");
    if (!devices) { box.replaceChildren(h("p", { class: "loading-line" }, h("span", { class: "spinner", "aria-hidden": "true" }), "Reading Windows’ records…")); return; }
    if (!devices.some((d) => d.id === privacyTab)) {
      const live = devices.find((d) => d.apps.some((x) => x.inUse));
      privacyTab = (live || devices[0] || {}).id || null;
    }
    const bar = h("div", { class: "seg", role: "tablist", "aria-label": "Device" }, ...devices.map((d) => {
      const on = d.id === privacyTab;
      const inUse = d.apps.some((x) => x.inUse);
      return h("button", {
        type: "button", role: "tab", "aria-selected": String(on),
        onclick: () => { privacyTab = d.id; renderPrivacy(); },
      },
      inUse ? h("span", { class: "seg-live", title: "In use now" }) : null,
      h("span", {}, d.name),
      h("small", {}, d.machineBlocked || !d.allowed ? "Off" : String(onePerApp(d.apps).length)));
    }));
    box.replaceChildren(bar, ...devices.filter((d) => d.id === privacyTab).map((d) => {
      const what = deviceWord(d);
      const apps = [...d.apps].sort((a, b) => (b.inUse - a.inUse) || ((b.lastStart || 0) - (a.lastStart || 0)));
      const list = onePerApp(apps);
      const on = d.allowed && !d.machineBlocked;
      const desk = list.filter((a) => a.desktop);
      const names = desk.slice(0, 3).map((a) => a.name);
      const more = desk.length - names.length;
      const who = !desk.length ? "Programs you install yourself, not from the Microsoft Store"
        : more > 0 ? `${names.join(", ")} and ${more} more` : names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}` : names[0];
      const row = (a) => h("li", { class: "entry app-row", title: a.path || null },
        a.desktop || !a.appId ? fileTile({ name: "app.exe", path: a.path || null, dir: false }) : appGlyph({ id: a.appId, name: a.name }),
        h("span", { class: "label" }, h("b", {}, a.name), a.gone ? h("span", { class: "note" }, "No longer on this PC") : null),
        a.inUse ? h("span", {}, h("span", { class: "tag live" }, "Using it now")) : h("span", { class: "muted" }, a.lastStart ? `Used ${age(a.lastStart)}` : "Never used it"),
        a.desktop ? h("span", { class: "muted end" }, a.gone ? "" : d.desktopAllowed && on ? "On with desktop apps" : "Off with desktop apps")
          : h("span", { class: "end" }, toggle(a.allowed, `${a.name} can use your ${what}`, (v) => setAccess(d, a.id, v, a.name), !on)));
      const group = (title, rows) => (rows.length ? h("div", {}, h("h3", {}, title), h("ul", { class: "rows" }, ...rows.map(row))) : null);
      fetchAppIcons(list.filter((a) => a.appId).map((a) => ({ id: a.appId })));
      return h("section", { class: `device${on ? "" : " off"}` },
        h("ul", { class: "rows access" },
          h("li", { class: "entry acc" },
            h("span", { class: "label" }, h("b", {}, `Let apps use your ${what}`), h("span", { class: "note" }, d.machineBlocked
              ? `An administrator or a policy turned the ${what} off for everyone. Change it in Windows Settings > Privacy & security.`
              : "Turn this off and no app can use it.")),
            d.machineBlocked ? h("span", { class: "tag" }, "Off for this whole PC") : toggle(d.allowed, `Let apps use your ${what}`, (v) => setAccess(d, "device", v))),
          h("li", { class: "entry acc" },
            h("span", { class: "label" }, h("b", {}, "Let desktop apps use it"), h("span", { class: "note" }, `${who}. Windows has one switch for all of them.`)),
            toggle(d.desktopAllowed, `Let desktop apps use your ${what}`, (v) => setAccess(d, "desktop", v, "desktop apps"), !on))),
        group(`Apps that used your ${what}`, list.filter((a) => a.inUse || a.lastStart)),
        group("Apps that asked but never used it", list.filter((a) => !a.inUse && !a.lastStart)),
        list.length ? null : h("p", { class: "fine" }, `No app has used your ${what}.`));
    }));
  }

  B.addView("privacy", {
    enter: () => { renderPrivacy(); loadPrivacy(); },
    render: renderPrivacy,
  });

  // ---------------------------------------------------------------- Pen drives

  let disks = null;
  async function loadDisks() {
    $("usb-refresh").disabled = true;
    try { disks = await call("usb_list"); } catch (e) { disks = []; toast(e.message); }
    $("usb-refresh").disabled = false;
    $("nav-usb").textContent = disks && disks.length ? String(disks.length) : "";
    if (B.state.view === "usb") renderDisks();
  }
  $("usb-refresh").addEventListener("click", loadDisks);
  $("usb-admin").addEventListener("click", B.restartAsAdmin);

  function renderDisks() {
    const elevated = B.state.info && B.state.info.elevated;
    $("usb-rights").hidden = Boolean(elevated) || !disks || !disks.length;
    const box = $("disks");
    if (!disks) { box.replaceChildren(h("p", { class: "loading-line" }, h("span", { class: "spinner", "aria-hidden": "true" }), "Looking for drives…")); $("usb-empty").hidden = true; return; }
    $("usb-empty").hidden = disks.length > 0;
    $("usb-empty").replaceChildren(h("p", { class: "empty-title" }, "No pen drive or memory card is plugged in."),
      h("p", {}, "Plug one in, then choose Look again. A drive Windows can’t read still shows up here."));
    box.replaceChildren(...disks.map((d) => {
      const vols = d.volumes.filter((v) => v.letter);
      const used = vols.reduce((t, v) => t + (v.size - v.free), 0);
      const canFormat = d.allowed && vols.length === 1 && d.style !== "RAW";
      return h("li", { class: `disk${d.allowed ? "" : " refused"}` },
        h("div", { class: "disk-head" },
          h("span", { class: "disk-name" }, h("b", {}, vols[0] && vols[0].label ? vols[0].label : d.name),
            h("span", { class: "muted small" }, `${d.name}, ${bytes(d.size)}, ${d.bus}`)),
          h("span", { class: "muted" }, vols.length ? vols.map((v) => `${v.letter}:`).join(" ") : "No letter")),
        vols.length ? h("span", { class: "meter", "aria-hidden": "true" }, h("i", { style: `width:${Math.max(1, (100 * used) / d.size)}%` })) : null,
        h("p", { class: "note" }, vols.length
          ? vols.map((v) => `${v.letter}: ${v.fs || "unknown format"}, ${bytes(v.free)} free of ${bytes(v.size)}`).join(". ")
          : d.style === "RAW" ? "Windows can’t read it: no partition table. Repair sets it up again." : "No part of it has a drive letter."),
        d.readOnly ? h("p", { class: "note warn" }, "Write-protected. If it has a lock switch on its side, slide it off first. Repair tries to clear the software lock.") : null,
        d.refused ? h("p", { class: "note" }, d.refused) : null,
        d.allowed ? h("div", { class: "row-actions" },
          canFormat ? h("button", { class: "btn", type: "button", onclick: () => formatDialog(d, false) }, "Format") : null,
          h("button", { class: d.needsRepair ? "btn btn-primary" : "btn btn-quiet", type: "button", onclick: () => formatDialog(d, true) }, "Repair")) : null);
    }));
  }

  let formatting = false;
  function formatDialog(d, repair) {
    const dlg = $("fmt");
    const vols = d.volumes.filter((v) => v.letter);
    const where = vols.length ? `${vols.map((v) => `${v.letter}:`).join(" ")} ` : "";
    $("fmt-title").textContent = repair ? `Repair ${d.name}?` : `Format ${where}${vols[0] && vols[0].label ? `(${vols[0].label})` : d.name}?`;
    $("fmt-drive").textContent = `${d.name}, ${bytes(d.size)}, ${d.bus}${where ? `, drive ${where.trim()}` : ""}`;
    $("fmt-what").textContent = repair
      ? "Repair wipes the whole drive, writes a new partition table and makes one partition across all of it. Use it when Windows says the drive needs formatting, shows the wrong size, or won’t format it. Everything on it is lost."
      : "Formatting erases everything on this drive and sets it up fresh. It can’t be undone.";
    const big = d.size > 32 * 1024 ** 3;
    const fat = $("fmt-fs").querySelector('option[value="FAT32"]');
    fat.disabled = big;
    fat.textContent = big ? "FAT32 (only for drives of 32 GB or less)" : "FAT32 (older devices, files up to 4 GB)";
    if (big && $("fmt-fs").value === "FAT32") $("fmt-fs").value = "exFAT";
    $("fmt-typed").value = "";
    $("fmt-error").hidden = true;
    $("fmt-steps").hidden = true;
    $("fmt-steps").replaceChildren();
    $("fmt-fields").hidden = false;
    $("fmt-cancel").textContent = "Cancel";
    $("fmt-cancel").disabled = false;
    const go = $("fmt-go");
    go.hidden = false;
    go.textContent = repair ? "Repair and erase" : "Format and erase";
    const check = () => {
      const lim = $("fmt-fs").value === "NTFS" ? 32 : 11;
      $("fmt-label").maxLength = lim;
      if ($("fmt-label").value.length > lim) $("fmt-label").value = $("fmt-label").value.slice(0, lim);
      go.disabled = formatting || $("fmt-typed").value.trim() !== "ERASE" || !/^[A-Za-z0-9 _-]+$/.test($("fmt-label").value);
    };
    $("fmt-typed").oninput = check;
    $("fmt-label").oninput = check;
    $("fmt-fs").onchange = check;
    check();
    go.onclick = async () => {
      if (go.disabled) return;
      formatting = true;
      check();
      $("fmt-fields").hidden = true;
      $("fmt-error").hidden = true;
      $("fmt-cancel").disabled = true;
      const steps = $("fmt-steps");
      steps.hidden = false;
      steps.replaceChildren();
      const unlisten = await listen("usb-step", (e) => {
        for (const li of steps.children) li.classList.add("done");
        steps.append(h("li", {}, String(e.payload)));
      });
      const fs = $("fmt-fs").value;
      const label = $("fmt-label").value.trim();
      try {
        disks = await call("usb_format", { request: {
          number: d.number, uniqueId: d.uniqueId, size: d.size, fs, label, repair, full: $("fmt-full").checked, typed: $("fmt-typed").value.trim(),
        } });
        for (const li of steps.children) li.classList.add("done");
        steps.append(h("li", { class: "done ok" }, `Done. ${label} is ready as ${fs}.`));
        changes.unshift({ id: Math.random().toString(36).slice(2), at: nowSecs(), text: `${repair ? "Repaired" : "Formatted"} ${d.name} as ${fs} (${label})`, undo: null, undone: false });
        saveChanges();
        logEvent(`usb ${repair ? "repaired" : "formatted"} ${d.number}`);
      } catch (e) {
        $("fmt-error").textContent = e.message;
        $("fmt-error").hidden = false;
        loadDisks();
      }
      unlisten();
      formatting = false;
      go.hidden = true;
      $("fmt-cancel").disabled = false;
      $("fmt-cancel").textContent = "Close";
      renderDisks();
    };
    dlg.oncancel = (e) => { if (formatting) e.preventDefault(); };
    dlg.showModal();
    $("fmt-typed").focus();
  }

  B.addView("usb", {
    enter: () => { renderDisks(); loadDisks(); },
    render: renderDisks,
  });

  // ---------------------------------------------------------------- Settings

  const DATA = {
    scans: { name: "Saved scans", note: "The last scan and the list of earlier scans on Overview." },
    search: { name: "Fetch index", note: "The list of files Fetch searches, saved so Begone doesn’t read your drives again at every start. Clearing it makes Fetch read every drive again next time." },
    webview: { name: "Window cache", note: "Files the app’s window keeps, like any browser. Clearing it also forgets the window’s own settings." },
    changes: { name: "Changes list", note: "The list below. Clearing it removes the Undo buttons, not the changes." },
    prefs: { name: "Your choices", note: "The drive or folder you picked to scan." },
  };
  let stored = null;
  let update = { state: "idle" };

  async function loadStored() {
    try { stored = await call("storage_info"); } catch { stored = null; }
    if (B.state.view === "settings") renderSettings();
  }

  async function clearData(id) {
    const d = DATA[id];
    const ok = await confirmBox({ title: `Clear ${d.name.toLowerCase()}?`, body: [d.note], ok: "Clear" });
    if (!ok) return;
    try {
      await call("storage_clear", { what: id });
      if (id === "scans") B.forgetScans();
      if (id === "prefs") B.forgetPrefs();
      if (id === "changes") changes = [];
      if (id === "search") { fetchState.started = false; fetchState.status = null; fetchState.results = null; }
      toast(`Cleared ${d.name.toLowerCase()}.`);
    } catch (e) { toast(e.message); }
    loadStored();
  }

  async function checkUpdate() {
    update = { state: "checking" };
    renderSettings();
    try {
      const info = await call("update_check");
      update = { state: info.newer ? "available" : "current", info };
    } catch (e) {
      update = { state: "failed", error: e.message };
    }
    renderSettings();
  }

  async function installUpdate() {
    const info = update.info;
    const ok = await confirmBox({
      title: `Update to Begone ${info.latest}?`,
      body: [`Begone downloads ${info.size ? bytes(info.size) : "the new version"} from GitHub, checks it against the release’s checksum, then closes, swaps in the new files and opens again.`,
        "The holding area, your saved scans and your settings stay as they are."],
      ok: "Update now",
    });
    if (!ok) return;
    update = { state: "installing", info };
    renderSettings();
    const unlisten = await listen("update-step", (e) => { update.step = String(e.payload); renderSettings(); });
    try {
      await call("update_install", { version: info.latest });
      update.step = "Restarting…";
    } catch (e) {
      update = { state: "failed", error: e.message, info };
    }
    unlisten();
    renderSettings();
  }

  function renderSettings() {
    // Updates
    const v = B.state.info && B.state.info.version;
    const body = $("upd-body");
    const btn = $("upd-check");
    btn.disabled = update.state === "checking" || update.state === "installing";
    const lines = [h("p", { class: "fine" }, v ? `You have Begone ${v}.` : "")];
    if (update.state === "checking") lines.push(h("p", { class: "loading-line" }, h("span", { class: "spinner", "aria-hidden": "true" }), "Checking GitHub for a newer release…"));
    if (update.state === "current") lines.push(h("p", {}, `You’re up to date. ${update.info.latest} is the newest release.`));
    if (update.state === "failed") lines.push(h("p", { class: "error" }, update.error));
    if (update.state === "available" || update.state === "installing") {
      const i = update.info;
      lines.push(h("div", { class: "update-card" },
        h("div", {},
          h("b", {}, `Begone ${i.latest} is out`),
          i.published ? h("span", { class: "muted" }, `, released ${age(i.published)}`) : null),
        i.notes ? h("pre", { class: "notes" }, i.notes) : null,
        update.state === "installing"
          ? h("p", { class: "loading-line" }, h("span", { class: "spinner", "aria-hidden": "true" }), update.step || "Starting…")
          : h("div", { class: "row-actions" }, h("button", { class: "btn btn-primary", type: "button", onclick: installUpdate }, "Update now"))));
    }
    body.replaceChildren(...lines);

    // Stored data
    const list = stored || [];
    const total = list.reduce((t, x) => t + x.bytes, 0);
    $("data-total").textContent = stored ? `${bytes(total)} in all` : "";
    $("nav-settings").textContent = update.state === "available" ? "Update" : "";
    $("data-list").replaceChildren(...list.map((x) => h("li", { class: "entry" },
      h("span", { class: "label" }, h("b", {}, DATA[x.id] ? DATA[x.id].name : x.id), h("span", { class: "note small" }, DATA[x.id] ? DATA[x.id].note : "")),
      h("span", { class: "size" }, bytes(x.bytes)),
      h("button", { class: "btn btn-sm", type: "button", disabled: x.bytes === 0, onclick: () => clearData(x.id) }, "Clear"))));

    // Changes
    $("changes-empty").hidden = changes.length > 0;
    $("changes").replaceChildren(...changes.slice(0, 50).map((c) => h("li", { class: `entry${c.undone ? " undone" : ""}` },
      h("span", { class: "label" }, h("b", {}, c.text), h("span", { class: "note small" }, `${age(c.at)}${c.undone ? ". Undone" : c.undo ? "" : ". Can’t be undone"}`)),
      c.undo && !c.undone ? h("button", { class: "btn btn-sm", type: "button", onclick: () => undoChange(c.id) }, c.undo.label || "Undo") : null)));
  }
  $("upd-check").addEventListener("click", checkUpdate);

  $("star-btn").addEventListener("click", () => call("open_repo").catch((e) => toast(e.message)));

  // Feedback: stars and a review, opened as a GitHub issue to post.
  (() => {
    const form = $("fb");
    const stars = () => Number((form.querySelector('input[name="stars"]:checked') || {}).value || 0);
    form.addEventListener("change", () => { $("fb-send").disabled = !stars(); });
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      if (!stars()) return;
      try {
        await call("send_feedback", { stars: stars(), review: $("fb-text").value });
        $("fb-note").textContent = "Opened in your browser. Press Submit there to post it. Thank you!";
      } catch (err) { toast(err.message); }
    });
  })();

  B.addView("settings", {
    enter: () => { renderSettings(); loadStored(); if (window.BegoneFetchBar) window.BegoneFetchBar.refresh(); },
    render: renderSettings,
  });

  // ---------------------------------------------------------------- Start

  call("load_state", { key: "changes" }).then((c) => { if (Array.isArray(c)) changes = c; }).catch(swallow);
  // A quiet look for a newer release soon after starting: only the sidebar's
  // "Update" mark shows it, and nothing downloads until you choose to.
  setTimeout(async () => {
    if (update.state !== "idle" && update.state) return;
    try {
      const info = await call("update_check");
      if (info.newer && (!update.state || update.state === "idle")) { update = { state: "available", info }; renderSettings(); }
    } catch (e) { /* offline or rate-limited: try again next start */ }
  }, 20000);
  // The mic and camera dot in the sidebar, and Fetch's index when Begone has the rights to read it fast.
  setTimeout(() => { loadPrivacy(); if (B.state.info && B.state.info.elevated) startIndex(false); }, 1500);

  // CI: a picture of each new screen.
  B.addSnaps(async (snap) => {
    B.show("fetch");
    for (let i = 0; i < 300 && (!fetchState.status || fetchState.status.state === "building"); i += 1) await wait(1000);
    $("fetch-q").value = "notepad";
    fetchState.results = null;
    runSearch();
    for (let i = 0; i < 100 && !fetchState.results; i += 1) await wait(100);
    await wait(300);
    logEvent(`fetch ${fetchState.results ? `${fetchState.results.total} hits, ${fetchState.results.apps.length} apps, ${fetchState.results.micros} us` : "no results"}; index ${JSON.stringify(fetchState.status)}`);
    for (let i = 0; i < 15 && fetchState.results && fetchState.results.apps.some((a) => !appIcons.has(a.id)); i += 1) await wait(100);
    logEvent(`fetch icons ${fetchState.results ? fetchState.results.apps.filter((a) => appIcons.get(a.id)).length : 0} of ${fetchState.results ? fetchState.results.apps.length : 0}`);
    await snap("fetch");
    $("fetch-q").value = "begone sample";
    fetchState.results = null;
    runSearch();
    for (let i = 0; i < 100 && !fetchState.results; i += 1) await wait(100);
    await wait(300);
    logEvent(`fetch types ${[...new Set((fetchState.results ? fetchState.results.hits : []).filter((x) => !x.dir).map((x) => window.BegoneTypes.extOf(x.name)))].join(" ")}; file icons ${window.BegoneTypes.loaded()}`);
    await snap("fetch-types");
    B.show("memory");
    await wait(2500);
    // CPU averages settle over a few snapshots.
    await wait(6000);
    logEvent(`memory ${memState.snap ? `${memState.snap.apps.length} apps, ${memState.snap.apps.filter((a) => a.flag).length} flagged, ${memState.snap.apps.filter((a) => a.hog).length} busy, battery ${memState.snap.onBattery}` : "none"}`);
    await snap("memory");
    memTable.reveal(["g:background"]);
    logEvent(`memory rows ${memTable.count()}`);
    B.show("startup");
    for (let i = 0; i < 60 && !startupState.items; i += 1) await wait(500);
    logEvent(`startup ${startupState.items ? startupState.items.length : "none"} items`);
    await snap("startup");
    B.show("privacy");
    await wait(1500);
    logEvent(`privacy ${devices ? devices.map((d) => `${d.id} ${d.apps.length}`).join(", ") : "none"}`);
    await snap("privacy");
    B.show("usb");
    for (let i = 0; i < 60 && !disks; i += 1) await wait(500);
    logEvent(`usb ${disks ? disks.map((d) => `${d.name} ${d.bus} allowed=${d.allowed}`).join("; ") : "none"}`);
    await snap("pendrives");
    // Only ever the build machine's virtual test disk, never a real drive.
    const vhd = (disks || []).find((d) => d.allowed && d.bus === "File Backed Virtual");
    if (vhd) {
      formatDialog(vhd, true);
      $("fmt-typed").value = "ERASE";
      $("fmt-label").value = "BEGONE";
      $("fmt-typed").dispatchEvent(new Event("input"));
      await snap("pendrive-format");
      $("fmt-go").click();
      for (let i = 0; i < 240 && formatting; i += 1) await wait(500);
      logEvent(`usb format ${$("fmt-error").hidden ? "worked" : `failed: ${$("fmt-error").textContent}`}`);
      await snap("pendrive-formatted");
      $("fmt").close();
    }
    B.show("settings");
    await wait(1200);
    await snap("settings");
  });
})();
