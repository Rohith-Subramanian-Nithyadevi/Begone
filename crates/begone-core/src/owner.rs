//! Owner mapping: which installed app does a data folder belong to?
//!
//! This is the core of leftover detection. A folder with no plausible owner
//! that has not changed in months is almost always left behind by an app that
//! was uninstalled. The matcher combines several kinds of evidence and keeps
//! the strongest one:
//!
//! | evidence                                    | score       |
//! |---------------------------------------------|-------------|
//! | folder is inside the app's install location | 1.00        |
//! | folder name equals app name / install leaf  | 0.95        |
//! | folder name equals one of its executables   | 0.90        |
//! | one name is a prefix of the other           | 0.60 - 0.85 |
//! | rarity-weighted word overlap                | up to 0.75  |
//!
//! Word overlap is weighted by how rare a word is among installed apps
//! (an IDF-style weight), so "studio" or "games" counting as shared words
//! does not make two unrelated names look alike. A parent folder that matches
//! the app's publisher adds 0.10, which resolves "Publisher\Product" layouts.

use crate::model::InstalledApp;
use crate::normalize::{compact, tokens};
use crate::paths::{key_is_same_or_within, key_is_within, path_key, stem, win_file_name};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Score at or above which a folder counts as owned.
pub const OWNED: f32 = 0.75;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchBasis {
    InstallLocation,
    ExactName,
    Executable,
    NamePrefix,
    WordOverlap,
    /// Prefetch shows the app's program reading or writing inside the folder.
    Activity,
}

impl MatchBasis {
    pub fn describe(self) -> &'static str {
        match self {
            MatchBasis::InstallLocation => "inside its install folder",
            MatchBasis::ExactName => "same name",
            MatchBasis::Executable => "named after its program file",
            MatchBasis::NamePrefix => "similar name",
            MatchBasis::WordOverlap => "shares rare words with its name",
            MatchBasis::Activity => "Windows saw its program use the folder",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OwnerMatch {
    /// Index into the app list the index was built from.
    pub app: usize,
    pub score: f32,
    pub basis: MatchBasis,
}

struct Entry {
    name_c: String,
    name_t: HashSet<String>,
    pub_c: Option<String>,
    pub_t: HashSet<String>,
    leaf_c: Option<String>,
    exe_c: Vec<String>,
    install_key: Option<String>,
}

pub struct OwnerIndex {
    entries: Vec<Entry>,
    df: HashMap<String, usize>,
    publishers: HashSet<String>,
}

impl OwnerIndex {
    pub fn new(apps: &[InstalledApp]) -> Self {
        let entries: Vec<Entry> = apps
            .iter()
            .map(|a| Entry {
                name_c: compact(&a.name),
                name_t: tokens(&a.name).into_iter().collect(),
                pub_c: a.publisher.as_deref().map(compact).filter(|s| s.len() >= 2),
                pub_t: a
                    .publisher
                    .as_deref()
                    .map(tokens)
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
                leaf_c: a
                    .install_location
                    .as_deref()
                    .map(|p| compact(win_file_name(&p.to_string_lossy())))
                    .filter(|s| s.len() >= 2),
                exe_c: a
                    .executables
                    .iter()
                    .map(|e| compact(stem(e)))
                    .filter(|s| s.len() >= 3)
                    .collect(),
                install_key: a
                    .install_location
                    .as_deref()
                    .map(path_key)
                    .filter(|k| k.len() > 3),
            })
            .collect();
        let mut df: HashMap<String, usize> = HashMap::new();
        for e in &entries {
            for t in &e.name_t {
                *df.entry(t.clone()).or_default() += 1;
            }
        }
        let publishers = entries.iter().filter_map(|e| e.pub_c.clone()).collect();
        OwnerIndex {
            entries,
            df,
            publishers,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// True when a folder name is the publisher of some installed app.
    pub fn is_publisher(&self, folder_name: &str) -> bool {
        self.publishers.contains(&compact(folder_name))
    }

    fn weight(&self, t: &str) -> f32 {
        let df = (*self.df.get(t).unwrap_or(&1)).max(1) as f32;
        1.0 / (1.0 + df.ln())
    }

    /// Best owner for a folder on disk.
    pub fn match_folder(&self, folder: &Path, parent_hint: Option<&str>) -> Option<OwnerMatch> {
        // Windows-style splitting so fixtures with backslashes work on any host.
        let full = folder.to_string_lossy();
        let name = win_file_name(&full);
        if name.is_empty() {
            return None;
        }
        self.best(name, Some(&path_key(folder)), parent_hint)
    }

    /// Best owner for a bare name (shortcut name, app id, executable stem).
    pub fn match_name(&self, name: &str) -> Option<OwnerMatch> {
        self.best(name, None, None)
    }

    /// App whose install folder contains `path` (longest install path wins).
    pub fn app_containing(&self, path_key_str: &str) -> Option<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let ik = e.install_key.as_deref()?;
                key_is_same_or_within(path_key_str, ik).then_some((i, ik.len()))
            })
            .max_by_key(|&(_, len)| len)
            .map(|(i, _)| i)
    }

    /// Same as [`Self::app_containing`] for a volume-relative path
    /// (`\games\x\x.exe`), which Prefetch and BAM record instead of a drive.
    pub fn app_containing_volume(&self, vol_key: &str) -> Option<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let ik = crate::prefetch::strip_drive(e.install_key.as_deref()?);
                (ik.len() > 1 && key_is_same_or_within(vol_key, ik)).then_some((i, ik.len()))
            })
            .max_by_key(|&(_, len)| len)
            .map(|(i, _)| i)
    }

    fn best(&self, name: &str, key: Option<&str>, parent_hint: Option<&str>) -> Option<OwnerMatch> {
        let fc = compact(name);
        let ft: HashSet<String> = tokens(name).into_iter().collect();
        let parent_c = parent_hint.map(compact).filter(|s| s.len() >= 2);
        let ft_weight: f32 = ft.iter().map(|t| self.weight(t)).sum();

        let mut best: Option<OwnerMatch> = None;
        for (i, e) in self.entries.iter().enumerate() {
            let parent_is_publisher = parent_c.is_some() && parent_c == e.pub_c;
            let mut score = 0.0_f32;
            let mut basis = MatchBasis::WordOverlap;
            let mut consider = |s: f32, b: MatchBasis| {
                if s > score {
                    score = s;
                    basis = b;
                }
            };

            if let (Some(k), Some(ik)) = (key, e.install_key.as_deref()) {
                if key_is_same_or_within(k, ik) {
                    consider(1.0, MatchBasis::InstallLocation);
                } else if key_is_within(ik, k) {
                    // The folder holds the install folder ("Program Files\Ubisoft").
                    consider(0.97, MatchBasis::InstallLocation);
                }
            }
            if fc.len() >= 2 {
                if fc == e.name_c || e.leaf_c.as_deref() == Some(fc.as_str()) {
                    consider(0.95, MatchBasis::ExactName);
                }
                if e.exe_c.contains(&fc) {
                    consider(0.90, MatchBasis::Executable);
                }
                if fc.len() >= 4
                    && e.name_c.len() >= 4
                    && fc != e.name_c
                    && (e.name_c.starts_with(&fc) || fc.starts_with(&e.name_c))
                {
                    let (s, l) = if fc.len() < e.name_c.len() {
                        (fc.len(), e.name_c.len())
                    } else {
                        (e.name_c.len(), fc.len())
                    };
                    consider(0.60 + 0.25 * (s as f32 / l as f32), MatchBasis::NamePrefix);
                }
                if ft_weight > 0.0 && !e.name_t.is_empty() {
                    let common: Vec<&String> = ft.intersection(&e.name_t).collect();
                    if common.iter().any(|t| t.len() >= 3) {
                        let c: f32 = common.iter().map(|t| self.weight(t)).sum::<f32>() / ft_weight;
                        // Under "Publisher\Product", the publisher's words in the app
                        // name are already accounted for by the parent folder.
                        let product: HashSet<&String> = if parent_is_publisher {
                            let p: HashSet<&String> = e.name_t.difference(&e.pub_t).collect();
                            if p.is_empty() {
                                e.name_t.iter().collect()
                            } else {
                                p
                            }
                        } else {
                            e.name_t.iter().collect()
                        };
                        let covered = common.iter().filter(|t| product.contains(*t)).count();
                        let r = covered as f32 / product.len() as f32;
                        consider(0.75 * c * (0.5 + 0.5 * r), MatchBasis::WordOverlap);
                    }
                }
            }
            if score <= 0.0 {
                continue;
            }
            if score < 1.0 && parent_is_publisher {
                score = (score + 0.10).min(0.99);
            }
            if best.is_none_or(|b| score > b.score) {
                best = Some(OwnerMatch {
                    app: i,
                    score,
                    basis,
                });
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AppSource;
    use std::path::PathBuf;

    fn app(name: &str, publisher: Option<&str>, loc: Option<&str>, exes: &[&str]) -> InstalledApp {
        InstalledApp {
            id: name.to_string(),
            name: name.to_string(),
            publisher: publisher.map(str::to_string),
            install_location: loc.map(PathBuf::from),
            executables: exes.iter().map(|s| s.to_string()).collect(),
            source: AppSource::Registry,
            install_date: None,
            estimated_size: None,
            package_family: None,
        }
    }

    fn apps() -> Vec<InstalledApp> {
        vec![
            app(
                "Discord",
                Some("Discord Inc."),
                Some("C:\\Users\\r\\AppData\\Local\\Discord"),
                &["discord.exe"],
            ),
            app(
                "OBS Studio",
                Some("OBS Project"),
                Some("C:\\Program Files\\obs-studio"),
                &["obs64.exe"],
            ),
            app(
                "Visual Studio Code",
                Some("Microsoft Corporation"),
                Some("C:\\Program Files\\Microsoft VS Code"),
                &["code.exe"],
            ),
            app("Android Studio", Some("Google LLC"), None, &[]),
            app(
                "Hollow Knight",
                None,
                Some("D:\\Steam\\steamapps\\common\\Hollow Knight"),
                &["hollow_knight.exe"],
            ),
            app("Ubisoft Connect", Some("Ubisoft"), None, &["upc.exe"]),
        ]
    }

    #[test]
    fn install_location_wins() {
        let idx = OwnerIndex::new(&apps());
        let m = idx
            .match_folder(
                &PathBuf::from("C:\\Users\\r\\AppData\\Local\\Discord"),
                None,
            )
            .unwrap();
        assert_eq!((m.app, m.basis), (0, MatchBasis::InstallLocation));
    }

    #[test]
    fn exact_and_install_leaf_names() {
        let idx = OwnerIndex::new(&apps());
        let m = idx
            .match_folder(&PathBuf::from("C:\\x\\Roaming\\obs-studio"), None)
            .unwrap();
        assert_eq!(m.app, 1);
        assert!(m.score >= 0.9);
        let m = idx
            .match_folder(&PathBuf::from("C:\\x\\Roaming\\Code"), None)
            .unwrap();
        assert_eq!((m.app, m.basis), (2, MatchBasis::Executable));
    }

    #[test]
    fn common_words_do_not_create_owners() {
        let idx = OwnerIndex::new(&apps());
        // "Studio" alone is shared by three apps, so it is a weak word.
        let m = idx.match_folder(&PathBuf::from("C:\\x\\Local\\Studio"), None);
        assert!(m.is_none_or(|m| m.score < OWNED), "{m:?}");
        // A folder from an uninstalled game matches nothing.
        assert!(idx
            .match_folder(
                &PathBuf::from("C:\\x\\LocalLow\\Team Cherry\\Silksong"),
                None
            )
            .is_none());
    }

    #[test]
    fn publisher_parent_boosts_product_match() {
        let idx = OwnerIndex::new(&apps());
        assert!(idx.is_publisher("Ubisoft"));
        let plain = idx.match_name("Connect").map_or(0.0, |m| m.score);
        let hinted = idx
            .match_folder(
                &PathBuf::from("C:\\x\\Local\\Ubisoft\\Connect"),
                Some("Ubisoft"),
            )
            .unwrap();
        assert!(hinted.score > plain);
        assert!(hinted.score >= OWNED);
        assert_eq!(hinted.app, 5);
    }

    #[test]
    fn steam_game_folder_matches() {
        let idx = OwnerIndex::new(&apps());
        let m = idx
            .match_folder(
                &PathBuf::from("C:\\x\\LocalLow\\Team Cherry\\Hollow Knight"),
                Some("Team Cherry"),
            )
            .unwrap();
        assert_eq!(m.app, 4);
        assert!(m.score >= OWNED);
    }

    #[test]
    fn parent_of_install_folder_is_owned() {
        let mut a = apps();
        a.push(app(
            "Ubisoft Connect",
            Some("Ubisoft"),
            Some("C:\\Program Files (x86)\\Ubisoft\\Ubisoft Game Launcher"),
            &[],
        ));
        let idx = OwnerIndex::new(&a);
        let m = idx
            .match_folder(&PathBuf::from("C:\\Program Files (x86)\\Ubisoft"), None)
            .unwrap();
        assert_eq!(m.basis, MatchBasis::InstallLocation);
    }

    #[test]
    fn longest_install_path_contains() {
        let idx = OwnerIndex::new(&apps());
        let k = path_key(&PathBuf::from(
            "C:\\Program Files\\obs-studio\\bin\\64bit\\obs64.exe",
        ));
        assert_eq!(idx.app_containing(&k), Some(1));
        let k = path_key(&PathBuf::from("C:\\Program Files\\Other\\x.exe"));
        assert_eq!(idx.app_containing(&k), None);
    }
}
