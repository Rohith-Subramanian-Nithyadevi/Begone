//! Passing what was typed on to a web search or an AI site.
//!
//! Off until turned on in Settings. Begone sends nothing itself: on Enter it
//! opens the chosen site's address, with the text in it, in the browser.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Web {
    /// Show "Search the web" under the results.
    pub search_on: bool,
    /// One of `ENGINES`, or "custom".
    pub search: String,
    pub search_url: String,
    /// Show "Ask ..." under the results.
    pub ai_on: bool,
    /// One of `AIS`, or "custom".
    pub ai: String,
    pub ai_url: String,
}

impl Default for Web {
    fn default() -> Self {
        Web {
            search_on: false,
            search: "google".into(),
            search_url: String::new(),
            ai_on: false,
            ai: "chatgpt".into(),
            ai_url: String::new(),
        }
    }
}

/// id, address up to the text.
const ENGINES: &[(&str, &str)] = &[
    ("google", "https://www.google.com/search?q="),
    ("bing", "https://www.bing.com/search?q="),
    ("duckduckgo", "https://duckduckgo.com/?q="),
    ("brave", "https://search.brave.com/search?q="),
    ("ecosia", "https://www.ecosia.org/search?q="),
    ("youtube", "https://www.youtube.com/results?search_query="),
];
const AIS: &[(&str, &str)] = &[
    ("chatgpt", "https://chatgpt.com/?q="),
    ("claude", "https://claude.ai/new?q="),
    ("perplexity", "https://www.perplexity.ai/search?q="),
    ("copilot", "https://copilot.microsoft.com/?q="),
    // Gemini takes no text in its address; the window copies it instead.
    ("gemini", "https://gemini.google.com/app"),
];

/// Longest text passed on, so the address stays one that browsers accept.
const LONGEST: usize = 1500;

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Is this an address of the user's own that Begone may open? A web address
/// over https, or a page on this PC, with %s where the text goes.
pub fn check_custom(url: &str) -> Result<(), String> {
    let url = url.trim();
    let local = ["http://localhost", "http://127.0.0.1"].iter().any(|p| {
        url.strip_prefix(p)
            .is_some_and(|rest| rest.starts_with([':', '/']))
    });
    if !url.starts_with("https://") && !local {
        return Err(
            "The address must start with https:// (or http://localhost for one on this PC).".into(),
        );
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    {
        return Err("The address can't contain spaces or quotes.".into());
    }
    let host = url
        .split("://")
        .nth(1)
        .and_then(|r| r.split(['/', '?', '#']).next());
    if host.is_none_or(|h| h.is_empty() || h.contains('%') || h.contains('@')) {
        return Err("That address has no site name Begone can read.".into());
    }
    if !url.contains("%s") {
        return Err("Put %s in the address where your text should go.".into());
    }
    Ok(())
}

/// The address to open for `text`.
pub fn address(web: &Web, ai: bool, text: &str) -> Result<String, String> {
    let (on, pick, own, list) = if ai {
        (web.ai_on, &web.ai, &web.ai_url, AIS)
    } else {
        (web.search_on, &web.search, &web.search_url, ENGINES)
    };
    if !on {
        return Err("Turn this on in Settings first.".into());
    }
    let text: String = text.trim().chars().take(LONGEST).collect();
    if text.is_empty() {
        return Err("Type something first.".into());
    }
    if pick == "custom" {
        check_custom(own)?;
        return Ok(own.trim().replace("%s", &encode(&text)));
    }
    let (id, base) = list
        .iter()
        .find(|(id, _)| id == pick)
        .ok_or("Pick a site in Settings first.")?;
    Ok(if *id == "gemini" {
        (*base).to_string()
    } else {
        format!("{base}{}", encode(&text))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_opens_until_it_is_turned_on() {
        assert!(address(&Web::default(), false, "x").is_err());
        assert!(address(&Web::default(), true, "x").is_err());
    }

    #[test]
    fn text_is_encoded_into_the_address() {
        let mut w = Web {
            search_on: true,
            ai_on: true,
            ..Default::default()
        };
        assert_eq!(
            address(&w, false, " best pasta & caf\u{e9} ").unwrap(),
            "https://www.google.com/search?q=best%20pasta%20%26%20caf%C3%A9"
        );
        assert_eq!(
            address(&w, true, "hi").unwrap(),
            "https://chatgpt.com/?q=hi"
        );
        w.ai = "gemini".into();
        assert_eq!(
            address(&w, true, "hi").unwrap(),
            "https://gemini.google.com/app"
        );
        w.ai = "custom".into();
        w.ai_url = "http://localhost:8080/?q=%s".into();
        assert_eq!(
            address(&w, true, "a b").unwrap(),
            "http://localhost:8080/?q=a%20b"
        );
        assert!(address(&w, true, "  ").is_err());
    }

    #[test]
    fn own_addresses_must_be_safe_ones() {
        assert!(check_custom("https://example.com/?q=%s").is_ok());
        for bad in [
            "http://example.com/?q=%s",
            "http://localhost.evil.com/?q=%s",
            "file:///C:/x?%s",
            "https://example.com/",
            "https://%s.example.com/",
            "https://a@b.com/%s",
            "https://x.com/ %s",
        ] {
            assert!(check_custom(bad).is_err(), "{bad}");
        }
    }
}
