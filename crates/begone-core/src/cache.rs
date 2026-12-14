//! Is a folder a cache, a log pile, crash dumps or temp files?
//!
//! Each candidate gets four features in `[0, 1]`:
//! * `name`: how strongly the folder name says "cache" (GPUCache, ShaderCache, logs...).
//! * `content`: share of bytes in throwaway formats (.tmp, .log, .dmp) or in
//!   machine-named files (hashes, `f_00ab12`), which is what caches are made of.
//! * `shape`: many small files, the typical cache layout.
//! * `refill`: the folder came back after Begone quarantined it. Something
//!   rebuilds it on its own, which is the definition of a cache.
//!
//! They are combined with a logistic model. The weights are hand-set for now;
//! the roadmap replaces them with weights fitted on labelled scans.

use crate::walk::FolderStats;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CacheKind {
    Cache,
    ShaderCache,
    Logs,
    CrashDumps,
    Temp,
}

impl CacheKind {
    pub fn describe(self) -> &'static str {
        match self {
            CacheKind::Cache => "cache",
            CacheKind::ShaderCache => "shader cache",
            CacheKind::Logs => "log files",
            CacheKind::CrashDumps => "crash reports",
            CacheKind::Temp => "temporary files",
        }
    }

    pub fn regenerates(self) -> &'static str {
        match self {
            CacheKind::Cache => "The app rebuilds it when needed, so the first launch afterwards may be a little slower.",
            CacheKind::ShaderCache => "Games and drivers rebuild shaders on the next launch; expect a short stutter the first time.",
            CacheKind::Logs => "Logs only matter when you are troubleshooting this app.",
            CacheKind::CrashDumps => "Crash reports only matter if you plan to send them to the developer.",
            CacheKind::Temp => "Temporary files are not needed once the program that made them has closed.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct CacheFeatures {
    pub name: f32,
    pub content: f32,
    pub shape: f32,
    pub refill: f32,
}

const SHADER: &[&str] = &[
    "shadercache",
    "dxcache",
    "glcache",
    "vkcache",
    "nvcache",
    "nv_cache",
    "grshadercache",
    "graphitedawncache",
    "dawncache",
    "dawngraphitecache",
    "dawnwebgpucache",
    "pipelinecache",
    "shadercachedata",
];
const CACHE_EXACT: &[&str] = &[
    "cache",
    "caches",
    "gpucache",
    "codecache",
    "cachestorage",
    "cachedata",
    "webcache",
    "inetcache",
    "httpcache",
    "jscache",
    "cache_data",
    "cachedfiles",
    "scriptcache",
    "imagecache",
    "thumbnails",
    "thumbnailcache",
    "packagecachedata",
];
const LOGS: &[&str] = &["logs", "log", "logfiles", "logging", "traces"];
const CRASH: &[&str] = &[
    "crashdumps",
    "crashes",
    "crashreports",
    "crashpad",
    "minidumps",
    "dumps",
    "crashreporter",
    "reports",
];
const TEMP: &[&str] = &["temp", "tmp", "temporary", "tempfiles", "tempstate"];

/// What the folder name alone suggests.
pub fn name_signal(folder_name: &str) -> Option<(CacheKind, f32)> {
    let n: String = folder_name
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '.')
        .collect();
    // Installer package caches are not safe to remove: repairs and uninstalls need them.
    if n.contains("package") && !n.contains("packagecachedata") {
        return None;
    }
    if SHADER.contains(&n.as_str()) || (n.contains("shader") && n.contains("cache")) {
        return Some((CacheKind::ShaderCache, 1.0));
    }
    if CACHE_EXACT.contains(&n.as_str()) {
        return Some((CacheKind::Cache, 1.0));
    }
    if CRASH.contains(&n.as_str()) {
        return Some((CacheKind::CrashDumps, 0.85));
    }
    if TEMP.contains(&n.as_str()) {
        return Some((CacheKind::Temp, 0.9));
    }
    if LOGS.contains(&n.as_str()) {
        return Some((CacheKind::Logs, 0.8));
    }
    if n.ends_with("cache") || n.starts_with("cache") {
        return Some((CacheKind::Cache, 0.85));
    }
    None
}

const THROWAWAY_EXT: &[&str] = &[
    "tmp", "temp", "log", "dmp", "mdmp", "hdmp", "etl", "old", "cache", "bak1", "partial",
];

pub fn features(folder_name: &str, st: &FolderStats, refilled: bool) -> CacheFeatures {
    let name = name_signal(folder_name).map_or(0.0, |(_, s)| s);
    let hashlike = if st.file_count == 0 {
        0.0
    } else {
        st.hashlike_files as f32 / st.file_count as f32
    };
    let content = st.ext_fraction(THROWAWAY_EXT).max(hashlike).min(1.0);
    let shape = match (st.file_count, st.avg_file_size()) {
        (n, avg) if n >= 1000 && avg < 256 * 1024 => 1.0,
        (n, avg) if n >= 100 && avg < 256 * 1024 => 0.6,
        _ => 0.0,
    };
    CacheFeatures {
        name,
        content,
        shape,
        refill: if refilled { 1.0 } else { 0.0 },
    }
}

/// Probability that the folder is disposable cache-like data.
pub fn probability(f: &CacheFeatures) -> f32 {
    let z = -2.2 + 3.2 * f.name + 1.6 * f.content + 0.8 * f.shape + 3.0 * f.refill;
    1.0 / (1.0 + (-z).exp())
}

/// Kind for reporting, falling back to content when the name says nothing.
pub fn kind_for(folder_name: &str, st: &FolderStats) -> CacheKind {
    if let Some((k, _)) = name_signal(folder_name) {
        return k;
    }
    if st.ext_fraction(&["log", "etl"]) > 0.5 {
        CacheKind::Logs
    } else if st.ext_fraction(&["dmp", "mdmp", "hdmp"]) > 0.5 {
        CacheKind::CrashDumps
    } else if st.ext_fraction(&["tmp", "temp"]) > 0.5 {
        CacheKind::Temp
    } else {
        CacheKind::Cache
    }
}

/// Threshold above which a folder is reported as a cache.
pub const REPORT_THRESHOLD: f32 = 0.6;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_signal("GPUCache").unwrap().0, CacheKind::Cache);
        assert_eq!(name_signal("DXCache").unwrap().0, CacheKind::ShaderCache);
        assert_eq!(name_signal("Code Cache").unwrap().0, CacheKind::Cache);
        assert_eq!(name_signal("CrashDumps").unwrap().0, CacheKind::CrashDumps);
        assert_eq!(name_signal("logs").unwrap().0, CacheKind::Logs);
        assert!(name_signal("Package Cache").is_none());
        assert!(name_signal("Saves").is_none());
    }

    #[test]
    fn model_behaviour() {
        let st = FolderStats::default();
        let named = probability(&features("GPUCache", &st, false));
        let plain = probability(&features("Profiles", &st, false));
        let refilled = probability(&features("Profiles", &st, true));
        assert!(named > REPORT_THRESHOLD);
        assert!(plain < 0.2);
        assert!(refilled > REPORT_THRESHOLD);

        let mut hashed = FolderStats {
            file_count: 2000,
            size_bytes: 2000 * 10_000,
            hashlike_files: 1900,
            ..Default::default()
        };
        hashed.ext_bytes.insert(String::new(), hashed.size_bytes);
        let p = probability(&features("Profiles", &hashed, false));
        assert!(p > 0.5, "{p}");
    }
}
