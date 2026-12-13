//! Turning app names, publishers and folder names into comparable forms.
//!
//! "Ubisoft Entertainment S.A." / "UbisoftConnect" / "Ubisoft Game Launcher"
//! all need to meet somewhere. We produce:
//! * `tokens`: lower-case words, split on punctuation and camelCase.
//! * `compact`: the meaningful tokens glued together ("7-Zip 23.01 (x64)" -> "7zip").

/// Legal suffixes and filler that never identify a product.
const LEGAL: &[&str] = &[
    "inc",
    "ltd",
    "llc",
    "corp",
    "corporation",
    "co",
    "company",
    "gmbh",
    "ag",
    "sa",
    "s",
    "a",
    "srl",
    "bv",
    "limited",
    "pty",
    "plc",
    "the",
    "ab",
    "oy",
    "kk",
    "nv",
    "sas",
    "spa",
    "sro",
    "pte",
    "pvt",
    "lp",
    "llp",
];

/// Architecture and bitness markers.
const NOISE: &[&str] = &[
    "x64", "x86", "64bit", "32bit", "amd64", "arm64", "win64", "win32", "bit", "64", "32",
];

fn is_filler(t: &str) -> bool {
    LEGAL.contains(&t) || NOISE.contains(&t)
}

/// "v1.2.3", "23.01", "2.0" look like versions; "4" (as in "Battlefield 4") does not.
fn looks_like_version(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric());
    let w = w.strip_prefix(['v', 'V']).unwrap_or(w);
    w.starts_with(|c: char| c.is_ascii_digit())
        && w.contains('.')
        && w.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
}

/// Drop bracketed parts and version-looking words.
pub fn strip_versions(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace()
        .filter(|w| !looks_like_version(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lower-case word tokens, split on non-alphanumerics and lowerUpper boundaries.
pub fn raw_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if let Some(p) = prev {
                if p.is_lowercase() && c.is_uppercase() && !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            cur.extend(c.to_lowercase());
            prev = Some(c);
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev = None;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Meaningful tokens: versions, brackets, legal suffixes and bitness removed.
pub fn tokens(s: &str) -> Vec<String> {
    raw_tokens(&strip_versions(s))
        .into_iter()
        .filter(|t| !is_filler(t))
        .collect()
}

/// Meaningful tokens joined with nothing in between.
pub fn compact(s: &str) -> String {
    let t = tokens(s);
    if t.is_empty() {
        // Keep something for names made only of filler, e.g. "64".
        raw_tokens(s).concat()
    } else {
        t.concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_brackets_go() {
        assert_eq!(compact("7-Zip 23.01 (x64)"), "7zip");
        assert_eq!(compact("Python 3.12.1 (64-bit)"), "python");
        assert_eq!(compact("Battlefield 4"), "battlefield4");
        assert_eq!(compact("Mozilla Firefox (x64 en-US)"), "mozillafirefox");
    }

    #[test]
    fn camel_case_and_legal_suffixes() {
        assert_eq!(
            tokens("GeForceExperience"),
            vec!["ge", "force", "experience"]
        );
        assert_eq!(compact("Valve Corporation"), "valve");
        assert_eq!(
            compact("Ubisoft Entertainment S.A."),
            "ubisoftentertainment"
        );
        assert_eq!(compact("NVIDIA"), "nvidia");
        assert_eq!(compact("obs-studio"), "obsstudio");
    }
}
