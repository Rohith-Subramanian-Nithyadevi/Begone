// Shared by the Fetch bar and the Fetch screen: a tile for each kind of
// result, and coloured tiles with a short mark for common file types.
"use strict";

(() => {
  // Kinds Fetch sorts results into, each with a small line drawing.
  const TILE = {
    document: '<path d="M6 3h5l3 3v11H6z"/><path d="M11 3v3h3M8.5 10.5h3M8.5 13h3"/>',
    folder: '<path d="M3 6.5c0-.8.6-1.5 1.4-1.5h3.3l1.5 1.6h6.4c.8 0 1.4.6 1.4 1.4v6.6c0 .8-.6 1.4-1.4 1.4H4.4c-.8 0-1.4-.6-1.4-1.4z"/>',
    picture: '<rect x="3.5" y="4.5" width="13" height="11" rx="2"/><path d="M5.5 13.5l3.5-4 2.5 3 1.5-1.5 2 2.5"/>',
    media: '<path d="M8 6.5v7l6-3.5z"/>',
    video: '<rect x="3" y="5" width="10" height="10" rx="2"/><path d="M13 9l4-2.5v7L13 11"/>',
    audio: '<path d="M8 14.5V5.5l8-1.5v9"/><circle cx="6" cy="14.5" r="2"/><circle cx="14" cy="13" r="2"/>',
    code: '<path d="M8 6l-4 4 4 4M12 6l4 4-4 4"/>',
    program: '<rect x="3.5" y="4.5" width="13" height="11" rx="2"/><path d="M3.5 8h13"/>',
    archive: '<rect x="4" y="4" width="12" height="12" rx="2"/><path d="M10 4v6M9 6h2M9 8h2"/>',
    file: '<path d="M6 3h5l3 3v11H6z"/><path d="M11 3v3h3"/>',
  };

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

  // The tile for one file or folder result: its type's tile when Begone
  // knows the extension, else the tile for its kind.
  function fileTile(row, cls) {
    const type = !row.dir && TYPE[extOf(row.name)];
    const t = document.createElement("span");
    t.setAttribute("aria-hidden", "true");
    if (type) {
      t.className = `${cls} ft ft-${type.c}`;
      if (type.svg) t.innerHTML = type.svg;
      else {
        const mk = document.createElement("span");
        mk.className = type.big ? "mk big" : type.small ? "mk small" : "mk";
        mk.textContent = type.t;
        t.append(mk);
      }
      return t;
    }
    const kind = row.dir ? "folder" : row.kind || "file";
    t.className = `${cls} t-${kind}`;
    t.innerHTML = `<svg viewBox="0 0 20 20">${TILE[kind] || TILE.file}</svg>`;
    return t;
  }

  window.BegoneTypes = { TILE, TYPE, extOf, fileTile };
})();
