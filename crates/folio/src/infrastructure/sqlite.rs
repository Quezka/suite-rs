//! folio database = plain sqlite file (= python `infrastructure/sqlite.py`)

use std::sync::LazyLock;

use regex::Regex;
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{params_from_iter, Connection};
use serde_json::Value;

use crate::application::errors::*;
use crate::application::ports::{DatabaseGateway, Row, RowQuery};
use crate::domain::schema::{create_table_sql, parse_declared, quote, Field, FieldType, ForeignKey, Table};
use crate::domain::value::Val;

const HEADER: &[u8] = b"SQLite format 3\x00";
pub const OBJECTS: &str = "_folio_objects";

pub fn to_sql(v: &Val) -> SqlValue {
    match v {
        Val::Null => SqlValue::Null,
        Val::Int(i) => SqlValue::Integer(*i),
        Val::Real(r) => SqlValue::Real(*r),
        Val::Text(s) => SqlValue::Text(s.clone()),
    }
}

pub fn from_sql(v: ValueRef) -> Val {
    match v {
        ValueRef::Null => Val::Null,
        ValueRef::Integer(i) => Val::Int(i),
        ValueRef::Real(r) => Val::Real(r),
        ValueRef::Text(t) => Val::Text(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Val::Text(format!("<{} bytes>", b.len())),
    }
}

pub fn translate(e: &rusqlite::Error) -> AppError {
    let text = e.to_string();
    let integrity = matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation);
    if integrity {
        return constraint(if text.contains("NOT NULL") {
            "A required field can't be left empty."
        } else if text.contains("UNIQUE") || text.contains("PRIMARY KEY") {
            "That value is already used. It has to be unique."
        } else if text.contains("FOREIGN KEY") {
            "That points at a record that doesn't exist, or other records still depend on this one."
        } else {
            "That change breaks a rule of the table."
        });
    }
    let low = text.to_lowercase();
    if low.contains("readonly") || low.contains("locked") {
        return file_access("The database file can't be written to (is it read-only or open elsewhere?).");
    }
    design(&text)
}

fn default_text(d: Option<String>) -> Option<String> {
    let d = d?.trim().to_string();
    let low = d.to_lowercase();
    if low.contains("date('now'") && !low.contains("datetime") {
        return Some("today".into());
    }
    if low.contains("datetime('now'") || low == "current_timestamp" {
        return Some("now".into());
    }
    if low == "current_date" {
        return Some("today".into());
    }
    if d.len() >= 2 && d.starts_with('\'') && d.ends_with('\'') {
        return Some(d[1..d.len() - 1].replace("''", "'"));
    }
    Some(d)
}

static SELECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*(select|with)\b").unwrap());

/// python json.dumps defaults (", " ": ", ascii escapes) so files match
pub fn py_dumps(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if !n.is_i64() && !n.is_u64() => crate::domain::value::py_float(f),
            _ => n.to_string(),
        },
        Value::String(s) => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                        let mut b = [0u16; 2];
                        for u in c.encode_utf16(&mut b) {
                            out.push_str(&format!("\\u{u:04x}"));
                        }
                    }
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(py_dumps).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", py_dumps(&Value::String(k.clone())), py_dumps(v))).collect::<Vec<_>>().join(", ")),
    }
}

#[derive(Default)]
pub struct SqliteDatabase {
    pub db: Option<Connection>,
    pub path: Option<String>,
}

impl SqliteDatabase {
    pub fn conn(&self) -> AppResult<&Connection> {
        self.db.as_ref().ok_or_else(not_open)
    }

    pub fn connect(&mut self, path: &str) -> AppResult {
        let db = Connection::open(path).map_err(|_| file_access("The file couldn't be opened."))?;
        db.execute_batch(&format!("PRAGMA foreign_keys=ON; CREATE TABLE IF NOT EXISTS {OBJECTS} (kind TEXT NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY (kind, name))"))
            .map_err(|_| file_format("That file isn't a database Folio can open."))?;
        self.close_db();
        self.db = Some(db);
        self.path = Some(path.into());
        Ok(())
    }

    fn close_db(&mut self) {
        self.db = None;
        self.path = None;
    }

    fn exec(&self, sql: &str, args: Vec<SqlValue>) -> AppResult<usize> {
        self.conn()?.execute(sql, params_from_iter(args)).map_err(|e| translate(&e))
    }

    /// all-or-nothing block (savepoint nests)
    pub fn tx<T>(&self, f: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
        let c = self.conn()?;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let name = format!("folio_{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
        c.execute_batch(&format!("SAVEPOINT {name}")).map_err(|e| translate(&e))?;
        match f() {
            Ok(v) => {
                c.execute_batch(&format!("RELEASE {name}")).map_err(|e| translate(&e))?;
                Ok(v)
            }
            Err(e) => {
                let _ = c.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name}"));
                Err(e)
            }
        }
    }

    fn read_table(&self, name: &str, sql: &str) -> AppResult<Table> {
        let db = self.conn()?;
        let q = |s: &str| -> AppResult<Vec<Vec<Val>>> {
            let mut st = db.prepare(s).map_err(|e| translate(&e))?;
            let n = st.column_count();
            let rows = st.query_map([], |r| (0..n).map(|i| r.get_ref(i).map(from_sql)).collect::<Result<Vec<_>, _>>()).map_err(|e| translate(&e))?;
            Ok(rows.flatten().collect())
        };
        let info = q(&format!("PRAGMA table_info({})", quote(name)))?;
        let pk_count = info.iter().filter(|r| r[5].as_f64().unwrap_or(0.0) != 0.0).count();
        let mut unique = std::collections::BTreeSet::new();
        for r in q(&format!("PRAGMA index_list({})", quote(name)))? {
            if r[2].as_f64() == Some(1.0) && r[3].text() == "u" {
                let cols = q(&format!("PRAGMA index_info({})", quote(&r[1].text())))?;
                if cols.len() == 1 {
                    unique.insert(cols[0][2].text());
                }
            }
        }
        let upper = sql.to_uppercase();
        let auto = upper.contains("AUTOINCREMENT");
        let mut fields = vec![];
        for r in &info {
            let (col, declared) = (r[1].text(), r[2].text());
            let notnull = r[3].as_f64().unwrap_or(0.0) != 0.0;
            let pk = r[5].as_f64().unwrap_or(0.0) != 0.0;
            let (ftype, currency) = parse_declared(&declared);
            let is_auto = pk && pk_count == 1 && ftype == FieldType::Integer && (auto || declared.to_uppercase() == "INTEGER");
            fields.push(Field { unique: unique.contains(&col), name: col, ftype, primary_key: pk, autonumber: is_auto, required: notnull && !pk,
                                default: default_text(if r[4].is_null() { None } else { Some(r[4].text()) }), currency });
        }
        let mut grouped: Vec<(i64, Vec<Vec<Val>>)> = vec![];
        for r in q(&format!("PRAGMA foreign_key_list({})", quote(name)))? {
            let id = r[0].as_f64().unwrap_or(0.0) as i64;
            match grouped.iter_mut().find(|(i, _)| *i == id) {
                Some((_, v)) => v.push(r),
                None => grouped.push((id, vec![r])),
            }
        }
        let (mut keys, mut composite) = (vec![], false);
        for (_, parts) in grouped {
            if parts.len() > 1 {
                composite = true;
                continue;
            }
            let p = &parts[0];
            let (rf, local) = (p[2].text(), p[3].text());
            let remote = if p[4].is_null() {
                q(&format!("PRAGMA table_info({})", quote(&rf)))?.iter().find(|x| x[5].as_f64().unwrap_or(0.0) != 0.0).map(|x| x[1].text()).unwrap_or_else(|| "rowid".into())
            } else {
                p[4].text()
            };
            let od = p[6].text();
            keys.push(ForeignKey { field: local, ref_table: rf, ref_field: remote, on_delete: if od == "CASCADE" || od == "SET NULL" { od } else { "NO ACTION".into() } });
        }
        let locked = composite || ["CHECK", "GENERATED", "WITHOUT ROWID", "COLLATE", "AS ("].iter().any(|w| upper.contains(w)) || (pk_count > 1 && auto);
        Ok(Table { name: name.into(), fields, foreign_keys: keys, locked })
    }

    fn where_clause(columns: &[String], q: &RowQuery) -> (String, Vec<SqlValue>) {
        let (mut conds, mut params) = (vec![], vec![]);
        let s = q.search.trim();
        if !s.is_empty() {
            let like = format!("%{}%", s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
            conds.push(format!("({})", columns.iter().map(|c| format!("CAST({} AS TEXT) LIKE ? ESCAPE '\\'", quote(c))).collect::<Vec<_>>().join(" OR ")));
            params.extend(std::iter::repeat_n(SqlValue::Text(like), columns.len()));
        }
        for (col, op, v) in &q.filters {
            if !columns.contains(col) {
                continue;
            }
            match op.as_str() {
                "null" => conds.push(format!("({0} IS NULL OR {0} = '')", quote(col))),
                "notnull" => conds.push(format!("({0} IS NOT NULL AND {0} <> '')", quote(col))),
                "=" | "<>" => {
                    conds.push(format!("{} {op} ?", quote(col)));
                    params.push(to_sql(v));
                }
                _ => {}
            }
        }
        (if conds.is_empty() { String::new() } else { format!(" WHERE {}", conds.join(" AND ")) }, params)
    }

    fn order(columns: &[String], q: &RowQuery, default: &str) -> String {
        if columns.contains(&q.order_by) {
            format!(" ORDER BY {} {}, {default}", quote(&q.order_by), if q.descending { "DESC" } else { "ASC" })
        } else {
            format!(" ORDER BY {default}")
        }
    }

    fn rows(&self, sql: &str, args: Vec<SqlValue>) -> AppResult<Vec<Vec<Val>>> {
        let c = self.conn()?;
        let mut st = c.prepare(sql).map_err(|e| translate(&e))?;
        let n = st.column_count();
        let rows = st.query_map(params_from_iter(args), |r| (0..n).map(|i| r.get_ref(i).map(from_sql)).collect::<Result<Vec<_>, _>>()).map_err(|e| translate(&e))?;
        rows.collect::<Result<_, _>>().map_err(|e| translate(&e))
    }

    fn wrapped(&self, sql: &str, q: &RowQuery) -> AppResult<(Vec<String>, String, Vec<SqlValue>)> {
        let names = self.check_select(sql)?;
        let (w, p) = Self::where_clause(&names, q);
        Ok((names, format!("SELECT * FROM ({}) AS q{w}", sql.trim().trim_end_matches(';')), p))
    }
}

impl DatabaseGateway for SqliteDatabase {
    fn path(&self) -> Option<String> {
        self.path.clone()
    }

    fn create(&mut self, path: &str) -> AppResult {
        if std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false) {
            return Err(file_access("That file already exists."));
        }
        self.connect(path)
    }

    fn open(&mut self, path: &str) -> AppResult {
        let mut head = Vec::new();
        {
            use std::io::Read;
            let f = std::fs::File::open(path).map_err(|_| file_access("The file couldn't be opened."))?;
            f.take(16).read_to_end(&mut head).map_err(|_| file_access("The file couldn't be opened."))?;
        }
        if !head.is_empty() && !head.starts_with(HEADER) {
            return Err(file_format("That file isn't a database Folio can open."));
        }
        self.connect(path)
    }

    fn close(&mut self) {
        self.close_db();
    }

    fn read_schema(&self) -> AppResult<Vec<Table>> {
        let rows = self.rows("SELECT name, sql FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '\\_folio%' ESCAPE '\\' ORDER BY name COLLATE NOCASE",
                             vec![])?;
        rows.iter().map(|r| self.read_table(&r[0].text(), &r[1].text())).collect()
    }

    fn create_table(&mut self, t: &Table) -> AppResult {
        let sql = create_table_sql(t, None).map_err(|e| design(&e.0))?;
        self.exec(&sql, vec![]).map(|_| ())
    }

    fn rebuild_table(&mut self, old_name: &str, t: &Table, column_map: &[(String, Option<String>)]) -> AppResult {
        let db = self.conn()?;
        let tmp = format!("_folio_new_{}", t.name);
        let _ = db.execute_batch("PRAGMA foreign_keys=OFF");
        let run = || -> Result<(), rusqlite::Error> {
            db.execute_batch("BEGIN")?;
            if old_name != t.name {
                db.execute_batch(&format!("ALTER TABLE {} RENAME TO {}", quote(old_name), quote(&t.name)))?;
            }
            let sql = create_table_sql(t, Some(&tmp)).map_err(|e| rusqlite::Error::InvalidParameterName(e.0))?;
            db.execute_batch(&sql)?;
            let pairs: Vec<(&String, &String)> = column_map.iter().filter_map(|(n, o)| o.as_ref().map(|o| (n, o))).collect();
            if !pairs.is_empty() {
                db.execute_batch(&format!("INSERT INTO {} ({}) SELECT {} FROM {}", quote(&tmp), pairs.iter().map(|(n, _)| quote(n)).collect::<Vec<_>>().join(", "),
                                          pairs.iter().map(|(_, o)| quote(o)).collect::<Vec<_>>().join(", "), quote(&t.name)))?;
            }
            db.execute_batch(&format!("DROP TABLE {}", quote(&t.name)))?;
            db.execute_batch(&format!("ALTER TABLE {} RENAME TO {}", quote(&tmp), quote(&t.name)))?;
            let broken = db.prepare("PRAGMA foreign_key_check")?.query_map([], |_| Ok(()))?.count();
            if broken > 0 {
                return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT), Some("FOREIGN KEY constraint failed".into())));
            }
            db.execute_batch("COMMIT")
        };
        let r = run();
        if r.is_err() && !db.is_autocommit() {
            let _ = db.execute_batch("ROLLBACK");
        }
        let _ = db.execute_batch("PRAGMA foreign_keys=ON");
        r.map_err(|e| match &e {
            rusqlite::Error::InvalidParameterName(m) => design(m),
            rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                constraint("Some rows don't fit the new design (an empty required field, a repeated unique value or a broken link)."),
            _ => translate(&e),
        })
    }

    fn drop_table(&mut self, name: &str) -> AppResult {
        self.exec(&format!("DROP TABLE {}", quote(name)), vec![]).map(|_| ())
    }

    fn count_table(&self, t: &Table, q: &RowQuery) -> AppResult<i64> {
        let names: Vec<String> = t.fields.iter().map(|f| f.name.clone()).collect();
        let (w, p) = Self::where_clause(&names, q);
        Ok(self.rows(&format!("SELECT COUNT(*) FROM {}{w}", quote(&t.name)), p)?[0][0].as_f64().unwrap_or(0.0) as i64)
    }

    fn fetch_table(&self, t: &Table, q: &RowQuery, offset: i64, limit: i64) -> AppResult<Vec<(i64, Vec<Val>)>> {
        let names: Vec<String> = t.fields.iter().map(|f| f.name.clone()).collect();
        let (w, mut p) = Self::where_clause(&names, q);
        let cols = names.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", ");
        p.push(SqlValue::Integer(limit));
        p.push(SqlValue::Integer(offset));
        let rows = self.rows(&format!("SELECT rowid, {cols} FROM {}{w}{} LIMIT ? OFFSET ?", quote(&t.name), Self::order(&names, q, "rowid")), p)?;
        Ok(rows.into_iter().map(|mut r| {
            let id = r.remove(0).as_f64().unwrap_or(0.0) as i64;
            (id, r)
        }).collect())
    }

    fn get_row(&self, t: &Table, row_id: i64) -> AppResult<Option<Row>> {
        let names: Vec<String> = t.fields.iter().map(|f| f.name.clone()).collect();
        let rows = self.rows(&format!("SELECT {} FROM {} WHERE rowid = ?", names.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", "), quote(&t.name)),
                             vec![SqlValue::Integer(row_id)])?;
        Ok(rows.into_iter().next().map(|r| names.into_iter().zip(r).collect()))
    }

    fn insert_row(&mut self, t: &Table, values: &Row, row_id: Option<i64>) -> AppResult<i64> {
        let mut data: Row = values.clone();
        if let Some(id) = row_id {
            data.push(("rowid".into(), Val::Int(id)));
        }
        if data.is_empty() {
            self.exec(&format!("INSERT INTO {} DEFAULT VALUES", quote(&t.name)), vec![])?;
        } else {
            let cols = data.iter().map(|(k, _)| if k == "rowid" { k.clone() } else { quote(k) }).collect::<Vec<_>>().join(", ");
            let marks = vec!["?"; data.len()].join(", ");
            self.exec(&format!("INSERT INTO {} ({cols}) VALUES ({marks})", quote(&t.name)), data.iter().map(|(_, v)| to_sql(v)).collect())?;
        }
        Ok(self.conn()?.last_insert_rowid())
    }

    fn update_row(&mut self, t: &Table, row_id: i64, values: &Row) -> AppResult {
        if values.is_empty() {
            return Ok(());
        }
        let mut args: Vec<SqlValue> = values.iter().map(|(_, v)| to_sql(v)).collect();
        args.push(SqlValue::Integer(row_id));
        self.exec(&format!("UPDATE {} SET {} WHERE rowid = ?", quote(&t.name), values.iter().map(|(k, _)| format!("{} = ?", quote(k))).collect::<Vec<_>>().join(", ")), args)
            .map(|_| ())
    }

    fn delete_rows(&mut self, t: &Table, row_ids: &[i64]) -> AppResult {
        self.tx(|| {
            for r in row_ids {
                self.exec(&format!("DELETE FROM {} WHERE rowid = ?", quote(&t.name)), vec![SqlValue::Integer(*r)])?;
            }
            Ok(())
        })
    }

    fn bulk_insert(&mut self, t: &Table, columns: &[String], rows: &[Vec<Val>]) -> AppResult<usize> {
        let sql = format!("INSERT INTO {} ({}) VALUES ({})", quote(&t.name), columns.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", "), vec!["?"; columns.len()].join(", "));
        self.tx(|| {
            let c = self.conn()?;
            let mut st = c.prepare(&sql).map_err(|e| translate(&e))?;
            for r in rows {
                st.execute(params_from_iter(r.iter().map(to_sql))).map_err(|e| translate(&e))?;
            }
            Ok(rows.len())
        })
    }

    fn lookup(&self, t: &Table, key: &str, label: &str) -> AppResult<Vec<(Val, Val)>> {
        let rows = self.rows(&format!("SELECT {}, {} FROM {} ORDER BY {} COLLATE NOCASE", quote(key), quote(label), quote(&t.name), quote(label)), vec![])?;
        Ok(rows.into_iter().map(|mut r| {
            let b = r.pop().unwrap_or_default();
            (r.pop().unwrap_or_default(), b)
        }).collect())
    }

    fn check_select(&self, sql: &str) -> AppResult<Vec<String>> {
        if !SELECT.is_match(sql) {
            return Err(design("A query can only read data: it has to start with SELECT."));
        }
        let c = self.conn()?;
        let st = c.prepare(&format!("SELECT * FROM ({}) AS q LIMIT 0", sql.trim().trim_end_matches(';'))).map_err(|e| design(&sqlite_message(&e)))?;
        Ok(st.column_names().into_iter().map(str::to_string).collect())
    }

    fn count_query(&self, sql: &str, q: &RowQuery) -> AppResult<i64> {
        let (_, base, p) = self.wrapped(sql, q)?;
        Ok(self.rows(&format!("SELECT COUNT(*) FROM ({base})"), p)?[0][0].as_f64().unwrap_or(0.0) as i64)
    }

    fn fetch_query(&self, sql: &str, q: &RowQuery, offset: i64, limit: i64) -> AppResult<(Vec<String>, Vec<Vec<Val>>)> {
        let (names, base, mut p) = self.wrapped(sql, q)?;
        let order = if names.contains(&q.order_by) { Self::order(&names, q, "1") } else { String::new() };
        p.push(SqlValue::Integer(limit));
        p.push(SqlValue::Integer(offset));
        let rows = self.rows(&format!("{base}{order} LIMIT ? OFFSET ?"), p)?;
        Ok((names, rows))
    }

    fn list_objects(&self, kind: &str) -> AppResult<Vec<String>> {
        Ok(self.rows(&format!("SELECT name FROM {OBJECTS} WHERE kind = ? ORDER BY name COLLATE NOCASE"), vec![SqlValue::Text(kind.into())])?.into_iter().map(|r| r[0].text()).collect())
    }

    fn load_object(&self, kind: &str, name: &str) -> AppResult<Option<Value>> {
        let rows = self.rows(&format!("SELECT data FROM {OBJECTS} WHERE kind = ? AND name = ?"), vec![SqlValue::Text(kind.into()), SqlValue::Text(name.into())])?;
        Ok(rows.first().and_then(|r| serde_json::from_str(&r[0].text()).ok()))
    }

    fn save_object(&mut self, kind: &str, name: &str, data: &Value) -> AppResult {
        self.exec(&format!("INSERT OR REPLACE INTO {OBJECTS} (kind, name, data) VALUES (?,?,?)"),
                  vec![SqlValue::Text(kind.into()), SqlValue::Text(name.into()), SqlValue::Text(py_dumps(data))]).map(|_| ())
    }

    fn delete_object(&mut self, kind: &str, name: &str) -> AppResult {
        self.exec(&format!("DELETE FROM {OBJECTS} WHERE kind = ? AND name = ?"), vec![SqlValue::Text(kind.into()), SqlValue::Text(name.into())]).map(|_| ())
    }

    fn rename_object(&mut self, kind: &str, old: &str, new: &str) -> AppResult {
        self.exec(&format!("UPDATE {OBJECTS} SET name = ? WHERE kind = ? AND name = ?"), vec![SqlValue::Text(new.into()), SqlValue::Text(kind.into()), SqlValue::Text(old.into())])
            .map(|_| ())
    }

    fn compact(&mut self) -> AppResult {
        self.exec("VACUUM", vec![]).map(|_| ())
    }
}

/// sqlite's own words, as python's `str(sqlite3.Error)`
fn sqlite_message(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(_, Some(m)) => m.clone(),
        other => other.to_string(),
    }
}
