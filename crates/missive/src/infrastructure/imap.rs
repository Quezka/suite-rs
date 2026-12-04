//! real mailbox over imap/tls (= python `infrastructure/imap_source.py`)
//! reading = EXAMINE + BODY.PEEK only => looking never marks read, moves, deletes ; changes on own "write" conn, only on user request

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Instant, SystemTime};

use base64::Engine;
use regex::bytes::Regex;

use super::mime::{parse_body, parse_headers};
use super::tls::{connect, Conn};
use crate::application::errors::{AppError, AppResult};
use crate::application::ports::{MailSource, OAuthClient, PasswordStore};
use crate::domain::model::{Account, Folder, Message};

const HEADER_FIELDS: &str = "DATE FROM TO CC SUBJECT MESSAGE-ID IN-REPLY-TO REFERENCES";
const BODY_LIMIT: usize = 250_000;
const FULL_LIMIT: usize = 6_000_000;
/// first sync of a folder = newest only (gmail all mail = 10k+)
const FIRST_SYNC: usize = 300;
/// seconds a conn counts alive w/o NOOP
const TRUST_FOR: u64 = 30;

static LIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)^\* (?:LIST|XLIST) \((?P<flags>[^)]*)\)\s+(?P<delim>"[^"]*"|NIL)\s+(?P<name>.+?)\r?\n?$"#).unwrap());
static UID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"UID (\d+)").unwrap());
static FLAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"FLAGS \(([^)]*)\)").unwrap());
static LITERAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\d+)\}\r?\n$").unwrap());
static CID: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?i)src\s*=\s*["']?cid:"#).unwrap());

pub fn xoauth2(user: &str, token: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("user={user}\x01auth=Bearer {token}\x01\x01"))
}

pub fn role_of(flags: &str, name: &str) -> &'static str {
    for f in flags.to_lowercase().split_whitespace() {
        let r = match f {
            "\\inbox" => "inbox",
            "\\sent" => "sent",
            "\\drafts" => "drafts",
            "\\trash" => "trash",
            "\\junk" => "junk",
            "\\archive" | "\\all" => "archive",
            _ => continue,
        };
        return r;
    }
    if name.eq_ignore_ascii_case("INBOX") { "inbox" } else { "" }
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// one response: text (literals cut out) + literals in order
#[derive(Debug, Default)]
pub struct Resp {
    pub text: Vec<u8>,
    pub literals: Vec<Vec<u8>>,
}

pub struct Imap {
    conn: Conn,
    tag: u32,
    pub caps: Vec<String>,
    folder: Option<String>,
    used: SystemTime,
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

impl Imap {
    pub fn open(host: &str, port: u16) -> Result<Self, String> {
        let mut conn = Conn::new(connect(host, port).map_err(io)?);
        let greet = conn.line().map_err(io)?;
        if !greet.starts_with(b"* OK") && !greet.starts_with(b"* PREAUTH") {
            return Err(String::from_utf8_lossy(&greet).trim().to_string());
        }
        Ok(Imap { conn, tag: 0, caps: vec![], folder: None, used: SystemTime::now() })
    }

    fn read(&mut self) -> Result<Resp, String> {
        let mut r = Resp::default();
        loop {
            let line = self.conn.line().map_err(io)?;
            if let Some(c) = LITERAL.captures(&line) {
                let n: usize = std::str::from_utf8(&c[1]).unwrap_or("0").parse().unwrap_or(0);
                r.text.extend_from_slice(&line[..c.get(0).unwrap().start()]);
                r.text.extend_from_slice(format!("{{{}}}", r.literals.len()).as_bytes());
                r.literals.push(self.conn.exact(n).map_err(io)?);
                continue;
            }
            r.text.extend_from_slice(&line);
            return Ok(r);
        }
    }

    fn next_tag(&mut self) -> String {
        self.tag += 1;
        format!("M{}", self.tag)
    }

    /// untagged answers ; err = server's own words
    fn finish(&mut self, tag: &str) -> Result<Vec<Resp>, String> {
        let mut out = Vec::new();
        loop {
            let r = self.read()?;
            if r.text.starts_with(format!("{tag} ").as_bytes()) {
                let rest = String::from_utf8_lossy(&r.text[tag.len() + 1..]).trim().to_string();
                if rest.to_uppercase().starts_with("OK") {
                    return Ok(out);
                }
                let words = rest.splitn(2, ' ').nth(1).unwrap_or("").trim();
                let words = words.strip_prefix('[').and_then(|w| w.split_once(']')).map_or(words, |(_, after)| after.trim());
                return Err(if words.is_empty() { rest } else { words.to_string() });
            }
            if r.text.starts_with(b"+") {
                // unexpected continuation (failed sasl): empty answer
                self.conn.send(b"\r\n").map_err(io)?;
                continue;
            }
            out.push(r);
        }
    }

    pub fn command(&mut self, cmd: &str) -> Result<Vec<Resp>, String> {
        let tag = self.next_tag();
        self.conn.send(format!("{tag} {cmd}\r\n").as_bytes()).map_err(io)?;
        self.finish(&tag)
    }

    pub fn login(&mut self, user: &str, secret: &str) -> Result<(), String> {
        self.command(&format!("LOGIN {} {}", quoted(user), quoted(secret))).map(|_| ())?;
        self.capabilities()
    }

    pub fn xoauth2(&mut self, user: &str, token: &str) -> Result<(), String> {
        let tag = self.next_tag();
        self.conn.send(format!("{tag} AUTHENTICATE XOAUTH2 {}\r\n", xoauth2(user, token)).as_bytes()).map_err(io)?;
        self.finish(&tag).map(|_| ())?;
        self.capabilities()
    }

    fn capabilities(&mut self) -> Result<(), String> {
        let rs = self.command("CAPABILITY")?;
        self.caps = rs.iter().filter(|r| r.text.to_ascii_uppercase().starts_with(b"* CAPABILITY"))
            .flat_map(|r| String::from_utf8_lossy(&r.text[12..]).split_whitespace().map(|w| w.to_uppercase()).collect::<Vec<_>>()).collect();
        Ok(())
    }

    pub fn logout(&mut self) {
        let _ = self.command("LOGOUT");
    }

    pub fn list(&mut self) -> Result<Vec<(String, String)>, String> {
        let rs = self.command("LIST \"\" \"*\"")?;
        let mut out = Vec::new();
        for r in rs {
            let Some(c) = LIST.captures(&r.text) else { continue };
            let flags = String::from_utf8_lossy(&c["flags"]).to_string();
            if flags.to_lowercase().contains("\\noselect") || flags.to_lowercase().contains("\\nonexistent") {
                continue;
            }
            let raw = String::from_utf8_lossy(&c["name"]).trim().to_string();
            let name = if let Some(i) = raw.strip_prefix('{').and_then(|s| s.strip_suffix('}')).and_then(|n| n.parse::<usize>().ok()) {
                String::from_utf8_lossy(r.literals.get(i).map(Vec::as_slice).unwrap_or(b"")).to_string()
            } else if raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2 {
                raw[1..raw.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\")
            } else {
                raw
            };
            out.push((name, flags));
        }
        Ok(out)
    }

    /// read-only open (EXAMINE) unless open already
    pub fn examine(&mut self, folder: &str) -> bool {
        if self.folder.as_deref() != Some(folder) {
            self.folder = self.command(&format!("EXAMINE {}", quoted(folder))).ok().map(|_| folder.to_string());
        }
        self.folder.as_deref() == Some(folder)
    }

    /// open for changes (SELECT) ; "write" conn only
    pub fn select(&mut self, folder: &str) -> Result<(), String> {
        if self.folder.as_deref() != Some(folder) {
            self.folder = None;
            self.command(&format!("SELECT {}", quoted(folder))).map_err(|_| format!("the server wouldn't open {folder}"))?;
            self.folder = Some(folder.to_string());
        }
        Ok(())
    }

    pub fn uid_next(&mut self, folder: &str) -> Option<i64> {
        let rs = self.command(&format!("STATUS {} (UIDNEXT)", quoted(folder))).ok()?;
        let re = Regex::new(r"UIDNEXT (\d+)").unwrap();
        rs.iter().find_map(|r| re.captures(&r.text).and_then(|c| std::str::from_utf8(&c[1]).ok()?.parse().ok()))
    }

    pub fn search_all(&mut self) -> Vec<i64> {
        let Ok(rs) = self.command("UID SEARCH ALL") else { return vec![] };
        rs.iter().filter(|r| r.text.to_ascii_uppercase().starts_with(b"* SEARCH"))
            .flat_map(|r| String::from_utf8_lossy(&r.text[8..]).split_whitespace().filter_map(|w| w.parse().ok()).collect::<Vec<i64>>()).collect()
    }

    /// (uid, flags, bytes) per answer
    pub fn uid_fetch(&mut self, set: &str, what: &str) -> Result<Vec<(i64, String, Vec<u8>)>, String> {
        let rs = self.command(&format!("UID FETCH {set} {what}"))?;
        Ok(rs.into_iter().filter(|r| !r.literals.is_empty()).map(|r| {
            let uid = UID.captures(&r.text).and_then(|c| std::str::from_utf8(&c[1]).ok()?.parse().ok()).unwrap_or(0);
            let flags = FLAGS.captures(&r.text).map(|c| String::from_utf8_lossy(&c[1]).to_string()).unwrap_or_default();
            (uid, flags, r.literals.into_iter().next().unwrap_or_default())
        }).collect())
    }

    pub fn append(&mut self, folder: &str, raw: &[u8]) -> Result<(), String> {
        let tag = self.next_tag();
        let date = chrono::Local::now().format("%d-%b-%Y %H:%M:%S %z");
        self.conn.send(format!("{tag} APPEND {} (\\Seen) \"{date}\" {{{}}}\r\n", quoted(folder), raw.len()).as_bytes()).map_err(io)?;
        let r = self.read()?;
        if !r.text.starts_with(b"+") {
            return Err(String::from_utf8_lossy(&r.text).trim().to_string());
        }
        let mut data = raw.to_vec();
        data.extend_from_slice(b"\r\n");
        self.conn.send(&data).map_err(io)?;
        self.folder = None;
        self.finish(&tag).map(|_| ())
    }
}

struct Slot {
    conn: Option<Imap>,
}

pub struct ImapSource {
    passwords: Arc<dyn PasswordStore>,
    oauth: Option<Arc<dyn OAuthClient>>,
    slots: Mutex<HashMap<(i64, &'static str), Arc<Mutex<Slot>>>>,
}

fn chunks(uids: &[i64]) -> Vec<String> {
    uids.chunks(400).map(|c| c.iter().map(|u| u.to_string()).collect::<Vec<_>>().join(",")).collect()
}

impl ImapSource {
    pub fn new(passwords: Arc<dyn PasswordStore>, oauth: Option<Arc<dyn OAuthClient>>) -> Self {
        ImapSource { passwords, oauth, slots: Mutex::new(HashMap::new()) }
    }

    fn session(&self, a: &Account, secret: Option<&str>) -> AppResult<Imap> {
        let fail = |e: String| AppError::Source(format!("{}: {}", a.name, if e.is_empty() { "sign-in refused".into() } else { e }));
        let mut conn = Imap::open(&a.host, a.port as u16).map_err(fail)?;
        let secret = match secret {
            Some(s) => s.to_string(),
            None => self.passwords.get(a.id)?,
        };
        let user = if a.username.is_empty() { a.address.clone() } else { a.username.clone() };
        let r = if a.auth == "password" {
            conn.login(&user, &secret)
        } else {
            let Some(oauth) = &self.oauth else { return Err(AppError::Source("This sign-in isn't set up yet: add its client ID (see docs/OAUTH.md).".into())) };
            let token = oauth.access_token(&a.auth, &secret)?;
            conn.xoauth2(&user, &token)
        };
        match r {
            Ok(()) => Ok(conn),
            Err(e) => {
                conn.logout();
                Err(fail(e))
            }
        }
    }

    /// signed-in conn kept between calls ; "sync" | "read" | "prefetch" | "write" apart => a click never waits behind a sync
    fn kept<T>(&self, a: &Account, purpose: &'static str, work: impl FnOnce(&mut Imap) -> Result<T, String>) -> AppResult<T> {
        let slot = self.slots.lock().unwrap().entry((a.id, purpose)).or_insert_with(|| Arc::new(Mutex::new(Slot { conn: None }))).clone();
        let mut slot = slot.lock().unwrap();
        if let Some(c) = slot.conn.as_mut() {
            let stale = c.used.elapsed().map(|d| d.as_secs() >= TRUST_FOR).unwrap_or(true);
            if stale && c.command("NOOP").is_err() {
                slot.conn = None;
            }
        }
        if slot.conn.is_none() {
            let started = Instant::now();
            slot.conn = Some(self.session(a, None)?);
            if std::env::var_os("MISSIVE_DEBUG").is_some() {
                eprintln!("{}: new {purpose} connection and sign-in took {:.2}s", a.name, started.elapsed().as_secs_f32());
            }
        }
        let c = slot.conn.as_mut().unwrap();
        match work(c) {
            Ok(v) => {
                c.used = SystemTime::now();
                Ok(v)
            }
            Err(e) => {
                if let Some(mut c) = slot.conn.take() {
                    c.logout();
                }
                Err(AppError::Source(format!("{}: {e}", a.name)))
            }
        }
    }
}

impl MailSource for ImapSource {
    fn check(&self, a: &Account, secret: &str) -> AppResult {
        let mut c = self.session(a, Some(secret))?;
        let r = c.list();
        c.logout();
        r.map(|_| ()).map_err(|_| AppError::Source(format!("{}: the server wouldn't list its folders", a.name)))
    }

    fn folders(&self, a: &Account) -> AppResult<Vec<Folder>> {
        self.kept(a, "sync", |c| Ok(c.list()?.into_iter().map(|(name, flags)| Folder { account_id: a.id, role: role_of(&flags, &name).into(), name }).collect()))
    }

    fn headers(&self, a: &Account, folder: &str, after_uid: i64) -> AppResult<Vec<Message>> {
        self.kept(a, "sync", |c| {
            if after_uid > 0 {
                if let Some(next) = c.uid_next(folder) {
                    if next - 1 <= after_uid {
                        return Ok(vec![]);
                    }
                }
            }
            if !c.examine(folder) {
                return Ok(vec![]);
            }
            let after = if after_uid == 0 {
                let uids = c.search_all();
                if uids.len() > FIRST_SYNC { uids[uids.len() - FIRST_SYNC - 1] } else { 0 }
            } else {
                after_uid
            };
            let got = c.uid_fetch(&format!("{}:*", after + 1), &format!("(UID FLAGS BODY.PEEK[HEADER.FIELDS ({HEADER_FIELDS})])"))?;
            // "n:*" always holds newest, even when not new
            Ok(got.into_iter().filter(|(uid, _, _)| *uid > after).map(|(uid, flags, raw)| parse_headers(a.id, folder, uid, &flags, &raw)).collect())
        })
    }

    fn body(&self, a: &Account, folder: &str, uid: i64, background: bool) -> AppResult<(Option<String>, Option<String>)> {
        self.kept(a, if background { "prefetch" } else { "read" }, |c| {
            if !c.examine(folder) {
                return Ok((None, None));
            }
            let got = c.uid_fetch(&uid.to_string(), &format!("(UID BODY.PEEK[]<0.{BODY_LIMIT}>)"))?;
            let Some((_, _, raw)) = got.into_iter().next() else { return Ok((None, None)) };
            let (mut text, mut html, _) = parse_body(&raw);
            if html.as_deref().is_some_and(|h| CID.is_match(h)) && raw.len() >= BODY_LIMIT {
                // own pictures come after text, cut off: fetch again bigger
                if let Some((_, _, whole)) = c.uid_fetch(&uid.to_string(), &format!("(UID BODY.PEEK[]<0.{FULL_LIMIT}>)"))?.into_iter().next() {
                    (text, html, _) = parse_body(&whole);
                }
            }
            Ok((text, html))
        })
    }

    fn save_sent(&self, a: &Account, folder: &str, raw: &[u8]) -> AppResult {
        self.kept(a, "sync", |c| c.append(folder, raw).map_err(|_| format!("the server wouldn't keep a copy in {folder}")))
    }

    fn set_seen(&self, a: &Account, folder: &str, uids: &[i64], seen: bool) -> AppResult {
        self.kept(a, "write", |c| {
            c.select(folder)?;
            for ch in chunks(uids) {
                c.command(&format!("UID STORE {ch} {}FLAGS (\\Seen)", if seen { "+" } else { "-" }))
                    .map_err(|_| format!("the server refused to {}", if seen { "mark the messages read" } else { "mark the messages unread" }))?;
            }
            Ok(())
        })
    }

    /// MOVE | COPY + \Deleted ; UID EXPUNGE only w/ UIDPLUS (plain EXPUNGE would wipe others' deleted mail)
    fn delete(&self, a: &Account, folder: &str, uids: &[i64], trash: Option<&str>) -> AppResult {
        self.kept(a, "write", |c| {
            let caps = c.caps.clone();
            c.select(folder)?;
            for ch in chunks(uids) {
                if let Some(t) = trash.filter(|t| *t != folder) {
                    if caps.iter().any(|x| x == "MOVE") {
                        c.command(&format!("UID MOVE {ch} {}", quoted(t))).map_err(|_| "the server refused to move the messages to the trash".to_string())?;
                        continue;
                    }
                    c.command(&format!("UID COPY {ch} {}", quoted(t))).map_err(|_| "the server refused to copy the messages to the trash".to_string())?;
                }
                c.command(&format!("UID STORE {ch} +FLAGS (\\Deleted)")).map_err(|_| "the server refused to delete the messages".to_string())?;
                if caps.iter().any(|x| x == "UIDPLUS") {
                    c.command(&format!("UID EXPUNGE {ch}")).map_err(|_| "the server refused to delete the messages".to_string())?;
                }
            }
            Ok(())
        })
    }

    fn close(&self) {
        let slots: Vec<_> = self.slots.lock().unwrap().drain().map(|(_, s)| s).collect();
        for s in slots {
            if let Some(mut c) = s.lock().unwrap().conn.take() {
                c.logout();
            }
        }
    }
}
