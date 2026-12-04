//! writing mail: reply targets, quoting, checking input (= python `domain/outgoing.py`)

use std::sync::LazyLock;

use chrono::NaiveDateTime;
use regex::Regex;

use super::addresses::get_addresses;
use super::errors::ValidationError;
use super::model::Address;

static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[^@\s<>,;"]+@[^@\s<>,;"]+\.[^@\s<>,;"]+$"#).unwrap());

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Outgoing {
    pub sender: Address,
    pub to: Vec<Address>,
    pub subject: String,
    pub text: String,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub in_reply_to: String,
    pub references: Vec<String>,
}

impl Outgoing {
    /// bcc here, never in headers
    pub fn recipients(&self) -> Vec<Address> {
        self.to.iter().chain(&self.cc).chain(&self.bcc).cloned().collect()
    }
}

fn bad(what: &str) -> ValidationError {
    ValidationError(format!("“{what}” doesn't look like an email address."))
}

/// commas | semicolons ; line break = err (could smuggle a header)
pub fn parse_recipients(text: &str) -> Result<Vec<Address>, ValidationError> {
    if text.contains('\r') || text.contains('\n') {
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        return Err(bad(&flat.chars().take(40).collect::<String>()));
    }
    let mut found = Vec::new();
    for part in text.split(';') {
        if part.replace(',', " ").trim().is_empty() {
            continue;
        }
        let mut got = get_addresses(part);
        // python strict getaddresses: commas != addresses -> one empty address
        if got.len() != super::addresses::parts(part).len() {
            got.clear();
        }
        if got.is_empty() {
            got.push((String::new(), String::new()));
        }
        for (name, email) in got {
            let email = email.trim().to_string();
            if !EMAIL.is_match(&email) {
                let what = if !email.is_empty() { email.clone() } else if !name.is_empty() { name.clone() } else { part.to_string() };
                return Err(bad(what.trim()));
            }
            found.push(Address { email, name: name.trim().to_string() });
        }
    }
    Ok(found)
}

pub fn check_outgoing(to: &[Address], cc: &[Address], bcc: &[Address]) -> Result<(), ValidationError> {
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(ValidationError("Add at least one recipient.".into()));
    }
    Ok(())
}

fn prefixed(subject: &str, prefix: &str) -> String {
    let subject = subject.trim();
    let re = Regex::new(&format!(r"(?i)^{prefix}\s*:")).unwrap();
    if re.is_match(subject) {
        return subject.to_string();
    }
    let s = format!("{prefix}: {subject}");
    s.trim_end_matches([':', ' ']).trim().to_string()
}

pub fn reply_subject(subject: &str) -> String {
    prefixed(subject, "Re")
}

pub fn forward_subject(subject: &str) -> String {
    prefixed(subject, "Fwd")
}

fn python_lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

pub fn quote(text: &str, who: &str, when: NaiveDateTime) -> String {
    let t = text.trim();
    let mut lines = python_lines(t);
    if lines.is_empty() {
        lines.push("");
    }
    let body: Vec<String> = lines.iter().map(|l| if l.trim().is_empty() { ">".to_string() } else { format!("> {l}") }).collect();
    format!("\n\nOn {}, {}, {who} wrote:\n{}\n", when.format("%d %b %Y"), when.format("%H:%M"), body.join("\n"))
}

/// (to, cc) of a reply ; everyone -> others too, never user
pub fn reply_recipients(sender: &Address, to: &[Address], cc: &[Address], me: &str, everyone: bool) -> (Vec<Address>, Vec<Address>) {
    if !everyone {
        return (vec![sender.clone()], vec![]);
    }
    let mut seen = std::collections::HashSet::from([sender.email.to_lowercase(), me.trim().to_lowercase()]);
    let mut out_to = vec![sender.clone()];
    let mut out_cc = vec![];
    for a in to {
        if seen.insert(a.email.to_lowercase()) {
            out_to.push(a.clone());
        }
    }
    for a in cc {
        if seen.insert(a.email.to_lowercase()) {
            out_cc.push(a.clone());
        }
    }
    (out_to, out_cc)
}

pub fn forwarded(text: &str, sender: &Address, when: NaiveDateTime, subject: &str, to: &[Address]) -> String {
    let head = ["---------- Forwarded message ----------".to_string(), format!("From: {sender}"), format!("Date: {}", when.format("%d %b %Y, %H:%M")),
                format!("Subject: {subject}"), format!("To: {}", to.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", "))];
    format!("\n\n{}\n\n{}\n", head.join("\n"), text.trim())
}
