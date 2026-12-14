//! new | edit task (= python `dialogs.TaskDialog`): title, kind, course, due date, details, done

use chrono::NaiveDate;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::event_dialog::Outcome;
use super::i18n::t;
use crate::application::services::Services;
use crate::application::tasks::TaskInput;
use crate::domain::model::TaskKind;

pub const KINDS: [(TaskKind, &str); 5] = [(TaskKind::Task, "Task"), (TaskKind::Homework, "Homework"),
    (TaskKind::Assignment, "Assignment"), (TaskKind::Exam, "Exam / test"), (TaskKind::Reading, "Reading")];

pub fn kind_label(k: TaskKind) -> String {
    KINDS.iter().find(|(x, _)| *x == k).map(|(_, l)| t(l)).unwrap_or_default()
}

pub struct TaskDialog {
    id: Option<i64>,
    input: TaskInput,
    has_due: bool,
    due: NaiveDate,
    picking: bool,
    error: String,
}

impl TaskDialog {
    /// new homework (class menu)
    pub fn homework(&mut self) {
        self.input.kind = TaskKind::Homework;
    }

    pub fn new(today: NaiveDate, course_id: Option<i64>) -> Self {
        Self { id: None, input: TaskInput { course_id, ..TaskInput::titled("") }, has_due: true, due: today, picking: false,
            error: String::new() }
    }

    pub fn edit(s: &Services, id: i64) -> Option<Self> {
        let task = s.tasks.task(id).ok()?;
        let today = s.planner.today();
        Some(Self { id: Some(id), has_due: task.due.is_some(), due: task.due.unwrap_or(today), picking: false, error: String::new(),
            input: TaskInput { title: task.title, kind: task.kind, course_id: task.course_id, due: task.due, details: task.details, done: task.done } })
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        let heading = if self.id.is_some() { t("Edit task") } else { t("New task") };
        let today = s.planner.today();
        let courses = s.timetable.courses().unwrap_or_default();
        let mut action = None;
        let editing = self.id.is_some();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::NULL.with("quire-task-dialog"), &heading).show_with_footer(ctx, th, |ui| {
            f::field(ui, th, &t("Title"), &mut self.input.title, &t("What needs doing?"));
            ui.add_space(8.0);
            ui.label(w::text(t("Type"), 15.0, th.muted, Weight::Medium));
            ui.horizontal_wrapped(|ui| {
                for (k, label) in KINDS {
                    if w::filter_chip(ui, th, &t(label), self.input.kind == k) {
                        self.input.kind = k;
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(w::text(t("Course"), 15.0, th.muted, Weight::Medium));
            ui.horizontal_wrapped(|ui| {
                if w::filter_chip(ui, th, &t("No course"), self.input.course_id.is_none()) {
                    self.input.course_id = None;
                }
                for c in &courses {
                    if w::filter_chip(ui, th, &c.name, self.input.course_id == c.id) {
                        self.input.course_id = c.id;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if f::checkbox(ui, th, self.has_due) {
                    self.has_due = !self.has_due;
                }
                ui.label(w::text(t("Due"), 15.0, th.text, Weight::Medium));
                if self.has_due {
                    let label = format!("{} {} {}", super::i18n::weekday_short(self.due), chrono::Datelike::day(&self.due),
                                        super::i18n::month_short(self.due));
                    if f::inline_button(ui, th, &label, Kind::Tonal) {
                        self.picking = !self.picking;
                    }
                }
            });
            if self.has_due && self.picking {
                let weekdays = super::i18n::names().weekdays_short.map(String::from);
                if f::date_picker(ui, th, ui.scope_id().with("task-due"), &mut self.due, today, &|m| super::i18n::month_name(m).to_string(), &weekdays) {
                    self.picking = false;
                }
            }
            f::area(ui, th, &t("Details"), &mut self.input.details, &t("Details (optional)"), 3);
            if self.id.is_some() {
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, self.input.done) {
                        self.input.done = !self.input.done;
                    }
                    ui.label(w::text(t("Done"), 15.0, th.text, Weight::Medium));
                });
            }
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            let mut buttons = vec![(t("Cancel"), Kind::Text), (t("Save"), Kind::Filled)];
            if editing {
                buttons.insert(0, (t("Delete"), Kind::Text));
            }
            let refs: Vec<(&str, Kind)> = buttons.iter().map(|(l, k)| (l.as_str(), *k)).collect();
            action = f::dialog_buttons(ui, th, &refs).map(|i| if editing { i } else { i + 1 });
        });
        match action {
            Some(0) => {
                if let Some(id) = self.id {
                    let _ = s.tasks.delete(id);
                }
                return Outcome::Closed;
            }
            Some(1) => return Outcome::Closed,
            Some(_) => {
                self.input.due = self.has_due.then_some(self.due);
                match s.tasks.save(self.id, &self.input) {
                    Ok(_) => return Outcome::Closed,
                    Err(e) => self.error = t(&e.to_string()),
                }
            }
            None => {}
        }
        if out.dismissed { Outcome::Closed } else { Outcome::Open }
    }
}
