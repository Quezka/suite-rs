//! work: this week / month (hours, gross, take-home), per job, upcoming shifts, job details (weekly schedule,
//! contract, tax model) and payslips (= python `views/work.py` + `dialogs.JobsDialog` pay/schedule tabs)

use chrono::{Datelike, NaiveDate};
use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::event_dialog::Outcome;
use super::format::{fmt_duration, fmt_min, relative_date};
use super::i18n::{month_name, t, tf, weekday_short};
use super::timetable::{JobsDialog, ShiftDialog};
use crate::application::services::Services;
use crate::application::work::{PatternInput, WorkSummary};
use crate::domain::model::Job;

fn money(v: Option<f64>) -> String {
    v.map(super::format::money).unwrap_or_else(|| "—".into())
}

fn weekday_name_short(i: u8) -> String {
    let monday = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap_or_default();
    weekday_short(monday + chrono::Duration::days(i64::from(i))).to_string()
}

/// one row of the weekly schedule being edited
#[derive(Clone)]
struct Row {
    weekday: u8,
    start: i32,
    end: i32,
    break_minutes: i32,
}

struct JobDetails {
    job: Job,
    rows: Vec<Row>,
    monthly: String,
    rate: String,
    error: String,
}

impl JobDetails {
    fn open(s: &Services, id: i64) -> Option<Self> {
        let job = s.work.job(id).ok()?;
        let today = s.planner.today();
        let rows = job.active_schedule(today).iter()
            .map(|p| Row { weekday: p.weekday, start: p.start, end: (p.start + p.duration) % (24 * 60), break_minutes: p.break_minutes }).collect();
        let monthly = job.monthly_pay.map(|v| format!("{v}")).unwrap_or_default();
        let rate = job.hourly_rate.map(|v| format!("{v}")).unwrap_or_default();
        Some(Self { job, rows, monthly, rate, error: String::new() })
    }

    /// true = closed
    fn ui(&mut self, ctx: &egui::Context, th: &Tokens, s: &Services) -> bool {
        let mut action = None;
        let heading = self.job.name.clone();
        let error = self.error.clone();
        let out = f::Dialog::new(egui::Id::new("quire-job-details"), &heading).show_with_footer(ctx, th, |ui| {
            ui.label(w::text(t("Weekly schedule"), 17.0, th.text, Weight::SemiBold));
            let mut remove = None;
            for (i, r) in self.rows.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    for d in 0..7u8 {
                        if w::filter_chip(ui, th, &weekday_name_short(d), r.weekday == d) {
                            r.weekday = d;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    f::time_picker(ui, th, &mut r.start, 15);
                    ui.label(w::text(t("to"), 15.0, th.muted, Weight::Medium));
                    f::time_picker(ui, th, &mut r.end, 15);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(w::text(t("Break"), 15.0, th.muted, Weight::Medium));
                    for b in [0, 15, 30, 60] {
                        if w::filter_chip(ui, th, &tf("{m} min", &[("m", &b.to_string())]), r.break_minutes == b) {
                            r.break_minutes = b;
                        }
                    }
                    if f::inline_button(ui, th, &t("Remove"), Kind::Text) {
                        remove = Some(i);
                    }
                });
                ui.separator();
            }
            if let Some(i) = remove {
                self.rows.remove(i);
            }
            if f::inline_button(ui, th, &t("Add a shift to the week"), Kind::Tonal) {
                let last = self.rows.last().cloned().unwrap_or(Row { weekday: 0, start: 9 * 60, end: 13 * 60, break_minutes: 0 });
                self.rows.push(Row { weekday: (last.weekday + 1) % 7, ..last });
            }
            ui.add_space(10.0);
            ui.label(w::text(t("Pay"), 17.0, th.text, Weight::SemiBold));
            ui.horizontal_wrapped(|ui| {
                if w::filter_chip(ui, th, &t("Hourly"), self.job.pay_mode != "monthly") { self.job.pay_mode = "hourly".into(); }
                if w::filter_chip(ui, th, &t("Monthly"), self.job.pay_mode == "monthly") { self.job.pay_mode = "monthly".into(); }
            });
            if self.job.pay_mode == "monthly" {
                f::field(ui, th, &t("Gross per month"), &mut self.monthly, "1200");
                ui.horizontal_wrapped(|ui| {
                    ui.label(w::text(t("Monthly payments a year"), 15.0, th.muted, Weight::Medium));
                    for n in [12u8, 13, 14] {
                        if w::filter_chip(ui, th, &n.to_string(), self.job.mensilities == n) { self.job.mensilities = n; }
                    }
                });
            } else {
                f::field(ui, th, &t("Gross per hour"), &mut self.rate, "9.50");
            }
            ui.add_space(10.0);
            ui.label(w::text(t("Tax"), 17.0, th.text, Weight::SemiBold));
            ui.horizontal_wrapped(|ui| {
                if w::filter_chip(ui, th, &t("Flat percentage"), self.job.tax_model != "italy") { self.job.tax_model = "flat".into(); }
                if w::filter_chip(ui, th, &t("Italian payslip (INPS + IRPEF)"), self.job.tax_model == "italy") { self.job.tax_model = "italy".into(); }
            });
            let percent = |ui: &mut Ui, label: &str, v: &mut f64| {
                ui.horizontal(|ui| {
                    ui.label(w::text(label, 15.0, th.muted, Weight::Medium));
                    ui.add(egui::DragValue::new(v).range(0.0..=60.0).speed(0.1).suffix(" %"));
                });
            };
            if self.job.tax_model == "italy" {
                percent(ui, &t("INPS"), &mut self.job.inps);
                percent(ui, &t("Regional and municipal surtax"), &mut self.job.addizionali);
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, self.job.fixed_term) { self.job.fixed_term = !self.job.fixed_term; }
                    ui.label(w::text(t("Fixed-term contract"), 15.0, th.text, Weight::Medium));
                });
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, self.job.cuneo) { self.job.cuneo = !self.job.cuneo; }
                    ui.label(w::text(t("Cuneo fiscale bonus"), 15.0, th.text, Weight::Medium));
                });
            } else {
                percent(ui, &t("Withheld"), &mut self.job.deductions);
            }
        }, |ui| {
            if !error.is_empty() {
                ui.label(w::text(&error, 15.0, th.danger, Weight::Medium));
            }
            action = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Save"), Kind::Filled)]);
        });
        match action {
            Some(0) => true,
            Some(_) => {
                let num = |text: &str| text.trim().replace(',', ".").parse::<f64>().ok();
                self.job.monthly_pay = num(&self.monthly);
                self.job.hourly_rate = num(&self.rate);
                let mut rows = self.rows.clone();
                rows.sort_by_key(|r| (r.weekday, r.start));
                let weekly: Vec<PatternInput> = rows.iter().map(|r| PatternInput { weekday: r.weekday, start: r.start, end: r.end,
                    break_minutes: r.break_minutes }).collect();
                match s.work.save_job(self.job.id, &self.job, Some(&weekly)) {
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
pub struct WorkPage {
    notice: Notice,
    jobs: Option<JobsDialog>,
    shift: Option<ShiftDialog>,
    details: Option<JobDetails>,
    payslips_for: Option<i64>,
}

impl WorkPage {
    fn summary_card(&self, ui: &mut Ui, th: &Tokens, title: &str, w_: &WorkSummary) {
        w::card(ui, th, |ui| {
            ui.label(w::text(title, 16.0, th.muted, Weight::SemiBold));
            ui.label(w::text(if w_.minutes == 0 { t("0 h") } else { fmt_duration(w_.minutes) }, 26.0, th.text, Weight::Bold));
            if w_.pay.is_some() {
                ui.label(w::text(money(w_.pay), 16.0, th.text, Weight::Medium));
                ui.label(w::text(tf("≈ {amount} take-home", &[("amount", &money(w_.net))]), 14.0, th.muted, Weight::Regular));
            }
            for j in &w_.per_job {
                let name = j.job.as_ref().map(|x| x.name.clone()).unwrap_or_else(|| t("Unknown job"));
                ui.label(w::text(format!("{name} · {} · {}", fmt_duration(j.minutes), money(j.pay)), 15.0, th.muted, Weight::Regular));
            }
        });
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        let today = s.planner.today();
        super::common::header_row(ui, |ui| {
            ui.vertical(|ui| page_title(ui, th, &t("Work"), ""));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("New shift"), Kind::Filled) {
                    self.shift = ShiftDialog::new_at(s, today, 9 * 60);
                    if self.shift.is_none() {
                        self.notice.say(t("Add your job under Jobs, with its weekly schedule if you have one. Shifts show up in Today and Week next to your classes."));
                    }
                }
                if f::inline_button(ui, th, &t("Jobs"), Kind::Tonal) {
                    self.jobs = Some(JobsDialog::open(s, None));
                }
            });
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let jobs = s.work.jobs().unwrap_or_default();
            if jobs.is_empty() {
                w::card(ui, th, |ui| {
                    ui.label(w::text(t("Add your job under Jobs, with its weekly schedule if you have one. Shifts show up in Today and Week next to your classes."),
                        15.0, th.muted, Weight::Regular));
                });
                return;
            }
            if let (Ok(week), Ok(month)) = (s.work.week_summary(), s.work.month_summary()) {
                ui.columns(2, |c| {
                    self.summary_card(&mut c[0], th, &t("This week"), &week);
                    self.summary_card(&mut c[1], th, &t("This month"), &month);
                });
            }
            w::card(ui, th, |ui| {
                ui.label(w::text(t("Upcoming shifts"), 18.0, th.text, Weight::SemiBold));
                let items = s.work.upcoming(14).unwrap_or_default();
                if items.is_empty() {
                    ui.label(w::text(t("No upcoming shifts. Add one with the Shift button, or give the job a weekly schedule under Jobs."),
                        15.0, th.muted, Weight::Regular));
                }
                for i in items.iter().take(20) {
                    let name = i.job.as_ref().map(|x| x.name.clone()).unwrap_or_else(|| t("Unknown job"));
                    let line = format!("{} · {}–{} · {}", relative_date(i.shift.day, today), fmt_min(i.shift.start),
                                       fmt_min(i.shift.end() % (24 * 60)), name);
                    let detail = format!("{} · {}", fmt_duration(i.shift.duration - i.shift.break_minutes), money(i.pay));
                    // chevron on every row ; weekly shift -> its job's schedule (was: no chevron, looked random)
                    if w::list_row(ui, th, "briefcase", &line, &detail, true) {
                        if i.shift.recurring {
                            if let Some(id) = i.job.as_ref().and_then(|j| j.id) {
                                self.details = JobDetails::open(s, id);
                            }
                        } else if let Some(id) = i.shift.id {
                            self.shift = ShiftDialog::edit(s, id);
                        }
                    }
                }
            });
            w::card(ui, th, |ui| {
                ui.label(w::text(t("Jobs"), 18.0, th.text, Weight::SemiBold));
                for job in &jobs {
                    let schedule: Vec<String> = job.active_schedule(today).iter()
                        .map(|p| format!("{} {}", weekday_name_short(p.weekday), fmt_min(p.start))).collect();
                    let detail = if schedule.is_empty() { t("no set time") } else { schedule.join(", ") };
                    ui.horizontal(|ui| {
                        ui.label(w::text(&job.name, 16.0, th.text, Weight::SemiBold));
                        ui.label(w::text(detail, 14.0, th.muted, Weight::Regular));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if f::inline_button(ui, th, &t("Payslips"), Kind::Text) {
                                self.payslips_for = if self.payslips_for == job.id { None } else { job.id };
                            }
                            if f::inline_button(ui, th, &t("Schedule and pay"), Kind::Tonal) {
                                if let Some(id) = job.id {
                                    self.details = JobDetails::open(s, id);
                                }
                            }
                        });
                    });
                    if self.payslips_for.is_some() && self.payslips_for == job.id {
                        if let Ok(slips) = s.work.payslips(job.id.unwrap_or_default(), today.year()) {
                            for p in slips.iter().filter(|p| p.gross > 0.0) {
                                ui.label(w::text(format!("{} {} · {} · {}", month_name(p.month), p.year, money(Some(p.gross)),
                                    tf("≈ {amount} take-home", &[("amount", &money(Some(p.net())))])), 14.0, th.muted, Weight::Regular));
                            }
                        }
                    }
                }
            });
        });
        let ctx = ui.ctx().clone();
        if let Some(d) = &mut self.jobs {
            if let Outcome::Closed = d.ui(&ctx, th, s) { self.jobs = None; }
        }
        if let Some(d) = &mut self.shift {
            if let Outcome::Closed = d.ui(&ctx, th, s) { self.shift = None; }
        }
        if let Some(d) = &mut self.details {
            if d.ui(&ctx, th, s) { self.details = None; }
        }
    }
}
