//! rust answers = python bivouac answers (fixtures from `tools/bivouac_fixtures.py`, made-up material only)

use bivouac::application::ports::{Clock, PackStore};
use bivouac::application::records::Grade;
use bivouac::application::study::StudyService;
use bivouac::domain::srs::{review, Rng};
use bivouac::infrastructure::cybearly::parse_manual;
use bivouac::infrastructure::packs::{pack_from_value, pack_to_value, to_text, JsonPackStore};
use bivouac::infrastructure::progress::SqliteProgress;
use bivouac::infrastructure::settings::MemorySettings;
use chrono::{Duration, NaiveDate};
use serde_json::Value;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

fn json(name: &str) -> Value {
    serde_json::from_str(&fixture(name)).unwrap()
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
}

#[test]
fn manual_parses_like_python() {
    let ours = parse_manual(&fixture("manual.txt"), "cybearly-2099");
    assert_eq!(ours, json("manual.json"));
}

#[test]
fn pack_file_like_python() {
    let pack = pack_from_value(&json("sample.in.json"), false).unwrap();
    assert_eq!(to_text(&pack_to_value(&pack)), fixture("sample.out.json"));
}

#[test]
fn schedules_like_python() {
    for run in json("srs.json").as_array().unwrap() {
        let mut s = None;
        for (i, (g, want)) in run["grades"].as_array().unwrap().iter().zip(run["states"].as_array().unwrap()).enumerate() {
            let grade = match g.as_i64().unwrap() { 1 => Grade::Again, 2 => Grade::Hard, 3 => Grade::Good, _ => Grade::Easy };
            let day = today() + Duration::days(i as i64);
            let next = review(s.as_ref(), "c", grade, day, Some(today() + Duration::days(20)));
            assert_eq!(next.due.to_string(), want[0].as_str().unwrap());
            assert_eq!(next.interval, want[1].as_i64().unwrap());
            assert!((next.ease - want[2].as_f64().unwrap()).abs() < 1e-9);
            assert_eq!((next.reps, next.lapses), (want[3].as_i64().unwrap(), want[4].as_i64().unwrap()));
            s = Some(next);
        }
    }
}

struct Fixed;
impl Clock for Fixed {
    fn today(&self) -> NaiveDate {
        today()
    }
}

#[test]
fn study_session_like_python() {
    let dir = std::env::temp_dir().join(format!("bivouac-test-{}", std::process::id()));
    let store = JsonPackStore { dir: dir.clone() };
    store.save(&pack_from_value(&json("sample.in.json"), false).unwrap(), None).unwrap();
    let study = StudyService { packs: Box::new(JsonPackStore { dir: dir.clone() }), progress: Box::new(SqliteProgress::memory()), clock: Box::new(Fixed),
                               settings: Box::new(MemorySettings::default()), rng: std::cell::RefCell::new(Rng(42)) };
    let id = "demo-ctf";
    study.set_read(id, "1", true).unwrap();
    for (card, g) in [("k:1:xor", Grade::Good), ("k:1:base64", Grade::Again), ("g:ctf", Grade::Easy)] {
        study.grade(id, card, g).unwrap();
    }
    let want = json("study.json");
    let o = study.overview(id).unwrap();
    let ours = serde_json::json!([o.due, o.new, o.known, o.seen, o.total, o.reviewed_today, o.streak, o.chapters_read,
                                  o.chapters.iter().map(|c| serde_json::json!([c.id, c.known, c.seen, c.cards, c.read])).collect::<Vec<_>>()]);
    assert_eq!(ours, want["overview"]);
    let q: Vec<Value> = study.queue(id, "all", false).unwrap().iter().map(|c| serde_json::json!([c.id, c.new, c.interval])).collect();
    assert_eq!(Value::Array(q), want["queue"]);
    let s: Vec<Value> = study.scopes(id).unwrap().iter().map(|x| serde_json::json!([x.key, x.label, x.cards, x.due])).collect();
    assert_eq!(Value::Array(s), want["scopes"]);
    let d: Vec<Value> = study.digest(id, "base64").unwrap().chapters.iter()
        .map(|c| serde_json::json!([c.id, c.takeaways, c.concepts.iter().map(|k| k.term.clone()).collect::<Vec<_>>()])).collect();
    assert_eq!(Value::Array(d), want["digest"]);
    let g: Vec<Value> = study.glossary(id, "flag").unwrap().iter().map(|t| Value::String(t.term.clone())).collect();
    assert_eq!(Value::Array(g), want["glossary"]);
    let choice = study.choice(id, "all").unwrap().unwrap();
    assert_eq!(choice.options.len(), 4);
    let _ = std::fs::remove_dir_all(dir);
}
