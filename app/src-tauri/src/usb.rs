//! Pen drives: format a USB drive or SD card, or repair one Windows won't
//! format (wipe its partition table and build a fresh one).
//!
//! Erasing is the one thing in Begone that can't be undone, so the rules are
//! strict and checked here, in Rust, right before anything runs:
//!
//! * only disks on a USB or SD bus are offered at all;
//! * never the disk Windows boots or runs from, never one with the page file,
//!   never the one Begone itself runs from;
//! * the disk must still have the same identity and size the user saw and
//!   confirmed, so a drive swapped in the meantime is refused;
//! * the window asks the user to type a confirmation first.
//!
//! The work itself is done by Windows' own storage tools (`Format-Volume`,
//! `Clear-Disk`, `Initialize-Disk`, `New-Partition`), with `diskpart` as a
//! fallback for drives those refuse. Needs administrator rights.

use crate::system;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    #[serde(default)]
    pub letter: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub fs: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub free: u64,
}

/// One disk as PowerShell reports it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDisk {
    number: u32,
    #[serde(default)]
    name: String,
    #[serde(default)]
    unique_id: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    bus: String,
    #[serde(default)]
    style: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    health: String,
    #[serde(default)]
    read_only: bool,
    #[serde(default)]
    offline: bool,
    #[serde(default)]
    is_system: bool,
    #[serde(default)]
    is_boot: bool,
    #[serde(default)]
    pagefile: bool,
    #[serde(default)]
    volumes: Vec<Volume>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Disk {
    pub number: u32,
    pub name: String,
    pub unique_id: String,
    pub size: u64,
    pub bus: String,
    /// MBR, GPT or RAW (no partition table: blank or damaged).
    pub style: String,
    pub health: String,
    pub read_only: bool,
    pub offline: bool,
    pub volumes: Vec<Volume>,
    /// Can be formatted from Begone.
    pub allowed: bool,
    /// Why not, when it can't.
    pub refused: Option<String>,
    /// Looks damaged or unformatted: suggest Repair.
    pub needs_repair: bool,
}

const LIST: &str = r#"
$ErrorActionPreference = 'Stop'
$sysLetter = $env:SystemDrive.Substring(0,1)
$sysDisk = (Get-Partition -DriveLetter $sysLetter).DiskNumber
$exe = '__BEGONE_EXE__'
$exeDisk = -1
if ($exe.Length -gt 1 -and $exe[1] -eq ':') { try { $exeDisk = (Get-Partition -DriveLetter $exe.Substring(0,1)).DiskNumber } catch {} }
$pageLetters = @(Get-CimInstance Win32_PageFileUsage -ErrorAction SilentlyContinue | ForEach-Object { $_.Name.Substring(0,1).ToUpper() })
$out = foreach ($d in Get-Disk) {
  $parts = @(Get-Partition -DiskNumber $d.Number -ErrorAction SilentlyContinue)
  $vols = foreach ($p in $parts) {
    $v = $null
    try { $v = $p | Get-Volume -ErrorAction Stop } catch {}
    $letter = if ($p.DriveLetter -and [int][char]$p.DriveLetter -ne 0) { "$($p.DriveLetter)" } else { "" }
    if ($v -or $letter) {
      [pscustomobject]@{ letter = $letter; label = "$($v.FileSystemLabel)"; fs = "$($v.FileSystem)"; size = [uint64]$v.Size; free = [uint64]$v.SizeRemaining }
    }
  }
  $letters = @($parts | Where-Object { $_.DriveLetter -and [int][char]$_.DriveLetter -ne 0 } | ForEach-Object { "$($_.DriveLetter)".ToUpper() })
  [pscustomobject]@{
    number = [uint32]$d.Number; name = "$($d.FriendlyName)".Trim(); uniqueId = "$($d.UniqueId)"
    size = [uint64]$d.Size; bus = "$($d.BusType)"; style = "$($d.PartitionStyle)"
    status = "$($d.OperationalStatus)"; health = "$($d.HealthStatus)"
    readOnly = [bool]$d.IsReadOnly; offline = [bool]$d.IsOffline
    isSystem = [bool]$d.IsSystem -or ($d.Number -eq $sysDisk) -or ($d.Number -eq $exeDisk)
    isBoot = [bool]$d.IsBoot
    pagefile = [bool](@($letters | Where-Object { $pageLetters -contains $_ }).Count)
    volumes = @($vols)
  }
}
ConvertTo-Json -InputObject @($out) -Depth 4 -Compress
"#;

/// A virtual disk (VHD) is only offered when `BEGONE_ALLOW_VHD=1`, which CI
/// sets to test formatting without touching a real drive.
fn bus_allowed(bus: &str) -> bool {
    matches!(bus, "USB" | "SD" | "MMC")
        || (bus == "File Backed Virtual" && std::env::var("BEGONE_ALLOW_VHD").as_deref() == Ok("1"))
}

fn judge(raw: RawDisk) -> Option<Disk> {
    if !bus_allowed(&raw.bus) {
        return None;
    }
    let refused = if raw.is_system || raw.is_boot {
        Some("Windows or Begone runs from this drive.".to_string())
    } else if raw.pagefile {
        Some("Windows keeps its page file on this drive.".to_string())
    } else if raw.size == 0 {
        Some("Windows reports no size for this drive. Unplug it and plug it back in.".to_string())
    } else {
        None
    };
    let usable = raw
        .volumes
        .iter()
        .any(|v| !v.fs.is_empty() && v.fs != "RAW" && v.size > 0);
    let needs_repair = raw.style == "RAW"
        || !usable
        || raw.offline
        || raw.read_only
        || !matches!(raw.health.as_str(), "Healthy" | "")
        || !matches!(raw.status.as_str(), "Online" | "");
    Some(Disk {
        number: raw.number,
        name: if raw.name.is_empty() {
            "USB drive".into()
        } else {
            raw.name
        },
        unique_id: raw.unique_id,
        size: raw.size,
        bus: raw.bus,
        style: raw.style,
        health: raw.health,
        read_only: raw.read_only,
        offline: raw.offline,
        volumes: raw.volumes,
        allowed: refused.is_none(),
        refused,
        needs_repair,
    })
}

fn parse(json: &str) -> Result<Vec<Disk>, String> {
    if json.trim().is_empty() {
        return Ok(Vec::new());
    }
    let raw: Vec<RawDisk> =
        serde_json::from_str(json).map_err(|e| format!("Couldn't read the drive list: {e}"))?;
    Ok(raw.into_iter().filter_map(judge).collect())
}

/// USB and SD drives plugged in now.
pub fn list() -> Result<Vec<Disk>, String> {
    // The disk Begone runs from is never offered.
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string().replace('\'', "''"))
        .unwrap_or_default();
    let json = system::powershell(&LIST.replace("__BEGONE_EXE__", &exe)).map_err(|e| {
        if e.contains("Access") || e.contains("denied") {
            "Listing drives needs administrator rights.".to_string()
        } else {
            e
        }
    })?;
    parse(&json)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum FileSystem {
    #[serde(rename = "exFAT")]
    ExFat,
    #[serde(rename = "FAT32")]
    Fat32,
    #[serde(rename = "NTFS")]
    Ntfs,
}

impl FileSystem {
    fn name(self) -> &'static str {
        match self {
            FileSystem::ExFat => "exFAT",
            FileSystem::Fat32 => "FAT32",
            FileSystem::Ntfs => "NTFS",
        }
    }
    fn max_label(self) -> usize {
        match self {
            FileSystem::Fat32 => 11,
            FileSystem::ExFat => 15,
            FileSystem::Ntfs => 32,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatRequest {
    pub number: u32,
    /// Must match the disk now, or nothing runs.
    pub unique_id: String,
    pub size: u64,
    pub fs: FileSystem,
    pub label: String,
    /// Wipe the partition table and start fresh (for damaged drives).
    pub repair: bool,
    /// Write every sector (slow) instead of a quick format.
    pub full: bool,
    /// What the user typed to confirm.
    pub typed: String,
}

/// FAT32 is limited to 32 GB by Windows' own formatter.
const FAT32_MAX: u64 = 32 * 1024 * 1024 * 1024;

pub fn check_request(req: &FormatRequest, disk: Option<&Disk>) -> Result<(), String> {
    if req.typed.trim() != "ERASE" {
        return Err("Type ERASE to confirm.".into());
    }
    let Some(disk) = disk else {
        return Err("That drive isn't plugged in any more.".into());
    };
    if !disk.allowed {
        return Err(disk
            .refused
            .clone()
            .unwrap_or_else(|| "Begone won't format this drive.".into()));
    }
    if disk.unique_id != req.unique_id || disk.size != req.size {
        return Err("The drive changed since you picked it. Check the list again.".into());
    }
    if req.label.chars().count() > req.fs.max_label() {
        return Err(format!(
            "{} names can be at most {} characters.",
            req.fs.name(),
            req.fs.max_label()
        ));
    }
    if !req
        .label
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
    {
        return Err("Use letters, numbers, spaces, - and _ in the drive's name.".into());
    }
    if req.fs == FileSystem::Fat32 && disk.size > FAT32_MAX {
        return Err("Windows can only format drives up to 32 GB as FAT32. Pick exFAT.".into());
    }
    if !req.repair {
        let formattable = disk.volumes.iter().filter(|v| !v.letter.is_empty()).count();
        if formattable != 1 || disk.style == "RAW" {
            return Err("This drive needs Repair: it has no single partition to format.".into());
        }
    }
    Ok(())
}

fn script(req: &FormatRequest, letter: &str) -> String {
    let n = req.number;
    let fs = req.fs.name();
    let label = &req.label; // checked: letters, numbers, space, - and _
    let full = if req.full { " -Full" } else { "" };
    let style = if req.size > 2 * 1024 * 1024 * 1024 * 1024 {
        "GPT"
    } else {
        "MBR"
    };
    if req.repair {
        format!(
            r#"
$ErrorActionPreference = 'Stop'
$n = {n}
Write-Output 'STEP Getting the drive ready'
Set-Disk -Number $n -IsOffline $false -ErrorAction SilentlyContinue
Set-Disk -Number $n -IsReadOnly $false -ErrorAction SilentlyContinue
$d = Get-Disk -Number $n
if ($d.IsReadOnly) {{ throw 'LOCKED' }}
if ("$($d.PartitionStyle)" -ne 'RAW') {{
  Write-Output 'STEP Wiping the old partitions'
  Clear-Disk -Number $n -RemoveData -RemoveOEM -Confirm:$false
}}
$d = Get-Disk -Number $n
if ("$($d.PartitionStyle)" -eq 'RAW') {{
  Write-Output 'STEP Writing a new partition table'
  Initialize-Disk -Number $n -PartitionStyle {style}
}}
Write-Output 'STEP Making one partition'
$p = New-Partition -DiskNumber $n -UseMaximumSize -AssignDriveLetter
Start-Sleep -Milliseconds 500
Write-Output 'STEP Formatting as {fs}'
$null = Format-Volume -Partition $p -FileSystem {fs} -NewFileSystemLabel '{label}' -Confirm:$false -Force{full}
Write-Output 'DONE'
"#
        )
    } else {
        format!(
            r#"
$ErrorActionPreference = 'Stop'
Write-Output 'STEP Formatting {letter}: as {fs}'
$null = Format-Volume -DriveLetter {letter} -FileSystem {fs} -NewFileSystemLabel '{label}' -Confirm:$false -Force{full}
Write-Output 'DONE'
"#
        )
    }
}

fn diskpart_fallback(req: &FormatRequest) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let dir = std::env::temp_dir().join(format!("begone-diskpart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join("repair.txt");
        let fs = req.fs.name().to_lowercase();
        let quick = if req.full { "" } else { " quick" };
        let body = format!(
            "select disk {}\r\nattributes disk clear readonly\r\nonline disk noerr\r\nclean\r\ncreate partition primary\r\nformat fs={fs} label=\"{}\"{quick}\r\nassign\r\n",
            req.number, req.label
        );
        std::fs::write(&file, body).map_err(|e| e.to_string())?;
        let out = std::process::Command::new("diskpart.exe")
            .arg("/s")
            .arg(&file)
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&file);
        let _ = std::fs::remove_dir(&dir);
        let out = out?;
        let text = String::from_utf8_lossy(&out.stdout);
        if out.status.success() && !text.contains("DiskPart has encountered an error") {
            Ok(())
        } else {
            let line = text
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("diskpart couldn't repair the drive.");
            Err(line.to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let _ = req;
        Err("Repairing drives is a Windows feature.".into())
    }
}

/// Format or repair. Every check runs again here, right before erasing.
/// `step` is told what is happening.
pub fn format(req: &FormatRequest, step: &dyn Fn(&str)) -> Result<Vec<Disk>, String> {
    if !system::elevated() {
        return Err(
            "Formatting needs administrator rights. Restart Begone as administrator.".into(),
        );
    }
    step("Checking the drive");
    let disks = list()?;
    let disk = disks.iter().find(|d| d.number == req.number);
    check_request(req, disk)?;
    let letter = disk
        .and_then(|d| d.volumes.iter().find(|v| !v.letter.is_empty()))
        .map(|v| v.letter.clone())
        .unwrap_or_default();
    if !req.repair && !(letter.len() == 1 && letter.chars().all(|c| c.is_ascii_alphabetic())) {
        return Err("This drive has no letter to format. Use Repair.".into());
    }
    let result = system::powershell(&script(req, &letter));
    match result {
        Ok(out) => {
            for line in out.lines() {
                if let Some(s) = line.strip_prefix("STEP ") {
                    step(s);
                }
            }
        }
        Err(e) if e.contains("LOCKED") => {
            return Err("This drive is locked against writing. If it has a small lock switch, slide it the other way. If not, its memory has most likely worn out and it can't be repaired.".into());
        }
        Err(e) if req.repair => {
            step("Windows' tools refused, trying diskpart");
            crate::log_line(&format!("usb: storage tools failed ({e}); trying diskpart"));
            // Same checks again: the disk numbers could have moved.
            let again = list()?;
            check_request(req, again.iter().find(|d| d.number == req.number))?;
            diskpart_fallback(req).map_err(|d| format!("Couldn't repair the drive: {d}"))?;
        }
        Err(e) => return Err(format!("Couldn't format the drive: {e}. Try Repair.")),
    }
    step("Done");
    list()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {"number":0,"name":"NVMe Samsung","uniqueId":"A","size":512110190592,"bus":"NVMe","style":"GPT","status":"Online","health":"Healthy","readOnly":false,"offline":false,"isSystem":true,"isBoot":true,"pagefile":true,"volumes":[{"letter":"C","label":"Windows","fs":"NTFS","size":500000000000,"free":30000000000}]},
      {"number":1,"name":"SanDisk Ultra","uniqueId":"USB1","size":31037849600,"bus":"USB","style":"MBR","status":"Online","health":"Healthy","readOnly":false,"offline":false,"isSystem":false,"isBoot":false,"pagefile":false,"volumes":[{"letter":"E","label":"SANDISK","fs":"FAT32","size":31000000000,"free":20000000000}]},
      {"number":2,"name":"Generic Flash","uniqueId":"USB2","size":8053063680,"bus":"USB","style":"RAW","status":"Online","health":"Healthy","readOnly":false,"offline":false,"isSystem":false,"isBoot":false,"pagefile":false,"volumes":[]},
      {"number":3,"name":"WD Passport","uniqueId":"USB3","size":1000204886016,"bus":"USB","style":"GPT","status":"Online","health":"Healthy","readOnly":false,"offline":false,"isSystem":false,"isBoot":false,"pagefile":true,"volumes":[{"letter":"F","label":"Backup","fs":"NTFS","size":1000000000000,"free":1}]}
    ]"#;

    fn req(n: u32, id: &str, size: u64) -> FormatRequest {
        FormatRequest {
            number: n,
            unique_id: id.into(),
            size,
            fs: FileSystem::ExFat,
            label: "PEN".into(),
            repair: false,
            full: false,
            typed: "ERASE".into(),
        }
    }

    #[test]
    fn only_usb_drives_are_listed_and_the_risky_ones_refused() {
        let disks = parse(SAMPLE).unwrap();
        let numbers: Vec<u32> = disks.iter().map(|d| d.number).collect();
        assert_eq!(numbers, [1, 2, 3], "the internal disk isn't offered at all");
        assert!(disks[0].allowed && !disks[0].needs_repair);
        assert!(
            disks[1].allowed && disks[1].needs_repair,
            "no partition table"
        );
        assert!(!disks[2].allowed, "page file on it");
    }

    #[test]
    fn requests_are_checked_before_anything_is_erased() {
        let disks = parse(SAMPLE).unwrap();
        let sandisk = disks.iter().find(|d| d.number == 1);
        let blank = disks.iter().find(|d| d.number == 2);
        assert!(check_request(&req(1, "USB1", 31037849600), sandisk).is_ok());

        let mut r = req(1, "USB1", 31037849600);
        r.typed = "erase".into();
        assert!(check_request(&r, sandisk).is_err(), "must type ERASE");

        assert!(
            check_request(&req(1, "OTHER", 31037849600), sandisk).is_err(),
            "a different drive now has that number"
        );
        assert!(check_request(&req(0, "A", 512110190592), None).is_err());

        let mut r = req(1, "USB1", 31037849600);
        r.label = "x'; Remove-Item C:\\".into();
        assert!(check_request(&r, sandisk).is_err(), "only plain names");

        assert!(
            check_request(&req(2, "USB2", 8053063680), blank).is_err(),
            "a blank drive needs Repair"
        );
        let mut r = req(2, "USB2", 8053063680);
        r.repair = true;
        assert!(check_request(&r, blank).is_ok());

        let mut r = req(3, "USB3", 1000204886016);
        r.repair = true;
        let wd = disks.iter().find(|d| d.number == 3);
        assert!(check_request(&r, wd).is_err(), "page file drive refused");
    }

    #[test]
    fn fat32_only_up_to_32_gb() {
        let mut big = parse(SAMPLE).unwrap().remove(0);
        big.size = 64 * 1024 * 1024 * 1024;
        let mut r = req(1, "USB1", big.size);
        r.fs = FileSystem::Fat32;
        assert!(check_request(&r, Some(&big)).is_err());
    }

    /// Formats and repairs a virtual disk on the CI runner. Needs Windows,
    /// administrator rights, and BEGONE_TEST_VHD=1 with a VHD attached.
    #[cfg(windows)]
    #[test]
    fn formats_and_repairs_a_virtual_disk() {
        if std::env::var_os("BEGONE_TEST_VHD").is_none() {
            return;
        }
        std::env::set_var("BEGONE_ALLOW_VHD", "1");
        let disks = list().expect("list");
        eprintln!("usb: {disks:#?}");
        let vhd = disks
            .iter()
            .find(|d| d.bus == "File Backed Virtual" && d.size <= 1024 * 1024 * 1024)
            .expect("the test VHD is listed")
            .clone();
        let say = |s: &str| eprintln!("usb: {s}");

        // Blank (RAW): plain format is refused, Repair builds it.
        let mut r = req(vhd.number, &vhd.unique_id, vhd.size);
        r.label = "BEGONE".into();
        r.repair = true;
        let after = format(&r, &say).expect("repair a blank drive");
        let d = after.iter().find(|d| d.number == vhd.number).unwrap();
        assert_eq!(d.volumes.len(), 1, "{d:?}");
        assert_eq!(d.volumes[0].fs, "exFAT");
        assert_eq!(d.volumes[0].label, "BEGONE");
        assert!(!d.needs_repair);

        // Quick format to another file system.
        let mut r = req(d.number, &d.unique_id, d.size);
        r.fs = FileSystem::Ntfs;
        r.label = "PEN DRIVE".into();
        let after = format(&r, &say).expect("quick format");
        let d = after.iter().find(|d| d.number == vhd.number).unwrap();
        assert_eq!(d.volumes[0].fs, "NTFS");

        // Repair again over a working drive, as FAT32.
        let mut r = req(d.number, &d.unique_id, d.size);
        r.fs = FileSystem::Fat32;
        r.repair = true;
        let after = format(&r, &say).expect("repair over a working drive");
        let d = after.iter().find(|d| d.number == vhd.number).unwrap();
        assert_eq!(d.volumes[0].fs, "FAT32");
    }
}
