// Begone desktop app: the window's behaviour.
//
// Inside the app, every action goes to the Rust side (src-tauri/src/main.rs),
// which runs the `begone` program. Opened anywhere else, the page uses the
// example report in demo-data.js so the design can be worked on in a browser.
"use strict";

(() => {
  const tauri = window.__TAURI__;
  const inApp = Boolean(tauri && tauri.core && tauri.core.invoke);
  const demo = window.BEGONE_DEMO;

  // ---------- Talking to the scanner ----------

  const demoState = demo
    ? { held: structuredClone(demo.held) }
    : { held: { folder: "", items: [] } };
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));

  const demoCalls = {
    app_info: async () => ({ cliPath: null, cliVersion: null, isWindows: false, demo: true }),
    scan: async () => { await wait(1800); return structuredClone(demo.report); },
    held: async () => structuredClone(demoState.held),
    move_to_holding: async ({ path, reason }) => {
      await wait(500);
      const f = demo.report.findings.find((x) => x.path === path);
      const name = path.split("\\").pop();
      demoState.held.items.unshift({
        id: Math.random().toString(16).slice(2, 14),
        original: path,
        stored: `${demoState.held.folder}\\items\\${name}`,
        size_bytes: f ? f.size_bytes : 0,
        moved_at: Math.floor(Date.now() / 1000),
        reason,
      });
      return structuredClone(demoState.held);
    },
    put_back: async ({ id }) => {
      await wait(400);
      demoState.held.items = demoState.held.items.filter((e) => e.id !== id);
      return structuredClone(demoState.held);
    },
    show_in_explorer: async () => { throw new Error("File Explorer opens from the Begone app on Windows."); },
    open_apps_settings: async () => { throw new Error("Apps settings open from the Begone app on Windows."); },
  };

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

  // Lines for CI's check that the window works (written only when BEGONE_LOG is set).
  const logEvent = (message) => { if (inApp) tauri.core.invoke("log_event", { message }).catch(() => {}); };
  window.addEventListener("error", (e) => logEvent(`error: ${e.message} at ${e.filename}:${e.lineno}`));
  window.addEventListener("unhandledrejection", (e) => logEvent(`error: ${e.reason}`));

  // ---------- State ----------

  const state = {
    report: null,
    held: { folder: "", items: [] },
    kind: "all",
    query: "",
    sort: "expected",
    selected: null,
    busy: false,
  };

  const KINDS = {
    Leftover: { one: "Leftover", many: "Leftovers", note: "from apps that are gone", color: "var(--leftover)" },
    Cache: { one: "Cache", many: "Caches", note: "rebuild themselves", color: "var(--cache)" },
    UnusedApp: { one: "Unused app", many: "Unused apps", note: "not opened in a long time", color: "var(--unused)" },
    UnknownActive: { one: "Owner unknown", many: "Owner unknown", note: "something still writes here", color: "var(--unknown)" },
  };
  const CACHE_WORDS = {
    Cache: "cache",
    ShaderCache: "shader cache",
    Logs: "logs",
    CrashDumps: "crash dumps",
    Temp: "temporary files",
  };

  // ---------- Small helpers ----------

  const $ = (id) => document.getElementById(id);

  function h(tag, attrs = {}, ...children) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v == null || v === false) continue;
      if (k === "class") el.className = v;
      else if (k === "style") el.style.cssText = v;
      else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
      else el.setAttribute(k, v === true ? "" : v);
    }
    for (const c of children.flat()) {
      if (c == null || c === false) continue;
      el.append(c instanceof Node ? c : document.createTextNode(String(c)));
    }
    return el;
  }

  function bytes(n) {
    if (!Number.isFinite(n) || n < 1024) return `${n || 0} B`;
    const units = ["KB", "MB", "GB", "TB"];
    let v = n / 1024;
    let i = 0;
    while (v >= 1024 && i < units.length - 1) { v /= 1024; i += 1; }
    return `${v >= 100 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
  }

  const count = (n) => Number(n || 0).toLocaleString();
  const plural = (n, one, many = `${one}s`) => `${count(n)} ${n === 1 ? one : many}`;
  const nowSecs = () => Math.floor(Date.now() / 1000);

  function age(unix) {
    if (!unix) return null;
    const days = Math.floor((nowSecs() - unix) / 86400);
    if (days <= 0) return "today";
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
    return new Date(unix * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  }

  const leaf = (p) => String(p).split(/[\\/]/).filter(Boolean).pop() || String(p);

  function where(p) {
    const parts = String(p).split("\\");
    parts.pop();
    const i = parts.findIndex((x) => /^(AppData|Documents|Saved Games)$/i.test(x));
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

  const sameKey = (a, b) => String(a).toLowerCase() === String(b).toLowerCase();
  const heldEntryFor = (path) => state.held.items.find((e) => sameKey(e.original, path));

  function sureWords(f) {
    const c = f.confidence;
    if (c >= 0.85) return "Very likely safe to move";
    if (c >= 0.65) return "Probably safe to move";
    if (c >= 0.45) return "Worth checking first";
    return "Check carefully before doing anything";
  }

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
    toastTimer = setTimeout(() => { t.hidden = true; }, action ? 9000 : 5000);
  }

  // ---------- Navigation ----------

  function show(view) {
    for (const v of document.querySelectorAll(".view")) v.hidden = v.dataset.view !== view;
    for (const b of document.querySelectorAll(".nav-item")) {
      if (b.dataset.view === view) b.setAttribute("aria-current", "page");
      else b.removeAttribute("aria-current");
    }
    if (view === "findings") renderFindings();
    if (view === "holding") renderHeld();
  }

  for (const b of document.querySelectorAll(".nav-item")) {
    b.addEventListener("click", () => show(b.dataset.view));
  }

  function renderCounts() {
    const f = state.report ? state.report.findings.length : 0;
    $("count-findings").textContent = state.report ? count(f) : "";
    $("count-held").textContent = state.held.items.length ? count(state.held.items.length) : "";
  }

  // ---------- Scan ----------

  async function runScan() {
    if (state.busy) return;
    state.busy = true;
    $("scan-error").hidden = true;
    $("summary").hidden = true;
    $("scan-intro").hidden = false;
    $("scan-btn").disabled = true;
    $("scan-btn").textContent = "Scanning…";
    $("scanning").hidden = false;
    try {
      const options = {
        minSize: $("opt-min").value,
        staleDays: Number($("opt-stale").value) || 90,
        unusedDays: Number($("opt-unused").value) || 180,
        includeInUse: $("opt-all").checked,
      };
      state.report = await call("scan", { options });
      state.selected = null;
      renderSummary();
      logEvent(`scan finished: ${state.report.findings.length} findings`);
    } catch (e) {
      $("scan-error").textContent = e.message;
      $("scan-error").hidden = false;
      logEvent(`scan failed: ${e.message}`);
    } finally {
      state.busy = false;
      $("scan-btn").disabled = false;
      $("scan-btn").textContent = "Scan this PC";
      $("scanning").hidden = true;
      renderCounts();
    }
  }

  function renderSummary() {
    const r = state.report;
    const t = r.totals || {};
    const groups = [
      ["Leftover", t.leftover_bytes || 0],
      ["Cache", t.cache_bytes || 0],
      ["UnusedApp", t.unused_app_bytes || 0],
    ];
    const total = groups.reduce((a, [, b]) => a + b, 0);
    const n = r.findings.length;

    $("summary-when").textContent = `Scanned ${date(r.generated_at)}, Begone ${r.begone_version}`;
    $("summary-headline").textContent = n
      ? `Begone found ${plural(n, "thing")} worth a look, about ${bytes(total)} in all.`
      : "Nothing here looks safe to clear right now.";

    const strip = $("strip");
    strip.replaceChildren();
    strip.classList.remove("reveal");
    strip.setAttribute("aria-label", groups.map(([k, b]) => `${KINDS[k].many} ${bytes(b)}`).join(", "));
    for (const [k, b] of groups) {
      if (!b) continue;
      strip.append(h("span", { class: "strip-seg", style: `flex:${b} 1 0;background:${KINDS[k].color}` }));
    }
    strip.hidden = total === 0;
    // One orchestrated moment: the bar grows in once when a scan finishes.
    requestAnimationFrame(() => strip.classList.add("reveal"));

    const legend = $("legend");
    legend.replaceChildren();
    for (const [k, b] of groups) {
      const items = r.findings.filter((f) => f.kind === k).length;
      legend.append(
        h("li", {},
          h("span", { class: "swatch", style: `background:${KINDS[k].color}` }),
          h("span", { class: "what" }, KINDS[k].many, h("small", {}, `${plural(items, "item")}, ${KINDS[k].note}`)),
          h("span", { class: "bytes" }, bytes(b)))
      );
    }

    $("summary-meta").textContent =
      `Looked at ${plural(r.folders_examined, "folder")} and ${plural(r.apps_found, "installed app")}, ` +
      `with last-used dates for ${count(r.apps_with_usage)} of them. Nothing was changed.`;

    const notes = $("notes");
    notes.replaceChildren(...(r.notes || []).map((x) => h("li", {}, x)));

    $("review-btn").disabled = n === 0;
    $("scan-intro").hidden = true;
    $("summary").hidden = false;
  }

  $("scan-btn").addEventListener("click", runScan);
  $("rescan-btn").addEventListener("click", () => {
    $("summary").hidden = true;
    $("scan-intro").hidden = false;
    runScan();
  });
  $("review-btn").addEventListener("click", () => show("findings"));

  // ---------- Findings ----------

  function visibleFindings() {
    if (!state.report) return [];
    const q = state.query.trim().toLowerCase();
    let list = state.report.findings.filter((f) =>
      (state.kind === "all" || f.kind === state.kind) &&
      (!q || nameOf(f).toLowerCase().includes(q) || String(f.path).toLowerCase().includes(q)));
    const key = {
      expected: (f) => -(f.size_bytes * f.confidence),
      size: (f) => -f.size_bytes,
      confidence: (f) => -f.confidence,
      age: (f) => (f.last_used || f.last_modified || nowSecs()),
    }[state.sort];
    list = list.slice().sort((a, b) => key(a) - key(b));
    return list;
  }

  function renderTabs() {
    const tabs = $("kind-tabs");
    const all = state.report ? state.report.findings : [];
    const entries = [["all", "All", all.length, null]];
    for (const k of Object.keys(KINDS)) {
      const n = all.filter((f) => f.kind === k).length;
      if (n) entries.push([k, KINDS[k].many, n, KINDS[k].color]);
    }
    tabs.replaceChildren(...entries.map(([k, label, n, color]) =>
      h("button", {
        class: "tab", role: "tab", "aria-selected": String(state.kind === k),
        onclick: () => { state.kind = k; state.selected = null; renderFindings(); },
      },
      color ? h("span", { class: "dot", style: `background:${color}` }) : null,
      label, h("span", { class: "n" }, count(n)))));
  }

  function renderFindings() {
    const empty = $("findings-empty");
    const split = document.querySelector(".split");
    if (!state.report) {
      $("kind-tabs").replaceChildren();
      split.hidden = true;
      empty.hidden = false;
      empty.replaceChildren(
        h("p", { class: "empty-title" }, "No scan yet."),
        h("p", {}, "Run a scan to see leftovers, caches and apps you no longer open, each with the reason Begone thinks it can go."),
        h("button", { class: "btn btn-primary", onclick: () => { show("scan"); runScan(); } }, "Scan this PC"));
      return;
    }
    renderTabs();
    const list = visibleFindings();
    if (!list.length) {
      split.hidden = true;
      empty.hidden = false;
      empty.replaceChildren(
        h("p", { class: "empty-title" }, state.query ? "Nothing matches that filter." : "Nothing in this group."),
        h("p", {}, state.query ? "Try another name or folder, or clear the filter." : "Pick another group above."));
      return;
    }
    split.hidden = false;
    empty.hidden = true;
    if (!list.some((f) => f.id === state.selected)) state.selected = list[0].id;

    const ul = $("list");
    ul.replaceChildren(...list.map((f) => {
      const k = KINDS[f.kind] || KINDS.UnknownActive;
      const when = f.kind === "UnusedApp" && f.last_used ? `opened ${age(f.last_used)}` :
        f.last_modified ? `changed ${age(f.last_modified)}` : "";
      return h("li", {
        class: `row${heldEntryFor(f.path) ? " is-held" : ""}`,
        role: "option",
        id: `f-${f.id}`,
        "aria-selected": String(f.id === state.selected),
        style: `--kind:${k.color}`,
        onclick: () => select(f.id),
      },
      h("span", { class: "name", title: nameOf(f) }, nameOf(f)),
      h("span", { class: "size" }, bytes(f.size_bytes)),
      h("span", { class: "where", title: f.path }, where(f.path)),
      h("span", { class: "age" }, when));
    }));
    ul.setAttribute("aria-activedescendant", `f-${state.selected}`);
    renderDetail();
  }

  function select(id) {
    state.selected = id;
    for (const li of $("list").children) li.setAttribute("aria-selected", String(li.id === `f-${id}`));
    $("list").setAttribute("aria-activedescendant", `f-${id}`);
    const el = $(`f-${id}`);
    if (el) el.scrollIntoView({ block: "nearest" });
    renderDetail();
  }

  $("list").addEventListener("keydown", (e) => {
    const list = visibleFindings();
    const i = list.findIndex((f) => f.id === state.selected);
    let j = null;
    if (e.key === "ArrowDown") j = Math.min(list.length - 1, i + 1);
    else if (e.key === "ArrowUp") j = Math.max(0, i - 1);
    else if (e.key === "Home") j = 0;
    else if (e.key === "End") j = list.length - 1;
    if (j != null && list[j]) { e.preventDefault(); select(list[j].id); }
  });

  $("search").addEventListener("input", (e) => { state.query = e.target.value; renderFindings(); });
  $("sort").addEventListener("change", (e) => { state.sort = e.target.value; renderFindings(); });

  function renderDetail() {
    const box = $("detail");
    const f = state.report && state.report.findings.find((x) => x.id === state.selected);
    if (!f) { box.replaceChildren(); return; }
    const k = KINDS[f.kind] || KINDS.UnknownActive;
    box.style.setProperty("--kind", k.color);
    const heldEntry = heldEntryFor(f.path);

    const facts = h("dl", { class: "facts" },
      h("div", {}, h("dt", {}, "Size"), h("dd", {}, bytes(f.size_bytes))),
      h("div", {}, h("dt", {}, "Files"), h("dd", {}, count(f.file_count))),
      f.last_used ? h("div", {}, h("dt", {}, "Last opened"), h("dd", { title: date(f.last_used) }, age(f.last_used))) : null,
      f.last_modified ? h("div", {}, h("dt", {}, "Last change inside"), h("dd", { title: date(f.last_modified) }, age(f.last_modified))) : null,
      h("div", { class: "sure" },
        h("dt", {}, "How sure Begone is"),
        h("dd", {}, `${Math.round(f.confidence * 100)}%`),
        h("div", { class: "gauge", "aria-hidden": "true" }, h("span", { style: `width:${Math.round(f.confidence * 100)}%` }))));

    let act;
    if (heldEntry) {
      act = h("div", { class: "act" },
        h("p", { class: "held-badge" }, `In the holding area since ${date(heldEntry.moved_at)}.`),
        h("div", { class: "row-buttons" },
          h("button", { class: "btn", onclick: () => putBack(heldEntry) }, "Put it back")));
    } else if (f.action === "Quarantine") {
      act = h("div", { class: "act" },
        h("p", { class: "hint" }, `${sureWords(f)}. Moving it keeps every file, and you can put it back from the holding area at any time.`),
        h("div", { class: "row-buttons" },
          h("button", { class: "btn btn-primary", onclick: () => confirmMove(f) }, "Move to holding area"),
          h("button", { class: "btn btn-quiet", onclick: () => openExplorer(f.path) }, "Show in File Explorer")));
    } else if (f.action === "Uninstall") {
      act = h("div", { class: "act" },
        h("p", { class: "hint" }, "Remove it with its own uninstaller, so Windows and the app's launcher stay in step. Begone doesn't uninstall apps."),
        h("div", { class: "row-buttons" },
          h("button", { class: "btn btn-primary", onclick: openApps }, "Open Apps settings"),
          h("button", { class: "btn btn-quiet", onclick: () => openExplorer(f.path) }, "Show in File Explorer")));
    } else {
      act = h("div", { class: "act" },
        h("p", { class: "hint" }, "Begone won't suggest moving this one. Have a look yourself and decide."),
        h("div", { class: "row-buttons" },
          h("button", { class: "btn", onclick: () => openExplorer(f.path) }, "Show in File Explorer")));
    }

    box.replaceChildren(...[
      h("p", { class: "kind-label" }, h("span", { class: "dot" }), f.kind === "Cache" && f.category ? `${k.one}, ${CACHE_WORDS[f.category] || "cache"}` : k.one),
      h("h2", {}, nameOf(f)),
      h("p", { class: "path" }, f.path),
      h("div", { class: "path-actions" },
        h("button", { class: "link", onclick: () => copy(f.path) }, "Copy path")),
      h("p", { class: "reason" }, f.reason),
      f.warnings && f.warnings.length ? h("ul", { class: "warnings" }, f.warnings.map((w) => h("li", {}, w))) : null,
      facts,
      act].filter(Boolean));
  }

  async function copy(text) {
    try { await navigator.clipboard.writeText(text); toast("Path copied."); }
    catch { toast("Couldn't copy the path. Select it and press Ctrl+C."); }
  }

  async function openExplorer(path) {
    try { await call("show_in_explorer", { path }); } catch (e) { toast(e.message); }
  }

  async function openApps() {
    try { await call("open_apps_settings"); } catch (e) { toast(e.message); }
  }

  // ---------- Moving and putting back ----------

  function confirmMove(f) {
    const dlg = $("confirm");
    $("confirm-title").textContent = `Move “${nameOf(f)}” to the holding area?`;
    $("confirm-path").textContent = `${f.path}  (${bytes(f.size_bytes)})`;
    $("confirm-body").textContent =
      `It goes to ${state.held.folder || "Begone's holding area"}, with every file kept as it is. ` +
      "You can put it back from Holding area whenever you like.";
    dlg.returnValue = "";
    dlg.onclose = async () => {
      if (dlg.returnValue !== "move") return;
      try {
        state.held = await call("move_to_holding", { path: f.path, reason: f.reason });
        renderCounts();
        renderFindings();
        const entry = heldEntryFor(f.path);
        toast(`Moved “${nameOf(f)}” to the holding area.`, entry ? { label: "Put it back", run: () => putBack(entry) } : null);
      } catch (e) {
        toast(`Couldn't move it: ${e.message}`);
      }
    };
    dlg.showModal();
  }

  async function putBack(entry) {
    try {
      state.held = await call("put_back", { id: entry.id });
      renderCounts();
      renderFindings();
      renderHeld();
      toast(`Put back “${leaf(entry.original)}”.`);
    } catch (e) {
      toast(`Couldn't put it back: ${e.message}`);
    }
  }

  // ---------- Holding area ----------

  function renderHeld() {
    const items = state.held.items;
    const total = items.reduce((a, e) => a + (e.size_bytes || 0), 0);
    $("held-total").textContent = items.length ? `${plural(items.length, "item")}, ${bytes(total)}` : "";
    $("open-held-folder").hidden = !state.held.folder;
    $("held-empty").hidden = items.length > 0;
    $("held-list").replaceChildren(...items.map((e) =>
      h("li", {},
        h("div", {},
          h("div", { class: "name" }, leaf(e.original)),
          h("div", { class: "from" }, `From ${e.original}`),
          e.reason ? h("div", { class: "why" }, e.reason) : null),
        h("div", { class: "cell-r" },
          h("span", { class: "size" }, bytes(e.size_bytes)),
          h("span", { class: "when", title: date(e.moved_at) }, `moved ${age(e.moved_at)}`)),
        h("button", { class: "btn btn-small", onclick: () => putBack(e) }, "Put it back"))));
  }

  $("open-held-folder").addEventListener("click", () => openExplorer(state.held.folder));

  async function loadHeld() {
    try {
      state.held = await call("held");
      $("held-error").hidden = true;
    } catch (e) {
      $("held-error").textContent = `Couldn't read the holding area: ${e.message}`;
      $("held-error").hidden = false;
    }
    renderCounts();
    renderHeld();
  }

  // ---------- Start ----------

  async function start() {
    logEvent("window started");
    const status = $("rail-status");
    let info = null;
    try {
      info = await call("app_info");
      if (info.demo) {
        status.textContent = "Example data. Open the app on Windows to scan this PC.";
      } else if (!info.cliPath) {
        status.textContent = "The scanner (begone.exe) isn't next to the app.";
        status.classList.add("bad");
      } else {
        status.textContent = info.cliVersion ? `Scanner ${info.cliVersion.replace(/^begone\s*/i, "")} ready` : "Scanner ready";
      }
    } catch {
      status.textContent = "";
    }
    await loadHeld();
    renderFindings();
    if (info && info.autoscan) await autoscan(info.autoscan);

    // Outside the app, ?view=findings or ?view=holding opens that screen with the example data.
    const want = new URLSearchParams(location.search).get("view");
    if (!inApp && want) {
      state.report = structuredClone(demo.report);
      renderSummary();
      renderCounts();
      show(want);
    }
  }

  // CI only (BEGONE_AUTOSCAN): scan, then save a picture of each screen.
  async function autoscan(mode) {
    const snap = async (name) => {
      await wait(1200);
      logEvent(`snap ${name}`);
      await call("capture", { name }).catch((e) => logEvent(`snap ${name} failed: ${e}`));
    };
    await snap("start");
    await runScan();
    await snap("summary");
    if (mode === "findings" && state.report) {
      show("findings");
      await snap("findings");
      show("holding");
      await snap("holding");
    }
    logEvent("done");
  }

  start();
})();
