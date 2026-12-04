//! plain values between ui + use cases (= python `application/records.py` + `inputs.py`)

pub use crate::domain::objects::{FormDef, FormField, ReportDef};
pub use crate::domain::query::{Join, QueryColumn, QueryDesign, SORTS, TOTALS};
pub use crate::domain::schema::{currency_symbol, FieldType, CURRENCIES, DEFAULT_CURRENCY, FIELD_TYPES, ON_DELETE};
pub use crate::domain::value::{py_float, Val};

#[derive(Clone, Debug, PartialEq)]
pub struct FieldRecord {
    pub name: String,
    pub ftype: FieldType,
    pub primary_key: bool,
    pub autonumber: bool,
    pub required: bool,
    pub unique: bool,
    pub default: String,
    pub ref_table: String,
    pub ref_field: String,
    pub on_delete: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableRecord {
    pub name: String,
    pub fields: Vec<FieldRecord>,
    pub row_count: i64,
    pub locked: bool,
}

impl TableRecord {
    pub fn field(&self, name: &str) -> Option<&FieldRecord> {
        self.fields.iter().find(|f| f.name == name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnRecord {
    pub name: String,
    /// none: query column of unknown type
    pub ftype: Option<FieldType>,
    pub ref_table: String,
    pub editable: bool,
    pub required: bool,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowRecord {
    /// rowid in table ; none for query rows
    pub key: Option<i64>,
    pub values: Vec<Val>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageRecord {
    pub columns: Vec<ColumnRecord>,
    pub rows: Vec<RowRecord>,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueryRecord {
    pub name: String,
    pub sql: String,
    pub design: Option<QueryDesign>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LookupOption {
    pub key: Val,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CsvPreview {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub types: Vec<FieldType>,
    pub currencies: Vec<String>,
    pub total_rows: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelationshipRecord {
    pub child: String,
    pub child_field: String,
    pub parent: String,
    pub parent_field: String,
    pub on_delete: String,
}

pub use crate::domain::objects::{ReportData as ReportView, ReportGroup};

#[derive(Clone, Debug, PartialEq)]
pub struct FieldDesign {
    pub name: String,
    pub ftype: FieldType,
    pub primary_key: bool,
    pub autonumber: bool,
    pub required: bool,
    pub unique: bool,
    pub default: String,
    pub currency: String,
    /// name before this edit ; none = new field
    pub original_name: Option<String>,
    pub ref_table: String,
    pub ref_field: String,
    pub on_delete: String,
}

impl FieldDesign {
    pub fn new(name: &str, ftype: FieldType) -> Self {
        FieldDesign { name: name.into(), ftype, primary_key: false, autonumber: false, required: false, unique: false, default: String::new(), currency: String::new(),
                      original_name: None, ref_table: String::new(), ref_field: String::new(), on_delete: "NO ACTION".into() }
    }
    pub fn from_record(f: &FieldRecord) -> Self {
        FieldDesign { name: f.name.clone(), ftype: f.ftype, primary_key: f.primary_key, autonumber: f.autonumber, required: f.required, unique: f.unique,
                      default: f.default.clone(), currency: f.currency.clone(), original_name: Some(f.name.clone()), ref_table: f.ref_table.clone(),
                      ref_field: f.ref_field.clone(), on_delete: f.on_delete.clone() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableDesign {
    pub name: String,
    pub fields: Vec<FieldDesign>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportField {
    pub name: String,
    pub ftype: FieldType,
    pub column: usize,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportSpec {
    pub path: String,
    pub table: String,
    pub fields: Vec<ImportField>,
    pub has_header: bool,
    pub add_key: bool,
    pub append: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    /// "table" | "query" (saved) | "sql" (name = the select)
    pub kind: String,
    pub name: String,
}

impl Source {
    pub fn table(n: &str) -> Self {
        Source { kind: "table".into(), name: n.into() }
    }
    pub fn query(n: &str) -> Self {
        Source { kind: "query".into(), name: n.into() }
    }
    pub fn sql(n: &str) -> Self {
        Source { kind: "sql".into(), name: n.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportResult {
    pub table: String,
    pub rows: usize,
    pub problems: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessImport {
    pub tables: Vec<ImportResult>,
    pub links: usize,
    pub links_lost: usize,
    pub skipped_columns: usize,
    pub links_inferred: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessExport {
    pub tables: usize,
    pub rows: usize,
    pub links: usize,
}
