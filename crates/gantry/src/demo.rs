//! sample project, built through the use cases like the ui (= python `demo.py`)

use chrono::{Datelike, Duration, NaiveDate};

use crate::application::editor::Editor;
use crate::application::errors::AppResult;
use crate::application::inputs::{AssignInput, DepKind, ResourceInput, TaskInput};

fn monday(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// class project: build + launch a website, team of four
pub fn website(e: &mut Editor) -> AppResult {
    let start = monday(e.today()) - Duration::days(7);
    e.new_project("Class website");
    let person = |name: &str, email: &str, rate: f64| ResourceInput { name: name.into(), email: email.into(), rate: Some(rate), ..Default::default() };
    let ana = e.add_resource(&person("Ana", "ana@example.com", 120.0));
    let luca = e.add_resource(&person("Luca", "", 100.0));
    let sara = e.add_resource(&person("Sara", "", 100.0));
    let marco = e.add_resource(&person("Marco", "", 80.0));
    let mut colors: Vec<(Option<i64>, String)> = vec![];
    let mut task = |e: &mut Editor, name: &str, length: i64, parent: Option<i64>, done: i64, who: &[i64], color: &str, milestone: bool| -> AppResult<i64> {
        let color = if color.is_empty() { colors.iter().find(|(k, _)| *k == parent).map(|(_, c)| c.clone()).unwrap_or_default() } else { color.to_string() };
        let input = TaskInput { duration: length, complete: done, color: color.clone(), milestone,
                                assignments: who.iter().map(|r| AssignInput { resource: *r, load: 100.0, responsible: false }).collect(),
                                ..TaskInput::new(name, start) };
        let id = e.add_task(Some(&input), None, parent, "")?;
        colors.push((Some(id), color));
        Ok(id)
    };
    let plan = task(e, "Planning", 5, None, 0, &[], "#5b5bd6", false)?;
    let brief = task(e, "Write the brief", 2, Some(plan), 100, &[ana], "", false)?;
    let goals = task(e, "Agree the goals", 1, Some(plan), 100, &[ana, luca], "", false)?;
    let map = task(e, "Site map", 2, Some(plan), 100, &[luca], "", false)?;
    let design = task(e, "Design", 5, None, 0, &[], "#30a46c", false)?;
    let wire = task(e, "Wireframes", 3, Some(design), 80, &[sara], "", false)?;
    let look = task(e, "Colours and type", 3, Some(design), 40, &[sara], "", false)?;
    let build = task(e, "Build", 10, None, 0, &[], "#f5a524", false)?;
    let html = task(e, "Pages in HTML", 5, Some(build), 0, &[luca, marco], "", false)?;
    let style = task(e, "Styling", 4, Some(build), 0, &[marco], "", false)?;
    let forms = task(e, "Contact form", 3, Some(build), 0, &[luca], "", false)?;
    let test = task(e, "Test on phones", 3, None, 0, &[], "#e5484d", false)?;
    let launch = task(e, "Launch", 0, None, 0, &[], "#e5484d", true)?;
    for (a, b) in [(brief, goals), (goals, map), (map, wire), (wire, look), (look, html), (html, style), (html, forms), (style, test), (forms, test), (test, launch)] {
        e.link(a, b, DepKind::FinishStart, 0)?;
    }
    e.link(map, design, DepKind::FinishStart, 0)?;
    e.link(design, build, DepKind::FinishStart, 0)?;
    e.set_complete(brief, 100);
    e.add_vacation(marco, start + Duration::days(21), start + Duration::days(25));
    e.settle();
    Ok(())
}
