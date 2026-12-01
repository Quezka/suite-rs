//! meals: the week (day x breakfast/lunch/dinner/snack), meal prep, shopping list (= python `views/meals.py`)

use chrono::{Datelike, Duration, NaiveDate};
use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::i18n::{t, weekday_short};
use crate::application::meals::week_start;
use crate::application::services::Services;
use crate::domain::meals::{Meal, SLOTS};

fn slot_name(slot: &str) -> String {
    match slot {
        "breakfast" => t("Breakfast"),
        "lunch" => t("Lunch"),
        "snack" => t("Snack"),
        _ => t("Dinner"),
    }
}

fn day_label(d: NaiveDate) -> String {
    format!("{} {}", weekday_short(d), d.day())
}

struct MealForm {
    id: Option<i64>,
    day: NaiveDate,
    slot: String,
    title: String,
    ingredients: String,
    prep: bool,
    prep_before: i64,
    error: String,
}

impl MealForm {
    fn new(day: NaiveDate, slot: &str) -> Self {
        Self { id: None, day, slot: slot.into(), title: String::new(), ingredients: String::new(), prep: false, prep_before: 1,
            error: String::new() }
    }

    fn edit(m: &Meal) -> Self {
        Self { id: m.id, day: m.day, slot: m.slot.clone(), title: m.title.clone(), ingredients: m.ingredients.clone(),
            prep: m.prep_day.is_some(), prep_before: m.prep_day.map(|p| (m.day - p).num_days()).unwrap_or(1), error: String::new() }
    }

    /// true = closed
    fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> bool {
        let heading = if self.id.is_some() { t("Edit meal") } else { t("New meal") };
        let mut action = None;
        let out = f::dialog(ctx, th, egui::Id::new("quire-meal-dialog"), &heading, |ui| {
            ui.label(w::text(day_label(self.day), 15.0, th.muted, Weight::SemiBold));
            f::field(ui, th, &t("Meal"), &mut self.title, &t("e.g. Pasta with tomatoes"));
            ui.horizontal_wrapped(|ui| {
                for slot in SLOTS {
                    if w::filter_chip(ui, th, &slot_name(slot), self.slot == slot) {
                        self.slot = slot.into();
                    }
                }
            });
            f::area(ui, th, &t("Ingredients"), &mut self.ingredients, &t("One ingredient per line"), 4);
            ui.horizontal(|ui| {
                if f::checkbox(ui, th, self.prep) {
                    self.prep = !self.prep;
                }
                ui.label(w::text(t("Cook it ahead on"), 15.0, th.text, Weight::Medium));
            });
            if self.prep {
                ui.horizontal_wrapped(|ui| {
                    for n in 0..=3 {
                        if w::filter_chip(ui, th, &day_label(self.day - Duration::days(n)), self.prep_before == n) {
                            self.prep_before = n;
                        }
                    }
                });
            }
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
                    let _ = s.meals.delete(id);
                }
                true
            }
            Some(1) => true,
            Some(_) => {
                let meal = Meal { day: self.day, slot: self.slot.clone(), title: self.title.clone(), ingredients: self.ingredients.clone(),
                    prep_day: self.prep.then(|| self.day - Duration::days(self.prep_before)), id: self.id };
                match s.meals.save(self.id, &meal) {
                    Ok(_) => true,
                    Err(e) => {
                        self.error = t(&e.to_string());
                        false
                    }
                }
            }
            None => out.dismissed,
        }
    }
}

#[derive(Default)]
pub struct MealsPage {
    start: Option<NaiveDate>,
    form: Option<MealForm>,
    notice: Notice,
}

impl MealsPage {
    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        let today = s.planner.today();
        let start = *self.start.get_or_insert(week_start(today));
        let end = start + Duration::days(6);
        ui.horizontal(|ui| {
            ui.vertical(|ui| page_title(ui, th, &t("Meals"),
                &format!("{:02}/{:02} – {:02}/{:02}", start.day(), start.month(), end.day(), end.month())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Plan next week the same"), Kind::Tonal) {
                    match s.meals.copy_week(start, start + Duration::days(7)) {
                        Ok(_) => self.start = Some(start + Duration::days(7)),
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
                if w::icon_button(ui, th, "chevron-right", th.text) {
                    self.start = Some(start + Duration::days(7));
                }
                if week_start(today) != start && f::inline_button(ui, th, &t("This week"), Kind::Tonal) {
                    self.start = Some(week_start(today));
                }
                if w::icon_button(ui, th, "chevron-left", th.text) {
                    self.start = Some(start - Duration::days(7));
                }
            });
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        let week = s.meals.week(start).unwrap_or_default();
        let wide = ui.available_width() > 900.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if wide {
                ui.horizontal_top(|ui| {
                    let w = ui.available_width();
                    ui.allocate_ui_with_layout(egui::Vec2::new(w * 0.66, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(w * 0.66 - 10.0);
                        self.grid(ui, th, &week, start, today);
                    });
                    ui.vertical(|ui| self.side(ui, th, s, &week, start));
                });
            } else {
                self.grid(ui, th, &week, start, today);
                self.side(ui, th, s, &week, start);
            }
        });
        if let Some(form) = &mut self.form {
            if form.ui(ui.ctx(), th, s) {
                self.form = None;
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui, th: &Tokens, week: &[Meal], start: NaiveDate, today: NaiveDate) {
        w::card(ui, th, |ui| {
            let col = ((ui.available_width() - 70.0) / 4.0).max(90.0);
            egui::Grid::new("meals-grid").num_columns(5).min_col_width(60.0).spacing([8.0, 10.0]).striped(false).show(ui, |ui| {
                ui.label("");
                for slot in SLOTS {
                    ui.label(w::text(slot_name(slot), 14.0, th.muted, Weight::Bold));
                }
                ui.end_row();
                for i in 0..7 {
                    let day = start + Duration::days(i);
                    let ink = if day == today { th.accent } else { th.text };
                    ui.label(w::text(day_label(day), 15.0, ink, Weight::Bold));
                    for slot in SLOTS {
                        ui.vertical(|ui| {
                            ui.set_width(col);
                            for m in week.iter().filter(|m| m.day == day && m.slot == slot) {
                                if w::filter_chip(ui, th, &m.title, false) {
                                    self.form = Some(MealForm::edit(m));
                                }
                            }
                            if f::inline_button(ui, th, "+", Kind::Text) {
                                self.form = Some(MealForm::new(day, slot));
                            }
                        });
                    }
                    ui.end_row();
                }
            });
        });
    }

    fn side(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, week: &[Meal], start: NaiveDate) {
        let end = start + Duration::days(6);
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Meal prep this week"), 18.0, th.text, Weight::SemiBold));
            let mut prep: Vec<Meal> = s.meals.week(start - Duration::days(7)).unwrap_or_default().into_iter().chain(week.iter().cloned())
                .filter(|m| m.prep_day.is_some_and(|p| p >= start - Duration::days(1) && p <= end)).collect();
            prep.sort_by_key(|m| (m.prep_day, m.day));
            if prep.is_empty() {
                ui.label(w::text(t("Nothing to cook ahead. Tick “Cook it ahead on” in a meal."), 14.0, th.muted, Weight::Regular));
            }
            let mut current = None;
            for m in &prep {
                if current != m.prep_day {
                    current = m.prep_day;
                    if let Some(d) = current {
                        ui.label(w::text(day_label(d), 15.0, th.text, Weight::Bold));
                    }
                }
                ui.label(w::text(format!("• {} ({})", m.title, day_label(m.day)), 14.0, th.muted, Weight::Regular));
            }
        });
        w::card(ui, th, |ui| {
            ui.horizontal(|ui| {
                ui.label(w::text(t("Shopping list"), 18.0, th.text, Weight::SemiBold));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if f::inline_button(ui, th, &t("Copy"), Kind::Tonal) {
                        let bought = bought_set(s, start);
                        let text: Vec<String> = s.meals.shopping(start).unwrap_or_default().into_iter()
                            .filter(|(i, _)| !bought.contains(i)).map(|(i, _)| format!("- {i}")).collect();
                        ui.ctx().copy_text(text.join("\n"));
                    }
                });
            });
            let list = s.meals.shopping(start).unwrap_or_default();
            if list.is_empty() {
                ui.label(w::text(t("Add ingredients to your meals and they show up here."), 14.0, th.muted, Weight::Regular));
            }
            let mut bought = bought_set(s, start);
            let mut changed = false;
            for (item, n) in &list {
                ui.horizontal(|ui| {
                    let on = bought.contains(item);
                    if f::checkbox(ui, th, on) {
                        if on { bought.remove(item); } else { bought.insert(item.clone()); }
                        changed = true;
                    }
                    let label = if *n > 1 { format!("{item}  ×{n}") } else { item.clone() };
                    ui.label(w::text(label, 15.0, if on { th.muted } else { th.text }, Weight::Medium));
                });
            }
            if changed {
                let mut v: Vec<String> = bought.into_iter().collect();
                v.sort();
                let _ = s.meals.set_bought(start, &v);
            }
        });
    }
}

fn bought_set(s: &Services, start: NaiveDate) -> std::collections::HashSet<String> {
    s.meals.bought(start).into_iter().collect()
}
