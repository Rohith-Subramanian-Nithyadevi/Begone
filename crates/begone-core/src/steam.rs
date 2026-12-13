//! Steam libraries: installed games and when each was last played.

use crate::vdf::{self, Vdf};

/// Library folder paths from `steamapps/libraryfolders.vdf` (old and new formats).
pub fn library_folders(src: &str) -> Vec<String> {
    let doc = vdf::parse(src);
    let Some(root) = doc
        .get("libraryfolders")
        .or_else(|| doc.get("LibraryFolders"))
    else {
        return Vec::new();
    };
    root.entries()
        .iter()
        .filter(|(k, _)| k.chars().all(|c| c.is_ascii_digit()))
        .filter_map(|(_, v)| match v {
            Vdf::Str(p) => Some(p.clone()),
            Vdf::Obj(_) => v.get("path").and_then(Vdf::as_str).map(str::to_string),
        })
        .map(|p| p.replace("\\\\", "\\"))
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppManifest {
    pub appid: u32,
    pub name: String,
    pub installdir: String,
    pub size_on_disk: Option<u64>,
    /// Unix seconds of the last update, a weak hint of activity.
    pub last_updated: Option<i64>,
}

/// One `steamapps/appmanifest_<id>.acf`.
pub fn app_manifest(src: &str) -> Option<AppManifest> {
    let doc = vdf::parse(src);
    let st = doc.get("AppState")?;
    let s = |k: &str| st.get(k).and_then(Vdf::as_str);
    Some(AppManifest {
        appid: s("appid")?.parse().ok()?,
        name: s("name")?.to_string(),
        installdir: s("installdir")?.to_string(),
        size_on_disk: s("SizeOnDisk").and_then(|v| v.parse().ok()),
        last_updated: s("LastUpdated")
            .and_then(|v| v.parse().ok())
            .filter(|t: &i64| *t > 0),
    })
}

/// `(appid, last played unix seconds)` from `userdata/<id>/config/localconfig.vdf`.
pub fn last_played(src: &str) -> Vec<(u32, i64)> {
    let doc = vdf::parse(src);
    let Some(apps) = doc.path(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
    else {
        return Vec::new();
    };
    apps.entries()
        .iter()
        .filter_map(|(id, v)| {
            let id: u32 = id.parse().ok()?;
            let t: i64 = v.get("LastPlayed")?.as_str()?.parse().ok()?;
            (t > 0).then_some((id, t))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libraries_new_format() {
        let src = r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" { "228980" "1" } } "1" { "path" "D:\\SteamLibrary" } }"#;
        assert_eq!(
            library_folders(src),
            vec!["C:\\Program Files (x86)\\Steam", "D:\\SteamLibrary"]
        );
    }

    #[test]
    fn manifest_and_last_played() {
        let m = app_manifest(r#""AppState" { "appid" "367520" "name" "Hollow Knight" "installdir" "Hollow Knight" "SizeOnDisk" "9000" }"#).unwrap();
        assert_eq!(
            (m.appid, m.installdir.as_str(), m.size_on_disk),
            (367520, "Hollow Knight", Some(9000))
        );
        let lp = last_played(
            r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "367520" { "LastPlayed" "1700000000" } "10" { "LastPlayed" "0" } } } } } }"#,
        );
        assert_eq!(lp, vec![(367520, 1_700_000_000)]);
    }
}
