//! messages -> conversations (= python `domain/threading.py`): ids replies point at, else subject - "Re:"

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::model::{Message, Thread};

static PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*((re|fwd?|r|i|aw|wg|sv)\s*(\[\d+\])?\s*:\s*)+").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

pub fn base_subject(subject: &str) -> String {
    PREFIX.replace(subject, "").trim().to_string()
}

fn subject_key(m: &Message) -> String {
    SPACES.replace_all(&base_subject(&m.subject), " ").to_lowercase()
}

/// threads, newest activity first
pub fn group(messages: &[Message]) -> Vec<Thread> {
    let n = messages.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (i, m) in messages.iter().enumerate() {
        if !m.message_id.is_empty() {
            by_id.entry(m.message_id.as_str()).or_insert(i);
        }
    }
    let mut by_subject: HashMap<String, usize> = HashMap::new();
    for (i, m) in messages.iter().enumerate() {
        let mut linked = false;
        for r in m.references.iter().chain(std::iter::once(&m.in_reply_to)) {
            if let Some(&j) = by_id.get(r.as_str()).filter(|_| !r.is_empty()) {
                if j != i {
                    let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                    parent[a] = b;
                    linked = true;
                }
            }
        }
        let key = subject_key(m);
        // reply w/o usable refs (stripped by some clients) still joins its subject
        if !linked && PREFIX.is_match(&m.subject) && !key.is_empty() {
            if let Some(&j) = by_subject.get(&key) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                parent[a] = b;
            }
        }
        by_subject.entry(key).or_insert(i);
    }
    let mut order: Vec<usize> = Vec::new();
    let mut groups: HashMap<usize, Vec<Message>> = HashMap::new();
    for (i, m) in messages.iter().enumerate() {
        let root = find(&mut parent, i);
        if !groups.contains_key(&root) {
            order.push(root);
        }
        groups.entry(root).or_default().push(m.clone());
    }
    let mut threads: Vec<Thread> = order.into_iter().map(|r| {
        let mut members = groups.remove(&r).unwrap();
        members.sort_by_key(|m| m.sent);
        let f = &members[0];
        let id = if f.message_id.is_empty() { format!("{}:{}:{}", f.account_id, f.folder, f.uid) } else { f.message_id.clone() };
        Thread { id, messages: members }
    }).collect();
    // python sort(reverse=True) = stable, equal keys keep order
    threads.sort_by(|a, b| b.latest().sent.cmp(&a.latest().sent));
    threads
}
