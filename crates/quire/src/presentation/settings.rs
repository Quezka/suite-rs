//! settings (= python `presentation/settings.py` + `sync_ui.py`): language, startup, reminders + digest, do not disturb,
//! system calendar, sync (quire server; sign in on a worker thread), updates

use std::sync::mpsc::{channel, Receiver};

use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::i18n::{set_language, system_language, Lang};
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::i18n::{t, tf};
use crate::application::errors::AppResult;
use crate::application::ports::{CloudConfig, CloudSession};
use crate::application::services::Services;
use crate::application::sync::{SyncExchange, SyncService};

enum Job {
    SignIn(Receiver<AppResult<(CloudConfig, CloudSession)>>),
    Sync(Receiver<AppResult<SyncExchange>>),
}

#[derive(Default)]
pub struct SettingsPage {
    notice: Notice,
    job: Option<Job>,
    setting_up: bool,
    address: String,
    /// firebase instead of a quire server (python: "Sync through")
    firebase: bool,
    project_id: String,
    api_key: String,
    email: String,
    password: String,
    invite: String,
    create: bool,
    replace: bool,
    /// "Check now" tapped: window runs the check (owns the update flow)
    pub check_now: bool,
    /// phone setup dialog open; with the register login too
    phone: Option<bool>,
}

const LANGS: [(&str, &str); 4] = [("", "System default"), ("en", "English"), ("it", "Italiano"), ("ru", "Русский")];

impl SettingsPage {
    fn poll(&mut self, ui: &Ui, s: &Services) {
        let Some(job) = &self.job else { return };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        match job {
            Job::SignIn(rx) => match rx.try_recv() {
                Ok(Ok((config, session))) => {
                    self.job = None;
                    match s.sync.connect(&config, &session, self.replace) {
                        Ok(()) => {
                            self.setting_up = false;
                            self.password.clear();
                            self.notice.say(tf("Signed in as {email}", &[("email", &session.email)]));
                            self.start_sync(s);
                        }
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
                Ok(Err(e)) => {
                    self.job = None;
                    self.notice.fail(t(&e.to_string()));
                }
                Err(_) => {}
            },
            Job::Sync(rx) => match rx.try_recv() {
                Ok(r) => {
                    self.job = None;
                    match r.and_then(|ex| s.sync.finish(&ex)) {
                        Ok(_) => self.notice.say(t("Sync")),
                        Err(e) => {
                            let _ = s.sync.failed(&e);
                            self.notice.fail(tf("Sync failed unexpectedly: {error}", &[("error", &t(&e.to_string()))]));
                        }
                    }
                }
                Err(_) => {}
            },
        }
    }

    fn start_sync(&mut self, s: &Services) {
        match s.sync.prepare() {
            Ok(job) => {
                let (tx, rx) = channel();
                let cloud = s.sync.cloud.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(SyncService::exchange(&*cloud, &job)); // network off the ui thread
                });
                self.job = Some(Job::Sync(rx));
            }
            Err(e) => self.notice.fail(t(&e.to_string())),
        }
    }

    fn start_sign_in(&mut self, s: &Services) {
        let checked = if self.firebase {
            SyncService::check(&self.project_id, &self.api_key, &self.email, &self.password)
        } else {
            SyncService::check_server(&self.address, &self.email, &self.password)
        };
        let config = match checked {
            Ok(c) => c,
            Err(e) => return self.notice.fail(t(&e.to_string())),
        };
        let (tx, rx) = channel();
        let cloud = s.sync.cloud.clone();
        let (email, password, create, invite) = (self.email.clone(), self.password.clone(), self.create, self.invite.clone());
        std::thread::spawn(move || {
            let r = SyncService::authenticate(&*cloud, &config, &email, &password, create, &invite).map(|session| (config, session));
            let _ = tx.send(r);
        });
        self.job = Some(Job::SignIn(rx));
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        self.poll(ui, s);
        page_title(ui, th, &t("Settings"), &tf("Quire {version}", &[("version", env!("CARGO_PKG_VERSION"))]));
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(960.0)); // bare val widens narrow window
            let fail = |n: &mut Notice, r: AppResult| if let Err(e) = r { n.fail(t(&e.to_string())) };

            w::settings_card(ui, th, Some(&t("Look")), |ui| {
                ui.label(w::text(t("Appearance"), 15.0, th.muted, Weight::Medium));
                let mode = s.startup.theme();
                ui.horizontal_wrapped(|ui| {
                    for (m, label) in [("system", t("Match system")), ("light", t("Light")), ("dark", t("Dark"))] {
                        if w::filter_chip(ui, th, &label, mode == m) {
                            fail(&mut self.notice, s.startup.set_theme(m));
                        }
                    }
                });
                let hc = s.startup.high_contrast();
                if w::switch_row(ui, th, &t("High contrast (black and white, thick lines)"), hc) {
                    fail(&mut self.notice, s.startup.set_high_contrast(!hc));
                }
                ui.label(w::text(t("Interface size"), 15.0, th.muted, Weight::Medium));
                let scale = s.startup.ui_scale();
                // 9 sizes = dropdown (was a row of chips)
                let shown = if scale == 0 { t("Automatic") } else { format!("{scale}%") };
                f::select(ui, th, "ui-scale", &shown, 220.0, |ui| {
                    if f::select_item(ui, th, &t("Automatic"), scale == 0) {
                        fail(&mut self.notice, s.startup.set_ui_scale(0));
                    }
                    for p in crate::application::startup::UI_SCALES {
                        if f::select_item(ui, th, &format!("{p}%"), scale == p) {
                            fail(&mut self.notice, s.startup.set_ui_scale(p));
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(w::text(t("Language"), 15.0, th.muted, Weight::Medium));
                let chosen = s.startup.language();
                ui.horizontal_wrapped(|ui| {
                    for (code, name) in LANGS {
                        let label = if code.is_empty() { t(name) } else { name.to_string() };
                        if w::filter_chip(ui, th, &label, chosen == code) {
                            fail(&mut self.notice, s.startup.set_language(code));
                            set_language(Lang::from_code(code).unwrap_or_else(|| system_language("QUIRE_LANG")));
                        }
                    }
                });
            });

            w::settings_card(ui, th, Some(&t("Currency")), |ui| {
                let chosen = s.startup.currency();
                // dropdown (chips wrapped to 2 rows)
                let shown = super::format::CURRENCIES.iter().find(|c| c.0 == chosen)
                    .map(|(_, name, symbol)| format!("{} ({symbol})", t(name))).unwrap_or_else(|| t("System default"));
                f::select(ui, th, "currency", &shown, 260.0, |ui| {
                    if f::select_item(ui, th, &t("System default"), chosen.is_empty()) {
                        fail(&mut self.notice, s.startup.set_currency(""));
                    }
                    for (code, name, symbol) in super::format::CURRENCIES {
                        if f::select_item(ui, th, &format!("{} ({symbol})", t(name)), chosen == code) {
                            fail(&mut self.notice, s.startup.set_currency(code));
                        }
                    }
                });
                ui.label(w::text(tf("Shows as {amount} per hour", &[("amount", &super::format::money(12.5))]), 13.0, th.muted, Weight::Regular));
            });

            // android: no login item, no window close => card hidden
            if cfg!(not(target_os = "android")) {
                w::settings_card(ui, th, Some(&t("Startup")), |ui| {
                    if s.startup.can_start_on_login() {
                        let on = s.startup.start_on_login();
                        if w::switch_row(ui, th, &t("Start Quire when I log in"), on) {
                            fail(&mut self.notice, s.startup.set_start_on_login(!on));
                        }
                    }
                    let bg = s.startup.background_on_close();
                    if w::switch_row(ui, th, &t("Keep running in the background when the window is closed"), bg) {
                        fail(&mut self.notice, s.startup.set_background_on_close(!bg));
                    }
                });
            }

            w::settings_card(ui, th, Some(&t("Reminders")), |ui| {
                let line = if cfg!(target_os = "android") { t("A notification before things start.") } else { t("A desktop notification before things start, while Quire is open.") };
                ui.label(w::text(line, 15.0, th.muted, Weight::Regular));
                let mut r = s.reminders.settings();
                let before = r.clone();
                ui.horizontal_wrapped(|ui| {
                    if w::filter_chip(ui, th, &t("Off"), r.minutes_before.is_none()) {
                        r.minutes_before = None;
                    }
                    for m in [0, 5, 10, 15, 30, 60] {
                        let label = if m == 0 { t("When it starts") } else { tf("{minutes} min before", &[("minutes", &m.to_string())]) };
                        if w::filter_chip(ui, th, &label, r.minutes_before == Some(m)) {
                            r.minutes_before = Some(m);
                        }
                    }
                });
                if r.minutes_before.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        for (label, v) in [(t("Events"), &mut r.events), (t("Classes"), &mut r.classes), (t("Work shifts"), &mut r.shifts)] {
                            if w::filter_chip(ui, th, &label, *v) {
                                *v = !*v;
                            }
                        }
                    });
                }
                if r != before {
                    fail(&mut self.notice, s.reminders.save_settings(r));
                }
                let chime = s.startup.chime();
                if w::switch_row(ui, th, &t("Play Quire's chime with notifications"), chime) {
                    fail(&mut self.notice, s.startup.set_chime(!chime));
                }
                if chime && f::inline_button(ui, th, &t("Play"), Kind::Text) {
                    s.notifier.notify(&t("Reminders"), &t("A desktop notification before things start, while Quire is open."));
                }
                let on = s.digest.enabled();
                if w::switch_row(ui, th, &t("Morning and evening digest"), on) {
                    fail(&mut self.notice, s.digest.set_enabled(!on));
                }
                ui.label(w::text(t("At 7:30 your day; at 21:30 tomorrow and today's ideas."), 15.0, th.muted, Weight::Regular));
            });

            w::settings_card(ui, th, Some(&t("Do Not Disturb")), |ui| {
                if !s.quiet.available() {
                    let line = if cfg!(target_os = "android") { t("Quire can't switch Do Not Disturb on this phone yet.") }
                        else { t("Quire can't switch Do Not Disturb on this desktop yet (GNOME only for now).") };
                    ui.label(w::text(line, 15.0, th.muted, Weight::Regular));
                    return;
                }
                let mut q = s.quiet.settings();
                let before = q;
                if w::switch_row(ui, th, &t("Silence notifications while things are on"), q.enabled) {
                    q.enabled = !q.enabled;
                }
                if q.enabled {
                    ui.horizontal_wrapped(|ui| {
                        for (label, v) in [(t("Classes"), &mut q.classes), (t("Events"), &mut q.events), (t("Work shifts"), &mut q.shifts),
                                           (t("Only events marked #quiet"), &mut q.marked_only)] {
                            if w::filter_chip(ui, th, &label, *v) {
                                *v = !*v;
                            }
                        }
                    });
                }
                if q != before {
                    if let Err(e) = s.quiet.save_settings(q) {
                        self.notice.fail(t(&e.to_string()));
                    }
                }
            });

            w::settings_card(ui, th, Some(&t("Calendar")), |ui| {
                let on = s.calendar.enabled();
                if w::switch_row(ui, th, &t("Show my agenda in the computer's calendar"), on) {
                    fail(&mut self.notice, s.calendar.set_enabled(!on));
                }
                if on && !s.calendar.can_subscribe() && f::inline_button(ui, th, &t("Open in the calendar app"), Kind::Tonal) {
                    fail(&mut self.notice, s.calendar.open());
                }
            });

            self.sync_card(ui, th, s);

            w::settings_card(ui, th, Some(&t("Your data")), |ui| {
                let at = s.storage.location();
                ui.label(w::text(format!("{}: {}", t("Stored in"), at.display()), 13.0, th.muted, Weight::Regular));
                ui.horizontal_wrapped(|ui| {
                    if f::inline_button(ui, th, &t("Back up data…"), Kind::Tonal) {
                        let name = format!("quire-backup-{}.db", s.planner.today().format("%Y-%m-%d"));
                        if let Some(path) = super::files::save_file(&name, &t("Quire database"), &["db"]) {
                            match s.storage.backup_to(&path) {
                                Ok(()) => self.notice.say(tf("Saved a copy of your data to\n{path}", &[("path", &path.display().to_string())])),
                                Err(e) => self.notice.fail(t(&e.to_string())),
                            }
                        }
                    }
                    if f::inline_button(ui, th, &t("Open data folder"), Kind::Text) {
                        s.storage.open_folder();
                    }
                });
            });

            // no keyboard on phone
            if !cfg!(target_os = "android") {
                w::settings_card(ui, th, Some(&t("Keyboard shortcuts")), |ui| {
                    let pages = super::window::page_names().join(" / ");
                    for (keys, what) in [("Ctrl+1 … 9", pages), ("Ctrl+,", t("Settings")), ("Ctrl+Shift+W", t("New work shift")),
                        ("Ctrl+D", t("Jump to today")), ("Ctrl+R", t("Sync school register")), ("Ctrl+N", t("New note")),
                        ("Ctrl+T", t("New task")), ("Ctrl+I", t("New idea…")), ("Ctrl+Shift+E", t("New event")),
                        ("Ctrl+Shift+C", t("Courses & timetable")), ("Ctrl+F", t("Search notes"))] {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_sized([150.0, 20.0], egui::Label::new(w::text(keys, 14.0, th.text, Weight::Bold)));
                            ui.label(w::text(what, 14.0, th.muted, Weight::Regular));
                        });
                    }
                });
            }

            w::settings_card(ui, th, Some(&t("About Quire")), |ui| {
                ui.label(w::text(t("Notes, day planner and school timetable."), 15.0, th.text, Weight::Medium));
                ui.label(w::text(tf("By {developer}", &[("developer", "Quezka")]), 14.0, th.muted, Weight::Regular));
                ui.hyperlink_to(w::text("https://github.com/Quezka/quire", 14.0, th.accent, Weight::Medium), "https://github.com/Quezka/quire");
                ui.label(w::text(t("Free software under the GNU General Public License, version 3 or later."), 13.0, th.muted, Weight::Regular));
            });

            w::settings_card(ui, th, Some(&t("Updates")), |ui| {
                let on = s.updates.auto_check();
                if w::switch_row(ui, th, &t("Check for updates automatically"), on) {
                    fail(&mut self.notice, s.updates.set_auto_check(!on));
                }
                if f::inline_button(ui, th, &t("Check now"), Kind::Tonal) {
                    self.check_now = true;
                }
            });
        });
    }

    /// qr code the phone scans (= python `PhoneSetupDialog`)
    fn phone_dialog(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let Some(mut school) = self.phone else { return };
        let has_school = s.school_sync.login_for_phone().is_some();
        let mut close = false;
        let out = f::dialog(ui.ctx(), th, egui::Id::NULL.with("quire-phone"), &t("Set up your phone"), |ui| {
            ui.label(w::text(t("Install Quire on your Android phone, open More → Settings → Sync and tap “Scan the code”. The phone signs in to the same sync account and takes a copy of your data."), 14.0, th.text, Weight::Regular));
            if has_school {
                ui.horizontal(|ui| {
                    if f::checkbox(ui, th, school) { school = !school; }
                    ui.label(w::text(t("Also set up Classeviva on the phone"), 14.0, th.text, Weight::Medium));
                });
            }
            let register = if school { s.school_sync.login_for_phone() } else { None };
            match s.sync.phone_link(register.as_ref()) {
                Ok(link) => qr(ui, th, &link),
                Err(e) => { ui.label(w::text(t(&e.to_string()), 14.0, th.danger, Weight::Medium)); }
            }
            ui.label(w::text(t("This code signs in to your account: don't share a photo of it."), 13.0, th.danger, Weight::Medium));
            close = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some();
        });
        self.phone = if close || out.dismissed { None } else { Some(school) };
    }

    fn sync_card(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        self.phone_dialog(ui, th, s);
        let busy = self.job.is_some();
        w::settings_card(ui, th, Some(&t("Sync")), |ui| {
            let Ok(st) = s.sync.status() else { return };
            if st.set_up && !self.setting_up {
                ui.label(w::text(tf("Signed in as {email}", &[("email", &st.email)]), 16.0, th.text, Weight::SemiBold));
                let mut line = st.project_id.clone();
                if let Some(when) = st.last_sync {
                    line = format!("{line} · {}", tf("last synced {when}", &[("when", &when.format("%d/%m %H:%M").to_string())]));
                }
                if st.pending > 0 {
                    line = format!("{line} · {}", tf("{changes} waiting", &[("changes", &st.pending.to_string())]));
                }
                ui.label(w::text(line, 13.0, th.muted, Weight::Regular));
                if !st.problem.is_empty() {
                    ui.label(w::text(t(&st.problem), 13.0, th.danger, Weight::Medium));
                }
                ui.horizontal_wrapped(|ui| {
                    if f::inline_button(ui, th, &if busy { t("Syncing…") } else { t("Sync now") }, Kind::Filled) && !busy {
                        self.start_sync(s);
                    }
                    if f::inline_button(ui, th, &t("Set up your phone…"), Kind::Tonal) {
                        self.phone = Some(s.school_sync.login_for_phone().is_some());
                    }
                    if f::inline_button(ui, th, &t("Set up again…"), Kind::Text) {
                        self.setting_up = true;
                    }
                    if f::inline_button(ui, th, &t("Sign out of sync"), Kind::Text) {
                        if let Err(e) = s.sync.disconnect() {
                            self.notice.fail(t(&e.to_string()));
                        }
                    }
                });
                return;
            }
            if !self.setting_up {
                ui.label(w::text(t("Sync your computers"), 15.0, th.muted, Weight::Regular));
                if f::inline_button(ui, th, &t("Set up sync…"), Kind::Filled) {
                    self.setting_up = true;
                }
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if w::filter_chip(ui, th, &t("I already have one"), !self.create) { self.create = false; }
                if w::filter_chip(ui, th, &t("New account"), self.create) { self.create = true; }
            });
            ui.label(w::text(t("Sync through"), 14.0, th.muted, Weight::Medium));
            ui.horizontal_wrapped(|ui| {
                if w::filter_chip(ui, th, &t("Quire server"), !self.firebase) { self.firebase = false; }
                if w::filter_chip(ui, th, &t("Firebase"), self.firebase) { self.firebase = true; }
            });
            if self.firebase {
                f::field(ui, th, &t("Project ID"), &mut self.project_id, "quire-sync-1a2b3");
                f::field(ui, th, &t("Web API key"), &mut self.api_key, "AIza…");
            } else {
                f::field(ui, th, &t("Server address"), &mut self.address, "https://sync.example.com");
            }
            f::field(ui, th, &t("Email"), &mut self.email, &t("you@example.com"));
            ui.label(w::text(t("Password"), 14.0, th.muted, Weight::Medium));
            ui.add(egui::TextEdit::singleline(&mut self.password).password(true).desired_width(f32::INFINITY)
                .hint_text(if self.create { t("at least 6 characters") } else { String::new() }));
            if self.create && !self.firebase {
                f::field(ui, th, &t("Invite code"), &mut self.invite, &t("only if the server asks for one"));
            }
            ui.horizontal(|ui| {
                if f::checkbox(ui, th, self.replace) { self.replace = !self.replace; }
                ui.label(w::text(t("Replace this computer's data with the cloud copy"), 14.0, th.text, Weight::Medium));
            });
            ui.horizontal_wrapped(|ui| {
                if f::inline_button(ui, th, &if busy { t("Connecting…") } else { t("Connect") }, Kind::Filled) && !busy {
                    self.start_sign_in(s);
                }
                if f::inline_button(ui, th, &t("Cancel"), Kind::Text) {
                    self.setting_up = false;
                }
            });
        });
    }
}

/// black on white whatever the theme (phones read it better), quiet zone 4 modules
fn qr(ui: &mut Ui, _th: &Tokens, text: &str) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return };
    let n = code.width();
    let side = (ui.available_width().min(320.0)).max(160.0);
    let module = side / (n + 8) as f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8.0, egui::Color32::WHITE);
    for y in 0..n {
        for x in 0..n {
            if code[(x, y)] == qrcode::Color::Dark {
                let min = rect.min + egui::vec2((x + 4) as f32 * module, (y + 4) as f32 * module);
                p.rect_filled(egui::Rect::from_min_size(min, egui::vec2(module + 0.5, module + 0.5)), 0.0, egui::Color32::BLACK);
            }
        }
    }
}
