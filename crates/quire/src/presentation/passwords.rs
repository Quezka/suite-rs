//! passwords: a vault on this computer only (encrypted with a master password, never synced) (= python `views/passwords.py`)
//! locked -> create | unlock; open -> list | details; copy puts it on the clipboard for 30 s; locks after 5 idle min

use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::i18n::t;
use crate::application::services::Services;
use crate::domain::vault::Login;

const CLIPBOARD_SECONDS: f64 = 30.0;
const STRENGTH: [&str; 5] = ["Very weak", "Weak", "Fair", "Good", "Strong"];

#[derive(Default)]
pub struct PasswordsPage {
    master: String,
    again: String,
    lock_error: String,
    search: String,
    current: Option<String>,
    form: Login,
    show: bool,
    notice: Notice,
    deleted: Option<Login>,
    /// what we put on the clipboard + when (cleared after 30 s if still ours)
    clip: Option<(String, f64)>,
    /// Add pressed: empty form on purpose (else the first login is shown)
    adding: bool,
}

impl PasswordsPage {
    fn select(&mut self, l: Option<Login>) {
        self.adding = false;
        self.current = l.as_ref().map(|x| x.id.clone());
        self.form = l.unwrap_or_default();
        self.show = false;
    }

    pub fn lock(&mut self, s: &Services) {
        s.vault.lock();
        self.select(None);
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let now = ui.input(|i| i.time);
        if s.vault.lock_if_idle() {
            self.select(None);
        }
        if let Some((text, at)) = &self.clip {
            if now - at > CLIPBOARD_SECONDS {
                // only ours: the clipboard can't be read back in egui, so clear it unconditionally once
                let _ = text;
                ui.ctx().copy_text(String::new());
                self.clip = None;
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        if s.vault.unlocked() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(15)); // idle lock check
        }
        super::common::header_row(ui, |ui| {
            ui.vertical(|ui| page_title(ui, th, &t("Passwords"), &t("Kept on this computer only, encrypted with your master password. Never synced.")));
            if s.vault.unlocked() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if f::inline_button(ui, th, &t("Lock"), Kind::Tonal) {
                        self.lock(s);
                    }
                });
            }
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        if s.vault.unlocked() {
            self.open(ui, th, s, now);
        } else {
            self.locked(ui, th, s);
        }
    }

    fn locked(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let new = !s.vault.exists();
        ui.allocate_ui(egui::Vec2::new(520.0_f32.min(ui.available_width()), ui.available_height()), |ui| {
            w::card(ui, th, |ui| {
                ui.label(w::text(if new { t("Make your vault") } else { t("Unlock your passwords") }, 22.0, th.text, Weight::Bold));
                ui.label(w::text(if new {
                    if s.vault.has_legacy() {
                        t("Type the master password of your old Quire vault: your saved logins come over.")
                    } else {
                        t("Choose a master password of at least 8 characters. Nobody can recover it: if you forget it, the passwords inside are lost.")
                    }
                } else {
                    t("It locks itself after 5 minutes without use.")
                }, 14.0, th.muted, Weight::Regular));
                ui.add_space(8.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.master).password(true).hint_text(t("Master password"))
                    .desired_width(f32::INFINITY).min_size(egui::Vec2::new(0.0, 40.0)));
                let mut go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if new {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.again).password(true).hint_text(t("Master password again"))
                        .desired_width(f32::INFINITY).min_size(egui::Vec2::new(0.0, 40.0)));
                    go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
                if !self.lock_error.is_empty() {
                    ui.label(w::text(&self.lock_error, 15.0, th.danger, Weight::Medium));
                }
                ui.add_space(6.0);
                go |= f::inline_button(ui, th, &if new { t("Create the vault") } else { t("Unlock") }, Kind::Filled);
                if go {
                    let r = if new { s.vault.create(&self.master, &self.again) } else { s.vault.unlock(&self.master) };
                    match r {
                        Ok(()) => {
                            self.master.clear();
                            self.again.clear();
                            self.lock_error.clear();
                            let first = s.vault.logins("").ok().and_then(|l| l.into_iter().next());
                            self.select(first);
                        }
                        Err(e) => self.lock_error = t(&e.to_string()),
                    }
                }
            });
        });
    }

    fn open(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, now: f64) {
        let logins = s.vault.logins(&self.search).unwrap_or_default();
        if self.current.is_none() && !self.adding {
            if let Some(first) = logins.first() {
                self.select(Some(first.clone()));
            }
        }
        let wide = ui.available_width() > 760.0;
        let mut list = |ui: &mut Ui, this: &mut Self| {
            w::card(ui, th, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut this.search).hint_text(t("Search")).desired_width((ui.available_width() - 90.0).max(80.0)));
                    if f::inline_button(ui, th, &t("Add"), Kind::Filled) {
                        this.select(None);
                        this.adding = true;
                    }
                });
                for l in &logins {
                    let chosen = this.current.as_deref() == Some(l.id.as_str());
                    if w::list_row_marked(ui, th, "key", &l.title, &l.username, false, chosen) {
                        this.select(Some(l.clone()));
                    }
                }
            });
        };
        if wide {
            ui.horizontal_top(|ui| {
                let h = ui.available_height();
                // top-down inside (allocate_ui would keep horizontal_top's left-to-right: rows went off the side)
                ui.allocate_ui_with_layout(egui::Vec2::new(300.0, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(300.0);
                    list(ui, self);
                });
                ui.vertical(|ui| self.details(ui, th, s, now));
            });
        } else {
            list(ui, self);
            self.details(ui, th, s, now);
        }
    }

    fn details(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, now: f64) {
        w::card(ui, th, |ui| {
            f::field(ui, th, &t("Name"), &mut self.form.title, "");
            f::field(ui, th, &t("Username"), &mut self.form.username, "");
            ui.label(w::text(t("Password"), 14.0, th.muted, Weight::Medium));
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.form.password).password(!self.show).desired_width((ui.available_width() - 190.0).max(120.0))
                    .min_size(egui::Vec2::new(0.0, 40.0)));
                if f::inline_button(ui, th, &if self.show { t("Hide") } else { t("Show") }, Kind::Text) {
                    self.show = !self.show;
                }
                if f::inline_button(ui, th, &t("Generate"), Kind::Text) {
                    self.form.password = s.vault.generate();
                    self.show = true;
                    s.vault.touch();
                }
            });
            if !self.form.password.is_empty() {
                let level = s.vault.strength(&self.form.password) as usize;
                ui.add_space(-4.0);
                ui.label(w::text(t(STRENGTH[level.min(4)]), 13.0, th.muted, Weight::Medium));
                ui.add_space(10.0); // gap before Website: the label belongs to Password
            }
            f::field(ui, th, &t("Website"), &mut self.form.url, "https://…");
            f::area(ui, th, &t("Notes"), &mut self.form.notes, "", 3);
            ui.horizontal_wrapped(|ui| {
                if f::inline_button(ui, th, &t("Copy username"), Kind::Tonal) && !self.form.username.is_empty() {
                    ui.ctx().copy_text(self.form.username.clone());
                    s.vault.touch();
                    self.notice.say(t("Username copied."));
                }
                if f::inline_button(ui, th, &t("Copy password"), Kind::Tonal) && !self.form.password.is_empty() {
                    ui.ctx().copy_text(self.form.password.clone());
                    self.clip = Some((self.form.password.clone(), now));
                    s.vault.touch();
                    self.notice.say(t("Password copied. It leaves the clipboard in 30 seconds."));
                }
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if f::inline_button(ui, th, &t("Save"), Kind::Filled) {
                    match s.vault.save(self.current.as_deref(), &self.form) {
                        Ok(saved) => {
                            self.notice.say(t("Saved."));
                            self.select(Some(saved));
                        }
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
                if let Some(id) = self.current.clone() {
                    if f::inline_button(ui, th, &t("Delete"), Kind::Text) {
                        self.deleted = s.vault.login(&id).ok();
                        match s.vault.delete(&id) {
                            Ok(()) => {
                                self.notice.say(t("Deleted."));
                                self.select(None);
                            }
                            Err(e) => self.notice.fail(t(&e.to_string())),
                        }
                    }
                }
                if self.deleted.is_some() && f::inline_button(ui, th, &t("Undo"), Kind::Text) {
                    if let Some(l) = self.deleted.take() {
                        if s.vault.restore(&l).is_ok() {
                            self.select(Some(l));
                        }
                    }
                }
            });
        });
    }
}
