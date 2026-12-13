//! Human-readable sizes, ages and dates.

pub const DAY: i64 = 86_400;

pub fn human_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else if v >= 100.0 {
        format!("{v:.0} {}", UNITS[i])
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

/// Whole days from `earlier` to `now` (never negative).
pub fn days_between(earlier: i64, now: i64) -> i64 {
    (now - earlier).max(0) / DAY
}

pub fn plural(n: i64, unit: &str) -> String {
    if n == 1 {
        format!("1 {unit}")
    } else {
        format!("{n} {unit}s")
    }
}

/// "3 days", "5 weeks", "14 months", "2 years 3 months".
pub fn human_age_days(days: i64) -> String {
    match days {
        i64::MIN..=0 => "less than a day".to_string(),
        1..=13 => plural(days, "day"),
        14..=59 => plural(days / 7, "week"),
        60..=364 => plural(days / 30, "month"),
        _ => {
            let years = days / 365;
            let months = (days % 365) / 30;
            if months == 0 {
                plural(years, "year")
            } else {
                format!("{} {}", plural(years, "year"), plural(months, "month"))
            }
        }
    }
}

/// Unix seconds to `YYYY-MM-DD` (UTC), using Howard Hinnant's civil-date algorithm.
pub fn ymd(unix: i64) -> String {
    let z = unix.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `YYYYMMDD` (as the Uninstall registry key stores it) to Unix seconds.
pub fn parse_yyyymmdd(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[4..6].parse().ok()?;
    let d: i64 = s[6..8].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 1980 {
        return None;
    }
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * DAY)
}

/// "50MB", "1.5 GB", "700k", "123" (bytes).
pub fn parse_size(s: &str) -> Option<u64> {
    let s = s.trim().to_ascii_lowercase().replace(' ', "");
    let split = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: f64 = num.parse().ok()?;
    let mult: f64 = match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1024.0_f64.powi(4),
        _ => return None,
    };
    Some((n * mult) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(4 * 1024 * 1024 * 1024), "4.0 GB");
        assert_eq!(human_bytes(150 * 1024 * 1024), "150 MB");
    }

    #[test]
    fn ages() {
        assert_eq!(human_age_days(0), "less than a day");
        assert_eq!(human_age_days(3), "3 days");
        assert_eq!(human_age_days(21), "3 weeks");
        assert_eq!(human_age_days(300), "10 months");
        assert_eq!(human_age_days(365), "1 year");
        assert_eq!(human_age_days(425), "1 year 2 months");
        assert_eq!(human_age_days(820), "2 years 3 months");
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(ymd(0), "1970-01-01");
        let t = parse_yyyymmdd("20240229").unwrap();
        assert_eq!(ymd(t), "2024-02-29");
        assert_eq!(parse_yyyymmdd("2024022"), None);
        assert_eq!(parse_yyyymmdd("20241301"), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_size("50MB"), Some(50 * 1024 * 1024));
        assert_eq!(parse_size("1.5 gb"), Some(1_610_612_736));
        assert_eq!(parse_size("123"), Some(123));
        assert_eq!(parse_size("12 parsecs"), None);
    }
}
