//! Windows UserAssist: per-user launch history kept by Explorer.
//!
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{GUID}\Count`
//! holds one value per launched program or shortcut. Value names are ROT13
//! encoded; on Windows 7 and later each value is 72 bytes:
//!
//! | offset | type     | meaning              |
//! |--------|----------|----------------------|
//! | 4      | u32      | run count            |
//! | 8      | u32      | focus count          |
//! | 12     | u32      | focus time (ms)      |
//! | 60     | FILETIME | last run (UTC)       |

use crate::model::{UsageKey, UsageRecord, UsageSource};

pub fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a' + 13) % 26) + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A' + 13) % 26) + b'A') as char,
            o => o,
        })
        .collect()
}

/// FILETIME (100 ns ticks since 1601) to Unix seconds. Zero means "never".
pub fn filetime_to_unix(ft: u64) -> Option<i64> {
    if ft == 0 {
        return None;
    }
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    (secs > 0).then_some(secs)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub run_count: u32,
    pub focus_ms: u32,
    pub last_run: Option<i64>,
}

pub fn parse_value(encoded_name: &str, data: &[u8]) -> Option<Entry> {
    if data.len() < 68 {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    let ft = u64::from_le_bytes(data[60..68].try_into().unwrap());
    Some(Entry {
        name: rot13(encoded_name),
        run_count: u32_at(4),
        focus_ms: u32_at(12),
        last_run: filetime_to_unix(ft),
    })
}

/// Known-folder GUIDs that UserAssist paths start with, mapped to the
/// environment variable (or fixed suffix) that resolves them.
pub const KNOWN_FOLDERS: &[(&str, KnownFolder)] = &[
    (
        "{6D809377-6AF0-444B-8957-A3773F02200E}",
        KnownFolder::Env("ProgramW6432"),
    ),
    (
        "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}",
        KnownFolder::Env("ProgramFiles(x86)"),
    ),
    (
        "{F38BF404-1D43-42F2-9305-67DE0B28FC23}",
        KnownFolder::Env("SystemRoot"),
    ),
    (
        "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}",
        KnownFolder::EnvJoin("SystemRoot", "System32"),
    ),
    (
        "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}",
        KnownFolder::EnvJoin("SystemRoot", "SysWOW64"),
    ),
    (
        "{0139D44E-6AFE-49F2-8690-3DAFCAE6FFB8}",
        KnownFolder::Shortcuts,
    ),
    (
        "{A77F5D77-2E2B-44C3-A6A2-ABA601054A51}",
        KnownFolder::Shortcuts,
    ),
    (
        "{9E3995AB-1F9C-4F13-B827-48B24B6C7174}",
        KnownFolder::Shortcuts,
    ),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KnownFolder {
    Env(&'static str),
    EnvJoin(&'static str, &'static str),
    /// Start menu / taskbar shortcut folders: only the shortcut name is useful.
    Shortcuts,
}

/// Turn a decoded UserAssist name into a usage key.
/// `env` resolves environment variables (injected for testability).
pub fn to_usage_key(name: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<UsageKey> {
    let mut path = name.to_string();
    if name.starts_with('{') {
        if let Some((guid, kf)) = KNOWN_FOLDERS
            .iter()
            .find(|(g, _)| name.len() >= g.len() && name[..g.len()].eq_ignore_ascii_case(g))
        {
            let rest = &name[guid.len()..];
            match kf {
                KnownFolder::Shortcuts => {
                    let leaf = crate::paths::win_file_name(rest);
                    let stem = crate::paths::stem(leaf).trim();
                    return (!stem.is_empty()).then(|| UsageKey::NameHint(stem.to_string()));
                }
                KnownFolder::Env(v) => path = format!("{}{}", env(v)?, rest),
                KnownFolder::EnvJoin(v, sub) => path = format!("{}\\{}{}", env(v)?, sub, rest),
            }
        } else if name.starts_with("{0139D44E") || name.contains("::") {
            return None;
        } else {
            // Unknown GUID root: keep the executable name.
            let leaf = crate::paths::win_file_name(name);
            return leaf
                .to_lowercase()
                .ends_with(".exe")
                .then(|| UsageKey::ExeName(leaf.to_lowercase()));
        }
    }
    if path.len() > 2 && path.as_bytes()[1] == b':' {
        return Some(UsageKey::ExePath(path));
    }
    if path.starts_with("UEME_") {
        return None;
    }
    // App user model ids such as "Discord.Discord" or "com.squirrel.slack.slack".
    let last = path.rsplit('.').next().unwrap_or(&path).trim();
    (last.len() >= 2).then(|| UsageKey::NameHint(last.to_string()))
}

pub fn to_record(e: &Entry, env: &dyn Fn(&str) -> Option<String>) -> Option<UsageRecord> {
    Some(UsageRecord {
        key: to_usage_key(&e.name, env)?,
        last_run: e.last_run?,
        run_count: Some(e.run_count),
        source: UsageSource::UserAssist,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(v: &str) -> Option<String> {
        match v {
            "ProgramW6432" => Some("C:\\Program Files".into()),
            "SystemRoot" => Some("C:\\Windows".into()),
            _ => None,
        }
    }

    #[test]
    fn rot13_round_trip() {
        assert_eq!(rot13("P:\\Hfref\\qvfpbeq.rkr"), "C:\\Users\\discord.exe");
        assert_eq!(rot13(&rot13("Hello, World 42")), "Hello, World 42");
    }

    #[test]
    fn parses_value_layout() {
        let mut data = vec![0u8; 72];
        data[4..8].copy_from_slice(&7u32.to_le_bytes());
        data[12..16].copy_from_slice(&90_000u32.to_le_bytes());
        // 2024-01-01T00:00:00Z as FILETIME
        let ft: u64 = (1_704_067_200 + 11_644_473_600) * 10_000_000;
        data[60..68].copy_from_slice(&ft.to_le_bytes());
        let e = parse_value(&rot13("C:\\Games\\x.exe"), &data).unwrap();
        assert_eq!(e.run_count, 7);
        assert_eq!(e.focus_ms, 90_000);
        assert_eq!(e.last_run, Some(1_704_067_200));
        assert!(parse_value("x", &[0u8; 16]).is_none());
    }

    #[test]
    fn resolves_known_folders_and_hints() {
        assert_eq!(
            to_usage_key(
                "{6D809377-6AF0-444B-8957-A3773F02200E}\\obs-studio\\bin\\64bit\\obs64.exe",
                &env
            ),
            Some(UsageKey::ExePath(
                "C:\\Program Files\\obs-studio\\bin\\64bit\\obs64.exe".into()
            ))
        );
        assert_eq!(
            to_usage_key(
                "{A77F5D77-2E2B-44C3-A6A2-ABA601054A51}\\Discord Inc\\Discord.lnk",
                &env
            ),
            Some(UsageKey::NameHint("Discord".into()))
        );
        assert_eq!(
            to_usage_key("com.squirrel.slack.slack", &env),
            Some(UsageKey::NameHint("slack".into()))
        );
        assert_eq!(to_usage_key("UEME_CTLSESSION", &env), None);
    }
}
