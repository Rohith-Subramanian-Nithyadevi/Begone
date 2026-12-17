//! `begone`: scan, explain, and move things to a holding area you can undo.
//!
//! Nothing in this program deletes files. `quarantine` moves one item that you
//! name into the holding area after asking, and `restore` puts it back.

use anyhow::{bail, Context, Result};
use begone_core::analyze::{analyze, AnalyzeOptions};
use begone_core::format::{human_bytes, parse_size, ymd};
use begone_core::model::SystemSnapshot;
use begone_core::quarantine::Quarantine;
use clap::{Parser, Subcommand};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
mod windows;

#[derive(Parser)]
#[command(
    name = "begone",
    version,
    about = "Context-aware storage cleaner for Windows. Explains every finding; deletes only what you discard from the holding area."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Look for leftovers, caches and unused apps. Read-only.
    Scan {
        /// Also write the full report as JSON to this file.
        #[arg(long)]
        json: Option<PathBuf>,
        /// How many findings to print.
        #[arg(long, default_value_t = 25)]
        top: usize,
        /// Hide findings smaller than this (e.g. 50MB, 1GB).
        #[arg(long, default_value = "10MB")]
        min_size: String,
        /// Days without changes before an unowned folder counts as a leftover.
        #[arg(long, default_value_t = 90)]
        stale_days: i64,
        /// Days without a launch before an app counts as unused.
        #[arg(long, default_value_t = 180)]
        unused_days: i64,
        /// Also list folders no app explains but something still writes to.
        #[arg(long)]
        all: bool,
        /// Analyze a saved snapshot (see `collect`) instead of this machine.
        #[arg(long)]
        snapshot: Option<PathBuf>,
    },
    /// Save what Begone collected about this machine (apps, usage, folders) as JSON.
    Collect {
        #[arg(long, default_value = "begone-snapshot.json")]
        out: PathBuf,
    },
    /// Move one folder or file to the holding area. Undo with `restore`.
    Quarantine {
        path: PathBuf,
        /// Why you are moving it (kept in the holding area's list).
        #[arg(long, default_value = "moved by user")]
        reason: String,
        /// Skip the confirmation question.
        #[arg(long)]
        yes: bool,
        /// Extra folder that items may be moved out of (used with snapshots and tests).
        #[arg(long = "allow-root")]
        allow_roots: Vec<PathBuf>,
    },
    /// Put a held item back where it came from.
    Restore { id: String },
    /// Delete a held item for good, so its space comes back. Cannot be undone.
    Discard {
        id: String,
        /// Skip the confirmation question.
        #[arg(long)]
        yes: bool,
    },
    /// List what is in the holding area.
    Held,
    /// Check that Begone can read Windows Prefetch files. Read-only.
    #[command(hide = true)]
    Prefetch {
        /// Folder of .pf files (default: C:\Windows\Prefetch).
        dir: Option<PathBuf>,
        /// Exit with an error if any file fails to parse.
        #[arg(long)]
        strict: bool,
    },
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `%LOCALAPPDATA%\Begone\Quarantine` on Windows; `BEGONE_HOME` overrides.
fn holding_area() -> Result<Quarantine> {
    let base = if let Some(h) = std::env::var_os("BEGONE_HOME") {
        PathBuf::from(h)
    } else if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(l).join("Begone")
    } else if let Some(h) = std::env::var_os("HOME") {
        PathBuf::from(h).join(".local/share/begone")
    } else {
        bail!("cannot find a place for the holding area; set BEGONE_HOME");
    };
    Ok(Quarantine::open(base.join("Quarantine"))?)
}

fn collect_snapshot() -> Result<SystemSnapshot> {
    #[cfg(windows)]
    {
        Ok(windows::collect())
    }
    #[cfg(not(windows))]
    {
        bail!("scanning this machine needs Windows. On other systems, pass --snapshot with a file made by `begone collect` on Windows.")
    }
}

fn default_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        windows::default_roots()
            .into_iter()
            .map(|r| r.path)
            .collect()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn confirm(question: &str) -> Result<bool> {
    print!("{question} [y/N] ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

/// Run the scanner with these arguments (the first is the program name),
/// as `begone.exe` does. The desktop app calls this too, so it works on its
/// own when begone.exe isn't beside it.
pub fn run_from<I, T>(args: I) -> Result<()>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let cli = Cli::parse_from(args);
    match cli.command {
        Command::Scan {
            json,
            top,
            min_size,
            stale_days,
            unused_days,
            all,
            snapshot,
        } => {
            let mut snap = match snapshot {
                Some(p) => serde_json::from_slice(
                    &std::fs::read(&p).with_context(|| format!("reading {}", p.display()))?,
                )
                .context("snapshot is not valid Begone JSON")?,
                None => collect_snapshot()?,
            };
            if let Ok(q) = holding_area() {
                snap.quarantined_originals = q
                    .entries()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|e| e.original)
                    .collect();
            }
            let mut opts = AnalyzeOptions::new(now());
            opts.min_size =
                parse_size(&min_size).context("--min-size should look like 50MB or 1GB")?;
            opts.stale_days = stale_days;
            opts.unused_app_days = unused_days;
            opts.include_unknown = all;
            let report = analyze(&snap, &opts);
            print!("{}", report.render_text(top));
            if let Some(p) = json {
                std::fs::write(&p, serde_json::to_vec_pretty(&report)?)?;
                println!("\nFull report written to {}", p.display());
            }
            println!("\nNothing was changed. To move an item to the holding area: begone quarantine \"<path>\"");
        }
        Command::Prefetch { dir, strict } => {
            let dir = match dir {
                Some(d) => d,
                None => PathBuf::from(
                    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()),
                )
                .join("Prefetch"),
            };
            let mut ok = Vec::new();
            let mut failed = Vec::new();
            for e in std::fs::read_dir(&dir)?.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.to_lowercase().ends_with(".pf") {
                    continue;
                }
                match std::fs::read(e.path())
                    .map_err(|e| e.to_string())
                    .and_then(|b| begone_core::prefetch::parse(&b).map_err(|e| e.to_string()))
                {
                    Ok(p) => ok.push(p),
                    Err(err) => failed.push(format!("{name}: {err}")),
                }
            }
            let mut versions = std::collections::BTreeMap::new();
            for p in &ok {
                *versions.entry(p.version).or_insert(0usize) += 1;
            }
            println!(
                "{} parsed, {} failed in {} (format versions: {versions:?})",
                ok.len(),
                failed.len(),
                dir.display()
            );
            ok.sort_by_key(|p| std::cmp::Reverse(p.run_count));
            for p in ok.iter().take(10) {
                println!(
                    "  {:<32} runs {:>5}  last {}  folders {:>4}  path {}",
                    p.program_name(),
                    p.run_count,
                    p.last_run()
                        .map(begone_core::format::ymd)
                        .unwrap_or_default(),
                    p.touched_dirs().len(),
                    p.exe_path().unwrap_or_else(|| "?".into())
                );
            }
            for f in failed.iter().take(10) {
                println!("  failed: {f}");
            }
            if strict && !failed.is_empty() {
                bail!("{} Prefetch files could not be parsed", failed.len());
            }
        }
        Command::Collect { out } => {
            let snap = collect_snapshot()?;
            std::fs::write(&out, serde_json::to_vec_pretty(&snap)?)?;
            println!(
                "Saved {} apps, {} usage records, {} program-folder records and {} folders to scan in {}",
                snap.apps.len(),
                snap.usage.len(),
                snap.activity.len(),
                snap.roots.len(),
                out.display()
            );
            let mut by_source = std::collections::BTreeMap::new();
            for a in &snap.apps {
                *by_source.entry(format!("{:?}", a.source)).or_insert(0usize) += 1;
            }
            println!("Apps by source: {by_source:?}");
            let mut by_usage = std::collections::BTreeMap::new();
            for u in &snap.usage {
                *by_usage.entry(format!("{:?}", u.source)).or_insert(0usize) += 1;
            }
            println!("Usage records by source: {by_usage:?}");
            println!("Store package list read: {}", snap.store_inventory);
            for n in &snap.notes {
                println!("Note: {n}");
            }
        }
        Command::Quarantine {
            path,
            reason,
            yes,
            allow_roots,
        } => {
            let q = holding_area()?;
            let mut roots = default_roots();
            roots.extend(allow_roots);
            q.check_movable(&path, &roots)?;
            let size = begone_core::walk::folder_stats(&path, &Default::default()).size_bytes
                + std::fs::metadata(&path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map_or(0, |m| m.len());
            println!("{} ({})", path.display(), human_bytes(size));
            println!(
                "It will be moved to {} and can be put back with `begone restore`.",
                q.root().display()
            );
            if !yes && !confirm("Move it?")? {
                println!("Left it where it is.");
                return Ok(());
            }
            let e = q.put(&path, &roots, &reason, now())?;
            println!("Moved. Undo with: begone restore {}", e.id);
        }
        Command::Restore { id } => {
            let e = holding_area()?.restore(&id)?;
            println!("Put back {}", e.original.display());
        }
        Command::Discard { id, yes } => {
            let q = holding_area()?;
            let entry = q
                .entries()?
                .into_iter()
                .find(|e| e.id == id)
                .with_context(|| format!("no held item with id {id}"))?;
            if !yes
                && !confirm(&format!(
                    "Delete {} ({}) for good? This cannot be undone.",
                    entry.original.display(),
                    human_bytes(entry.size_bytes)
                ))?
            {
                println!("Kept it.");
                return Ok(());
            }
            let e = q.discard(&id)?;
            println!(
                "Deleted {} for good; {} freed.",
                e.original.display(),
                human_bytes(e.size_bytes)
            );
        }
        Command::Held => {
            let q = holding_area()?;
            let entries = q.entries()?;
            if entries.is_empty() {
                println!("The holding area is empty.");
            }
            let total: u64 = entries.iter().map(|e| e.size_bytes).sum();
            for e in &entries {
                println!(
                    "{}  {:>9}  {}  {}",
                    e.id,
                    human_bytes(e.size_bytes),
                    ymd(e.moved_at),
                    e.original.display()
                );
            }
            if !entries.is_empty() {
                println!(
                    "{} items, {} held in {}",
                    entries.len(),
                    human_bytes(total),
                    q.root().display()
                );
            }
        }
    }
    Ok(())
}
