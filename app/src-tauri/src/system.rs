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
        // The new copy waits for this one to close before it starts, since
        // only one Begone runs at a time.
        let args = format!("--wait-for {}", std::process::id());
        // SAFETY: valid strings for the duration of the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                &HSTRING::from(exe.as_os_str()),
                &HSTRING::from(args),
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
pub fn open_settings_page(uri: &str) -> Result<(), String> {
    if !uri.starts_with("ms-settings:") {
        return Err("not a Settings page".into());
    }
    #[cfg(windows)]
    {
        Command::new("explorer.exe")
            .arg(uri)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Settings pages are only available on Windows.".into())
    }
}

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

/// Run a PowerShell script (passed on standard input, so nothing in it needs
/// quoting for a command line) and return what it printed. No console window.
pub fn powershell(script: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;
        let mut child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "-",
            ])
            .creation_flags(0x0800_0000)
            // Started from PowerShell 7, the inherited module path points at
            // PowerShell 7's own modules, which Windows PowerShell can't load
            // (Get-FileHash, Expand-Archive and others go missing).
            .env_remove("PSModulePath")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Couldn't start PowerShell: {e}"))?;
        {
            let mut stdin = child.stdin.take().ok_or("no stdin")?;
            let full = format!(
                "$ProgressPreference='SilentlyContinue'\n[Console]::OutputEncoding=[Text.Encoding]::UTF8\n{script}\n"
            );
            stdin
                .write_all(full.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if out.status.success() {
            Ok(stdout)
        } else {
            let err = String::from_utf8_lossy(&out.stderr);
            let first = err
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("PowerShell stopped with an error.");
            Err(first.trim_start_matches("Exception: ").to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = script;
        Err("This is a Windows feature.".into())
    }
}

/// Start a program the user picked again (after ending it). Only `.exe` files.
pub fn start_program(path: &Path) -> Result<(), String> {
    let is_exe = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_exe || !path.is_file() {
        return Err(format!(
            "{} can't be started again from here.",
            path.display()
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS: the program doesn't belong to Begone's window.
        Command::new(path)
            .creation_flags(0x0000_0008)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Starting programs is a Windows feature.".into())
    }
}

/// Open a file or folder the way double-clicking it in File Explorer would.
pub fn open_path(path: &Path) -> Result<(), String> {
    std::fs::symlink_metadata(path)
        .map_err(|_| format!("{} isn't there any more.", path.display()))?;
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        // SAFETY: valid strings for the duration of the call.
        let r = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(path.as_os_str()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        if r.0 as isize > 32 {
            Ok(())
        } else {
            Err(format!("Windows couldn't open {}.", path.display()))
        }
    }
    #[cfg(not(windows))]
    {
        Err("Opening files is a Windows feature.".into())
    }
}

/// Open a Start menu app by its app ID (works for Store apps too).
pub fn open_app(id: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new("explorer.exe")
            .arg(format!("shell:AppsFolder\\{id}"))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = id;
        Err("Opening apps is a Windows feature.".into())
    }
}

/// Begone was installed from its MSIX package (it has a package identity).
pub fn packaged() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
        use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        let mut len = 0u32;
        // SAFETY: asking for the length only.
        let r = unsafe { GetCurrentPackageFullName(&mut len, None) };
        r == ERROR_INSUFFICIENT_BUFFER
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Wait up to `secs` for another process to exit.
pub fn wait_for_exit(pid: u32, secs: u32) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        // SAFETY: handle closed below.
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(h, secs * 1000);
                let _ = CloseHandle(h);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (pid, secs);
}

/// Let a copy of Begone started without administrator rights reach this one
/// when this one has them (Windows blocks that message by default).
pub fn accept_messages_from_lower_rights() {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            ChangeWindowMessageFilter, MSGFLT_ADD, WM_COPYDATA,
        };
        // SAFETY: plain call.
        let _ = unsafe { ChangeWindowMessageFilter(WM_COPYDATA, MSGFLT_ADD) };
    }
}

/// Read part of the screen (physical pixels, clipped to the screens) as
/// top-down BGRA rows. Returns the rectangle actually read and its pixels.
#[allow(clippy::type_complexity)]
pub fn screen_pixels(
    rect: (i32, i32, i32, i32),
) -> Result<((i32, i32, i32, i32), Vec<u8>), String> {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
            GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
            DIB_RGB_COLORS, SRCCOPY,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
        };
        // SAFETY: GDI calls on handles made and released here.
        unsafe {
            let (vx, vy) = (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
            );
            let (vw, vh) = (
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            );
            let x = rect.0.max(vx);
            let y = rect.1.max(vy);
            let w = (rect.0 + rect.2).min(vx + vw) - x;
            let h = (rect.1 + rect.3).min(vy + vh) - y;
            if w <= 0 || h <= 0 {
                return Err("the area is off screen".into());
            }
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp.into());
            let copied = BitBlt(mem, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let rows = GetDIBits(
                mem,
                bmp,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            copied.map_err(|e| e.to_string())?;
            if rows == 0 {
                return Err("couldn't read the pixels".into());
            }
            Ok(((x, y, w, h), pixels))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = rect;
        Err("Screen pictures are a Windows feature.".into())
    }
}

/// A BMP file for top-down rows of 4 bytes (BGRA) or 3 bytes (BGR) a pixel.
/// Rows of 3 bytes are padded to 4-byte lines, as BMP wants.
pub fn bmp_bytes(w: i32, h: i32, bytes_per_pixel: u16, pixels: &[u8]) -> Vec<u8> {
    let line = (w as usize * bytes_per_pixel as usize).div_ceil(4) * 4;
    let body = line * h as usize;
    let mut file = Vec::with_capacity(54 + body);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&(54 + body as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    file.extend_from_slice(&54u32.to_le_bytes());
    file.extend_from_slice(&40u32.to_le_bytes());
    file.extend_from_slice(&w.to_le_bytes());
    file.extend_from_slice(&(-h).to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&(bytes_per_pixel * 8).to_le_bytes());
    file.extend_from_slice(&[0u8; 24]);
    let row = w as usize * bytes_per_pixel as usize;
    for r in 0..h as usize {
        file.extend_from_slice(&pixels[r * row..(r + 1) * row]);
        file.extend(std::iter::repeat_n(0u8, line - row));
    }
    file
}

/// Copy part of the screen (physical pixels) to a 32-bit BMP file.
pub fn screen_bmp(rect: (i32, i32, i32, i32), path: &Path) -> Result<(), String> {
    let ((_, _, w, h), pixels) = screen_pixels(rect)?;
    std::fs::write(path, bmp_bytes(w, h, 4, &pixels)).map_err(|e| e.to_string())
}
