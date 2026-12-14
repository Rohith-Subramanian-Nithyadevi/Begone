//! Which program uses which folder, from Prefetch.
//!
//! Folder names can lie: a game may keep its data in a folder named after
//! its engine or its studio, and an unrelated folder can share a name with an
//! installed app. Prefetch records the files each program touched when it
//! started, so it answers the question directly: "Windows saw
//! `witcher3.exe` reading `Documents\The Witcher 3` on 2 March".
//!
//! Some programs touch everything (Explorer, antivirus, indexers, backup
//! tools). Their activity says nothing about ownership, so programs that live
//! in `\Windows`, are on a known list, or touched more than
//! [`BROAD_UNITS`] separate data folders are ignored.

use crate::model::ProgramActivity;
use crate::owner::OwnerIndex;
use crate::paths::key_is_same_or_within;
use crate::prefetch::strip_drive;
use std::collections::HashSet;

/// A program that touched more distinct data folders than this is a
/// system-wide tool, not an owner.
pub const BROAD_UNITS: usize = 12;

const SYSTEM_TOOLS: &[&str] = &[
    "explorer.exe",
    "svchost.exe",
    "dllhost.exe",
    "rundll32.exe",
    "runtimebroker.exe",
    "taskhostw.exe",
    "backgroundtaskhost.exe",
    "searchprotocolhost.exe",
    "searchindexer.exe",
    "msmpeng.exe",
    "mpcmdrun.exe",
    "consent.exe",
    "mmc.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "everything.exe",
    "begone.exe",
    "windirstat.exe",
    "wiztree64.exe",
    "treesizefree.exe",
    "7zfm.exe",
    "7zg.exe",
    "winrar.exe",
];

/// The unit a touched directory belongs to: the first folder under a data
/// root (`\users\x\appdata\roaming\discord`), or `None` outside data roots.
pub fn data_unit(dir: &str) -> Option<String> {
    let parts: Vec<&str> = dir.split('\\').filter(|p| !p.is_empty()).collect();
    let cut = |n: usize| (parts.len() > n).then(|| format!("\\{}", parts[..=n].join("\\")));
    match parts.as_slice() {
        ["users", _, "appdata", "local" | "roaming" | "locallow", ..] => cut(4),
        ["users", _, "documents", "my games", ..] => cut(4),
        ["users", _, "saved games", ..] => cut(3),
        ["programdata", ..] => cut(1),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    /// Program file name, lower case.
    pub program: String,
    /// Installed app the program belongs to, if any.
    pub app: Option<usize>,
    pub last_run: i64,
}

struct Prog {
    name: String,
    app: Option<usize>,
    last_run: i64,
}

pub struct ActivityIndex {
    progs: Vec<Prog>,
    /// (volume-relative directory, program index)
    touches: Vec<(String, usize)>,
}

fn is_system(a: &ProgramActivity) -> bool {
    SYSTEM_TOOLS.contains(&a.exe_name.as_str())
        || a.exe_path
            .as_deref()
            .is_some_and(|p| p.starts_with("\\windows\\"))
}

impl ActivityIndex {
    pub fn new(acts: &[ProgramActivity], index: &OwnerIndex) -> Self {
        let mut progs = Vec::new();
        let mut touches = Vec::new();
        for a in acts {
            if is_system(a) {
                continue;
            }
            let units: HashSet<String> = a.dirs.iter().filter_map(|d| data_unit(d)).collect();
            if units.len() > BROAD_UNITS {
                continue;
            }
            let app = a
                .exe_path
                .as_deref()
                .and_then(|p| index.app_containing_volume(p));
            let i = progs.len();
            progs.push(Prog {
                name: a.exe_name.clone(),
                app,
                last_run: a.last_run,
            });
            // Lookups only ever ask about folders inside scan roots, so a
            // game touching `\windows\system32` never counts as evidence.
            touches.extend(a.dirs.iter().map(|d| (d.clone(), i)));
        }
        ActivityIndex { progs, touches }
    }

    pub fn is_empty(&self) -> bool {
        self.progs.is_empty()
    }

    /// Programs that touched `folder_key` (a path key with or without a
    /// drive) or anything inside it, newest first, one entry per program.
    pub fn users_of(&self, folder_key: &str) -> Vec<Evidence> {
        let vol = strip_drive(folder_key);
        let mut seen = HashSet::new();
        let mut out: Vec<Evidence> = self
            .touches
            .iter()
            .filter(|(d, _)| key_is_same_or_within(d, vol))
            .filter(|(_, i)| seen.insert(*i))
            .map(|(_, i)| {
                let p = &self.progs[*i];
                Evidence {
                    program: p.name.clone(),
                    app: p.app,
                    last_run: p.last_run,
                }
            })
            .collect();
        out.sort_by_key(|e| std::cmp::Reverse(e.last_run));
        out
    }

    /// Installed app with the strongest activity claim on a folder: the one
    /// whose program used it most recently.
    pub fn owner_of(&self, folder_key: &str) -> Option<usize> {
        self.users_of(folder_key).into_iter().find_map(|e| e.app)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AppSource, InstalledApp};
    use std::path::PathBuf;

    fn act(exe: &str, path: Option<&str>, dirs: &[&str], t: i64) -> ProgramActivity {
        ProgramActivity {
            exe_path: path.map(Into::into),
            exe_name: exe.into(),
            last_run: t,
            run_count: None,
            dirs: dirs.iter().map(|d| d.to_string()).collect(),
        }
    }

    #[test]
    fn units() {
        assert_eq!(
            data_unit("\\users\\r\\appdata\\roaming\\discord\\cache").as_deref(),
            Some("\\users\\r\\appdata\\roaming\\discord")
        );
        assert_eq!(data_unit("\\users\\r\\appdata\\roaming").as_deref(), None);
        assert_eq!(
            data_unit("\\programdata\\epic\\x").as_deref(),
            Some("\\programdata\\epic")
        );
        assert_eq!(
            data_unit("\\users\\r\\saved games\\cdpr").as_deref(),
            Some("\\users\\r\\saved games\\cdpr")
        );
        assert_eq!(data_unit("\\windows\\system32"), None);
    }

    #[test]
    fn owner_from_activity_and_broad_tools_ignored() {
        let apps = vec![InstalledApp {
            id: "w3".into(),
            name: "The Witcher 3".into(),
            publisher: None,
            install_location: Some(PathBuf::from("D:\\Games\\Witcher 3")),
            executables: vec![],
            source: AppSource::Other,
            install_date: None,
            estimated_size: None,
            package_family: None,
        }];
        let idx = OwnerIndex::new(&apps);
        let many: Vec<String> = (0..20)
            .map(|i| format!("\\users\\r\\appdata\\local\\app{i}"))
            .collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let acts = vec![
            act(
                "witcher3.exe",
                Some("\\games\\witcher 3\\bin\\x64\\witcher3.exe"),
                &["\\users\\r\\documents\\my games\\cdpr\\settings"],
                200,
            ),
            act(
                "explorer.exe",
                Some("\\windows\\explorer.exe"),
                &["\\users\\r\\documents\\my games\\cdpr"],
                300,
            ),
            act("backup.exe", Some("\\tools\\backup.exe"), &many, 400),
            act(
                "portable.exe",
                Some("\\tools\\portable.exe"),
                &["\\users\\r\\appdata\\roaming\\portable"],
                100,
            ),
        ];
        let ai = ActivityIndex::new(&acts, &idx);
        assert_eq!(
            ai.owner_of("c:\\users\\r\\documents\\my games\\cdpr"),
            Some(0)
        );
        assert!(ai.users_of("c:\\users\\r\\appdata\\local\\app3").is_empty());
        let p = ai.users_of("c:\\users\\r\\appdata\\roaming\\portable");
        assert_eq!((p[0].program.as_str(), p[0].app), ("portable.exe", None));
    }
}
