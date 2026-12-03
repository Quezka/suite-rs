//! open project + every edit, undo/redo (= python `application/editor.py`)

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Duration, NaiveDate};

use super::errors::{AppError, AppResult};
use super::inputs::{ProjectInfo, ResourceInput, TaskInput};
use super::ports::ProjectFiles;
use super::records::{AssignmentRecord, DepRecord, ProjectRecord, ResourceRecord, RoleRecord, TaskRecord, VacationRecord, WorkloadRecord};
use crate::domain::calendar::Calendar;
use crate::domain::model::{Allocation, DepKind, Dependency, Project, Resource, Role, Task, Vacation};
use crate::domain::{schedule, structure};

pub const HISTORY: usize = 200;

fn round(v: f64) -> i64 {
    v.round_ties_even() as i64
}

pub struct Editor {
    files: Box<dyn ProjectFiles>,
    today: Box<dyn Fn() -> NaiveDate>,
    new_uid: Box<dyn Fn() -> String>,
    project: Project,
    state: u64,
    next_state: u64,
    saved: Option<u64>,
    path: Option<String>,
    undo: Vec<(Project, u64, Option<String>)>,
    redo: Vec<(Project, u64)>,
    open: bool,
    /// bumps on every change (incl. folding)
    pub revision: u64,
}

impl Editor {
    pub fn new(files: Box<dyn ProjectFiles>, today: Box<dyn Fn() -> NaiveDate>, new_uid: Box<dyn Fn() -> String>) -> Self {
        Editor { files, today, new_uid, project: Project::default(), state: 0, next_state: 0, saved: Some(0), path: None, undo: vec![], redo: vec![],
                 open: false, revision: 0 }
    }

    fn fresh(&mut self) -> u64 {
        self.next_state += 1;
        self.next_state
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.state)
    }
    pub fn today(&self) -> NaiveDate {
        (self.today)()
    }
    pub fn raw(&self) -> &Project {
        &self.project
    }

    pub fn new_project(&mut self, name: &str) {
        self.load(Project::named(name), None, false);
    }

    pub fn open(&mut self, path: &str) -> AppResult {
        let p = schedule::roll_up(&self.files.read(path)?);
        self.load(p, Some(path.into()), true);
        Ok(())
    }

    fn load(&mut self, p: Project, path: Option<String>, saved: bool) {
        self.project = p;
        self.state = self.fresh();
        self.saved = saved.then_some(self.state);
        self.path = path;
        self.undo.clear();
        self.redo.clear();
        self.open = true;
        self.revision += 1;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.path = None;
        self.project = Project::default();
        self.state = self.fresh();
        self.saved = Some(self.state);
        self.undo.clear();
        self.redo.clear();
        self.revision += 1;
    }

    pub fn save(&mut self, path: Option<&str>) -> AppResult {
        let path = path.map(String::from).or_else(|| self.path.clone()).unwrap_or_default();
        if path.is_empty() {
            return Err(AppError::NotFound("Choose where to save the project.".into()));
        }
        let data = self.files.encode(&self.project);
        self.files.write(&path, &data)?;
        self.path = Some(path);
        self.saved = Some(self.state);
        self.revision += 1;
        Ok(())
    }

    pub fn encode(&self) -> Vec<u8> {
        self.files.encode(&self.project)
    }

    /// finished export (picture, csv) as is
    pub fn export(&self, path: &str, data: &[u8]) -> AppResult {
        self.files.write(path, data)
    }

    pub fn settle(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.saved = Some(self.state);
        self.revision += 1;
    }

    // ---- undo ----

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some((p, s, _)) = self.undo.pop() {
            let old = std::mem::replace(&mut self.project, p);
            self.redo.push((old, self.state));
            self.state = s;
            self.revision += 1;
        }
    }

    pub fn redo(&mut self) {
        if let Some((p, s)) = self.redo.pop() {
            let old = std::mem::replace(&mut self.project, p);
            self.undo.push((old, self.state, None));
            self.state = s;
            self.revision += 1;
        }
    }

    /// `p` current as one undo step ; same `group` in a row -> one step
    fn commit(&mut self, p: Project, group: Option<String>) {
        let p = schedule::normalise(&p);
        if p == self.project {
            return;
        }
        let merge = group.is_some() && self.undo.last().is_some_and(|(_, _, g)| *g == group);
        if !merge {
            self.undo.push((self.project.clone(), self.state, group));
            if self.undo.len() > HISTORY {
                let extra = self.undo.len() - HISTORY;
                self.undo.drain(..extra);
            }
        }
        self.redo.clear();
        self.project = p;
        self.state = self.fresh();
        self.revision += 1;
    }

    pub fn end_group(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.2 = None;
        }
    }

    // ---- reading ----

    fn cost(p: &Project, t: &Task) -> f64 {
        if let Some(c) = t.cost {
            return c;
        }
        let mut total = 0.0;
        for a in &p.allocations {
            if a.task == t.id {
                if let Some(rate) = p.resource(a.resource).and_then(|r| r.rate).filter(|r| *r != 0.0) {
                    total += rate * a.load / 100.0 * t.duration as f64;
                }
            }
        }
        total
    }

    fn bookings(p: &Project, resource: i64) -> BTreeMap<NaiveDate, f64> {
        let cal = &p.calendar;
        let mut booked = BTreeMap::new();
        for a in &p.allocations {
            let Some(t) = p.task(a.task) else { continue };
            if a.resource != resource || p.is_summary(t.id) || t.duration <= 0 {
                continue;
            }
            let first = cal.index(t.start);
            for n in first..first + t.duration {
                *booked.entry(cal.date_at(n)).or_insert(0.0) += a.load;
            }
        }
        booked
    }

    fn peak(p: &Project, resource: i64) -> f64 {
        Self::bookings(p, resource).values().cloned().fold(0.0, f64::max)
    }

    pub fn project(&self) -> ProjectRecord {
        let p = &self.project;
        let today = self.today();
        let cal = &p.calendar;
        let critical = schedule::critical(p);
        let mut wbs: BTreeMap<i64, String> = BTreeMap::new();
        let mut counters: BTreeMap<Option<i64>, usize> = BTreeMap::new();
        for t in &p.tasks {
            let c = counters.entry(t.parent).or_insert(0);
            *c += 1;
            let head = t.parent.and_then(|x| wbs.get(&x)).map(|w| format!("{w}.")).unwrap_or_default();
            wbs.insert(t.id, format!("{head}{c}"));
        }
        let name_of = |id: i64| p.task(id).map(|t| t.name.clone());
        let who = |id: i64| p.resource(id).map(|r| r.name.clone()).unwrap_or_else(|| "?".into());
        let mut successors: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for t in &p.tasks {
            for d in &t.deps {
                successors.entry(d.pred).or_default().push(t.id);
            }
        }
        let mut costs: BTreeMap<i64, f64> = BTreeMap::new();
        for t in p.tasks.iter().rev() {
            let c = if p.is_summary(t.id) { p.children(Some(t.id)).iter().map(|c| costs[&c.id]).sum() } else { Self::cost(p, t) };
            costs.insert(t.id, c);
        }
        let records: Vec<TaskRecord> = p.tasks.iter().map(|t| {
            let end = cal.last_day(t.start, t.duration);
            let summary = p.is_summary(t.id);
            TaskRecord {
                id: t.id, name: t.name.clone(), parent: t.parent, depth: p.depth(t.id), wbs: wbs[&t.id].clone(), start: t.start, end,
                duration: t.duration, complete: t.complete, color: t.color.clone(), milestone: t.milestone && !summary, summary,
                expanded: t.expanded, critical: critical.contains(&t.id), late: t.complete < 100 && end < today && !summary, notes: t.notes.clone(),
                web_link: t.web_link.clone(), cost: costs[&t.id], cost_fixed: t.cost.is_some(), priority: t.priority,
                deps: t.deps.iter().filter_map(|d| name_of(d.pred).map(|n| DepRecord { pred: d.pred, pred_name: n, kind: d.kind, lag: d.lag, strong: d.strong }))
                    .collect(),
                assignments: p.allocations.iter().filter(|a| a.task == t.id)
                    .map(|a| AssignmentRecord { resource: a.resource, name: who(a.resource), load: a.load, responsible: a.responsible }).collect(),
                successors: successors.get(&t.id).cloned().unwrap_or_default(),
            }
        }).collect();
        let roles: BTreeMap<&str, &str> = p.roles.iter().map(|r| (r.id.as_str(), r.name.as_str())).collect();
        let resources = p.resources.iter().map(|r| {
            let peak = Self::peak(p, r.id);
            let tasks: BTreeSet<i64> = p.allocations.iter().filter(|a| a.resource == r.id).map(|a| a.task).collect();
            ResourceRecord { id: r.id, name: r.name.clone(), role: r.role.clone(), role_name: roles.get(r.role.as_str()).unwrap_or(&"").to_string(),
                             email: r.email.clone(), phone: r.phone.clone(), rate: r.rate, tasks: tasks.len(), peak_load: peak, overloaded: peak > 100.0 }
        }).collect();
        let tops: Vec<&Task> = p.tasks.iter().filter(|t| t.parent.is_none()).collect();
        let start = p.tasks.iter().map(|t| t.start).min();
        let finish = p.tasks.iter().map(|t| cal.last_day(t.start, t.duration)).max();
        let weight: i64 = tops.iter().map(|t| t.duration).sum();
        let complete = if weight != 0 {
            round(tops.iter().map(|t| (t.duration * t.complete) as f64).sum::<f64>() / weight as f64)
        } else if !tops.is_empty() {
            round(tops.iter().map(|t| t.complete as f64).sum::<f64>() / tops.len() as f64)
        } else {
            0
        };
        let late = records.iter().filter(|r| r.late).count();
        ProjectRecord {
            name: p.name.clone(), company: p.company.clone(), web_link: p.web_link.clone(), description: p.description.clone(), tasks: records,
            resources, roles: p.roles.iter().map(|r| RoleRecord { id: r.id.clone(), name: r.name.clone() }).collect(),
            vacations: p.vacations.iter().map(|v| VacationRecord { resource: v.resource, resource_name: who(v.resource), start: v.start, end: v.end }).collect(),
            off_weekdays: cal.off_weekdays.iter().copied().collect(), holidays: cal.holidays.iter().copied().collect(), start, finish,
            duration: match (start, finish) {
                (Some(s), Some(f)) => cal.duration_between(s, f + Duration::days(1)),
                _ => 0,
            },
            complete, cost: tops.iter().map(|t| costs[&t.id]).sum(), late, empty: p.tasks.is_empty(),
        }
    }

    pub fn workload(&self, resource: i64, first: NaiveDate, last: NaiveDate) -> WorkloadRecord {
        let p = &self.project;
        let booked = Self::bookings(p, resource);
        let off: Vec<(NaiveDate, NaiveDate)> = p.vacations.iter().filter(|v| v.resource == resource).map(|v| (v.start, v.end)).collect();
        let mut days = vec![];
        let mut d = first;
        while d <= last {
            days.push((d, booked.get(&d).copied().unwrap_or(0.0), off.iter().any(|(a, b)| *a <= d && d <= *b)));
            d += Duration::days(1);
        }
        WorkloadRecord { resource, days }
    }

    /// where a task starting on `start` really starts (working day) + ends
    pub fn preview(&self, start: NaiveDate, duration: i64) -> (NaiveDate, NaiveDate) {
        let cal = &self.project.calendar;
        let first = cal.next_working(start);
        (first, cal.last_day(first, duration))
    }

    pub fn duration_for(&self, start: NaiveDate, last: NaiveDate) -> i64 {
        let cal = &self.project.calendar;
        cal.duration_to_last(cal.next_working(start), last)
    }

    /// = python `csv.writer` output (excel dialect, \r\n)
    pub fn csv(&self) -> String {
        let record = self.project();
        let field = |s: &str| {
            if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
        };
        let mut out = String::from("ID,Name,Begin date,End date,Duration,Completion,Predecessors,Resources,Cost\r\n");
        for t in &record.tasks {
            let row = [t.wbs.clone(), format!("{}{}", "  ".repeat(t.depth), t.name), t.start.to_string(), t.end.to_string(), t.duration.to_string(),
                       t.complete.to_string(), t.deps.iter().map(|d| d.pred.to_string()).collect::<Vec<_>>().join(", "),
                       t.assignments.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", "),
                       if t.cost != 0.0 { format!("{:.2}", t.cost) } else { String::new() }];
            out.push_str(&row.iter().map(|s| field(s)).collect::<Vec<_>>().join(","));
            out.push_str("\r\n");
        }
        out
    }

    // ---- project ----

    pub fn set_info(&mut self, info: &ProjectInfo) {
        let p = Project { name: info.name.clone(), company: info.company.clone(), web_link: info.web_link.clone(), description: info.description.clone(),
                          ..self.project.clone() };
        self.commit(p, Some("info".into()));
    }

    pub fn set_weekdays_off(&mut self, days: &[u32]) {
        let cal = &self.project.calendar;
        let c = Calendar::new(days.iter().copied().collect(), cal.holidays.clone(), cal.extra_days.clone());
        let p = Project { calendar: c, ..self.project.clone() };
        self.commit(p, None);
    }

    pub fn add_holiday(&mut self, day: NaiveDate) {
        let cal = &self.project.calendar;
        let mut h = cal.holidays.clone();
        h.insert(day);
        let mut x = cal.extra_days.clone();
        x.remove(&day);
        let p = Project { calendar: Calendar::new(cal.off_weekdays.clone(), h, x), ..self.project.clone() };
        self.commit(p, None);
    }

    pub fn remove_holiday(&mut self, day: NaiveDate) {
        let cal = &self.project.calendar;
        let mut h = cal.holidays.clone();
        h.remove(&day);
        let p = Project { calendar: Calendar::new(cal.off_weekdays.clone(), h, cal.extra_days.clone()), ..self.project.clone() };
        self.commit(p, None);
    }

    pub fn add_role(&mut self, name: &str) -> String {
        let used: Vec<&str> = self.project.roles.iter().map(|r| r.id.as_str()).collect();
        let id = (0..1000).map(|i| i.to_string()).find(|i| !used.contains(&i.as_str())).unwrap_or_default();
        let mut p = self.project.clone();
        p.roles.push(Role { id: id.clone(), name: name.trim().into() });
        self.commit(p, None);
        id
    }

    pub fn remove_role(&mut self, id: &str) {
        let mut p = self.project.clone();
        p.roles.retain(|r| r.id != id);
        for r in &mut p.resources {
            if r.role == id {
                r.role.clear();
            }
        }
        self.commit(p, None);
    }

    // ---- tasks ----

    fn fresh_start(&self, after: Option<i64>) -> NaiveDate {
        let p = &self.project;
        if let Some(t) = after.and_then(|a| p.task(a)) {
            return t.start;
        }
        p.tasks.iter().map(|t| t.start).min().unwrap_or_else(|| p.calendar.next_working(self.today()))
    }

    /// new task: last child of `parent`, | right after `after` (its sibling)
    pub fn add_task(&mut self, input: Option<&TaskInput>, after: Option<i64>, parent: Option<i64>, name: &str) -> AppResult<i64> {
        let p = &self.project;
        let parent = match after.and_then(|a| p.task(a)) {
            Some(t) => t.parent,
            None => parent,
        };
        let id = p.next_task_id();
        let start = input.map(|i| i.start).unwrap_or_else(|| self.fresh_start(after));
        let title = input.map(|i| i.name.as_str()).unwrap_or(name).trim().to_string();
        let mut task = Task::new(id, if title.is_empty() { "New task" } else { &title }, p.calendar.next_working(start));
        task.parent = parent;
        task.uid = (self.new_uid)();
        let mut next = p.inserted(task, after);
        if let Some(par) = parent.filter(|x| next.task(*x).is_some()) {
            next = next.update(par, |t| t.expanded = true);
        }
        self.commit(next, None);
        if let Some(i) = input {
            self.update_task(id, i)?;
        }
        Ok(id)
    }

    pub fn update_task(&mut self, id: i64, input: &TaskInput) -> AppResult {
        let p = self.project.clone();
        let task = p.task(id).ok_or_else(|| AppError::NotFound("That task isn't there any more.".into()))?.clone();
        let summary = p.is_summary(id);
        let mut deps: Vec<Dependency> = vec![];
        for d in &input.deps {
            if d.pred == id || deps.iter().any(|x| x.pred == d.pred) {
                continue;
            }
            let probe = p.replace_task(Task { deps: vec![], ..task.clone() });
            if !schedule::can_link(&probe, d.pred, id) {
                return Err(AppError::Link("That would make the tasks wait for each other.".into()));
            }
            deps.push(Dependency { pred: d.pred, kind: d.kind, lag: d.lag, strong: d.strong });
        }
        let milestone = input.milestone && !summary;
        let name = if input.name.trim().is_empty() { task.name.clone() } else { input.name.trim().into() };
        let mut changed = Task { name, color: input.color.clone(), notes: input.notes.clone(), web_link: input.web_link.trim().into(), cost: input.cost,
                                 deps, milestone, priority: input.priority.clamp(0, 4), ..task.clone() };
        if !summary {
            changed.start = p.calendar.next_working(input.start);
            changed.duration = if milestone { 0 } else { input.duration.max(1) };
            changed.complete = input.complete.clamp(0, 100);
        }
        let mut next = p.replace_task(changed);
        if summary && input.start != task.start {
            next = schedule::move_to(&next, id, input.start);
        }
        let mut allocations: Vec<Allocation> = next.allocations.iter().filter(|a| a.task != id).cloned().collect();
        allocations.extend(input.assignments.iter().filter(|a| next.resource(a.resource).is_some())
            .map(|a| Allocation { task: id, resource: a.resource, load: a.load, responsible: a.responsible, role: String::new() }));
        self.commit(Project { allocations, ..next }, Some(format!("task:{id}")));
        Ok(())
    }

    pub fn rename_task(&mut self, id: i64, name: &str) {
        if self.project.task(id).is_some() && !name.trim().is_empty() {
            let p = self.project.update(id, |t| t.name = name.trim().into());
            self.commit(p, Some(format!("name:{id}")));
        }
    }

    /// drag a bar: start (+ what's under) moves ; followers pushed
    pub fn move_task(&mut self, id: i64, start: NaiveDate) {
        if self.project.task(id).is_some() {
            let p = schedule::move_to(&self.project, id, self.project.calendar.next_working(start));
            self.commit(p, None);
        }
    }

    pub fn move_task_by(&mut self, id: i64, days: i64) {
        if let Some(t) = self.project.task(id) {
            if days != 0 {
                let start = t.start + Duration::days(days);
                self.move_task(id, start);
            }
        }
    }

    /// drag right edge to the day work should end
    pub fn resize_task_to(&mut self, id: i64, last: NaiveDate) {
        let p = &self.project;
        if let Some(t) = p.task(id) {
            if !p.is_summary(id) && !t.milestone {
                let d = p.calendar.duration_to_last(t.start, last);
                self.resize_task(id, d);
            }
        }
    }

    pub fn resize_task(&mut self, id: i64, duration: i64) {
        let p = &self.project;
        if p.task(id).is_some_and(|t| !t.milestone) && !p.is_summary(id) {
            let next = p.update(id, |t| t.duration = duration.max(1));
            self.commit(next, None);
        }
    }

    pub fn set_complete(&mut self, id: i64, percent: i64) {
        let p = &self.project;
        let percent = percent.clamp(0, 100);
        if p.task(id).is_none() {
            return;
        }
        let next = if p.is_summary(id) {
            let leaves = p.subtree(id);
            p.with_tasks(p.tasks.iter().map(|t| if leaves.contains(&t.id) && !p.is_summary(t.id) { Task { complete: percent, ..t.clone() } } else { t.clone() })
                .collect())
        } else {
            p.update(id, |t| t.complete = percent)
        };
        self.commit(next, Some(format!("done:{id}")));
    }

    pub fn delete_tasks(&mut self, ids: &[i64]) {
        let p = self.project.without(ids);
        self.commit(p, None);
    }

    pub fn indent(&mut self, id: i64) {
        if self.project.task(id).is_some() {
            let p = structure::indent(&self.project, id);
            self.commit(p, None);
        }
    }

    pub fn outdent(&mut self, id: i64) {
        if self.project.task(id).is_some() {
            let p = structure::outdent(&self.project, id);
            self.commit(p, None);
        }
    }

    pub fn move_up(&mut self, id: i64) {
        if self.project.task(id).is_some() {
            let p = structure::move_task(&self.project, id, -1);
            self.commit(p, None);
        }
    }

    pub fn move_down(&mut self, id: i64) {
        if self.project.task(id).is_some() {
            let p = structure::move_task(&self.project, id, 1);
            self.commit(p, None);
        }
    }

    /// drag + drop into `parent` (none = top), before `before` | last
    pub fn relocate(&mut self, id: i64, parent: Option<i64>, before: Option<i64>) -> AppResult {
        let p = &self.project;
        if p.task(id).is_none() {
            return Ok(());
        }
        if let Some(x) = parent {
            if p.task(x).is_none() || p.subtree(id).contains(&x) {
                return Err(AppError::General("A task can't go inside itself.".into()));
            }
        }
        let next = structure::relocate(p, id, parent, before);
        self.commit(next, None);
        Ok(())
    }

    pub fn duplicate(&mut self, id: i64) -> Option<i64> {
        let p = self.project.clone();
        p.task(id)?;
        let sub = p.subtree(id);
        let block: Vec<i64> = p.tasks.iter().filter(|t| sub.contains(&t.id)).map(|t| t.id).collect();
        let base = p.next_task_id();
        let new_ids: Vec<(i64, i64)> = block.iter().enumerate().map(|(i, old)| (*old, base + i as i64)).collect();
        let mut copies: Vec<Task> = structure::copy_subtree(&p, id, &new_ids).into_iter().map(|t| Task { uid: (self.new_uid)(), ..t }).collect();
        copies[0].name.push_str(" (copy)");
        let at = p.tasks.iter().rposition(|t| block.contains(&t.id)).unwrap() + 1;
        let mut tasks = p.tasks[..at].to_vec();
        tasks.extend(copies);
        tasks.extend(p.tasks[at..].iter().cloned());
        let map = |x: i64| new_ids.iter().find(|(o, _)| *o == x).map(|(_, n)| *n);
        let mut allocations = p.allocations.clone();
        allocations.extend(p.allocations.iter().filter_map(|a| map(a.task).map(|t| Allocation { task: t, resource: a.resource, load: a.load,
                                                                                               responsible: a.responsible, role: String::new() })));
        self.commit(Project { tasks, allocations, ..p }, None);
        map(id)
    }

    /// fold/unfold: not an undo step, not unsaved
    pub fn set_expanded(&mut self, id: i64, expanded: bool) {
        let Some(t) = self.project.task(id) else { return };
        if t.expanded == expanded {
            return;
        }
        let was_saved = !self.dirty();
        self.project = self.project.update(id, |t| t.expanded = expanded);
        if !was_saved {
            for (u, _, _) in self.undo.iter_mut() {
                *u = u.update(id, |t| t.expanded = expanded);
            }
        }
        self.revision += 1;
    }

    // ---- dependencies ----

    pub fn can_link(&self, pred: i64, succ: i64) -> bool {
        schedule::can_link(&self.project, pred, succ)
    }

    pub fn link(&mut self, pred: i64, succ: i64, kind: DepKind, lag: i64) -> AppResult {
        let p = &self.project;
        if !schedule::can_link(p, pred, succ) {
            return Err(AppError::Link("That would make the tasks wait for each other.".into()));
        }
        let next = p.update(succ, |t| {
            t.deps.retain(|d| d.pred != pred);
            t.deps.push(Dependency { pred, kind, lag, strong: true });
        });
        self.commit(next, None);
        Ok(())
    }

    pub fn unlink(&mut self, pred: i64, succ: i64) {
        if self.project.task(succ).is_some() {
            let next = self.project.update(succ, |t| t.deps.retain(|d| d.pred != pred));
            self.commit(next, None);
        }
    }

    // ---- people ----

    pub fn add_resource(&mut self, input: &ResourceInput) -> i64 {
        let mut p = self.project.clone();
        let id = p.next_resource_id();
        let name = if input.name.trim().is_empty() { "New person".to_string() } else { input.name.trim().into() };
        p.resources.push(Resource { id, name, role: input.role.clone(), email: input.email.trim().into(), phone: input.phone.trim().into(), rate: input.rate,
                                    extras: vec![], raw: vec![] });
        self.commit(p, None);
        id
    }

    pub fn update_resource(&mut self, id: i64, input: &ResourceInput) -> AppResult {
        let mut p = self.project.clone();
        let r = p.resources.iter_mut().find(|r| r.id == id).ok_or_else(|| AppError::NotFound("That person isn't there any more.".into()))?;
        if !input.name.trim().is_empty() {
            r.name = input.name.trim().into();
        }
        r.role = input.role.clone();
        r.email = input.email.trim().into();
        r.phone = input.phone.trim().into();
        r.rate = input.rate;
        self.commit(p, Some(format!("resource:{id}")));
        Ok(())
    }

    pub fn delete_resource(&mut self, id: i64) {
        let mut p = self.project.clone();
        p.resources.retain(|r| r.id != id);
        p.allocations.retain(|a| a.resource != id);
        p.vacations.retain(|v| v.resource != id);
        self.commit(p, None);
    }

    pub fn assign(&mut self, task: i64, resource: i64, load: f64) {
        let mut p = self.project.clone();
        if p.task(task).is_some() && p.resource(resource).is_some() {
            p.allocations.retain(|a| !(a.task == task && a.resource == resource));
            p.allocations.push(Allocation { task, resource, load, responsible: false, role: String::new() });
            self.commit(p, None);
        }
    }

    pub fn unassign(&mut self, task: i64, resource: i64) {
        let mut p = self.project.clone();
        p.allocations.retain(|a| !(a.task == task && a.resource == resource));
        self.commit(p, None);
    }

    pub fn add_vacation(&mut self, resource: i64, start: NaiveDate, end: NaiveDate) {
        let mut p = self.project.clone();
        if p.resource(resource).is_some() {
            p.vacations.push(Vacation { resource, start: start.min(end), end: start.max(end) });
            self.commit(p, None);
        }
    }

    pub fn remove_vacation(&mut self, resource: i64, start: NaiveDate) {
        let mut p = self.project.clone();
        p.vacations.retain(|v| !(v.resource == resource && v.start == start));
        self.commit(p, None);
    }
}
