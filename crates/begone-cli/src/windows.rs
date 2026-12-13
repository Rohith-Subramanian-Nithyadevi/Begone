//! Windows collectors: installed apps, launch history, Steam, scan roots.
//! Everything here only reads.

use begone_core::format::parse_yyyymmdd;
use begone_core::model::*;
use begone_core::paths::{key_is_within, path_key};
use begone_core::{steam, userassist};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
const USERASSIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

pub fn collect() -> SystemSnapshot {
    let mut notes = Vec::new();
    let mut apps = registry_apps();
    let (steam_apps, steam_usage) = steam_data(&mut notes);
    apps.extend(steam_apps);
    for app in &mut apps {
        if app.executables.is_empty() {
            if let Some(loc) = app.install_location.clone() {
                app.executables = executables_in(&loc);
            }
        }
    }
    let mut usage = userassist_usage();
    usage.extend(prefetch_usage(&mut notes));
    usage.extend(steam_usage);
    SystemSnapshot {
        apps,
        usage,
        roots: default_roots(),
        quarantined_originals: Vec::new(),
        notes,
    }
}

fn clean(s: &str) -> String {
    s.trim()
        .trim_matches('"')
        .trim_end_matches('\\')
        .trim()
        .to_string()
}

/// Directory of the program named in a DisplayIcon value ("C:\x\app.exe,0").
fn icon_dir(icon: &str) -> Option<PathBuf> {
    let p = clean(icon.split(',').next()?);
    if !p.to_lowercase().ends_with(".exe") {
        return None;
    }
    Path::new(&p).parent().map(Path::to_path_buf)
}

/// Rejects drive roots, the Program Files roots and anything under Windows.
fn plausible_install_dir(p: &Path) -> bool {
    let k = path_key(p);
    if k.split('\\').filter(|s| !s.is_empty()).count() < 2 {
        return false;
    }
    let windir = env_path("SystemRoot")
        .map(|p| path_key(&p))
        .unwrap_or_else(|| "c:\\windows".into());
    if k == windir || key_is_within(&k, &windir) {
        return false;
    }
    ![
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
    ]
    .iter()
    .filter_map(|v| env_path(v))
    .any(|r| path_key(&r) == k)
}

fn registry_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for (hive, path) in [
        (HKEY_LOCAL_MACHINE, UNINSTALL),
        (HKEY_LOCAL_MACHINE, UNINSTALL_WOW),
        (HKEY_CURRENT_USER, UNINSTALL),
    ] {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ) else {
            continue;
        };
        for sub in root.enum_keys().flatten() {
            let Ok(k) = root.open_subkey_with_flags(&sub, KEY_READ) else {
                continue;
            };
            let name: String = match k.get_value::<String, _>("DisplayName") {
                Ok(n) if !n.trim().is_empty() => n.trim().to_string(),
                _ => continue,
            };
            if k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1
                || k.get_value::<String, _>("ParentKeyName").is_ok()
                || k.get_value::<String, _>("ReleaseType")
                    .is_ok_and(|t| t.contains("Update") || t.contains("Hotfix"))
            {
                continue;
            }
            if !seen.insert(name.to_lowercase()) {
                continue;
            }
            let install_location = k
                .get_value::<String, _>("InstallLocation")
                .ok()
                .map(|s| clean(&s))
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    k.get_value::<String, _>("DisplayIcon")
                        .ok()
                        .and_then(|i| icon_dir(&i))
                })
                .filter(|p| plausible_install_dir(p));
            apps.push(InstalledApp {
                id: format!("reg:{sub}"),
                name,
                publisher: k
                    .get_value::<String, _>("Publisher")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                install_location,
                executables: Vec::new(),
                source: AppSource::Registry,
                install_date: k
                    .get_value::<String, _>("InstallDate")
                    .ok()
                    .and_then(|s| parse_yyyymmdd(&s)),
                estimated_size: k
                    .get_value::<u32, _>("EstimatedSize")
                    .ok()
                    .map(|kb| u64::from(kb) * 1024),
            });
        }
    }
    apps
}

/// Program files two levels deep, without uninstallers and updaters.
fn executables_in(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() && !ft.is_symlink() && depth < 2 {
                stack.push((e.path(), depth + 1));
            } else if ft.is_file() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n.ends_with(".exe")
                    && !n.starts_with("unins")
                    && !n.starts_with("uninst")
                    && !n.contains("crash")
                {
                    out.push(n);
                }
            }
            if out.len() >= 64 {
                return out;
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn userassist_usage() -> Vec<UsageRecord> {
    let mut out = Vec::new();
    let Ok(ua) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(USERASSIST, KEY_READ)
    else {
        return out;
    };
    let env = |v: &str| std::env::var(v).ok();
    for guid in ua.enum_keys().flatten() {
        let Ok(count) = ua.open_subkey_with_flags(format!(r"{guid}\Count"), KEY_READ) else {
            continue;
        };
        for (name, value) in count.enum_values().flatten() {
            if let Some(entry) = userassist::parse_value(&name, &value.bytes[..]) {
                if let Some(r) = userassist::to_record(&entry, &env) {
                    out.push(r);
                }
            }
        }
    }
    out
}

fn prefetch_usage(notes: &mut Vec<String>) -> Vec<UsageRecord> {
    let dir = env_path("SystemRoot")
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Prefetch");
    let rd = match fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            notes.push(
                "Run Begone as administrator to include Windows Prefetch launch history.".into(),
            );
            return Vec::new();
        }
        Err(_) => return Vec::new(),
    };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let exe = name.strip_suffix(".pf")?.rsplit_once('-')?.0.to_string();
            let mtime = begone_core::walk::unix_mtime(&e.metadata().ok()?)?;
            Some(UsageRecord {
                key: UsageKey::ExeName(exe),
                last_run: mtime,
                run_count: None,
                source: UsageSource::Prefetch,
            })
        })
        .collect()
}

fn steam_data(notes: &mut Vec<String>) -> (Vec<InstalledApp>, Vec<UsageRecord>) {
    let mut apps = Vec::new();
    let mut usage = Vec::new();
    let Some(root) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Valve\Steam", KEY_READ)
        .and_then(|k| k.get_value::<String, _>("SteamPath"))
        .ok()
        .map(|s| PathBuf::from(s.replace('/', "\\")))
    else {
        return (apps, usage);
    };
    let mut libraries = vec![root.clone()];
    if let Ok(src) = fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) {
        libraries.extend(steam::library_folders(&src).into_iter().map(PathBuf::from));
    }
    let mut seen = HashSet::new();
    libraries.retain(|l| seen.insert(path_key(l)));
    for lib in &libraries {
        let Ok(rd) = fs::read_dir(lib.join("steamapps")) else {
            continue;
        };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Some(m) = fs::read_to_string(e.path())
                .ok()
                .and_then(|s| steam::app_manifest(&s))
            else {
                continue;
            };
            if m.appid == 228_980 {
                continue; // Steamworks Common Redistributables
            }
            apps.push(InstalledApp {
                id: format!("steam:{}", m.appid),
                name: m.name,
                publisher: None,
                install_location: Some(lib.join(r"steamapps\common").join(&m.installdir)),
                executables: Vec::new(),
                source: AppSource::Steam,
                install_date: None,
                estimated_size: m.size_on_disk.filter(|s| *s > 0),
            });
        }
    }
    if let Ok(rd) = fs::read_dir(root.join("userdata")) {
        for user in rd.flatten() {
            if let Ok(src) = fs::read_to_string(user.path().join(r"config\localconfig.vdf")) {
                usage.extend(
                    steam::last_played(&src)
                        .into_iter()
                        .map(|(id, t)| UsageRecord {
                            key: UsageKey::SteamAppId(id),
                            last_run: t,
                            run_count: None,
                            source: UsageSource::Steam,
                        }),
                );
            }
        }
    }
    if apps.is_empty() {
        notes.push("Steam is installed but no game manifests were readable.".into());
    }
    (apps, usage)
}

/// The folders Begone scans, and the only places it will move things out of.
pub fn default_roots() -> Vec<ScanRoot> {
    let mut roots = Vec::new();
    let mut add = |kind: RootKind, p: Option<PathBuf>| {
        if let Some(p) = p.filter(|p| p.is_dir()) {
            roots.push(ScanRoot { kind, path: p });
        }
    };
    let local = env_path("LOCALAPPDATA");
    let profile = env_path("USERPROFILE");
    add(RootKind::LocalAppData, local.clone());
    add(
        RootKind::LocalLow,
        local
            .as_ref()
            .and_then(|l| l.parent())
            .map(|p| p.join("LocalLow")),
    );
    add(RootKind::RoamingAppData, env_path("APPDATA"));
    add(RootKind::ProgramData, env_path("ProgramData"));
    add(
        RootKind::ProgramFiles,
        env_path("ProgramW6432").or_else(|| env_path("ProgramFiles")),
    );
    add(RootKind::ProgramFiles, env_path("ProgramFiles(x86)"));
    add(
        RootKind::MyGames,
        profile.as_ref().map(|p| p.join(r"Documents\My Games")),
    );
    add(
        RootKind::MyGames,
        profile
            .as_ref()
            .map(|p| p.join(r"OneDrive\Documents\My Games")),
    );
    add(
        RootKind::SavedGames,
        profile.as_ref().map(|p| p.join("Saved Games")),
    );
    add(RootKind::Temp, env_path("TEMP"));
    let mut seen = HashSet::new();
    roots.retain(|r| seen.insert(path_key(&r.path)));
    roots
}
