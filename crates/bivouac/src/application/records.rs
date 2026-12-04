//! what use cases hand back (= python `application/records.py`)

use chrono::NaiveDate;

pub use crate::domain::model::CardKind;
pub use crate::domain::srs::Grade;

/// practice scopes: every card | glossary | one chapter ("ch:<id>")
pub const SCOPE_ALL: &str = "all";
pub const SCOPE_GLOSSARY: &str = "glossary";
pub const SCOPE_CHAPTER: &str = "ch:";

#[derive(Clone, Debug, PartialEq)]
pub struct BrandingRecord {
    pub school: String,
    pub place: String,
    /// picture file ; none = built-in emblem
    pub logo: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackRecord {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub event: String,
    pub event_date: Option<NaiveDate>,
    pub has_source: bool,
    pub chapter_count: usize,
    pub card_count: usize,
    pub custom_cards: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConceptRecord {
    pub term: String,
    pub meaning: String,
    pub example: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuestionRecord {
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SectionRecord {
    pub title: String,
    pub page: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterRecord {
    pub id: String,
    pub title: String,
    pub part: String,
    pub blurb: String,
    pub page: Option<u32>,
    pub summary: Vec<String>,
    pub concept_headers: Vec<String>,
    pub concepts: Vec<ConceptRecord>,
    pub resources: Vec<String>,
    pub quiz: Vec<QuestionRecord>,
    pub sections: Vec<SectionRecord>,
    pub read: bool,
    pub cards: usize,
    pub known: usize,
    pub seen: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardRecord {
    pub id: String,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub detail: String,
    pub chapter_id: String,
    pub chapter_title: String,
    pub new: bool,
    /// days until it comes back ; 0 new | failed
    pub interval: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceRecord {
    pub card_id: String,
    pub prompt: String,
    pub options: Vec<String>,
    pub answer: usize,
    pub chapter_title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterProgress {
    pub id: String,
    pub title: String,
    pub known: usize,
    pub seen: usize,
    pub cards: usize,
    pub read: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverviewRecord {
    pub pack: PackRecord,
    pub today: NaiveDate,
    /// none = no date ; negative = over
    pub days_left: Option<i64>,
    pub due: usize,
    pub new: usize,
    pub known: usize,
    pub seen: usize,
    pub total: usize,
    pub reviewed_today: i64,
    pub streak: i64,
    pub chapters_read: usize,
    /// reviews per day, oldest first
    pub history: Vec<(NaiveDate, i64)>,
    pub chapters: Vec<ChapterProgress>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScopeRecord {
    pub key: String,
    pub label: String,
    pub cards: usize,
    pub due: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermRecord {
    pub term: String,
    pub definition: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheatRecord {
    pub section: String,
    pub title: String,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DigestChapter {
    pub id: String,
    pub title: String,
    pub part: String,
    pub page: Option<u32>,
    pub takeaways: Vec<String>,
    pub concepts: Vec<ConceptRecord>,
    pub read: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DigestRecord {
    pub chapters: Vec<DigestChapter>,
    pub total_chapters: usize,
    pub total_concepts: usize,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PackInput {
    pub title: String,
    pub event: String,
    pub event_date: Option<NaiveDate>,
    pub subtitle: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct CardInput {
    pub front: String,
    pub back: String,
    pub chapter_id: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct BrandingInput {
    pub school: String,
    pub place: String,
    pub logo: Option<String>,
}
