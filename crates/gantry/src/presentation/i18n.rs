//! gantry words: table @ `messages.rs` (generated from python catalogues), rules @ `quezka_kit::i18n`

use chrono::{Datelike, NaiveDate};
use quezka_kit::i18n::{language, Lang, Names, EN_NAMES};

use super::messages::{IT_NAMES, MESSAGES, PLURALS, RU_NAMES};

quezka_kit::translations!(MESSAGES);

pub fn plural(n: usize, word: &str, many: Option<&str>) -> String {
    quezka_kit::i18n::plural(PLURALS, language(), n as i64, word, many)
}

pub fn names() -> &'static Names {
    match language() {
        Lang::It => &IT_NAMES,
        Lang::Ru => &RU_NAMES,
        Lang::En => &EN_NAMES,
    }
}

pub fn month_name(d: NaiveDate) -> &'static str {
    names().months[d.month0() as usize]
}

pub fn month_short(d: NaiveDate) -> &'static str {
    names().months_short[d.month0() as usize]
}

pub fn weekday_short(d: NaiveDate) -> &'static str {
    names().weekdays_short[d.weekday().num_days_from_monday() as usize]
}

/// "Mon 5 Oct 2026"
pub fn day_text(d: NaiveDate) -> String {
    format!("{} {} {} {}", weekday_short(d), d.day(), month_short(d), d.year())
}
