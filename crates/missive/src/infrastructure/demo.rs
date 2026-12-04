//! made-up mailbox: try app w/o server (= python `infrastructure/demo_source.py`)

use std::sync::Mutex;

use chrono::{Duration, NaiveDateTime, Timelike};

use crate::application::errors::AppResult;
use crate::application::ports::{MailSender, MailSource};
use crate::domain::model::{Account, Address, Folder, Message};
use crate::domain::outgoing::Outgoing;

pub fn school() -> Account {
    Account::new("School", "student@school.example", "imap.school.example", "#0066ff")
}

pub fn home() -> Account {
    Account::new("Home", "me@example.org", "imap.example.org", "#30a46c")
}

const BODY_HTML: &str = "<p>Hi everyone,</p><p>The <b>ER diagram</b> homework is due on Friday. Please read the notes at <a href=\"https://school.example/notes\">the course page</a> first.</p><img src=\"https://tracker.example/pixel.gif\" width=\"1\" height=\"1\"><script>alert(\"not here\")</script><p>Thanks,<br>Prof. Rossi</p>";

#[derive(Default)]
struct M<'a> {
    seen: bool,
    flagged: bool,
    reply_to: &'a str,
    refs: &'a [&'a str],
    mid: &'a str,
    html: Option<&'a str>,
    attachments: bool,
}

#[allow(clippy::too_many_arguments)]
fn m(a: i64, folder: &str, uid: i64, days_ago: i64, hour: u32, subject: &str, who: &str, email: &str, text: &str, o: M, now: NaiveDateTime) -> Message {
    let sent = (now - Duration::days(days_ago)).with_hour(hour).unwrap().with_minute(((uid * 7) % 60) as u32).unwrap().with_second(0).unwrap().with_nanosecond(0).unwrap();
    Message { account_id: a, folder: folder.into(), uid, subject: subject.into(), sender: Address::new(email, who), sent, to: vec![Address::new("me@example.org", "Me")], cc: vec![],
              message_id: if o.mid.is_empty() { format!("<{a}-{folder}-{uid}@demo>") } else { o.mid.into() }, in_reply_to: o.reply_to.into(),
              references: o.refs.iter().map(|s| s.to_string()).collect(), snippet: text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect(),
              seen: o.seen, flagged: o.flagged, has_attachments: o.attachments, body_text: Some(text.into()), body_html: o.html.map(str::to_string), id: None }
}

pub struct DemoSource {
    pub now: NaiveDateTime,
    pub changes: Mutex<Vec<String>>,
}

impl DemoSource {
    pub fn new(now: NaiveDateTime) -> Self {
        DemoSource { now, changes: Mutex::new(vec![]) }
    }

    fn all(&self, account: &Account) -> Vec<Message> {
        let (n, a) = (self.now, account.id);
        let seen = M { seen: true, ..Default::default() };
        if account.name == "School" {
            return vec![
                m(a, "INBOX", 1, 6, 9, "ER diagram homework", "Prof. Rossi", "rossi@school.example", "Hi everyone, the ER diagram homework is due on Friday.",
                  M { mid: "<hw1@school>", html: Some(BODY_HTML), ..Default::default() }, n),
                m(a, "INBOX", 2, 5, 14, "Re: ER diagram homework", "Giulia", "giulia@school.example", "Can we use crow's foot notation or only Chen?",
                  M { seen: true, reply_to: "<hw1@school>", refs: &["<hw1@school>"], mid: "<hw2@school>", ..Default::default() }, n),
                m(a, "INBOX", 3, 5, 16, "Re: ER diagram homework", "Prof. Rossi", "rossi@school.example", "Both are fine, as long as you say which one you used.",
                  M { reply_to: "<hw2@school>", refs: &["<hw1@school>", "<hw2@school>"], mid: "<hw3@school>", ..Default::default() }, n),
                m(a, "INBOX", 4, 2, 11, "Class trip: permission slip", "Secretary", "office@school.example", "Please return the signed permission slip by Monday.",
                  M { flagged: true, attachments: true, ..Default::default() }, n),
                m(a, "INBOX", 5, 1, 8, "Timetable change for Thursday", "Vice principal", "vp@school.example", "Thursday's first lesson moves to room B12.", M::default(), n),
                m(a, "Sent", 1, 5, 15, "Re: ER diagram homework", "Me", "me@example.org", "Thank you, I'll use Chen.",
                  M { seen: true, reply_to: "<hw3@school>", refs: &["<hw1@school>"], ..Default::default() }, n),
            ];
        }
        vec![
            m(a, "INBOX", 1, 3, 10, "Your parcel is on its way", "Post Office", "noreply@post.example", "Your parcel will arrive on Thursday between 9 and 12.", M::default(), n),
            m(a, "INBOX", 2, 1, 19, "Dinner on Saturday?", "Marco", "marco@example.org", "We're thinking pizza at 8. Are you in?", M { flagged: true, ..Default::default() }, n),
            m(a, "INBOX", 3, 0, 7, "Weekly newsletter", "Maker Weekly", "news@maker.example", "This week: a coin sorter built on a Raspberry Pi.", M::default(), n),
            m(a, "Archive", 1, 30, 12, "Receipt for your order", "Shop", "orders@shop.example", "Thank you for your order.", seen, n),
        ]
    }
}

impl MailSource for DemoSource {
    fn folders(&self, account: &Account) -> AppResult<Vec<Folder>> {
        Ok(vec![Folder::new(account.id, "INBOX", "inbox"), Folder::new(account.id, "Sent", "sent"), Folder::new(account.id, "Archive", "archive")])
    }
    fn headers(&self, account: &Account, folder: &str, after_uid: i64) -> AppResult<Vec<Message>> {
        Ok(self.all(account).into_iter().filter(|m| m.folder == folder && m.uid > after_uid).map(|m| Message { body_text: None, body_html: None, ..m }).collect())
    }
    fn body(&self, account: &Account, folder: &str, uid: i64, _background: bool) -> AppResult<(Option<String>, Option<String>)> {
        Ok(self.all(account).into_iter().find(|m| m.folder == folder && m.uid == uid).map_or((None, None), |m| (m.body_text, m.body_html)))
    }
    fn check(&self, _account: &Account, _secret: &str) -> AppResult {
        Ok(())
    }
    fn save_sent(&self, _account: &Account, _folder: &str, _raw: &[u8]) -> AppResult {
        Ok(())
    }
    fn set_seen(&self, account: &Account, folder: &str, uids: &[i64], seen: bool) -> AppResult {
        self.changes.lock().unwrap().push(format!("{} {} {folder} {uids:?}", if seen { "seen" } else { "unseen" }, account.id));
        Ok(())
    }
    fn delete(&self, account: &Account, folder: &str, uids: &[i64], trash: Option<&str>) -> AppResult {
        self.changes.lock().unwrap().push(format!("delete {} {folder} {uids:?} {trash:?}", account.id));
        Ok(())
    }
}

/// sends nothing anywhere
#[derive(Default)]
pub struct DemoSender {
    pub sent: Mutex<Vec<Outgoing>>,
}

impl MailSender for DemoSender {
    fn send(&self, _account: &Account, _secret: &str, mail: &Outgoing) -> AppResult<Vec<u8>> {
        self.sent.lock().unwrap().push(mail.clone());
        Ok(vec![])
    }
}
