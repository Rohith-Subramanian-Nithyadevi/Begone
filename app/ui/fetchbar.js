// Begone desktop app: the Fetch bar's settings, the Copilot key guide, and
// the welcome that points to them the first time Begone opens.
"use strict";

(() => {
  const B = window.BegoneApp;
  const { call, listen, logEvent, wait, $, h, toast } = B;

  // In a browser without the app, sample answers so the screens can be seen.
  const demoInfo = {
    onDesktop: false, onTop: false, shortcut: "Ctrl+Space", copilotKey: false, welcomed: false,
    startWithWindows: false, packaged: false, copilotSetting: "Search", copilotApp: null,
    shortcutActive: true, shortcutError: null, autoscan: false,
    web: { searchOn: false, search: "google", searchUrl: "", aiOn: false, ai: "chatgpt", aiUrl: "" },
  };
  B.addDemoCalls({
    bar_info: async () => structuredClone(demoInfo),
    bar_set: async ({ settings }) => Object.assign(demoInfo, settings),
    bar_welcomed: async () => { demoInfo.welcomed = true; },
    bar_show: async () => { throw new Error("The bar opens from the Begone app on Windows."); },
    open_keyboard_settings: async () => { throw new Error("Windows Settings open from the Begone app on Windows."); },
    bar_selftest: async () => {},
  });

  let info = null;

  async function load() {
    try { info = await call("bar_info"); } catch (e) { toast(e.message); }
    return info;
  }

  async function save(change, done) {
    try {
      info = await call("bar_set", { settings: { ...info, ...change } });
      if (done) toast(done);
    } catch (e) { toast(e.message); }
    render();
  }

  function sw(on, label, onChange, disabled) {
    return h("button", {
      class: "switch", role: "switch", "aria-checked": String(Boolean(on)), "aria-label": label, disabled, type: "button",
      onclick: () => onChange(!on),
    }, h("span", { class: "knob", "aria-hidden": "true" }));
  }

  function row(title, note, control) {
    return h("li", { class: "set" }, h("span", { class: "label" }, h("b", {}, title), note ? h("span", { class: "note" }, note) : null), control);
  }

  // ---------- shortcut recorder

  let recording = false;
  function keyName(e) {
    if (/^Key[A-Z]$/.test(e.code)) return e.code.slice(3);
    if (/^Digit\d$/.test(e.code)) return e.code.slice(5);
    if (/^F\d{1,2}$/.test(e.code) || e.code === "Space") return e.code;
    return null;
  }
  const DEFAULT_SHORTCUT = "Ctrl+Space";
  const pretty = (s) => s.split("+").map((k) => (k === "Super" ? "Win" : k)).join(" + ");

  function recordShortcut(btn) {
    recording = true;
    btn.textContent = "Press the keys…";
    const onKey = (e) => {
      e.preventDefault();
      if (e.key === "Escape") { stop(); return; }
      const key = keyName(e);
      if (!key) return; // still holding modifiers
      const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
      if (!mods.length || (mods.length === 1 && mods[0] === "Shift")) {
        toast("Hold Win, Ctrl or Alt with the key, so it doesn’t clash with typing.");
        return;
      }
      stop();
      save({ shortcut: [...mods, key].join("+") }, `The bar now opens with ${pretty([...mods, key].join("+"))}.`);
    };
    const stop = () => { recording = false; document.removeEventListener("keydown", onKey, true); render(); };
    document.addEventListener("keydown", onKey, true);
  }

  // ---------- the panel

  function render() {
    if (!info) return;
    const sc = info.shortcut;
    const scControl = h("span", { class: "sc" },
      sc ? h("span", { class: "kbds" }, ...sc.split("+").map((k) => h("kbd", {}, k === "Super" ? "Win" : k))) : h("span", { class: "muted" }, "Off"),
      h("button", { class: "btn btn-sm", type: "button", onclick: (e) => recordShortcut(e.currentTarget) }, sc ? "Change" : "Set"),
      sc !== DEFAULT_SHORTCUT ? h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: () => save({ shortcut: DEFAULT_SHORTCUT }, "The bar opens with Ctrl + Space again.") }, "Use Ctrl + Space") : null,
      sc ? h("button", { class: "btn btn-sm btn-quiet", type: "button", onclick: () => save({ shortcut: null }, "The shortcut is off.") }, "Turn off") : null);
    const rows = [
      row("Copilot key opens the bar",
        "While Begone is running, the Copilot key brings up the bar instead of Copilot. Turn this off to give the key back to Windows.",
        sw(info.copilotKey, "Copilot key opens the bar", (on) => save({ copilotKey: on }, on ? "Press the Copilot key to try it." : "The Copilot key is back to what Windows does."))),
      row("Shortcut", info.shortcutError || (sc === DEFAULT_SHORTCUT
        ? "Works from any app while Begone is running. Apps that use Ctrl + Space themselves, like code editors, won’t see it while Begone runs; pick another shortcut if you need it there."
        : "Works from any app while Begone is running."), scControl),
      row("Start Begone when I sign in",
        "So the key and the shortcut work from the moment you sign in. Begone waits in the tray by the clock.",
        sw(info.startWithWindows, "Start Begone when I sign in", (on) => save({ startWithWindows: on }))),
      row("Keep the bar on my desktop",
        "It stays on your wallpaper, under your windows. Drag it wherever you like.",
        sw(info.onDesktop, "Keep the bar on my desktop", (on) => save({ onDesktop: on, onTop: on ? info.onTop : false }))),
    ];
    if (info.onDesktop) {
      rows.push(row("Keep it above other windows", "Always in view, even with apps open.", sw(info.onTop, "Keep it above other windows", (on) => save({ onTop: on }))));
    }
    $("bar-settings").replaceChildren(...rows);
    renderWeb();
    renderGuide();
  }

  // ---------- web and AI

  const W = window.BegoneWeb;
  const saveWeb = (change, done) => save({ web: { ...info.web, ...change } }, done);

  function webRows(title, note, on, pick, url, list) {
    const w = info.web;
    const custom = w[pick] === "custom";
    const ready = !custom || /^https?:\/\/\S+%s/.test(w[url]);
    const choose = h("select", { "aria-label": title, onchange: (e) => saveWeb({ [pick]: e.target.value, ...(e.target.value === "custom" && !/%s/.test(w[url]) ? { [on]: false } : {}) }) },
      ...list.map(([id, name]) => h("option", { value: id, selected: w[pick] === id }, name)),
      h("option", { value: "custom", selected: custom }, "My own address"));
    const rows = [row(title, note, h("span", { class: "pick" }, choose, sw(w[on], title, (v) => saveWeb({ [on]: v }), !ready)))];
    if (custom) {
      const input = h("input", { type: "url", value: w[url], placeholder: "https://example.com/search?q=%s", spellcheck: "false", "aria-label": `${title}: address` });
      input.addEventListener("keydown", (e) => { if (e.key === "Enter") input.blur(); });
      input.addEventListener("change", () => saveWeb({ [url]: input.value.trim(), [on]: /^https?:\/\/\S+%s/.test(input.value.trim()) }));
      rows.push(h("li", { class: "set-wide" }, input, h("span", { class: "note small" }, "Write %s where your text goes. Use https, or http://localhost for something running on this PC.")));
    }
    return rows;
  }

  function renderWeb() {
    if (!info.web) return;
    $("web-settings").replaceChildren(
      ...webRows("Search the web", "Adds a web search row under your results.", "searchOn", "search", "searchUrl", W.ENGINES),
      ...webRows("Ask an AI", info.web.ai === "gemini"
        ? "Gemini can’t be given text by link, so Begone copies it for you to paste there."
        : "Adds a row that opens the AI site you choose with your text in it.", "aiOn", "ai", "aiUrl", W.AIS));
  }

  // Windows' own setting for the key, and what it can and can't do yet.
  function renderGuide() {
    const steps = h("ol", { class: "steps" },
      h("li", {}, "Open ", h("b", {}, "Settings"), ", then ", h("b", {}, "Bluetooth & devices"), ", then ", h("b", {}, "Keyboard"), "."),
      h("li", {}, "Choose ", h("b", {}, "Customize Copilot key on keyboard"), "."),
      h("li", {}, "Pick ", h("b", {}, "Custom"), ", then ", h("b", {}, "Fetch"), " from the list."));
    const now = info.copilotSetting === "App" && info.copilotApp && /begone|fetch/i.test(info.copilotApp)
      ? h("p", {}, "Windows already opens Fetch with the Copilot key.")
      : null;
    const body = info.packaged
      ? [h("p", {}, "You can also set this in Windows itself, so the key opens Fetch even before Begone is running:"), steps, now]
      : [
        h("p", {}, "Windows also has its own setting for the Copilot key, but it only lists apps installed from the Microsoft Store or from a signed package. This copy of Begone isn’t installed that way yet, so Fetch won’t appear in that list."),
        h("p", {}, "The switch above does the same job while Begone is running. With “Start Begone when I sign in” on, that’s all the time."),
      ];
    $("copilot-guide").replaceChildren(
      h("h3", {}, "The Copilot key in Windows Settings"),
      ...body.filter(Boolean),
      h("button", { class: "btn btn-sm", type: "button", onclick: () => call("open_keyboard_settings").catch((e) => toast(e.message)) }, "Open keyboard settings"));
  }

  $("bar-open").addEventListener("click", () => call("bar_show").catch((e) => toast(e.message)));

  // tools.js owns the Settings screen and calls this each time it opens.
  window.BegoneFetchBar = { refresh: () => load().then(render) };

  // ---------- welcome, once

  function welcome() {
    const dlg = $("welcome");
    const sc = info && info.shortcut;
    $("welcome-body").replaceChildren(
      h("p", {}, "Press the ", h("b", {}, "Copilot key"), sc ? [" or ", h("b", {}, sc)] : null,
        " from any app and a search bar pops up. Type part of a name and press Enter: files, folders and apps open straight away."),
      h("p", { class: "fine" }, "The Copilot key works this way while Begone is running. You can change all of this in Settings, under Fetch bar."));
    dlg.returnValue = "";
    dlg.showModal();
    dlg.onclose = async () => {
      call("bar_welcomed").catch(() => {});
      if (dlg.returnValue === "try") {
        await save({ copilotKey: true });
        call("bar_show").catch((e) => toast(e.message));
      } else if (dlg.returnValue === "settings") {
        await save({ copilotKey: true });
        B.show("settings");
        $("bar-panel").scrollIntoView({ block: "start" });
      }
    };
  }

  // The bar's menu asks Begone's window for a screen.
  listen("go-view", (e) => { if (e.payload) B.show(e.payload); });
  call("take_view").then((v) => { if (v) B.show(v); }).catch(() => {});

  load().then((i) => {
    render();
    if (i && !i.welcomed && !i.autoscan) setTimeout(welcome, 900);
  });

  // CI: the welcome, the settings panel, then the bar itself, opened by the
  // shortcut and by the Copilot key as a keyboard would press them.
  B.addSnaps(async (snap) => {
    await load();
    // On a real PC the tour only looks: no Copilot key, no shortcut presses.
    if (B.state.info.autoscan === "look") return;
    welcome();
    await snap("welcome");
    $("welcome").close("later");
    await wait(300);
    B.show("settings");
    await load();
    render();
    $("bar-panel").scrollIntoView({ block: "start" });
    await snap("settings-bar");
    await save({ copilotKey: true });
    logEvent(`bar info ${JSON.stringify(info)}`);
    await call("bar_selftest").catch((e) => logEvent(`bar selftest failed: ${e.message}`));
    // The bar takes its own pictures when it opens; give it time.
    await wait(13000);
  });
})();
