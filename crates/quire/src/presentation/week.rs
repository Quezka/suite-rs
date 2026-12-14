//! week: monday..sunday time grid (classes, events, shifts, routines) + all-day strip (= python `views/week.py`)
//! click an event -> edit; empty slot -> new event there; arrows / This week move it

use chrono::{Datelike, Duration, NaiveDate, Timelike};
use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::Notice;
use super::event_dialog::{EventDialog, Outcome};
use super::timetable::{CoursesDialog, JobsDialog, RoutineDialog, ShiftDialog};
use super::i18n::{month_name, month_short, t, weekday_short};
use super::time_grid::{elide, morning_offset, on_color, time_grid, Hit, GUTTER};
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

/// gcal views
#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Day,
    Week,
    Month,
}

pub struct WeekPage {
    /// anchor day: view shows its day | week | month
    day: NaiveDate,
    view: View,
    loaded: Option<(u64, NaiveDate, NaiveDate, Vec<AgendaItem>)>,
    dialog: Option<Open>,
    notice: Notice,
    /// range the grid was last scrolled to the morning for
    scrolled_for: Option<(NaiveDate, bool)>,
    /// mini month shown in the side column (own paging)
    mini: NaiveDate,
    /// class notes asked for: window shows it on Notes
    pub open_note: Option<i64>,
    /// user chose a view (phones open on Day until then)
    picked: bool,
}

fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let total = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1).unwrap_or(d)
}

/// month grid: monday before the 1st .. 6 weeks
fn month_grid(d: NaiveDate) -> NaiveDate {
    monday_of(first_of_month(d))
}

impl WeekPage {
    pub fn new(today: NaiveDate) -> Self {
        Self { day: today, view: View::Week, loaded: None, dialog: None, notice: Notice::default(), scrolled_for: None,
               mini: first_of_month(today), open_note: None, picked: false }
    }

    /// screenshots: `--view day|week|month`
    pub fn set_view(&mut self, name: &str) {
        self.view = match name { "day" => View::Day, "month" => View::Month, _ => View::Week };
        self.picked = true;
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

    fn range(&self) -> (NaiveDate, NaiveDate) {
        match self.view {
            View::Day => (self.day, self.day),
            View::Week => (monday_of(self.day), monday_of(self.day) + Duration::days(6)),
            View::Month => (month_grid(self.day), month_grid(self.day) + Duration::days(41)),
        }
    }

    fn items(&mut self, s: &Services, count: u64) -> Vec<AgendaItem> {
        let (from, to) = self.range();
        let fresh = self.loaded.as_ref().is_some_and(|(c, a, b, _)| *c == count && *a == from && *b == to);
        if !fresh {
            match s.planner.items_between(from, to) {
                Ok(items) => self.loaded = Some((count, from, to, items)),
                Err(e) => self.notice.fail(t(&e.to_string())),
            }
        }
        self.loaded.as_ref().map(|(_, _, _, i)| i.clone()).unwrap_or_default()
    }

    fn title(&self) -> String {
        match self.view {
            View::Day => format!("{} {} {}", self.day.day(), month_name(self.day.month()), self.day.year()),
            View::Month => format!("{} {}", month_name(self.day.month()), self.day.year()),
            View::Week => {
                let monday = monday_of(self.day);
                let sunday = monday + Duration::days(6);
                if monday.month() == sunday.month() {
                    format!("{} {}", month_name(monday.month()), monday.year())
                } else {
                    format!("{} – {} {}", super::format::capitalised(month_short(monday)), month_short(sunday), sunday.year())
                }
            }
        }
    }

    fn step(&mut self, dir: i64) {
        self.day = match self.view {
            View::Day => self.day + Duration::days(dir),
            View::Week => self.day + Duration::days(7 * dir),
            View::Month => add_months(self.day, dir as i32),
        };
        self.mini = first_of_month(self.day);
    }

    fn go_to(&mut self, day: NaiveDate) {
        self.day = day;
        self.mini = first_of_month(day);
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, count: u64) {
        let today = s.planner.today();
        let items = self.items(s, count);
        // month: no side column <- mini-cal ate 240 px => every pill elided @ 1366
        let wide = ui.available_width() >= 1000.0 && self.view != View::Month;
        if ui.available_width() < 600.0 && !self.picked && self.view == View::Week {
            self.view = View::Day; // phone: 7 columns too narrow (= gcal phone)
        }
        self.toolbar(ui, th, s, today, wide);
        self.notice.ui(ui, th);
        ui.add_space(6.0);
        // wide: gcal side column (Create + mini month) ; narrow: grid only
        if wide {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(egui::Vec2::new(236.0, ui.available_height()), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(236.0);
                    self.create_button(ui, th, s, today);
                    ui.add_space(14.0);
                    self.mini_month(ui, th, today);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| self.body(ui, th, s, &items, today));
            });
        } else {
            self.body(ui, th, s, &items, today);
        }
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

    /// gcal top bar: Today, < >, title ... Day Week Month, Timetable, (+ Create when narrow)
    fn toolbar(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, today: NaiveDate, wide: bool) {
        // phone (< 600): views + menus on a second row
        let two_rows = ui.available_width() < 600.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if f::inline_button(ui, th, &t("Today"), Kind::Tonal) {
                self.go_to(today);
            }
            if w::icon_button(ui, th, "chevron-left", th.text) {
                self.step(-1);
            }
            if w::icon_button(ui, th, "chevron-right", th.text) {
                self.step(1);
            }
            ui.add_space(6.0);
            if two_rows {
                // phone: range title fit <- "7 – 13 dicembre 2026" ran off the edge
                let g = w::fit(ui, &self.title(), 20.0, 15.0, Weight::SemiBold, th.text, ui.available_width());
                ui.label(g);
            } else {
                ui.label(w::text(&self.title(), 24.0, th.text, Weight::SemiBold));
                self.tools(ui, th, s, today, wide, true);
            }
        });
        if two_rows {
            // phone: 48 px segmented views on own row, labelled menus under
            let views = [View::Day, View::Week, View::Month];
            let names = [t("Day"), t("Week"), t("Month")];
            let at = views.iter().position(|v| *v == self.view).unwrap_or(0);
            if let Some(i) = w::segmented(ui, th, &names.iter().map(String::as_str).collect::<Vec<_>>(), at) {
                self.view = views[i];
                self.picked = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| self.tools(ui, th, s, today, false, false));
        }
    }

    /// view switch, Timetable menu, Create menu (when no side column)
    fn tools(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, today: NaiveDate, wide: bool, views: bool) {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
                if !wide {
                    let r = w::tool_button(ui, th, Some("plus"), &t("Create"), true);
                    let mut pick = None;
                    f::menu(th, &r, |ui| pick = Self::create_menu(ui, th));
                    if let Some(k) = pick {
                        self.create(s, k, today);
                    }
                }
                let r = w::tool_button(ui, th, Some("settings"), &if wide || !views || ui.available_width() > 520.0 { t("Timetable") } else { String::new() }, false);
                f::menu(th, &r, |ui| {
                    if f::menu_item(ui, th, Some("school"), &t("Courses & class times…"), false) {
                        self.dialog = Some(Open::Courses(CoursesDialog::open(s, None)));
                    }
                    if f::menu_item(ui, th, Some("briefcase"), &t("Jobs & work schedule…"), false) {
                        self.dialog = Some(Open::Jobs(JobsDialog::open(s, None)));
                    }
                });
                ui.add_space(8.0);
                for (view, name) in [(View::Month, t("Month")), (View::Week, t("Week")), (View::Day, t("Day"))].into_iter().filter(|_| views) {
                    if w::tool_button(ui, th, None, &name, self.view == view).clicked() {
                        self.view = view;
                        self.picked = true;
                    }
                }
        });
    }

    fn create_menu(ui: &mut Ui, th: &Tokens) -> Option<u8> {
        let mut pick = None;
        if f::menu_item(ui, th, Some("event"), &t("Event"), false) { pick = Some(0); }
        if f::menu_item(ui, th, Some("history"), &t("Routine"), false) { pick = Some(1); }
        if f::menu_item(ui, th, Some("briefcase"), &t("Work shift"), false) { pick = Some(2); }
        pick
    }

    fn create(&mut self, s: &Services, kind: u8, today: NaiveDate) {
        let (from, to) = self.range();
        let day = if (from..=to).contains(&today) { today } else { self.day };
        match kind {
            0 => self.dialog = Some(Open::Event(EventDialog::new_at(day, 9 * 60))),
            1 => self.dialog = Some(Open::Routine(RoutineDialog::new_at(7 * 60))),
            _ => match ShiftDialog::new_at(s, day, 9 * 60) {
                Some(d) => self.dialog = Some(Open::Shift(d)),
                None => self.notice.say(t("Add a job first, under Timetable.")),
            },
        }
    }

    /// gcal "+ Create": raised pill with shadow
    fn create_button(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, today: NaiveDate) {
        let (rect, r) = ui.allocate_exact_size(egui::Vec2::new(150.0, 56.0), egui::Sense::click());
        let p = ui.painter_at(rect.expand(8.0));
        let round = egui::CornerRadius::same(18);
        // m3 tonal: no shadow (was only raised button in bar)
        p.rect_filled(rect, round, th.accent_soft);
        if r.hovered() {
            p.rect_filled(rect, round, th.hover);
        }
        quezka_kit::icons::icon(&p, egui::Rect::from_center_size(egui::pos2(rect.left() + 30.0, rect.center().y), egui::Vec2::splat(26.0)),
            "plus", false, th.accent);
        p.text(egui::pos2(rect.left() + 52.0, rect.center().y), egui::Align2::LEFT_CENTER, t("Create"), Weight::SemiBold.font(16.0), th.on_accent_soft);
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut pick = None;
        f::menu(th, &r, |ui| pick = Self::create_menu(ui, th));
        if let Some(k) = pick {
            self.create(s, k, today);
        }
    }

    /// gcal side mini month: click a day -> go there
    fn mini_month(&mut self, ui: &mut Ui, th: &Tokens, today: NaiveDate) {
        ui.horizontal(|ui| {
            ui.label(w::text(&format!("{} {}", month_name(self.mini.month()), self.mini.year()), 15.0, th.text, Weight::SemiBold));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::tool_button(ui, th, Some("chevron-right"), "", false).clicked() {
                    self.mini = add_months(self.mini, 1);
                }
                if w::tool_button(ui, th, Some("chevron-left"), "", false).clicked() {
                    self.mini = add_months(self.mini, -1);
                }
            });
        });
        let cell = 32.0;
        let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(cell * 7.0, cell * 7.0), egui::Sense::click());
        let p = ui.painter_at(rect);
        let start = month_grid(self.mini);
        for i in 0..7 {
            let d = start + Duration::days(i);
            p.text(egui::pos2(rect.left() + (i as f32 + 0.5) * cell, rect.top() + cell / 2.0), egui::Align2::CENTER_CENTER,
                weekday_short(d).chars().next().unwrap_or(' ').to_string(), Weight::SemiBold.font(12.0), th.muted);
        }
        let (from, to) = self.range();
        let hover = ui.ctx().pointer_hover_pos();
        for n in 0..42 {
            let d = start + Duration::days(n);
            let c = egui::pos2(rect.left() + ((n % 7) as f32 + 0.5) * cell, rect.top() + ((n / 7) as f32 + 1.5) * cell);
            let spot = egui::Rect::from_center_size(c, egui::Vec2::splat(cell - 4.0));
            let in_range = (from..=to).contains(&d) && self.view != View::Month;
            if in_range {
                p.circle_filled(c, cell / 2.0 - 2.0, th.accent_soft);
            }
            if hover.is_some_and(|h| spot.contains(h)) && response.hovered() {
                p.circle_filled(c, cell / 2.0 - 2.0, th.hover);
            }
            let ink = if d == today {
                p.circle_filled(c, cell / 2.0 - 2.0, th.accent);
                th.on_accent
            } else if d.month() != self.mini.month() { th.faint } else { th.text }; // gamma 0.7 ~3:1 contrast
            p.text(c, egui::Align2::CENTER_CENTER, d.day().to_string(), Weight::Medium.font(13.0), ink);
            if response.clicked() && response.interact_pointer_pos().is_some_and(|h| spot.contains(h)) {
                self.day = d;
                if self.view == View::Month {
                    self.view = View::Day;
                }
            }
        }
    }

    fn body(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, items: &[AgendaItem], today: NaiveDate) {
        match self.view {
            View::Month => self.month(ui, th, s, items, today),
            View::Day => self.grid(ui, th, s, items, today, vec![self.day]),
            View::Week => {
                let monday = monday_of(self.day);
                self.grid(ui, th, s, items, today, (0..7).map(|i| monday + Duration::days(i)).collect());
            }
        }
    }

    /// day header (gcal: small weekday + big date, today = filled circle) + all-day row + time grid
    fn grid(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, items: &[AgendaItem], today: NaiveDate, days: Vec<NaiveDate>) {
        let cols = days.len();
        w::card(ui, th, |ui| {
            let gutter = GUTTER;
            // phone day view: no head <- repeats toolbar date, ~90 px
            let skip_head = cols == 1 && ui.available_width() < 600.0;
            let (row, head) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), if skip_head { 0.0 } else { 72.0 }), egui::Sense::click());
            let col_w = (row.width() - gutter) / cols as f32;
            let p = ui.painter_at(row);
            for (i, d) in days.iter().enumerate().filter(|_| !skip_head) {
                let x = row.left() + gutter + (i as f32 + 0.5) * col_w;
                let is_today = *d == today;
                let ink = if is_today { th.accent } else { th.muted };
                p.text(egui::pos2(x, row.top() + 14.0), egui::Align2::CENTER_CENTER, weekday_short(*d).to_uppercase(), Weight::SemiBold.font(12.5), ink);
                let c = egui::pos2(x, row.top() + 46.0);
                let spot = egui::Rect::from_center_size(c, egui::Vec2::splat(44.0));
                if is_today {
                    p.circle_filled(c, 22.0, th.accent);
                } else if head.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|h| spot.contains(h)) {
                    p.circle_filled(c, 22.0, th.hover);
                }
                p.text(c, egui::Align2::CENTER_CENTER, d.day().to_string(), Weight::Medium.font(24.0), if is_today { th.on_accent } else { th.text });
                // click a date in week view -> that day
                if cols > 1 && head.clicked() && head.interact_pointer_pos().is_some_and(|h| spot.contains(h)) {
                    self.day = *d;
                    self.view = View::Day;
                }
            }
            // all-day: one pill per item in its own column (gcal), stacked
            let all_day: Vec<&AgendaItem> = items.iter().filter(|i| i.is_all_day() && days.contains(&i.day)).collect();
            if !all_day.is_empty() {
                let per_col = |d: NaiveDate| all_day.iter().filter(|i| i.day == d).count();
                let rows = days.iter().map(|d| per_col(*d)).max().unwrap_or(0).min(4);
                let (strip, resp) = ui.allocate_exact_size(egui::Vec2::new(ui.available_width(), rows as f32 * 26.0 + 6.0), egui::Sense::click());
                let p = ui.painter_at(strip);
                for (i, d) in days.iter().enumerate() {
                    for (k, item) in all_day.iter().filter(|it| it.day == *d).take(4).enumerate() {
                        let r = egui::Rect::from_min_size(egui::pos2(strip.left() + gutter + i as f32 * col_w + 2.0, strip.top() + 2.0 + k as f32 * 26.0),
                            egui::Vec2::new(col_w - 6.0, 23.0));
                        let color = f::hex_color(&item.color).unwrap_or(th.accent);
                        p.rect_filled(r, egui::CornerRadius::same(5), color);
                        let ink = on_color(color);
                        let g = elide(ui, &item.title, Weight::SemiBold.font(13.5), ink, r.width() - 12.0, 1);
                        p.galley(egui::pos2(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, ink);
                        if resp.clicked() && resp.interact_pointer_pos().is_some_and(|h| r.contains(h)) {
                            self.dialog = Open::for_item(s, item);
                        }
                    }
                }
            }
            ui.painter().line_segment([egui::pos2(ui.min_rect().left(), ui.cursor().top()), egui::pos2(ui.min_rect().right(), ui.cursor().top())],
                egui::Stroke::new(1.0, th.border));
            let timed: Vec<&AgendaItem> = items.iter().filter(|i| !i.is_all_day() && days.contains(&i.day)).collect();
            let first = days[0];
            let now = s.planner.clock.now();
            let now_col = days.iter().position(|d| *d == today).map(|c| (c, (now.hour() * 60 + now.minute()) as i32));
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            let key = (first, cols == 1);
            if self.scrolled_for != Some(key) {
                area = area.vertical_scroll_offset(morning_offset(&timed)); // new range: open at its morning
                self.scrolled_for = Some(key);
            }
            area.show(ui, |ui| {
                match time_grid(ui, th, cols, &timed, &|i: &AgendaItem| (i.day - first).num_days().clamp(0, cols as i64 - 1) as usize, now_col) {
                    Some(Hit::Block(idx)) => self.dialog = Open::for_item(s, timed[idx]),
                    Some(Hit::Empty(col, minute)) => self.dialog = Some(Open::Event(EventDialog::new_at(days[col], minute))),
                    None => {}
                }
            });
        });
    }

    /// gcal month: 6 x 7 cells, date top centre (today = circle), coloured pills, "+N more"
    fn month(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, items: &[AgendaItem], today: NaiveDate) {
        let start = month_grid(self.day);
        w::card(ui, th, |ui| {
            let width = ui.available_width();
            let (names, _) = ui.allocate_exact_size(egui::Vec2::new(width, 28.0), egui::Sense::hover());
            let col_w = width / 7.0;
            for i in 0..7 {
                let d = start + Duration::days(i);
                ui.painter().text(egui::pos2(names.left() + (i as f32 + 0.5) * col_w, names.center().y), egui::Align2::CENTER_CENTER,
                    weekday_short(d).to_uppercase(), Weight::SemiBold.font(12.5), th.muted);
            }
            let height = (ui.available_height() - 4.0).max(6.0 * 96.0);
            let (grid, resp) = ui.allocate_exact_size(egui::Vec2::new(width, height), egui::Sense::click());
            let row_h = grid.height() / 6.0;
            let p = ui.painter_at(grid);
            let line = egui::Stroke::new(1.0, th.border.gamma_multiply(if th.high_contrast { 1.0 } else { 0.7 }));
            for r in 0..=6 {
                let y = grid.top() + r as f32 * row_h;
                p.line_segment([egui::pos2(grid.left(), y), egui::pos2(grid.right(), y)], line);
            }
            for c in 1..7 {
                let x = grid.left() + c as f32 * col_w;
                p.line_segment([egui::pos2(x, grid.top()), egui::pos2(x, grid.bottom())], line);
            }
            let pointer = resp.interact_pointer_pos();
            let mut picked_item = None;
            let mut picked_day = None;
            for n in 0..42 {
                let d = start + Duration::days(n);
                let cell = egui::Rect::from_min_size(egui::pos2(grid.left() + (n % 7) as f32 * col_w, grid.top() + (n / 7) as f32 * row_h),
                    egui::Vec2::new(col_w, row_h));
                let c = egui::pos2(cell.center().x, cell.top() + 17.0);
                let other = d.month() != self.day.month();
                if d == today {
                    p.circle_filled(c, 14.0, th.accent);
                }
                let ink = if d == today { th.on_accent } else if other { th.muted.gamma_multiply(0.75) } else { th.text };
                p.text(c, egui::Align2::CENTER_CENTER, d.day().to_string(), Weight::Medium.font(14.0), ink);
                let mut here: Vec<&AgendaItem> = items.iter().filter(|i| i.day == d).collect();
                here.sort_by_key(|i| (!i.is_all_day(), i.time.start));
                let fits = (((cell.height() - 36.0) / 22.0).floor() as usize).max(1);
                let shown = if here.len() > fits { fits - 1 } else { here.len() };
                for (k, item) in here.iter().take(shown).enumerate() {
                    let r = egui::Rect::from_min_size(egui::pos2(cell.left() + 4.0, cell.top() + 34.0 + k as f32 * 22.0), egui::Vec2::new(col_w - 8.0, 20.0));
                    let color = f::hex_color(&item.color).unwrap_or(th.accent);
                    let hovered = ui.ctx().pointer_hover_pos().is_some_and(|h| r.contains(h));
                    let clip = p.with_clip_rect(r);
                    if item.is_all_day() {
                        clip.rect_filled(r, egui::CornerRadius::same(4), color);
                        let g = elide(ui, &item.title, Weight::SemiBold.font(13.0), on_color(color), r.width() - 10.0, 1);
                        clip.galley(egui::pos2(r.left() + 6.0, r.center().y - g.size().y / 2.0), g, on_color(color));
                    } else {
                        // gcal: dot + time + title, no fill
                        if hovered {
                            clip.rect_filled(r, egui::CornerRadius::same(4), th.hover);
                        }
                        clip.circle_filled(egui::pos2(r.left() + 7.0, r.center().y), 4.0, color);
                        // narrow cell: title only <- "08:30 Mathe…" hid the title
                        let words = if col_w < 140.0 { item.title.clone() } else { format!("{} {}", super::format::fmt_min(item.time.start), item.title) };
                        let g = elide(ui, &words, Weight::Medium.font(13.0),
                            th.text, r.width() - 18.0, 1);
                        clip.galley(egui::pos2(r.left() + 16.0, r.center().y - g.size().y / 2.0), g, th.text);
                    }
                    if resp.clicked() && pointer.is_some_and(|h| r.contains(h)) {
                        picked_item = Some((*item).clone());
                    }
                }
                if here.len() > shown {
                    let r = egui::Rect::from_min_size(egui::pos2(cell.left() + 4.0, cell.top() + 34.0 + shown as f32 * 22.0), egui::Vec2::new(col_w - 8.0, 20.0));
                    p.text(egui::pos2(r.left() + 6.0, r.center().y), egui::Align2::LEFT_CENTER,
                        format!("+{} {}", here.len() - shown, t("more")), Weight::SemiBold.font(13.0), th.muted);
                }
                if resp.clicked() && picked_item.is_none() && pointer.is_some_and(|h| cell.contains(h)) {
                    picked_day = Some(d);
                }
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if let Some(item) = picked_item {
                self.dialog = Open::for_item(s, &item);
            } else if let Some(d) = picked_day {
                // gcal: click a day number/cell -> that day
                self.day = d;
                self.view = View::Day;
            }
        });
    }
}
