//! study packs as json files in the data folder, each + optional pdf (= python `infrastructure/packs.py`, same format 1)

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde_json::{json, Map, Value};

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::PackStore;
use crate::domain::model::{slug, Chapter, CheatGroup, Concept, CustomCard, Pack, QuizItem, Section, Term};

pub const FORMAT: i64 = 1;

pub fn data_dir() -> PathBuf {
    let env = |v: &str| std::env::var_os(v).filter(|x| !x.is_empty()).map(PathBuf::from);
    let home = env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let base = if cfg!(windows) {
        env("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else {
        env("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share"))
    };
    base.join("Bivouac")
}

fn text(v: Option<&Value>) -> String {
    v.and_then(|x| x.as_str()).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn texts(v: Option<&Value>) -> Vec<String> {
    v.and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}

fn page(v: Option<&Value>) -> Option<u32> {
    match v {
        Some(Value::Number(n)) if n.is_u64() => n.as_u64().map(|x| x as u32),
        _ => None,
    }
}

fn list(v: Option<&Value>) -> Vec<&Map<String, Value>> {
    v.and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_object()).collect()).unwrap_or_default()
}

pub fn pack_from_value(data: &Value, has_source: bool) -> AppResult<Pack> {
    let Some(obj) = data.as_object().filter(|o| !text(o.get("title")).is_empty()) else {
        return Err(AppError::format("This isn't a Bivouac study pack (it has no title).", &[]));
    };
    if obj.get("format").and_then(|f| f.as_i64()).is_some_and(|f| f > FORMAT) && !obj.get("format").is_some_and(|f| f.is_boolean()) {
        return Err(AppError::format("This pack was made by a newer Bivouac. Update to open it.", &[]));
    }
    let event_date = obj.get("event_date").and_then(|d| d.as_str()).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
    let chapters = list(obj.get("chapters")).into_iter().enumerate().map(|(i, c)| {
        let n = i + 1;
        let id = text(c.get("id"));
        let title = text(c.get("title"));
        Chapter {
            id: if id.is_empty() { n.to_string() } else { id }, title: if title.is_empty() { format!("Chapter {n}") } else { title },
            part: text(c.get("part")), blurb: text(c.get("blurb")), page: page(c.get("page")), summary: texts(c.get("summary")),
            concept_headers: texts(c.get("concept_headers")),
            concepts: list(c.get("concepts")).into_iter().filter(|k| !text(k.get("term")).is_empty())
                .map(|k| Concept { term: text(k.get("term")), meaning: text(k.get("meaning")), example: text(k.get("example")) }).collect(),
            resources: texts(c.get("resources")),
            quiz: list(c.get("quiz")).into_iter().filter(|q| !text(q.get("question")).is_empty())
                .map(|q| QuizItem { question: text(q.get("question")), answer: text(q.get("answer")) }).collect(),
            sections: list(c.get("sections")).into_iter().filter(|s| !text(s.get("title")).is_empty())
                .map(|s| Section { title: text(s.get("title")), page: page(s.get("page")) }).collect(),
        }
    }).collect();
    let id = { let i = text(obj.get("id")); let t = text(obj.get("title")); slug(if i.is_empty() { &t } else { &i }) };
    Ok(Pack {
        id: if id.is_empty() { "pack".into() } else { id }, title: text(obj.get("title")), subtitle: text(obj.get("subtitle")), event: text(obj.get("event")),
        event_date, language: text(obj.get("language")), chapters,
        glossary: list(obj.get("glossary")).into_iter().filter(|t| !text(t.get("term")).is_empty())
            .map(|t| Term { term: text(t.get("term")), definition: text(t.get("definition")) }).collect(),
        cheatsheet: list(obj.get("cheatsheet")).into_iter().map(|g| CheatGroup {
            section: text(g.get("section")), title: text(g.get("title")),
            lines: g.get("lines").and_then(|l| l.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        }).collect(),
        cards: list(obj.get("cards")).into_iter().enumerate().map(|(i, k)| {
            let id = text(k.get("id"));
            CustomCard { id: if id.is_empty() { i.to_string() } else { id }, front: text(k.get("front")), back: text(k.get("back")), chapter_id: text(k.get("chapter_id")) }
        }).collect(),
        has_source,
    })
}

pub fn pack_to_value(p: &Pack) -> Value {
    json!({
        "format": FORMAT, "id": p.id, "title": p.title, "subtitle": p.subtitle, "event": p.event,
        "event_date": p.event_date.map(|d| d.to_string()), "language": p.language,
        "chapters": p.chapters.iter().map(|c| json!({
            "id": c.id, "title": c.title, "part": c.part, "blurb": c.blurb, "page": c.page, "summary": c.summary,
            "concept_headers": c.concept_headers,
            "concepts": c.concepts.iter().map(|k| json!({"term": k.term, "meaning": k.meaning, "example": k.example})).collect::<Vec<_>>(),
            "resources": c.resources, "quiz": c.quiz.iter().map(|q| json!({"question": q.question, "answer": q.answer})).collect::<Vec<_>>(),
            "sections": c.sections.iter().map(|s| json!({"title": s.title, "page": s.page})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "glossary": p.glossary.iter().map(|t| json!({"term": t.term, "definition": t.definition})).collect::<Vec<_>>(),
        "cheatsheet": p.cheatsheet.iter().map(|g| json!({"section": g.section, "title": g.title, "lines": g.lines})).collect::<Vec<_>>(),
        "cards": p.cards.iter().map(|k| json!({"id": k.id, "front": k.front, "back": k.back, "chapter_id": k.chapter_id})).collect::<Vec<_>>(),
    })
}

/// = python `json.dumps(…, ensure_ascii=False, indent=1)`
pub fn to_text(v: &Value) -> String {
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
    serde::Serialize::serialize(v, &mut ser).expect("json");
    String::from_utf8(buf).expect("utf-8")
}

pub struct JsonPackStore {
    pub dir: PathBuf,
}

impl Default for JsonPackStore {
    fn default() -> Self {
        JsonPackStore { dir: data_dir().join("packs") }
    }
}

impl JsonPackStore {
    fn json(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
    fn pdf(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.pdf"))
    }
}

impl PackStore for JsonPackStore {
    fn list(&self) -> Vec<Pack> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return vec![] };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        paths.sort();
        paths.iter().filter_map(|p| p.file_stem().and_then(|s| self.load(&s.to_string_lossy()).ok())).collect()
    }

    fn load(&self, id: &str) -> AppResult<Pack> {
        let path = self.json(id);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(AppError::not_found("That study pack isn't there any more.", &[])),
            Err(e) => return Err(AppError::format("The pack {name} can't be read: {reason}", &[("name", &format!("{id}.json")), ("reason", &e.to_string())])),
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| AppError::format("The pack {name} can't be read: {reason}", &[("name", &format!("{id}.json")), ("reason", &e.to_string())]))?;
        let mut pack = pack_from_value(&value, self.pdf(id).is_file())?;
        pack.id = id.into();
        Ok(pack)
    }

    fn save(&self, pack: &Pack, source_pdf: Option<&str>) -> AppResult<Pack> {
        let fail = |e: std::io::Error| AppError::access("The pack couldn't be saved: {reason}", &[("reason", &e.to_string())]);
        std::fs::create_dir_all(&self.dir).map_err(fail)?;
        if let Some(src) = source_pdf {
            let same = std::fs::canonicalize(src).ok() == std::fs::canonicalize(self.pdf(&pack.id)).ok();
            if !same {
                std::fs::copy(src, self.pdf(&pack.id)).map_err(fail)?;
            }
        }
        let tmp = self.json(&pack.id).with_extension("tmp");
        std::fs::write(&tmp, to_text(&pack_to_value(pack))).map_err(fail)?;
        std::fs::rename(&tmp, self.json(&pack.id)).map_err(fail)?;
        self.load(&pack.id)
    }

    fn delete(&self, id: &str) {
        let _ = std::fs::remove_file(self.json(id));
        let _ = std::fs::remove_file(self.pdf(id));
    }

    fn source_path(&self, id: &str) -> Option<String> {
        let p = self.pdf(id);
        p.is_file().then(|| p.display().to_string())
    }

    fn read_file(&self, path: &str) -> AppResult<Pack> {
        let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let text = std::fs::read_to_string(path).map_err(|e| AppError::access("{name} couldn't be read: {reason}", &[("name", &name), ("reason", &e.to_string())]))?;
        let value: Value = serde_json::from_str(&text).map_err(|_| AppError::format("{name} isn't a study pack.", &[("name", &name)]))?;
        pack_from_value(&value, false)
    }

    fn write_file(&self, pack: &Pack, path: &str) -> AppResult {
        std::fs::write(path, to_text(&pack_to_value(pack))).map_err(|e| AppError::access("The pack couldn't be saved: {reason}", &[("reason", &e.to_string())]))
    }
}
