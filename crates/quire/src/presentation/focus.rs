//! focus: pomodoro ring, what you're on (task | project), controls, focus block, today/week stats, durations
//! (= python `views/focus.py`); the window ticks the timer every frame while it runs

use egui::{Align2, Pos2, Sense, Stroke, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::format::fmt_duration;
use super::i18n::{c, t, tf};
use crate::application::services::Services;
use crate::domain::focus::Phase;

fn phase_name(p: Phase) -> String {
    match p {
        Phase::Work => t("Focus"),
        Phase::ShortBreak => t("Short break"),
        Phase::LongBreak => t("Long break"),
    }
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).ceil() as i64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub struct FocusPage {
    project: String,
    block_minutes: i64,
    notice: Notice,
}

impl Default for FocusPage {
    fn default() -> Self {
        Self { project: String::new(), block_minutes: 120, notice: Notice::default() }
    }
}

impl FocusPage {
    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        page_title(ui, th, &t("Focus"), "");
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        let state = s.focus.state();
        if state.running {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            w::card(ui, th, |ui| {
                // ring
                let narrow = ui.available_width() < 560.0;
                // phone: smaller ring => "Focusing on" stays on screen
                let side = if narrow && ui.ctx().content_rect().height() < 900.0 { 200.0 } else { 240.0_f32 }.min(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    let p = ui.painter().clone(); // no clip: ring stroke was cut flat at the sides
                    let c = rect.center();
                    let r = side / 2.0 - 16.0;
                    p.circle_stroke(c, r, Stroke::new(12.0, th.accent_soft));
                    let colour = if state.phase == Phase::Work { th.accent } else { th.success };
                    let n = 90;
                    let done = (state.progress.clamp(0.0, 1.0) * n as f64) as usize;
                    let pts: Vec<Pos2> = (0..=done).map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / n as f32 * std::f32::consts::TAU;
                        Pos2::new(c.x + r * a.cos(), c.y + r * a.sin())
                    }).collect();
                    if pts.len() > 1 {
                        p.add(egui::Shape::line(pts, Stroke::new(12.0, colour)));
                    }
                    p.text(c - Vec2::new(0.0, 10.0), Align2::CENTER_CENTER, clock(state.remaining_seconds), Weight::Bold.font(44.0), th.text);
                    let sub = tf("{phase} · round {round} of {rounds}", &[("phase", &phase_name(state.phase)),
                        ("round", &state.round.to_string()), ("rounds", &state.rounds.to_string())]);
                    let sub = if state.started && !state.running { format!("{sub} · {}", t("paused")) } else { sub };
                    p.text(c + Vec2::new(0.0, 30.0), Align2::CENTER_CENTER, sub, Weight::Medium.font(14.0), th.muted);
                });
                ui.add_space(8.0);
                let label = if state.running { t("Pause") } else if state.started { t("Resume") } else { c("button", "Start") };
                if narrow {
                    // phone: big start | pause, rest under it
                    if w::button(ui, th, &label, None, Kind::Filled, 56.0) {
                        s.focus.toggle();
                    }
                }
                // row centred under ring <- left-aligned row looked lopsided ; width = last frame's
                let row_key = ui.scope_id().with("focus-row-w");
                let last: f32 = ui.data(|d| d.get_temp(row_key)).unwrap_or(0.0);
                let row = ui.horizontal_wrapped(|ui| {
                    // last = 0 (first frame | wrapped) -> no pad <- pad avail/2 forced wrap, stuck wrapped @ ru
                    if last > 0.0 {
                        ui.add_space(((ui.available_width() - last) / 2.0).max(0.0));
                    }
                    let left = ui.cursor().left();
                    if !narrow && f::inline_button(ui, th, &label, Kind::Filled) {
                        s.focus.toggle();
                    }
                    if f::inline_button(ui, th, &t("Skip to the next phase"), Kind::Tonal) {
                        if let Err(e) = s.focus.skip() { self.notice.fail(t(&e.to_string())) }
                    }
                    if f::inline_button(ui, th, &t("Reset the cycle"), Kind::Text) {
                        if let Err(e) = s.focus.reset() { self.notice.fail(t(&e.to_string())) }
                    }
                    ui.min_rect().right() - left
                });
                let width = if row.response.rect.height() > 60.0 { 0.0 } else { row.inner }; // wrapped -> no centring
                ui.data_mut(|d| d.insert_temp(row_key, width));
                if let Some(left) = state.block_left_seconds {
                    ui.label(w::text(tf("Focus block on: {time} left. It goes into your week when it ends.",
                        &[("time", &fmt_duration((left / 60.0).ceil() as i32))]), 15.0, th.muted, Weight::Medium));
                }
            });
            w::card(ui, th, |ui| {
                ui.label(w::text(t("Focusing on"), 18.0, th.text, Weight::SemiBold));
                let current = s.focus.focus_task().ok().flatten();
                let project = s.focus.focus_project();
                let now_on = current.as_ref().map(|t| t.title.clone()).unwrap_or(project.clone());
                // one row: dropdown of tasks + recent projects | type a new project (chips wrapped to 2 rows)
                let shown = if now_on.is_empty() { t("Pick a task or type a project…") } else { now_on.clone() };
                ui.horizontal_wrapped(|ui| {
                    f::select(ui, th, "focus-on", &shown, ui.available_width().min(340.0), |ui| {
                        for item in s.focus.candidate_tasks(7).unwrap_or_default().into_iter().take(12) {
                            let chosen = current.as_ref().is_some_and(|c| c.id == item.task.id);
                            if f::select_item(ui, th, &item.task.title, chosen) {
                                if let Err(e) = s.focus.set_focus_task(item.task.id) { self.notice.fail(t(&e.to_string())) }
                            }
                        }
                        for name in s.focus.recent_projects(4).unwrap_or_default() {
                            if f::select_item(ui, th, &name, current.is_none() && project == name) {
                                if let Err(e) = s.focus.set_focus_project(&name) { self.notice.fail(t(&e.to_string())) }
                            }
                        }
                    });
                    let typed = super::common::sized_field(ui, th, &mut self.project, &t("New project"), 220.0);
                    let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    // filled only once typed
                    let kind = if self.project.trim().is_empty() { Kind::Tonal } else { Kind::Filled };
                    if (f::inline_button(ui, th, &t("OK"), kind) || enter) && !self.project.trim().is_empty() {
                        if let Err(e) = s.focus.set_focus_project(&self.project) { self.notice.fail(t(&e.to_string())) }
                        self.project.clear();
                    }
                });
            });
            w::card(ui, th, |ui| {
                ui.label(w::text(t("Start a focus block"), 18.0, th.text, Weight::SemiBold));
                ui.horizontal_wrapped(|ui| {
                    ui.label(w::text(t("Focus for"), 15.0, th.muted, Weight::Medium));
                    for m in [60_i64, 90, 120, 180] {
                        if w::filter_chip(ui, th, &fmt_duration(m as i32), self.block_minutes == m) {
                            self.block_minutes = m;
                        }
                    }
                });
                if let Ok(plan) = s.focus.block_plan(self.block_minutes) {
                    let rounds = plan.iter().filter(|(p, _)| *p == Phase::Work).count();
                    let breaks: i64 = plan.iter().filter(|(p, _)| *p != Phase::Work).map(|(_, m)| m).sum();
                    ui.label(w::text(tf("{rounds} focus rounds with {breaks} min of breaks in between.",
                        &[("rounds", &rounds.to_string()), ("breaks", &breaks.to_string())]), 14.0, th.muted, Weight::Regular));
                }
                let label = if s.focus.state().block_left_seconds.is_some() { t("Restart the block") } else { t("Start a focus block") };
                if f::inline_button(ui, th, &label, Kind::Filled) {
                    if let Err(e) = s.focus.start_block(self.block_minutes) { self.notice.fail(t(&e.to_string())) }
                }
            });
            if let Ok(st) = s.focus.stats() {
                w::card(ui, th, |ui| {
                    ui.label(w::text(t("Today"), 18.0, th.text, Weight::SemiBold));
                    if st.today_sessions == 0 {
                        ui.label(w::text(t("No focus sessions yet today"), 15.0, th.muted, Weight::Regular));
                    } else {
                        ui.label(w::text(tf("{duration} of focus", &[("duration", &fmt_duration(st.today_minutes as i32))]), 16.0, th.text, Weight::Medium));
                        for (name, minutes) in &st.today_by_project {
                            ui.label(w::text(format!("{name} · {}", fmt_duration(*minutes as i32)), 14.0, th.muted, Weight::Regular));
                        }
                    }
                    ui.label(w::text(tf("This week: {sessions}, {duration}", &[("sessions", &st.week_sessions.to_string()),
                        ("duration", &fmt_duration(st.week_minutes as i32))]), 14.0, th.muted, Weight::Medium));
                });
            }
            w::card(ui, th, |ui| {
                ui.label(w::text(t("Timer"), 18.0, th.text, Weight::SemiBold));
                let mut st = s.focus.settings_data();
                let mut changed = false;
                for (label, value, lo, hi) in [(t("Focus"), &mut st.work_minutes, 5_i64, 120_i64),
                                               (t("Short break"), &mut st.short_break_minutes, 1, 30),
                                               (t("Long break"), &mut st.long_break_minutes, 5, 60)] {
                    match stepper_row(ui, th, &label, &tf("{m} min", &[("m", &value.to_string())])) {
                        -1 if *value > lo => { *value -= 5.min(*value - lo).max(1); changed = true; }
                        1 if *value < hi => { *value += 5.min(hi - *value).max(1); changed = true; }
                        _ => {}
                    }
                }
                match stepper_row(ui, th, &t("Rounds before a long break"), &st.rounds.to_string()) {
                    -1 if st.rounds > 1 => { st.rounds -= 1; changed = true; }
                    1 if st.rounds < 8 => { st.rounds += 1; changed = true; }
                    _ => {}
                }
                if w::switch_row(ui, th, &t("Start the next phase automatically"), st.auto_continue) {
                    st.auto_continue = !st.auto_continue;
                    changed = true;
                }
                if changed {
                    match s.focus.save_settings(&st) {
                        Ok(()) => self.notice.say(t("New durations apply from the next phase.")),
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
            });
        });
    }
}

/// label left (wraps) | − value + right ; ret -1 | 0 | 1
fn stepper_row(ui: &mut Ui, th: &Tokens, label: &str, value: &str) -> i32 {
    let mut step = 0;
    ui.horizontal(|ui| {
        // controls ~ 190 px => label gets rest, wraps on phone
        let label_width = (ui.available_width() - 190.0).max(80.0);
        ui.allocate_ui_with_layout(egui::vec2(label_width, 0.0), egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
            ui.set_width(label_width);
            ui.label(w::text(label, 15.0, th.muted, Weight::Medium));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if f::inline_button(ui, th, "+", Kind::Tonal) { step = 1; }
            ui.label(w::text(value, 15.0, th.text, Weight::SemiBold));
            if f::inline_button(ui, th, "−", Kind::Tonal) { step = -1; }
        });
    });
    step
}
