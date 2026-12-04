//! sqlite store for accounts, folders, messages + fts5 search (= python `infrastructure/sqlite_store.py`, same file)

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::NaiveDateTime;
use rusqlite::{params, params_from_iter, Connection, Row};
use serde_json::Value;

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::MessageStore;
use crate::domain::model::{Account, Address, Folder, Message};
use crate::domain::sanitize::text_of;

pub const SCHEMA_VERSION: i64 = 3;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS accounts (
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, address TEXT NOT NULL, host TEXT NOT NULL,
    port INTEGER NOT NULL DEFAULT 993, username TEXT NOT NULL DEFAULT '',
    color TEXT NOT NULL DEFAULT '#5b5bd6', auth TEXT NOT NULL DEFAULT 'password',
    smtp_host TEXT NOT NULL DEFAULT '', smtp_port INTEGER NOT NULL DEFAULT 587
);
CREATE TABLE IF NOT EXISTS folders (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name TEXT NOT NULL, role TEXT NOT NULL DEFAULT '', PRIMARY KEY (account_id, name)
);
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder TEXT NOT NULL, uid INTEGER NOT NULL,
    subject TEXT NOT NULL DEFAULT '', sender_email TEXT NOT NULL DEFAULT '',
    sender_name TEXT NOT NULL DEFAULT '', sent TEXT NOT NULL,
    recipients TEXT NOT NULL DEFAULT '[]', cc TEXT NOT NULL DEFAULT '[]',
    message_id TEXT NOT NULL DEFAULT '', in_reply_to TEXT NOT NULL DEFAULT '',
    refs TEXT NOT NULL DEFAULT '[]', snippet TEXT NOT NULL DEFAULT '',
    seen INTEGER NOT NULL DEFAULT 0, flagged INTEGER NOT NULL DEFAULT 0,
    has_attachments INTEGER NOT NULL DEFAULT 0, body_text TEXT, body_html TEXT,
    UNIQUE (account_id, folder, uid)
);
CREATE INDEX IF NOT EXISTS idx_messages_folder ON messages(account_id, folder, sent DESC);
";

fn err(e: rusqlite::Error) -> AppError {
    AppError::Invalid(format!("The mail database couldn't be written: {e}"))
}

/// python `datetime.isoformat()` of a naive time
pub fn iso(d: &NaiveDateTime) -> String {
    use chrono::Timelike;
    if d.nanosecond() == 0 { d.format("%Y-%m-%dT%H:%M:%S").to_string() } else { d.format("%Y-%m-%dT%H:%M:%S%.6f").to_string() }
}

pub fn parse_iso(s: &str) -> NaiveDateTime {
    let s = s.split(['+', 'Z']).next().unwrap_or(s);
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f")).unwrap_or_default()
}

/// python `json.dumps([[email, name], ...])` (ensure_ascii, ", " separators)
fn addresses_json(items: &[Address]) -> String {
    python_json(&Value::Array(items.iter().map(|a| Value::Array(vec![Value::String(a.email.clone()), Value::String(a.name.clone())])).collect()))
}

fn load_addresses(text: &str) -> Vec<Address> {
    serde_json::from_str::<Vec<(String, String)>>(text).unwrap_or_default().into_iter().map(|(e, n)| Address { email: e, name: n }).collect()
}

/// json.dumps defaults: ascii escapes, ", " + ": " separators
pub fn python_json(v: &Value) -> String {
    match v {
        Value::Array(items) => format!("[{}]", items.iter().map(python_json).collect::<Vec<_>>().join(", ")),
        Value::String(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                        let mut buf = [0u16; 2];
                        for u in c.encode_utf16(&mut buf) {
                            out.push_str(&format!("\\u{:04x}", u));
                        }
                    }
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }
        other => other.to_string(),
    }
}

pub struct SqliteStore {
    conn: Mutex<Connection>,
    fts: bool,
}

fn message_of(r: &Row) -> rusqlite::Result<Message> {
    let refs: String = r.get("refs")?;
    Ok(Message {
        account_id: r.get("account_id")?, folder: r.get("folder")?, uid: r.get("uid")?, subject: r.get("subject")?,
        sender: Address { email: r.get("sender_email")?, name: r.get("sender_name")? }, sent: parse_iso(&r.get::<_, String>("sent")?),
        to: load_addresses(&r.get::<_, String>("recipients")?), cc: load_addresses(&r.get::<_, String>("cc")?), message_id: r.get("message_id")?,
        in_reply_to: r.get("in_reply_to")?, references: serde_json::from_str(&refs).unwrap_or_default(), snippet: r.get("snippet")?,
        seen: r.get::<_, i64>("seen")? != 0, flagged: r.get::<_, i64>("flagged")? != 0, has_attachments: r.get::<_, i64>("has_attachments")? != 0,
        body_text: r.get("body_text")?, body_html: r.get("body_html")?, id: r.get("id")?,
    })
}

impl SqliteStore {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        Self::from(Connection::open(path).map_err(|e| e.to_string())?)
    }

    pub fn memory() -> Self {
        Self::from(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn from(conn: Connection) -> Result<Self, String> {
        conn.execute_batch("PRAGMA foreign_keys = ON").map_err(|e| e.to_string())?;
        conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        let columns: Vec<String> = conn.prepare("PRAGMA table_info(accounts)").and_then(|mut s| s.query_map([], |r| r.get::<_, String>(1))?.collect())
            .map_err(|e| e.to_string())?;
        if !columns.iter().any(|c| c == "auth") {
            conn.execute_batch("ALTER TABLE accounts ADD COLUMN auth TEXT NOT NULL DEFAULT 'password'").map_err(|e| e.to_string())?;
        }
        if !columns.iter().any(|c| c == "smtp_host") {
            conn.execute_batch("ALTER TABLE accounts ADD COLUMN smtp_host TEXT NOT NULL DEFAULT '';
                                ALTER TABLE accounts ADD COLUMN smtp_port INTEGER NOT NULL DEFAULT 587").map_err(|e| e.to_string())?;
        }
        let fts = conn.execute_batch("CREATE VIRTUAL TABLE IF NOT EXISTS mail_fts USING fts5(subject, sender, body, tokenize='unicode61 remove_diacritics 2')").is_ok();
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}")).map_err(|e| e.to_string())?;
        Ok(SqliteStore { conn: Mutex::new(conn), fts })
    }

    fn index(&self, c: &Connection, id: i64, subject: &str, sender: &str, body: &str) -> rusqlite::Result<()> {
        if self.fts {
            c.execute("DELETE FROM mail_fts WHERE rowid = ?", [id])?;
            c.execute("INSERT INTO mail_fts (rowid, subject, sender, body) VALUES (?,?,?,?)", params![id, subject, sender, body])?;
        }
        Ok(())
    }
}

fn body_for_index(text: Option<&str>, html: Option<&str>, snippet: &str) -> String {
    let b = format!("{} {}", text.unwrap_or(""), text_of(html.unwrap_or(""))).trim().to_string();
    if b.is_empty() { snippet.to_string() } else { b }
}

impl MessageStore for SqliteStore {
    fn accounts(&self) -> Vec<Account> {
        let c = self.conn.lock().unwrap();
        let mut s = c.prepare("SELECT id, name, address, host, port, username, color, auth, smtp_host, smtp_port FROM accounts ORDER BY id").unwrap();
        s.query_map([], |r| Ok(Account { id: r.get(0)?, name: r.get(1)?, address: r.get(2)?, host: r.get(3)?, port: r.get(4)?, username: r.get(5)?, color: r.get(6)?,
                                         auth: r.get(7)?, smtp_host: r.get(8)?, smtp_port: r.get(9)? }))
            .map(|rows| rows.flatten().collect()).unwrap_or_default()
    }

    fn add_account(&self, a: &Account) -> AppResult<Account> {
        let c = self.conn.lock().unwrap();
        c.execute("INSERT INTO accounts (name, address, host, port, username, color, auth, smtp_host, smtp_port) VALUES (?,?,?,?,?,?,?,?,?)",
                  params![a.name, a.address, a.host, a.port, a.username, a.color, a.auth, a.smtp_host, a.smtp_port]).map_err(err)?;
        Ok(Account { id: c.last_insert_rowid(), ..a.clone() })
    }

    fn remove_account(&self, id: i64) -> AppResult {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction().map_err(err)?;
        if self.fts {
            tx.execute("DELETE FROM mail_fts WHERE rowid IN (SELECT id FROM messages WHERE account_id = ?)", [id]).map_err(err)?;
        }
        tx.execute("DELETE FROM accounts WHERE id = ?", [id]).map_err(err)?;
        tx.commit().map_err(err)
    }

    fn save_folders(&self, folders: &[Folder]) -> AppResult {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction().map_err(err)?;
        for f in folders {
            tx.execute("INSERT INTO folders (account_id, name, role) VALUES (?,?,?) ON CONFLICT(account_id, name) DO UPDATE SET role = excluded.role",
                       params![f.account_id, f.name, f.role]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    fn folders(&self, account_id: Option<i64>) -> Vec<Folder> {
        let c = self.conn.lock().unwrap();
        let map = |r: &Row| Ok(Folder { account_id: r.get(0)?, name: r.get(1)?, role: r.get(2)? });
        // python: falsy id (none | 0) = all
        match account_id.filter(|id| *id != 0) {
            Some(id) => c.prepare("SELECT account_id, name, role FROM folders WHERE account_id = ?").and_then(|mut s| s.query_map([id], map)?.collect()),
            None => c.prepare("SELECT account_id, name, role FROM folders").and_then(|mut s| s.query_map([], map)?.collect()),
        }.unwrap_or_default()
    }

    fn max_uid(&self, account_id: i64, folder: &str) -> i64 {
        let c = self.conn.lock().unwrap();
        c.query_row("SELECT MAX(uid) FROM messages WHERE account_id = ? AND folder = ?", params![account_id, folder], |r| r.get::<_, Option<i64>>(0))
            .ok().flatten().unwrap_or(0)
    }

    fn save_messages(&self, messages: &[Message]) -> AppResult<usize> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction().map_err(err)?;
        let mut new = 0;
        for m in messages {
            let n = tx.execute("INSERT OR IGNORE INTO messages (account_id, folder, uid, subject, sender_email, sender_name, sent, recipients, cc, message_id, \
                                in_reply_to, refs, snippet, seen, flagged, has_attachments, body_text, body_html) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                               params![m.account_id, m.folder, m.uid, m.subject, m.sender.email, m.sender.name, iso(&m.sent), addresses_json(&m.to), addresses_json(&m.cc),
                                       m.message_id, m.in_reply_to, python_json(&Value::Array(m.references.iter().cloned().map(Value::String).collect())), m.snippet,
                                       m.seen as i64, m.flagged as i64, m.has_attachments as i64, m.body_text, m.body_html]).map_err(err)?;
            if n > 0 {
                new += 1;
                let id = tx.last_insert_rowid();
                self.index(&tx, id, &m.subject, &format!("{} {}", m.sender.name, m.sender.email), &body_for_index(m.body_text.as_deref(), m.body_html.as_deref(), &m.snippet))
                    .map_err(err)?;
            }
        }
        tx.commit().map_err(err)?;
        Ok(new)
    }

    fn messages(&self, account_id: Option<i64>, folder: Option<&str>, limit: usize) -> Vec<Message> {
        let c = self.conn.lock().unwrap();
        let mut sql = "SELECT * FROM messages".to_string();
        let mut wh = vec![];
        let mut args: Vec<rusqlite::types::Value> = vec![];
        if let Some(a) = account_id {
            wh.push("account_id = ?");
            args.push(a.into());
        }
        if let Some(f) = folder {
            wh.push("folder = ?");
            args.push(f.to_string().into());
        }
        if !wh.is_empty() {
            sql += &format!(" WHERE {}", wh.join(" AND "));
        }
        sql += " ORDER BY sent DESC LIMIT ?";
        args.push((limit as i64).into());
        c.prepare(&sql).and_then(|mut s| s.query_map(params_from_iter(args), message_of)?.collect()).unwrap_or_default()
    }

    fn message(&self, account_id: i64, folder: &str, uid: i64) -> Option<Message> {
        let c = self.conn.lock().unwrap();
        c.query_row("SELECT * FROM messages WHERE account_id = ? AND folder = ? AND uid = ?", params![account_id, folder, uid], message_of).ok()
    }

    fn save_body(&self, account_id: i64, folder: &str, uid: i64, text: Option<&str>, html: Option<&str>) -> AppResult {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction().map_err(err)?;
        tx.execute("UPDATE messages SET body_text = ?, body_html = ? WHERE account_id = ? AND folder = ? AND uid = ?",
                   params![text.unwrap_or(""), html, account_id, folder, uid]).map_err(err)?;
        let row = tx.query_row("SELECT id, subject, sender_name, sender_email, snippet FROM messages WHERE account_id = ? AND folder = ? AND uid = ?",
                               params![account_id, folder, uid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?)));
        if let Ok((id, subject, name, email, snippet)) = row {
            self.index(&tx, id, &subject, &format!("{name} {email}"), &body_for_index(text, html, &snippet)).map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    fn set_seen(&self, account_id: i64, folder: &str, uid: i64, seen: bool) -> AppResult {
        let c = self.conn.lock().unwrap();
        c.execute("UPDATE messages SET seen = ? WHERE account_id = ? AND folder = ? AND uid = ?", params![seen as i64, account_id, folder, uid]).map(|_| ()).map_err(err)
    }

    fn set_flagged(&self, account_id: i64, folder: &str, uid: i64, flagged: bool) -> AppResult {
        let c = self.conn.lock().unwrap();
        c.execute("UPDATE messages SET flagged = ? WHERE account_id = ? AND folder = ? AND uid = ?", params![flagged as i64, account_id, folder, uid]).map(|_| ()).map_err(err)
    }

    fn delete_messages(&self, account_id: i64, folder: &str, uids: &[i64]) -> AppResult {
        if uids.is_empty() {
            return Ok(());
        }
        let mut c = self.conn.lock().unwrap();
        let marks = vec!["?"; uids.len()].join(",");
        let wh = format!("account_id = ? AND folder = ? AND uid IN ({marks})");
        let mut args: Vec<rusqlite::types::Value> = vec![account_id.into(), folder.to_string().into()];
        args.extend(uids.iter().map(|u| (*u).into()));
        let tx = c.transaction().map_err(err)?;
        if self.fts {
            tx.execute(&format!("DELETE FROM mail_fts WHERE rowid IN (SELECT id FROM messages WHERE {wh})"), params_from_iter(args.clone())).map_err(err)?;
        }
        tx.execute(&format!("DELETE FROM messages WHERE {wh}"), params_from_iter(args)).map_err(err)?;
        tx.commit().map_err(err)
    }

    fn search(&self, query: &str, limit: usize) -> Vec<Message> {
        let words: Vec<String> = query.replace('"', " ").split_whitespace().map(str::to_string).collect();
        if words.is_empty() {
            return vec![];
        }
        let c = self.conn.lock().unwrap();
        if self.fts {
            let m = words.iter().map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ");
            return c.prepare("SELECT m.* FROM mail_fts f JOIN messages m ON m.id = f.rowid WHERE mail_fts MATCH ? ORDER BY m.sent DESC LIMIT ?")
                .and_then(|mut s| s.query_map(params![m, limit as i64], message_of)?.collect()).unwrap_or_default();
        }
        let clause = vec!["(subject LIKE ? OR sender_email LIKE ? OR sender_name LIKE ? OR COALESCE(body_text, snippet) LIKE ?)"; words.len()].join(" AND ");
        let mut args: Vec<rusqlite::types::Value> = words.iter().flat_map(|w| std::iter::repeat_n(format!("%{w}%"), 4)).map(Into::into).collect();
        args.push((limit as i64).into());
        c.prepare(&format!("SELECT * FROM messages WHERE {clause} ORDER BY sent DESC LIMIT ?"))
            .and_then(|mut s| s.query_map(params_from_iter(args), message_of)?.collect()).unwrap_or_default()
    }

    fn unread_counts(&self) -> HashMap<(i64, String), usize> {
        self.counts("SELECT account_id, folder, COUNT(*) FROM messages WHERE seen = 0 GROUP BY account_id, folder")
    }

    fn totals(&self) -> HashMap<(i64, String), usize> {
        self.counts("SELECT account_id, folder, COUNT(*) FROM messages GROUP BY account_id, folder")
    }
}

impl SqliteStore {
    fn counts(&self, sql: &str) -> HashMap<(i64, String), usize> {
        let c = self.conn.lock().unwrap();
        c.prepare(sql).and_then(|mut s| s.query_map([], |r| Ok(((r.get::<_, i64>(0)?, r.get::<_, String>(1)?), r.get::<_, i64>(2)? as usize)))?.collect())
            .unwrap_or_default()
    }
}
