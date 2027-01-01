// Passing a search on to the web or an AI site, for the bar and the window.
// Off until turned on in Settings. The address itself is built and opened by
// the Rust side (web.rs); this only names the rows.
"use strict";

window.BegoneWeb = (() => {
  const ENGINES = [["google", "Google"], ["bing", "Bing"], ["duckduckgo", "DuckDuckGo"], ["brave", "Brave Search"], ["ecosia", "Ecosia"], ["youtube", "YouTube"]];
  const AIS = [["chatgpt", "ChatGPT"], ["claude", "Claude"], ["gemini", "Gemini"], ["copilot", "Copilot"], ["perplexity", "Perplexity"]];
  const site = (url) => { try { return new URL(url).host; } catch { return "my own address"; } };
  const named = (list, id, url) => (id === "custom" ? site(url) : (list.find(([k]) => k === id) || ["", id])[1]);

  // The rows that are on, as { ai, name, label }.
  function rows(web) {
    if (!web) return [];
    const out = [];
    if (web.searchOn) { const name = named(ENGINES, web.search, web.searchUrl); out.push({ web: true, ai: false, name, label: `Search ${name}` }); }
    if (web.aiOn) { const name = named(AIS, web.ai, web.aiUrl); out.push({ web: true, ai: true, name, label: `Ask ${name}`, paste: web.ai === "gemini" }); }
    return out;
  }

  // Opens it in the browser. Returns a line to show, if there is one.
  async function open(call, row, text) {
    if (row.paste) await navigator.clipboard.writeText(text);
    await call("open_web", { text, ai: row.ai });
    return row.paste ? "Your text is copied. Paste it into Gemini." : null;
  }

  return { ENGINES, AIS, rows, open };
})();
