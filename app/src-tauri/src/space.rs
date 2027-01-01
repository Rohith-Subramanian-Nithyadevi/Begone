//! Where the space on a drive (or in one folder) goes.
//!
//! A read-only, parallel walk of every folder under the target. Each folder's
//! size is the sum of the files under it. Links and junctions are skipped so
//! nothing is counted twice, and cloud-only files (OneDrive "online only") count
//! as zero because they take no space on this PC.
//!
//! The result is a tree trimmed for display: a folder keeps its biggest
//! subfolders and files, and the rest are summed into "smaller folders" and
//! "other files" so every byte is still accounted for.

use rayon::prelude::*;
use serde::Serialize;
#[cfg(any(not(windows), test))]
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// One folder or file in the space tree. Short field names keep the tree small
/// on its way to the window.
#[derive(Debug, Default, Serialize)]
pub struct Node {
    /// Name of the folder or file (the target's full path at the root).
    pub n: String,
    /// Bytes under it.
    pub s: u64,
    /// Files under it.
    pub f: u64,
    /// Unix seconds of the newest change under it.
    #[serde(skip_serializing_if = "is_zero")]
    pub m: u64,
    /// A file, not a folder.
    #[serde(skip_serializing_if = "is_false")]
    pub file: bool,
    /// Begone couldn't open this folder (usually needs administrator rights).
    #[serde(skip_serializing_if = "is_false")]
    pub x: bool,
    /// Folders under it that couldn't be opened.
    #[serde(skip_serializing_if = "is_zero")]
    pub xc: u64,
    /// Bytes in files directly in this folder that aren't listed one by one.
    #[serde(skip_serializing_if = "is_zero")]
    pub l: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub lc: u64,
    /// Bytes in subfolders too small to list one by one.
    #[serde(skip_serializing_if = "is_zero")]
    pub r: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub rc: u64,
    /// The biggest subfolders and files, largest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub k: Vec<Node>,
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Most items listed under one folder.
const MAX_LISTED: usize = 40;
/// Most unreadable folders listed under one folder.
const MAX_UNREADABLE: usize = 8;
/// Below this depth, folders are still counted but not listed.
const MAX_DEPTH: usize = 14;

pub struct Walk<'a> {
    /// Smallest size worth listing anywhere.
    pub floor: u64,
    pub files: &'a AtomicU64,
    pub bytes: &'a AtomicU64,
    pub cancel: &'a AtomicBool,
}

impl Walk<'_> {
    fn worth_listing(&self, size: u64, parent: u64) -> bool {
        size >= self.floor.max(parent / 200)
    }
}

/// One entry of a folder listing.
pub(crate) struct Ent {
    pub name: String,
    pub dir: bool,
    /// Hidden or system file.
    pub hidden: bool,
    /// A symbolic link or junction: skipped, so nothing is counted twice.
    pub link: bool,
    /// Bytes it takes on this PC (cloud-only files count as zero).
    pub size: u64,
    /// Unix seconds it was last changed (0 when unknown).
    pub modified: u64,
}

/// List a folder without opening any file in it. On Windows this reads sizes
/// straight from the directory listing (FindFirstFileExW), which is many times
/// faster than asking each file for its metadata, and doesn't wake up antivirus
/// file scanning. `None` means the folder couldn't be opened.
#[cfg(windows)]
pub(crate) fn list(dir: &Path) -> Option<Vec<Ent>> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH,
        WIN32_FIND_DATAW,
    };
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    const TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const TAG_SYMLINK: u32 = 0xA000_000C;

    let wide: Vec<u16> = dir.as_os_str().encode_wide().collect();
    let mut pattern: Vec<u16> = Vec::with_capacity(wide.len() + 8);
    // `\\?\` lifts the 260-character limit for paths that start with a drive letter.
    let drive_path = wide.len() >= 2 && wide[1] == u16::from(b':');
    if drive_path {
        pattern.extend("\\\\?\\".encode_utf16());
    }
    pattern.extend(&wide);
    if pattern.last() != Some(&u16::from(b'\\')) {
        pattern.push(u16::from(b'\\'));
    }
    pattern.extend([u16::from(b'*'), 0]);

    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `pattern` is NUL-terminated and `data` outlives the call.
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }
    .ok()?;
    let mut out = Vec::new();
    loop {
        let len = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = &data.cFileName[..len];
        let dots = name == [46] || name == [46, 46];
        if !dots {
            let attrs = data.dwFileAttributes;
            let reparse = attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
            // For a reparse point, dwReserved0 holds its tag. OneDrive and other
            // cloud files are reparse points too, but they are real files.
            let link = reparse && matches!(data.dwReserved0, TAG_MOUNT_POINT | TAG_SYMLINK);
            let cloud_only = attrs & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0;
            out.push(Ent {
                name: String::from_utf16_lossy(name),
                dir: attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
                hidden: attrs & 0x6 != 0,
                link,
                size: if cloud_only {
                    0
                } else {
                    (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow)
                },
                modified: crate::memory::filetime_to_unix(
                    (u64::from(data.ftLastWriteTime.dwHighDateTime) << 32)
                        | u64::from(data.ftLastWriteTime.dwLowDateTime),
                )
                .unwrap_or(0),
            });
        }
        // SAFETY: `handle` is open and `data` is valid for writes.
        if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            break;
        }
    }
    // SAFETY: `handle` came from FindFirstFileExW and is closed once.
    let _ = unsafe { FindClose(handle) };
    Some(out)
}

#[cfg(not(windows))]
pub(crate) fn list(dir: &Path) -> Option<Vec<Ent>> {
    let entries = fs::read_dir(dir).ok()?;
    Some(
        entries
            .flatten()
            .filter_map(|e| {
                let ft = e.file_type().ok()?;
                let size = if ft.is_file() {
                    e.metadata().ok()?.len()
                } else {
                    0
                };
                let name = e.file_name().to_string_lossy().into_owned();
                Some(Ent {
                    hidden: name.starts_with('.'),
                    name,
                    dir: ft.is_dir(),
                    link: ft.is_symlink(),
                    size,
                    modified: e
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                })
            })
            .collect(),
    )
}

pub fn walk(dir: &Path, name: String, depth: usize, w: &Walk) -> Node {
    let mut node = Node {
        n: name,
        ..Default::default()
    };
    if w.cancel.load(Ordering::Relaxed) {
        return node;
    }
    let Some(entries) = list(dir) else {
        node.x = true;
        node.xc = 1;
        return node;
    };
    let mut subdirs = Vec::new();
    let mut big_files = Vec::new();
    let (mut files, mut bytes) = (0u64, 0u64);
    for e in entries {
        if e.link {
            continue;
        }
        if e.dir {
            subdirs.push(e.name);
            continue;
        }
        files += 1;
        bytes += e.size;
        node.m = node.m.max(e.modified);
        if e.size >= w.floor && depth < MAX_DEPTH {
            big_files.push(Node {
                n: e.name,
                s: e.size,
                f: 1,
                m: e.modified,
                file: true,
                ..Default::default()
            });
        } else {
            node.l += e.size;
            node.lc += 1;
        }
    }
    w.files.fetch_add(files, Ordering::Relaxed);
    w.bytes.fetch_add(bytes, Ordering::Relaxed);
    node.s = bytes;
    node.f = files;

    let kids: Vec<Node> = subdirs
        .into_par_iter()
        .map(|name| walk(&dir.join(&name), name, depth + 1, w))
        .collect();
    for k in &kids {
        node.s += k.s;
        node.f += k.f;
        node.xc += k.xc;
        node.m = node.m.max(k.m);
    }

    let total = node.s;
    let mut listed = Vec::new();
    let mut unreadable = 0;
    for k in kids.into_iter().chain(big_files) {
        let show = depth < MAX_DEPTH
            && (w.worth_listing(k.s, total) || (k.x && unreadable < MAX_UNREADABLE));
        if show {
            if k.x {
                unreadable += 1;
            }
            listed.push(k);
        } else if k.file {
            node.l += k.s;
            node.lc += 1;
        } else {
            node.r += k.s;
            node.rc += 1;
        }
    }
    listed.sort_by_key(|k| std::cmp::Reverse(k.s));
    for extra in listed.drain(listed.len().min(MAX_LISTED)..) {
        if extra.file {
            node.l += extra.s;
            node.lc += 1;
        } else {
            node.r += extra.s;
            node.rc += 1;
        }
    }
    node.k = listed;
    node
}

/// Most items listed when a folder's small items are opened.
const MAX_CHILDREN: usize = 5000;

/// Everything directly in `dir`, each with its full size, biggest first.
/// Subfolders are sized but not opened further: each one is listed the same
/// way when it's opened. Used for the small items a drive's overview sums up.
pub fn children(dir: &Path, name: String, w: &Walk) -> Node {
    let mut node = Node {
        n: name,
        ..Default::default()
    };
    let Some(entries) = list(dir) else {
        node.x = true;
        node.xc = 1;
        return node;
    };
    let sizes_only = Walk {
        floor: u64::MAX,
        files: w.files,
        bytes: w.bytes,
        cancel: w.cancel,
    };
    let (dirs, files): (Vec<Ent>, Vec<Ent>) =
        entries.into_iter().filter(|e| !e.link).partition(|e| e.dir);
    let mut kids: Vec<Node> = dirs
        .into_par_iter()
        .map(|e| {
            let mut k = walk(&dir.join(&e.name), e.name, MAX_DEPTH, &sizes_only);
            // Its own contents are listed when it's opened.
            k.l = 0;
            k.lc = 0;
            k.r = 0;
            k.rc = 0;
            k
        })
        .collect();
    kids.extend(files.into_iter().map(|e| Node {
        n: e.name,
        s: e.size,
        f: 1,
        m: e.modified,
        file: true,
        ..Default::default()
    }));
    for k in &kids {
        node.s += k.s;
        node.f += k.f;
        node.xc += k.xc;
        node.m = node.m.max(k.m);
    }
    kids.sort_by_key(|k| std::cmp::Reverse(k.s));
    for extra in kids.drain(kids.len().min(MAX_CHILDREN)..) {
        if extra.file {
            node.l += extra.s;
            node.lc += 1;
        } else {
            node.r += extra.s;
            node.rc += 1;
        }
    }
    node.k = kids;
    node
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_items_can_be_listed_one_by_one() {
        let base = std::env::temp_dir().join(format!("begone-children-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let d = base.as_path();
        fs::create_dir_all(d.join("sub/deeper")).unwrap();
        fs::write(d.join("a.bin"), vec![0u8; 10]).unwrap();
        fs::write(d.join("b.bin"), vec![0u8; 30]).unwrap();
        fs::write(d.join("sub/c.bin"), vec![0u8; 20]).unwrap();
        fs::write(d.join("sub/deeper/d.bin"), vec![0u8; 5]).unwrap();
        let (files, bytes, cancel) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        let w = Walk {
            floor: 1 << 20,
            files: &files,
            bytes: &bytes,
            cancel: &cancel,
        };
        let n = children(d, "x".into(), &w);
        assert_eq!(n.s, 65);
        assert_eq!(n.f, 4);
        let names: Vec<&str> = n.k.iter().map(|k| k.n.as_str()).collect();
        assert_eq!(names, ["b.bin", "sub", "a.bin"]);
        let sub = &n.k[1];
        assert_eq!((sub.s, sub.f, sub.file, sub.k.len()), (25, 2, false, 0));
        // Written just now: every item and the folder say so.
        assert!(n.m > 1_700_000_000 && n.k.iter().all(|k| k.m > 1_700_000_000));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn sizes_add_up_and_small_items_are_summed() {
        let d = std::env::temp_dir().join(format!("begone-space-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("big/inner")).unwrap();
        fs::create_dir_all(d.join("small")).unwrap();
        fs::write(d.join("big/inner/a.bin"), vec![0u8; 4000]).unwrap();
        fs::write(d.join("big/b.bin"), vec![0u8; 3000]).unwrap();
        fs::write(d.join("small/c.bin"), vec![0u8; 10]).unwrap();
        fs::write(d.join("loose.txt"), vec![0u8; 5]).unwrap();
        fs::write(d.join("huge.iso"), vec![0u8; 5000]).unwrap();

        let (files, bytes, cancel) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        let w = Walk {
            floor: 1000,
            files: &files,
            bytes: &bytes,
            cancel: &cancel,
        };
        let root = walk(&d, "root".into(), 0, &w);
        let _ = fs::remove_dir_all(&d);

        assert_eq!(root.s, 12_015);
        assert_eq!(root.f, 5);
        assert_eq!(bytes.load(Ordering::Relaxed), 12_015);
        let names: Vec<_> = root.k.iter().map(|k| k.n.as_str()).collect();
        assert_eq!(names, ["big", "huge.iso"]);
        assert!(root.k[1].file);
        assert_eq!((root.l, root.lc), (5, 1));
        assert_eq!((root.r, root.rc), (10, 1));
        let listed: u64 = root.k.iter().map(|k| k.s).sum();
        assert_eq!(listed + root.l + root.r, root.s);
    }
}
