//! edit an access file in place (= python `access_native.py`): `FolioAccess.jar serve` keeps it open,
//! tables mirrored in in-memory sqlite ; each change -> mirror then file ; refused -> mirror rolled back | reloaded
//! jackcess can't rename / retype / delete fields | tables => those refused ; folio objects -> hidden `USys_FolioObjects`

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use serde_json::{json, Value};

use super::access_files::AccessAdapter;
use super::sqlite::{py_dumps, to_sql, SqliteDatabase, OBJECTS};
use crate::application::errors::*;
use crate::application::ports::{AccessDatabase, AccessFiles, DatabaseGateway, Row, RowQuery};
use crate::domain::schema::{create_table_sql, quote, Field, FieldType, ForeignKey, Table};
use crate::domain::value::Val;

const HIDDEN: [&str; 3] = ["MSys", "USys", "~"];
pub const OBJECT_TABLE: &str = "USys_FolioObjects";

pub fn is_access_file(path: &str) -> bool {
    let l = path.to_lowercase();
    l.ends_with(".accdb") || l.ends_with(".mdb")
}

fn lock_file(path: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(path);
    p.with_extension(if path.to_lowercase().ends_with(".accdb") { "laccdb" } else { "ldb" })
}

fn kind_type(k: &str) -> FieldType {
    match k {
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

fn type_kind(t: FieldType) -> &'static str {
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

fn lost() -> AppError {
    file_access("The connection to the Access file was lost.")
}

fn jv(v: &Val) -> Value {
    match v {
        Val::Null => Value::Null,
        Val::Int(i) => json!(i),
        Val::Real(r) => json!(r),
        Val::Text(s) => json!(s),
    }
}

fn row_json(r: &Row) -> Value {
    Value::Object(r.iter().map(|(k, v)| (k.clone(), jv(v))).collect())
}

fn val_of(v: &Value) -> Val {
    match v {
        Value::Null => Val::Null,
        Value::Bool(b) => Val::Int(*b as i64),
        Value::Number(n) => n.as_i64().map(Val::Int).unwrap_or_else(|| Val::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => Val::Text(s.clone()),
        other => Val::Text(other.to_string()),
    }
}

/// running helper: one json request per line in, one answer per line out
pub struct Session {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Session {
    fn start(adapter: &AccessAdapter, path: &str) -> AppResult<Self> {
        let mut child = adapter.command(&["serve", path])?.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
            .map_err(|_| file_format("Folio couldn't start Java to work with Access files."))?;
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Ok(Session { child, stdin, stdout })
    }

    pub fn request(&mut self, msg: Value) -> AppResult<Value> {
        if self.child.try_wait().ok().flatten().is_some() {
            return Err(lost());
        }
        self.stdin.write_all(format!("{msg}\n").as_bytes()).map_err(|_| lost())?;
        self.stdin.flush().map_err(|_| lost())?;
        let mut line = String::new();
        if self.stdout.read_line(&mut line).map_err(|_| lost())? == 0 {
            return Err(lost());
        }
        let answer: Value = serde_json::from_str(&line).map_err(|_| lost())?;
        if answer.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return Err(design("Access refused that change."));
        }
        Ok(answer)
    }

    fn close(mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.request(json!({"op": "close"}));
            drop(self.stdin);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if self.child.try_wait().ok().flatten().is_some() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = self.child.kill();
        }
    }
}

#[derive(Default)]
pub struct AccessBacked {
    pub adapter: AccessAdapter,
    mirror: SqliteDatabase,
    session: Option<Session>,
    access_path: Option<String>,
    backed_up: bool,
    has_objects: bool,
}

impl AccessBacked {
    fn session(&mut self) -> AppResult<&mut Session> {
        self.session.as_mut().ok_or_else(not_open)
    }

    fn build(&mut self, data: &Value) -> AppResult {
        let db = self.mirror.conn()?;
        let _ = db.execute_batch("PRAGMA foreign_keys=OFF");
        self.has_objects = false;
        let mut tables: Vec<&Value> = vec![];
        let all = data["tables"].as_array().ok_or_else(|| file_format("Folio couldn't open that Access file."))?;
        for t in all {
            let name = t["name"].as_str().unwrap_or("");
            if name == OBJECT_TABLE {
                self.has_objects = true;
                for r in t["rows"].as_array().cloned().unwrap_or_default() {
                    let r = r.as_array().cloned().unwrap_or_default();
                    let g = |i: usize| r.get(i).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    db.execute(&format!("INSERT OR REPLACE INTO {OBJECTS} (kind, name, data) VALUES (?,?,?)"), [g(0), g(1), g(2)]).map_err(|e| super::sqlite::translate(&e))?;
                }
                continue;
            }
            if HIDDEN.iter().any(|p| name.starts_with(p)) {
                continue;
            }
            tables.push(t);
        }
        let rels = data["relationships"].as_array().cloned().unwrap_or_default();
        let names: Vec<&str> = tables.iter().map(|t| t["name"].as_str().unwrap_or("")).collect();
        for t in &tables {
            let name = t["name"].as_str().unwrap_or("");
            let cols = t["columns"].as_array().cloned().unwrap_or_default();
            let keys = cols.iter().filter(|c| c["key"].as_bool() == Some(true)).count();
            let fields: Vec<Field> = cols.iter().map(|c| {
                let b = |k: &str| c[k].as_bool().unwrap_or(false);
                let kind = c["type"].as_str().unwrap_or("text");
                Field { name: c["name"].as_str().unwrap_or("").into(), ftype: kind_type(kind), primary_key: b("key"), autonumber: keys == 1 && b("key") && kind == "autonumber",
                        required: b("required") && !b("key"), unique: b("unique") && !b("key"), default: None, currency: c["currency"].as_str().unwrap_or("").into() }
            }).collect();
            let mut fks = vec![];
            for r in rels.iter().filter(|r| r["child"].as_str() == Some(name) && names.contains(&r["parent"].as_str().unwrap_or(""))) {
                let parent = tables.iter().find(|p| p["name"] == r["parent"]).unwrap();
                let pcols = parent["columns"].as_array().cloned().unwrap_or_default();
                let target = pcols.iter().find(|c| c["name"] == r["parentField"]);
                let pk_count = pcols.iter().filter(|c| c["key"].as_bool() == Some(true)).count();
                if target.is_some_and(|c| (c["key"].as_bool() == Some(true) && pk_count == 1) || c["unique"].as_bool() == Some(true)) {
                    fks.push(ForeignKey { field: r["childField"].as_str().unwrap_or("").into(), ref_table: r["parent"].as_str().unwrap_or("").into(),
                                          ref_field: r["parentField"].as_str().unwrap_or("").into(), on_delete: "NO ACTION".into() });
                }
            }
            let sql = create_table_sql(&Table { name: name.into(), fields, foreign_keys: fks, locked: false }, None).map_err(|e| design(&e.0))?;
            db.execute_batch(&sql).map_err(|e| super::sqlite::translate(&e))?;
        }
        for t in &tables {
            let cols: Vec<String> = t["columns"].as_array().cloned().unwrap_or_default().iter().map(|c| c["name"].as_str().unwrap_or("").to_string()).collect();
            self.fill(t["name"].as_str().unwrap_or(""), &cols, t["rows"].as_array().cloned().unwrap_or_default())?;
        }
        let _ = self.mirror.conn()?.execute_batch("PRAGMA foreign_keys=ON");
        Ok(())
    }

    fn fill(&self, name: &str, columns: &[String], rows: Vec<Value>) -> AppResult {
        if rows.is_empty() {
            return Ok(());
        }
        let db = self.mirror.conn()?;
        let sql = format!("INSERT INTO {} ({}) VALUES ({})", quote(name), columns.iter().map(|c| quote(c)).collect::<Vec<_>>().join(", "), vec!["?"; columns.len()].join(", "));
        let mut st = db.prepare(&sql).map_err(|e| super::sqlite::translate(&e))?;
        for r in rows {
            let vals: Vec<_> = r.as_array().cloned().unwrap_or_default().iter().map(|v| to_sql(&val_of(v))).collect();
            st.execute(rusqlite::params_from_iter(vals)).map_err(|e| super::sqlite::translate(&e))?;
        }
        Ok(())
    }

    /// reload all from file (after a change failed half way)
    fn resync(&mut self) -> AppResult {
        let data = self.session()?.request(json!({"op": "load"}))?["data"].clone();
        {
            let db = self.mirror.conn()?;
            let _ = db.execute_batch("PRAGMA foreign_keys=OFF");
            let names: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
                .map_err(|e| super::sqlite::translate(&e))?;
            for n in names {
                let _ = db.execute_batch(&format!("DROP TABLE {}", quote(&n)));
            }
            let _ = db.execute_batch(&format!("CREATE TABLE {OBJECTS} (kind TEXT NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY (kind, name))"));
        }
        self.build(&data)
    }

    fn reload_table(&mut self, name: &str) -> AppResult {
        let t = self.session()?.request(json!({"op": "dump", "table": name}))?["table"].clone();
        let db = self.mirror.conn()?;
        let _ = db.execute_batch("PRAGMA foreign_keys=OFF");
        let _ = db.execute_batch(&format!("DELETE FROM {}", quote(name)));
        let cols: Vec<String> = t["columns"].as_array().cloned().unwrap_or_default().iter().map(|c| c["name"].as_str().unwrap_or("").to_string()).collect();
        self.fill(name, &cols, t["rows"].as_array().cloned().unwrap_or_default())?;
        let _ = self.mirror.conn()?.execute_batch("PRAGMA foreign_keys=ON");
        Ok(())
    }

    /// one copy of file as before folio's first change
    fn before_write(&mut self) -> AppResult {
        if self.backed_up {
            return Ok(());
        }
        let Some(p) = self.access_path.clone() else { return Ok(()) };
        let src = std::path::Path::new(&p);
        let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = src.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let backup = src.with_file_name(format!("{stem}.folio-backup.{ext}"));
        if !backup.exists() {
            std::fs::copy(src, &backup).map_err(|_| file_access("Folio couldn't make a safety copy of the Access file before changing it."))?;
        }
        self.backed_up = true;
        Ok(())
    }

    fn send(&mut self, msg: Value) -> AppResult<Value> {
        self.before_write()?;
        self.session()?.request(msg)
    }

    fn spec(t: &Table) -> Value {
        json!({"name": t.name, "columns": t.fields.iter().map(|f| json!({"name": f.name, "type": if f.autonumber { "autonumber" } else { type_kind(f.ftype) },
            "key": f.primary_key, "unique": f.unique, "required": f.required, "currency": f.currency})).collect::<Vec<_>>(), "rows": []})
    }

    fn ensure_objects(&mut self) -> AppResult {
        if self.has_objects {
            return Ok(());
        }
        self.send(json!({"op": "createTable", "spec": {"name": OBJECT_TABLE, "columns": [
            {"name": "kind", "type": "text", "key": true}, {"name": "name", "type": "text", "key": true}, {"name": "data", "type": "longtext"}], "rows": []}}))?;
        self.has_objects = true;
        Ok(())
    }
}

impl DatabaseGateway for AccessBacked {
    fn path(&self) -> Option<String> {
        self.access_path.clone()
    }

    fn create(&mut self, path: &str) -> AppResult {
        if std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false) {
            return Err(file_access("That file already exists."));
        }
        self.adapter.write(path, &AccessDatabase::default())?;
        self.open(path)
    }

    fn open(&mut self, path: &str) -> AppResult {
        if !std::path::Path::new(path).is_file() {
            return Err(file_access("The file couldn't be opened."));
        }
        if lock_file(path).exists() {
            return Err(file_access("The file seems to be open in Microsoft Access (or Access closed badly). Close it there, or delete the lock file next to it, and try again."));
        }
        self.close();
        let mut session = Session::start(&self.adapter, path)?;
        let data = match session.request(json!({"op": "load"})) {
            Ok(a) => a["data"].clone(),
            Err(e) => {
                session.close();
                return Err(if e.kind == Kind::Design { file_format("Folio couldn't open that Access file (it may be encrypted or from a newer version of Access).") } else { e });
            }
        };
        self.mirror.connect(":memory:")?;
        self.session = Some(session);
        self.access_path = Some(path.into());
        self.backed_up = false;
        if let Err(e) = self.build(&data) {
            self.close();
            return Err(e);
        }
        Ok(())
    }

    fn close(&mut self) {
        if let Some(s) = self.session.take() {
            s.close();
        }
        self.access_path = None;
        self.mirror.close();
    }

    fn read_schema(&self) -> AppResult<Vec<Table>> {
        self.mirror.read_schema()
    }

    fn create_table(&mut self, t: &Table) -> AppResult {
        self.mirror.create_table(t)?;
        let r = (|| {
            self.send(json!({"op": "createTable", "spec": Self::spec(t)}))?;
            for k in &t.foreign_keys {
                self.send(json!({"op": "addRelationship", "relationship": {"parent": k.ref_table, "parentField": k.ref_field, "child": t.name, "childField": k.field,
                                 "cascade": k.on_delete == "CASCADE", "setNull": k.on_delete == "SET NULL"}}))?;
            }
            Ok(())
        })();
        if r.is_err() {
            let _ = self.mirror.conn()?.execute_batch(&format!("DROP TABLE IF EXISTS {}", quote(&t.name)));
        }
        r
    }

    fn rebuild_table(&mut self, old_name: &str, t: &Table, column_map: &[(String, Option<String>)]) -> AppResult {
        let refuse = || design("Folio can't change or remove existing fields of an Access file. You can add fields and links; for anything else use Access.");
        let old = self.read_schema()?.into_iter().find(|x| x.name == old_name);
        let Some(old) = old.filter(|_| old_name == t.name) else { return Err(refuse()) };
        let mapped: std::collections::BTreeSet<&String> = column_map.iter().filter_map(|(_, o)| o.as_ref()).collect();
        if mapped != old.fields.iter().map(|f| &f.name).collect() {
            return Err(refuse());
        }
        let mut added = vec![];
        for f in &t.fields {
            match column_map.iter().find(|(n, _)| *n == f.name).and_then(|(_, o)| o.clone()) {
                None => {
                    if f.primary_key || f.autonumber {
                        return Err(refuse());
                    }
                    added.push(f.clone());
                }
                Some(src) => {
                    let b = old.field(&src).ok_or_else(refuse)?;
                    if src != f.name || b.ftype != f.ftype || b.primary_key != f.primary_key || b.autonumber != f.autonumber || b.required != f.required || b.unique != f.unique
                       || b.default.clone().unwrap_or_default() != f.default.clone().unwrap_or_default() || b.currency != f.currency {
                        return Err(refuse());
                    }
                }
            }
        }
        let key = |k: &ForeignKey| (k.field.clone(), k.ref_table.clone(), k.ref_field.clone(), k.on_delete.clone());
        let old_keys: std::collections::BTreeSet<_> = old.foreign_keys.iter().map(key).collect();
        let new_keys: std::collections::BTreeSet<_> = t.foreign_keys.iter().map(key).collect();
        if !old_keys.is_subset(&new_keys) {
            return Err(refuse());
        }
        self.mirror.rebuild_table(old_name, t, column_map)?;
        let r = (|| {
            for f in &added {
                self.send(json!({"op": "addColumn", "table": t.name, "column": {"name": f.name, "type": type_kind(f.ftype), "required": f.required, "key": false, "currency": f.currency}}))?;
            }
            if !added.is_empty() {
                self.reload_table(&t.name)?;
            }
            for (field, parent, pf, action) in new_keys.difference(&old_keys) {
                self.send(json!({"op": "addRelationship", "relationship": {"parent": parent, "parentField": pf, "child": t.name, "childField": field,
                                 "cascade": action == "CASCADE", "setNull": action == "SET NULL"}}))?;
            }
            Ok(())
        })();
        if r.is_err() {
            let _ = self.resync();
        }
        r
    }

    fn drop_table(&mut self, _name: &str) -> AppResult {
        Err(design("Folio can't delete tables from an Access file."))
    }

    fn count_table(&self, t: &Table, q: &RowQuery) -> AppResult<i64> {
        self.mirror.count_table(t, q)
    }
    fn fetch_table(&self, t: &Table, q: &RowQuery, offset: i64, limit: i64) -> AppResult<Vec<(i64, Vec<Val>)>> {
        self.mirror.fetch_table(t, q, offset, limit)
    }
    fn get_row(&self, t: &Table, row_id: i64) -> AppResult<Option<Row>> {
        self.mirror.get_row(t, row_id)
    }

    fn insert_row(&mut self, t: &Table, values: &Row, row_id: Option<i64>) -> AppResult<i64> {
        let supplied: Vec<&String> = values.iter().map(|(k, _)| k).collect();
        let autos: Vec<&Field> = t.fields.iter().filter(|f| f.autonumber).collect();
        let c = self.mirror.conn()?;
        c.execute_batch("SAVEPOINT folio_access_insert").map_err(|e| super::sqlite::translate(&e))?;
        let r = (|| -> AppResult<i64> {
            let mut rid = self.mirror.insert_row(t, values, row_id)?;
            let stored = self.mirror.get_row(t, rid)?.unwrap_or_default();
            let send: Row = stored.iter().filter(|(k, v)| !v.is_null() && !(autos.iter().any(|a| &a.name == k) && !supplied.contains(&k))).cloned().collect();
            let answer = self.send(json!({"op": "insert", "table": t.name, "values": row_json(&send)}))?;
            let pk = t.primary_key();
            let alias = if pk.len() == 1 && pk[0].ftype == FieldType::Integer { Some(pk[0].name.clone()) } else { None };
            for f in &autos {
                if supplied.contains(&&f.name) {
                    continue;
                }
                let generated = val_of(&answer["generated"][&f.name]);
                let current = stored.iter().find(|(k, _)| *k == f.name).map(|(_, v)| v.clone()).unwrap_or_default();
                if !generated.is_null() && generated != current {
                    self.mirror.conn()?.execute(&format!("UPDATE {} SET {} = ? WHERE rowid = ?", quote(&t.name), quote(&f.name)), rusqlite::params![to_sql(&generated), rid])
                        .map_err(|e| super::sqlite::translate(&e))?;
                    if alias.as_deref() == Some(&f.name) {
                        rid = generated.as_f64().unwrap_or(rid as f64) as i64;
                    }
                }
            }
            Ok(rid)
        })();
        let c = self.mirror.conn()?;
        match &r {
            Ok(_) => { let _ = c.execute_batch("RELEASE folio_access_insert"); }
            Err(_) => { let _ = c.execute_batch("ROLLBACK TO folio_access_insert; RELEASE folio_access_insert"); }
        }
        r
    }

    fn update_row(&mut self, t: &Table, row_id: i64, values: &Row) -> AppResult {
        if values.is_empty() {
            return Ok(());
        }
        let Some(old) = self.mirror.get_row(t, row_id)? else { return Ok(()) };
        let c = self.mirror.conn()?;
        c.execute_batch("SAVEPOINT folio_access_update").map_err(|e| super::sqlite::translate(&e))?;
        let r = self.mirror.update_row(t, row_id, values).and_then(|_| self.send(json!({"op": "update", "table": t.name, "match": row_json(&old), "values": row_json(values)})).map(|_| ()));
        let c = self.mirror.conn()?;
        match &r {
            Ok(_) => { let _ = c.execute_batch("RELEASE folio_access_update"); }
            Err(_) => { let _ = c.execute_batch("ROLLBACK TO folio_access_update; RELEASE folio_access_update"); }
        }
        r
    }

    fn delete_rows(&mut self, t: &Table, row_ids: &[i64]) -> AppResult {
        let olds: Vec<Row> = row_ids.iter().filter_map(|r| self.mirror.get_row(t, *r).ok().flatten()).collect();
        let c = self.mirror.conn()?;
        c.execute_batch("SAVEPOINT folio_access_delete").map_err(|e| super::sqlite::translate(&e))?;
        let mut done = 0;
        let r = (|| {
            self.mirror.delete_rows(t, row_ids)?;
            for o in &olds {
                self.send(json!({"op": "delete", "table": t.name, "match": row_json(o)}))?;
                done += 1;
            }
            Ok(())
        })();
        let c = self.mirror.conn()?;
        match &r {
            Ok(_) => { let _ = c.execute_batch("RELEASE folio_access_delete"); }
            Err(_) => {
                let _ = c.execute_batch("ROLLBACK TO folio_access_delete; RELEASE folio_access_delete");
                if done > 0 {
                    let _ = self.resync();
                }
            }
        }
        r
    }

    fn bulk_insert(&mut self, t: &Table, columns: &[String], rows: &[Vec<Val>]) -> AppResult<usize> {
        let c = self.mirror.conn()?;
        c.execute_batch("SAVEPOINT folio_access_bulk").map_err(|e| super::sqlite::translate(&e))?;
        let r = self.mirror.bulk_insert(t, columns, rows).and_then(|_| self.send(json!({"op": "bulkInsert", "table": t.name, "columns": columns,
            "rows": rows.iter().map(|r| r.iter().map(jv).collect::<Vec<_>>()).collect::<Vec<_>>()})).map(|_| ()));
        let c = self.mirror.conn()?;
        match &r {
            Ok(_) => { let _ = c.execute_batch("RELEASE folio_access_bulk"); }
            Err(_) => { let _ = c.execute_batch("ROLLBACK TO folio_access_bulk; RELEASE folio_access_bulk"); }
        }
        r?;
        self.reload_table(&t.name)?;
        Ok(rows.len())
    }

    fn lookup(&self, t: &Table, key: &str, label: &str) -> AppResult<Vec<(Val, Val)>> {
        self.mirror.lookup(t, key, label)
    }
    fn check_select(&self, sql: &str) -> AppResult<Vec<String>> {
        self.mirror.check_select(sql)
    }
    fn count_query(&self, sql: &str, q: &RowQuery) -> AppResult<i64> {
        self.mirror.count_query(sql, q)
    }
    fn fetch_query(&self, sql: &str, q: &RowQuery, offset: i64, limit: i64) -> AppResult<(Vec<String>, Vec<Vec<Val>>)> {
        self.mirror.fetch_query(sql, q, offset, limit)
    }
    fn list_objects(&self, kind: &str) -> AppResult<Vec<String>> {
        self.mirror.list_objects(kind)
    }
    fn load_object(&self, kind: &str, name: &str) -> AppResult<Option<Value>> {
        self.mirror.load_object(kind, name)
    }

    fn save_object(&mut self, kind: &str, name: &str, data: &Value) -> AppResult {
        let exists = self.mirror.load_object(kind, name)?.is_some();
        let text = py_dumps(data);
        self.ensure_objects()?;
        if exists {
            self.send(json!({"op": "update", "table": OBJECT_TABLE, "match": {"kind": kind, "name": name}, "values": {"data": text}}))?;
        } else {
            self.send(json!({"op": "insert", "table": OBJECT_TABLE, "values": {"kind": kind, "name": name, "data": text}}))?;
        }
        self.mirror.save_object(kind, name, data)
    }

    fn delete_object(&mut self, kind: &str, name: &str) -> AppResult {
        if self.mirror.load_object(kind, name)?.is_some() {
            self.send(json!({"op": "delete", "table": OBJECT_TABLE, "match": {"kind": kind, "name": name}}))?;
        }
        self.mirror.delete_object(kind, name)
    }

    fn rename_object(&mut self, kind: &str, old: &str, new: &str) -> AppResult {
        if self.mirror.load_object(kind, old)?.is_some() {
            self.send(json!({"op": "update", "table": OBJECT_TABLE, "match": {"kind": kind, "name": old}, "values": {"name": new}}))?;
        }
        self.mirror.rename_object(kind, old, new)
    }

    fn compact(&mut self) -> AppResult {
        Err(design("Access files can't be compacted from Folio."))
    }
}

/// gateway app sees: sqlite files -> SqliteDatabase, access files -> AccessBacked (by extension)
#[derive(Default)]
pub struct Router {
    pub sqlite: SqliteDatabase,
    pub access: AccessBacked,
    on_access: bool,
}

impl Router {
    fn cur(&self) -> &dyn DatabaseGateway {
        if self.on_access { &self.access } else { &self.sqlite }
    }
    fn cur_mut(&mut self) -> &mut dyn DatabaseGateway {
        if self.on_access { &mut self.access } else { &mut self.sqlite }
    }
}

impl DatabaseGateway for Router {
    fn path(&self) -> Option<String> {
        self.cur().path()
    }
    fn create(&mut self, path: &str) -> AppResult {
        self.close();
        self.on_access = is_access_file(path);
        self.cur_mut().create(path)
    }
    fn open(&mut self, path: &str) -> AppResult {
        self.close();
        self.on_access = is_access_file(path);
        self.cur_mut().open(path)
    }
    fn close(&mut self) {
        self.cur_mut().close()
    }
    fn read_schema(&self) -> AppResult<Vec<Table>> {
        self.cur().read_schema()
    }
    fn create_table(&mut self, t: &Table) -> AppResult {
        self.cur_mut().create_table(t)
    }
    fn rebuild_table(&mut self, old: &str, t: &Table, m: &[(String, Option<String>)]) -> AppResult {
        self.cur_mut().rebuild_table(old, t, m)
    }
    fn drop_table(&mut self, n: &str) -> AppResult {
        self.cur_mut().drop_table(n)
    }
    fn count_table(&self, t: &Table, q: &RowQuery) -> AppResult<i64> {
        self.cur().count_table(t, q)
    }
    fn fetch_table(&self, t: &Table, q: &RowQuery, o: i64, l: i64) -> AppResult<Vec<(i64, Vec<Val>)>> {
        self.cur().fetch_table(t, q, o, l)
    }
    fn get_row(&self, t: &Table, r: i64) -> AppResult<Option<Row>> {
        self.cur().get_row(t, r)
    }
    fn insert_row(&mut self, t: &Table, v: &Row, r: Option<i64>) -> AppResult<i64> {
        self.cur_mut().insert_row(t, v, r)
    }
    fn update_row(&mut self, t: &Table, r: i64, v: &Row) -> AppResult {
        self.cur_mut().update_row(t, r, v)
    }
    fn delete_rows(&mut self, t: &Table, r: &[i64]) -> AppResult {
        self.cur_mut().delete_rows(t, r)
    }
    fn bulk_insert(&mut self, t: &Table, c: &[String], r: &[Vec<Val>]) -> AppResult<usize> {
        self.cur_mut().bulk_insert(t, c, r)
    }
    fn lookup(&self, t: &Table, k: &str, l: &str) -> AppResult<Vec<(Val, Val)>> {
        self.cur().lookup(t, k, l)
    }
    fn check_select(&self, s: &str) -> AppResult<Vec<String>> {
        self.cur().check_select(s)
    }
    fn count_query(&self, s: &str, q: &RowQuery) -> AppResult<i64> {
        self.cur().count_query(s, q)
    }
    fn fetch_query(&self, s: &str, q: &RowQuery, o: i64, l: i64) -> AppResult<(Vec<String>, Vec<Vec<Val>>)> {
        self.cur().fetch_query(s, q, o, l)
    }
    fn list_objects(&self, k: &str) -> AppResult<Vec<String>> {
        self.cur().list_objects(k)
    }
    fn load_object(&self, k: &str, n: &str) -> AppResult<Option<Value>> {
        self.cur().load_object(k, n)
    }
    fn save_object(&mut self, k: &str, n: &str, d: &Value) -> AppResult {
        self.cur_mut().save_object(k, n, d)
    }
    fn delete_object(&mut self, k: &str, n: &str) -> AppResult {
        self.cur_mut().delete_object(k, n)
    }
    fn rename_object(&mut self, k: &str, o: &str, n: &str) -> AppResult {
        self.cur_mut().rename_object(k, o, n)
    }
    fn compact(&mut self) -> AppResult {
        self.cur_mut().compact()
    }
}
