// Icons for files and folders, shared by the bar and every screen: the same
// ones File Explorer shows, asked from Windows once per type and then kept.
// Until one arrives (and in a plain browser) a simple outline stands in.
"use strict";

(() => {
  const extOf = (name) => { const i = name.lastIndexOf("."); return i > 0 ? name.slice(i + 1).toLowerCase() : ""; };

  const PAGE = '<svg viewBox="0 0 16 16"><path d="M3.5 1.5h6l3 3v10h-9z"/><path d="M9.5 1.5v3h3"/></svg>';
  const FOLDER = '<svg viewBox="0 0 16 16"><path d="M1.5 3.5h4.6l1.4 1.5h7v8h-13z"/></svg>';

  // Programs, shortcuts and icon files each have a picture of their own.
  const OWN = new Set(["exe", "lnk", "url", "ico", "cur", "scr", "msc", "appref-ms"]);
  // Downloads, Documents, Pictures and the like have their own folder icons.
  const HOME = /^[a-z]:\\users\\[^\\]+\\[^\\]+$/i;

  function keyOf(row) {
    if (row.dir) return row.path && HOME.test(row.path) ? `path:${row.path}` : "type:folder";
    const ext = extOf(row.name);
    if (row.path && OWN.has(ext)) return `path:${row.path}`;
    return ext && ext.length < 20 && /^[\w-]+$/.test(ext) ? `type:.${ext}` : "type:";
  }

  const MOST = 400;
  const got = new Map();
  const asking = new Set();
  let wanted = new Set();
  let timer = 0;

  function picture(url) {
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.decoding = "async";
    img.src = url;
    return img;
  }

  async function ask() {
    timer = 0;
    const tauri = window.__TAURI__;
    const ids = [...wanted].filter((id) => !got.has(id) && !asking.has(id));
    wanted = new Set();
    if (!ids.length || !(tauri && tauri.core)) return;
    for (let i = 0; i < ids.length; i += 60) {
      const part = ids.slice(i, i + 60);
      for (const id of part) asking.add(id);
      let urls = {};
      try { urls = (await tauri.core.invoke("file_icons", { ids: part })) || {}; } catch { /* outlines stay */ }
      if (got.size > MOST) for (const k of [...got.keys()].filter((x) => x.startsWith("path:"))) got.delete(k);
      for (const id of part) { asking.delete(id); got.set(id, urls[id] || null); }
      for (const t of document.querySelectorAll(".fi[data-icon]")) {
        const url = got.get(t.dataset.icon);
        if (url) { t.replaceChildren(picture(url)); t.removeAttribute("data-icon"); }
      }
    }
  }

  // The icon of one file or folder: { name, path, dir }.
  function fileTile(row, cls) {
    const t = document.createElement("span");
    t.className = `fi${cls ? ` ${cls}` : ""}`;
    t.setAttribute("aria-hidden", "true");
    const key = keyOf(row);
    const url = got.get(key);
    if (url) { t.append(picture(url)); return t; }
    t.innerHTML = row.dir ? FOLDER : PAGE;
    if (!got.has(key)) {
      t.dataset.icon = key;
      wanted.add(key);
      if (!timer) timer = setTimeout(ask, 0);
    }
    return t;
  }

  window.BegoneTypes = { extOf, fileTile, loaded: () => [...got.values()].filter(Boolean).length };
})();
