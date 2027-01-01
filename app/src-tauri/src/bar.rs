//! The Fetch bar: a small search bar that can rest on the desktop and opens
//! from a keyboard shortcut or the Copilot key. It searches the same index as
//! the Fetch screen, so it shares its speed.
//!
//! How it opens:
//! - a keyboard shortcut (Ctrl+Space unless changed), while Begone runs;
//! - the Copilot key, caught by a keyboard hook while Begone runs, when the
//!   user turns that on;
//! - `begone-app.exe --bar`, which is what the packaged app's "Fetch" entry
//!   runs, so Windows can offer it in Settings for the Copilot key.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow};

/// The window's height with only the bar showing, in the page's pixels. The
/// window is exactly the bar: Windows rounds its corners and blurs behind it.
pub const COLLAPSED: f64 = 56.0;
/// The window's width until it's resized; the bar fills it.
pub const DEFAULT_WIDTH: f64 = 640.0;
pub const MIN_WIDTH: f64 = 420.0;
pub const MAX_WIDTH: f64 = 1280.0;
/// How far the bar's size can be turned down and up (the page's zoom).
pub const MIN_ZOOM: f64 = 0.8;
pub const MAX_ZOOM: f64 = 1.4;
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Space";
/// Earlier defaults; a bar still on one that nobody picked moves to the new one.
const OLD_DEFAULTS: [&str; 2] = ["Ctrl+Alt+Space", "Super+Space"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// The bar rests on the desktop, behind other windows.
    pub on_desktop: bool,
    /// The bar stays above other windows instead.
    pub on_top: bool,
    /// Global shortcut, like "Ctrl+Space". None turns it off.
    pub shortcut: Option<String>,
    /// The shortcut was picked in settings, not left at the default.
    pub shortcut_chosen: bool,
    /// Catch the Copilot key while Begone runs.
    pub copilot_key: bool,
    /// Where the bar was left, in logical pixels.
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// The bar's width in logical pixels, when it was resized.
    pub width: Option<f64>,
    /// The bar's size, as a zoom on the page (1 is normal).
    pub zoom: Option<f64>,
    /// The first-run welcome was seen.
    pub welcomed: bool,
    /// Passing searches on to the web or an AI site.
    pub web: crate::web::Web,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            on_desktop: false,
            on_top: false,
            shortcut: Some(DEFAULT_SHORTCUT.into()),
            shortcut_chosen: false,
            copilot_key: false,
            x: None,
            y: None,
            width: None,
            zoom: None,
            welcomed: false,
            web: Default::default(),
        }
    }
}

/// Prefs plus what Begone reads from Windows, for the settings screen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    #[serde(flatten)]
    pub prefs: Prefs,
    /// Begone opens when you sign in (a sign-in task, or a Run entry for Store copies).
    pub start_with_windows: bool,
    /// Installed from the MSIX package, so Windows can list it for the Copilot key.
    pub packaged: bool,
    /// Windows' own setting for the Copilot key: "Search", "App",
    /// "AppEnforcedByPolicy", or None if the PC has never set it.
    pub copilot_setting: Option<String>,
    /// The app Windows opens with the Copilot key, when it's set to one.
    pub copilot_app: Option<String>,
    /// The shortcut is registered and working right now.
    pub shortcut_active: bool,
    /// Why the shortcut couldn't be registered.
    pub shortcut_error: Option<String>,
    /// CI's run: the bar takes its own pictures.
    pub autoscan: bool,
}

static PREFS: Mutex<Option<Prefs>> = Mutex::new(None);
static SHORTCUT_ERROR: Mutex<Option<String>> = Mutex::new(None);
/// The bar was brought forward by a key or a launch, and goes back on blur.
static SUMMONED: AtomicBool = AtomicBool::new(false);
/// Showing results, so the window is taller than the bar.
static EXPANDED: AtomicBool = AtomicBool::new(false);
/// Where the bar itself sits (top-left of the collapsed window), logical.
static ANCHOR: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static SAVE_GEN: AtomicU64 = AtomicU64::new(0);

fn prefs_file() -> Option<PathBuf> {
    crate::app_dir().ok().map(|d| d.join("bar.json"))
}

pub fn prefs() -> Prefs {
    let mut g = PREFS.lock().unwrap();
    if g.is_none() {
        let mut loaded: Prefs = prefs_file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if !loaded.shortcut_chosen
            && loaded
                .shortcut
                .as_deref()
                .is_some_and(|s| OLD_DEFAULTS.contains(&s))
        {
            loaded.shortcut = Some(DEFAULT_SHORTCUT.into());
        }
        // Widths left from the old, wider defaults go back to the new one.
        if loaded.width.is_some_and(|w| w >= 760.0) {
            loaded.width = None;
        }
        *g = Some(loaded);
    }
    g.clone().unwrap()
}

fn store(p: &Prefs) {
    *PREFS.lock().unwrap() = Some(p.clone());
    if let Some(f) = prefs_file() {
        if let Ok(json) = serde_json::to_vec_pretty(p) {
            let _ = std::fs::write(f, json);
        }
    }
}

/// Begone keeps running after its window closes, so the bar and keys work.
pub fn keeps_running() -> bool {
    let p = prefs();
    p.on_desktop || p.copilot_key || start_with_windows()
}

pub fn info() -> Info {
    let (copilot_setting, copilot_app) = copilot_setting();
    Info {
        prefs: prefs(),
        start_with_windows: start_with_windows(),
        packaged: crate::system::packaged(),
        copilot_setting,
        copilot_app,
        shortcut_active: prefs().shortcut.is_some() && SHORTCUT_ERROR.lock().unwrap().is_none(),
        shortcut_error: SHORTCUT_ERROR.lock().unwrap().clone(),
        autoscan: std::env::var_os("BEGONE_AUTOSCAN").is_some(),
    }
}

/// Apply everything at start: shortcut, Copilot key, and the bar if it rests
/// on the desktop.
pub fn start(app: &AppHandle) {
    let p = prefs();
    let _ = apply_shortcut(app, p.shortcut.as_deref());
    keys::set_copilot(app, p.copilot_key);
    if p.on_desktop {
        go(app, Target::Rest);
    } else if p.copilot_key || p.shortcut.is_some() {
        // Made now, hidden, so the key brings it up at once.
        let _ = window(app);
    }
}

/// Change the bar's settings from the settings screen. Each change applies
/// at once; turning a thing off undoes it.
pub fn set(app: &AppHandle, next: Prefs, start_with: bool) -> Result<Info, String> {
    let before = prefs();
    let mut next = next;
    for (on, pick, url) in [
        (next.web.search_on, &next.web.search, &next.web.search_url),
        (next.web.ai_on, &next.web.ai, &next.web.ai_url),
    ] {
        if on && pick == "custom" {
            crate::web::check_custom(url)?;
        }
    }
    // Position and the welcome flag aren't the settings screen's to change.
    next.x = before.x;
    next.y = before.y;
    next.width = before.width;
    next.zoom = before.zoom;
    next.welcomed = next.welcomed || before.welcomed;
    next.shortcut_chosen = before.shortcut_chosen || next.shortcut != before.shortcut;

    if next.shortcut != before.shortcut {
        apply_shortcut(app, next.shortcut.as_deref())?;
    }
    if next.copilot_key != before.copilot_key {
        keys::set_copilot(app, next.copilot_key);
    }
    if start_with != start_with_windows() {
        set_start_with_windows(start_with)?;
    }
    store(&next);
    if (next.on_desktop != before.on_desktop || next.on_top != before.on_top)
        && !SUMMONED.load(Ordering::SeqCst)
    {
        go(
            app,
            if next.on_desktop || next.on_top {
                Target::Rest
            } else {
                Target::Hidden
            },
        );
    }
    crate::log_line(&format!(
        "bar: settings desktop={} top={} shortcut={:?} copilot={} startup={}",
        next.on_desktop, next.on_top, next.shortcut, next.copilot_key, start_with
    ));
    Ok(info())
}

pub fn mark_welcomed() {
    let mut p = prefs();
    p.welcomed = true;
    store(&p);
}

// ------------------------------------------------------------------ window

/// The bar's width, in logical pixels.
pub fn width() -> f64 {
    prefs()
        .width
        .unwrap_or(DEFAULT_WIDTH)
        .clamp(MIN_WIDTH, MAX_WIDTH)
}

/// The bar's size, as the page's zoom.
pub fn zoom() -> f64 {
    prefs().zoom.unwrap_or(1.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

/// The window's height with only the bar showing, in logical pixels.
fn collapsed() -> f64 {
    COLLAPSED * zoom()
}

fn default_place(app: &AppHandle) -> (f64, f64) {
    if let Ok(Some(m)) = app.primary_monitor() {
        let s = m.scale_factor();
        let (mx, my) = (m.position().x as f64 / s, m.position().y as f64 / s);
        let (mw, mh) = (m.size().width as f64 / s, m.size().height as f64 / s);
        return (mx + (mw - width()) / 2.0, my + mh * 0.26);
    }
    (300.0, 160.0)
}

/// The bar's window, made the first time it's needed.
pub fn window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window("bar") {
        return Some(w);
    }
    let (x, y) = desk_place(app);
    *ANCHOR.lock().unwrap() = Some((x, y));
    let built = tauri::WebviewWindowBuilder::new(app, "bar", WebviewUrl::App("bar.html".into()))
        .title("Fetch")
        .inner_size(width(), collapsed())
        .position(x, y)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .build();
    match built {
        Ok(w) => {
            frameless(&w);
            no_frame(&w);
            shape(&w);
            // The page draws a pill with round ends. Windows' live blur only
            // follows its own small corner, so it stays off and the window
            // stays clear and square around the pill.
            set_blur(&w, false);
            BLUR.store(false, Ordering::SeqCst);
            if (zoom() - 1.0).abs() > 0.001 {
                let _ = w.set_zoom(zoom());
            }
            Some(w)
        }
        Err(e) => {
            crate::log_line(&format!("bar: couldn't open its window: {e}"));
            None
        }
    }
}

/// Where the bar rests on the desktop: centred, a quarter of the way down the main screen.
fn desk_place(app: &AppHandle) -> (f64, f64) {
    default_place(app)
}

/// Where the bar pops up when called: centred on the screen the pointer is
/// on, a quarter of the way down, like Spotlight.
fn pop_place(app: &AppHandle) -> (f64, f64) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|c| app.monitor_from_point(c.x, c.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let s = m.scale_factor();
        let (mx, my) = (m.position().x as f64 / s, m.position().y as f64 / s);
        let (mw, mh) = (m.size().width as f64 / s, m.size().height as f64 / s);
        return (mx + (mw - width()) / 2.0, my + mh * 0.26);
    }
    (300.0, 200.0)
}

fn place(w: &WebviewWindow, at: (f64, f64)) {
    *ANCHOR.lock().unwrap() = Some(at);
    EXPANDED.store(false, Ordering::SeqCst);
    let _ = w.set_size(LogicalSize::new(width(), collapsed()));
    let _ = w.set_position(LogicalPosition::new(at.0, at.1));
}

// ------------------------------------------------------------------ motion
//
// Opening and closing are one motion each, led by the page, and Windows never
// puts a frame on the screen that the page didn't just draw:
// - To open, the window is placed and shown *cloaked*: Windows composes it
//   but keeps it off the screen. The page resets itself, draws, and says it's
//   ready; only then is the window uncloaked, and the page fades the bar in.
// - To close, the page fades the bar out, and the window is cloaked before
//   it's hidden, so nothing of the old bar can flash up on the next opening.
// If the page doesn't answer in time, Begone carries on without it.

/// Where the bar is going.
#[derive(Debug, Clone)]
enum Target {
    /// Up in the middle of the screen, with the cursor in it.
    Pop(String),
    /// Back on the desktop (or kept on top), where it was left.
    Rest,
    /// Out of sight.
    Hidden,
}

#[derive(Debug, Clone)]
enum Stage {
    /// Waiting for the page to fade the bar out.
    Out(Target),
    /// Waiting for the page to be ready to fade the bar in.
    In { focus: bool, by: Option<String> },
}

struct Step {
    gen: u64,
    stage: Stage,
}

static STEP: Mutex<Option<Step>> = Mutex::new(None);
static GEN: AtomicU64 = AtomicU64::new(0);
/// "pop", "rest" or "hidden": what the bar is doing now.
static MODE: Mutex<&'static str> = Mutex::new("hidden");
/// Windows blurs what's behind the bar live (acrylic).
static BLUR: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Arrive {
    gen: u64,
    mode: &'static str,
    by: Option<String>,
    blur: bool,
}

/// What the page asks for when it starts, in case it missed an arrival.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub shown: bool,
    pub mode: &'static str,
    pub zoom: f64,
    pub blur: bool,
    /// An opening waiting for the page: its number, so a page that loaded
    /// late can say it's ready.
    pub pending: Option<u64>,
    /// What that opening is for: "pop" or "rest".
    pub pending_mode: Option<&'static str>,
}

fn logical_pos(w: &WebviewWindow) -> (f64, f64) {
    let s = w.scale_factor().unwrap_or(1.0);
    w.outer_position()
        .map(|p| (p.x as f64 / s, p.y as f64 / s))
        .unwrap_or((0.0, 0.0))
}

pub fn state(app: &AppHandle) -> State {
    PAGE_SEEN.fetch_add(1, Ordering::SeqCst);
    // Each lock is taken and let go on its own line: the same lock twice in
    // one expression would wait on itself.
    let w = app.get_webview_window("bar");
    let mode = *MODE.lock().unwrap();
    let pending = STEP.lock().unwrap().as_ref().and_then(|s| match s.stage {
        Stage::In { .. } => Some(s.gen),
        Stage::Out(_) => None,
    });
    State {
        shown: w.is_some_and(|w| w.is_visible().unwrap_or(false)) && !cloaked(),
        mode,
        zoom: zoom(),
        blur: BLUR.load(Ordering::SeqCst),
        pending,
        pending_mode: Some(mode).filter(|m| *m != "hidden"),
    }
}

/// Run `step_done` for this step later, in case the page never answers.
fn later(app: &AppHandle, gen: u64, ms: u64) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            step_done(&handle, gen, true);
        });
    });
}

/// Move the bar to where it's going, fading out first if it's showing.
fn go(app: &AppHandle, target: Target) {
    let Some(w) = window(app) else { return };
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if w.is_visible().unwrap_or(false) && !cloaked() {
        *STEP.lock().unwrap() = Some(Step {
            gen,
            stage: Stage::Out(target),
        });
        let _ = app.emit_to("bar", "bar-out", gen);
        later(app, gen, 320);
    } else {
        *STEP.lock().unwrap() = None;
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
        }
        arrive(app, &w, gen, target);
    }
}

/// The page finished its part of a step, or took too long. Returns true
/// when the step was still the current one.
pub fn step_done(app: &AppHandle, gen: u64, late: bool) -> bool {
    let step = {
        let mut g = STEP.lock().unwrap();
        if g.as_ref().is_some_and(|s| s.gen == gen) {
            g.take()
        } else {
            None
        }
    };
    let Some(step) = step else { return false };
    let Some(w) = app.get_webview_window("bar") else {
        return false;
    };
    if late {
        crate::log_line("bar: the page was slow, so Begone went on without it");
    }
    match step.stage {
        Stage::Out(target) => {
            cloak(&w, true);
            set_blur(&w, false);
            let _ = w.hide();
            arrive(app, &w, gen, target);
        }
        Stage::In { focus, by } => {
            if !w.is_visible().unwrap_or(false) {
                let _ = w.show();
            }
            no_frame(&w);
            cloak(&w, false);
            if focus {
                let _ = w.unminimize();
                let _ = w.set_focus();
                to_front(&w);
            }
            let mode = *MODE.lock().unwrap();
            let _ = app.emit_to("bar", "bar-shown", mode);
            if let Some(by) = by {
                crate::log_line(&format!("bar: opened by {by}"));
            }
        }
    }
    true
}

/// The window is hidden: put it where it's going, and get the page ready.
fn arrive(app: &AppHandle, w: &WebviewWindow, gen: u64, target: Target) {
    match target {
        Target::Hidden => {
            *MODE.lock().unwrap() = "hidden";
            fit(w, COLLAPSED);
            crate::lean::rest(w, false);
        }
        Target::Pop(by) => {
            *MODE.lock().unwrap() = "pop";
            place(w, pop_place(app));
            crate::lean::wake(w);
            let _ = w.set_always_on_bottom(false);
            let _ = w.set_always_on_top(true);
            no_frame(w);
            prepare(app, w, gen, "pop", Some(by));
        }
        Target::Rest => {
            *MODE.lock().unwrap() = "rest";
            place(w, desk_place(app));
            crate::lean::wake(w);
            rest(w, &prefs());
            no_frame(w);
            prepare(app, w, gen, "rest", None);
        }
    }
}

/// Show the window cloaked, so the page can draw its first frame where no
/// one sees it, and ask the page to get ready.
fn prepare(app: &AppHandle, w: &WebviewWindow, gen: u64, mode: &'static str, by: Option<String>) {
    *STEP.lock().unwrap() = Some(Step {
        gen,
        stage: Stage::In {
            focus: mode == "pop",
            by: by.clone(),
        },
    });
    cloak(w, true);
    let _ = w.show();
    no_frame(w);
    let _ = app.emit_to(
        "bar",
        "bar-in",
        Arrive {
            gen,
            mode,
            by,
            blur: BLUR.load(Ordering::SeqCst),
        },
    );
    // A page that has only just been made needs longer to load.
    let fresh = PAGE_SEEN.load(Ordering::SeqCst) == 0;
    later(app, gen, if fresh { 2500 } else { 450 });
}

/// The page has asked for the bar's state at least once, so it's loaded.
pub static PAGE_SEEN: AtomicU64 = AtomicU64::new(0);

/// Bring the bar up in the middle of the screen and put the cursor in it.
pub fn summon(app: &AppHandle, by: &str) {
    SUMMONED.store(true, Ordering::SeqCst);
    go(app, Target::Pop(by.to_string()));
}

/// Open the bar, or put it away if it's already in front or on its way.
pub fn toggle(app: &AppHandle, by: &str) {
    if let Some(w) = app.get_webview_window("bar") {
        let opening = STEP.lock().unwrap().is_some();
        if SUMMONED.load(Ordering::SeqCst)
            && (opening || (w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false)))
        {
            dismiss(app);
            return;
        }
    }
    summon(app, by);
}

/// Put the bar back: on the desktop, on top, or out of sight.
pub fn dismiss(app: &AppHandle) {
    SUMMONED.store(false, Ordering::SeqCst);
    let p = prefs();
    go(
        app,
        if p.on_desktop || p.on_top {
            Target::Rest
        } else {
            Target::Hidden
        },
    );
}

fn rest(w: &WebviewWindow, p: &Prefs) {
    if p.on_top {
        let _ = w.set_always_on_bottom(false);
        let _ = w.set_always_on_top(true);
    } else {
        let _ = w.set_always_on_top(false);
        let _ = w.set_always_on_bottom(true);
    }
}

/// CI only: keep the bar up while Begone's window is put away for a picture.
pub static HOLD: AtomicBool = AtomicBool::new(false);

pub fn on_blur(app: &AppHandle) {
    // Losing focus brings Windows' title bar style back; take it off again
    // before the bar fades, so no frame shows around the pill.
    if let Some(w) = app.get_webview_window("bar") {
        no_frame(&w);
    }
    if HOLD.load(Ordering::SeqCst) {
        return;
    }
    if SUMMONED.load(Ordering::SeqCst) {
        if STEP.lock().unwrap().is_none() {
            dismiss(app);
        }
    } else if let Some(w) = app.get_webview_window("bar") {
        // Clicked away from a resting bar: fold its results away.
        let _ = app.emit_to("bar", "bar-rest", ());
        fit(&w, COLLAPSED);
    }
}

/// The bar moved: remember where a resting bar was left, a moment after it
/// stops.
pub fn on_moved(app: &AppHandle) {
    let Some(w) = app.get_webview_window("bar") else {
        return;
    };
    // Only the resting bar's place is kept; the pop-up always centres.
    if EXPANDED.load(Ordering::SeqCst)
        || SUMMONED.load(Ordering::SeqCst)
        || STEP.lock().unwrap().is_some()
    {
        return;
    }
    let (x, y) = logical_pos(&w);
    *ANCHOR.lock().unwrap() = Some((x, y));
    let gen = SAVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        if SAVE_GEN.load(Ordering::SeqCst) != gen {
            return;
        }
        let mut p = prefs();
        p.x = Some(x);
        p.y = Some(y);
        store(&p);
    });
}

/// Make the bar wider or narrower, from its right edge or its left one.
/// Returns the width it got.
pub fn resize(w: &WebviewWindow, to: f64, from_left: bool) -> f64 {
    let to = to.clamp(MIN_WIDTH, MAX_WIDTH);
    let s = w.scale_factor().unwrap_or(1.0);
    let (x, top) = logical_pos(w);
    let (old, height) = w
        .outer_size()
        .map(|z| (z.width as f64 / s, z.height as f64 / s))
        .unwrap_or((width(), collapsed()));
    let nx = if from_left { x + old - to } else { x };
    if let Some(a) = ANCHOR.lock().unwrap().as_mut() {
        a.0 = nx;
    }
    let _ = w.set_size(LogicalSize::new(to, height));
    if from_left {
        let _ = w.set_position(LogicalPosition::new(nx, top));
    }
    let gen = SAVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let resting = !SUMMONED.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if SAVE_GEN.load(Ordering::SeqCst) == gen {
            let mut p = prefs();
            p.width = Some(to);
            if resting && from_left {
                p.x = Some(nx);
            }
            store(&p);
        }
    });
    to
}

/// Where an edge drag started: the pointer's x (physical), the bar's width
/// then (logical), and which edge.
static EDGE: Mutex<Option<(f64, f64, bool)>> = Mutex::new(None);

/// An edge of the bar was grabbed.
pub fn edge_start(app: &AppHandle, w: &WebviewWindow, from_left: bool) {
    let s = w.scale_factor().unwrap_or(1.0);
    let wide = w
        .outer_size()
        .map(|z| z.width as f64 / s)
        .unwrap_or_else(|_| width());
    let cx = app.cursor_position().map(|p| p.x).unwrap_or(0.0);
    *EDGE.lock().unwrap() = Some((cx, wide, from_left));
}

/// The grabbed edge moved: follow the pointer. Returns the width it got.
pub fn edge_move(app: &AppHandle, w: &WebviewWindow) -> f64 {
    let Some((sx, start, left)) = *EDGE.lock().unwrap() else {
        return width();
    };
    let Ok(c) = app.cursor_position() else {
        return start;
    };
    let d = (c.x - sx) / w.scale_factor().unwrap_or(1.0);
    resize(w, if left { start - d } else { start + d }, left)
}

/// Make the whole bar bigger or smaller. Returns the size it got.
pub fn set_zoom(w: &WebviewWindow, to: f64) -> f64 {
    let to = (to.clamp(MIN_ZOOM, MAX_ZOOM) * 20.0).round() / 20.0;
    let mut p = prefs();
    p.zoom = Some(to);
    store(&p);
    let _ = w.set_zoom(to);
    if !EXPANDED.load(Ordering::SeqCst) {
        let _ = w.set_size(LogicalSize::new(width(), collapsed()));
    }
    crate::log_line(&format!("bar: size set to {:.0}%", to * 100.0));
    to
}

/// Size the window to what the bar shows (`height` in the page's pixels).
/// Results open below the bar, or above it when the bar sits near the
/// bottom of the screen. Returns true when they open above.
/// How the window was fitted: whether the results open above the pill, and
/// how tall the bar may be there, in the page's own pixels.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Fit {
    pub up: bool,
    pub room: f64,
}

/// Sizes the window to the page's height. The results open below the pill
/// when they fit there, above it when they fit there instead, and otherwise
/// on the roomier side, cut to the screen, so no part of the bar is ever off
/// the screen.
pub fn fit(w: &WebviewWindow, height: f64) -> Fit {
    let z = zoom();
    let low = collapsed();
    let most = 600.0 * z;
    let mut height = (height * z).clamp(low, most);
    let s = w.scale_factor().unwrap_or(1.0);
    let wide = w
        .outer_size()
        .map(|z| z.width as f64 / s)
        .unwrap_or_else(|_| width());
    let anchor = *ANCHOR.lock().unwrap();
    let Some((x, y)) = anchor else {
        let _ = w.set_size(LogicalSize::new(wide, height));
        return Fit {
            up: false,
            room: most / z,
        };
    };
    let expanded = height > low + 1.0;
    let (mut below, mut above) = (most, most);
    if let Ok(Some(m)) = w.current_monitor() {
        let s = m.scale_factor();
        let top = m.position().y as f64 / s;
        let bottom = top + m.size().height as f64 / s;
        below = bottom - 8.0 - y;
        above = y + low - top - 8.0;
    }
    let up = expanded && height > below && (height <= above || above > below);
    let room = (if up { above } else { below }).clamp(low, most);
    if expanded {
        height = height.min(room);
    }
    EXPANDED.store(expanded, Ordering::SeqCst);
    let top = if up { y + low - height } else { y };
    let _ = w.set_size(LogicalSize::new(wide, height));
    let _ = w.set_position(LogicalPosition::new(x, top));
    Fit { up, room: room / z }
}

// ------------------------------------------------------------------ glass

/// The tint Windows lays over its blur, as 0xAABBGGRR: a neutral grey, dark
/// or light with Windows' own mode, like a launcher's glass. The page adds a
/// thin rim and, while fading, a solid tint.
const TINT_DARK: u32 = 0x66_24_22_20;
const TINT_LIGHT: u32 = 0x55_F4_F2_F2;

/// Turn the glass on or off. The page leads: Windows draws the blur under the
/// page, where a fade can't reach it, so the page fades in on a solid tint,
/// then turns the glass on beneath it; going away, it turns the glass off
/// first, then fades.
pub fn glass(w: &WebviewWindow, on: bool) {
    if BLUR.load(Ordering::SeqCst) {
        set_blur(w, on);
    }
}

/// Ask Windows to blur whatever is behind the bar, live: the glass follows
/// the screen as it scrolls and changes, with nothing captured or kept. The
/// blur is cut to the window's region, so it takes the bar's shape. Returns
/// false when this Windows can't, and the page then uses a solid tint.
fn set_blur(w: &WebviewWindow, on: bool) -> bool {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::core::BOOL;
        use windows::core::{s, w};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

        #[repr(C)]
        struct AccentPolicy {
            state: u32,
            flags: u32,
            color: u32,
            animation: u32,
        }
        #[repr(C)]
        struct CompositionData {
            attribute: u32,
            data: *mut std::ffi::c_void,
            size: usize,
        }
        const WCA_ACCENT_POLICY: u32 = 19;
        const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
        type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

        // SAFETY: user32 stays loaded for the life of the process; the
        // function's signature is the one Windows has used since Windows 10,
        // and both structs live for the call.
        unsafe {
            let Ok(user32) = LoadLibraryW(w!("user32.dll")) else {
                return false;
            };
            let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
                return false;
            };
            let set: SetWca = std::mem::transmute(f);
            let mut policy = AccentPolicy {
                state: if on {
                    ACCENT_ENABLE_ACRYLICBLURBEHIND
                } else {
                    0
                },
                flags: 0,
                color: if matches!(w.theme(), Ok(tauri::Theme::Light)) {
                    TINT_LIGHT
                } else {
                    TINT_DARK
                },
                animation: 0,
            };
            let mut data = CompositionData {
                attribute: WCA_ACCENT_POLICY,
                data: &mut policy as *mut _ as *mut _,
                size: std::mem::size_of::<AccentPolicy>(),
            };
            return set(hwnd, &mut data).as_bool();
        }
    }
    let _ = (w, on);
    false
}

static CLOAKED: AtomicBool = AtomicBool::new(false);

fn cloaked() -> bool {
    CLOAKED.load(Ordering::SeqCst)
}

/// Keep the window off the screen while Windows still composes it, so the
/// page can draw before anyone sees it.
fn cloak(w: &WebviewWindow, on: bool) {
    CLOAKED.store(on, Ordering::SeqCst);
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::core::BOOL;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
        let value = BOOL::from(on);
        // SAFETY: the value lives for the call and its size is passed along.
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                &value as *const _ as _,
                std::mem::size_of::<BOOL>() as u32,
            )
        };
    }
    #[cfg(not(windows))]
    let _ = w;
}

pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(ABC[(n >> 18) as usize & 63] as char);
        out.push(ABC[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            ABC[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            ABC[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Keep Windows from ever drawing a frame on the bar. The window library
/// puts the title-bar style back when focus changes, so rather than chase
/// it, the bar answers Windows' frame questions itself: the whole window is
/// the page (WM_NCCALCSIZE), and no frame is painted when it gains or loses
/// focus (WM_NCACTIVATE, WM_NCPAINT).
fn frameless(w: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
        use windows::Win32::UI::WindowsAndMessaging::{WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCPAINT};

        unsafe extern "system" fn proc(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
            _id: usize,
            _data: usize,
        ) -> LRESULT {
            match msg {
                WM_NCCALCSIZE if wp.0 != 0 => LRESULT(0),
                WM_NCPAINT => LRESULT(0),
                // Says "handled" without letting Windows repaint a caption.
                WM_NCACTIVATE => LRESULT(1),
                // SAFETY: passes the message on untouched.
                _ => unsafe { DefSubclassProc(hwnd, msg, wp, lp) },
            }
        }
        // SAFETY: the bar's window lives as long as the app; the callback is
        // a plain function with no captured state.
        let ok = unsafe { SetWindowSubclass(hwnd, Some(proc), 0xBA2, 0) }.as_bool();
        crate::log_line(&format!(
            "bar: frame {}",
            if ok {
                "kept off for good"
            } else {
                "hook failed"
            }
        ));
    }
}

/// Takes every trace of a window frame off the bar. Without this, Windows
/// draws a faint caption (an icon and a close button) and its thin window
/// border wherever the glass's soft edges let the screen show through, and
/// may add its own fade on top of the bar's.
/// Put the summoned bar over every window and give it the keyboard.
///
/// Windows only lets the app that owns the foreground hand it over, so a
/// plain focus request fails when the bar was opened from a keyboard hook (the
/// Copilot key, Win+Space): the bar would sit behind what you were using. For
/// the moment of the switch, share input with the window in front, as
/// launchers do, and keep the bar in the top-most layer.
fn to_front(w: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use windows::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
            SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        // SAFETY: plain calls on this window and the one in front; the input
        // sharing is undone before returning.
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let front = GetForegroundWindow();
            if front == hwnd {
                return;
            }
            let me = GetCurrentThreadId();
            let theirs = if front.0.is_null() {
                0
            } else {
                GetWindowThreadProcessId(front, None)
            };
            let shared =
                theirs != 0 && theirs != me && AttachThreadInput(me, theirs, true).as_bool();
            let _ = BringWindowToTop(hwnd);
            let got = SetForegroundWindow(hwnd).as_bool();
            let _ = SetFocus(Some(hwnd));
            if shared {
                let _ = AttachThreadInput(me, theirs, false);
            }
            crate::log_line(&format!(
                "bar: brought to front ({})",
                if got || GetForegroundWindow() == hwnd {
                    "has focus"
                } else {
                    "Windows kept focus elsewhere"
                }
            ));
        }
    }
    #[cfg(not(windows))]
    let _ = w;
}

fn no_frame(w: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
            DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        };
        let size = |n: usize| n as u32;
        // SAFETY: each value lives for the call and its size is passed along.
        unsafe {
            let border = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border as *const _ as _,
                size(std::mem::size_of_val(&border)),
            );
            let corners = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corners as *const _ as _,
                size(std::mem::size_of_val(&corners)),
            );
            let off: i32 = 1; // TRUE
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &off as *const _ as _,
                size(std::mem::size_of_val(&off)),
            );
        }
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, WS_BORDER,
            WS_CAPTION, WS_DLGFRAME, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
            WS_THICKFRAME,
        };
        let frame = (WS_CAPTION
            | WS_BORDER
            | WS_DLGFRAME
            | WS_THICKFRAME
            | WS_SYSMENU
            | WS_MINIMIZEBOX
            | WS_MAXIMIZEBOX)
            .0 as isize;
        // SAFETY: reading and setting the style bits of the bar's own window.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let plain = (style & !frame) | WS_POPUP.0 as isize;
            if plain != style {
                SetWindowLongPtrW(hwnd, GWL_STYLE, plain);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED
                        | SWP_NOMOVE
                        | SWP_NOSIZE
                        | SWP_NOZORDER
                        | SWP_NOOWNERZORDER
                        | SWP_NOACTIVATE,
                );
                crate::log_line(&format!("bar: frame taken off ({style:#x} to {plain:#x})"));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = w;
}

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    #[test]
    fn win_space_is_known_however_written() {
        assert!(is_win_space("Super+Space"));
        assert!(is_win_space("Space+Win"));
        assert!(!is_win_space("Ctrl+Alt+Space"));
        assert!(!is_win_space("Super+Shift+Space"));
    }
}

#[cfg(test)]
mod glass_tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}

// ------------------------------------------------------------------ shortcut

/// Register the global shortcut, replacing the old one.
pub fn apply_shortcut(app: &AppHandle, shortcut: Option<&str>) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    *SHORTCUT_ERROR.lock().unwrap() = None;
    // Windows keeps Win+Space for itself, so it can't be registered; the
    // keyboard hook catches it instead.
    let win_space = shortcut.is_some_and(is_win_space);
    keys::set_win_space(app, win_space);
    let Some(s) = shortcut else { return Ok(()) };
    if win_space {
        return Ok(());
    }
    let result = gs.on_shortcut(s, |app, _, event| {
        if event.state == ShortcutState::Pressed {
            toggle(app, "shortcut");
        }
    });
    if let Err(e) = result {
        let text = e.to_string();
        let message = if text.to_lowercase().contains("already") {
            format!(
                "Another app already uses {}. Pick another shortcut.",
                pretty(s)
            )
        } else {
            format!(
                "Windows didn't accept {} as a shortcut ({text}).",
                pretty(s)
            )
        };
        crate::log_line(&format!("bar: shortcut {s} failed: {text}"));
        *SHORTCUT_ERROR.lock().unwrap() = Some(message.clone());
        return Err(message);
    }
    Ok(())
}

fn is_win_space(s: &str) -> bool {
    let mut parts: Vec<String> = s.split('+').map(|p| p.trim().to_lowercase()).collect();
    parts.sort();
    parts == ["space", "super"] || parts == ["space", "win"] || parts == ["meta", "space"]
}

fn pretty(s: &str) -> String {
    s.replace("Super", "Win").replace('+', " + ")
}

// ------------------------------------------------------------------ sign-in

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const RUN_VALUE: &str = "Begone";

/// Begone opens in the background when you sign in.
pub fn start_with_windows() -> bool {
    #[cfg(windows)]
    {
        let Ok(exe) = startup_exe() else {
            return false;
        };
        if !crate::system::packaged() && crate::signin::is_on(&exe) {
            return true;
        }
        in_run_list(&exe)
    }
    #[cfg(not(windows))]
    {
        let _ = (RUN_KEY, APPROVED_KEY, RUN_VALUE);
        false
    }
}

/// Begone is in Windows' own list of sign-in apps (Store copies, and copies
/// from before Begone had a sign-in task), and not turned off there.
#[cfg(windows)]
fn in_run_list(exe: &std::path::Path) -> bool {
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let run: Option<String> = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(RUN_KEY)
            .and_then(|k| k.get_value(RUN_VALUE))
            .ok();
        let ours = run.is_some_and(|cmd| {
            cmd.to_lowercase()
                .contains(&exe.to_string_lossy().to_lowercase())
        });
        // Turned off in Task Manager: the first byte of StartupApproved is odd.
        let approved: Option<Vec<u8>> = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(APPROVED_KEY)
            .and_then(|k| k.get_raw_value(RUN_VALUE))
            .ok()
            .map(|v| v.bytes.into_owned());
        ours && !approved.is_some_and(|b| b.first().is_some_and(|f| f % 2 == 1))
    }
}

/// A copy that starts from the Run list moves to a sign-in task, which
/// Windows doesn't hold back. Only when it was already set to start.
#[cfg(windows)]
pub fn move_to_sign_in_task() {
    if crate::system::packaged() {
        return;
    }
    let Ok(exe) = startup_exe() else { return };
    if in_run_list(&exe) {
        let r = set_start_with_windows(true);
        crate::log_line(&format!("bar: start at sign-in moved to a task: {r:?}"));
    }
}

/// What the sign-in entry runs. A Store copy lives in a folder Windows keeps
/// private, so it is started through its package's command name instead
/// (`begone-app.exe` in the user's WindowsApps folder), which gives it its
/// package identity.
#[cfg(windows)]
fn startup_exe() -> Result<std::path::PathBuf, String> {
    if crate::system::packaged() {
        let local =
            std::env::var_os("LOCALAPPDATA").ok_or("Windows didn't say where your app data is.")?;
        return Ok(std::path::PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("begone-app.exe"));
    }
    std::env::current_exe().map_err(|e| e.to_string())
}

pub fn set_start_with_windows(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
        use winreg::RegKey;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (run, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
        if on {
            let exe = startup_exe()?;
            if !crate::system::packaged() {
                match crate::signin::turn_on(&exe) {
                    Ok(()) => {
                        // Not twice.
                        let _ = run.delete_value(RUN_VALUE);
                        return Ok(());
                    }
                    Err(e) => crate::log_line(&format!("bar: no sign-in task ({e})")),
                }
            }
            run.set_value(RUN_VALUE, &format!("\"{}\" --background", exe.display()))
                .map_err(|e| e.to_string())?;
            // Clear a "disabled" mark left by Task Manager, if any.
            if let Ok(k) = hkcu.open_subkey_with_flags(APPROVED_KEY, KEY_READ | KEY_SET_VALUE) {
                let _ = k.delete_value(RUN_VALUE);
            }
        } else {
            if !crate::system::packaged() {
                crate::signin::turn_off()?;
            }
            match run.delete_value(RUN_VALUE) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Err("Starting with Windows is a Windows feature.".into())
    }
}

fn copilot_setting() -> (Option<String>, Option<String>) {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\Shell\BrandedKey")
            .ok();
        let read = |name: &str| -> Option<String> {
            key.as_ref()
                .and_then(|k| k.get_value::<String, _>(name).ok())
                .filter(|s| !s.is_empty())
        };
        (read("BrandedKeyChoiceType"), read("AppAumid"))
    }
    #[cfg(not(windows))]
    {
        (None, None)
    }
}

// ------------------------------------------------------------------ Copilot key

/// The Copilot key sends Win + Shift + F23. While turned on, a keyboard hook
/// catches that one combination, stops Windows from acting on it, and opens
/// the bar. Every other key passes straight through.
pub mod keys {
    use std::sync::atomic::{AtomicBool, Ordering};
    #[cfg(windows)]
    use std::sync::Once;
    use std::sync::OnceLock;
    use tauri::AppHandle;

    static ON: AtomicBool = AtomicBool::new(false);
    /// Catch Win+Space for the bar.
    static WIN_SPACE: AtomicBool = AtomicBool::new(false);
    /// Space went down with Win and was kept from Windows; its release is too.
    #[cfg(windows)]
    static SPACE_HELD: AtomicBool = AtomicBool::new(false);
    static APP: OnceLock<AppHandle> = OnceLock::new();
    #[cfg(windows)]
    static HOOK: Once = Once::new();
    #[cfg(windows)]
    static EAT_UP: AtomicBool = AtomicBool::new(false);
    /// Win and Shift as the hook has seen them go down and up. Windows' own
    /// key state can lag behind the hook, so the hook keeps its own.
    #[cfg(windows)]
    static WIN: AtomicBool = AtomicBool::new(false);
    #[cfg(windows)]
    static SHIFT: AtomicBool = AtomicBool::new(false);
    /// Key events the hook has seen (for the CI check).
    #[cfg(windows)]
    static SEEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    /// Marks keys Begone sends itself, so the hook lets them pass.
    pub const OURS: usize = 0x00B3_604E;

    pub fn set_copilot(app: &AppHandle, on: bool) {
        ON.store(on, Ordering::SeqCst);
        start(app, on);
    }

    pub fn set_win_space(app: &AppHandle, on: bool) {
        WIN_SPACE.store(on, Ordering::SeqCst);
        start(app, on);
    }

    fn start(app: &AppHandle, on: bool) {
        let _ = APP.set(app.clone());
        #[cfg(windows)]
        if on {
            HOOK.call_once(|| {
                std::thread::Builder::new()
                    .name("keys".into())
                    .spawn(win::run)
                    .ok();
            });
        }
        #[cfg(not(windows))]
        let _ = on;
    }

    #[cfg(windows)]
    mod win {
        use super::*;
        use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
            KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_F23, VK_LSHIFT,
            VK_LWIN, VK_MENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
            WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
        };

        pub fn run() {
            // SAFETY: the hook procedure is a plain function; this thread
            // pumps messages for as long as the app runs, as the hook needs.
            unsafe {
                let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0) {
                    Ok(_) => crate::log_line("bar: keyboard hook on"),
                    Err(e) => {
                        crate::log_line(&format!("bar: keyboard hook failed: {e}"));
                        return;
                    }
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            }
        }

        fn down(vk: VIRTUAL_KEY) -> bool {
            // SAFETY: plain call.
            unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
        }

        pub fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        wScan: 0,
                        dwFlags: if up {
                            KEYEVENTF_KEYUP
                        } else {
                            KEYBD_EVENT_FLAGS(0)
                        },
                        time: 0,
                        dwExtraInfo: OURS,
                    },
                },
            }
        }

        unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            let copilot = ON.load(Ordering::SeqCst);
            let win_space = WIN_SPACE.load(Ordering::SeqCst);
            if code == HC_ACTION as i32 && (copilot || win_space) {
                // SAFETY: for WH_KEYBOARD_LL, lparam points at a KBDLLHOOKSTRUCT.
                let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
                SEEN.fetch_add(1, Ordering::Relaxed);
                let pressed = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
                let vk = k.vkCode as u16;
                if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
                    WIN.store(pressed, Ordering::SeqCst);
                } else if vk == VK_SHIFT.0 || vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0 {
                    SHIFT.store(pressed, Ordering::SeqCst);
                }
                if win_space && vk == VK_SPACE.0 && k.dwExtraInfo != OURS {
                    let win = WIN.load(Ordering::SeqCst) || down(VK_LWIN) || down(VK_RWIN);
                    let other = SHIFT.load(Ordering::SeqCst) || down(VK_CONTROL) || down(VK_MENU);
                    if pressed && win && !other {
                        // Held down, the key repeats: open the bar only once.
                        if !SPACE_HELD.swap(true, Ordering::SeqCst) {
                            // A harmless unassigned key, so letting go of Win
                            // doesn't open Start.
                            let dummy =
                                [key(VIRTUAL_KEY(0xE8), false), key(VIRTUAL_KEY(0xE8), true)];
                            // SAFETY: plain call with a local array.
                            unsafe { SendInput(&dummy, std::mem::size_of::<INPUT>() as i32) };
                            if let Some(app) = APP.get() {
                                let handle = app.clone();
                                let _ = app.run_on_main_thread(move || {
                                    super::super::toggle(&handle, "Win+Space")
                                });
                            }
                        }
                        return LRESULT(1);
                    }
                    if !pressed && SPACE_HELD.swap(false, Ordering::SeqCst) {
                        return LRESULT(1);
                    }
                }
                if copilot && k.vkCode == VK_F23.0 as u32 && k.dwExtraInfo != OURS {
                    let win = WIN.load(Ordering::SeqCst) || down(VK_LWIN) || down(VK_RWIN);
                    let shift = SHIFT.load(Ordering::SeqCst) || down(VK_SHIFT);
                    if pressed && !(win && shift) {
                        crate::log_line(&format!(
                            "bar: F23 without Win+Shift (win={win} shift={shift})"
                        ));
                    }
                    if pressed && win && shift {
                        EAT_UP.store(true, Ordering::SeqCst);
                        // A harmless unassigned key, so letting go of Win
                        // doesn't open Start.
                        let dummy = [key(VIRTUAL_KEY(0xE8), false), key(VIRTUAL_KEY(0xE8), true)];
                        // SAFETY: plain call with a local array.
                        unsafe { SendInput(&dummy, std::mem::size_of::<INPUT>() as i32) };
                        if let Some(app) = APP.get() {
                            let handle = app.clone();
                            let _ = app.run_on_main_thread(move || {
                                super::super::toggle(&handle, "Copilot key")
                            });
                        }
                        return LRESULT(1);
                    }
                    if !pressed && EAT_UP.swap(false, Ordering::SeqCst) {
                        return LRESULT(1);
                    }
                }
            }
            // SAFETY: passing the event on, as every hook must.
            unsafe { CallNextHookEx(None, code, wparam, lparam) }
        }
    }

    /// CI: press the shortcut, then the Copilot key's keys, as a keyboard would.
    pub fn self_test() {
        #[cfg(windows)]
        std::thread::spawn(|| {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                SendInput, INPUT, VIRTUAL_KEY, VK_F23, VK_LCONTROL, VK_LSHIFT, VK_LWIN, VK_SPACE,
            };
            let send = |keys: &[(VIRTUAL_KEY, bool)]| {
                let list: Vec<INPUT> = keys
                    .iter()
                    .map(|(k, up)| {
                        let mut i = win::key(*k, *up);
                        // Not ours: the hook should treat these as the keyboard's.
                        i.Anonymous.ki.dwExtraInfo = 0;
                        i
                    })
                    .collect();
                // SAFETY: plain call with a local array.
                let sent = unsafe { SendInput(&list, std::mem::size_of::<INPUT>() as i32) };
                crate::log_line(&format!(
                    "bar test: sent {sent} of {} key events",
                    list.len()
                ));
            };
            std::thread::sleep(std::time::Duration::from_millis(800));
            crate::log_line("bar test: pressing Ctrl+Space");
            send(&[
                (VK_LCONTROL, false),
                (VK_SPACE, false),
                (VK_SPACE, true),
                (VK_LCONTROL, true),
            ]);
            std::thread::sleep(std::time::Duration::from_millis(700));
            // Build machines run without an input desktop, so a keyboard hook
            // there never sees keys, typed or sent. Then open the bar the way
            // the hook would, so the rest of the bar still gets tested.
            if !super::SUMMONED.load(Ordering::SeqCst) {
                crate::log_line("bar test: the shortcut didn't reach the app on this machine; opening the bar as it would");
                if let Some(app) = APP.get() {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || super::toggle(&handle, "shortcut"));
                }
            }
            // Leave the page time to search and take its pictures first.
            std::thread::sleep(std::time::Duration::from_millis(8500));
            if let Some(app) = APP.get() {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || super::dismiss(&handle));
            }
            std::thread::sleep(std::time::Duration::from_millis(1200));
            crate::log_line("bar test: pressing the Copilot key (Win+Shift+F23)");
            send(&[
                (VK_LWIN, false),
                (VK_LSHIFT, false),
                (VK_F23, false),
                (VK_F23, true),
                (VK_LSHIFT, true),
                (VK_LWIN, true),
            ]);
            std::thread::sleep(std::time::Duration::from_millis(1200));
            crate::log_line(&format!(
                "bar test: the Copilot key hook saw {} key events",
                SEEN.load(Ordering::Relaxed)
            ));
        });
    }
}

// ------------------------------------------------------------------ CI picture

/// CI: save what the screen shows around the bar as a BMP, so the picture
/// includes the desktop behind it (the window's own capture can't).
pub fn screen_picture(app: &AppHandle, name: &str) {
    let Some(dir) = std::env::var_os("BEGONE_CAPTURE_DIR") else {
        return;
    };
    let Some(w) = app.get_webview_window("bar") else {
        return;
    };
    let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) else {
        return;
    };
    let path = PathBuf::from(dir).join(format!("{name}.bmp"));
    let margin = (120.0 * w.scale_factor().unwrap_or(1.0)) as i32;
    let rect = (
        pos.x - margin,
        pos.y - margin,
        size.width as i32 + 2 * margin,
        size.height as i32 + 2 * margin,
    );
    match crate::system::screen_bmp(rect, &path) {
        Ok(()) => crate::log_line(&format!("bar: screen picture {name} saved")),
        Err(e) => crate::log_line(&format!("bar: screen picture failed: {e}")),
    }
}

// ------------------------------------------------------------------ shape

/// The window is exactly the bar now and Windows rounds its corners, which
/// also cuts the live blur (a window region doesn't). So no region is set,
/// and any left from before is cleared.
pub fn shape(w: &WebviewWindow) {
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::Graphics::Gdi::SetWindowRgn;
        // SAFETY: clearing the region of the bar's own window.
        unsafe {
            SetWindowRgn(hwnd, None, true);
        }
    }
    #[cfg(not(windows))]
    let _ = w;
}
