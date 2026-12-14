//! quire window: sidebar (expanded) | icon rail (medium) | top tabs (compact) + page beside it

use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms::{width_class, WidthClass};
use quezka_kit::theme::GAP;
use quezka_kit::widgets as w;
use quezka_kit::Tokens;

use super::common::Changes;
use super::i18n::{t, tf};
use super::ideas::IdeasPage;
use super::today::TodayPage;
use super::week::WeekPage;
use super::tasks::TasksPage;
use super::health::HealthPage;
use super::focus::FocusPage;
use super::work::WorkPage;
use super::meals::MealsPage;
use super::passwords::PasswordsPage;
use super::notes::NotesPage;
use super::settings::SettingsPage;
use super::school::SchoolPage;
use crate::application::services::Services;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Today,
    Week,
    Tasks,
    Notes,
    School,
    Work,
    Focus,
    Health,
    Meals,
    Ideas,
    Passwords,
    Settings,
}

const PAGES: [(Page, &str, &str); 12] = [(Page::Today, "today", "Today"), (Page::Week, "calendar", "Calendar"),
    (Page::Tasks, "coursework", "Coursework"), (Page::Notes, "notes", "Notes"), (Page::Ideas, "idea", "Ideas"),
    (Page::School, "school", "School"), (Page::Work, "briefcase", "Work"), (Page::Focus, "timer", "Focus"), (Page::Health, "pill", "Health"), (Page::Meals, "meal", "Meals"),
    (Page::Passwords, "key", "Passwords"), (Page::Settings, "settings", "Settings")];

/// sidebar group label shown before page (expanded sidebar only)
fn group_before(page: Page) -> Option<&'static str> {
    match page {
        Page::Today => Some("Plan"),
        Page::Notes => Some("Write"),
        Page::School => Some("School and work"),
        Page::Focus => Some("Wellbeing"),
        _ => None,
    }
}

pub struct QuireWindow {
    pub services: Services,
    /// phone: "More" page list open (bottom bar holds 4 pages + More)
    more: bool,
    /// android share check: last time (s)
    shared_checked: f64,
    changes: Changes,
    pub page: Page,
    alerts: super::alerts::Alerts,
    updates: super::updates_ui::UpdatesUi,
    /// off for screenshots (no notifications from ci)
    pub alerts_on: bool,
    today: TodayPage,
    pub week: WeekPage,
    tasks: TasksPage,
    notes: NotesPage,
    settings: SettingsPage,
    school: SchoolPage,
    work: WorkPage,
    focus: FocusPage,
    pub health: HealthPage,
    meals: MealsPage,
    passwords: PasswordsPage,
    ideas: IdeasPage,
}

/// sidebar names in order (shortcuts list)
pub fn page_names() -> Vec<String> {
    PAGES.iter().map(|p| t(p.2)).collect()
}

impl QuireWindow {
    pub fn new(services: Services) -> Self {
        let changes = Changes::watch(&services.bus);
        let today = TodayPage::new(services.planner.today());
        let week = WeekPage::new(services.planner.today());
        Self { services, more: false, shared_checked: -10.0, changes, page: Page::Today, alerts: Default::default(), updates: Default::default(), alerts_on: true, today, week, tasks: TasksPage::default(), notes: NotesPage::default(), settings: SettingsPage::default(), school: SchoolPage::default(), work: WorkPage::default(), focus: FocusPage::default(), health: HealthPage::default(), meals: MealsPage::default(), passwords: PasswordsPage::default(), ideas: IdeasPage::default() }
    }

    /// desktop shortcut | `quire --water`: log a glass without opening the window (= python `drink_glass`)
    pub fn drink_glass(&mut self) {
        let s = &self.services;
        if s.water.add(s.water.profile().glass_ml, None).is_err() {
            return;
        }
        if let Ok(seen) = s.water.overview(None) {
            let drunk = seen.drunk.to_string();
            let body = match seen.goal {
                Some(goal) => tf("{drunk} of {goal} ml today", &[("drunk", &drunk), ("goal", &goal.to_string())]),
                None => tf("{drunk} ml today", &[("drunk", &drunk)]),
            };
            s.notifier.notify(&t("Glass of water logged"), &body);
        }
    }

    /// android "Share" -> Quire: the text becomes an idea, shown on Ideas (checked ~1/s)
    fn shared_in(&mut self, ctx: &egui::Context) {
        if !cfg!(target_os = "android") {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.shared_checked < 1.0 {
            return;
        }
        self.shared_checked = now;
        if let Some(text) = super::files::take_shared() {
            let added = self.services.ideas.add(text.trim());
            if let Err(e) = &added { eprintln!("quire: shared text not saved: {e:?}"); }
            if !text.trim().is_empty() && added.is_ok() {
                self.page = Page::Ideas;
                self.more = false;
            }
        }
    }

    /// tray "New idea…" | Ctrl+I
    pub fn new_idea(&mut self) {
        self.page = Page::Ideas;
        self.ideas.focus_entry = true;
    }

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        // = python main_window shortcuts; shift ones first (plain consume_key would eat them)
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        for (key, which) in [(Key::W, "shift"), (Key::E, "event"), (Key::C, "courses")] {
            if pressed(shift, key) {
                self.go(Page::Week);
                self.week.open_editor(&self.services, which);
            }
        }
        // day grid zoom (Today, Week)
        for (key, step) in [(Key::Equals, 1), (Key::Plus, 1), (Key::Minus, -1), (Key::Num0, 0)] {
            if pressed(Modifiers::COMMAND, key) {
                super::time_grid::zoom(step);
            }
        }
        if pressed(Modifiers::COMMAND, Key::Comma) {
            self.go(Page::Settings);
        }
        if pressed(Modifiers::COMMAND, Key::D) {
            self.go(Page::Today);
            self.today.jump_today(&self.services);
        }
        if pressed(Modifiers::COMMAND, Key::R) {
            self.go(Page::School);
            self.school.start_sync(&self.services);
        }
        if pressed(Modifiers::COMMAND, Key::F) {
            self.go(Page::Notes);
            self.notes.focus_search = true;
        }
        if self.page != Page::Notes && pressed(Modifiers::COMMAND, Key::N) {
            self.go(Page::Notes); // notes page itself makes the note on Ctrl+N
            self.notes.new_note(&self.services);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::I)) {
            self.page = Page::Ideas;
            self.ideas.focus_entry = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            self.go(Page::Tasks);
            self.tasks.new_task(self.services.planner.today());
        }
        for (i, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
            if ctx.input_mut(|inp| inp.consume_key(Modifiers::COMMAND, key)) {
                self.go(PAGES[i].0);
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        self.keys(ui.ctx());
        self.shared_in(ui.ctx());
        // pomodoro, reminders, digest: whatever page is shown, also hidden in the tray
        if self.alerts_on {
            self.alerts.tick(ui.ctx(), &self.services);
        }
        self.updates.ui(ui.ctx(), th, &self.services, self.alerts_on);
        let width = width_class(ui.available_width());
        egui::Frame::new().fill(th.bg).inner_margin(egui::Margin::same(GAP as i8)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match width {
                WidthClass::Compact => self.phone(ui, th),
                _ => {
                    let side = if width == WidthClass::Expanded { 230.0 } else { 72.0 };
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui(egui::Vec2::new(side, ui.available_height()), |ui| {
                            ui.set_width(side);
                            ui.vertical(|ui| self.sidebar(ui, th, width == WidthClass::Expanded));
                        });
                        ui.add_space(GAP);
                        ui.vertical(|ui| self.page_ui(ui, th, width));
                    });
                }
            }
        });
    }

    /// compact (phone): page above, bottom bar = 4 pages + More ; system bars kept clear (`safe_area`)
    fn phone(&mut self, ui: &mut Ui, th: &Tokens) {
        const BAR: f32 = 68.0;
        const MAIN: [Page; 4] = [Page::Today, Page::Week, Page::Tasks, Page::Notes];
        let safe = quezka_kit::safe_area(ui.ctx());
        let full = ui.available_rect_before_wrap();
        let bar = egui::Rect::from_min_max(egui::pos2(full.left() - GAP, full.bottom() + GAP - BAR - f32::from(safe.bottom)),
            egui::pos2(full.right() + GAP, full.bottom() + GAP));
        // landscape: cutout | gesture inset left/right
        let (inset_l, inset_r) = (f32::from(safe.left), f32::from(safe.right));
        let body = egui::Rect::from_min_max(full.min + egui::vec2(inset_l, f32::from(safe.top)), egui::pos2(full.right() - inset_r, bar.top() - 4.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(body);
            if self.more {
                self.more_list(ui, th);
            } else {
                self.page_ui(ui, th, WidthClass::Compact);
            }
        });
        let p = ui.painter();
        p.rect_filled(bar, 0.0, th.raised);
        p.hline(bar.x_range(), bar.top(), egui::Stroke::new(1.0, th.border.gamma_multiply(0.6)));
        let items: Vec<(Option<Page>, &str, String)> = MAIN.iter()
            .map(|pg| { let (_, glyph, name) = PAGES.iter().find(|(x, _, _)| x == pg).copied().unwrap_or(PAGES[0]); (Some(*pg), glyph, t(name)) })
            .chain([(None, "menu", t("More"))]).collect();
        let cw = (bar.width() - inset_l - inset_r) / items.len() as f32;
        for (i, (page, glyph, name)) in items.into_iter().enumerate() {
            let cell = egui::Rect::from_min_size(egui::pos2(bar.left() + inset_l + i as f32 * cw, bar.top()), egui::vec2(cw, BAR));
            let on = match page { Some(pg) => !self.more && self.page == pg, None => self.more || !MAIN.contains(&self.page) };
            let r = ui.interact(cell, ui.scope_id().with(("phone-tab", i)), egui::Sense::click());
            let pill = egui::Rect::from_center_size(egui::pos2(cell.center().x, cell.top() + 22.0), egui::vec2(56.0, 30.0));
            if on {
                p.rect_filled(pill, egui::CornerRadius::same(15), th.accent_soft);
            }
            let ink = if on { th.accent } else { th.muted };
            quezka_kit::icons::icon(p, egui::Rect::from_center_size(pill.center(), egui::Vec2::splat(22.0)), glyph, on, ink);
            // fit <- ru "Календарь" @ 64 px cell overflowed
            let label_ink = if on { th.text } else { th.muted };
            let g = w::fit(ui, &name, 13.0, 11.0, Weight::SemiBold, label_ink, cw - 6.0);
            p.galley(egui::pos2(cell.center().x - g.size().x / 2.0, cell.top() + 50.0 - g.size().y / 2.0), g, label_ink);
            if r.clicked() {
                match page {
                    Some(pg) => { self.go(pg); self.more = false; }
                    None => self.more = !self.more,
                }
            }
        }
    }

    /// phone "More": every other page as a big row
    fn more_list(&mut self, ui: &mut Ui, th: &Tokens) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label(w::text(t("More"), 28.0, th.text, quezka_kit::fonts::Weight::Bold));
            ui.add_space(8.0);
            for (page, glyph, name) in PAGES.iter().skip(4) {
                let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 56.0), egui::Sense::click());
                let p = ui.painter();
                if r.hovered() || self.page == *page {
                    p.rect_filled(rect, egui::CornerRadius::same(14), if self.page == *page { th.accent_soft } else { th.hover });
                }
                quezka_kit::icons::icon(p, egui::Rect::from_center_size(egui::pos2(rect.left() + 28.0, rect.center().y), egui::Vec2::splat(24.0)),
                    glyph, false, th.text);
                p.text(egui::pos2(rect.left() + 56.0, rect.center().y), egui::Align2::LEFT_CENTER, t(name),
                    quezka_kit::fonts::Weight::SemiBold.font(17.0), th.text);
                if r.clicked() {
                    self.go(*page);
                    self.more = false;
                }
            }
        });
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens, labels: bool) {
        if labels {
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 9.0, th.accent);
                quezka_kit::icons::icon(ui.painter(), r.shrink(5.0), "notes", true, th.on_accent);
                ui.label(w::text("Quire", 24.0, th.text, Weight::Bold));
            });
        }
        // settings pinned under scroll <- cut off @ 768 high (13 rows + groups > screen)
        let row = if labels { 46.0 } else { 72.0 };
        let mut go = None;
        let chosen = self.page;
        let item = |ui: &mut Ui, page: Page, glyph: &'static str, name: &str| {
            if labels { w::sidebar_item(ui, th, glyph, &t(name), chosen == page) } else { w::nav_item(ui, th, glyph, &t(name), chosen == page) }
        };
        let room = (ui.available_height() - row).max(80.0);
        egui::ScrollArea::vertical().id_salt("sidebar").auto_shrink([false, true]).max_height(room).show(ui, |ui| {
            if labels {
                // tight @ 768 high -> shrink gaps first <- last row half hidden under pinned settings
                let rows = PAGES.iter().filter(|(p, _, _)| *p != Page::Settings).count() as f32;
                let groups = PAGES.iter().filter(|(p, _, _)| group_before(*p).is_some()).count() as f32;
                let fixed = rows * 42.0 + groups * 26.0;
                let gap = ((room - fixed) / (rows + groups)).clamp(0.0, ui.spacing().item_spacing.y);
                ui.spacing_mut().item_spacing.y = gap;
            }
            for (page, glyph, name) in PAGES {
                if page == Page::Settings {
                    continue;
                }
                if labels {
                    if let Some(group) = group_before(page) {
                        w::sidebar_group(ui, th, &t(group));
                    }
                }
                if item(ui, page, glyph, name) {
                    go = Some(page);
                }
            }
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let (page, glyph, name) = PAGES[PAGES.len() - 1];
            if item(ui, page, glyph, name) {
                go = Some(page);
            }
        });
        if let Some(page) = go {
            self.go(page);
        }
    }

    fn page_ui(&mut self, ui: &mut Ui, th: &Tokens, width: WidthClass) {
        // class notes asked for on Today | Week
        if let Some(id) = self.today.open_note.take().or_else(|| self.week.open_note.take()) {
            self.notes.open(&self.services, id);
            self.page = Page::Notes;
        }
        super::format::set_currency(&self.services.startup.currency());
        if std::mem::take(&mut self.today.open_ideas) {
            self.page = Page::Ideas;
        }
        let count = self.changes.count();
        match self.page {
            Page::Today => self.today.ui(ui, th, &self.services, count, width),
            Page::Week => self.week.ui(ui, th, &self.services, count),
            Page::Tasks => self.tasks.ui(ui, th, &self.services, count),
            Page::Notes => self.notes.ui(ui, th, &self.services, count),
            Page::School => self.school.ui(ui, th, &self.services, count),
            Page::Work => self.work.ui(ui, th, &self.services, count),
            Page::Focus => self.focus.ui(ui, th, &self.services, count),
            Page::Health => self.health.ui(ui, th, &self.services, count),
            Page::Meals => self.meals.ui(ui, th, &self.services, count),
            Page::Passwords => self.passwords.ui(ui, th, &self.services),
            Page::Settings => {
                self.settings.ui(ui, th, &self.services);
                if std::mem::take(&mut self.settings.check_now) {
                    self.updates.check(&self.services, true);
                }
            }
            Page::Ideas => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.ideas.ui(ui, th, &self.services, count));
            }
        }
    }

    /// page switch: leaving page flushes unsaved journal | note first (sidebar, bottom bar, more, keys)
    fn go(&mut self, page: Page) {
        if self.page == Page::Today && page != Page::Today {
            self.today.flush_journal(&self.services);
        }
        if self.page == Page::Notes && page != Page::Notes {
            self.notes.flush(&self.services);
        }
        self.page = page;
    }

    /// before quit: unsaved day notes
    pub fn flush(&mut self) {
        self.today.flush_journal(&self.services);
        self.notes.flush(&self.services);
        self.passwords.lock(&self.services); // window away: vault locked
    }
}
