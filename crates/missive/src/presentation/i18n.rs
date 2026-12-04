//! missive words: table @ `messages.rs` (generated from python catalogues), rules @ `quezka_kit::i18n`

use quezka_kit::i18n::language;

use super::messages::{MESSAGES, PLURALS};

quezka_kit::translations!(MESSAGES);

pub fn plural(n: usize, word: &str, many: Option<&str>) -> String {
    quezka_kit::i18n::plural(PLURALS, language(), n as i64, word, many)
}


