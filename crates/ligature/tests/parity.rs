//! rust answers = python ligature answers (fixtures from `tools/ligature_fixtures.py`)

use ligature::application::editor::Editor;
use ligature::application::ports::{DiagramFiles, FileFormat};
use ligature::application::types::Dialect;
use ligature::infrastructure::files::JsonDiagramFiles;
use serde_json::Value;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

/// python writes a fresh int position as `100`, a loaded one as `100.0` (float()) ; rust always `100.0`
/// => python text with every number as float, same formatting (indent 1, key order)
fn as_python_after_load(text: &str) -> String {
    fn floats(v: Value) -> Value {
        match v {
            Value::Array(a) => Value::Array(a.into_iter().map(floats).collect()),
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| match (&*k, v) {
                ("x" | "y", Value::Number(n)) => (k, serde_json::json!(n.as_f64().unwrap())),
                (_, v) => (k, floats(v)),
            }).collect()),
            other => other,
        }
    }
    let v = floats(serde_json::from_str(text).unwrap());
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
    serde::Serialize::serialize(&v, &mut ser).unwrap();
    String::from_utf8(buf).unwrap()
}

fn editor() -> Editor {
    let mut n = 0;
    Editor::new(Box::new(JsonDiagramFiles), Some(Box::new(move || { n += 1; format!("id{n}") })))
}

#[test]
fn demos_save_the_same_bytes() {
    let cases: [(&str, fn(&mut Editor) -> ligature::application::errors::AppResult); 3] =
        [("school", ligature::demo::school_er), ("university", ligature::demo::university_er), ("shapes", ligature::demo::shapes_uml)];
    for (name, build) in cases {
        let mut e = editor();
        build(&mut e).unwrap();
        let ours = String::from_utf8(e.encode(FileFormat::Ligature, None).unwrap()).unwrap();
        let python = String::from_utf8(fixture(&format!("{name}.ligature"))).unwrap();
        assert_eq!(ours, as_python_after_load(&python), "{name}.ligature");
    }
}

#[test]
fn python_files_round_trip() {
    for name in ["school", "university", "shapes", "tricky"] {
        let python = fixture(&format!("{name}.ligature"));
        let d = JsonDiagramFiles.decode(&python).unwrap();
        let again = JsonDiagramFiles.encode(&d, FileFormat::Ligature, None).unwrap();
        assert_eq!(String::from_utf8(again).unwrap(), as_python_after_load(&String::from_utf8(python).unwrap()), "{name}");
    }
}

#[test]
fn sql_matches_python_in_every_dialect() {
    for name in ["school", "university", "tricky"] {
        let mut e = editor();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.ligature"));
        e.open(path.to_str().unwrap()).unwrap();
        for dialect in Dialect::ALL {
            let python = String::from_utf8(fixture(&format!("{name}.{}.sql", dialect.value()))).unwrap();
            assert_eq!(e.schema(dialect).sql, python, "{name} {}", dialect.value());
        }
    }
}

#[test]
fn tables_and_issues_match_python() {
    for name in ["school", "university", "tricky"] {
        let d = JsonDiagramFiles.decode(&fixture(&format!("{name}.ligature"))).unwrap();
        let schema = ligature::domain::to_tables(&d);
        let python: Vec<Value> = serde_json::from_slice(&fixture(&format!("{name}.tables.json"))).unwrap();
        let (issues, tables) = python.split_last().unwrap();
        assert_eq!(tables.len(), schema.tables.len(), "{name} table count");
        for (t, p) in schema.tables.iter().zip(tables) {
            assert_eq!(t.name, p["name"].as_str().unwrap());
            assert_eq!(t.source, p["source"].as_str().unwrap());
            let cols: Vec<Value> = t.columns.iter().map(|c| serde_json::json!([c.name, c.r#type, c.primary, c.nullable, c.foreign])).collect();
            assert_eq!(Value::Array(cols), p["columns"], "{name}.{}", t.name);
            let fks: Vec<Value> = t.foreign_keys.iter().map(|f| serde_json::json!([f.columns, f.table, f.references, f.unique])).collect();
            assert_eq!(Value::Array(fks), p["foreign_keys"], "{name}.{} fks", t.name);
        }
        let ours: Vec<Value> = schema.issues.iter().map(|i| serde_json::json!([i.kind.value(), i.subject])).collect();
        assert_eq!(Value::Array(ours), issues["issues"], "{name} issues");
    }
}

#[test]
fn pictures_from_python_open() {
    let want = JsonDiagramFiles.decode(&fixture("shapes.ligature")).unwrap();
    assert_eq!(JsonDiagramFiles.decode(&fixture("shapes.png")).unwrap(), want);
    assert_eq!(JsonDiagramFiles.decode(&fixture("shapes.svg")).unwrap(), want);
    // and ours back in
    let png = ligature::infrastructure::files::png_with_source(&fixture("shapes.png"), &fixture("school.ligature")).unwrap();
    assert_eq!(JsonDiagramFiles.decode(&png).unwrap(), JsonDiagramFiles.decode(&fixture("school.ligature")).unwrap());
}

#[test]
fn undo_redo_and_dirty() {
    let mut e = editor();
    e.new_diagram(ligature::application::types::DiagramKind::Er, "");
    assert!(!e.dirty());
    let a = e.add_entity(0.0, 0.0, "Entity");
    e.set_title("T");
    e.set_title("Tit");
    assert!(e.dirty());
    e.undo(); // both title edits = one step
    assert_eq!(e.diagram().title, "");
    e.undo();
    assert!(e.diagram().entity(&a).is_none());
    assert!(!e.dirty());
    e.redo();
    assert!(e.diagram().entity(&a).is_some());
    let copied = e.copy(&[a.clone()]).unwrap();
    let pasted = e.paste(&copied, None).unwrap();
    assert_eq!(e.diagram().entity(&pasted[0]).unwrap().name, "Entity 2");
}
