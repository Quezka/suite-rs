//! sending over smtp, password | oauth token (= python `infrastructure/smtp_sender.py`) ; only writer to the world, only on Send

use std::sync::Arc;

use base64::Engine;
use chrono::Local;

use super::imap::xoauth2;
use super::tls::{connect, tcp, wrap, Conn, Stream};
use crate::application::errors::{AppError, AppResult};
use crate::application::ports::{MailSender, OAuthClient};
use crate::domain::model::{Account, Address};
use crate::domain::outgoing::Outgoing;
use crate::domain::providers::smtp_for;

fn b64(s: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(s)
}

/// rfc 2047 when not plain ascii
fn encode_words(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) {
        s.to_string()
    } else {
        format!("=?utf-8?b?{}?=", b64(s.as_bytes()))
    }
}

/// python `formataddr((name, email))`
pub fn format_addr(a: &Address) -> String {
    if a.name.is_empty() {
        return a.email.clone();
    }
    let ascii = a.name.chars().all(|c| c.is_ascii() && !c.is_ascii_control());
    if !ascii {
        return format!("{} <{}>", encode_words(&a.name), a.email);
    }
    let special = a.name.chars().any(|c| "()<>@,:;.\"[]\\".contains(c));
    if special { format!("\"{}\" <{}>", a.name.replace('\\', "\\\\").replace('"', "\\\""), a.email) } else { format!("{} <{}>", a.name, a.email) }
}

fn random_hex(n: usize) -> String {
    let mut buf = vec![0u8; n];
    let _ = getrandom::getrandom(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// rfc 822 message ; bcc never in headers
pub fn build_message(account: &Account, mail: &Outgoing) -> Vec<u8> {
    let domain = account.address.rsplit('@').next().unwrap_or("localhost");
    let now = Local::now();
    let mut h = vec![
        format!("Message-ID: <{}.{}.{}@{domain}>", now.timestamp_micros(), std::process::id(), random_hex(8)),
        format!("Date: {}", now.to_rfc2822()),
        format!("From: {}", format_addr(&mail.sender)),
        format!("To: {}", mail.to.iter().map(format_addr).collect::<Vec<_>>().join(", ")),
    ];
    if !mail.cc.is_empty() {
        h.push(format!("Cc: {}", mail.cc.iter().map(format_addr).collect::<Vec<_>>().join(", ")));
    }
    h.push(format!("Subject: {}", encode_words(&mail.subject)));
    if !mail.in_reply_to.is_empty() {
        h.push(format!("In-Reply-To: {}", mail.in_reply_to));
    }
    if !mail.references.is_empty() {
        h.push(format!("References: {}", mail.references.join(" ")));
    }
    h.push("MIME-Version: 1.0".into());
    h.push("Content-Type: text/plain; charset=\"utf-8\"".into());
    let text = mail.text.replace("\r\n", "\n");
    let body = if text.is_ascii() && text.lines().all(|l| l.len() <= 998) {
        h.push("Content-Transfer-Encoding: 7bit".into());
        let mut t = text.replace('\n', "\r\n");
        if !t.ends_with("\r\n") {
            t.push_str("\r\n");
        }
        t
    } else {
        h.push("Content-Transfer-Encoding: base64".into());
        let enc = b64(text.as_bytes());
        enc.as_bytes().chunks(76).map(|c| format!("{}\r\n", std::str::from_utf8(c).unwrap())).collect()
    };
    format!("{}\r\n\r\n{}", h.join("\r\n"), body).into_bytes()
}

struct Smtp {
    conn: Conn,
}

impl Smtp {
    /// (code, text) ; multi-line replies joined
    fn reply(&mut self) -> Result<(u16, String), String> {
        let mut text = String::new();
        loop {
            let line = self.conn.line().map_err(|e| e.to_string())?;
            let l = String::from_utf8_lossy(&line).trim_end().to_string();
            let code: u16 = l.get(..3).and_then(|c| c.parse().ok()).ok_or_else(|| format!("odd answer: {l}"))?;
            text.push_str(l.get(4..).unwrap_or(""));
            if l.as_bytes().get(3) != Some(&b'-') {
                return Ok((code, text));
            }
            text.push('\n');
        }
    }
    fn cmd(&mut self, line: &str, ok: &[u16]) -> Result<String, String> {
        self.conn.send(format!("{line}\r\n").as_bytes()).map_err(|e| e.to_string())?;
        let (code, text) = self.reply()?;
        if ok.contains(&code) { Ok(text) } else { Err(format!("{code} {}", text.trim())) }
    }
}

pub struct SmtpSender {
    pub oauth: Option<Arc<dyn OAuthClient>>,
}

impl SmtpSender {
    fn open(host: &str, port: u16) -> Result<Smtp, String> {
        let stream = if port == 465 { connect(host, port).map_err(|e| e.to_string())? } else { Stream::Plain(tcp(host, port).map_err(|e| e.to_string())?) };
        let mut s = Smtp { conn: Conn::new(stream) };
        let (code, text) = s.reply()?;
        if code != 220 {
            return Err(format!("{code} {text}"));
        }
        s.cmd("EHLO missive.localdomain", &[250])?;
        if port != 465 {
            // never sign in unencrypted
            s.cmd("STARTTLS", &[220])?;
            let Stream::Plain(sock) = s.conn.into_stream() else { unreachable!() };
            s = Smtp { conn: Conn::new(wrap(host, sock).map_err(|e| e.to_string())?) };
            s.cmd("EHLO missive.localdomain", &[250])?;
        }
        Ok(s)
    }
}

impl MailSender for SmtpSender {
    fn send(&self, account: &Account, secret: &str, mail: &Outgoing) -> AppResult<Vec<u8>> {
        let (host, port) = if account.smtp_host.is_empty() { smtp_for(&account.host, &account.auth, &account.address) } else { (account.smtp_host.clone(), account.smtp_port) };
        let raw = build_message(account, mail);
        let user = if account.username.is_empty() { account.address.clone() } else { account.username.clone() };
        let token = if account.auth == "password" {
            None
        } else {
            let Some(o) = &self.oauth else { return Err(AppError::Source("This sign-in isn't set up yet: add its client ID (see docs/OAUTH.md).".into())) };
            Some(o.access_token(&account.auth, secret)?)
        };
        let fail = |e: String| AppError::Source(format!("{}: couldn't send ({e})", account.name));
        let mut s = Self::open(&host, port as u16).map_err(fail)?;
        let run = |s: &mut Smtp| -> Result<(), String> {
            match &token {
                None => {
                    let plain = b64(format!("\0{user}\0{secret}").as_bytes());
                    s.cmd(&format!("AUTH PLAIN {plain}"), &[235]).map_err(|e| format!("the server refused the sign-in ({e})"))?;
                }
                Some(t) => {
                    if let Err(e) = s.cmd(&format!("AUTH XOAUTH2 {}", xoauth2(&user, t)), &[235]) {
                        // 334 = error details follow: empty answer
                        if e.starts_with("334") {
                            let _ = s.cmd("", &[235]);
                        }
                        return Err(format!("the server refused the sign-in ({e})"));
                    }
                }
            }
            s.cmd(&format!("MAIL FROM:<{}>", mail.sender.email), &[250]).map_err(|e| format!("the server refused the sender address ({e})"))?;
            let mut refused = vec![];
            for r in mail.recipients() {
                if s.cmd(&format!("RCPT TO:<{}>", r.email), &[250, 251]).is_err() {
                    refused.push(r.email.clone());
                }
            }
            if !refused.is_empty() {
                return Err(format!("the server refused these recipients: {}", refused.join(", ")));
            }
            s.cmd("DATA", &[354])?;
            // dot-stuffing
            let mut data = Vec::with_capacity(raw.len() + 8);
            for line in raw.split_inclusive(|b| *b == b'\n') {
                if line.starts_with(b".") {
                    data.push(b'.');
                }
                data.extend_from_slice(line);
            }
            data.extend_from_slice(b".\r\n");
            s.conn.send(&data).map_err(|e| e.to_string())?;
            let (code, text) = s.reply()?;
            if code != 250 {
                return Err(format!("{code} {text}"));
            }
            Ok(())
        };
        let r = run(&mut s);
        let _ = s.cmd("QUIT", &[221]);
        r.map_err(fail)?;
        Ok(raw)
    }
}
