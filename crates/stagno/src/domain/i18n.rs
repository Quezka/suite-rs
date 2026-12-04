//! english source strings, it/ru from `catalog.rs` (= python `stagno/core/i18n.py`)

use std::sync::atomic::{AtomicU8, Ordering};

use super::catalog::MESSAGES;

static LANG: AtomicU8 = AtomicU8::new(0);
pub const LANGS: [&str; 3] = ["en", "it", "ru"];

/// "it" | "ru" | else english ; from LC_ALL / LC_MESSAGES / LANG
pub fn detect_language(env: &dyn Fn(&str) -> Option<String>) -> String {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|k| env(k).filter(|v| !v.is_empty())).unwrap_or_default();
    let code: String = raw.to_lowercase().chars().take(2).collect();
    if LANGS[1..].contains(&code.as_str()) { code } else { "en".into() }
}

pub fn set_language(code: &str) {
    LANG.store(LANGS.iter().position(|l| *l == code).unwrap_or(0) as u8, Ordering::SeqCst);
}

pub fn language() -> &'static str {
    LANGS[LANG.load(Ordering::SeqCst) as usize]
}

pub fn t(text: &str) -> String {
    let i = LANG.load(Ordering::SeqCst);
    if i == 0 {
        return text.into();
    }
    MESSAGES.iter().find(|m| m.0 == text).map(|m| if i == 1 { m.1 } else { m.2 }).unwrap_or(text).to_string()
}

/// `t` + `{name}` filled
pub fn tf(text: &str, values: &[(&str, &str)]) -> String {
    let mut s = t(text);
    for (k, v) in values {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}
