//! Fetch: find any file, folder or app by name, as you type.
//!
//! Every fixed drive gets an in-memory index of names and parent folders.
//!
//! * **Fast way (administrator, NTFS):** the whole drive's file table is read
//!   in one go through the change journal (`FSCTL_ENUM_USN_DATA`), which takes
//!   seconds even for millions of files, and the journal is then read every
//!   second (`FSCTL_READ_USN_JOURNAL`) so new, renamed and deleted files show up
//!   straight away. Read-only: nothing on the drive is changed.
//! * **Fallback (no administrator rights, or not NTFS):** every folder is
//!   listed in parallel, and the index is rebuilt when it gets old.
//!
//! A search checks every name in parallel, so a query over a million names
//! takes a few milliseconds. Names live in two big strings (as written, and
//! lower-cased for matching), so a million entries take tens of megabytes.

use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DIR: u8 = 1;
const GONE: u8 = 2;
/// Inside a folder people rarely look for things in (Windows, WinSxS,
/// node_modules, .git, the recycle bin): still found, listed lower.
const NOISE: u8 = 4;
const HIDDEN: u8 = 8;

/// Top-level folders whose contents are listed lower.
const NOISE_TOP: &[&str] = &[
    "windows",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "$winreagent",
    "$windows.~bt",
    "$windows.~ws",
    "programdata",
];
/// Folders, anywhere, whose contents are listed lower.
const NOISE_ANY: &[&str] = &[
    "node_modules",
    ".git",
    "__pycache__",
    ".cache",
    "winsxs",
    "temp",
    "cache",
    "cache_data",
    ".gradle",
    ".cargo",
    ".rustup",
    "site-packages",
];

#[derive(Debug, Clone, Copy)]
struct Entry {
    parent: u32,
    name: u32,
    low: u32,
    name_len: u16,
    low_len: u16,
    flags: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Method {
    /// Read from the drive's file table; kept current from its change journal.
    FileTable,
    /// Listed folder by folder.
    Folders,
}

struct Journal {
    id: u64,
    next: i64,
}

pub struct Volume {
    /// `C:\`
    root: String,
    names: String,
    lower: String,
    entries: Vec<Entry>,
    /// File table record number -> entry (fast way only).
    by_record: HashMap<u64, u32>,
    journal: Option<Journal>,
    method: Method,
}

impl Volume {
    fn new(root: &str, method: Method) -> Self {
        let mut v = Volume {
            root: root.to_string(),
            names: String::new(),
            lower: String::new(),
            entries: Vec::new(),
            by_record: HashMap::new(),
            journal: None,
            method,
        };
        // Entry 0 is the drive's root folder.
        v.push(0, "", DIR);
        v
    }

    fn push(&mut self, parent: u32, name: &str, flags: u8) -> u32 {
        let (name_at, name_len) = self.store(name);
        let low = name.to_lowercase();
        let (low_at, low_len) = self.store_lower(&low);
        self.entries.push(Entry {
            parent,
            name: name_at,
            low: low_at,
            name_len,
            low_len,
            flags,
        });
        (self.entries.len() - 1) as u32
    }

    fn store(&mut self, s: &str) -> (u32, u16) {
        let s = clip(s);
        let at = self.names.len() as u32;
        self.names.push_str(s);
        (at, s.len() as u16)
    }

    fn store_lower(&mut self, s: &str) -> (u32, u16) {
        let s = clip(s);
        let at = self.lower.len() as u32;
        self.lower.push_str(s);
        (at, s.len() as u16)
    }

    fn rename(&mut self, i: u32, parent: u32, name: &str) {
        let (name_at, name_len) = self.store(name);
        let (low_at, low_len) = self.store_lower(&name.to_lowercase());
        let noise = self.inherits_noise(parent, &name.to_lowercase());
        let e = &mut self.entries[i as usize];
        e.parent = parent;
        e.name = name_at;
        e.name_len = name_len;
        e.low = low_at;
        e.low_len = low_len;
        e.flags &= !(GONE | NOISE);
        if noise {
            e.flags |= NOISE;
        }
    }

    fn name(&self, e: &Entry) -> &str {
        &self.names[e.name as usize..e.name as usize + e.name_len as usize]
    }

    fn low(&self, e: &Entry) -> &str {
        &self.lower[e.low as usize..e.low as usize + e.low_len as usize]
    }

    /// Full path of entry `i`, or `None` if it no longer reaches the root.
    fn path(&self, i: u32) -> Option<String> {
        let mut parts = Vec::new();
        let mut at = i;
        for _ in 0..512 {
            if at == 0 {
                parts.reverse();
                return Some(format!(
                    "{}{}",
                    self.root,
                    parts.join(std::path::MAIN_SEPARATOR_STR)
                ));
            }
            let e = self.entries.get(at as usize)?;
            if e.flags & GONE != 0 {
                return None;
            }
            parts.push(self.name(e));
            at = e.parent;
        }
        None
    }

    fn inherits_noise(&self, parent: u32, low: &str) -> bool {
        let p = &self.entries[parent as usize];
        p.flags & NOISE != 0
            || (parent == 0 && NOISE_TOP.contains(&low))
            || NOISE_ANY.contains(&low)
    }

    /// Mark everything inside a noisy folder. Entries can arrive in any order
    /// (the file table isn't sorted by folder), so each chain is followed up
    /// once and remembered.
    fn mark_noise(&mut self) {
        let n = self.entries.len();
        // 0 unknown, 1 quiet, 2 noisy
        let mut state = vec![0u8; n];
        state[0] = 1;
        let mut chain = Vec::new();
        for i in 1..n {
            if state[i] != 0 {
                continue;
            }
            chain.clear();
            let mut at = i;
            let mut verdict = 1;
            for _ in 0..512 {
                if state[at] != 0 {
                    verdict = state[at];
                    break;
                }
                chain.push(at);
                let parent = self.entries[at].parent as usize;
                if parent >= n || parent == at {
                    break;
                }
                at = parent;
            }
            // Walk back down from the known ancestor.
            for &c in chain.iter().rev() {
                let e = self.entries[c];
                let low = self.low(&e);
                let own = (e.parent == 0 && NOISE_TOP.contains(&low)) || NOISE_ANY.contains(&low);
                if own {
                    verdict = 2;
                }
                state[c] = verdict;
            }
            // A noisy folder makes its contents noisy, not its siblings: the
            // verdict passed down the chain already covers that.
        }
        for (i, e) in self.entries.iter_mut().enumerate() {
            if state[i] == 2 {
                e.flags |= NOISE;
            }
        }
    }
}

fn clip(s: &str) -> &str {
    if s.len() <= u16::MAX as usize {
        return s;
    }
    let mut end = u16::MAX as usize;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A Start menu app (from `Get-StartApps`), including Store apps.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct App {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "AppID")]
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// idle, building, ready, failed
    pub state: &'static str,
    pub method: Option<Method>,
    pub files: u64,
    pub drives: Vec<String>,
    pub apps: usize,
    pub build_ms: u64,
    /// New and renamed files appear without rebuilding.
    pub live: bool,
    /// Unix seconds of the last full build.
    pub built_at: u64,
    pub error: Option<String>,
}

impl Default for Status {
    fn default() -> Self {
        Status {
            state: "idle",
            method: None,
            files: 0,
            drives: Vec::new(),
            apps: 0,
            build_ms: 0,
            live: false,
            built_at: 0,
            error: None,
        }
    }
}

static INDEX: RwLock<Vec<Volume>> = RwLock::new(Vec::new());
static APPS: RwLock<Vec<App>> = RwLock::new(Vec::new());
static STATUS: Mutex<Option<Status>> = Mutex::new(None);
static JOURNAL_THREAD: std::sync::Once = std::sync::Once::new();

pub fn status() -> Status {
    STATUS.lock().unwrap().clone().unwrap_or_default()
}

fn set_status(f: impl FnOnce(&mut Status)) {
    let mut g = STATUS.lock().unwrap();
    let s = g.get_or_insert_with(Status::default);
    f(s);
}

/// Build the index of `roots` in the background unless it is already being
/// built. `force` rebuilds a ready index.
pub fn start(
    roots: Vec<String>,
    force: bool,
    load_apps: impl FnOnce() -> Vec<App> + Send + 'static,
) {
    {
        let mut g = STATUS.lock().unwrap();
        let s = g.get_or_insert_with(Status::default);
        if s.state == "building" || (s.state == "ready" && !force) {
            return;
        }
        s.state = "building";
        s.error = None;
        s.files = 0;
        s.drives = roots.clone();
    }
    std::thread::spawn(move || {
        let apps = std::thread::spawn(load_apps);
        let started = Instant::now();
        let built: Vec<Volume> = roots
            .par_iter()
            .filter_map(|r| build_volume(r).ok())
            .collect();
        let files: u64 = built.iter().map(|v| v.entries.len() as u64 - 1).sum();
        let method = if built.iter().all(|v| v.method == Method::FileTable) && !built.is_empty() {
            Method::FileTable
        } else {
            Method::Folders
        };
        let live = !built.is_empty() && built.iter().all(|v| v.journal.is_some());
        let ok = !built.is_empty();
        *INDEX.write().unwrap() = built;
        let apps = apps.join().unwrap_or_default();
        let app_count = apps.len();
        if !apps.is_empty() {
            *APPS.write().unwrap() = apps;
        }
        set_status(|s| {
            s.state = if ok { "ready" } else { "failed" };
            s.method = ok.then_some(method);
            s.files = files;
            s.apps = app_count;
            s.build_ms = started.elapsed().as_millis() as u64;
            s.live = live;
            s.built_at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if !ok {
                s.error = Some("Begone couldn't read any drive to search.".into());
            }
        });
        if live {
            JOURNAL_THREAD.call_once(|| {
                std::thread::spawn(|| loop {
                    std::thread::sleep(Duration::from_millis(1000));
                    follow_journals();
                });
            });
        }
    });
}

fn build_volume(root: &str) -> Result<Volume, String> {
    #[cfg(windows)]
    {
        match ntfs::read_file_table(root) {
            Ok(v) => return Ok(v),
            Err(e) => crate::log_line(&format!(
                "search: {root} file table not readable ({e}); listing folders"
            )),
        }
    }
    Ok(walk_volume(root))
}

/// Fallback: list every folder in parallel.
pub fn walk_volume(root: &str) -> Volume {
    struct Item {
        name: String,
        dir: bool,
        hidden: bool,
        kids: Vec<Item>,
    }
    fn walk(dir: &Path) -> Vec<Item> {
        let Some(list) = crate::space::list(dir) else {
            return Vec::new();
        };
        list.into_par_iter()
            .filter(|e| !e.link)
            .map(|e| {
                let kids = if e.dir {
                    walk(&dir.join(&e.name))
                } else {
                    Vec::new()
                };
                Item {
                    hidden: e.hidden,
                    name: e.name,
                    dir: e.dir,
                    kids,
                }
            })
            .collect()
    }
    fn flatten(v: &mut Volume, parent: u32, items: Vec<Item>) {
        for it in items {
            let low = it.name.to_lowercase();
            let mut flags = if it.dir { DIR } else { 0 };
            if it.hidden {
                flags |= HIDDEN;
            }
            if v.inherits_noise(parent, &low) {
                flags |= NOISE;
            }
            let i = v.push(parent, &it.name, flags);
            flatten(v, i, it.kids);
        }
    }
    let mut v = Volume::new(root, Method::Folders);
    let items = walk(Path::new(root));
    flatten(&mut v, 0, items);
    v
}

/// Apply new changes from every drive's change journal.
fn follow_journals() {
    #[cfg(windows)]
    {
        let roots: Vec<(String, u64, i64)> = INDEX
            .read()
            .unwrap()
            .iter()
            .filter_map(|v| v.journal.as_ref().map(|j| (v.root.clone(), j.id, j.next)))
            .collect();
        for (root, id, next) in roots {
            match ntfs::read_journal(&root, id, next) {
                Ok((changes, new_next)) => {
                    if changes.is_empty() && new_next == next {
                        continue;
                    }
                    let mut g = INDEX.write().unwrap();
                    if let Some(v) = g.iter_mut().find(|v| v.root == root) {
                        let added = apply(v, &changes);
                        if let Some(j) = v.journal.as_mut() {
                            j.next = new_next;
                        }
                        drop(g);
                        if added != 0 {
                            set_status(|s| s.files = (s.files as i64 + added).max(0) as u64);
                        }
                    }
                }
                Err(e) => {
                    crate::log_line(&format!(
                        "search: journal on {root} stopped ({e}); rebuilding"
                    ));
                    set_status(|s| s.live = false);
                    // The journal wrapped or was reset: read the whole table again.
                    if let Ok(fresh) = build_volume(&root) {
                        let mut g = INDEX.write().unwrap();
                        if let Some(v) = g.iter_mut().find(|v| v.root == root) {
                            *v = fresh;
                        }
                        set_status(|s| s.live = true);
                    }
                }
            }
        }
    }
}

/// One change from a journal: what happened to which file.
#[derive(Debug, Clone)]
pub struct Change {
    pub record: u64,
    pub parent: u64,
    pub name: String,
    pub dir: bool,
    pub hidden: bool,
    pub created: bool,
    pub deleted: bool,
    pub renamed: bool,
}

/// Apply journal changes; returns how many files were added minus removed.
fn apply(v: &mut Volume, changes: &[Change]) -> i64 {
    let mut net = 0;
    for c in changes {
        if c.deleted {
            if let Some(i) = v.by_record.remove(&c.record) {
                v.entries[i as usize].flags |= GONE;
                net -= 1;
            }
            continue;
        }
        if !(c.created || c.renamed) {
            continue;
        }
        let parent = *v.by_record.get(&c.parent).unwrap_or(&u32::MAX);
        if parent == u32::MAX {
            continue;
        }
        if let Some(&i) = v.by_record.get(&c.record) {
            v.rename(i, parent, &c.name);
        } else {
            let mut flags = if c.dir { DIR } else { 0 };
            if c.hidden {
                flags |= HIDDEN;
            }
            if v.inherits_noise(parent, &c.name.to_lowercase()) {
                flags |= NOISE;
            }
            let i = v.push(parent, &c.name, flags);
            v.by_record.insert(c.record, i);
            net += 1;
        }
    }
    net
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    All,
    Folders,
    Documents,
    Pictures,
    Media,
    Programs,
    Code,
}

fn ext_of(low: &str) -> &str {
    low.rsplit_once('.').map_or("", |(_, e)| e)
}

pub fn kind_of(low: &str, dir: bool) -> &'static str {
    if dir {
        return "folder";
    }
    match ext_of(low) {
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" | "odt"
        | "ods" | "odp" | "rtf" | "epub" | "pages" | "key" | "numbers" => "document",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "heic" | "heif" | "tif"
        | "tiff" | "raw" | "cr2" | "nef" | "arw" | "psd" | "ico" => "picture",
        "mp3" | "mp4" | "mkv" | "avi" | "mov" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "wmv"
        | "webm" | "m4v" | "opus" => "media",
        "exe" | "msi" | "lnk" | "appx" | "msix" | "bat" | "cmd" => "program",
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "java" | "c" | "cpp" | "h" | "hpp" | "cs"
        | "go" | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "ipynb" | "kt" | "swift"
        | "sql" | "sh" | "ps1" => "code",
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "xz" | "bz2" => "archive",
        _ => "file",
    }
}

fn wanted(kind: Kind, low: &str, dir: bool) -> bool {
    match kind {
        Kind::All => true,
        Kind::Folders => dir,
        Kind::Documents => !dir && kind_of(low, false) == "document",
        Kind::Pictures => !dir && kind_of(low, false) == "picture",
        Kind::Media => !dir && kind_of(low, false) == "media",
        Kind::Programs => !dir && kind_of(low, false) == "program",
        Kind::Code => !dir && kind_of(low, false) == "code",
    }
}

/// How well `low` matches the first term: 0 exact, 1 starts with it, 2 a word
/// in it starts with it, 3 somewhere inside.
fn closeness(low: &str, whole: &str, first: &str) -> u32 {
    if low == whole || low.rsplit_once('.').is_some_and(|(stem, _)| stem == whole) {
        return 0;
    }
    if low.starts_with(first) {
        return 1;
    }
    let bytes = low.as_bytes();
    let word_start = low
        .match_indices(first)
        .any(|(at, _)| at > 0 && matches!(bytes[at - 1], b' ' | b'-' | b'_' | b'.' | b'(' | b'['));
    if word_start {
        2
    } else {
        3
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: String,
    pub dir: bool,
    pub kind: &'static str,
    pub size: Option<u64>,
    /// Unix seconds.
    pub modified: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppHit {
    pub name: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Results {
    pub query: String,
    pub apps: Vec<AppHit>,
    pub hits: Vec<Hit>,
    /// How many names matched in all.
    pub total: u64,
    pub micros: u64,
}

pub fn search(query: &str, kind: Kind, limit: usize) -> Results {
    let started = Instant::now();
    let whole = query.trim().to_lowercase();
    let terms: Vec<&str> = whole.split_whitespace().collect();
    let empty = Results {
        query: query.to_string(),
        apps: Vec::new(),
        hits: Vec::new(),
        total: 0,
        micros: 0,
    };
    let Some(first) = terms.first().copied() else {
        return empty;
    };

    let apps = if matches!(kind, Kind::All | Kind::Programs) {
        let list = APPS.read().unwrap();
        let mut found: Vec<(u32, &App)> = list
            .iter()
            .filter_map(|a| {
                let low = a.name.to_lowercase();
                terms
                    .iter()
                    .all(|t| low.contains(t))
                    .then(|| (closeness(&low, &whole, first), a))
            })
            .collect();
        found.sort_by_key(|(c, a)| (*c, a.name.len()));
        found
            .into_iter()
            .take(6)
            .map(|(_, a)| AppHit {
                name: a.name.clone(),
                id: a.id.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let index = INDEX.read().unwrap();
    // (score, volume, entry)
    let mut found: Vec<(u64, u32, u32)> = index
        .iter()
        .enumerate()
        .flat_map(|(vi, v)| {
            v.entries
                .par_iter()
                .enumerate()
                .skip(1)
                .filter_map(|(i, e)| {
                    if e.flags & GONE != 0 {
                        return None;
                    }
                    let low = v.low(e);
                    if !low.contains(first) || !terms[1..].iter().all(|t| low.contains(t)) {
                        return None;
                    }
                    let dir = e.flags & DIR != 0;
                    if !wanted(kind, low, dir) {
                        return None;
                    }
                    let mut score = u64::from(closeness(low, &whole, first)) << 40;
                    if e.flags & NOISE != 0 {
                        score += 4 << 40;
                    }
                    if e.flags & HIDDEN != 0 {
                        score += 2 << 40;
                    }
                    score += (e.low_len as u64) << 20;
                    Some((score, vi as u32, i as u32))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let total = found.len() as u64;
    // Paths can fail to resolve (a parent was deleted), so take a few spare.
    let want = (limit + limit / 2 + 8).min(found.len());
    if want < found.len() {
        found.select_nth_unstable(want);
        found.truncate(want);
    }
    found.sort_unstable();
    let mut hits = Vec::with_capacity(limit);
    for (_, vi, i) in found {
        if hits.len() == limit {
            break;
        }
        let v = &index[vi as usize];
        let e = &v.entries[i as usize];
        let Some(path) = v.path(i) else { continue };
        let folder = Path::new(&path)
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        hits.push(Hit {
            name: v.name(e).to_string(),
            dir: e.flags & DIR != 0,
            kind: kind_of(v.low(e), e.flags & DIR != 0),
            path,
            folder,
            size: None,
            modified: None,
        });
    }
    drop(index);
    // Size and date only for what is shown: one small read each.
    hits.par_iter_mut().for_each(|h| {
        if let Ok(md) = std::fs::symlink_metadata(&h.path) {
            if !h.dir {
                h.size = Some(md.len());
            }
            h.modified = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
        }
    });
    Results {
        query: query.to_string(),
        apps,
        hits,
        total,
        micros: started.elapsed().as_micros() as u64,
    }
}

/// Roughly how much memory the index takes now.
pub fn memory_bytes() -> u64 {
    INDEX
        .read()
        .unwrap()
        .iter()
        .map(|v| {
            (v.names.capacity()
                + v.lower.capacity()
                + v.entries.capacity() * std::mem::size_of::<Entry>()
                + v.by_record.capacity() * 16) as u64
        })
        .sum()
}

/// Drop the index. It is built again the next time Fetch is opened.
pub fn clear() {
    *INDEX.write().unwrap() = Vec::new();
    set_status(|s| *s = Status::default());
}

/// Is this one of the Start menu apps Fetch found?
pub fn known_app(id: &str) -> bool {
    APPS.read().unwrap().iter().any(|a| a.id == id)
}

/// Replace the whole index (tests, and the folder fallback).
#[cfg(test)]
pub fn set_index(v: Vec<Volume>) {
    *INDEX.write().unwrap() = v;
}

#[cfg(test)]
pub fn set_apps(v: Vec<App>) {
    *APPS.write().unwrap() = v;
}

#[cfg(windows)]
mod ntfs {
    //! Reading the NTFS file table and change journal. Read-only.
    use super::{Change, Journal, Method, Volume, DIR, HIDDEN};
    use std::collections::HashMap;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL,
        USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    /// The low 48 bits of a file reference: its record in the file table.
    const RECORD: u64 = 0x0000_FFFF_FFFF_FFFF;
    const ATTR_DIRECTORY: u32 = 0x10;
    const ATTR_HIDDEN: u32 = 0x2;
    const ATTR_SYSTEM: u32 = 0x4;
    const ERROR_HANDLE_EOF: i32 = 38;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateFileW and is closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    #[repr(C)]
    struct MftEnumDataV0 {
        start: u64,
        low_usn: i64,
        high_usn: i64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct JournalData {
        id: u64,
        first: i64,
        next: i64,
        lowest_valid: i64,
        max: i64,
        max_size: u64,
        delta: u64,
    }

    #[repr(C)]
    struct ReadJournalV0 {
        start: i64,
        reasons: u32,
        only_on_close: u32,
        timeout: u64,
        bytes_to_wait: u64,
        id: u64,
    }

    fn open_volume(root: &str) -> Result<Handle, String> {
        let letter = root.trim_end_matches('\\');
        if letter.len() != 2 || !letter.ends_with(':') {
            return Err("not a drive root".into());
        }
        // SAFETY: valid path; the handle is wrapped and closed on drop.
        let h = unsafe {
            CreateFileW(
                &HSTRING::from(format!("\\\\.\\{letter}")),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .map_err(|e| e.message())?;
        Ok(Handle(h))
    }

    fn root_record(root: &str) -> Result<u64, String> {
        // SAFETY: valid path; FILE_FLAG_BACKUP_SEMANTICS opens a folder.
        let h = unsafe {
            CreateFileW(
                &HSTRING::from(root),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .map_err(|e| e.message())?;
        let h = Handle(h);
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: open handle, out-pointer to a local.
        unsafe { GetFileInformationByHandle(h.0, &mut info) }.map_err(|e| e.message())?;
        Ok(((u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)) & RECORD)
    }

    fn query_journal(h: &Handle) -> Result<JournalData, String> {
        let mut data = JournalData::default();
        let mut got = 0u32;
        // SAFETY: out buffer is a local of the size passed.
        unsafe {
            DeviceIoControl(
                h.0,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some((&mut data as *mut JournalData).cast()),
                std::mem::size_of::<JournalData>() as u32,
                Some(&mut got),
                None,
            )
        }
        .map_err(|e| e.message())?;
        Ok(data)
    }

    struct Raw {
        record: u64,
        parent: u64,
        reason: u32,
        attrs: u32,
        name: String,
    }

    /// Parse the USN_RECORD_V2 entries in `buf` (after its first 8 bytes).
    fn records(buf: &[u8]) -> Vec<Raw> {
        let rd16 = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
        let rd32 = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let rd64 = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let mut out = Vec::new();
        let mut at = 8;
        while at + 60 <= buf.len() {
            let len = rd32(buf, at) as usize;
            if len < 60 || at + len > buf.len() {
                break;
            }
            let r = &buf[at..at + len];
            if rd16(r, 4) == 2 {
                let name_len = rd16(r, 56) as usize;
                let name_at = rd16(r, 58) as usize;
                if name_at + name_len <= len {
                    let units: Vec<u16> = r[name_at..name_at + name_len]
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect();
                    out.push(Raw {
                        record: rd64(r, 8) & RECORD,
                        parent: rd64(r, 16) & RECORD,
                        reason: rd32(r, 40),
                        attrs: rd32(r, 52),
                        name: String::from_utf16_lossy(&units),
                    });
                }
            }
            at += len;
        }
        out
    }

    pub fn read_file_table(root: &str) -> Result<Volume, String> {
        let h = open_volume(root)?;
        let root_rec = root_record(root)?;
        let journal = query_journal(&h).ok();

        let mut buf = vec![0u8; 1 << 20];
        let mut input = MftEnumDataV0 {
            start: 0,
            low_usn: 0,
            high_usn: journal.as_ref().map_or(i64::MAX, |j| j.next),
        };
        let mut v = Volume::new(root, Method::FileTable);
        v.by_record.insert(root_rec, 0);
        let mut parents: Vec<u64> = vec![root_rec];
        loop {
            let mut got = 0u32;
            // SAFETY: input and output buffers are ours and sized as passed.
            let r = unsafe {
                DeviceIoControl(
                    h.0,
                    FSCTL_ENUM_USN_DATA,
                    Some((&input as *const MftEnumDataV0).cast()),
                    std::mem::size_of::<MftEnumDataV0>() as u32,
                    Some(buf.as_mut_ptr().cast()),
                    buf.len() as u32,
                    Some(&mut got),
                    None,
                )
            };
            if let Err(e) = r {
                if e.code().0 & 0xFFFF == ERROR_HANDLE_EOF {
                    break;
                }
                return Err(e.message());
            }
            let got = got as usize;
            if got < 8 {
                break;
            }
            for raw in records(&buf[..got]) {
                if raw.record == root_rec {
                    continue;
                }
                let mut flags = if raw.attrs & ATTR_DIRECTORY != 0 {
                    DIR
                } else {
                    0
                };
                if raw.attrs & (ATTR_HIDDEN | ATTR_SYSTEM) != 0 {
                    flags |= HIDDEN;
                }
                // Parent is filled in below, once every record is known.
                let i = v.push(0, &raw.name, flags);
                v.by_record.insert(raw.record, i);
                parents.push(raw.parent);
            }
            input.start = u64::from_le_bytes(buf[..8].try_into().unwrap());
        }
        // Resolve parents. Records whose parent isn't in the table (NTFS's own
        // metadata) point at an index that never reaches the root and are
        // never shown.
        let missing = v.entries.len() as u32;
        let by_record: &HashMap<u64, u32> = &v.by_record;
        let resolved: Vec<u32> = parents
            .iter()
            .map(|p| *by_record.get(p).unwrap_or(&missing))
            .collect();
        for (e, p) in v.entries.iter_mut().zip(resolved).skip(1) {
            e.parent = p;
        }
        // A sentinel for "no parent": gone, so paths through it fail.
        v.push(missing, "", super::GONE);
        v.entries[0].parent = 0;
        v.mark_noise();
        v.journal = journal.map(|j| Journal {
            id: j.id,
            next: j.next,
        });
        Ok(v)
    }

    pub fn read_journal(root: &str, id: u64, next: i64) -> Result<(Vec<Change>, i64), String> {
        let h = open_volume(root)?;
        let mut buf = vec![0u8; 1 << 16];
        let mut start = next;
        let mut changes = Vec::new();
        // Read until caught up, at most a few batches per tick.
        for _ in 0..64 {
            let input = ReadJournalV0 {
                start,
                reasons: USN_REASON_FILE_CREATE
                    | USN_REASON_FILE_DELETE
                    | USN_REASON_RENAME_NEW_NAME,
                only_on_close: 0,
                timeout: 0,
                bytes_to_wait: 0,
                id,
            };
            let mut got = 0u32;
            // SAFETY: input and output buffers are ours and sized as passed.
            unsafe {
                DeviceIoControl(
                    h.0,
                    FSCTL_READ_USN_JOURNAL,
                    Some((&input as *const ReadJournalV0).cast()),
                    std::mem::size_of::<ReadJournalV0>() as u32,
                    Some(buf.as_mut_ptr().cast()),
                    buf.len() as u32,
                    Some(&mut got),
                    None,
                )
            }
            .map_err(|e| e.message())?;
            let got = got as usize;
            if got < 8 {
                break;
            }
            let new_start = i64::from_le_bytes(buf[..8].try_into().unwrap());
            let batch = records(&buf[..got]);
            let empty = batch.is_empty();
            for raw in batch {
                changes.push(Change {
                    record: raw.record,
                    parent: raw.parent,
                    dir: raw.attrs & ATTR_DIRECTORY != 0,
                    hidden: raw.attrs & (ATTR_HIDDEN | ATTR_SYSTEM) != 0,
                    created: raw.reason & USN_REASON_FILE_CREATE != 0,
                    deleted: raw.reason & USN_REASON_FILE_DELETE != 0,
                    renamed: raw.reason & USN_REASON_RENAME_NEW_NAME != 0,
                    name: raw.name,
                });
            }
            start = new_start;
            if empty {
                break;
            }
        }
        Ok((changes, start))
    }
}

/// Read changes now instead of waiting for the next tick (tests).
#[cfg(all(test, windows))]
pub fn follow_now() {
    follow_journals();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn folder_index_finds_names_and_ranks_them() {
        let d = std::env::temp_dir().join(format!("begone-fetch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("Projects/begone/node_modules/report")).unwrap();
        fs::create_dir_all(d.join("Documents")).unwrap();
        fs::write(d.join("Documents/Report 2026.pdf"), b"x").unwrap();
        fs::write(d.join("Documents/old-report.docx"), b"x").unwrap();
        fs::write(
            d.join("Projects/begone/node_modules/report/report.js"),
            b"x",
        )
        .unwrap();
        fs::write(d.join("Projects/begone/main.rs"), b"x").unwrap();

        let root = format!("{}{}", d.display(), std::path::MAIN_SEPARATOR);
        set_index(vec![walk_volume(&root)]);
        set_apps(vec![App {
            name: "Report Builder".into(),
            id: "Contoso.Report!App".into(),
        }]);

        let r = search("report", Kind::All, 20);
        assert_eq!(r.apps.len(), 1);
        let names: Vec<_> = r.hits.iter().map(|h| h.name.as_str()).collect();
        // Starts-with first, then a word inside, and node_modules last.
        assert_eq!(names[0], "Report 2026.pdf");
        assert_eq!(names[1], "old-report.docx");
        assert!(names.iter().rposition(|n| *n == "report.js").unwrap() > 1);
        assert_eq!(r.total, 4);

        let docs = search("report", Kind::Documents, 20);
        assert_eq!(docs.hits.len(), 2);
        assert!(docs.hits.iter().all(|h| h.kind == "document"));

        let two = search("begone main", Kind::All, 20);
        assert_eq!(two.total, 0, "terms must all be in the one name");
        let main = search("main.rs", Kind::All, 20);
        assert_eq!(main.hits.len(), 1);
        assert!(main.hits[0].path.ends_with("main.rs"));
        assert_eq!(main.hits[0].size, Some(1));
        assert!(known_app("Contoso.Report!App"));
        assert!(!known_app("calc.exe"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn journal_changes_add_rename_and_remove() {
        let mut v = Volume::new("C:\\", Method::FileTable);
        v.by_record.insert(5, 0);
        let docs = v.push(0, "Docs", DIR);
        v.by_record.insert(100, docs);
        v.mark_noise();
        let change = |record, parent, name: &str| Change {
            record,
            parent,
            name: name.into(),
            dir: false,
            hidden: false,
            created: false,
            deleted: false,
            renamed: false,
        };
        let created = Change {
            created: true,
            ..change(200, 100, "plan.txt")
        };
        assert_eq!(apply(&mut v, &[created]), 1);
        let i = v.by_record[&200];
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(v.path(i).unwrap(), format!("C:\\Docs{sep}plan.txt"));

        let renamed = Change {
            renamed: true,
            ..change(200, 5, "final plan.txt")
        };
        assert_eq!(apply(&mut v, &[renamed]), 0);
        assert_eq!(v.path(i).unwrap(), "C:\\final plan.txt");

        let deleted = Change {
            deleted: true,
            ..change(200, 5, "final plan.txt")
        };
        assert_eq!(apply(&mut v, &[deleted]), -1);
        assert!(v.path(i).is_none());
    }

    #[test]
    fn noise_reaches_everything_inside() {
        let mut v = Volume::new("C:\\", Method::FileTable);
        // Out of order on purpose, as the file table is.
        let deep = v.push(0, "kernel32.dll", 0);
        let win = v.push(0, "Windows", DIR);
        let sys = v.push(win, "System32", DIR);
        v.entries[deep as usize].parent = sys;
        let mine = v.push(0, "Users", DIR);
        v.mark_noise();
        assert!(v.entries[deep as usize].flags & NOISE != 0);
        assert!(v.entries[sys as usize].flags & NOISE != 0);
        assert!(v.entries[mine as usize].flags & NOISE == 0);
    }

    /// Reads the real C: drive's file table and follows its journal. Needs
    /// Windows and administrator rights; CI runs it with BEGONE_TEST_SEARCH=1.
    #[cfg(windows)]
    #[test]
    fn real_drive_file_table() {
        if std::env::var_os("BEGONE_TEST_SEARCH").is_none() {
            return;
        }
        let started = Instant::now();
        let v = build_volume("C:\\").expect("C: index");
        let took = started.elapsed();
        eprintln!(
            "search: C: {} names via {:?} in {:?}, live {}",
            v.entries.len(),
            v.method,
            took,
            v.journal.is_some()
        );
        assert_eq!(v.method, Method::FileTable, "CI runs as administrator");
        set_index(vec![v]);
        let t = Instant::now();
        let r = search("notepad.exe", Kind::All, 50);
        eprintln!(
            "search: notepad.exe -> {} matches in {:?}",
            r.total,
            t.elapsed()
        );
        assert!(
            r.hits.iter().any(|h| h
                .path
                .eq_ignore_ascii_case("C:\\Windows\\System32\\notepad.exe")
                || h.path.eq_ignore_ascii_case("C:\\Windows\\notepad.exe")),
            "{:?}",
            r.hits.iter().map(|h| &h.path).collect::<Vec<_>>()
        );

        // A new file shows up from the journal, and goes when deleted.
        let name = format!("begone-fetch-check-{}.txt", std::process::id());
        let file = std::env::temp_dir().join(&name);
        fs::write(&file, b"x").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        follow_now();
        let r = search(&name, Kind::All, 5);
        assert_eq!(r.hits.len(), 1, "new file found through the journal");
        let renamed = file.with_file_name(format!("renamed-{name}"));
        fs::rename(&file, &renamed).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        follow_now();
        assert_eq!(
            search(&format!("renamed-{name}"), Kind::All, 5).hits.len(),
            1
        );
        fs::remove_file(&renamed).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        follow_now();
        assert_eq!(
            search(&format!("renamed-{name}"), Kind::All, 5).hits.len(),
            0
        );
    }
}
