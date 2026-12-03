//! rust answers = python gantry answers (fixtures from `tools/gantry_fixtures.py`)

use chrono::NaiveDate;
use gantry::application::editor::Editor;
use gantry::application::inputs::{AssignInput, DepInput, DepKind, ProjectInfo, ResourceInput, TaskInput};
use gantry::application::ports::ProjectFiles;
use gantry::infrastructure::files::GanFiles;
use serde_json::Value;
use std::cell::Cell;

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn files() -> GanFiles {
    GanFiles { new_uid: Box::new(|| "UNUSED".into()), today: Box::new(|| d(2026, 10, 1)) }
}

fn editor() -> Editor {
    let n = Cell::new(0);
    Editor::new(Box::new(files()), Box::new(|| d(2026, 10, 1)), Box::new(move || {
        n.set(n.get() + 1);
        format!("uid{}", n.get())
    }))
}

fn text(name: &str) -> String {
    String::from_utf8(std::fs::read(dir().join(name)).unwrap()).unwrap()
}

fn record_json(e: &Editor) -> Value {
    let r = e.project();
    let tasks: Vec<Value> = r.tasks.iter().map(|t| serde_json::json!({
        "id": t.id, "name": t.name, "parent": t.parent, "depth": t.depth, "wbs": t.wbs, "start": t.start.to_string(), "end": t.end.to_string(),
        "duration": t.duration, "complete": t.complete, "milestone": t.milestone, "summary": t.summary, "critical": t.critical, "late": t.late,
        "cost": t.cost, "successors": t.successors, "deps": t.deps.iter().map(|x| serde_json::json!([x.pred, x.kind.value(), x.lag, x.strong])).collect::<Vec<_>>(),
        "assign": t.assignments.iter().map(|a| serde_json::json!([a.resource, a.load])).collect::<Vec<_>>(),
    })).collect();
    serde_json::json!({
        "tasks": tasks,
        "resources": r.resources.iter().map(|x| serde_json::json!([x.id, x.name, x.role_name, x.tasks, x.peak_load, x.overloaded])).collect::<Vec<_>>(),
        "start": r.start.map(|x| x.to_string()), "finish": r.finish.map(|x| x.to_string()), "duration": r.duration, "complete": r.complete,
        "cost": r.cost, "late": r.late,
    })
}

/// numbers compared as f64 (python writes 100.0, serde 100)
fn same(a: &Value, b: &Value, path: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => assert!((x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9, "{path}: {x} != {y}"),
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{path} length");
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                same(p, q, &format!("{path}[{i}]"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in y {
                same(&x[k], v, &format!("{path}.{k}"));
            }
        }
        _ => assert_eq!(a, b, "{path}"),
    }
}

#[test]
fn sample_round_trips_like_python() {
    let f = files();
    let p = f.decode(text("sample.gan").as_bytes()).unwrap();
    assert_eq!(String::from_utf8(f.encode(&p)).unwrap(), text("sample.out.gan"));
}

#[test]
fn sample_record_and_csv_like_python() {
    let mut e = editor();
    e.open(dir().join("sample.gan").to_str().unwrap()).unwrap();
    same(&record_json(&e), &serde_json::from_str(&text("sample.record.json")).unwrap(), "sample");
    assert_eq!(e.csv(), text("sample.csv"));
}

fn session(e: &mut Editor) {
    e.new_project("Session");
    e.set_info(&ProjectInfo { name: "Session".into(), company: "School".into(), web_link: "https://example.org".into(), description: "A test run".into() });
    let a = e.add_task(None, None, None, "Design").unwrap();
    let b = e.add_task(None, Some(a), None, "Build").unwrap();
    let c = e.add_task(None, Some(b), None, "Test").unwrap();
    let dd = e.add_task(None, Some(c), None, "Ship").unwrap();
    let sub = e.add_task(None, None, Some(b), "Part one").unwrap();
    let sub2 = e.add_task(None, None, Some(b), "Part two").unwrap();
    let ti = |name: &str, start: NaiveDate| TaskInput::new(name, start);
    e.update_task(a, &TaskInput { duration: 4, complete: 100, notes: "Sketches".into(), ..ti("Design", d(2026, 10, 5)) }).unwrap();
    e.update_task(sub, &TaskInput { duration: 3, complete: 40, deps: vec![DepInput::after(a)], ..ti("Part one", d(2026, 10, 7)) }).unwrap();
    e.update_task(sub2, &TaskInput { duration: 2, deps: vec![DepInput { kind: DepKind::StartStart, lag: 1, ..DepInput::after(sub) }], ..ti("Part two", d(2026, 10, 7)) }).unwrap();
    e.update_task(c, &TaskInput { duration: 3, deps: vec![DepInput { lag: 2, ..DepInput::after(b) }], ..ti("Test", d(2026, 10, 5)) }).unwrap();
    e.update_task(dd, &TaskInput { milestone: true, deps: vec![DepInput { kind: DepKind::FinishFinish, ..DepInput::after(c) }], ..ti("Ship", d(2026, 10, 5)) }).unwrap();
    let alice = e.add_resource(&ResourceInput { name: "Alice".into(), rate: Some(120.0), ..Default::default() });
    let bob = e.add_resource(&ResourceInput { name: "Bob".into(), rate: Some(80.5), ..Default::default() });
    let role = e.add_role("Developer");
    e.update_resource(bob, &ResourceInput { name: "Bob".into(), role, email: "bob@example.org".into(), rate: Some(80.5), ..Default::default() }).unwrap();
    e.assign(sub, alice, 100.0);
    e.assign(sub2, alice, 50.0);
    e.assign(c, bob, 100.0);
    e.update_task(a, &TaskInput { duration: 4, complete: 100, cost: Some(250.0), assignments: vec![AssignInput { resource: alice, load: 60.0, responsible: false }],
                                  ..ti("Design", d(2026, 10, 5)) }).unwrap();
    e.add_holiday(d(2026, 10, 12));
    e.add_vacation(bob, d(2026, 10, 20), d(2026, 10, 19));
    let dup = e.duplicate(b).unwrap();
    e.indent(c);
    e.outdent(c);
    e.move_up(dd);
    e.move_down(dd);
    e.relocate(dup, None, Some(a)).unwrap();
    e.set_complete(b, 70);
    e.move_task_by(c, 3);
    e.resize_task_to(sub2, d(2026, 10, 20));
    e.link(a, dd, DepKind::FinishStart, 0).unwrap();
    e.unlink(a, dd);
    e.set_weekdays_off(&[5, 6]);
    e.rename_task(dd, "Ship it");
    e.delete_tasks(&[dup]);
}

#[test]
fn editing_session_like_python() {
    let mut e = editor();
    session(&mut e);
    assert_eq!(String::from_utf8(e.encode()).unwrap(), text("session.gan"));
    same(&record_json(&e), &serde_json::from_str(&text("session.record.json")).unwrap(), "session");
    assert_eq!(e.csv(), text("session.csv"));
    let w = e.workload(1, d(2026, 10, 1), d(2026, 10, 31));
    let ours: Vec<Value> = w.days.iter().map(|(day, load, off)| serde_json::json!([day.to_string(), load, off])).collect();
    same(&Value::Array(ours), &serde_json::from_str(&text("session.workload.json")).unwrap(), "workload");
}

#[test]
fn undo_takes_back_the_session() {
    let mut e = editor();
    session(&mut e);
    while e.can_undo() {
        e.undo();
    }
    assert!(e.raw().tasks.is_empty());
    while e.can_redo() {
        e.redo();
    }
    assert_eq!(String::from_utf8(e.encode()).unwrap(), text("session.gan"));
}
