//! Builds a small fake Windows profile on disk and checks what Begone reports.

use begone_core::analyze::{analyze, AnalyzeOptions};
use begone_core::cache::CacheKind;
use begone_core::model::*;
use begone_core::paths::path_key;
use begone_core::report::{FindingKind, SuggestedAction};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const NOW: i64 = 1_765_000_000; // Dec 2025
const DAY: i64 = 86_400;
const MB: u64 = 1024 * 1024;

/// Sparse file of `len` bytes, last modified `days_ago` days before NOW.
fn file(path: &Path, len: u64, days_ago: i64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let f = File::create(path).unwrap();
    f.set_len(len).unwrap();
    f.set_modified(UNIX_EPOCH + Duration::from_secs((NOW - days_ago * DAY) as u64))
        .unwrap();
}

fn app(
    id: &str,
    name: &str,
    publisher: Option<&str>,
    loc: Option<PathBuf>,
    source: AppSource,
) -> InstalledApp {
    InstalledApp {
        id: id.into(),
        name: name.into(),
        publisher: publisher.map(Into::into),
        install_location: loc,
        executables: vec![],
        source,
        install_date: None,
        estimated_size: None,
        package_family: None,
    }
}

struct World {
    _dir: tempfile::TempDir,
    local: PathBuf,
    locallow: PathBuf,
    roaming: PathBuf,
    snap: SystemSnapshot,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Local");
    let locallow = dir.path().join("LocalLow");
    let roaming = dir.path().join("Roaming");
    let temp = local.join("Temp");

    // Discord: installed in Local\Discord, with a big Chromium cache in Roaming.
    file(&local.join("Discord/app-1.0/Discord.exe"), MB, 3);
    for i in 0..300 {
        file(
            &roaming.join(format!("discord/Cache/Cache_Data/f_{i:06x}")),
            100 * 1024,
            2,
        );
    }
    // Leftover from an uninstalled tool, untouched for 400 days.
    file(&local.join("RetiredTool/db/index.dat"), 60 * MB, 400);
    // Hollow Knight saves (installed) and Silksong data (not installed).
    file(
        &locallow.join("Team Cherry/Hollow Knight/user1.dat"),
        20 * MB,
        10,
    );
    file(
        &locallow.join("Team Cherry/Silksong/user1.dat"),
        30 * MB,
        200,
    );
    // Something active that no installed app explains.
    file(&roaming.join("ActiveThing/state.json"), 20 * MB, 1);
    // Windows folders are never touched.
    file(&local.join("Microsoft/Windows/big.bin"), 500 * MB, 900);
    // Old temp files.
    file(&temp.join("old.tmp"), 40 * MB, 30);
    file(&temp.join("new.tmp"), 40 * MB, 0);
    // A folder that came back after being quarantined.
    file(&roaming.join("Widget/blobs/b1"), 15 * MB, 0);

    let apps = vec![
        app(
            "reg:Discord",
            "Discord",
            Some("Discord Inc."),
            Some(local.join("Discord")),
            AppSource::Registry,
        ),
        app(
            "steam:367520",
            "Hollow Knight",
            None,
            Some(dir.path().join("Steam/common/Hollow Knight")),
            AppSource::Steam,
        ),
        InstalledApp {
            estimated_size: Some(500 * MB),
            ..app(
                "reg:OldEditor",
                "Old Editor",
                Some("Old Co"),
                None,
                AppSource::Registry,
            )
        },
    ];
    let usage = vec![
        UsageRecord {
            key: UsageKey::SteamAppId(367520),
            last_run: NOW - 10 * DAY,
            run_count: None,
            source: UsageSource::Steam,
        },
        UsageRecord {
            key: UsageKey::NameHint("Old Editor".into()),
            last_run: NOW - 400 * DAY,
            run_count: Some(3),
            source: UsageSource::UserAssist,
        },
        UsageRecord {
            key: UsageKey::ExePath(
                local
                    .join("Discord/app-1.0/Discord.exe")
                    .to_string_lossy()
                    .into_owned(),
            ),
            last_run: NOW - DAY,
            run_count: Some(90),
            source: UsageSource::UserAssist,
        },
    ];
    let roots = vec![
        ScanRoot {
            kind: RootKind::LocalAppData,
            path: local.clone(),
        },
        ScanRoot {
            kind: RootKind::LocalLow,
            path: locallow.clone(),
        },
        ScanRoot {
            kind: RootKind::RoamingAppData,
            path: roaming.clone(),
        },
        ScanRoot {
            kind: RootKind::Temp,
            path: temp,
        },
    ];
    let snap = SystemSnapshot {
        apps,
        usage,
        roots,
        quarantined_originals: vec![roaming.join("Widget/blobs")],
        notes: vec![],
        activity: vec![],
        store_inventory: false,
    };
    World {
        _dir: dir,
        local,
        locallow,
        roaming,
        snap,
    }
}

#[test]
fn finds_leftovers_caches_and_unused_apps() {
    let w = world();
    let report = analyze(&w.snap, &AnalyzeOptions::new(NOW));
    let find = |p: &Path| report.findings.iter().find(|f| f.path == p);

    let leftover = find(&w.local.join("RetiredTool")).expect("leftover");
    assert_eq!(leftover.kind, FindingKind::Leftover);
    assert_eq!(leftover.action, SuggestedAction::Quarantine);
    assert!(leftover.confidence > 0.8, "{}", leftover.confidence);
    assert!(
        leftover.reason.contains("13 months") || leftover.reason.contains("1 year"),
        "{}",
        leftover.reason
    );

    let cache = find(&w.roaming.join("discord/Cache")).expect("discord cache");
    assert_eq!(cache.kind, FindingKind::Cache);
    assert_eq!(cache.owner.as_deref(), Some("Discord"));
    assert!(cache.size_bytes >= 29 * MB);

    // Saves of an installed game are left alone; data of a missing game is
    // reported, but with a warning and lowered confidence.
    assert!(find(&w.locallow.join("Team Cherry/Hollow Knight")).is_none());
    let silk = find(&w.locallow.join("Team Cherry/Silksong")).expect("silksong leftover");
    assert!(silk.warnings.iter().any(|x| x.contains("saved games")));
    assert!(silk.confidence < leftover.confidence);

    // Active unknown folders and Windows folders are not reported by default.
    assert!(find(&w.roaming.join("ActiveThing")).is_none());
    assert!(report
        .findings
        .iter()
        .all(|f| !f.path.to_string_lossy().contains("Microsoft")));

    let temp = report
        .findings
        .iter()
        .find(|f| f.category == Some(CacheKind::Temp))
        .expect("temp");
    assert_eq!(
        temp.size_bytes,
        40 * MB,
        "only temp files older than a week count"
    );

    let refill = find(&w.roaming.join("Widget/blobs")).expect("refilled folder");
    assert!(refill.reason.contains("came back"));

    let unused = report
        .findings
        .iter()
        .find(|f| f.kind == FindingKind::UnusedApp)
        .expect("unused app");
    assert_eq!(unused.owner.as_deref(), Some("Old Editor"));
    assert_eq!(unused.size_bytes, 500 * MB);
    assert_eq!(unused.action, SuggestedAction::Uninstall);
    // Recently played games and recently opened apps are not unused.
    assert_eq!(
        report
            .findings
            .iter()
            .filter(|f| f.kind == FindingKind::UnusedApp)
            .count(),
        1
    );
    assert_eq!(report.apps_with_usage, 3);
}

#[test]
fn include_unknown_and_min_size() {
    let w = world();
    let mut opts = AnalyzeOptions::new(NOW);
    opts.include_unknown = true;
    let r = analyze(&w.snap, &opts);
    assert!(r
        .findings
        .iter()
        .any(|f| f.kind == FindingKind::UnknownActive && f.path == w.roaming.join("ActiveThing")));

    opts.min_size = 100 * MB;
    let r = analyze(&w.snap, &opts);
    assert!(r.findings.iter().all(|f| f.size_bytes >= 100 * MB));
    assert!(r.render_text(10).contains("Begone"));
}

#[test]
fn report_is_sorted_by_expected_savings() {
    let w = world();
    let r = analyze(&w.snap, &AnalyzeOptions::new(NOW));
    let scores: Vec<f64> = r.findings.iter().map(|f| f.expected_bytes()).collect();
    assert!(scores.windows(2).all(|p| p[0] >= p[1]));
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("\"kind\":\"Leftover\""));
}

/// Volume-relative key, the way Prefetch and BAM name paths.
fn vol(p: &Path) -> String {
    let k = path_key(p);
    begone_core::prefetch::strip_drive(&k).to_string()
}

#[test]
fn v02_activity_store_packages_and_launchers() {
    let w = world();
    let root = w.local.parent().unwrap().to_path_buf();
    let mut snap = w.snap.clone();

    // A GOG game whose settings folder is named after the studio, not the game.
    let witcher = root.join("Games/The Witcher 3");
    file(&witcher.join("bin/x64/witcher3.exe"), MB, 500);
    file(&w.roaming.join("CDPR/settings/user.settings"), 50 * MB, 300);
    snap.apps.push(InstalledApp {
        executables: vec!["witcher3.exe".into()],
        ..app(
            "gog:1207664643",
            "The Witcher 3",
            None,
            Some(witcher.clone()),
            AppSource::Gog,
        )
    });
    // The same game listed again by Windows: merged, not counted twice.
    snap.apps.push(app(
        "reg:GOG 1207664643",
        "The Witcher 3: Wild Hunt",
        Some("GOG.com"),
        Some(witcher.clone()),
        AppSource::Registry,
    ));
    snap.usage.push(UsageRecord {
        key: UsageKey::VolumePath(vol(&witcher.join("bin/x64/witcher3.exe"))),
        last_run: NOW - 400 * DAY,
        run_count: Some(12),
        source: UsageSource::Prefetch,
    });
    // A portable tool, not installed, used five days ago; and one used long ago.
    file(&w.roaming.join("PortableThing/state.db"), 30 * MB, 300);
    file(&w.roaming.join("GoneTool/state.db"), 30 * MB, 300);
    let roaming_dir = |n: &str| vol(&w.roaming.join(n));
    snap.activity = vec![
        ProgramActivity {
            exe_path: Some(vol(&witcher.join("bin/x64/witcher3.exe"))),
            exe_name: "witcher3.exe".into(),
            last_run: NOW - 400 * DAY,
            run_count: Some(12),
            dirs: vec![roaming_dir("CDPR/settings")],
        },
        ProgramActivity {
            exe_path: Some("\\tools\\portablething.exe".into()),
            exe_name: "portablething.exe".into(),
            last_run: NOW - 5 * DAY,
            run_count: Some(40),
            dirs: vec![roaming_dir("PortableThing")],
        },
        ProgramActivity {
            exe_path: Some("\\tools\\gonetool.exe".into()),
            exe_name: "gonetool.exe".into(),
            last_run: NOW - 300 * DAY,
            run_count: Some(2),
            dirs: vec![roaming_dir("GoneTool")],
        },
    ];
    // Store packages: one installed, one left behind, one Windows package.
    let pk = w.local.join("Packages");
    let spotify = pk.join("SpotifyAB.SpotifyMusic_zpdnekdrzrea0");
    for i in 0..50 {
        file(&spotify.join(format!("TempState/{i:08x}.tmp")), MB, 20);
        file(&spotify.join(format!("LocalCache/Data/{i:08x}")), MB, 20);
    }
    file(
        &pk.join("OldVendor.OldApp_abc123xyz/LocalState/db.sqlite"),
        40 * MB,
        300,
    );
    file(
        &pk.join("Microsoft.Photos_8wekyb3d8bbwe/LocalState/big"),
        90 * MB,
        900,
    );
    snap.apps.push(InstalledApp {
        package_family: Some("spotifyab.spotifymusic_zpdnekdrzrea0".into()),
        ..app(
            "store:spotify",
            "Spotify Music",
            None,
            None,
            AppSource::Store,
        )
    });
    snap.usage.push(UsageRecord {
        key: UsageKey::PackageFamily("spotifyab.spotifymusic_zpdnekdrzrea0".into()),
        last_run: NOW - DAY,
        run_count: None,
        source: UsageSource::Bam,
    });
    snap.roots.push(ScanRoot {
        kind: RootKind::StorePackages,
        path: pk.clone(),
    });
    snap.store_inventory = true;

    let r = analyze(&snap, &AnalyzeOptions::new(NOW));
    let find = |p: &Path| r.findings.iter().find(|f| f.path == p);

    assert_eq!(r.apps_found, w.snap.apps.len() + 2, "duplicate game merged");
    assert!(
        find(&w.roaming.join("CDPR")).is_none(),
        "owned through Prefetch activity"
    );
    let unused = r
        .findings
        .iter()
        .find(|f| f.kind == FindingKind::UnusedApp && f.owner.as_deref() == Some("The Witcher 3"))
        .expect("witcher unused");
    assert!(
        unused.reason.contains("50.0 MB") || unused.size_bytes >= 51 * MB,
        "{}",
        unused.reason
    );
    assert!(unused.warnings[0].contains("GOG"));

    assert!(
        find(&w.roaming.join("PortableThing")).is_none(),
        "recently used by a portable tool"
    );
    let gone = find(&w.roaming.join("GoneTool")).expect("gone tool leftover");
    assert!(gone.reason.contains("gonetool.exe"), "{}", gone.reason);

    let temp = find(&spotify.join("TempState")).expect("store temp state");
    assert_eq!(temp.category, Some(CacheKind::Temp));
    assert!(find(&spotify.join("LocalCache")).is_none());
    assert!(r
        .findings
        .iter()
        .all(|f| !f.path.starts_with(spotify.join("LocalCache"))));
    let old = find(&pk.join("OldVendor.OldApp_abc123xyz")).expect("store leftover");
    assert!(old.reason.contains("Store package"), "{}", old.reason);
    assert!(r
        .findings
        .iter()
        .all(|f| !f.path.to_string_lossy().contains("Microsoft.Photos")));

    // Without the Store inventory an unknown package folder proves nothing.
    snap.store_inventory = false;
    let r = analyze(&snap, &AnalyzeOptions::new(NOW));
    assert!(r
        .findings
        .iter()
        .all(|f| f.path != pk.join("OldVendor.OldApp_abc123xyz")));

    // With unknown folders shown, the portable tool's folder says who uses it.
    let mut opts = AnalyzeOptions::new(NOW);
    opts.include_unknown = true;
    let r = analyze(&snap, &opts);
    let p = r
        .findings
        .iter()
        .find(|f| f.path == w.roaming.join("PortableThing"))
        .expect("active");
    assert!(p.reason.contains("portablething.exe"), "{}", p.reason);
}
