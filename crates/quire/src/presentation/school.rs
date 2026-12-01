//! school: register account (connect, sync on a worker thread), overview tiles, grades by subject, homework & tests,
//! absences, noticeboard, lesson topics (= python `views/school.py` + `school_panels.py`)

use std::sync::mpsc::{channel, Receiver};

use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::format::relative_date;
use super::i18n::{t, tf};
use crate::application::errors::AppResult;
use crate::application::ports::RegisterSnapshot;
use crate::application::school::SchoolSyncService;
use crate::application::services::Services;
use crate::domain::register::AbsenceKind;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Grades,
    Agenda,
    Absences,
    Notices,
    Lessons,
}

pub struct SchoolPage {
    tab: Tab,
    username: String,
    password: String,
    notice: Notice,
    syncing: Option<Receiver<AppResult<RegisterSnapshot>>>,
    open_subject: Option<String>,
}

impl Default for SchoolPage {
    fn default() -> Self {
        Self { tab: Tab::Grades, username: String::new(), password: String::new(), notice: Notice::default(), syncing: None,
            open_subject: None }
    }
}

fn mark(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into())
}

impl SchoolPage {
    fn start_sync(&mut self, s: &Services) {
        if self.syncing.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let register = s.school_sync.register.clone();
        let credentials = s.school_sync.login_for_phone();
        let today = s.planner.today();
        std::thread::spawn(move || {
            let _ = tx.send(SchoolSyncService::fetch(&*register, credentials, today)); // network off the ui thread
        });
        self.syncing = Some(rx);
        self.notice.say(t("Loading…"));
    }

    fn poll_sync(&mut self, ui: &Ui, s: &Services) {
        let Some(rx) = &self.syncing else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.syncing = None;
                match result.and_then(|snap| s.school_sync.apply(&snap)) {
                    Ok(r) if r.first_sync => self.notice.say(tf("Imported {assignments}, {grades} and {lessons}.", &[
                        ("assignments", &r.new_tasks.len().to_string()), ("grades", &r.new_grades.len().to_string()),
                        ("lessons", &r.lessons.to_string())])),
                    Ok(r) if !r.has_news() => self.notice.say(t("Nothing new since the last sync.")),
                    Ok(r) => {
                        let mut lines: Vec<String> = r.new_grades.iter().map(|g| tf("New grade in {subject}: {mark}",
                            &[("subject", &g.subject), ("mark", &g.display)])).collect();
                        lines.extend(r.new_notices.iter().map(|n| tf("New notice: {title}", &[("title", n)])));
                        if r.new_absences > 0 {
                            lines.push(tf("New on your absences: {count}", &[("count", &r.new_absences.to_string())]));
                        }
                        lines.extend(r.new_tasks.iter().map(|x| x.title.clone()));
                        self.notice.say(lines.join(" · "));
                    }
                    Err(e) => self.notice.fail(t(&e.to_string())),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(250)),
            Err(_) => self.syncing = None,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        self.poll_sync(ui, s);
        let status = s.school_sync.status();
        ui.horizontal(|ui| {
            let sub = if status.connected { format!("{} · {}", status.register, status.student_name) }
                else { tf("Not connected to {register}", &[("register", &status.register)]) };
            ui.vertical(|ui| page_title(ui, th, &t("School"), &sub));
            if status.connected {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if self.syncing.is_some() { t("Loading…") } else { t("Sync") };
                    if f::inline_button(ui, th, &label, Kind::Filled) {
                        self.start_sync(s);
                    }
                    if f::inline_button(ui, th, &t("Disconnect account"), Kind::Text) {
                        if let Err(e) = s.school_sync.disconnect() { self.notice.fail(t(&e.to_string())) }
                    }
                });
            }
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        if !status.connected {
            self.connect(ui, th, s, &status.register);
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Ok(o) = s.school.overview(None) {
                let next_test = o.next_test.as_ref().map(|x| format!("{} · {}", x.task.due.map(|d| relative_date(d, s.planner.today())).unwrap_or_default(), x.task.title))
                    .unwrap_or_else(|| t("No tests on the agenda"));
                w::tile_row(ui, th, &[("school", mark(o.average), t("AVERAGE").as_str()), ("flag", next_test, t("NEXT TEST").as_str()),
                    ("checklist", o.homework_due_this_week.to_string(), t("HOMEWORK THIS WEEK").as_str())]);
                if o.below_pass.is_empty() {
                    if o.grade_count > 0 {
                        ui.label(w::text(t("Every subject is at 6 or above"), 14.0, th.success, Weight::Medium));
                    }
                } else {
                    let names: Vec<String> = o.below_pass.iter().map(|g| format!("{} {}", g.subject, mark(g.average))).collect();
                    ui.label(w::text(format!("{}: {}", t("BELOW 6"), names.join(", ")), 14.0, th.danger, Weight::Medium));
                }
            }
            ui.add_space(8.0);
            let tabs = [(Tab::Grades, t("Grade")), (Tab::Agenda, t("Homework & tests")), (Tab::Absences, t("Absences")),
                        (Tab::Notices, t("Noticeboard")), (Tab::Lessons, t("Lesson topics"))];
            ui.horizontal_wrapped(|ui| {
                for (tab, name) in &tabs {
                    if w::filter_chip(ui, th, name, self.tab == *tab) {
                        self.tab = *tab;
                    }
                }
            });
            ui.add_space(6.0);
            match self.tab {
                Tab::Grades => self.grades(ui, th, s),
                Tab::Agenda => self.agenda(ui, th, s),
                Tab::Absences => self.absences(ui, th, s),
                Tab::Notices => self.notices(ui, th, s),
                Tab::Lessons => self.lessons(ui, th, s),
            }
        });
    }

    fn connect(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, register: &str) {
        ui.allocate_ui(egui::Vec2::new(520.0_f32.min(ui.available_width()), ui.available_height()), |ui| {
            w::card(ui, th, |ui| {
                ui.label(w::text(tf("Connect {name}", &[("name", register)]), 20.0, th.text, Weight::Bold));
                f::field(ui, th, &t("Account"), &mut self.username, &t("e.g. S1234567X or email"));
                ui.add(egui::TextEdit::singleline(&mut self.password).password(true).hint_text(t("Password"))
                    .desired_width(f32::INFINITY).min_size(egui::Vec2::new(0.0, 40.0)));
                if f::inline_button(ui, th, &t("Connect"), Kind::Filled) {
                    if self.username.trim().is_empty() || self.password.is_empty() {
                        self.notice.fail(t("Enter your username and password."));
                    } else {
                        match s.school_sync.connect(&self.username, &self.password) {
                            Ok(_) => {
                                self.password.clear();
                                self.start_sync(s);
                            }
                            Err(e) => self.notice.fail(t(&e.to_string())),
                        }
                    }
                }
            });
        });
    }

    fn grades(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let subjects = s.school.grades_by_subject(None).unwrap_or_default();
        w::card(ui, th, |ui| {
            if subjects.is_empty() {
                ui.label(w::text(t("No grades yet. They'll appear here after a sync."), 15.0, th.muted, Weight::Regular));
            }
            for sg in &subjects {
                let open = self.open_subject.as_deref() == Some(sg.subject.as_str());
                let ink = if sg.average.is_some_and(|a| a < 6.0) { th.danger } else { th.text };
                let latest: Vec<String> = sg.grades.iter().take(6).map(|g| g.display.clone()).collect();
                if w::list_row(ui, th, "school", &format!("{}  ·  {}", sg.subject, mark(sg.average)), &latest.join("  "), true) {
                    self.open_subject = if open { None } else { Some(sg.subject.clone()) };
                }
                let _ = ink;
                if open {
                    for g in &sg.grades {
                        let mut line = format!("{} · {} · {}", g.day.format("%d/%m"), g.display, g.component);
                        if g.cancelled {
                            line = format!("{line} {}", t("(cancelled)"));
                        }
                        if !g.notes.is_empty() {
                            line = format!("{line} — {}", g.notes);
                        }
                        ui.label(w::text(line, 14.0, th.muted, Weight::Regular));
                    }
                }
            }
        });
    }

    fn agenda(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let today = s.planner.today();
        let items = s.school.agenda(false, 30, 0).unwrap_or_default();
        w::card(ui, th, |ui| {
            if items.is_empty() {
                ui.label(w::text(t("No homework or tests on the agenda"), 15.0, th.muted, Weight::Regular));
            }
            for i in &items {
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, i.task.done) {
                        if let Some(id) = i.task.id {
                            if let Err(e) = s.tasks.set_done(id, !i.task.done) { self.notice.fail(t(&e.to_string())) }
                        }
                    }
                    let when = i.task.due.map(|d| relative_date(d, today)).unwrap_or_default();
                    let course = i.course.as_ref().map(|c| c.name.clone()).unwrap_or_default();
                    ui.vertical(|ui| {
                        ui.label(w::text(&i.task.title, 15.0, if i.overdue { th.danger } else { th.text }, Weight::Medium));
                        ui.label(w::text(format!("{when} · {course}"), 13.0, th.muted, Weight::Regular));
                    });
                });
            }
        });
    }

    fn absences(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let Ok(a) = s.school.absence_summary() else { return };
        w::tile_row(ui, th, &[("calendar", a.absent_days.to_string(), t("DAYS ABSENT").as_str()), ("timer", a.late_entries.to_string(), t("LATE ENTRIES").as_str()),
            ("skip", a.early_exits.to_string(), t("EARLY EXITS").as_str()), ("alert", a.hours_missed.to_string(), t("HOURS MISSED").as_str())]);
        if a.unjustified > 0 {
            ui.label(w::text(tf("{count} not justified", &[("count", &a.unjustified.to_string())]), 14.0, th.danger, Weight::Medium));
        }
        if a.school_hours == 0 {
            ui.label(w::text(t("add your timetable to see the limit"), 13.0, th.muted, Weight::Regular));
        }
        w::card(ui, th, |ui| {
            if a.items.is_empty() {
                ui.label(w::text(t("No absences this year."), 15.0, th.muted, Weight::Regular));
            }
            for (abs, hours) in &a.items {
                let hour = abs.hour.map(|h| h.to_string());
                let what = match (abs.kind, &hour) {
                    (AbsenceKind::Absent, _) => t("Absent"),
                    (AbsenceKind::ShortLate, _) => t("A few minutes late"),
                    (AbsenceKind::Late, Some(h)) => tf("Late entry, hour {hour}", &[("hour", h)]),
                    (AbsenceKind::Late, None) => t("Late entry, hour not recorded"),
                    (AbsenceKind::EarlyExit, Some(h)) => tf("Left early, hour {hour}", &[("hour", h)]),
                    (AbsenceKind::EarlyExit, None) => t("Left early, hour not recorded"),
                };
                let justified = if abs.justified { t("justified") } else { t("not justified") };
                ui.label(w::text(format!("{} · {what} · {justified} · {hours} h", abs.day.format("%d/%m")), 14.0,
                    if abs.justified { th.text } else { th.danger }, Weight::Medium));
            }
        });
    }

    fn notices(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let notices = s.school.notices().unwrap_or_default();
        w::card(ui, th, |ui| {
            if notices.is_empty() {
                ui.label(w::text(t("Nothing on the noticeboard."), 15.0, th.muted, Weight::Regular));
            }
            for n in notices.iter().take(40) {
                let detail = format!("{} · {}{}", n.published.format("%d/%m/%Y"), n.category, if n.read { String::new() } else { format!(" · {}", t("new")) });
                if w::list_row(ui, th, "bell", &n.title, &detail, false) && !n.read {
                    if let Err(e) = s.school_sync.mark_notice_read(&n.external_id) { self.notice.fail(t(&e.to_string())) }
                }
            }
        });
    }

    fn lessons(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let lessons = s.school.recent_lessons(14).unwrap_or_default();
        w::card(ui, th, |ui| {
            if lessons.is_empty() {
                ui.label(w::text(t("No lessons in the last two weeks"), 15.0, th.muted, Weight::Regular));
            }
            for l in &lessons {
                let topic = if l.topic.trim().is_empty() { t("(no topic recorded)") } else { l.topic.clone() };
                ui.label(w::text(format!("{} · {} · {}", l.day.format("%d/%m"), l.subject, tf("hour {number}", &[("number", &l.hour.to_string())])),
                    13.0, th.muted, Weight::Medium));
                ui.label(w::text(topic, 15.0, th.text, Weight::Regular));
                ui.add_space(4.0);
            }
        });
    }
}
