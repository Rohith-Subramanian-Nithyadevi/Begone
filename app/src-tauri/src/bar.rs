//! The Fetch bar: a small search bar that can rest on the desktop and opens
//! from a keyboard shortcut or the Copilot key. It searches the same index as
//! the Fetch screen, so it shares its speed.
//!
//! How it opens:
//! - a keyboard shortcut (Ctrl+Alt+Space unless changed), while Begone runs;
//! - the Copilot key, caught by a keyboard hook while Begone runs, when the
//!   user turns that on;
//! - `begone-app.exe --bar`, which is what the packaged app's "Fetch" entry
//!   runs, so Windows can offer it in Settings for the Copilot key.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow};

/// The window is a bit larger than the bar, so the bar's shadow fits.
pub const WIDTH: f64 = 680.0;
pub const COLLAPSED: f64 = 84.0;
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+Space";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    /// The bar rests on the desktop, behind other windows.
    pub on_desktop: bool,
    /// The bar stays above other windows instead.
    pub on_top: bool,
    /// Global shortcut, like "Ctrl+Alt+Space". None turns it off.
    pub shortcut: Option<String>,
    /// Catch the Copilot key while Begone runs.
    pub copilot_key: bool,
    /// Where the bar was left, in logical pixels.
    pub x: Option<f64>,
    pub y: Option<f64>,
    /// The first-run welcome was seen.
    pub welcomed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            on_desktop: false,
            on_top: false,
            shortcut: Some(DEFAULT_SHORTCUT.into()),
            copilot_key: false,
            x: None,
            y: None,
            welcomed: false,
        }
    }
}

/// Prefs plus what Begone reads from Windows, for the settings screen.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    #[serde(flatten)]
    pub prefs: Prefs,
    /// Begone opens when you sign in (a Run entry, or the package's startup task).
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
        let loaded = prefs_file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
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
        if let Some(w) = window(app) {
            let _ = w.show();
            rest(&w, &p);
        }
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
    // Position and the welcome flag aren't the settings screen's to change.
    next.x = before.x;
    next.y = before.y;
    next.welcomed = next.welcomed || before.welcomed;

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
    if next.on_desktop != before.on_desktop || next.on_top != before.on_top {
        if next.on_desktop || next.on_top {
            if let Some(w) = window(app) {
                let _ = w.show();
                rest(&w, &next);
            }
        } else if let Some(w) = app.get_webview_window("bar") {
            if !SUMMONED.load(Ordering::SeqCst) {
                let _ = w.hide();
            }
        }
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

fn default_place(app: &AppHandle) -> (f64, f64) {
    if let Ok(Some(m)) = app.primary_monitor() {
        let s = m.scale_factor();
        let (mx, my) = (m.position().x as f64 / s, m.position().y as f64 / s);
        let (mw, mh) = (m.size().width as f64 / s, m.size().height as f64 / s);
        return (mx + (mw - WIDTH) / 2.0, my + mh * 0.2);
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
        .inner_size(WIDTH, COLLAPSED)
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
        Ok(w) => Some(w),
        Err(e) => {
            crate::log_line(&format!("bar: couldn't open its window: {e}"));
            None
        }
    }
}

fn on_some_monitor(app: &AppHandle, x: f64, y: f64) -> bool {
    app.available_monitors().is_ok_and(|ms| {
        ms.iter().any(|m| {
            let s = m.scale_factor();
            let (mx, my) = (m.position().x as f64 / s, m.position().y as f64 / s);
            let (mw, mh) = (m.size().width as f64 / s, m.size().height as f64 / s);
            x + 60.0 > mx && x < mx + mw - 60.0 && y >= my - 10.0 && y < my + mh - 40.0
        })
    })
}

/// Where the bar rests on the desktop: where it was left, or near the top.
fn desk_place(app: &AppHandle) -> (f64, f64) {
    let p = prefs();
    match (p.x, p.y) {
        (Some(x), Some(y)) if on_some_monitor(app, x, y) => (x, y),
        _ => default_place(app),
    }
}

/// Where the bar pops up when called: centred on the screen the pointer is
/// on, a little above the middle, like a launcher.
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
        return (mx + (mw - WIDTH) / 2.0, my + mh * 0.24);
    }
    (300.0, 200.0)
}

fn place(w: &WebviewWindow, at: (f64, f64)) {
    *ANCHOR.lock().unwrap() = Some(at);
    EXPANDED.store(false, Ordering::SeqCst);
    let _ = w.set_size(LogicalSize::new(WIDTH, COLLAPSED));
    let _ = w.set_position(LogicalPosition::new(at.0, at.1));
}

/// Bring the bar up in the middle of the screen and put the cursor in it.
pub fn summon(app: &AppHandle, by: &str) {
    let Some(w) = window(app) else { return };
    SUMMONED.store(true, Ordering::SeqCst);
    place(&w, pop_place(app));
    crate::lean::wake(&w);
    let _ = w.set_always_on_bottom(false);
    let _ = w.set_always_on_top(true);
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    let _ = app.emit_to("bar", "bar-summon", by.to_string());
    crate::log_line(&format!("bar: opened by {by}"));
}

/// Open the bar, or put it away if it's already in front.
pub fn toggle(app: &AppHandle, by: &str) {
    if let Some(w) = app.get_webview_window("bar") {
        if SUMMONED.load(Ordering::SeqCst)
            && w.is_visible().unwrap_or(false)
            && w.is_focused().unwrap_or(false)
        {
            dismiss(app);
            return;
        }
    }
    summon(app, by);
}

/// Put the bar back: on the desktop, on top, or out of sight.
pub fn dismiss(app: &AppHandle) {
    let Some(w) = app.get_webview_window("bar") else {
        return;
    };
    SUMMONED.store(false, Ordering::SeqCst);
    let p = prefs();
    let _ = app.emit_to("bar", "bar-rest", ());
    if p.on_desktop || p.on_top {
        place(&w, desk_place(app));
        rest(&w, &p);
    } else {
        let _ = w.hide();
        fit(&w, COLLAPSED);
        crate::lean::rest(&w, false);
    }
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
    if HOLD.load(Ordering::SeqCst) {
        return;
    }
    if SUMMONED.load(Ordering::SeqCst) {
        dismiss(app);
    } else if let Some(w) = app.get_webview_window("bar") {
        // Clicked away from a resting bar: fold its results away.
        let _ = app.emit_to("bar", "bar-rest", ());
        fit(&w, COLLAPSED);
    }
}

/// The bar was dragged: remember where, a moment after it stops.
pub fn on_moved(app: &AppHandle) {
    // Only the resting bar's place is kept; the pop-up always centres.
    if EXPANDED.load(Ordering::SeqCst) || SUMMONED.load(Ordering::SeqCst) {
        return;
    }
    let Some(w) = app.get_webview_window("bar") else {
        return;
    };
    let Ok(pos) = w.outer_position() else { return };
    let s = w.scale_factor().unwrap_or(1.0);
    let (x, y) = (pos.x as f64 / s, pos.y as f64 / s);
    *ANCHOR.lock().unwrap() = Some((x, y));
    let gen = SAVE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        if SAVE_GEN.load(Ordering::SeqCst) == gen {
            let mut p = prefs();
            p.x = Some(x);
            p.y = Some(y);
            store(&p);
        }
    });
}

/// Size the window to what the bar shows. Results open below the bar, or
/// above it when the bar sits near the bottom of the screen. Returns true
/// when they open above.
pub fn fit(w: &WebviewWindow, height: f64) -> bool {
    let height = height.clamp(COLLAPSED, 560.0);
    let anchor = *ANCHOR.lock().unwrap();
    let Some((x, y)) = anchor else {
        let _ = w.set_size(LogicalSize::new(WIDTH, height));
        return false;
    };
    let expanded = height > COLLAPSED + 1.0;
    let mut up = false;
    if expanded {
        if let Ok(Some(m)) = w.current_monitor() {
            let s = m.scale_factor();
            let bottom = (m.position().y as f64 + m.size().height as f64) / s;
            up = y + height > bottom - 48.0;
        }
    }
    EXPANDED.store(expanded, Ordering::SeqCst);
    let top = if up { y + COLLAPSED - height } else { y };
    let _ = w.set_size(LogicalSize::new(WIDTH, height));
    let _ = w.set_position(LogicalPosition::new(x, top));
    up
}

// ------------------------------------------------------------------ shortcut

/// Register the global shortcut, replacing the old one.
pub fn apply_shortcut(app: &AppHandle, shortcut: Option<&str>) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    *SHORTCUT_ERROR.lock().unwrap() = None;
    let Some(s) = shortcut else { return Ok(()) };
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
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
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
    #[cfg(not(windows))]
    {
        let _ = (RUN_KEY, APPROVED_KEY, RUN_VALUE);
        false
    }
}

pub fn set_start_with_windows(on: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
        use winreg::RegKey;
        if crate::system::packaged() {
            return Err(
                "This copy of Begone was installed as a package. Turn it on in Settings > Apps > Startup instead."
                    .into(),
            );
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (run, _) = hkcu.create_subkey(RUN_KEY).map_err(|e| e.to_string())?;
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            run.set_value(RUN_VALUE, &format!("\"{}\" --background", exe.display()))
                .map_err(|e| e.to_string())?;
            // Clear a "disabled" mark left by Task Manager, if any.
            if let Ok(k) = hkcu.open_subkey_with_flags(APPROVED_KEY, KEY_READ | KEY_SET_VALUE) {
                let _ = k.delete_value(RUN_VALUE);
            }
        } else {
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
        let _ = APP.set(app.clone());
        ON.store(on, Ordering::SeqCst);
        #[cfg(windows)]
        if on {
            HOOK.call_once(|| {
                std::thread::Builder::new()
                    .name("copilot-key".into())
                    .spawn(win::run)
                    .ok();
            });
        }
    }

    #[cfg(windows)]
    mod win {
        use super::*;
        use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
            KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_F23, VK_LSHIFT, VK_LWIN, VK_RSHIFT,
            VK_RWIN, VK_SHIFT,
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
                    Ok(_) => crate::log_line("bar: Copilot key hook on"),
                    Err(e) => {
                        crate::log_line(&format!("bar: Copilot key hook failed: {e}"));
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
            if code == HC_ACTION as i32 && ON.load(Ordering::SeqCst) {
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
                if k.vkCode == VK_F23.0 as u32 && k.dwExtraInfo != OURS {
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
                SendInput, INPUT, VIRTUAL_KEY, VK_CONTROL, VK_F23, VK_LSHIFT, VK_LWIN, VK_MENU,
                VK_SPACE,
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
            crate::log_line("bar test: pressing Ctrl+Alt+Space");
            send(&[
                (VK_CONTROL, false),
                (VK_MENU, false),
                (VK_SPACE, false),
                (VK_SPACE, true),
                (VK_MENU, true),
                (VK_CONTROL, true),
            ]);
            std::thread::sleep(std::time::Duration::from_millis(2500));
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

/// One rounded piece of the bar, in the page's own pixels: the pill, and the
/// results below or above it.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Piece {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub r: f64,
}

/// The region Windows draws for the window, in physical pixels: each piece
/// grown by one pixel, so the page's own soft edge stays inside it. Windows
/// keeps nothing outside, so no box shows around the pill on any wallpaper.
pub fn region(pieces: &[Piece], scale: f64) -> Vec<(i32, i32, i32, i32, i32)> {
    pieces
        .iter()
        .filter(|p| p.w > 0.0 && p.h > 0.0)
        .map(|p| {
            let left = (p.x * scale).floor() as i32 - 1;
            let top = (p.y * scale).floor() as i32 - 1;
            let right = ((p.x + p.w) * scale).ceil() as i32 + 1;
            let bottom = ((p.y + p.h) * scale).ceil() as i32 + 1;
            let round = ((p.r * 2.0 * scale).round() as i32 + 2).min(bottom - top);
            (left, top, right, bottom, round)
        })
        .collect()
}

/// Cut the window to the bar's shape.
pub fn shape(w: &WebviewWindow, pieces: &[Piece]) {
    let scale = w.scale_factor().unwrap_or(1.0);
    let rects = region(pieces, scale);
    #[cfg(windows)]
    if let Ok(hwnd) = w.hwnd() {
        use windows::Win32::Graphics::Gdi::{
            CombineRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, HGDIOBJ, RGN_OR,
        };
        // SAFETY: the regions are made and combined here; SetWindowRgn takes
        // ownership of the combined one, and the others are deleted.
        unsafe {
            let all = CreateRoundRectRgn(0, 0, 0, 0, 0, 0);
            for (l, t, r, b, round) in rects {
                let one = CreateRoundRectRgn(l, t, r + 1, b + 1, round, round);
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(one.0));
            }
            if SetWindowRgn(hwnd, Some(all), true) == 0 {
                let _ = DeleteObject(HGDIOBJ(all.0));
            }
        }
    }
    #[cfg(not(windows))]
    let _ = rects;
}

#[cfg(test)]
mod shape_tests {
    use super::*;

    #[test]
    fn the_region_hugs_the_pill_with_a_pixel_to_spare() {
        let pill = Piece {
            x: 16.0,
            y: 14.0,
            w: 648.0,
            h: 56.0,
            r: 28.0,
        };
        let r = region(&[pill], 1.5);
        assert_eq!(r, vec![(23, 20, 997, 106, 86)]);
        // Fully round ends: the corner is never taller than the piece.
        let r = region(&[Piece { r: 999.0, ..pill }], 1.0);
        assert_eq!(r[0].4, r[0].3 - r[0].1);
        assert!(region(&[Piece { w: 0.0, ..pill }], 1.0).is_empty());
    }
}
