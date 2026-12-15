//! Privacy: which apps used the microphone, camera or location, and when,
//! with a switch for each.
//!
//! Windows records this itself (Settings > Privacy & security > Microphone /
//! Camera / Location, "Recent activity") in the capability access store in the registry:
//! one key per app, with when it last started and stopped using the device. A
//! stop time of zero means it's using it right now.
//!
//! What Windows lets anyone change, and so what Begone changes:
//!
//! * **Store apps:** allowed or blocked one by one.
//! * **Desktop apps** (most programs you install): Windows has one switch for
//!   all of them together, not one per app. Begone shows each app and its last
//!   use, and offers that shared switch, and ending an app that's using the
//!   device right now.
//! * **Everything:** the device's own switch ("Microphone access" / "Camera
//!   access" / "Location services"), which blocks it for every app.
//!
//! These are the same settings Windows' Settings app changes, so every change
//! can be flipped back there or here.

use serde::Serialize;

const STORE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppAccess {
    /// Registry key name: a Store package family name, or a program path with
    /// `#` for `\` (desktop apps).
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub desktop: bool,
    pub allowed: bool,
    pub in_use: bool,
    /// Unix seconds.
    pub last_start: Option<u64>,
    pub last_stop: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    /// microphone, webcam or location
    pub id: &'static str,
    pub name: &'static str,
    /// The device switch for this account.
    pub allowed: bool,
    /// Off for the whole PC (set by an administrator or policy).
    pub machine_blocked: bool,
    /// The shared switch for desktop apps.
    pub desktop_allowed: bool,
    pub apps: Vec<AppAccess>,
}

pub fn value_allows(v: Option<&str>) -> bool {
    !matches!(v, Some(s) if s.eq_ignore_ascii_case("deny"))
}

/// A readable name for an app key.
pub fn display_name(id: &str, desktop: bool) -> String {
    if desktop {
        let path = id.replace('#', "\\");
        let file = path.rsplit('\\').next().unwrap_or(&path);
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        let mut c = stem.chars();
        return match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => path,
        };
    }
    // Microsoft.WindowsCamera_8wekyb3d8bbwe -> Windows Camera
    let family = id.split('_').next().unwrap_or(id);
    let last = family.rsplit('.').next().unwrap_or(family);
    let mut out = String::new();
    let mut prev = ' ';
    for ch in last.chars() {
        if ch.is_uppercase() && prev.is_lowercase() {
            out.push(' ');
        }
        out.push(ch);
        prev = ch;
    }
    out
}

pub fn devices() -> Vec<Device> {
    #[allow(unused_mut)]
    let mut out = Vec::new();
    for (id, name) in [
        ("microphone", "Microphone"),
        ("webcam", "Camera"),
        ("location", "Location"),
    ] {
        #[cfg(windows)]
        out.push(read_device(id, name));
        #[cfg(not(windows))]
        let _ = (id, name, STORE);
    }
    out
}

#[cfg(windows)]
fn read_device(id: &'static str, name: &'static str) -> Device {
    use crate::memory::filetime_to_unix;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let user = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!("{STORE}\\{id}"))
        .ok();
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!("{STORE}\\{id}"))
        .ok();
    let get = |k: &Option<RegKey>, sub: &str| -> Option<String> {
        let k = k.as_ref()?;
        if sub.is_empty() {
            k.get_value::<String, _>("Value").ok()
        } else {
            k.open_subkey(sub)
                .ok()?
                .get_value::<String, _>("Value")
                .ok()
        }
    };
    let mut apps = Vec::new();
    let read_app = |key: &RegKey, kid: &str, desktop: bool| -> AppAccess {
        let t = |n: &str| key.get_value::<u64, _>(n).ok().and_then(filetime_to_unix);
        let start = t("LastUsedTimeStart");
        let stop = t("LastUsedTimeStop");
        let raw_stop = key.get_value::<u64, _>("LastUsedTimeStop").unwrap_or(1);
        AppAccess {
            id: kid.to_string(),
            name: display_name(kid, desktop),
            path: desktop.then(|| kid.replace('#', "\\")),
            desktop,
            allowed: value_allows(key.get_value::<String, _>("Value").ok().as_deref()),
            in_use: start.is_some() && raw_stop == 0,
            last_start: start,
            last_stop: stop,
        }
    };
    if let Some(u) = user.as_ref() {
        for kid in u.enum_keys().flatten() {
            if kid == "NonPackaged" {
                if let Ok(np) = u.open_subkey("NonPackaged") {
                    for d in np.enum_keys().flatten() {
                        if let Ok(k) = np.open_subkey(&d) {
                            apps.push(read_app(&k, &d, true));
                        }
                    }
                }
            } else if let Ok(k) = u.open_subkey(&kid) {
                apps.push(read_app(&k, &kid, false));
            }
        }
    }
    apps.sort_by(|a, b| {
        b.in_use
            .cmp(&a.in_use)
            .then(b.last_start.cmp(&a.last_start))
    });
    Device {
        id,
        name,
        allowed: value_allows(get(&user, "").as_deref()),
        machine_blocked: !value_allows(get(&machine, "").as_deref()),
        desktop_allowed: value_allows(get(&user, "NonPackaged").as_deref()),
        apps,
    }
}

/// What to switch: the whole device, desktop apps together, or one Store app.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Switch {
    pub device: String,
    /// "device", "desktop", or a Store app's id.
    pub target: String,
    pub allow: bool,
}

pub fn set(s: &Switch) -> Result<Vec<Device>, String> {
    if !matches!(s.device.as_str(), "microphone" | "webcam" | "location") {
        return Err("Unknown device.".into());
    }
    let current = devices();
    let dev = current
        .iter()
        .find(|d| d.id == s.device)
        .ok_or("Unknown device.")?;
    let sub = match s.target.as_str() {
        "device" => String::new(),
        "desktop" => "NonPackaged".to_string(),
        app => {
            let found = dev.apps.iter().find(|a| a.id == app && !a.desktop);
            if found.is_none() {
                return Err("Windows only lets desktop apps be switched all together.".into());
            }
            app.to_string()
        }
    };
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let path = if sub.is_empty() {
            format!("{STORE}\\{}", s.device)
        } else {
            format!("{STORE}\\{}\\{sub}", s.device)
        };
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(path)
            .map_err(|e| e.to_string())?;
        key.set_value("Value", &if s.allow { "Allow" } else { "Deny" })
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    let _ = sub;
    Ok(devices())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_readable() {
        assert_eq!(
            display_name("Microsoft.WindowsCamera_8wekyb3d8bbwe", false),
            "Windows Camera"
        );
        assert_eq!(
            display_name("C:#Program Files#Zoom#bin#Zoom.exe", true),
            "Zoom"
        );
        assert_eq!(
            display_name("C:#Users#r#AppData#Local#Discord#app-1.0#discord.exe", true),
            "Discord"
        );
    }

    #[test]
    fn deny_blocks_and_anything_else_allows() {
        assert!(value_allows(None));
        assert!(value_allows(Some("Allow")));
        assert!(!value_allows(Some("Deny")));
    }
}
