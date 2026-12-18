//! Startup: everything that starts when you sign in, and a switch for each.
//!
//! Two kinds:
//!
//! * **Listed in Windows' Startup settings:** the Run keys (for you and for all
//!   users) and the Startup folders. Begone turns these off and on exactly the
//!   way Settings and Task Manager do, through the `StartupApproved` records, so
//!   both stay in step and nothing is deleted.
//! * **Not listed there:** scheduled tasks that run at sign-in or start-up,
//!   services set to start automatically (outside Windows itself), and Run
//!   entries set by a policy. Tasks are disabled and enabled; services are set
//!   to start manually and back to how they were. Policy entries are shown but
//!   can only be changed by whoever set the policy.
//!
//! Every switch can be flipped back from the app.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Which entry this is, and where it lives. Opaque to the window.
    pub id: String,
    pub name: String,
    pub command: String,
    /// The program it starts, lower-case, if it could be worked out.
    pub exe: Option<String>,
    /// run, folder, task, service, policy
    pub kind: String,
    /// Shown in Settings > Apps > Startup.
    pub in_settings: bool,
    /// For everyone on this PC (changing it needs administrator rights).
    pub all_users: bool,
    pub enabled: bool,
    pub can_change: bool,
    /// Where it is, in plain words.
    pub location: String,
    /// The program file is missing: a leftover from an uninstalled app.
    pub missing: bool,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const POLICY_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run";

/// Windows' own rule: an odd first byte means turned off.
pub fn approved_enabled(bytes: Option<&[u8]>) -> bool {
    bytes.and_then(|b| b.first()).is_none_or(|b| b & 1 == 0)
}

pub fn approved_bytes(enabled: bool, now_filetime: u64) -> Vec<u8> {
    let mut b = vec![0u8; 12];
    if enabled {
        b[0] = 2;
    } else {
        b[0] = 3;
        b[4..12].copy_from_slice(&now_filetime.to_le_bytes());
    }
    b
}

/// The program a command line starts: `"C:\a b\x.exe" --flag` or `C:\x.exe -y`.
pub fn exe_of(command: &str) -> Option<String> {
    let c = expand_env(command.trim());
    let path = if let Some(rest) = c.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let low = c.to_lowercase();
        match low.find(".exe") {
            Some(at) => c[..at + 4].to_string(),
            None => c.split_whitespace().next()?.to_string(),
        }
    };
    (!path.is_empty()).then(|| path.to_lowercase())
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) if !name.is_empty() => out.push_str(&v),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn missing(exe: &Option<String>) -> bool {
    match exe {
        Some(p) if p.contains('\\') && !p.starts_with("\\\\") => !Path::new(p).exists(),
        _ => false,
    }
}

/// Services Begone set to start manually, with how they started before, so
/// they can be listed and turned back on.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Remembered {
    pub services: HashMap<String, String>,
}

fn remembered(dir: &Path) -> Remembered {
    std::fs::read(dir.join("startup-changes.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn remember(dir: &Path, r: &Remembered) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_vec_pretty(r).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("startup-changes.json"), json).map_err(|e| e.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTask {
    path: String,
    name: String,
    state: String,
    #[serde(default)]
    exe: String,
    #[serde(default)]
    args: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawService {
    name: String,
    display: String,
    #[serde(default)]
    path: String,
    mode: String,
    #[serde(default)]
    delayed: bool,
}

#[derive(Debug, Deserialize, Default)]
struct RawExtra {
    #[serde(default)]
    tasks: Vec<RawTask>,
    #[serde(default)]
    services: Vec<RawService>,
}

const EXTRA: &str = r#"
$tasks = foreach ($t in Get-ScheduledTask -ErrorAction SilentlyContinue) {
  if ($t.TaskPath -like '\Microsoft\*') { continue }
  $kinds = @($t.Triggers | ForEach-Object { $_.CimClass.CimClassName })
  if (-not ($kinds -contains 'MSFT_TaskLogonTrigger' -or $kinds -contains 'MSFT_TaskBootTrigger')) { continue }
  $a = @($t.Actions | Where-Object { $_.Execute }) | Select-Object -First 1
  [pscustomobject]@{ path = "$($t.TaskPath)"; name = "$($t.TaskName)"; state = "$($t.State)"; exe = "$($a.Execute)"; args = "$($a.Arguments)" }
}
$names = @(__REMEMBERED__)
$svcs = foreach ($s in Get-CimInstance Win32_Service -ErrorAction SilentlyContinue) {
  if ($s.StartMode -ne 'Auto' -and $names -notcontains $s.Name) { continue }
  $p = "$($s.PathName)"
  if ($p.ToLower().Contains('\windows\') -or $p.ToLower().Contains('svchost')) { continue }
  [pscustomobject]@{ name = "$($s.Name)"; display = "$($s.DisplayName)"; path = $p; mode = "$($s.StartMode)"; delayed = [bool]$s.DelayedAutoStart }
}
ConvertTo-Json -InputObject @{ tasks = @($tasks); services = @($svcs) } -Depth 3 -Compress
"#;

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Everything that starts at sign-in. `state_dir` is where Begone remembers
/// what it changed.
pub fn list(state_dir: &Path) -> Vec<Item> {
    #[allow(unused_mut)]
    let mut items: Vec<Item> = Vec::new();
    #[cfg(windows)]
    {
        items.extend(registry_items());
        items.extend(folder_items());
        let rem = remembered(state_dir);
        let names: Vec<String> = rem.services.keys().map(|n| ps_quote(n)).collect();
        let script = EXTRA.replace("__REMEMBERED__", &names.join(","));
        let extra: RawExtra = crate::system::powershell(&script)
            .ok()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default();
        for t in extra.tasks {
            let command = format!("{} {}", t.exe, t.args).trim().to_string();
            let exe = exe_of(&command);
            items.push(Item {
                id: format!("task|{}|{}", t.path, t.name),
                name: t.name.clone(),
                missing: missing(&exe),
                exe,
                command,
                kind: "task".into(),
                in_settings: false,
                all_users: true,
                enabled: t.state != "Disabled",
                can_change: true,
                location: format!("Task Scheduler, {}", t.path.trim_end_matches('\\')),
            });
        }
        for s in extra.services {
            let exe = exe_of(&s.path);
            let enabled = s.mode == "Auto";
            items.push(Item {
                id: format!("service|{}", s.name),
                name: s.display,
                missing: missing(&exe),
                exe,
                command: s.path,
                kind: "service".into(),
                in_settings: false,
                all_users: true,
                enabled,
                can_change: true,
                location: if s.delayed {
                    "Service, starts shortly after Windows".into()
                } else {
                    "Service, starts with Windows".into()
                },
            });
        }
    }
    #[cfg(not(windows))]
    let _ = (state_dir, ps_quote(""), EXTRA);
    items.sort_by(|a, b| {
        b.in_settings
            .cmp(&a.in_settings)
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items
}

#[cfg(windows)]
fn filetime_now() -> u64 {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (unix + 11_644_473_600) * 10_000_000
}

#[cfg(windows)]
fn registry_items() -> Vec<Item> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let mut out = Vec::new();
    let sources = [
        ("HKCU", HKEY_CURRENT_USER, RUN, "Run", false),
        ("HKLM", HKEY_LOCAL_MACHINE, RUN, "Run", true),
        ("HKLM", HKEY_LOCAL_MACHINE, RUN32, "Run32", true),
    ];
    for (hive_name, hive, path, approved_name, all) in sources {
        let root = RegKey::predef(hive);
        let Ok(key) = root.open_subkey(path) else {
            continue;
        };
        let approved = root
            .open_subkey(format!("{APPROVED}\\{approved_name}"))
            .ok();
        for (name, _) in key.enum_values().flatten() {
            let Ok(command) = key.get_value::<String, _>(&name) else {
                continue;
            };
            let bytes = approved
                .as_ref()
                .and_then(|a| a.get_raw_value(&name).ok())
                .map(|v| v.bytes);
            let exe = exe_of(&command);
            out.push(Item {
                id: format!("run|{hive_name}|{approved_name}|{name}"),
                name: name.clone(),
                missing: missing(&exe),
                exe,
                command,
                kind: "run".into(),
                in_settings: true,
                all_users: all,
                enabled: approved_enabled(bytes.as_deref()),
                can_change: true,
                location: if all {
                    "For everyone on this PC".into()
                } else {
                    "Just for you".into()
                },
            });
        }
    }
    for (hive, all) in [(HKEY_CURRENT_USER, false), (HKEY_LOCAL_MACHINE, true)] {
        let Ok(key) = RegKey::predef(hive).open_subkey(POLICY_RUN) else {
            continue;
        };
        for (name, _) in key.enum_values().flatten() {
            let Ok(command) = key.get_value::<String, _>(&name) else {
                continue;
            };
            let exe = exe_of(&command);
            out.push(Item {
                id: format!("policy|{name}"),
                name,
                missing: missing(&exe),
                exe,
                command,
                kind: "policy".into(),
                in_settings: false,
                all_users: all,
                enabled: true,
                can_change: false,
                location: "Set by a policy (only whoever set it can change it)".into(),
            });
        }
    }
    out
}

#[cfg(windows)]
fn startup_folders() -> Vec<(&'static str, PathBuf, bool)> {
    let mut v = Vec::new();
    if let Some(a) = std::env::var_os("APPDATA") {
        v.push((
            "user",
            PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
            false,
        ));
    }
    if let Some(p) = std::env::var_os("ProgramData") {
        v.push((
            "common",
            PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs\StartUp"),
            true,
        ));
    }
    v
}

#[cfg(windows)]
fn folder_items() -> Vec<Item> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let mut out = Vec::new();
    for (which, dir, all) in startup_folders() {
        let hive = if all {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        };
        let approved = RegKey::predef(hive)
            .open_subkey(format!("{APPROVED}\\StartupFolder"))
            .ok();
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let bytes = approved
                .as_ref()
                .and_then(|a| a.get_raw_value(&file).ok())
                .map(|v| v.bytes);
            let full = e.path().display().to_string();
            let name = file
                .rsplit_once('.')
                .map_or(file.clone(), |(s, _)| s.to_string());
            out.push(Item {
                id: format!("folder|{which}|{file}"),
                name,
                exe: Some(full.to_lowercase()),
                command: full,
                kind: "folder".into(),
                in_settings: true,
                all_users: all,
                enabled: approved_enabled(bytes.as_deref()),
                can_change: true,
                location: if all {
                    "For everyone on this PC".into()
                } else {
                    "Just for you".into()
                },
                missing: false,
            });
        }
    }
    out
}

/// Turn one entry on or off. The entry must be in the current list, so the
/// window can only change real entries. Returns the updated entry.
/// One entry by id. Sign-in entries and Startup-folder files are read straight
/// from the registry and the folders (instant); only tasks and services need
/// the slow PowerShell listing.
fn find(state_dir: &Path, id: &str) -> Option<Item> {
    #[cfg(windows)]
    if id.starts_with("run|") || id.starts_with("folder|") {
        return registry_items()
            .into_iter()
            .chain(folder_items())
            .find(|i| i.id == id);
    }
    list(state_dir).into_iter().find(|i| i.id == id)
}

pub fn set(state_dir: &Path, id: &str, enabled: bool) -> Result<Item, String> {
    let item = find(state_dir, id).ok_or("That startup entry isn't there any more.")?;
    if !item.can_change {
        return Err("A policy set this one, so only whoever set the policy can change it.".into());
    }
    if item.all_users && !crate::system::elevated() {
        return Err(
            "This one starts for everyone on this PC, so changing it needs administrator rights."
                .into(),
        );
    }
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
        use winreg::{RegKey, RegValue};
        let parts: Vec<&str> = id.splitn(4, '|').collect();
        match parts.as_slice() {
            ["run", hive, approved, name] => {
                let hive = if *hive == "HKLM" {
                    HKEY_LOCAL_MACHINE
                } else {
                    HKEY_CURRENT_USER
                };
                let (key, _) = RegKey::predef(hive)
                    .create_subkey(format!("{APPROVED}\\{approved}"))
                    .map_err(|e| e.to_string())?;
                key.set_raw_value(
                    name,
                    &RegValue {
                        vtype: winreg::enums::RegType::REG_BINARY,
                        bytes: approved_bytes(enabled, filetime_now()).into(),
                    },
                )
                .map_err(|e| e.to_string())?;
            }
            ["folder", which, file] => {
                let hive = if *which == "common" {
                    HKEY_LOCAL_MACHINE
                } else {
                    HKEY_CURRENT_USER
                };
                let (key, _) = RegKey::predef(hive)
                    .create_subkey(format!("{APPROVED}\\StartupFolder"))
                    .map_err(|e| e.to_string())?;
                key.set_raw_value(
                    file,
                    &RegValue {
                        vtype: winreg::enums::RegType::REG_BINARY,
                        bytes: approved_bytes(enabled, filetime_now()).into(),
                    },
                )
                .map_err(|e| e.to_string())?;
            }
            ["task", path, name] => {
                let verb = if enabled { "Enable" } else { "Disable" };
                crate::system::powershell(&format!(
                    "$ErrorActionPreference='Stop'\n$null = {verb}-ScheduledTask -TaskPath {} -TaskName {}",
                    ps_quote(path),
                    ps_quote(name)
                ))
                .map_err(|e| format!("Windows didn't change the task: {e}"))?;
            }
            ["service", name] => {
                let mut rem = remembered(state_dir);
                let start = if enabled {
                    rem.services
                        .get(*name)
                        .cloned()
                        .unwrap_or_else(|| "auto".into())
                } else {
                    // Remember how it started, to put it back the same way.
                    let before = if item.location.contains("shortly") {
                        "delayed-auto"
                    } else {
                        "auto"
                    };
                    rem.services.insert(name.to_string(), before.into());
                    "demand".into()
                };
                let out = std::process::Command::new("sc.exe")
                    .args(["config", name, "start=", &start])
                    .output()
                    .map_err(|e| e.to_string())?;
                if !out.status.success() {
                    return Err(format!(
                        "Windows didn't change the service: {}",
                        String::from_utf8_lossy(&out.stdout).trim()
                    ));
                }
                if enabled {
                    rem.services.remove(*name);
                }
                remember(state_dir, &rem)?;
            }
            _ => return Err("Unknown startup entry.".into()),
        }
        let _ = KEY_SET_VALUE;
    }
    // Tasks and services are known to have changed (the commands above
    // report failure), so don't list everything again just to say so.
    if id.starts_with("task|") || id.starts_with("service|") {
        return Ok(Item { enabled, ..item });
    }
    find(state_dir, id).ok_or_else(|| "Changed, but the entry didn't show up again.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_approved_bytes_match_windows() {
        assert!(approved_enabled(None), "no record means on");
        assert!(approved_enabled(Some(&[2, 0, 0, 0])));
        assert!(approved_enabled(Some(&[6, 0, 0, 0])));
        assert!(!approved_enabled(Some(&[3, 0, 0, 0])));
        assert!(!approved_enabled(Some(&[7, 0, 0, 0])));
        let off = approved_bytes(false, 0x0102_0304_0506_0708);
        assert_eq!(off.len(), 12);
        assert!(!approved_enabled(Some(&off)));
        assert_eq!(&off[4..], &0x0102_0304_0506_0708u64.to_le_bytes());
        assert!(approved_enabled(Some(&approved_bytes(true, 5))));
    }

    #[test]
    fn programs_are_read_from_commands() {
        assert_eq!(
            exe_of(r#""C:\Program Files\Spotify\Spotify.exe" --autostart"#).as_deref(),
            Some(r"c:\program files\spotify\spotify.exe")
        );
        assert_eq!(
            exe_of(r"C:\Tools\agent.exe -silent").as_deref(),
            Some(r"c:\tools\agent.exe")
        );
        assert_eq!(exe_of("").as_deref(), None);
        std::env::set_var("BEGONE_TEST_DIR", r"C:\Apps");
        assert_eq!(
            exe_of(r"%BEGONE_TEST_DIR%\x.exe /min").as_deref(),
            Some(r"c:\apps\x.exe")
        );
        assert_eq!(expand_env("100% sure"), "100% sure");
    }
}
