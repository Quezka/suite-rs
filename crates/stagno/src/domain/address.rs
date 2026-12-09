//! what user typed in address bar -> where to go (= python `stagno/core/address.py`)

use std::sync::LazyLock;

use regex::Regex;

pub const HOME: &str = "duck://stagno/";

#[derive(Clone, Debug, PartialEq)]
pub enum Address {
    Duck(String),
    Internal(String),
    Blocked(String),
    Invalid,
}

static PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(/[^\s#]*)?$").unwrap());
static SHORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,38}[a-z0-9])?$").unwrap());
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,38}[a-z0-9])?\.duck$").unwrap());

pub fn valid_name(name: &str) -> bool {
    NAME.is_match(name)
}

/// python `quote(path, safe="/?&=%:@+,;~-_.!*'()")`
fn quote(s: &str) -> String {
    const SAFE: &str = "/?&=%:@+,;~-_.!*'()";
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || SAFE.as_bytes().contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn parse(text: &str) -> Address {
    let text = text.trim();
    if text.is_empty() {
        return Address::Invalid;
    }
    let low = text.to_lowercase();
    if ["http://", "https://", "ftp://", "file://"].iter().any(|p| low.starts_with(p)) {
        return Address::Blocked(text.into());
    }
    let rest = if low.starts_with("duck://") { &text[7..] } else { text };
    let (host, path) = match rest.find('/') {
        Some(i) => (rest[..i].to_lowercase(), rest[i..].to_string()),
        None => (rest.to_lowercase(), String::new()),
    };
    if !PATH.is_match(&path) {
        return Address::Invalid;
    }
    let path = quote(if path.is_empty() { "/" } else { &path });
    if host == "stagno" {
        return Address::Internal(format!("duck://stagno{path}"));
    }
    let host = if SHORT.is_match(&host) { format!("{host}.duck") } else { host };
    if !valid_name(&host) {
        return Address::Invalid;
    }
    Address::Duck(format!("duck://{host}{path}"))
}

/// "duck://name.duck/path" | "name.duck/path" -> (name, path)
pub fn parse_url(url: &str) -> Option<(String, String)> {
    let re = Regex::new(r"^(?:duck://)?([^/?#]+)(/[^#]*)?").unwrap();
    let c = re.captures(url.trim())?;
    Some((c[1].to_lowercase(), c.get(2).map_or("/".into(), |m| m.as_str().to_string())))
}
