//! Check for updates and install them.
//!
//! Releases come from the GitHub repository's Releases page. A release made by
//! `.github/workflows/release.yml` carries `Begone-<version>-windows-x64.zip`
//! (the app and the scanner) and `SHA256SUMS.txt`. Begone downloads the zip,
//! checks it against the checksum, unpacks it, then a small helper waits for
//! Begone to close, copies the new files over the old ones and opens it again.
//! The holding area and saved state live elsewhere, so they are untouched.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const REPO: &str = "Rohith-Subramanian-Nithyadevi/Begone";

/// The GitHub page that starts a feedback issue with the stars and review
/// filled in. Only this repository's own address is ever built here.
pub fn feedback_url(stars: u8, review: &str) -> String {
    let stars = stars.clamp(1, 5) as usize;
    let review = review.trim();
    let first = review.lines().next().unwrap_or("");
    let short: String = first.chars().take(60).collect();
    let title = format!(
        "Feedback: {}{}{}",
        "★".repeat(stars),
        "☆".repeat(5 - stars),
        if short.is_empty() {
            String::new()
        } else {
            format!(" {short}")
        }
    );
    let body = format!(
        "**Rating:** {stars} of 5\n\n{}\n\n_Sent from Begone {} on Windows._",
        if review.is_empty() {
            "(no review written)"
        } else {
            review
        },
        current()
    );
    format!(
        "https://github.com/{REPO}/issues/new?labels=feedback&title={}&body={}",
        encode(&title),
        encode(&body)
    )
}

/// Percent-encode everything but letters, digits and `-_.~`.
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub notes: String,
    pub published: Option<u64>,
    pub size: Option<u64>,
    pub page: String,
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Clone)]
struct Found {
    info: Info,
    zip_name: String,
    zip_url: String,
    sums_url: String,
}

static LAST: Mutex<Option<Found>> = Mutex::new(None);

/// `v0.3.1` or `0.3.1-beta` -> (0, 3, 1).
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = it.next()??;
    let minor = it.next().unwrap_or(Some(0))?;
    let patch = it.next().unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// "2026-12-14T16:00:00Z" -> seconds since 1970.
fn parse_time(s: &str) -> Option<u64> {
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time
        .trim_end_matches('Z')
        .split(':')
        .map(|x| x.parse::<f64>().ok());
    let (hh, mm, ss) = (t.next()??, t.next()??, t.next().unwrap_or(Some(0.0))?);
    // Days from civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + (hh as i64) * 3600 + (mm as i64) * 60 + ss as i64;
    u64::try_from(secs).ok()
}

/// Only download from GitHub, or from a test feed named in BEGONE_UPDATE_FEED.
fn trusted(url: &str) -> bool {
    if std::env::var_os("BEGONE_UPDATE_FEED").is_some() && url.starts_with("file:///") {
        return true;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(
        host,
        "github.com"
            | "api.github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    )
}

fn zip_name(version: &str) -> String {
    format!("Begone-{version}-windows-x64.zip")
}

fn read_release(json: &str) -> Result<Found, String> {
    let r: Release =
        serde_json::from_str(json).map_err(|_| "GitHub's answer wasn't a release.".to_string())?;
    if r.draft {
        return Err("The newest release is still a draft.".into());
    }
    let latest = r.tag_name.trim_start_matches(['v', 'V']).to_string();
    if parse_version(&latest).is_none() {
        return Err(format!(
            "The newest release is called {}, which isn't a version number like v0.3.0.",
            r.tag_name
        ));
    }
    let want = zip_name(&latest);
    let zip = r.assets.iter().find(|a| a.name == want);
    let sums = r.assets.iter().find(|a| a.name == "SHA256SUMS.txt");
    let newer = is_newer(&latest, current());
    if newer && (zip.is_none() || sums.is_none()) {
        return Err(format!(
            "Release {latest} is missing {want} or SHA256SUMS.txt, so Begone can't install it."
        ));
    }
    for a in [zip, sums].into_iter().flatten() {
        if !trusted(&a.browser_download_url) {
            return Err("The release's download isn't on GitHub, so Begone won't use it.".into());
        }
    }
    Ok(Found {
        info: Info {
            current: current().into(),
            latest: latest.clone(),
            newer,
            notes: r
                .body
                .unwrap_or_default()
                .trim()
                .chars()
                .take(4000)
                .collect(),
            published: r.published_at.as_deref().and_then(parse_time),
            size: zip.map(|a| a.size).filter(|s| *s > 0),
            page: r
                .html_url
                .unwrap_or_else(|| format!("https://github.com/{REPO}/releases")),
        },
        zip_name: want,
        zip_url: zip
            .map(|a| a.browser_download_url.clone())
            .unwrap_or_default(),
        sums_url: sums
            .map(|a| a.browser_download_url.clone())
            .unwrap_or_default(),
    })
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

const NET: &str = "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12\n$ErrorActionPreference = 'Stop'\n$h = @{ 'User-Agent' = 'Begone-updater'; 'Accept' = 'application/vnd.github+json' }\n";

fn feed() -> String {
    std::env::var("BEGONE_UPDATE_FEED")
        .unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

fn friendly(e: &str) -> String {
    if e.contains("404") {
        "Begone couldn't find a published release it can read. Updates show up here once a release is published on a public page.".into()
    } else if e.contains("403") || e.contains("rate limit") {
        "GitHub asked Begone to wait before checking again. Try again in a few minutes.".into()
    } else if e.contains("remote name could not be resolved")
        || e.contains("Unable to connect")
        || e.contains("No such host")
    {
        "Begone couldn't reach GitHub. Check that you're online.".into()
    } else {
        format!(
            "Checking for updates didn't work: {}",
            e.lines().next().unwrap_or(e)
        )
    }
}

pub fn check() -> Result<Info, String> {
    let url = feed();
    let script = format!(
        "{NET}$u = '{}'\nif (Test-Path -LiteralPath $u) {{ Get-Content -Raw -LiteralPath $u }} else {{ (Invoke-WebRequest -UseBasicParsing -Uri $u -Headers $h -TimeoutSec 20).Content }}",
        ps_quote(&url)
    );
    let json = crate::system::powershell(&script).map_err(|e| friendly(&e))?;
    let found = read_release(&json)?;
    let info = found.info.clone();
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
    Ok(info)
}

/// The line for `name` in a SHA256SUMS file ("<hash>  <name>").
pub fn expected_hash(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// Download, check and unpack the release. Returns the folder with the new files.
pub fn download(version: &str, step: &dyn Fn(&str)) -> Result<PathBuf, String> {
    let found = {
        let last = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match last {
            Some(f) if f.info.latest == version => f,
            _ => {
                check()?;
                LAST.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                    .filter(|f| f.info.latest == version)
                    .ok_or("The newest release changed while you were looking. Check again.")?
            }
        }
    };
    if !found.info.newer {
        return Err("You already have this version.".into());
    }
    if !trusted(&found.zip_url) || !trusted(&found.sums_url) {
        return Err("The release's download isn't on GitHub, so Begone won't use it.".into());
    }
    let dir = std::env::temp_dir().join("begone-update").join(version);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let zip = dir.join(&found.zip_name);
    let sums = dir.join("SHA256SUMS.txt");
    let files = dir.join("files");
    step(&match found.info.size {
        Some(s) => format!("Downloading {:.1} MB…", s as f64 / 1_048_576.0),
        None => "Downloading…".into(),
    });
    let get = |url: &str, to: &Path| -> String {
        if let Some(path) = url.strip_prefix("file:///") {
            format!(
                "Copy-Item -LiteralPath '{}' -Destination '{}'\n",
                ps_quote(&path.replace('/', "\\")),
                ps_quote(&to.display().to_string())
            )
        } else {
            format!(
                "Invoke-WebRequest -UseBasicParsing -Uri '{}' -Headers $h -OutFile '{}' -TimeoutSec 600\n",
                ps_quote(url),
                ps_quote(&to.display().to_string())
            )
        }
    };
    let script = format!(
        "{NET}{}{}(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash",
        get(&found.zip_url, &zip),
        get(&found.sums_url, &sums),
        ps_quote(&zip.display().to_string())
    );
    let got = crate::system::powershell(&script).map_err(|e| {
        format!(
            "Downloading the update didn't work: {}",
            e.lines().next().unwrap_or(&e)
        )
    })?;
    step("Checking the download…");
    let sums_text = std::fs::read_to_string(&sums).map_err(|e| e.to_string())?;
    let want = expected_hash(&sums_text, &found.zip_name)
        .ok_or("The release's checksum file doesn't list the download.")?;
    if got.trim().to_ascii_lowercase() != want {
        let _ = std::fs::remove_dir_all(&dir);
        return Err("The download doesn't match the release's checksum, so Begone deleted it and changed nothing.".into());
    }
    step("Unpacking…");
    crate::system::powershell(&format!(
        "$ErrorActionPreference='Stop'\nExpand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
        ps_quote(&zip.display().to_string()),
        ps_quote(&files.display().to_string())
    ))?;
    if !files.join("begone-app.exe").is_file() {
        return Err(
            "The download doesn't contain begone-app.exe, so Begone changed nothing.".into(),
        );
    }
    Ok(files)
}

/// The helper that swaps the files once Begone has closed, then opens it again.
///
/// Windows won't overwrite a program that's still closing, but it will rename
/// one. So each file is first renamed to `*.old` (cleared on Begone's next
/// start), then the new one is copied in; if that copy fails, the old file is
/// put back. Begone is opened again either way, so it never just disappears.
/// What happened goes to `update.log` beside the downloaded files.
pub fn apply_script(pid: u32, from: &Path, to: &Path, relaunch: bool) -> String {
    let log = ps_quote(
        &from
            .parent()
            .unwrap_or(from)
            .join("update.log")
            .display()
            .to_string(),
    );
    let from = ps_quote(&from.display().to_string());
    let to = ps_quote(&to.display().to_string());
    let start = if relaunch {
        format!(
            "Note 'opening Begone'\nStart-Process -FilePath (Join-Path '{to}' 'begone-app.exe')\n"
        )
    } else {
        String::new()
    };
    format!(
        "$ErrorActionPreference = 'Continue'
function Note($t) {{ Add-Content -LiteralPath '{log}' -Value ((Get-Date -Format 'HH:mm:ss') + ' ' + $t) }}
Note 'waiting for Begone ({pid}) to close'
try {{ Wait-Process -Id {pid} -Timeout 60 -ErrorAction Stop }} catch {{}}
for ($i = 0; $i -lt 60; $i++) {{
  $busy = @(Get-Process -Name begone-app, begone -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -and $_.Path.StartsWith('{to}', [StringComparison]::OrdinalIgnoreCase) }})
  if ($busy.Count -eq 0) {{ break }}
  Start-Sleep -Milliseconds 500
}}
Note ('still running from the folder: ' + $busy.Count)
$ok = $true
foreach ($f in Get-ChildItem -LiteralPath '{from}' -File) {{
  $dest = Join-Path '{to}' $f.Name
  $done = $false
  for ($i = 0; $i -lt 40 -and -not $done; $i++) {{
    $old = $dest + '.' + [Guid]::NewGuid().ToString('N').Substring(0, 8) + '.old'
    $moved = $false
    try {{
      if (Test-Path -LiteralPath $dest) {{ Move-Item -LiteralPath $dest -Destination $old -Force -ErrorAction Stop; $moved = $true }}
      Copy-Item -LiteralPath $f.FullName -Destination $dest -Force -ErrorAction Stop
      $done = $true
    }} catch {{
      Note ('retry ' + $f.Name + ': ' + $_.Exception.Message)
      if ($moved -and -not (Test-Path -LiteralPath $dest)) {{ Move-Item -LiteralPath $old -Destination $dest -ErrorAction SilentlyContinue }}
      Start-Sleep -Milliseconds 500
    }}
  }}
  if ($done) {{ Note ('replaced ' + $f.Name) }} else {{ $ok = $false; Note ('could not replace ' + $f.Name + '; kept the old one') }}
}}
Note ('finished, all replaced: ' + $ok)
{start}"
    )
}

/// Remove `*.old` files an update left beside the app (renamed while it was
/// still closing). Ones still in use stay until next time.
pub fn clear_old_files() {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    else {
        return;
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("begone") && name.ends_with(".old") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Check Begone's own folder can be written before downloading anything.
pub fn app_folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no app folder")?.to_path_buf();
    let probe = dir.join(".begone-update-check");
    std::fs::write(&probe, b"ok").map_err(|_| {
        format!(
            "Begone can't write to its own folder ({}). Restart it as administrator, then update.",
            dir.display()
        )
    })?;
    let _ = std::fs::remove_file(probe);
    Ok(dir)
}

/// Start the helper. The caller closes Begone straight after.
pub fn hand_over(files: &Path, to: &Path) -> Result<(), String> {
    let script = apply_script(std::process::id(), files, to, true);
    let path = files.parent().unwrap_or(files).join("apply.ps1");
    std::fs::write(&path, script).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&path)
            .creation_flags(0x0800_0000 | 0x0000_0008) // no window, detached
            .spawn()
            .map_err(|e| format!("Couldn't start the updater: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = to;
        Err("Updates install on Windows.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.99.0"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert_eq!(parse_version("v1.2.3-beta.1"), Some((1, 2, 3)));
    }

    #[test]
    fn times_and_checksums_are_read() {
        assert_eq!(parse_time("1970-01-02T00:00:00Z"), Some(86_400));
        assert_eq!(parse_time("2026-12-14T16:00:00Z"), Some(1_797_264_000));
        let h = "a".repeat(64);
        let sums = format!("{h}  Begone-9.0.0-windows-x64.zip\nbad  other.zip\n");
        assert_eq!(
            expected_hash(&sums, "Begone-9.0.0-windows-x64.zip"),
            Some(h)
        );
        assert_eq!(expected_hash(&sums, "other.zip"), None);
    }

    #[test]
    fn only_github_downloads_are_used() {
        assert!(trusted("https://github.com/x/y/releases/download/v1/a.zip"));
        assert!(trusted("https://objects.githubusercontent.com/abc"));
        assert!(!trusted("http://github.com/a"));
        assert!(!trusted("https://github.com.evil.example/a"));
        assert!(!trusted("https://evil.example/github.com/a"));
        assert!(!trusted("file:///C:/x.zip") || std::env::var_os("BEGONE_UPDATE_FEED").is_some());
    }

    #[test]
    fn releases_are_read() {
        let json = r#"{"tag_name":"v99.0.0","body":"New things","published_at":"2026-12-14T16:00:00Z",
          "html_url":"https://github.com/x/y/releases/tag/v99.0.0","draft":false,
          "assets":[{"name":"Begone-99.0.0-windows-x64.zip","browser_download_url":"https://github.com/x/y/releases/download/v99.0.0/Begone-99.0.0-windows-x64.zip","size":5000000},
                    {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/x/y/releases/download/v99.0.0/SHA256SUMS.txt","size":90}]}"#;
        let f = read_release(json).unwrap();
        assert!(f.info.newer);
        assert_eq!(f.info.latest, "99.0.0");
        assert_eq!(f.info.size, Some(5_000_000));
        let bad = json.replace(
            "https://github.com/x/y/releases/download/v99.0.0/Begone",
            "https://evil.example/Begone",
        );
        assert!(read_release(&bad).is_err());
        let now = current();
        let old = json
            .replace("v99.0.0", &format!("v{now}"))
            .replace("99.0.0", now);
        assert!(!read_release(&old).unwrap().info.newer);
    }

    /// Windows only, with BEGONE_TEST_UPDATE=1: the helper swaps files in a folder.
    #[cfg(windows)]
    #[test]
    fn helper_swaps_the_files() {
        if std::env::var_os("BEGONE_TEST_UPDATE").is_none() {
            return;
        }
        let base = std::env::temp_dir().join(format!("begone-upd-test-{}", std::process::id()));
        let from = base.join("new");
        let to = base.join("app");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("begone-app.exe"), b"new").unwrap();
        std::fs::write(to.join("begone-app.exe"), b"old").unwrap();
        std::fs::write(to.join("keep.txt"), b"keep").unwrap();
        // A process that has already exited stands in for Begone.
        let done = std::process::Command::new("cmd")
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        let pid = done.id();
        let _ = done.wait_with_output();
        let script = apply_script(pid, &from, &to, false);
        crate::system::powershell(&script).unwrap();
        assert_eq!(std::fs::read(to.join("begone-app.exe")).unwrap(), b"new");
        assert_eq!(std::fs::read(to.join("keep.txt")).unwrap(), b"keep");
        // The log says what happened.
        let log = std::fs::read_to_string(base.join("update.log")).unwrap();
        assert!(log.contains("replaced begone-app.exe"), "{log}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Windows only, with BEGONE_TEST_UPDATE=1: a release on disk is found,
    /// downloaded, checked and unpacked, and a bad checksum is refused.
    #[cfg(windows)]
    #[test]
    fn a_release_is_downloaded_and_checked() {
        if std::env::var_os("BEGONE_TEST_UPDATE").is_none() {
            return;
        }
        let base = std::env::temp_dir().join(format!("begone-rel-test-{}", std::process::id()));
        let src = base.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("begone-app.exe"), b"new app").unwrap();
        std::fs::write(src.join("begone.exe"), b"new scanner").unwrap();
        let zip = base.join("Begone-99.0.0-windows-x64.zip");
        let hash = crate::system::powershell(&format!(
            "$ErrorActionPreference='Stop'\nCompress-Archive -Path '{}\\*' -DestinationPath '{}' -Force\n(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash",
            src.display(), zip.display(), zip.display()
        ))
        .unwrap();
        let sums = base.join("SHA256SUMS.txt");
        let url = |p: &Path| format!("file:///{}", p.display().to_string().replace('\\', "/"));
        let feed = base.join("latest.json");
        let write_feed = |sum: &str| {
            std::fs::write(
                &sums,
                format!(
                    "{}  Begone-99.0.0-windows-x64.zip\n",
                    sum.trim().to_lowercase()
                ),
            )
            .unwrap();
            let json = serde_json::json!({
                "tag_name": "v99.0.0", "body": "test", "draft": false,
                "assets": [
                    {"name": "Begone-99.0.0-windows-x64.zip", "browser_download_url": url(&zip), "size": 100},
                    {"name": "SHA256SUMS.txt", "browser_download_url": url(&sums), "size": 90}
                ]
            });
            std::fs::write(&feed, json.to_string()).unwrap();
        };
        std::env::set_var("BEGONE_UPDATE_FEED", &feed);

        write_feed(&hash);
        let info = check().expect("check");
        assert!(info.newer && info.latest == "99.0.0", "{info:?}");
        let files = download("99.0.0", &|s| eprintln!("update: {s}")).expect("download");
        assert_eq!(
            std::fs::read(files.join("begone-app.exe")).unwrap(),
            b"new app"
        );

        write_feed(&"0".repeat(64));
        check().unwrap();
        let err = download("99.0.0", &|_| {}).unwrap_err();
        assert!(err.contains("checksum"), "{err}");

        std::env::remove_var("BEGONE_UPDATE_FEED");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod feedback_tests {
    #[test]
    fn feedback_link_is_this_repos_and_encoded() {
        let url = super::feedback_url(4, "Love it & more\nsecond line");
        assert!(url.starts_with("https://github.com/Rohith-Subramanian-Nithyadevi/Begone/issues/new?labels=feedback&title="));
        assert!(url.contains("Love%20it%20%26%20more"));
        assert!(!url.contains(' '));
        assert!(
            url.contains("Rating%3A%2A%2A%204%20of%205")
                || url.contains("%2A%2ARating%3A%2A%2A%204%20of%205")
        );
    }
}
