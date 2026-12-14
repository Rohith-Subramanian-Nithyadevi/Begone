//! Windows Prefetch files (`C:\Windows\Prefetch\*.pf`).
//!
//! Each file records, for one program: up to eight last-run times, a run count,
//! and the files the program touched in its first seconds. That last list is
//! the direct link Begone needs between a program and its data folders:
//! "discord.exe read `...\AppData\Roaming\discord\Local Storage`".
//!
//! Windows 10 and 11 compress the files (`MAM\x04` header, Xpress Huffman, see
//! [`crate::xpress`]). Supported layouts: versions 23 (Vista/7), 26 (8.1),
//! 30 (10) and 31 (11).

use crate::model::{ProgramActivity, UsageKey, UsageRecord, UsageSource};
use crate::userassist::filetime_to_unix;
use crate::xpress;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct Prefetch {
    pub version: u32,
    /// Upper-case program name as Windows stored it (may be cut at 29 chars).
    pub exe_name: String,
    pub run_count: u32,
    /// Newest first; never-used slots dropped.
    pub last_runs: Vec<i64>,
    /// Paths of files the program touched, as stored (`\VOLUME{...}\...`).
    pub files: Vec<String>,
}

impl Prefetch {
    pub fn last_run(&self) -> Option<i64> {
        self.last_runs.iter().copied().max()
    }

    /// Volume-relative, lower-case path of the program itself, if listed.
    pub fn exe_path(&self) -> Option<String> {
        let want = format!("\\{}", self.exe_name.to_lowercase());
        let paths: Vec<String> = self
            .files
            .iter()
            .filter_map(|f| volume_relative(f))
            .collect();
        // Windows cuts long names at 29 characters, so fall back to a prefix
        // match on an executable.
        let exact = paths.iter().find(|f| f.ends_with(&want));
        exact
            .or_else(|| {
                paths.iter().find(|f| {
                    f.ends_with(".exe")
                        && f.rsplit('\\')
                            .next()
                            .is_some_and(|leaf| leaf.starts_with(&want[1..]))
                })
            })
            .cloned()
    }

    /// Volume-relative, lower-case directories the program touched (deduplicated).
    pub fn touched_dirs(&self) -> Vec<String> {
        let mut dirs: Vec<String> = self
            .files
            .iter()
            .filter_map(|f| volume_relative(f))
            .filter_map(|f| f.rfind('\\').map(|i| f[..i].to_string()))
            .filter(|d| !d.is_empty())
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }
}

impl Prefetch {
    /// Program name in lower case, with the truncation Windows applies undone
    /// when the full path is known.
    pub fn program_name(&self) -> String {
        self.exe_path()
            .and_then(|p| p.rsplit('\\').next().map(str::to_string))
            .unwrap_or_else(|| self.exe_name.to_lowercase())
    }

    /// Usage record: most recent run, with the run count.
    pub fn usage(&self) -> Option<UsageRecord> {
        Some(UsageRecord {
            key: match self.exe_path() {
                Some(p) => UsageKey::VolumePath(p),
                None => UsageKey::ExeName(self.exe_name.to_lowercase()),
            },
            last_run: self.last_run()?,
            run_count: Some(self.run_count),
            source: UsageSource::Prefetch,
        })
    }

    /// Folder evidence for [`crate::activity`].
    pub fn activity(&self) -> Option<ProgramActivity> {
        Some(ProgramActivity {
            exe_path: self.exe_path(),
            exe_name: self.program_name(),
            last_run: self.last_run()?,
            run_count: Some(self.run_count),
            dirs: self.touched_dirs(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    NotPrefetch,
    UnsupportedVersion(u32),
    UnsupportedCompression(u8),
    Decompress(xpress::Error),
    Truncated,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotPrefetch => write!(f, "not a Prefetch file"),
            Error::UnsupportedVersion(v) => write!(f, "unsupported Prefetch version {v}"),
            Error::UnsupportedCompression(c) => write!(f, "unsupported compression method {c}"),
            Error::Decompress(e) => write!(f, "{e}"),
            Error::Truncated => write!(f, "file ends early"),
        }
    }
}

impl std::error::Error for Error {}

/// Strip `\VOLUME{...}` or `\DEVICE\HARDDISKVOLUMEn` and lower-case:
/// `\VOLUME{01d..}\USERS\R\APPDATA` -> `\users\r\appdata`.
pub fn volume_relative(path: &str) -> Option<String> {
    let lower = path.to_lowercase().replace('/', "\\");
    if let Some(rest) = lower.strip_prefix("\\volume{") {
        let i = rest.find('}')?;
        return Some(rest[i + 1..].to_string()).filter(|s| s.starts_with('\\'));
    }
    if let Some(rest) = lower.strip_prefix("\\device\\") {
        let i = rest.find('\\')?;
        return Some(rest[i..].to_string());
    }
    if lower.len() > 2 && lower.as_bytes()[1] == b':' {
        return Some(lower[2..].to_string());
    }
    None
}

/// Same idea for a path key with a drive letter: `c:\users\r` -> `\users\r`.
pub fn strip_drive(key: &str) -> &str {
    if key.len() >= 2 && key.as_bytes()[1] == b':' {
        &key[2..]
    } else {
        key
    }
}

fn u32_at(d: &[u8], o: usize) -> Result<u32, Error> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or(Error::Truncated)
}

fn u64_at(d: &[u8], o: usize) -> Result<u64, Error> {
    d.get(o..o + 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .ok_or(Error::Truncated)
}

fn utf16_strings(d: &[u8]) -> Vec<String> {
    let units: Vec<u16> = d
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    units
        .split(|&u| u == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// Decompress if needed and parse.
pub fn parse(bytes: &[u8]) -> Result<Prefetch, Error> {
    if bytes.len() >= 8 && &bytes[0..3] == b"MAM" {
        let sig = u32_at(bytes, 0)?;
        let method = ((sig >> 24) & 0x0f) as u8;
        let has_crc = (sig >> 24) & 0xf0 != 0;
        if method != 4 {
            return Err(Error::UnsupportedCompression(method));
        }
        let size = u32_at(bytes, 4)? as usize;
        if size > 64 * 1024 * 1024 {
            return Err(Error::Truncated);
        }
        let start = if has_crc { 12 } else { 8 };
        let data = xpress::decompress(bytes.get(start..).ok_or(Error::Truncated)?, size)
            .map_err(Error::Decompress)?;
        return parse_scca(&data);
    }
    parse_scca(bytes)
}

/// Parse an uncompressed `SCCA` buffer.
pub fn parse_scca(d: &[u8]) -> Result<Prefetch, Error> {
    if d.get(4..8) != Some(b"SCCA".as_slice()) {
        return Err(Error::NotPrefetch);
    }
    let version = u32_at(d, 0)?;
    let name_bytes = d.get(16..76).ok_or(Error::Truncated)?;
    let exe_name = utf16_strings(name_bytes)
        .into_iter()
        .next()
        .unwrap_or_default();
    let metrics_off = u32_at(d, 84)?;
    let strings_off = u32_at(d, 100)? as usize;
    let strings_len = u32_at(d, 104)? as usize;
    let (times_off, n_times, count_off) = match version {
        23 => (128, 1, 152),
        26 => (128, 8, 208),
        30 | 31 => (128, 8, if metrics_off == 0x128 { 200 } else { 208 }),
        v => return Err(Error::UnsupportedVersion(v)),
    };
    let mut last_runs: Vec<i64> = (0..n_times)
        .filter_map(|i| u64_at(d, times_off + 8 * i).ok().and_then(filetime_to_unix))
        .collect();
    last_runs.sort_unstable_by(|a, b| b.cmp(a));
    let run_count = u32_at(d, count_off)?;
    let files = d
        .get(strings_off..strings_off.saturating_add(strings_len))
        .map(utf16_strings)
        .unwrap_or_default();
    Ok(Prefetch {
        version,
        exe_name,
        run_count,
        last_runs,
        files,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
    }

    /// A synthetic version-30 Prefetch buffer.
    pub fn sample_scca(exe: &str, files: &[&str], runs: &[i64], count: u32) -> Vec<u8> {
        let mut d = vec![0u8; 304];
        d[0..4].copy_from_slice(&30u32.to_le_bytes());
        d[4..8].copy_from_slice(b"SCCA");
        let name = utf16(exe);
        d[16..16 + name.len()].copy_from_slice(&name);
        d[84..88].copy_from_slice(&0x130u32.to_le_bytes());
        for (i, t) in runs.iter().enumerate() {
            let ft = ((*t + 11_644_473_600) as u64) * 10_000_000;
            d[128 + 8 * i..136 + 8 * i].copy_from_slice(&ft.to_le_bytes());
        }
        d[208..212].copy_from_slice(&count.to_le_bytes());
        let mut strings = Vec::new();
        for f in files {
            strings.extend(utf16(f));
            strings.extend([0, 0]);
        }
        let off = d.len() as u32;
        d[100..104].copy_from_slice(&off.to_le_bytes());
        d[104..108].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        d.extend(strings);
        d
    }

    #[test]
    fn parses_version_30() {
        let d = sample_scca(
            "DISCORD.EXE",
            &[
                "\\VOLUME{01d9aa}\\USERS\\R\\APPDATA\\LOCAL\\DISCORD\\APP-1.0\\DISCORD.EXE",
                "\\VOLUME{01d9aa}\\USERS\\R\\APPDATA\\ROAMING\\DISCORD\\LOCAL STORAGE\\LEVELDB\\000003.LOG",
                "\\VOLUME{01d9aa}\\WINDOWS\\SYSTEM32\\NTDLL.DLL",
            ],
            &[1_700_000_000, 1_710_000_000],
            42,
        );
        let p = parse(&d).unwrap();
        assert_eq!(p.exe_name, "DISCORD.EXE");
        assert_eq!(p.run_count, 42);
        assert_eq!(p.last_run(), Some(1_710_000_000));
        assert_eq!(
            p.exe_path().as_deref(),
            Some("\\users\\r\\appdata\\local\\discord\\app-1.0\\discord.exe")
        );
        assert!(p.touched_dirs().contains(
            &"\\users\\r\\appdata\\roaming\\discord\\local storage\\leveldb".to_string()
        ));
        assert_eq!(p.program_name(), "discord.exe");
        let u = p.usage().unwrap();
        assert_eq!(u.run_count, Some(42));
        assert!(matches!(u.key, UsageKey::VolumePath(ref v) if v.ends_with("discord.exe")));
        assert_eq!(p.activity().unwrap().dirs.len(), 3);
    }

    #[test]
    fn parses_compressed_container() {
        use crate::xpress::tests::{encode, Op};
        let raw = sample_scca("A.EXE", &["\\VOLUME{x}\\A\\A.EXE"], &[1_700_000_000], 3);
        let ops: Vec<Op> = raw.iter().map(|&b| Op::Lit(b)).collect();
        let mut file = b"MAM\x04".to_vec();
        file.extend((raw.len() as u32).to_le_bytes());
        file.extend(encode(&ops));
        let p = parse(&file).unwrap();
        assert_eq!((p.exe_name.as_str(), p.run_count), ("A.EXE", 3));
    }

    #[test]
    fn volume_paths() {
        assert_eq!(
            volume_relative("\\VOLUME{01d-ab}\\Users\\X").as_deref(),
            Some("\\users\\x")
        );
        assert_eq!(
            volume_relative("\\Device\\HarddiskVolume3\\Program Files\\A\\a.exe").as_deref(),
            Some("\\program files\\a\\a.exe")
        );
        assert_eq!(volume_relative("C:\\Games").as_deref(), Some("\\games"));
        assert_eq!(volume_relative("relative"), None);
        assert_eq!(strip_drive("c:\\users"), "\\users");
        assert!(matches!(
            parse(b"nothing here at all"),
            Err(Error::NotPrefetch)
        ));
    }
}
