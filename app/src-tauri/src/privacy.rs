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
    /// The app's Start menu id, for its icon (Store apps).
    pub app_id: Option<String>,
    /// The program is no longer on this PC (desktop apps).
    pub gone: bool,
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

/// The name people know an app by: what Start, its package or its own file
/// calls it, or a readable form of its key. Kept, because reading it opens
/// the program's file.
#[cfg(windows)]
fn known_name(id: &str, desktop: bool) -> (String, Option<String>) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static FILES: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
    if !desktop {
        // Parts of Windows that have no name of their own.
        let low = id.to_lowercase();
        if low.starts_with("windows.immersivecontrolpanel_") {
            return ("Windows Settings".into(), None);
        }
        if low.starts_with("microsoftwindows.client.") {
            return ("Windows itself".into(), None);
        }
        if let Some(a) = crate::search::store_app(id) {
            return (a.name, Some(a.id));
        }
    }
    let mut files = FILES.lock().unwrap();
    let name = files
        .get_or_insert_with(HashMap::new)
        .entry(id.to_string())
        .or_insert_with(|| {
            if desktop {
                file_description(&id.replace('#', "\\"))
            } else {
                package_name(id)
            }
        })
        .clone();
    (name.unwrap_or_else(|| display_name(id, desktop)), None)
}

/// What a program's file says it is ("Microsoft Edge" for msedge.exe).
#[cfg(windows)]
fn file_description(path: &str) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    let file = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |what: &str| -> Option<(*const u16, usize)> {
            let what = HSTRING::from(what);
            let mut at = std::ptr::null_mut();
            let mut len = 0u32;
            VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(what.as_ptr()),
                &mut at,
                &mut len,
            )
            .as_bool()
            .then_some((at as *const u16, len as usize))
            .filter(|(p, n)| !p.is_null() && *n > 0)
        };
        // The first language the file has text in: two 16-bit numbers.
        let (lang, bytes) = query("\\VarFileInfo\\Translation")?;
        if bytes < 4 {
            return None;
        }
        let (l, c) = (lang.read_unaligned(), lang.add(1).read_unaligned());
        let (text, n) = query(&format!(
            "\\StringFileInfo\\{l:04x}{c:04x}\\FileDescription"
        ))?;
        let text: Vec<u16> = (0..n).map(|i| text.add(i).read_unaligned()).collect();
        clean_name(&String::from_utf16_lossy(&text))
    }
}

/// What a Store package calls itself, for apps that aren't in Start.
#[cfg(windows)]
fn package_name(family: &str) -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    let (name, publisher) = family.rsplit_once('_')?;
    let list = winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages")
        .ok()?;
    let (first, last) = (
        format!("{}_", name.to_lowercase()),
        format!("_{}", publisher.to_lowercase()),
    );
    let full = list.enum_keys().flatten().find(|k| {
        let k = k.to_lowercase();
        k.starts_with(&first) && k.ends_with(&last)
    })?;
    let text: String = list.open_subkey(full).ok()?.get_value("DisplayName").ok()?;
    if !text.starts_with("@{") {
        return clean_name(&text);
    }
    let mut out = [0u16; 256];
    unsafe {
        windows::Win32::UI::Shell::SHLoadIndirectString(
            &windows::core::HSTRING::from(text),
            &mut out,
            None,
        )
        .ok()?;
    }
    clean_name(&String::from_utf16_lossy(&out))
}

/// A name without what follows its end, or none when there's nothing to show.
#[cfg(any(windows, test))]
fn clean_name(s: &str) -> Option<String> {
    let s = s.split('\0').next().unwrap_or("").trim();
    (!s.is_empty() && s.chars().count() <= 60 && !s.starts_with("ms-resource"))
        .then(|| s.to_string())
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
        let (name, app_id) = known_name(kid, desktop);
        let path = desktop.then(|| kid.replace('#', "\\"));
        AppAccess {
            id: kid.to_string(),
            name,
            app_id,
            gone: path
                .as_ref()
                .is_some_and(|p| !std::path::Path::new(p).exists()),
            path,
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
    fn names_end_where_their_text_does() {
        assert_eq!(
            clean_name("Microsoft Edge\0\0junk").as_deref(),
            Some("Microsoft Edge")
        );
        assert_eq!(clean_name("  \0"), None);
        assert_eq!(clean_name("ms-resource:AppName"), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_program_says_what_it_is() {
        let dir = std::env::var("SystemRoot").unwrap();
        let name = file_description(&format!(r"{dir}\explorer.exe"));
        assert!(name.is_some_and(|n| n.contains("Explorer")));
        assert_eq!(file_description(r"C:\no such\file.exe"), None);
    }

    #[test]
    fn deny_blocks_and_anything_else_allows() {
        assert!(value_allows(None));
        assert!(value_allows(Some("Allow")));
        assert!(!value_allows(Some("Deny")));
    }
}
