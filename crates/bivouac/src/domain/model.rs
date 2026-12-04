//! study pack = material for one competition: chapters, glossary, cheatsheet, cards (= python `domain/model.py`)

use chrono::NaiveDate;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Concept {
    pub term: String,
    pub meaning: String,
    pub example: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct QuizItem {
    pub question: String,
    pub answer: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Section {
    pub title: String,
    /// 0-based page in the source pdf
    pub page: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub part: String,
    pub blurb: String,
    pub page: Option<u32>,
    pub summary: Vec<String>,
    pub concept_headers: Vec<String>,
    pub concepts: Vec<Concept>,
    pub resources: Vec<String>,
    pub quiz: Vec<QuizItem>,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Term {
    pub term: String,
    pub definition: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct CheatGroup {
    pub section: String,
    pub title: String,
    pub lines: Vec<String>,
}

/// a card the student wrote
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CustomCard {
    pub id: String,
    pub front: String,
    pub back: String,
    pub chapter_id: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Pack {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub event: String,
    pub event_date: Option<NaiveDate>,
    pub language: String,
    pub chapters: Vec<Chapter>,
    pub glossary: Vec<Term>,
    pub cheatsheet: Vec<CheatGroup>,
    pub cards: Vec<CustomCard>,
    /// a pdf of the original sits next to the pack
    pub has_source: bool,
}

impl Pack {
    pub fn chapter(&self, id: &str) -> Option<&Chapter> {
        self.chapters.iter().find(|c| c.id == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Concept,
    Term,
    Question,
    Custom,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub id: String,
    pub kind: CardKind,
    pub front: String,
    pub back: String,
    pub detail: String,
    /// "" = glossary | loose
    pub chapter_id: String,
}

/// python `re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")[:60]`
pub fn slug(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::new();
    let mut dash = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_matches('-').chars().take(60).collect()
}

/// every card a pack yields ; ids stable across re-imports
pub fn cards_of(pack: &Pack) -> Vec<Card> {
    let mut cards: Vec<Card> = vec![];
    let mut add = |card: Card| {
        if !card.front.is_empty() && !card.back.is_empty() && !cards.iter().any(|c| c.id == card.id) {
            cards.push(card);
        }
    };
    for ch in &pack.chapters {
        for k in &ch.concepts {
            add(Card { id: format!("k:{}:{}", ch.id, slug(&k.term)), kind: CardKind::Concept, front: k.term.clone(), back: k.meaning.clone(),
                       detail: k.example.clone(), chapter_id: ch.id.clone() });
        }
        for (i, q) in ch.quiz.iter().enumerate() {
            add(Card { id: format!("q:{}:{i}", ch.id), kind: CardKind::Question, front: q.question.clone(), back: q.answer.clone(), detail: String::new(),
                       chapter_id: ch.id.clone() });
        }
    }
    for t in &pack.glossary {
        add(Card { id: format!("g:{}", slug(&t.term)), kind: CardKind::Term, front: t.term.clone(), back: t.definition.clone(), detail: String::new(),
                   chapter_id: String::new() });
    }
    for c in &pack.cards {
        add(Card { id: format!("u:{}", c.id), kind: CardKind::Custom, front: c.front.clone(), back: c.back.clone(), detail: String::new(),
                   chapter_id: c.chapter_id.clone() });
    }
    cards
}
