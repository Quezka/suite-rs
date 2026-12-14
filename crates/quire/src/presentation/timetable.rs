//! timetable editors (= python `dialogs.CoursesDialog`, `RoutineDialog`, `JobsDialog`, `ShiftDialog`):
//! courses + weekly class times, routines (a moment or a length), jobs (name, colour, pay), one-off shifts

use chrono::{Datelike, NaiveDate};
use egui::{CornerRadius, Sense, Stroke, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::event_dialog::Outcome;
use super::i18n::{t, tf};
use crate::application::planner::RoutineInput;
use crate::application::services::Services;
use crate::application::timetable::{CourseInput, SlotInput};
use crate::application::work::ShiftInput;
use crate::domain::model::{Job, COURSE_COLORS};

fn weekday_label(i: u8) -> String {
    super::i18n::names().weekdays_short[i as usize % 7].to_string()
}

fn colour_row(ui: &mut Ui, th: &Tokens, colour: &mut String) {
    ui.horizontal_wrapped(|ui| {
        for c in COURSE_COLORS.iter().copied() {
            let fill = f::hex_color(c).unwrap_or(th.accent);
            let (rect, r) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
            ui.painter().rect_filled(rect.shrink(3.0), CornerRadius::same(14), fill);
            if colour.eq_ignore_ascii_case(c) {
                ui.painter().rect_stroke(rect, CornerRadius::same(16), Stroke::new(2.5, th.text), egui::StrokeKind::Inside);
            }
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *colour = c.to_string();
            }
        }
    });
}

pub fn day_button(ui: &mut Ui, th: &Tokens, day: &mut NaiveDate, picking: &mut bool, today: NaiveDate, id: &str) {
    let label = format!("{} {} {}", super::i18n::weekday_short(*day), day.day(), super::i18n::month_short(*day));
    if f::inline_button(ui, th, &label, Kind::Tonal) {
        *picking = !*picking;
    }
    if *picking {
        let weekdays = super::i18n::names().weekdays_short.map(String::from);
        if f::date_picker(ui, th, ui.scope_id().with(id), day, today, &|m| super::i18n::month_name(m).to_string(), &weekdays) {
            *picking = false;
        }
    }
}

/// 7 equal day cells in one row <- wrapped chips left "Sun" alone on 2nd row
fn day_toggles(ui: &mut Ui, th: &Tokens, days: &mut Vec<u8>) {
    let gap = 6.0;
    let cell = ((ui.available_width() - gap * 6.0) / 7.0).max(30.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for d in 0..7u8 {
            let on = days.contains(&d);
            let (rect, r) = ui.allocate_exact_size(egui::vec2(cell, quezka_kit::widgets::TOUCH), egui::Sense::click());
            let p = ui.painter_at(rect);
            let round = egui::CornerRadius::same(12);
            if on {
                p.rect_filled(rect, round, th.accent_soft);
            } else {
                p.rect_stroke(rect.shrink(0.5), round, egui::Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
            }
            if r.hovered() {
                p.rect_filled(rect, round, th.hover);
            }
            let ink = if on { th.on_accent_soft } else { th.text };
            let g = w::fit(ui, &weekday_label(d), 15.0, 11.0, Weight::SemiBold, ink, cell - 6.0);
            p.galley(rect.center() - g.size() / 2.0, g, ink);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                if on { days.retain(|x| *x != d) } else { days.push(d) }
            }
        }
    });
    ui.add_space(8.0);
}

/// Save / Cancel (+ Delete when editing) -> 0 delete, 1 cancel, 2 save
fn buttons(ui: &mut Ui, th: &Tokens, editing: bool) -> Option<usize> {
    let mut b = vec![(t("Cancel"), Kind::Text), (t("Save"), Kind::Filled)];
    if editing {
        b.insert(0, (t("Delete"), Kind::Text));
    }
    let refs: Vec<(&str, Kind)> = b.iter().map(|(l, k)| (l.as_str(), *k)).collect();
    f::dialog_buttons(ui, th, &refs).map(|i| if editing { i } else { i + 1 })
}

// ---- courses -------------------------------------------------------------------------------------------------------

pub struct CoursesDialog {
    chosen: Option<i64>,
    input: CourseInput,
    error: String,
}

impl CoursesDialog {
    pub fn open(s: &Services, course: Option<i64>) -> Self {
        let mut d = Self { chosen: None, input: blank_course(), error: String::new() };
        let first = course.or_else(|| s.timetable.courses().ok().and_then(|c| c.first().and_then(|c| c.id)));
        if let Some(id) = first {
            d.pick(s, id);
        }
        d
    }

    fn pick(&mut self, s: &Services, id: i64) {
        if let Ok(c) = s.timetable.course(id) {
            self.chosen = Some(id);
            self.input = CourseInput { name: c.name, teacher: c.teacher, room: c.room, color: c.color,
                slots: c.slots.iter().map(|x| SlotInput { weekday: x.weekday, start: x.time.start, end: x.time.end, room: x.room.clone() }).collect() };
            self.error.clear();
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        let courses = s.timetable.courses().unwrap_or_default();
        let mut action = None;
        let mut pick = None;
        let editing = self.chosen.is_some();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::NULL.with("quire-courses"), &t("Courses & class times")).show_with_footer(ctx, th, |ui| {
            ui.horizontal_wrapped(|ui| {
                for c in &courses {
                    if w::filter_chip(ui, th, &c.name, self.chosen == c.id) {
                        pick = c.id;
                    }
                }
                if w::filter_chip(ui, th, &t("New course"), self.chosen.is_none()) {
                    self.chosen = None;
                    self.input = blank_course();
                }
            });
            ui.add_space(8.0);
            f::field(ui, th, &t("Name"), &mut self.input.name, &t("e.g. Mathematics"));
            f::field(ui, th, &t("Teacher"), &mut self.input.teacher, "");
            f::field(ui, th, &t("Room"), &mut self.input.room, "");
            ui.label(w::text(t("Colour"), 15.0, th.muted, Weight::Medium));
            colour_row(ui, th, &mut self.input.color);
            ui.add_space(6.0);
            ui.label(w::text(t("Class times"), 16.0, th.text, Weight::SemiBold));
            let mut remove = None;
            for (i, slot) in self.input.slots.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    for d in 0..7u8 {
                        if w::filter_chip(ui, th, &weekday_label(d), slot.weekday == d) {
                            slot.weekday = d;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if f::time_picker(ui, th, &mut slot.start, 5) && slot.end <= slot.start {
                        slot.end = (slot.start + 60).min(24 * 60 - 1);
                    }
                    ui.label(w::text(t("to"), 15.0, th.muted, Weight::Medium));
                    f::time_picker(ui, th, &mut slot.end, 5);
                    if w::icon_button(ui, th, "trash", th.danger) {
                        remove = Some(i);
                    }
                });
                ui.add_space(4.0);
            }
            if let Some(i) = remove {
                self.input.slots.remove(i);
            }
            if f::inline_button(ui, th, &t("Add a class time"), Kind::Tonal) {
                let last = self.input.slots.last().map(|x| (x.weekday, x.start, x.end));
                let (d, a, b) = last.map(|(d, a, b)| ((d + 1) % 7, a, b)).unwrap_or((0, 8 * 60, 9 * 60));
                self.input.slots.push(SlotInput { weekday: d, start: a, end: b, room: String::new() });
            }
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            action = buttons(ui, th, editing);
        });
        if let Some(id) = pick {
            self.pick(s, id);
        }
        match action {
            Some(0) => {
                if let Some(id) = self.chosen {
                    let _ = s.timetable.delete_course(id);
                }
                self.chosen = None;
                self.input = blank_course();
            }
            Some(1) => return Outcome::Closed,
            Some(_) => match s.timetable.save_course(self.chosen, &self.input) {
                Ok(id) => self.pick(s, id),
                Err(e) => self.error = t(&e.to_string()),
            },
            None => {}
        }
        if out.dismissed { Outcome::Closed } else { Outcome::Open }
    }
}

fn blank_course() -> CourseInput {
    CourseInput { name: String::new(), teacher: String::new(), room: String::new(), color: COURSE_COLORS[0].to_string(), slots: vec![] }
}

// ---- routines ------------------------------------------------------------------------------------------------------

pub struct RoutineDialog {
    id: Option<i64>,
    input: RoutineInput,
    error: String,
}

impl RoutineDialog {
    pub fn new_at(minute: i32) -> Self {
        Self { id: None, input: RoutineInput { title: String::new(), minute, minutes: 0, weekdays: (0..7).collect(), color: "#f5a524".into() },
            error: String::new() }
    }

    pub fn edit(s: &Services, id: i64) -> Option<Self> {
        let r = s.planner.routines().ok()?.into_iter().find(|r| r.id == Some(id))?;
        Some(Self { id: Some(id), input: RoutineInput { title: r.title, minute: r.minute, minutes: r.minutes, weekdays: r.weekdays, color: r.color },
            error: String::new() })
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        let heading = if self.id.is_some() { t("Edit routine") } else { t("New routine") };
        let mut action = None;
        let editing = self.id.is_some();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::NULL.with("quire-routine"), &heading).show_with_footer(ctx, th, |ui| {
            f::field(ui, th, &t("Title"), &mut self.input.title, &t("e.g. Wake up"));
            ui.horizontal(|ui| {
                ui.label(w::text(t("Time"), 15.0, th.muted, Weight::Medium));
                f::time_picker(ui, th, &mut self.input.minute, 5);
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Lasts"), 15.0, th.muted, Weight::Medium));
                if w::icon_button(ui, th, "minus", th.text) {
                    self.input.minutes = (self.input.minutes - 5).max(0);
                }
                let text = if self.input.minutes == 0 { t("a moment") } else { super::format::fmt_duration(self.input.minutes) };
                ui.label(w::text(text, 16.0, th.text, Weight::SemiBold));
                if w::icon_button(ui, th, "plus", th.text) {
                    self.input.minutes = (self.input.minutes + 5).min(12 * 60);
                }
            });
            ui.label(w::text(t("Days"), 15.0, th.muted, Weight::Medium));
            day_toggles(ui, th, &mut self.input.weekdays);
            ui.label(w::text(t("Colour"), 15.0, th.muted, Weight::Medium));
            colour_row(ui, th, &mut self.input.color);
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            action = buttons(ui, th, editing);
        });
        match action {
            Some(0) => {
                if let Some(id) = self.id {
                    let _ = s.planner.delete_routine(id);
                }
                return Outcome::Closed;
            }
            Some(1) => return Outcome::Closed,
            Some(_) => match s.planner.save_routine(self.id, &self.input) {
                Ok(_) => return Outcome::Closed,
                Err(e) => self.error = t(&e.to_string()),
            },
            None => {}
        }
        if out.dismissed { Outcome::Closed } else { Outcome::Open }
    }
}

// ---- jobs ----------------------------------------------------------------------------------------------------------

pub struct JobsDialog {
    chosen: Option<i64>,
    job: Job,
    rate: String,
    error: String,
}

impl JobsDialog {
    pub fn open(s: &Services, job: Option<i64>) -> Self {
        let mut d = Self { chosen: None, job: Job::named(""), rate: String::new(), error: String::new() };
        let first = job.or_else(|| s.work.jobs().ok().and_then(|j| j.first().and_then(|j| j.id)));
        if let Some(id) = first {
            d.pick(s, id);
        }
        d
    }

    fn pick(&mut self, s: &Services, id: i64) {
        if let Ok(j) = s.work.job(id) {
            self.rate = j.hourly_rate.map(|r| format!("{r:.2}")).unwrap_or_default();
            self.chosen = Some(id);
            self.job = j;
            self.error.clear();
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        let jobs = s.work.jobs().unwrap_or_default();
        let mut action = None;
        let mut pick = None;
        let editing = self.chosen.is_some();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::NULL.with("quire-jobs"), &t("Jobs & work schedule")).show_with_footer(ctx, th, |ui| {
            ui.horizontal_wrapped(|ui| {
                for j in &jobs {
                    if w::filter_chip(ui, th, &j.name, self.chosen == j.id) {
                        pick = j.id;
                    }
                }
                if w::filter_chip(ui, th, &t("New job"), self.chosen.is_none()) {
                    self.chosen = None;
                    self.job = Job::named("");
                    self.rate.clear();
                }
            });
            ui.add_space(8.0);
            f::field(ui, th, &t("Name"), &mut self.job.name, &t("e.g. Pizzeria"));
            f::field(ui, th, &t("Hourly pay"), &mut self.rate, "0.00");
            ui.label(w::text(t("Colour"), 15.0, th.muted, Weight::Medium));
            colour_row(ui, th, &mut self.job.color);
            ui.label(w::text(t("Weekly schedule, contract and taxes are on the Work page."), 15.0, th.muted, Weight::Regular));
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            action = buttons(ui, th, editing);
        });
        if let Some(id) = pick {
            self.pick(s, id);
        }
        match action {
            Some(0) => {
                if let Some(id) = self.chosen {
                    let _ = s.work.delete_job(id);
                }
                self.chosen = None;
                self.job = Job::named("");
            }
            Some(1) => return Outcome::Closed,
            Some(_) => {
                self.job.hourly_rate = self.rate.trim().replace(',', ".").parse().ok();
                match s.work.save_job(self.chosen, &self.job, None) {
                    Ok(id) => self.pick(s, id),
                    Err(e) => self.error = t(&e.to_string()),
                }
            }
            None => {}
        }
        if out.dismissed { Outcome::Closed } else { Outcome::Open }
    }
}

// ---- one-off shifts ------------------------------------------------------------------------------------------------

pub struct ShiftDialog {
    id: Option<i64>,
    /// one week's weekly shift changed: (job, day, start) it stands in for
    replaces: Option<(i64, NaiveDate, i32)>,
    input: ShiftInput,
    picking: bool,
    error: String,
}

impl ShiftDialog {
    pub fn new_at(s: &Services, day: NaiveDate, start: i32) -> Option<Self> {
        let job = s.work.jobs().ok()?.into_iter().find_map(|j| j.id)?;
        Some(Self { id: None, input: ShiftInput { job_id: job, day, start, end: (start + 4 * 60).min(24 * 60 - 1), break_minutes: 0,
            notes: String::new() }, picking: false, error: String::new(), replaces: None })
    }

    /// change just this week's occurrence of a weekly shift (= python `weekly_shift_menu` change)
    pub fn replacing(s: &Services, job_id: i64, day: NaiveDate, start: i32) -> Option<Self> {
        let job = s.work.job(job_id).ok()?;
        let p = job.schedule.iter().find(|p| u32::from(p.weekday) == day.weekday().num_days_from_monday() && p.start == start)?;
        Some(Self { id: None, input: ShiftInput { job_id, day, start, end: (start + p.duration) % (24 * 60), break_minutes: p.break_minutes,
            notes: String::new() }, picking: false, error: String::new(), replaces: Some((job_id, day, start)) })
    }

    pub fn edit(s: &Services, id: i64) -> Option<Self> {
        let x = s.work.shift(id).ok()?;
        let end = x.start + x.duration;
        Some(Self { id: Some(id), input: ShiftInput { job_id: x.job_id, day: x.day, start: x.start, end: end.min(24 * 60 - 1),
            break_minutes: x.break_minutes, notes: x.notes }, picking: false, error: String::new(), replaces: None })
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        let heading = if self.id.is_some() { t("Edit shift") } else { t("New shift") };
        let jobs = s.work.jobs().unwrap_or_default();
        let today = s.planner.today();
        let mut action = None;
        let editing = self.id.is_some();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::NULL.with("quire-shift"), &heading).show_with_footer(ctx, th, |ui| {
            ui.horizontal_wrapped(|ui| {
                for j in &jobs {
                    if w::filter_chip(ui, th, &j.name, Some(self.input.job_id) == j.id) {
                        if let Some(id) = j.id {
                            self.input.job_id = id;
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Date"), 15.0, th.muted, Weight::Medium));
                day_button(ui, th, &mut self.input.day, &mut self.picking, today, "shift-day");
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Time"), 15.0, th.muted, Weight::Medium));
                f::time_picker(ui, th, &mut self.input.start, 15);
                ui.label(w::text(t("to"), 15.0, th.muted, Weight::Medium));
                f::time_picker(ui, th, &mut self.input.end, 15);
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Break"), 15.0, th.muted, Weight::Medium));
                if w::icon_button(ui, th, "minus", th.text) {
                    self.input.break_minutes = (self.input.break_minutes - 5).max(0);
                }
                ui.label(w::text(super::format::fmt_duration(self.input.break_minutes), 16.0, th.text, Weight::SemiBold));
                if w::icon_button(ui, th, "plus", th.text) {
                    self.input.break_minutes = (self.input.break_minutes + 5).min(4 * 60);
                }
            });
            f::area(ui, th, &t("Notes"), &mut self.input.notes, "", 2);
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            action = buttons(ui, th, editing);
        });
        match action {
            Some(0) => {
                if let Some(id) = self.id {
                    let _ = s.work.delete_shift(id);
                }
                return Outcome::Closed;
            }
            Some(1) => return Outcome::Closed,
            Some(_) => match s.work.save_shift(self.id, &self.input, 0, self.replaces) {
                Ok(_) => return Outcome::Closed,
                Err(e) => self.error = t(&e.to_string()),
            },
            None => {}
        }
        if out.dismissed { Outcome::Closed } else { Outcome::Open }
    }
}

// ---- menus for one class | one week of a weekly shift (= python `class_menu`, `weekly_shift_menu`) ----

pub enum ItemMenu {
    Class { course_id: i64, day: NaiveDate },
    WeeklyShift { job_id: i64, day: NaiveDate, start: i32, name: String },
}

pub enum MenuPick {
    None,
    Close,
    Note(i64),
    Then(super::week::Open),
}

impl ItemMenu {
    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services, title: &str) -> MenuPick {
        let mut pick = None;
        let options: Vec<String> = match self {
            ItemMenu::Class { .. } => vec![t("Open class notes"), t("Add homework…"), t("Edit course…")],
            ItemMenu::WeeklyShift { name, .. } => vec![t("Change just this week…"), t("Skip this week"),
                tf("Edit {name}'s weekly schedule…", &[("name", name)])],
        };
        let out = f::dialog(ctx, th, egui::Id::NULL.with("quire-item-menu"), title, |ui| {
            for (i, o) in options.iter().enumerate() {
                if w::list_row(ui, th, ["notes", "plus", "edit"][i], o, "", true) {
                    pick = Some(i);
                }
            }
        });
        let open = |o: Option<super::week::Open>| o.map_or(MenuPick::Close, MenuPick::Then);
        match (self, pick) {
            (ItemMenu::Class { course_id, day }, Some(0)) => match s.notes.class_note(*course_id, *day) {
                Ok(n) => n.id.map_or(MenuPick::Close, MenuPick::Note),
                Err(_) => MenuPick::Close,
            },
            (ItemMenu::Class { course_id, day }, Some(1)) => {
                let due = s.timetable.next_meeting(*course_id, *day).ok().flatten().unwrap_or(*day);
                let mut d = super::task_dialog::TaskDialog::new(due, Some(*course_id));
                d.homework();
                MenuPick::Then(super::week::Open::Task(d))
            }
            (ItemMenu::Class { course_id, .. }, Some(_)) => MenuPick::Then(super::week::Open::Courses(CoursesDialog::open(s, Some(*course_id)))),
            (ItemMenu::WeeklyShift { job_id, day, start, .. }, Some(0)) => open(ShiftDialog::replacing(s, *job_id, *day, *start).map(super::week::Open::Shift)),
            (ItemMenu::WeeklyShift { job_id, day, start, .. }, Some(1)) => {
                let _ = s.work.skip_occurrence(*job_id, *day, *start);
                MenuPick::Close
            }
            (ItemMenu::WeeklyShift { job_id, .. }, Some(_)) => MenuPick::Then(super::week::Open::Jobs(JobsDialog::open(s, Some(*job_id)))),
            (_, None) if out.dismissed => MenuPick::Close,
            (_, None) => MenuPick::None,
        }
    }
}
