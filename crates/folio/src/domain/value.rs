//! one stored value (sqlite's own kinds) + python-compatible text forms

use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Val {
    #[default]
    Null,
    Int(i64),
    Real(f64),
    Text(String),
}

impl Val {
    pub fn is_null(&self) -> bool {
        matches!(self, Val::Null)
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Val::Int(i) => Some(*i as f64),
            Val::Real(r) => Some(*r),
            _ => None,
        }
    }
    pub fn is_number(&self) -> bool {
        matches!(self, Val::Int(_) | Val::Real(_))
    }
    /// python `str(value)` ("" for none)
    pub fn text(&self) -> String {
        match self {
            Val::Null => String::new(),
            Val::Int(i) => i.to_string(),
            Val::Real(r) => py_float(*r),
            Val::Text(s) => s.clone(),
        }
    }
}

impl From<&str> for Val {
    fn from(s: &str) -> Self {
        Val::Text(s.into())
    }
}

/// python `repr(float)`
pub fn py_float(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let a = x.abs();
    if a != 0.0 && !(1e-4..1e16).contains(&a) {
        let s = format!("{x:e}");
        let (m, e) = s.split_once('e').unwrap();
        let e: i32 = e.parse().unwrap();
        let m = if m.contains('.') { m.to_string() } else { m.to_string() };
        return format!("{m}e{}{:02}", if e < 0 { "-" } else { "+" }, e.abs());
    }
    let s = format!("{x}");
    if s.contains('.') || s.contains("inf") { s } else { format!("{s}.0") }
}

/// python sort key for report rows: numbers, then text (casefolded), empty last
pub fn sort_cmp(a: &Val, b: &Val) -> Ordering {
    fn rank(v: &Val) -> u8 {
        match v {
            Val::Null => 2,
            Val::Int(_) | Val::Real(_) => 0,
            Val::Text(_) => 1,
        }
    }
    match rank(a).cmp(&rank(b)) {
        Ordering::Equal => match (a, b) {
            (Val::Text(x), Val::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
            _ if a.is_number() => a.as_f64().unwrap().partial_cmp(&b.as_f64().unwrap()).unwrap_or(Ordering::Equal),
            _ => Ordering::Equal,
        },
        o => o,
    }
}

/// python dict-key equality (1 == 1.0)
pub fn same_key(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (x, y) if x.is_number() && y.is_number() => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}
