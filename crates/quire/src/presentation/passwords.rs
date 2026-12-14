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
                let r = f::password(ui, th, "", &mut self.master, &t("Master password"));
                let mut go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if new {
                    let r = f::password(ui, th, "", &mut self.again, &t("Master password again"));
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
        let list = |ui: &mut Ui, this: &mut Self| {
            w::card(ui, th, |ui| {
                if wide {
                    // fill column <- short list left big blank under card
                    ui.set_min_height((ui.available_height() - 40.0).max(0.0));
                }
                f::search(ui, th, &mut this.search, &t("Search"));
                if f::inline_button(ui, th, &t("Add"), Kind::Filled) {
                    this.select(None);
                    this.adding = true;
                }
                ui.add_space(4.0);
                if logins.is_empty() {
                    let line = if this.search.is_empty() { t("No saved logins yet.") } else { t("Nothing matches your search.") };
                    w::empty_state(ui, th, "key", &line, None);
                }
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
                ui.vertical(|ui| {
                    // save | delete clipped @ 768 high <- no scroll
                    egui::ScrollArea::vertical().id_salt("pw-details").auto_shrink([false, false]).show(ui, |ui| self.details(ui, th, s, now));
                });
            });
        } else {
            egui::ScrollArea::vertical().id_salt("pw-narrow").auto_shrink([false, false]).show(ui, |ui| {
                list(ui, self);
                self.details(ui, th, s, now);
            });
        }
    }

    fn details(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, now: f64) {
        w::card(ui, th, |ui| {
            f::field(ui, th, &t("Name"), &mut self.form.title, "");
            // copy icons beside fields <- buttons under notes fell below fold @ 768 high
            let username = &mut self.form.username;
            if field_with_copy(ui, th, &t("Copy username"), |ui| f::field(ui, th, &t("Username"), username, "")) && !self.form.username.is_empty() {
                ui.ctx().copy_text(self.form.username.clone());
                s.vault.touch();
                self.notice.say(t("Username copied."));
            }
            // kit field: eye button inside = show | hide
            let password = &mut self.form.password;
            if field_with_copy(ui, th, &t("Copy password"), |ui| f::password(ui, th, &t("Password"), password, "")) && !self.form.password.is_empty() {
                ui.ctx().copy_text(self.form.password.clone());
                self.clip = Some((self.form.password.clone(), now));
                s.vault.touch();
                self.notice.say(t("Password copied. It leaves the clipboard in 30 seconds."));
            }
            ui.add_space(-4.0);
            ui.horizontal(|ui| {
                if f::inline_button(ui, th, &t("Generate"), Kind::Tonal) {
                    self.form.password = s.vault.generate();
                    s.vault.touch();
                }
                if !self.form.password.is_empty() {
                    let level = (s.vault.strength(&self.form.password) as usize).min(4);
                    let color = match level { 0 | 1 => th.danger, 2 => th.warning, _ => th.success };
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        let width = ui.available_width().min(240.0);
                        ui.allocate_ui(egui::Vec2::new(width, 0.0), |ui| {
                            ui.set_width(width);
                            w::progress(ui, th, ui.scope_id().with("pw-strength"), (level + 1) as f32 / 5.0, color, 8.0);
                        });
                        ui.label(w::text(t(STRENGTH[level]), 15.0, th.text, Weight::Medium));
                    });
                }
            });
            ui.add_space(8.0);
            f::field(ui, th, &t("Website"), &mut self.form.url, "https://…");
            f::area(ui, th, &t("Notes"), &mut self.form.notes, "", 2);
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

/// labelled field + round copy icon on its right, centred on the box ; true = copy pressed
fn field_with_copy(ui: &mut Ui, th: &Tokens, tip: &str, field: impl FnOnce(&mut Ui) -> egui::Response) -> bool {
    let gap = 6.0;
    let width = (ui.available_width() - w::TOUCH - gap).max(80.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let top = ui.cursor().top();
        let r = ui.allocate_ui_with_layout(egui::Vec2::new(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(width);
            field(ui)
        });
        let centre = r.inner.rect.center().y;
        ui.vertical(|ui| {
            ui.add_space((centre - top - w::TOUCH / 2.0).max(0.0));
            w::icon_anchor(ui, th, "copy", tip).clicked()
        })
        .inner
    })
    .inner
}
