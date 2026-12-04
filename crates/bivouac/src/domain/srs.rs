//! spaced repetition (small sm-2) + multiple-choice drills (= python `domain/srs.py`)

use chrono::{Duration, NaiveDate};

use super::model::{Card, CardKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    Again = 1,
    Hard = 2,
    Good = 3,
    Easy = 4,
}

pub const MIN_EASE: f64 = 1.3;
/// seen again after >= a week => known
pub const KNOWN_DAYS: i64 = 7;

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewState {
    pub card_id: String,
    pub due: NaiveDate,
    pub interval: i64,
    pub ease: f64,
    /// successful in a row
    pub reps: i64,
    pub lapses: i64,
}

impl ReviewState {
    pub fn new(card_id: &str, due: NaiveDate) -> Self {
        ReviewState { card_id: card_id.into(), due, interval: 0, ease: 2.5, reps: 0, lapses: 0 }
    }
    pub fn known(&self) -> bool {
        self.interval >= KNOWN_DAYS
    }
}

fn round(v: f64) -> i64 {
    v.round_ties_even() as i64
}

/// state after answering ; a deadline caps the gap so every card comes round once more before the day
pub fn review(state: Option<&ReviewState>, card_id: &str, grade: Grade, today: NaiveDate, deadline: Option<NaiveDate>) -> ReviewState {
    let s = state.cloned().unwrap_or_else(|| ReviewState::new(card_id, today));
    if grade == Grade::Again {
        return ReviewState { due: today, interval: 0, reps: 0, lapses: s.lapses + 1, ease: (s.ease - 0.2).max(MIN_EASE), ..s };
    }
    let (mut interval, ease) = match grade {
        Grade::Hard => (round(s.interval as f64 * 1.2).max(1), (s.ease - 0.15).max(MIN_EASE)),
        Grade::Good => (if s.reps == 0 { 1 } else if s.reps == 1 { 3 } else { round(s.interval as f64 * s.ease) }, s.ease),
        _ => (if s.reps == 0 { 4 } else { round(s.interval.max(1) as f64 * s.ease * 1.3) }, s.ease + 0.15),
    };
    if let Some(d) = deadline.filter(|d| *d > today) {
        interval = interval.min(((d - today).num_days() / 2).max(1));
    }
    let interval = interval.max(1);
    ReviewState { due: today + Duration::days(interval), interval, ease, reps: s.reps + 1, ..s }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceQuestion {
    pub card_id: String,
    pub prompt: String,
    pub options: Vec<String>,
    pub answer: usize,
    pub chapter_id: String,
}

pub const CHOICE_KINDS: [CardKind; 3] = [CardKind::Concept, CardKind::Term, CardKind::Custom];

/// tiny rng (xorshift) ; drills only need variety
pub struct Rng(pub u64);

impl Rng {
    pub fn seeded() -> Self {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
        Rng(t | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

/// "which term fits this definition?" ; wrong answers from the same chapter first
pub fn choice_question(target: &Card, pool: &[Card], rng: &mut Rng, size: usize) -> ChoiceQuestion {
    let others: Vec<&Card> = pool.iter().filter(|c| CHOICE_KINDS.contains(&c.kind) && c.front.to_lowercase() != target.front.to_lowercase()).collect();
    let mut near: Vec<&Card> = others.iter().copied().filter(|c| !target.chapter_id.is_empty() && c.chapter_id == target.chapter_id).collect();
    let mut far: Vec<&Card> = others.iter().copied().filter(|c| !near.iter().any(|n| n.id == c.id)).collect();
    rng.shuffle(&mut near);
    rng.shuffle(&mut far);
    let mut options: Vec<String> = vec![];
    for c in near.into_iter().chain(far) {
        if !options.contains(&c.front) {
            options.push(c.front.clone());
        }
        if options.len() == size - 1 {
            break;
        }
    }
    let answer = rng.below(options.len() + 1);
    options.insert(answer, target.front.clone());
    ChoiceQuestion { card_id: target.id.clone(), prompt: target.back.clone(), options, answer, chapter_id: target.chapter_id.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_like_python() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let a = review(None, "c", Grade::Good, today, None);
        assert_eq!((a.interval, a.reps), (1, 1));
        let b = review(Some(&a), "c", Grade::Good, today, None);
        assert_eq!(b.interval, 3);
        let c = review(Some(&b), "c", Grade::Good, today, None);
        assert_eq!(c.interval, 8); // round(3 * 2.5) = 8 (7.5 -> even)
        let capped = review(Some(&c), "c", Grade::Easy, today, Some(today + Duration::days(6)));
        assert_eq!(capped.interval, 3);
        let again = review(Some(&c), "c", Grade::Again, today, None);
        assert_eq!((again.interval, again.lapses, again.ease), (0, 1, 2.3));
    }
}
