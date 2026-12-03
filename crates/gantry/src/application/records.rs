//! read-only snapshots for the ui (= python `application/records.py`)

use chrono::NaiveDate;

pub use crate::domain::model::DepKind;

#[derive(Clone, Debug, PartialEq)]
pub struct DepRecord {
    pub pred: i64,
    pub pred_name: String,
    pub kind: DepKind,
    pub lag: i64,
    pub strong: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssignmentRecord {
    pub resource: i64,
    pub name: String,
    pub load: f64,
    pub responsible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRecord {
    pub id: i64,
    pub name: String,
    pub parent: Option<i64>,
    pub depth: usize,
    /// "2.1.3"
    pub wbs: String,
    pub start: NaiveDate,
    /// last day of work
    pub end: NaiveDate,
    pub duration: i64,
    pub complete: i64,
    pub color: String,
    pub milestone: bool,
    pub summary: bool,
    pub expanded: bool,
    pub critical: bool,
    /// should be done by now + isn't
    pub late: bool,
    pub notes: String,
    pub web_link: String,
    pub cost: f64,
    pub cost_fixed: bool,
    pub priority: i64,
    pub deps: Vec<DepRecord>,
    pub assignments: Vec<AssignmentRecord>,
    pub successors: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResourceRecord {
    pub id: i64,
    pub name: String,
    pub role: String,
    pub role_name: String,
    pub email: String,
    pub phone: String,
    pub rate: Option<f64>,
    pub tasks: usize,
    /// busiest day, percent
    pub peak_load: f64,
    pub overloaded: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoleRecord {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VacationRecord {
    pub resource: i64,
    pub resource_name: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRecord {
    pub name: String,
    pub company: String,
    pub web_link: String,
    pub description: String,
    pub tasks: Vec<TaskRecord>,
    pub resources: Vec<ResourceRecord>,
    pub roles: Vec<RoleRecord>,
    pub vacations: Vec<VacationRecord>,
    pub off_weekdays: Vec<u32>,
    pub holidays: Vec<NaiveDate>,
    pub start: Option<NaiveDate>,
    pub finish: Option<NaiveDate>,
    /// working days start..finish
    pub duration: i64,
    pub complete: i64,
    pub cost: f64,
    /// how many late
    pub late: usize,
    pub empty: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkloadRecord {
    pub resource: i64,
    /// (day, percent booked, on vacation)
    pub days: Vec<(NaiveDate, f64, bool)>,
}
