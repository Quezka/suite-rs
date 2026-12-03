//! week: monday..sunday time grid (classes, events, shifts, routines) + all-day strip (= python `views/week.py`)
//! click an event -> edit; empty slot -> new event there; arrows / This week move it

use chrono::{Datelike, Duration, NaiveDate, Timelike};
use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::event_dialog::{EventDialog, Outcome};
use super::timetable::{CoursesDialog, JobsDialog, RoutineDialog, ShiftDialog};
use super::i18n::{month_name, month_short, t, weekday_short};
use super::time_grid::{morning_offset, time_grid, Hit};
use crate::application::planner::{AgendaItem, ItemKind};
use crate::application::services::Services;

pub fn monday_of(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}

/// the one editor open over the week
pub enum Open {
    Event(EventDialog),
    Courses(CoursesDialog),
    Routine(RoutineDialog),
    Jobs(JobsDialog),
    Shift(ShiftDialog),
    Task(super::task_dialog::TaskDialog),
    /// class | weekly shift: what to do with it
    Menu(super::timetable::ItemMenu, String),
}

impl Open {
    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        match self {
            Open::Event(d) => d.ui(ctx, th, s),
            Open::Courses(d) => d.ui(ctx, th, s),
            Open::Routine(d) => d.ui(ctx, th, s),
            Open::Jobs(d) => d.ui(ctx, th, s),
            Open::Shift(d) => d.ui(ctx, th, s),
            Open::Task(d) => d.ui(ctx, th, s),
            Open::Menu(m, title) => match m.ui(ctx, th, s, title) {
                super::timetable::MenuPick::None => Outcome::Open,
                super::timetable::MenuPick::Close => Outcome::Closed,
                super::timetable::MenuPick::Note(id) => Outcome::Note(id),
                super::timetable::MenuPick::Then(next) => {
                    *self = next;
                    Outcome::Open
                }
            },
        }
    }

    /// what clicking an item opens: its own editor (weekly shifts -> their job)
    pub fn for_item(s: &Services, item: &AgendaItem) -> Option<Open> {
        let id = item.ref_id?;
        match item.kind {
            ItemKind::Event => EventDialog::edit(s, id).map(Open::Event),
            ItemKind::Class => Some(Open::Menu(super::timetable::ItemMenu::Class { course_id: id, day: item.day }, item.title.clone())),
            ItemKind::Routine => RoutineDialog::edit(s, id).map(Open::Routine),
            ItemKind::Shift => ShiftDialog::edit(s, id).map(Open::Shift),
            ItemKind::WeeklyShift => {
                let (day, start) = item.origin.unwrap_or((item.day, item.time.start));
                let name = s.work.job(id).map(|j| j.name).unwrap_or_default();
                Some(Open::Menu(super::timetable::ItemMenu::WeeklyShift { job_id: id, day, start, name }, item.title.clone()))
            }
        }
    }
}

#[derive(PartialEq)]
enum Strip {
    None,
    Add,
    Timetable,
}

pub struct WeekPage {
    monday: NaiveDate,
    loaded: Option<(u64, NaiveDate, Vec<AgendaItem>)>,
    dialog: Option<Open>,
    strip: Strip,
    notice: Notice,
    /// week the grid was last scrolled to the morning for
    scrolled_for: Option<NaiveDate>,
    /// class notes asked for: window shows it on Notes
    pub open_note: Option<i64>,
}

impl WeekPage {
    pub fn new(today: NaiveDate) -> Self {
        Self { monday: monday_of(today), loaded: None, dialog: None, strip: Strip::None, notice: Notice::default(), scrolled_for: None, open_note: None }
    }

    /// screenshots: open an editor (`courses` | `jobs` | `routine` | `event` | `shift`)
    pub fn open_editor(&mut self, s: &Services, which: &str) {
        let day = s.planner.today();
        self.dialog = match which {
            "courses" => Some(Open::Courses(CoursesDialog::open(s, None))),
            "jobs" => Some(Open::Jobs(JobsDialog::open(s, None))),
            "routine" => s.planner.routines().ok().and_then(|r| r.first().and_then(|r| r.id))
                .and_then(|id| RoutineDialog::edit(s, id)).map(Open::Routine).or(Some(Open::Routine(RoutineDialog::new_at(7 * 60)))),
            "shift" => ShiftDialog::new_at(s, day, 18 * 60).map(Open::Shift),
            _ => Some(Open::Event(EventDialog::new_at(day, 15 * 60))),
        };
    }

    fn items(&mut self, s: &Services, count: u64) -> Vec<AgendaItem> {
        let fresh = self.loaded.as_ref().is_some_and(|(c, m, _)| *c == count && *m == self.monday);
        if !fresh {
            match s.planner.items_between(self.monday, self.monday + Duration::days(6)) {
                Ok(items) => self.loaded = Some((count, self.monday, items)),
                Err(e) => self.notice.fail(t(&e.to_string())),
            }
        }
        self.loaded.as_ref().map(|(_, _, i)| i.clone()).unwrap_or_default()
    }

    fn title(&self) -> String {
        let sunday = self.monday + Duration::days(6);
        if self.monday.month() == sunday.month() {
            format!("{} {}", month_name(self.monday.month()), self.monday.year())
        } else {
            format!("{} – {} {}", super::format::capitalised(month_short(self.monday)), month_short(sunday), sunday.year())
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, count: u64) {
        let today = s.planner.today();
        let items = self.items(s, count);
        ui.horizontal(|ui| {
            // no courses yet: point at Timetable (= python week subtitle)
            let hint = if s.timetable.courses().map(|c| c.is_empty()).unwrap_or(true) { t("Add your classes and work schedule under Timetable") }
                else { t("Click a class, event or shift to change it, or an empty slot to add an event.") };
            ui.vertical(|ui| page_title(ui, th, &self.title(), &hint));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Add"), Kind::Filled) {
                    self.strip = if self.strip == Strip::Add { Strip::None } else { Strip::Add };
                }
                if f::inline_button(ui, th, &t("Timetable"), Kind::Tonal) {
                    self.strip = if self.strip == Strip::Timetable { Strip::None } else { Strip::Timetable };
                }
                if w::icon_button(ui, th, "chevron-right", th.text) {
                    self.monday += Duration::days(7);
                }
                if monday_of(today) != self.monday && f::inline_button(ui, th, &t("This week"), Kind::Tonal) {
                    self.monday = monday_of(today);
                }
                if w::icon_button(ui, th, "chevron-left", th.text) {
                    self.monday -= Duration::days(7);
                }
            });
        });
        let day = if (self.monday..=self.monday + Duration::days(6)).contains(&today) { today } else { self.monday };
        match self.strip {
            Strip::Add => {
                ui.horizontal_wrapped(|ui| {
                    if w::filter_chip(ui, th, &t("Event"), false) {
                        self.dialog = Some(Open::Event(EventDialog::new_at(day, 9 * 60)));
                        self.strip = Strip::None;
                    }
                    if w::filter_chip(ui, th, &t("Routine"), false) {
                        self.dialog = Some(Open::Routine(RoutineDialog::new_at(7 * 60)));
                        self.strip = Strip::None;
                    }
                    if w::filter_chip(ui, th, &t("Work shift"), false) {
                        match ShiftDialog::new_at(s, day, 9 * 60) {
                            Some(d) => self.dialog = Some(Open::Shift(d)),
                            None => self.notice.say(t("Add a job first, under Timetable.")),
                        }
                        self.strip = Strip::None;
                    }
                });
            }
            Strip::Timetable => {
                ui.horizontal_wrapped(|ui| {
                    if w::filter_chip(ui, th, &t("Courses & class times…"), false) {
                        self.dialog = Some(Open::Courses(CoursesDialog::open(s, None)));
                        self.strip = Strip::None;
                    }
                    if w::filter_chip(ui, th, &t("Jobs & work schedule…"), false) {
                        self.dialog = Some(Open::Jobs(JobsDialog::open(s, None)));
                        self.strip = Strip::None;
                    }
                });
            }
            Strip::None => {}
        }
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        let days: Vec<NaiveDate> = (0..7).map(|i| self.monday + Duration::days(i)).collect();
        w::card(ui, th, |ui| {
            // day names
            let gutter = 54.0;
            let (row, _) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), 34.0), egui::Sense::hover());
            let col_w = (row.width() - gutter) / 7.0;
            for (i, d) in days.iter().enumerate() {
                let x = row.left() + gutter + (i as f32 + 0.5) * col_w;
                let is_today = *d == today;
                ui.painter().text(egui::pos2(x, row.center().y), egui::Align2::CENTER_CENTER,
                    format!("{} {}", weekday_short(*d), d.day()), Weight::SemiBold.font(15.0),
                    if is_today { th.accent } else { th.text });
            }
            // all-day + milestone-free strip
            let all_day: Vec<&AgendaItem> = items.iter().filter(|i| i.is_all_day()).collect();
            if !all_day.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(gutter);
                    for item in &all_day {
                        let label = format!("{} {}: {}", weekday_short(item.day), item.day.day(), item.title);
                        if w::filter_chip(ui, th, &label, false) {
                            self.dialog = Open::for_item(s, item);
                        }
                    }
                });
            }
            let timed: Vec<&AgendaItem> = items.iter().filter(|i| !i.is_all_day()).collect();
            let monday = self.monday;
            let now = s.planner.clock.now();
            let now_col = days.iter().position(|d| *d == today).map(|c| (c, (now.hour() * 60 + now.minute()) as i32));
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if self.scrolled_for != Some(monday) {
                area = area.vertical_scroll_offset(morning_offset(&timed)); // new week: open at its morning
                self.scrolled_for = Some(monday);
            }
            area.show(ui, |ui| {
                match time_grid(ui, th, 7, &timed, &|i: &AgendaItem| (i.day - monday).num_days().clamp(0, 6) as usize, now_col) {
                    Some(Hit::Block(idx)) => self.dialog = Open::for_item(s, timed[idx]),
                    Some(Hit::Empty(col, minute)) => self.dialog = Some(Open::Event(EventDialog::new_at(days[col], minute))),
                    None => {}
                }
            });
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(60)); // now line
        if let Some(d) = &mut self.dialog {
            match d.ui(ui.ctx(), th, s) {
                Outcome::Open => {}
                Outcome::Closed => self.dialog = None,
                Outcome::Note(id) => {
                    self.dialog = None;
                    self.open_note = Some(id);
                }
            }
        }
    }
}
