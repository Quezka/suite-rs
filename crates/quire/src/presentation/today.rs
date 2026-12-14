//! today: day agenda, the one thing now, due tasks + quick add, day notes (= python `views/today.py`, list not grid yet)

use chrono::{Duration, NaiveDate, Timelike};
use egui::{CornerRadius, Pos2, Rect, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms::{self as f, WidthClass};
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::event_dialog::{EventDialog, Outcome};
use super::quick_log::QuickLog;
use super::time_grid::{morning_offset, time_grid, Hit};
use super::format::{fmt_min, fmt_range, long_date, relative_date, was_due};
use super::i18n::{t, tf};
use crate::application::planner::{AgendaItem, DayAgenda};
use crate::application::services::Services;
use crate::application::tasks::TaskInput;
use crate::domain::model::Task;

/// item on at `minute` + next to start (= python `now_next`)
pub fn now_next(items: &[AgendaItem], minute: i32) -> (Option<&AgendaItem>, Option<&AgendaItem>) {
    let mut timed: Vec<&AgendaItem> = items.iter().filter(|i| i.time.end > i.time.start).collect();
    timed.sort_by_key(|i| i.time.start);
    let now = timed.iter().rev().find(|i| i.time.start <= minute && minute < i.time.end).copied();
    let later = timed.iter().find(|i| i.time.start > minute && now.is_none_or(|n| !std::ptr::eq(**i, n))).copied();
    (now, later)
}

struct Loaded {
    count: u64,
    day: NaiveDate,
    minute: i32,
    agenda: DayAgenda,
    step: Option<Task>,
}

pub struct TodayPage {
    pub day: NaiveDate,
    loaded: Option<Loaded>,
    quick: String,
    journal: String,
    journal_day: Option<NaiveDate>,
    /// time of last keystroke; saved `0.6 s` after
    journal_edit: Option<f64>,
    picking: bool,
    notice: Notice,
    quick_log: QuickLog,
    dialog: Option<super::week::Open>,
    /// day the grid was scrolled to its morning for
    scrolled_for: Option<NaiveDate>,
    /// digest asked for by hand (= python `DigestDialog`)
    digest: Option<crate::application::digest::Digest>,
    /// class notes asked for: window shows it on Notes
    pub open_note: Option<i64>,
    /// "N more in Ideas" tapped: window shows Ideas
    pub open_ideas: bool,
    inbox_undo: Option<i64>,
}

impl TodayPage {
    pub fn new(today: NaiveDate) -> Self {
        Self { day: today, loaded: None, quick: String::new(), journal: String::new(), journal_day: None, journal_edit: None,
            picking: false, notice: Notice::default(), quick_log: QuickLog::default(), dialog: None, scrolled_for: None, digest: None, open_note: None, open_ideas: false, inbox_undo: None }
    }

    /// Ctrl+D
    pub fn jump_today(&mut self, s: &Services) {
        self.go(s, s.planner.today());
    }

    fn go(&mut self, s: &Services, day: NaiveDate) {
        self.flush_journal(s);
        self.day = day;
    }

    pub fn flush_journal(&mut self, s: &Services) {
        if let (Some(_), Some(day)) = (self.journal_edit.take(), self.journal_day) {
            if let Err(e) = s.planner.save_journal(day, &self.journal) {
                self.notice.fail(t(&e.to_string()));
            }
        }
    }

    fn load(&mut self, s: &Services, count: u64) {
        let now = s.planner.clock.now();
        let minute = (now.hour() * 60 + now.minute()) as i32;
        let fresh = self.loaded.as_ref().is_some_and(|l| l.count == count && l.day == self.day && l.minute == minute);
        if fresh {
            return;
        }
        match s.planner.day_agenda(self.day) {
            Ok(agenda) => {
                if self.journal_day != Some(self.day) {
                    self.journal = agenda.journal.clone();
                    self.journal_day = Some(self.day);
                }
                let step = s.tasks.next_step().ok().flatten();
                self.loaded = Some(Loaded { count, day: self.day, minute, agenda, step });
            }
            Err(e) => self.notice.fail(t(&e.to_string())),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, count: u64, width: WidthClass) {
        self.load(s, count);
        let today = s.planner.today();
        if self.journal_edit.is_some_and(|at| ui.input(|i| i.time) - at > 0.6) {
            self.flush_journal(s);
        }
        if self.journal_edit.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(30)); // now card follows clock

        self.header(ui, th, s, today);
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        let Some(loaded) = self.loaded.take() else { return };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if width == WidthClass::Expanded {
                ui.columns(2, |c| {
                    self.day_grid(&mut c[0], th, s, &loaded, today);
                    if self.day == today {
                        self.now_card(&mut c[1], th, s, &loaded);
                        self.quick_log.ui(&mut c[1], th, s);
                    }
                    self.due_card(&mut c[1], th, s, &loaded.agenda, today);
                    self.inbox_card(&mut c[1], th, s);
                });
            } else {
                if self.day == today {
                    self.now_card(ui, th, s, &loaded);
                    self.quick_log.ui(ui, th, s);
                }
                self.agenda_card(ui, th, s, &loaded.agenda);
                self.show_dialog(ui, th, s);
                self.due_card(ui, th, s, &loaded.agenda, today);
                self.inbox_card(ui, th, s);
            }
        });
        if self.loaded.is_none() {
            self.loaded = Some(loaded);
        }
    }

    fn header(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, today: NaiveDate) {
        super::common::header_row(ui, |ui| {
            ui.vertical(|ui| {
                // "Today" under today's date = said twice
                let sub = if self.day == today { String::new() } else { relative_date(self.day, today) };
                page_title(ui, th, &long_date(self.day), &sub)
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::icon_button(ui, th, "chevron-right", th.text) {
                    self.go(s, self.day + Duration::days(1));
                }
                if self.day != today && f::inline_button(ui, th, &t("Today"), Kind::Tonal) {
                    self.go(s, today);
                }
                if w::icon_button(ui, th, "calendar-day", th.text) {
                    self.picking = true;
                }
                if w::icon_button(ui, th, "chevron-left", th.text) {
                    self.go(s, self.day - Duration::days(1));
                }
                if f::inline_button(ui, th, &t("Digest"), Kind::Tonal) {
                    match s.digest.current() {
                        Ok(d) => self.digest = Some(d),
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
            });
        });
        if let Some(d) = &self.digest {
            let mut close = false;
            let out = f::dialog(ui.ctx(), th, egui::Id::NULL.with("quire-digest"), &super::digest_text::title(d), |ui| {
                for line in super::digest_text::lines(d) {
                    ui.label(w::text(line, 16.0, th.text, Weight::Regular));
                    ui.add_space(4.0);
                }
                close = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some();
            });
            if close || out.dismissed {
                self.digest = None;
            }
        }
        if self.picking {
            let mut day = self.day;
            let mut chosen = false;
            let weekdays = super::i18n::names().weekdays_short.map(String::from);
            let out = f::dialog(ui.ctx(), th, ui.scope_id().with("pick-day"), &t("Pick a date"), |ui| {
                chosen = f::date_picker(ui, th, ui.scope_id().with("cal"), &mut day, today, &|m| super::i18n::month_name(m).to_string(), &weekdays);
            });
            if chosen {
                self.go(s, day);
                self.picking = false;
            }
            if out.dismissed {
                self.picking = false;
            }
        }
    }

    fn now_card(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, l: &Loaded) {
        let (now, later) = now_next(&l.agenda.items, l.minute);
        w::hero(ui, th, |ui| {
            let kicker = if now.is_some() { t("Now") } else { t("The one thing now") };
            ui.label(w::text(kicker, 14.0, th.on_accent_soft, Weight::SemiBold));
            let (headline, detail) = match (now, &l.step, later) {
                (Some(n), _, _) => (n.title.clone(), tf("until {time}", &[("time", &fmt_min(n.time.end))])),
                (None, Some(step), later) => (step.title.clone(),
                    later.map(|x| tf("Next: {what} at {time}", &[("what", &x.title), ("time", &fmt_min(x.time.start))])).unwrap_or_default()),
                (None, None, Some(x)) => (x.title.clone(), tf("at {time}", &[("time", &fmt_min(x.time.start))])),
                _ => (t("Nothing to do right now. Breathe."), String::new()),
            };
            ui.label(w::text(headline, 22.0, th.text, Weight::Bold));
            if !detail.is_empty() {
                ui.label(w::text(detail, 15.0, th.muted, Weight::Medium));
            }
            if let (None, Some(step)) = (now, &l.step) {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if f::inline_button(ui, th, &t("Start focusing"), Kind::Filled) {
                        if let Err(e) = s.focus.set_focus_task(step.id) {
                            self.notice.fail(t(&e.to_string()));
                        } else if !s.focus.state().running {
                            s.focus.toggle();
                        }
                    }
                    if f::inline_button(ui, th, &t("Done, what's next?"), Kind::Tonal) {
                        if let Some(id) = step.id {
                            if let Err(e) = s.tasks.set_done(id, true) {
                                self.notice.fail(t(&e.to_string()));
                            }
                        }
                    }
                });
            }
        });
    }

    /// wide window: the day as a time grid (= python Today timeline); click event -> edit, empty -> new event
    fn day_grid(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, l: &Loaded, today: NaiveDate) {
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Agenda"), 18.0, th.text, Weight::SemiBold));
            let all_day: Vec<&AgendaItem> = l.agenda.items.iter().filter(|i| i.is_all_day()).collect();
            for item in &all_day {
                ui.label(w::text(format!("{} · {}", t("All day"), item.title), 14.0, th.muted, Weight::Medium));
            }
            let timed: Vec<&AgendaItem> = l.agenda.items.iter().filter(|i| !i.is_all_day()).collect();
            let now = (self.day == today).then_some((0usize, l.minute));
            let mut area = egui::ScrollArea::vertical().id_salt("today-grid").max_height((ui.available_height() - 56.0).max(320.0)).auto_shrink([false, false]);
            if self.scrolled_for != Some(self.day) {
                area = area.vertical_scroll_offset(morning_offset(&timed));
                self.scrolled_for = Some(self.day);
            }
            area.show(ui, |ui| match time_grid(ui, th, 1, &timed, &|_: &AgendaItem| 0, now) {
                Some(Hit::Block(idx)) => self.dialog = super::week::Open::for_item(s, timed[idx]),
                Some(Hit::Empty(_, minute)) => self.dialog = Some(super::week::Open::Event(EventDialog::new_at(self.day, minute))),
                None => {}
            });
        });
        self.show_dialog(ui, th, s);
    }

    /// event | class | shift editor opened from grid | agenda row
    fn show_dialog(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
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

    fn agenda_card(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, a: &DayAgenda) {
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Agenda"), 18.0, th.text, Weight::SemiBold));
            ui.add_space(6.0);
            if a.items.is_empty() {
                let key = if a.is_today { "Nothing planned today" } else { "Nothing planned" };
                w::empty_state(ui, th, "event", &t(key), None);
            }
            for item in &a.items {
                let color = f::hex_color(&item.color).unwrap_or(th.accent);
                // tap -> editor (= wide grid) <- phone had no way to open
                let (rect, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::click());
                if r.clicked() {
                    self.dialog = super::week::Open::for_item(s, item);
                }
                let p = ui.painter_at(rect);
                p.rect_filled(rect, CornerRadius::same(12), color.gamma_multiply(if th.dark { 0.22 } else { 0.14 }));
                p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(5.0, rect.height())), CornerRadius::same(2), color);
                let when = if item.is_all_day() { t("All day") } else { fmt_range(&item.time) };
                let g = w::fit(ui, &when, 14.0, 12.0, Weight::SemiBold, th.muted, 110.0);
                p.galley(Pos2::new(rect.left() + 16.0, rect.center().y - g.size().y / 2.0), g, th.muted);
                let mut title = item.title.clone();
                if !item.room.is_empty() {
                    title = format!("{title} · {}", item.room);
                }
                let g = w::fit(ui, &title, 16.0, 13.0, Weight::Medium, th.text, rect.width() - 140.0);
                p.galley(Pos2::new(rect.left() + 128.0, rect.center().y - g.size().y / 2.0), g, th.text);
                ui.add_space(6.0);
            }
        });
    }

    fn due_card(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, a: &DayAgenda, today: NaiveDate) {
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Due"), 18.0, th.text, Weight::SemiBold));
            if a.tasks.is_empty() {
                ui.label(w::text(t("Nothing due. Nice."), 15.0, th.muted, Weight::Regular));
            }
            for item in &a.tasks {
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, item.task.done) {
                        if let Some(id) = item.task.id {
                            if let Err(e) = s.tasks.set_done(id, !item.task.done) {
                                self.notice.fail(t(&e.to_string()));
                            }
                        }
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let ink = if item.task.done { th.faint } else { th.text };
                        ui.label(w::text(&item.task.title, 16.0, ink, Weight::Medium));
                        // course muted, only the late date red (whole line red = noise)
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let course = item.course.as_ref().map(|c| c.name.clone()).unwrap_or_default();
                            ui.label(w::text(&course, 14.0, th.muted, Weight::Regular));
                            if item.overdue {
                                if let Some(d) = item.task.due {
                                    let sep = if course.is_empty() { "" } else { " · " };
                                    ui.label(w::text(format!("{sep}{}", was_due(d, today)), 14.0, th.danger, Weight::SemiBold));
                                }
                            }
                        });
                    });
                });
            }
            ui.add_space(6.0);
            let r = f::field(ui, th, "", &mut self.quick, &t("Add a task for this day"));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.quick.trim().is_empty() {
                let input = TaskInput { due: Some(self.day), ..TaskInput::titled(self.quick.trim()) };
                match s.tasks.save(None, &input) {
                    Ok(_) => self.quick.clear(),
                    Err(e) => self.notice.fail(t(&e.to_string())),
                }
                r.request_focus();
            }
        });
    }

    /// ideas waiting for a decision, newest first: to a task for this day | done (undo) (= python `InboxCard`,
    /// replaced Day notes)
    fn inbox_card(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        const SHOWN: usize = 4; // card stays short on 1366x768
        let ideas = s.ideas.ideas(false, "").unwrap_or_default();
        w::card(ui, th, |ui| {
            ui.label(w::text(t("Inbox"), 18.0, th.text, Weight::SemiBold));
            ui.add_space(4.0);
            if ideas.is_empty() {
                // no Ctrl+I on phone
                let line = if cfg!(target_os = "android") { t("Inbox empty. Ideas you catch land here.") } else { t("Inbox empty. Ideas you catch (Ctrl+I) land here.") };
                ui.label(w::text(line, 15.0, th.muted, Weight::Regular));
            }
            for idea in ideas.iter().take(SHOWN) {
                let Some(id) = idea.id else { continue };
                ui.horizontal(|ui| {
                    ui.label(w::text(crate::domain::ideas::first_line(&idea.text, 60), 15.0, th.text, Weight::Medium));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if w::icon_button(ui, th, "check", th.muted) {
                            match s.ideas.set_done(id, true) {
                                Ok(()) => {
                                    self.inbox_undo = Some(id);
                                    self.notice.say(t("Cleared."));
                                }
                                Err(e) => self.notice.fail(t(&e.to_string())),
                            }
                        }
                        if w::icon_button(ui, th, "checklist", th.muted) {
                            match s.ideas.to_task(id, Some(self.day)) {
                                Ok(_) => {
                                    self.inbox_undo = None;
                                    self.notice.say(t("Now a task for today."));
                                }
                                Err(e) => self.notice.fail(t(&e.to_string())),
                            }
                        }
                    });
                });
            }
            ui.horizontal_wrapped(|ui| {
                if ideas.len() > SHOWN && f::inline_button(ui, th, &tf("{n} more in Ideas", &[("n", &(ideas.len() - SHOWN).to_string())]), Kind::Text) {
                    self.open_ideas = true;
                }
                if let Some(id) = self.inbox_undo {
                    if f::inline_button(ui, th, &t("Undo"), Kind::Text) {
                        let _ = s.ideas.set_done(id, false);
                        self.inbox_undo = None;
                    }
                }
            });
        });
    }
}
