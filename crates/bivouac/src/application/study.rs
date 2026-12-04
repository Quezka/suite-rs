//! studying a pack: overview, chapters, flashcards, drills, reference (= python `application/study.py`)

use std::collections::{BTreeMap, BTreeSet};

use chrono::Duration;

use super::errors::{AppError, AppResult};
use super::library::pack_record;
use super::ports::{Clock, KeyValueStore, PackStore, ProgressStore};
use super::records::*;
use crate::domain::model::{cards_of, Card, Chapter, Pack};
use crate::domain::srs::{choice_question, review, ReviewState, Rng, CHOICE_KINDS};

pub const NEW_PER_DAY: i64 = 20;
pub const HISTORY_DAYS: i64 = 14;

fn matches(query: &str, texts: &[&str]) -> bool {
    let hay = texts.join(" ").to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

pub struct StudyService {
    pub packs: Box<dyn PackStore>,
    pub progress: Box<dyn ProgressStore>,
    pub clock: Box<dyn Clock>,
    pub settings: Box<dyn KeyValueStore>,
    pub rng: std::cell::RefCell<Rng>,
}

impl StudyService {
    fn load(&self, id: &str) -> AppResult<Pack> {
        self.packs.load(id)
    }

    fn in_scope(&self, pack: &Pack, scope: &str) -> AppResult<Vec<Card>> {
        let cards = cards_of(pack);
        if scope == SCOPE_GLOSSARY {
            return Ok(cards.into_iter().filter(|c| c.id.starts_with("g:")).collect());
        }
        if let Some(ch) = scope.strip_prefix(SCOPE_CHAPTER) {
            if pack.chapter(ch).is_none() {
                return Err(AppError::not_found("There's no chapter {id}.", &[("id", ch)]));
            }
            return Ok(cards.into_iter().filter(|c| c.chapter_id == ch).collect());
        }
        Ok(cards)
    }

    fn card_record(pack: &Pack, card: &Card, state: Option<&ReviewState>) -> CardRecord {
        let chapter = if card.chapter_id.is_empty() { None } else { pack.chapter(&card.chapter_id) };
        CardRecord { id: card.id.clone(), kind: card.kind, front: card.front.clone(), back: card.back.clone(), detail: card.detail.clone(),
                     chapter_id: card.chapter_id.clone(), chapter_title: chapter.map(|c| c.title.clone()).unwrap_or_default(), new: state.is_none(),
                     interval: state.map_or(0, |s| s.interval) }
    }

    fn chapter_record(c: &Chapter, cards: &[Card], states: &BTreeMap<String, ReviewState>, read: &BTreeSet<String>) -> ChapterRecord {
        let mine: Vec<&Card> = cards.iter().filter(|x| x.chapter_id == c.id).collect();
        ChapterRecord {
            id: c.id.clone(), title: c.title.clone(), part: c.part.clone(), blurb: c.blurb.clone(), page: c.page, summary: c.summary.clone(),
            concept_headers: c.concept_headers.clone(),
            concepts: c.concepts.iter().map(|k| ConceptRecord { term: k.term.clone(), meaning: k.meaning.clone(), example: k.example.clone() }).collect(),
            resources: c.resources.clone(), quiz: c.quiz.iter().map(|q| QuestionRecord { question: q.question.clone(), answer: q.answer.clone() }).collect(),
            sections: c.sections.iter().map(|s| SectionRecord { title: s.title.clone(), page: s.page }).collect(), read: read.contains(&c.id),
            cards: mine.len(), known: mine.iter().filter(|x| states.get(&x.id).is_some_and(|s| s.known())).count(),
            seen: mine.iter().filter(|x| states.contains_key(&x.id)).count(),
        }
    }

    fn new_today(&self, pack: &str) -> i64 {
        self.progress.first_seen_on(pack, self.clock.today())
    }

    pub fn new_per_day(&self) -> i64 {
        match self.settings.get("new_per_day") {
            None => NEW_PER_DAY,
            Some(v) if v.is_empty() => NEW_PER_DAY,
            Some(v) => v.trim().parse::<i64>().map(|n| n.max(0)).unwrap_or(NEW_PER_DAY),
        }
    }

    pub fn set_new_per_day(&self, n: i64) {
        self.settings.set("new_per_day", Some(&n.clamp(0, 500).to_string()));
    }

    pub fn overview(&self, id: &str) -> AppResult<OverviewRecord> {
        let pack = self.load(id)?;
        let today = self.clock.today();
        let cards = cards_of(&pack);
        let states = self.progress.states(id);
        let read = self.progress.read_chapters(id);
        let mine: Vec<&ReviewState> = cards.iter().filter_map(|c| states.get(&c.id)).collect();
        let due = mine.iter().filter(|s| s.due <= today).count();
        let unseen = cards.len() - mine.len();
        let new_left = (unseen as i64).min(self.new_per_day() - self.new_today(id)).max(0) as usize;
        let log = self.progress.reviews_by_day(id, today - Duration::days(400));
        let has = |d: &chrono::NaiveDate| log.get(d).is_some_and(|n| *n > 0);
        let mut day = if has(&today) { today } else { today - Duration::days(1) };
        let mut streak = 0;
        while has(&day) {
            streak += 1;
            day -= Duration::days(1);
        }
        let history = (0..HISTORY_DAYS).rev().map(|i| {
            let d = today - Duration::days(i);
            (d, log.get(&d).copied().unwrap_or(0))
        }).collect();
        let chapters = pack.chapters.iter().map(|c| {
            let r = Self::chapter_record(c, &cards, &states, &read);
            ChapterProgress { id: r.id, title: r.title, known: r.known, seen: r.seen, cards: r.cards, read: r.read }
        }).collect();
        Ok(OverviewRecord {
            pack: pack_record(&pack), today, days_left: pack.event_date.map(|d| (d - today).num_days()), due, new: new_left,
            known: mine.iter().filter(|s| s.known()).count(), seen: mine.len(), total: cards.len(), reviewed_today: log.get(&today).copied().unwrap_or(0),
            streak, chapters_read: pack.chapters.iter().filter(|c| read.contains(&c.id)).count(), history, chapters,
        })
    }

    pub fn chapters(&self, id: &str) -> AppResult<Vec<ChapterRecord>> {
        let pack = self.load(id)?;
        let (cards, states, read) = (cards_of(&pack), self.progress.states(id), self.progress.read_chapters(id));
        Ok(pack.chapters.iter().map(|c| Self::chapter_record(c, &cards, &states, &read)).collect())
    }

    /// takeaways + key terms of every chapter ; a search keeps a whole chapter when its title matches, else only what matches
    pub fn digest(&self, id: &str, query: &str) -> AppResult<DigestRecord> {
        let pack = self.load(id)?;
        let read = self.progress.read_chapters(id);
        let mut found = vec![];
        for c in &pack.chapters {
            let (mut takeaways, mut concepts) = (c.summary.clone(), c.concepts.clone());
            if !query.trim().is_empty() && !matches(query, &[&c.id, &c.title, &c.part]) {
                takeaways.retain(|t| matches(query, &[t]));
                concepts.retain(|k| matches(query, &[&k.term, &k.meaning, &k.example]));
            }
            if !takeaways.is_empty() || !concepts.is_empty() {
                found.push(DigestChapter { id: c.id.clone(), title: c.title.clone(), part: c.part.clone(), page: c.page, takeaways,
                                           concepts: concepts.iter().map(|k| ConceptRecord { term: k.term.clone(), meaning: k.meaning.clone(), example: k.example.clone() }).collect(),
                                           read: read.contains(&c.id) });
            }
        }
        Ok(DigestRecord { chapters: found, total_chapters: pack.chapters.iter().filter(|c| !c.summary.is_empty() || !c.concepts.is_empty()).count(),
                          total_concepts: pack.chapters.iter().map(|c| c.concepts.len()).sum() })
    }

    pub fn set_read(&self, id: &str, chapter: &str, read: bool) -> AppResult {
        if self.load(id)?.chapter(chapter).is_none() {
            return Err(AppError::not_found("There's no chapter {id}.", &[("id", chapter)]));
        }
        self.progress.set_read(id, chapter, read);
        Ok(())
    }

    pub fn scopes(&self, id: &str) -> AppResult<Vec<ScopeRecord>> {
        let pack = self.load(id)?;
        let (states, today) = (self.progress.states(id), self.clock.today());
        let scope = |key: String, label: String| -> AppResult<ScopeRecord> {
            let cards = self.in_scope(&pack, &key)?;
            let due = cards.iter().filter(|c| states.get(&c.id).is_some_and(|s| s.due <= today)).count();
            Ok(ScopeRecord { key, label, cards: cards.len(), due })
        };
        let mut found = vec![scope(SCOPE_ALL.into(), "Everything".into())?];
        if !pack.glossary.is_empty() {
            found.push(scope(SCOPE_GLOSSARY.into(), "Glossary".into())?);
        }
        for c in &pack.chapters {
            found.push(scope(format!("{SCOPE_CHAPTER}{}", c.id), format!("{} · {}", c.id, c.title))?);
        }
        Ok(found.into_iter().filter(|s| s.cards > 0).collect())
    }

    /// cards now: due (oldest first), then today's new ; cram = whole scope, weakest first
    pub fn queue(&self, id: &str, scope: &str, cram: bool) -> AppResult<Vec<CardRecord>> {
        let pack = self.load(id)?;
        let (states, today) = (self.progress.states(id), self.clock.today());
        let cards = self.in_scope(&pack, scope)?;
        if cram {
            let mut keyed: Vec<(i64, f64, Card)> = cards.into_iter().map(|c| (states.get(&c.id).map_or(-1, |s| s.interval), self.rng.borrow_mut().unit(), c)).collect();
            keyed.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap());
            return Ok(keyed.iter().map(|(_, _, c)| Self::card_record(&pack, c, states.get(&c.id))).collect());
        }
        let mut due: Vec<&Card> = cards.iter().filter(|c| states.get(&c.id).is_some_and(|s| s.due <= today)).collect();
        due.sort_by_key(|c| states[&c.id].due);
        let room = (self.new_per_day() - self.new_today(id)).max(0) as usize;
        let new: Vec<&Card> = cards.iter().filter(|c| !states.contains_key(&c.id)).take(room).collect();
        Ok(due.into_iter().chain(new).map(|c| Self::card_record(&pack, c, states.get(&c.id))).collect())
    }

    pub fn grade(&self, id: &str, card_id: &str, grade: Grade) -> AppResult<CardRecord> {
        let pack = self.load(id)?;
        let card = cards_of(&pack).into_iter().find(|c| c.id == card_id).ok_or_else(|| AppError::not_found("That card isn't in the pack any more.", &[]))?;
        let today = self.clock.today();
        let states = self.progress.states(id);
        let after = review(states.get(card_id), card_id, grade, today, pack.event_date);
        self.progress.save_state(id, &after);
        self.progress.log_review(id, card_id, grade, today, false);
        Ok(Self::card_record(&pack, &card, Some(&after)))
    }

    pub fn choice(&self, id: &str, scope: &str) -> AppResult<Option<ChoiceRecord>> {
        let pack = self.load(id)?;
        let pool: Vec<Card> = cards_of(&pack).into_iter().filter(|c| CHOICE_KINDS.contains(&c.kind)).collect();
        let targets: Vec<Card> = self.in_scope(&pack, scope)?.into_iter().filter(|c| CHOICE_KINDS.contains(&c.kind)).collect();
        let fronts: BTreeSet<&str> = pool.iter().map(|c| c.front.as_str()).collect();
        if targets.is_empty() || fronts.len() < 2 {
            return Ok(None);
        }
        let states = self.progress.states(id);
        // lean on unseen | shaky cards
        let weights: Vec<f64> = targets.iter().map(|c| match states.get(&c.id) {
            None => 1.0,
            Some(s) if s.lapses > 0 && !s.known() => 3.0,
            Some(s) if s.known() => 0.4,
            _ => 1.0,
        }).collect();
        let mut rng = self.rng.borrow_mut();
        let mut pick = rng.unit() * weights.iter().sum::<f64>();
        let mut index = targets.len() - 1;
        for (i, w) in weights.iter().enumerate() {
            if pick < *w {
                index = i;
                break;
            }
            pick -= w;
        }
        let q = choice_question(&targets[index], &pool, &mut rng, 4);
        let chapter = if q.chapter_id.is_empty() { None } else { pack.chapter(&q.chapter_id) };
        Ok(Some(ChoiceRecord { card_id: q.card_id, prompt: q.prompt, options: q.options, answer: q.answer,
                               chapter_title: chapter.map(|c| c.title.clone()).unwrap_or_else(|| "Glossary".into()) }))
    }

    /// wrong = card back to start of schedule ; right = only counts towards today (recognising != recalling)
    pub fn answer_choice(&self, id: &str, card_id: &str, correct: bool) -> AppResult {
        if !correct {
            self.grade(id, card_id, Grade::Again)?;
        } else {
            self.progress.log_review(id, card_id, Grade::Good, self.clock.today(), true);
        }
        Ok(())
    }

    pub fn reset_progress(&self, id: &str) -> AppResult {
        self.load(id)?;
        self.progress.reset(id);
        Ok(())
    }

    pub fn glossary(&self, id: &str, query: &str) -> AppResult<Vec<TermRecord>> {
        Ok(self.load(id)?.glossary.iter().filter(|t| matches(query, &[&t.term, &t.definition]))
            .map(|t| TermRecord { term: t.term.clone(), definition: t.definition.clone() }).collect())
    }

    pub fn cheatsheet(&self, id: &str, query: &str) -> AppResult<Vec<CheatRecord>> {
        Ok(self.load(id)?.cheatsheet.iter().filter(|g| {
            let mut all: Vec<&str> = vec![&g.section, &g.title];
            all.extend(g.lines.iter().map(String::as_str));
            matches(query, &all)
        }).map(|g| CheatRecord { section: g.section.clone(), title: g.title.clone(), lines: g.lines.clone() }).collect())
    }
}
