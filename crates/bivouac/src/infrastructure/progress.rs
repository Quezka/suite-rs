//! study progress (card schedules, answer log, chapters read) in sqlite (= python `infrastructure/progress.py`, same file + tables)

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::NaiveDate;
use rusqlite::{params, Connection};

use crate::application::ports::ProgressStore;
use crate::domain::srs::{Grade, ReviewState};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS card_state (
    pack TEXT NOT NULL, card TEXT NOT NULL, due TEXT NOT NULL, interval INTEGER NOT NULL,
    ease REAL NOT NULL, reps INTEGER NOT NULL, lapses INTEGER NOT NULL,
    PRIMARY KEY (pack, card));
CREATE TABLE IF NOT EXISTS review_log (
    id INTEGER PRIMARY KEY, pack TEXT NOT NULL, card TEXT NOT NULL, day TEXT NOT NULL,
    grade INTEGER NOT NULL, drill INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS review_log_pack_day ON review_log (pack, day);
CREATE TABLE IF NOT EXISTS chapter_read (
    pack TEXT NOT NULL, chapter TEXT NOT NULL, PRIMARY KEY (pack, chapter));
";

pub struct SqliteProgress(Connection);

fn day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

impl SqliteProgress {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let db = Connection::open(path)?;
        db.execute_batch(SCHEMA)?;
        Ok(SqliteProgress(db))
    }

    pub fn memory() -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        SqliteProgress(db)
    }
}

impl ProgressStore for SqliteProgress {
    fn states(&self, pack: &str) -> BTreeMap<String, ReviewState> {
        let mut out = BTreeMap::new();
        if let Ok(mut st) = self.0.prepare("SELECT card, due, interval, ease, reps, lapses FROM card_state WHERE pack = ?") {
            let rows = st.query_map(params![pack], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, f64>(3)?,
                                                          r.get::<_, i64>(4)?, r.get::<_, i64>(5)?)));
            if let Ok(rows) = rows {
                for (card, due, interval, ease, reps, lapses) in rows.flatten() {
                    if let Some(due) = day(&due) {
                        out.insert(card.clone(), ReviewState { card_id: card, due, interval, ease, reps, lapses });
                    }
                }
            }
        }
        out
    }

    fn save_state(&self, pack: &str, s: &ReviewState) {
        let _ = self.0.execute("INSERT OR REPLACE INTO card_state VALUES (?, ?, ?, ?, ?, ?, ?)",
                               params![pack, s.card_id, s.due.to_string(), s.interval, s.ease, s.reps, s.lapses]);
    }

    fn log_review(&self, pack: &str, card: &str, grade: Grade, d: NaiveDate, drill: bool) {
        let _ = self.0.execute("INSERT INTO review_log (pack, card, day, grade, drill) VALUES (?, ?, ?, ?, ?)",
                               params![pack, card, d.to_string(), grade as i64, drill as i64]);
    }

    fn reviews_by_day(&self, pack: &str, since: NaiveDate) -> BTreeMap<NaiveDate, i64> {
        let mut out = BTreeMap::new();
        if let Ok(mut st) = self.0.prepare("SELECT day, COUNT(*) FROM review_log WHERE pack = ? AND day >= ? GROUP BY day") {
            if let Ok(rows) = st.query_map(params![pack, since.to_string()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
                for (d, n) in rows.flatten() {
                    if let Some(d) = day(&d) {
                        out.insert(d, n);
                    }
                }
            }
        }
        out
    }

    fn first_seen_on(&self, pack: &str, d: NaiveDate) -> i64 {
        self.0.query_row("SELECT COUNT(*) FROM (SELECT MIN(day) AS first FROM review_log WHERE pack = ? AND drill = 0 GROUP BY card) WHERE first = ?",
                         params![pack, d.to_string()], |r| r.get(0)).unwrap_or(0)
    }

    fn read_chapters(&self, pack: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        if let Ok(mut st) = self.0.prepare("SELECT chapter FROM chapter_read WHERE pack = ?") {
            if let Ok(rows) = st.query_map(params![pack], |r| r.get::<_, String>(0)) {
                out.extend(rows.flatten());
            }
        }
        out
    }

    fn set_read(&self, pack: &str, chapter: &str, read: bool) {
        let _ = if read {
            self.0.execute("INSERT OR IGNORE INTO chapter_read VALUES (?, ?)", params![pack, chapter])
        } else {
            self.0.execute("DELETE FROM chapter_read WHERE pack = ? AND chapter = ?", params![pack, chapter])
        };
    }

    fn reset(&self, pack: &str) {
        for table in ["card_state", "review_log", "chapter_read"] {
            let _ = self.0.execute(&format!("DELETE FROM {table} WHERE pack = ?"), params![pack]);
        }
    }
}
