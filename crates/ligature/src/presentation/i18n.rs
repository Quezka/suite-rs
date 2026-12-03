//! ligature words: table @ `messages.rs` (generated from python catalogues), rules @ `quezka_kit::i18n`

use super::messages::{MESSAGES, PLURALS};

quezka_kit::translations!(MESSAGES);

/// `3 entities` | `3 сущности`
pub fn plural(n: usize, word: &str, many: Option<&str>) -> String {
    quezka_kit::i18n::plural(PLURALS, quezka_kit::i18n::language(), n as i64, word, many)
}
