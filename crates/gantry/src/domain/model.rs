//! project = tree of tasks + dependencies + people + calendar (= python `domain/model.py`)
//! edit -> new project (undo for free) ; `extras` / `raw` = what a .gan holds that gantry doesn't use, kept untouched

use chrono::NaiveDate;

use super::calendar::Calendar;

pub const NORMAL_PRIORITY: i64 = 2;

/// value = what a .gan stores
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DepKind {
    StartStart = 1,
    FinishStart = 2,
    FinishFinish = 3,
    StartFinish = 4,
}

impl DepKind {
    pub fn value(self) -> i64 {
        self as i64
    }
    pub fn from_value(v: i64) -> Option<Self> {
        match v {
            1 => Some(DepKind::StartStart),
            2 => Some(DepKind::FinishStart),
            3 => Some(DepKind::FinishFinish),
            4 => Some(DepKind::StartFinish),
            _ => None,
        }
    }
}

/// this task can't go before `pred` as the kind says, + `lag` working days
#[derive(Clone, Debug, PartialEq)]
pub struct Dependency {
    pub pred: i64,
    pub kind: DepKind,
    pub lag: i64,
    /// ganttproject strong | rubber
    pub strong: bool,
}

impl Dependency {
    pub fn new(pred: i64) -> Self {
        Dependency { pred, kind: DepKind::FinishStart, lag: 0, strong: true }
    }
}

/// ordered string pairs (python dict, insertion order)
pub type Extras = Vec<(String, String)>;

pub fn extra<'a>(e: &'a Extras, key: &str) -> Option<&'a str> {
    e.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: i64,
    pub name: String,
    pub start: NaiveDate,
    /// working days ; 0 = milestone
    pub duration: i64,
    pub complete: i64,
    pub parent: Option<i64>,
    pub color: String,
    pub milestone: bool,
    pub expanded: bool,
    pub notes: String,
    pub web_link: String,
    /// fixed cost ; none = from the people on it
    pub cost: Option<f64>,
    /// 0 lowest .. 4 highest
    pub priority: i64,
    pub deps: Vec<Dependency>,
    pub uid: String,
    pub extras: Extras,
    /// child elements gantry doesn't use (xml text)
    pub raw: Vec<String>,
}

impl Task {
    pub fn new(id: i64, name: &str, start: NaiveDate) -> Self {
        Task { id, name: name.into(), start, duration: 1, complete: 0, parent: None, color: String::new(), milestone: false, expanded: true,
               notes: String::new(), web_link: String::new(), cost: None, priority: NORMAL_PRIORITY, deps: vec![], uid: String::new(),
               extras: vec![], raw: vec![] }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resource {
    pub id: i64,
    pub name: String,
    /// role id as the file writes it
    pub role: String,
    pub email: String,
    pub phone: String,
    /// per working day
    pub rate: Option<f64>,
    pub extras: Extras,
    pub raw: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Allocation {
    pub task: i64,
    pub resource: i64,
    /// percent of the day
    pub load: f64,
    pub responsible: bool,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vacation {
    pub resource: i64,
    pub start: NaiveDate,
    /// last day off
    pub end: NaiveDate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Role {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Project {
    pub name: String,
    pub company: String,
    pub web_link: String,
    pub description: String,
    pub calendar: Calendar,
    /// parents before children, siblings in order
    pub tasks: Vec<Task>,
    pub resources: Vec<Resource>,
    pub allocations: Vec<Allocation>,
    pub vacations: Vec<Vacation>,
    pub roles: Vec<Role>,
    pub extras: Extras,
}

impl Project {
    pub fn named(name: &str) -> Self {
        Project { name: name.into(), ..Default::default() }
    }

    pub fn task(&self, id: i64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn children(&self, id: Option<i64>) -> Vec<&Task> {
        self.tasks.iter().filter(|t| t.parent == id).collect()
    }

    pub fn is_summary(&self, id: i64) -> bool {
        self.tasks.iter().any(|t| t.parent == Some(id))
    }

    /// task + everything under it
    pub fn subtree(&self, id: i64) -> Vec<i64> {
        let mut found = vec![id];
        for t in &self.tasks {
            if t.parent.is_some_and(|p| found.contains(&p)) && !found.contains(&t.id) {
                found.push(t.id);
            }
        }
        found
    }

    pub fn is_ancestor(&self, ancestor: i64, of: i64) -> bool {
        let mut node = self.task(of);
        while let Some(n) = node {
            match n.parent {
                Some(p) if p == ancestor => return true,
                Some(p) => node = self.task(p),
                None => return false,
            }
        }
        false
    }

    pub fn depth(&self, id: i64) -> usize {
        let mut d = 0;
        let mut node = self.task(id);
        while let Some(p) = node.and_then(|n| n.parent) {
            d += 1;
            node = self.task(p);
        }
        d
    }

    pub fn next_task_id(&self) -> i64 {
        self.tasks.iter().map(|t| t.id).max().unwrap_or(-1) + 1
    }

    pub fn next_resource_id(&self) -> i64 {
        self.resources.iter().map(|r| r.id).max().unwrap_or(-1) + 1
    }

    pub fn resource(&self, id: i64) -> Option<&Resource> {
        self.resources.iter().find(|r| r.id == id)
    }

    // ---- changes (each -> new project) ----

    pub fn replace_task(&self, task: Task) -> Project {
        let mut p = self.clone();
        if let Some(slot) = p.tasks.iter_mut().find(|t| t.id == task.id) {
            *slot = task;
        }
        p
    }

    pub fn update(&self, id: i64, change: impl FnOnce(&mut Task)) -> Project {
        let mut p = self.clone();
        if let Some(t) = p.tasks.iter_mut().find(|t| t.id == id) {
            change(t);
        }
        p
    }

    pub fn with_tasks(&self, tasks: Vec<Task>) -> Project {
        Project { tasks, ..self.clone() }
    }

    /// add as last child of its parent, | right after the subtree of `after`
    pub fn inserted(&self, task: Task, after: Option<i64>) -> Project {
        let mut tasks = self.tasks.clone();
        let at = if let Some(a) = after.filter(|a| tasks.iter().any(|t| t.id == *a)) {
            let keep = self.subtree(a);
            tasks.iter().rposition(|t| keep.contains(&t.id)).unwrap() + 1
        } else if let Some(p) = task.parent {
            let keep = self.subtree(p);
            tasks.iter().rposition(|t| keep.contains(&t.id)).map_or(tasks.len(), |i| i + 1)
        } else {
            tasks.len()
        };
        tasks.insert(at, task);
        self.with_tasks(tasks)
    }

    /// drop tasks (+ what's under) + everything that pointed at them
    pub fn without(&self, ids: &[i64]) -> Project {
        let gone: Vec<i64> = ids.iter().flat_map(|i| self.subtree(*i)).collect();
        let tasks = self.tasks.iter().filter(|t| !gone.contains(&t.id))
            .map(|t| Task { deps: t.deps.iter().filter(|d| !gone.contains(&d.pred)).cloned().collect(), ..t.clone() }).collect();
        Project { tasks, allocations: self.allocations.iter().filter(|a| !gone.contains(&a.task)).cloned().collect(), ..self.clone() }
    }
}
