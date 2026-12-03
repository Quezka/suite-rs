//! dates from the tree + dependencies, critical path (= python `domain/schedule.py`)
//! summaries span their children ; followers only ever pushed later (never pulled)

use std::collections::HashMap;

use chrono::NaiveDate;

use super::model::{DepKind, Dependency, Project, Task};

/// (first, end) working-day numbers ; end exclusive
fn bounds(p: &Project, id: i64, cache: &mut HashMap<i64, (i64, i64)>) -> (i64, i64) {
    if let Some(b) = cache.get(&id) {
        return *b;
    }
    let kids: Vec<i64> = p.tasks.iter().filter(|t| t.parent == Some(id)).map(|t| t.id).collect();
    let result = if !kids.is_empty() {
        let spans: Vec<(i64, i64)> = kids.iter().map(|k| bounds(p, *k, cache)).collect();
        (spans.iter().map(|s| s.0).min().unwrap(), spans.iter().map(|s| s.1).max().unwrap())
    } else {
        let t = p.task(id).unwrap();
        let s = p.calendar.index(t.start);
        (s, s + t.duration)
    };
    cache.insert(id, result);
    result
}

pub fn span(p: &Project, id: i64) -> (i64, i64) {
    bounds(p, id, &mut HashMap::new())
}

/// python `round()` on a float: half to even
fn round(v: f64) -> i64 {
    v.round_ties_even() as i64
}

/// every summary gets dates + progress of what's under it
pub fn roll_up(p: &Project) -> Project {
    let cal = &p.calendar;
    let mut kids: HashMap<i64, Vec<i64>> = HashMap::new();
    for t in &p.tasks {
        if let Some(parent) = t.parent {
            kids.entry(parent).or_default().push(t.id);
        }
    }
    if kids.is_empty() {
        return p.clone();
    }
    let mut done: HashMap<i64, Task> = HashMap::new();
    fn settle(p: &Project, id: i64, kids: &HashMap<i64, Vec<i64>>, done: &mut HashMap<i64, Task>) -> Task {
        if let Some(t) = done.get(&id) {
            return t.clone();
        }
        let t = p.task(id).unwrap().clone();
        let children: Vec<Task> = kids.get(&id).map(|k| k.iter().map(|c| settle(p, *c, kids, done)).collect()).unwrap_or_default();
        if children.is_empty() {
            done.insert(id, t.clone());
            return t;
        }
        let cal = &p.calendar;
        let start = children.iter().map(|c| c.start).min().unwrap();
        let first = cal.index(start);
        let finish = children.iter().map(|c| cal.index(c.start) + c.duration).max().unwrap();
        let weight: i64 = children.iter().map(|c| c.duration).sum();
        let complete = if weight != 0 {
            round(children.iter().map(|c| (c.duration * c.complete) as f64).sum::<f64>() / weight as f64)
        } else {
            round(children.iter().map(|c| c.complete as f64).sum::<f64>() / children.len() as f64)
        };
        let out = Task { start, duration: (finish - first).max(0), complete, milestone: false, ..t };
        done.insert(id, out.clone());
        out
    }
    let _ = cal;
    let tasks = p.tasks.iter().map(|t| settle(p, t.id, &kids, &mut done)).collect();
    p.with_tasks(tasks)
}

fn leaves_under(p: &Project, id: i64) -> Vec<i64> {
    let ids = p.subtree(id);
    p.tasks.iter().filter(|t| ids.contains(&t.id) && !p.is_summary(t.id)).map(|t| t.id).collect()
}

fn earliest(t_span: (i64, i64), dep: &Dependency, pred: (i64, i64)) -> i64 {
    let (ps, pf) = pred;
    let duration = t_span.1 - t_span.0;
    match dep.kind {
        DepKind::FinishStart => pf + dep.lag,
        DepKind::StartStart => ps + dep.lag,
        DepKind::FinishFinish => pf + dep.lag - duration,
        DepKind::StartFinish => ps + dep.lag - duration,
    }
}

/// push tasks later until every dependency holds
pub fn enforce(p: &Project) -> Project {
    let mut p = roll_up(p);
    for _ in 0..p.tasks.len() + 2 {
        let mut cache = HashMap::new();
        let mut moved = false;
        let tasks = p.tasks.clone();
        for t in &tasks {
            if t.deps.is_empty() {
                continue;
            }
            let mine = bounds(&p, t.id, &mut cache);
            let need = t.deps.iter().filter(|d| p.task(d.pred).is_some()).map(|d| {
                let pred = bounds(&p, d.pred, &mut cache);
                earliest(mine, d, pred)
            }).max().unwrap_or(mine.0);
            if need <= mine.0 {
                continue;
            }
            let shift = need - mine.0;
            for leaf in leaves_under(&p, t.id) {
                let lt = p.task(leaf).unwrap().clone();
                let start = p.calendar.date_at(p.calendar.index(lt.start) + shift);
                p = p.replace_task(Task { start, ..lt });
            }
            moved = true;
            break; // recompute with new dates
        }
        if !moved {
            break;
        }
        p = roll_up(&p);
    }
    p
}

pub fn normalise(p: &Project) -> Project {
    enforce(p)
}

/// does `target` come after `start` through dependencies (| the tree)?
pub fn reaches(p: &Project, start: i64, target: i64) -> bool {
    let mut follows: HashMap<i64, Vec<i64>> = HashMap::new();
    for t in &p.tasks {
        for d in &t.deps {
            follows.entry(d.pred).or_default().push(t.id);
        }
    }
    for t in &p.tasks {
        if let Some(parent) = t.parent {
            follows.entry(parent).or_default().push(t.id);
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut todo = vec![start];
    while let Some(node) = todo.pop() {
        if node == target {
            return true;
        }
        if !seen.insert(node) {
            continue;
        }
        if let Some(f) = follows.get(&node) {
            todo.extend(f.iter().copied());
        }
    }
    false
}

pub fn can_link(p: &Project, pred: i64, succ: i64) -> bool {
    if pred == succ || p.task(pred).is_none() || p.task(succ).is_none() {
        return false;
    }
    if p.is_ancestor(pred, succ) || p.is_ancestor(succ, pred) {
        return false;
    }
    !reaches(p, succ, pred)
}

/// tasks with no slack on a dependency chain that decides when the project ends
pub fn critical(p: &Project) -> Vec<i64> {
    let leaves: Vec<i64> = p.tasks.iter().filter(|t| !p.is_summary(t.id)).map(|t| t.id).collect();
    if leaves.is_empty() {
        return vec![];
    }
    let cal = &p.calendar;
    let first: HashMap<i64, i64> = leaves.iter().map(|i| (*i, cal.index(p.task(*i).unwrap().start))).collect();
    let dur: HashMap<i64, i64> = leaves.iter().map(|i| (*i, p.task(*i).unwrap().duration)).collect();
    let mut edges: Vec<(i64, i64, &Dependency)> = vec![];
    for t in &p.tasks {
        for d in &t.deps {
            if p.task(d.pred).is_some() {
                for a in leaves_under(p, d.pred) {
                    for b in leaves_under(p, t.id) {
                        edges.push((a, b, d));
                    }
                }
            }
        }
    }
    let linked: std::collections::HashSet<i64> = edges.iter().flat_map(|(a, b, _)| [*a, *b]).collect();
    // kahn ; cycle => dates can't be trusted => nothing
    let mut incoming: HashMap<i64, usize> = leaves.iter().map(|i| (*i, 0)).collect();
    for (_, s, _) in &edges {
        *incoming.get_mut(s).unwrap() += 1;
    }
    let mut order = vec![];
    let mut ready: Vec<i64> = leaves.iter().filter(|i| incoming[i] == 0).copied().collect();
    while let Some(n) = ready.pop() {
        order.push(n);
        for (a, s, _) in &edges {
            if *a == n {
                let c = incoming.get_mut(s).unwrap();
                *c -= 1;
                if *c == 0 {
                    ready.push(*s);
                }
            }
        }
    }
    if order.len() != leaves.len() {
        return vec![];
    }
    let end = leaves.iter().map(|i| first[i] + dur[i]).max().unwrap();
    let mut latest: HashMap<i64, i64> = leaves.iter().map(|i| (*i, end)).collect();
    for n in order.iter().rev() {
        for (a, s, d) in &edges {
            if s != n {
                continue;
            }
            let ls = latest[s] - dur[s];
            let bound = match d.kind {
                DepKind::FinishStart => ls - d.lag,
                DepKind::StartStart => ls - d.lag + dur[a],
                DepKind::FinishFinish => latest[s] - d.lag,
                DepKind::StartFinish => latest[s] - d.lag + dur[a],
            };
            let e = latest.get_mut(a).unwrap();
            *e = (*e).min(bound);
        }
    }
    let mut result: Vec<i64> = leaves.iter().filter(|i| linked.contains(i) && latest[i] - (first[i] + dur[i]) <= 0).copied().collect();
    for t in &p.tasks {
        if p.is_summary(t.id) && leaves_under(p, t.id).iter().any(|i| result.contains(i)) {
            result.push(t.id);
        }
    }
    result
}

/// move a task (+ what's under) by working days
pub fn shift_days(p: &Project, id: i64, days: i64) -> Project {
    let mut p = p.clone();
    for leaf in leaves_under(&p, id) {
        let t = p.task(leaf).unwrap().clone();
        let start = p.calendar.date_at(p.calendar.index(t.start) + days);
        p = p.replace_task(Task { start, ..t });
    }
    p
}

pub fn move_to(p: &Project, id: i64, start: NaiveDate) -> Project {
    let cal = &p.calendar;
    let target = cal.index(start);
    let current = if p.is_summary(id) { span(p, id).0 } else { cal.index(p.task(id).unwrap().start) };
    shift_days(p, id, target - current)
}
