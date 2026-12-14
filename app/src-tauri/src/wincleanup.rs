//! What Windows' own Disk Cleanup and Storage Sense list, shown in Begone with
//! sizes: temporary files, the Recycle Bin, thumbnails, Delivery Optimization,
//! error reports, crash dumps, Windows Update leftovers, Windows.old and the rest.
//!
//! Begone measures each one itself. To remove them, it hands the system ones to
//! Windows' own cleaner (cleanmgr with a one-off set of choices, the same code
//! Disk Cleanup runs), so files Windows protects are handled the way Windows
//! handles them. What a standard user can clear (the Recycle Bin, their own
//! temporary files and caches) Begone clears itself, skipping files in use.
//! System categories need administrator rights: when Begone runs without them,
//! a small helper copy of Begone asks Windows for them, does that one job and
//! closes.
//!
//! Everything here deletes for good; nothing goes to the holding area, as with
//! Disk Cleanup. The window says so before anything is removed.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    /// Bytes it would free, when Begone can measure it.
    pub bytes: Option<u64>,
    pub files: u64,
    /// Needs administrator rights to clear (and often to measure).
    pub admin: bool,
    /// What you give up, when there is something.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<&'static str>,
    /// Begone can't measure it; Windows works the size out when it cleans.
    pub unmeasured: bool,
}

struct Def {
    id: &'static str,
    /// Disk Cleanup's handler (a key under VolumeCaches), if Windows clears it.
    handler: Option<&'static str>,
    name: &'static str,
    note: &'static str,
    admin: bool,
    cost: Option<&'static str>,
    /// Folders or files measured for its size. `%X%` is an environment variable.
    paths: &'static [&'static str],
    /// Only count files untouched for this many days (as Windows does for temp).
    older_than_days: u64,
}

const WEEK: u64 = 7;

const DEFS: &[Def] = &[
    Def {
        id: "recycle",
        handler: None,
        name: "Recycle Bin",
        note: "Files you deleted. Emptying it removes them for good.",
        admin: false,
        cost: Some("You can't get these files back afterwards."),
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "temp",
        handler: Some("Temporary Files"),
        name: "Temporary files",
        note: "Files apps left in the temporary folders. Like Windows, Begone only removes those untouched for a week.",
        admin: false,
        cost: None,
        paths: &["%TEMP%", "%WINDIR%\\Temp"],
        older_than_days: WEEK,
    },
    Def {
        id: "thumbs",
        handler: Some("Thumbnail Cache"),
        name: "Thumbnails",
        note: "Small previews File Explorer keeps of your pictures and videos. It makes them again as you browse.",
        admin: false,
        cost: None,
        paths: &["%LOCALAPPDATA%\\Microsoft\\Windows\\Explorer\\thumbcache_*"],
        older_than_days: 0,
    },
    Def {
        id: "d3d",
        handler: Some("D3D Shader Cache"),
        name: "DirectX shader cache",
        note: "Graphics shaders games and apps saved. They're made again when next needed, so the first launch may stutter.",
        admin: false,
        cost: None,
        paths: &["%LOCALAPPDATA%\\D3DSCache"],
        older_than_days: 0,
    },
    Def {
        id: "inet",
        handler: Some("Internet Cache Files"),
        name: "Temporary internet files",
        note: "Web pages saved by Windows' built-in web components and old Internet Explorer.",
        admin: false,
        cost: None,
        paths: &["%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache"],
        older_than_days: 0,
    },
    Def {
        id: "delivery",
        handler: Some("Delivery Optimization Files"),
        name: "Delivery Optimization files",
        note: "Pieces of updates your PC kept to share with other PCs.",
        admin: true,
        cost: None,
        paths: &["%WINDIR%\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache"],
        older_than_days: 0,
    },
    Def {
        id: "wer",
        handler: Some("Windows Error Reporting Files"),
        name: "Error reports",
        note: "Reports Windows kept about apps that crashed or stopped responding.",
        admin: true,
        cost: None,
        paths: &[
            "%PROGRAMDATA%\\Microsoft\\Windows\\WER\\ReportArchive",
            "%PROGRAMDATA%\\Microsoft\\Windows\\WER\\ReportQueue",
            "%PROGRAMDATA%\\Microsoft\\Windows\\WER\\Temp",
            "%LOCALAPPDATA%\\Microsoft\\Windows\\WER",
        ],
        older_than_days: 0,
    },
    Def {
        id: "dumps",
        handler: Some("System error memory dump files"),
        name: "System crash dumps",
        note: "Copies of memory Windows saved when it crashed. Only useful for working out why.",
        admin: true,
        cost: None,
        paths: &["%WINDIR%\\MEMORY.DMP", "%WINDIR%\\Minidump", "%WINDIR%\\LiveKernelReports"],
        older_than_days: 0,
    },
    Def {
        id: "winupdate",
        handler: None,
        name: "Downloaded Windows updates",
        note: "Update files Windows downloaded (SoftwareDistribution). Windows downloads again anything it still needs.",
        admin: true,
        cost: None,
        paths: &["%WINDIR%\\SoftwareDistribution\\Download"],
        older_than_days: 0,
    },
    Def {
        id: "updatecleanup",
        handler: Some("Update Cleanup"),
        name: "Old versions of updated system files",
        note: "Copies of system files Windows kept after updates (the component store). Check it to see what can go.",
        admin: true,
        cost: Some("Updates already installed can't be uninstalled afterwards."),
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "windowsold",
        handler: Some("Previous Installations"),
        name: "Previous Windows installation",
        note: "Windows.old: your earlier Windows, kept after an upgrade.",
        admin: true,
        cost: Some("You can't go back to the earlier version of Windows afterwards."),
        paths: &["%SYSTEMDRIVE%\\Windows.old"],
        older_than_days: 0,
    },
    Def {
        id: "setupfiles",
        handler: Some("Temporary Setup Files"),
        name: "Windows setup leftovers",
        note: "Files left from installing or upgrading Windows.",
        admin: true,
        cost: None,
        paths: &["%SYSTEMDRIVE%\\$Windows.~BT", "%SYSTEMDRIVE%\\$Windows.~WS", "%SYSTEMDRIVE%\\$GetCurrent"],
        older_than_days: 0,
    },
    Def {
        id: "upgradelogs",
        handler: Some("Windows Upgrade Log Files"),
        name: "Windows upgrade logs",
        note: "Logs from Windows upgrades. Only useful if an upgrade went wrong.",
        admin: true,
        cost: None,
        paths: &["%WINDIR%\\Panther"],
        older_than_days: 0,
    },
    Def {
        id: "dlprog",
        handler: Some("Downloaded Program Files"),
        name: "Downloaded program files",
        note: "Add-ons old web pages installed (ActiveX and Java).",
        admin: true,
        cost: None,
        paths: &["%WINDIR%\\Downloaded Program Files"],
        older_than_days: 0,
    },
    Def {
        id: "drivers",
        handler: Some("Device Driver Packages"),
        name: "Old device drivers",
        note: "Older versions of drivers Windows kept after newer ones were installed.",
        admin: true,
        cost: Some("You can't roll those devices back to the older driver afterwards."),
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "defender",
        handler: Some("Windows Defender"),
        name: "Microsoft Defender files",
        note: "Temporary files Microsoft Defender no longer needs.",
        admin: true,
        cost: None,
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "language",
        handler: Some("Language Pack"),
        name: "Unused language resources",
        note: "Languages and keyboards you don't use.",
        admin: true,
        cost: None,
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "feedback",
        handler: Some("Feedback Hub Archive log files"),
        name: "Feedback Hub logs",
        note: "Diagnostics kept for feedback you sent Microsoft.",
        admin: true,
        cost: None,
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "chkdsk",
        handler: Some("Old ChkDsk Files"),
        name: "Old Check Disk fragments",
        note: "Pieces of files Check Disk recovered from disk errors.",
        admin: true,
        cost: None,
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "setuplogs",
        handler: Some("Setup Log Files"),
        name: "Windows setup logs",
        note: "Logs Windows setup wrote.",
        admin: true,
        cost: None,
        paths: &[],
        older_than_days: 0,
    },
    Def {
        id: "retaildemo",
        handler: Some("RetailDemo Offline Content"),
        name: "Store demo content",
        note: "Videos and apps for showing the PC in a shop.",
        admin: true,
        cost: None,
        paths: &[],
        older_than_days: 0,
    },
];

const CACHES_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches";
/// Disk Cleanup's numbered set of choices that Begone uses for one run.
const SAGE: u32 = 77;

fn expand(p: &str) -> PathBuf {
    let mut out = String::new();
    let mut rest = p;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let name = &after[..end];
        let value = std::env::var(name).unwrap_or_else(|_| match name {
            "SYSTEMDRIVE" => "C:".into(),
            "WINDIR" => r"C:\Windows".into(),
            _ => String::new(),
        });
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    PathBuf::from(out)
}

/// Files (and their total size) under `path`, matching a trailing `*` pattern,
/// optionally only those untouched for `days`.
fn measure(pattern: &str, days: u64) -> Option<(u64, u64)> {
    let full = expand(pattern);
    let cutoff = (days > 0).then(|| SystemTime::now() - Duration::from_secs(days * 86_400));
    if let Some(prefix) = full
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix('*'))
    {
        let dir = full.parent()?;
        let rd = std::fs::read_dir(dir).ok()?;
        let prefix = prefix.to_lowercase();
        let mut t = (0, 0);
        for e in rd.flatten() {
            if e.file_name()
                .to_string_lossy()
                .to_lowercase()
                .starts_with(&prefix)
            {
                if let Ok(md) = e.metadata() {
                    if md.is_file() {
                        t.0 += md.len();
                        t.1 += 1;
                    }
                }
            }
        }
        return Some(t);
    }
    let md = std::fs::symlink_metadata(&full).ok()?;
    if md.is_file() {
        return Some((md.len(), 1));
    }
    if std::fs::read_dir(&full).is_err() {
        return None;
    }
    let mut t = (0, 0);
    walk(&full, cutoff, &mut t);
    Some(t)
}

fn walk(dir: &Path, cutoff: Option<SystemTime>, t: &mut (u64, u64)) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            walk(&e.path(), cutoff, t);
        } else if let Ok(md) = e.metadata() {
            if cutoff.is_none_or(|c| md.modified().map_or(true, |m| m < c)) {
                t.0 += md.len();
                t.1 += 1;
            }
        }
    }
}

#[cfg(windows)]
fn handler_present(name: &str) -> bool {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!(r"{CACHES_KEY}\{name}"))
        .is_ok()
}

#[cfg(not(windows))]
fn handler_present(_name: &str) -> bool {
    true
}

fn recycle_bin() -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: a null root means every drive; `info` is sized above.
        unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.ok()?;
        Some((info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Everything Windows can clean on this PC, with what Begone could measure.
pub fn list() -> Vec<Category> {
    use rayon::prelude::*;
    DEFS.par_iter()
        .filter(|d| d.handler.is_none_or(handler_present) || d.id == "temp")
        .map(|d| {
            let measured: Option<(u64, u64)> = if d.id == "recycle" {
                recycle_bin()
            } else if d.paths.is_empty() {
                None
            } else {
                d.paths
                    .iter()
                    .filter_map(|p| measure(p, d.older_than_days))
                    .fold(None, |acc: Option<(u64, u64)>, (b, f)| {
                        let (ab, af) = acc.unwrap_or((0, 0));
                        Some((ab + b, af + f))
                    })
            };
            Category {
                id: d.id,
                name: d.name,
                note: d.note,
                bytes: measured.map(|m| m.0),
                files: measured.map_or(0, |m| m.1),
                admin: d.admin,
                cost: d.cost,
                unmeasured: d.paths.is_empty() && d.id != "recycle",
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Categories cleaned.
    pub done: Vec<String>,
    /// Files left because something had them open.
    pub skipped: u64,
    /// Plain-language notes on anything that didn't go as asked.
    pub notes: Vec<String>,
}

/// Delete files under `dir` (older than `days` when given), keeping anything
/// in use. Returns (deleted, skipped).
fn clear_folder(dir: &Path, days: u64, prefix: Option<&str>) -> (u64, u64) {
    let cutoff = (days > 0).then(|| SystemTime::now() - Duration::from_secs(days * 86_400));
    let mut t = (0, 0);
    clear_in(dir, cutoff, prefix, &mut t);
    t
}

fn clear_in(dir: &Path, cutoff: Option<SystemTime>, prefix: Option<&str>, t: &mut (u64, u64)) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        if let Some(p) = prefix {
            if !e
                .file_name()
                .to_string_lossy()
                .to_lowercase()
                .starts_with(p)
            {
                continue;
            }
        }
        let Ok(ft) = e.file_type() else { continue };
        let path = e.path();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            clear_in(&path, cutoff, None, t);
            // Empty folders go too; a folder with files kept stays.
            let _ = std::fs::remove_dir(&path);
        } else {
            let old = cutoff.is_none_or(|c| {
                e.metadata()
                    .and_then(|m| m.modified())
                    .map_or(true, |m| m < c)
            });
            if old {
                match std::fs::remove_file(&path) {
                    Ok(()) => t.0 += 1,
                    Err(_) => t.1 += 1,
                }
            }
        }
    }
}

/// What a standard user can clear: done by Begone itself.
fn clear_user(id: &str, out: &mut Outcome) {
    match id {
        "recycle" => {
            #[cfg(windows)]
            {
                use windows::core::PCWSTR;
                use windows::Win32::UI::Shell::{
                    SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
                };
                // SAFETY: null root: every drive's Recycle Bin.
                let r = unsafe {
                    SHEmptyRecycleBinW(
                        None,
                        PCWSTR::null(),
                        SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
                    )
                };
                // An already empty bin reports an error too.
                if r.is_ok() || recycle_bin().is_some_and(|(b, _)| b == 0) {
                    out.done.push(id.into());
                } else {
                    out.notes
                        .push("Windows didn't empty the Recycle Bin.".into());
                }
            }
        }
        "temp" => {
            let (_, skipped) = clear_folder(&expand("%TEMP%"), WEEK, None);
            out.skipped += skipped;
            out.done.push(id.into());
        }
        "thumbs" => {
            let dir = expand(r"%LOCALAPPDATA%\Microsoft\Windows\Explorer");
            let (_, skipped) = clear_folder(&dir, 0, Some("thumbcache_"));
            out.skipped += skipped;
            out.done.push(id.into());
        }
        "d3d" => {
            let (_, skipped) = clear_folder(&expand(r"%LOCALAPPDATA%\D3DSCache"), 0, None);
            out.skipped += skipped;
            out.done.push(id.into());
        }
        "inet" => {
            let dir = expand(r"%LOCALAPPDATA%\Microsoft\Windows\INetCache");
            let (_, skipped) = clear_folder(&dir, 0, None);
            out.skipped += skipped;
            out.done.push(id.into());
        }
        _ => {}
    }
}

/// System categories Begone clears itself (known folders, plain files), so
/// they don't wait on Windows' cleaner. Files in use are left.
const IN_HOUSE: &[&str] = &["temp", "winupdate", "wer", "dumps"];

fn clear_paths(d: &Def, out: &mut Outcome) {
    for p in d.paths {
        let path = expand(p);
        match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() => {
                if std::fs::remove_file(&path).is_err() {
                    out.skipped += 1;
                }
            }
            Ok(_) => {
                let (_, skipped) = clear_folder(&path, d.older_than_days, None);
                out.skipped += skipped;
            }
            Err(_) => {}
        }
    }
    out.done.push(d.id.into());
}

/// The system categories. Must run with administrator rights.
pub fn clear_system(ids: &[String]) -> Outcome {
    let mut out = Outcome::default();
    let picked: Vec<&Def> = DEFS
        .iter()
        .filter(|d| ids.iter().any(|i| i == d.id))
        .collect();
    for d in picked.iter().filter(|d| IN_HOUSE.contains(&d.id)) {
        clear_paths(d, &mut out);
    }
    let handlers: Vec<&'static str> = picked
        .iter()
        .filter(|d| !IN_HOUSE.contains(&d.id))
        .filter_map(|d| d.handler)
        .filter(|h| handler_present(h))
        .collect();
    if !handlers.is_empty() {
        match run_cleanmgr(&handlers) {
            Ok(()) => {
                for d in picked
                    .iter()
                    .filter(|d| d.handler.is_some_and(|h| handlers.contains(&h)))
                {
                    out.done.push(d.id.into());
                }
            }
            Err(e) => out.notes.push(e),
        }
    }
    crate::log_line(&format!(
        "cleanup: system done {:?}, skipped {}",
        out.done, out.skipped
    ));
    out
}

#[cfg(windows)]
fn run_cleanmgr(handlers: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE};
    let value = format!("StateFlags{SAGE:04}");
    let root = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(CACHES_KEY, KEY_READ)
        .map_err(|e| format!("Couldn't read Disk Cleanup's settings: {e}"))?;
    // Choose exactly these, and nothing else, for run number SAGE.
    let names: Vec<String> = root.enum_keys().flatten().collect();
    for name in &names {
        if let Ok(k) = root.open_subkey_with_flags(name, KEY_SET_VALUE) {
            if handlers.iter().any(|h| h.eq_ignore_ascii_case(name)) {
                k.set_value(&value, &2u32)
                    .map_err(|e| format!("Couldn't choose {name} for Disk Cleanup: {e}"))?;
            } else {
                let _ = k.delete_value(&value);
            }
        }
    }
    crate::log_line(&format!(
        "cleanup: Disk Cleanup for {}",
        handlers.join(", ")
    ));
    let mut child = std::process::Command::new(expand(r"%WINDIR%\System32\cleanmgr.exe"))
        .arg(format!("/sagerun:{SAGE}"))
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("Couldn't start Windows' Disk Cleanup: {e}"))?;
    // Windows.old and update cleanup can take a long time.
    let deadline = std::time::Instant::now() + Duration::from_secs(45 * 60);
    let result = loop {
        match child.try_wait() {
            Ok(Some(_)) => break Ok(()),
            Ok(None) if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                break Err(
                    "Disk Cleanup took longer than 45 minutes, so Begone stopped it.".into(),
                );
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(500)),
            Err(e) => break Err(e.to_string()),
        }
    };
    for name in &names {
        if let Ok(k) = root.open_subkey_with_flags(name, KEY_SET_VALUE) {
            let _ = k.delete_value(&value);
        }
    }
    result
}

#[cfg(not(windows))]
fn run_cleanmgr(_handlers: &[&str]) -> Result<(), String> {
    Err("Disk Cleanup is part of Windows.".into())
}

/// Clean what was picked: the user's own categories here, the system ones
/// with administrator rights (asking Windows for them if Begone lacks them).
pub fn clean(ids: &[String]) -> Result<Outcome, String> {
    let mut out = Outcome::default();
    let elevated = crate::system::elevated();
    let mut system: Vec<String> = Vec::new();
    for id in ids {
        let Some(d) = DEFS.iter().find(|d| d.id == id) else {
            continue;
        };
        if d.admin {
            system.push(id.clone());
        } else {
            clear_user(d.id, &mut out);
            // Windows' own temp folder needs its handler too.
            if d.id == "temp" && elevated {
                system.push(id.clone());
            }
        }
    }
    if !system.is_empty() {
        let more = if elevated {
            clear_system(&system)
        } else {
            as_admin("--windows-cleanup", &system.join(","))?
        };
        out.skipped += more.skipped;
        out.notes.extend(more.notes);
        for d in more.done {
            if !out.done.contains(&d) {
                out.done.push(d);
            }
        }
    }
    if out.skipped > 0 {
        out.notes.push(format!(
            "{} {} left because an app had {} open.",
            out.skipped,
            if out.skipped == 1 {
                "file was"
            } else {
                "files were"
            },
            if out.skipped == 1 { "it" } else { "them" }
        ));
    }
    crate::log_line(&format!(
        "cleanup: done {:?}, skipped {}",
        out.done, out.skipped
    ));
    Ok(out)
}

/// Run a copy of Begone with administrator rights for one job and read back
/// what it wrote. Windows asks the user first.
fn as_admin<T: for<'de> Deserialize<'de>>(flag: &str, arg: &str) -> Result<T, String> {
    let file = std::env::temp_dir().join(format!(
        "begone-admin-{}-{}.json",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis())
    ));
    run_elevated(&[flag, arg, "--out", &file.display().to_string()])?;
    let text = std::fs::read_to_string(&file)
        .map_err(|_| "The administrator step didn't finish.".to_string())?;
    let _ = std::fs::remove_file(&file);
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn run_elevated(args: &[&str]) -> Result<(), String> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let params = args
        .iter()
        .map(|a| format!("\"{a}\""))
        .collect::<Vec<_>>()
        .join(" ");
    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(params.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    // SAFETY: the strings live until the call returns.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|_| {
        "Windows didn't give Begone administrator rights, so nothing that needs them was cleaned."
            .to_string()
    })?;
    if !info.hProcess.is_invalid() {
        // SAFETY: the process handle was requested above and is closed once.
        unsafe {
            WaitForSingleObject(info.hProcess, 60 * 60 * 1000);
            let _ = CloseHandle(info.hProcess);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn run_elevated(_args: &[&str]) -> Result<(), String> {
    Err("Administrator rights are a Windows feature.".into())
}

// ---------------------------------------------------------------- component store

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComponentStore {
    /// What Explorer says the folder takes (most of it shared with Windows).
    pub explorer_size: Option<u64>,
    pub actual_size: Option<u64>,
    pub shared_with_windows: Option<u64>,
    pub backups: Option<u64>,
    pub cache: Option<u64>,
    pub reclaimable_packages: Option<u32>,
    pub recommended: Option<bool>,
    pub last_cleaned: Option<String>,
}

fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim().replace(',', ".");
    let mut parts = t.split_whitespace();
    let n: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next().unwrap_or("B").to_uppercase();
    let mult = match unit.as_str() {
        "KB" => 1u64 << 10,
        "MB" => 1 << 20,
        "GB" => 1 << 30,
        "TB" => 1 << 40,
        _ => 1,
    };
    Some((n * mult as f64) as u64)
}

/// Read DISM's /AnalyzeComponentStore report.
pub fn parse_analysis(text: &str) -> ComponentStore {
    let mut c = ComponentStore::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(" : ") else {
            continue;
        };
        let k = k.trim().to_lowercase();
        let v = v.trim();
        if k.starts_with("windows explorer reported size") {
            c.explorer_size = parse_size(v);
        } else if k.starts_with("actual size of component store") {
            c.actual_size = parse_size(v);
        } else if k.starts_with("shared with windows") {
            c.shared_with_windows = parse_size(v);
        } else if k.starts_with("backups and disabled features") {
            c.backups = parse_size(v);
        } else if k.starts_with("cache and temporary data") {
            c.cache = parse_size(v);
        } else if k.starts_with("number of reclaimable packages") {
            c.reclaimable_packages = v.parse().ok();
        } else if k.starts_with("component store cleanup recommended") {
            c.recommended = Some(v.eq_ignore_ascii_case("yes"));
        } else if k.starts_with("date of last cleanup") {
            c.last_cleaned = Some(v.to_string());
        }
    }
    c
}

fn dism(args: &[&str]) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new(expand(r"%WINDIR%\System32\Dism.exe"))
            .args(args)
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("Couldn't start DISM: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if out.status.success() {
            Ok(text)
        } else {
            let last = text
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            Err(format!("DISM stopped: {}", last.trim()))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        Err("DISM is part of Windows.".into())
    }
}

/// Measure the component store. Takes a minute or two.
pub fn analyze_store() -> Result<ComponentStore, String> {
    if crate::system::elevated() {
        let text = dism(&[
            "/Online",
            "/Cleanup-Image",
            "/AnalyzeComponentStore",
            "/English",
        ])?;
        Ok(parse_analysis(&text))
    } else {
        as_admin("--component-store", "analyze")
    }
}

/// Run as the helper copy with administrator rights: one job, then exit.
/// Returns true when the arguments asked for one.
pub fn helper_main(args: &[String]) -> bool {
    let get = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    let Some(out) = get("--out") else {
        return false;
    };
    let result = if let Some(ids) = get("--windows-cleanup") {
        let ids: Vec<String> = ids.split(',').map(str::to_string).collect();
        serde_json::to_string(&clear_system(&ids))
    } else if get("--component-store").is_some() {
        match analyze_store() {
            Ok(c) => serde_json::to_string(&c),
            Err(_) => serde_json::to_string(&ComponentStore::default()),
        }
    } else {
        return false;
    };
    if let Ok(text) = result {
        let _ = std::fs::write(out, text);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dism_report() {
        let text = "Component Store (WinSxS) information:\r\n\r\n\
            Windows Explorer Reported Size of Component Store : 8.12 GB\r\n\r\n\
            Actual Size of Component Store : 7.86 GB\r\n\r\n\
            \x20   Shared with Windows : 5.43 GB\r\n\
            \x20   Backups and Disabled Features : 2.01 GB\r\n\
            \x20   Cache and Temporary Data :  421.52 MB\r\n\r\n\
            Date of Last Cleanup : 2026-11-02 10:11:12\r\n\r\n\
            Number of Reclaimable Packages : 3\r\n\
            Component Store Cleanup Recommended : Yes\r\n";
        let c = parse_analysis(text);
        assert_eq!(c.actual_size, Some((7.86 * (1u64 << 30) as f64) as u64));
        assert_eq!(c.cache, Some((421.52 * (1u64 << 20) as f64) as u64));
        assert_eq!(c.reclaimable_packages, Some(3));
        assert_eq!(c.recommended, Some(true));
        assert_eq!(c.last_cleaned.as_deref(), Some("2026-11-02 10:11:12"));
    }

    #[test]
    fn expands_variables() {
        std::env::set_var("BEGONE_X", "here");
        assert_eq!(expand("%BEGONE_X%\\a"), PathBuf::from("here\\a"));
        assert_eq!(expand("plain"), PathBuf::from("plain"));
    }

    #[test]
    fn temp_counts_only_old_files_and_clears_them() {
        let d = std::env::temp_dir().join(format!("begone-wc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("new.tmp"), b"12345").unwrap();
        let old = d.join("sub/old.tmp");
        std::fs::write(&old, b"123").unwrap();
        let f = std::fs::File::options().write(true).open(&old).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(30 * 86_400))
            .unwrap();
        drop(f);
        let p = d.display().to_string();
        assert_eq!(measure(&p, WEEK), Some((3, 1)));
        assert_eq!(measure(&p, 0), Some((8, 2)));
        assert_eq!(clear_folder(&d, WEEK, None), (1, 0));
        assert!(d.join("new.tmp").exists());
        assert!(!d.join("sub").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
