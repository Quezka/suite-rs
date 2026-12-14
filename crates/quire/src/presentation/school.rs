//! school: register account (connect, sync on a worker thread), overview tiles, grades by subject, homework & tests,
//! absences, noticeboard, lesson topics, books + report cards; per subject: trend + what do I need (= python `views/school.py` + `school_panels.py`)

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
    Books,
}

pub struct SchoolPage {
    tab: Tab,
    username: String,
    password: String,
    notice: Notice,
    syncing: Option<Receiver<AppResult<RegisterSnapshot>>>,
    open_subject: Option<String>,
    /// what do I need?: target average, number of tests
    target: f64,
    tests: u32,
    /// notice opened: (id, title, text | none while loading)
    reading: Option<(String, String, Option<String>)>,
    reading_rx: Option<Receiver<AppResult<String>>>,
    /// last sync's news + problems (= python "What's new" card)
    news: Vec<String>,
    failed_parts: bool,
    unread_only: bool,
    /// notice open in the dialog (its attachments)
    reading_notice: Option<crate::domain::register::Notice>,
    /// download running: (file name, bytes)
    download: Option<Receiver<(String, AppResult<Vec<u8>>)>>,
}

impl Default for SchoolPage {
    fn default() -> Self {
        Self { tab: Tab::Grades, username: String::new(), password: String::new(), notice: Notice::default(), syncing: None,
            open_subject: None, target: crate::domain::model::PASS_MARK, tests: 1, reading: None, reading_rx: None, news: Vec::new(), failed_parts: false, unread_only: false, reading_notice: None, download: None }
    }
}

fn mark(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.2}")).unwrap_or_else(|| "—".into())
}

impl SchoolPage {
    pub fn start_sync(&mut self, s: &Services) {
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
                    Ok(r) if !r.has_news() && r.problems.is_empty() => {
                        self.news.clear();
                        self.failed_parts = false;
                        self.notice.say(t("Nothing new since the last sync."));
                    }
                    Ok(r) => {
                        let kind = |k| super::task_dialog::KINDS.iter().find(|(x, _)| *x == k).map_or(String::new(), |(_, l)| t(l).to_lowercase());
                        let mut lines: Vec<String> = r.new_tasks.iter().map(|x| tf("New {kind}: {title}", &[("kind", &kind(x.kind)), ("title", &x.title)])).collect();
                        lines.extend(r.updated_tasks.iter().map(|x| tf("Changed: {title}", &[("title", &x.title)])));
                        lines.extend(r.new_grades.iter().map(|g| tf("New grade in {subject}: {mark}", &[("subject", &g.subject), ("mark", &g.display)])));
                        lines.extend(r.new_notices.iter().map(|n| tf("New notice: {title}", &[("title", n)])));
                        if r.new_absences > 0 {
                            lines.push(tf("New on your absences: {count}", &[("count", &r.new_absences.to_string())]));
                        }
                        lines.extend(r.problems.iter().map(|p| {
                            let (part, reason) = p.split_once(": ").unwrap_or((p.as_str(), ""));
                            tf("Couldn't sync {part}: {reason}", &[("part", &t(part).to_lowercase()), ("reason", &t(reason))])
                        }));
                        self.failed_parts = !r.problems.is_empty();
                        self.news = lines;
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
        super::common::header_row(ui, |ui| {
            let when = if self.syncing.is_some() { t("syncing…") } else if status.last_sync.is_some() && self.failed_parts {
                t("synced, but some parts failed (see What's new)")
            } else if let Some(at) = status.last_sync {
                let minutes = (chrono::Local::now().naive_local() - at).num_minutes();
                if minutes < 1 { t("synced just now") }
                else if minutes < 60 { tf("synced {minutes} ago", &[("minutes", &super::i18n::plural(minutes, "minute", None))]) }
                else { tf("synced {when}", &[("when", &relative_date(at.date(), s.planner.today()).to_lowercase())]) }
            } else { t("not synced yet") };
            let who = if status.student_name.is_empty() { status.username.clone() } else { status.student_name.clone() };
            let sub = if status.connected { format!("{} · {who} · {when}", status.register) }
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
                    .unwrap_or_else(|| "—".to_string()); // long words in tile value = justified letter gaps
                w::tile_row(ui, th, &[("school", mark(o.average), t("Average").as_str()), ("flag", next_test, t("Next test").as_str()),
                    ("checklist", o.homework_due_this_week.to_string(), t("Homework this week").as_str())]);
                if o.below_pass.is_empty() {
                    if o.grade_count > 0 {
                        ui.label(w::text(t("Every subject is at 6 or above"), 14.0, th.success, Weight::Medium));
                    }
                } else {
                    let names: Vec<String> = o.below_pass.iter().map(|g| format!("{} {}", g.subject, mark(g.average))).collect();
                    ui.horizontal_wrapped(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(22.0), egui::Sense::hover());
                        quezka_kit::icons::icon(&ui.painter_at(rect), rect, "warning", true, th.danger);
                        ui.label(w::text(format!("{}: {}", t("Below 6"), names.join(", ")), 15.0, th.danger, Weight::SemiBold));
                    });
                    ui.add_space(4.0);
                }
            }
            if !self.news.is_empty() {
                let mut close = false;
                w::card(ui, th, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(w::text(t("What's new"), 17.0, th.text, Weight::SemiBold));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = w::icon_button(ui, th, "x", th.muted);
                        });
                    });
                    for line in &self.news {
                        ui.label(w::text(line, 14.0, th.text, Weight::Regular));
                    }
                });
                if close {
                    self.news.clear();
                }
            }
            ui.add_space(8.0);
            let tabs = [(Tab::Grades, t("Grades")), (Tab::Agenda, t("Homework & tests")), (Tab::Absences, t("Absences")),
                        (Tab::Notices, t("Noticeboard")), (Tab::Lessons, t("Lesson topics")), (Tab::Books, t("Books & documents"))];
            // segmented only when it/ru names fit equal cells (else cut + shrunk)
            let cell = ui.available_width() / tabs.len() as f32;
            let fits = tabs.iter().all(|(_, n)| w::fit(ui, n, 15.0, 15.0, Weight::Medium, th.text, f32::INFINITY).size().x + 36.0 <= cell);
            if fits {
                // wide: one segmented bar (= health)
                let names: Vec<&str> = tabs.iter().map(|(_, n)| n.as_str()).collect();
                let at = tabs.iter().position(|(tab, _)| *tab == self.tab).unwrap_or(0);
                if let Some(i) = w::segmented(ui, th, &names, at) {
                    self.tab = tabs[i].0;
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    for (tab, name) in &tabs {
                        if w::filter_chip(ui, th, name, self.tab == *tab) {
                            self.tab = *tab;
                        }
                    }
                });
            }
            ui.add_space(6.0);
            match self.tab {
                Tab::Grades => self.grades(ui, th, s),
                Tab::Agenda => self.agenda(ui, th, s),
                Tab::Absences => self.absences(ui, th, s),
                Tab::Notices => { self.notices(ui, th, s); self.reading(ui, th, s); }
                Tab::Lessons => self.lessons(ui, th, s),
                Tab::Books => { self.poll_download(ui, s); self.books(ui, th, s); }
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
                    let points = s.school.trend(Some(&sg.subject), None).unwrap_or_default();
                    trend_chart(ui, th, &points);
                    self.needed(ui, th, s, &sg.subject);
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
        let notices: Vec<_> = s.school.notices().unwrap_or_default().into_iter().filter(|n| !self.unread_only || !n.read).collect();
        w::card(ui, th, |ui| {
            if w::filter_chip(ui, th, &t("Unread only"), self.unread_only) {
                self.unread_only = !self.unread_only;
            }
            if notices.is_empty() {
                ui.label(w::text(t("Nothing on the noticeboard."), 15.0, th.muted, Weight::Regular));
            }
            for n in notices.iter().take(40) {
                let mut detail = format!("{} · {}{}", n.published.format("%d/%m/%Y"), n.category, if n.read { String::new() } else { format!(" · {}", t("new")) });
                if !n.attachments.is_empty() {
                    detail = format!("{detail} · {}", super::i18n::plural(n.attachments.len() as i64, "attachment", None));
                }
                if w::list_row(ui, th, "bell", &n.title, &detail, true) {
                    // text from the register on a thread; read mark once it came
                    let (tx, rx) = channel();
                    let register = s.school_sync.register.clone();
                    let credentials = s.school_sync.login_for_phone();
                    let notice = n.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(SchoolSyncService::notice_text(&*register, credentials, &notice));
                    });
                    self.reading = Some((n.external_id.clone(), n.title.clone(), None));
                    self.reading_notice = Some(n.clone());
                    self.reading_rx = Some(rx);
                }
            }
        });
    }

    fn poll_download(&mut self, ui: &Ui, s: &Services) {
        let Some(rx) = &self.download else { return };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        if let Ok((name, r)) = rx.try_recv() {
            self.download = None;
            if let Err(e) = r.and_then(|data| s.opener.open_bytes(&data, &name)) {
                self.notice.fail(t(&e.to_string()));
            }
        }
    }

    fn reading(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        self.poll_download(ui, s);
        if let Some(rx) = &self.reading_rx {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            if let Ok(r) = rx.try_recv() {
                self.reading_rx = None;
                match r {
                    Ok(text) => {
                        if let Some((id, _, body)) = &mut self.reading {
                            let _ = s.school_sync.mark_notice_read(id);
                            *body = Some(text);
                        }
                    }
                    Err(e) => {
                        self.reading = None;
                        self.notice.fail(t(&e.to_string()));
                    }
                }
            }
        }
        let Some((_, title, body)) = &self.reading else { return };
        let mut close = false;
        let out = f::dialog(ui.ctx(), th, egui::Id::NULL.with("quire-notice"), title, |ui| {
            let attachments = self.reading_notice.as_ref().map(|n| n.attachments.clone()).unwrap_or_default();
            match body {
                Some(text) if text.trim().is_empty() => {
                    let empty = if attachments.is_empty() { t("This notice has no text.") } else { t("The notice is in the attachments.") };
                    ui.label(w::text(empty, 15.0, th.muted, Weight::Regular));
                }
                Some(text) => { ui.label(w::text(text.trim(), 15.0, th.text, Weight::Regular)); }
                None => { ui.label(w::text(t("Loading…"), 15.0, th.muted, Weight::Regular)); }
            }
            if !attachments.is_empty() {
                ui.add_space(6.0);
                ui.label(w::text(t("Attachments"), 14.0, th.muted, Weight::Medium));
                for a in &attachments {
                    let name = if a.file_name.is_empty() { tf("Attachment {number}", &[("number", &a.number.to_string())]) } else { a.file_name.clone() };
                    if w::list_row(ui, th, "file-text", &name, "", true) && self.download.is_none() {
                        if let Some(notice) = self.reading_notice.clone() {
                            let (tx, rx) = channel();
                            let register = s.school_sync.register.clone();
                            let credentials = s.school_sync.login_for_phone();
                            let (number, file) = (a.number, if a.file_name.is_empty() { format!("notice-{}.pdf", a.number) } else { a.file_name.clone() });
                            std::thread::spawn(move || {
                                let _ = tx.send((file, SchoolSyncService::notice_attachment(&*register, credentials, &notice, number)));
                            });
                            self.download = Some(rx);
                        }
                    }
                }
                if self.download.is_some() {
                    ui.label(w::text(t("Downloading…"), 13.0, th.muted, Weight::Regular));
                }
            }
            close = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some();
        });
        if close || out.dismissed {
            self.reading = None;
            self.reading_rx = None;
        }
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

    fn needed(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, subject: &str) {
        use crate::domain::register::{GRADE_MAX, GRADE_MIN};
        ui.add_space(6.0);
        ui.label(w::text(t("What do I need?"), 15.0, th.text, Weight::SemiBold));
        ui.horizontal_wrapped(|ui| {
            for v in [6.0, 7.0, 8.0, 9.0] {
                if w::filter_chip(ui, th, &format!("{v:.0}"), (self.target - v).abs() < 0.01) {
                    self.target = v;
                }
            }
            ui.add_space(12.0);
            for n in 1..=4u32 {
                let label = format!("{n} {}", if n == 1 { t("test") } else { t("tests") });
                if w::filter_chip(ui, th, &label, self.tests == n) {
                    self.tests = n;
                }
            }
        });
        let Ok(r) = s.school.needed(subject, self.target, self.tests, None) else { return };
        let target = format!("{:.2}", r.target);
        let (answer, detail) = if r.already_safe() {
            (t("You're safe"), tf("Even a {low} keeps your average at {target} or above.", &[("low", &format!("{GRADE_MIN:.0}")), ("target", &target)]))
        } else if !r.reachable() {
            (t("Not reachable yet"), tf("You'd need {mark} on each test: try over more tests.", &[("mark", &format!("{:.2}", r.mark))]))
        } else {
            let detail = if self.tests == 1 { tf("on the next test, to reach an average of {target}.", &[("target", &target)]) }
                else { tf("on each of the next {count} tests, to reach an average of {target}.", &[("count", &self.tests.to_string()), ("target", &target)]) };
            (format!("{:.2}", r.mark.clamp(GRADE_MIN, GRADE_MAX)), detail)
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(w::text(answer, 20.0, th.accent, Weight::Bold));
            ui.label(w::text(detail, 14.0, th.muted, Weight::Regular));
        });
        ui.add_space(6.0);
    }

    fn books(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        use crate::domain::register::DocumentKind;
        let books = s.school.books().unwrap_or_default();
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Textbooks"), 17.0, th.text, Weight::SemiBold));
            if books.is_empty() {
                ui.label(w::text(t("No textbook list yet."), 15.0, th.muted, Weight::Regular));
            }
            let to_buy: Vec<_> = books.iter().filter(|b| b.to_buy && !b.owned).collect();
            if !to_buy.is_empty() {
                let cost: f64 = to_buy.iter().filter_map(|b| b.price).sum();
                ui.label(w::text(tf("{books} to buy, {cost}", &[("books", &super::i18n::plural(to_buy.len() as i64, "book", None)),
                    ("cost", &super::format::money(cost))]), 14.0, th.danger, Weight::Medium));
            }
            let mut subject = "";
            for b in &books {
                if b.subject != subject {
                    subject = &b.subject;
                    ui.add_space(6.0);
                    ui.label(w::text(subject, 13.0, th.muted, Weight::SemiBold));
                }
                let mut status = if b.owned { t("Owned") } else if b.to_buy { t("To buy") } else { t("Recommended") };
                if b.new_adoption {
                    status = format!("{status} · {}", t("new"));
                }
                let title = if b.volume.is_empty() { b.title.clone() } else { format!("{} ({})", b.title, b.volume) };
                let price = b.price.map(|p| format!(" · {}", super::format::money(p))).unwrap_or_default();
                if w::list_row(ui, th, "book", &title, &format!("{status} · {} · {}{price}", b.author, b.isbn), false) {
                    ui.ctx().copy_text(b.isbn.clone()); // tap = copy isbn (python: double-click)
                    self.notice.say(format!("{}: {}", t("ISBN"), b.isbn));
                }
            }
        });
        let documents = s.school.documents().unwrap_or_default();
        if documents.is_empty() {
            return;
        }
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Report cards & documents"), 17.0, th.text, Weight::SemiBold));
            for d in &documents {
                let kind = if d.kind == DocumentKind::Report { t("Report card") } else { super::i18n::c("school", "Document") };
                let title = if d.title.is_empty() { t("Document") } else { d.title.clone() };
                if w::list_row(ui, th, "file-text", &title, &kind, true) {
                    if !d.link.is_empty() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&d.link)); // report cards: a web page
                    } else if self.download.is_none() {
                        let (tx, rx) = channel();
                        let register = s.school_sync.register.clone();
                        let credentials = s.school_sync.login_for_phone();
                        let (doc, file) = (d.clone(), format!("{}.pdf", title));
                        std::thread::spawn(move || {
                            let _ = tx.send((file, SchoolSyncService::document_file(&*register, credentials, &doc)));
                        });
                        self.download = Some(rx);
                        self.notice.say(t("Downloading…"));
                    }
                }
            }
        });
    }
}

/// average over time, scale 1..10, pass line at 6 (= python grade trend chart, simplified)
fn trend_chart(ui: &mut Ui, th: &Tokens, points: &[(chrono::NaiveDate, f64)]) {
    if points.len() < 2 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(520.0), 90.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let first = points[0].0;
    let span = (points[points.len() - 1].0 - first).num_days().max(1) as f32;
    let at = |d: chrono::NaiveDate, v: f64| egui::pos2(rect.left() + rect.width() * (d - first).num_days() as f32 / span,
        rect.bottom() - rect.height() * ((v as f32 - 1.0) / 9.0).clamp(0.0, 1.0));
    let pass = at(first, crate::domain::model::PASS_MARK).y;
    p.line_segment([egui::pos2(rect.left(), pass), egui::pos2(rect.right(), pass)], egui::Stroke::new(1.0, th.danger.gamma_multiply(0.5)));
    let line: Vec<egui::Pos2> = points.iter().map(|(d, v)| at(*d, *v)).collect();
    p.add(egui::Shape::line(line.clone(), egui::Stroke::new(2.5, th.accent)));
    for q in line {
        p.circle_filled(q, 3.5, th.accent);
    }
}
