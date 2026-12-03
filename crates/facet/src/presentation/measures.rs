//! lengths, areas, weights as text: chosen unit + decimals (= python `presentation/measures.py`)
//! `unit` = what the model's numbers mean + what readings show (changing it re-labels, no rescale)

use crate::application::units::{convert, UNITS};

pub const DECIMAL_CHOICES: [usize; 4] = [1, 2, 3, 4];

#[derive(Clone, Debug, PartialEq)]
pub struct Measures {
    pub unit: String,
    pub decimals: usize,
    /// set by the window: (unit, decimals) changed => save
    pub changed: bool,
}

impl Measures {
    pub fn new(unit: Option<String>, decimals: Option<usize>) -> Self {
        let unit = unit.filter(|u| UNITS.contains(&u.as_str())).unwrap_or_else(|| "mm".into());
        let decimals = decimals.filter(|d| DECIMAL_CHOICES.contains(d)).unwrap_or(2);
        Measures { unit, decimals, changed: false }
    }

    pub fn set_unit(&mut self, unit: &str) {
        self.unit = if UNITS.contains(&unit) { unit.into() } else { "mm".into() };
        self.changed = true;
    }

    pub fn set_decimals(&mut self, d: usize) {
        self.decimals = if DECIMAL_CHOICES.contains(&d) { d } else { 2 };
        self.changed = true;
    }

    fn comma() -> bool {
        !matches!(quezka_kit::i18n::language(), quezka_kit::i18n::Lang::En)
    }

    /// locale number: `1,234.50` | `1.234,50`
    pub fn number_with(value: f64, places: usize) -> String {
        let value = if value.abs() < 0.5 * 10f64.powi(-(places as i32)) { 0.0 } else { value }; // never "-0.00"
        let text = format!("{:.*}", places, value.abs());
        let (int, frac) = text.split_once('.').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((text.clone(), None));
        let (group, point) = if Self::comma() { ('.', ',') } else { (',', '.') };
        let mut grouped = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % 3 == 0 {
                grouped.push(group);
            }
            grouped.push(c);
        }
        let sign = if value < 0.0 { "-" } else { "" };
        match frac {
            Some(f) => format!("{sign}{grouped}{point}{f}"),
            None => format!("{sign}{grouped}"),
        }
    }

    pub fn number(&self, value: f64) -> String {
        Self::number_with(value, self.decimals)
    }
    pub fn length(&self, v: f64) -> String {
        format!("{} {}", self.number(v), self.unit)
    }
    pub fn area(&self, v: f64) -> String {
        format!("{} {}²", self.number(v), self.unit)
    }
    pub fn volume(&self, v: f64) -> String {
        let mut text = format!("{} {}³", self.number(v), self.unit);
        if self.unit == "mm" {
            text += &format!("  ({} cm³)", self.number(v / 1000.0));
        }
        text
    }
    pub fn weight(&self, grams: f64) -> String {
        if grams >= 1000.0 {
            format!("{} kg", self.number(grams / 1000.0))
        } else {
            format!("{} g", Self::number_with(grams, if grams >= 10.0 { 1 } else { 2 }))
        }
    }
    pub fn angle(&self, deg: f64) -> String {
        format!("{}°", self.number(deg))
    }
    pub fn point(&self, p: [f64; 3]) -> String {
        format!("X {}  Y {}  Z {}", self.number(p[0]), self.number(p[1]), self.number(p[2]))
    }
    pub fn bytes(&self, size: u64) -> String {
        let mut s = size as f64;
        for unit in ["B", "KB", "MB", "GB"] {
            if s < 1024.0 || unit == "GB" {
                return if unit == "B" { format!("{size} B") } else { format!("{} {unit}", Self::number_with(s, 1)) };
            }
            s /= 1024.0;
        }
        String::new()
    }
    pub fn count(&self, n: usize) -> String {
        Self::number_with(n as f64, 0)
    }
    pub fn convert(&self, v: f64, source: &str) -> f64 {
        convert(v, source, &self.unit)
    }
}
