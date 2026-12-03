//! what the ui sends (= python `application/inputs.py`)

use chrono::NaiveDate;

pub use crate::domain::model::DepKind;

#[derive(Clone, Debug, PartialEq)]
pub struct DepInput {
    pub pred: i64,
    pub kind: DepKind,
    pub lag: i64,
    pub strong: bool,
}

impl DepInput {
    pub fn after(pred: i64) -> Self {
        DepInput { pred, kind: DepKind::FinishStart, lag: 0, strong: true }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssignInput {
    pub resource: i64,
    pub load: f64,
    pub responsible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskInput {
    pub name: String,
    pub start: NaiveDate,
    pub duration: i64,
    pub complete: i64,
    pub color: String,
    pub milestone: bool,
    pub notes: String,
    pub web_link: String,
    pub cost: Option<f64>,
    pub priority: i64,
    pub deps: Vec<DepInput>,
    pub assignments: Vec<AssignInput>,
}

impl TaskInput {
    pub fn new(name: &str, start: NaiveDate) -> Self {
        TaskInput { name: name.into(), start, duration: 1, complete: 0, color: String::new(), milestone: false, notes: String::new(),
                    web_link: String::new(), cost: None, priority: 2, deps: vec![], assignments: vec![] }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ResourceInput {
    pub name: String,
    pub role: String,
    pub email: String,
    pub phone: String,
    pub rate: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ProjectInfo {
    pub name: String,
    pub company: String,
    pub web_link: String,
    pub description: String,
}
