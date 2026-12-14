//! Begone desktop app.
//!
//! The window is a thin layer over the `begone` command-line program:
//!
//! * **Scan** runs `begone scan --json <file>` and shows the JSON report.
//! * **Move to holding area** runs `begone quarantine <path> --yes` for one item
//!   the user picked and confirmed in the window.
//! * **Put back** runs `begone restore <id>`.
//! * **Holding area** is read straight from the holding area's manifest through
//!   `begone-core` (read-only).
//!
//! Going through the command-line program means every safety rule it enforces
//! (only items inside the scanned folders, never a link, never a scan root, copy
//! and verify across drives, never overwrite on restore) applies to the app too,
//! and the scanner can change without the app having to follow its internals.
//! Nothing here deletes anything.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use begone_core::quarantine::{Entry, Quarantine};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

/// Scan settings the window can change. Same meaning as the `begone scan` flags.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScanOptions {
    min_size: String,
    stale_days: u32,
    unused_days: u32,
    include_in_use: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HeldList {
    folder: String,
    items: Vec<Entry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    cli_path: Option<String>,
    cli_version: Option<String>,
    is_windows: bool,
    /// `BEGONE_AUTOSCAN=1` starts a scan as soon as the window opens, and
    /// `BEGONE_AUTOSCAN=findings` also opens the Findings screen afterwards. CI
    /// uses these to take screenshots of a real scan.
    autoscan: Option<String>,
}

/// Where the `begone` program is: `BEGONE_CLI`, next to this app, or on PATH.
fn cli_path() -> Option<PathBuf> {
    // Never the app itself: Windows ignores case, so "Begone.exe" and
    // "begone.exe" would be the same file.
    let me = std::env::current_exe().ok();
    let not_me = |p: &PathBuf| match (&me, p.canonicalize()) {
        (Some(me), Ok(p)) => me.canonicalize().map_or(true, |me| me != p),
        _ => true,
    };
    if let Some(p) = std::env::var_os("BEGONE_CLI") {
        let p = PathBuf::from(p);
        if p.is_file() && not_me(&p) {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) {
        "begone.exe"
    } else {
        "begone"
    };
    if let Some(dir) = me.as_deref().and_then(|m| m.parent()) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() && not_me(&candidate) {
            return Some(candidate);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(exe_name))
            .find(|c| c.is_file() && not_me(c))
    })
}

fn command_for(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: don't flash a console window over the app.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn run_cli(args: &[&std::ffi::OsStr]) -> Result<Output, String> {
    let program = cli_path().ok_or_else(|| {
        "Begone's scanner (begone.exe) isn't next to this app. Put begone.exe in the same folder as the app and try again.".to_string()
    })?;
    let out = command_for(&program)
        .args(args)
        .output()
        .map_err(|e| format!("Couldn't start {}: {e}", program.display()))?;
    if out.status.success() {
        Ok(out)
    } else {
        Err(clean_error(&out))
    }
}

/// Turn the program's error output into one readable sentence.
fn clean_error(out: &Output) -> String {
    let text = String::from_utf8_lossy(&out.stderr);
    let text = text.trim();
    let text = text.strip_prefix("Error: ").unwrap_or(text);
    let text = text.strip_prefix("refused: ").unwrap_or(text);
    if text.is_empty() {
        format!(
            "The scanner stopped with exit code {:?}.",
            out.status.code()
        )
    } else {
        let mut s = text.lines().next().unwrap_or(text).to_string();
        if let Some(first) = s.get(..1) {
            s = first.to_uppercase() + &s[1..];
        }
        s
    }
}

/// Same folder the command-line program uses: `BEGONE_HOME`, else
/// `%LOCALAPPDATA%\Begone`, then `Quarantine` inside it.
fn holding_area() -> Result<Quarantine, String> {
    let base = if let Some(h) = std::env::var_os("BEGONE_HOME") {
        PathBuf::from(h)
    } else if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(l).join("Begone")
    } else if let Some(h) = std::env::var_os("HOME") {
        PathBuf::from(h).join(".local/share/begone")
    } else {
        return Err("Couldn't find a place for the holding area. Set BEGONE_HOME.".into());
    };
    Quarantine::open(base.join("Quarantine")).map_err(|e| e.to_string())
}

/// When `BEGONE_LOG` names a file, append one line to it. Used by CI to check
/// that the window loaded and the scan ran; does nothing otherwise.
static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn log_line(line: &str) {
    if let Some(p) = std::env::var_os("BEGONE_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
        {
            let secs = START
                .get_or_init(std::time::Instant::now)
                .elapsed()
                .as_secs_f32();
            let _ = writeln!(f, "{secs:7.1}s {line}");
        }
    }
}

#[tauri::command]
fn log_event(message: String) {
    log_line(&format!("ui: {message}"));
}

#[tauri::command]
fn app_info() -> AppInfo {
    let cli = cli_path();
    let version = cli.as_ref().and_then(|p| {
        command_for(p)
            .arg("--version")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    });
    AppInfo {
        cli_path: cli.map(|p| p.display().to_string()),
        cli_version: version,
        is_windows: cfg!(windows),
        autoscan: std::env::var("BEGONE_AUTOSCAN")
            .ok()
            .filter(|v| v == "1" || v == "findings"),
    }
}

/// Read-only scan. Returns the report exactly as `begone scan --json` writes it.
#[tauri::command]
async fn scan(options: ScanOptions) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let report_file =
            std::env::temp_dir().join(format!("begone-report-{}-{stamp}.json", std::process::id()));
        let stale = options.stale_days.to_string();
        let unused = options.unused_days.to_string();
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "scan".as_ref(),
            "--top".as_ref(),
            "0".as_ref(),
            "--json".as_ref(),
            report_file.as_os_str(),
            "--min-size".as_ref(),
            options.min_size.as_ref(),
            "--stale-days".as_ref(),
            stale.as_ref(),
            "--unused-days".as_ref(),
            unused.as_ref(),
        ];
        if options.include_in_use {
            args.push("--all".as_ref());
        }
        let result = run_cli(&args).and_then(|_| {
            let bytes = std::fs::read(&report_file)
                .map_err(|e| format!("The scan finished but its report couldn't be read: {e}"))?;
            serde_json::from_slice(&bytes)
                .map_err(|e| format!("The scan report isn't in the expected format: {e}"))
        });
        let _ = std::fs::remove_file(&report_file);
        result
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn held() -> Result<HeldList, String> {
    let q = holding_area()?;
    let mut items = q.entries().map_err(|e| e.to_string())?;
    items.sort_by_key(|e| std::cmp::Reverse(e.moved_at));
    Ok(HeldList {
        folder: q.root().display().to_string(),
        items,
    })
}

/// Move one item the user confirmed in the window. The program re-checks that
/// the path is inside the scanned folders and safe to move.
#[tauri::command]
async fn move_to_holding(path: String, reason: String) -> Result<HeldList, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let reason = if reason.trim().is_empty() {
            "moved from the Begone app".to_string()
        } else {
            reason
        };
        run_cli(&[
            "quarantine".as_ref(),
            path.as_ref(),
            "--yes".as_ref(),
            "--reason".as_ref(),
            reason.as_ref(),
        ])?;
        held()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn put_back(id: String) -> Result<HeldList, String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_cli(&["restore".as_ref(), id.as_ref()])?;
        held()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Open File Explorer with the item selected (or the folder itself).
#[tauri::command]
fn show_in_explorer(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("{path} isn't there any more."));
    }
    #[cfg(windows)]
    {
        let mut arg = std::ffi::OsString::from("/select,");
        arg.push(&p);
        Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("File Explorer is only available on Windows.".into())
    }
}

/// Open Settings > Apps > Installed apps, where uninstallers run properly.
#[tauri::command]
fn open_apps_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer.exe")
            .arg("ms-settings:appsfeatures")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Apps settings are only available on Windows.".into())
    }
}

/// Save a PNG of what the window shows to `BEGONE_CAPTURE_DIR\<name>.png`.
/// Only CI sets that folder; without it this does nothing. It uses WebView2's
/// own capture, because a screen copy on a build machine can come out blank.
#[tauri::command]
fn capture(window: tauri::WebviewWindow, name: String) {
    let Some(dir) = std::env::var_os("BEGONE_CAPTURE_DIR") else {
        return;
    };
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let path = PathBuf::from(dir).join(format!("{name}.png"));
    log_line(&format!("capture {name} requested"));
    #[cfg(windows)]
    {
        let result = window.with_webview(move |webview| capture_webview(webview, path, name));
        if let Err(e) = result {
            log_line(&format!("capture failed: {e}"));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, path);
        log_line(&format!("capture {name}: only on Windows"));
    }
}

/// Logs when one of WebView2's own processes fails, for CI diagnostics.
#[cfg(windows)]
fn watch_webview(webview: tauri::webview::PlatformWebview) {
    use webview2_com::ProcessFailedEventHandler;
    // SAFETY: plain WebView2 COM calls on the webview's own thread.
    unsafe {
        let Ok(core) = webview.controller().CoreWebView2() else {
            return;
        };
        let handler = ProcessFailedEventHandler::create(Box::new(|_, args| {
            let mut kind = Default::default();
            if let Some(args) = args {
                let _ = args.ProcessFailedKind(&mut kind);
            }
            log_line(&format!("webview process failed: {kind:?}"));
            Ok(())
        }));
        let mut token = 0;
        if let Err(e) = core.add_ProcessFailed(&handler, &mut token) {
            log_line(&format!("could not watch the webview: {e}"));
        }
    }
}

#[cfg(windows)]
fn capture_webview(webview: tauri::webview::PlatformWebview, path: PathBuf, name: String) {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::System::Com::{IStream, STGM_CREATE, STGM_WRITE};
    use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

    // SAFETY: plain WebView2 and shell COM calls on the webview's own thread.
    unsafe {
        let core = match webview.controller().CoreWebView2() {
            Ok(c) => c,
            Err(e) => return log_line(&format!("capture {name} failed: {e}")),
        };
        let stream = match SHCreateStreamOnFileEx(
            &HSTRING::from(path.as_os_str()),
            (STGM_CREATE | STGM_WRITE).0,
            FILE_ATTRIBUTE_NORMAL.0,
            true,
            None::<&IStream>,
        ) {
            Ok(s) => s,
            Err(e) => return log_line(&format!("capture {name} failed: {e}")),
        };
        let keep = stream.clone();
        let done = name.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            drop(keep);
            log_line(&format!("capture {done}: {result:?}"));
            Ok(())
        }));
        if let Err(e) = core.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        ) {
            log_line(&format!("capture {name} failed: {e}"));
        }
    }
}

fn main() {
    log_line("app started");
    tauri::Builder::default()
        .setup(|app| {
            #[cfg(windows)]
            if std::env::var_os("BEGONE_LOG").is_some() {
                use tauri::Manager;
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.with_webview(watch_webview);
                }
            }
            #[cfg(not(windows))]
            let _ = app;
            Ok(())
        })
        .on_page_load(|_, payload| {
            log_line(&format!("page {:?}: {}", payload.event(), payload.url()));
        })
        .invoke_handler(tauri::generate_handler![
            log_event,
            capture,
            app_info,
            scan,
            held,
            move_to_holding,
            put_back,
            show_in_explorer,
            open_apps_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running Begone");
}
