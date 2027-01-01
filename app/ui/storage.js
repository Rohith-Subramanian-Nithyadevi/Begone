// Begone desktop app: the Storage screen.
//
// Three tabs over one scan: every file and folder as a tree, the things that
// can be removed (the same tree, cut down to them), and Windows' own clean-up.
// Ticking a folder ticks everything inside it that can be removed; what's
// ticked goes to the holding area. Files Begone has no reason to remove can
// be looked at and opened in File Explorer, but not ticked.
"use strict";

(() => {
  const B = window.BegoneApp;
  const {
    call, logEvent, wait, $, h, bytes, count, plural, pct, age, leaf, lower, join, norm, toast, confirmBox,
    state, parents, groupOfNode, classify, segsOf, pathOf, describe, heldEntryFor, nameOf, removable, needsAdmin,
    CATS, catOf,
  } = B;
  const { fileTile } = window.BegoneTypes;

  const ui = { tab: "all", query: "", kind: "", built: null };
  const selected = state.selected; // finding paths

  // ---------- What can be removed, looked up by path

  let live = []; // findings not in the holding area
  let byPath = new Map(); // lower-case path -> finding
  let above = new Map(); // lower-case folder -> { size, list } of the findings inside it

  function index() {
    live = B.liveFindings().filter((f) => !heldEntryFor(f.path));
    byPath = new Map(live.map((f) => [norm(f.path), f]));
    above = new Map();
    for (const f of live) {
      let p = norm(f.path);
      for (let i = p.lastIndexOf("\\"); i > 0; i = p.lastIndexOf("\\")) {
        p = p.slice(0, i);
        const a = above.get(p) || { size: 0, list: [] };
        a.size += f.size_bytes;
        a.list.push(f);
        above.set(p, a);
      }
    }
    for (const p of [...selected]) if (!byPath.has(norm(p))) selected.delete(p);
  }

  // The finding that a path is part of, if any.
  function holder(path) {
    let p = norm(path);
    for (;;) {
      if (byPath.has(p)) return byPath.get(p);
      const i = p.lastIndexOf("\\");
      if (i < 0) return null;
      p = p.slice(0, i);
    }
  }
  const inside = (path) => (above.get(norm(path)) || { list: [] }).list;

  function tickOf(path) {
    const own = holder(path);
    if (own) {
      if (!removable(own)) return null;
      const on = selected.has(own.path);
      return norm(own.path) === norm(path) ? (on ? "on" : "off") : on ? "locked" : null;
    }
    const list = inside(path).filter(removable);
    if (!list.length) return null;
    const n = list.filter((f) => selected.has(f.path)).length;
    return n === 0 ? "off" : n === list.length ? "on" : "mixed";
  }
  function setTick(path, on) {
    const own = byPath.get(norm(path));
    for (const f of own ? [own] : inside(path).filter(removable)) {
      if (on) selected.add(f.path); else selected.delete(f.path);
    }
    renderFoot();
  }

  // ---------- Why something can go, in a few words

  const CHECK = (f) => f.action === "ReviewOnly" || f.confidence < 0.45;
  const SAFE = (f) => f.action === "Quarantine" && f.confidence >= 0.65;
  function why(f) {
    const c = catOf(f);
    if (c === "leftover") return f.owner && lower(f.owner) !== lower(leaf(f.path)) ? `Left behind by ${f.owner}` : "Its app is no longer installed";
    if (c === "unused") return f.last_used ? `App last opened ${age(f.last_used)}` : "App you don’t open";
    if (c === "unknown") return "No known owner";
    return `${nameOf(f)}, made again when needed`;
  }
  const whyCell = (f) => [h("span", {}, why(f)), CHECK(f) ? h("span", { class: "warn" }, ". Check first") : null];
  const sure = (f) => (f.confidence >= 0.85 ? "very likely safe" : f.confidence >= 0.65 ? "probably safe" : f.confidence >= 0.45 ? "worth checking first" : "check carefully first");

  // A short date: how long ago for the last month, then the month and year.
  const changed = (t) => (!t ? "" : Date.now() / 1000 - t < 30 * 86400 ? age(t) : new Date(t * 1000).toLocaleDateString(undefined, { month: "short", year: "numeric" }));

  const share = (part, whole) => {
    const p = Math.min(100, pct(part, whole));
    return h("span", { class: "share" }, h("i", { style: `width:${p.toFixed(1)}%` }), h("span", {}, p > 0 && p < 0.1 ? "<0.1%" : `${p < 10 ? p.toFixed(1) : Math.round(p)}%`));
  };

  // ---------- All files

  const ids = new WeakMap();
  const extras = new WeakMap(); // folder -> its summed rows
  const pathFor = (n) => {
    if (n.small) return pathFor(n.of);
    let p = ids.get(n);
    if (!p) { p = pathOf(n); ids.set(n, p); }
    return p;
  };
  const idFor = (n) => (n.small ? `${norm(pathFor(n.of))}|${n.small}` : norm(pathFor(n)) || n.n);
  const upOf = (n) => (n.small ? n.of : parents.get(n));
  const baseOf = (n) => { const u = upOf(n); return u ? sizeOf(u) : sizeOf(n); };
  function sizeOf(n) {
    const s = state.last.space;
    return n === s.tree && s.isDriveRoot && s.driveTotal ? s.driveTotal - s.driveFree : n.s;
  }

  function extraRows(n) {
    let list = extras.get(n);
    if (list) return list;
    list = [];
    if (n.lc) list.push({ small: "files", of: n, n: plural(n.lc, "small file"), s: n.l, f: n.lc, file: true });
    if (n.rc) list.push({ small: "folders", of: n, n: plural(n.rc, "smaller folder"), s: n.r, f: 0 });
    const sp = state.last.space;
    if (n === sp.tree && sp.totals.hidden > 0) list.push({ small: "hidden", of: n, n: "Couldn’t look inside", s: sp.totals.hidden, f: 0 });
    extras.set(n, list);
    return list;
  }

  // Everything in a folder, read from the drive when first opened.
  async function listFolder(n) {
    if (!n.all) {
      const path = pathFor(n);
      const fresh = await call("space_folder", { path });
      for (const c of fresh.k || []) {
        parents.set(c, n);
        groupOfNode.set(c, classify(segsOf(join(path, c.n))) || groupOfNode.get(n) || "other");
      }
      n.all = fresh;
    }
    return n.all;
  }

  let match = null; // while filtering: node -> "self" or "above"
  function filterAll() {
    const q = lower(ui.query.trim());
    match = null;
    if (!q || !state.last) return;
    match = new Map();
    const visit = (n) => {
      if (lower(n.n).includes(q) && upOf(n)) { match.set(n, "self"); return true; }
      let any = false;
      for (const c of n.k || []) if (visit(c)) any = true;
      if (any) match.set(n, "above");
      return any;
    };
    visit(state.last.space.tree);
  }

  function kidsAll(n) {
    if (n.small === "hidden") return null;
    if (n.small) return n.kids || [];
    if (n.file || n.x || !(n.f > 0 || (n.k && n.k.length))) return null;
    if (match && match.get(n) === "above") return n.k.filter((c) => match.has(c));
    return [...(n.k || []), ...extraRows(n)];
  }

  async function loadAll(n) {
    try {
      if (n.small) {
        const listed = new Set((n.of.k || []).map((c) => c.n));
        const fresh = await listFolder(n.of);
        n.kids = (fresh.k || []).filter((c) => !listed.has(c.n) && Boolean(c.file) === (n.small === "files"));
      } else {
        const fresh = await listFolder(n);
        Object.assign(n, { k: fresh.k || [], l: fresh.l, lc: fresh.lc, r: fresh.r, rc: fresh.rc });
        extras.delete(n);
      }
    } catch (e) { toast(e.message); throw e; }
  }

  const nameCell = (n) => {
    if (n.small) return h("span", { class: "dim" }, n.n);
    const top = n === state.last.space.tree;
    const name = top ? state.last.label : describe(pathFor(n), n).name;
    return h("span", { title: pathFor(n) }, name);
  };
  const isSum = (n) => Boolean(n.small);

  const all = window.BegoneTree($("storage-all"), {
    label: "Files and folders",
    sort: { key: "size", dir: -1 },
    columns: [
      { key: "name", label: "Name", width: "minmax(var(--w-name), 1.5fr)", value: (n) => n.n, cell: nameCell },
      { key: "size", label: "Size", width: "var(--w-num)", num: true, value: (n) => (n.x ? 0 : sizeOf(n)), cell: (n) => (n.x ? "" : bytes(sizeOf(n))) },
      { key: "share", label: "Share", width: "minmax(var(--w-share), 0.7fr)", value: (n) => n.s, cell: (n) => (n.x ? null : share(sizeOf(n), baseOf(n))) },
      { key: "files", label: "Files", width: "var(--w-num)", num: true, value: (n) => n.f, cell: (n) => (n.file && !n.small ? "" : n.f ? count(n.f) : "") },
      { key: "changed", label: "Changed", width: "var(--w-date)", value: (n) => n.m || 0, cell: (n) => changed(n.m) },
      { key: "why", label: "Can be removed", width: "minmax(110px, 1fr)", value: (n) => { const f = isSum(n) ? null : holder(pathFor(n)); return f ? f.size_bytes : isSum(n) ? 0 : (above.get(norm(pathFor(n))) || { size: 0 }).size; }, cell: canCell },
    ],
    roots: () => [state.last.space.tree],
    id: idFor,
    kids: kidsAll,
    load: (n) => {
      if (match && match.get(n) === "above") return null;
      if (n.small) return n.kids ? null : loadAll(n);
      return n.k && n.k.length ? null : loadAll(n);
    },
    forceOpen: (n) => Boolean(match) && match.get(n) === "above",
    icon: (n) => (n.small && n.small !== "files" ? fileTile({ name: "", dir: true }) : fileTile({ name: n.small ? "" : n.n, path: n.small ? "" : pathFor(n), dir: !n.file })),
    tick: (n) => (isSum(n) ? null : tickOf(pathFor(n))),
    onTick: (n, on) => setTick(pathFor(n), on),
    onSelect: () => renderAbout(),
    rowClass: (n) => (n === state.last.space.tree ? "head-row" : ""),
  });

  function canCell(n) {
    if (n.x) return h("span", {}, "Needs administrator rights");
    if (isSum(n)) return null;
    const path = pathFor(n);
    const f = byPath.get(norm(path));
    if (f) return whyCell(f);
    const a = above.get(norm(path));
    return a ? `${bytes(a.size)} inside` : null;
  }

  // ---------- Can be removed: a tree of just those

  let can = { roots: [], ids: [] };
  function buildCan() {
    const q = lower(ui.query.trim());
    const list = live.filter((f) => (!ui.kind || catOf(f) === ui.kind) && (!q || lower(nameOf(f)).includes(q) || lower(f.path).includes(q)));
    const root = { kids: new Map() };
    for (const f of list) {
      let at = root;
      const parts = f.path.split("\\").filter(Boolean);
      parts.forEach((part, i) => {
        const key = lower(part);
        if (!at.kids.has(key)) at.kids.set(key, { name: part, path: parts.slice(0, i + 1).join("\\"), kids: new Map() });
        at = at.kids.get(key);
      });
      at.finding = f;
    }
    const idList = [];
    const finish = (n, top) => {
      let node = n;
      // A folder with one thing in it reads better as one row.
      while (!top && !node.finding && node.kids.size === 1) {
        [node] = node.kids.values();
      }
      const kids = [...node.kids.values()].map((k) => finish(k, false));
      const f = node.finding || null;
      const sum = (get) => kids.reduce((a, k) => a + get(k), 0);
      const out = {
        name: node.name, over: node === n ? "" : node.path.slice(n.path.length - n.name.length, -node.name.length - 1), path: node.path, finding: f, kids: kids.length ? kids : null,
        size: f ? f.size_bytes : sum((k) => k.size),
        files: f ? f.file_count : sum((k) => k.files),
        changed: f ? f.last_modified || 0 : Math.max(0, ...kids.map((k) => k.changed)),
      };
      for (const k of kids) k.up = out;
      if (!f) idList.push(norm(out.path));
      return out;
    };
    can = { roots: [...root.kids.values()].map((n) => finish(n, true)), ids: idList, list };
  }

  // What's inside a finding, listed when it's opened.
  const content = new Map();
  async function loadContent(item) {
    try {
      const fresh = await call("space_folder", { path: item.path });
      content.set(norm(item.path), (fresh.k || []).map((c) => ({
        name: c.n, path: join(item.path, c.n), size: c.s, files: c.f, changed: c.m || 0, file: Boolean(c.file), up: item, part: true,
      })));
    } catch (e) { toast(e.message); throw e; }
  }
  const canKids = (i) => {
    if (i.kids) return i.kids;
    if (i.file || (i.part && !i.files)) return null;
    if (i.finding && i.finding.file_count <= 1 && /\.[a-z0-9]{1,8}$/i.test(i.path)) return null;
    return content.get(norm(i.path)) || [];
  };

  const canTree = window.BegoneTree($("storage-can"), {
    label: "Things that can be removed",
    sort: { key: "size", dir: -1 },
    columns: [
      { key: "name", label: "Name", width: "minmax(var(--w-name), 1.5fr)", value: (i) => i.name, cell: (i) => (i.up ? [h("span", { title: i.path }, i.name), i.over ? h("span", { class: "dim cut", title: i.path }, i.over) : null] : h("span", { title: i.path }, driveName(i.name))) },
      { key: "size", label: "Size", width: "var(--w-num)", num: true, value: (i) => i.size, cell: (i) => bytes(i.size) },
      { key: "share", label: "Share", width: "minmax(var(--w-share), 0.7fr)", value: (i) => i.size, cell: (i) => share(i.size, i.up ? i.up.size : can.roots.reduce((a, r) => a + r.size, 0)) },
      { key: "files", label: "Files", width: "var(--w-num)", num: true, value: (i) => i.files, cell: (i) => (i.file ? "" : count(i.files)) },
      { key: "changed", label: "Changed", width: "var(--w-date)", value: (i) => i.changed, cell: (i) => changed(i.changed) },
      { key: "why", label: "Why it can go", width: "minmax(110px, 1fr)", value: (i) => (i.finding ? why(i.finding) : ""), cell: (i) => (i.finding ? whyCell(i.finding) : null) },
    ],
    roots: () => can.roots,
    id: (i) => norm(i.path),
    kids: canKids,
    load: (i) => (i.kids || content.has(norm(i.path)) ? null : loadContent(i)),
    icon: (i) => fileTile({ name: leaf(i.path), path: i.path, dir: !(i.file || canKids(i) === null) }),
    tick: (i) => tickOf(i.path),
    onTick: (i, on) => setTick(i.path, on),
    onSelect: () => renderAbout(),
    rowClass: (i) => (i.up ? "" : "head-row"),
  });
  const driveName = (letter) => {
    const d = state.drives.find((x) => lower(x.root).startsWith(lower(letter)));
    return d ? B.driveLabel(d) : letter;
  };

  // ---------- The row with the cursor

  function renderAbout() {
    const box = $("storage-about");
    const text = [];
    const acts = [];
    let path = null;
    let f = null;
    const n = ui.tab === "all" ? state.last && all.current() : canTree.current();
    if (n && ui.tab === "all") {
      if (n.small) {
        text.push(h("b", {}, n.n), h("p", { class: "muted" }, n.small === "hidden"
          ? state.info && state.info.elevated
            ? "Space Windows keeps for itself, like the file system’s own records and reserved storage."
            : "Folders that open only for administrators, like restore points, plus the file system’s own records."
          : "Each is too small to list next to the big items here. Open the row to see every one."));
        if (n.small === "hidden" && !(state.info && state.info.elevated)) acts.push(h("button", { class: "btn btn-sm", type: "button", onclick: B.restartAsAdmin }, "Restart as administrator"));
      } else {
        path = pathFor(n);
        f = holder(path);
        const d = describe(path, n);
        text.push(h("b", {}, d.name), h("p", { class: "path" }, path));
        if (d.note) text.push(h("p", { class: "muted" }, d.note));
      }
    } else if (n) {
      path = n.up ? n.path : `${n.path}\\`;
      f = n.finding || holder(path);
      text.push(h("b", {}, !n.up ? driveName(n.path) : f && !n.part ? nameOf(f) : leaf(path)), h("p", { class: "path" }, path));
    }
    if (f) {
      const whole = norm(f.path) === norm(path);
      if (!whole) text.push(h("p", {}, `Part of “${nameOf(f)}”, which can be removed.`));
      else {
        text.push(h("p", {}, f.reason));
        for (const w of f.warnings || []) text.push(h("p", { class: "why" }, w));
        text.push(h("p", { class: "muted" }, `${Math.round(f.confidence * 100)}% sure, ${sure(f)}.${needsAdmin(f) ? " Windows only lets an administrator move this." : ""}`));
        acts.push(removable(f)
          ? h("button", { class: "btn btn-sm", type: "button", onclick: () => B.removeOne(f) }, "Move to holding area")
          : h("button", { class: "btn btn-sm", type: "button", onclick: B.openApps }, "Uninstall in Windows Settings"));
      }
    } else if (path) {
      const a = above.get(norm(path));
      if (a) {
        text.push(h("p", {}, `${plural(a.list.length, "thing")} inside can be removed, ${bytes(a.size)}.`));
        if (ui.tab === "all") acts.push(h("button", { class: "btn btn-sm", type: "button", onclick: () => { setTab("can"); showInCan(a.list[0].path); } }, "Show what can be removed"));
      }
    }
    if (path) {
      acts.push(h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: () => B.openExplorer(path) }, "Open in File Explorer"),
        h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: () => B.copy(path) }, "Copy path"));
    }
    if (!n) text.push(h("p", { class: "muted" }, "Click a row to see what it is. Double-click a folder to open it."));
    box.replaceChildren(h("div", { class: "about-text" }, text), h("div", { class: "about-acts" }, acts));
  }

  function renderFoot() {
    const picked = live.filter((f) => selected.has(f.path));
    $("storage-clear").hidden = !picked.length;
    $("storage-go").disabled = !picked.length;
    const size = picked.reduce((a, f) => a + f.size_bytes, 0);
    $("storage-sum").textContent = picked.length
      ? `${plural(picked.length, "item")} selected, ${bytes(size)}. You can put ${picked.length === 1 ? "it" : "them"} back from the holding area.`
      : "Tick what you want to remove. Nothing is deleted until you delete it from the holding area.";
    $("storage-sum").classList.toggle("muted", !picked.length);
  }

  // ---------- The screen

  const canSize = () => live.reduce((a, f) => a + f.size_bytes, 0);

  function setTab(tab) {
    if (ui.tab !== tab) {
      ui.tab = tab;
      ui.query = "";
      $("storage-q").value = "";
    }
    render();
  }

  function renderTabs() {
    const wcTotal = wc.list ? wc.list.reduce((a, c) => a + (wcSize(c) || 0), 0) : null;
    const tabs = [
      ["all", "All files", null],
      ["can", "Can be removed", state.last && state.last.report ? bytes(canSize()) : null],
      ["windows", "Windows’ own clean-up", wcTotal != null ? bytes(wcTotal) : null],
    ];
    $("storage-tabs").replaceChildren(...tabs.map(([key, name, note]) => h("button", {
      type: "button", role: "tab", "aria-selected": String(ui.tab === key), onclick: () => setTab(key),
    }, name, note ? h("small", {}, note) : null)));
  }

  function render() {
    index();
    renderTabs();
    const s = state.last && state.last.space;
    $("storage-total").textContent = !s ? "" : s.isDriveRoot && s.driveTotal
      ? `${state.last.label}, ${bytes(s.driveTotal - s.driveFree)} used, ${bytes(s.driveFree)} free`
      : `${state.last.label}, ${bytes(s.tree.s)}`;

    const report = state.last && state.last.report;
    const windows = ui.tab === "windows";
    let empty = null;
    if (!windows && !state.last) {
      empty = [h("p", { class: "empty-title" }, "Nothing scanned yet"),
        h("p", {}, "A scan adds up every folder and looks for what can be removed. It only reads."),
        h("button", { class: "btn btn-primary", type: "button", onclick: () => { B.show("overview"); B.runScan(); } }, "Scan")];
    } else if (ui.tab === "can" && !report) {
      empty = [h("p", { class: "empty-title" }, "The last scan didn’t look for these"),
        h("p", {}, "Scan again to find leftovers from removed apps, caches, logs, temporary files and apps you no longer open."),
        h("button", { class: "btn btn-primary", type: "button", onclick: () => { $("opt-findings").checked = true; B.show("overview"); B.runScan(); } }, "Scan again")];
    }
    if (!empty && ui.tab === "can") {
      const key = state.last;
      buildCan();
      if (ui.built !== key) { ui.built = key; content.clear(); canTree.closeAll(); canTree.open(...can.ids); }
      if (ui.query || ui.kind) canTree.open(...can.ids);
      if (!can.list.length) {
        empty = ui.query || ui.kind
          ? [h("p", { class: "empty-title" }, "Nothing matches"), h("p", {}, "Try another name, or every kind.")]
          : [h("p", { class: "empty-title" }, "Nothing to remove"), h("p", {}, "Begone found no leftovers, caches or unused apps worth your time.")];
      }
    }
    if (!empty && ui.tab === "all") {
      filterAll();
      if (!all.count()) all.open(idFor(s.tree));
      if (match && !match.size) {
        empty = [h("p", { class: "empty-title" }, "Nothing matches"),
          h("p", {}, "This looks through the bigger items listed here. Fetch searches every file on the PC."),
          h("button", { class: "btn", type: "button", onclick: () => B.show("fetch") }, "Open Fetch")];
      }
    }
    $("storage-empty").hidden = !empty;
    $("storage-empty").replaceChildren(...(empty || []));
    $("storage-tools").hidden = windows || !state.last || (ui.tab === "can" && !report);
    $("storage-kind").hidden = ui.tab !== "can";
    $("storage-safe").hidden = ui.tab !== "can" || Boolean(empty);
    $("storage-all").hidden = ui.tab !== "all" || Boolean(empty);
    $("storage-can").hidden = ui.tab !== "can" || Boolean(empty);
    $("storage-about").hidden = windows || Boolean(empty);
    $("storage-foot").hidden = windows || !report;
    $("wincleanup").hidden = !windows;
    if (windows) { if (!wc.list && !wc.loading) loadWinCleanup(); else renderWinCleanup(); }
    else if (!empty) {
      if (ui.tab === "all") all.refresh(); else canTree.refresh();
      renderAbout();
    }
    renderFoot();
  }

  $("storage-kind").replaceChildren(h("option", { value: "" }, "Every kind"), ...CATS.map((c) => h("option", { value: c.key }, c.name)));
  $("storage-kind").addEventListener("change", (e) => { ui.kind = e.target.value; render(); });
  let typing = 0;
  $("storage-q").addEventListener("input", (e) => {
    ui.query = e.target.value;
    clearTimeout(typing);
    typing = setTimeout(render, 120);
  });
  $("storage-q").addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); (ui.tab === "all" ? all : canTree).focus(); }
    else if (e.key === "Escape" && ui.query) { e.target.value = ""; ui.query = ""; render(); }
  });
  $("storage-safe").addEventListener("click", () => {
    for (const f of can.list || []) if (SAFE(f)) selected.add(f.path);
    canTree.refresh();
    renderFoot();
  });
  $("storage-clear").addEventListener("click", () => {
    selected.clear();
    (ui.tab === "all" ? all : canTree).refresh();
    renderFoot();
  });
  $("storage-go").addEventListener("click", () => B.removeMany(live.filter((f) => selected.has(f.path))));

  function showInCan(path) {
    const trail = [];
    const find = (list) => {
      for (const i of list) {
        trail.push(norm(i.path));
        if (norm(i.path) === norm(path) || (i.kids && find(i.kids))) return true;
        trail.pop();
      }
      return false;
    };
    if (find(can.roots)) canTree.reveal(trail);
  }

  // Overview's links: one folder in the tree, or one kind of thing.
  function showNode(node) {
    ui.tab = "all";
    ui.query = "";
    $("storage-q").value = "";
    B.show("storage");
    const chain = [];
    for (let n = node; n; n = parents.get(n)) chain.unshift(idFor(n));
    all.reveal(chain);
    all.focus();
  }
  function showKind(key) {
    ui.tab = "can";
    ui.kind = key || "";
    $("storage-kind").value = ui.kind;
    ui.query = "";
    $("storage-q").value = "";
    B.show("storage");
  }

  // ---------- Windows' own clean-up (Disk Cleanup and Storage Sense)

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
    renderTabs();
  }

  function wcSize(c) {
    if (c.id === "updatecleanup" && wc.store) return wc.store.backups != null || wc.store.cache != null ? (wc.store.backups || 0) + (wc.store.cache || 0) : null;
    return c.bytes;
  }

  function renderWinCleanup() {
    const box = $("wincleanup");
    const head = h("div", { class: "wc-head" },
      h("p", { class: "muted" }, "The same things Disk Cleanup and Storage Sense offer. Windows deletes these for good; they don’t go to the holding area."),
      h("button", { class: "btn btn-sm", type: "button", disabled: wc.loading || wc.busy, onclick: loadWinCleanup }, wc.loading ? "Measuring…" : "Measure again"));
    if (!wc.list) { box.replaceChildren(head, h("p", { class: "loading-line" }, h("span", { class: "spinner", "aria-hidden": "true" }), "Measuring what Windows can clean…")); return; }
    if (!wc.list.length) {
      box.replaceChildren(head, h("p", { class: "muted" }, wc.error ? `Couldn’t read what Windows offers: ${wc.error}` : "Windows offers nothing to clean on this PC."));
      return;
    }
    const elevated = Boolean(state.info && state.info.elevated);
    const shown = wc.list.filter((c) => !(c.bytes === 0 && !c.unmeasured && c.id !== "recycle"));
    const none = wc.list.length - shown.length;
    const rows = shown.map((c) => {
      const size = wcSize(c);
      const sizeText = size != null ? bytes(size) : c.id === "updatecleanup" ? "" : "Windows works it out";
      const storeBtn = c.id === "updatecleanup"
        ? h("button", { class: "link", type: "button", disabled: wc.storeBusy, onclick: checkStore }, wc.storeBusy ? "Checking, about a minute…" : wc.store ? "Check again" : "Check size")
        : null;
      return h("li", {}, h("label", { class: "wc-row" },
        h("input", { type: "checkbox", checked: wc.picked.has(c.id), disabled: wc.busy || (c.bytes === 0 && !c.unmeasured), onchange: (e) => { if (e.target.checked) wc.picked.add(c.id); else wc.picked.delete(c.id); renderWinCleanup(); } }),
        h("span", { class: "wc-main" },
          h("span", { class: "wc-name" }, h("b", {}, c.name), c.admin && !elevated ? h("span", { class: "tag" }, "Needs administrator") : null),
          h("span", { class: "wc-note" }, c.note),
          c.cost ? h("span", { class: "wc-cost" }, c.cost) : null,
          c.id === "updatecleanup" && wc.store ? h("span", { class: "wc-note" }, storeLine(wc.store)) : null),
        h("span", { class: "wc-size" }, sizeText, storeBtn)));
    });
    const picked = shown.filter((c) => wc.picked.has(c.id));
    const known = picked.reduce((a, c) => a + (wcSize(c) || 0), 0);
    const anyUnknown = picked.some((c) => wcSize(c) == null);
    const needAdmin = picked.some((c) => c.admin) && !elevated;
    const focus = document.activeElement && box.contains(document.activeElement) && document.activeElement.type === "checkbox"
      ? [...box.querySelectorAll("input")].indexOf(document.activeElement) : -1;
    box.replaceChildren(head, h("ul", { class: "rows" }, rows),
      none ? h("p", { class: "muted small" }, `${plural(none, "other item")} Windows lists ${none === 1 ? "is" : "are"} already empty.`) : null,
      wc.last ? h("p", { class: "wc-result" }, wc.last) : null,
      h("div", { class: "scan-row" },
        h("button", { class: "btn btn-danger", type: "button", disabled: !picked.length || wc.busy, onclick: runWinCleanup }, wc.busy ? "Cleaning…" : "Delete for good"),
        h("p", { class: "muted" }, !picked.length ? "Pick what to clean."
          : `${plural(picked.length, "item")} picked, ${anyUnknown ? "at least " : ""}${bytes(known)}.${needAdmin ? " Windows will ask for administrator rights." : ""}`)));
    for (const x of [...box.childNodes]) if (x.nodeType === 3) x.remove(); // replaceChildren writes null as text
    if (focus >= 0) { const i = box.querySelectorAll("input")[focus]; if (i) i.focus(); }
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
    renderTabs();
  }

  async function runWinCleanup() {
    const picked = wc.list.filter((c) => wc.picked.has(c.id));
    const ok = await confirmBox({
      title: `Delete ${plural(picked.length, "item")} for good?`,
      body: [
        `${picked.map((c) => c.name).join(", ")}.`,
        "These don’t go to the holding area, so they can’t be brought back. Files an app has open are left.",
        ...picked.filter((c) => c.cost).map((c) => `${c.name}: ${c.cost}`),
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

  // ---------- Shared with Overview, and CI's pictures

  B.addView("storage", { render });
  B.storage = { showNode, showKind, showAll: () => { ui.tab = "all"; B.show("storage"); } };

  B.addSnaps(async (snap) => {
    if (!state.last) return;
    const tree = state.last.space.tree;
    const big = (tree.k || []).find((c) => c.k && c.k.length) || tree;
    showNode((big.k && big.k[0]) || big);
    await snap("storage");
    const host = [tree, ...(tree.k || [])].find((n) => !n.file && !n.x && extraRows(n).some((e) => e.small !== "hidden"));
    if (host) {
      const row = extraRows(host).find((e) => e.small !== "hidden");
      await loadAll(row).catch(() => {});
      logEvent(`space small ${row.kids ? row.kids.length : 0} items, ${bytes(row.s || 0)}`);
    }
    showKind("");
    if (can.list && can.list[0]) showInCan(can.list[0].path);
    for (const f of live) if (SAFE(f)) selected.add(f.path);
    render();
    logEvent(`storage can ${live.length} items, ${bytes(canSize())}`);
    await snap("storage-removable");
    selected.clear();
    setTab("windows");
    for (let i = 0; i < 60 && wc.loading; i += 1) await wait(500);
    await snap("storage-windows");
    B.show("holding");
    await snap("holding");
  });
})();
