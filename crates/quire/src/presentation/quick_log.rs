//! quick log on Today: water, going to bed / woke up, medicine taken; one click each + Undo (= python `views/quick_log.py`)

use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::format::fmt_min;
use super::i18n::{t, tf};
use crate::application::services::Services;

enum Undo {
    Water,
    Sleep,
    Woke(chrono::NaiveDate),
    Dose(i64, chrono::NaiveDate, i32),
}

#[derive(Default)]
pub struct QuickLog {
    status: String,
    undo: Option<Undo>,
    said_at: f64,
}

fn litres(ml: i64) -> String {
    format!("{:.1}", ml as f64 / 1000.0)
}

impl QuickLog {
    fn say(&mut self, ui: &Ui, text: String, undo: Option<Undo>) {
        self.status = text;
        self.undo = undo;
        self.said_at = ui.input(|i| i.time);
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        if !self.status.is_empty() && ui.input(|i| i.time) - self.said_at > 20.0 {
            self.status.clear();
            self.undo = None;
        }
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Quick log"), 18.0, th.text, Weight::SemiBold));
            ui.add_space(6.0);
            let water = s.water.overview(None).ok();
            let glass = s.water.profile().glass_ml;
            let water_label = match &water {
                Some(o) if o.goal.is_some() => tf("Water\n{drunk} / {goal} l", &[("drunk", &litres(o.drunk)), ("goal", &litres(o.goal.unwrap_or(0)))]),
                Some(o) => tf("Water\n{drunk} l", &[("drunk", &litres(o.drunk))]),
                None => t("Water"),
            };
            let since = s.sleep.asleep_since();
            let sleep_label = if since.is_none() { t("Sleep\ngoing to bed") } else { t("Sleep\nwoke up") };
            let pending = s.medicine.pending().unwrap_or_default();
            let med_label = match pending.first() {
                Some(d) => tf("Took\n{name}", &[("name", &d.name)]),
                None => t("Medicines\nnone due"),
            };
            // 3 equal tiles: caption + value (were pills of uneven size, text cut)
            let cell = |ui: &mut Ui, label: &str, glyph: &'static str, enabled: bool| -> bool {
                let (caption, value) = label.split_once('\n').unwrap_or((label, ""));
                w::action_tile(ui, th, glyph, caption, value, enabled)
            };
            let mut hits = [false; 3];
            if ui.available_width() < 420.0 {
                // phone 320dp: 3 cols ~85 px => captions cut -> stack full width
                hits[0] = cell(ui, &water_label, "drop", true);
                hits[1] = cell(ui, &sleep_label, "moon", true);
                hits[2] = cell(ui, &med_label, "pill", !pending.is_empty());
            } else {
                ui.columns(3, |c| {
                    hits[0] = cell(&mut c[0], &water_label, "drop", true);
                    hits[1] = cell(&mut c[1], &sleep_label, "moon", true);
                    hits[2] = cell(&mut c[2], &med_label, "pill", !pending.is_empty());
                });
            }
            ui.scope(|ui| {
                if hits[0] {
                    match s.water.add(glass, None) {
                        Ok(()) => self.say(ui, tf("Logged {ml} ml of water.", &[("ml", &glass.to_string())]), Some(Undo::Water)),
                        Err(e) => self.say(ui, t(&e.to_string()), None),
                    }
                }
                if hits[1] {
                    if since.is_none() {
                        match s.sleep.go_to_sleep() {
                            Ok(()) => self.say(ui, t("Good night. Press Woke up in the morning."), Some(Undo::Sleep)),
                            Err(e) => self.say(ui, t(&e.to_string()), None),
                        }
                    } else {
                        match s.sleep.wake_up() {
                            Ok(log) => self.say(ui, t("Good morning. Your night is in the Sleep page."), Some(Undo::Woke(log.day))),
                            Err(e) => self.say(ui, t(&e.to_string()), None),
                        }
                    }
                }
                if hits[2] {
                    if let Some(d) = pending.first() {
                        match s.medicine.mark(d.medicine_id, d.day, d.planned, true) {
                            Ok(()) => self.say(ui, tf("{name} ticked as taken.", &[("name", &d.name)]), Some(Undo::Dose(d.medicine_id, d.day, d.planned))),
                            Err(e) => self.say(ui, t(&e.to_string()), None),
                        }
                    }
                }
            });
            if let Some(d) = pending.first() {
                ui.label(w::text(tf("{name} {dose}, due at {time}", &[("name", &d.name), ("dose", &d.dose),
                    ("time", &fmt_min(d.planned.max(0)))]).trim().to_string(), 15.0, th.muted, Weight::Regular));
            }
            ui.horizontal_wrapped(|ui| {
                let hint = if cfg!(target_os = "android") { t("One tap logs it; you can undo it here.") } else { t("One click logs it; you can undo it here.") };
                let text = if self.status.is_empty() { hint } else { self.status.clone() };
                ui.label(w::text(text, 15.0, th.muted, Weight::Medium));
                if self.undo.is_some() && f::inline_button(ui, th, &t("Undo"), Kind::Text) {
                    let r = match self.undo.take() {
                        Some(Undo::Water) => s.water.undo_last(None),
                        Some(Undo::Sleep) => s.sleep.cancel_going_to_sleep(),
                        Some(Undo::Woke(day)) => s.sleep.delete(day),
                        Some(Undo::Dose(id, day, planned)) => s.medicine.unmark(id, day, planned),
                        None => Ok(()),
                    };
                    let _ = r;
                    self.status = t("Undone.");
                }
            });
        });
        if !self.status.is_empty() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(5));
        }
    }
}
