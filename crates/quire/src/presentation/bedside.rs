//! android: snapshot for the Vesper bedside clock (= kotlin `domain/Bedside.kt` + `docs/bedside.md`)
//! rust writes `<files>/bedside.json` ; java `BedsideProvider` picks now/next by the clock at query time
//! ! never school register data (grades, absences)

use chrono::{Duration, Local, NaiveDate, NaiveDateTime, TimeZone};
use serde_json::{json, Value};

use crate::application::planner::ItemKind;
use crate::application::services::Services;
use crate::domain::model::TaskKind;

fn ms(t: NaiveDateTime) -> Option<i64> {
    Local.from_local_datetime(&t).earliest().map(|d| d.timestamp_millis())
}

fn kind(k: ItemKind) -> &'static str {
    match k {
        ItemKind::Class => "class",
        ItemKind::Shift | ItemKind::WeeklyShift => "shift",
        _ => "event", // routines reach the clock as events (contract has no routine kind)
    }
}

/// items of one day: start + end as epoch ms ; `first: false` = tail of a shift from the day before
fn day_items(s: &Services, day: NaiveDate) -> Vec<Value> {
    let midnight = day.and_hms_opt(0, 0, 0).unwrap();
    s.planner.items_between(day, day).unwrap_or_default().into_iter().filter(|i| i.day == day).filter_map(|i| {
        let start = ms(midnight + Duration::minutes(i.time.start as i64))?;
        let end = ms(midnight + Duration::minutes(i.time.end as i64))?;
        let first = i.origin.is_none_or(|o| o == (i.day, i.time.start));
        Some(json!({"title": i.title, "kind": kind(i.kind), "start": start, "end": end, "first": first}))
    }).collect()
}

pub fn snapshot(s: &Services) -> String {
    let today = s.planner.today();
    let tomorrow = today + Duration::days(1);
    let open: Vec<_> = s.tasks.groups(false, None).unwrap_or_default().into_iter().flat_map(|g| g.items)
        .map(|i| i.task).filter(|t| !t.done && t.due.is_some()).collect();
    let mut soon: Vec<_> = open.iter().filter(|t| t.due.unwrap() <= tomorrow).collect();
    soon.sort_by_key(|t| (t.due, t.kind != TaskKind::Exam, t.title.to_lowercase()));
    let focus = s.focus.state();
    let (phase, ends, label) = if focus.running {
        let label = match s.focus.focus_task() { Ok(Some(t)) => t.title, _ => s.focus.focus_project() };
        (json!(focus.phase.code()), json!(Local::now().timestamp_millis() + (focus.remaining_seconds * 1000.0) as i64),
         if label.is_empty() { Value::Null } else { json!(label) })
    } else {
        (Value::Null, Value::Null, Value::Null)
    };
    json!({
        "day": today.to_string(),
        "today": day_items(s, today),
        "tomorrow": day_items(s, tomorrow),
        "tasks_today": open.iter().filter(|t| t.due.unwrap() <= today).count(),
        "tasks_tomorrow": open.iter().filter(|t| t.due == Some(tomorrow)).count(),
        "task_title": soon.first().map(|t| t.title.clone()),
        "task_due_epoch_day": soon.first().and_then(|t| t.due).map(|d| (d - NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()).num_days()),
        "focus_phase": phase, "focus_ends_ms": ends, "focus_label": label,
    }).to_string()
}
