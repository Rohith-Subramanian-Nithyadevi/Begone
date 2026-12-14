//! Can Begone move this, and if not, why not?
//!
//! Three things stop a move on Windows:
//! * Windows owns it. Folders owned by TrustedInstaller are Windows' own files;
//!   Begone never offers them, even to an administrator.
//! * It needs administrator rights. Folders owned by SYSTEM or the
//!   Administrators group, or whose permissions deny this user, can only be moved
//!   by Begone running as administrator.
//! * Something has it open. Windows won't move a file another program is using.
//!   The Restart Manager (the same service installers use to say "close these
//!   apps first") names the programs.
//!
//! The check opens the item for delete access without deleting anything, and
//! reads its owner. It takes well under a millisecond per item.

use serde::Serialize;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    /// Begone can move it with the rights it has now.
    Ok,
    /// Begone needs to run as administrator to move it.
    Admin,
    /// Part of Windows: never offered.
    Protected,
}

/// Why a move or delete failed, in plain words.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Why {
    /// inUse, admin, protected, gone or other.
    pub kind: &'static str,
    pub text: String,
    /// Programs that have it open, when that's the reason.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
}

const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
const SYSTEM: &str = "S-1-5-18";
const ADMINISTRATORS: &str = "S-1-5-32-544";

/// What stands between Begone and moving `path`, with its current rights.
pub fn check(path: &Path) -> Access {
    #[cfg(windows)]
    {
        let owner = win::owner(path);
        if owner.as_deref() == Some(TRUSTED_INSTALLER) {
            return Access::Protected;
        }
        let elevated = crate::system::elevated();
        if !win::can_delete(path) {
            return if elevated {
                Access::Protected
            } else {
                Access::Admin
            };
        }
        if !elevated && matches!(owner.as_deref(), Some(SYSTEM) | Some(ADMINISTRATORS)) {
            // Often the folder opens for delete but files inside don't.
            if !win::children_deletable(path) {
                return Access::Admin;
            }
        }
        Access::Ok
    }
    #[cfg(not(windows))]
    {
        let _ = (path, TRUSTED_INSTALLER, SYSTEM, ADMINISTRATORS);
        Access::Ok
    }
}

/// Turn the error a move or delete gave into a reason the user can act on.
pub fn explain(path: &Path, error: &str) -> Why {
    let lower = error.to_lowercase();
    let in_use = lower.contains("os error 32")
        || lower.contains("os error 33")
        || lower.contains("being used by another process");
    let denied = lower.contains("os error 5)") || lower.contains("access is denied");
    if !path.exists() {
        return Why {
            kind: "gone",
            text: "It's no longer there. Something else removed it.".into(),
            apps: Vec::new(),
        };
    }
    if in_use || denied {
        let apps = using(path);
        if !apps.is_empty() {
            let names = join_names(&apps);
            return Why {
                kind: "inUse",
                text: format!(
                    "{names} {} it open. Close {} and try again.",
                    if apps.len() == 1 { "has" } else { "have" },
                    if apps.len() == 1 { "it" } else { "them" }
                ),
                apps,
            };
        }
        if in_use {
            return Why {
                kind: "inUse",
                text: "A program has a file in it open. Close the app it belongs to and try again."
                    .into(),
                apps,
            };
        }
        return match check(path) {
            Access::Protected => Why {
                kind: "protected",
                text: "Windows protects it, so Begone leaves it alone.".into(),
                apps,
            },
            _ if !elevated() => Why {
                kind: "admin",
                text: "Windows only lets an administrator move it. Restart Begone as administrator to move it.".into(),
                apps,
            },
            _ => Why {
                kind: "protected",
                text: "Windows refused, even with administrator rights. It's probably in use by a service or kept by Windows.".into(),
                apps,
            },
        };
    }
    Why {
        kind: "other",
        text: error.to_string(),
        apps: Vec::new(),
    }
}

fn elevated() -> bool {
    #[cfg(windows)]
    {
        crate::system::elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Programs that have a file under `path` open (at most the first 1,500 files
/// are asked about, which covers any real case).
pub fn using(path: &Path) -> Vec<String> {
    #[cfg(windows)]
    {
        let mut files = Vec::new();
        collect(path, &mut files, 1500);
        win::who_has(&files)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Vec::new()
    }
}

#[cfg(windows)]
fn collect(path: &Path, out: &mut Vec<std::path::PathBuf>, max: usize) {
    let Ok(md) = std::fs::symlink_metadata(path) else {
        return;
    };
    if md.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    if md.file_type().is_symlink() {
        return;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return;
    };
    for e in rd.flatten() {
        if out.len() >= max {
            return;
        }
        collect(&e.path(), out, max);
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::RestartManager::{
        RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
        RM_PROCESS_INFO,
    };

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// The owner's SID as text, like S-1-5-18.
    pub fn owner(path: &Path) -> Option<String> {
        let w = wide(path);
        let mut sid = PSID::default();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `w` is NUL-terminated; the descriptor is freed below.
        let err = unsafe {
            GetNamedSecurityInfoW(
                PCWSTR(w.as_ptr()),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                Some(&mut sid),
                None,
                None,
                None,
                &mut sd,
            )
        };
        if err.is_err() {
            return None;
        }
        let mut text = PWSTR::null();
        // SAFETY: `sid` points into `sd`, which is still alive.
        let out = unsafe { ConvertSidToStringSidW(sid, &mut text) }
            .ok()
            .and_then(|_| unsafe { text.to_string() }.ok());
        // SAFETY: both were allocated by the calls above with LocalAlloc.
        unsafe {
            if !text.is_null() {
                let _ = LocalFree(Some(HLOCAL(text.0.cast())));
            }
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }
        out
    }

    /// Would Windows let this user delete (and so rename) it? Opens it for
    /// delete access and closes it again; nothing is changed.
    pub fn can_delete(path: &Path) -> bool {
        let w = wide(path);
        // SAFETY: `w` is NUL-terminated; the handle is closed at once.
        let h = unsafe {
            CreateFileW(
                PCWSTR(w.as_ptr()),
                DELETE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        };
        match h {
            Ok(h) => {
                // SAFETY: opened just above.
                let _ = unsafe { CloseHandle(h) };
                true
            }
            // Only "access denied" means no; anything else (in use, gone) is
            // reported when the move is tried.
            Err(e) => e.code().0 as u32 != 0x8007_0005,
        }
    }

    /// The first few entries inside a folder can be deleted too.
    pub fn children_deletable(path: &Path) -> bool {
        let Ok(rd) = std::fs::read_dir(path) else {
            return false;
        };
        rd.flatten().take(8).all(|e| can_delete(&e.path()))
    }

    /// Names of the programs that have any of `files` open.
    pub fn who_has(files: &[PathBuf]) -> Vec<String> {
        if files.is_empty() {
            return Vec::new();
        }
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        // SAFETY: `key` has room for the session key and its NUL.
        if unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) }.is_err() {
            return Vec::new();
        }
        let wides: Vec<Vec<u16>> = files.iter().map(|f| wide(f)).collect();
        let names: Vec<PCWSTR> = wides.iter().map(|w| PCWSTR(w.as_ptr())).collect();
        let mut apps = Vec::new();
        // SAFETY: every name is NUL-terminated and outlives the session.
        if unsafe { RmRegisterResources(session, Some(&names), None, None) }.is_ok() {
            let mut needed = 0u32;
            let mut count = 0u32;
            let mut reasons = 0u32;
            // First call: how many.
            let _ = unsafe { RmGetList(session, &mut needed, &mut count, None, &mut reasons) };
            if needed > 0 {
                let mut list = vec![RM_PROCESS_INFO::default(); needed as usize + 4];
                count = list.len() as u32;
                // SAFETY: `list` holds `count` entries.
                let r = unsafe {
                    RmGetList(
                        session,
                        &mut needed,
                        &mut count,
                        Some(list.as_mut_ptr()),
                        &mut reasons,
                    )
                };
                if r.is_ok() {
                    for p in list.iter().take(count as usize) {
                        let len = p.strAppName.iter().position(|&c| c == 0).unwrap_or(256);
                        let name = String::from_utf16_lossy(&p.strAppName[..len]);
                        if !name.is_empty() && !apps.contains(&name) {
                            apps.push(name);
                        }
                    }
                }
            }
        }
        // SAFETY: started above.
        let _ = unsafe { RmEndSession(session) };
        apps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_naturally() {
        assert_eq!(join_names(&["Steam".into()]), "Steam");
        assert_eq!(
            join_names(&["Steam".into(), "Discord".into()]),
            "Steam and Discord"
        );
        assert_eq!(
            join_names(&["A".into(), "B".into(), "C".into()]),
            "A, B and C"
        );
    }

    #[test]
    fn missing_items_say_so() {
        let w = explain(
            Path::new("/no/such/place/begone"),
            "Access is denied. (os error 5)",
        );
        assert_eq!(w.kind, "gone");
    }

    #[test]
    fn other_errors_pass_through() {
        let dir = std::env::temp_dir();
        let w = explain(&dir, "disk full");
        assert_eq!(w.kind, "other");
        assert_eq!(w.text, "disk full");
    }
}
