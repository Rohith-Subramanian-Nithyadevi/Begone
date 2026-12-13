//! Measuring folders without following links or junctions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderStats {
    pub size_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    /// Newest file modification time (Unix seconds).
    pub newest_mtime: Option<i64>,
    pub oldest_mtime: Option<i64>,
    /// Bytes per lower-case extension ("" for none).
    pub ext_bytes: BTreeMap<String, u64>,
    /// Files whose names look machine-generated (hashes, f_000123, data_3).
    pub hashlike_files: u64,
    pub exe_files: u64,
    /// Files that look like game saves (*.sav, a "saves" folder...).
    pub save_like_files: u64,
    pub errors: u64,
    /// Stopped early because of `max_entries`.
    pub truncated: bool,
}

impl FolderStats {
    pub fn ext_fraction(&self, exts: &[&str]) -> f32 {
        if self.size_bytes == 0 {
            return 0.0;
        }
        let hit: u64 = exts.iter().filter_map(|e| self.ext_bytes.get(*e)).sum();
        hit as f32 / self.size_bytes as f32
    }

    pub fn avg_file_size(&self) -> u64 {
        self.size_bytes.checked_div(self.file_count).unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
pub struct WalkOptions {
    pub max_entries: u64,
    /// Only count files last modified before this Unix time.
    pub only_older_than: Option<i64>,
}

impl Default for WalkOptions {
    fn default() -> Self {
        WalkOptions {
            max_entries: 2_000_000,
            only_older_than: None,
        }
    }
}

pub fn unix_mtime(md: &std::fs::Metadata) -> Option<i64> {
    let t = md.modified().ok()?;
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(d.as_secs()).ok()
}

/// Machine-generated file names: long hex strings, Chromium "f_00ab12", "data_3", GUIDs.
pub fn is_hashlike_name(name: &str) -> bool {
    let stem = crate::paths::stem(name);
    let s = stem.to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("f_").or_else(|| s.strip_prefix("data_")) {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_hexdigit());
    }
    let hex = s.chars().filter(|c| c.is_ascii_hexdigit()).count();
    let other = s
        .chars()
        .filter(|c| !c.is_ascii_hexdigit() && *c != '-' && *c != '_')
        .count();
    s.len() >= 16 && other == 0 && hex >= 16 && s.chars().any(|c| c.is_ascii_digit())
}

fn is_save_like(path: &Path, name_lower: &str) -> bool {
    const EXTS: &[&str] = &[".sav", ".save", ".sl2", ".ess", ".savx"];
    if EXTS.iter().any(|e| name_lower.ends_with(e)) {
        return true;
    }
    path.components().any(|c| {
        let c = c.as_os_str().to_string_lossy().to_lowercase();
        matches!(
            c.as_str(),
            "saves" | "save" | "savegames" | "savegame" | "saved games" | "savedata"
        )
    })
}

/// Size, counts and timestamps of everything under `root` (symlinks and
/// junctions are counted as entries but never followed).
pub fn folder_stats(root: &Path, opts: &WalkOptions) -> FolderStats {
    let mut st = FolderStats::default();
    let mut seen = 0u64;
    for entry in WalkDir::new(root).follow_links(false).min_depth(1) {
        seen += 1;
        if seen > opts.max_entries {
            st.truncated = true;
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                st.errors += 1;
                continue;
            }
        };
        let ft = entry.file_type();
        if ft.is_dir() {
            st.dir_count += 1;
            continue;
        }
        if !ft.is_file() {
            continue;
        }
        let md = match entry.metadata() {
            Ok(m) => m,
            Err(_) => {
                st.errors += 1;
                continue;
            }
        };
        let mtime = unix_mtime(&md);
        if let (Some(limit), Some(m)) = (opts.only_older_than, mtime) {
            if m >= limit {
                continue;
            }
        }
        let len = md.len();
        st.size_bytes += len;
        st.file_count += 1;
        if let Some(m) = mtime {
            st.newest_mtime = Some(st.newest_mtime.map_or(m, |n| n.max(m)));
            st.oldest_mtime = Some(st.oldest_mtime.map_or(m, |o| o.min(m)));
        }
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let ext = Path::new(&name)
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        if ext == "exe" {
            st.exe_files += 1;
        }
        if is_hashlike_name(&name) {
            st.hashlike_files += 1;
        }
        if is_save_like(entry.path(), &name) {
            st.save_like_files += 1;
        }
        *st.ext_bytes.entry(ext).or_default() += len;
    }
    st
}

/// Immediate sub-directories (not links), sorted by name.
pub fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .filter(|e| {
                e.file_type()
                    .map(|t| t.is_dir() && !t.is_symlink())
                    .unwrap_or(false)
            })
            .map(|e| e.path())
            .collect(),
        Err(_) => Vec::new(),
    };
    out.sort();
    out
}

/// Directories under `root` (down to `max_depth`) whose names satisfy `pred`.
/// Matching directories are not descended into.
pub fn find_dirs(root: &Path, max_depth: usize, pred: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut it = WalkDir::new(root)
        .follow_links(false)
        .min_depth(1)
        .max_depth(max_depth)
        .into_iter();
    while let Some(entry) = it.next() {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_dir() {
            continue;
        }
        if pred(&entry.file_name().to_string_lossy()) {
            out.push(entry.path().to_path_buf());
            it.skip_current_dir();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn hashlike_names() {
        assert!(is_hashlike_name("f_00a1b2"));
        assert!(is_hashlike_name("data_3"));
        assert!(is_hashlike_name("3f2a9c0d1e4b5a6c7d8e9f00"));
        assert!(is_hashlike_name("6b29fc40-ca47-1067-b31d-00dd010662da.tmp"));
        assert!(!is_hashlike_name("settings.json"));
        assert!(!is_hashlike_name("deadbeefcafebabe")); // no digits: probably a word
    }

    #[test]
    fn stats_count_files_and_extensions() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("a/saves")).unwrap();
        fs::write(d.path().join("a/x.log"), vec![0u8; 100]).unwrap();
        fs::write(d.path().join("a/saves/slot1.dat"), vec![0u8; 50]).unwrap();
        fs::write(d.path().join("game.exe"), vec![0u8; 10]).unwrap();
        let st = folder_stats(d.path(), &WalkOptions::default());
        assert_eq!(st.size_bytes, 160);
        assert_eq!(st.file_count, 3);
        assert_eq!(st.dir_count, 2);
        assert_eq!(st.exe_files, 1);
        assert_eq!(st.save_like_files, 1);
        assert_eq!(st.ext_bytes.get("log"), Some(&100));
        assert!((st.ext_fraction(&["log"]) - 0.625).abs() < 1e-6);
    }

    #[test]
    fn find_dirs_stops_at_matches() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join("app/Cache/Cache_Data")).unwrap();
        fs::create_dir_all(d.path().join("app/GPUCache")).unwrap();
        let found = find_dirs(d.path(), 5, |n| n.to_lowercase().contains("cache"));
        assert_eq!(found.len(), 2);
    }
}
