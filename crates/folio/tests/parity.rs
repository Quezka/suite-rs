//! rust answers = python folio answers (fixtures from `tools/folio_fixtures.py`)

use folio::application::demo::build_library;
use folio::application::ports::RowQuery;
use folio::application::records::*;
use folio::application::workspace::Workspace;
use folio::domain::query::criterion_sql;
use folio::domain::schema::{create_table_sql, Field, ForeignKey, Table};
use folio::domain::values::{coerce, detect_currency, guess_type, parse_number};
use folio::infrastructure::access_files::AccessAdapter;
use folio::infrastructure::csv::CsvAdapter;
use folio::infrastructure::settings::MemorySettings;
use folio::infrastructure::sqlite::SqliteDatabase;
use serde_json::{json, Value};

fn fx() -> Value {
    serde_json::from_str(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/python.json")).unwrap()).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn jv(v: &Val) -> Value {
    match v {
        Val::Null => Value::Null,
        Val::Int(i) => json!(i),
        Val::Real(r) => json!({"r": r}),
        Val::Text(t) => json!(t),
    }
}

fn ft(k: &str) -> FieldType {
    FieldType::from_key(k).unwrap()
}

#[test]
fn values_like_python() {
    let f = fx();
    for c in f["coerce"].as_array().unwrap() {
        let got = match coerce(s(&c[0]), ft(s(&c[1]))) {
            Ok(v) => jv(&v),
            Err(e) => json!({"err": e.0}),
        };
        assert_eq!(got, c[2], "{:?} as {}", c[0], c[1]);
    }
    for n in f["numbers"].as_array().unwrap() {
        assert_eq!(parse_number(s(&n[0])).map(|x| json!(x)).unwrap_or(Value::Null), n[1], "{:?}", n[0]);
    }
    for g in f["guess"].as_array().unwrap() {
        let samples: Vec<String> = g[0].as_array().unwrap().iter().map(|x| s(x).to_string()).collect();
        assert_eq!(guess_type(&samples).key(), s(&g[1]), "{samples:?}");
        assert_eq!(detect_currency(&samples), s(&g[2]), "{samples:?}");
    }
}

#[test]
fn criteria_and_tables_like_python() {
    let f = fx();
    for c in f["criteria"].as_array().unwrap() {
        let got = match criterion_sql("\"T\".\"f\"", s(&c[0]), ft(s(&c[1]))) {
            Ok(v) => json!(v),
            Err(e) => json!({"err": e.0}),
        };
        assert_eq!(got, c[2], "{:?}", c[0]);
    }
    let field = |n: &str, t: FieldType| Field::new(n, t);
    let mut id = field("id", FieldType::Integer);
    id.primary_key = true;
    id.autonumber = true;
    let mut name = field("name", FieldType::Text);
    name.required = true;
    name.unique = true;
    let mut born = field("born", FieldType::Date);
    born.default = Some("today".into());
    let mut pay = field("pay", FieldType::Currency);
    pay.currency = "usd".into();
    pay.default = Some("1.234,5".into());
    let mut ok = field("ok", FieldType::YesNo);
    ok.default = Some("yes".into());
    let mut note = field("note", FieldType::LongText);
    note.default = Some("it's".into());
    let mut a = field("a", FieldType::Integer);
    a.primary_key = true;
    let mut b = field("b", FieldType::Text);
    b.primary_key = true;
    let mut when = field("when", FieldType::DateTime);
    when.default = Some("now".into());
    let mut x = field("x", FieldType::Number);
    x.default = Some("2.50".into());
    let t = |n: &str, fields: Vec<Field>, keys: Vec<ForeignKey>| Table { name: n.into(), fields, foreign_keys: keys, locked: false };
    let fk = |f: &str, t: &str, r: &str, d: &str| ForeignKey { field: f.into(), ref_table: t.into(), ref_field: r.into(), on_delete: d.into() };
    let mut pk_text = field("a", FieldType::Text);
    pk_text.primary_key = true;
    pk_text.autonumber = true;
    let mut auto_alone = field("a", FieldType::Integer);
    auto_alone.autonumber = true;
    let mut bad_default = field("a", FieldType::Integer);
    bad_default.default = Some("x".into());
    let tables = vec![t("People", vec![id, name, born, pay, ok, note], vec![]),
                      t("Pairs", vec![a, b, when, x], vec![fk("a", "People", "id", "CASCADE"), fk("b", "People", "name", "weird")]),
                      t("", vec![field("x", FieldType::Text)], vec![]), t("_folio_x", vec![field("x", FieldType::Text)], vec![]), t("T", vec![], vec![]),
                      t("T", vec![field("a", FieldType::Text), field("A", FieldType::Text)], vec![]), t("T", vec![pk_text], vec![]), t("T", vec![auto_alone], vec![]),
                      t("T", vec![bad_default], vec![])];
    for (table, want) in tables.iter().zip(f["create"].as_array().unwrap()) {
        let got = match create_table_sql(table, None) {
            Ok(v) => json!(v),
            Err(e) => json!({"err": e.0}),
        };
        assert_eq!(&got, want);
    }
}

fn workspace(path: &std::path::Path) -> Workspace {
    let mut ws = Workspace::new(Box::new(SqliteDatabase::default()), Box::new(CsvAdapter), Box::new(AccessAdapter::default()), Box::new(MemorySettings::default()));
    ws.open(&path.display().to_string()).unwrap();
    ws
}

fn tmp_copy(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("folio-{name}-{}.db", std::process::id()));
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/python.db"), &p).unwrap();
    p
}

#[test]
fn python_database_reads_the_same() {
    let f = fx();
    let path = tmp_copy("read");
    let ws = workspace(&path);
    let tables: Vec<Value> = ws.tables().unwrap().iter().map(|t| json!([t.name, t.row_count, t.locked, t.fields.iter().map(|f| json!([f.name, f.ftype.key(), f.primary_key,
        f.autonumber, f.required, f.unique, if f.default.is_empty() { Value::Null } else { json!(f.default) }, f.ref_table, f.ref_field, f.on_delete, f.currency])).collect::<Vec<_>>()])).collect();
    assert_eq!(Value::Array(tables), f["store"]["tables"]);
    let rels: Vec<Value> = ws.relationships().unwrap().iter().map(|r| json!([r.child, r.child_field, r.parent, r.parent_field, r.on_delete])).collect();
    assert_eq!(Value::Array(rels), f["store"]["relationships"]);
    for (name, sql) in f["store"]["queries"].as_object().unwrap() {
        assert_eq!(ws.query(name).unwrap().sql, s(sql));
    }
    assert_eq!(json!(ws.forms().unwrap()), f["store"]["forms"]);
    assert_eq!(json!(ws.reports().unwrap()), f["store"]["reports"]);
    for (key, want) in f["pages"].as_object().unwrap() {
        if key == "search" {
            continue;
        }
        let (kind, name) = key.split_once(':').unwrap();
        let p = ws.page(&Source { kind: kind.into(), name: name.into() }, &RowQuery::default(), 0, 200).unwrap();
        let cols: Vec<Value> = p.columns.iter().map(|c| json!([c.name, c.ftype.map(|t| t.key()), c.ref_table, c.editable, c.required, c.currency])).collect();
        assert_eq!(Value::Array(cols), want["columns"], "{key}");
        let rows: Vec<Value> = p.rows.iter().map(|r| json!([r.key, r.values.iter().map(jv).collect::<Vec<_>>()])).collect();
        assert_eq!(Value::Array(rows), want["rows"], "{key}");
        assert_eq!(json!(p.total), want["total"]);
    }
    let q = RowQuery { search: "the".into(), filters: vec![("year".into(), "<>".into(), Val::Int(1961))], order_by: "pages".into(), descending: true };
    let p = ws.page(&Source::table("Books"), &q, 0, 200).unwrap();
    assert_eq!(Value::Array(p.rows.iter().map(|r| json!([r.key, r.values.iter().map(jv).collect::<Vec<_>>()])).collect()), f["pages"]["search"]["rows"]);
    for (name, want) in f["reports"].as_object().unwrap() {
        let r = ws.build_report(&ws.report(name).unwrap()).unwrap();
        let got = json!({"columns": r.columns, "group_by": r.group_by, "groups": r.groups.iter().map(|g| json!([jv(&g.key), g.rows.iter().map(|row| row.iter().map(jv).collect::<Vec<_>>()).collect::<Vec<_>>(),
            g.sums.iter().map(jv).collect::<Vec<_>>()])).collect::<Vec<_>>(), "totals": r.totals.iter().map(jv).collect::<Vec<_>>(), "row_count": r.row_count});
        assert_eq!(&got, want, "{name}");
    }
    let books = vec!["Books".to_string(), "Authors".to_string(), "Loans".to_string()];
    let col = |t: &str, f: &str| QueryColumn::new(t, f);
    let d = QueryDesign { tables: books.clone(), joins: ws.suggest_joins(&books, &[]).unwrap(), distinct: true, columns: vec![
        QueryColumn { alias: "Title".into(), ..col("Books", "title") }, QueryColumn { criteria: "Italy".into(), or_criteria: "Poland".into(), ..col("Authors", "country") },
        QueryColumn { show: false, total: "count".into(), criteria: "> 0".into(), ..col("Loans", "lent") }, QueryColumn { total: "avg".into(), sort: "desc".into(), ..col("Books", "price") }] };
    assert_eq!(ws.build_sql(&d).unwrap(), s(&f["sql"]["multi"]));
    let _ = std::fs::remove_file(path);
}

#[test]
fn rust_builds_the_same_database() {
    let f = fx();
    let p = std::env::temp_dir().join(format!("folio-build-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&p);
    let mut ws = Workspace::new(Box::new(SqliteDatabase::default()), Box::new(CsvAdapter), Box::new(AccessAdapter::default()), Box::new(MemorySettings::default()));
    ws.create(&p.display().to_string()).unwrap();
    build_library(&mut ws).unwrap();
    ws.close();
    let c = rusqlite::Connection::open(&p).unwrap();
    for (name, sql) in f["master"].as_object().unwrap() {
        let got: String = c.query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name = ?", [name], |r| r.get(0)).unwrap();
        assert_eq!(got, s(sql), "{name}");
    }
    let objects: Vec<Value> = c.prepare("SELECT kind, name, data FROM _folio_objects ORDER BY kind, name").unwrap()
        .query_map([], |r| Ok(json!([r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?]))).unwrap().map(|x| x.unwrap()).collect();
    assert_eq!(Value::Array(objects), f["objects"]);
    for (table, want) in f["data"].as_object().unwrap() {
        let mut st = c.prepare(&format!("SELECT * FROM \"{table}\" ORDER BY rowid")).unwrap();
        let n = st.column_count();
        let rows: Vec<Value> = st.query_map([], |r| Ok(Value::Array((0..n).map(|i| jv(&folio::infrastructure::sqlite::from_sql(r.get_ref(i).unwrap()))).collect()))).unwrap()
            .map(|x| x.unwrap()).collect();
        assert_eq!(&Value::Array(rows), want, "{table}");
    }
    let _ = std::fs::remove_file(p);
}

#[test]
fn undo_puts_rows_back() {
    let p = tmp_copy("undo");
    let mut ws = workspace(&p);
    let before = ws.page(&Source::table("Authors"), &RowQuery::default(), 0, 200).unwrap();
    let id = ws.insert_row("Authors", &[("name".into(), "Primo Levi".into())]).unwrap();
    ws.update_cell("Authors", id, "country", "Italy").unwrap();
    ws.delete_rows("Authors", &[id]).unwrap();
    while ws.undo().unwrap() {}
    assert_eq!(ws.page(&Source::table("Authors"), &RowQuery::default(), 0, 200).unwrap(), before);
    assert!(ws.update_cell("Books", 1, "year", "abc").is_err());
    let _ = std::fs::remove_file(p);
}
