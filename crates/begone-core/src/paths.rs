//! Case-insensitive, separator-insensitive path helpers (Windows semantics).

use std::path::Path;

/// Lower-case, backslash-separated key without a trailing separator.
pub fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    s.trim_end_matches('\\').to_string()
}

/// True when `child` is strictly inside `parent`.
pub fn is_within(child: &Path, parent: &Path) -> bool {
    key_is_within(&path_key(child), &path_key(parent))
}

pub fn key_is_within(child: &str, parent: &str) -> bool {
    !parent.is_empty()
        && child.len() > parent.len()
        && child.starts_with(parent)
        && child.as_bytes()[parent.len()] == b'\\'
}

pub fn key_is_same_or_within(child: &str, parent: &str) -> bool {
    child == parent || key_is_within(child, parent)
}

/// Lower-case final component.
pub fn file_name_lower(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Final component of a Windows-style path string (works on any host OS).
pub fn win_file_name(s: &str) -> &str {
    s.rsplit(['\\', '/']).next().unwrap_or(s)
}

/// File stem: name without its last extension.
pub fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn within_is_case_and_separator_insensitive() {
        let parent = PathBuf::from("C:\\Program Files\\Foo");
        assert!(is_within(
            &PathBuf::from("c:/program files/foo/bar"),
            &parent
        ));
        assert!(!is_within(
            &PathBuf::from("C:\\Program Files\\FooBar"),
            &parent
        ));
        assert!(!is_within(&parent, &parent));
    }

    #[test]
    fn names() {
        assert_eq!(win_file_name("C:\\a\\Game.EXE"), "Game.EXE");
        assert_eq!(stem("game.exe"), "game");
        assert_eq!(stem(".hidden"), ".hidden");
    }
}
