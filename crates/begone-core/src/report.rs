//! What a scan produces.

use crate::cache::CacheKind;
use crate::format::{human_bytes, ymd};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FindingKind {
    /// Data left behind by an app that is no longer installed.
    Leftover,
    /// Cache, logs, crash dumps or temp files that rebuild themselves.
    Cache,
    /// An installed app or game that has not been opened in a long time.
    UnusedApp,
    /// A folder no installed app explains, but something still writes to it.
    UnknownActive,
}

impl FindingKind {
    pub fn label(self) -> &'static str {
        match self {
            FindingKind::Leftover => "Leftover",
            FindingKind::Cache => "Cache",
            FindingKind::UnusedApp => "Unused app",
            FindingKind::UnknownActive => "Unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuggestedAction {
    /// Safe to move to the holding area with `begone quarantine`.
    Quarantine,
    /// Remove through Windows Settings > Apps so its uninstaller runs.
    Uninstall,
    /// Look at it yourself; Begone will not suggest moving it.
    ReviewOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub kind: FindingKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<CacheKind>,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub file_count: u64,
    /// 0..1: how sure Begone is that this can go.
    pub confidence: f32,
    /// Installed app it belongs to, or the folder name when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// Unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<i64>,
    /// Unix seconds of the newest file inside.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<i64>,
    /// Plain-language explanation.
    pub reason: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub action: SuggestedAction,
}

impl Finding {
    /// Ranking score: bytes you can expect to get back.
    pub fn expected_bytes(&self) -> f64 {
        self.size_bytes as f64 * f64::from(self.confidence)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Totals {
    pub leftover_bytes: u64,
    pub cache_bytes: u64,
    pub unused_app_bytes: u64,
    pub findings: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub begone_version: String,
    /// Unix seconds.
    pub generated_at: i64,
    pub apps_found: usize,
    pub usage_records: usize,
    /// How many installed apps we have a last-used date for.
    pub apps_with_usage: usize,
    pub folders_examined: usize,
    pub notes: Vec<String>,
    pub totals: Totals,
    pub findings: Vec<Finding>,
}

impl Report {
    pub fn compute_totals(&mut self) {
        let mut t = Totals {
            findings: self.findings.len(),
            ..Default::default()
        };
        for f in &self.findings {
            match f.kind {
                FindingKind::Leftover => t.leftover_bytes += f.size_bytes,
                FindingKind::Cache => t.cache_bytes += f.size_bytes,
                FindingKind::UnusedApp => t.unused_app_bytes += f.size_bytes,
                FindingKind::UnknownActive => {}
            }
        }
        self.totals = t;
    }

    /// Terminal-friendly summary, at most `limit` findings.
    pub fn render_text(&self, limit: usize) -> String {
        let mut s = String::new();
        let t = &self.totals;
        let _ = writeln!(
            s,
            "Begone {} scan, {}",
            self.begone_version,
            ymd(self.generated_at)
        );
        let _ = writeln!(
            s,
            "Looked at {} folders and {} installed apps (last-used dates for {}).",
            self.folders_examined, self.apps_found, self.apps_with_usage
        );
        let _ = writeln!(
            s,
            "Leftovers: {}   Caches: {}   Unused apps: {}\n",
            human_bytes(t.leftover_bytes),
            human_bytes(t.cache_bytes),
            human_bytes(t.unused_app_bytes)
        );
        for f in self.findings.iter().take(limit) {
            let _ = writeln!(
                s,
                "[{}] {:<10} {:>9}  {:>3}%  {}",
                f.id,
                f.kind.label(),
                human_bytes(f.size_bytes),
                (f.confidence * 100.0).round() as u32,
                f.path.display()
            );
            let _ = writeln!(s, "    {}", f.reason);
            for w in &f.warnings {
                let _ = writeln!(s, "    ! {w}");
            }
        }
        if self.findings.len() > limit {
            let _ = writeln!(
                s,
                "\n...and {} more in the JSON report.",
                self.findings.len() - limit
            );
        }
        if !self.notes.is_empty() {
            let _ = writeln!(s, "\nNotes:");
            for n in &self.notes {
                let _ = writeln!(s, "  - {n}");
            }
        }
        s
    }
}
