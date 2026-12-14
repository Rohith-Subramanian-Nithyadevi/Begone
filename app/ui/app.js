// Begone desktop app: the window's behaviour.
//
// Inside the app, every action goes to the Rust side (src-tauri/src/main.rs):
// the space walk runs there, and scans, removes, put-backs and deletes go
// through the `begone` program. Opened anywhere else, the page uses the
// example data in demo-data.js so the design can be worked on in a browser.
"use strict";

(() => {
  const tauri = window.__TAURI__;
  const inApp = Boolean(tauri && tauri.core && tauri.core.invoke);
  const demo = window.BEGONE_DEMO;
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));

  // ---------- Talking to the app ----------

  const demoState = demo ? { held: structuredClone(demo.held) } : { held: { folder: "", items: [] } };
  const demoCalls = {
    app_info: async () => ({ cliPath: null, cliVersion: null, isWindows: false, elevated: false, demo: true }),
    drives: async () => structuredClone(demo.drives),
    pick_folder: async () => "C:\\Users\\you\\Downloads",
    space_scan: async ({ target }) => {
      for (let i = 1; i <= 6; i += 1) {
        await wait(220);
        emitDemo("space-progress", { files: 140000 * i, bytes: 30 * 1024 ** 3 * i });
      }
      return structuredClone(demo.space(target));
    },
    cancel_space: async () => {},
    space_folder: async ({ path }) => {
      await wait(200);
      const k = Array.from({ length: 24 }, (_, i) => ({ n: `file-${i + 1}.dat`, s: (900 - i * 30) * 1024, f: 1, file: true }));
      return { n: path, s: k.reduce((a, c) => a + c.s, 0), f: k.length, k };
    },
    wincleanup_list: async () => {
      await wait(300);
      return [
        { id: "recycle", name: "Recycle Bin", note: "Files you deleted. Emptying it removes them for good.", bytes: 2.1 * 1024 ** 3, files: 412, admin: false, cost: "You can't get these files back afterwards.", unmeasured: false },
        { id: "temp", name: "Temporary files", note: "Files apps left in the temporary folders. Like Windows, Begone only removes those untouched for a week.", bytes: 1.4 * 1024 ** 3, files: 9120, admin: false, unmeasured: false },
        { id: "thumbs", name: "Thumbnails", note: "Small previews File Explorer keeps of your pictures and videos. It makes them again as you browse.", bytes: 310 * 1024 ** 2, files: 9, admin: false, unmeasured: false },
        { id: "delivery", name: "Delivery Optimization files", note: "Pieces of updates your PC kept to share with other PCs.", bytes: 3.2 * 1024 ** 3, files: 88, admin: true, unmeasured: false },
        { id: "winupdate", name: "Downloaded Windows updates", note: "Update files Windows downloaded (SoftwareDistribution). Windows downloads again anything it still needs.", bytes: 1.9 * 1024 ** 3, files: 340, admin: true, unmeasured: false },
        { id: "updatecleanup", name: "Old versions of updated system files", note: "Copies of system files Windows kept after updates (the component store). Check it to see what can go.", bytes: null, files: 0, admin: true, cost: "Updates already installed can't be uninstalled afterwards.", unmeasured: true },
        { id: "windowsold", name: "Previous Windows installation", note: "Windows.old: your earlier Windows, kept after an upgrade.", bytes: 18.6 * 1024 ** 3, files: 120000, admin: true, cost: "You can't go back to the earlier version of Windows afterwards.", unmeasured: false },
      ];
    },
    wincleanup_run: async ({ ids }) => { await wait(1200); return { done: ids, skipped: 3, notes: ["3 files were left because an app had them open."] }; },
    component_store_check: async () => { await wait(1500); return { actualSize: 7.9 * 1024 ** 3, sharedWithWindows: 5.4 * 1024 ** 3, backups: 2.0 * 1024 ** 3, cache: 420 * 1024 ** 2, reclaimablePackages: 3, recommended: true }; },
    paths_exist: async ({ paths }) => paths.map(() => true),
    restart_as_admin: async () => { throw new Error("Restarting as administrator works in the Begone app on Windows."); },
    save_state: async ({ key, value }) => { try { localStorage.setItem(`begone-${key}`, JSON.stringify(value)); } catch { /* full */ } },
    load_state: async ({ key }) => { try { return JSON.parse(localStorage.getItem(`begone-${key}`)); } catch { return null; } },
    scan: async () => { await wait(1600); return structuredClone(demo.report); },
    held: async () => structuredClone(demoState.held),
    move_to_holding: async ({ items }) => {
      const done = [];
      for (const [i, it] of items.entries()) {
        await wait(250);
        const f = demo.report.findings.find((x) => x.path === it.path);
        demoState.held.items.unshift({
          id: Math.random().toString(16).slice(2, 14),
          original: it.path,
          stored: `${demoState.held.folder}\\items\\${leaf(it.path)}`,
          size_bytes: f ? f.size_bytes : 0,
          moved_at: nowSecs(),
          reason: it.reason,
        });
        done.push(it.path);
        emitDemo("batch-progress", { done: i + 1, total: items.length });
      }
      return { done, failed: [], held: structuredClone(demoState.held) };
    },
    put_back: async ({ id }) => {
      await wait(300);
      demoState.held.items = demoState.held.items.filter((e) => e.id !== id);
      return structuredClone(demoState.held);
    },
    delete_for_good: async ({ ids }) => {
      await wait(400);
      demoState.held.items = demoState.held.items.filter((e) => !ids.includes(e.id));
      return { done: ids, failed: [], held: structuredClone(demoState.held) };
    },
    show_in_explorer: async () => { throw new Error("File Explorer opens from the Begone app on Windows."); },
    open_apps_settings: async () => { throw new Error("Apps settings open from the Begone app on Windows."); },
    capture: async () => {},
  };

  const demoListeners = {};
  function emitDemo(name, payload) { for (const cb of demoListeners[name] || []) cb({ payload }); }

  async function call(name, args = {}) {
    if (inApp) {
      try {
        return await tauri.core.invoke(name, args);
      } catch (e) {
        throw new Error(typeof e === "string" ? e : (e && e.message) || String(e));
      }
    }
    return demoCalls[name](args);
  }

  function listen(name, cb) {
    if (inApp && tauri.event) return tauri.event.listen(name, cb);
    (demoListeners[name] = demoListeners[name] || []).push(cb);
    return Promise.resolve(() => { demoListeners[name] = demoListeners[name].filter((x) => x !== cb); });
  }

  // Lines for CI's check that the window works (written only when BEGONE_LOG is set).
  const logEvent = (message) => { if (inApp) tauri.core.invoke("log_event", { message }).catch(() => {}); };
  window.addEventListener("error", (e) => logEvent(`error: ${e.message} at ${e.filename}:${e.lineno}`));
  window.addEventListener("unhandledrejection", (e) => logEvent(`error: ${e.reason}`));

  // ---------- State ----------

  const state = {
    info: null,
    drives: [],
    prefs: { target: null, folder: null, infoClosed: false },
    last: null, // { target, label, scannedAt, space, report }
    history: [],
    held: { folder: "", items: [] },
    view: "overview",
    spaceStack: [], // nodes from the scan's root down to the folder on screen
    scope: "target",
    query: "",
    sort: "size",
    selected: new Set(), // finding paths
    open: new Set(), // finding ids with details open
    collapsed: new Set(), // category keys
    busy: false,
  };

  // What Begone found, by the category people see.
  const CATS = [
    { key: "leftover", name: "Leftovers", note: "Folders from apps that are no longer installed.", color: "var(--leftover)" },
    { key: "cache", name: "Caches", note: "Data apps and games build again by themselves when needed.", color: "var(--cache)" },
    { key: "logs", name: "Logs and crash reports", note: "Only read when something goes wrong.", color: "var(--logs)" },
    { key: "temp", name: "Temporary files", note: "Left behind by installers and programs.", color: "var(--temp)" },
    { key: "unused", name: "Apps you haven’t opened in a while", note: "Remove these with their own uninstaller, so Windows stays in step.", color: "var(--unused)" },
    { key: "unknown", name: "Folders Begone can’t explain", note: "No known owner, but something still writes to them. Look before you remove.", color: "var(--unknown)" },
  ];
  const CAT = Object.fromEntries(CATS.map((c) => [c.key, c]));
  function catOf(f) {
    if (f.kind === "Leftover") return "leftover";
    if (f.kind === "UnusedApp") return "unused";
    if (f.kind === "UnknownActive") return "unknown";
    if (f.category === "Logs" || f.category === "CrashDumps") return "logs";
    if (f.category === "Temp") return "temp";
    return "cache";
  }
  const CACHE_WORDS = { Cache: "cache", ShaderCache: "shader cache", Logs: "logs", CrashDumps: "crash dumps", Temp: "temporary files" };

  // Parts of a drive, in the order the bar shows them.
  const GROUPS = [
    { key: "system", name: "Windows and system", color: "var(--g-system)" },
    { key: "apps", name: "Apps and app data", color: "var(--g-apps)" },
    { key: "games", name: "Games", color: "var(--g-games)" },
    { key: "files", name: "Your files", color: "var(--g-files)" },
    { key: "memory", name: "Memory and sleep files", color: "var(--g-memory)" },
    { key: "recycle", name: "Recycle Bin", color: "var(--g-recycle)" },
    { key: "other", name: "Other folders", color: "var(--g-other)" },
    { key: "hidden", name: "Couldn’t look inside", color: "var(--g-hidden)" },
  ];
  const GROUP = Object.fromEntries(GROUPS.map((g) => [g.key, g]));

  // ---------- Small helpers ----------

  const $ = (id) => document.getElementById(id);

  function h(tag, attrs = {}, ...children) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v == null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "style") el.style.cssText = v;
      else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
      else if (k === "checked" || k === "disabled") el[k] = Boolean(v);
      else el.setAttribute(k, v === true ? "" : v);
    }
    for (const c of children.flat()) {
      if (c == null || c === false) continue;
      el.append(c instanceof Node ? c : document.createTextNode(String(c)));
    }
    return el;
  }

  const SVG = "http://www.w3.org/2000/svg";
  function icon(d) {
    const s = document.createElementNS(SVG, "svg");
    s.setAttribute("viewBox", "0 0 16 16");
    s.setAttribute("aria-hidden", "true");
    const p = document.createElementNS(SVG, "path");
    p.setAttribute("d", d);
    p.setAttribute("fill", "none");
    p.setAttribute("stroke", "currentColor");
    p.setAttribute("stroke-width", "1.4");
    p.setAttribute("stroke-linecap", "round");
    p.setAttribute("stroke-linejoin", "round");
    s.append(p);
    return s;
  }
  const ICON_FOLDER = "M2 4.5h4l1.5 1.5H14v6.5H2z M9 9.5h3.5 M11 8l1.5 1.5L11 11";
  const ICON_CHEV = "M4 6l4 4 4-4";

  function bytes(n) {
    if (!Number.isFinite(n) || n < 1024) return `${Math.max(0, Math.round(n || 0))} B`;
    const units = ["KB", "MB", "GB", "TB"];
    let v = n / 1024;
    let i = 0;
    while (v >= 1024 && i < units.length - 1) { v /= 1024; i += 1; }
    return `${v >= 100 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
  }

  const count = (n) => Number(n || 0).toLocaleString();
  const plural = (n, one, many = `${one}s`) => `${count(n)} ${n === 1 ? one : many}`;
  const nowSecs = () => Math.floor(Date.now() / 1000);
  const pct = (part, whole) => (whole > 0 ? (100 * part) / whole : 0);

  function age(unix) {
    if (!unix) return null;
    const secs = nowSecs() - unix;
    if (secs < 90) return "just now";
    if (secs < 3600) return `${Math.round(secs / 60)} minutes ago`;
    const days = Math.floor(secs / 86400);
    if (days <= 0) return `${plural(Math.round(secs / 3600), "hour")} ago`;
    if (days === 1) return "yesterday";
    if (days < 14) return `${days} days ago`;
    if (days < 60) return `${Math.round(days / 7)} weeks ago`;
    const months = Math.floor(days / 30.44);
    if (months < 12) return `${months} months ago`;
    const y = Math.floor(months / 12);
    const m = months % 12;
    return `${plural(y, "year")}${m ? ` ${plural(m, "month")}` : ""} ago`;
  }

  function date(unix) {
    if (!unix) return null;
    return new Date(unix * 1000).toLocaleString(undefined, { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });
  }

  const leaf = (p) => String(p).split(/[\\/]/).filter(Boolean).pop() || String(p);
  const lower = (s) => String(s).toLowerCase();
  const join = (base, name) => (/[\\/]$/.test(base) ? base + name : `${base}\\${name}`);
  const norm = (p) => lower(p).replace(/[\\/]+$/, "");
  const isUnder = (path, root) => {
    const p = norm(path);
    const r = norm(root);
    return p === r || p.startsWith(`${r}\\`) || (/^[a-z]:$/.test(r) && p.startsWith(`${r}\\`));
  };
  const segsOf = (p) => lower(p).replace(/^[a-z]:/, "").split(/[\\/]/).filter(Boolean);
  const driveOf = (p) => (String(p).match(/^[A-Za-z]:/) || [""])[0].toUpperCase();

  function where(p) {
    const parts = String(p).split("\\");
    parts.pop();
    const i = parts.findIndex((x) => /^(AppData|Documents|Saved Games|Program Files.*|ProgramData)$/i.test(x));
    return (i >= 0 ? parts.slice(i) : parts).join("\\");
  }

  function nameOf(f) {
    if (f.kind === "UnusedApp" && f.owner) return f.owner;
    if (f.kind === "Cache") {
      const what = CACHE_WORDS[f.category] || "cache";
      return f.owner ? `${f.owner} ${what}` : what.charAt(0).toUpperCase() + what.slice(1);
    }
    return leaf(f.path);
  }

  const heldEntryFor = (path) => state.held.items.find((e) => lower(e.original) === lower(path));

  let toastTimer = null;
  function toast(text, action) {
    const t = $("toast");
    $("toast-text").textContent = text;
    const btn = $("toast-action");
    btn.hidden = !action;
    btn.onclick = null;
    if (action) {
      btn.textContent = action.label;
      btn.onclick = () => { t.hidden = true; action.run(); };
    }
    t.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { t.hidden = true; }, action ? 10000 : 5000);
  }

  function confirmBox({ title, body, ok, danger }) {
    const dlg = $("confirm");
    $("confirm-title").textContent = title;
    $("confirm-body").replaceChildren(...[].concat(body).filter(Boolean).map((b) => (typeof b === "string" ? h("p", {}, b) : b)));
    $("confirm-ok").textContent = ok;
    dlg.classList.toggle("danger", Boolean(danger));
    dlg.returnValue = "";
    dlg.showModal();
    return new Promise((resolve) => { dlg.onclose = () => resolve(dlg.returnValue === "ok"); });
  }

  async function openExplorer(path) {
    try { await call("show_in_explorer", { path }); } catch (e) { toast(e.message); }
  }
  async function openApps() {
    try { await call("open_apps_settings"); } catch (e) { toast(e.message); }
  }
  async function copy(text) {
    try { await navigator.clipboard.writeText(text); toast("Path copied."); }
    catch { toast("Couldn’t copy the path. Select it and press Ctrl+C."); }
  }

  const savePrefs = () => call("save_state", { key: "prefs", value: state.prefs }).catch(() => {});

  // ---------- Space tree: names, groups, parents ----------

  const parents = new WeakMap();
  const groupOfNode = new WeakMap();

  const GAME_SEGS = new Set(["steamapps", "steamlibrary", "xboxgames", "epic games", "gog games", "riot games", "ea games", "my games", "saved games"]);
  const SYSTEM_TOP = new Set(["windows", "windows.old", "system volume information", "recovery", "$windows.~bt", "$windows.~ws", "$winreagent", "boot", "perflogs", "$sysreset", "$getcurrent"]);
  const MEMORY_FILES = new Set(["pagefile.sys", "hiberfil.sys", "swapfile.sys"]);

  // The part of the drive a path belongs to, or null to keep its parent's.
  function classify(segs) {
    const n = segs.length;
    if (!n) return null;
    if (segs.some((s) => GAME_SEGS.has(s))) return "games";
    const a = segs[0];
    if (n === 1) {
      if (SYSTEM_TOP.has(a)) return "system";
      if (MEMORY_FILES.has(a)) return "memory";
      if (a === "$recycle.bin") return "recycle";
      if (a === "program files" || a === "program files (x86)" || a === "programdata") return "apps";
      if (a === "users") return "files";
      return null;
    }
    if (a === "users" && n >= 3 && segs[2] === "appdata") return "apps";
    return null;
  }

  function isSystemDrive(path) {
    const d = state.drives.find((x) => driveOf(x.root) === driveOf(path));
    return d ? d.system : driveOf(path) === "C:";
  }

  function startGroup(path) {
    let g = isSystemDrive(path) ? "other" : "files";
    const segs = segsOf(path);
    for (let i = 1; i <= segs.length; i += 1) g = classify(segs.slice(0, i)) || g;
    return g;
  }

  // Index a fresh tree: parents, each node's group, and totals per group.
  function indexTree(space) {
    const totals = Object.fromEntries(GROUPS.map((g) => [g.key, 0]));
    const root = space.tree;
    const visit = (node, segs, inherited, isRoot) => {
      const g = isRoot ? inherited : classify(segs) || inherited;
      groupOfNode.set(node, g);
      if (node.file || !node.k || !node.k.length) { totals[g] += node.s; return; }
      totals[g] += (node.l || 0) + (node.r || 0);
      for (const c of node.k) {
        parents.set(c, node);
        visit(c, [...segs, lower(c.n)], g, false);
      }
    };
    visit(root, segsOf(root.n), startGroup(root.n), true);
    const used = space.driveTotal != null && space.driveFree != null ? space.driveTotal - space.driveFree : null;
    if (space.isDriveRoot && used != null) {
      totals.hidden = Math.max(0, used - root.s);
      space.overcount = Math.max(0, root.s - used);
    }
    space.totals = totals;
    return space;
  }

  function pathOf(node) {
    const names = [];
    let n = node;
    while (n) { names.unshift(n.n); n = parents.get(n); }
    return names.reduce((a, b) => (a == null ? b : join(a, b)), null);
  }

  // Friendly names and a line of explanation for well-known places.
  function describe(path, node) {
    const segs = segsOf(path);
    const s = segs.join("\\");
    const last = segs[segs.length - 1] || "";
    const user = segs[0] === "users" && segs.length >= 2 ? path.split(/[\\/]/).filter(Boolean)[2] : null;
    const known = {
      windows: ["Windows", "The operating system itself."],
      "windows\\winsxs": ["Windows component store", "Copies of system files for updates and repairs. Many are shared with Windows, so this reads bigger than it really is."],
      "windows\\installer": ["Installer cache", "Windows needs these to repair and uninstall apps. Don’t delete them by hand."],
      "windows\\softwaredistribution": ["Windows Update downloads", "Disk Cleanup can clear old update files."],
      "windows\\temp": ["Windows temporary files", null],
      "windows.old": ["Previous Windows installation", "Kept after an upgrade so you can go back. Disk Cleanup can remove it."],
      "system volume information": ["Restore points and system data", "System Restore points and shadow copies. Manage them in System Protection."],
      "pagefile.sys": ["Page file", "Windows’ overflow for memory. Windows sets its size."],
      "hiberfil.sys": ["Hibernation file", "Holds memory while the PC hibernates or fast-starts."],
      "swapfile.sys": ["Swap file", "Used by Store apps when memory is low."],
      "$recycle.bin": ["Recycle Bin", "Files you deleted. Empty the Recycle Bin to get this space back."],
      recovery: ["Recovery tools", null],
      "$windows.~bt": ["Windows upgrade files", null],
      "program files": ["Program Files", "Installed 64-bit apps."],
      "program files (x86)": ["Program Files (x86)", "Installed 32-bit apps."],
      programdata: ["ProgramData", "Data apps share between all users."],
      users: ["Users", "Everyone’s files and app data on this PC."],
      xboxgames: ["Xbox games", null],
    };
    if (known[s]) return { name: known[s][0], note: known[s][1] };
    if (segs[0] === "users" && segs.length === 2) return { name: user === "Public" ? "Shared files (Public)" : `${user}’s folder`, note: null };
    if (segs[0] === "users" && segs.length === 3 && last === "appdata") return { name: "App data", note: "Settings, caches and saves that apps keep for you." };
    if (last === "quarantine" && segs[segs.length - 2] === "begone") return { name: "Begone holding area", note: "What you removed with Begone. Delete it for good to get this space back." };
    if (last === "steamapps" || (last === "common" && segs[segs.length - 2] === "steamapps")) return { name: "Steam games", note: null };
    return { name: node && parents.get(node) == null ? leaf(path) || path : node ? node.n : leaf(path), note: null };
  }

  // ---------- Findings in scope ----------

  function liveFindings() {
    const r = state.last && state.last.report;
    return r ? r.findings.filter((f) => !f.gone) : [];
  }
  function scopedFindings() {
    const all = liveFindings();
    if (state.scope === "all" || !state.last) return all;
    return all.filter((f) => isUnder(f.path, state.last.target));
  }
  const removable = (f) => f.action !== "Uninstall";
  const cleanableBytes = (list) => list.filter((f) => !heldEntryFor(f.path)).reduce((a, f) => a + f.size_bytes, 0);

  function findingsUnder(path) {
    return scopedFindings().filter((f) => !heldEntryFor(f.path) && isUnder(f.path, path));
  }

  // ---------- Navigation ----------

  // Screens added by tools.js: { render, enter, leave }.
  const extraViews = {};
  function show(view) {
    if (state.view !== view && extraViews[state.view] && extraViews[state.view].leave) extraViews[state.view].leave();
    state.view = view;
    for (const v of document.querySelectorAll(".view")) v.hidden = v.id !== `view-${view}`;
    for (const b of document.querySelectorAll(".nav-item")) {
      if (b.dataset.view === view) b.setAttribute("aria-current", "page");
      else b.removeAttribute("aria-current");
    }
    $("main").scrollTop = 0;
    render();
    if (extraViews[view] && extraViews[view].enter) extraViews[view].enter();
  }
  for (const b of document.querySelectorAll(".nav-item")) b.addEventListener("click", () => show(b.dataset.view));

  function render() {
    renderRail();
    if (state.view === "overview") renderOverview();
    if (state.view === "space") renderSpace();
    if (state.view === "cleanup") renderCleanup();
    if (state.view === "holding") renderHeld();
    if (extraViews[state.view] && extraViews[state.view].render) extraViews[state.view].render();
  }

  function renderRail() {
    const s = state.last && state.last.space;
    $("nav-space").textContent = !s ? "" : s.isDriveRoot && s.driveTotal ? bytes(s.driveTotal - s.driveFree) : bytes(s.tree.s);
    const c = cleanableBytes(scopedFindings());
    $("nav-cleanup").textContent = state.last && state.last.report ? bytes(c) : "";
    $("nav-holding").textContent = state.held.items.length ? count(state.held.items.length) : "";
    const rights = $("rights");
    const elevated = state.info && state.info.elevated;
    rights.textContent = elevated ? "Running as administrator" : "Standard rights";
    rights.classList.toggle("on", Boolean(elevated));
  }

  // ---------- Info card ----------

  function renderInfo() {
    const closed = state.prefs.infoClosed;
    $("info").classList.toggle("closed", closed);
    $("info-toggle").textContent = closed ? "How it works" : "Hide";
    $("info-toggle").setAttribute("aria-expanded", String(!closed));
  }
  $("info-toggle").addEventListener("click", () => {
    state.prefs.infoClosed = !state.prefs.infoClosed;
    renderInfo();
    savePrefs();
  });

  // ---------- Target picker ----------

  function currentTarget() {
    if (state.prefs.target === "folder" && state.prefs.folder) return { path: state.prefs.folder, label: leaf(state.prefs.folder) };
    const d = state.drives.find((x) => x.root === state.prefs.target) || state.drives.find((x) => x.system) || state.drives[0];
    if (!d) return null;
    return { path: d.root, label: driveLabel(d) };
  }
  const driveLabel = (d) => `${d.label || (d.removable ? "USB drive" : "Local Disk")} (${driveOf(d.root)})`;

  function renderTargets() {
    const t = currentTarget();
    const cards = state.drives.map((d) => {
      const used = d.total - d.free;
      const on = t && t.path === d.root && state.prefs.target !== "folder";
      return h("button", {
        class: "target", role: "radio", "aria-checked": String(Boolean(on)),
        onclick: () => { state.prefs.target = d.root; savePrefs(); renderTargets(); },
      },
      h("span", { class: "target-top" },
        h("span", { class: "target-name" }, d.label || (d.removable ? "USB drive" : "Local Disk")),
        h("span", { class: "target-letter" }, driveOf(d.root))),
      h("span", { class: "target-bar", "aria-hidden": "true" },
        h("span", { class: d.free / d.total < 0.15 ? "tight" : "", style: `width:${pct(used, d.total).toFixed(1)}%` })),
      h("span", { class: "target-meta" }, `${bytes(d.free)} free of ${bytes(d.total)}`));
    });
    const folderOn = state.prefs.target === "folder" && state.prefs.folder;
    cards.push(h("button", {
      class: "target target-folder", role: "radio", "aria-checked": String(Boolean(folderOn)),
      onclick: chooseFolder,
    },
    h("span", { class: "target-name" }, folderOn ? state.prefs.folder : "Choose a folder…"),
    h("span", { class: "target-meta" }, folderOn ? "Click to choose another" : "Size just one folder, like Downloads")));
    $("targets").replaceChildren(...cards);
    $("rights-note").hidden = Boolean(state.info && state.info.elevated);
  }

  async function chooseFolder() {
    try {
      const p = await call("pick_folder");
      if (!p) return;
      state.prefs.target = "folder";
      state.prefs.folder = p;
      savePrefs();
      renderTargets();
    } catch (e) { toast(e.message); }
  }

  $("admin-btn").addEventListener("click", async () => {
    try { await call("restart_as_admin"); }
    catch (e) { toast(/cancel/i.test(e.message) ? "Begone kept running with standard rights." : e.message); }
  });

  // ---------- Scan ----------

  async function runScan() {
    if (state.busy) return;
    const target = currentTarget();
    if (!target) { toast("Begone couldn’t find a drive to scan."); return; }
    state.busy = true;
    const withFindings = $("opt-findings").checked;
    $("scan-error").hidden = true;
    $("scan-btn").disabled = true;
    $("scan-btn").textContent = "Scanning…";
    $("progress").hidden = false;
    $("stop-btn").hidden = false;
    $("progress-space-line").classList.remove("done");
    $("progress-findings-line").classList.remove("done");
    $("progress-findings-line").hidden = !withFindings;
    $("progress-space").textContent = `Adding up everything in ${target.label}…`;
    $("progress-findings").textContent = "Matching folders to installed apps…";
    const started = Date.now();
    const unlisten = await listen("space-progress", (e) => {
      const p = e.payload || {};
      $("progress-space").textContent = `Added up ${plural(p.files, "file")}, ${bytes(p.bytes)} so far…`;
    });

    const options = {
      minSize: $("opt-min").value,
      staleDays: Number($("opt-stale").value) || 90,
      unusedDays: Number($("opt-unused").value) || 180,
      includeInUse: $("opt-all").checked,
    };
    const spaceJob = call("space_scan", { target: target.path }).then((s) => {
      $("progress-space-line").classList.add("done");
      $("stop-btn").hidden = true;
      $("progress-space").textContent = s.cancelled
        ? `Stopped after ${plural(s.tree.f, "file")}. The breakdown shows what was counted so far.`
        : `Added up ${plural(s.tree.f, "file")} in ${(s.elapsedMs / 1000).toFixed(1)} seconds.`;
      return s;
    });
    const findJob = withFindings
      ? call("scan", { options }).then((r) => {
        $("progress-findings-line").classList.add("done");
        $("progress-findings").textContent = `Found ${plural(r.findings.length, "thing")} to look at.`;
        return r;
      })
      : Promise.resolve(null);

    const [space, report] = await Promise.allSettled([spaceJob, findJob]);
    unlisten();
    state.busy = false;
    $("scan-btn").disabled = false;
    $("scan-btn").textContent = "Scan";

    const errors = [space, report].filter((x) => x.status === "rejected").map((x) => x.reason.message);
    if (space.status === "rejected") {
      $("scan-error").textContent = errors.join(" ");
      $("scan-error").hidden = false;
      $("progress").hidden = true;
      logEvent(`scan failed: ${errors.join(" ")}`);
      return;
    }
    if (errors.length) {
      $("scan-error").textContent = `The space breakdown is ready, but the clean-up check didn’t finish: ${errors.join(" ")}`;
      $("scan-error").hidden = false;
    }
    state.last = {
      target: target.path,
      label: target.label,
      scannedAt: nowSecs(),
      space: space.value,
      report: report.status === "fulfilled" ? report.value : null,
    };
    // Save the raw result before indexing adds anything to it.
    call("save_state", { key: "last-scan", value: state.last }).catch(() => {});
    indexTree(state.last.space);
    state.spaceStack = [state.last.space.tree];
    state.selected.clear();
    state.open.clear();
    state.scope = "target";
    addHistory();
    setTimeout(() => { $("progress").hidden = true; }, 1600);
    logEvent(`scan finished: ${state.last.space.tree.f} files, ${state.last.report ? state.last.report.findings.length : 0} findings in ${Math.round((Date.now() - started) / 1000)} s`);
    render();
  }

  function addHistory() {
    const s = state.last.space;
    state.history.unshift({
      at: state.last.scannedAt,
      label: state.last.label,
      target: state.last.target,
      size: s.tree.s,
      free: s.driveFree,
      cleanable: state.last.report ? cleanableBytes(scopedFindings()) : null,
    });
    state.history = state.history.slice(0, 12);
    call("save_state", { key: "history", value: state.history }).catch(() => {});
  }

  $("scan-btn").addEventListener("click", runScan);
  $("stop-btn").addEventListener("click", () => call("cancel_space").catch(() => {}));

  // ---------- Overview ----------

  function renderOverview() {
    renderInfo();
    renderTargets();
    const last = state.last;
    $("last-scan").textContent = last ? `Last scan: ${last.label}, ${age(last.scannedAt)}` : "Scanning only reads. Nothing changes until you choose.";
    $("results").hidden = !last;
    if (!last) return;
    const s = last.space;

    // Where the space goes
    const isDrive = s.isDriveRoot && s.driveTotal;
    const segs = GROUPS.map((g) => [g, s.totals[g.key] || 0]).filter(([, b]) => b > 0);
    $("usage-title").textContent = isDrive
      ? `${last.label}: ${bytes(s.driveTotal - s.driveFree)} used of ${bytes(s.driveTotal)}`
      : `${last.label}: ${bytes(s.tree.s)} in ${plural(s.tree.f, "file")}`;
    $("usage-free").textContent = isDrive ? `${bytes(s.driveFree)} free` : "";
    const bar = $("usage-bar");
    // When the folders add up to more than Windows says is used, scale the parts
    // down so the bar still matches used and free space.
    const counted = segs.reduce((a, [, b]) => a + b, 0);
    const scale = isDrive && s.overcount > 0 && counted > 0 ? (s.driveTotal - s.driveFree) / counted : 1;
    bar.replaceChildren(...segs.map(([g, b]) =>
      h("span", { class: g.key === "hidden" ? "hidden-seg" : "", style: `--seg:${g.color};flex:${b * scale} 1 0`, title: `${g.name}: ${bytes(b)}` })));
    if (isDrive && s.driveFree > 0) bar.append(h("span", { class: "free", style: `flex:${s.driveFree} 1 0`, title: `Free: ${bytes(s.driveFree)}` }));
    bar.setAttribute("role", "img");
    bar.setAttribute("aria-label", segs.map(([g, b]) => `${g.name} ${bytes(b)}`).join(", "));
    $("usage-legend").replaceChildren(...segs.map(([g, b]) =>
      h("li", {}, h("span", { class: `swatch${g.key === "hidden" ? " hidden-seg" : ""}`, style: `--seg:${g.color}` }), g.name, h("b", {}, bytes(b)))));
    const notes = [];
    if (s.totals.hidden > 0) {
      notes.push(state.info && state.info.elevated
        ? `${bytes(s.totals.hidden)} is space Windows keeps for itself, like the file system’s own records and reserved storage.`
        : `${bytes(s.totals.hidden)} is in folders that open only for administrators, like restore points, plus the file system’s own records. Restart as administrator to look inside more of them.`);
    }
    if (s.overcount > 0) {
      notes.push(`The folders add up to ${bytes(s.overcount)} more than Windows says is used. Compressed files, and files Windows keeps under two names (mostly in the Windows folder), are counted at full size each time.`);
    }
    if (s.cancelled) notes.push("You stopped this scan early, so the totals are only what was counted by then.");
    const kept = last.report && last.report.protected_left_out;
    if (kept && kept.count) notes.push(`Begone left out ${plural(kept.count, "folder")} (${bytes(kept.bytes)}) that Windows protects, because Windows would refuse to move them.`);
    $("usage-note").textContent = notes.join(" ");
    $("usage-note").hidden = !notes.length;

    // What can go
    const list = scopedFindings().filter((f) => !heldEntryFor(f.path));
    const cleanList = $("clean-list");
    if (!last.report) {
      $("clean-title").textContent = "Clean-up check was off for this scan";
      cleanList.replaceChildren(h("li", {}, h("p", { class: "none" }, "Turn on “Also look for things to clean up” in Scan settings and scan again.")));
      $("to-cleanup").hidden = true;
    } else {
      const sum = cleanableBytes(list);
      $("clean-title").textContent = list.length ? `${bytes(sum)} you could clean up` : "Nothing to clean up here";
      $("to-cleanup").hidden = !list.length;
      cleanList.replaceChildren(...CATS.map((c) => {
        const items = list.filter((f) => catOf(f) === c.key);
        if (!items.length) return null;
        return h("li", {}, h("button", { onclick: () => goToCategory(c.key) },
          h("span", { class: "swatch", style: `--seg:${c.color}` }),
          h("span", { class: "name" }, `${c.name} `, h("span", { class: "fine" }, plural(items.length, "item"))),
          h("span", { class: "size" }, bytes(items.reduce((a, f) => a + f.size_bytes, 0)))));
      }).filter(Boolean));
      if (!list.length) {
        cleanList.replaceChildren(h("li", {}, h("p", { class: "none" },
          liveFindings().length && state.scope === "target"
            ? `Nothing inside ${last.label}. Begone found ${plural(liveFindings().length, "thing")} elsewhere on this PC.`
            : "Begone didn’t find leftovers, caches or unused apps worth your time.")));
        if (liveFindings().length && state.scope === "target") {
          $("to-cleanup").hidden = false;
          $("to-cleanup").textContent = "See what’s elsewhere";
          $("to-cleanup").onclick = () => { state.scope = "all"; show("cleanup"); };
        }
      } else {
        $("to-cleanup").textContent = "Review and clean up";
        $("to-cleanup").onclick = () => show("cleanup");
      }
    }

    // Where the space sits
    $("big-list").replaceChildren(...biggest(s.tree, 6).map((n) => {
      const p = pathOf(n);
      const d = describe(p, n);
      return h("li", {}, h("button", { onclick: () => openInSpace(n), title: p },
        h("span", { class: "swatch", style: `--seg:${GROUP[groupOfNode.get(n) || "other"].color}` }),
        h("span", { class: "name" }, d.name, " ", h("span", { class: "fine" }, where(`${p}\\x`) || p)),
        h("span", { class: "size" }, bytes(n.s))));
    }));

    // Facts about the scan
    const r = last.report;
    const facts = [`Scanned ${date(last.scannedAt)}. Added up ${plural(s.tree.f, "file")} in ${(s.elapsedMs / 1000).toFixed(1)} seconds.`];
    if (r) facts.push(`Matched ${plural(r.folders_examined, "app folder")} against ${plural(r.apps_found, "installed app")}, with last-used dates for ${count(r.apps_with_usage)} of them.`);
    facts.push("Nothing on your PC was changed.");
    $("scan-facts").textContent = facts.join(" ");
    $("scan-notes").replaceChildren(...((r && r.notes) || []).map((x) => h("li", {}, x)));

    // History
    const rows = state.history.slice(1);
    $("history-box").hidden = !rows.length;
    $("history").replaceChildren(...rows.map((x) => h("tr", {},
      h("td", {}, date(x.at)),
      h("td", {}, `${x.label}, ${bytes(x.size)}`),
      h("td", {}, x.free != null ? bytes(x.free) : "–"),
      h("td", {}, x.cleanable != null ? bytes(x.cleanable) : "–"))));
  }

  // Folders where the space actually sits: big, and not mostly one child.
  function biggest(tree, n) {
    const out = [];
    const visit = (node, depth) => {
      if (node.file || !node.k || !node.k.length) return;
      for (const c of node.k) {
        if (c.file) continue;
        const kids = (c.k || []).filter((x) => !x.file);
        const top = kids.length ? kids[0].s : 0;
        if (depth >= 1 && c.s > 0 && top < c.s * 0.6) out.push(c);
        visit(c, depth + 1);
      }
    };
    visit(tree, 0);
    return out.sort((a, b) => b.s - a.s).slice(0, n);
  }

  function goToCategory(key) {
    state.collapsed.delete(key);
    show("cleanup");
    const el = $(`cat-${key}`);
    if (el) el.scrollIntoView({ block: "start" });
  }

  $("to-space").addEventListener("click", () => {
    if (state.last) state.spaceStack = [state.last.space.tree];
    show("space");
  });

  // ---------- Space ----------

  function openInSpace(node) {
    const stack = [];
    let n = node;
    while (n) { stack.unshift(n); n = parents.get(n); }
    state.spaceStack = stack;
    show("space");
  }

  function renderSpace() {
    const list = $("space-list");
    const empty = $("space-empty");
    if (!state.last) {
      list.replaceChildren();
      $("space-bar").replaceChildren();
      $("crumbs").replaceChildren();
      $("space-title").textContent = "Space";
      $("space-total").textContent = "";
      $("space-note").textContent = "";
      empty.hidden = false;
      empty.replaceChildren(
        h("p", { class: "empty-title" }, "Scan a drive to see where its space goes."),
        h("p", {}, "Every folder is added up, biggest first, so you can open the ones that matter."),
        h("button", { class: "btn btn-primary", onclick: () => { show("overview"); runScan(); } }, "Scan"));
      return;
    }
    empty.hidden = true;
    const s = state.last.space;
    if (!state.spaceStack.length) state.spaceStack = [s.tree];
    const node = state.spaceStack[state.spaceStack.length - 1];
    const path = pathOf(node);
    const atRoot = state.spaceStack.length === 1;
    const d = atRoot ? { name: state.last.label, note: null } : describe(path, node);

    $("crumbs").replaceChildren(...state.spaceStack.flatMap((n, i) => {
      const last = i === state.spaceStack.length - 1;
      const label = n.label || (i === 0 ? state.last.label : describe(pathOf(n), n).name);
      const el = last
        ? h("span", { "aria-current": "page" }, label)
        : h("button", { onclick: () => { state.spaceStack = state.spaceStack.slice(0, i + 1); renderSpace(); } }, label);
      return i ? [h("span", { "aria-hidden": "true" }, "›"), el] : [el];
    }));
    $("space-title").textContent = node.label ? `${node.label} in ${d.name}` : d.name;
    $("space-total").textContent = atRoot && s.isDriveRoot && s.driveTotal
      ? `${bytes(s.driveTotal - s.driveFree)} used, ${bytes(s.driveFree)} free`
      : `${bytes(node.s)} in ${plural(node.f, "file")}`;
    $("space-note").textContent = node.small === "files"
      ? `Files directly in ${path} that are too small to list on the overview. Together they take ${bytes(node.s)}.`
      : node.small === "folders"
        ? `Folders in ${path} that are too small to list on the overview. Open one to see inside it.`
        : d.note || (atRoot ? "Biggest first. Open a folder to see what’s inside it." : path);

    // Rows: listed items, then the summed rest, then what couldn't be read.
    const rows = [];
    for (const c of node.k || []) {
      if (c.x) continue;
      rows.push({ node: c, size: c.s, path: join(path, c.n), group: groupOfNode.get(c) });
    }
    const g = groupOfNode.get(node) || "other";
    if (node.l) rows.push({ pseudo: true, name: `${plural(node.lc, "small file")}`, note: "Too small to list on their own next to the big items here. Open to see every one.", size: node.l, group: g, open: () => openSmall(node, "files") });
    if (node.r) rows.push({ pseudo: true, name: `${plural(node.rc, "smaller folder")}`, note: "Too small to list on their own next to the big items here. Open to see every one.", size: node.r, group: g, open: () => openSmall(node, "folders") });
    if (atRoot && s.totals.hidden > 0) {
      rows.push({
        pseudo: true, name: "Couldn’t look inside", group: "hidden", size: s.totals.hidden,
        note: state.info && state.info.elevated
          ? "Space Windows keeps for itself, like the file system’s own records."
          : "Folders that open only for administrators, plus the file system’s own records.",
      });
    }
    rows.sort((a, b) => b.size - a.size);
    const locked = (node.k || []).filter((c) => c.x);
    const base = atRoot && s.isDriveRoot && s.driveTotal ? s.driveTotal - s.driveFree : node.s;

    $("space-bar").replaceChildren(...rows.filter((r) => r.size > base / 400).map((r) =>
      h("span", { class: r.group === "hidden" ? "hidden-seg" : "", style: `--seg:${GROUP[r.group || "other"].color};flex:${r.size} 1 0`, title: `${r.pseudo ? r.name : describe(r.path, r.node).name}: ${bytes(r.size)}` })));

    list.replaceChildren(...rows.map((r) => spaceRow(r, base)),
      ...locked.map((c) => spaceRow({ node: c, size: 0, path: join(path, c.n), group: groupOfNode.get(c), locked: true }, base)));
    if (!rows.length && !locked.length) {
      list.replaceChildren(h("li", {}, h("p", { class: "fine" }, "This folder is empty.")));
    }
  }

  // Everything in a folder, small items included, read when first opened.
  async function listFolder(node) {
    if (node.all) return node.all;
    const path = pathOf(node);
    const fresh = await call("space_folder", { path });
    for (const c of fresh.k || []) {
      parents.set(c, node);
      groupOfNode.set(c, classify(segsOf(join(path, c.n))) || groupOfNode.get(node) || "other");
    }
    node.all = fresh;
    return fresh;
  }

  // A folder the overview listed by size only: list it now, then open it.
  async function openLazy(n) {
    $("space-note").textContent = `Opening ${n.n}…`;
    try {
      const fresh = await listFolder(n);
      n.k = fresh.k; n.l = fresh.l; n.lc = fresh.lc; n.r = fresh.r; n.rc = fresh.rc;
      state.spaceStack.push(n);
      renderSpace();
      $("main").scrollTop = 0;
    } catch (e) { toast(e.message || String(e)); renderSpace(); }
  }

  // The summed "small files" or "smaller folders" row of a folder, one by one.
  async function openSmall(node, which) {
    $("space-note").textContent = "Listing them…";
    try {
      const fresh = await listFolder(node);
      const listed = new Set((node.k || []).map((c) => c.n));
      const kids = (fresh.k || []).filter((c) => !listed.has(c.n) && (which === "files" ? c.file : !c.file));
      const view = {
        n: node.n, s: kids.reduce((a, c) => a + c.s, 0), f: kids.reduce((a, c) => a + c.f, 0),
        k: kids, label: which === "files" ? "Small files" : "Smaller folders", small: which,
      };
      parents.set(view, parents.get(node));
      groupOfNode.set(view, groupOfNode.get(node));
      for (const c of kids) parents.set(c, view);
      state.spaceStack.push(view);
      renderSpace();
      $("main").scrollTop = 0;
    } catch (e) { toast(e.message || String(e)); renderSpace(); }
  }

  function spaceRow(r, base) {
    const color = GROUP[r.group || "other"].color;
    if (r.pseudo) {
      const go = r.open ? () => r.open() : null;
      return h("li", {
        class: `space-row dim${go ? " can-open" : ""}`, style: `--seg:${color}`,
        tabindex: go ? "0" : null, role: go ? "button" : null,
        "aria-label": go ? `Open ${r.name}, ${bytes(r.size)}` : null,
        onclick: go,
        onkeydown: go ? (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); go(); } } : null,
      },
        h("span", { class: `swatch${r.group === "hidden" ? " hidden-seg" : ""}` }),
        h("span", { class: "label" }, h("span", { class: "title" }, h("b", {}, r.name)), h("span", { class: "note" }, r.note)),
        h("span", { class: "meter" }, h("span", { style: `width:${Math.max(0.5, pct(r.size, base)).toFixed(2)}%` })),
        h("span", { class: "size" }, bytes(r.size)),
        h("span", { class: "pct" }, `${pct(r.size, base).toFixed(1)}%`),
        h("span"));
    }
    const n = r.node;
    const d = describe(r.path, n);
    const listedInside = !n.file && n.k && n.k.length;
    const canOpen = listedInside || (!n.file && !n.x && !r.locked && n.f > 0);
    const clean = r.locked ? [] : findingsUnder(r.path);
    const cleanSum = clean.reduce((a, f) => a + f.size_bytes, 0);
    const open = () => {
      if (!canOpen) return;
      if (!listedInside) { openLazy(n); return; }
      state.spaceStack.push(n); renderSpace(); $("main").scrollTop = 0;
    };
    return h("li", {
      class: `space-row${canOpen ? " can-open" : ""}`, style: `--seg:${color}`,
      tabindex: canOpen ? "0" : null, role: canOpen ? "button" : null,
      "aria-label": canOpen ? `Open ${d.name}, ${bytes(n.s)}` : null,
      onclick: open,
      onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); open(); } },
    },
    h("span", { class: "swatch" }),
    h("span", { class: "label" },
      h("span", { class: "title" },
        h("b", { title: r.path }, d.name),
        r.locked ? h("span", { class: "chip lock" }, "Needs administrator rights") : null,
        cleanSum > 0 ? h("button", {
          class: "chip", title: "See what can be cleaned up here",
          onclick: (e) => { e.stopPropagation(); state.query = r.path; $("search").value = r.path; show("cleanup"); },
        }, `${bytes(cleanSum)} to clean up`) : null),
      d.name !== n.n ? h("span", { class: "real" }, n.file ? n.n : r.path) : n.file ? null : h("span", { class: "real" }, plural(n.f, "file")),
      d.note ? h("span", { class: "note" }, d.note) : null),
    h("span", { class: "meter" }, h("span", { style: `width:${r.locked ? 0 : Math.max(0.5, pct(n.s, base)).toFixed(2)}%` })),
    h("span", { class: "size" }, r.locked ? "–" : bytes(n.s)),
    h("span", { class: "pct" }, r.locked ? "" : `${pct(n.s, base).toFixed(1)}%`),
    h("button", {
      class: "icon-btn", title: n.file ? "Show in File Explorer" : "Open in File Explorer",
      "aria-label": `Open ${d.name} in File Explorer`,
      onclick: (e) => { e.stopPropagation(); openExplorer(r.path); },
    }, icon(ICON_FOLDER)));
  }

  // ---------- Clean up ----------

  function visible() {
    const q = state.query.trim().toLowerCase();
    let list = scopedFindings().filter((f) =>
      !q || nameOf(f).toLowerCase().includes(q) || lower(f.path).includes(q));
    const key = {
      size: (f) => -f.size_bytes,
      sure: (f) => -f.confidence,
      old: (f) => (f.last_used || f.last_modified || nowSecs()),
      name: null,
    }[state.sort];
    list = list.slice().sort(key ? (a, b) => key(a) - key(b) : (a, b) => nameOf(a).localeCompare(nameOf(b)));
    return list;
  }


  // ---------- Windows' own clean-up (Disk Cleanup and Storage Sense) ----------

  const wc = { list: null, loading: false, picked: new Set(), busy: false, store: null, storeBusy: false, last: null };

  async function loadWinCleanup() {
    if (wc.loading) return;
    wc.loading = true;
    renderWinCleanup();
    try {
      const first = !wc.list;
      wc.list = await call("wincleanup_list");
      // Start with the two Windows itself treats as safe to clear.
      if (first) for (const c of wc.list) if ((c.id === "temp" || c.id === "thumbs") && c.bytes) wc.picked.add(c.id);
      logEvent(`wincleanup listed ${wc.list.length}: ${wc.list.map((c) => `${c.id}=${c.bytes == null ? "?" : bytes(c.bytes)}`).join(" ")}`);
    } catch (e) {
      wc.list = [];
      wc.error = e.message;
    }
    wc.loading = false;
    renderWinCleanup();
  }

  const wcSize = (c) => {
    if (c.id === "updatecleanup" && wc.store) return wc.store.backups != null || wc.store.cache != null ? (wc.store.backups || 0) + (wc.store.cache || 0) : null;
    return c.bytes;
  };

  function renderWinCleanup() {
    const box = $("wincleanup");
    if (!box) return;
    const head = h("div", { class: "panel-head" },
      h("div", {},
        h("h2", { id: "wc-title" }, "Windows’ own clean-up"),
        h("p", { class: "muted" }, "The same things Disk Cleanup and Storage Sense offer. These are deleted for good, as Windows does it, not moved to the holding area.")),
      h("button", { class: "btn btn-quiet", disabled: wc.loading || wc.busy, onclick: loadWinCleanup }, wc.loading ? "Measuring…" : "Measure again"));
    if (!wc.list) { box.replaceChildren(head); return; }
    if (!wc.list.length) {
      box.replaceChildren(head, h("p", { class: "muted" }, wc.error ? `Couldn’t read what Windows offers: ${wc.error}` : "Windows offers nothing to clean on this PC."));
      return;
    }
    const elevated = Boolean(state.info && state.info.elevated);
    const shown = wc.list.filter((c) => !(c.bytes === 0 && !c.unmeasured && c.id !== "recycle"));
    const empty = wc.list.length - shown.length;
    const rows = shown.map((c) => {
      const size = wcSize(c);
      const sizeText = size != null ? bytes(size) : c.id === "updatecleanup" ? "" : "Windows works it out";
      const checkStore = c.id === "updatecleanup"
        ? h("button", { class: "link", disabled: wc.storeBusy, onclick: checkStore }, wc.storeBusy ? "Checking, about a minute…" : wc.store ? "Check again" : "Check size")
        : null;
      return h("label", { class: "wc-row" },
        h("input", { type: "checkbox", checked: wc.picked.has(c.id), disabled: wc.busy || (c.bytes === 0 && !c.unmeasured), onchange: (e) => { if (e.target.checked) wc.picked.add(c.id); else wc.picked.delete(c.id); renderWinCleanup(); } }),
        h("span", { class: "wc-main" },
          h("span", { class: "wc-name" }, c.name,
            c.admin && !elevated ? h("span", { class: "chip lock", title: "Windows asks for administrator rights before this is cleaned" }, "Needs administrator") : null),
          h("span", { class: "wc-note" }, c.note),
          c.cost ? h("span", { class: "wc-cost" }, c.cost) : null,
          c.id === "updatecleanup" && wc.store ? h("span", { class: "wc-note" }, storeLine(wc.store)) : null),
        h("span", { class: "wc-size" }, sizeText, checkStore));
    });
    const picked = shown.filter((c) => wc.picked.has(c.id));
    const known = picked.reduce((a, c) => a + (wcSize(c) || 0), 0);
    const anyUnknown = picked.some((c) => wcSize(c) == null);
    const needAdmin = picked.some((c) => c.admin) && !elevated;
    const foot = h("div", { class: "wc-foot" },
      h("p", {}, !picked.length ? "Pick what to clean."
        : `${plural(picked.length, "item")} picked, ${anyUnknown ? "at least " : ""}${bytes(known)}.${needAdmin ? " Windows will ask for administrator rights." : ""}`),
      h("button", { class: "btn btn-danger", disabled: !picked.length || wc.busy, onclick: runWinCleanup }, wc.busy ? "Cleaning…" : "Delete for good"));
    box.replaceChildren(head, h("div", { class: "wc-list" }, rows),
      empty ? h("p", { class: "muted small" }, `${plural(empty, "other item")} Windows lists ${empty === 1 ? "is" : "are"} already empty.`) : null,
      wc.last ? h("p", { class: "wc-result" }, wc.last) : null,
      foot);
  }

  function storeLine(s) {
    if (s.actualSize == null) return "Windows didn’t report the size. Administrator rights are needed to check it.";
    const parts = [`The folder holds ${bytes(s.actualSize)}, of which ${bytes(s.sharedWithWindows || 0)} is Windows itself.`];
    parts.push(s.recommended ? `About ${bytes((s.backups || 0) + (s.cache || 0))} is old copies and cache that can go.` : "Windows says a clean-up isn’t needed now.");
    return parts.join(" ");
  }

  async function checkStore(e) {
    e.preventDefault();
    wc.storeBusy = true;
    renderWinCleanup();
    try {
      wc.store = await call("component_store_check");
      logEvent(`wincleanup component store ${wc.store.actualSize == null ? "unknown" : bytes(wc.store.actualSize)}`);
    } catch (err) { toast(err.message); }
    wc.storeBusy = false;
    renderWinCleanup();
  }

  async function runWinCleanup() {
    const picked = wc.list.filter((c) => wc.picked.has(c.id));
    const costs = picked.filter((c) => c.cost).map((c) => `${c.name}: ${c.cost}`);
    const ok = await confirmBox({
      title: `Delete ${plural(picked.length, "item")} for good?`,
      body: [
        `${picked.map((c) => c.name).join(", ")}.`,
        "These don’t go to the holding area, so Undo can’t bring them back. Files an app has open are left.",
        ...costs,
        picked.some((c) => c.id === "windowsold" || c.id === "updatecleanup") ? "Windows can take several minutes for these." : null,
      ],
      ok: "Delete for good",
      danger: true,
    });
    if (!ok) return;
    const before = picked.reduce((a, c) => a + (wcSize(c) || 0), 0);
    wc.busy = true;
    wc.last = null;
    renderWinCleanup();
    try {
      const out = await call("wincleanup_run", { ids: picked.map((c) => c.id) });
      const prev = new Map(wc.list.map((c) => [c.id, wcSize(c)]));
      wc.busy = false;
      await loadWinCleanup();
      let freed = 0;
      for (const c of wc.list) if (out.done.includes(c.id) && prev.get(c.id) != null && c.bytes != null) freed += Math.max(0, prev.get(c.id) - c.bytes);
      for (const id of out.done) wc.picked.delete(id);
      const missed = picked.filter((c) => !out.done.includes(c.id)).map((c) => c.name);
      wc.last = [
        out.done.length ? `Cleaned ${plural(out.done.length, "item")}, about ${bytes(freed)} freed of the ${bytes(before)} measured.` : "Nothing was cleaned.",
        missed.length ? `Not cleaned: ${missed.join(", ")}.` : null,
        ...out.notes,
      ].filter(Boolean).join(" ");
      logEvent(`wincleanup ran ${out.done.join(",")} freed ${bytes(freed)}`);
    } catch (e) {
      wc.busy = false;
      wc.last = e.message;
    }
    renderWinCleanup();
  }

  function renderCleanup() {
    if (!wc.list && !wc.loading) loadWinCleanup(); else renderWinCleanup();
    const groups = $("groups");
    const empty = $("cleanup-empty");
    const report = state.last && state.last.report;
    const scopeBtn = $("scope-btn");
    if (!report) {
      groups.replaceChildren();
      $("selbar").hidden = true;
      $("cleanup-tools").hidden = true;
      empty.hidden = false;
      empty.replaceChildren(
        h("p", { class: "empty-title" }, state.last ? "The clean-up check was off for the last scan." : "No scan yet."),
        h("p", {}, "Begone looks for leftovers from removed apps, caches, logs, temporary files and apps you no longer open, each with its reason."),
        h("button", { class: "btn btn-primary", onclick: () => { $("opt-findings").checked = true; show("overview"); runScan(); } }, "Scan"));
      return;
    }
    $("cleanup-tools").hidden = false;
    const all = liveFindings();
    const inTarget = all.filter((f) => isUnder(f.path, state.last.target));
    scopeBtn.hidden = inTarget.length === all.length;
    scopeBtn.textContent = state.scope === "all"
      ? `Show only ${state.last.label}`
      : `Show all ${plural(all.length, "finding")} on this PC`;

    const list = visible();
    if (!list.length) {
      groups.replaceChildren();
      empty.hidden = false;
      empty.replaceChildren(
        h("p", { class: "empty-title" }, state.query ? "Nothing matches that filter." : `Nothing to clean up in ${state.last.label}.`),
        h("p", {}, state.query ? "Try another name or folder." : "That’s a good sign."),
        state.query ? h("button", { class: "btn", onclick: () => { state.query = ""; $("search").value = ""; renderCleanup(); } }, "Clear the filter") : null);
      renderSelbar();
      return;
    }
    empty.hidden = true;
    groups.replaceChildren(...CATS.map((c) => {
      const items = list.filter((f) => catOf(f) === c.key);
      return items.length ? categoryBox(c, items) : null;
    }).filter(Boolean));
    renderSelbar();
  }

  function categoryBox(c, items) {
    const live = items.filter((f) => !heldEntryFor(f.path));
    const pickable = live.filter(removable);
    const size = live.reduce((a, f) => a + f.size_bytes, 0);
    const picked = pickable.filter((f) => state.selected.has(f.path)).length;
    const collapsed = state.collapsed.has(c.key);
    const all = h("input", {
      type: "checkbox", "aria-label": `Select all ${c.name}`,
      disabled: !pickable.length, checked: picked > 0 && picked === pickable.length,
      onchange: (e) => {
        for (const f of pickable) { if (e.target.checked) state.selected.add(f.path); else state.selected.delete(f.path); }
        renderCleanup();
      },
    });
    all.indeterminate = picked > 0 && picked < pickable.length;
    const safe = pickable.filter((f) => f.action === "Quarantine");
    return h("section", { class: `group${collapsed ? " collapsed" : ""}`, id: `cat-${c.key}`, style: `--kind:${c.color}` },
      h("div", { class: "group-head" },
        all,
        h("span", { class: "dot", "aria-hidden": "true" }),
        h("div", { class: "group-title" },
          h("button", {
            "aria-expanded": String(!collapsed),
            onclick: () => { if (collapsed) state.collapsed.delete(c.key); else state.collapsed.add(c.key); renderCleanup(); },
          }, h("b", {}, c.name), h("span", { class: "count" }, plural(live.length, "item")), h("span", { class: "chev" }, icon(ICON_CHEV))),
          h("p", {}, c.note)),
        h("span", { class: "group-size" }, bytes(size)),
        safe.length ? h("button", { class: "btn btn-sm", onclick: () => removeMany(safe, c.name) }, safe.length === live.length ? "Remove all" : `Remove ${safe.length} safe`) : h("span")),
      h("ul", { class: "items" }, items.map(itemRow)));
  }

  function sureMeter(f) {
    const n = f.confidence >= 0.85 ? 4 : f.confidence >= 0.65 ? 3 : f.confidence >= 0.45 ? 2 : 1;
    const words = ["Check carefully first", "Worth checking first", "Probably safe", "Very likely safe"][n - 1];
    return h("span", { class: `sure${n <= 1 ? " low" : n === 2 ? " mid" : ""}`, title: `${words} (${Math.round(f.confidence * 100)}% sure)`, "aria-label": words },
      [1, 2, 3, 4].map((i) => h("i", { class: i <= n ? "on" : "" })));
  }

  function itemRow(f) {
    const held = heldEntryFor(f.path);
    const isOpen = state.open.has(f.id);
    const when = f.kind === "UnusedApp" && f.last_used ? `opened ${age(f.last_used)}` : f.last_modified ? `changed ${age(f.last_modified)}` : "";
    const toggle = () => { if (isOpen) state.open.delete(f.id); else state.open.add(f.id); renderCleanup(); };
    let action;
    if (held) action = h("button", { class: "btn btn-sm", onclick: () => putBack(held) }, "Put back");
    else if (f.action === "Uninstall") action = h("button", { class: "btn btn-sm", onclick: openApps }, "Uninstall…");
    else action = h("button", { class: "btn btn-sm", onclick: () => removeOne(f) }, "Remove");

    return h("li", { class: `item${isOpen ? " open" : ""}${held ? " gone" : ""}` },
      h("div", { class: "item-row" },
        h("input", {
          type: "checkbox", "aria-label": `Select ${nameOf(f)}`,
          disabled: Boolean(held) || !removable(f), checked: state.selected.has(f.path),
          onchange: (e) => { if (e.target.checked) state.selected.add(f.path); else state.selected.delete(f.path); renderCleanup(); },
        }),
        h("div", { class: "item-name" },
          h("b", { title: nameOf(f) }, nameOf(f)),
          h("span", { title: f.path }, held ? `In the holding area since ${date(held.moved_at)}` : where(f.path),
            !held && needsAdmin(f) ? h("span", { class: "chip lock", title: "Windows only lets an administrator move this" }, "Needs administrator") : null)),
        h("span", { class: "item-when" }, when),
        h("span", { class: "item-size" }, bytes(f.size_bytes)),
        h("span", { class: "path-row" }, held ? null : sureMeter(f), action),
        h("button", { class: "icon-btn chev", "aria-expanded": String(isOpen), "aria-label": `Why ${nameOf(f)} is here`, onclick: toggle, style: isOpen ? "transform:rotate(180deg)" : "" }, icon(ICON_CHEV))),
      isOpen ? h("div", { class: "item-detail" },
        h("p", { class: "reason" }, f.reason),
        f.warnings && f.warnings.length ? h("ul", { class: "warnings" }, f.warnings.map((w) => h("li", {}, w))) : null,
        h("p", { class: "detail-facts" },
          h("span", {}, h("b", {}, plural(f.file_count, "file"))),
          f.last_used ? h("span", {}, "Last opened ", h("b", {}, age(f.last_used))) : null,
          f.last_modified ? h("span", {}, "Last change inside ", h("b", {}, age(f.last_modified))) : null,
          h("span", {}, "Begone is ", h("b", {}, `${Math.round(f.confidence * 100)}% sure`))),
        h("div", { class: "path-row" },
          h("span", { class: "path" }, f.path),
          h("button", { class: "link", onclick: () => openExplorer(f.path) }, "Open in File Explorer"),
          h("button", { class: "link", onclick: () => copy(f.path) }, "Copy path"))) : null);
  }

  function renderSelbar() {
    const picked = scopedFindings().filter((f) => state.selected.has(f.path) && !heldEntryFor(f.path));
    $("selbar").hidden = !picked.length;
    if (!picked.length) return;
    $("sel-text").textContent = `${plural(picked.length, "item")} selected, ${bytes(picked.reduce((a, f) => a + f.size_bytes, 0))}`;
  }
  $("sel-clear").addEventListener("click", () => { state.selected.clear(); renderCleanup(); });
  $("sel-remove").addEventListener("click", () => {
    const picked = scopedFindings().filter((f) => state.selected.has(f.path) && !heldEntryFor(f.path));
    removeMany(picked, null);
  });
  $("search").addEventListener("input", (e) => { state.query = e.target.value; renderCleanup(); });
  $("sort").addEventListener("change", (e) => { state.sort = e.target.value; renderCleanup(); });
  $("scope-btn").addEventListener("click", () => { state.scope = state.scope === "all" ? "target" : "all"; render(); });

  // ---------- Removing, putting back, deleting ----------

  const needsAdmin = (f) => f.access === "admin" && !(state.info && state.info.elevated);

  // Items Windows will refuse without administrator rights: say so first, and
  // offer the restart instead of a move that can only fail.
  async function adminFirst(items) {
    const locked = items.filter(needsAdmin);
    if (!locked.length) return items;
    const rest = items.filter((f) => !needsAdmin(f));
    const ok = await confirmBox({
      title: locked.length === 1 ? `“${nameOf(locked[0])}” needs administrator rights` : `${plural(locked.length, "item")} need administrator rights`,
      body: [
        "Windows only lets an administrator move these, so Begone would be refused. Restart Begone as administrator, then remove them.",
        h("ul", {}, locked.slice(0, 12).map((f) => h("li", {}, `${nameOf(f)}, ${bytes(f.size_bytes)}`))),
        rest.length ? `The other ${plural(rest.length, "item")} can be moved now.` : null,
      ],
      ok: "Restart as administrator",
    });
    if (ok) {
      try { await call("restart_as_admin"); } catch (e) { toast(e.message); }
      return [];
    }
    return rest;
  }

  // What went wrong, item by item, with the one thing that would fix it.
  async function showFailures(failed, items, retry) {
    const byPath = new Map(items.map((f) => [f.path, f]));
    const nameFor = (x) => (byPath.get(x.item) ? nameOf(byPath.get(x.item)) : leaf(x.item));
    const admin = failed.some((x) => x.kind === "admin");
    const inUse = failed.some((x) => x.kind === "inUse");
    logEvent(`move failed ${failed.map((x) => `${x.kind}: ${x.item}`).join("; ")}`);
    const ok = await confirmBox({
      title: failed.length === 1 ? `Couldn’t move “${nameFor(failed[0])}”` : `Couldn’t move ${plural(failed.length, "item")}`,
      body: [
        h("ul", { class: "fail-list" }, failed.slice(0, 20).map((x) => h("li", {}, h("b", {}, nameFor(x)), h("span", {}, x.error)))),
        failed.length > 20 ? `and ${plural(failed.length - 20, "more")}.` : null,
        "Nothing was changed for these. Where Windows stopped a move half way, Begone put every file back.",
      ],
      ok: admin ? "Restart as administrator" : inUse ? "Try again" : "OK",
    });
    if (!ok) return;
    if (admin) { try { await call("restart_as_admin"); } catch (e) { toast(e.message); } }
    else if (inUse && retry) await retry(failed.map((x) => byPath.get(x.item)).filter(Boolean));
  }

  async function removeOne(f) {
    if (f.action === "ReviewOnly") {
      const ok = await confirmBox({
        title: `Remove “${nameOf(f)}”?`,
        body: ["Begone suggests looking at this one before removing it.", ...(f.warnings || []), "It goes to the holding area, so you can put it back."],
        ok: "Remove",
      });
      if (!ok) return;
    }
    await moveItems([f]);
  }

  async function removeMany(items, groupName) {
    if (!items.length) return;
    const total = items.reduce((a, f) => a + f.size_bytes, 0);
    const ok = items.length === 1 || await confirmBox({
      title: `Remove ${groupName ? `all ${groupName.toLowerCase()}` : plural(items.length, "item")}?`,
      body: [
        `${plural(items.length, "item")}, ${bytes(total)}, go to the holding area. Every file is kept, and you can put any of them back.`,
        h("ul", {}, items.slice(0, 30).map((f) => h("li", {}, `${nameOf(f)}, ${bytes(f.size_bytes)}`)), items.length > 30 ? h("li", {}, `and ${plural(items.length - 30, "more")}`) : null),
      ],
      ok: `Remove ${plural(items.length, "item")}`,
    });
    if (ok) await moveItems(items);
  }

  async function moveItems(all) {
    const items = await adminFirst(all);
    if (!items.length) return;
    const n = items.length;
    $("sel-remove").disabled = true;
    const unlisten = await listen("batch-progress", (e) => {
      if (n > 1) toast(`Removing ${e.payload.done} of ${n}…`);
    });
    try {
      const res = await call("move_to_holding", { items: items.map((f) => ({ path: f.path, reason: f.reason })) });
      state.held = res.held;
      for (const p of res.done) state.selected.delete(p);
      const moved = items.filter((f) => res.done.includes(f.path));
      const size = moved.reduce((a, f) => a + f.size_bytes, 0);
      render();
      if (res.failed.length) {
        if (moved.length) toast(`Moved ${plural(moved.length, "item")}, ${bytes(size)}, to the holding area.`);
        await showFailures(res.failed, items, moveItems);
      } else if (moved.length === 1) {
        const entry = heldEntryFor(moved[0].path);
        toast(`Moved “${nameOf(moved[0])}” to the holding area.`, entry ? { label: "Undo", run: () => putBack(entry) } : null);
      } else {
        toast(`Moved ${plural(moved.length, "item")}, ${bytes(size)}, to the holding area. Delete them there to free the space.`, { label: "Open holding area", run: () => show("holding") });
      }
    } catch (e) {
      toast(`Couldn’t move ${n === 1 ? "it" : "them"}: ${e.message}`);
    } finally {
      unlisten();
      $("sel-remove").disabled = false;
    }
  }

  async function putBack(entry) {
    try {
      state.held = await call("put_back", { id: entry.id });
      render();
      toast(`Put back “${leaf(entry.original)}”.`);
    } catch (e) {
      toast(`Couldn’t put it back: ${e.message}`);
    }
  }

  async function deleteForGood(entries) {
    if (!entries.length) return;
    const total = entries.reduce((a, e) => a + (e.size_bytes || 0), 0);
    const ok = await confirmBox({
      title: entries.length === 1 ? `Delete “${leaf(entries[0].original)}” for good?` : `Delete ${plural(entries.length, "item")} for good?`,
      body: [`This frees ${bytes(total)}. Deleted items can’t be put back, and they don’t go to the Recycle Bin.`],
      ok: "Delete for good",
      danger: true,
    });
    if (!ok) return;
    try {
      const res = await call("delete_for_good", { ids: entries.map((e) => e.id) });
      state.held = res.held;
      render();
      const freed = entries.filter((e) => res.done.includes(e.id)).reduce((a, e) => a + (e.size_bytes || 0), 0);
      toast(res.failed.length
        ? `Deleted ${plural(res.done.length, "item")}. Couldn’t delete ${plural(res.failed.length, "item")}: ${res.failed[0].error}`
        : `Deleted for good. ${bytes(freed)} is free again.`);
      refreshDrives();
    } catch (e) {
      toast(`Couldn’t delete: ${e.message}`);
    }
  }

  // ---------- Holding area ----------

  function renderHeld() {
    const items = state.held.items;
    const total = items.reduce((a, e) => a + (e.size_bytes || 0), 0);
    $("holding-sub").textContent = items.length
      ? `${plural(items.length, "item")}, ${bytes(total)}. Everything here still takes up space until you delete it for good. Put back returns it exactly where it was.`
      : "Things you remove wait here, so nothing is lost by mistake.";
    $("held-actions").hidden = !items.length;
    $("held-empty").hidden = items.length > 0;
    $("held-list").replaceChildren(...items.map((e) =>
      h("li", { class: "held" },
        h("div", { class: "item-name" },
          h("b", {}, leaf(e.original)),
          h("span", { title: e.original }, `From ${e.original}`),
          h("span", {}, `Removed ${age(e.moved_at)}`)),
        h("span", { class: "size" }, bytes(e.size_bytes)),
        h("button", { class: "btn btn-sm", onclick: () => putBack(e) }, "Put back"),
        h("button", { class: "btn btn-sm btn-danger", onclick: () => deleteForGood([e]) }, "Delete for good"))));
  }
  $("empty-btn").addEventListener("click", () => deleteForGood(state.held.items.slice()));
  $("held-folder").addEventListener("click", () => openExplorer(state.held.folder));

  async function loadHeld() {
    try { state.held = await call("held"); } catch (e) { toast(`Couldn’t read the holding area: ${e.message}`); }
  }

  // ---------- Coming back to the window ----------

  async function refreshDrives() {
    try { state.drives = await call("drives"); } catch { /* keep the last list */ }
  }

  let lastRefresh = 0;
  async function refresh() {
    if (state.busy || Date.now() - lastRefresh < 3000) return;
    lastRefresh = Date.now();
    await Promise.all([refreshDrives(), loadHeld()]);
    // Drop findings that were removed some other way while the app was away.
    const list = liveFindings();
    if (list.length) {
      try {
        const exists = await call("paths_exist", { paths: list.map((f) => f.path) });
        list.forEach((f, i) => { if (!exists[i] && !heldEntryFor(f.path)) f.gone = true; });
      } catch { /* keep them */ }
    }
    if (document.activeElement && document.activeElement.closest && document.activeElement.closest("dialog")) return;
    render();
  }
  window.addEventListener("focus", refresh);
  document.addEventListener("visibilitychange", () => { if (document.visibilityState === "visible") refresh(); });

  // ---------- Start ----------

  async function start() {
    logEvent("window started");
    const status = $("status");
    try {
      state.info = await call("app_info");
      if (state.info.demo) status.textContent = "Example data. Open the app on Windows to scan this PC.";
      else if (!state.info.cliPath) { status.textContent = "The scanner (begone.exe) isn’t next to the app."; status.classList.add("bad"); }
      else status.textContent = state.info.version ? `Begone ${state.info.version}` : "Begone";
    } catch { status.textContent = ""; }

    const [prefs, last, history] = await Promise.all([
      call("load_state", { key: "prefs" }).catch(() => null),
      call("load_state", { key: "last-scan" }).catch(() => null),
      call("load_state", { key: "history" }).catch(() => null),
      refreshDrives(),
      loadHeld(),
    ]);
    if (prefs) Object.assign(state.prefs, prefs);
    if (Array.isArray(history)) state.history = history;
    if (last && last.space && last.space.tree) {
      state.last = last;
      indexTree(state.last.space);
      state.spaceStack = [state.last.space.tree];
    }
    show("overview");

    if (state.info && state.info.autoscan) { await autoscan(state.info.autoscanTarget); return; }
    const want = new URLSearchParams(location.search).get("view");
    if (!inApp && want) {
      await runScan();
      show(want);
    }
  }

  // CI only (BEGONE_AUTOSCAN=1): scan, then save a picture of each screen.
  async function autoscan(target) {
    const snap = async (name) => {
      await wait(1200);
      logEvent(`snap ${name}`);
      await call("capture", { name }).catch((e) => logEvent(`snap ${name} failed: ${e}`));
      // The picture is taken a moment after the call returns: don't change the screen before then.
      await wait(1500);
    };
    if (target) {
      const isRoot = /^[a-z]:\\?$/i.test(target);
      const d = isRoot ? state.drives.find((x) => driveOf(x.root) === driveOf(target)) : null;
      if (d) state.prefs.target = d.root;
      else { state.prefs.target = "folder"; state.prefs.folder = target; }
    }
    renderTargets();
    await snap("overview-start");
    await runScan();
    $("main").scrollTop = 0;
    await snap("overview");
    if (state.last) {
      $("main").scrollTop = 600;
      await snap("overview-lower");
      state.spaceStack = [state.last.space.tree];
      show("space");
      await snap("space");
      const big = (state.last.space.tree.k || []).find((c) => c.k && c.k.length);
      if (big) { state.spaceStack.push(big); renderSpace(); await snap("space-folder"); }
      // The summed small items, opened one by one.
      const top = state.last.space.tree;
      const withSmall = [top, ...(top.k || [])].find((n) => !n.file && (n.l || n.r));
      if (withSmall) {
        state.spaceStack = withSmall === top ? [top] : [top, withSmall];
        await openSmall(withSmall, withSmall.l ? "files" : "folders");
        const v = state.spaceStack[state.spaceStack.length - 1];
        logEvent(`space small ${v.k ? v.k.length : 0} items, ${bytes(v.s || 0)}`);
        await snap("space-small");
      }
      if (!scopedFindings().length) state.scope = "all";
      show("cleanup");
      const first = visible()[0];
      if (first) { state.open.add(first.id); renderCleanup(); }
      await snap("cleanup");
      if (wc.loading) { for (let i = 0; i < 60 && wc.loading; i += 1) await wait(500); }
      $("main").scrollTop = 0;
      await snap("cleanup-windows");
      show("holding");
      await snap("holding");
    }
    for (const run of extraSnaps) await run(snap);
    logEvent("done");
  }

  // What tools.js (Fetch, Memory, Startup, Privacy, Pen drives, Settings) uses.
  const extraSnaps = [];
  window.BegoneApp = {
    inApp, call, listen, logEvent, wait, $, h, icon, bytes, count, plural, age, date, leaf, toast, confirmBox,
    openExplorer, copy, show, render, state,
    addView: (name, v) => { extraViews[name] = v; },
    addDemoCalls: (calls) => Object.assign(demoCalls, calls),
    addSnaps: (run) => extraSnaps.push(run),
    restartAsAdmin: async () => {
      try { await call("restart_as_admin"); } catch (e) { toast(e.message); }
    },
    // Settings: forget saved scans or settings without restarting.
    forgetScans: () => {
      state.last = null;
      state.history = [];
      state.spaceStack = [];
      state.selected.clear();
    },
    forgetPrefs: () => {
      state.prefs = { target: null, folder: null, infoClosed: false };
    },
  };

  // tools.js is loaded right after this file; start once it has added its screens.
  window.addEventListener("DOMContentLoaded", start);
})();
