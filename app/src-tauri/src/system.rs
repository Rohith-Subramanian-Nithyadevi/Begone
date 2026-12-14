//! Small pieces of Windows: drives, administrator rights, File Explorer.

use serde::Serialize;
use std::path::Path;
#[cfg(windows)]
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    /// `C:\`
    pub root: String,
    /// The volume's name, like "Windows" or "Games". May be empty.
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
    /// The drive Windows runs from.
    pub system: bool,
}

/// Total and free bytes of the volume that holds `path`.
pub fn space_of(path: &Path) -> Option<(u64, u64)> {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: plain call with out-pointers to locals.
        unsafe {
            GetDiskFreeSpaceExW(
                &HSTRING::from(path.as_os_str()),
                Some(&mut free),
                Some(&mut total),
                None,
            )
            .ok()?;
        }
        Some((total, free))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

pub fn drives() -> Vec<Drive> {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::{
            GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        };
        const DRIVE_REMOVABLE: u32 = 2;
        const DRIVE_FIXED: u32 = 3;
        let system = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".into())
            .to_uppercase();
        // SAFETY: no arguments.
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = char::from(b'A' + i as u8);
            let root = format!("{letter}:\\");
            let wide = HSTRING::from(root.as_str());
            // SAFETY: valid, NUL-terminated root path.
            let kind = unsafe { GetDriveTypeW(&wide) };
            if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
                continue;
            }
            let Some((total, free)) = space_of(Path::new(&root)) else {
                continue;
            };
            let mut name = [0u16; 261];
            // SAFETY: buffer is ours and sized as passed.
            let label =
                unsafe { GetVolumeInformationW(&wide, Some(&mut name), None, None, None, None) }
                    .ok()
                    .map(|_| {
                        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                        String::from_utf16_lossy(&name[..end])
                    })
                    .unwrap_or_default();
            out.push(Drive {
                system: format!("{letter}:") == system,
                root,
                label,
                total,
                free,
                removable: kind == DRIVE_REMOVABLE,
            });
        }
        out
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Is this app running with administrator rights?
pub fn elevated() -> bool {
    #[cfg(windows)]
    {
        // SAFETY: no arguments.
        unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Start this app again with administrator rights. Windows asks the user first;
/// returns an error if they say no.
pub fn relaunch_elevated() -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // SAFETY: valid strings for the duration of the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                &HSTRING::from(exe.as_os_str()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(
                "Windows didn't give Begone administrator rights, so it keeps running as it is."
                    .into(),
            )
        }
    }
    #[cfg(not(windows))]
    {
        Err("Administrator rights are a Windows feature.".into())
    }
}

/// Open a folder in File Explorer, or show a file selected in its folder.
pub fn open_in_explorer(path: &Path) -> Result<(), String> {
    let md = std::fs::symlink_metadata(path)
        .map_err(|_| format!("{} isn't there any more.", path.display()))?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own command line: the path must be quoted as one
        // piece, so it is passed raw. Windows paths can't contain quotes.
        let shown = path.display().to_string();
        if shown.contains('"') {
            return Err("That path can't be opened.".into());
        }
        let arg = if md.is_dir() {
            format!("\"{shown}\"")
        } else {
            format!("/select,\"{shown}\"")
        };
        Command::new("explorer.exe")
            .raw_arg(arg)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = md;
        Err("File Explorer is only available on Windows.".into())
    }
}

/// Settings > Apps > Installed apps, where uninstallers run properly.
pub fn open_apps_settings() -> Result<(), String> {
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
