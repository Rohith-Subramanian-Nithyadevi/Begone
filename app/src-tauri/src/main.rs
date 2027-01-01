//! Begone desktop app.
//!
//! The window is a layer over the `begone` command-line program and a read-only
//! space walk:
//!
//! * **Scan** sizes every folder on the drive or folder the user picked
//!   (`space.rs`, read-only) and, at the same time, runs
//!   `begone scan --json <file>` to find leftovers, caches and unused apps.
//! * **Remove** runs `begone quarantine <path> --yes` for each item the user
//!   picked: it moves to the holding area and can be put back.
//! * **Put back** runs `begone restore <id>`; **Delete for good** runs
//!   `begone discard <id> --yes` after the user confirms in the window.
//! * **Holding area** is read straight from its manifest through `begone-core`.
//!
//! Going through the command-line program means every safety rule it enforces
//! (only items inside the scanned folders, never a link, never a scan root, copy
//! and verify across drives, never overwrite on restore) applies to the app too.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod access;
mod bar;
mod icons;
mod lean;
mod memory;
mod privacy;
mod search;
mod signin;
mod space;
mod startup;
mod system;
mod update;
mod usb;
mod web;
mod wincleanup;

use begone_core::quarantine::{Entry, Quarantine};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager};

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
    elevated: bool,
    /// `BEGONE_AUTOSCAN=1` scans as soon as the window opens and visits every
    /// screen; `BEGONE_SCAN_TARGET` picks the drive or folder. CI uses these to
    /// take screenshots of a real scan. `look` is the same tour for a real PC:
    /// it changes nothing and presses no keys.
    autoscan: Option<String>,
    autoscan_target: Option<String>,
    /// This app's own version, compared with GitHub's newest release.
    version: &'static str,
}

/// Where the `begone` scanner is: `BEGONE_CLI`, next to this app, or on
/// PATH. Failing those, this app itself, which carries the scanner inside and
/// runs it when started with `--scanner`, so a lone begone-app.exe still works.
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
    std::env::var_os("PATH")
        .and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(exe_name))
                .find(|c| c.is_file() && not_me(c))
        })
        .or(me)
}

/// Whether `program` is this app, so the scanner inside it is asked for.
fn is_me(program: &Path) -> bool {
    let canon = |p: &Path| p.canonicalize().ok();
    std::env::current_exe()
        .ok()
        .is_some_and(|me| canon(&me).is_some() && canon(&me) == canon(program))
}

fn command_for(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    if is_me(program) {
        cmd.arg(SCANNER_FLAG);
    }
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
        elevated: system::elevated(),
        autoscan: std::env::var("BEGONE_AUTOSCAN")
            .ok()
            .filter(|v| v == "1" || v == "look"),
        autoscan_target: std::env::var("BEGONE_SCAN_TARGET").ok(),
        version: update::current(),
    }
}

#[tauri::command]
fn drives() -> Vec<system::Drive> {
    system::drives()
}

/// Let the user choose a folder to size.
#[tauri::command]
async fn pick_folder(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a folder for Begone to size")
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())
}

static SPACE_CANCEL: AtomicBool = AtomicBool::new(false);

/// What Windows' Disk Cleanup lists, measured.
#[tauri::command]
async fn wincleanup_list() -> Vec<wincleanup::Category> {
    tauri::async_runtime::spawn_blocking(wincleanup::list)
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn wincleanup_run(ids: Vec<String>) -> Result<wincleanup::Outcome, String> {
    tauri::async_runtime::spawn_blocking(move || wincleanup::clean(&ids))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn component_store_check() -> Result<wincleanup::ComponentStore, String> {
    tauri::async_runtime::spawn_blocking(wincleanup::analyze_store)
        .await
        .map_err(|e| e.to_string())?
}

/// Everything in one folder, small items included, each with its size. The
/// Space view opens this when the user opens a folder's small items, or a
/// folder the drive overview didn't list inside.
#[tauri::command]
async fn space_folder(path: String) -> Result<space::Node, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(&path);
        if !dir.is_dir() {
            return Err(format!("{path} isn't a folder any more."));
        }
        let (files, bytes, cancel) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        let walk = space::Walk {
            floor: u64::MAX,
            files: &files,
            bytes: &bytes,
            cancel: &cancel,
        };
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(32)
            .stack_size(8 << 20)
            .build()
            .map_err(|e| e.to_string())?;
        let started = Instant::now();
        let node = pool.install(|| space::children(&dir, path.clone(), &walk));
        log_line(&format!(
            "space: listed {} items in {path} in {:?}",
            node.k.len(),
            started.elapsed()
        ));
        Ok(node)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SpaceResult {
    target: String,
    /// Size and free space of the drive the target is on.
    drive_total: Option<u64>,
    drive_free: Option<u64>,
    is_drive_root: bool,
    tree: space::Node,
    elapsed_ms: u64,
    cancelled: bool,
}

#[derive(Debug, Clone, Serialize)]
struct SpaceProgress {
    files: u64,
    bytes: u64,
}

/// Size every folder under `target`. Read-only. Sends `space-progress` events
/// while it runs; `cancel_space` stops it early.
#[tauri::command]
async fn space_scan(app: tauri::AppHandle, target: String) -> Result<SpaceResult, String> {
    let path = PathBuf::from(&target);
    if !path.is_absolute() || !path.is_dir() {
        return Err(format!("{target} isn't a folder Begone can open."));
    }
    SPACE_CANCEL.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let is_drive_root = path.parent().is_none();
        let (drive_total, drive_free) = match system::space_of(&path) {
            Some((t, f)) => (Some(t), Some(f)),
            None => (None, None),
        };
        let used = drive_total.zip(drive_free).map(|(t, f)| t - f);
        let files = Arc::new(AtomicU64::new(0));
        let bytes = Arc::new(AtomicU64::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let ticker = {
            let (files, bytes, done, app) =
                (files.clone(), bytes.clone(), done.clone(), app.clone());
            std::thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    let _ = app.emit(
                        "space-progress",
                        SpaceProgress {
                            files: files.load(Ordering::Relaxed),
                            bytes: bytes.load(Ordering::Relaxed),
                        },
                    );
                }
            })
        };
        let walk = space::Walk {
            // On a whole drive, list nothing smaller than 1/100,000 of what's used.
            floor: used
                .filter(|_| is_drive_root)
                .map_or(1 << 20, |u| (u / 100_000).max(1 << 20)),
            files: &files,
            bytes: &bytes,
            cancel: &SPACE_CANCEL,
        };
        // Listing folders mostly waits on the disk, so many more threads than
        // cores keep it busy.
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(48)
            .stack_size(8 << 20)
            .build()
            .map_err(|e| e.to_string())?;
        let tree = pool.install(|| space::walk(&path, target.clone(), 0, &walk));
        done.store(true, Ordering::Relaxed);
        let _ = ticker.join();
        log_line(&format!(
            "space: {} files, {} bytes in {:?}",
            tree.f,
            tree.s,
            started.elapsed()
        ));
        Ok(SpaceResult {
            target,
            drive_total,
            drive_free,
            is_drive_root,
            tree,
            elapsed_ms: started.elapsed().as_millis() as u64,
            cancelled: SPACE_CANCEL.load(Ordering::SeqCst),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancel_space() {
    SPACE_CANCEL.store(true, Ordering::SeqCst);
}

/// Which of these paths still exist (to drop findings the user removed
/// elsewhere while the app was in the background).
#[tauri::command]
fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    paths
        .iter()
        .map(|p| std::fs::symlink_metadata(p).is_ok())
        .collect()
}

#[tauri::command]
fn restart_as_admin(app: tauri::AppHandle) -> Result<(), String> {
    system::relaunch_elevated()?;
    app.exit(0);
    Ok(())
}

/// Where the app keeps its own files: `App` next to the holding area.
fn app_dir() -> Result<PathBuf, String> {
    let q = holding_area()?;
    let dir = q
        .root()
        .parent()
        .map(|p| p.join("App"))
        .ok_or("no place to save app state")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Saved app state (last scan, scan history, settings, changes made).
fn state_file(key: &str) -> Result<PathBuf, String> {
    if !matches!(key, "last-scan" | "history" | "prefs" | "changes") {
        return Err(format!("unknown saved item {key}"));
    }
    Ok(app_dir()?.join(format!("{key}.json")))
}

#[tauri::command]
async fn save_state(key: String, value: serde_json::Value) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = state_file(&key)?;
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn load_state(key: String) -> Result<Option<serde_json::Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = state_file(&key)?;
        match std::fs::read(&path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
            Err(_) => Ok(None),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Check each finding against Windows' permissions: leave out what Windows
/// protects, and mark what needs administrator rights, so nothing offered
/// fails when it's removed.
fn mark_access(mut report: serde_json::Value) -> serde_json::Value {
    use rayon::prelude::*;
    let Some(list) = report.get_mut("findings").and_then(|f| f.as_array_mut()) else {
        return report;
    };
    let checks: Vec<access::Access> = list
        .par_iter()
        .map(|f| {
            f.get("path")
                .and_then(|p| p.as_str())
                .map_or(access::Access::Ok, |p| access::check(Path::new(p)))
        })
        .collect();
    let (mut left_count, mut left_bytes) = (0u64, 0u64);
    let mut kept = Vec::with_capacity(list.len());
    for (mut f, a) in std::mem::take(list).into_iter().zip(checks) {
        match a {
            access::Access::Protected => {
                left_count += 1;
                left_bytes += f.get("size_bytes").and_then(|s| s.as_u64()).unwrap_or(0);
                log_line(&format!(
                    "scan: left out {} (Windows protects it)",
                    f.get("path").and_then(|p| p.as_str()).unwrap_or("?")
                ));
            }
            access::Access::Admin => {
                f["access"] = "admin".into();
                kept.push(f);
            }
            access::Access::Ok => kept.push(f),
        }
    }
    *list = kept;
    report["protected_left_out"] = serde_json::json!({ "count": left_count, "bytes": left_bytes });
    report
}

/// Read-only scan. Returns the report as `begone scan --json` writes it, with
/// each finding checked against Windows' permissions.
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
        let result = result.map(mark_access);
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

#[derive(Debug, Deserialize)]
struct MoveItem {
    path: String,
    reason: String,
}

#[derive(Debug, Serialize)]
struct Failed {
    item: String,
    error: String,
    /// inUse, admin, protected, gone or other: what the window can offer.
    kind: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    apps: Vec<String>,
}

impl Failed {
    fn new(item: String, path: &Path, error: &str) -> Self {
        let why = access::explain(path, error);
        log_line(&format!("move failed: {} ({}): {error}", item, why.kind));
        Failed {
            item,
            error: why.text,
            kind: why.kind,
            apps: why.apps,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchResult {
    done: Vec<String>,
    failed: Vec<Failed>,
    held: HeldList,
}

#[derive(Debug, Clone, Serialize)]
struct BatchProgress {
    done: usize,
    total: usize,
}

/// Move the items the user picked to the holding area, one by one. The program
/// re-checks each path is inside the scanned folders and safe to move.
#[tauri::command]
async fn move_to_holding(
    app: tauri::AppHandle,
    items: Vec<MoveItem>,
) -> Result<BatchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let total = items.len();
        let (mut done, mut failed) = (Vec::new(), Vec::new());
        for (i, item) in items.into_iter().enumerate() {
            let reason = if item.reason.trim().is_empty() {
                "moved from the Begone app".to_string()
            } else {
                item.reason
            };
            match run_cli(&[
                "quarantine".as_ref(),
                item.path.as_ref(),
                "--yes".as_ref(),
                "--reason".as_ref(),
                reason.as_ref(),
            ]) {
                Ok(_) => done.push(item.path),
                Err(error) => {
                    let path = PathBuf::from(&item.path);
                    failed.push(Failed::new(item.path, &path, &error));
                }
            }
            let _ = app.emit("batch-progress", BatchProgress { done: i + 1, total });
        }
        Ok(BatchResult {
            done,
            failed,
            held: held()?,
        })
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

/// Delete held items for good, after the user confirmed in the window.
#[tauri::command]
async fn delete_for_good(app: tauri::AppHandle, ids: Vec<String>) -> Result<BatchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let total = ids.len();
        let (mut done, mut failed) = (Vec::new(), Vec::new());
        for (i, id) in ids.into_iter().enumerate() {
            match run_cli(&["discard".as_ref(), id.as_ref(), "--yes".as_ref()]) {
                Ok(_) => done.push(id),
                Err(error) => {
                    let stored = holding_area()
                        .ok()
                        .and_then(|q| q.entries().ok())
                        .and_then(|list| list.into_iter().find(|e| e.id == id))
                        .map(|e| e.stored)
                        .unwrap_or_default();
                    failed.push(Failed::new(id, &stored, &error));
                }
            }
            let _ = app.emit("batch-progress", BatchProgress { done: i + 1, total });
        }
        Ok(BatchResult {
            done,
            failed,
            held: held()?,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Open the folder in File Explorer, or show the file selected in its folder.
#[tauri::command]
fn show_in_explorer(path: String) -> Result<(), String> {
    system::open_in_explorer(Path::new(&path))
}

#[tauri::command]
fn open_apps_settings() -> Result<(), String> {
    system::open_apps_settings()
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

// ---------------------------------------------------------------- Fetch (search)

/// Fixed drives, the ones Fetch indexes.
fn search_roots() -> Vec<String> {
    let roots: Vec<String> = system::drives()
        .into_iter()
        .filter(|d| !d.removable)
        .map(|d| d.root)
        .collect();
    if let Ok(only) = std::env::var("BEGONE_SEARCH_ROOTS") {
        return only.split(';').map(str::to_string).collect();
    }
    roots
}

/// Start menu apps, plus shortcuts the Start menu list leaves out (on the
/// desktop, and Chrome's profile and site shortcuts), each name once.
fn start_menu_apps() -> Vec<search::App> {
    let shortcuts = std::thread::spawn(|| {
        let mut all = system::browser_profiles();
        all.extend(
            system::shortcut_apps()
                .into_iter()
                .map(|(name, path)| (name, format!("{}{path}", system::SHORTCUT_ID))),
        );
        all
    });
    let mut apps: Vec<search::App> = system::powershell(
        "ConvertTo-Json -InputObject @(Get-StartApps | Select-Object Name, AppID) -Compress",
    )
    .ok()
    .and_then(|j| serde_json::from_str(&j).ok())
    .unwrap_or_default();
    let mut names: std::collections::HashSet<String> =
        apps.iter().map(|a| a.name.trim().to_lowercase()).collect();
    let mut added = 0;
    for (name, id) in shortcuts.join().unwrap_or_default() {
        if names.insert(name.to_lowercase()) {
            apps.push(search::App { name, id });
            added += 1;
        }
    }
    log_line(&format!(
        "apps: {} listed, {added} from shortcuts and browser profiles",
        apps.len()
    ));
    apps
}

#[tauri::command]
fn search_start(force: bool) -> search::Status {
    search::start(search_roots(), force, start_menu_apps);
    search::status()
}

#[tauri::command]
fn search_status() -> search::Status {
    search::status()
}

#[tauri::command]
async fn search_query(query: String, kind: search::Kind) -> Result<search::Results, String> {
    tauri::async_runtime::spawn_blocking(move || search::search(&query, kind, 80))
        .await
        .map_err(|e| e.to_string())
}

/// Each app's own icon for Fetch's results, drawn in the background and kept.
#[tauri::command]
async fn app_icons(ids: Vec<String>) -> std::collections::HashMap<String, Option<String>> {
    let ids: Vec<String> = ids.into_iter().filter(|id| search::known_app(id)).collect();
    let asked = ids.len();
    let got = tauri::async_runtime::spawn_blocking(move || icons::get(ids))
        .await
        .unwrap_or_default();
    static FIRST: std::sync::Once = std::sync::Once::new();
    FIRST.call_once(|| {
        let drawn = got.values().filter(|v| v.is_some()).count();
        log_line(&format!("app icons: {drawn} of {asked} drawn"));
    });
    got
}

/// Windows' own icons for files and folders, by type or by path.
#[tauri::command]
async fn file_icons(ids: Vec<String>) -> std::collections::HashMap<String, Option<String>> {
    let ids: Vec<String> = ids.into_iter().filter(|id| icons::file_id(id)).collect();
    tauri::async_runtime::spawn_blocking(move || icons::get(ids))
        .await
        .unwrap_or_default()
}

/// What is inside one folder, for looking into it from the search.
#[tauri::command]
async fn search_inside(folder: String, query: String) -> Result<search::Results, String> {
    tauri::async_runtime::spawn_blocking(move || search::inside(&folder, &query, 200))
        .await
        .map_err(|e| e.to_string())?
}

/// Open the chosen web search or AI site with the typed text, in the browser.
#[tauri::command]
fn open_web(text: String, ai: bool) -> Result<(), String> {
    let url = web::address(&bar::prefs().web, ai, &text)?;
    log_line(if ai {
        "web: asked an AI site"
    } else {
        "web: searched"
    });
    system::open_url(&url)
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    system::open_path(Path::new(&path))
}

/// The bar: drag a result out to another app (a chat, an upload box, a
/// folder). The bar stays up during the drag and goes away after a drop.
#[tauri::command]
fn bar_drag(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    path: Option<String>,
    app_id: Option<String>,
) -> Result<bool, String> {
    let target = match (path, app_id) {
        (Some(p), _) => {
            if std::fs::symlink_metadata(&p).is_err() {
                return Err(format!("{p} isn't there any more."));
            }
            p
        }
        (None, Some(id)) => {
            if !search::known_app(&id) {
                return Err("That app isn't in the Start menu list.".into());
            }
            match id.strip_prefix(system::SHORTCUT_ID) {
                Some(lnk) => lnk.to_string(),
                None => format!(r"shell:AppsFolder\{id}"),
            }
        }
        (None, None) => return Err("Nothing to drag.".into()),
    };
    #[cfg(windows)]
    let handle = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    #[cfg(not(windows))]
    let handle = 0isize;
    bar::HOLD.store(true, std::sync::atomic::Ordering::SeqCst);
    let result = system::drag_out(handle, &target);
    bar::HOLD.store(false, std::sync::atomic::Ordering::SeqCst);
    log_line(&format!(
        "bar: drag out {}",
        match &result {
            Ok(true) => "dropped",
            Ok(false) => "cancelled",
            Err(_) => "failed",
        }
    ));
    if let Ok(true) = result {
        bar::dismiss(&app);
    }
    result
}

#[tauri::command]
fn open_app(id: String) -> Result<(), String> {
    if !search::known_app(&id) {
        return Err("That app isn't in the Start menu list.".into());
    }
    system::open_app(&id)
}

// ---------------------------------------------------------------- Pen drives

#[tauri::command]
async fn usb_list() -> Result<Vec<usb::Disk>, String> {
    tauri::async_runtime::spawn_blocking(usb::list)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn usb_format(
    app: tauri::AppHandle,
    request: usb::FormatRequest,
) -> Result<Vec<usb::Disk>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        log_line(&format!(
            "usb: {} disk {} as {:?}",
            if request.repair { "repair" } else { "format" },
            request.number,
            request.fs
        ));
        let step = |s: &str| {
            let _ = app.emit("usb-step", s.to_string());
        };
        let r = usb::format(&request, &step);
        log_line(&format!("usb: result {:?}", r.as_ref().map(|d| d.len())));
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- Memory

#[tauri::command]
async fn memory_snapshot() -> Result<memory::Snapshot, String> {
    tauri::async_runtime::spawn_blocking(memory::snapshot)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn memory_end(key: String) -> Result<u32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let r = memory::end_app(&key);
        log_line(&format!("memory: end {key}: {r:?}"));
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn memory_efficiency(key: String, on: bool) -> Result<u32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let r = memory::set_efficiency(&key, on);
        log_line(&format!("memory: efficiency {on} {key}: {r:?}"));
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn start_program(path: String) -> Result<(), String> {
    system::start_program(Path::new(&path))
}

// ---------------------------------------------------------------- Startup

#[tauri::command]
async fn startup_list() -> Result<Vec<startup::Item>, String> {
    let dir = app_dir()?;
    tauri::async_runtime::spawn_blocking(move || startup::list(&dir))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn startup_set(id: String, enabled: bool) -> Result<startup::Item, String> {
    let dir = app_dir()?;
    tauri::async_runtime::spawn_blocking(move || {
        let r = startup::set(&dir, &id, enabled);
        log_line(&format!(
            "startup: {id} -> {enabled}: {:?}",
            r.as_ref().map(|i| i.enabled)
        ));
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- Privacy

#[tauri::command(async)]
fn privacy_list() -> Vec<privacy::Device> {
    privacy::devices()
}

#[tauri::command(async)]
fn privacy_set(switch: privacy::Switch) -> Result<Vec<privacy::Device>, String> {
    let r = privacy::set(&switch);
    log_line(&format!("privacy: {switch:?}: {}", r.is_ok()));
    r
}

// ---------------------------------------------------------------- Updates

#[tauri::command]
async fn update_check() -> Result<update::Info, String> {
    if system::packaged() {
        return Err("This copy came from the Microsoft Store, which keeps it up to date.".into());
    }
    tauri::async_runtime::spawn_blocking(update::check)
        .await
        .map_err(|e| e.to_string())?
}

/// Download, check and unpack the new version, then close so the helper can
/// swap the files and open Begone again.
/// Opens Begone's GitHub page, where people can star it.
#[tauri::command]
fn open_repo() -> Result<(), String> {
    system::open_url(&format!("https://github.com/{}", update::REPO))
}

#[tauri::command]
fn send_feedback(stars: u8, review: String) -> Result<(), String> {
    system::open_url(&update::feedback_url(stars, &review))
}

#[tauri::command]
async fn update_install(app: tauri::AppHandle, version: String) -> Result<(), String> {
    if system::packaged() {
        return Err("This copy of Begone was installed as a package, so it updates with a new package, not from here.".into());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let to = update::app_folder()?;
        let step = |s: &str| {
            let _ = handle.emit("update-step", s.to_string());
        };
        let files = update::download(&version, &step)?;
        log_line(&format!("update: {version} ready in {}", files.display()));
        step("Restarting…");
        update::hand_over(&files, &to)
    })
    .await
    .map_err(|e| e.to_string())??;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        app.exit(0);
    });
    Ok(())
}

// ---------------------------------------------------------------- Begone's own data

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredItem {
    id: &'static str,
    bytes: u64,
}

fn folder_size(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

fn webview_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    use tauri::Manager;
    app.path()
        .app_local_data_dir()
        .ok()
        .map(|d| d.join("EBWebView"))
}

fn file_len(key: &str) -> u64 {
    state_file(key)
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or(0, |m| m.len())
}

#[tauri::command]
fn storage_info(app: tauri::AppHandle) -> Vec<StoredItem> {
    vec![
        StoredItem {
            id: "scans",
            bytes: file_len("last-scan") + file_len("history"),
        },
        StoredItem {
            id: "search",
            bytes: search::memory_bytes() + search::saved_bytes(),
        },
        StoredItem {
            id: "webview",
            bytes: webview_dir(&app).map_or(0, |d| folder_size(&d)),
        },
        StoredItem {
            id: "changes",
            bytes: file_len("changes"),
        },
        StoredItem {
            id: "prefs",
            bytes: file_len("prefs"),
        },
    ]
}

/// Clear some of Begone's own data. Never touches the holding area.
#[tauri::command]
fn storage_clear(window: tauri::WebviewWindow, what: String) -> Result<(), String> {
    let remove = |key: &str| -> Result<(), String> {
        match std::fs::remove_file(state_file(key)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    };
    log_line(&format!("storage: clear {what}"));
    match what.as_str() {
        "scans" => {
            remove("last-scan")?;
            remove("history")
        }
        "search" => {
            search::clear();
            Ok(())
        }
        "webview" => window.clear_all_browsing_data().map_err(|e| e.to_string()),
        "changes" => remove("changes"),
        "prefs" => remove("prefs"),
        _ => Err("Unknown item.".into()),
    }
}

// ---------------------------------------------------------------- Fetch bar

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BarSettings {
    #[serde(flatten)]
    prefs: bar::Prefs,
    start_with_windows: bool,
}

#[tauri::command]
fn bar_info() -> bar::Info {
    bar::info()
}

#[tauri::command]
fn bar_set(app: tauri::AppHandle, settings: BarSettings) -> Result<bar::Info, String> {
    let result = bar::set(&app, settings.prefs, settings.start_with_windows);
    if result.is_ok() && bar::keeps_running() {
        start_index_for_bar();
    }
    result
}

#[tauri::command]
fn bar_welcomed() {
    bar::mark_welcomed();
}

#[tauri::command]
fn bar_show(app: tauri::AppHandle) {
    start_index_for_bar();
    bar::summon(&app, "Begone's window");
}

#[tauri::command]
fn bar_dismiss(app: tauri::AppHandle) {
    bar::dismiss(&app);
}

/// The bar's page asks for room for its results. Returns true when they
/// open above the bar.
#[tauri::command]
fn bar_fit(app: tauri::AppHandle, height: f64) -> Option<bar::Fit> {
    app.get_webview_window("bar").map(|w| bar::fit(&w, height))
}

/// The bar's page turns the live glass on (faded in) or off (about to fade).
#[tauri::command]
fn bar_glass(app: tauri::AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window("bar") {
        bar::glass(&w, on);
    }
}

/// The bar's page finished fading the bar out, so the window can go.
#[tauri::command]
fn bar_out_done(app: tauri::AppHandle, gen: u64) {
    bar::step_done(&app, gen, false);
}

/// The bar's page is ready to fade in: show the window. Returns false when
/// that opening was overtaken by another move.
#[tauri::command]
fn bar_in_ready(app: tauri::AppHandle, gen: u64) -> bool {
    bar::step_done(&app, gen, false)
}

/// What the bar is doing, for its page when it starts.
#[tauri::command]
fn bar_state(app: tauri::AppHandle) -> bar::State {
    bar::state(&app)
}

/// The bar's edge was dragged: make it wider or narrower.
#[tauri::command]
fn bar_resize(app: tauri::AppHandle, width: f64, from_left: bool) -> f64 {
    app.get_webview_window("bar")
        .map(|w| bar::resize(&w, width, from_left))
        .unwrap_or(width)
}

/// An edge of the bar was grabbed, to make it wider or narrower.
#[tauri::command]
fn bar_edge_start(app: tauri::AppHandle, from_left: bool) {
    if let Some(w) = app.get_webview_window("bar") {
        bar::edge_start(&app, &w, from_left);
    }
}

/// The grabbed edge moved.
#[tauri::command]
fn bar_edge_move(app: tauri::AppHandle) -> f64 {
    app.get_webview_window("bar")
        .map(|w| bar::edge_move(&app, &w))
        .unwrap_or(0.0)
}

/// Make the whole bar bigger or smaller.
#[tauri::command]
fn bar_zoom(app: tauri::AppHandle, zoom: f64) -> f64 {
    app.get_webview_window("bar")
        .map(|w| bar::set_zoom(&w, zoom))
        .unwrap_or(1.0)
}

/// From the bar's menu: open Begone's window, on a screen if named.
#[tauri::command]
fn bar_open_main(app: tauri::AppHandle, view: Option<String>) {
    bar::dismiss(&app);
    let fresh = show_main(&app);
    if let Some(v) = view {
        if fresh {
            // The page isn't listening yet; it asks for this when it starts.
            *PENDING_VIEW.lock().unwrap() = Some(v);
        } else {
            let _ = app.emit_to("main", "go-view", v);
        }
    }
}

static PENDING_VIEW: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The screen the bar's menu asked for before the window's page started.
#[tauri::command]
fn take_view() -> Option<String> {
    PENDING_VIEW.lock().unwrap().take()
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    log_line("quit from the bar or tray");
    app.exit(0);
}

#[tauri::command]
fn open_keyboard_settings() -> Result<(), String> {
    system::open_settings_page("ms-settings:devices")
}

/// CI only: press the shortcut and the Copilot key, as a keyboard would.
#[tauri::command]
fn bar_selftest() {
    if std::env::var_os("BEGONE_AUTOSCAN").is_some() {
        bar::keys::self_test();
    }
}

/// CI only: a picture of the screen around the bar.
#[tauri::command]
async fn bar_screen(app: tauri::AppHandle, name: String) {
    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        // The pill alone is pictured over the bare desktop.
        let main = app.get_webview_window("main");
        let bare = name == "bar-pill";
        if bare {
            bar::HOLD.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(m) = &main {
                let _ = m.minimize();
            }
            std::thread::sleep(std::time::Duration::from_millis(900));
        }
        bar::screen_picture(&app, &name);
        if bare {
            if let Some(m) = &main {
                let _ = m.unminimize();
            }
            bar::HOLD.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

/// Show Begone's window. It is only made the first time it's needed, so a
/// Begone started for the bar or the tray doesn't carry a page nobody sees.
/// Returns true when the window was just made.
fn show_main(app: &tauri::AppHandle) -> bool {
    let (w, fresh) = match app.get_webview_window("main") {
        Some(w) => (w, false),
        None => match make_main(app) {
            Some(w) => (w, true),
            None => return false,
        },
    };
    if !fresh {
        lean::wake(&w);
    }
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
    fresh
}

fn make_main(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    let conf = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")?;
    let w = match tauri::WebviewWindowBuilder::from_config(app, conf).and_then(|b| b.build()) {
        Ok(w) => w,
        Err(e) => {
            log_line(&format!("window: couldn't open Begone's window ({e})"));
            return None;
        }
    };
    log_line("window: made Begone's window");
    #[cfg(windows)]
    if std::env::var_os("BEGONE_LOG").is_some() {
        let _ = w.with_webview(watch_webview);
    }
    Some(w)
}

/// The bar needs Fetch's index even when Begone has no administrator
/// rights; without them it lists folders, which takes longer.
fn start_index_for_bar() {
    search::start(search_roots(), false, start_menu_apps);
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let open = MenuItem::with_id(app, "open", "Open Begone", true, None::<&str>)?;
    let fetch = MenuItem::with_id(app, "fetch", "Fetch bar", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Begone", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &fetch, &sep, &quit])?;
    let mut builder = TrayIconBuilder::with_id("begone")
        .tooltip("Begone")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                show_main(app);
            }
            "fetch" => {
                start_index_for_bar();
                bar::summon(app, "tray");
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Started as `begone-app.exe --scanner <command>`: be the scanner.
const SCANNER_FLAG: &str = "--scanner";

fn main() {
    // The scanner built into the app. This runs before anything else, so it
    // never hands off to a running copy of the app or opens a window.
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if raw.get(1).is_some_and(|a| a == SCANNER_FLAG) {
        let args =
            std::iter::once(std::ffi::OsString::from("begone")).chain(raw[2..].iter().cloned());
        match begone_cli::run_from(args) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("Error: {e:?}");
                std::process::exit(1);
            }
        }
    }
    log_line("app started");
    let args: Vec<String> = std::env::args().collect();
    // A helper copy started with administrator rights for one cleanup job:
    // do it and close, before anything that would hand off to the running copy.
    if wincleanup::helper_main(&args) {
        return;
    }
    // After "Restart as administrator", wait for the old copy to close, since
    // only one Begone runs at a time.
    if let Some(pid) = args
        .iter()
        .position(|a| a == "--wait-for")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
    {
        system::wait_for_exit(pid, 15);
    }
    let open_bar = args.iter().any(|a| a == "--bar");
    let background = args.iter().any(|a| a == "--background");
    let mut builder = tauri::Builder::default();
    // A test run that only looks, with its own home, works beside the copy
    // someone is using.
    let beside = std::env::var("BEGONE_AUTOSCAN").as_deref() == Ok("look")
        && std::env::var_os("BEGONE_HOME").is_some();
    if !beside {
        // A second launch reaches the copy that's already running: --bar
        // opens the bar there, anything else shows Begone's window.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _| {
            if argv.iter().any(|a| a == "--bar") {
                start_index_for_bar();
                bar::summon(app, "launch");
            } else if !argv.iter().any(|a| a == "--background") {
                show_main(app);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // Files an update renamed out of the way while Begone was closing.
            std::thread::spawn(update::clear_old_files);
            // A copy run from an unzipped folder: list it in the Start menu.
            if std::env::var_os("BEGONE_AUTOSCAN").is_none() && !system::packaged() {
                std::thread::spawn(system::ensure_start_menu_entry);
            }
            system::accept_messages_from_lower_rights();
            if let Ok(dir) = app_dir() {
                search::keep_in(dir);
            }
            // First of all: the saved list loads while the windows are made.
            if open_bar || background || bar::keeps_running() {
                start_index_for_bar();
            }
            #[cfg(windows)]
            std::thread::spawn(bar::move_to_sign_in_task);
            if let Err(e) = tray(app) {
                log_line(&format!("tray icon failed: {e}"));
            }
            let handle = app.handle().clone();
            bar::start(&handle);
            if !open_bar && !background {
                show_main(&handle);
            }
            if open_bar {
                bar::summon(&handle, "launch");
            }
            // Without administrator rights the index can't follow changes,
            // so a bar that stays running lists folders again now and then.
            std::thread::spawn(|| loop {
                std::thread::sleep(Duration::from_secs(20 * 60));
                let s = search::status();
                if bar::keeps_running() && s.state == "ready" && !s.live {
                    search::start(search_roots(), true, start_menu_apps);
                }
            });
            // With administrator rights the file table can be read in seconds,
            // so Fetch is ready before it's opened. Without them, it starts
            // listing folders when Fetch is first opened.
            if system::elevated() && std::env::var_os("BEGONE_AUTOSCAN").is_none() {
                search::start(search_roots(), false, start_menu_apps);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            use tauri::WindowEvent;
            match (window.label(), event) {
                ("main", WindowEvent::CloseRequested { api, .. }) if bar::keeps_running() => {
                    // Keep running for the bar and the keys; the tray icon
                    // and the bar's menu can quit.
                    api.prevent_close();
                    let _ = window.hide();
                    if let Some(w) = window.app_handle().get_webview_window("main") {
                        lean::rest(&w, true);
                    }
                }
                ("bar", WindowEvent::Focused(false)) => bar::on_blur(window.app_handle()),
                ("bar", WindowEvent::Moved(_)) => bar::on_moved(window.app_handle()),
                _ => {}
            }
        })
        .on_page_load(|webview, payload| {
            log_line(&format!("page {:?}: {}", payload.event(), payload.url()));
            // A window that loaded out of sight rests until it's shown.
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                use tauri::Manager;
                if let Some(w) = webview.app_handle().get_webview_window(webview.label()) {
                    if !w.is_visible().unwrap_or(true) {
                        lean::rest(&w, w.label() == "main");
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            log_event,
            capture,
            app_info,
            drives,
            pick_folder,
            space_scan,
            space_folder,
            wincleanup_list,
            wincleanup_run,
            component_store_check,
            cancel_space,
            paths_exist,
            restart_as_admin,
            save_state,
            load_state,
            scan,
            held,
            move_to_holding,
            put_back,
            delete_for_good,
            show_in_explorer,
            open_apps_settings,
            search_start,
            search_status,
            search_query,
            app_icons,
            file_icons,
            search_inside,
            open_web,
            open_path,
            open_app,
            usb_list,
            usb_format,
            memory_snapshot,
            memory_end,
            memory_efficiency,
            start_program,
            startup_list,
            startup_set,
            privacy_list,
            privacy_set,
            storage_info,
            storage_clear,
            update_check,
            update_install,
            send_feedback,
            bar_drag,
            open_repo,
            bar_info,
            bar_set,
            bar_welcomed,
            bar_show,
            bar_dismiss,
            bar_fit,
            bar_out_done,
            bar_glass,
            bar_in_ready,
            bar_state,
            bar_resize,
            bar_zoom,
            bar_edge_start,
            bar_edge_move,
            bar_open_main,
            take_view,
            bar_selftest,
            bar_screen,
            quit,
            open_keyboard_settings
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Begone")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                // Keep what Fetch learned since the last save.
                search::save_now();
            }
        });
}

#[cfg(test)]
mod ui_files_tests {
    /// A byte-order mark anywhere but the very start of a stylesheet becomes
    /// part of the next selector, and the browser drops that whole rule.
    #[test]
    fn stylesheets_have_no_stray_byte_order_marks() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui");
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if !matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("css" | "js" | "html")
            ) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
            assert!(
                !body.contains('\u{feff}'),
                "{} has a byte-order mark inside it",
                path.display()
            );
        }
    }
}
