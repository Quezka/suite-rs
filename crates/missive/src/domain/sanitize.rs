//! html mail -> safe (= python `domain/sanitize.py`): allow-list, no scripts, no remote content, real link targets
//! tokenizer ~ python `html.parser.HTMLParser(convert_charrefs=True)` for mail-shaped input

use std::collections::{BTreeSet, HashMap};
use std::net::IpAddr;
use std::sync::LazyLock;

use regex::Regex;

pub const MAX_REMOTE_IMAGES: usize = 40;

const ALLOWED: &[&str] = &["a", "b", "i", "u", "em", "strong", "p", "br", "hr", "ul", "ol", "li", "blockquote", "pre", "code", "h1", "h2", "h3", "h4", "h5", "h6",
                           "table", "thead", "tbody", "tr", "td", "th", "span", "div", "img", "sub", "sup", "s", "small", "center", "font", "tfoot", "caption",
                           "big", "strike", "del", "ins", "dl", "dt", "dd", "abbr", "cite", "address", "kbd", "samp", "tt", "var", "q"];
const AS_DIV: &[&str] = &["section", "article", "header", "footer", "main", "aside", "nav", "figure", "figcaption", "details", "summary"];
pub const DROP_WITH_CONTENT: &[&str] = &["script", "style", "head", "title", "iframe", "object", "embed", "form", "noscript", "svg", "math", "template"];
const VOID: &[&str] = &["br", "hr", "img"];
const SAFE_SCHEMES: &[&str] = &["http://", "https://", "mailto:"];
const LOCAL_SUFFIXES: &[&str] = &[".local", ".lan", ".internal", ".home.arpa", ".localdomain", ".intranet", ".corp"];

static EMBEDDED_IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^data:image/(png|jpeg|gif|webp|bmp);base64,[A-Za-z0-9+/=\s]+$").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{1,4}(px|%)?$").unwrap());
static COLOUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(#[0-9a-f]{3,8}|[a-z]{3,24}|rgba?\([\d\s,.%]+\))$").unwrap());
static CSS_LENGTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(-?[\d.]+(px|pt|em|rem|%)?|auto)(\s+(-?[\d.]+(px|pt|em|rem|%)?|auto)){0,3}$").unwrap());
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(display\s*:\s*none|visibility\s*:\s*hidden|max-height\s*:\s*0|font-size\s*:\s*0(px)?\s*(;|$)|opacity\s*:\s*0(\.0+)?\s*(;|$)|mso-hide\s*:\s*all)").unwrap()
});
static CSS_WORDS: LazyLock<HashMap<&'static str, Regex>> = LazyLock::new(|| {
    [("font-weight", r"(normal|bold|bolder|lighter|\d{3})"), ("font-style", r"(normal|italic|oblique)"), ("text-align", r"(left|right|center|justify)"),
     ("vertical-align", r"(top|middle|bottom|baseline|sub|super)"), ("text-decoration", r"(none|underline|line-through|overline)"),
     ("white-space", r"(normal|nowrap|pre|pre-wrap)"), ("font-family", r#"[\w\s,'"-]{1,120}"#), ("border-collapse", r"(collapse|separate)")]
        .into_iter().map(|(k, v)| (k, Regex::new(&format!("(?i)^(?:{v})$")).unwrap())).collect()
});
const CSS_COLOUR: &[&str] = &["color", "background-color", "border-color"];
const CSS_SIZE: &[&str] = &["font-size", "line-height", "width", "height", "margin", "margin-top", "margin-bottom", "margin-left", "margin-right", "padding",
                            "padding-top", "padding-bottom", "padding-left", "padding-right"];

fn attributes_of(tag: &str) -> &'static [&'static str] {
    match tag {
        "table" => &["align", "bgcolor", "border", "cellpadding", "cellspacing", "width"],
        "td" | "th" => &["align", "bgcolor", "colspan", "height", "rowspan", "valign", "width"],
        "tr" | "thead" | "tbody" | "tfoot" => &["align", "bgcolor", "valign"],
        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => &["align"],
        "img" => &["align", "height", "width"],
        "font" => &["color", "size"],
        "hr" => &["align", "width"],
        _ => &[],
    }
}

// ---- tokenizer ----

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Start(String, Vec<(String, Option<String>)>),
    End(String),
    Data(String),
}

fn entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&", "lt" => "<", "gt" => ">", "quot" => "\"", "apos" => "'", "nbsp" => "\u{a0}", "copy" => "©", "reg" => "®", "trade" => "™",
        "hellip" => "…", "mdash" => "—", "ndash" => "–", "laquo" => "«", "raquo" => "»", "lsquo" => "‘", "rsquo" => "’", "ldquo" => "“", "rdquo" => "”",
        "bull" => "•", "middot" => "·", "euro" => "€", "pound" => "£", "yen" => "¥", "cent" => "¢", "deg" => "°", "times" => "×", "divide" => "÷",
        "agrave" => "à", "egrave" => "è", "eacute" => "é", "igrave" => "ì", "ograve" => "ò", "ugrave" => "ù", "Agrave" => "À", "Egrave" => "È",
        "Eacute" => "É", "zwnj" => "\u{200c}", "zwj" => "\u{200d}", "shy" => "\u{ad}", "ensp" => "\u{2002}", "emsp" => "\u{2003}", "thinsp" => "\u{2009}",
        "iexcl" => "¡", "iquest" => "¿", "sect" => "§", "para" => "¶", "plusmn" => "±", "frac12" => "½", "rarr" => "→", "larr" => "←", "uuml" => "ü",
        "ouml" => "ö", "auml" => "ä", "szlig" => "ß", "ccedil" => "ç", "ntilde" => "ñ",
        _ => return None,
    })
}

/// `&amp;` `&#39;` `&#x27;` -> text (= python `html.unescape` for these)
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest[1..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '#')).map(|e| e + 1).unwrap_or(rest.len());
        let name = &rest[1..end];
        let semi = rest[end..].starts_with(';');
        let decoded = if let Some(num) = name.strip_prefix('#') {
            let v = if let Some(h) = num.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok() } else { num.parse::<u32>().ok() };
            v.map(|v| match v {
                0 => '\u{fffd}',
                0x80..=0x9f => windows_1252(v),
                _ => char::from_u32(v).unwrap_or('\u{fffd}'),
            }.to_string())
        } else if semi {
            entity(name).map(str::to_string)
        } else {
            // legacy names w/o ';' (python accepts a few)
            ["amp", "lt", "gt", "quot", "nbsp", "copy", "reg"].iter().find(|n| name.starts_with(**n)).map(|n| {
                let e = entity(n).unwrap().to_string();
                return format!("{e}{}", &name[n.len()..]);
            })
        };
        match decoded {
            Some(d) => {
                out.push_str(&d);
                rest = &rest[end + usize::from(semi)..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn windows_1252(v: u32) -> char {
    const T: [u32; 32] = [0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019,
                          0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178];
    char::from_u32(T[(v - 0x80) as usize]).unwrap_or('\u{fffd}')
}

/// `& < > " '` escaped (= python `html.escape(s, quote=True)`)
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

fn parse_attrs(s: &str) -> Vec<(String, Option<String>)> {
    let b: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, Vec::new());
    while i < b.len() {
        while i < b.len() && (b[i].is_whitespace() || b[i] == '/') {
            i += 1;
        }
        let start = i;
        while i < b.len() && !b[i].is_whitespace() && b[i] != '=' && b[i] != '/' && b[i] != '>' {
            i += 1;
        }
        if i == start {
            i += 1;
            continue;
        }
        let name: String = b[start..i].iter().collect::<String>().to_lowercase();
        let mut j = i;
        while j < b.len() && b[j].is_whitespace() {
            j += 1;
        }
        if j < b.len() && b[j] == '=' {
            j += 1;
            while j < b.len() && b[j].is_whitespace() {
                j += 1;
            }
            let value: String;
            if j < b.len() && (b[j] == '"' || b[j] == '\'') {
                let q = b[j];
                let vs = j + 1;
                let mut k = vs;
                while k < b.len() && b[k] != q {
                    k += 1;
                }
                value = b[vs..k.min(b.len())].iter().collect();
                i = (k + 1).min(b.len());
            } else {
                let vs = j;
                let mut k = vs;
                while k < b.len() && !b[k].is_whitespace() && b[k] != '>' {
                    k += 1;
                }
                value = b[vs..k].iter().collect();
                i = k;
            }
            out.push((name, Some(unescape(&value))));
        } else {
            out.push((name, None));
        }
    }
    out
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let lower = hay.to_ascii_lowercase();
    lower.find(needle)
}

/// html -> tokens ; `<x/>` -> start + end (python default `handle_startendtag`)
pub fn tokens(src: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut data = String::new();
    let mut rest = src;
    let flush = |data: &mut String, out: &mut Vec<Token>| {
        if !data.is_empty() {
            out.push(Token::Data(unescape(data)));
            data.clear();
        }
    };
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            data.push_str(rest);
            break;
        };
        data.push_str(&rest[..i]);
        rest = &rest[i..];
        let next = rest[1..].chars().next();
        match next {
            Some('!') => {
                flush(&mut data, &mut out);
                if rest.starts_with("<!--") {
                    rest = rest[4..].find("-->").map_or("", |e| &rest[4 + e + 3..]);
                } else {
                    rest = rest.find('>').map_or("", |e| &rest[e + 1..]);
                }
            }
            Some('?') => {
                flush(&mut data, &mut out);
                rest = rest.find('>').map_or("", |e| &rest[e + 1..]);
            }
            Some('/') => {
                let after = &rest[2..];
                if after.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                    flush(&mut data, &mut out);
                    let end = after.find('>').unwrap_or(after.len());
                    let name: String = after[..end].split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_lowercase();
                    out.push(Token::End(name));
                    rest = if end < after.len() { &after[end + 1..] } else { "" };
                } else if after.starts_with('>') {
                    rest = &after[1..];
                } else {
                    flush(&mut data, &mut out);
                    rest = after.find('>').map_or("", |e| &after[e + 1..]);
                }
            }
            Some(c) if c.is_ascii_alphabetic() => {
                flush(&mut data, &mut out);
                let body = &rest[1..];
                // '>' outside quotes ends tag
                let (mut q, mut end) = (None, body.len());
                for (k, ch) in body.char_indices() {
                    match (q, ch) {
                        (None, '"') | (None, '\'') => q = Some(ch),
                        (Some(x), y) if x == y => q = None,
                        (None, '>') => {
                            end = k;
                            break;
                        }
                        _ => {}
                    }
                }
                if end == body.len() {
                    // unclosed tag at end: python keeps it as text
                    data.push_str(rest);
                    break;
                }
                let inner = &body[..end];
                let name_end = inner.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(inner.len());
                let name = inner[..name_end].to_lowercase();
                let self_closing = inner.trim_end().ends_with('/');
                out.push(Token::Start(name.clone(), parse_attrs(&inner[name_end..])));
                rest = &body[end + 1..];
                if self_closing {
                    out.push(Token::End(name));
                } else if name == "script" || name == "style" {
                    let close = find_ci(rest, &format!("</{name}")).unwrap_or(rest.len());
                    if close > 0 {
                        out.push(Token::Data(rest[..close].to_string()));
                    }
                    rest = &rest[close..];
                }
            }
            _ => {
                data.push('<');
                rest = &rest[1..];
            }
        }
    }
    flush(&mut data, &mut out);
    out
}

// ---- rules ----

struct Url {
    scheme: String,
    host: String,
    userinfo: bool,
}

fn split_url(url: &str) -> Url {
    let (scheme, rest) = match url.find(':') {
        Some(i) if url[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) && i > 0 => (url[..i].to_lowercase(), &url[i + 1..]),
        _ => (String::new(), url),
    };
    let Some(after) = rest.strip_prefix("//") else { return Url { scheme, host: String::new(), userinfo: false } };
    let netloc = &after[..after.find(['/', '?', '#']).unwrap_or(after.len())];
    let (userinfo, hostport) = match netloc.rfind('@') {
        Some(i) => (true, &netloc[i + 1..]),
        None => (false, netloc),
    };
    let host = if let Some(h) = hostport.strip_prefix('[') { h.split(']').next().unwrap_or("") } else { hostport.split(':').next().unwrap_or("") };
    Url { scheme, host: host.to_lowercase(), userinfo }
}

fn is_global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_broadcast() || v.is_documentation() || v.is_unspecified() || o[0] == 0
              || (o[0] == 100 && (64..128).contains(&o[1])) || (o[0] == 192 && o[1] == 0 && o[2] == 0) || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
              || o[0] >= 240 || v.is_multicast())
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            if let Some(v4) = v.to_ipv4_mapped() {
                return is_global(IpAddr::V4(v4));
            }
            !(v.is_loopback() || v.is_unspecified() || v.is_multicast() || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80
              || (s[0] == 0x2001 && s[1] == 0x0db8) || (s[0] == 0x2001 && s[1] < 0x200) || s[0] == 0x0100)
        }
    }
}

/// picture may be fetched from here? only public internet, never user's own network
pub fn remote_image_allowed(url: &str) -> bool {
    let u = split_url(url.trim());
    let host = u.host.trim_end_matches('.').to_string();
    if (u.scheme != "http" && u.scheme != "https") || host.is_empty() || u.userinfo {
        return false;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => is_global(ip),
        Err(_) => host.contains('.') && host != "localhost" && !LOCAL_SUFFIXES.iter().any(|s| host.ends_with(s)),
    }
}

/// small list of css properties ; values that can't fetch | run
pub fn clean_style(style: &str) -> String {
    let mut kept = Vec::new();
    for decl in style.split(';') {
        let (name, value) = decl.split_once(':').unwrap_or((decl, ""));
        let mut name = name.trim().to_lowercase();
        let value = value.replace("!important", "").trim().to_string();
        if value.is_empty() {
            continue;
        }
        if name == "background" {
            name = "background-color".into();
        }
        let good = if CSS_COLOUR.contains(&name.as_str()) {
            COLOUR.is_match(&value)
        } else if CSS_SIZE.contains(&name.as_str()) {
            CSS_LENGTH.is_match(&value)
        } else if let Some(re) = CSS_WORDS.get(name.as_str()) {
            re.is_match(&value)
        } else {
            false
        };
        if good {
            kept.push(format!("{name}: {value}"));
        }
    }
    kept.join("; ")
}

fn clean_attribute(name: &str, value: &str) -> bool {
    let value = value.trim();
    match name {
        "align" => ["left", "right", "center", "justify"].contains(&value.to_lowercase().as_str()),
        "valign" => ["top", "middle", "bottom", "baseline"].contains(&value.to_lowercase().as_str()),
        "bgcolor" | "color" => COLOUR.is_match(value),
        "colspan" | "rowspan" | "border" | "cellpadding" | "cellspacing" | "size" => !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) && value.chars().count() <= 3,
        _ => NUMBER.is_match(value),
    }
}

fn look(tag: &str, attrs: &HashMap<String, Option<String>>) -> String {
    let get = |n: &str| attrs.get(n).cloned().flatten().unwrap_or_default();
    let mut out = String::new();
    let names: BTreeSet<&str> = attributes_of(tag).iter().copied().collect();
    for name in names {
        let v = get(name);
        if !v.is_empty() && clean_attribute(name, &v) {
            out.push_str(&format!(" {name}=\"{}\"", escape(v.trim())));
        }
    }
    let style = clean_style(&get("style"));
    if !style.is_empty() {
        out.push_str(&format!(" style=\"{}\"", escape(&style)));
    }
    out
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cleaned {
    pub html: String,
    pub blocked_images: usize,
    pub links: Vec<String>,
    pub images: Vec<String>,
}

/// one pass over html: safe html, remote pictures left out, link targets, pictures that may be fetched
pub fn clean_mail(source: &str, load_images: bool) -> Cleaned {
    let mut out: Vec<String> = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut skip = 0usize;
    let (mut blocked, mut links, mut images) = (0, Vec::new(), Vec::<String>::new());
    let mut hidden_tag: Option<String> = None;
    let mut hidden_depth = 0;
    let mut hidden_text: Vec<String> = Vec::new();
    for tok in tokens(source) {
        match tok {
            Token::Start(tag, attrs) => {
                if DROP_WITH_CONTENT.contains(&tag.as_str()) {
                    skip += 1;
                    continue;
                }
                if let Some(h) = &hidden_tag {
                    if *h == tag {
                        hidden_depth += 1;
                    }
                    continue;
                }
                let tag = if AS_DIV.contains(&tag.as_str()) { "div".to_string() } else { tag };
                if skip > 0 || !ALLOWED.contains(&tag.as_str()) {
                    continue;
                }
                let a: HashMap<String, Option<String>> = attrs.into_iter().collect();
                let get = |n: &str| a.get(n).cloned().flatten().unwrap_or_default();
                if !VOID.contains(&tag.as_str()) && HIDDEN.is_match(&get("style")) {
                    hidden_tag = Some(tag);
                    hidden_depth = 1;
                    continue;
                }
                if tag == "a" {
                    let href = get("href").trim().to_string();
                    if SAFE_SCHEMES.iter().any(|s| href.to_lowercase().starts_with(s)) {
                        links.push(href.clone());
                        out.push(format!("<a href=\"{}\" title=\"{}\"{}>", escape(&href), escape(&href), look("a", &a)));
                        open.push("a".into());
                    } else {
                        out.push("<span>".into());
                        open.push("span".into());
                    }
                    continue;
                }
                if tag == "img" {
                    let raw = get("src");
                    let src = if raw.to_lowercase().starts_with("data:") { raw.split_whitespace().collect::<Vec<_>>().join(" ") } else { raw.trim().to_string() };
                    let lower = src.to_lowercase();
                    let remote = lower.starts_with("http://") || lower.starts_with("https://");
                    let alt = get("alt").trim().to_string();
                    let allowed = remote && remote_image_allowed(&src);
                    if allowed {
                        images.push(src.clone());
                    }
                    if EMBEDDED_IMAGE.is_match(&src) || (load_images && allowed) {
                        out.push(format!("<img src=\"{}\" alt=\"{}\"{}>", escape(&src), escape(&alt), look("img", &a)));
                    } else {
                        if remote && !load_images {
                            blocked += 1;
                        }
                        out.push(format!("<i>[image{}]</i>", if alt.is_empty() { String::new() } else { format!(": {}", escape(&alt)) }));
                    }
                    continue;
                }
                out.push(format!("<{tag}{}>", look(&tag, &a)));
                if !VOID.contains(&tag.as_str()) {
                    open.push(tag);
                }
            }
            Token::End(tag) => {
                if DROP_WITH_CONTENT.contains(&tag.as_str()) {
                    skip = skip.saturating_sub(1);
                    continue;
                }
                let tag = if AS_DIV.contains(&tag.as_str()) { "div".to_string() } else { tag };
                if let Some(h) = &hidden_tag {
                    if *h == tag {
                        hidden_depth -= 1;
                        if hidden_depth == 0 {
                            hidden_tag = None;
                            hidden_text.clear();
                        }
                    }
                    continue;
                }
                if skip > 0 || !ALLOWED.contains(&tag.as_str()) || VOID.contains(&tag.as_str()) {
                    continue;
                }
                let wanted = if tag == "a" && !open.iter().any(|t| t == "a") { "span".to_string() } else { tag };
                if open.contains(&wanted) {
                    while let Some(top) = open.pop() {
                        out.push(format!("</{top}>"));
                        if top == wanted {
                            break;
                        }
                    }
                }
            }
            Token::Data(d) => {
                if skip == 0 {
                    if hidden_tag.is_none() { out.push(escape(&d)) } else { hidden_text.push(escape(&d)) }
                }
            }
        }
    }
    out.extend(hidden_text);
    while let Some(t) = open.pop() {
        out.push(format!("</{t}>"));
    }
    let mut unique = Vec::new();
    for i in images {
        if !unique.contains(&i) {
            unique.push(i);
        }
    }
    unique.truncate(MAX_REMOTE_IMAGES);
    Cleaned { html: out.concat(), blocked_images: blocked, links, images: unique }
}

/// plain text from html: snippets + search
pub fn text_of(source: &str) -> String {
    let mut parts = String::new();
    let mut skip = 0usize;
    for tok in tokens(source) {
        match tok {
            Token::Start(t, _) if DROP_WITH_CONTENT.contains(&t.as_str()) => skip += 1,
            Token::Start(t, _) if ["br", "p", "div", "li", "tr"].contains(&t.as_str()) => parts.push(' '),
            Token::End(t) if DROP_WITH_CONTENT.contains(&t.as_str()) => skip = skip.saturating_sub(1),
            Token::Data(d) if skip == 0 => parts.push_str(&d),
            _ => {}
        }
    }
    parts.split_whitespace().collect::<Vec<_>>().join(" ")
}
