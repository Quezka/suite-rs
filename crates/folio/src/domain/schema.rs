//! tables, fields, relationships (= python `domain/schema.py`)

use super::value::{py_float, Val};

#[derive(Clone, Debug, PartialEq)]
pub struct SchemaError(pub String);

fn err(s: &str) -> SchemaError {
    SchemaError(s.into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldType {
    Text,
    LongText,
    Integer,
    Number,
    Currency,
    YesNo,
    Date,
    DateTime,
}

pub const FIELD_TYPES: [FieldType; 8] = [FieldType::Text, FieldType::LongText, FieldType::Integer, FieldType::Number, FieldType::Currency, FieldType::YesNo,
                                         FieldType::Date, FieldType::DateTime];

impl FieldType {
    pub fn key(self) -> &'static str {
        match self {
            FieldType::Text => "text",
            FieldType::LongText => "longtext",
            FieldType::Integer => "integer",
            FieldType::Number => "number",
            FieldType::Currency => "currency",
            FieldType::YesNo => "yesno",
            FieldType::Date => "date",
            FieldType::DateTime => "datetime",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        FIELD_TYPES.iter().copied().find(|t| t.key() == k)
    }
    pub fn declared(self) -> &'static str {
        match self {
            FieldType::Text => "TEXT",
            FieldType::LongText => "LONGTEXT",
            FieldType::Integer => "INTEGER",
            FieldType::Number => "REAL",
            FieldType::Currency => "CURRENCY",
            FieldType::YesNo => "BOOLEAN",
            FieldType::Date => "DATE",
            FieldType::DateTime => "DATETIME",
        }
    }
    pub fn is_numeric(self) -> bool {
        matches!(self, FieldType::Integer | FieldType::Number | FieldType::Currency)
    }
    pub fn is_text(self) -> bool {
        matches!(self, FieldType::Text | FieldType::LongText)
    }
    pub fn from_declared(declared: &str) -> Self {
        let d = declared.to_uppercase();
        if d.contains("CURRENCY") || d.contains("MONEY") {
            FieldType::Currency
        } else if d == "LONGTEXT" || d.contains("CLOB") {
            FieldType::LongText
        } else if d.contains("BOOL") {
            FieldType::YesNo
        } else if d.contains("DATETIME") || d.contains("TIMESTAMP") {
            FieldType::DateTime
        } else if d.contains("DATE") {
            FieldType::Date
        } else if d.contains("INT") {
            FieldType::Integer
        } else if ["REAL", "FLOA", "DOUB", "NUM", "DEC"].iter().any(|w| d.contains(w)) {
            FieldType::Number
        } else {
            FieldType::Text
        }
    }
}

pub const ON_DELETE: [&str; 3] = ["NO ACTION", "CASCADE", "SET NULL"];
pub const DEFAULT_CURRENCY: &str = "EUR";
pub const CURRENCIES: &[(&str, &str)] = &[("EUR", "€"), ("USD", "$"), ("GBP", "£"), ("CHF", "CHF"), ("RUB", "₽"), ("JPY", "¥"), ("PLN", "zł"), ("CZK", "Kč"),
                                          ("SEK", "kr"), ("NOK", "kr"), ("DKK", "kr"), ("CAD", "$"), ("AUD", "$"), ("CNY", "¥"), ("INR", "₹"), ("TRY", "₺"), ("UAH", "₴")];
pub const SYMBOL_CODES: &[(&str, &str)] = &[("€", "EUR"), ("$", "USD"), ("£", "GBP"), ("₽", "RUB"), ("¥", "JPY"), ("₹", "INR"), ("₺", "TRY"), ("₴", "UAH"),
                                            ("zł", "PLN"), ("Kč", "CZK")];

pub fn currency_symbol(code: &str) -> String {
    CURRENCIES.iter().find(|(c, _)| *c == code).map(|(_, s)| s.to_string()).unwrap_or_else(|| code.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub ftype: FieldType,
    pub primary_key: bool,
    pub autonumber: bool,
    pub required: bool,
    pub unique: bool,
    pub default: Option<String>,
    pub currency: String,
}

impl Field {
    pub fn new(name: &str, ftype: FieldType) -> Self {
        Field { name: name.into(), ftype, primary_key: false, autonumber: false, required: false, unique: false, default: None, currency: String::new() }
    }
}

pub fn declared_type(f: &Field) -> String {
    if f.ftype == FieldType::Currency {
        let c = if f.currency.is_empty() { DEFAULT_CURRENCY.to_string() } else { f.currency.to_uppercase() };
        return format!("CURRENCY_{c}");
    }
    f.ftype.declared().into()
}

pub fn parse_declared(declared: &str) -> (FieldType, String) {
    let t = FieldType::from_declared(declared);
    if t != FieldType::Currency {
        return (t, String::new());
    }
    let up = declared.to_uppercase();
    let inside = up.split_once("CURRENCY_").map(|(_, r)| r.trim().to_string()).unwrap_or_default();
    (t, if inside.chars().count() == 3 && inside.chars().all(char::is_alphabetic) { inside } else { DEFAULT_CURRENCY.into() })
}

pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub fn literal(v: &Val) -> String {
    match v {
        Val::Null => "NULL".into(),
        Val::Int(i) => i.to_string(),
        Val::Real(r) => py_float(*r),
        Val::Text(s) => format!("'{}'", s.replace('\'', "''")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ForeignKey {
    pub field: String,
    pub ref_table: String,
    pub ref_field: String,
    pub on_delete: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Table {
    pub name: String,
    pub fields: Vec<Field>,
    pub foreign_keys: Vec<ForeignKey>,
    pub locked: bool,
}

impl Table {
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }
    pub fn primary_key(&self) -> Vec<&Field> {
        self.fields.iter().filter(|f| f.primary_key).collect()
    }
    pub fn foreign_key(&self, field: &str) -> Option<&ForeignKey> {
        self.foreign_keys.iter().find(|k| k.field == field)
    }
    /// field naming a row in a drop-down: first text field
    pub fn label_field(&self) -> Option<String> {
        self.fields.iter().find(|f| f.ftype.is_text() && !f.primary_key).or_else(|| self.fields.iter().find(|f| !f.primary_key)).map(|f| f.name.clone())
    }
}

pub fn default_clause(f: &Field) -> Result<String, SchemaError> {
    let text = f.default.as_deref().unwrap_or("").trim().to_string();
    if text.is_empty() {
        return Ok(String::new());
    }
    let low = text.to_lowercase();
    if f.ftype == FieldType::Date && (low == "today" || low == "date()") {
        return Ok(" DEFAULT (date('now','localtime'))".into());
    }
    if f.ftype == FieldType::DateTime && (low == "now" || low == "today") {
        return Ok(" DEFAULT (datetime('now','localtime'))".into());
    }
    match super::values::coerce(&text, f.ftype) {
        Ok(v) => Ok(format!(" DEFAULT {}", literal(&v))),
        Err(_) => Err(err("A default value doesn't fit its field's type.")),
    }
}

pub fn validate_table(t: &Table) -> Result<(), SchemaError> {
    if t.name.trim().is_empty() {
        return Err(err("A table needs a name."));
    }
    let low = t.name.to_lowercase();
    if low.starts_with("sqlite_") || low.starts_with("_folio") {
        return Err(err("Table names can't start with sqlite_ or _folio."));
    }
    if t.fields.is_empty() {
        return Err(err("A table needs at least one field."));
    }
    let mut seen = std::collections::HashSet::new();
    for f in &t.fields {
        if f.name.trim().is_empty() {
            return Err(err("Every field needs a name."));
        }
        if !seen.insert(f.name.to_lowercase()) {
            return Err(err("Two fields have the same name."));
        }
        if f.autonumber && f.ftype != FieldType::Integer {
            return Err(err("Only a whole-number field can count up by itself."));
        }
        default_clause(f)?;
    }
    if t.fields.iter().filter(|f| f.autonumber).count() > 1 {
        return Err(err("Only one field can count up by itself."));
    }
    let pk = t.primary_key().len();
    for f in &t.fields {
        if f.autonumber && (pk != 1 || !f.primary_key) {
            return Err(err("A field that counts up by itself must be the only key."));
        }
    }
    for k in &t.foreign_keys {
        if !seen.contains(&k.field) && t.field(&k.field).is_none() {
            return Err(err("A relationship uses a field that doesn't exist."));
        }
    }
    Ok(())
}

pub fn create_table_sql(t: &Table, name: Option<&str>) -> Result<String, SchemaError> {
    validate_table(t)?;
    let pk = t.primary_key();
    let mut lines = Vec::new();
    for f in &t.fields {
        let mut parts = vec![quote(&f.name), declared_type(f)];
        if f.autonumber {
            parts.push("PRIMARY KEY AUTOINCREMENT".into());
        } else if f.primary_key && pk.len() == 1 {
            parts.push("PRIMARY KEY".into());
        }
        if f.required && !f.primary_key {
            parts.push("NOT NULL".into());
        }
        if f.unique && !f.primary_key {
            parts.push("UNIQUE".into());
        }
        lines.push(parts.join(" ") + &default_clause(f)?);
    }
    if pk.len() > 1 {
        lines.push(format!("PRIMARY KEY ({})", pk.iter().map(|f| quote(&f.name)).collect::<Vec<_>>().join(", ")));
    }
    for k in &t.foreign_keys {
        let action = if ON_DELETE.contains(&k.on_delete.as_str()) { k.on_delete.as_str() } else { "NO ACTION" };
        lines.push(format!("FOREIGN KEY ({}) REFERENCES {} ({}) ON DELETE {action}", quote(&k.field), quote(&k.ref_table), quote(&k.ref_field)));
    }
    Ok(format!("CREATE TABLE {} (\n  {}\n)", quote(name.unwrap_or(&t.name)), lines.join(",\n  ")))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Relationship {
    pub child: String,
    pub child_field: String,
    pub parent: String,
    pub parent_field: String,
    pub on_delete: String,
}

pub fn relationships(tables: &[Table]) -> Vec<Relationship> {
    tables.iter().flat_map(|t| t.foreign_keys.iter().map(move |k| Relationship { child: t.name.clone(), child_field: k.field.clone(), parent: k.ref_table.clone(),
                                                                                  parent_field: k.ref_field.clone(), on_delete: k.on_delete.clone() })).collect()
}
