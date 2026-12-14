//! The holding area. Begone never deletes what it finds on its own: the user
//! picks an item, Begone moves it here and writes down where it came from, and
//! `restore` puts it back exactly where it was. `discard` deletes a held item
//! for good, only when the user asks.
//!
//! Layout:
//! ```text
//! <root>/manifest.json         every held item and its original path
//! <root>/items/<id>/<name>     the moved folder or file
//! ```
//! Emptying the holding area for good is deliberately not part of v0.1.

use crate::paths::{key_is_within, path_key};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub original: PathBuf,
    pub stored: PathBuf,
    pub size_bytes: u64,
    /// Unix seconds.
    pub moved_at: i64,
    pub reason: String,
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// The path is outside the folders Begone may touch, or otherwise unsafe.
    Refused(String),
    UnknownId(String),
    /// Something already exists at the original path.
    OriginalOccupied(PathBuf),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::Refused(why) => write!(f, "refused: {why}"),
            Error::UnknownId(id) => write!(f, "no held item with id {id}"),
            Error::OriginalOccupied(p) => {
                write!(f, "{} already exists; move it away first", p.display())
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Quarantine {
    root: PathBuf,
}

fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Stable short id for a path, also used for report findings.
pub fn path_id(p: &Path) -> String {
    format!("{:012x}", fnv1a(&path_key(p)) & 0xffff_ffff_ffff)
}

fn tree_size(p: &Path) -> u64 {
    crate::walk::folder_stats(p, &Default::default()).size_bytes
        + fs::symlink_metadata(p)
            .ok()
            .filter(|m| m.is_file())
            .map_or(0, |m| m.len())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(from)?;
    if md.is_file() {
        fs::copy(from, to)?;
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            return Err(io::Error::other(format!(
                "contains a link: {}",
                entry.path().display()
            )));
        }
        copy_tree(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

fn remove_tree(p: &Path) -> io::Result<()> {
    if fs::symlink_metadata(p)?.is_dir() {
        fs::remove_dir_all(p)
    } else {
        fs::remove_file(p)
    }
}

/// Copy back into `original` whatever is in `copy` but no longer in `original`.
fn put_back_missing(copy: &Path, original: &Path) -> io::Result<()> {
    let md = fs::symlink_metadata(copy)?;
    if md.is_file() {
        if fs::symlink_metadata(original).is_err() {
            fs::copy(copy, original)?;
        }
        return Ok(());
    }
    fs::create_dir_all(original)?;
    for entry in fs::read_dir(copy)? {
        let entry = entry?;
        put_back_missing(&entry.path(), &original.join(entry.file_name()))?;
    }
    Ok(())
}

/// Rename, or copy + verify + remove the source when crossing drives. If the
/// source can't be fully removed, it is made whole again and the copy dropped.
fn move_tree(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            let before = tree_size(from);
            if let Err(err) = copy_tree(from, to) {
                let _ = remove_tree(to);
                return Err(err);
            }
            let after = tree_size(to);
            if before != after {
                let _ = remove_tree(to);
                return Err(io::Error::other(format!(
                    "copy verification failed ({before} vs {after} bytes)"
                )));
            }
            if let Err(err) = remove_tree(from) {
                // Part of the original may already be gone (a file in use
                // stops the delete half way). Put every missing file back
                // from the copy, so the item is whole again where it was,
                // then drop the copy.
                put_back_missing(to, from)?;
                let _ = remove_tree(to);
                return Err(err);
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

impl Quarantine {
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("items"))?;
        Ok(Quarantine { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn manifest_path(&self) -> PathBuf {
        self.root.join("manifest.json")
    }

    pub fn entries(&self) -> Result<Vec<Entry>> {
        match fs::read(self.manifest_path()) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| Error::Io(io::Error::new(io::ErrorKind::InvalidData, e))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, entries: &[Entry]) -> Result<()> {
        let tmp = self.root.join("manifest.json.tmp");
        let json = serde_json::to_vec_pretty(entries).map_err(io::Error::other)?;
        fs::write(&tmp, json)?;
        fs::rename(&tmp, self.manifest_path())?;
        Ok(())
    }

    /// Checks that `path` may be moved: absolute, plain (no `..`), not a link,
    /// strictly inside one of `allowed_roots`, and not inside the holding area.
    pub fn check_movable(&self, path: &Path, allowed_roots: &[PathBuf]) -> Result<()> {
        if !path.is_absolute() {
            return Err(Error::Refused("path must be absolute".into()));
        }
        if path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err(Error::Refused("path must not contain . or ..".into()));
        }
        let md = fs::symlink_metadata(path)
            .map_err(|_| Error::Refused(format!("{} does not exist", path.display())))?;
        if md.file_type().is_symlink() {
            return Err(Error::Refused("links and junctions are never moved".into()));
        }
        let key = path_key(path);
        if key_is_within(&key, &path_key(&self.root)) || key == path_key(&self.root) {
            return Err(Error::Refused(
                "that is inside the holding area already".into(),
            ));
        }
        if !allowed_roots
            .iter()
            .any(|r| key_is_within(&key, &path_key(r)))
        {
            return Err(Error::Refused(
                "only items inside the scanned folders (AppData, ProgramData, game data folders) can be moved".into(),
            ));
        }
        Ok(())
    }

    /// Move `path` into the holding area. The caller is responsible for having
    /// asked the user; this function is the only way Begone moves anything.
    pub fn put(
        &self,
        path: &Path,
        allowed_roots: &[PathBuf],
        reason: &str,
        now: i64,
    ) -> Result<Entry> {
        self.check_movable(path, allowed_roots)?;
        let mut entries = self.entries()?;
        let id = format!("{}-{}", now, &path_id(path)[..6]);
        let leaf = path
            .file_name()
            .ok_or_else(|| Error::Refused("path has no name".into()))?;
        let slot = self.root.join("items").join(&id);
        fs::create_dir_all(&slot)?;
        let stored = slot.join(leaf);
        let size = tree_size(path);
        if let Err(e) = move_tree(path, &stored) {
            let _ = fs::remove_dir(&slot);
            return Err(e.into());
        }
        let entry = Entry {
            id,
            original: path.to_path_buf(),
            stored,
            size_bytes: size,
            moved_at: now,
            reason: reason.to_string(),
        };
        entries.push(entry.clone());
        self.save(&entries)?;
        Ok(entry)
    }

    /// Put a held item back where it came from.
    pub fn restore(&self, id: &str) -> Result<Entry> {
        let mut entries = self.entries()?;
        let pos = entries
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| Error::UnknownId(id.into()))?;
        let entry = entries[pos].clone();
        if fs::symlink_metadata(&entry.original).is_ok() {
            return Err(Error::OriginalOccupied(entry.original));
        }
        if let Some(parent) = entry.original.parent() {
            fs::create_dir_all(parent)?;
        }
        move_tree(&entry.stored, &entry.original)?;
        if let Some(slot) = entry.stored.parent() {
            let _ = fs::remove_dir(slot);
        }
        entries.remove(pos);
        self.save(&entries)?;
        Ok(entry)
    }

    /// Delete a held item for good, freeing its space. Only ever removes the
    /// item's own slot inside the holding area; there is no undo.
    pub fn discard(&self, id: &str) -> Result<Entry> {
        let mut entries = self.entries()?;
        let pos = entries
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| Error::UnknownId(id.into()))?;
        let entry = entries[pos].clone();
        let items = self.root.join("items");
        let slot = entry
            .stored
            .parent()
            .filter(|s| s.parent() == Some(items.as_path()))
            .ok_or_else(|| Error::Refused("held item is not in the holding area".into()))?;
        if fs::symlink_metadata(slot).is_ok() {
            if fs::symlink_metadata(slot)?.file_type().is_symlink() {
                return Err(Error::Refused(
                    "links and junctions are never deleted".into(),
                ));
            }
            fs::remove_dir_all(slot)?;
        }
        entries.remove(pos);
        self.save(&entries)?;
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_come_back_from_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let orig = dir.path().join("orig");
        let copy = dir.path().join("copy");
        fs::create_dir_all(orig.join("sub")).unwrap();
        fs::write(orig.join("a.txt"), b"a").unwrap();
        fs::write(orig.join("sub/b.txt"), b"bb").unwrap();
        copy_tree(&orig, &copy).unwrap();
        // A delete that stopped half way.
        fs::remove_file(orig.join("sub/b.txt")).unwrap();
        put_back_missing(&copy, &orig).unwrap();
        assert_eq!(fs::read(orig.join("sub/b.txt")).unwrap(), b"bb");
        assert_eq!(fs::read(orig.join("a.txt")).unwrap(), b"a");
    }

    #[test]
    fn put_and_restore_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let scan_root = d.path().join("AppData");
        let target = scan_root.join("OldGame");
        fs::create_dir_all(target.join("sub")).unwrap();
        fs::write(target.join("sub/a.bin"), b"hello").unwrap();
        let q = Quarantine::open(d.path().join("hold")).unwrap();

        let e = q
            .put(
                &target,
                std::slice::from_ref(&scan_root),
                "leftover",
                1_700_000_000,
            )
            .unwrap();
        assert!(!target.exists());
        assert!(e.stored.join("sub/a.bin").exists());
        assert_eq!(e.size_bytes, 5);
        assert_eq!(q.entries().unwrap().len(), 1);

        let back = q.restore(&e.id).unwrap();
        assert_eq!(back.original, target);
        assert_eq!(fs::read(target.join("sub/a.bin")).unwrap(), b"hello");
        assert!(q.entries().unwrap().is_empty());
    }

    #[test]
    fn discard_deletes_only_the_held_slot() {
        let d = tempfile::tempdir().unwrap();
        let scan_root = d.path().join("AppData");
        let target = scan_root.join("OldCache");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("a.bin"), b"12345").unwrap();
        fs::write(scan_root.join("keep.txt"), b"keep").unwrap();
        let q = Quarantine::open(d.path().join("hold")).unwrap();
        let e = q
            .put(
                &target,
                std::slice::from_ref(&scan_root),
                "cache",
                1_700_000_000,
            )
            .unwrap();

        let gone = q.discard(&e.id).unwrap();
        assert_eq!(gone.id, e.id);
        assert!(!e.stored.exists());
        assert!(!e.stored.parent().unwrap().exists());
        assert!(d.path().join("hold/items").exists());
        assert!(scan_root.join("keep.txt").exists());
        assert!(q.entries().unwrap().is_empty());
        assert!(matches!(q.discard(&e.id), Err(Error::UnknownId(_))));
    }

    #[test]
    fn refuses_unsafe_paths() {
        let d = tempfile::tempdir().unwrap();
        let scan_root = d.path().join("AppData");
        fs::create_dir_all(scan_root.join("x")).unwrap();
        fs::create_dir_all(d.path().join("Elsewhere")).unwrap();
        let q = Quarantine::open(d.path().join("hold")).unwrap();
        let roots = [scan_root.clone()];
        // The root itself, things outside roots, relative and dotted paths.
        assert!(matches!(
            q.check_movable(&scan_root, &roots),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            q.check_movable(&d.path().join("Elsewhere"), &roots),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            q.check_movable(Path::new("AppData/x"), &roots),
            Err(Error::Refused(_))
        ));
        assert!(matches!(
            q.check_movable(&scan_root.join("x/../x"), &roots),
            Err(Error::Refused(_))
        ));
        assert!(q.check_movable(&scan_root.join("x"), &roots).is_ok());
    }

    #[test]
    fn restore_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let scan_root = d.path().join("AppData");
        let target = scan_root.join("Cache");
        fs::create_dir_all(&target).unwrap();
        let q = Quarantine::open(d.path().join("hold")).unwrap();
        let e = q
            .put(&target, std::slice::from_ref(&scan_root), "cache", 1)
            .unwrap();
        fs::create_dir_all(&target).unwrap(); // the app recreated it
        assert!(matches!(q.restore(&e.id), Err(Error::OriginalOccupied(_))));
        assert_eq!(q.entries().unwrap().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links() {
        let d = tempfile::tempdir().unwrap();
        let scan_root = d.path().join("AppData");
        fs::create_dir_all(scan_root.join("real")).unwrap();
        std::os::unix::fs::symlink(scan_root.join("real"), scan_root.join("link")).unwrap();
        let q = Quarantine::open(d.path().join("hold")).unwrap();
        assert!(matches!(
            q.check_movable(&scan_root.join("link"), &[scan_root]),
            Err(Error::Refused(_))
        ));
    }
}
