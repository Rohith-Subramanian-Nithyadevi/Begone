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

/// Bytes a file takes on this PC.
fn local_len(md: &fs::Metadata) -> u64 {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        if md.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0 {
            return 0;
        }
    }
    md.len()
}

pub fn walk(dir: &Path, name: String, depth: usize, w: &Walk) -> Node {
    let mut node = Node {
        n: name,
        ..Default::default()
    };
    if w.cancel.load(Ordering::Relaxed) {
        return node;
    }
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => {
            node.x = true;
            node.xc = 1;
            return node;
        }
    };
    let mut subdirs = Vec::new();
    let mut big_files = Vec::new();
    let (mut files, mut bytes) = (0u64, 0u64);
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            subdirs.push(entry);
            continue;
        }
        let Ok(md) = entry.metadata() else { continue };
        let size = local_len(&md);
        files += 1;
        bytes += size;
        if size >= w.floor && depth < MAX_DEPTH {
            big_files.push(Node {
                n: entry.file_name().to_string_lossy().into_owned(),
                s: size,
                f: 1,
                file: true,
                ..Default::default()
            });
        } else {
            node.l += size;
            node.lc += 1;
        }
    }
    w.files.fetch_add(files, Ordering::Relaxed);
    w.bytes.fetch_add(bytes, Ordering::Relaxed);
    node.s = bytes;
    node.f = files;

    let kids: Vec<Node> = subdirs
        .par_iter()
        .map(|e| {
            walk(
                &e.path(),
                e.file_name().to_string_lossy().into_owned(),
                depth + 1,
                w,
            )
        })
        .collect();
    for k in &kids {
        node.s += k.s;
        node.f += k.f;
        node.xc += k.xc;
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

#[cfg(test)]
mod tests {
    use super::*;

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
