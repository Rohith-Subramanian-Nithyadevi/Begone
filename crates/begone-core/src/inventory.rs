//! Merging app lists from several sources into one inventory.
//!
//! A Steam game usually appears twice: in Steam's library and as
//! "Steam App 367520" in Windows' Uninstall list. Counting it twice would
//! split its usage and data across two entries, so entries that share an
//! install folder are merged. The launcher entry keeps its id (usage records
//! such as Steam's LastPlayed refer to it); missing fields are filled from
//! the others.

use crate::model::{AppSource, InstalledApp};
use crate::paths::path_key;
use std::collections::HashMap;

pub fn merge(apps: Vec<InstalledApp>) -> Vec<InstalledApp> {
    let mut out: Vec<InstalledApp> = Vec::with_capacity(apps.len());
    let mut by_loc: HashMap<String, usize> = HashMap::new();
    for app in apps {
        let key = app
            .install_location
            .as_deref()
            .map(path_key)
            .filter(|k| k.len() > 3);
        let Some(key) = key else {
            out.push(app);
            continue;
        };
        match by_loc.get(&key) {
            None => {
                by_loc.insert(key, out.len());
                out.push(app);
            }
            Some(&i) => {
                let existing = &mut out[i];
                let (mut primary, other) = if existing.source == AppSource::Registry
                    && app.source != AppSource::Registry
                {
                    (app, existing.clone())
                } else {
                    (existing.clone(), app)
                };
                primary.publisher = primary.publisher.or(other.publisher);
                primary.install_date = primary.install_date.or(other.install_date);
                primary.estimated_size = primary.estimated_size.or(other.estimated_size);
                primary.package_family = primary.package_family.or(other.package_family);
                for e in other.executables {
                    if !primary.executables.contains(&e) {
                        primary.executables.push(e);
                    }
                }
                *existing = primary;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn app(id: &str, source: AppSource, loc: &str, publisher: Option<&str>) -> InstalledApp {
        InstalledApp {
            id: id.into(),
            name: "Hollow Knight".into(),
            publisher: publisher.map(Into::into),
            install_location: Some(PathBuf::from(loc)),
            executables: vec![],
            source,
            install_date: None,
            estimated_size: None,
            package_family: None,
        }
    }

    #[test]
    fn launcher_entry_wins_and_keeps_registry_details() {
        let merged = merge(vec![
            app(
                "reg:Steam App 367520",
                AppSource::Registry,
                "D:\\Steam\\steamapps\\common\\Hollow Knight",
                Some("Team Cherry"),
            ),
            app(
                "steam:367520",
                AppSource::Steam,
                "d:/steam/steamapps/common/hollow knight/",
                None,
            ),
            app("reg:Other", AppSource::Registry, "C:\\Other", None),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, "steam:367520");
        assert_eq!(merged[0].publisher.as_deref(), Some("Team Cherry"));
    }
}
