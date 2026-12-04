//! use cases over one open database (= python `application/workspace.py`) ; data edits undoable

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use super::errors::*;
use super::ports::*;
use super::records::*;
use crate::domain::objects as dom_objects;
use crate::domain::query as dom_query;
use crate::domain::schema::{relationships, validate_table, Field, ForeignKey, Table};
use crate::domain::values::{coerce, detect_currency, guess_type};

pub const PAGE: i64 = 200;
pub const REPORT_LIMIT: i64 = 100_000;
const RECENT: usize = 10;

fn from_access(kind: &str) -> FieldType {
    match kind {
        "autonumber" | "integer" => FieldType::Integer,
        "number" => FieldType::Number,
        "currency" => FieldType::Currency,
        "boolean" => FieldType::YesNo,
        "date" => FieldType::Date,
        "datetime" => FieldType::DateTime,
        "longtext" => FieldType::LongText,
        _ => FieldType::Text,
    }
}

fn to_access(t: FieldType) -> &'static str {
    match t {
        FieldType::Integer => "integer",
        FieldType::Number => "number",
        FieldType::Currency => "currency",
        FieldType::YesNo => "boolean",
        FieldType::Date => "date",
        FieldType::DateTime => "datetime",
        FieldType::Text => "text",
        FieldType::LongText => "longtext",
    }
}

fn stem_matches(stem: &str, table: &str) -> bool {
    let (a, b) = (stem.to_lowercase(), table.to_lowercase());
    let (ac, bc): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if ac.len() < 3 || bc.len() < 3 {
        return false;
    }
    let cut = |v: &Vec<char>| v[..v.len() - 1].iter().collect::<String>();
    a == b || cut(&ac) == b || cut(&bc) == a || cut(&ac) == cut(&bc) || format!("{a}s") == b || format!("{b}s") == a || format!("{a}es") == b
}

static ID_STEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(^id[_ ]?|[_ ]?id$)").unwrap());

/// json value key for sets (python hashes 1 and 1.0 alike)
fn vkey(v: &Value) -> String {
    match v {
        Value::Number(n) => n.as_f64().map(|f| if f == f.trunc() { format!("{}", f as i64) } else { f.to_string() }).unwrap_or_default(),
        other => other.to_string(),
    }
}

/// links the file didn't declare but its data + names show
fn guess_links(src: &AccessDatabase, declared: &BTreeSet<(String, String)>) -> Vec<(String, String, String, String)> {
    let mut keys: Vec<(String, AccessColumn, BTreeSet<String>)> = Vec::new();
    for t in &src.tables {
        let pk: Vec<usize> = t.columns.iter().enumerate().filter(|(_, c)| c.key).map(|(i, _)| i).collect();
        if pk.len() == 1 {
            let i = pk[0];
            keys.push((t.name.clone(), t.columns[i].clone(), t.rows.iter().filter(|r| !r[i].is_null()).map(|r| vkey(&r[i])).collect()));
        }
    }
    let mut out = Vec::new();
    for t in &src.tables {
        for (i, c) in t.columns.iter().enumerate() {
            if declared.contains(&(t.name.clone(), c.name.clone())) || !["integer", "autonumber", "text"].contains(&c.kind.as_str()) {
                continue;
            }
            if c.kind == "autonumber" || keys.iter().any(|(n, k, _)| *n == t.name && k == c) {
                continue;
            }
            let values: BTreeSet<String> = t.rows.iter().filter(|r| !r[i].is_null()).map(|r| vkey(&r[i])).collect();
            if values.is_empty() {
                continue;
            }
            let mut found = vec![];
            for (parent, key, kv) in &keys {
                if *parent == t.name || (key.kind == "text") != (c.kind == "text") || !values.is_subset(kv) {
                    continue;
                }
                let same = c.name.to_lowercase() == key.name.to_lowercase();
                let echoes = stem_matches(&ID_STEM.replace_all(&c.name, ""), parent) && c.name.to_lowercase() != "id";
                if same || echoes {
                    found.push((parent.clone(), key.name.clone()));
                }
            }
            if found.len() == 1 {
                out.push((t.name.clone(), c.name.clone(), found[0].0.clone(), found[0].1.clone()));
            }
        }
    }
    out
}

/// one undoable data change (python closures -> data)
#[derive(Clone)]
enum Undo {
    Edit { table: Table, row_id: i64, before: Row, after: Row },
    Insert { table: Table, row_id: i64, stored: Row },
    Delete { table: Table, saved: Vec<(i64, Row)> },
}

fn alias_pk(t: &Table) -> bool {
    let pk = t.primary_key();
    pk.len() == 1 && pk[0].ftype == FieldType::Integer
}

pub struct Workspace {
    db: Box<dyn DatabaseGateway>,
    csv: Box<dyn CsvFiles>,
    access: Box<dyn AccessFiles>,
    settings: Box<dyn KeyValueStore>,
    undo: Vec<Undo>,
    redo: Vec<Undo>,
    schema_cache: std::cell::RefCell<Option<Vec<Table>>>,
    /// bumped on every change: screens reload when it moves
    pub version: u64,
}

impl Workspace {
    pub fn new(db: Box<dyn DatabaseGateway>, csv: Box<dyn CsvFiles>, access: Box<dyn AccessFiles>, settings: Box<dyn KeyValueStore>) -> Self {
        Workspace { db, csv, access, settings, undo: vec![], redo: vec![], schema_cache: std::cell::RefCell::new(None), version: 0 }
    }

    fn changed(&mut self) {
        self.version += 1;
    }

    pub fn path(&self) -> Option<String> {
        self.db.path()
    }
    pub fn is_open(&self) -> bool {
        self.db.path().is_some()
    }
    pub fn is_access(&self) -> bool {
        self.db.path().is_some_and(|p| {
            let l = p.to_lowercase();
            l.ends_with(".accdb") || l.ends_with(".mdb")
        })
    }
    pub fn name(&self) -> String {
        self.db.path().map(|p| std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()).unwrap_or_default()
    }

    fn opened(&mut self) {
        self.undo.clear();
        self.redo.clear();
        *self.schema_cache.borrow_mut() = None;
        if let Some(p) = self.db.path() {
            self.remember(&p);
        }
        self.changed();
    }

    pub fn create(&mut self, path: &str) -> AppResult {
        self.db.create(path)?;
        self.opened();
        Ok(())
    }
    pub fn open(&mut self, path: &str) -> AppResult {
        self.db.open(path)?;
        self.opened();
        Ok(())
    }
    pub fn close(&mut self) {
        self.db.close();
        self.undo.clear();
        self.redo.clear();
        *self.schema_cache.borrow_mut() = None;
        self.changed();
    }
    pub fn compact(&mut self) -> AppResult {
        self.db.compact()
    }

    pub fn recent(&self) -> Vec<String> {
        let items: Vec<Value> = self.settings.get("recent").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        items.iter().filter_map(|v| v.as_str()).filter(|p| std::path::Path::new(p).exists()).map(str::to_string).collect()
    }
    fn remember(&self, path: &str) {
        let mut items = vec![path.to_string()];
        items.extend(self.recent().into_iter().filter(|p| p != path));
        items.truncate(RECENT);
        self.settings.set("recent", Some(&serde_json::to_string(&items).unwrap()));
    }
    pub fn forget(&self, path: &str) {
        let items: Vec<String> = self.recent().into_iter().filter(|p| p != path).collect();
        self.settings.set("recent", Some(&serde_json::to_string(&items).unwrap()));
    }

    fn schema(&self) -> AppResult<Vec<Table>> {
        if !self.is_open() {
            return Err(not_open());
        }
        if self.schema_cache.borrow().is_none() {
            *self.schema_cache.borrow_mut() = Some(self.db.read_schema()?);
        }
        Ok(self.schema_cache.borrow().clone().unwrap())
    }
    fn reset_schema(&self) {
        *self.schema_cache.borrow_mut() = None;
    }

    fn table_def(&self, name: &str) -> AppResult<Table> {
        self.schema()?.into_iter().find(|t| t.name == name).ok_or_else(|| not_found("That table doesn't exist any more."))
    }

    fn field_record(t: &Table, f: &Field) -> FieldRecord {
        let k = t.foreign_key(&f.name);
        FieldRecord { name: f.name.clone(), ftype: f.ftype, primary_key: f.primary_key, autonumber: f.autonumber, required: f.required, unique: f.unique,
                      default: f.default.clone().unwrap_or_default(), ref_table: k.map(|k| k.ref_table.clone()).unwrap_or_default(),
                      ref_field: k.map(|k| k.ref_field.clone()).unwrap_or_default(), on_delete: k.map_or("NO ACTION".into(), |k| k.on_delete.clone()),
                      currency: f.currency.clone() }
    }

    pub fn tables(&self) -> AppResult<Vec<TableRecord>> {
        self.schema()?.iter().map(|t| self.table(&t.name)).collect()
    }

    pub fn table(&self, name: &str) -> AppResult<TableRecord> {
        let t = self.table_def(name)?;
        let count = self.db.count_table(&t, &RowQuery::default())?;
        Ok(TableRecord { name: t.name.clone(), fields: t.fields.iter().map(|f| Self::field_record(&t, f)).collect(), row_count: count, locked: t.locked })
    }

    pub fn table_names(&self) -> AppResult<Vec<String>> {
        Ok(self.schema()?.into_iter().map(|t| t.name).collect())
    }

    pub fn relationships(&self) -> AppResult<Vec<RelationshipRecord>> {
        Ok(relationships(&self.schema()?).into_iter().map(|r| RelationshipRecord { child: r.child, child_field: r.child_field, parent: r.parent,
                                                                                   parent_field: r.parent_field, on_delete: r.on_delete }).collect())
    }

    fn to_table(d: &TableDesign) -> Table {
        let mut fields = vec![];
        let mut keys = vec![];
        for f in &d.fields {
            let primary = f.primary_key || f.autonumber;
            let def = f.default.trim();
            fields.push(Field { name: f.name.trim().into(), ftype: f.ftype, primary_key: primary, autonumber: f.autonumber, required: f.required, unique: f.unique,
                                default: if def.is_empty() { None } else { Some(def.into()) },
                                currency: if f.ftype == FieldType::Currency { if f.currency.is_empty() { DEFAULT_CURRENCY.into() } else { f.currency.clone() } } else { String::new() } });
            if !f.ref_table.is_empty() {
                keys.push(ForeignKey { field: f.name.trim().into(), ref_table: f.ref_table.clone(), ref_field: f.ref_field.clone(), on_delete: f.on_delete.clone() });
            }
        }
        Table { name: d.name.trim().into(), fields, foreign_keys: keys, locked: false }
    }

    pub fn save_table(&mut self, original: Option<&str>, d: &TableDesign) -> AppResult {
        let t = Self::to_table(d);
        let schema = self.schema()?;
        validate_table(&t).map_err(|e| design(&e.0))?;
        if schema.iter().any(|x| x.name.to_lowercase() == t.name.to_lowercase() && Some(x.name.as_str()) != original) {
            return Err(design("There is already a table with that name."));
        }
        for k in &t.foreign_keys {
            let parent = if k.ref_table == t.name { Some(&t) } else { schema.iter().find(|x| x.name == k.ref_table) };
            let target = parent.and_then(|p| p.field(&k.ref_field));
            if !target.is_some_and(|f| f.primary_key || f.unique) {
                return Err(design("A link must point at a key (primary or unique) field of another table."));
            }
        }
        match original {
            None => self.db.create_table(&t)?,
            Some(orig) => {
                let old = self.table_def(orig)?;
                if old.locked {
                    return Err(design("This table uses features Folio's designer can't keep, so only its rows can be edited here."));
                }
                let kept: BTreeSet<String> = d.fields.iter().filter_map(|f| f.original_name.clone()).collect();
                let renamed: BTreeSet<String> = d.fields.iter().filter(|f| f.original_name.as_deref().is_some_and(|o| o != f.name.trim())).filter_map(|f| f.original_name.clone()).collect();
                for other in &schema {
                    for k in &other.foreign_keys {
                        if k.ref_table == orig && other.name != orig && (!kept.contains(&k.ref_field) || renamed.contains(&k.ref_field)) {
                            return Err(design("Another table links to a field you removed or renamed. Remove that link first."));
                        }
                    }
                }
                let map: Vec<(String, Option<String>)> = d.fields.iter().map(|f| (f.name.trim().to_string(), f.original_name.clone())).collect();
                self.db.rebuild_table(orig, &t, &map)?;
                if orig != t.name {
                    self.retarget("table", orig, &t.name)?;
                }
            }
        }
        self.reset_schema();
        self.undo.clear();
        self.redo.clear();
        self.changed();
        Ok(())
    }

    fn retarget(&mut self, kind_of_source: &str, old: &str, new: &str) -> AppResult {
        for kind in ["form", "report"] {
            for name in self.db.list_objects(kind)? {
                if let Some(mut data) = self.db.load_object(kind, &name)? {
                    let sk = data.get("source_kind").and_then(|v| v.as_str()).unwrap_or("table").to_string();
                    if sk == kind_of_source && data.get("source").and_then(|v| v.as_str()) == Some(old) {
                        data["source"] = json!(new);
                        self.db.save_object(kind, &name, &data)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub fn drop_table(&mut self, name: &str) -> AppResult {
        for other in self.schema()? {
            if other.name != name && other.foreign_keys.iter().any(|k| k.ref_table == name) {
                return Err(design("Other tables link to this one. Remove those links first."));
            }
        }
        self.db.drop_table(name)?;
        for kind in ["form", "report"] {
            for obj in self.db.list_objects(kind)? {
                if let Some(data) = self.db.load_object(kind, &obj)? {
                    if data.get("source_kind").and_then(|v| v.as_str()).unwrap_or("table") == "table" && data.get("source").and_then(|v| v.as_str()) == Some(name) {
                        self.db.delete_object(kind, &obj)?;
                    }
                }
            }
        }
        self.reset_schema();
        self.undo.clear();
        self.redo.clear();
        self.changed();
        Ok(())
    }

    fn query_sql(&self, s: &Source) -> AppResult<String> {
        match s.kind.as_str() {
            "sql" => Ok(s.name.clone()),
            "query" => Ok(self.query(&s.name)?.sql),
            _ => Err(not_found("That query doesn't exist any more.")),
        }
    }

    pub fn columns(&self, s: &Source) -> AppResult<Vec<ColumnRecord>> {
        if s.kind == "table" {
            let t = self.table_def(&s.name)?;
            return Ok(t.fields.iter().map(|f| ColumnRecord { name: f.name.clone(), ftype: Some(f.ftype), ref_table: t.foreign_key(&f.name).map(|k| k.ref_table.clone()).unwrap_or_default(),
                                                             editable: !f.autonumber, required: f.required, currency: f.currency.clone() }).collect());
        }
        let names = self.db.check_select(&self.query_sql(s)?)?;
        names.iter().map(|n| self.query_column(n)).collect()
    }

    /// query column typed from same-named fields (money stays money)
    fn query_column(&self, name: &str) -> AppResult<ColumnRecord> {
        let mut base = name;
        for p in ["Sum of ", "Average of ", "Min of ", "Max of "] {
            if let Some(r) = name.strip_prefix(p) {
                base = r;
            }
        }
        if name.starts_with("Count of ") {
            return Ok(ColumnRecord { name: name.into(), ftype: Some(FieldType::Integer), ref_table: String::new(), editable: false, required: false, currency: String::new() });
        }
        let mut found: Vec<(FieldType, String)> = vec![];
        for t in self.schema()? {
            for f in &t.fields {
                if f.name.to_lowercase() == base.to_lowercase() && t.foreign_key(&f.name).is_none() && !found.contains(&(f.ftype, f.currency.clone())) {
                    found.push((f.ftype, f.currency.clone()));
                }
            }
        }
        let (ftype, currency) = if found.len() == 1 { (Some(found[0].0), found[0].1.clone()) } else { (None, String::new()) };
        Ok(ColumnRecord { name: name.into(), ftype, ref_table: String::new(), editable: false, required: false, currency })
    }

    pub fn page(&self, s: &Source, q: &RowQuery, offset: i64, limit: i64) -> AppResult<PageRecord> {
        if s.kind == "table" {
            let t = self.table_def(&s.name)?;
            let rows = self.db.fetch_table(&t, q, offset, limit)?;
            let total = self.db.count_table(&t, q)?;
            return Ok(PageRecord { columns: self.columns(s)?, rows: rows.into_iter().map(|(k, v)| RowRecord { key: Some(k), values: v }).collect(), total });
        }
        let sql = self.query_sql(s)?;
        let (names, rows) = self.db.fetch_query(&sql, q, offset, limit)?;
        let total = self.db.count_query(&sql, q)?;
        Ok(PageRecord { columns: names.iter().map(|n| self.query_column(n)).collect::<AppResult<_>>()?, rows: rows.into_iter().map(|v| RowRecord { key: None, values: v }).collect(), total })
    }

    pub fn lookup(&self, table: &str, key_field: Option<&str>) -> AppResult<Vec<LookupOption>> {
        let t = self.table_def(table)?;
        let key = match key_field {
            Some(k) => k.to_string(),
            None => match t.primary_key().first() {
                Some(f) => f.name.clone(),
                None => return Ok(vec![]),
            },
        };
        let label = t.label_field().unwrap_or_else(|| key.clone());
        Ok(self.db.lookup(&t, &key, &label)?.into_iter().map(|(k, l)| LookupOption { key: k, label: l.text() }).collect())
    }

    fn values(t: &Table, texts: &[(String, String)]) -> AppResult<Row> {
        texts.iter().map(|(n, txt)| {
            let f = t.field(n).ok_or_else(|| not_found("That field doesn't exist any more."))?;
            coerce(txt, f.ftype).map(|v| (n.clone(), v)).map_err(|e| design(&e.0))
        }).collect()
    }

    fn push(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn update_cell(&mut self, table: &str, row_id: i64, field: &str, text: &str) -> AppResult {
        let t = self.table_def(table)?;
        let new = Self::values(&t, &[(field.into(), text.into())])?;
        let old = self.db.get_row(&t, row_id)?.ok_or_else(|| not_found("That row doesn't exist any more."))?;
        self.db.update_row(&t, row_id, &new)?;
        let before: Row = old.into_iter().filter(|(k, _)| k == field).collect();
        self.push(Undo::Edit { table: t, row_id, before, after: new });
        self.changed();
        Ok(())
    }

    pub fn insert_row(&mut self, table: &str, texts: &[(String, String)]) -> AppResult<i64> {
        let t = self.table_def(table)?;
        let values: Row = Self::values(&t, texts)?.into_iter().filter(|(_, v)| !v.is_null()).collect();
        let has = |n: &str| values.iter().any(|(k, v)| k == n && !v.is_null());
        if t.fields.iter().any(|f| f.required && !has(&f.name) && f.default.as_deref().unwrap_or("").is_empty()) {
            return Err(AppError::new(Kind::IncompleteRow, "Fill in the required fields first."));
        }
        let row_id = self.db.insert_row(&t, &values, None)?;
        let stored = self.db.get_row(&t, row_id)?.unwrap_or(values);
        self.push(Undo::Insert { table: t, row_id, stored });
        self.changed();
        Ok(row_id)
    }

    fn restore(&mut self, t: &Table, row_id: i64, values: &Row) -> AppResult {
        self.db.insert_row(t, values, if alias_pk(t) { None } else { Some(row_id) }).map(|_| ())
    }

    pub fn delete_rows(&mut self, table: &str, row_ids: &[i64]) -> AppResult {
        let t = self.table_def(table)?;
        let mut saved = vec![];
        for r in row_ids {
            if let Some(v) = self.db.get_row(&t, *r)? {
                saved.push((*r, v));
            }
        }
        self.db.delete_rows(&t, &saved.iter().map(|(r, _)| *r).collect::<Vec<_>>())?;
        self.push(Undo::Delete { table: t, saved });
        self.changed();
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn apply(&mut self, u: &Undo, back: bool) -> AppResult {
        match (u, back) {
            (Undo::Edit { table, row_id, before, .. }, true) => self.db.update_row(table, *row_id, before),
            (Undo::Edit { table, row_id, after, .. }, false) => self.db.update_row(table, *row_id, after),
            (Undo::Insert { table, row_id, .. }, true) => self.db.delete_rows(table, &[*row_id]),
            (Undo::Insert { table, row_id, stored }, false) => self.restore(table, *row_id, stored),
            (Undo::Delete { table, saved }, true) => {
                for (r, v) in saved {
                    self.restore(table, *r, v)?;
                }
                Ok(())
            }
            (Undo::Delete { table, saved }, false) => self.db.delete_rows(table, &saved.iter().map(|(r, _)| *r).collect::<Vec<_>>()),
        }
    }

    pub fn undo(&mut self) -> AppResult<bool> {
        let Some(e) = self.undo.pop() else { return Ok(false) };
        if let Err(err) = self.apply(&e, true) {
            if err.kind == Kind::Constraint {
                self.undo.clear();
            }
            return Err(err);
        }
        self.redo.push(e);
        self.changed();
        Ok(true)
    }

    pub fn redo(&mut self) -> AppResult<bool> {
        let Some(e) = self.redo.pop() else { return Ok(false) };
        if let Err(err) = self.apply(&e, false) {
            if err.kind == Kind::Constraint {
                self.redo.clear();
            }
            return Err(err);
        }
        self.undo.push(e);
        self.changed();
        Ok(true)
    }

    // ---- saved queries, forms, reports ----

    fn objects(&self, kind: &str) -> AppResult<Vec<String>> {
        if !self.is_open() {
            return Err(not_open());
        }
        self.db.list_objects(kind)
    }

    pub fn queries(&self) -> AppResult<Vec<String>> {
        self.objects("query")
    }

    pub fn build_sql(&self, d: &QueryDesign) -> AppResult<String> {
        dom_query::to_sql(d, &self.schema()?).map_err(|e| design(&e.0))
    }

    pub fn suggest_joins(&self, tables: &[String], existing: &[Join]) -> AppResult<Vec<Join>> {
        Ok(dom_query::auto_joins(tables, &self.schema()?, existing))
    }

    pub fn check_sql(&self, sql: &str) -> AppResult<Vec<String>> {
        self.db.check_select(sql)
    }

    pub fn query(&self, name: &str) -> AppResult<QueryRecord> {
        let data = self.db.load_object("query", name)?.ok_or_else(|| not_found("That query doesn't exist any more."))?;
        let design = data.get("design").filter(|d| d.is_object()).map(dom_query::design_from_json);
        Ok(QueryRecord { name: name.into(), sql: data.get("sql").and_then(|v| v.as_str()).unwrap_or("").into(), design })
    }

    pub fn save_query(&mut self, name: &str, original: Option<&str>, sql: &str, d: Option<&QueryDesign>) -> AppResult {
        let name = name.trim();
        if name.is_empty() {
            return Err(design("Give the query a name."));
        }
        if Some(name) != original && self.queries()?.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            return Err(design("There is already a query with that name."));
        }
        self.db.check_select(sql)?;
        if let Some(o) = original.filter(|o| *o != name) {
            self.db.delete_object("query", o)?;
            self.retarget("query", o, name)?;
        }
        self.db.save_object("query", name, &json!({"sql": sql, "design": d.map(dom_query::design_to_json)}))?;
        self.changed();
        Ok(())
    }

    pub fn delete_query(&mut self, name: &str) -> AppResult {
        self.db.delete_object("query", name)?;
        self.changed();
        Ok(())
    }

    pub fn forms(&self) -> AppResult<Vec<String>> {
        self.objects("form")
    }

    pub fn form(&self, name: &str) -> AppResult<FormDef> {
        let data = self.db.load_object("form", name)?.ok_or_else(|| not_found("That form doesn't exist any more."))?;
        Ok(dom_objects::form_from_json(&data))
    }

    pub fn default_form(&self, s: &Source) -> AppResult<FormDef> {
        let fields: Vec<FormField> = self.columns(s)?.iter().map(|c| FormField { name: c.name.clone(), label: c.name.clone(), read_only: !c.editable }).collect();
        let cols = if fields.len() > 6 { 2 } else { 1 };
        Ok(FormDef { source: s.name.clone(), source_kind: s.kind.clone(), title: s.name.clone(), fields, columns: cols })
    }

    pub fn save_form(&mut self, name: &str, original: Option<&str>, f: &FormDef) -> AppResult {
        let name = name.trim();
        if name.is_empty() {
            return Err(design("Give the form a name."));
        }
        if Some(name) != original && self.forms()?.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            return Err(design("There is already a form with that name."));
        }
        if f.fields.is_empty() {
            return Err(design("Pick at least one field for the form."));
        }
        if let Some(o) = original.filter(|o| *o != name) {
            self.db.delete_object("form", o)?;
        }
        self.db.save_object("form", name, &dom_objects::form_to_json(f))?;
        self.changed();
        Ok(())
    }

    pub fn delete_form(&mut self, name: &str) -> AppResult {
        self.db.delete_object("form", name)?;
        self.changed();
        Ok(())
    }

    pub fn reports(&self) -> AppResult<Vec<String>> {
        self.objects("report")
    }

    pub fn report(&self, name: &str) -> AppResult<ReportDef> {
        let data = self.db.load_object("report", name)?.ok_or_else(|| not_found("That report doesn't exist any more."))?;
        Ok(dom_objects::report_from_json(&data))
    }

    pub fn default_report(&self, s: &Source) -> AppResult<ReportDef> {
        Ok(ReportDef { source: s.name.clone(), source_kind: s.kind.clone(), title: s.name.clone(), columns: self.columns(s)?.into_iter().map(|c| c.name).collect(),
                       ..Default::default() })
    }

    pub fn save_report(&mut self, name: &str, original: Option<&str>, r: &ReportDef) -> AppResult {
        let name = name.trim();
        if name.is_empty() {
            return Err(design("Give the report a name."));
        }
        if Some(name) != original && self.reports()?.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
            return Err(design("There is already a report with that name."));
        }
        if r.columns.is_empty() {
            return Err(design("Pick at least one column for the report."));
        }
        if let Some(o) = original.filter(|o| *o != name) {
            self.db.delete_object("report", o)?;
        }
        self.db.save_object("report", name, &dom_objects::report_to_json(r))?;
        self.changed();
        Ok(())
    }

    pub fn delete_report(&mut self, name: &str) -> AppResult {
        self.db.delete_object("report", name)?;
        self.changed();
        Ok(())
    }

    /// all rows ; table links shown by their label
    pub fn rows_of(&self, s: &Source, limit: i64) -> AppResult<(Vec<String>, Vec<Vec<Val>>)> {
        if s.kind == "query" {
            return self.db.fetch_query(&self.query_sql(s)?, &RowQuery::default(), 0, limit);
        }
        let t = self.table_def(&s.name)?;
        let mut rows: Vec<Vec<Val>> = self.db.fetch_table(&t, &RowQuery::default(), 0, limit)?.into_iter().map(|(_, v)| v).collect();
        let schema = self.schema()?;
        for (i, f) in t.fields.iter().enumerate() {
            if let Some(k) = t.foreign_key(&f.name) {
                if schema.iter().any(|x| x.name == k.ref_table) {
                    let labels: Vec<(Val, String)> = self.lookup(&k.ref_table, Some(&k.ref_field))?.into_iter().map(|o| (o.key, o.label)).collect();
                    for r in rows.iter_mut() {
                        if let Some((_, l)) = labels.iter().find(|(key, _)| crate::domain::value::same_key(key, &r[i])) {
                            r[i] = Val::Text(l.clone());
                        }
                    }
                }
            }
        }
        Ok((t.fields.iter().map(|f| f.name.clone()).collect(), rows))
    }

    pub fn build_report(&self, r: &ReportDef) -> AppResult<ReportView> {
        let (names, rows) = self.rows_of(&Source { kind: r.source_kind.clone(), name: r.source.clone() }, REPORT_LIMIT)?;
        Ok(dom_objects::build_report(r, &names, &rows))
    }

    pub fn layout(&self) -> AppResult<Value> {
        Ok(self.db.load_object("layout", "relationships")?.unwrap_or(json!({})))
    }

    pub fn save_layout(&mut self, positions: &Value) -> AppResult {
        self.db.save_object("layout", "relationships", positions)
    }

    // ---- csv ----

    fn names(header: &[String]) -> Vec<String> {
        let mut out = vec![];
        let mut seen = BTreeSet::new();
        for (i, h) in header.iter().enumerate() {
            let base = if h.trim().is_empty() { format!("Column {}", i + 1) } else { h.trim().to_string() };
            let (mut name, mut n) = (base.clone(), 2);
            while seen.contains(&name.to_lowercase()) {
                name = format!("{base}_{n}");
                n += 1;
            }
            seen.insert(name.to_lowercase());
            out.push(name);
        }
        out
    }

    pub fn preview_csv(&self, path: &str, has_header: bool) -> AppResult<CsvPreview> {
        let mut rows = self.csv.read(path)?;
        if rows.is_empty() {
            return Err(design("That file is empty."));
        }
        let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        for r in rows.iter_mut() {
            r.resize(width, String::new());
        }
        let header = if has_header { Self::names(&rows[0]) } else { (1..=width).map(|i| format!("Column {i}")).collect() };
        let data: Vec<Vec<String>> = if has_header { rows[1..].to_vec() } else { rows };
        let sample = |i: usize| data.iter().take(2000).map(|r| r[i].clone()).collect::<Vec<_>>();
        let types: Vec<FieldType> = (0..width).map(|i| guess_type(&sample(i))).collect();
        let currencies = (0..width).map(|i| if types[i] == FieldType::Currency { let c = detect_currency(&sample(i)); if c.is_empty() { DEFAULT_CURRENCY.into() } else { c } } else { String::new() }).collect();
        Ok(CsvPreview { header, rows: data.iter().take(20).cloned().collect(), types, currencies, total_rows: data.len() })
    }

    pub fn import_csv(&mut self, spec: &ImportSpec) -> AppResult<ImportResult> {
        let rows = self.csv.read(&spec.path)?;
        let data: Vec<Vec<String>> = if spec.has_header { rows.into_iter().skip(1).collect() } else { rows };
        let name = spec.table.trim().to_string();
        if name.is_empty() || spec.fields.is_empty() {
            return Err(design("Give the table a name and keep at least one column."));
        }
        let t = if spec.append {
            let t = self.table_def(&name)?;
            if spec.fields.iter().any(|f| t.field(&f.name).is_none()) {
                return Err(design("A column doesn't match any field of that table."));
            }
            t
        } else {
            let mut fields: Vec<FieldDesign> = spec.fields.iter().map(|f| FieldDesign { currency: f.currency.clone(), ..FieldDesign::new(&f.name, f.ftype) }).collect();
            if spec.add_key {
                let mut key = "id".to_string();
                while spec.fields.iter().any(|f| f.name.to_lowercase() == key) {
                    key.push('_');
                }
                fields.insert(0, FieldDesign { primary_key: true, autonumber: true, ..FieldDesign::new(&key, FieldType::Integer) });
            }
            self.save_table(None, &TableDesign { name: name.clone(), fields })?;
            self.table_def(&name)?
        };
        let mut problems = 0;
        let out: Vec<Vec<Val>> = data.iter().map(|row| spec.fields.iter().map(|f| {
            let text = row.get(f.column).cloned().unwrap_or_default();
            coerce(&text, t.field(&f.name).unwrap().ftype).unwrap_or_else(|_| {
                problems += 1;
                Val::Null
            })
        }).collect()).collect();
        if let Err(e) = self.db.bulk_insert(&t, &spec.fields.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), &out) {
            if e.kind == Kind::Constraint && !spec.append {
                let _ = self.drop_table(&name);
            }
            return Err(e);
        }
        self.reset_schema();
        self.changed();
        Ok(ImportResult { table: name, rows: out.len(), problems })
    }

    pub fn export_csv(&self, s: &Source, path: &str) -> AppResult<usize> {
        let (names, rows) = self.rows_of(s, 10_000_000)?;
        self.csv.write(path, &names, &rows)?;
        Ok(rows.len())
    }

    // ---- access ----

    pub fn import_access(&mut self, path: &str) -> AppResult<AccessImport> {
        let src = self.access.read(path)?;
        let (mut results, mut names, mut skipped) = (vec![], HashMap::new(), 0);
        for t in &src.tables {
            if t.columns.is_empty() {
                continue;
            }
            let r = self.import_access_table(t)?;
            names.insert(t.name.clone(), r.table.clone());
            results.push(r);
            skipped += t.skipped.len();
        }
        let (mut linked, mut lost) = (0, 0);
        for l in &src.links {
            if self.link(names.get(&l.child), &l.child_field, names.get(&l.parent), &l.parent_field, l.cascade, l.set_null) {
                linked += 1;
            } else {
                lost += 1;
            }
        }
        let declared: BTreeSet<(String, String)> = src.links.iter().map(|l| (l.child.clone(), l.child_field.clone())).collect();
        let mut inferred = 0;
        for (child, field, parent, pf) in guess_links(&src, &declared) {
            if self.link(names.get(&child), &field, names.get(&parent), &pf, false, false) {
                inferred += 1;
            }
        }
        self.reset_schema();
        self.changed();
        Ok(AccessImport { tables: results, links: linked, links_lost: lost, skipped_columns: skipped, links_inferred: inferred })
    }

    fn import_access_table(&mut self, src: &AccessTable) -> AppResult<ImportResult> {
        let existing: BTreeSet<String> = self.table_names()?.iter().map(|n| n.to_lowercase()).collect();
        let (mut name, mut n) = (src.name.clone(), 2);
        while existing.contains(&name.to_lowercase()) {
            name = format!("{}_{n}", src.name);
            n += 1;
        }
        let names = Self::names(&src.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>());
        let keys = src.columns.iter().filter(|c| c.key).count();
        let mut fields = vec![];
        let mut types = vec![];
        for (fname, c) in names.iter().zip(&src.columns) {
            let ft = from_access(&c.kind);
            let single = keys == 1 && c.key;
            fields.push(FieldDesign { primary_key: c.key, autonumber: single && c.kind == "autonumber", required: c.required && !c.key, unique: c.unique && !c.key,
                                      currency: if !c.currency.is_empty() { c.currency.clone() } else if ft == FieldType::Currency { DEFAULT_CURRENCY.into() } else { String::new() },
                                      ..FieldDesign::new(fname, ft) });
            types.push(ft);
        }
        self.save_table(None, &TableDesign { name: name.clone(), fields })?;
        let t = self.table_def(&name)?;
        let mut problems = 0;
        let out: Vec<Vec<Val>> = src.rows.iter().map(|row| row.iter().zip(&types).map(|(v, ft)| access_value(v, *ft).unwrap_or_else(|| {
            problems += 1;
            Val::Null
        })).collect()).collect();
        if !out.is_empty() {
            self.db.bulk_insert(&t, &names, &out)?;
        }
        Ok(ImportResult { table: name, rows: out.len(), problems })
    }

    fn link(&mut self, child: Option<&String>, child_field: &str, parent: Option<&String>, parent_field: &str, cascade: bool, set_null: bool) -> bool {
        let (Some(child), Some(parent)) = (child.cloned(), parent.cloned()) else { return false };
        let run = |w: &mut Self| -> AppResult<bool> {
            let rec = w.table(&child)?;
            if rec.field(child_field).is_none() || w.table(&parent)?.field(parent_field).is_none() {
                return Ok(false);
            }
            let action = if cascade { "CASCADE" } else if set_null { "SET NULL" } else { "NO ACTION" };
            let fields = rec.fields.iter().map(|f| {
                let mut d = FieldDesign::from_record(f);
                if f.name == child_field {
                    d.ref_table = parent.clone();
                    d.ref_field = parent_field.into();
                    d.on_delete = action.into();
                }
                d
            }).collect();
            w.save_table(Some(&child), &TableDesign { name: child.clone(), fields })?;
            Ok(true)
        };
        run(self).unwrap_or(false)
    }

    pub fn export_access(&self, path: &str) -> AppResult<AccessExport> {
        let (mut tables, mut links) = (vec![], vec![]);
        for t in self.schema()? {
            let rows: Vec<Vec<Val>> = self.db.fetch_table(&t, &RowQuery::default(), 0, i32::MAX as i64)?.into_iter().map(|(_, v)| v).collect();
            let (mut columns, mut kinds) = (vec![], vec![]);
            for (i, f) in t.fields.iter().enumerate() {
                let vals: Vec<&Val> = rows.iter().map(|r| &r[i]).filter(|v| !v.is_null()).collect();
                let kind = if f.autonumber {
                    "autonumber"
                } else if f.ftype == FieldType::Text && vals.iter().any(|v| v.text().chars().count() > 255) {
                    "longtext"
                } else if f.ftype == FieldType::Integer && vals.iter().any(|v| v.as_f64().is_some_and(|x| x.abs() >= 2f64.powi(31))) {
                    "number"
                } else {
                    to_access(f.ftype)
                };
                kinds.push(kind);
                columns.push(AccessColumn { name: f.name.clone(), kind: kind.into(), key: f.primary_key, unique: f.unique, required: f.required,
                                            currency: if kind == "currency" { if f.currency.is_empty() { DEFAULT_CURRENCY.into() } else { f.currency.clone() } } else { String::new() } });
            }
            let data = rows.iter().map(|r| r.iter().zip(&kinds).map(|(v, k)| for_access(v, k)).collect()).collect();
            tables.push(AccessTable { name: t.name.clone(), columns, rows: data, skipped: vec![] });
            for k in &t.foreign_keys {
                links.push(AccessLink { child: t.name.clone(), child_field: k.field.clone(), parent: k.ref_table.clone(), parent_field: k.ref_field.clone(),
                                        cascade: k.on_delete == "CASCADE", set_null: k.on_delete == "SET NULL" });
            }
        }
        let db = AccessDatabase { tables, links };
        self.access.write(path, &db)?;
        Ok(AccessExport { tables: db.tables.len(), rows: db.tables.iter().map(|t| t.rows.len()).sum(), links: db.links.len() })
    }
}

fn access_value(v: &Value, ft: FieldType) -> Option<Val> {
    match v {
        Value::Null => Some(Val::Null),
        Value::Bool(b) => Some(Val::Int(*b as i64)),
        _ if ft.is_text() => Some(Val::Text(match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.as_i64().map(|i| i.to_string()).unwrap_or_else(|| crate::domain::value::py_float(n.as_f64().unwrap_or(0.0))),
            other => other.to_string(),
        })),
        _ if matches!(ft, FieldType::Number | FieldType::Currency) => match v {
            Value::Number(n) => n.as_f64().map(Val::Real),
            Value::String(s) => s.trim().parse::<f64>().ok().map(Val::Real),
            _ => None,
        },
        Value::String(s) => coerce(s, ft).ok(),
        Value::Number(n) => coerce(&n.as_i64().map(|i| i.to_string()).unwrap_or_else(|| crate::domain::value::py_float(n.as_f64().unwrap_or(0.0))), ft).ok(),
        _ => None,
    }
}

fn for_access(v: &Val, kind: &str) -> Value {
    match v {
        Val::Null => Value::Null,
        _ => match kind {
            "boolean" => json!(v.as_f64().map(|x| x != 0.0).unwrap_or(!v.text().is_empty())),
            "number" | "currency" => json!(v.as_f64().unwrap_or(0.0)),
            "integer" | "autonumber" => json!(v.as_f64().map(|x| x as i64).unwrap_or(0)),
            _ => json!(v.text()),
        },
    }
}
