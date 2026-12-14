//! health: sleep | water | medicine, one segmented page (= python `views/health.py` + sleep.py, water.py, medicine.py)

use chrono::{Datelike, NaiveDate};
use egui::{Align2, CornerRadius, Pos2, Rect, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::format::{fmt_duration, fmt_min};
use super::i18n::{t, tf, weekday_short};
use crate::application::services::Services;
use crate::domain::medicine::Medicine;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Sleep,
    Water,
    Medicine,
}

/// add | edit a medicine
struct MedicineForm {
    id: Option<i64>,
    name: String,
    dose: String,
    times: String,
    weekdays: Vec<u8>,
    notes: String,
    error: String,
}

impl MedicineForm {
    fn from(m: Option<&Medicine>) -> Self {
        match m {
            Some(m) => Self { id: m.id, name: m.name.clone(), dose: m.dose.clone(),
                times: m.times.iter().map(|x| fmt_min(*x)).collect::<Vec<_>>().join(", "), weekdays: m.weekdays.clone(),
                notes: m.notes.clone(), error: String::new() },
            None => Self { id: None, name: String::new(), dose: String::new(), times: String::new(), weekdays: Vec::new(),
                notes: String::new(), error: String::new() },
        }
    }
}

/// "8:00, 20:30" -> minutes; None if any part isn't a time
pub fn parse_times(text: &str) -> Option<Vec<i32>> {
    let mut out = Vec::new();
    for part in text.split([',', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let (h, m) = part.split_once([':', '.']).unwrap_or((part, "0"));
        let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
        if !(0..24).contains(&h) || !(0..60).contains(&m) {
            return None;
        }
        out.push(h * 60 + m);
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

pub struct HealthPage {
    pub part: Part,
    notice: Notice,
    medicine_form: Option<MedicineForm>,
    other_ml: String,
    height: String,
    weight: String,
    profile_loaded: bool,
    /// log a night by hand (= python sleep "Log a night"): woke-up day, loaded on change
    night: Option<crate::domain::sleep::SleepLog>,
    night_picking: bool,
}

impl Default for HealthPage {
    fn default() -> Self {
        Self { part: Part::Sleep, notice: Notice::default(), medicine_form: None, other_ml: String::new(), height: String::new(),
            weight: String::new(), profile_loaded: false, night: None, night_picking: false }
    }
}

/// bars for the last days: (label, value, goal-reached)
fn bars(ui: &mut Ui, th: &Tokens, values: &[(String, f32, bool)], height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height + 22.0), Sense::hover());
    let p = ui.painter_at(rect);
    let max = values.iter().map(|v| v.1).fold(1.0_f32, f32::max);
    let n = values.len().max(1) as f32;
    let slot = rect.width() / n;
    for (i, (label, v, ok)) in values.iter().enumerate() {
        let x = rect.left() + i as f32 * slot;
        let h = (v / max) * height;
        let bar = Rect::from_min_max(Pos2::new(x + slot * 0.2, rect.top() + height - h), Pos2::new(x + slot * 0.8, rect.top() + height));
        p.rect_filled(bar, CornerRadius::same(6), if *ok { th.accent } else { th.accent_soft });
        p.text(Pos2::new(x + slot / 2.0, rect.bottom()), Align2::CENTER_BOTTOM, label, Weight::Medium.font(12.0), th.muted);
    }
}

impl HealthPage {
    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        page_title(ui, th, &t("Health"), "");
        ui.add_space(6.0);
        let names = [t("Sleep"), t("Water"), t("Medicines")];
        let at = match self.part { Part::Sleep => 0, Part::Water => 1, Part::Medicine => 2 };
        ui.allocate_ui(Vec2::new(420.0_f32.min(ui.available_width()), 48.0), |ui| {
            if let Some(i) = w::segmented(ui, th, &[&names[0], &names[1], &names[2]], at) {
                self.part = [Part::Sleep, Part::Water, Part::Medicine][i];
            }
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.part {
            Part::Sleep => self.sleep(ui, th, s),
            Part::Water => self.water(ui, th, s),
            Part::Medicine => self.medicine(ui, th, s),
        });
        if let Some(form) = &mut self.medicine_form {
            if medicine_dialog(ui.ctx(), th, s, form) {
                self.medicine_form = None;
            }
        }
    }

    fn fail(&mut self, e: impl std::fmt::Display) {
        self.notice.fail(t(&e.to_string()));
    }

    // ---- sleep ----

    fn sleep(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let Ok(o) = s.sleep.overview(14) else { return };
        w::hero(ui, th, |ui| {
            match o.asleep_since {
                Some(since) => {
                    ui.label(w::text(tf("Asleep since {time}. Tap when you're up.", &[("time", &fmt_min(since))]), 18.0, th.text, Weight::SemiBold));
                    ui.add_space(6.0);
                    if f::inline_button(ui, th, &t("I'm awake"), Kind::Filled) {
                        if let Err(e) = s.sleep.wake_up() { self.fail(e) }
                    }
                }
                None => {
                    ui.label(w::text(tf("Be asleep by {time} to wake at {wake}.", &[("time", &fmt_min(o.bedtime_goal)), ("wake", &fmt_min(o.wake_goal))]),
                        18.0, th.text, Weight::SemiBold));
                    ui.label(w::text(t("Tap when you go to bed, and again when you wake: no typing."), 14.0, th.muted, Weight::Regular));
                    ui.add_space(6.0);
                    if f::inline_button(ui, th, &t("I'm going to sleep"), Kind::Filled) {
                        if let Err(e) = s.sleep.go_to_sleep() { self.fail(e) }
                    }
                }
            }
        });
        if let Some(last) = &o.last_night {
            w::card(ui, th, |ui| {
                ui.label(w::text(tf("Last night: {time} ({start} to {end}).", &[("time", &fmt_duration(last.minutes())),
                    ("start", &fmt_min(last.asleep)), ("end", &fmt_min(last.woke))]), 16.0, th.text, Weight::SemiBold));
                ui.label(w::text(t("How did you sleep?"), 14.0, th.muted, Weight::Medium));
                ui.horizontal_wrapped(|ui| {
                    for q in 1..=5u8 {
                        if w::filter_chip(ui, th, &q.to_string(), last.quality == Some(q)) {
                            if let Err(e) = s.sleep.rate(last.day, q) { self.fail(e) }
                        }
                    }
                    ui.label(w::text(t("1 is awful, 5 is great"), 15.0, th.muted, Weight::Regular));
                });
            });
        }
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Last two weeks"), 18.0, th.text, Weight::SemiBold));
            if o.nights.is_empty() {
                w::empty_state(ui, th, "moon", &t("Nothing logged in the last two weeks."), None);
                return;
            }
            let goal = (o.goal_hours * 60.0) as f32;
            let values: Vec<(String, f32, bool)> = o.days.iter().map(|(d, log)| {
                let m = log.as_ref().map(|l| l.minutes() as f32).unwrap_or(0.0);
                (d.day().to_string(), m, m >= goal * 0.9)
            }).collect();
            bars(ui, th, &values, 110.0);
            ui.add_space(6.0);
            ui.label(w::text(tf("Average {time} a night", &[("time", &fmt_duration(o.average_minutes))]), 15.0, th.text, Weight::Medium));
            ui.label(w::text(tf("{enough} of {count} nights reached your goal", &[("enough", &o.enough.to_string()),
                ("count", &o.nights.len().to_string())]), 14.0, th.muted, Weight::Regular));
            if let Some(q) = o.average_quality {
                ui.label(w::text(tf("average quality {value:.1f} of 5", &[("value:.1f", &format!("{q:.1}"))]), 14.0, th.muted, Weight::Regular));
            }
            let m = o.bedtime_spread.to_string();
            let regular = match o.regularity {
                "steady" => t("Your bedtimes are steady."),
                "mixed" => tf("Your bedtimes wander a bit (about {m} min).", &[("m", &m)]),
                "irregular" => tf("Your bedtimes are all over the place (about {m} min). A fixed time helps most.", &[("m", &m)]),
                _ => String::new(),
            };
            if !regular.is_empty() {
                ui.label(w::text(regular, 14.0, th.muted, Weight::Regular));
            }
            let mut more = Vec::new();
            if o.shortfall_minutes > 0 {
                more.push(tf("{time} short in total", &[("time", &fmt_duration(o.shortfall_minutes))]));
            }
            if let Some(b) = o.average_bedtime {
                more.push(tf("usually asleep around {time}", &[("time", &fmt_min(b))]));
            }
            if !more.is_empty() {
                ui.label(w::text(more.join(" · "), 14.0, th.muted, Weight::Regular));
            }
            if o.streak >= 2 {
                ui.label(w::text(tf("{n} nights in a row on goal.", &[("n", &o.streak.to_string())]), 14.0, th.text, Weight::Medium));
            }
            if let Some(prev) = o.last_week_average {
                let change = o.average_minutes - prev;
                if change.abs() >= 10 {
                    ui.label(w::text(tf("{time} {more} a night than the week before.", &[("time", &fmt_duration(change.abs())),
                        ("more", &if change > 0 { t("more") } else { t("less") })]), 14.0, th.muted, Weight::Regular));
                }
            }
            if let (Some(a), Some(b)) = (o.focus_after_enough, o.focus_after_short) {
                ui.label(w::text(tf("You focus {a} min on days after a full night, {b} min after a short one.", &[("a", &a.to_string()), ("b", &b.to_string())]),
                    14.0, th.muted, Weight::Regular));
            }
        });
        self.log_night(ui, th, s);
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Your goal"), 18.0, th.text, Weight::SemiBold));
            let (mut hours, mut wake) = s.sleep.goal();
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(w::text(t("Hours of sleep"), 15.0, th.muted, Weight::Medium));
                if f::inline_button(ui, th, "−", Kind::Tonal) && hours > 5.0 { hours -= 0.5; changed = true; }
                ui.label(w::text(format!("{hours:.1}"), 16.0, th.text, Weight::SemiBold));
                if f::inline_button(ui, th, "+", Kind::Tonal) && hours < 11.0 { hours += 0.5; changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Wake up at"), 15.0, th.muted, Weight::Medium));
                if f::time_picker(ui, th, &mut wake, 15) { changed = true; }
            });
            if changed {
                if let Err(e) = s.sleep.save_goal(hours, wake) { self.fail(e) }
            }
            let on = s.sleep.remind_enabled();
            if w::switch_row(ui, th, &t("Remind me before bedtime"), on) {
                if let Err(e) = s.sleep.set_remind(!on) { self.fail(e) }
            }
        });
    }

    fn log_night(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        use crate::domain::sleep::SleepLog;
        let today = s.planner.today();
        let mut n = self.night.take().unwrap_or_else(|| s.sleep.night(today).ok().flatten()
            .unwrap_or(SleepLog { day: today, asleep: 23 * 60, woke: 7 * 60, quality: None, note: String::new() }));
        let day_before = n.day;
        let mut save = false;
        let mut delete = false;
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Log a night"), 18.0, th.text, Weight::SemiBold));
            ui.horizontal(|ui| {
                ui.label(w::text(t("Woke up on"), 15.0, th.muted, Weight::Medium));
                super::timetable::day_button(ui, th, &mut n.day, &mut self.night_picking, today, "sleep-night-day");
            });
            ui.add_space(6.0);
            // two pickers side by side, each with its label above (labels never float beside a tall picker)
            ui.horizontal_top(|ui| {
                // phone: 40 gap => 2 pickers past card edge
                ui.spacing_mut().item_spacing.x = if ui.available_width() < 420.0 { 12.0 } else { 40.0 };
                ui.vertical(|ui| {
                    ui.label(w::text(t("Fell asleep"), 15.0, th.muted, Weight::SemiBold));
                    f::time_picker(ui, th, &mut n.asleep, 5);
                });
                ui.vertical(|ui| {
                    ui.label(w::text(t("Woke up"), 15.0, th.muted, Weight::SemiBold));
                    f::time_picker(ui, th, &mut n.woke, 5);
                });
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(w::text(t("Quality"), 15.0, th.muted, Weight::SemiBold));
                // 1..5 as one even row of round buttons (chips had uneven widths)
                for q in 1..=5u8 {
                    let on = n.quality == Some(q);
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::click());
                    let p = ui.painter_at(rect);
                    p.circle_filled(rect.center(), 20.0, if on { th.accent } else if r.hovered() { th.hover } else { th.raised });
                    if !on {
                        p.circle_stroke(rect.center(), 20.0, egui::Stroke::new(1.0, th.border));
                    }
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, q.to_string(), Weight::SemiBold.font(16.0), if on { th.on_accent } else { th.text });
                    if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        n.quality = if on { None } else { Some(q) };
                    }
                }
            });
            f::field(ui, th, &t("Note"), &mut n.note, &t("How was it? (optional)"));
            ui.horizontal_wrapped(|ui| {
                if f::inline_button(ui, th, &t("Save night"), Kind::Filled) {
                    save = true;
                }
                if s.sleep.night(n.day).ok().flatten().is_some() && f::inline_button(ui, th, &t("Delete"), Kind::Text) {
                    delete = true;
                }
                ui.label(w::text(tf("Slept {time}", &[("time", &fmt_duration(n.minutes()))]), 14.0, th.muted, Weight::Regular));
            });
        });
        if n.day != day_before {
            // another day picked: show what's logged for it
            n = s.sleep.night(n.day).ok().flatten().unwrap_or(SleepLog { day: n.day, ..n });
        }
        if save {
            if let Err(e) = s.sleep.save(&n) { self.fail(e) }
        }
        if delete {
            if let Err(e) = s.sleep.delete(n.day) { self.fail(e) }
        }
        self.night = Some(n);
    }

    // ---- water ----

    fn water(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let Ok(o) = s.water.overview(None) else { return };
        if !self.profile_loaded {
            self.height = o.profile.height_cm.map(|v| format!("{v}")).unwrap_or_default();
            self.weight = o.profile.weight_kg.map(|v| format!("{v}")).unwrap_or_default();
            self.profile_loaded = true;
        }
        w::hero(ui, th, |ui| {
            match o.goal {
                Some(goal) => {
                    ui.label(w::text(tf("You've had {drunk} of {goal} ml today.", &[("drunk", &o.drunk.to_string()), ("goal", &goal.to_string())]),
                        20.0, th.text, Weight::Bold));
                    w::progress(ui, th, egui::Id::new("water-progress"), (o.drunk as f32 / goal.max(1) as f32).min(1.0), th.accent, 10.0);
                    let left = goal - o.drunk;
                    let line = if left <= 0 { t("Goal reached. Nice.") }
                        else if o.expected > o.drunk + 100 { tf("About {ml} ml behind where you'd be by now.", &[("ml", &(o.expected - o.drunk).to_string())]) }
                        else { tf("{left} ml to go", &[("left", &left.to_string())]) };
                    ui.label(w::text(line, 15.0, th.muted, Weight::Medium));
                }
                None => {
                    ui.label(w::text(tf("{drunk} ml today", &[("drunk", &o.drunk.to_string())]), 20.0, th.text, Weight::Bold));
                    ui.label(w::text(t("Set your height and weight to get a daily goal"), 15.0, th.muted, Weight::Medium));
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let glass = o.profile.glass_ml;
                if f::inline_button(ui, th, &format!("{} · {glass} ml", t("One glass")), Kind::Filled) {
                    if let Err(e) = s.water.add(glass, None) { self.fail(e) }
                }
                super::common::sized_field(ui, th, &mut self.other_ml, &t("Any other amount"), 240.0);
                if f::inline_button(ui, th, &t("Add"), Kind::Tonal) {
                    match self.other_ml.trim().parse::<i64>() {
                        Ok(ml) if ml > 0 => match s.water.add(ml, None) { Ok(()) => self.other_ml.clear(), Err(e) => self.fail(e) },
                        _ => self.notice.fail(t("Any other amount")),
                    }
                }
                if !o.entries.is_empty() && f::inline_button(ui, th, &t("Undo"), Kind::Text) {
                    if let Err(e) = s.water.undo_last(None) { self.fail(e) }
                }
            });
        });
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Last seven days"), 18.0, th.text, Weight::SemiBold));
            let goal = o.goal.unwrap_or(0) as f32;
            let values: Vec<(String, f32, bool)> = o.week.iter()
                .map(|(d, ml)| (weekday_short(*d).to_string(), *ml as f32, goal > 0.0 && *ml as f32 >= goal)).collect();
            if o.week.iter().all(|(_, ml)| *ml == 0) {
                // all 0 -> blank chart = looked broken
                w::empty_state(ui, th, "drop", &t("Nothing drunk this week yet."), None);
            } else {
                bars(ui, th, &values, 100.0);
            }
            ui.label(w::text(tf("{ml} ml a day this week", &[("ml", &o.average.to_string())]), 14.0, th.muted, Weight::Medium));
            if o.goal.is_some() {
                ui.label(w::text(tf("{n} of the last 7 days on goal", &[("n", &o.on_goal.to_string())]), 14.0, th.muted, Weight::Medium));
                if o.streak > 1 {
                    ui.label(w::text(tf("{days} days in a row", &[("days", &o.streak.to_string())]), 14.0, th.muted, Weight::Medium));
                }
            }
        });
        if !o.entries.is_empty() {
            w::card(ui, th, |ui| {
                ui.label(w::text(t("Today"), 18.0, th.text, Weight::SemiBold));
                for (id, at, ml) in &o.entries {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(w::text(format!("{}  ·  {ml} ml", fmt_min(*at)), 15.0, th.text, Weight::Medium));
                        if f::inline_button(ui, th, &t("Remove this entry"), Kind::Text) {
                            if let Err(e) = s.water.delete(*id) { self.fail(e) }
                        }
                    });
                }
            });
        }
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Daily goal"), 18.0, th.text, Weight::SemiBold));
            ui.label(w::text(t("The goal comes from your body surface area, about 1.2 L per square metre."), 15.0, th.muted, Weight::Regular));
            ui.horizontal_wrapped(|ui| {
                ui.label(w::text(t("Height"), 15.0, th.muted, Weight::Medium));
                super::common::sized_field(ui, th, &mut self.height, "cm", 110.0);
                ui.label(w::text(t("Weight"), 15.0, th.muted, Weight::Medium));
                super::common::sized_field(ui, th, &mut self.weight, "kg", 110.0);
                if f::inline_button(ui, th, &t("Save"), Kind::Tonal) {
                    let mut p = o.profile.clone();
                    p.height_cm = self.height.trim().replace(',', ".").parse().ok();
                    p.weight_kg = self.weight.trim().replace(',', ".").parse().ok();
                    if let Err(e) = s.water.save_profile(&p) { self.fail(e) }
                }
            });
            if w::switch_row(ui, th, &t("Remind me when I fall behind"), o.profile.remind) {
                let mut p = o.profile.clone();
                p.remind = !p.remind;
                if let Err(e) = s.water.save_profile(&p) { self.fail(e) }
            }
            if o.profile.remind {
                let (mut start, mut end) = (o.profile.start, o.profile.end.min(24 * 60 - 1));
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label(w::text(t("Between"), 15.0, th.muted, Weight::Medium));
                    changed |= f::time_picker(ui, th, &mut start, 30);
                    ui.label(w::text(t("to"), 15.0, th.muted, Weight::Medium));
                    changed |= f::time_picker(ui, th, &mut end, 30);
                });
                if changed {
                    let mut p = o.profile.clone();
                    (p.start, p.end) = (start, end);
                    if let Err(e) = s.water.save_profile(&p) { self.fail(e) }
                }
            }
        });
    }

    // ---- medicine ----

    fn medicine(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let doses = s.medicine.day(None).unwrap_or_default();
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Today"), 18.0, th.text, Weight::SemiBold));
            if doses.is_empty() {
                w::empty_state(ui, th, "pill", &t("Nothing to take today."), None);
            }
            for d in &doses {
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, d.done && d.taken) {
                        let r = if d.done { s.medicine.unmark(d.medicine_id, d.day, d.planned) } else { s.medicine.mark(d.medicine_id, d.day, d.planned, true) };
                        if let Err(e) = r { self.fail(e) }
                    }
                    let when = if d.planned < 0 { t("no set time") } else { fmt_min(d.planned) };
                    let mut line = tf("{what}, at {time}", &[("what", &format!("{} {}", d.name, d.dose).trim().to_string()), ("time", &when)]);
                    if d.done && !d.taken {
                        line = format!("{line} · {}", t("skipped"));
                    } else if let (true, Some(at)) = (d.done, d.at) {
                        line = format!("{line} · {}", tf("taken at {time}", &[("time", &fmt_min(at))]));
                    } else if d.late {
                        line = format!("{line} · {}", t("late"));
                    }
                    let ink = if d.late && !d.done { th.danger } else { th.text };
                    ui.label(w::text(line, 15.0, ink, Weight::Medium));
                    if !d.done && f::inline_button(ui, th, &t("Skipped"), Kind::Text) {
                        if let Err(e) = s.medicine.mark(d.medicine_id, d.day, d.planned, false) { self.fail(e) }
                    }
                });
            }
            if let Ok((planned, taken)) = s.medicine.week() {
                if planned > 0 {
                    ui.label(w::text(tf("{taken} of {planned} taken this week", &[("taken", &taken.to_string()), ("planned", &planned.to_string())]),
                        14.0, th.muted, Weight::Medium));
                }
            }
        });
        w::card(ui, th, |ui| {
            let medicines = s.medicine.medicines().unwrap_or_default();
            ui.horizontal_wrapped(|ui| {
                ui.label(w::text(t("Your medicines"), 18.0, th.text, Weight::SemiBold));
                // empty list -> empty state owns the Add button (no twin)
                if !medicines.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if f::inline_button(ui, th, &t("Add medicine"), Kind::Filled) {
                            self.medicine_form = Some(MedicineForm::from(None));
                        }
                    });
                }
            });
            if medicines.is_empty() && w::empty_state(ui, th, "pill", &t("No medicines yet."), Some(&t("Add medicine"))) {
                self.medicine_form = Some(MedicineForm::from(None));
            }
            for m in medicines {
                let times = if m.times.is_empty() { t("no set time") } else { m.times.iter().map(|x| fmt_min(*x)).collect::<Vec<_>>().join(", ") };
                let detail = format!("{} · {times}", m.dose).trim_start_matches(" · ").to_string();
                if w::list_row(ui, th, "pill", &m.name, &detail, true) {
                    self.medicine_form = Some(MedicineForm::from(Some(&m)));
                }
            }
            ui.label(w::text(t("Quire only remembers what you tell it: it isn't medical advice, and it doesn't check doses."), 15.0, th.muted, Weight::Regular));
        });
    }
}

/// true = closed
fn medicine_dialog(ctx: &egui::Context, th: &Tokens, s: &Services, form: &mut MedicineForm) -> bool {
    let heading = if form.id.is_some() { t("Edit medicine") } else { t("New medicine") };
    let mut action = None;
    let editing = form.id.is_some();
    let error = form.error.clone();
    let out = f::Dialog::new(egui::Id::new("quire-medicine-dialog"), &heading).show_with_footer(ctx, th, |ui| {
        f::field(ui, th, &t("Name"), &mut form.name, &t("e.g. Vitamin D"));
        f::field(ui, th, &t("Dose"), &mut form.dose, &t("e.g. 1 tablet"));
        f::field(ui, th, &t("Times"), &mut form.times, &t("e.g. 8:00, 20:00"));
        ui.label(w::text(t("Days"), 15.0, th.muted, Weight::Medium));
        ui.horizontal_wrapped(|ui| {
            let monday = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap_or_default();
            for i in 0..7u8 {
                let on = form.weekdays.contains(&i);
                if w::filter_chip(ui, th, weekday_short(monday + chrono::Duration::days(i64::from(i))), on) {
                    if on { form.weekdays.retain(|d| *d != i) } else { form.weekdays.push(i); form.weekdays.sort_unstable() }
                }
            }
        });
        f::area(ui, th, &t("Notes"), &mut form.notes, &t("Notes (optional)"), 2);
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
            if let Some(id) = form.id {
                let _ = s.medicine.delete(id);
            }
            true
        }
        Some(1) => true,
        Some(_) => {
            let Some(times) = parse_times(&form.times) else {
                form.error = t("e.g. 8:00, 20:00");
                return false;
            };
            let mut m = form.id.and_then(|id| s.medicine.medicine(id).ok()).unwrap_or_else(|| Medicine::named(&form.name));
            m.name = form.name.trim().to_string();
            m.dose = form.dose.trim().to_string();
            m.times = times;
            m.weekdays = form.weekdays.clone();
            m.notes = form.notes.clone();
            match s.medicine.save(form.id, &m) {
                Ok(_) => true,
                Err(e) => {
                    form.error = t(&e.to_string());
                    false
                }
            }
        }
        None => out.dismissed,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_parse() {
        assert_eq!(super::parse_times("8:00, 20.30"), Some(vec![480, 1230]));
        assert_eq!(super::parse_times("25:00"), None);
        assert_eq!(super::parse_times(""), Some(vec![]));
    }
}
