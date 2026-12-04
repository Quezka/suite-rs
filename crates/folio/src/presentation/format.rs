//! stored value -> text people read, and back (= python `datasheet_format.py`)

use quezka_kit::i18n::{language, Lang};

use super::i18n::t;
use crate::application::records::{currency_symbol, FieldType, Val};

fn day_first() -> bool {
    !matches!(language(), Lang::En)
}

pub fn format_date(iso: &str) -> String {
    let d = iso.get(..10).unwrap_or(iso);
    match chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d") {
        Ok(date) if day_first() => date.format("%d/%m/%Y").to_string(),
        _ => d.to_string(),
    }
}

pub fn format_datetime(iso: &str) -> String {
    let s = iso.get(..19).unwrap_or(iso).replace('T', " ");
    match chrono::NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S") {
        Ok(dt) => format!("{} {}", format_date(iso), dt.format(if dt.format("%S").to_string() != "00" { "%H:%M:%S" } else { "%H:%M" })),
        Err(_) => iso.to_string(),
    }
}

fn group(int: &str, sep: char) -> String {
    let (sign, digits) = if let Some(d) = int.strip_prefix('-') { ("-", d) } else { ("", int) };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

pub fn format_money(v: f64, code: &str) -> String {
    let code = if code.is_empty() { "EUR" } else { code };
    let digits = if code == "JPY" { 0 } else { 2 };
    let s = format!("{:.*}", digits, v);
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let sym = currency_symbol(code);
    if day_first() {
        let n = if frac.is_empty() { group(int, '.') } else { format!("{},{frac}", group(int, '.')) };
        format!("{n} {sym}")
    } else {
        let n = if frac.is_empty() { group(int, ',') } else { format!("{}.{frac}", group(int, ',')) };
        format!("{sym}{n}")
    }
}

fn plain_float(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{v:.0}")
    } else {
        crate::application::records::py_float(v)
    }
}

pub fn format_cell(v: &Val, ftype: Option<FieldType>, currency: &str) -> String {
    match v {
        Val::Null => String::new(),
        _ if ftype == Some(FieldType::YesNo) => if v.as_f64().map(|x| x != 0.0).unwrap_or(!v.text().is_empty()) { t("Yes") } else { t("No") },
        Val::Int(_) | Val::Real(_) if ftype == Some(FieldType::Currency) => format_money(v.as_f64().unwrap(), currency),
        Val::Text(s) if ftype == Some(FieldType::Date) => format_date(s),
        Val::Text(s) if ftype == Some(FieldType::DateTime) => format_datetime(s),
        Val::Real(r) => plain_float(*r),
        other => other.text(),
    }
}

/// text while editing (what the field takes back)
pub fn edit_text(v: &Val, ftype: Option<FieldType>) -> String {
    match v {
        Val::Null => String::new(),
        Val::Text(s) if ftype == Some(FieldType::Date) => format_date(s),
        Val::Text(s) if ftype == Some(FieldType::DateTime) => format_datetime(s),
        Val::Real(r) => plain_float(*r),
        other => other.text(),
    }
}
