//! new | edit event (= python `dialogs.EventDialog`): title, date, all day, milestone, from-to, colour, details

use chrono::NaiveDate;
use egui::{CornerRadius, Sense, Stroke, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::t;
use crate::application::planner::EventInput;
use crate::application::services::Services;
use crate::domain::model::COURSE_COLORS;

pub struct EventDialog {
    id: Option<i64>,
    title: String,
    day: NaiveDate,
    start: i32,
    end: i32,
    all_day: bool,
    milestone: bool,
    color: String,
    details: String,
    quiet: bool,
    picking_day: bool,
    error: String,
}

pub enum Outcome {
    Open,
    Closed,
    /// closed + show this note on the Notes page (class notes)
    Note(i64),
}

impl EventDialog {
    pub fn new_at(day: NaiveDate, start: i32) -> Self {
        Self { id: None, title: String::new(), day, start, end: (start + 60).min(24 * 60 - 1), all_day: false, milestone: false,
            color: "#8a8f98".into(), details: String::new(), quiet: false, picking_day: false, error: String::new() }
    }

    pub fn edit(s: &Services, id: i64) -> Option<Self> {
        let e = s.planner.event(id).ok()?;
        let all_day = e.time.start == 0 && e.time.end == 24 * 60;
        let milestone = e.time.end - e.time.start == crate::domain::model::MILESTONE_MINUTES;
        let quiet = crate::application::quiet::marked_quiet(&e.title, &e.details);
        Some(Self { id: Some(id), title: e.title, day: e.day, start: e.time.start, end: e.time.end, all_day, milestone, quiet,
            color: e.color, details: crate::application::quiet::with_quiet_mark(&e.details, false), picking_day: false, error: String::new() })
    }

    pub fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> Outcome {
        let heading = match (self.id.is_some(), self.milestone) {
            (true, true) => t("Edit milestone"),
            (false, true) => t("New milestone"),
            (true, false) => t("Edit event"),
            (false, false) => t("New event"),
        };
        let today = s.planner.today();
        let mut action = None;
        let out = f::dialog(ctx, th, egui::Id::NULL.with("quire-event-dialog"), &heading, |ui| {
            f::field(ui, th, &t("Title"), &mut self.title, &t("What's happening?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(w::text(t("Date"), 15.0, th.muted, Weight::Medium));
                let label = format!("{} {} {}", super::i18n::weekday_short(self.day), chrono::Datelike::day(&self.day),
                                    super::i18n::month_short(self.day));
                if f::inline_button(ui, th, &label, Kind::Tonal) {
                    self.picking_day = !self.picking_day;
                }
            });
            if self.picking_day {
                let weekdays = super::i18n::names().weekdays_short.map(String::from);
                if f::date_picker(ui, th, ui.scope_id().with("event-day"), &mut self.day, today, &|m| super::i18n::month_name(m).to_string(), &weekdays) {
                    self.picking_day = false;
                }
            }
            ui.horizontal(|ui| {
                if f::checkbox(ui, th, self.all_day) {
                    self.all_day = !self.all_day;
                    if self.all_day {
                        self.milestone = false;
                    }
                }
                ui.label(w::text(t("All day"), 15.0, th.text, Weight::Medium));
            });
            if !self.all_day {
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, self.milestone) {
                        self.milestone = !self.milestone;
                    }
                    ui.label(w::text(t("Milestone: a moment with no duration"), 15.0, th.text, Weight::Medium));
                });
                ui.horizontal(|ui| {
                    ui.label(w::text(t("Time"), 15.0, th.muted, Weight::Medium));
                    if f::time_picker(ui, th, &mut self.start, 15) && self.end <= self.start {
                        self.end = (self.start + 60).min(24 * 60 - 1);
                    }
                    if !self.milestone {
                        ui.label(w::text(t("to"), 15.0, th.muted, Weight::Medium));
                        f::time_picker(ui, th, &mut self.end, 15);
                    }
                });
            }
            ui.add_space(6.0);
            ui.label(w::text(t("Colour"), 15.0, th.muted, Weight::Medium));
            ui.horizontal_wrapped(|ui| {
                for c in std::iter::once("#8a8f98").chain(COURSE_COLORS.iter().copied()) {
                    let colour = f::hex_color(c).unwrap_or(th.accent);
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    ui.painter().rect_filled(rect.shrink(3.0), CornerRadius::same(14), colour);
                    if self.color.eq_ignore_ascii_case(c) {
                        ui.painter().rect_stroke(rect, CornerRadius::same(16), Stroke::new(2.5, th.text), egui::StrokeKind::Inside);
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.color = c.to_string();
                    }
                }
            });
            ui.add_space(6.0);
            f::area(ui, th, &t("Details"), &mut self.details, &t("Details (optional)"), 3);
            ui.horizontal(|ui| {
                if f::checkbox(ui, th, self.quiet) {
                    self.quiet = !self.quiet;
                }
                ui.label(w::text(t("Do Not Disturb during this event"), 15.0, th.text, Weight::Medium));
            });
            if !self.error.is_empty() {
                ui.label(w::text(&self.error, 15.0, th.danger, Weight::Medium));
            }
            let mut buttons = vec![(t("Cancel"), Kind::Text), (t("Save"), Kind::Filled)];
            if self.id.is_some() {
                buttons.insert(0, (t("Delete"), Kind::Text));
            }
            let refs: Vec<(&str, Kind)> = buttons.iter().map(|(l, k)| (l.as_str(), *k)).collect();
            action = f::dialog_buttons(ui, th, &refs).map(|i| if self.id.is_some() { i } else { i + 1 });
        });
        match action {
            Some(0) => {
                if let Some(id) = self.id {
                    let _ = s.planner.delete_event(id);
                }
                return Outcome::Closed;
            }
            Some(1) => return Outcome::Closed,
            Some(_) => {
                let data = EventInput { day: self.day, start: self.start, end: self.end, title: self.title.clone(),
                    details: crate::application::quiet::with_quiet_mark(&self.details, self.quiet), color: self.color.clone(), all_day: self.all_day, milestone: self.milestone };
                match s.planner.save_event(self.id, &data) {
                    Ok(_) => return Outcome::Closed,
                    Err(e) => self.error = t(&e.to_string()),
                }
            }
            None => {}
        }
        if out.dismissed { Outcome::Closed } else { Outcome::Open }
    }
}
