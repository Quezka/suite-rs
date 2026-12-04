//! raw rfc 822 -> message parts (= python `imap_source.parse_headers` / `parse_body`)

use std::sync::LazyLock;

use base64::Engine;
use chrono::{Local, NaiveDateTime, TimeZone};
use mail_parser::{HeaderValue, MessageParser, MimeHeaders};
use regex::Regex;

use crate::domain::addresses::addresses;
use crate::domain::model::{Address, Message};
use crate::domain::sanitize::text_of;

const INLINE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp"];
const INLINE_EACH: usize = 1_500_000;
const INLINE_TOTAL: usize = 4_000_000;

static IDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^<>\s]+>").unwrap());
static CID_SRC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)src\s*=\s*["']?cid:([^"'\s>]+)"#).unwrap());
static CID_SUB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(src\s*=\s*["']?)cid:([^"'\s>]+)"#).unwrap());

fn ids(v: &str) -> Vec<String> {
    IDS.find_iter(v).map(|m| m.as_str().to_string()).collect()
}

fn raw_header(raw: &[u8], name: &str) -> String {
    // first occurrence, unfolded (= python `msg[name]`)
    let text = String::from_utf8_lossy(raw);
    let (mut out, mut current): (Option<String>, bool) = (None, false);
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let (true, Some(o)) = (current, out.as_mut()) {
                o.push(' ');
                o.push_str(line.trim());
            }
            continue;
        }
        current = false;
        if let Some((k, v)) = line.split_once(':') {
            if out.is_none() && k.trim().eq_ignore_ascii_case(name) {
                out = Some(v.trim().to_string());
                current = true;
            }
        }
    }
    out.unwrap_or_default()
}

fn decoded_addresses(msg: &mail_parser::Message, raw: &[u8], name: &str) -> Vec<Address> {
    let name_key = name;
    let parsed = match name {
        "From" => msg.from(),
        "To" => msg.to(),
        _ => msg.cc(),
    };
    match parsed {
        Some(list) => list.iter().filter_map(|a| a.address.as_ref().map(|e| {
                // python header policy drops comments: "a@b (Anna)" has no name
                let name = a.name.as_deref().unwrap_or("").trim().to_string();
                let comment = !name.is_empty() && raw_header(raw, name_key).contains(&format!("({name})"));
                Address { email: e.to_string(), name: if comment { String::new() } else { name } }
            }))
            .filter(|a| !a.email.is_empty()).collect(),
        None => addresses(&raw_header(raw, name)),
    }
}

/// python: aware -> local naive ; bad | none -> now
fn date_of(msg: &mail_parser::Message) -> NaiveDateTime {
    match msg.date() {
        Some(d) => Local.timestamp_opt(d.to_timestamp(), 0).single().map(|t| t.naive_local()).unwrap_or_else(|| Local::now().naive_local()),
        None => Local::now().naive_local(),
    }
}

fn header_text(v: &HeaderValue) -> String {
    match v {
        HeaderValue::Text(t) => t.to_string(),
        HeaderValue::TextList(l) => l.iter().map(|s| format!("<{s}>")).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

pub fn parse_headers(account_id: i64, folder: &str, uid: i64, flags: &str, raw: &[u8]) -> Message {
    let parsed = MessageParser::default().parse_headers(raw);
    let (subject, sender, sent, to, cc) = match &parsed {
        Some(msg) => {
            let from = decoded_addresses(msg, raw, "From");
            (msg.subject().unwrap_or("").trim().to_string(), from.into_iter().next().unwrap_or_else(|| Address::new("unknown", "")), date_of(msg),
             decoded_addresses(msg, raw, "To"), decoded_addresses(msg, raw, "Cc"))
        }
        None => (String::new(), Address::new("unknown", ""), Local::now().naive_local(), vec![], vec![]),
    };
    let mid = ids(&raw_header(raw, "Message-ID")).into_iter().next().or_else(|| parsed.as_ref().and_then(|m| m.message_id().map(|s| format!("<{s}>")))).unwrap_or_default();
    let irt = ids(&raw_header(raw, "In-Reply-To")).into_iter().next()
        .or_else(|| parsed.as_ref().map(|m| header_text(m.in_reply_to())).and_then(|s| ids(&s).into_iter().next())).unwrap_or_default();
    let refs = ids(&raw_header(raw, "References"));
    Message { account_id, folder: folder.into(), uid, subject, sender, sent, to, cc, message_id: mid, in_reply_to: irt, references: refs, snippet: String::new(),
              seen: flags.contains("\\Seen"), flagged: flags.contains("\\Flagged"), has_attachments: false, body_text: None, body_html: None, id: None }
}

/// pictures sent inside as `src="cid:..."` -> data: urls (nothing fetched => nothing tracks)
fn inline_images(msg: &mail_parser::Message, markup: &str) -> String {
    let wanted: Vec<String> = CID_SRC.captures_iter(markup).map(|c| c[1].to_lowercase()).collect();
    if wanted.is_empty() {
        return markup.to_string();
    }
    let mut found = std::collections::HashMap::new();
    let mut total = 0;
    for part in &msg.parts {
        let cid = part.content_id().unwrap_or("").trim().trim_matches(['<', '>']).to_lowercase();
        let Some(ct) = part.content_type() else { continue };
        let ctype = format!("{}/{}", ct.ctype(), ct.subtype().unwrap_or("")).to_lowercase();
        if !wanted.contains(&cid) || !INLINE_TYPES.contains(&ctype.as_str()) {
            continue;
        }
        let data = part.contents();
        if data.is_empty() || data.len() > INLINE_EACH || total + data.len() > INLINE_TOTAL {
            continue;
        }
        total += data.len();
        found.insert(cid, format!("data:{ctype};base64,{}", base64::engine::general_purpose::STANDARD.encode(data)));
    }
    CID_SUB.replace_all(markup, |c: &regex::Captures| {
        format!("{}{}", &c[1], found.get(&c[2].to_lowercase()).cloned().unwrap_or_else(|| format!("cid:{}", &c[2])))
    }).into_owned()
}

/// (text, html, has attachments) of whole message
pub fn parse_body(raw: &[u8]) -> (Option<String>, Option<String>, bool) {
    let Some(msg) = MessageParser::default().parse(raw) else { return (None, None, false) };
    let text = msg.text_bodies().find(|p| p.is_text() && !p.is_text_html()).and_then(|p| p.text_contents()).map(str::to_string);
    let html = msg.html_bodies().find(|p| p.is_text_html()).and_then(|p| p.text_contents()).map(|h| inline_images(&msg, h));
    let attachments = msg.attachment_count() > 0;
    let text = text.or_else(|| html.as_ref().map(|h| text_of(h)));
    (text, html, attachments)
}
