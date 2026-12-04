//! what use cases need from outside (= python `application/ports.py`) ; all Send + Sync: sync runs on a worker thread

use std::collections::HashMap;

use super::errors::AppResult;
use crate::domain::model::{Account, Folder, Message};
use crate::domain::outgoing::Outgoing;

/// mailbox on a server ; changes only on user request
pub trait MailSource: Send + Sync {
    fn folders(&self, account: &Account) -> AppResult<Vec<Folder>>;
    /// uid > after_uid, no bodies
    fn headers(&self, account: &Account, folder: &str, after_uid: i64) -> AppResult<Vec<Message>>;
    /// (text, html) ; background = fetching ahead, never blocks a click
    fn body(&self, account: &Account, folder: &str, uid: i64, background: bool) -> AppResult<(Option<String>, Option<String>)>;
    /// sign in w/ secret + list folders ; network only
    fn check(&self, account: &Account, secret: &str) -> AppResult;
    fn save_sent(&self, account: &Account, folder: &str, raw: &[u8]) -> AppResult;
    fn set_seen(&self, account: &Account, folder: &str, uids: &[i64], seen: bool) -> AppResult;
    /// -> trash ; in trash | no trash -> gone
    fn delete(&self, account: &Account, folder: &str, uids: &[i64], trash: Option<&str>) -> AppResult;
    fn close(&self) {}
}

/// only writer to the world, only on Send
pub trait MailSender: Send + Sync {
    fn send(&self, account: &Account, secret: &str, mail: &Outgoing) -> AppResult<Vec<u8>>;
}

pub trait OAuthClient: Send + Sync {
    fn available(&self, provider: &str) -> bool;
    /// browser flow -> refresh token ; blocks minutes: worker thread
    fn authorize(&self, provider: &str, address: &str) -> AppResult<String>;
    fn cancel(&self);
    fn access_token(&self, provider: &str, refresh_token: &str) -> AppResult<String>;
}

/// os keyring, never db
pub trait PasswordStore: Send + Sync {
    fn get(&self, account_id: i64) -> AppResult<String>;
    fn set(&self, account_id: i64, password: &str) -> AppResult;
    fn delete(&self, account_id: i64) -> AppResult;
}

pub trait MessageStore: Send + Sync {
    fn accounts(&self) -> Vec<Account>;
    fn add_account(&self, account: &Account) -> AppResult<Account>;
    fn remove_account(&self, account_id: i64) -> AppResult;
    fn save_folders(&self, folders: &[Folder]) -> AppResult;
    fn folders(&self, account_id: Option<i64>) -> Vec<Folder>;
    fn max_uid(&self, account_id: i64, folder: &str) -> i64;
    /// new ones only ; ret = # new
    fn save_messages(&self, messages: &[Message]) -> AppResult<usize>;
    fn messages(&self, account_id: Option<i64>, folder: Option<&str>, limit: usize) -> Vec<Message>;
    fn message(&self, account_id: i64, folder: &str, uid: i64) -> Option<Message>;
    fn save_body(&self, account_id: i64, folder: &str, uid: i64, text: Option<&str>, html: Option<&str>) -> AppResult;
    fn set_seen(&self, account_id: i64, folder: &str, uid: i64, seen: bool) -> AppResult;
    fn set_flagged(&self, account_id: i64, folder: &str, uid: i64, flagged: bool) -> AppResult;
    fn delete_messages(&self, account_id: i64, folder: &str, uids: &[i64]) -> AppResult;
    fn search(&self, query: &str, limit: usize) -> Vec<Message>;
    fn unread_counts(&self) -> HashMap<(i64, String), usize>;
    fn totals(&self) -> HashMap<(i64, String), usize>;
}

pub trait KeyValueStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}

/// remote picture bytes (only after user asks) ; none = refused | failed
pub trait PictureFetch: Send + Sync {
    fn fetch(&self, url: &str) -> Option<Vec<u8>>;
}
