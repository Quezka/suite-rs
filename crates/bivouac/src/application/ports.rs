//! what use cases need from outside (= python `application/ports.py`)

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;

use super::errors::AppResult;
use crate::domain::model::Pack;
use crate::domain::srs::{Grade, ReviewState};

pub trait PackStore {
    fn list(&self) -> Vec<Pack>;
    fn load(&self, id: &str) -> AppResult<Pack>;
    /// stores the pack (+ a copy of its source pdf) ; ret as stored
    fn save(&self, pack: &Pack, source_pdf: Option<&str>) -> AppResult<Pack>;
    fn delete(&self, id: &str);
    fn source_path(&self, id: &str) -> Option<String>;
    fn read_file(&self, path: &str) -> AppResult<Pack>;
    fn write_file(&self, pack: &Pack, path: &str) -> AppResult;
}

pub trait ManualReader {
    /// pack from a competition manual pdf
    fn read(&self, pdf: &str) -> AppResult<Pack>;
}

pub trait ProgressStore {
    fn states(&self, pack: &str) -> BTreeMap<String, ReviewState>;
    fn save_state(&self, pack: &str, state: &ReviewState);
    /// drill answers never count as first sights
    fn log_review(&self, pack: &str, card: &str, grade: Grade, day: NaiveDate, drill: bool);
    fn reviews_by_day(&self, pack: &str, since: NaiveDate) -> BTreeMap<NaiveDate, i64>;
    fn first_seen_on(&self, pack: &str, day: NaiveDate) -> i64;
    fn read_chapters(&self, pack: &str) -> BTreeSet<String>;
    fn set_read(&self, pack: &str, chapter: &str, read: bool);
    fn reset(&self, pack: &str);
}

pub trait KeyValueStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}

pub trait Clock {
    fn today(&self) -> NaiveDate;
}
