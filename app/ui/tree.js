// A table whose rows open in place, like a folder tree: used by Storage and
// Memory. Only the rows on screen are drawn, so a folder with thousands of
// files scrolls like one with ten.
//
// Keys: Up, Down, Page Up, Page Down, Home and End move. Right opens a row or
// goes to its first child, Left closes it or goes to its parent. Space ticks,
// Enter opens and closes.
"use strict";

(() => {
  const ROW = 36; // --row in styles.css
  let made = 0;

  // opts:
  //   label              what the table holds, for screen readers
  //   columns            [{ key, label, width, num, value(item), cell(item) }]; the first is the name
  //   sort               { key, dir: 1 | -1 }
  //   roots()            the top rows
  //   id(item)           a name that stays the same between refreshes
  //   kids(item)         its children, [] when not listed yet, null when it can't open
  //   load(item)         lists the children first, when they aren't known yet; a promise, or null
  //   forceOpen(item)    shown open whatever the user chose (while filtering)
  //   icon(item)         a node before the name
  //   tick(item)         "on", "off", "mixed", "locked", or null for no box
  //   onTick(item, on)
  //   onSelect(item)     the row with the cursor changed
  //   rowClass(item)
  //   enter(item)        a click or Enter goes into the row instead; true when it did
  window.BegoneTree = function BegoneTree(host, opts) {
    const uid = `tt${++made}`;
    const open = new Set();
    const loading = new Set();
    let rows = [];
    let at = null; // id of the row with the cursor
    let sort = { ...opts.sort };
    let pressed = false;
    let late = false;
    let drawn = 0;

    const el = (tag, cls, attrs) => {
      const e = document.createElement(tag);
      if (cls) e.className = cls;
      for (const [k, v] of Object.entries(attrs || {})) if (v != null) e.setAttribute(k, v);
      return e;
    };
    const canvas = el("div", "tt-canvas", { role: "rowgroup" });
    const head = el("div", "tt-row tt-head", { role: "row" });
    host.classList.add("tt");
    host.tabIndex = 0;
    host.setAttribute("role", "treegrid");
    host.setAttribute("aria-label", opts.label);
    host.style.setProperty("--tt-cols", opts.columns.map((c) => c.width).join(" "));
    host.replaceChildren(head, canvas);

    const heads = opts.columns.map((c) => {
      const cell = el("div", `tt-cell${c.num ? " num" : ""}`, { role: "columnheader" });
      const b = el("button", "tt-sort", { type: "button", tabindex: "-1" });
      b.textContent = c.label;
      b.addEventListener("click", () => {
        sort = sort.key === c.key ? { key: c.key, dir: -sort.dir } : { key: c.key, dir: c.num ? -1 : 1 };
        refresh();
      });
      cell.append(b);
      head.append(cell);
      return cell;
    });

    const isOpen = (item, id) => open.has(id) || Boolean(opts.forceOpen && opts.forceOpen(item));

    function sorted(list) {
      const col = opts.columns.find((c) => c.key === sort.key);
      if (!col || !col.value) return list;
      const text = (v) => typeof v === "string";
      return list
        .map((item) => [col.value(item), item])
        .sort(([a], [b]) => (text(a) || text(b) ? String(a).localeCompare(String(b), undefined, { numeric: true, sensitivity: "base" }) : (a || 0) - (b || 0)) * sort.dir)
        .map(([, item]) => item);
    }

    function flatten() {
      rows = [];
      const add = (list, level, parent) => {
        list.forEach((item, i) => {
          const id = opts.id(item);
          const kids = opts.kids(item);
          const shown = kids !== null && isOpen(item, id);
          const index = rows.push({ item, id, level, parent, can: kids !== null, open: shown, pos: i + 1, of: list.length }) - 1;
          if (shown && kids.length) add(sorted(kids), level + 1, index);
        });
      };
      const roots = opts.roots();
      add(sorted(roots), 1, -1);
    }

    function tickBox(item) {
      const state = opts.tick ? opts.tick(item) : null;
      if (!opts.tick) return null;
      const on = state === "on" || state === "locked";
      const box = el("span", `tk${on ? " on" : ""}${state === "mixed" ? " mixed" : ""}${state === "locked" ? " locked" : ""}${state == null ? " none" : ""}`, { "aria-hidden": "true" });
      return box;
    }

    function drawRow(r, i) {
      const state = opts.tick ? opts.tick(r.item) : null;
      const extra = opts.rowClass ? opts.rowClass(r.item) : "";
      const row = el("div", `tt-row${r.id === at ? " at" : ""}${extra ? ` ${extra}` : ""}`, {
        role: "row", id: `${uid}-${i}`, "aria-level": r.level, "aria-posinset": r.pos, "aria-setsize": r.of,
        "aria-selected": String(r.id === at),
        "aria-expanded": r.can ? String(r.open) : null,
        "aria-checked": state == null ? null : state === "mixed" ? "mixed" : String(state !== "off"),
      });
      row.dataset.i = i;
      row.style.top = `${i * ROW}px`;
      opts.columns.forEach((c, n) => {
        const cell = el("div", `tt-cell${c.num ? " num" : ""}`, { role: "gridcell" });
        if (n === 0) {
          cell.classList.add("tt-name");
          cell.style.paddingLeft = `${10 + (r.level - 1) * 14}px`;
          const arrow = el("span", `tt-arrow${r.can ? "" : " none"}${r.open ? " open" : ""}${loading.has(r.id) ? " busy" : ""}`, { "aria-hidden": "true" });
          cell.append(arrow);
          const box = tickBox(r.item);
          if (box) cell.append(box);
          const ic = opts.icon && opts.icon(r.item);
          if (ic) cell.append(ic);
        }
        const v = c.cell(r.item);
        cell.append(...(Array.isArray(v) ? v : [v]).filter((x) => x != null && x !== false));
        row.append(cell);
      });
      return row;
    }

    function paint() {
      drawn = 0;
      const top = host.scrollTop;
      const from = Math.max(0, Math.floor(top / ROW) - 6);
      const to = Math.min(rows.length, Math.ceil((top + host.clientHeight) / ROW) + 6);
      canvas.style.height = `${rows.length * ROW}px`;
      const list = [];
      for (let i = from; i < to; i += 1) list.push(drawRow(rows[i], i));
      canvas.replaceChildren(...list);
      const i = rows.findIndex((r) => r.id === at);
      if (i >= from && i < to) host.setAttribute("aria-activedescendant", `${uid}-${i}`);
      else host.removeAttribute("aria-activedescendant");
      if (opts.onPaint) opts.onPaint(canvas);
    }
    const paintSoon = () => { if (!drawn) drawn = requestAnimationFrame(paint); };

    function refresh() {
      // A row replaced between press and release would swallow the click.
      if (pressed) { late = true; return; }
      const was = rows.findIndex((r) => r.id === at);
      flatten();
      if (at !== null && !rows.some((r) => r.id === at)) {
        at = rows.length ? rows[Math.min(Math.max(was, 0), rows.length - 1)].id : null;
        if (opts.onSelect) opts.onSelect(current());
      }
      heads.forEach((cell, i) => {
        const c = opts.columns[i];
        if (sort.key === c.key) cell.setAttribute("aria-sort", sort.dir > 0 ? "ascending" : "descending");
        else cell.removeAttribute("aria-sort");
      });
      host.setAttribute("aria-rowcount", rows.length);
      paint();
    }

    const current = () => { const r = rows.find((x) => x.id === at); return r ? r.item : null; };

    function go(i, quiet, silent) {
      if (!rows.length) return;
      const n = Math.min(rows.length - 1, Math.max(0, i));
      at = rows[n].id;
      if (!quiet) {
        const y = n * ROW;
        const room = host.clientHeight - head.offsetHeight;
        if (y < host.scrollTop) host.scrollTop = y;
        else if (y + ROW > host.scrollTop + room) host.scrollTop = y + ROW - room;
      }
      paint();
      if (opts.onSelect && !silent) opts.onSelect(rows[n].item);
    }

    async function setOpen(r, on) {
      if (!r.can) return;
      if (!on) { open.delete(r.id); refresh(); return; }
      if (loading.has(r.id)) return;
      const job = opts.load ? opts.load(r.item) : null;
      if (job) {
        loading.add(r.id);
        paint();
        try { await job; } catch { loading.delete(r.id); paint(); return; }
        loading.delete(r.id);
      }
      open.add(r.id);
      refresh();
    }

    function tick(r) {
      const s = opts.tick && opts.tick(r.item);
      if (s == null || s === "locked") return;
      opts.onTick(r.item, s !== "on");
      refresh();
    }

    host.addEventListener("scroll", paintSoon, { passive: true });
    new ResizeObserver(paintSoon).observe(host);
    host.addEventListener("pointerdown", () => {
      pressed = true;
      const up = () => {
        removeEventListener("pointerup", up);
        removeEventListener("pointercancel", up);
        // After the click that follows the release.
        setTimeout(() => { pressed = false; if (late) { late = false; refresh(); } }, 0);
      };
      addEventListener("pointerup", up);
      addEventListener("pointercancel", up);
    });
    canvas.addEventListener("click", (e) => {
      const row = e.target.closest(".tt-row");
      if (!row) return;
      pressed = false;
      const i = Number(row.dataset.i);
      const r = rows[i];
      if (!r) return;
      const plain = !e.target.closest(".tt-arrow, .tk");
      // The second click of a double click would land on the next list.
      if (opts.enter && plain && (e.detail > 1 || opts.enter(r.item))) return;
      go(i, true);
      if (e.target.closest(".tt-arrow")) setOpen(r, !r.open);
      else if (e.target.closest(".tk")) tick(r);
    });
    canvas.addEventListener("dblclick", (e) => {
      const row = e.target.closest(".tt-row");
      if (!row || opts.enter || e.target.closest(".tt-arrow, .tk")) return;
      const r = rows[Number(row.dataset.i)];
      if (r) setOpen(r, !r.open);
    });
    // Not while pressing: redrawing then would lose the click.
    host.addEventListener("focus", () => { if (!pressed && at === null && rows.length) go(0); });
    host.addEventListener("keydown", (e) => {
      if (e.target !== host || e.ctrlKey || e.altKey || e.metaKey) return;
      const i = rows.findIndex((r) => r.id === at);
      const r = rows[i];
      const page = Math.max(1, Math.floor(host.clientHeight / ROW) - 2);
      const act = {
        ArrowDown: () => go(i + 1),
        ArrowUp: () => go(i - 1),
        PageDown: () => go(i + page),
        PageUp: () => go(i - page),
        Home: () => go(0),
        End: () => go(rows.length - 1),
        ArrowRight: () => { if (!r) return; if (r.can && !r.open) setOpen(r, true); else if (r.open && rows[i + 1] && rows[i + 1].level > r.level) go(i + 1); },
        ArrowLeft: () => { if (!r) return; if (r.open && open.has(r.id)) setOpen(r, false); else if (r.parent >= 0) go(r.parent); },
        Enter: () => { if (r && !(opts.enter && opts.enter(r.item))) setOpen(r, !r.open); },
        " ": () => { if (r) tick(r); },
      }[e.key];
      if (!act) return;
      e.preventDefault();
      act();
    });

    return {
      refresh,
      current,
      focus: () => host.focus(),
      count: () => rows.length,
      open: (...ids) => { for (const id of ids) open.add(id); },
      closeAll: () => open.clear(),
      // Put the cursor on a row, opening what is above it first.
      reveal: (ids) => {
        for (const id of ids.slice(0, -1)) open.add(id);
        refresh();
        const i = rows.findIndex((r) => r.id === ids[ids.length - 1]);
        if (i >= 0) { go(i); host.scrollTop = Math.max(0, i * ROW - host.clientHeight / 3); }
      },
      // Scroll the cursor back into view after the table changed height.
      see: () => { const i = rows.findIndex((r) => r.id === at); if (i >= 0) go(i, false, true); },
      rest: () => { at = null; host.scrollTop = 0; },
    };
  };
})();
