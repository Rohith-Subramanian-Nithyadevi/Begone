//! Background Activity Moderator (BAM) records.
//!
//! `HKLM\SYSTEM\CurrentControlSet\Services\bam\State\UserSettings\<SID>` has
//! one value per program the user ran: the name is the program's device path
//! (`\Device\HarddiskVolume3\Program Files\App\app.exe`) or a Store package
//! family, and the data starts with the last-run time as a FILETIME. It keeps
//! roughly a week of history, so it fills the gap for recently used programs
//! whose Prefetch file is missing (Prefetch can be turned off).

use crate::model::{UsageKey, UsageRecord, UsageSource};
use crate::prefetch::volume_relative;
use crate::userassist::filetime_to_unix;

pub fn parse_value(name: &str, data: &[u8]) -> Option<UsageRecord> {
    let ft = u64::from_le_bytes(data.get(0..8)?.try_into().ok()?);
    let last_run = filetime_to_unix(ft)?;
    let key = if name.starts_with('\\') {
        UsageKey::VolumePath(volume_relative(name)?)
    } else if !name.contains('\\') && name.contains('_') && name.contains('.') {
        UsageKey::PackageFamily(name.to_lowercase())
    } else {
        return None; // "Version", "SequenceNumber"
    };
    Some(UsageRecord {
        key,
        last_run,
        run_count: None,
        source: UsageSource::Bam,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ft(unix: i64) -> Vec<u8> {
        let mut v = (((unix + 11_644_473_600) as u64) * 10_000_000)
            .to_le_bytes()
            .to_vec();
        v.extend([0u8; 16]);
        v
    }

    #[test]
    fn parses_paths_and_packages() {
        let r = parse_value(
            "\\Device\\HarddiskVolume3\\Program Files\\App\\App.exe",
            &ft(1_700_000_000),
        )
        .unwrap();
        assert_eq!(
            r.key,
            UsageKey::VolumePath("\\program files\\app\\app.exe".into())
        );
        assert_eq!(r.last_run, 1_700_000_000);
        let r = parse_value("SpotifyAB.SpotifyMusic_zpdnekdrzrea0", &ft(1_700_000_000)).unwrap();
        assert_eq!(
            r.key,
            UsageKey::PackageFamily("spotifyab.spotifymusic_zpdnekdrzrea0".into())
        );
        assert!(parse_value("Version", &[1, 0, 0, 0]).is_none());
        assert!(parse_value("SequenceNumber", &ft(1_700_000_000)).is_none());
    }
}
