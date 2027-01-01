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

/// One process of an app.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcMem {
    pub pid: u32,
    /// The program's file name.
    pub name: String,
    pub bytes: u64,
    pub cpu: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppMem {
    /// Lower-case path of the program, or its name when the path can't be read.
    pub key: String,
    pub name: String,
    pub path: Option<String>,
    pub pids: Vec<u32>,
    /// The same processes one by one, biggest first.
    pub procs: Vec<ProcMem>,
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
    /// CPU use smoothed over the last half minute or so, percent of the machine.
    pub cpu_avg: f32,
    /// Plain-language reason it looks like it's draining the battery, if it does.
    pub hog: Option<String>,
    /// Begone put it in efficiency mode.
    pub efficient: bool,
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
    /// Running on battery (None: Windows doesn't know, or no battery).
    pub on_battery: Option<bool>,
    /// Battery charge, percent, when there is a battery.
    pub battery: Option<u8>,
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

/// Sustained CPU (percent of the whole machine) before a background app is
/// called out as working hard.
const HOG_CPU: f32 = 3.0;
/// Snapshots (two seconds apart) before the average counts.
const HOG_SAMPLES: u32 = 4;

/// Decide whether a background app is keeping the processor busy. Pure, so
/// it can be tested.
pub fn judge_hog(group: &str, protected: bool, cpu_avg: f32, samples: u32) -> Option<String> {
    if group != "background" || protected || samples < HOG_SAMPLES || cpu_avg < HOG_CPU {
        return None;
    }
    Some(format!(
        "Keeping the processor busy in the background, about {:.0}% of it on average. That costs battery and makes the fan run.",
        cpu_avg.round().max(1.0)
    ))
}

/// Smoothed CPU per app key: (average, samples).
static CPU_AVG: Mutex<Option<HashMap<String, (f32, u32)>>> = Mutex::new(None);
/// Apps Begone put in efficiency mode, by key.
static EFFICIENT: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn smooth(key: &str, cpu: f32, seen: &mut HashMap<String, (f32, u32)>) -> (f32, u32) {
    let e = seen.entry(key.to_string()).or_insert((cpu, 0));
    e.0 = if e.1 == 0 { cpu } else { e.0 * 0.8 + cpu * 0.2 };
    e.1 = e.1.saturating_add(1);
    *e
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

    /// On battery, and the charge, when Windows knows.
    pub fn power() -> (Option<bool>, Option<u8>) {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut st = SYSTEM_POWER_STATUS::default();
        // SAFETY: out-pointer to a local.
        if unsafe { GetSystemPowerStatus(&mut st) }.is_err() || st.BatteryFlag & 128 != 0 {
            return (None, None);
        }
        let on = match st.ACLineStatus {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        };
        (
            on,
            (st.BatteryLifePercent <= 100).then_some(st.BatteryLifePercent),
        )
    }

    /// Efficiency mode, as Task Manager does it: lowest priority, and Windows
    /// told to run it on efficient cores at low clock speed. Off restores both.
    pub fn efficiency(pid: u32, on: bool) -> Result<(), String> {
        use windows::Win32::System::Threading::{
            ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, IDLE_PRIORITY_CLASS,
            NORMAL_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
            PROCESS_SET_INFORMATION,
        };
        // SAFETY: handle wrapped and closed on drop.
        let h =
            unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }.map_err(|e| e.message())?;
        let h = Owned(h);
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: if on {
                PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            } else {
                0
            },
        };
        // SAFETY: `state` is the struct this class expects, sized below.
        unsafe {
            SetProcessInformation(
                h.0,
                ProcessPowerThrottling,
                (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
                std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
            )
        }
        .map_err(|e| e.message())?;
        // SAFETY: open handle with set-information rights.
        unsafe {
            SetPriorityClass(
                h.0,
                if on {
                    IDLE_PRIORITY_CLASS
                } else {
                    NORMAL_PRIORITY_CLASS
                },
            )
        }
        .map_err(|e| e.message())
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
                procs: Vec::new(),
                bytes: 0,
                cpu: 0.0,
                windows: 0,
                group: "background",
                usage: usage.get(&file).cloned(),
                flag: None,
                protected,
                hidden_info: !p.readable,
                cpu_avg: 0.0,
                hog: None,
                efficient: false,
            });
            g.pids.push(p.pid);
            g.procs.push(ProcMem {
                pid: p.pid,
                name: p.name.clone(),
                bytes: p.bytes,
                cpu,
            });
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
        let mut avg = CPU_AVG.lock().unwrap();
        let seen = avg.get_or_insert_with(HashMap::new);
        // Forget apps that have closed.
        seen.retain(|k, _| groups.contains_key(k));
        let efficient = EFFICIENT.lock().unwrap().clone();
        let mut apps: Vec<AppMem> = groups
            .into_values()
            .map(|mut g| {
                g.procs.sort_by_key(|p| std::cmp::Reverse(p.bytes));
                if g.group != "windows" && g.windows > 0 {
                    g.group = "app";
                }
                if !g.protected {
                    g.flag = judge(g.group, g.bytes, g.cpu, g.usage.as_ref(), now_s);
                }
                let (a, n) = smooth(&g.key, g.cpu, seen);
                g.cpu_avg = a;
                g.efficient = efficient.contains(&g.key);
                if !g.efficient {
                    g.hog = judge_hog(g.group, g.protected, a, n);
                }
                g
            })
            .collect();
        drop(avg);
        let (on_battery, battery) = win::power();
        apps.sort_by_key(|a| std::cmp::Reverse(a.bytes));
        Snapshot {
            total,
            available,
            load,
            processes: procs.len() as u32,
            apps,
            micros: started.elapsed().as_micros() as u64,
            on_battery,
            battery,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = &LAST_CPU;
        let _ = usage_map;
        let _ = (&CPU_AVG, &EFFICIENT, smooth);
        Snapshot {
            total: 0,
            available: 0,
            load: 0,
            apps: Vec::new(),
            processes: 0,
            micros: 0,
            on_battery: None,
            battery: None,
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

/// Turn efficiency mode on or off for every process of an app. Refuses
/// protected ones. Returns how many processes changed.
pub fn set_efficiency(key: &str, on: bool) -> Result<u32, String> {
    let snap = snapshot();
    let app = snap
        .apps
        .iter()
        .find(|a| a.key == key)
        .ok_or("That app isn't running any more.")?;
    if app.protected {
        return Err(format!(
            "{} is part of Windows or Begone, so Begone leaves it alone.",
            app.name
        ));
    }
    #[cfg(windows)]
    {
        let mut changed = 0;
        let mut last_err = None;
        for &pid in &app.pids {
            match win::efficiency(pid, on) {
                Ok(()) => changed += 1,
                Err(e) => last_err = Some(e),
            }
        }
        if changed == 0 {
            return Err(last_err.map_or("Couldn't change it.".into(), |e| {
                format!("Windows didn't let Begone change {}: {e}", app.name)
            }));
        }
        let mut list = EFFICIENT.lock().unwrap();
        list.retain(|k| k != key);
        if on {
            list.push(key.to_string());
        }
        Ok(changed)
    }
    #[cfg(not(windows))]
    {
        let _ = on;
        Err("Efficiency mode is a Windows feature.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_background_apps_are_called_out_once_the_average_settles() {
        let mut seen = HashMap::new();
        let mut last = (0.0, 0);
        for _ in 0..6 {
            last = smooth("x", 12.0, &mut seen);
        }
        assert!(judge_hog("background", false, last.0, last.1).is_some());
        // A short burst doesn't count.
        let mut seen = HashMap::new();
        smooth("y", 0.0, &mut seen);
        smooth("y", 0.0, &mut seen);
        smooth("y", 0.0, &mut seen);
        let b = smooth("y", 9.0, &mut seen);
        assert!(judge_hog("background", false, b.0, b.1).is_none());
        // Apps with a window, Windows' own and protected ones are left alone.
        assert!(judge_hog("app", false, 20.0, 10).is_none());
        assert!(judge_hog("windows", false, 20.0, 10).is_none());
        assert!(judge_hog("background", true, 20.0, 10).is_none());
        assert!(judge_hog("background", false, 20.0, 2).is_none());
    }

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
