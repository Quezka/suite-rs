//! Coursework: every task grouped by when it's due (= python `views/coursework.py`); course filter, show completed

use chrono::NaiveDate;
use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::event_dialog::Outcome;
use super::format::relative_date;
use super::i18n::t;
use super::task_dialog::{kind_label, TaskDialog};
use crate::application::services::Services;
use crate::application::tasks::TaskGroup;
use crate::domain::model::DueBucket;

fn bucket_label(b: DueBucket) -> String {
    t(match b {
        DueBucket::Overdue => "Overdue",
        DueBucket::Today => "Today",
        DueBucket::Upcoming => "Next 7 days",
        DueBucket::Later => "Later",
        DueBucket::Undated => "No date",
        DueBucket::Done => "Completed",
    })
}

#[derive(Default)]
pub struct TasksPage {
    course: Option<i64>,
    show_done: bool,
    loaded: Option<(u64, Option<i64>, bool, Vec<TaskGroup>)>,
    dialog: Option<TaskDialog>,
    notice: Notice,
}

impl TasksPage {
    fn groups(&mut self, s: &Services, count: u64) -> Vec<TaskGroup> {
        let fresh = self.loaded.as_ref().is_some_and(|(c, k, d, _)| *c == count && *k == self.course && *d == self.show_done);
        if !fresh {
            match s.tasks.groups(self.show_done, self.course) {
                Ok(g) => self.loaded = Some((count, self.course, self.show_done, g)),
                Err(e) => self.notice.fail(t(&e.to_string())),
            }
        }
        self.loaded.as_ref().map(|(_, _, _, g)| g.clone()).unwrap_or_default()
    }

    pub fn new_task(&mut self, today: NaiveDate) {
        self.dialog = Some(TaskDialog::new(today, self.course));
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, count: u64) {
        let today = s.planner.today();
        let groups = self.groups(s, count);
        super::common::header_row(ui, |ui| {
            ui.vertical(|ui| page_title(ui, th, &t("Coursework"), ""));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("New task"), Kind::Filled) {
                    self.new_task(today);
                }
            });
        });
        let courses = s.timetable.courses().unwrap_or_default();
        // show completed = filter => in chip row, not beside main button
        // wrapped <- scroll row cut last chip ("PE" half) with no hint
        ui.horizontal_wrapped(|ui| {
            if w::filter_chip(ui, th, &t("Show completed"), self.show_done) {
                self.show_done = !self.show_done;
            }
            if !courses.is_empty() {
                if w::filter_chip(ui, th, &t("All courses"), self.course.is_none()) {
                    self.course = None;
                }
                for c in &courses {
                    if w::filter_chip(ui, th, &c.name, self.course == c.id) {
                        self.course = c.id;
                    }
                }
            }
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if groups.iter().all(|g| g.items.is_empty()) {
                let line = if cfg!(target_os = "android") { t("Nothing to do.") } else { t("Nothing to do. Add a task with the button above or Ctrl+T.") };
                if w::empty_state(ui, th, "coursework", &line, Some(&t("New task"))) {
                    self.new_task(today);
                }
            }
            for group in groups.iter().filter(|g| !g.items.is_empty()) {
                w::card(ui, th, |ui| {
                    let ink = if group.bucket == DueBucket::Overdue { th.danger } else { th.text };
                    ui.label(w::text(format!("{} · {}", bucket_label(group.bucket), group.items.len()), 18.0, ink, Weight::Bold));
                    ui.add_space(6.0);
                    for item in &group.items {
                        ui.horizontal(|ui| {
                            if f::checkbox(ui, th, item.task.done) {
                                if let Some(id) = item.task.id {
                                    if let Err(e) = s.tasks.set_done(id, !item.task.done) {
                                        self.notice.fail(t(&e.to_string()));
                                    }
                                }
                            }
                            let r = ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let ink = if item.task.done { th.faint } else { th.text };
                                ui.label(w::text(&item.task.title, 16.0, ink, Weight::Medium));
                                // one meta line: kind · course · source, date apart (only it red when late)
                                let mut parts = vec![kind_label(item.task.kind)];
                                if let Some(c) = &item.course {
                                    parts.push(c.name.clone());
                                }
                                if item.task.external_id.is_some() {
                                    parts.push(s.school_sync.status().register);
                                }
                                // one wrapped label <- 2 labels in horizontal_wrapped: date alone on row + big gap
                                let mut job = egui::text::LayoutJob::default();
                                job.append(&parts.join(" · "), 0.0, egui::TextFormat::simple(egui::FontId::new(15.0, Weight::Regular.family()), th.muted));
                                if let Some(d) = item.task.due {
                                    let ink = if item.overdue { th.danger } else { th.muted };
                                    job.append(&format!(" · {}", relative_date(d, today)), 0.0,
                                        egui::TextFormat::simple(egui::FontId::new(15.0, Weight::SemiBold.family()), ink));
                                }
                                ui.add(egui::Label::new(job).wrap());
                                // first line of details, unless it only repeats the title (classeviva copies it)
                                if let Some(first) = item.task.details.trim().lines().next().filter(|l| l.trim() != item.task.title.trim()) {
                                    ui.label(w::text(first, 15.0, th.muted, Weight::Regular));
                                }
                            }).response;
                            let r = ui.interact(r.rect, ui.scope_id().with(("task-row", item.task.id)), egui::Sense::click());
                            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                if let Some(id) = item.task.id {
                                    self.dialog = TaskDialog::edit(s, id);
                                }
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(d) = &mut self.dialog {
            if let Outcome::Closed = d.ui(ui.ctx(), th, s) {
                self.dialog = None;
            }
        }
    }
}
