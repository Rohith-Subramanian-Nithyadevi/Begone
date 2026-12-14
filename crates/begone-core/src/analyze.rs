//! Turning a [`SystemSnapshot`] into ranked, explained findings.
//!
//! For every scan root:
//! 1. Each top-level folder is matched to an installed app ([`OwnerIndex`]).
//!    Unmatched folders whose children match an app, or whose name is a known
//!    publisher, are treated as "Publisher\Product" containers and judged one
//!    level down.
//! 2. Owned folders are searched for cache-like sub-folders.
//! 3. Unowned folders that have not changed for `stale_days` become leftover
//!    candidates. Their confidence drops when there are signs of user data
//!    (saves), programs (portable apps) or a near-miss owner.
//! 4. Installed apps whose last launch is older than `unused_app_days` are
//!    reported with their install size plus the data folders matched to them.

use crate::activity::ActivityIndex;
use crate::cache::{self, CacheKind, REPORT_THRESHOLD};
use crate::format::{days_between, human_age_days, human_bytes, plural, ymd, DAY};
use crate::model::{
    AppSource, InstalledApp, RootKind, ScanRoot, SystemSnapshot, UsageKey, UsageSource,
};
use crate::owner::{MatchBasis, OwnerIndex, OwnerMatch, OWNED};
use crate::paths::{key_is_within, path_key, stem, win_file_name};
use crate::protect::is_protected;
use crate::quarantine::path_id;
use crate::report::{Finding, FindingKind, Report, SuggestedAction};
use crate::walk::{find_dirs, folder_stats, subdirs, FolderStats, WalkOptions};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    /// Unix seconds treated as "now".
    pub now: i64,
    /// Unowned folders untouched for this many days are leftover candidates.
    pub stale_days: i64,
    /// Apps not launched for this many days are reported as unused.
    pub unused_app_days: i64,
    /// Findings smaller than this are dropped.
    pub min_size: u64,
    /// Also report unowned folders that are still being written to.
    pub include_unknown: bool,
    /// Walk install folders to size unused apps that did not record a size.
    pub measure_unused_apps: bool,
    pub walk: WalkOptions,
}

impl AnalyzeOptions {
    pub fn new(now: i64) -> Self {
        AnalyzeOptions {
            now,
            stale_days: 90,
            unused_app_days: 180,
            min_size: 10 * 1024 * 1024,
            include_unknown: false,
            measure_unused_apps: true,
            walk: WalkOptions::default(),
        }
    }
}

/// Most recent launch per app, from all usage sources.
pub fn resolve_usage(snap: &SystemSnapshot, index: &OwnerIndex) -> Vec<Option<(i64, UsageSource)>> {
    let apps = &snap.apps;
    let by_exe = |exe: &str| -> Option<usize> {
        let exe = exe.to_lowercase();
        let hits: Vec<usize> = apps
            .iter()
            .enumerate()
            .filter(|(_, a)| a.executables.contains(&exe))
            .map(|(i, _)| i)
            .collect();
        match hits.as_slice() {
            [one] => Some(*one),
            [] => index
                .match_name(stem(&exe))
                .filter(|m| m.score >= 0.9)
                .map(|m| m.app),
            _ => None, // "launcher.exe" in five apps tells us nothing
        }
    };
    let mut out: Vec<Option<(i64, UsageSource)>> = vec![None; apps.len()];
    for r in &snap.usage {
        let app = match &r.key {
            UsageKey::ExePath(p) => index
                .app_containing(&path_key(Path::new(p)))
                .or_else(|| by_exe(win_file_name(p))),
            UsageKey::ExeName(n) => by_exe(n),
            UsageKey::NameHint(n) => index
                .match_name(n)
                .filter(|m| m.score >= 0.9)
                .map(|m| m.app),
            UsageKey::SteamAppId(id) => {
                let want = format!("steam:{id}");
                apps.iter().position(|a| a.id == want)
            }
            UsageKey::VolumePath(p) => index
                .app_containing_volume(p)
                .or_else(|| by_exe(win_file_name(p))),
            UsageKey::PackageFamily(f) => apps
                .iter()
                .position(|a| a.package_family.as_deref() == Some(f.as_str())),
        };
        if let Some(i) = app {
            if out[i].is_none_or(|(t, _)| r.last_run > t) {
                out[i] = Some((r.last_run, r.source));
            }
        }
    }
    out
}

struct Analyzer<'a> {
    snap: &'a SystemSnapshot,
    opts: &'a AnalyzeOptions,
    index: OwnerIndex,
    activity: ActivityIndex,
    refilled: Vec<PathBuf>,
    reported: HashSet<String>,
    findings: Vec<Finding>,
    app_data: Vec<Vec<(PathBuf, u64)>>,
    examined: usize,
}

fn quoted(s: &str) -> String {
    format!("\u{201c}{s}\u{201d}")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

impl<'a> Analyzer<'a> {
    fn app(&self, i: usize) -> &'a InstalledApp {
        &self.snap.apps[i]
    }

    fn push(&mut self, f: Finding) {
        if self.reported.insert(path_key(&f.path)) || f.kind == FindingKind::UnusedApp {
            self.findings.push(f);
        }
    }

    fn scan_root(&mut self, root: &ScanRoot) {
        match root.kind {
            RootKind::Temp => self.temp(root),
            RootKind::StorePackages => self.store_packages(root),
            _ => {
                for child in subdirs(&root.path) {
                    let name = child
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if is_protected(&name) {
                        continue;
                    }
                    self.top(&child, &name, root);
                }
            }
        }
    }

    fn top(&mut self, dir: &Path, name: &str, root: &ScanRoot) {
        let m = self.index.match_folder(dir, None);
        if m.is_some_and(|m| m.score >= OWNED) || root.kind == RootKind::ProgramFiles {
            return self.unit(dir, name, m, None, root);
        }
        let kids: Vec<(PathBuf, Option<OwnerMatch>)> = subdirs(dir)
            .into_iter()
            .map(|k| {
                let km = self.index.match_folder(&k, Some(name));
                (k, km)
            })
            .collect();
        let is_container = self.index.is_publisher(name)
            || kids
                .iter()
                .any(|(_, km)| km.is_some_and(|x| x.score >= OWNED));
        if is_container && !kids.is_empty() && cache::name_signal(name).is_none() {
            for (k, km) in kids {
                let kname = k
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                if !is_protected(&kname) {
                    self.unit(&k, &kname, km, Some(name), root);
                }
            }
        } else {
            self.unit(dir, name, m, None, root);
        }
    }

    fn unit(
        &mut self,
        dir: &Path,
        name: &str,
        m: Option<OwnerMatch>,
        vendor: Option<&str>,
        root: &ScanRoot,
    ) {
        self.examined += 1;
        let key = path_key(dir);
        let st = folder_stats(dir, &self.opts.walk);
        let users = if root.kind == RootKind::ProgramFiles {
            Vec::new()
        } else {
            self.activity.users_of(&key)
        };
        let owned = m.filter(|m| m.score >= OWNED).or_else(|| {
            users.iter().find_map(|u| u.app).map(|app| OwnerMatch {
                app,
                score: 0.92,
                basis: MatchBasis::Activity,
            })
        });
        let label = match (owned, vendor) {
            (Some(o), _) => self.app(o.app).name.clone(),
            (None, Some(v)) => format!("{v}\\{name}"),
            (None, None) => name.to_string(),
        };

        let refilled = self.refilled.iter().any(|p| path_key(p) == key);
        if refilled || cache::name_signal(name).is_some() {
            self.cache_finding(dir, name, &st, refilled, &label);
            return;
        }
        if let Some(o) = owned {
            if root.kind != RootKind::ProgramFiles {
                self.app_data[o.app].push((dir.to_path_buf(), st.size_bytes));
                self.cache_scan(dir, &label);
            }
            return;
        }
        if st.file_count == 0 {
            return;
        }
        let age = st
            .newest_mtime
            .map_or(0, |t| days_between(t, self.opts.now));
        // A program that is not an installed app (a portable tool, a game run
        // from a folder) used it recently: it is in use, whatever its age.
        let recent_user = users
            .first()
            .filter(|u| days_between(u.last_run, self.opts.now) < self.opts.stale_days);
        if age >= self.opts.stale_days && recent_user.is_none() {
            let mut extra = Vec::new();
            let mut boost = 0.0;
            if let Some(u) = users.first() {
                extra.push(format!(
                    "Windows last saw {} use it on {}, and that program is no longer installed.",
                    u.program,
                    ymd(u.last_run)
                ));
                boost = 0.05;
            }
            self.leftover(dir, &label, &st, age, m, root, extra, boost);
        } else {
            if self.opts.include_unknown {
                self.push(Finding {
                    id: path_id(dir),
                    kind: FindingKind::UnknownActive,
                    category: None,
                    path: dir.to_path_buf(),
                    size_bytes: st.size_bytes,
                    file_count: st.file_count,
                    confidence: 0.1,
                    owner: Some(label.clone()),
                    last_used: None,
                    last_modified: st.newest_mtime,
                    reason: match recent_user {
                        Some(u) => format!(
                            "No installed app matches {}, but Windows saw {} use it on {}, so it is still in use.",
                            quoted(&label),
                            u.program,
                            ymd(u.last_run)
                        ),
                        None => format!(
                            "No installed app matches {}, but something changed it {} ago, so it is still in use.",
                            quoted(&label),
                            human_age_days(age)
                        ),
                    },
                    warnings: Vec::new(),
                    action: SuggestedAction::ReviewOnly,
                });
            }
            self.cache_scan(dir, &label);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn leftover(
        &mut self,
        dir: &Path,
        label: &str,
        st: &FolderStats,
        age: i64,
        m: Option<OwnerMatch>,
        root: &ScanRoot,
        extra: Vec<String>,
        boost: f32,
    ) {
        let stale = self.opts.stale_days;
        let span = (365 - stale).max(1) as f32;
        let mut c = 0.55 + 0.30 * ((age - stale) as f32 / span).clamp(0.0, 1.0) + boost;
        let mut warnings = Vec::new();
        if st.size_bytes > 100 * 1024 * 1024 {
            c += 0.05;
        }
        if let Some(m) = m {
            c -= 0.4 * m.score;
            warnings.push(format!(
                "Its name is close to {}, which is installed. Check that it is not that app's data.",
                quoted(&self.app(m.app).name)
            ));
        }
        if st.exe_files > 0 {
            c -= 0.15;
            warnings.push(
                "It contains programs (.exe files), so it may be a portable app you run directly."
                    .into(),
            );
        }
        if st.save_like_files > 0 || root.kind.holds_user_data() {
            c -= 0.10;
            warnings.push(
                "It may hold saved games or other files you made. Look inside before moving it."
                    .into(),
            );
        }
        let c = c.clamp(0.05, 0.97);
        let last = st
            .newest_mtime
            .map(|t| format!(" (last change {})", ymd(t)))
            .unwrap_or_default();
        let mut reason = format!(
            "No installed app matches {}. Nothing inside has changed in {}{}. {} in {}.",
            quoted(label),
            human_age_days(age),
            last,
            human_bytes(st.size_bytes),
            plural(st.file_count as i64, "file")
        );
        for e in extra {
            reason.push(' ');
            reason.push_str(&e);
        }
        self.push(Finding {
            id: path_id(dir),
            kind: FindingKind::Leftover,
            category: None,
            path: dir.to_path_buf(),
            size_bytes: st.size_bytes,
            file_count: st.file_count,
            confidence: c,
            owner: Some(label.to_string()),
            last_used: None,
            last_modified: st.newest_mtime,
            reason,
            warnings,
            action: if c >= 0.5 {
                SuggestedAction::Quarantine
            } else {
                SuggestedAction::ReviewOnly
            },
        });
    }

    fn cache_scan(&mut self, dir: &Path, owner: &str) {
        for c in find_dirs(dir, 6, |n| cache::name_signal(n).is_some()) {
            let name = c
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let st = folder_stats(&c, &self.opts.walk);
            let refilled = self.refilled.iter().any(|p| path_key(p) == path_key(&c));
            self.cache_finding(&c, &name, &st, refilled, owner);
        }
        // Folders that came back after quarantine, even without a cache-like name.
        let key = path_key(dir);
        let back: Vec<PathBuf> = self
            .refilled
            .iter()
            .filter(|p| key_is_within(&path_key(p), &key))
            .cloned()
            .collect();
        for p in back {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let st = folder_stats(&p, &self.opts.walk);
            self.cache_finding(&p, &name, &st, true, owner);
        }
    }

    fn cache_finding(
        &mut self,
        dir: &Path,
        name: &str,
        st: &FolderStats,
        refilled: bool,
        owner: &str,
    ) {
        if st.file_count == 0 {
            return;
        }
        let f = cache::features(name, st, refilled);
        let mut p = cache::probability(&f);
        let mut warnings = Vec::new();
        if st.save_like_files > 0 {
            p *= 0.6;
            warnings.push("Some files inside look like saves. Look before moving it.".into());
        }
        if p < REPORT_THRESHOLD {
            return;
        }
        let kind = cache::kind_for(name, st);
        let newest_age = st.newest_mtime.map(|t| days_between(t, self.opts.now));
        if newest_age.is_some_and(|d| d < 1) {
            warnings.push(format!(
                "{} wrote to it today. Close {} before moving it.",
                owner, owner
            ));
        }
        let mut reason = format!(
            "{} for {}: {} in {}",
            capitalize(kind.describe()),
            quoted(owner),
            human_bytes(st.size_bytes),
            plural(st.file_count as i64, "file")
        );
        if let Some(d) = newest_age {
            reason.push_str(&format!(", newest change {} ago", human_age_days(d)));
        }
        reason.push_str(". ");
        reason.push_str(kind.regenerates());
        if refilled {
            reason.push_str(" It came back after you moved it to the holding area, so something rebuilds it automatically.");
        }
        self.push(Finding {
            id: path_id(dir),
            kind: FindingKind::Cache,
            category: Some(kind),
            path: dir.to_path_buf(),
            size_bytes: st.size_bytes,
            file_count: st.file_count,
            confidence: p,
            owner: Some(owner.to_string()),
            last_used: None,
            last_modified: st.newest_mtime,
            reason,
            warnings,
            action: SuggestedAction::Quarantine,
        });
    }

    /// `%LOCALAPPDATA%\Packages`. Each folder is named after a Store package
    /// family, so ownership is exact rather than guessed from names.
    fn store_packages(&mut self, root: &ScanRoot) {
        for dir in subdirs(&root.path) {
            let name = win_file_name(&dir.to_string_lossy()).to_string();
            if is_protected(&name) {
                continue;
            }
            let family = name.to_lowercase();
            let owner = self
                .snap
                .apps
                .iter()
                .position(|a| a.package_family.as_deref() == Some(family.as_str()));
            let pkg = name.split('_').next().unwrap_or(&name).to_string();
            let label = owner.map_or_else(
                || crate::launchers::package_display_name(None, &pkg),
                |i| self.app(i).name.clone(),
            );
            self.examined += 1;
            if let Some(i) = owner {
                let st = folder_stats(&dir, &self.opts.walk);
                self.app_data[i].push((dir.clone(), st.size_bytes));
                // Only folders Windows itself treats as disposable. LocalCache
                // is NOT one of them: apps keep real data there.
                for sub in ["TempState", "AC\\INetCache", "AC\\Temp"] {
                    let p = sub.split('\\').fold(dir.clone(), |p, part| p.join(part));
                    if p.is_dir() {
                        let st = folder_stats(&p, &self.opts.walk);
                        let n = win_file_name(sub).to_string();
                        self.cache_finding(&p, &n, &st, false, &label);
                    }
                }
                continue;
            }
            if !self.snap.store_inventory || pkg.is_empty() {
                continue;
            }
            let st = folder_stats(&dir, &self.opts.walk);
            if st.file_count == 0 {
                continue;
            }
            let age = st
                .newest_mtime
                .map_or(0, |t| days_between(t, self.opts.now));
            if age < self.opts.stale_days {
                continue;
            }
            let mut extra = vec![format!(
                "It belongs to the Store package {}, which is not installed for you any more.",
                quoted(&pkg)
            )];
            if dir.join("LocalState").is_dir() {
                extra.push(
                    "Store apps keep their settings and files in LocalState inside it.".into(),
                );
            }
            self.leftover(&dir, &label, &st, age, None, root, extra, 0.10);
        }
    }

    fn temp(&mut self, root: &ScanRoot) {
        self.examined += 1;
        let opts = WalkOptions {
            only_older_than: Some(self.opts.now - 7 * DAY),
            ..self.opts.walk.clone()
        };
        let st = folder_stats(&root.path, &opts);
        if st.file_count == 0 {
            return;
        }
        self.push(Finding {
            id: path_id(&root.path),
            kind: FindingKind::Cache,
            category: Some(CacheKind::Temp),
            path: root.path.clone(),
            size_bytes: st.size_bytes,
            file_count: st.file_count,
            confidence: 0.9,
            owner: Some("Windows".into()),
            last_used: None,
            last_modified: st.newest_mtime,
            reason: format!(
                "Temporary files older than a week: {} in {}. Windows Storage Sense can clear these now; Begone will clear them file by file in a later version.",
                human_bytes(st.size_bytes),
                plural(st.file_count as i64, "file")
            ),
            warnings: Vec::new(),
            action: SuggestedAction::ReviewOnly,
        });
    }

    fn unused_apps(&mut self, last_used: &[Option<(i64, UsageSource)>]) {
        let now = self.opts.now;
        for (i, app) in self.snap.apps.iter().enumerate() {
            let Some((t, src)) = last_used[i] else {
                continue;
            };
            let days = days_between(t, now);
            if days < self.opts.unused_app_days {
                continue;
            }
            let install = app.estimated_size.or_else(|| {
                if !self.opts.measure_unused_apps {
                    return None;
                }
                app.install_location
                    .as_deref()
                    .filter(|p| p.is_dir())
                    .map(|p| folder_stats(p, &self.opts.walk).size_bytes)
            });
            let data: u64 = self.app_data[i].iter().map(|(_, s)| s).sum();
            let total = install.unwrap_or(0) + data;
            let span = (730 - self.opts.unused_app_days).max(1) as f32;
            let c = (0.5
                + 0.4 * ((days - self.opts.unused_app_days) as f32 / span).clamp(0.0, 1.0))
            .min(0.9);
            let data_part = if data > 0 {
                format!(
                    ", including {} of its data in AppData and similar folders",
                    human_bytes(data)
                )
            } else {
                String::new()
            };
            let path = app
                .install_location
                .clone()
                .or_else(|| self.app_data[i].first().map(|(p, _)| p.clone()))
                .unwrap_or_default();
            let how = match app.source {
                AppSource::Steam => "Uninstall it from Steam. Saves synced to Steam Cloud stay online if the game supports it.",
                AppSource::Epic => "Uninstall it from the Epic Games Launcher library.",
                AppSource::Gog => "Uninstall it from GOG Galaxy, or from Settings > Apps if you installed it without Galaxy.",
                AppSource::Ubisoft => "Uninstall it from Ubisoft Connect.",
                AppSource::Store => "Uninstall it from Settings > Apps. Its settings in the Store app folder are removed with it.",
                _ => "Uninstall it from Settings > Apps so its own uninstaller runs.",
            };
            self.findings.push(Finding {
                id: path_id(Path::new(&format!("app:{}", app.id))),
                kind: FindingKind::UnusedApp,
                category: None,
                path,
                size_bytes: total,
                file_count: 0,
                confidence: c,
                owner: Some(app.name.clone()),
                last_used: Some(t),
                last_modified: None,
                reason: format!(
                    "You last opened {} {} ago ({}, from {}). It takes {}{}.",
                    quoted(&app.name),
                    human_age_days(days),
                    ymd(t),
                    src.describe(),
                    human_bytes(total),
                    data_part
                ),
                warnings: vec![how.to_string()],
                action: SuggestedAction::Uninstall,
            });
        }
    }
}

pub fn analyze(snap: &SystemSnapshot, opts: &AnalyzeOptions) -> Report {
    // One entry per install folder: a Steam game is also in Windows' list.
    let merged = SystemSnapshot {
        apps: crate::inventory::merge(snap.apps.clone()),
        ..snap.clone()
    };
    let snap = &merged;
    let index = OwnerIndex::new(&snap.apps);
    let last_used = resolve_usage(snap, &index);
    let activity = ActivityIndex::new(&snap.activity, &index);
    let mut a = Analyzer {
        snap,
        opts,
        index,
        activity,
        refilled: snap
            .quarantined_originals
            .iter()
            .filter(|p| p.exists())
            .cloned()
            .collect(),
        reported: HashSet::new(),
        findings: Vec::new(),
        app_data: vec![Vec::new(); snap.apps.len()],
        examined: 0,
    };
    for root in &snap.roots {
        a.scan_root(root);
    }
    a.unused_apps(&last_used);

    let apps_with_usage = last_used.iter().filter(|u| u.is_some()).count();
    let mut notes = snap.notes.clone();
    if !snap.apps.is_empty() && apps_with_usage * 2 < snap.apps.len() {
        notes.push(format!(
            "Begone knows when {} of {} installed apps were last used. Apps without a date are never called unused.",
            apps_with_usage,
            snap.apps.len()
        ));
    }

    let mut findings: Vec<Finding> = a
        .findings
        .into_iter()
        .filter(|f| f.size_bytes >= opts.min_size)
        .collect();
    findings.sort_by(|x, y| y.expected_bytes().total_cmp(&x.expected_bytes()));

    let mut report = Report {
        begone_version: env!("CARGO_PKG_VERSION").to_string(),
        generated_at: opts.now,
        apps_found: snap.apps.len(),
        usage_records: snap.usage.len(),
        apps_with_usage,
        folders_examined: a.examined,
        notes,
        totals: Default::default(),
        findings,
    };
    report.compute_totals();
    report
}
