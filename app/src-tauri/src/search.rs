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
//!   listed once. After that, Windows' change notices keep the list current
//!   while Begone runs, and the folders that changed while it was closed are
//!   read from the change journal, which Windows lets anyone ask for folder by
//!   folder (`FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`). Only a drive without a
//!   journal is listed again at each start, quietly and one at a time.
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
    "dist-packages",
    "extensions",
    "vendor",
    ".vscode",
    ".npm",
    ".nuget",
    ".m2",
    "go-build",
    "pkgs",
    "packagecache",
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Journal {
    id: u64,
    next: i64,
}

/// File table record number -> entry. Record numbers count up through the
/// drive's file table, so a flat list takes a fraction of a map's memory;
/// the rare number past its end goes in a small map.
#[derive(Default)]
struct Records {
    flat: Vec<u32>,
    rest: HashMap<u64, u32>,
}

const FLAT_MAX: u64 = 1 << 27;
const NONE: u32 = u32::MAX;

impl Records {
    /// The record's slot in the table; the top 16 bits are a reuse count.
    fn slot(r: u64) -> u64 {
        r & 0x0000_FFFF_FFFF_FFFF
    }

    fn insert(&mut self, r: u64, i: u32) {
        let s = Self::slot(r);
        if s < FLAT_MAX {
            let s = s as usize;
            if s >= self.flat.len() {
                self.flat.resize(s + 1, NONE);
            }
            self.flat[s] = i;
        } else {
            self.rest.insert(s, i);
        }
    }

    fn get(&self, r: &u64) -> Option<&u32> {
        let s = Self::slot(*r);
        if s < FLAT_MAX {
            self.flat.get(s as usize).filter(|i| **i != NONE)
        } else {
            self.rest.get(&s)
        }
    }

    fn remove(&mut self, r: &u64) -> Option<u32> {
        let s = Self::slot(*r);
        if s < FLAT_MAX {
            let slot = self.flat.get_mut(s as usize)?;
            let i = std::mem::replace(slot, NONE);
            (i != NONE).then_some(i)
        } else {
            self.rest.remove(&s)
        }
    }

    fn iter(&self) -> impl Iterator<Item = (u64, u32)> + '_ {
        self.flat
            .iter()
            .enumerate()
            .filter(|(_, i)| **i != NONE)
            .map(|(s, i)| (s as u64, *i))
            .chain(self.rest.iter().map(|(s, i)| (*s, *i)))
    }

    fn len(&self) -> usize {
        self.flat.iter().filter(|i| **i != NONE).count() + self.rest.len()
    }

    fn bytes(&self) -> usize {
        self.flat.capacity() * 4 + self.rest.capacity() * 16
    }

    fn shrink(&mut self) {
        self.flat.shrink_to_fit();
        self.rest.shrink_to_fit();
    }
}

impl std::ops::Index<&u64> for Records {
    type Output = u32;
    fn index(&self, r: &u64) -> &u32 {
        self.get(r).expect("no entry for that record")
    }
}

/// Set on `Entry::low` when the lower-case name is the name itself, so it's
/// stored once.
const IN_NAMES: u32 = 1 << 31;

pub struct Volume {
    /// `C:\`
    root: String,
    names: String,
    lower: String,
    entries: Vec<Entry>,
    /// File table record number -> entry (fast way only).
    by_record: Records,
    journal: Option<Journal>,
    method: Method,
    /// (folder, lower-case name) -> entry, built when a folder-listed drive
    /// first needs to find a file by its path (changes Windows reports).
    keys: Option<hashbrown::HashTable<u32>>,
    /// Folder-listed drives: how far into the drive's change journal this
    /// list is known to be complete, so the next start reads only the folders
    /// that changed since.
    mark: Option<Journal>,
    /// Where the journal was at the last save. It becomes the mark at the
    /// next one, once the change notices up to it have surely arrived.
    seen: Option<Journal>,
    /// While a drive is being listed: entries by name, so a name that occurs
    /// thousands of times (`index.js`) is stored once.
    shared: Option<hashbrown::HashTable<u32>>,
    /// Unix seconds of the full read this came from.
    built_at: u64,
    /// The drive's serial number, so a saved list is never used for another
    /// drive that later gets the same letter.
    serial: u32,
    /// Changed since it was last saved.
    dirty: std::sync::atomic::AtomicBool,
}

/// An entry's lower-case name.
fn low_of<'a>(names: &'a str, lower: &'a str, e: &Entry) -> &'a str {
    let (buf, at) = if e.low & IN_NAMES != 0 {
        (names, e.low & !IN_NAMES)
    } else {
        (lower, e.low)
    };
    &buf[at as usize..at as usize + e.low_len as usize]
}

/// One number for (folder, name), to find an entry by its path.
fn key(parent: u32, low: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in parent.to_le_bytes().iter().chain(low.as_bytes()) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Volume {
    fn new(root: &str, method: Method) -> Self {
        let mut v = Volume {
            root: root.to_string(),
            names: String::new(),
            lower: String::new(),
            entries: Vec::new(),
            by_record: Records::default(),
            journal: None,
            method,
            keys: None,
            mark: None,
            seen: None,
            shared: Some(hashbrown::HashTable::new()),
            built_at: now_secs(),
            serial: 0,
            dirty: std::sync::atomic::AtomicBool::new(false),
        };
        // Entry 0 is the drive's root folder.
        v.push(0, "", DIR);
        v
    }

    fn push(&mut self, parent: u32, name: &str, flags: u8) -> u32 {
        let name = clip(name);
        let low = name.to_lowercase();
        let hash = key(0, name);
        let same = self.shared.as_ref().and_then(|t| {
            t.find(hash, |i| self.name(&self.entries[*i as usize]) == name)
                .map(|i| self.entries[*i as usize])
        });
        let i = self.entries.len() as u32;
        if let Some(e) = same {
            self.entries.push(Entry { parent, flags, ..e });
        } else {
            let (name_at, name_len) = self.store(name);
            let (low_at, low_len) = self.store_low(&low, name_at, name_len);
            self.entries.push(Entry {
                parent,
                name: name_at,
                low: low_at,
                name_len,
                low_len,
                flags,
            });
            let (names, entries) = (&self.names, &self.entries);
            if let Some(t) = self.shared.as_mut() {
                t.insert_unique(hash, i, |i| {
                    let e = &entries[*i as usize];
                    key(
                        0,
                        &names[e.name as usize..e.name as usize + e.name_len as usize],
                    )
                });
            }
        }
        if self.keys.is_some() && self.child(parent, clip(&low)).is_none() {
            self.add_key(i);
        }
        i
    }

    /// Make entry `i` findable by its folder and name.
    fn add_key(&mut self, i: u32) {
        let (names, lower, entries) = (&self.names, &self.lower, &self.entries);
        let hash = |i: &u32| {
            let e = &entries[*i as usize];
            key(e.parent, low_of(names, lower, e))
        };
        if let Some(keys) = self.keys.as_mut() {
            keys.insert_unique(hash(&i), i, hash);
        }
    }

    fn store(&mut self, s: &str) -> (u32, u16) {
        let s = clip(s);
        let at = self.names.len() as u32;
        self.names.push_str(s);
        (at, s.len() as u16)
    }

    /// Store a lower-case name, unless it's the same as the name just
    /// stored at `name_at`.
    fn store_low(&mut self, low: &str, name_at: u32, name_len: u16) -> (u32, u16) {
        let low = clip(low);
        let name = &self.names[name_at as usize..name_at as usize + name_len as usize];
        if low == name && name_at < IN_NAMES {
            return (name_at | IN_NAMES, name_len);
        }
        let at = self.lower.len() as u32;
        self.lower.push_str(low);
        (at, low.len() as u16)
    }

    /// Give back memory the lists grew into but don't use.
    fn compact(&mut self) {
        self.shared = None;
        self.names.shrink_to_fit();
        self.lower.shrink_to_fit();
        self.entries.shrink_to_fit();
        self.by_record.shrink();
    }

    fn rename(&mut self, i: u32, parent: u32, name: &str) {
        self.forget_key(i);
        let (name_at, name_len) = self.store(name);
        let (low_at, low_len) = self.store_low(&name.to_lowercase(), name_at, name_len);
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
        self.add_key(i);
    }

    /// Mark an entry gone (it and everything under it stop showing).
    fn remove(&mut self, i: u32) {
        self.forget_key(i);
        self.entries[i as usize].flags |= GONE;
    }

    fn forget_key(&mut self, i: u32) {
        let e = self.entries[i as usize];
        let k = key(e.parent, self.low(&e));
        if let Some(keys) = self.keys.as_mut() {
            if let Ok(found) = keys.find_entry(k, |x| *x == i) {
                found.remove();
            }
        }
    }

    fn ensure_keys(&mut self) {
        if self.keys.is_some() {
            return;
        }
        let keys = self.make_keys();
        self.keys = Some(keys);
    }

    fn make_keys(&self) -> hashbrown::HashTable<u32> {
        let hash = |i: &u32| {
            let e = &self.entries[*i as usize];
            key(e.parent, self.low(e))
        };
        // Room for what arrives while Begone runs, without doubling.
        let mut keys = hashbrown::HashTable::with_capacity(self.entries.len());
        for (i, e) in self.entries.iter().enumerate().skip(1) {
            if e.flags & GONE == 0 {
                let i = i as u32;
                keys.insert_unique(hash(&i), i, hash);
            }
        }
        keys
    }

    /// The live entry called `low` in folder `parent`.
    fn child(&self, parent: u32, low: &str) -> Option<u32> {
        self.keys
            .as_ref()?
            .find(key(parent, low), |i| {
                let e = &self.entries[*i as usize];
                e.flags & GONE == 0 && e.parent == parent && self.low(e) == low
            })
            .copied()
    }

    /// The entry at `rel`, a path under the drive's root.
    fn find(&self, rel: &str) -> Option<u32> {
        let mut at = 0;
        for part in rel.split(['\\', '/']).filter(|p| !p.is_empty()) {
            at = self.child(at, clip(&part.to_lowercase()))?;
        }
        Some(at)
    }

    fn name(&self, e: &Entry) -> &str {
        &self.names[e.name as usize..e.name as usize + e.name_len as usize]
    }

    fn low(&self, e: &Entry) -> &str {
        low_of(&self.names, &self.lower, e)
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

    /// A folder you use: one you opened files from, or one that sits directly
    /// in your own user folder (Downloads, Documents, Pictures).
    fn in_use(&self, i: u32, low: &str, used: &HashMap<String, Vec<String>>) -> bool {
        let e = &self.entries[i as usize];
        if e.flags & (NOISE | HIDDEN) == 0 && !low.starts_with('.') {
            let user = &self.entries[e.parent as usize];
            let users = &self.entries[user.parent as usize];
            if e.parent != 0
                && user.parent != 0
                && users.parent == 0
                && self.low(users) == "users"
                && !matches!(self.low(user), "public" | "default" | "all users")
            {
                return true;
            }
        }
        used.get(low).is_some_and(|folders| {
            self.path(i)
                .map(|p| p.to_lowercase())
                .is_some_and(|p| folders.contains(&p))
        })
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
    /// The list was loaded from last time rather than read just now.
    pub restored: bool,
    /// A saved list is answering while drives are listed again.
    pub checking: bool,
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
            restored: false,
            checking: false,
            built_at: 0,
            error: None,
        }
    }
}

static INDEX: RwLock<Vec<Volume>> = RwLock::new(Vec::new());

// ---------------------------------------------------------------- recent

/// Files and folders opened lately, by lower-case name: each one's lower-case
/// path and when it was opened (Unix seconds). Searching by name first keeps
/// the check cheap: a path is built only for an entry whose name matches.
type RecentMap = HashMap<String, Vec<(String, u64)>>;
static RECENT: RwLock<Option<(Instant, std::sync::Arc<RecentMap>)>> = RwLock::new(None);
static RECENT_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How long a read of the Recent items is used before it's read again (in
/// the background, so a search never waits for it after the first).
const RECENT_FOR: Duration = Duration::from_secs(15);

fn recent_map(items: Vec<(String, u64)>) -> RecentMap {
    let mut map: RecentMap = HashMap::new();
    for (path, when) in items {
        let low = path.to_lowercase();
        let low = low.trim_end_matches(['\\', '/']).to_string();
        let Some(name) = low.rsplit(['\\', '/']).next().filter(|n| !n.is_empty()) else {
            continue;
        };
        let list = map.entry(name.to_string()).or_default();
        match list.iter_mut().find(|(p, _)| *p == low) {
            Some(seen) => seen.1 = seen.1.max(when),
            None => list.push((low, when)),
        }
    }
    map
}

/// The folders those files are in, which you use too: lower-case name to the
/// folders' lower-case paths. They rank above folders you never open.
fn used_folders(items: &RecentMap) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (path, _) in items.values().flatten() {
        let Some((folder, _)) = path.rsplit_once(['\\', '/']) else {
            continue;
        };
        let Some(name) = folder
            .rsplit(['\\', '/'])
            .next()
            .filter(|n| !n.is_empty() && !n.ends_with(':'))
        else {
            continue;
        };
        let list = map.entry(name.to_string()).or_default();
        if !list.iter().any(|p| p == folder) {
            list.push(folder.to_string());
        }
    }
    map
}

#[cfg(not(test))]
fn recent() -> std::sync::Arc<RecentMap> {
    let current = RECENT.read().unwrap().clone();
    match current {
        None => {
            let m = std::sync::Arc::new(recent_map(crate::system::recent_items()));
            *RECENT.write().unwrap() = Some((Instant::now(), m.clone()));
            m
        }
        Some((at, m)) => {
            if at.elapsed() > RECENT_FOR
                && !RECENT_BUSY.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                std::thread::spawn(|| {
                    let fresh = std::sync::Arc::new(recent_map(crate::system::recent_items()));
                    *RECENT.write().unwrap() = Some((Instant::now(), fresh));
                    RECENT_BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
                });
            }
            m
        }
    }
}

/// Tests set the Recent items themselves.
#[cfg(test)]
fn recent() -> std::sync::Arc<RecentMap> {
    let _ = (&RECENT_BUSY, RECENT_FOR);
    RECENT
        .read()
        .unwrap()
        .as_ref()
        .map(|r| r.1.clone())
        .unwrap_or_default()
}

#[cfg(test)]
pub fn set_recent(items: Vec<(String, u64)>) {
    *RECENT.write().unwrap() = Some((Instant::now(), std::sync::Arc::new(recent_map(items))));
}

/// When the entry at `path` (named `low`) was last opened, if it's recent.
fn opened(recent: &RecentMap, low: &str, path: impl FnOnce() -> Option<String>) -> Option<u64> {
    let list = recent.get(low)?;
    let p = path()?.to_lowercase();
    list.iter().find(|(q, _)| *q == p).map(|(_, t)| *t)
}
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
/// built. `force` reads every drive again.
///
/// Without `force`, each drive's list saved last time is loaded first, so
/// Fetch answers within a second of starting. A drive read from its file
/// table then catches up from its change journal, where Windows recorded
/// every new, renamed and deleted file while Begone was closed. A drive that
/// was listed folder by folder has no such record, so it is listed again in
/// the background while the saved list answers searches.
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
        // A forced refresh of a ready index keeps answering from it.
        if s.state != "ready" {
            s.state = "building";
            s.files = 0;
        }
        s.error = None;
        s.drives = roots.clone();
    }
    // Read the Recent items now, so the first search doesn't wait for them.
    std::thread::spawn(|| {
        let _ = recent();
    });
    std::thread::spawn(move || {
        let started = Instant::now();
        // The apps found last time answer at once; Windows takes seconds to
        // list them, longer right after sign-in.
        if APPS.read().unwrap().is_empty() {
            let apps = saved::load_apps();
            let n = apps.len();
            *APPS.write().unwrap() = apps;
            set_status(|s| s.apps = n);
        }
        let restored: Vec<Volume> = if force {
            Vec::new()
        } else {
            roots.par_iter().filter_map(|r| saved::load(r)).collect()
        };
        let recheck: Vec<String> = restored
            .iter()
            .filter(|v| v.journal.is_none())
            .map(|v| v.root.clone())
            .collect();
        let missing: Vec<String> = roots
            .iter()
            .filter(|r| !restored.iter().any(|v| &v.root == *r))
            .cloned()
            .collect();
        if !restored.is_empty() {
            crate::log_line(&format!(
                "search: loaded {} saved from last time in {} ms",
                restored
                    .iter()
                    .map(|v| v.root.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                started.elapsed().as_millis()
            ));
            *INDEX.write().unwrap() = restored;
            settle(started, true);
        }
        if !missing.is_empty() {
            let built: Vec<Volume> = missing
                .par_iter()
                .filter_map(|r| build_volume(r).ok())
                .collect();
            for v in &built {
                saved::save(v);
            }
            {
                let mut g = INDEX.write().unwrap();
                if force {
                    g.clear();
                }
                g.extend(built);
            }
            settle(started, false);
        }
        std::thread::spawn(move || {
            let apps = load_apps();
            if !apps.is_empty() {
                saved::save_apps(&apps);
                let n = apps.len();
                *APPS.write().unwrap() = apps;
                set_status(|s| s.apps = n);
            }
        });
        if INDEX.read().unwrap().iter().any(|v| v.journal.is_some()) {
            JOURNAL_THREAD.call_once(|| {
                std::thread::spawn(|| loop {
                    std::thread::sleep(Duration::from_millis(1000));
                    follow_journals();
                });
            });
        }
        saved::keep_saving();
        let folder_drives: Vec<String> = INDEX
            .read()
            .unwrap()
            .iter()
            .filter(|v| v.journal.is_none())
            .map(|v| v.root.clone())
            .collect();
        for root in &folder_drives {
            // Path lookup is made while searches go on, then put in place.
            let keys = {
                let g = INDEX.read().unwrap();
                g.iter()
                    .find(|v| &v.root == root && v.keys.is_none())
                    .map(|v| (v.entries.len(), v.make_keys()))
            };
            if let Some((n, keys)) = keys {
                let mut g = INDEX.write().unwrap();
                if let Some(v) = g.iter_mut().find(|v| &v.root == root) {
                    if v.entries.len() == n && v.keys.is_none() {
                        v.keys = Some(keys);
                    }
                }
            }
            watch::ensure(root);
        }
        refresh_live();
        if !recheck.is_empty() {
            set_status(|s| s.checking = true);
            // Following starts a moment after the thread does.
            std::thread::sleep(Duration::from_millis(200));
        }
        for root in recheck {
            if let Err(why) = catch_up(&root) {
                relist(root, &why);
            }
        }
        done_checking();
    });
}

/// No drive is being checked any more, unless one is still being listed.
fn done_checking() {
    let still = !RELISTING.lock().unwrap().is_empty();
    let files: u64 = INDEX
        .read()
        .unwrap()
        .iter()
        .map(|v| v.entries.len() as u64 - 1)
        .sum();
    set_status(|s| {
        s.checking = still;
        s.files = files;
    });
}

/// Bring a saved folder-listed drive up to date: ask Windows which folders
/// changed since the list was saved, and read only those. `Err` says why the
/// whole drive has to be listed instead.
fn catch_up(root: &str) -> Result<(), String> {
    let started = Instant::now();
    let mark = INDEX
        .read()
        .unwrap()
        .iter()
        .find(|v| v.root == root)
        .and_then(|v| v.mark)
        .ok_or("check for changes made while Begone was closed")?;
    let (folders, now) = usn::changed_folders(root, mark)
        .map_err(|e| format!("check for changes (no change journal to read: {e})"))?;
    // What each changed folder holds now.
    let listed: Vec<(String, Vec<crate::space::Ent>)> = folders
        .into_par_iter()
        .filter_map(|rel| {
            let list = crate::space::list(&Path::new(root).join(&rel))?;
            Some((rel, list))
        })
        .collect();
    let events = {
        let g = INDEX.read().unwrap();
        let v = g.iter().find(|v| v.root == root).ok_or("list it again")?;
        differences(v, listed)
    };
    let n = events.len();
    if n > 0 {
        on_changes(root, &events);
    }
    if let Some(v) = INDEX.write().unwrap().iter_mut().find(|v| v.root == root) {
        v.mark = Some(now);
        v.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    crate::log_line(&format!(
        "search: {root} caught up with {n} changes in {} ms",
        started.elapsed().as_millis()
    ));
    Ok(())
}

/// What differs between the list and what some of its folders hold now, as
/// the change notices Windows would have sent. A folder the list doesn't know
/// is skipped: it arrives whole with the folder above it.
fn differences(v: &Volume, listed: Vec<(String, Vec<crate::space::Ent>)>) -> Vec<Event> {
    let known: HashMap<u32, usize> = listed
        .iter()
        .enumerate()
        .filter_map(|(at, (rel, _))| Some((v.find(rel)?, at)))
        .collect();
    let mut had: Vec<HashMap<&str, (&str, bool)>> = vec![HashMap::new(); listed.len()];
    for e in v.entries.iter().skip(1) {
        if e.flags & GONE == 0 {
            if let Some(&at) = known.get(&e.parent) {
                had[at].insert(v.low(e), (v.name(e), e.flags & DIR != 0));
            }
        }
    }
    let join = |rel: &str, name: &str| {
        if rel.is_empty() {
            name.to_string()
        } else {
            format!("{rel}{}{name}", std::path::MAIN_SEPARATOR)
        }
    };
    let mut events = Vec::new();
    for &at in known.values() {
        let (rel, now) = &listed[at];
        let had = &mut had[at];
        for e in now.iter().filter(|e| !e.link) {
            match had.remove(clip(&e.name.to_lowercase())) {
                Some((_, dir)) if dir == e.dir => {}
                Some((old, _)) => {
                    events.push((2, join(rel, old)));
                    events.push((1, join(rel, &e.name)));
                }
                None => events.push((1, join(rel, &e.name))),
            }
        }
        for (name, _) in had.values() {
            events.push((2, join(rel, name)));
        }
    }
    events
}

/// Update the status from what the index holds now.
fn settle(started: Instant, restored: bool) {
    let g = INDEX.read().unwrap();
    let ok = !g.is_empty();
    let files: u64 = g.iter().map(|v| v.entries.len() as u64 - 1).sum();
    let method = if ok && g.iter().all(|v| v.method == Method::FileTable) {
        Method::FileTable
    } else {
        Method::Folders
    };
    let built_at = g.iter().map(|v| v.built_at).min().unwrap_or(0);
    let drives: Vec<String> = g.iter().map(|v| v.root.clone()).collect();
    drop(g);
    set_status(|s| {
        s.state = if ok { "ready" } else { "failed" };
        s.method = ok.then_some(method);
        s.files = files;
        s.build_ms = started.elapsed().as_millis() as u64;
        s.built_at = built_at;
        s.restored = restored;
        if ok {
            s.drives = drives;
        } else {
            s.error = Some("Begone couldn't read any drive to search.".into());
        }
    });
    crate::log_line(&format!(
        "search: index holds {} MB for {files} files",
        memory_bytes() / 1_048_576
    ));
    refresh_live();
}

/// Live: every drive follows its change journal or Windows' change notices.
fn refresh_live() {
    let g = INDEX.read().unwrap();
    let live = !g.is_empty()
        && g.iter()
            .all(|v| v.journal.is_some() || watch::watching(&v.root));
    drop(g);
    set_status(|s| s.live = live);
}

/// A change Windows reported: (action, path under the drive's root).
type Event = (u32, String);
/// Drives being listed again, with the changes reported meanwhile.
static RELISTING: Mutex<Vec<(String, Vec<Event>)>> = Mutex::new(Vec::new());

/// List a folder-listed drive again in the background; the current list
/// keeps answering until the new one is ready. Changes Windows reports
/// meanwhile are applied again to the new list, so none are lost.
fn relist(root: String, why: &str) {
    {
        let mut r = RELISTING.lock().unwrap();
        if r.iter().any(|(x, _)| *x == root) {
            return;
        }
        r.push((root.clone(), Vec::new()));
    }
    crate::log_line(&format!("search: listing {root} again to {why}"));
    set_status(|s| s.checking = true);
    std::thread::spawn(move || {
        // One drive at a time, on a few threads Windows runs only when
        // nothing else wants the processor or the drive.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let started = Instant::now();
        let mut fresh = match quiet_pool() {
            Ok(pool) => pool.install(|| walk_volume(&root)),
            Err(_) => walk_volume(&root),
        };
        saved::save(&fresh);
        fresh.ensure_keys();
        let replay = {
            let mut r = RELISTING.lock().unwrap();
            let mut g = INDEX.write().unwrap();
            if let Some(v) = g.iter_mut().find(|v| v.root == root) {
                *v = fresh;
            }
            let at = r.iter().position(|(x, _)| *x == root);
            at.map(|i| r.remove(i).1).unwrap_or_default()
        };
        if !replay.is_empty() {
            on_changes(&root, &replay);
        }
        crate::log_line(&format!(
            "search: {root} listed again in {} s",
            started.elapsed().as_secs()
        ));
        done_checking();
    });
}

/// Threads that stay out of the way of whatever else the PC is doing.
fn quiet_pool() -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .start_handler(|_| {
            #[cfg(windows)]
            {
                use windows::Win32::System::Threading::{
                    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
                };
                // SAFETY: changes only this thread's own priority.
                let _ =
                    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            }
        })
        .build()
}

fn build_volume(root: &str) -> Result<Volume, String> {
    #[cfg(windows)]
    {
        match ntfs::read_file_table(root) {
            Ok(mut v) => {
                v.serial = volume_serial(root);
                return Ok(v);
            }
            Err(e) => crate::log_line(&format!(
                "search: {root} file table not readable ({e}); listing folders"
            )),
        }
    }
    Ok(walk_volume(root))
}

/// A file or folder found by listing, with what's inside it.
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

/// Add `items` under `parent`. With path lookup on, names already there are
/// kept, not added twice. Returns how many were added.
fn flatten(v: &mut Volume, parent: u32, items: Vec<Item>) -> i64 {
    let mut added = 0;
    for it in items {
        let low = it.name.to_lowercase();
        if let Some(i) = v.keys.as_ref().and(v.child(parent, clip(&low))) {
            added += flatten(v, i, it.kids);
            continue;
        }
        let mut flags = if it.dir { DIR } else { 0 };
        if it.hidden {
            flags |= HIDDEN;
        }
        if v.inherits_noise(parent, &low) {
            flags |= NOISE;
        }
        let i = v.push(parent, &it.name, flags);
        added += 1 + flatten(v, i, it.kids);
    }
    added
}

/// List everything under folder `top` straight into `v`, a few thousand
/// folders at a time, so the listing itself takes next to no memory.
fn fill(v: &mut Volume, top: u32) {
    let mut level = vec![top];
    while !level.is_empty() {
        let mut next = Vec::new();
        for some in level.chunks(2048) {
            let lists: Vec<(u32, Option<Vec<crate::space::Ent>>)> = some
                .par_iter()
                .map(|&i| {
                    let list = v.path(i).and_then(|p| crate::space::list(Path::new(&p)));
                    (i, list)
                })
                .collect();
            for (parent, list) in lists {
                for e in list.into_iter().flatten().filter(|e| !e.link) {
                    let mut flags = if e.dir { DIR } else { 0 };
                    if e.hidden {
                        flags |= HIDDEN;
                    }
                    if v.inherits_noise(parent, &e.name.to_lowercase()) {
                        flags |= NOISE;
                    }
                    let i = v.push(parent, &e.name, flags);
                    if e.dir {
                        next.push(i);
                    }
                }
            }
        }
        level = next;
    }
}

/// Fallback: list every folder in parallel.
pub fn walk_volume(root: &str) -> Volume {
    let mut v = Volume::new(root, Method::Folders);
    v.serial = volume_serial(root);
    // Noted before listing, so nothing that changes meanwhile is missed.
    v.mark = usn::position(root).ok();
    fill(&mut v, 0);
    v.compact();
    crate::lean::trim();
    v
}

/// The drive's serial number, or 0 when it can't be read.
fn volume_serial(root: &str) -> u32 {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
        let mut serial = 0u32;
        // SAFETY: valid path; only the serial number is asked for.
        let ok = unsafe {
            GetVolumeInformationW(
                &HSTRING::from(root),
                None,
                Some(&mut serial),
                None,
                None,
                None,
            )
        };
        if ok.is_ok() {
            return serial;
        }
    }
    let _ = root;
    0
}

/// Changes Windows reported on a folder-listed drive: (action, path under
/// the root). Actions: 1 added, 2 removed, 4 renamed from, 5 renamed to.
pub(crate) fn on_changes(root: &str, events: &[(u32, String)]) {
    {
        let mut r = RELISTING.lock().unwrap();
        if let Some((_, q)) = r.iter_mut().find(|(x, _)| x == root) {
            q.extend(events.iter().cloned());
        }
    }
    // Read what was added from the disk first, outside the lock.
    enum Step {
        Add(String, Option<(bool, bool, Vec<Item>)>),
        Remove(String),
        Rename(String, String, Option<(bool, bool, Vec<Item>)>),
    }
    let base = Path::new(root);
    let look = |rel: &str| -> Option<(bool, bool, Vec<Item>)> {
        let path = base.join(rel);
        let m = std::fs::symlink_metadata(&path).ok()?;
        #[cfg(windows)]
        let (hidden, link) = {
            use std::os::windows::fs::MetadataExt;
            let a = m.file_attributes();
            (a & 0x6 != 0, a & 0x400 != 0)
        };
        #[cfg(not(windows))]
        let (hidden, link) = (
            path.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.')),
            m.file_type().is_symlink(),
        );
        if link {
            return None;
        }
        let dir = m.is_dir();
        let kids = if dir { walk(&path) } else { Vec::new() };
        Some((dir, hidden, kids))
    };
    let mut steps = Vec::new();
    let mut i = 0;
    while i < events.len() {
        let (action, rel) = &events[i];
        match action {
            1 => steps.push(Step::Add(rel.clone(), look(rel))),
            2 => steps.push(Step::Remove(rel.clone())),
            4 => {
                if let Some((5, to)) = events.get(i + 1) {
                    steps.push(Step::Rename(rel.clone(), to.clone(), look(to)));
                    i += 1;
                } else {
                    steps.push(Step::Remove(rel.clone()));
                }
            }
            5 => steps.push(Step::Add(rel.clone(), look(rel))),
            _ => {}
        }
        i += 1;
    }
    let split = |rel: &str| -> (String, String) {
        let rel = rel.trim_end_matches(['\\', '/']);
        match rel.rfind(['\\', '/']) {
            Some(at) => (rel[..at].to_string(), rel[at + 1..].to_string()),
            None => (String::new(), rel.to_string()),
        }
    };
    let mut g = INDEX.write().unwrap();
    let Some(v) = g.iter_mut().find(|v| v.root == root && v.journal.is_none()) else {
        return;
    };
    v.ensure_keys();
    let mut net = 0i64;
    // The folder at `rel`, adding it (and the folders above it) if missing.
    fn folder(v: &mut Volume, base: &Path, rel: &str, depth: u32) -> Option<u32> {
        if let Some(i) = v.find(rel) {
            return Some(i);
        }
        if depth > 64 || !base.join(rel).is_dir() {
            return None;
        }
        let rel = rel.trim_end_matches(['\\', '/']);
        let (up, name) = match rel.rfind(['\\', '/']) {
            Some(at) => (&rel[..at], &rel[at + 1..]),
            None => ("", rel),
        };
        let parent = folder(v, base, up, depth + 1)?;
        let low = name.to_lowercase();
        let mut flags = DIR;
        if v.inherits_noise(parent, &low) {
            flags |= NOISE;
        }
        Some(v.push(parent, name, flags))
    }
    for step in steps {
        match step {
            Step::Add(rel, Some((dir, hidden, kids))) => {
                let (up, name) = split(&rel);
                let Some(parent) = folder(v, base, &up, 0) else {
                    continue;
                };
                let item = Item {
                    name,
                    dir,
                    hidden,
                    kids,
                };
                net += flatten(v, parent, vec![item]);
            }
            Step::Add(_, None) => {}
            Step::Remove(rel) => {
                if let Some(i) = v.find(&rel).filter(|&i| i != 0) {
                    v.remove(i);
                    net -= 1;
                }
            }
            Step::Rename(from, to, found) => {
                let (up, name) = split(&to);
                match (v.find(&from).filter(|&i| i != 0), folder(v, base, &up, 0)) {
                    (Some(i), Some(parent))
                        if v.child(parent, clip(&name.to_lowercase())).is_none() =>
                    {
                        v.rename(i, parent, &name);
                    }
                    (old, parent) => {
                        if let Some(i) = old {
                            v.remove(i);
                            net -= 1;
                        }
                        if let (Some(parent), Some((dir, hidden, kids))) = (parent, found) {
                            net += flatten(
                                v,
                                parent,
                                vec![Item {
                                    name,
                                    dir,
                                    hidden,
                                    kids,
                                }],
                            );
                        }
                    }
                }
            }
        }
    }
    v.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    drop(g);
    if net != 0 {
        set_status(|s| s.files = (s.files as i64 + net).max(0) as u64);
    }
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
                        if !changes.is_empty() {
                            v.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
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
                        saved::save(&fresh);
                        let folders = fresh.journal.is_none();
                        let mut g = INDEX.write().unwrap();
                        if let Some(v) = g.iter_mut().find(|v| v.root == root) {
                            *v = fresh;
                        }
                        drop(g);
                        if folders {
                            watch::ensure(&root);
                        }
                        refresh_live();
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
    /// Video and audio together (older screens ask for this).
    Media,
    Videos,
    Audio,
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
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "f4v" | "mpg" | "mpeg"
        | "mpe" | "m2v" | "m2ts" | "mts" | "vob" | "3gp" | "3g2" | "ogv" | "asf" | "rm"
        | "rmvb" | "divx" | "xvid" | "dv" | "mxf" | "hevc" | "h264" | "h265" | "y4m" | "braw"
        | "r3d" | "insv" => "video",
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wma" | "aiff"
        | "aif" | "aifc" | "alac" | "ape" | "wv" | "mka" | "mid" | "midi" | "amr" | "ac3"
        | "dts" | "caf" | "au" | "snd" | "ra" | "m4b" | "m4r" | "mpc" | "spx" | "tta" | "dsf"
        | "dff" | "weba" | "3ga" | "voc" | "8svx" | "gsm" | "mod" | "xm" | "it" | "s3m" => "audio",
        "exe" | "msi" | "lnk" | "appx" | "msix" | "bat" | "cmd" => "program",
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "java" | "c" | "cpp" | "h" | "hpp" | "cs"
        | "go" | "html" | "css" | "json" | "toml" | "yaml" | "yml" | "ipynb" | "kt" | "swift"
        | "sql" | "sh" | "ps1" => "code",
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "xz" | "bz2" => "archive",
        _ => "file",
    }
}

/// Windows' Recent items folder: shortcuts to files you opened. They tell Fetch
/// what you opened lately, but as results they'd show every file twice.
fn is_recent_shortcut(path: &str) -> bool {
    path.to_ascii_lowercase()
        .contains(r"\microsoft\windows\recent\")
}

fn wanted(kind: Kind, low: &str, dir: bool) -> bool {
    match kind {
        Kind::All => true,
        Kind::Folders => dir,
        Kind::Documents => !dir && kind_of(low, false) == "document",
        Kind::Pictures => !dir && kind_of(low, false) == "picture",
        Kind::Media => !dir && matches!(kind_of(low, false), "video" | "audio"),
        Kind::Videos => !dir && kind_of(low, false) == "video",
        Kind::Audio => !dir && kind_of(low, false) == "audio",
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
    /// When you last opened it, in Unix seconds, if it's in Windows' Recent
    /// items. Such hits come first, the latest first.
    pub opened: Option<u64>,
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

    let recent = recent();
    let used = used_folders(&recent);
    let now = now_secs();
    let index = INDEX.read().unwrap();
    // (score, volume, entry). Recently opened entries score below 1 << 20
    // (minutes since opened), every other one at or above it, so they come
    // first, the latest first.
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
                    // Only shortcuts need their folder looked up for this.
                    if !dir
                        && low.ends_with(".lnk")
                        && v.path(i as u32).is_some_and(|p| is_recent_shortcut(&p))
                    {
                        return None;
                    }
                    let mut score = (1 + u64::from(closeness(low, &whole, first))) << 40;
                    if e.flags & NOISE != 0 {
                        score += 4 << 40;
                    }
                    if e.flags & HIDDEN != 0 {
                        score += 2 << 40;
                    }
                    if dir && v.in_use(i as u32, low, &used) {
                        // Ahead of everything else that matches as well.
                        score -= 1 << 40;
                    }
                    score += (e.low_len as u64) << 20;
                    if let Some(t) = opened(&recent, low, || v.path(i as u32)) {
                        score = (now.saturating_sub(t) / 60).min((1 << 20) - 1);
                    }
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
        let when = opened(&recent, v.low(e), || Some(path.clone()));
        hits.push(Hit {
            opened: when,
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

/// What is directly inside `folder`, read from the drive as it is now:
/// folders first, then files, each by name. With a query, only the names that
/// match, best first. `total` counts them all, `limit` how many come back.
pub fn inside(folder: &str, query: &str, limit: usize) -> Result<Results, String> {
    let started = Instant::now();
    let dir = Path::new(folder);
    if !dir.is_absolute() {
        return Err("That isn't a full folder path.".into());
    }
    let whole = query.trim().to_lowercase();
    let terms: Vec<&str> = whole.split_whitespace().collect();
    let listed = crate::space::list(dir)
        .ok_or_else(|| format!("Windows wouldn't open {folder}. It may be gone or locked."))?;
    let mut found: Vec<(u32, bool, String, crate::space::Ent)> = listed
        .into_iter()
        .filter_map(|e| {
            let low = e.name.to_lowercase();
            if !terms.iter().all(|t| low.contains(t)) || (terms.is_empty() && e.hidden) {
                return None;
            }
            let close = terms.first().map_or(0, |t| closeness(&low, &whole, t));
            Some((close, !e.dir, low, e))
        })
        .collect();
    found.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    let total = found.len() as u64;
    let recent = recent();
    let hits = found
        .into_iter()
        .take(limit)
        .map(|(_, _, low, e)| {
            let path = dir.join(&e.name).display().to_string();
            Hit {
                opened: opened(&recent, &low, || Some(path.clone())),
                kind: kind_of(&low, e.dir),
                name: e.name,
                path,
                folder: folder.to_string(),
                dir: e.dir,
                size: (!e.dir).then_some(e.size),
                modified: (e.modified > 0).then_some(e.modified),
            }
        })
        .collect();
    Ok(Results {
        query: query.to_string(),
        apps: Vec::new(),
        hits,
        total,
        micros: started.elapsed().as_micros() as u64,
    })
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
                + v.by_record.bytes()
                + v.keys.as_ref().map_or(0, |k| k.capacity() * 5)) as u64
        })
        .sum()
}

/// Drop the index and its saved copy. It is read again the next time
/// Fetch is opened.
pub fn clear() {
    *INDEX.write().unwrap() = Vec::new();
    saved::forget();
    set_status(|s| *s = Status::default());
}

/// Where the saved lists go (Begone's own app folder).
pub fn keep_in(dir: std::path::PathBuf) {
    *saved::DIR.lock().unwrap() = Some(dir);
}

/// Save what changed now (Begone is closing).
pub fn save_now() {
    saved::save_dirty();
}

/// Size of the saved lists on disk.
pub fn saved_bytes() -> u64 {
    saved::bytes()
}

mod saved {
    //! Each drive's list, saved between runs: the names, the folder each
    //! entry is in, and where the change journal was read up to. Packed and
    //! compressed; a million names take about 15 MB. Anything that doesn't
    //! check out (another drive, another version, a cut-off file) is ignored
    //! and the drive is read again.
    use super::*;
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;

    pub static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    static SAVER: std::sync::Once = std::sync::Once::new();
    const MAGIC: &[u8; 8] = b"BGFETCH1";

    fn file_for(root: &str) -> Option<PathBuf> {
        let dir = DIR.lock().unwrap().clone()?;
        let tag: String = root.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let tag = if tag.len() <= 2 {
            tag
        } else {
            // A folder (tests): keep it short and unique.
            format!("{:016x}", key(0, &root.to_lowercase()))
        };
        Some(dir.join(format!("fetch-{tag}.idx")))
    }

    fn encode(v: &Volume) -> Vec<u8> {
        let mut b =
            Vec::with_capacity(v.entries.len() * 11 + v.names.len() + v.by_record.len() * 12 + 64);
        let put32 = |b: &mut Vec<u8>, x: u32| b.extend_from_slice(&x.to_le_bytes());
        let put64 = |b: &mut Vec<u8>, x: u64| b.extend_from_slice(&x.to_le_bytes());
        put32(&mut b, v.root.len() as u32);
        b.extend_from_slice(v.root.as_bytes());
        b.push(match v.method {
            Method::FileTable => 1,
            Method::Folders => 2,
        });
        match &v.journal {
            Some(j) => {
                b.push(1);
                put64(&mut b, j.id);
                put64(&mut b, j.next as u64);
            }
            None => {
                b.push(if v.mark.is_some() { 2 } else { 0 });
                put64(&mut b, v.mark.map_or(0, |m| m.id));
                put64(&mut b, v.mark.map_or(0, |m| m.next as u64));
            }
        }
        put64(&mut b, v.built_at);
        put32(&mut b, v.serial);
        put32(&mut b, v.entries.len() as u32);
        for e in &v.entries {
            put32(&mut b, e.parent);
            put32(&mut b, e.name);
            b.extend_from_slice(&e.name_len.to_le_bytes());
            b.push(e.flags);
        }
        put64(&mut b, v.names.len() as u64);
        b.extend_from_slice(v.names.as_bytes());
        put32(&mut b, v.by_record.len() as u32);
        for (r, i) in v.by_record.iter() {
            put64(&mut b, r);
            put32(&mut b, i);
        }
        b
    }

    struct Cursor<'a>(&'a [u8], usize);
    impl Cursor<'_> {
        fn take(&mut self, n: usize) -> Option<&[u8]> {
            let s = self.0.get(self.1..self.1.checked_add(n)?)?;
            self.1 += n;
            Some(s)
        }
        fn u8(&mut self) -> Option<u8> {
            Some(self.take(1)?[0])
        }
        fn u16(&mut self) -> Option<u16> {
            Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
        }
        fn u32(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn u64(&mut self) -> Option<u64> {
            Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
        }
    }

    fn decode(b: &[u8]) -> Option<Volume> {
        let mut c = Cursor(b, 0);
        let n = c.u32()? as usize;
        let root = std::str::from_utf8(c.take(n)?).ok()?.to_string();
        let method = match c.u8()? {
            1 => Method::FileTable,
            2 => Method::Folders,
            _ => return None,
        };
        let place = c.u8()?;
        let (id, next) = (c.u64()?, c.u64()? as i64);
        let built_at = c.u64()?;
        let serial = c.u32()?;
        let count = c.u32()? as usize;
        if count == 0 || count > b.len() / 11 {
            return None;
        }
        let mut raw = Vec::with_capacity(count);
        for _ in 0..count {
            raw.push((c.u32()?, c.u32()?, c.u16()?, c.u8()?));
        }
        let names_len = usize::try_from(c.u64()?).ok()?;
        let names = std::str::from_utf8(c.take(names_len)?).ok()?.to_string();
        let records = c.u32()? as usize;
        if records > b.len() / 12 {
            return None;
        }
        let mut by_record = Records::default();
        for _ in 0..records {
            let (r, i) = (c.u64()?, c.u32()?);
            if i as usize >= count {
                return None;
            }
            by_record.insert(r, i);
        }
        let mut v = Volume::new(&root, method);
        v.entries.clear();
        v.lower.clear();
        v.names = names;
        v.entries.reserve(count);
        // Names kept once in the file are lower-cased once here too.
        let mut lows: HashMap<u32, (u32, u16)> = HashMap::new();
        for (parent, name, name_len, flags) in raw {
            // The sentinel for "no parent" points one past the end.
            if parent as usize > count {
                return None;
            }
            let text = v
                .names
                .get(name as usize..name as usize + name_len as usize)?;
            let low = text.to_lowercase();
            let low = clip(&low);
            let (at, low_len) = if low == text && name < IN_NAMES {
                (name | IN_NAMES, name_len)
            } else {
                *lows.entry(name).or_insert_with(|| {
                    let at = v.lower.len() as u32;
                    v.lower.push_str(low);
                    (at, low.len() as u16)
                })
            };
            v.entries.push(Entry {
                parent,
                name,
                low: at,
                name_len,
                low_len,
                flags,
            });
        }
        v.by_record = by_record;
        v.compact();
        v.journal = (place == 1).then_some(Journal { id, next });
        v.mark = (place == 2).then_some(Journal { id, next });
        v.built_at = built_at;
        v.serial = serial;
        Some(v)
    }

    /// Write `v` to its file, replacing the old one only once the new one is
    /// complete.
    pub fn save(v: &Volume) {
        let Some(path) = file_for(&v.root) else {
            return;
        };
        let started = Instant::now();
        let body = encode(v);
        v.dirty.store(false, Ordering::Relaxed);
        write(&path, &body, &v.root, started);
    }

    fn write(path: &Path, body: &[u8], root: &str, started: Instant) {
        let tmp = path.with_extension("idx.new");
        let result = (|| -> std::io::Result<()> {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            f.write_all(MAGIC)?;
            let mut z = flate2::write::DeflateEncoder::new(f, flate2::Compression::fast());
            z.write_all(body)?;
            z.finish()?.flush()?;
            std::fs::rename(&tmp, path)
        })();
        match result {
            Ok(()) => crate::log_line(&format!(
                "search: saved {root} ({} KB) in {} ms",
                std::fs::metadata(path).map_or(0, |m| m.len() / 1024),
                started.elapsed().as_millis()
            )),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                crate::log_line(&format!("search: couldn't save {root}: {e}"));
            }
        }
    }

    pub fn load(root: &str) -> Option<Volume> {
        let path = file_for(root)?;
        let f = std::fs::File::open(&path).ok()?;
        let mut r = std::io::BufReader::new(f);
        let mut magic = [0u8; 8];
        r.read_exact(&mut magic).ok()?;
        if &magic != MAGIC {
            return None;
        }
        let mut body = Vec::new();
        flate2::read::DeflateDecoder::new(r)
            .read_to_end(&mut body)
            .ok()?;
        let Some(v) = decode(&body) else {
            crate::log_line(&format!("search: saved list for {root} didn't check out"));
            return None;
        };
        let serial = volume_serial(root);
        if v.root != root || (serial != 0 && v.serial != serial) {
            crate::log_line(&format!(
                "search: saved list for {root} is for another drive"
            ));
            return None;
        }
        Some(v)
    }

    /// The Start menu apps found last time.
    fn apps_file() -> Option<PathBuf> {
        Some(DIR.lock().unwrap().clone()?.join("fetch-apps.idx"))
    }

    pub fn load_apps() -> Vec<App> {
        apps_file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save_apps(apps: &[App]) {
        if let (Some(f), Ok(json)) = (apps_file(), serde_json::to_vec(apps)) {
            let _ = std::fs::write(f, json);
        }
    }

    /// Move each folder-listed drive's journal mark up to where the journal
    /// was at the last save: changes up to there have reached the list.
    fn move_marks() {
        let busy: Vec<String> = RELISTING
            .lock()
            .unwrap()
            .iter()
            .map(|(r, _)| r.clone())
            .collect();
        for v in INDEX.write().unwrap().iter_mut() {
            if v.journal.is_some()
                || v.mark.is_none()
                || !super::watch::watching(&v.root)
                || busy.contains(&v.root)
            {
                v.seen = None;
                continue;
            }
            if let Some(seen) = v.seen.take() {
                v.mark = Some(seen);
            }
            v.seen = super::usn::position(&v.root).ok();
        }
    }

    /// Save every drive that changed since it was last saved.
    pub fn save_dirty() {
        move_marks();
        let jobs: Vec<(PathBuf, Vec<u8>, String)> = INDEX
            .read()
            .unwrap()
            .iter()
            .filter(|v| v.dirty.swap(false, Ordering::Relaxed))
            .filter_map(|v| Some((file_for(&v.root)?, encode(v), v.root.clone())))
            .collect();
        for (path, body, root) in jobs {
            write(&path, &body, &root, Instant::now());
        }
    }

    /// Every few minutes, save the drives that changed.
    pub fn keep_saving() {
        SAVER.call_once(|| {
            std::thread::spawn(|| loop {
                std::thread::sleep(Duration::from_secs(180));
                save_dirty();
            });
        });
    }

    fn files() -> Vec<PathBuf> {
        let Some(dir) = DIR.lock().unwrap().clone() else {
            return Vec::new();
        };
        std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("fetch-") && n.contains(".idx"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn forget() {
        for p in files() {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn bytes() -> u64 {
        files()
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum()
    }
}

#[cfg(not(windows))]
mod usn {
    use super::Journal;
    pub fn position(_: &str) -> Result<Journal, String> {
        Err("only on Windows".into())
    }
    pub fn changed_folders(_: &str, _: Journal) -> Result<(Vec<String>, Journal), String> {
        Err("only on Windows".into())
    }
}

#[cfg(windows)]
mod usn {
    //! The change journal as Windows gives it to anyone: no file names, but
    //! every change says which folder it happened in, and that is enough to
    //! know which folders to read again.
    use super::Journal;
    use std::collections::HashSet;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FileIdType, GetFinalPathNameByHandleW, OpenFileById,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
        GETFINALPATHNAMEBYHANDLE_FLAGS, OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, USN_REASON_FILE_CREATE,
        USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME, USN_REASON_RENAME_OLD_NAME,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: opened by this module and closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    fn open(root: &str) -> Result<Handle, String> {
        // SAFETY: valid path; the handle is wrapped and closed on drop.
        unsafe {
            CreateFileW(
                &HSTRING::from(root),
                FILE_TRAVERSE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .map(Handle)
        .map_err(|e| e.message())
    }

    /// The journal's id, its first kept record, and where it is now.
    fn query(h: &Handle) -> Result<(u64, i64, i64), String> {
        let mut out = [0u64; 10];
        let mut got = 0u32;
        // SAFETY: the out buffer is a local of the size passed.
        unsafe {
            DeviceIoControl(
                h.0,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some(out.as_mut_ptr().cast()),
                std::mem::size_of_val(&out) as u32,
                Some(&mut got),
                None,
            )
        }
        .map_err(|e| e.message())?;
        Ok((out[0], out[1] as i64, out[2] as i64))
    }

    pub fn position(root: &str) -> Result<Journal, String> {
        let (id, _, next) = query(&open(root)?)?;
        Ok(Journal { id, next })
    }

    fn path_of(h: &Handle) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        loop {
            // SAFETY: the buffer is ours and passed with its length.
            let n = unsafe {
                GetFinalPathNameByHandleW(h.0, &mut buf, GETFINALPATHNAMEBYHANDLE_FLAGS(0))
            } as usize;
            if n == 0 {
                return None;
            }
            if n < buf.len() {
                return Some(String::from_utf16_lossy(&buf[..n]));
            }
            buf.resize(n + 1, 0);
        }
    }

    /// Folders under `root` (as paths below it) in which something was added,
    /// removed or renamed since `from`, and where the journal is now.
    pub fn changed_folders(root: &str, from: Journal) -> Result<(Vec<String>, Journal), String> {
        #[repr(C)]
        struct ReadV0 {
            start: i64,
            reasons: u32,
            only_on_close: u32,
            timeout: u64,
            bytes_to_wait: u64,
            id: u64,
        }
        let h = open(root)?;
        let (id, first, end) = query(&h)?;
        if id != from.id {
            return Err("it was started again".into());
        }
        if from.next < first {
            return Err("it no longer goes back that far".into());
        }
        let mut folders: HashSet<u64> = HashSet::new();
        let mut buf = vec![0u64; 1 << 17];
        let mut start = from.next;
        while start < end {
            let input = ReadV0 {
                start,
                reasons: USN_REASON_FILE_CREATE
                    | USN_REASON_FILE_DELETE
                    | USN_REASON_RENAME_OLD_NAME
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
                    FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                    Some((&input as *const ReadV0).cast()),
                    std::mem::size_of::<ReadV0>() as u32,
                    Some(buf.as_mut_ptr().cast()),
                    (buf.len() * 8) as u32,
                    Some(&mut got),
                    None,
                )
            }
            .map_err(|e| e.message())?;
            // SAFETY: u64s viewed as bytes, within the buffer.
            let b = unsafe {
                std::slice::from_raw_parts(
                    buf.as_ptr().cast::<u8>(),
                    (got as usize).min(buf.len() * 8),
                )
            };
            if b.len() < 8 {
                break;
            }
            let next = i64::from_le_bytes(b[..8].try_into().unwrap());
            let mut at = 8;
            while at + 60 <= b.len() {
                let len = u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
                if len < 60 || at + len > b.len() {
                    break;
                }
                // USN_RECORD_V2: the folder's reference is at 16.
                if u16::from_le_bytes([b[at + 4], b[at + 5]]) == 2 {
                    folders.insert(u64::from_le_bytes(b[at + 16..at + 24].try_into().unwrap()));
                }
                at += len;
            }
            if next <= start {
                break;
            }
            start = next;
        }
        let base = path_of(&h).ok_or("its root has no path")?;
        let base = base.trim_end_matches('\\').to_string();
        // Windows looks a folder up by its number only from the drive's root.
        let drive = open(root.get(..3).unwrap_or(root))?;
        let mut out = Vec::new();
        for f in folders {
            let want = FILE_ID_DESCRIPTOR {
                dwSize: std::mem::size_of::<FILE_ID_DESCRIPTOR>() as u32,
                Type: FileIdType,
                Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: f as i64 },
            };
            // SAFETY: the descriptor is a local; the handle is closed on drop.
            // A folder that's gone, or that isn't ours to see, doesn't open;
            // for one that's gone, the folder above it changed too.
            let Ok(d) = (unsafe {
                OpenFileById(
                    drive.0,
                    &want,
                    FILE_READ_ATTRIBUTES.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    FILE_FLAG_BACKUP_SEMANTICS,
                )
            }) else {
                continue;
            };
            let Some(path) = path_of(&Handle(d)) else {
                continue;
            };
            match path.strip_prefix(&base) {
                Some("") => out.push(String::new()),
                Some(rel) if rel.starts_with('\\') => {
                    out.push(rel.trim_matches('\\').to_string());
                }
                _ => {}
            }
        }
        Ok((out, Journal { id, next: end }))
    }
}

mod watch {
    //! Windows' change notices for drives listed folder by folder (no
    //! administrator rights): one thread per drive asks Windows to report
    //! every file and folder added, removed or renamed anywhere on it.
    use super::*;

    static WATCHED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub fn watching(root: &str) -> bool {
        WATCHED.lock().unwrap().iter().any(|r| r == root)
    }

    pub fn ensure(root: &str) {
        {
            let mut w = WATCHED.lock().unwrap();
            if w.iter().any(|r| r == root) {
                return;
            }
            w.push(root.to_string());
        }
        #[cfg(windows)]
        {
            let root = root.to_string();
            std::thread::spawn(move || {
                run(&root);
                WATCHED.lock().unwrap().retain(|r| *r != root);
                refresh_live();
            });
        }
    }

    #[cfg(windows)]
    fn run(root: &str) {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY,
            FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        // SAFETY: valid path; the handle is closed below.
        let h = match unsafe {
            CreateFileW(
                &HSTRING::from(root),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        } {
            Ok(h) => h,
            Err(e) => {
                crate::log_line(&format!(
                    "search: can't follow changes on {root}: {}",
                    e.message()
                ));
                return;
            }
        };
        crate::log_line(&format!("search: following changes on {root}"));
        // DWORD-aligned, as Windows asks.
        let mut buf = vec![0u32; 128 * 1024];
        loop {
            let mut got = 0u32;
            // SAFETY: the buffer is ours and sized as passed; synchronous call.
            let r = unsafe {
                ReadDirectoryChangesW(
                    h,
                    buf.as_mut_ptr().cast(),
                    (buf.len() * 4) as u32,
                    true,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                    Some(&mut got),
                    None,
                    None,
                )
            };
            if let Err(e) = r {
                crate::log_line(&format!(
                    "search: stopped following {root}: {}",
                    e.message()
                ));
                break;
            }
            if got == 0 {
                // Too much changed at once for Windows to list: list again.
                relist(root.to_string(), "catch up after a burst of changes");
                continue;
            }
            let bytes: &[u8] = bytemuck_bytes(&buf, got as usize);
            let events = parse(bytes);
            if !events.is_empty() {
                on_changes(root, &events);
            }
        }
        // SAFETY: our own handle.
        unsafe {
            let _ = CloseHandle(h);
        }
    }

    #[cfg(windows)]
    fn bytemuck_bytes(buf: &[u32], len: usize) -> &[u8] {
        // SAFETY: u32s viewed as bytes, within the buffer.
        unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), len.min(buf.len() * 4)) }
    }

    /// FILE_NOTIFY_INFORMATION records: next offset, action, name length,
    /// then the name relative to the watched folder.
    pub fn parse(b: &[u8]) -> Vec<(u32, String)> {
        let rd32 = |at: usize| -> Option<u32> {
            Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
        };
        let mut out = Vec::new();
        let mut at = 0usize;
        while let (Some(next), Some(action), Some(len)) = (rd32(at), rd32(at + 4), rd32(at + 8)) {
            if let Some(name) = b.get(at + 12..at + 12 + len as usize) {
                let units: Vec<u16> = name
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                out.push((action, String::from_utf16_lossy(&units)));
            }
            if next == 0 {
                break;
            }
            at += next as usize;
        }
        out
    }
}

/// The Start menu entry of a Store app, from its package family name.
pub fn store_app(family: &str) -> Option<App> {
    let of = |list: &[App]| {
        list.iter()
            .find(|a| {
                a.id.split_once('!')
                    .is_some_and(|(f, _)| f.eq_ignore_ascii_case(family))
            })
            .cloned()
    };
    let list = APPS.read().unwrap();
    if list.is_empty() {
        return of(&saved::load_apps());
    }
    of(&list)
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
    use crate::search::Records;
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
        let by_record: &Records = &v.by_record;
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
        v.compact();
        crate::lean::trim();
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
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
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

        // Opened lately: comes first, ahead of better name matches, the
        // latest first, and says when it was opened.
        let js = format!("{root}Projects\\begone\\node_modules\\report\\report.js");
        let folder = format!("{root}Projects\\begone\\node_modules\\report\\");
        let now = now_secs();
        set_recent(vec![(js.clone(), now - 600), (folder, now - 60)]);
        let r = search("report", Kind::All, 20);
        let names: Vec<_> = r.hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names[..3], ["report", "report.js", "Report 2026.pdf"]);
        assert_eq!(r.hits[1].opened, Some(now - 600));
        assert_eq!(r.hits[2].opened, None);
        set_recent(Vec::new());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn folders_you_use_come_first_and_can_be_looked_into() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("begone-inside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for f in [
            "Users/me/Downloads/Invoices",
            "code/downloads",
            "work/sets/plans",
            "a/plans",
        ] {
            fs::create_dir_all(d.join(f)).unwrap();
        }
        fs::write(d.join("Users/me/Downloads/b invoice.pdf"), b"12").unwrap();
        fs::write(d.join("Users/me/Downloads/apples.txt"), b"x").unwrap();
        fs::write(d.join("work/sets/plans/x.txt"), b"x").unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        let root = format!("{}{sep}", d.display());
        set_index(vec![walk_volume(&root)]);
        set_apps(Vec::new());
        set_recent(vec![(
            format!("{root}work{sep}sets{sep}plans{sep}x.txt"),
            5,
        )]);

        let r = search("downloads", Kind::All, 20);
        let want = format!("{root}Users{sep}me{sep}Downloads");
        assert_eq!(r.hits[0].path, want, "the user's own folder first");
        let r = search("plans", Kind::All, 20);
        assert!(r.hits[0].path.contains("work"), "the folder in use first");

        let all = inside(&want, "", 20).unwrap();
        let names: Vec<_> = all.hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["Invoices", "apples.txt", "b invoice.pdf"]);
        assert_eq!(all.hits[2].size, Some(2));
        let some = inside(&want, "inv", 20).unwrap();
        let names: Vec<_> = some.hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["Invoices", "b invoice.pdf"]);
        assert_eq!(inside(&want, "", 1).unwrap().total, 3);
        assert!(inside(&format!("{root}nowhere"), "", 20).is_err());
        assert!(inside("nowhere", "", 20).is_err());
        set_recent(Vec::new());
        let _ = fs::remove_dir_all(&d);
    }

    /// Tests that swap the shared index take turns.
    static SHARED: Mutex<()> = Mutex::new(());

    #[test]
    fn saved_list_comes_back_and_follows_changes() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("begone-keep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("drive/Downloads")).unwrap();
        fs::create_dir_all(d.join("store")).unwrap();
        fs::write(d.join("drive/Downloads/Invoice March.pdf"), b"x").unwrap();
        let root = format!("{}{}", d.join("drive").display(), std::path::MAIN_SEPARATOR);
        keep_in(d.join("store"));

        // Saved, then loaded: same names, same paths.
        let v = walk_volume(&root);
        let count = v.entries.len();
        saved::save(&v);
        let back = saved::load(&root).expect("saved list loads");
        assert_eq!(back.entries.len(), count);
        assert_eq!(back.method, Method::Folders);
        set_index(vec![back]);
        let r = search("invoice", Kind::All, 10);
        assert_eq!(r.hits.len(), 1);
        assert!(r.hits[0].path.ends_with("Invoice March.pdf"));

        // A download arrives, in a folder that didn't exist before.
        fs::create_dir_all(d.join("drive/Downloads/Trip")).unwrap();
        fs::write(d.join("drive/Downloads/Trip/boarding pass.pdf"), b"x").unwrap();
        on_changes(&root, &[(1, "Downloads/Trip/boarding pass.pdf".into())]);
        let r = search("boarding", Kind::All, 10);
        assert_eq!(r.hits.len(), 1, "new file found from the change notice");
        assert!(r.hits[0].path.contains("Trip"));
        // Reported twice (the folder, then the file): still listed once.
        on_changes(
            &root,
            &[
                (1, "Downloads/Trip".into()),
                (1, "Downloads/Trip/boarding pass.pdf".into()),
            ],
        );
        assert_eq!(search("boarding", Kind::All, 10).hits.len(), 1);

        // Renamed, then removed.
        fs::rename(
            d.join("drive/Downloads/Trip/boarding pass.pdf"),
            d.join("drive/Downloads/Trip/ticket.pdf"),
        )
        .unwrap();
        on_changes(
            &root,
            &[
                (4, "Downloads/Trip/boarding pass.pdf".into()),
                (5, "Downloads/Trip/ticket.pdf".into()),
            ],
        );
        assert_eq!(search("boarding", Kind::All, 10).hits.len(), 0);
        assert_eq!(search("ticket", Kind::All, 10).hits.len(), 1);
        fs::remove_file(d.join("drive/Downloads/Trip/ticket.pdf")).unwrap();
        on_changes(&root, &[(2, "Downloads/Trip/ticket.pdf".into())]);
        assert_eq!(search("ticket", Kind::All, 10).hits.len(), 0);

        // A folder moved in from elsewhere arrives as one notice: its contents count too.
        fs::create_dir_all(d.join("drive/Photos 2026/Goa")).unwrap();
        fs::write(d.join("drive/Photos 2026/Goa/beach.jpg"), b"x").unwrap();
        on_changes(&root, &[(1, "Photos 2026".into())]);
        assert_eq!(search("beach", Kind::All, 10).hits.len(), 1);

        // What changed is saved too.
        save_now();
        let again = saved::load(&root).unwrap();
        set_index(vec![again]);
        assert_eq!(search("beach", Kind::All, 10).hits.len(), 1);
        assert_eq!(search("ticket", Kind::All, 10).hits.len(), 0);

        // A damaged file is ignored, never trusted.
        let file = fs::read_dir(d.join("store"))
            .unwrap()
            .flatten()
            .next()
            .unwrap()
            .path();
        let mut bytes = fs::read(&file).unwrap();
        bytes.truncate(bytes.len() / 2);
        fs::write(&file, bytes).unwrap();
        assert!(saved::load(&root).is_none());

        clear();
        assert_eq!(saved_bytes(), 0, "clearing Fetch removes the saved list");
        let _ = fs::remove_dir_all(&d);
    }

    /// Windows' own change notices reach the index: a file saved into a
    /// watched folder shows up, and goes when it's deleted.
    #[cfg(windows)]
    #[test]
    fn windows_change_notices_reach_fetch() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("begone-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("Downloads")).unwrap();
        let root = format!("{}\\", d.display());
        set_index(vec![walk_volume(&root)]);
        watch::ensure(&root);
        std::thread::sleep(Duration::from_millis(500));
        assert!(watch::watching(&root));
        fs::write(d.join("Downloads").join("quarterly-plan.xlsx"), b"x").unwrap();
        let mut found = 0;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            found = search("quarterly-plan", Kind::All, 5).hits.len();
            if found == 1 {
                break;
            }
        }
        assert_eq!(found, 1, "a new download shows up without listing again");
        fs::remove_file(d.join("Downloads").join("quarterly-plan.xlsx")).unwrap();
        let mut gone = false;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(100));
            if search("quarterly-plan", Kind::All, 5).hits.is_empty() {
                gone = true;
                break;
            }
        }
        assert!(gone, "a deleted file goes");
    }

    /// Files that came and went while Begone was closed are found by reading
    /// only the folders Windows says changed, without administrator rights.
    #[cfg(windows)]
    #[test]
    fn catches_up_with_changes_made_while_closed() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let d = std::env::temp_dir().join(format!("begone-catch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("drive/Old/Deep")).unwrap();
        fs::create_dir_all(d.join("store")).unwrap();
        fs::write(d.join("drive/Old/stays.txt"), b"x").unwrap();
        fs::write(d.join("drive/Old/goes.txt"), b"x").unwrap();
        fs::write(d.join("drive/Old/Deep/moves.txt"), b"x").unwrap();
        let root = format!("{}\\", d.join("drive").display());
        if usn::position(&root).is_err() {
            return; // a drive without a journal is listed again instead
        }
        keep_in(d.join("store"));
        saved::save(&walk_volume(&root));

        fs::remove_file(d.join("drive/Old/goes.txt")).unwrap();
        fs::create_dir_all(d.join("drive/New/Inside")).unwrap();
        fs::write(d.join("drive/New/Inside/arrived.pdf"), b"x").unwrap();
        fs::rename(
            d.join("drive/Old/Deep/moves.txt"),
            d.join("drive/Old/moved.txt"),
        )
        .unwrap();

        let back = saved::load(&root).unwrap();
        assert!(back.mark.is_some(), "the journal's place is saved");
        set_index(vec![back]);
        INDEX.write().unwrap()[0].ensure_keys();
        catch_up(&root).expect("the journal covers it");
        let count = |q: &str| search(q, Kind::All, 10).hits.len();
        assert_eq!(count("stays"), 1);
        assert_eq!(count("goes"), 0);
        assert_eq!(count("arrived"), 1, "inside a new folder, listed once");
        assert_eq!(count("inside"), 1);
        assert_eq!((count("moves"), count("moved")), (0, 1));
        // Nothing left to do the second time.
        let before = INDEX.read().unwrap()[0].entries.len();
        catch_up(&root).unwrap();
        assert_eq!(INDEX.read().unwrap()[0].entries.len(), before);
        set_index(Vec::new());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn change_notices_parse() {
        let mut b = Vec::new();
        let name: Vec<u8> = "a\\b.txt"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        b.extend_from_slice(&((12 + name.len() + 2) as u32).to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&(name.len() as u32).to_le_bytes());
        b.extend_from_slice(&name);
        b.extend_from_slice(&[0, 0]);
        let second: Vec<u8> = "c".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&(second.len() as u32).to_le_bytes());
        b.extend_from_slice(&second);
        assert_eq!(
            watch::parse(&b),
            vec![(1, "a\\b.txt".to_string()), (2, "c".to_string())]
        );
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
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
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
            r.hits
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("notepad.exe")),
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

#[cfg(test)]
mod media_kind_tests {
    use super::{kind_of, wanted, Kind};

    #[test]
    fn videos_and_audio_are_told_apart() {
        for v in [
            "trip.mp4",
            "film.mkv",
            "clip.mov",
            "old.avi",
            "rec.m2ts",
            "phone.3gp",
            "x.webm",
        ] {
            assert_eq!(kind_of(v, false), "video", "{v}");
            assert!(wanted(Kind::Videos, v, false) && wanted(Kind::Media, v, false));
            assert!(!wanted(Kind::Audio, v, false));
        }
        for a in [
            "song.mp3",
            "take.wav",
            "album.flac",
            "voice.m4a",
            "note.opus",
            "track.wma",
            "tune.mid",
        ] {
            assert_eq!(kind_of(a, false), "audio", "{a}");
            assert!(wanted(Kind::Audio, a, false) && wanted(Kind::Media, a, false));
            assert!(!wanted(Kind::Videos, a, false));
        }
        assert!(!wanted(Kind::Videos, "Movies", true));
    }

    #[test]
    fn recent_items_shortcuts_are_left_out() {
        assert!(super::is_recent_shortcut(
            r"C:\Users\a\AppData\Roaming\Microsoft\Windows\Recent\notes.txt.lnk"
        ));
        assert!(!super::is_recent_shortcut(r"D:\Projects\Recent\notes.txt"));
    }
}
