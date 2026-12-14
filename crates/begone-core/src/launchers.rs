//! Game launcher libraries that are not in Windows' Uninstall list (or only partly).

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct EpicGame {
    pub app_name: String,
    pub display_name: String,
    pub install_location: String,
    pub launch_executable: Option<String>,
    pub install_size: Option<u64>,
}

/// One Epic Games Launcher manifest:
/// `C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests\*.item` (JSON).
pub fn epic_item(src: &str) -> Option<EpicGame> {
    let v: Value = serde_json::from_str(src).ok()?;
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.is_empty())
    };
    // DLC and engine add-ons point at a parent install; skip those.
    if v.get("bIsIncompleteInstall").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    Some(EpicGame {
        app_name: s("AppName")?,
        display_name: s("DisplayName")?,
        install_location: s("InstallLocation")?,
        launch_executable: s("LaunchExecutable"),
        install_size: v
            .get("InstallSize")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0),
    })
}

/// Package family name from a full name:
/// `Name_Version_Arch_ResourceId_PublisherId` -> `Name_PublisherId`.
pub fn package_family(full_name: &str) -> Option<String> {
    let parts: Vec<&str> = full_name.split('_').collect();
    if parts.len() != 5 || parts[0].is_empty() || parts[4].is_empty() {
        return None;
    }
    Some(format!("{}_{}", parts[0], parts[4]).to_lowercase())
}

/// A readable name for a Store package when its display name is a resource
/// reference: `SpotifyAB.SpotifyMusic` -> `SpotifyMusic`.
pub fn package_display_name(display: Option<&str>, package_name: &str) -> String {
    match display {
        Some(d)
            if !d.trim().is_empty() && !d.starts_with('@') && !d.starts_with("ms-resource:") =>
        {
            d.trim().to_string()
        }
        _ => package_name
            .rsplit('.')
            .next()
            .unwrap_or(package_name)
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epic_manifest() {
        let g = epic_item(r#"{"AppName":"Fortnite","DisplayName":"Fortnite","InstallLocation":"D:\\Epic\\Fortnite","LaunchExecutable":"FortniteGame/Binaries/Win64/FortniteLauncher.exe","InstallSize":31000000000}"#).unwrap();
        assert_eq!(g.display_name, "Fortnite");
        assert_eq!(g.install_size, Some(31_000_000_000));
        assert!(epic_item(r#"{"AppName":"x"}"#).is_none());
        assert!(epic_item("not json").is_none());
    }

    #[test]
    fn store_names() {
        assert_eq!(
            package_family("SpotifyAB.SpotifyMusic_1.230.1135.0_x64__zpdnekdrzrea0").as_deref(),
            Some("spotifyab.spotifymusic_zpdnekdrzrea0")
        );
        assert_eq!(package_family("bad_name"), None);
        assert_eq!(
            package_display_name(Some("@{Foo?ms-resource://x}"), "SpotifyAB.SpotifyMusic"),
            "SpotifyMusic"
        );
        assert_eq!(
            package_display_name(Some("Spotify Music"), "SpotifyAB.SpotifyMusic"),
            "Spotify Music"
        );
    }
}
