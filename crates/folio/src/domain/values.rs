//! what a person typed -> value fitting a field type (= python `domain/values.py`)

use std::sync::LazyLock;

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use regex::Regex;

use super::schema::{FieldType, SYMBOL_CODES};
use super::value::Val;

#[derive(Clone, Debug, PartialEq)]
pub struct InvalidValueError(pub String);

fn bad(s: &str) -> InvalidValueError {
    InvalidValueError(s.into())
}

pub const TRUE: &[&str] = &["1", "true", "yes", "y", "si", "sì", "да", "vero", "on", "x", "✓"];
pub const FALSE: &[&str] = &["0", "false", "no", "n", "нет", "falso", "off"];

static DATE_FORMS: LazyLock<Vec<(Regex, [usize; 3])>> = LazyLock::new(|| {
    // (pattern, index of year, month, day)
    [(r"^(\d{4})-(\d{1,2})-(\d{1,2})$", [1, 2, 3]), (r"^(\d{1,2})/(\d{1,2})/(\d{4})$", [3, 2, 1]), (r"^(\d{1,2})\.(\d{1,2})\.(\d{4})$", [3, 2, 1]),
     (r"^(\d{1,2})-(\d{1,2})-(\d{4})$", [3, 2, 1]), (r"^(\d{4})/(\d{1,2})/(\d{1,2})$", [1, 2, 3])]
        .into_iter().map(|(p, i)| (Regex::new(p).unwrap(), i)).collect()
});
static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{1,2}):(\d{1,2})(?::(\d{1,2}))?$").unwrap());
static MONEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[€$£₽¥₹₺₴]|\b(?:EUR|USD|GBP|CHF|RUB|JPY|PLN|CZK|SEK|NOK|DKK|CAD|AUD|CNY|INR|TRY|UAH)\b|zł|Kč").unwrap());
static SIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[€$£₽¥₹₺₴]|zł|Kč|\b(EUR|USD|GBP|CHF|RUB|JPY|PLN|CZK)\b").unwrap());
static AMOUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^\d]*[+-]?\d[\d.,\s\x{a0}']*[^\d]*$").unwrap());
static PY_INT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[+-]?\d+(_\d+)*$").unwrap());

pub fn parse_date(text: &str) -> Result<NaiveDate, InvalidValueError> {
    let t = text.trim();
    for (re, [y, m, d]) in DATE_FORMS.iter() {
        if let Some(c) = re.captures(t) {
            let n = |i: usize| c[i].parse::<u32>().unwrap_or(0);
            if let Some(date) = NaiveDate::from_ymd_opt(n(*y) as i32, n(*m), n(*d)) {
                return Ok(date);
            }
        }
    }
    Err(bad("That isn't a date. Write it like 2026-10-20."))
}

pub fn parse_datetime(text: &str) -> Result<NaiveDateTime, InvalidValueError> {
    let t = text.trim().replace('T', " ");
    let (day, time) = t.split_once(' ').unwrap_or((&t, ""));
    let d = parse_date(day)?;
    if time.trim().is_empty() {
        return Ok(d.and_hms_opt(0, 0, 0).unwrap());
    }
    if let Some(c) = TIME.captures(time.trim()) {
        let n = |i: usize| c.get(i).map_or(0, |m| m.as_str().parse::<u32>().unwrap_or(99));
        if let Some(tm) = NaiveTime::from_hms_opt(n(1), n(2), n(3)) {
            return Ok(d.and_time(tm));
        }
    }
    Err(bad("That isn't a date and time. Write it like 2026-10-20 14:30."))
}

/// "€ 12,50" | "12.50 EUR" | "$3" -> number text only
pub fn strip_money(text: &str) -> String {
    MONEY.replace_all(text, "").replace('\u{a0}', " ").replace([' ', '\''], "")
}

fn py_float(t: &str) -> Option<f64> {
    let t = t.trim();
    if t.is_empty() {
        return None;
    }
    let t = if t.contains('_') { t.replace('_', "") } else { t.to_string() };
    t.parse::<f64>().ok()
}

/// 1234.5 | 3,5 | 1.234,50 | 1,234.50
pub fn parse_number(text: &str) -> Option<f64> {
    let mut t = strip_money(text);
    if t.contains(',') && t.contains('.') {
        let decimal = if t.rfind(',') > t.rfind('.') { ',' } else { '.' };
        let thousands = if decimal == ',' { '.' } else { ',' };
        t = t.replace(thousands, "").replace(decimal, ".");
    } else if t.contains(',') {
        t = if t.matches(',').count() == 1 { t.replace(',', ".") } else { t.replace(',', "") };
    } else if t.matches('.').count() > 1 {
        t = t.replace('.', "");
    }
    py_float(&t)
}

/// round(x, 4) like python (correctly rounded from the binary value)
pub fn round4(x: f64) -> f64 {
    format!("{x:.4}").parse().unwrap_or(x)
}

pub fn coerce(text: &str, ftype: FieldType) -> Result<Val, InvalidValueError> {
    if ftype.is_text() {
        return Ok(if text.is_empty() { Val::Null } else { Val::Text(text.into()) });
    }
    let t = text.trim();
    if t.is_empty() {
        return Ok(Val::Null);
    }
    match ftype {
        FieldType::Integer => {
            if PY_INT.is_match(t) {
                if let Ok(i) = t.replace('_', "").parse::<i64>() {
                    return Ok(Val::Int(i));
                }
            }
            let n = py_float(&t.replace(',', ".")).ok_or_else(|| bad("That isn't a whole number."))?;
            if !n.is_finite() || n != n.trunc() {
                return Err(bad("That isn't a whole number."));
            }
            Ok(Val::Int(n as i64))
        }
        FieldType::Number | FieldType::Currency => {
            let n = parse_number(t).ok_or_else(|| bad("That isn't a number."))?;
            if !n.is_finite() {
                return Err(bad("That isn't a number."));
            }
            Ok(Val::Real(if ftype == FieldType::Currency { round4(n) } else { n }))
        }
        FieldType::YesNo => {
            let low = t.to_lowercase();
            if TRUE.contains(&low.as_str()) {
                Ok(Val::Int(1))
            } else if FALSE.contains(&low.as_str()) {
                Ok(Val::Int(0))
            } else {
                Err(bad("Write yes or no."))
            }
        }
        FieldType::Date => Ok(Val::Text(parse_date(t)?.format("%Y-%m-%d").to_string())),
        FieldType::DateTime => Ok(Val::Text(parse_datetime(t)?.format("%Y-%m-%d %H:%M:%S").to_string())),
        _ => Err(bad("That value doesn't fit.")),
    }
}

fn nonempty(samples: &[String]) -> Vec<String> {
    samples.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// currency code if values are amounts w/ a currency sign, else ""
pub fn detect_currency(samples: &[String]) -> String {
    let values = nonempty(samples);
    if values.is_empty() {
        return String::new();
    }
    let mut codes = std::collections::BTreeSet::new();
    for v in &values {
        let Some(c) = SIGN.captures(v) else { return String::new() };
        if !AMOUNT.is_match(v) {
            return String::new();
        }
        let token = c.get(1).map_or_else(|| c[0].to_string(), |m| m.as_str().to_string());
        let code = if token.chars().count() == 3 && token.chars().all(char::is_alphabetic) {
            token.to_uppercase()
        } else {
            SYMBOL_CODES.iter().find(|(s, _)| *s == token).map(|(_, c)| c.to_string()).unwrap_or_default()
        };
        codes.insert(code);
    }
    if codes.len() == 1 && !codes.contains("") { codes.into_iter().next().unwrap() } else { String::new() }
}

/// narrowest type every sample fits (csv import)
pub fn guess_type(samples: &[String]) -> FieldType {
    let values = nonempty(samples);
    if values.is_empty() {
        return FieldType::Text;
    }
    let fits = |t: FieldType| values.iter().all(|v| coerce(v, t).is_ok());
    let all = |re: &str| {
        let r = Regex::new(re).unwrap();
        values.iter().all(|v| r.is_match(v))
    };
    if !detect_currency(&values).is_empty() && values.iter().all(|v| parse_number(v).is_some()) {
        return FieldType::Currency;
    }
    if values.iter().all(|v| ["yes", "no", "true", "false"].contains(&v.to_lowercase().as_str())) {
        return FieldType::YesNo;
    }
    let zero = Regex::new(r"^[+-]?0\d+$").unwrap();
    if values.iter().any(|v| zero.is_match(v)) {
        return FieldType::Text;
    }
    if all(r"^[+-]?\d+$") && fits(FieldType::Integer) {
        return FieldType::Integer;
    }
    if all(r"^[+-]?\d+([.,]\d+)?$") && fits(FieldType::Number) {
        return FieldType::Number;
    }
    if all(r"^(\d{4}-\d{2}-\d{2}|\d{1,2}[/.]\d{1,2}[/.]\d{4})$") && fits(FieldType::Date) {
        return FieldType::Date;
    }
    if all(r"^\d{4}-\d{2}-\d{2}[ T]\d{1,2}:\d{2}(:\d{2})?$") && fits(FieldType::DateTime) {
        return FieldType::DateTime;
    }
    if values.iter().any(|v| v.chars().count() > 200 || v.contains('\n')) {
        return FieldType::LongText;
    }
    FieldType::Text
}
