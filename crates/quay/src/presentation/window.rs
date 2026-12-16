//! One window: one list in 3 groups (updates | installed | not installed) ; every row = icon, words, version, 1 button.
//! only `Update all` filled ; narrow -> version goes under the name

use std::sync::mpsc::{channel, Receiver, Sender};

use egui::{Align2, FontId, Pos2, Rect, Sense, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::{App, Tokens};

use super::i18n::{t, tf};
use crate::application::service::{download_and_install, AppStatus, Releases, State, SuiteService};
use crate::application::QuayError;

const ICON: f32 = 44.0;
const ROW: f32 = 72.0;
const BUTTON: f32 = 140.0;
const VERSION: f32 = 190.0;
const PAGE: f32 = 1040.0; // list stays this wide <- button too far from its app name on big screens
const WITH_VERSION: f32 = 760.0; // page narrower -> version under the name

/// What a background job tells the window.
enum Event {
    Checked(Result<Releases, QuayError>),
    Progress(&'static str, u64, u64),
    Installing(&'static str),
    Installed(&'static str, Result<(), QuayError>),
}

pub struct QuayWindow {
    service: SuiteService,
    icon: fn(&str) -> Option<&'static [u8]>,
    statuses: Vec<AppStatus>,
    message: String,
    checking: bool,
    /// The app being downloaded or installed, with its progress (None while the installer runs).
    busy: Option<(&'static str, Option<f32>)>,
    queue: Vec<&'static str>,
    failed: Vec<String>,
    queue_total: usize,
    sender: Sender<Event>,
    events: Receiver<Event>,
    ctx: Option<egui::Context>,
    /// Started at login: stay out of the way unless an update is waiting.
    pub quiet: bool,
    pub wants_close: bool,
    pub wants_show: bool,
    /// autostart state cached <- windows `reg query` = new process; per frame -> lag
    autostart: Option<bool>,
}

/// A kit button `width` points wide (they fill whatever width they're given).
fn sized(ui: &mut egui::Ui, th: &Tokens, width: f32, label: &str, glyph: Option<&'static str>, kind: Kind) -> bool {
    ui.allocate_ui(Vec2::new(width, 46.0), |ui| {
        ui.set_width(width);
        w::button(ui, th, label, glyph, kind, 44.0)
    })
    .inner
}

impl QuayWindow {
    pub fn new(service: SuiteService, icon: fn(&str) -> Option<&'static [u8]>, quiet: bool) -> Self {
        let (sender, events) = channel();
        let mut window = Self {
            statuses: service.statuses(),
            service,
            icon,
            message: String::new(),
            checking: false,
            busy: None,
            queue: Vec::new(),
            failed: Vec::new(),
            queue_total: 0,
            sender,
            events,
            ctx: None,
            quiet,
            wants_close: false,
            wants_show: false,
            autostart: None,
        };
        window.check();
        window
    }

    /// For screenshots and tests: wait for the background check to finish.
    pub fn settle(&mut self) {
        while self.checking || self.busy.is_some() {
            match self.events.recv_timeout(std::time::Duration::from_secs(30)) {
                Ok(e) => self.handle(e),
                Err(_) => break,
            }
        }
    }

    pub fn check(&mut self) {
        self.checking = true;
        self.message.clear(); // header shows checking state
        let feed = self.service.feed();
        let apps = self.service.apps().to_vec();
        let tx = self.sender.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Event::Checked(SuiteService::fetch(&*feed, &apps)));
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        });
    }

    fn install(&mut self, key: &'static str) {
        let asset = match self.service.asset_for(key) {
            Ok(a) => a,
            Err(e) => {
                self.finished(key, Err(e));
                return;
            }
        };
        self.busy = Some((key, Some(0.0)));
        let (feed, platform, tx, ctx) = (self.service.feed(), self.service.platform(), self.sender.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let poke = || {
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            };
            let progress = |done, total| {
                let _ = tx.send(Event::Progress(key, done, total));
                poke();
            };
            let installing = || {
                let _ = tx.send(Event::Installing(key));
                poke();
            };
            let result = download_and_install(&*feed, &*platform, key, &asset, &progress, &installing);
            let _ = tx.send(Event::Installed(key, result));
            poke();
        });
    }

    fn install_all(&mut self) {
        self.queue = self.service.pending_updates();
        self.queue_total = self.queue.len();
        self.failed.clear();
        self.next_in_queue();
    }

    fn next_in_queue(&mut self) {
        if self.queue.is_empty() {
            if self.queue_total > 0 {
                self.message = if self.failed.is_empty() {
                    t("All up to date.")
                } else {
                    tf("Not updated: {names}.", &[("names", &self.failed.join(", "))])
                };
                self.queue_total = 0;
            }
            return;
        }
        let key = self.queue.remove(0);
        let done = (self.queue_total - self.queue.len()).to_string();
        self.message = tf("Updating {done} of {total}…", &[("done", &done), ("total", &self.queue_total.to_string())]);
        self.install(key);
    }

    fn name(key: &str) -> &'static str {
        crate::domain::catalog::by_key(key).map(|a| a.name).unwrap_or("")
    }

    fn finished(&mut self, key: &'static str, result: Result<(), QuayError>) {
        self.busy = None;
        match result {
            Ok(()) => {
                if self.queue_total == 0 {
                    self.message = tf("{name} is installed.", &[("name", Self::name(key))]);
                }
            }
            Err(e) => {
                self.message = tf("{name}: {error}", &[("name", Self::name(key)), ("error", &t(&e.0))]);
                self.failed.push(Self::name(key).to_string());
            }
        }
        self.statuses = self.service.statuses();
        self.next_in_queue();
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Checked(Ok(releases)) => {
                self.checking = false;
                self.message.clear();
                self.service.remember(releases);
                self.statuses = self.service.statuses();
                if self.quiet {
                    self.quiet = false;
                    if self.service.has_updates() { self.wants_show = true } else { self.wants_close = true }
                }
            }
            Event::Checked(Err(e)) => {
                self.checking = false;
                self.message = t(&e.0);
                if self.quiet {
                    self.wants_close = true; // offline at login: nothing to say
                }
            }
            Event::Progress(key, done, total) => self.busy = Some((key, Some(done as f32 / total.max(1) as f32))),
            Event::Installing(key) => {
                self.busy = Some((key, None));
                self.message = t("Installing…");
            }
            Event::Installed(key, result) => self.finished(key, result),
        }
    }

    fn version(s: &AppStatus) -> String {
        let latest = s.latest.as_deref().unwrap_or("");
        let installed = s.installed.as_deref().unwrap_or("");
        match s.state {
            State::Unavailable => String::new(),
            State::NotInstalled => latest.to_string(),
            State::Update => format!("{installed} \u{2192} {latest}"),
            State::UpToDate => installed.to_string(),
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, th: &Tokens, s: &AppStatus) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
        let wide = rect.width() >= WITH_VERSION;
        let update = s.state == State::Update;
        let version = Self::version(s);

        let icon = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - ICON / 2.0), Vec2::splat(ICON));
        if !(self.icon)(s.app.key).is_some_and(|svg| quezka_kit::icons::picture(ui.painter(), icon, s.app.key, svg)) {
            ui.painter().rect_filled(icon, 12.0, th.accent_soft);
        }

        // right edge: one button slot, then `more` slot ; same x every row
        let more = Rect::from_center_size(Pos2::new(rect.right() - w::TOUCH / 2.0, rect.center().y), Vec2::splat(w::TOUCH));
        let action = Rect::from_min_size(Pos2::new(more.left() - 8.0 - BUTTON, rect.center().y - 22.0), Vec2::new(BUTTON, 44.0));
        let versions = action.left() - 16.0 - VERSION;
        let words = Rect::from_min_max(Pos2::new(icon.right() + 16.0, rect.top()), Pos2::new(if wide { versions } else { action.left() } - 16.0, rect.bottom()));

        let name = w::fit(ui, s.app.name, 18.0, 16.0, Weight::SemiBold, th.text, words.width());
        let under = if wide || version.is_empty() { t(s.app.tagline) } else { version.clone() };
        let under = ui.painter().layout_job(elided(&under, if wide { th.muted } else { th.text }, words.width()));
        let top = words.center().y - (name.size().y + 2.0 + under.size().y) / 2.0;
        let below = top + name.size().y + 2.0;
        ui.painter().galley(Pos2::new(words.left(), top), name, th.text);
        ui.painter().galley(Pos2::new(words.left(), below), under, th.muted);
        if wide && !version.is_empty() {
            let (ink, weight) = if update { (th.text, Weight::SemiBold) } else { (th.muted, Weight::Regular) };
            ui.painter().text(Pos2::new(versions, rect.center().y), Align2::LEFT_CENTER, version, FontId::new(16.0, weight.family()), ink);
        }

        let mut slot = ui.new_child(egui::UiBuilder::new().max_rect(action));
        match self.busy {
            Some((key, fraction)) if key == s.app.key => {
                slot.add_space(18.0);
                match fraction {
                    Some(f) => w::progress(&mut slot, th, egui::Id::NULL.with(("quay-progress", key)), f, th.accent, 8.0),
                    None => w::indeterminate(&mut slot, th),
                }
            }
            _ => self.action(&mut slot, th, s),
        }
        if !s.page_url.is_empty() || (update && s.installed.is_some()) {
            let mut slot = ui.new_child(egui::UiBuilder::new().max_rect(more));
            let anchor = w::more_anchor(&mut slot, th, &t("More"));
            quezka_kit::forms::menu(th, &anchor, |ui| {
                if update && quezka_kit::forms::menu_item(ui, th, Some("play"), &t("Open"), false) {
                    self.open(s);
                }
                if !s.page_url.is_empty() && quezka_kit::forms::menu_item(ui, th, Some("file-text"), &t("What's new"), false) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&s.page_url));
                }
            });
        }
    }

    fn open(&mut self, s: &AppStatus) {
        if let Err(e) = self.service.launch(s.app.key) {
            self.message = tf("{name}: {error}", &[("name", s.app.name), ("error", &t(&e.0))]);
        }
    }

    /// the one button of a row
    fn action(&mut self, ui: &mut egui::Ui, th: &Tokens, s: &AppStatus) {
        let idle = self.busy.is_none();
        match s.state {
            State::Update if idle => {
                if w::button(ui, th, &t("Update"), None, Kind::Tonal, 44.0) {
                    self.install(s.app.key);
                }
            }
            State::NotInstalled if idle => {
                if w::button(ui, th, &t("Install"), None, Kind::Outlined, 44.0) {
                    self.install(s.app.key);
                }
            }
            State::Unavailable if s.installed.is_none() => {
                if !s.page_url.is_empty() && w::button(ui, th, &t("Releases page"), None, Kind::Text, 44.0) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&s.page_url));
                }
            }
            _ => {
                if s.installed.is_some() && w::button(ui, th, &t("Open"), None, Kind::Outlined, 44.0) {
                    self.open(s);
                }
            }
        }
    }

    fn group(&mut self, ui: &mut egui::Ui, th: &Tokens, title: &str, count: bool, rows: &[&AppStatus]) {
        if rows.is_empty() {
            return;
        }
        w::group_title(ui, th, title, count.then_some(rows.len()));
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, s) in rows.iter().enumerate() {
                if i > 0 {
                    w::row_line(ui, th, ICON + 16.0);
                }
                self.row(ui, th, s);
            }
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, th: &Tokens, waiting: usize) {
        let title = if waiting > 0 { tf("Updates waiting: {n}", &[("n", &waiting.to_string())]) } else { t("The suite") };
        let subtitle = if self.checking {
            t("Checking for updates…")
        } else if !self.message.is_empty() {
            self.message.clone()
        } else if waiting > 0 {
            String::new()
        } else {
            t("All up to date.")
        };
        let idle = self.busy.is_none();
        let room = if waiting > 0 && idle { 220.0 + 8.0 + w::TOUCH } else { w::TOUCH };
        w::page_header(ui, th, &title, &subtitle, room, |ui| {
            let check = |me: &mut Self, ui: &mut egui::Ui| {
                if me.checking {
                    ui.add_sized(Vec2::splat(w::TOUCH), egui::Spinner::new().size(22.0).color(th.accent));
                } else if idle && w::icon_anchor(ui, th, "refresh", &t("Check for updates")).clicked() {
                    me.check();
                }
            };
            check(self, ui);
            if waiting > 0 && idle && sized(ui, th, 220.0, &t("Update all"), Some("download"), Kind::Filled) {
                self.install_all();
            }
        });
    }
}

/// one line, cut with `…`
fn elided(words: &str, ink: egui::Color32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple_singleline(words.to_string(), FontId::new(16.0, Weight::Regular.family()), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    job
}

impl App for QuayWindow {
    fn ui(&mut self, root: &mut egui::Ui, th: &Tokens) {
        let ctx = root.ctx().clone();
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
        if self.checking {
            // first check spawned before ctx known -> no wake from thread; spinner needs frames anyway
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
        if self.wants_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.wants_show {
            // started at login without a window: updates found => open it
            self.wants_show = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        let statuses = self.statuses.clone();
        let updates: Vec<&AppStatus> = statuses.iter().filter(|s| s.state == State::Update).collect();
        let installed: Vec<&AppStatus> = statuses.iter().filter(|s| s.state != State::Update && s.installed.is_some()).collect();
        let rest: Vec<&AppStatus> = statuses.iter().filter(|s| s.state != State::Update && s.installed.is_none()).collect();

        let margin = w::page_margin(root);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th.bg)).show(root, |ui| {
            let side = ((ui.available_width() - PAGE) / 2.0).max(margin);
            let frame = egui::Frame::new().inner_margin(egui::Margin { left: side as i8, right: side as i8, top: 16, bottom: 0 });
            frame.show(ui, |ui| self.header(ui, th, updates.len()));
            // scroll area = full width <- bar at window edge, not over buttons
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: side as i8, right: side as i8, top: 0, bottom: 24 }).show(ui, |ui| {
                    self.group(ui, th, &t("Updates"), false, &updates);
                    self.group(ui, th, &t("Installed"), true, &installed);
                    self.group(ui, th, &t("Not installed"), true, &rest);
                    if self.service.autostart_supported() {
                        ui.add_space(24.0);
                        let on = *self.autostart.get_or_insert_with(|| self.service.autostart_enabled());
                        if w::switch_row(ui, th, &t("Start with the computer"), on) {
                            if let Err(e) = self.service.set_autostart(!on) {
                                self.message = t(&e.0);
                            }
                            self.autostart = None; // re-read once
                        }
                    }
                });
            });
        });
    }
}
