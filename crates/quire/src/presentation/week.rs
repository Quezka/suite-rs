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
use super::i18n::{month_name, month_short, t, weekday_short};
use super::time_grid::{morning_offset, time_grid, Hit};
use crate::application::planner::{AgendaItem, ItemKind};
use crate::application::services::Services;

pub fn monday_of(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}

pub struct WeekPage {
    monday: NaiveDate,
    loaded: Option<(u64, NaiveDate, Vec<AgendaItem>)>,
    dialog: Option<EventDialog>,
    notice: Notice,
    /// week the grid was last scrolled to the morning for
    scrolled_for: Option<NaiveDate>,
}

impl WeekPage {
    pub fn new(today: NaiveDate) -> Self {
        Self { monday: monday_of(today), loaded: None, dialog: None, notice: Notice::default(), scrolled_for: None }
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
            ui.vertical(|ui| page_title(ui, th, &self.title(), &t("Double-click a class for notes and homework, or an empty slot to add an event or work shift")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Add"), Kind::Filled) {
                    let day = if (self.monday..=self.monday + Duration::days(6)).contains(&today) { today } else { self.monday };
                    self.dialog = Some(EventDialog::new_at(day, 9 * 60));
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
                        if w::filter_chip(ui, th, &label, false) && item.kind == ItemKind::Event {
                            if let Some(id) = item.ref_id {
                                self.dialog = EventDialog::edit(s, id);
                            }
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
                    Some(Hit::Block(idx)) => {
                        let item = timed[idx];
                        if item.kind == ItemKind::Event {
                            if let Some(id) = item.ref_id {
                                self.dialog = EventDialog::edit(s, id);
                            }
                        } else {
                            self.notice.say(t("Classes, routines and shifts are edited under Timetable (coming to this version)."));
                        }
                    }
                    Some(Hit::Empty(col, minute)) => self.dialog = Some(EventDialog::new_at(days[col], minute)),
                    None => {}
                }
            });
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(60)); // now line
        if let Some(d) = &mut self.dialog {
            if let Outcome::Closed = d.ui(ui.ctx(), th, s) {
                self.dialog = None;
            }
        }
    }
}
