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
    prefs: { target: null, folder: null },
    last: null, // { target, label, scannedAt, space, report }
    history: [],
    held: { folder: "", items: [] },
    view: "overview",
    selected: new Set(), // finding paths
    busy: false,
  };

  // What Begone found, by the category people see.
  const CATS = [
    { key: "leftover", name: "Leftovers", note: "Folders from apps that are no longer installed." },
    { key: "cache", name: "Caches", note: "Data apps and games build again by themselves when needed." },
    { key: "logs", name: "Logs and crash reports", note: "Only read when something goes wrong." },
    { key: "temp", name: "Temporary files", note: "Left behind by installers and programs." },
    { key: "unused", name: "Apps you haven’t opened in a while", note: "Uninstall these through Windows Settings." },
    { key: "unknown", name: "Folders Begone can’t explain", note: "No known owner. Look before you remove." },
  ];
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
    { key: "system", name: "Windows and system" },
    { key: "apps", name: "Apps and app data" },
    { key: "games", name: "Games" },
    { key: "files", name: "Your files" },
    { key: "memory", name: "Memory and sleep files" },
    { key: "recycle", name: "Recycle Bin" },
    { key: "other", name: "Other folders" },
    { key: "hidden", name: "Couldn’t look inside" },
  ];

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
      if (f.owner && lower(f.owner).endsWith(lower(what))) return f.owner; // "npm-cache", not "npm-cache cache"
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

  // ---------- What was found ----------

  function liveFindings() {
    const r = state.last && state.last.report;
    return r ? r.findings.filter((f) => !f.gone) : [];
  }
  const removable = (f) => f.action !== "Uninstall";
  const cleanableBytes = (list) => list.filter((f) => !heldEntryFor(f.path)).reduce((a, f) => a + f.size_bytes, 0);

  // ---------- Navigation ----------

  // Screens added by storage.js and tools.js: { render, enter, leave }.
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
    if (state.view === "holding") renderHeld();
    if (extraViews[state.view] && extraViews[state.view].render) extraViews[state.view].render();
  }

  function renderRail() {
    const s = state.last && state.last.space;
    $("nav-storage").textContent = !s ? "" : s.isDriveRoot && s.driveTotal ? bytes(s.driveTotal - s.driveFree) : bytes(s.tree.s);
    $("nav-holding").textContent = state.held.items.length ? count(state.held.items.length) : "";
    const rights = $("rights");
    const elevated = state.info && state.info.elevated;
    rights.textContent = elevated ? "Running as administrator" : "Standard rights";
    rights.classList.toggle("on", Boolean(elevated));
  }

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
    const folder = state.prefs.target === "folder" && state.prefs.folder;
    const pick = (root) => { state.prefs.target = root; savePrefs(); renderTargets(); const on = $("targets").querySelector("input:checked"); if (on) on.focus(); };
    // Each drive is a tile, as in File Explorer's This PC; the whole tile picks it.
    const tile = (on, root, name, middle, note) => h("li", {}, h("label", { class: "drive" },
      h("input", { type: "radio", name: "target", checked: on, onchange: () => pick(root) }),
      h("b", { class: "cut" }, name), middle, note));
    const rows = state.drives.map((d) => {
      const tight = d.free / d.total < 0.15;
      return tile(Boolean(!folder && t && t.path === d.root), d.root, driveLabel(d),
        h("span", { class: `meter${tight ? " tight" : ""}`, "aria-hidden": "true" }, h("i", { style: `width:${pct(d.total - d.free, d.total).toFixed(1)}%` })),
        h("span", { class: "num" }, `${bytes(d.free)} free of ${bytes(d.total)}`));
    });
    if (state.prefs.folder) {
      rows.push(tile(Boolean(folder), "folder", leaf(state.prefs.folder),
        h("span", { class: "cut muted", title: state.prefs.folder }, state.prefs.folder),
        h("span", { class: "num" }, "Just this folder")));
    }
    $("targets").replaceChildren(...rows);
    $("rights-note").hidden = Boolean(state.info && state.info.elevated);
    if (!state.busy) $("scan-btn").textContent = t ? `Scan ${t.label}` : "Scan";
  }
  $("options-btn").addEventListener("click", () => {
    const open = $("options").hidden;
    $("options").hidden = !open;
    $("options-btn").setAttribute("aria-expanded", String(open));
  });
  $("folder-btn").addEventListener("click", chooseFolder);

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
    renderTargets();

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
    state.selected.clear();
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
      cleanable: state.last.report ? cleanableBytes(liveFindings()) : null,
    });
    state.history = state.history.slice(0, 12);
    call("save_state", { key: "history", value: state.history }).catch(() => {});
  }

  $("scan-btn").addEventListener("click", runScan);
  $("stop-btn").addEventListener("click", () => call("cancel_space").catch(() => {}));

  // ---------- Overview ----------

  function renderOverview() {
    renderTargets();
    const last = state.last;
    $("last-scan").textContent = last ? `${last.label} was last scanned ${age(last.scannedAt)}.` : "Scanning only reads. Nothing changes until you choose.";
    $("results").hidden = !last;
    if (!last) return;
    const s = last.space;

    // Where the space goes
    const isDrive = s.isDriveRoot && s.driveTotal;
    const used = isDrive ? s.driveTotal - s.driveFree : s.tree.s;
    const segs = GROUPS.map((g) => [g, s.totals[g.key] || 0]).filter(([, b]) => b > 0).sort((a, b) => b[1] - a[1]);
    $("usage-title").textContent = `${bytes(used)} used`;
    $("usage-sub").textContent = `What fills ${last.label}, scanned ${age(last.scannedAt)}.`;
    // When the folders add up to more than Windows says is used, scale the
    // parts down so they still add up to the whole.
    const whole = Math.max(used, segs.reduce((a, [, b]) => a + b, 0));
    $("usage-list").replaceChildren(...segs.map(([g, b]) => h("li", { class: "line line-part" },
      h("span", {}, g.name),
      h("span", { class: `meter${g.key === "hidden" ? " hatch" : ""}`, "aria-hidden": "true" }, h("i", { style: `width:${Math.max(0.4, pct(b, whole)).toFixed(1)}%` })),
      h("span", { class: "size" }, bytes(b)),
      h("span", { class: "size muted" }, `${pct(b, whole) < 1 ? "<1" : Math.round(pct(b, whole))}%`))));
    const notes = [];
    if (s.totals.hidden > 0) {
      notes.push(state.info && state.info.elevated
        ? `${bytes(s.totals.hidden)} is space Windows keeps for itself, like the file system’s own records and reserved storage.`
        : `${bytes(s.totals.hidden)} is in folders that open only for administrators, plus the file system’s own records.`);
    }
    if (s.overcount > 0) {
      notes.push(`The folders add up to ${bytes(s.overcount)} more than Windows says is used: compressed files, and files Windows keeps under two names, count at full size each time.`);
    }
    if (s.cancelled) notes.push("You stopped this scan early, so the totals are only what was counted by then.");
    const kept = last.report && last.report.protected_left_out;
    if (kept && kept.count) notes.push(`Begone left out ${plural(kept.count, "folder")} (${bytes(kept.bytes)}) that Windows protects, because Windows would refuse to move them.`);
    $("usage-note").textContent = notes.join(" ");
    $("usage-note").hidden = !notes.length;

    // What can go
    const list = liveFindings().filter((f) => !heldEntryFor(f.path));
    const cleanList = $("clean-list");
    $("to-cleanup").hidden = !list.length;
    $("clean-sub").textContent = list.length ? "You choose what goes, and can put it back." : "";
    if (!last.report) {
      $("clean-title").textContent = "What can be removed";
      cleanList.replaceChildren(h("li", { class: "line muted" }, "This scan didn’t look for it. Turn that on in Scan settings and scan again."));
    } else if (!list.length) {
      $("clean-title").textContent = "Nothing to remove";
      cleanList.replaceChildren(h("li", { class: "line muted" }, "Begone found no leftovers, caches or unused apps worth your time."));
    } else {
      $("clean-title").textContent = `${bytes(cleanableBytes(list))} can be removed`;
      cleanList.replaceChildren(...CATS.map((c) => {
        const items = list.filter((f) => catOf(f) === c.key);
        return items.length ? h("li", {}, h("button", { class: "line line-cat", type: "button", onclick: () => B.storage.showKind(c.key) },
          h("span", { class: "label" }, h("b", {}, c.name), h("span", { class: "note small" }, c.note)),
          h("span", { class: "size muted" }, plural(items.length, "item")),
          h("span", { class: "size" }, bytes(items.reduce((a, f) => a + f.size_bytes, 0))))) : null;
      }).filter(Boolean));
    }

    // Where the space sits
    $("big-list").replaceChildren(...biggest(s.tree, 6).map((n) => {
      const p = pathOf(n);
      return h("li", {}, h("button", { class: "line line-big", type: "button", onclick: () => B.storage.showNode(n), title: p },
        h("span", { class: "name" }, window.BegoneTypes.fileTile({ name: n.n, path: p, dir: true }), h("span", {}, describe(p, n).name)),
        h("span", { class: "cut muted" }, where(p) || p),
        h("span", { class: "size" }, bytes(n.s))));
    }));

    // Facts about the scan
    const r = last.report;
    const facts = [`Scanned ${date(last.scannedAt)}. Added up ${plural(s.tree.f, "file")} in ${(s.elapsedMs / 1000).toFixed(1)} seconds.`];
    if (r) facts.push(`Matched ${plural(r.folders_examined, "app folder")} against ${plural(r.apps_found, "installed app")}, with last-used dates for ${count(r.apps_with_usage)} of them.`);
    $("scan-facts").textContent = facts.join(" ");
    $("scan-notes").replaceChildren(...((r && r.notes) || []).map((x) => h("li", {}, x)));

    // History
    const rows = state.history.slice(1, 7); // as many as there are biggest folders beside it
    $("history-box").hidden = !rows.length;
    $("halves").classList.toggle("no-history", !rows.length); // the folders then take the whole row
    $("history").replaceChildren(...rows.map((x) => h("tr", {},
      h("td", {}, date(x.at)),
      h("td", {}, `${x.label}, ${bytes(x.size)}`),
      h("td", {}, x.free != null ? bytes(x.free) : ""),
      h("td", {}, x.cleanable != null ? bytes(x.cleanable) : ""))));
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

  $("to-space").addEventListener("click", () => B.storage.showAll());
  $("to-cleanup").addEventListener("click", () => B.storage.showKind(""));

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
        title: `Move “${nameOf(f)}” to the holding area?`,
        body: ["Begone suggests looking at this one before removing it.", ...(f.warnings || []), "It goes to the holding area, so you can put it back."],
        ok: "Move to holding area",
      });
      if (!ok) return;
    }
    await moveItems([f]);
  }

  async function removeMany(items) {
    if (!items.length) return;
    if (items.length === 1) { await removeOne(items[0]); return; }
    const look = items.filter((f) => f.action === "ReviewOnly" || f.confidence < 0.45);
    const total = items.reduce((a, f) => a + f.size_bytes, 0);
    const ok = await confirmBox({
      title: `Move ${plural(items.length, "item")} to the holding area?`,
      body: [
        `${bytes(total)} in all. Every file is kept, and you can put any of them back.`,
        look.length ? h("p", { class: "why" }, `Begone suggests checking ${look.length === 1 ? "this one" : `these ${look.length}`} first: ${look.slice(0, 6).map(nameOf).join(", ")}${look.length > 6 ? " and more" : ""}.`) : null,
        h("ul", {}, items.slice(0, 30).map((f) => h("li", {}, `${nameOf(f)}, ${bytes(f.size_bytes)}`)), items.length > 30 ? h("li", {}, `and ${plural(items.length - 30, "more")}`) : null),
      ],
      ok: "Move to holding area",
    });
    if (ok) await moveItems(items);
  }

  async function moveItems(all) {
    const items = await adminFirst(all);
    if (!items.length) return;
    const n = items.length;
    $("storage-go").disabled = true;
    const unlisten = await listen("batch-progress", (e) => {
      if (n > 1) toast(`Moving ${e.payload.done} of ${n}…`);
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
      render();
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
      h("li", { class: "entry held" },
        window.BegoneTypes.fileTile({ name: leaf(e.original), path: e.original, dir: !/\.[a-z0-9]{1,8}$/i.test(e.original) }),
        h("span", { class: "label" },
          h("b", { title: e.original }, leaf(e.original)),
          h("span", { class: "real", title: e.original }, `${e.original}, moved ${age(e.moved_at)}`)),
        h("span", { class: "size" }, bytes(e.size_bytes)),
        h("span", { class: "row-actions" },
          h("button", { class: "btn btn-sm", type: "button", onclick: () => putBack(e) }, "Put back"),
          h("button", { class: "btn btn-sm btn-danger", type: "button", onclick: () => deleteForGood([e]) }, "Delete for good")))));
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
    }
    for (const run of extraSnaps) await run(snap);
    logEvent("done");
  }

  // What storage.js, tools.js and fetchbar.js use.
  const extraSnaps = [];
  const B = {
    inApp, call, listen, logEvent, wait, $, h, bytes, count, plural, pct, age, date, leaf, lower, join, norm, toast, confirmBox,
    openExplorer, openApps, copy, show, render, state, runScan, driveLabel,
    // The scan's tree and what was found, for storage.js.
    parents, groupOfNode, classify, segsOf, pathOf, describe, heldEntryFor, nameOf, removable, needsAdmin,
    liveFindings, CATS, catOf, removeOne, removeMany,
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
      state.selected.clear();
    },
    forgetPrefs: () => {
      state.prefs = { target: null, folder: null };
    },
  };
  window.BegoneApp = B;

  // tools.js is loaded right after this file; start once it has added its screens.
  window.addEventListener("DOMContentLoaded", start);
})();
