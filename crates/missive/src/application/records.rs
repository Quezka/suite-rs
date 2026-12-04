//! plain values handed to screens (= python `application/records.py`)

use chrono::NaiveDateTime;

pub use crate::domain::rich::{Block, BlockKind, Run};

pub type Key = (i64, String, i64);

#[derive(Clone, Debug, PartialEq)]
pub struct AccountRecord {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderRecord {
    pub account_id: i64,
    pub name: String,
    pub role: String,
    pub unread: usize,
    pub total: usize,
    /// decoded, w/o path
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadRecord {
    pub id: String,
    pub account_id: i64,
    pub subject: String,
    pub people: String,
    pub snippet: String,
    pub latest: NaiveDateTime,
    pub unread: usize,
    pub count: usize,
    pub flagged: bool,
    pub has_attachments: bool,
    /// oldest first
    pub keys: Vec<Key>,
    pub sender: String,
    pub sender_email: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageRecord {
    pub account_id: i64,
    pub folder: String,
    pub uid: i64,
    pub subject: String,
    pub sender: String,
    pub sender_email: String,
    pub to: String,
    pub cc: String,
    pub sent: NaiveDateTime,
    pub seen: bool,
    pub flagged: bool,
    /// safe html (scripts, forms, remote content out)
    pub html: String,
    pub text: String,
    pub blocked_images: usize,
    pub links: Vec<String>,
    pub images: Vec<String>,
    /// what reader draws
    pub blocks: Vec<Block>,
}

impl MessageRecord {
    pub fn key(&self) -> Key {
        (self.account_id, self.folder.clone(), self.uid)
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SyncReport {
    pub new: usize,
    pub folders: usize,
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ServerGuess {
    pub host: String,
    pub port: i64,
    pub app_password: bool,
    pub oauth: String,
    pub smtp_host: String,
    pub smtp_port: i64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct AccountDraft {
    pub name: String,
    pub address: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    /// oauth: refresh token once approved
    pub password: String,
    pub auth: String,
    pub smtp_host: String,
    pub smtp_port: i64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DraftRecord {
    pub account_id: i64,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    pub in_reply_to: String,
    pub references: Vec<String>,
}
