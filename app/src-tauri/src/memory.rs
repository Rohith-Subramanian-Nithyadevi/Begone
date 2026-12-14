//! Memory: what is using RAM right now, grouped by app, and which apps sit in
//! memory without being used.
//!
//! One snapshot takes a few milliseconds: the process list comes from a
//! ToolHelp snapshot, memory from each process's counters (the private working
//! set, the same number Task Manager shows), and "has a window" from one pass
//! over the top-level windows. CPU use is the change in CPU time since the
//! previous snapshot.
//!
//! "Used lately" comes from Windows' own record of programs the user started
//! and kept in focus (UserAssist, in the user's registry): how often it was
//! started, how long it had focus, and when it last ran. An app that runs with
//! no window, that the user hasn't started or focused in weeks, is flagged.

use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub runs: u32,
    pub focus_count: u32,
    pub focus_ms: u64,
    /// Unix seconds the user last started it, if Windows recorded it.
    pub last_run: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMem {
    /// Lower-case path of the program, or its name when the path can't be read.
    pub key: String,
    pub name: String,
    pub path: Option<String>,
    pub pids: Vec<u32>,
    /// Private working set: RAM only this app is using.
    pub bytes: u64,
    /// CPU use since the last snapshot, as a percent of the whole machine.
    pub cpu: f32,
    pub windows: u32,
    /// app (has a window), background (no window), windows (part of Windows)
    pub group: &'static str,
    pub usage: Option<Usage>,
    /// Plain-language reason it looks unneeded, if it does.
    pub flag: Option<String>,
    /// Begone won't end it (part of Windows, or Begone itself).
    pub protected: bool,
    /// Begone couldn't read it (another user's or a protected process).
    pub hidden_info: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub total: u64,
    pub available: u64,
    /// Percent of RAM in use, as Windows reports it.
    pub load: u32,
    pub apps: Vec<AppMem>,
    pub processes: u32,
    pub micros: u64,
}

/// Programs that are part of Windows and must never be ended from here.
const CRITICAL: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "winlogon.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "svchost.exe",
    "fontdrvhost.exe",
    "dwm.exe",
    "explorer.exe",
    "sihost.exe",
    "ctfmon.exe",
    "memory compression",
    "secure system",
    "system idle process",
    "audiodg.exe",
    "spoolsv.exe",
    "msmpeng.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "textinputhost.exe",
    "runtimebroker.exe",
    "conhost.exe",
    "taskhostw.exe",
    "dllhost.exe",
    "wudfhost.exe",
];

/// Days without being started before a background app is flagged.
const STALE_DAYS: u64 = 14;
/// Background apps smaller than this aren't worth flagging.
const FLAG_MIN: u64 = 30 * 1024 * 1024;

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Decide whether an app looks unneeded. Pure, so it can be tested.
pub fn judge(group: &str, bytes: u64, cpu: f32, usage: Option<&Usage>, now: u64) -> Option<String> {
    if group != "background" || bytes < FLAG_MIN {
        return None;
    }
    let quiet = cpu < 1.0;
    match usage {
        None => Some(if quiet {
            "Running in the background. Windows has no record of you opening it.".into()
        } else {
            "Working in the background. Windows has no record of you opening it.".into()
        }),
        Some(u) => {
            let days = u.last_run.map(|t| now.saturating_sub(t) / 86_400);
            match days {
                Some(d) if d >= STALE_DAYS => Some(format!(
                    "Running in the background. You last opened it {d} days ago."
                )),
                None if u.focus_count == 0 => {
                    Some("Running in the background. You've never had it open.".into())
                }
                _ => None,
            }
        }
    }
}

struct CpuSample {
    at: Instant,
    times: HashMap<u32, u64>,
}

static LAST_CPU: Mutex<Option<CpuSample>> = Mutex::new(None);

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
        GW_OWNER,
    };

    pub struct Proc {
        pub pid: u32,
        pub name: String,
        pub path: Option<String>,
        pub bytes: u64,
        pub cpu_time: u64,
        pub readable: bool,
        pub parent: u32,
    }

    struct Owned(HANDLE);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: opened by us, closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    pub fn memory_status() -> (u64, u64, u32) {
        let mut m = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `m` is sized and initialised as the call expects.
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            (m.ullTotalPhys, m.ullAvailPhys, m.dwMemoryLoad)
        } else {
            (0, 0, 0)
        }
    }

    pub fn processes() -> Vec<Proc> {
        // SAFETY: snapshot handle wrapped and closed on drop.
        let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return Vec::new();
        };
        let snap = Owned(snap);
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut list = Vec::new();
        // SAFETY: `e` is sized as the call expects.
        let mut ok = unsafe { Process32FirstW(snap.0, &mut e) }.is_ok();
        while ok {
            let len = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            list.push((
                e.th32ProcessID,
                String::from_utf16_lossy(&e.szExeFile[..len]),
                e.th32ParentProcessID,
            ));
            // SAFETY: as above.
            ok = unsafe { Process32NextW(snap.0, &mut e) }.is_ok();
        }
        list.into_iter()
            .filter(|(pid, _, _)| *pid != 0)
            .map(|(pid, name, parent)| read(pid, name, parent))
            .collect()
    }

    fn read(pid: u32, name: String, parent: u32) -> Proc {
        let mut p = Proc {
            pid,
            name,
            path: None,
            bytes: 0,
            cpu_time: 0,
            readable: false,
            parent,
        };
        // SAFETY: handle wrapped and closed on drop.
        let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            return p;
        };
        let h = Owned(h);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: buffer and its length are ours.
        if unsafe {
            QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
        }
        .is_ok()
        {
            p.path = Some(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let mut m = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        // SAFETY: EX2 starts with the plain counters; `cb` tells Windows its size.
        let got = unsafe {
            GetProcessMemoryInfo(
                h.0,
                (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX2).cast::<PROCESS_MEMORY_COUNTERS>(),
                m.cb,
            )
        };
        if got.is_ok() {
            p.readable = true;
            p.bytes = if m.PrivateWorkingSetSize > 0 {
                m.PrivateWorkingSetSize as u64
            } else {
                m.WorkingSetSize as u64
            };
        }
        let (mut c, mut x, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: out-pointers to locals.
        if unsafe { GetProcessTimes(h.0, &mut c, &mut x, &mut k, &mut u) }.is_ok() {
            let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
            p.cpu_time = ft(k) + ft(u);
        }
        p
    }

    /// Number of visible, titled, unowned top-level windows per process.
    pub fn windows_per_pid() -> HashMap<u32, u32> {
        unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
            // SAFETY: lparam is the map passed below, alive for the call.
            let map = unsafe { &mut *(lparam.0 as *mut HashMap<u32, u32>) };
            // SAFETY: plain queries on a window handle Windows gave us.
            unsafe {
                if IsWindowVisible(hwnd).as_bool()
                    && GetWindowTextLengthW(hwnd) > 0
                    && GetWindow(hwnd, GW_OWNER).is_err()
                {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    *map.entry(pid).or_default() += 1;
                }
            }
            true.into()
        }
        let mut map: HashMap<u32, u32> = HashMap::new();
        // SAFETY: the callback only touches `map` while EnumWindows runs.
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut map as *mut _ as isize)) };
        map
    }

    pub fn end(pid: u32) -> Result<(), String> {
        // SAFETY: handle wrapped and closed on drop.
        let h = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.map_err(|e| e.message())?;
        let h = Owned(h);
        // SAFETY: open handle with terminate rights.
        unsafe { TerminateProcess(h.0, 1) }.map_err(|e| e.message())
    }
}

/// UserAssist: what the user started from the Start menu, taskbar or Explorer,
/// keyed by the lower-case program file name. Names are ROT13 in the registry.
pub fn user_assist() -> HashMap<String, Usage> {
    #[allow(unused_mut)]
    let mut out: HashMap<String, Usage> = HashMap::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let base = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
        let Ok(ua) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(base) else {
            return out;
        };
        for guid in ua.enum_keys().flatten() {
            let Ok(count) = ua.open_subkey(format!("{guid}\\Count")) else {
                continue;
            };
            for (name, value) in count.enum_values().flatten() {
                let name: String = name;
                let b = &value.bytes;
                if b.len() < 68 {
                    continue;
                }
                let plain = rot13(&name);
                let Some(file) = plain.rsplit(['\\', '/']).next() else {
                    continue;
                };
                let file = file.to_lowercase();
                if !file.ends_with(".exe") {
                    continue;
                }
                let rd32 = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
                let ft = u64::from_le_bytes(b[60..68].try_into().unwrap());
                let last = filetime_to_unix(ft);
                let u = out.entry(file).or_default();
                u.runs += rd32(4);
                u.focus_count += rd32(8);
                u.focus_ms += u64::from(rd32(12));
                u.last_run = u.last_run.max(last);
            }
        }
    }
    out
}

pub fn filetime_to_unix(ft: u64) -> Option<u64> {
    const EPOCH_DIFF: u64 = 11_644_473_600;
    (ft != 0)
        .then(|| (ft / 10_000_000).saturating_sub(EPOCH_DIFF))
        .filter(|s| *s > 0)
}

pub fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
            _ => c,
        })
        .collect()
}

static USAGE: Mutex<Option<(Instant, HashMap<String, Usage>)>> = Mutex::new(None);

fn usage_map() -> HashMap<String, Usage> {
    let mut g = USAGE.lock().unwrap();
    if let Some((at, map)) = g.as_ref() {
        if at.elapsed().as_secs() < 60 {
            return map.clone();
        }
    }
    let map = user_assist();
    *g = Some((Instant::now(), map.clone()));
    map
}

pub fn snapshot() -> Snapshot {
    #[cfg(windows)]
    {
        let started = Instant::now();
        let (total, available, load) = win::memory_status();
        let procs = win::processes();
        let wins = win::windows_per_pid();
        let usage = usage_map();
        let me = std::process::id();
        let windir = std::env::var("WINDIR")
            .unwrap_or_else(|_| r"C:\Windows".into())
            .to_lowercase();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;

        // CPU since the previous snapshot.
        let mut last = LAST_CPU.lock().unwrap();
        let now = Instant::now();
        let elapsed_100ns = last
            .as_ref()
            .map(|l| now.duration_since(l.at).as_nanos() as f64 / 100.0)
            .unwrap_or(0.0);
        let cpu_of = |pid: u32, t: u64| -> f32 {
            match last.as_ref().and_then(|l| l.times.get(&pid)) {
                Some(prev) if elapsed_100ns > 0.0 && t >= *prev => {
                    ((t - prev) as f64 / elapsed_100ns / cores * 100.0) as f32
                }
                _ => 0.0,
            }
        };

        // Begone's own window runs in child processes (WebView2). Count them
        // as Begone, so they're neither flagged nor offered for ending.
        let ours = own_family(me, &procs);
        let my_key = procs
            .iter()
            .find(|p| p.pid == me)
            .map(|p| p.path.as_deref().unwrap_or(&p.name).to_lowercase());

        let mut groups: HashMap<String, AppMem> = HashMap::new();
        for p in &procs {
            let mine = ours.contains(&p.pid);
            let key = match (&my_key, mine) {
                (Some(k), true) => k.clone(),
                _ => p.path.as_deref().unwrap_or(&p.name).to_lowercase(),
            };
            let file = key.rsplit('\\').next().unwrap_or(&key).to_string();
            let cpu = cpu_of(p.pid, p.cpu_time);
            let windows_part = p
                .path
                .as_deref()
                .map_or(!p.readable, |path| path.to_lowercase().starts_with(&windir));
            let protected = windows_part
                || CRITICAL.contains(&p.name.to_lowercase().as_str())
                || mine
                || p.pid <= 4;
            let g = groups.entry(key.clone()).or_insert_with(|| AppMem {
                key: key.clone(),
                name: pretty_name(&p.name),
                path: p.path.clone(),
                pids: Vec::new(),
                bytes: 0,
                cpu: 0.0,
                windows: 0,
                group: "background",
                usage: usage.get(&file).cloned(),
                flag: None,
                protected,
                hidden_info: !p.readable,
            });
            g.pids.push(p.pid);
            g.bytes += p.bytes;
            g.cpu += cpu;
            g.windows += wins.get(&p.pid).copied().unwrap_or(0);
            g.protected |= protected;
            g.hidden_info &= !p.readable;
            // Begone's helpers (PowerShell, conhost) live in Windows' folder;
            // they don't make Begone part of Windows.
            if windows_part && !mine {
                g.group = "windows";
            }
        }
        *last = Some(CpuSample {
            at: now,
            times: procs.iter().map(|p| (p.pid, p.cpu_time)).collect(),
        });
        drop(last);

        let now_s = now_secs();
        let mut apps: Vec<AppMem> = groups
            .into_values()
            .map(|mut g| {
                if g.group != "windows" && g.windows > 0 {
                    g.group = "app";
                }
                if !g.protected {
                    g.flag = judge(g.group, g.bytes, g.cpu, g.usage.as_ref(), now_s);
                }
                g
            })
            .collect();
        apps.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        Snapshot {
            total,
            available,
            load,
            processes: procs.len() as u32,
            apps,
            micros: started.elapsed().as_micros() as u64,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = &LAST_CPU;
        let _ = usage_map;
        Snapshot {
            total: 0,
            available: 0,
            load: 0,
            apps: Vec::new(),
            processes: 0,
            micros: 0,
        }
    }
}

/// The process `me` and everything it started, however deep.
#[cfg(windows)]
fn own_family(me: u32, procs: &[win::Proc]) -> std::collections::HashSet<u32> {
    let mut family = std::collections::HashSet::from([me]);
    loop {
        let before = family.len();
        for p in procs {
            if p.pid != p.parent && family.contains(&p.parent) {
                family.insert(p.pid);
            }
        }
        if family.len() == before {
            return family;
        }
    }
}

fn pretty_name(exe: &str) -> String {
    let stem = exe
        .strip_suffix(".exe")
        .or_else(|| exe.strip_suffix(".EXE"))
        .unwrap_or(exe);
    let mut c = stem.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => exe.to_string(),
    }
}

/// End every process of an app. Refuses protected ones; the window confirms
/// first. Returns how many were ended.
pub fn end_app(key: &str) -> Result<u32, String> {
    let snap = snapshot();
    let app = snap
        .apps
        .iter()
        .find(|a| a.key == key)
        .ok_or("That app isn't running any more.")?;
    if app.protected {
        return Err(format!(
            "{} is part of Windows or Begone, so Begone won't end it.",
            app.name
        ));
    }
    #[cfg(windows)]
    {
        let mut ended = 0;
        let mut last_err = None;
        for &pid in &app.pids {
            match win::end(pid) {
                Ok(()) => ended += 1,
                Err(e) => last_err = Some(e),
            }
        }
        if ended == 0 {
            return Err(last_err.map_or("Couldn't end it.".into(), |e| {
                format!("Windows didn't let Begone end {}: {e}", app.name)
            }));
        }
        Ok(ended)
    }
    #[cfg(not(windows))]
    {
        Err("Ending apps is a Windows feature.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_only_big_background_apps_not_used_lately() {
        let now = 1_800_000_000;
        let mb = 1024 * 1024;
        let old = Usage {
            runs: 3,
            focus_count: 2,
            focus_ms: 1000,
            last_run: Some(now - 40 * 86_400),
        };
        let recent = Usage {
            last_run: Some(now - 2 * 86_400),
            ..old.clone()
        };
        assert!(judge("background", 200 * mb, 0.0, Some(&old), now)
            .unwrap()
            .contains("40 days"));
        assert!(judge("background", 200 * mb, 0.0, Some(&recent), now).is_none());
        assert!(judge("background", 200 * mb, 0.0, None, now).is_some());
        assert!(
            judge("app", 900 * mb, 0.0, None, now).is_none(),
            "has a window"
        );
        assert!(judge("windows", 900 * mb, 0.0, None, now).is_none());
        assert!(
            judge("background", 5 * mb, 0.0, None, now).is_none(),
            "too small"
        );
    }

    #[test]
    fn user_assist_names_and_times() {
        assert_eq!(rot13("P:\\Hfref"), "C:\\Users");
        assert_eq!(rot13(&rot13("Spotify.exe")), "Spotify.exe");
        // 2026-01-01T00:00:00Z
        assert_eq!(
            filetime_to_unix(134_116_992_000_000_000),
            Some(1_767_225_600)
        );
        assert_eq!(filetime_to_unix(0), None);
        assert_eq!(pretty_name("spotify.exe"), "Spotify");
    }
}
