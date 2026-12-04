//! use cases for mail (= python `application/services.py` `MailService`) ; Send + Sync: ui thread + workers share one

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use super::errors::{invalid, AppError, AppResult};
use super::ports::{MailSender, MailSource, MessageStore, OAuthClient, PasswordStore};
use super::records::*;
use crate::domain::folders::display_name;
use crate::domain::model::{Account, Address, Message, Thread};
use crate::domain::outgoing::{check_outgoing, forward_subject, forwarded, parse_recipients, quote, reply_recipients, reply_subject, Outgoing};
use crate::domain::providers::{guess_server, oauth_host, smtp_for, valid_address, AUTH_METHODS};
use crate::domain::rich::{blocks, text_blocks};
use crate::domain::sanitize::{clean_mail, escape, text_of, Cleaned};
use crate::domain::threading::group;

pub const PER_FOLDER: usize = 200;
pub const INSTANT_HTML: usize = 40_000;
const CLEANED_KEPT: usize = 40;
pub const COLORS: [&str; 6] = ["#5b5bd6", "#30a46c", "#e5484d", "#f5a524", "#0091ff", "#a25bd6"];

type CleanKey = (i64, String, i64, bool);

pub struct MailService {
    pub store: Arc<dyn MessageStore>,
    pub source: Arc<dyn MailSource>,
    pub passwords: Option<Arc<dyn PasswordStore>>,
    pub oauth: Option<Arc<dyn OAuthClient>>,
    pub sender: Option<Arc<dyn MailSender>>,
    cleaned: Mutex<(HashMap<CleanKey, Cleaned>, VecDeque<CleanKey>)>,
}

fn account_record(a: &Account) -> AccountRecord {
    AccountRecord { id: a.id, name: a.name.clone(), address: a.address.clone(), color: a.color.clone() }
}

fn by_folder(keys: &[Key]) -> BTreeMap<(i64, String), Vec<i64>> {
    let mut out: BTreeMap<(i64, String), Vec<i64>> = BTreeMap::new();
    for (a, f, u) in keys {
        out.entry((*a, f.clone())).or_default().push(*u);
    }
    for v in out.values_mut() {
        v.sort();
        v.dedup();
    }
    out
}

impl MailService {
    pub fn new(store: Arc<dyn MessageStore>, source: Arc<dyn MailSource>, passwords: Option<Arc<dyn PasswordStore>>, oauth: Option<Arc<dyn OAuthClient>>,
               sender: Option<Arc<dyn MailSender>>) -> Self {
        MailService { store, source, passwords, oauth, sender, cleaned: Mutex::new((HashMap::new(), VecDeque::new())) }
    }

    // ---- accounts + folders ----

    pub fn accounts(&self) -> Vec<AccountRecord> {
        self.store.accounts().iter().map(account_record).collect()
    }

    pub fn add_account(&self, account: &Account) -> AppResult<AccountRecord> {
        Ok(account_record(&self.store.add_account(account)?))
    }

    pub fn guess_server(&self, address: &str) -> Option<ServerGuess> {
        let s = guess_server(address)?;
        let (smtp_host, smtp_port) = smtp_for(&s.host, "password", address);
        Some(ServerGuess { host: s.host, port: s.port, app_password: s.app_password, oauth: s.oauth, smtp_host, smtp_port })
    }

    pub fn smtp_server(&self, address: &str, auth: &str) -> (String, i64) {
        let host = guess_server(address).map(|s| s.host).unwrap_or_default();
        smtp_for(&host, auth, address)
    }

    pub fn oauth_host(&self, provider: &str) -> String {
        oauth_host(provider).into()
    }

    pub fn oauth_available(&self, provider: &str) -> bool {
        self.oauth.as_ref().is_some_and(|o| o.available(provider))
    }

    pub fn cancel_authorization(&self) {
        if let Some(o) = &self.oauth {
            o.cancel();
        }
    }

    /// browser approval -> refresh token ; worker thread
    pub fn authorize(&self, provider: &str, address: &str) -> AppResult<String> {
        if !AUTH_METHODS.contains(&provider) || provider == "password" {
            return Err(invalid("Choose Google or Microsoft to sign in without a password."));
        }
        if !valid_address(address.trim()) {
            return Err(invalid("That doesn't look like an email address."));
        }
        match &self.oauth {
            Some(o) if o.available(provider) => o.authorize(provider, address.trim()),
            _ => Err(invalid("This sign-in isn't set up yet: add its client ID (see docs/OAUTH.md).")),
        }
    }

    fn account_from(&self, d: &AccountDraft, id: i64, color: &str) -> AppResult<Account> {
        let address = d.address.trim();
        if !valid_address(address) {
            return Err(invalid("That doesn't look like an email address."));
        }
        let host = d.host.trim();
        if host.is_empty() {
            return Err(invalid("Enter the mail server (for example imap.example.com)."));
        }
        if !(1..65536).contains(&d.port) {
            return Err(invalid("The port must be a number between 1 and 65535."));
        }
        if !AUTH_METHODS.contains(&d.auth.as_str()) {
            return Err(invalid("Choose how to sign in: password, Google or Microsoft."));
        }
        if d.password.is_empty() && d.auth == "password" {
            return Err(invalid("Enter the password."));
        }
        if d.password.is_empty() {
            return Err(invalid("Sign in first, in your browser."));
        }
        let username = d.username.trim();
        Ok(Account { id, name: if d.name.trim().is_empty() { address.into() } else { d.name.trim().into() }, address: address.into(), host: host.into(), port: d.port,
                     username: if username == address { String::new() } else { username.into() }, color: if color.is_empty() { COLORS[0].into() } else { color.into() },
                     auth: d.auth.clone(), smtp_host: d.smtp_host.trim().into(), smtp_port: if (1..65536).contains(&d.smtp_port) { d.smtp_port } else { 587 } })
    }

    /// sign-in try, nothing saved ; worker thread
    pub fn check_account(&self, d: &AccountDraft) -> AppResult {
        self.source.check(&self.account_from(d, 0, "")?, &d.password)
    }

    /// checked account + password (keyring, never db)
    pub fn add_new_account(&self, d: &AccountDraft) -> AppResult<AccountRecord> {
        let Some(passwords) = &self.passwords else { return Err(invalid("There is nowhere safe to keep the password on this computer.")) };
        let color = COLORS[self.store.accounts().len() % COLORS.len()];
        let saved = self.store.add_account(&self.account_from(d, 0, color)?)?;
        if let Err(e) = passwords.set(saved.id, &d.password) {
            let _ = self.store.remove_account(saved.id);
            return Err(AppError::Invalid(format!("The password couldn't be saved in the system keyring: {}", e.message())));
        }
        Ok(account_record(&saved))
    }

    /// forget account here (mail + password) ; server untouched
    pub fn remove_account(&self, id: i64) -> AppResult {
        self.store.remove_account(id)?;
        if let Some(p) = &self.passwords {
            let _ = p.delete(id);
        }
        Ok(())
    }

    pub fn folders(&self) -> Vec<FolderRecord> {
        let (unread, totals) = (self.store.unread_counts(), self.store.totals());
        let order = |r: &str| match r {
            "inbox" => 0,
            "drafts" => 1,
            "sent" => 2,
            "archive" => 3,
            "junk" => 4,
            "trash" => 5,
            _ => 6,
        };
        let mut folders = self.store.folders(None);
        folders.sort_by_key(|f| (f.account_id, order(&f.role), f.name.to_lowercase()));
        folders.into_iter().map(|f| {
            let k = (f.account_id, f.name.clone());
            FolderRecord { title: display_name(&f.name), unread: *unread.get(&k).unwrap_or(&0), total: *totals.get(&k).unwrap_or(&0), account_id: f.account_id, name: f.name, role: f.role }
        }).collect()
    }

    // ---- fetching ----

    /// folders + new headers ; progress(account, folder, new) false -> stop ; unreadable folder skipped + reported
    pub fn sync(&self, account_id: Option<i64>, mut progress: impl FnMut(&str, &str, usize) -> bool) -> AppResult<SyncReport> {
        let (mut new, mut folders) = (0, 0);
        let mut problems = Vec::new();
        let mut first: Option<AppError> = None;
        for account in self.store.accounts() {
            if account_id.is_some_and(|id| id != account.id) {
                continue;
            }
            let found = match self.source.folders(&account) {
                Ok(f) => f,
                Err(e) => {
                    let e = match e {
                        AppError::Source(_) => e,
                        other => AppError::Source(format!("{}: {}", account.name, other.message())),
                    };
                    problems.push(e.message().to_string());
                    first.get_or_insert(e);
                    continue;
                }
            };
            self.store.save_folders(&found)?;
            for folder in &found {
                if !progress(&account.name, &display_name(&folder.name), new) {
                    return Ok(SyncReport { new, folders, problems });
                }
                let after = self.store.max_uid(account.id, &folder.name);
                match self.source.headers(&account, &folder.name, after).and_then(|h| self.store.save_messages(&h)) {
                    Ok(n) => {
                        new += n;
                        folders += 1;
                    }
                    Err(e) => problems.push(format!("{} / {}: {}", account.name, folder.name, e.message())),
                }
            }
        }
        if !problems.is_empty() && folders == 0 && new == 0 {
            return Err(first.unwrap_or_else(|| AppError::Source(problems[0].clone())));
        }
        Ok(SyncReport { new, folders, problems })
    }

    // ---- writing ----

    pub fn can_send(&self) -> bool {
        self.sender.is_some()
    }

    pub fn new_draft(&self, account_id: Option<i64>) -> AppResult<DraftRecord> {
        let accounts = self.store.accounts();
        if accounts.is_empty() {
            return Err(invalid("Add a mail account first."));
        }
        let id = account_id.filter(|id| accounts.iter().any(|a| a.id == *id)).unwrap_or(accounts[0].id);
        Ok(DraftRecord { account_id: id, ..Default::default() })
    }

    fn original(&self, key: &Key) -> AppResult<(Message, Account)> {
        let m = self.store.message(key.0, &key.1, key.2);
        let a = self.store.accounts().into_iter().find(|a| a.id == key.0);
        match (m, a) {
            (Some(m), Some(a)) => Ok((m, a)),
            _ => Err(AppError::NotFound("That message is gone.".into())),
        }
    }

    fn plain(m: &Message) -> String {
        match &m.body_text {
            Some(t) => t.clone(),
            None => text_of(m.body_html.as_deref().unwrap_or("")),
        }
    }

    pub fn reply_draft(&self, key: &Key, everyone: bool) -> AppResult<DraftRecord> {
        let (m, account) = self.original(key)?;
        let (to, cc) = reply_recipients(&m.sender, &m.to, &m.cc, &account.address, everyone);
        let mut refs = m.references.clone();
        if !m.message_id.is_empty() {
            refs.push(m.message_id.clone());
        }
        let join = |v: &[Address]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ");
        Ok(DraftRecord { account_id: account.id, to: join(&to), cc: join(&cc), bcc: String::new(), subject: reply_subject(&m.subject),
                         text: quote(&Self::plain(&m), m.sender.display(), m.sent), in_reply_to: m.message_id.clone(), references: refs })
    }

    pub fn forward_draft(&self, key: &Key) -> AppResult<DraftRecord> {
        let (m, account) = self.original(key)?;
        Ok(DraftRecord { account_id: account.id, subject: forward_subject(&m.subject), text: forwarded(&Self::plain(&m), &m.sender, m.sent, &m.subject, &m.to),
                         ..Default::default() })
    }

    pub fn check_draft(&self, d: &DraftRecord) -> AppResult {
        check_outgoing(&parse_recipients(&d.to)?, &parse_recipients(&d.cc)?, &parse_recipients(&d.bcc)?)?;
        Ok(())
    }

    /// send ; worker thread ; copy -> Sent only for password accounts (gmail/outlook file it themselves)
    pub fn send(&self, d: &DraftRecord) -> AppResult {
        let Some(sender) = &self.sender else { return Err(invalid("Sending isn't available here.")) };
        let Some(account) = self.store.accounts().into_iter().find(|a| a.id == d.account_id) else {
            return Err(AppError::NotFound("That account is gone.".into()));
        };
        let (to, cc, bcc) = (parse_recipients(&d.to)?, parse_recipients(&d.cc)?, parse_recipients(&d.bcc)?);
        check_outgoing(&to, &cc, &bcc)?;
        let Some(passwords) = &self.passwords else { return Err(invalid("There is nowhere safe to keep the password on this computer.")) };
        let mail = Outgoing { sender: Address::new(&account.address, ""), to, subject: d.subject.trim().into(), text: d.text.clone(), cc, bcc,
                              in_reply_to: d.in_reply_to.clone(), references: d.references.clone() };
        let raw = sender.send(&account, &passwords.get(account.id)?, &mail)?;
        if account.auth == "password" {
            if let Some(sent) = self.store.folders(Some(account.id)).into_iter().find(|f| f.role == "sent") {
                let _ = self.source.save_sent(&account, &sent.name, &raw);
            }
        }
        Ok(())
    }

    // ---- lists ----

    pub fn threads(&self, account_id: Option<i64>, folder: Option<&str>, query: &str) -> Vec<ThreadRecord> {
        let query = query.trim();
        let mut messages = if query.is_empty() { self.store.messages(account_id, folder, PER_FOLDER) } else { self.store.search(query, 500) };
        if !query.is_empty() {
            if let Some(id) = account_id {
                messages.retain(|m| m.account_id == id);
            }
        }
        group(&messages).iter().map(thread_record).collect()
    }

    // ---- one message ----

    pub fn needs_fetch(&self, key: &Key) -> bool {
        self.store.message(key.0, &key.1, key.2).is_some_and(|m| !m.fetched())
    }

    /// open quick enough for ui thread?
    pub fn opens_instantly(&self, key: &Key, load_images: bool) -> bool {
        let Some(m) = self.store.message(key.0, &key.1, key.2) else { return false };
        let cached = self.cleaned.lock().unwrap().0.contains_key(&(key.0, key.1.clone(), key.2, load_images));
        m.fetched() && (m.body_html.as_ref().map_or(0, |h| h.len()) <= INSTANT_HTML || cached)
    }

    /// letters likely opened next ; network: worker thread
    pub fn fetch_ahead(&self, keys: &[Key], stop: impl Fn() -> bool) -> usize {
        let accounts: HashMap<i64, Account> = self.store.accounts().into_iter().map(|a| (a.id, a)).collect();
        let mut done = 0;
        for key in keys {
            if stop() {
                break;
            }
            let (Some(account), Some(m)) = (accounts.get(&key.0), self.store.message(key.0, &key.1, key.2)) else { continue };
            if m.fetched() {
                continue;
            }
            let Ok((t, h)) = self.source.body(account, &key.1, key.2, true) else { break };
            let _ = self.store.save_body(key.0, &key.1, key.2, t.as_deref(), h.as_deref());
            done += 1;
        }
        done
    }

    pub fn is_flagged(&self, key: &Key) -> bool {
        self.store.message(key.0, &key.1, key.2).is_some_and(|m| m.flagged)
    }

    /// newest inbox texts ahead of time ; failing server ends that account's turn
    pub fn prefetch(&self, limit: usize, stop: impl Fn() -> bool) -> usize {
        let mut done = 0;
        for account in self.store.accounts() {
            for inbox in self.store.folders(Some(account.id)).into_iter().filter(|f| f.role == "inbox") {
                for m in self.store.messages(Some(account.id), Some(&inbox.name), limit) {
                    if stop() {
                        return done;
                    }
                    if m.fetched() {
                        continue;
                    }
                    let Ok((t, h)) = self.source.body(&account, &inbox.name, m.uid, true) else { break };
                    let _ = self.store.save_body(account.id, &inbox.name, m.uid, t.as_deref(), h.as_deref());
                    done += 1;
                }
            }
        }
        done
    }

    pub fn open(&self, key: &Key, load_images: bool, mark_seen: bool) -> AppResult<MessageRecord> {
        let (aid, folder, uid) = (key.0, key.1.as_str(), key.2);
        let gone = || AppError::NotFound("That message is gone.".into());
        let mut m = self.store.message(aid, folder, uid).ok_or_else(gone)?;
        if !m.fetched() {
            let account = self.store.accounts().into_iter().find(|a| a.id == aid).ok_or_else(|| AppError::NotFound("That account is gone.".into()))?;
            let (t, h) = self.source.body(&account, folder, uid, false).map_err(|e| AppError::Source(format!("{}: {}", account.name, e.message())))?;
            self.store.save_body(aid, folder, uid, t.as_deref(), h.as_deref())?;
            m = self.store.message(aid, folder, uid).ok_or_else(gone)?;
        }
        if mark_seen && !m.seen {
            self.store.set_seen(aid, folder, uid, true)?;
            m.seen = true;
        }
        Ok(self.record_of(&m, load_images))
    }

    fn record_of(&self, m: &Message, load_images: bool) -> MessageRecord {
        let key = (m.account_id, m.folder.clone(), m.uid, load_images);
        let cleaned = m.body_html.as_ref().map(|h| {
            let mut c = self.cleaned.lock().unwrap();
            if let Some(found) = c.0.get(&key) {
                return found.clone();
            }
            let made = clean_mail(h, load_images);
            c.0.insert(key.clone(), made.clone());
            c.1.push_back(key.clone());
            while c.1.len() > CLEANED_KEPT {
                if let Some(old) = c.1.pop_front() {
                    c.0.remove(&old);
                }
            }
            made
        });
        message_record(m, cleaned)
    }

    pub fn set_seen(&self, key: &Key, seen: bool) -> AppResult {
        self.store.set_seen(key.0, &key.1, key.2, seen)
    }

    // ---- changes user asks for ----

    /// every message of list here, not only shown ones
    pub fn all_keys(&self, account_id: Option<i64>, folder: Option<&str>) -> Vec<Key> {
        self.store.messages(account_id, folder, 1_000_000).iter().map(|m| m.key()).collect()
    }

    /// mark here now ; ret = changed -> `push_seen` on worker
    pub fn mark_seen(&self, keys: &[Key], seen: bool) -> Vec<Key> {
        let mut changed = Vec::new();
        for k in keys {
            if let Some(m) = self.store.message(k.0, &k.1, k.2) {
                if m.seen != seen && self.store.set_seen(k.0, &k.1, k.2, seen).is_ok() {
                    changed.push(k.clone());
                }
            }
        }
        changed
    }

    pub fn push_seen(&self, keys: &[Key], seen: bool) -> Vec<String> {
        self.push(keys, |a, f, uids| self.source.set_seen(a, f, uids, seen))
    }

    /// off list here now ; ret = plan for `push_delete` (trash "" = already in trash | none)
    pub fn delete(&self, keys: &[Key]) -> Vec<(i64, String, i64, String)> {
        let trash: HashMap<i64, String> = self.store.folders(None).into_iter().filter(|f| f.role == "trash").map(|f| (f.account_id, f.name)).collect();
        let mut plan = Vec::new();
        for ((aid, folder), uids) in by_folder(keys) {
            let _ = self.store.delete_messages(aid, &folder, &uids);
            let to = trash.get(&aid).cloned().unwrap_or_default();
            for u in uids {
                plan.push((aid, folder.clone(), u, if to == folder { String::new() } else { to.clone() }));
            }
        }
        plan
    }

    pub fn push_delete(&self, plan: &[(i64, String, i64, String)]) -> Vec<String> {
        let trash: HashMap<Key, String> = plan.iter().map(|(a, f, u, t)| ((*a, f.clone(), *u), t.clone())).collect();
        let keys: Vec<Key> = plan.iter().map(|(a, f, u, _)| (*a, f.clone(), *u)).collect();
        self.push(&keys, |a, f, uids| {
            let t = trash.get(&(a.id, f.to_string(), uids[0])).cloned().unwrap_or_default();
            self.source.delete(a, f, uids, if t.is_empty() { None } else { Some(&t) })
        })
    }

    fn push(&self, keys: &[Key], change: impl Fn(&Account, &str, &[i64]) -> AppResult) -> Vec<String> {
        let accounts: HashMap<i64, Account> = self.store.accounts().into_iter().map(|a| (a.id, a)).collect();
        let mut problems = Vec::new();
        for ((aid, folder), uids) in by_folder(keys) {
            let Some(a) = accounts.get(&aid) else { continue };
            if let Err(e) = change(a, &folder, &uids) {
                problems.push(format!("{}: {}", a.name, e.message()));
            }
        }
        problems
    }

    /// conversation of these keys as now (after read | flag)
    pub fn thread_for(&self, keys: &[Key]) -> Option<ThreadRecord> {
        let found: Vec<Message> = keys.iter().filter_map(|k| self.store.message(k.0, &k.1, k.2)).collect();
        group(&found).first().map(thread_record)
    }

    pub fn toggle_flag(&self, key: &Key) -> AppResult<bool> {
        let m = self.store.message(key.0, &key.1, key.2).ok_or_else(|| AppError::NotFound("That message is gone.".into()))?;
        self.store.set_flagged(key.0, &key.1, key.2, !m.flagged)?;
        Ok(!m.flagged)
    }

    pub fn close(&self) {
        self.source.close();
    }
}

fn first_name(a: &Address) -> String {
    if a.name.is_empty() {
        return a.email.split('@').next().unwrap_or("").to_string();
    }
    let words: Vec<&str> = a.display().split_whitespace().collect();
    words.iter().find(|w| !w.ends_with('.')).or(words.first()).map(|w| w.to_string()).unwrap_or_default()
}

pub fn thread_record(t: &Thread) -> ThreadRecord {
    let last = t.latest();
    let people: Vec<String> = t.participants().iter().take(3).map(first_name).collect();
    ThreadRecord { id: t.id.clone(), account_id: last.account_id, subject: if t.subject().is_empty() { "(no subject)".into() } else { t.subject().into() },
                   people: people.join(", "), snippet: last.snippet.clone(), latest: last.sent, unread: t.unread(), count: t.messages.len(), flagged: t.flagged(),
                   has_attachments: t.messages.iter().any(|m| m.has_attachments), keys: t.messages.iter().map(|m| m.key()).collect(),
                   sender: last.sender.display().into(), sender_email: last.sender.email.clone() }
}

fn message_record(m: &Message, cleaned: Option<Cleaned>) -> MessageRecord {
    let join = |v: &[Address]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ");
    let (html, text, blocked, links, images, shown) = match cleaned {
        Some(c) => {
            let text = match &m.body_text {
                Some(t) if !t.is_empty() => t.clone(),
                _ => text_of(m.body_html.as_deref().unwrap_or("")),
            };
            let shown = blocks(&c.html);
            (c.html, text, c.blocked_images, c.links, c.images, shown)
        }
        None => {
            let text = m.body_text.clone().unwrap_or_default();
            let html = format!("<p>{}</p>", escape(&text).replace('\n', "<br>"));
            let shown = text_blocks(&text);
            (html, text, 0, vec![], vec![], shown)
        }
    };
    MessageRecord { account_id: m.account_id, folder: m.folder.clone(), uid: m.uid, subject: if m.subject.is_empty() { "(no subject)".into() } else { m.subject.clone() },
                    sender: m.sender.display().into(), sender_email: m.sender.email.clone(), to: join(&m.to), cc: join(&m.cc), sent: m.sent, seen: m.seen,
                    flagged: m.flagged, html, text, blocked_images: blocked, links, images, blocks: shown }
}
