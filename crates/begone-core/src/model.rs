//! Data the collectors gather about a machine.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Where we learned that an app is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppSource {
    /// Windows "Uninstall" registry keys (what Settings > Apps shows).
    Registry,
    /// A Steam library manifest.
    Steam,
    /// Anything else (fixtures, future collectors).
    Other,
}

/// One installed application or game.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Stable key, e.g. the registry subkey name or `steam:<appid>`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub install_location: Option<PathBuf>,
    /// Lower-case executable file names found in the install folder.
    #[serde(default)]
    pub executables: Vec<String>,
    pub source: AppSource,
    /// Unix seconds.
    #[serde(default)]
    pub install_date: Option<i64>,
    /// Bytes, when the installer recorded it.
    #[serde(default)]
    pub estimated_size: Option<u64>,
}

/// What a usage record points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageKey {
    /// Full path of a launched executable.
    ExePath(String),
    /// Executable file name only (Prefetch gives this).
    ExeName(String),
    /// A display name, e.g. from a Start menu shortcut or an app id.
    NameHint(String),
    /// A Steam app id.
    SteamAppId(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsageSource {
    UserAssist,
    Prefetch,
    Steam,
    Other,
}

impl UsageSource {
    pub fn describe(self) -> &'static str {
        match self {
            UsageSource::UserAssist => "Windows launch history",
            UsageSource::Prefetch => "Windows Prefetch",
            UsageSource::Steam => "Steam's last-played record",
            UsageSource::Other => "usage records",
        }
    }
}

/// One "this thing was last run at" observation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageRecord {
    pub key: UsageKey,
    /// Unix seconds.
    pub last_run: i64,
    #[serde(default)]
    pub run_count: Option<u32>,
    pub source: UsageSource,
}

/// The kind of folder a scan root is. It changes how findings are judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RootKind {
    LocalAppData,
    LocalLow,
    RoamingAppData,
    ProgramData,
    ProgramFiles,
    MyGames,
    SavedGames,
    Temp,
}

impl RootKind {
    /// Roots where game saves and other user data usually live.
    pub fn holds_user_data(self) -> bool {
        matches!(
            self,
            RootKind::MyGames | RootKind::SavedGames | RootKind::LocalLow
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRoot {
    pub kind: RootKind,
    pub path: PathBuf,
}

/// Everything the analyzer needs, gathered by a collector.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub apps: Vec<InstalledApp>,
    pub usage: Vec<UsageRecord>,
    pub roots: Vec<ScanRoot>,
    /// Original paths of items currently held in quarantine. If one of them
    /// exists again, something recreated it, which is strong evidence of a cache.
    #[serde(default)]
    pub quarantined_originals: Vec<PathBuf>,
    /// Collector notes, e.g. "Prefetch needs administrator rights".
    #[serde(default)]
    pub notes: Vec<String>,
}
