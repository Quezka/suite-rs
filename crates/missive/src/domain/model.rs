//! mail as rest of app sees it (= python `domain/model.py`) ; pure: no network, files, screen

use chrono::NaiveDateTime;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Address {
    pub email: String,
    pub name: String,
}

impl Address {
    pub fn new(email: &str, name: &str) -> Self {
        Address { email: email.into(), name: name.into() }
    }
    pub fn display(&self) -> &str {
        if self.name.is_empty() { &self.email } else { &self.name }
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.name.is_empty() { write!(f, "{}", self.email) } else { write!(f, "{} <{}>", self.name, self.email) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub address: String,
    pub host: String,
    pub port: i64,
    pub username: String,
    pub color: String,
    /// "password" | "google" | "microsoft"
    pub auth: String,
    pub smtp_host: String,
    pub smtp_port: i64,
}

impl Account {
    pub fn new(name: &str, address: &str, host: &str, color: &str) -> Self {
        Account { id: 0, name: name.into(), address: address.into(), host: host.into(), port: 993, username: String::new(), color: color.into(),
                  auth: "password".into(), smtp_host: String::new(), smtp_port: 587 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub account_id: i64,
    pub name: String,
    pub role: String,
}

impl Folder {
    pub fn new(account_id: i64, name: &str, role: &str) -> Self {
        Folder { account_id, name: name.into(), role: role.into() }
    }
}

pub type Key = (i64, String, i64);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Message {
    pub account_id: i64,
    pub folder: String,
    pub uid: i64,
    pub subject: String,
    pub sender: Address,
    pub sent: NaiveDateTime,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub message_id: String,
    pub in_reply_to: String,
    pub references: Vec<String>,
    pub snippet: String,
    pub seen: bool,
    pub flagged: bool,
    pub has_attachments: bool,
    /// none until body fetched
    pub body_text: Option<String>,
    pub body_html: Option<String>,
    pub id: Option<i64>,
}

impl Message {
    pub fn key(&self) -> Key {
        (self.account_id, self.folder.clone(), self.uid)
    }
    pub fn fetched(&self) -> bool {
        self.body_text.is_some() || self.body_html.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Thread {
    pub id: String,
    /// oldest first
    pub messages: Vec<Message>,
}

impl Thread {
    pub fn subject(&self) -> &str {
        self.messages.first().map_or("", |m| m.subject.as_str())
    }
    pub fn latest(&self) -> &Message {
        self.messages.last().unwrap()
    }
    pub fn unread(&self) -> usize {
        self.messages.iter().filter(|m| !m.seen).count()
    }
    pub fn flagged(&self) -> bool {
        self.messages.iter().any(|m| m.flagged)
    }
    pub fn participants(&self) -> Vec<Address> {
        let mut seen = std::collections::HashSet::new();
        self.messages.iter().filter(|m| seen.insert(m.sender.email.to_lowercase())).map(|m| m.sender.clone()).collect()
    }
}
