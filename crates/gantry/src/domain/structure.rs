//! reshaping the task tree: indent, outdent, move up/down, copy, relocate (= python `domain/structure.py`)

use super::model::{Project, Task};

/// child of the sibling just above
pub fn indent(p: &Project, id: i64) -> Project {
    let Some(task) = p.task(id) else { return p.clone() };
    let siblings: Vec<i64> = p.children(task.parent).iter().map(|s| s.id).collect();
    let at = siblings.iter().position(|s| *s == id).unwrap();
    if at == 0 {
        return p.clone();
    }
    let above = siblings[at - 1];
    let moved = p.update(id, |t| t.parent = Some(above));
    let mine = moved.subtree(id);
    let tasks: Vec<Task> = moved.tasks.iter().filter(|t| !mine.contains(&t.id)).cloned().collect();
    let block: Vec<Task> = moved.tasks.iter().filter(|t| mine.contains(&t.id)).cloned().collect();
    let keep: Vec<i64> = moved.subtree(above).into_iter().filter(|x| !mine.contains(x)).collect();
    let end = tasks.iter().rposition(|t| keep.contains(&t.id)).unwrap() + 1;
    let mut all = tasks[..end].to_vec();
    all.extend(block);
    all.extend(tasks[end..].iter().cloned());
    // python: project.with_tasks(...) -> parent comes from the moved copy already
    p.with_tasks(all).update(above, |t| t.expanded = true).update(id, |t| t.parent = Some(above))
}

/// sibling of its parent, right after it
pub fn outdent(p: &Project, id: i64) -> Project {
    let Some(task) = p.task(id) else { return p.clone() };
    let Some(parent_id) = task.parent else { return p.clone() };
    let parent = p.task(parent_id).unwrap().clone();
    let block_ids = p.subtree(id);
    let rest: Vec<Task> = p.tasks.iter().filter(|t| !block_ids.contains(&t.id)).cloned().collect();
    let block: Vec<Task> = p.tasks.iter().filter(|t| block_ids.contains(&t.id))
        .map(|t| if t.id == id { Task { parent: parent.parent, ..t.clone() } } else { t.clone() }).collect();
    let parent_ids: Vec<i64> = p.subtree(parent.id).into_iter().filter(|x| !block_ids.contains(x)).collect();
    let end = rest.iter().rposition(|t| parent_ids.contains(&t.id)).unwrap() + 1;
    let mut all = rest[..end].to_vec();
    all.extend(block);
    all.extend(rest[end..].iter().cloned());
    p.with_tasks(all)
}

/// swap with the sibling above (-1) | below (+1), subtrees included
pub fn move_task(p: &Project, id: i64, direction: i64) -> Project {
    let Some(task) = p.task(id) else { return p.clone() };
    let siblings: Vec<i64> = p.children(task.parent).iter().map(|s| s.id).collect();
    let at = siblings.iter().position(|s| *s == id).unwrap() as i64;
    let other = at + direction;
    if other < 0 || other >= siblings.len() as i64 {
        return p.clone();
    }
    let (a, b) = if direction > 0 { (id, siblings[other as usize]) } else { (siblings[other as usize], id) };
    let (block_a, block_b) = (p.subtree(a), p.subtree(b));
    let tasks = &p.tasks;
    let first = tasks.iter().position(|t| block_a.contains(&t.id)).unwrap();
    let last = tasks.iter().rposition(|t| block_b.contains(&t.id)).unwrap();
    let window = &tasks[first..=last];
    let mut all = tasks[..first].to_vec();
    all.extend(window.iter().filter(|t| block_b.contains(&t.id)).cloned());
    all.extend(window.iter().filter(|t| block_a.contains(&t.id)).cloned());
    all.extend(tasks[last + 1..].iter().cloned());
    p.with_tasks(all)
}

/// copies of a task + its subtree with ids from `new_ids` ; deps inside follow the copies, outside ones stay
pub fn copy_subtree(p: &Project, id: i64, new_ids: &[(i64, i64)]) -> Vec<Task> {
    let block = p.subtree(id);
    let map = |x: i64| new_ids.iter().find(|(o, _)| *o == x).map_or(x, |(_, n)| *n);
    p.tasks.iter().filter(|t| block.contains(&t.id)).map(|t| {
        let deps = t.deps.iter().map(|d| super::model::Dependency { pred: map(d.pred), ..d.clone() }).collect();
        let parent = if t.id != id { t.parent.map(map) } else { t.parent };
        Task { id: map(t.id), parent, deps, uid: String::new(), ..t.clone() }
    }).collect()
}

/// task (+ subtree) inside `parent` (none = top level), before sibling `before` | last ; never inside itself
pub fn relocate(p: &Project, id: i64, parent: Option<i64>, before: Option<i64>) -> Project {
    let block_ids = p.subtree(id);
    if parent.is_some_and(|x| block_ids.contains(&x)) {
        return p.clone();
    }
    let rest: Vec<Task> = p.tasks.iter().filter(|t| !block_ids.contains(&t.id)).cloned().collect();
    let block: Vec<Task> = p.tasks.iter().filter(|t| block_ids.contains(&t.id))
        .map(|t| if t.id == id { Task { parent, ..t.clone() } } else { t.clone() }).collect();
    let at = match before.filter(|b| !block_ids.contains(b) && rest.iter().any(|t| t.id == *b)) {
        Some(b) => rest.iter().position(|t| t.id == b).unwrap(),
        None => match parent {
            None => rest.len(),
            Some(x) => {
                let inside: Vec<i64> = p.subtree(x).into_iter().filter(|i| !block_ids.contains(i)).collect();
                rest.iter().rposition(|t| inside.contains(&t.id)).unwrap() + 1
            }
        },
    };
    let mut all = rest[..at].to_vec();
    all.extend(block);
    all.extend(rest[at..].iter().cloned());
    let moved = p.with_tasks(all);
    match parent {
        Some(x) => moved.update(x, |t| t.expanded = true),
        None => moved,
    }
}
