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
use crate::domain::meals::{totals, Aim, Body, Food, Macros, Meal, Sex, SLOTS};
use std::sync::mpsc::{channel, Receiver};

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
    /// kcal, protein, carbs, fat as typed ; kcal empty = not counted
    numbers: [String; 4],
    finder: FoodFinder,
}

fn num(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse::<f64>().ok()
}

fn shown(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{}", v.round()) } else { format!("{v:.1}") }
}

/// search this device's foods + open food facts (worker thread), pick one, say how many grams
#[derive(Default)]
struct FoodFinder {
    open: bool,
    query: String,
    grams: String,
    local: Vec<Food>,
    online: Vec<Food>,
    pending: Option<Receiver<Result<Vec<Food>, String>>>,
    status: String,
    looked_for: Option<String>,
}

impl FoodFinder {
    /// picked food + grams -> caller adds it to the meal
    fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) -> Option<(Food, f64)> {
        if !self.open {
            if f::inline_button(ui, th, &t("Add a food…"), Kind::Tonal) {
                self.open = true;
                self.grams = "100".into();
                self.local = s.meals.foods_matching("").unwrap_or_default();
            }
            return None;
        }
        let mut picked = None;
        w::card(ui, th, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(t("Food or barcode")).desired_width(ui.available_width() - 190.0));
                if r.changed() {
                    self.local = s.meals.foods_matching(&self.query).unwrap_or_default();
                }
                let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (f::inline_button(ui, th, &t("Search online"), Kind::Tonal) || go) && !self.query.trim().is_empty() {
                    self.search(s);
                }
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Grams"), 14.0, th.muted, Weight::Medium));
                ui.add(egui::TextEdit::singleline(&mut self.grams).desired_width(70.0));
            });
            if let Some(rx) = &self.pending {
                match rx.try_recv() {
                    Ok(Ok(found)) => {
                        self.status = if found.is_empty() { t("Nothing found online.") } else { String::new() };
                        self.online = found;
                        self.pending = None;
                    }
                    Ok(Err(e)) => {
                        self.status = format!("{} {e}", t("Couldn't reach the food catalogue."));
                        self.pending = None;
                    }
                    Err(_) => {
                        w::indeterminate(ui, th);
                        ui.ctx().request_repaint_after_secs(0.1);
                    }
                }
            }
            if !self.status.is_empty() {
                ui.label(w::text(&self.status, 14.0, th.muted, Weight::Regular));
            }
            let grams = num(&self.grams).filter(|g| *g > 0.0).unwrap_or(100.0);
            egui::ScrollArea::vertical().id_salt("food-results").max_height(260.0).show(ui, |ui| {
                let mut star = None;
                for (online, food) in self.local.iter().map(|f| (false, f)).chain(self.online.iter().map(|f| (true, f))) {
                    let n = food.per_100g.for_grams(grams);
                    ui.horizontal(|ui| {
                        if !online {
                            let glyph = "star";
                            if w::icon_button(ui, th, glyph, if food.favourite { th.accent } else { th.muted }) {
                                star = Some(food.clone());
                            }
                        }
                        let detail = format!("{} kcal · P {} · C {} · F {}  ({} g)", shown(n.kcal), shown(n.protein), shown(n.carbs), shown(n.fat), shown(grams));
                        if w::list_row(ui, th, if online { "search" } else { "meal" }, &food.label(), &detail, false) {
                            picked = Some((food.clone(), grams));
                        }
                    });
                }
                if let Some(food) = star {
                    let _ = s.meals.set_favourite(&food, !food.favourite);
                    self.local = s.meals.foods_matching(&self.query).unwrap_or_default();
                }
            });
            if f::inline_button(ui, th, &t("Close"), Kind::Text) {
                self.open = false;
            }
        });
        if let Some((food, _)) = &picked {
            // kept for next time: recent list + works offline
            let _ = s.meals.keep_food(food);
            self.local = s.meals.foods_matching(&self.query).unwrap_or_default();
        }
        picked
    }

    fn search(&mut self, s: &Services) {
        let (tx, rx) = channel();
        let catalog = s.meals.catalog.clone();
        let query = self.query.trim().to_string();
        std::thread::spawn(move || {
            let barcode = query.len() >= 6 && query.chars().all(|c| c.is_ascii_digit());
            let out = if barcode { catalog.barcode(&query).map(|f| f.into_iter().collect()) } else { catalog.search(&query) };
            let _ = tx.send(out);
        });
        self.pending = Some(rx);
        self.status = String::new();
        self.looked_for = Some(self.query.clone());
    }
}

impl MealForm {
    fn new(day: NaiveDate, slot: &str) -> Self {
        Self { id: None, day, slot: slot.into(), title: String::new(), ingredients: String::new(), prep: false, prep_before: 1,
            error: String::new(), numbers: Default::default(), finder: FoodFinder::default() }
    }

    fn edit(m: &Meal) -> Self {
        Self { id: m.id, day: m.day, slot: m.slot.clone(), title: m.title.clone(), ingredients: m.ingredients.clone(),
            prep: m.prep_day.is_some(), prep_before: m.prep_day.map(|p| (m.day - p).num_days()).unwrap_or(1), error: String::new(),
            numbers: m.nutrition.map(|n| [n.kcal, n.protein, n.carbs, n.fat].map(shown)).unwrap_or_default(), finder: FoodFinder::default() }
    }

    fn nutrition(&self) -> Result<Option<Macros>, String> {
        if self.numbers.iter().all(|n| n.trim().is_empty()) {
            return Ok(None);
        }
        let v: Vec<Option<f64>> = self.numbers.iter().map(|n| if n.trim().is_empty() { Some(0.0) } else { num(n) }).collect();
        match v[..] {
            [Some(kcal), Some(protein), Some(carbs), Some(fat)] => Ok(Some(Macros { kcal, protein, carbs, fat })),
            _ => Err(t("Calories and nutrients must be numbers of zero or more.")),
        }
    }

    /// true = closed
    fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> bool {
        let heading = if self.id.is_some() { t("Edit meal") } else { t("New meal") };
        let mut action = None;
        let editing = self.id.is_some();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::new("quire-meal-dialog"), &heading).show_with_footer(ctx, th, |ui| {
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
            ui.label(w::text(t("Calories and nutrients (optional)"), 15.0, th.text, Weight::SemiBold));
            ui.horizontal(|ui| {
                for (i, label) in [t("kcal"), t("Protein g"), t("Carbs g"), t("Fat g")].iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.label(w::text(label, 13.0, th.muted, Weight::Medium));
                        ui.add(egui::TextEdit::singleline(&mut self.numbers[i]).desired_width(78.0));
                    });
                }
            });
            if let Some((food, grams)) = self.finder.ui(ui, th, s) {
                let add = food.per_100g.for_grams(grams);
                let had = self.nutrition().ok().flatten().unwrap_or_default();
                let sum = had.plus(&add);
                self.numbers = [sum.kcal, sum.protein, sum.carbs, sum.fat].map(shown);
                if self.title.trim().is_empty() {
                    self.title = food.name.clone();
                }
                let line = format!("{} ({} g)", food.name, shown(grams));
                self.ingredients = if self.ingredients.trim().is_empty() { line } else { format!("{}\n{line}", self.ingredients.trim_end()) };
            }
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
                    let _ = s.meals.delete(id);
                }
                true
            }
            Some(1) => true,
            Some(_) => {
                let nutrition = match self.nutrition() {
                    Ok(n) => n,
                    Err(e) => {
                        self.error = e;
                        return false;
                    }
                };
                let meal = Meal { day: self.day, slot: self.slot.clone(), title: self.title.clone(), ingredients: self.ingredients.clone(),
                    prep_day: self.prep.then(|| self.day - Duration::days(self.prep_before)), nutrition, id: self.id };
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
    /// day shown in the nutrition card (none = today)
    day: Option<NaiveDate>,
    goal_form: Option<GoalForm>,
}

impl MealsPage {
    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        let today = s.planner.today();
        let start = *self.start.get_or_insert(week_start(today));
        let end = start + Duration::days(6);
        let week = s.meals.week(start).unwrap_or_default();
        // phone: copy button under the days (header row overflowed @ 320dp it/ru) ; none on empty week
        let narrow = ui.available_width() < 600.0;
        let mut copy = false;
        // "7 – 13 dicembre" (numeric 07/12 – 13/12 read badly)
        let range = if start.month() == end.month() { format!("{} – {} {}", start.day(), end.day(), super::i18n::month_of(end)) }
            else { format!("{} {} – {} {}", start.day(), super::i18n::month_of(start), end.day(), super::i18n::month_of(end)) };
        super::common::header_row(ui, |ui| {
            ui.vertical(|ui| page_title(ui, th, &t("Meals"), &range));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !narrow && !week.is_empty() && f::inline_button(ui, th, &t("Plan next week the same"), Kind::Tonal) {
                    copy = true;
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
                if narrow && !week.is_empty() && w::button(ui, th, &t("Plan next week the same"), None, Kind::Tonal, 48.0) {
                    copy = true;
                }
                self.side(ui, th, s, &week, start);
            }
        });
        if copy {
            match s.meals.copy_week(start, start + Duration::days(7)) {
                Ok(_) => self.start = Some(start + Duration::days(7)),
                Err(e) => self.notice.fail(t(&e.to_string())),
            }
        }
        if let Some(form) = &mut self.form {
            if form.ui(ui.ctx(), th, s) {
                self.form = None;
            }
        }
        if let Some(form) = &mut self.goal_form {
            if form.ui(ui.ctx(), th, s) {
                self.goal_form = None;
            }
        }
    }

    /// week x slots table: fixed columns (header + cells line up), today's row tinted, meals as tiles, empty = dashed add slot
    fn grid(&mut self, ui: &mut Ui, th: &Tokens, week: &[Meal], start: NaiveDate, today: NaiveDate) {
        if ui.available_width() < 600.0 {
            return self.day_list(ui, th, week, start, today);
        }
        w::card(ui, th, |ui| {
            const DAY_W: f32 = 112.0;
            const GAP: f32 = 8.0;
            let col = ((ui.available_width() - DAY_W - GAP * 4.0) / 4.0).max(90.0);
            ui.spacing_mut().item_spacing = egui::vec2(GAP, 0.0);
            ui.horizontal(|ui| {
                ui.add_space(DAY_W);
                for slot in SLOTS {
                    ui.allocate_ui_with_layout(egui::vec2(col, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_width(col);
                        ui.add_space(4.0);
                        ui.label(w::text(slot_name(slot), 14.0, th.muted, Weight::Bold));
                    });
                }
            });
            ui.add_space(4.0);
            for i in 0..7 {
                let day = start + Duration::days(i);
                let chosen = self.day.unwrap_or(today) == day;
                let top = ui.cursor().top();
                let bg = ui.painter().add(egui::Shape::Noop);
                let row = ui.horizontal_top(|ui| {
                    // day cell: weekday + date, kcal under ; click = choose day (nutrition card)
                    let (cell, r) = ui.allocate_exact_size(egui::vec2(DAY_W, 44.0), egui::Sense::click());
                    let eaten = totals(&week.iter().filter(|m| m.day == day).cloned().collect::<Vec<_>>());
                    let ink = if day == today { th.accent } else { th.text };
                    // no kcal line -> centred on row (was top => ~10 px off the slots)
                    let y = if eaten.kcal > 0.0 { cell.top() + 12.0 } else { cell.center().y };
                    ui.painter().text(egui::pos2(cell.left() + 10.0, y), egui::Align2::LEFT_CENTER, day_label(day),
                        Weight::SemiBold.font(15.0), ink);
                    if eaten.kcal > 0.0 {
                        ui.painter().text(egui::pos2(cell.left() + 10.0, cell.top() + 32.0), egui::Align2::LEFT_CENTER,
                            format!("{} kcal", shown(eaten.kcal)), Weight::Medium.font(13.0), th.muted);
                    }
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.day = Some(day);
                    }
                    for slot in SLOTS {
                        ui.allocate_ui_with_layout(egui::vec2(col, 44.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(col);
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
                            let meals: Vec<&Meal> = week.iter().filter(|m| m.day == day && m.slot == slot).collect();
                            for m in &meals {
                                if meal_tile(ui, th, m, col) {
                                    self.form = Some(MealForm::edit(m));
                                }
                            }
                            if add_slot(ui, th, col, meals.is_empty()) {
                                self.form = Some(MealForm::new(day, slot));
                            }
                        });
                    }
                });
                let band = egui::Rect::from_min_max(egui::pos2(row.response.rect.left() - 6.0, top - 3.0),
                    egui::pos2(row.response.rect.right() + 6.0, row.response.rect.bottom() + 3.0));
                if chosen || day == today {
                    ui.painter().set(bg, egui::Shape::rect_filled(band, egui::CornerRadius::same(12),
                        if chosen { th.accent_soft.gamma_multiply(0.8) } else { th.hover }));
                }
                ui.add_space(8.0);
            }
        });
    }

    /// phone: one card per day, a line per slot (table needs ~600 px)
    fn day_list(&mut self, ui: &mut Ui, th: &Tokens, week: &[Meal], start: NaiveDate, today: NaiveDate) {
        for i in 0..7 {
            let day = start + Duration::days(i);
            w::card(ui, th, |ui| {
                let eaten = totals(&week.iter().filter(|m| m.day == day).cloned().collect::<Vec<_>>());
                ui.horizontal(|ui| {
                    ui.label(w::text(day_label(day), 17.0, if day == today { th.accent } else { th.text }, Weight::SemiBold));
                    if eaten.kcal > 0.0 {
                        ui.label(w::text(format!("{} kcal", shown(eaten.kcal)), 14.0, th.muted, Weight::Medium));
                    }
                });
                ui.add_space(4.0);
                let width = ui.available_width() - 110.0;
                for slot in SLOTS {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(100.0, 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_width(100.0);
                            ui.label(w::text(slot_name(slot), 14.0, th.muted, Weight::SemiBold));
                        });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
                            let meals: Vec<&Meal> = week.iter().filter(|m| m.day == day && m.slot == slot).collect();
                            for m in &meals {
                                if meal_tile(ui, th, m, width) {
                                    self.form = Some(MealForm::edit(m));
                                }
                            }
                            if add_slot(ui, th, 36.0, false) { // phone: small "+" (dashed boxes = 7x4 noise)
                                self.form = Some(MealForm::new(day, slot));
                            }
                        });
                    });
                    ui.add_space(2.0);
                }
            });
            ui.add_space(8.0);
        }
    }

    fn side(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, week: &[Meal], start: NaiveDate) {
        let end = start + Duration::days(6);
        self.nutrition_card(ui, th, s);
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Meal prep this week"), 18.0, th.text, Weight::SemiBold));
            let mut prep: Vec<Meal> = s.meals.week(start - Duration::days(7)).unwrap_or_default().into_iter().chain(week.iter().cloned())
                .filter(|m| m.prep_day.is_some_and(|p| p >= start - Duration::days(1) && p <= end)).collect();
            prep.sort_by_key(|m| (m.prep_day, m.day));
            if prep.is_empty() {
                w::empty_state(ui, th, "meal", &t("Nothing to cook ahead. Tick “Cook it ahead on” in a meal."), None);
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
            ui.horizontal_wrapped(|ui| {
                ui.label(w::text(t("Shopping list"), 18.0, th.text, Weight::SemiBold));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !s.meals.shopping(start).unwrap_or_default().is_empty() && f::inline_button(ui, th, &t("Copy"), Kind::Tonal) {
                        let bought = bought_set(s, start);
                        let text: Vec<String> = s.meals.shopping(start).unwrap_or_default().into_iter()
                            .filter(|(i, _)| !bought.contains(i)).map(|(i, _)| format!("- {i}")).collect();
                        ui.ctx().copy_text(text.join("\n"));
                    }
                });
            });
            let list = s.meals.shopping(start).unwrap_or_default();
            if list.is_empty() {
                w::empty_state(ui, th, "cart", &t("Add ingredients to your meals and they show up here."), None);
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

impl MealsPage {
    /// the chosen day vs the goal: kcal ring + protein / carbs / fat bars (solid colours, no gradient)
    fn nutrition_card(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let today = s.planner.today();
        let day = self.day.unwrap_or(today);
        let eaten = s.meals.eaten(day).unwrap_or_default();
        let goal = s.meals.goal();
        w::card(ui, th, |ui| {
            ui.horizontal(|ui| {
                let title = if day == today { t("Today") } else { day_label(day) };
                ui.label(w::text(title, 18.0, th.text, Weight::SemiBold));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if f::inline_button(ui, th, &if goal.is_some() { t("Goal") } else { t("Set a goal") }, Kind::Tonal) {
                        self.goal_form = Some(GoalForm::new(goal));
                    }
                });
            });
            let Some(goal) = goal else {
                ui.label(w::text(format!("{} kcal", shown(eaten.kcal)), 26.0, th.text, Weight::Bold));
                ui.label(w::text(t("Set a daily goal to see what's left."), 14.0, th.muted, Weight::Regular));
                return;
            };
            ui.horizontal(|ui| {
                ring(ui, th, eaten.kcal / goal.kcal.max(1.0), eaten.kcal > goal.kcal);
                ui.vertical(|ui| {
                    let left = goal.kcal - eaten.kcal;
                    let (big, small) = if left >= 0.0 { (shown(left), t("kcal left")) } else { (shown(-left), t("kcal over")) };
                    ui.label(w::text(big, 28.0, if left >= 0.0 { th.text } else { th.danger }, Weight::Bold));
                    ui.label(w::text(small, 14.0, th.muted, Weight::Medium));
                    ui.label(w::text(format!("{} / {} kcal", shown(eaten.kcal), shown(goal.kcal)), 14.0, th.muted, Weight::Regular));
                });
            });
            ui.add_space(6.0);
            for (name, have, want, color) in [(t("Protein"), eaten.protein, goal.protein, th.accent), (t("Carbs"), eaten.carbs, goal.carbs, th.warning),
                                              (t("Fat"), eaten.fat, goal.fat, th.success)] {
                ui.horizontal(|ui| {
                    ui.label(w::text(name.clone(), 14.0, th.text, Weight::SemiBold));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(w::text(format!("{} / {} g", shown(have), shown(want)), 14.0, th.muted, Weight::Medium));
                    });
                });
                w::progress(ui, th, ui.id().with(("macro", &name)), (have / want.max(1.0)) as f32, color, 10.0);
                ui.add_space(4.0);
            }
        });
    }
}

/// kcal ring: track + arc (over goal -> danger colour)
/// one meal: raised tile, title (…) + kcal ; true = clicked
fn meal_tile(ui: &mut Ui, th: &Tokens, m: &Meal, width: f32) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(width, if m.nutrition.is_some() { 44.0 } else { 34.0 }), egui::Sense::click());
    let round = egui::CornerRadius::same(10);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, round, if r.hovered() { th.accent_soft } else { th.raised });
    p.rect_stroke(rect, round, egui::Stroke::new(1.0, th.border.gamma_multiply(0.7)), egui::StrokeKind::Inside);
    let title = super::time_grid::elide(ui, &m.title, Weight::SemiBold.font(14.0), th.text, width - 20.0, 1);
    let y = if m.nutrition.is_some() { rect.top() + 6.0 } else { rect.center().y - title.size().y / 2.0 };
    p.galley(egui::pos2(rect.left() + 10.0, y), title, th.text);
    if let Some(n) = m.nutrition {
        p.text(egui::pos2(rect.left() + 10.0, rect.bottom() - 6.0), egui::Align2::LEFT_BOTTOM, format!("{} kcal", shown(n.kcal)),
            Weight::Medium.font(12.5), th.muted);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// empty cell = full-width dashed "+" slot ; under meals = small "+" ; true = clicked
fn add_slot(ui: &mut Ui, th: &Tokens, width: f32, empty: bool) -> bool {
    let size = if empty { egui::vec2(width, 44.0) } else { egui::Vec2::splat(quezka_kit::widgets::TOUCH) }; // was 36x26 = tiny target
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    let round = egui::CornerRadius::same(10);
    let p = ui.painter_at(rect);
    let ink = if r.hovered() || !empty { th.accent } else { th.muted };
    if r.hovered() {
        p.rect_filled(rect, round, th.hover);
    }
    if empty {
        // dashed outline
        let b = rect.shrink(1.0); // inside clip: right + bottom edges were cut
        let pts = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
        for w2 in pts.windows(2) {
            p.extend(egui::Shape::dashed_line(&[w2[0], w2[1]], egui::Stroke::new(1.0, th.border), 5.0, 4.0));
        }
    }
    quezka_kit::icons::icon(&p, egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(18.0)), "plus", false, ink);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(t("Add a meal")).clicked()
}

fn ring(ui: &mut Ui, th: &Tokens, fraction: f64, over: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(96.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let c = rect.center();
    let r = 40.0;
    painter.circle_stroke(c, r, egui::Stroke::new(10.0, th.raised));
    let shown = ui.ctx().animate_value_with_time(ui.id().with("kcal-ring"), fraction.clamp(0.0, 1.0) as f32, 0.5);
    if shown > 0.0 {
        let steps = (shown * 64.0).ceil().max(2.0) as usize;
        let start = -std::f32::consts::FRAC_PI_2;
        let points: Vec<egui::Pos2> = (0..=steps).map(|i| {
            let a = start + std::f32::consts::TAU * shown * i as f32 / steps as f32;
            c + egui::vec2(a.cos(), a.sin()) * r
        }).collect();
        painter.add(egui::Shape::line(points, egui::Stroke::new(10.0, if over { th.danger } else { th.accent })));
    }
    let pct = format!("{}%", (fraction * 100.0).round());
    painter.text(c, egui::Align2::CENTER_CENTER, pct, egui::FontId::new(17.0, Weight::Bold.family()), th.text);
}

/// daily goal: type kcal | work it out from the body (mifflin-st jeor)
struct GoalForm {
    numbers: [String; 4],
    weight: String,
    height: String,
    age: String,
    female: bool,
    activity: usize,
    aim: usize,
    error: String,
}

const ACTIVITY: [(f64, &str); 4] = [(1.2, "Mostly sitting"), (1.375, "Light exercise"), (1.55, "Active"), (1.725, "Very active")];

impl GoalForm {
    fn new(goal: Option<Macros>) -> Self {
        Self { numbers: goal.map(|g| [g.kcal, g.protein, g.carbs, g.fat].map(shown)).unwrap_or_default(), weight: String::new(),
               height: String::new(), age: String::new(), female: true, activity: 1, aim: 1, error: String::new() }
    }

    /// true = closed
    fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> bool {
        let mut action = None;
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::new("quire-goal-dialog"), &t("Daily goal")).show_with_footer(ctx, th, |ui| {
            ui.label(w::text(t("Work it out"), 16.0, th.text, Weight::SemiBold));
            ui.horizontal(|ui| {
                for (label, v) in [(t("Weight kg"), &mut self.weight), (t("Height cm"), &mut self.height), (t("Age"), &mut self.age)] {
                    ui.vertical(|ui| {
                        ui.label(w::text(label, 13.0, th.muted, Weight::Medium));
                        ui.add(egui::TextEdit::singleline(v).desired_width(78.0));
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                if w::filter_chip(ui, th, &t("Female"), self.female) { self.female = true; }
                if w::filter_chip(ui, th, &t("Male"), !self.female) { self.female = false; }
            });
            ui.horizontal_wrapped(|ui| {
                for (i, (_, name)) in ACTIVITY.iter().enumerate() {
                    if w::filter_chip(ui, th, &t(name), self.activity == i) { self.activity = i; }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (i, name) in ["Lose weight", "Keep my weight", "Gain weight"].iter().enumerate() {
                    if w::filter_chip(ui, th, &t(name), self.aim == i) { self.aim = i; }
                }
            });
            if f::inline_button(ui, th, &t("Work out my goal"), Kind::Tonal) {
                let body = match (num(&self.weight), num(&self.height), self.age.trim().parse::<u32>().ok()) {
                    (Some(weight_kg), Some(height_cm), Some(age)) => Some(Body { weight_kg, height_cm, age,
                        sex: if self.female { Sex::Female } else { Sex::Male }, activity: ACTIVITY[self.activity].0,
                        aim: [Aim::Lose, Aim::Keep, Aim::Gain][self.aim] }),
                    _ => None,
                };
                match body.map(|b| s.meals.goal_from_body(&b)) {
                    Some(Ok(g)) => {
                        self.numbers = [g.kcal, g.protein, g.carbs, g.fat].map(shown);
                        self.error.clear();
                    }
                    Some(Err(e)) => self.error = t(&e.to_string()),
                    None => self.error = t("Check weight, height and age."),
                }
            }
            ui.add_space(6.0);
            ui.label(w::text(t("Or type it"), 16.0, th.text, Weight::SemiBold));
            ui.horizontal(|ui| {
                for (i, label) in [t("kcal"), t("Protein g"), t("Carbs g"), t("Fat g")].iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.label(w::text(label, 13.0, th.muted, Weight::Medium));
                        let r = ui.add(egui::TextEdit::singleline(&mut self.numbers[i]).desired_width(78.0));
                        // kcal alone -> fill the rest
                        if i == 0 && r.lost_focus() && self.numbers[1..].iter().all(|n| n.trim().is_empty()) {
                            if let Some(k) = num(&self.numbers[0]) {
                                let g = crate::application::meals::MealService::goal_from_kcal(k);
                                self.numbers = [g.kcal, g.protein, g.carbs, g.fat].map(shown);
                            }
                        }
                    });
                }
            });
            ui.label(w::text(t("A rough guide, not medical advice."), 13.0, th.muted, Weight::Regular));
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            action = f::dialog_buttons(ui, th, &[(&t("Remove goal"), Kind::Text), (&t("Cancel"), Kind::Text), (&t("Save"), Kind::Filled)]);
        });
        match action {
            Some(0) => {
                let _ = s.meals.set_goal(None);
                true
            }
            Some(1) => true,
            Some(_) => {
                let v: Vec<Option<f64>> = self.numbers.iter().map(|n| num(n)).collect();
                match v[..] {
                    [Some(kcal), Some(protein), Some(carbs), Some(fat)] if kcal > 0.0 => match s.meals.set_goal(Some(Macros { kcal, protein, carbs, fat })) {
                        Ok(()) => true,
                        Err(e) => {
                            self.error = t(&e.to_string());
                            false
                        }
                    },
                    _ => {
                        self.error = t("Fill in calories and nutrients.");
                        false
                    }
                }
            }
            None => out.dismissed,
        }
    }
}

fn bought_set(s: &Services, start: NaiveDate) -> std::collections::HashSet<String> {
    s.meals.bought(start).into_iter().collect()
}
