//! Windows collectors: installed apps (Windows' list, Steam, Epic, GOG,
//! Ubisoft, Microsoft Store), launch history (UserAssist, Prefetch, BAM,
//! Steam) and scan roots. Everything here only reads.

use begone_core::format::parse_yyyymmdd;
use begone_core::model::*;
use begone_core::paths::{key_is_within, path_key};
use begone_core::{bam, inventory, launchers, prefetch, steam, userassist};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_READ};
use winreg::RegKey;

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
const USERASSIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
const STORE_REPOSITORY: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
const BAM_KEYS: &[&str] = &[
    r"SYSTEM\CurrentControlSet\Services\bam\State\UserSettings",
    r"SYSTEM\CurrentControlSet\Services\bam\UserSettings",
];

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
    apps.extend(epic_apps());
    apps.extend(gog_apps());
    apps.extend(ubisoft_apps());
    let (store, store_inventory) = store_apps();
    apps.extend(store);
    // A game is often in both its launcher and Windows' list.
    let mut apps = inventory::merge(apps);
    for app in &mut apps {
        if app.executables.is_empty() {
            if let Some(loc) = app.install_location.clone() {
                app.executables = executables_in(&loc);
            }
        }
    }
    let mut usage = userassist_usage();
    let (pf_usage, activity) = prefetch_data(&mut notes);
    usage.extend(pf_usage);
    usage.extend(bam_usage(&mut notes));
    usage.extend(steam_usage);
    SystemSnapshot {
        apps,
        usage,
        roots: default_roots(),
        quarantined_originals: Vec::new(),
        notes,
        activity,
        store_inventory,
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
                package_family: None,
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

pub fn prefetch_dir() -> PathBuf {
    env_path("SystemRoot")
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Prefetch")
}

/// Every `.pf` file in `dir`, parsed. Files that do not parse are returned
/// with their error so the caller can fall back to the file's date.
pub fn read_prefetch(
    dir: &Path,
) -> std::io::Result<Vec<(fs::DirEntry, Result<prefetch::Prefetch, prefetch::Error>)>> {
    Ok(fs::read_dir(dir)?
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .to_lowercase()
                .ends_with(".pf")
        })
        .map(|e| {
            let parsed = fs::read(e.path())
                .map_err(|_| prefetch::Error::Truncated)
                .and_then(|b| prefetch::parse(&b));
            (e, parsed)
        })
        .collect())
}

fn prefetch_data(notes: &mut Vec<String>) -> (Vec<UsageRecord>, Vec<ProgramActivity>) {
    let files = match read_prefetch(&prefetch_dir()) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            notes.push(
                "Run Begone as administrator to include Windows Prefetch launch history.".into(),
            );
            return (Vec::new(), Vec::new());
        }
        Err(_) => return (Vec::new(), Vec::new()),
    };
    let mut usage = Vec::new();
    let mut activity = Vec::new();
    let mut failed = 0usize;
    for (e, parsed) in files {
        match parsed {
            Ok(p) => {
                usage.extend(p.usage());
                activity.extend(p.activity());
            }
            Err(_) => {
                failed += 1;
                // The file's own date is still the last time it was updated.
                let name = e.file_name().to_string_lossy().to_lowercase();
                let exe = name
                    .strip_suffix(".pf")
                    .and_then(|n| n.rsplit_once('-'))
                    .map(|(n, _)| n.to_string());
                let mtime = e
                    .metadata()
                    .ok()
                    .and_then(|m| begone_core::walk::unix_mtime(&m));
                if let (Some(exe), Some(t)) = (exe, mtime) {
                    usage.push(UsageRecord {
                        key: UsageKey::ExeName(exe),
                        last_run: t,
                        run_count: None,
                        source: UsageSource::Prefetch,
                    });
                }
            }
        }
    }
    if failed > 0 {
        notes.push(format!(
            "{} could not be read in full; Begone used their dates only.",
            begone_core::format::plural(failed as i64, "Prefetch file")
        ));
    }
    (usage, activity)
}

/// SID of the signed-in user: the `HKEY_USERS` entry whose volatile
/// environment points at this profile.
fn current_user_sid() -> Option<String> {
    let profile = env_path("USERPROFILE").map(|p| path_key(&p))?;
    let users = RegKey::predef(HKEY_USERS);
    users.enum_keys().flatten().find(|sid| {
        sid.starts_with("S-1-5-21-")
            && !sid.ends_with("_Classes")
            && users
                .open_subkey_with_flags(format!(r"{sid}\Volatile Environment"), KEY_READ)
                .and_then(|k| k.get_value::<String, _>("USERPROFILE"))
                .is_ok_and(|p| path_key(Path::new(&p)) == profile)
    })
}

fn bam_usage(notes: &mut Vec<String>) -> Vec<UsageRecord> {
    let Some(sid) = current_user_sid() else {
        return Vec::new();
    };
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for base in BAM_KEYS {
        match hklm.open_subkey_with_flags(format!(r"{base}\{sid}"), KEY_READ) {
            Ok(k) => {
                return k
                    .enum_values()
                    .flatten()
                    .filter_map(|(name, v)| bam::parse_value(&name, &v.bytes))
                    .collect();
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                notes.push(
                    "Run Begone as administrator to include Windows activity records.".into(),
                );
                return Vec::new();
            }
            Err(_) => continue,
        }
    }
    Vec::new()
}

/// Installed Microsoft Store packages for this user. The flag says whether
/// the list could be read at all.
fn store_apps() -> (Vec<InstalledApp>, bool) {
    let Ok(repo) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(STORE_REPOSITORY, KEY_READ)
    else {
        return (Vec::new(), false);
    };
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for full in repo.enum_keys().flatten() {
        let Some(family) = launchers::package_family(&full) else {
            continue;
        };
        let pkg_name = full.split('_').next().unwrap_or(&full).to_string();
        // Windows' own packages are never reported, so they need no entry.
        if begone_core::protect::is_protected(&pkg_name) || !seen.insert(family.clone()) {
            continue;
        }
        let k = repo.open_subkey_with_flags(&full, KEY_READ).ok();
        let display = k
            .as_ref()
            .and_then(|k| k.get_value::<String, _>("DisplayName").ok());
        let root = k
            .as_ref()
            .and_then(|k| k.get_value::<String, _>("PackageRootFolder").ok())
            .map(PathBuf::from);
        apps.push(InstalledApp {
            id: format!("store:{family}"),
            name: launchers::package_display_name(display.as_deref(), &pkg_name),
            publisher: None,
            install_location: root,
            executables: Vec::new(),
            source: AppSource::Store,
            install_date: None,
            estimated_size: None,
            package_family: Some(family),
        });
    }
    (apps, true)
}

fn epic_apps() -> Vec<InstalledApp> {
    let dir = env_path("ProgramData")
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
        .join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .to_lowercase()
                .ends_with(".item")
        })
        .filter_map(|e| launchers::epic_item(&fs::read_to_string(e.path()).ok()?))
        .map(|g| InstalledApp {
            id: format!("epic:{}", g.app_name),
            name: g.display_name,
            publisher: None,
            executables: g
                .launch_executable
                .as_deref()
                .map(|x| {
                    x.replace('/', "\\")
                        .rsplit('\\')
                        .next()
                        .unwrap_or("")
                        .to_lowercase()
                })
                .filter(|x| x.ends_with(".exe"))
                .into_iter()
                .collect(),
            install_location: Some(PathBuf::from(g.install_location)),
            source: AppSource::Epic,
            install_date: None,
            estimated_size: g.install_size,
            package_family: None,
        })
        .collect()
}

/// Games listed under a launcher's registry key, one subkey per game.
fn launcher_registry_apps(
    path: &str,
    source: AppSource,
    prefix: &str,
    name_value: Option<&str>,
    dir_value: &str,
) -> Vec<InstalledApp> {
    let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ) else {
        return Vec::new();
    };
    root.enum_keys()
        .flatten()
        .filter_map(|id| {
            let k = root.open_subkey_with_flags(&id, KEY_READ).ok()?;
            let dir = PathBuf::from(clean(&k.get_value::<String, _>(dir_value).ok()?));
            if !plausible_install_dir(&dir) {
                return None;
            }
            let name = name_value
                .and_then(|v| k.get_value::<String, _>(v).ok())
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| {
                    begone_core::paths::win_file_name(&dir.to_string_lossy()).to_string()
                });
            Some(InstalledApp {
                id: format!("{prefix}:{id}"),
                name,
                publisher: None,
                install_location: Some(dir),
                executables: Vec::new(),
                source,
                install_date: None,
                estimated_size: None,
                package_family: None,
            })
        })
        .collect()
}

fn gog_apps() -> Vec<InstalledApp> {
    launcher_registry_apps(
        r"SOFTWARE\WOW6432Node\GOG.com\Games",
        AppSource::Gog,
        "gog",
        Some("gameName"),
        "path",
    )
}

fn ubisoft_apps() -> Vec<InstalledApp> {
    launcher_registry_apps(
        r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs",
        AppSource::Ubisoft,
        "ubisoft",
        None,
        "InstallDir",
    )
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
                package_family: None,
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

/// Windows gives %TEMP% by its short name (`JANEDO~1`) when the user's name has
/// a space or is long. The same folder by its full name, so it matches what a
/// listing of the drive shows.
fn full_name(p: PathBuf) -> PathBuf {
    if !p.to_string_lossy().contains('~') {
        return p;
    }
    let Ok(full) = p.canonicalize() else { return p };
    match full.to_string_lossy().strip_prefix(r"\\?\") {
        Some(plain) if !plain.starts_with("UNC") => PathBuf::from(plain),
        _ => p,
    }
}

/// The folders Begone scans, and the only places it will move things out of.
pub fn default_roots() -> Vec<ScanRoot> {
    let mut roots = Vec::new();
    let mut add = |kind: RootKind, p: Option<PathBuf>| {
        if let Some(p) = p.filter(|p| p.is_dir()) {
            roots.push(ScanRoot {
                kind,
                path: full_name(p),
            });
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
    add(
        RootKind::StorePackages,
        local.as_ref().map(|l| l.join("Packages")),
    );
    let mut seen = HashSet::new();
    roots.retain(|r| seen.insert(path_key(&r.path)));
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_become_full_ones() {
        // Program Files has a short name on every drive that keeps them.
        let short = PathBuf::from(r"C:\PROGRA~1");
        if short.is_dir() {
            let full = full_name(short);
            assert!(!full.to_string_lossy().contains('~'), "{full:?}");
            assert!(full.to_string_lossy().starts_with(r"C:\Program Files"));
        }
        let plain = PathBuf::from(r"C:\Windows");
        assert_eq!(full_name(plain.clone()), plain);
    }

    #[test]
    fn roots_have_no_short_names() {
        for r in default_roots() {
            let p = r.path.to_string_lossy().into_owned();
            let long = r.path.canonicalize().unwrap();
            if !long.to_string_lossy().contains('~') {
                assert!(!p.contains('~'), "{p}");
            }
        }
    }
}
