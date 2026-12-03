//! ganttproject `.gan` read + write (= python `infrastructure/files.py`)
//! what gantry doesn't understand (columns, custom fields, baselines, task extras) is kept + written back
//! `<depend id="B">` inside task A = **B waits for A**

use std::collections::BTreeSet;
use std::path::Path;

use chrono::{Datelike, NaiveDate};
use serde_json::Value;

use super::xml::{self, El};
use crate::application::errors::{AppError, AppResult};
use crate::application::ports::ProjectFiles;
use crate::domain::calendar::Calendar;
use crate::domain::model::{extra, Allocation, DepKind, Dependency, Extras, Project, Resource, Role, Task, Vacation};

pub const VERSION: &str = "3.3.3309";
/// python weekday() order
const WEEK: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const TASK_ATTRS: [&str; 13] = ["id", "uid", "name", "color", "meeting", "start", "duration", "complete", "expand", "webLink", "cost-manual-value",
                                "cost-calculated", "priority"];
const RESOURCE_ATTRS: [&str; 5] = ["id", "name", "function", "contacts", "phone"];
const ROOT_KEPT: [&str; 3] = ["name", "company", "webLink"];

fn bad_file() -> AppError {
    AppError::FileFormat("That isn't a GanttProject file (.gan).".into())
}

fn boolean(v: Option<&str>, default: bool) -> bool {
    v.map_or(default, |s| s.trim().eq_ignore_ascii_case("true"))
}

/// python `int(float(v))`
fn int(v: Option<&str>, default: i64) -> i64 {
    match v {
        None | Some("") => default,
        Some(s) => s.trim().parse::<f64>().map(|f| f.trunc() as i64).unwrap_or(default),
    }
}

fn float(v: Option<&str>) -> Option<f64> {
    match v {
        None | Some("") => None,
        Some(s) => s.trim().parse().ok(),
    }
}

fn date(v: Option<&str>) -> AppResult<NaiveDate> {
    let s = v.unwrap_or("").trim();
    let s = s.get(..10).unwrap_or(s);
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| AppError::FileFormat("The file has a date that can't be read.".into()))
}

fn kind(v: Option<&str>) -> DepKind {
    v.and_then(|s| s.trim().parse::<i64>().ok()).and_then(DepKind::from_value).unwrap_or(DepKind::FinishStart)
}

/// python `f"{x:g}"`
pub fn fmt_g(x: f64) -> String {
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !x.is_finite() {
        return if x.is_nan() { "nan".into() } else if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let exp = x.abs().log10().floor() as i32;
    // round to 6 significant digits first (may bump the exponent)
    let sci = format!("{:.5e}", x);
    let (mantissa, e) = sci.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    let _ = exp;
    if e < -4 || e >= 6 {
        let m = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
    } else {
        let decimals = (5 - e).max(0) as usize;
        let s = format!("{:.*}", decimals, x);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    }
}

fn json_obj(pairs: &[(String, String)]) -> String {
    let mut m = serde_json::Map::new();
    for (k, v) in pairs {
        m.insert(k.clone(), Value::String(v.clone()));
    }
    Value::Object(m).to_string()
}

fn json_pairs(text: Option<&str>) -> Vec<(String, String)> {
    text.and_then(|t| serde_json::from_str::<Value>(t).ok()).and_then(|v| v.as_object().cloned()).map(|m| {
        m.into_iter().map(|(k, v)| (k, v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))).collect()
    }).unwrap_or_default()
}

fn json_list(text: Option<&str>) -> Vec<String> {
    text.and_then(|t| serde_json::from_str::<Vec<String>>(t).ok()).unwrap_or_default()
}

pub struct GanFiles {
    /// uid for tasks that have none (python `uuid4().hex`)
    pub new_uid: Box<dyn Fn() -> String + Send + Sync>,
    /// `view-date` when the file had none
    pub today: Box<dyn Fn() -> NaiveDate + Send + Sync>,
}

impl Default for GanFiles {
    fn default() -> Self {
        GanFiles { new_uid: Box::new(random_hex), today: Box::new(|| chrono::Local::now().date_naive()) }
    }
}

pub fn random_hex() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0) + i as u128);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl GanFiles {
    fn calendar(el: &El) -> Calendar {
        let week = el.find_path("day-types/default-week");
        let off: BTreeSet<u32> = match week {
            Some(w) => (0..7).filter(|i| w.get(WEEK[*i as usize]) == Some("1")).collect(),
            None => Calendar::default().off_weekdays,
        };
        let (mut holidays, mut extra) = (BTreeSet::new(), BTreeSet::new());
        for d in el.findall("date") {
            let parse = |k: &str| d.get(k).and_then(|v| v.trim().parse::<i64>().ok());
            let Some(day) = (|| NaiveDate::from_ymd_opt(parse("year")? as i32, parse("month")? as u32, parse("date")? as u32))() else { continue };
            match d.get("type").unwrap_or("HOLIDAY") {
                "HOLIDAY" => {
                    holidays.insert(day);
                }
                "WORKING_DAY" => {
                    extra.insert(day);
                }
                _ => {}
            }
        }
        Calendar::new(off, holidays, extra)
    }

    fn task(el: &El, parent: Option<i64>, out: &mut Vec<Task>, successors: &mut Vec<(i64, i64, Dependency)>) -> AppResult {
        let id = int(el.get("id"), 0);
        let extras: Extras = el.attrs.iter().filter(|(k, _)| !TASK_ATTRS.contains(&k.as_str())).cloned().collect();
        let (mut raw, mut notes, mut children) = (vec![], String::new(), vec![]);
        for child in &el.children {
            match child.tag.as_str() {
                "task" => children.push(child),
                "notes" => notes = child.text.clone().unwrap_or_default(),
                "depend" => successors.push((id, int(child.get("id"), 0), Dependency {
                    pred: id, kind: kind(child.get("type")), lag: int(child.get("difference"), 0),
                    strong: child.get("hardness").unwrap_or("Strong") != "Rubber",
                })),
                _ => raw.push(xml::raw(child)),
            }
        }
        let manual = float(el.get("cost-manual-value"));
        let cost = if !boolean(el.get("cost-calculated"), false) { manual } else { None };
        out.push(Task {
            id, name: el.get("name").unwrap_or("").into(), start: date(el.get("start"))?, duration: int(el.get("duration"), 0).max(0),
            complete: int(el.get("complete"), 0).clamp(0, 100), parent, color: el.get("color").unwrap_or("").into(),
            milestone: boolean(el.get("meeting"), false), expanded: boolean(el.get("expand"), true), notes,
            web_link: el.get("webLink").unwrap_or("").into(), cost, priority: int(el.get("priority"), 2).clamp(0, 4), deps: vec![],
            uid: el.get("uid").unwrap_or("").into(), extras, raw,
        });
        for c in children {
            Self::task(c, Some(id), out, successors)?;
        }
        Ok(())
    }

    fn resource(el: &El) -> Resource {
        let (mut rate, mut raw) = (None, vec![]);
        for child in &el.children {
            if child.tag == "rate" && child.get("name") == Some("standard") && rate.is_none() {
                rate = float(child.get("value"));
            } else {
                raw.push(xml::raw(child));
            }
        }
        Resource { id: int(el.get("id"), 0), name: el.get("name").unwrap_or("").into(), role: el.get("function").unwrap_or("").into(),
                   email: el.get("contacts").unwrap_or("").into(), phone: el.get("phone").unwrap_or("").into(), rate,
                   extras: el.attrs.iter().filter(|(k, _)| !RESOURCE_ATTRS.contains(&k.as_str())).cloned().collect(), raw }
    }

    fn task_xml(&self, t: &Task, followers: &[&Task]) -> El {
        let mut el = El::with("task", &[("id", t.id.to_string()), ("uid", if t.uid.is_empty() { (self.new_uid)() } else { t.uid.clone() }),
                                        ("name", t.name.clone()), ("color", if t.color.is_empty() { "#8cb6ce".into() } else { t.color.clone() }),
                                        ("meeting", t.milestone.to_string()), ("start", t.start.to_string()), ("duration", t.duration.to_string()),
                                        ("complete", t.complete.to_string()), ("expand", t.expanded.to_string())]);
        if !t.web_link.is_empty() {
            el.set("webLink", t.web_link.clone());
        }
        if t.priority != 2 {
            el.set("priority", t.priority.to_string());
        }
        el.set("cost-manual-value", t.cost.map_or("0".into(), fmt_g));
        el.set("cost-calculated", if t.cost.is_some() { "false" } else { "true" });
        for (k, v) in &t.extras {
            el.set(k, v.clone());
        }
        if !t.notes.is_empty() {
            el.push(El { text: Some(t.notes.clone()), ..El::new("notes") });
        }
        for f in followers {
            let dep = f.deps.iter().find(|d| d.pred == t.id).unwrap();
            el.push(El::with("depend", &[("id", f.id.to_string()), ("type", dep.kind.value().to_string()), ("difference", dep.lag.to_string()),
                                          ("hardness", if dep.strong { "Strong".into() } else { "Rubber".into() })]));
        }
        for r in &t.raw {
            if let Ok(c) = xml::parse(r) {
                el.push(c);
            }
        }
        el
    }

    fn calendar_xml(p: &Project) -> El {
        let mut el = extra(&p.extras, "calendars").and_then(|r| xml::parse(r).ok()).unwrap_or_else(|| {
            xml::parse("<calendars><day-types><day-type id=\"0\"/><day-type id=\"1\"/><default-week id=\"1\" name=\"default\"/>\
                        <only-show-weekends value=\"false\"/><overriden-day-types/><days/></day-types></calendars>").unwrap()
        });
        let cal = &p.calendar;
        if let Some(week) = el.find_path_mut("day-types/default-week") {
            for (i, name) in WEEK.iter().enumerate() {
                week.set(name, if cal.off_weekdays.contains(&(i as u32)) { "1" } else { "0" });
            }
        }
        el.children.retain(|d| !(d.tag == "date" && matches!(d.get("type").unwrap_or("HOLIDAY"), "HOLIDAY" | "WORKING_DAY")));
        for (k, days) in [("HOLIDAY", &cal.holidays), ("WORKING_DAY", &cal.extra_days)] {
            for d in days {
                el.push(El::with("date", &[("year", d.year().to_string()), ("month", d.month().to_string()), ("date", d.day().to_string()),
                                           ("type", k.to_string())]));
            }
        }
        el
    }
}

impl ProjectFiles for GanFiles {
    fn read(&self, path: &str) -> AppResult<Project> {
        let data = std::fs::read(path).map_err(|e| AppError::FileAccess(format!("Can't open the file: {e}")))?;
        self.decode(&data)
    }

    fn decode(&self, data: &[u8]) -> AppResult<Project> {
        let text = String::from_utf8_lossy(data);
        let root = xml::parse(&text).map_err(|_| bad_file())?;
        if root.tag != "project" {
            return Err(bad_file());
        }
        let mut extras: Extras = vec![("root".into(), json_obj(&root.attrs.iter().filter(|(k, _)| !ROOT_KEPT.contains(&k.as_str())).cloned().collect::<Vec<_>>()))];
        let views: Vec<String> = root.findall("view").map(xml::raw).collect();
        if !views.is_empty() {
            extras.push(("views".into(), serde_json::to_string(&views).unwrap()));
        }
        if let Some(prev) = root.find("previous") {
            extras.push(("previous".into(), xml::raw(prev)));
        }
        let mut calendar = Calendar::default();
        if let Some(c) = root.find("calendars") {
            extras.push(("calendars".into(), xml::raw(c)));
            calendar = Self::calendar(c);
        }
        let mut tasks: Vec<Task> = vec![];
        let mut successors = vec![];
        if let Some(t) = root.find("tasks") {
            if let Some(props) = t.find("taskproperties") {
                extras.push(("taskproperties".into(), xml::raw(props)));
            }
            extras.push(("tasks".into(), json_obj(&t.attrs)));
            for el in t.findall("task") {
                Self::task(el, None, &mut tasks, &mut successors)?;
            }
        }
        for (pred, succ, dep) in successors {
            if tasks.iter().any(|t| t.id == pred) {
                if let Some(t) = tasks.iter_mut().find(|t| t.id == succ) {
                    t.deps.push(dep);
                }
            }
        }
        let resources = root.findall_path("resources/resource").into_iter().map(Self::resource).collect();
        let allocations = root.findall_path("allocations/allocation").into_iter().map(|a| Allocation {
            task: int(a.get("task-id"), 0), resource: int(a.get("resource-id"), 0), load: float(a.get("load")).filter(|l| *l != 0.0).unwrap_or(0.0),
            responsible: boolean(a.get("responsible"), false), role: a.get("function").unwrap_or("").into(),
        }).collect();
        let vacations = root.findall_path("vacations/vacation").into_iter().map(|v| Ok(Vacation {
            resource: int(v.get("resourceid"), 0), start: date(v.get("start"))?, end: date(v.get("end"))?,
        })).collect::<AppResult<Vec<_>>>()?;
        let (mut roles, mut rolesets) = (vec![], vec![]);
        for el in root.findall("roles") {
            if el.find("role").is_none() {
                rolesets.push(xml::raw(el));
            }
            roles.extend(el.findall("role").map(|r| Role { id: r.get("id").unwrap_or("").into(), name: r.get("name").unwrap_or("").into() }));
        }
        if !rolesets.is_empty() {
            extras.push(("rolesets".into(), serde_json::to_string(&rolesets).unwrap()));
        }
        let description = root.find("description").and_then(|d| d.text.clone()).unwrap_or_default();
        Ok(Project { name: root.get("name").unwrap_or("").into(), company: root.get("company").unwrap_or("").into(),
                     web_link: root.get("webLink").unwrap_or("").into(), description, calendar, tasks, resources, allocations, vacations, roles,
                     extras })
    }

    fn encode(&self, p: &Project) -> Vec<u8> {
        let x = &p.extras;
        let mut attrs = json_pairs(extra(x, "root"));
        let mut root = El::new("project");
        root.set("name", p.name.clone());
        root.set("company", p.company.clone());
        root.set("webLink", p.web_link.clone());
        let mut pop = |key: &str, default: String| -> String {
            match attrs.iter().position(|(k, _)| k == key) {
                Some(i) => attrs.remove(i).1,
                None => default,
            }
        };
        let today = (self.today)().to_string();
        for (key, default) in [("view-date", today), ("view-index", "0".into()), ("gantt-divider-location", "400".into()),
                               ("resource-divider-location", "300".into())] {
            let v = pop(key, default);
            root.set(key, v);
        }
        let v = pop("version", VERSION.into());
        root.set("version", v);
        let v = pop("locale", "en".into());
        root.set("locale", v);
        for (k, v) in attrs {
            root.set(&k, v);
        }
        root.push(El { text: (!p.description.is_empty()).then(|| p.description.clone()), ..El::new("description") });
        for view in json_list(extra(x, "views")) {
            if let Ok(v) = xml::parse(&view) {
                root.push(v);
            }
        }
        root.push(Self::calendar_xml(p));
        let mut tasks = El::new("tasks");
        let task_attrs = match extra(x, "tasks") {
            Some(t) => json_pairs(Some(t)),
            None => vec![("empty-milestones".into(), "true".into())],
        };
        for (k, v) in task_attrs {
            tasks.set(&k, v);
        }
        if let Some(props) = extra(x, "taskproperties").and_then(|r| xml::parse(r).ok()) {
            tasks.push(props);
        }
        // children inside parents: build bottom-up from the flat list (parents come first)
        let followers = |id: i64| -> Vec<&Task> { p.tasks.iter().filter(|t| t.deps.iter().any(|d| d.pred == id)).collect() };
        fn place<'p>(files: &GanFiles, p: &'p Project, parent: Option<i64>, holder: &mut El, followers: &dyn Fn(i64) -> Vec<&'p Task>) {
            for t in p.tasks.iter().filter(|t| t.parent == parent) {
                let mut el = files.task_xml(t, &followers(t.id));
                place(files, p, Some(t.id), &mut el, followers);
                holder.push(el);
            }
        }
        place(self, p, None, &mut tasks, &followers);
        root.push(tasks);
        let mut resources = El::new("resources");
        for r in &p.resources {
            let mut el = El::with("resource", &[("id", r.id.to_string()), ("name", r.name.clone()), ("function", r.role.clone()),
                                                ("contacts", r.email.clone()), ("phone", r.phone.clone())]);
            for (k, v) in &r.extras {
                el.set(k, v.clone());
            }
            if let Some(rate) = r.rate {
                el.push(El::with("rate", &[("name", "standard".into()), ("value", fmt_g(rate))]));
            }
            for raw in &r.raw {
                if let Ok(c) = xml::parse(raw) {
                    el.push(c);
                }
            }
            resources.push(el);
        }
        root.push(resources);
        let mut allocations = El::new("allocations");
        for a in &p.allocations {
            let role = if a.role.is_empty() { p.resource(a.resource).map(|r| r.role.clone()).unwrap_or_default() } else { a.role.clone() };
            allocations.push(El::with("allocation", &[("task-id", a.task.to_string()), ("resource-id", a.resource.to_string()), ("function", role),
                                                      ("responsible", a.responsible.to_string()), ("load", fmt_g(a.load))]));
        }
        root.push(allocations);
        let mut vacations = El::new("vacations");
        for v in &p.vacations {
            vacations.push(El::with("vacation", &[("start", v.start.to_string()), ("end", v.end.to_string()), ("resourceid", v.resource.to_string())]));
        }
        root.push(vacations);
        root.push(extra(x, "previous").and_then(|r| xml::parse(r).ok()).unwrap_or_else(|| El::new("previous")));
        for raw in json_list(extra(x, "rolesets")) {
            if let Ok(r) = xml::parse(&raw) {
                root.push(r);
            }
        }
        let mut roles = El::new("roles");
        for r in &p.roles {
            roles.push(El::with("role", &[("id", r.id.clone()), ("name", r.name.clone())]));
        }
        root.push(roles);
        xml::indent(&mut root, "    ");
        let mut out = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".to_vec();
        out.extend(xml::tostring(&root).into_bytes());
        out
    }

    fn write(&self, path: &str, data: &[u8]) -> AppResult {
        let target = Path::new(path);
        let dir = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let temp = dir.join(format!(".{}.{}", target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), std::process::id()));
        let result = std::fs::write(&temp, data).and_then(|_| std::fs::rename(&temp, target));
        if let Err(e) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(AppError::FileAccess(format!("Can't save the file: {e}")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::fmt_g;

    #[test]
    fn g_format_like_python() {
        for (x, s) in [(100.0, "100"), (12.5, "12.5"), (0.1, "0.1"), (1234567.0, "1.23457e+06"), (0.00001, "1e-05"), (250.0, "250"), (33.333333, "33.3333")] {
            assert_eq!(fmt_g(x), s, "{x}");
        }
    }
}
