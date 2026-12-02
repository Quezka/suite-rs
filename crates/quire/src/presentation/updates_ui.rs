//! update flow (= python `presentation/updates.py`): check (auto once a day | by hand), dialog with notes,
//! download with progress + install on a worker thread, then restart | quit for the installer

use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use egui::Context;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::{t, tf};
use crate::application::errors::AppResult;
use crate::application::services::Services;
use crate::application::updates::AvailableUpdate;

enum State {
    Idle,
    Checking { by_hand: bool, rx: Receiver<AppResult<Option<AvailableUpdate>>> },
    Offer(AvailableUpdate),
    /// (done, total) bytes
    Installing { progress: Arc<Mutex<(u64, u64)>>, rx: Receiver<AppResult<bool>> },
    /// by hand: answer shown in a small dialog
    Told(String),
}

pub struct UpdatesUi {
    state: State,
    started: bool,
}

impl Default for UpdatesUi {
    fn default() -> Self {
        Self { state: State::Idle, started: false }
    }
}

impl UpdatesUi {
    pub fn check(&mut self, s: &Services, by_hand: bool) {
        if !matches!(self.state, State::Idle | State::Told(_)) {
            return;
        }
        let (tx, rx) = channel();
        let worker = s.updates.worker();
        std::thread::spawn(move || {
            let _ = tx.send(worker.check());
        });
        self.state = State::Checking { by_hand, rx };
    }

    pub fn busy(&self) -> bool {
        matches!(self.state, State::Checking { .. } | State::Installing { .. })
    }

    pub fn ui(&mut self, ctx: &Context, th: &Tokens, s: &Services, auto: bool) {
        if auto && !self.started {
            self.started = true;
            if s.updates.auto_check() && s.updates.due() {
                self.check(s, false);
            }
        }
        let state = std::mem::replace(&mut self.state, State::Idle);
        self.state = match state {
            State::Checking { by_hand, rx } => {
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
                match rx.try_recv() {
                    Ok(Ok(Some(u))) => {
                        let _ = s.updates.mark_checked();
                        if !by_hand && s.updates.skipped(&u.version) { State::Idle } else { State::Offer(u) }
                    }
                    Ok(Ok(None)) => {
                        let _ = s.updates.mark_checked();
                        if by_hand { State::Told(t("No updates")) } else { State::Idle }
                    }
                    Ok(Err(e)) => if by_hand { State::Told(format!("{}: {}", t("Couldn't check for updates"), t(&e.to_string()))) } else { State::Idle },
                    Err(_) => State::Checking { by_hand, rx },
                }
            }
            State::Offer(u) => self.offer(ctx, th, s, u),
            State::Installing { progress, rx } => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                match rx.try_recv() {
                    Ok(Ok(handed_over)) => {
                        if !handed_over {
                            restart(); // installed in place: new binary
                        }
                        std::process::exit(0); // installer runs on its own
                    }
                    Ok(Err(e)) => State::Told(t(&e.to_string())),
                    Err(_) => {
                        let (done, total) = *progress.lock().unwrap_or_else(|e| e.into_inner());
                        let line = if total > 0 && done < total {
                            tf("Downloading… {done} of {total} MB", &[("done", &format!("{:.1}", done as f64 / 1e6)), ("total", &format!("{:.1}", total as f64 / 1e6))])
                        } else if total > 0 { t("Installing… your system may ask for your password.") } else { t("Downloading…") };
                        f::dialog(ctx, th, egui::Id::NULL.with("quire-update"), &t("Update available"), |ui| {
                            ui.label(w::text(line, 15.0, th.text, Weight::Regular));
                            if total > 0 {
                                ui.add(egui::ProgressBar::new(done as f32 / total as f32));
                            }
                        });
                        State::Installing { progress, rx }
                    }
                }
            }
            State::Told(text) => {
                let mut close = false;
                let out = f::dialog(ctx, th, egui::Id::NULL.with("quire-update"), &t("Updates"), |ui| {
                    ui.label(w::text(&text, 15.0, th.text, Weight::Regular));
                    close = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some();
                });
                if close || out.dismissed { State::Idle } else { State::Told(text) }
            }
            State::Idle => State::Idle,
        };
    }

    fn offer(&mut self, ctx: &Context, th: &Tokens, s: &Services, u: AvailableUpdate) -> State {
        let mut pick = None;
        let out = f::dialog(ctx, th, egui::Id::NULL.with("quire-update"), &tf("Quire {version} is available", &[("version", &u.version)]), |ui| {
            ui.label(w::text(tf("You have {version}. Here's what's new:", &[("version", &u.current)]), 14.0, th.muted, Weight::Regular));
            ui.add_space(6.0);
            let notes = if u.notes.trim().is_empty() { t("No release notes.") } else { u.notes.trim().to_string() };
            ui.label(w::text(notes, 14.0, th.text, Weight::Regular));
            let main = if u.can_install { t("Update now") } else { t("Open download page") };
            pick = f::dialog_buttons(ui, th, &[(&t("Skip this version"), Kind::Text), (&t("Later"), Kind::Text), (&main, Kind::Filled)]);
        });
        match pick {
            Some(0) => {
                let _ = s.updates.skip(&u.version);
                State::Idle
            }
            Some(2) if u.can_install => {
                let progress = Arc::new(Mutex::new((0u64, 0u64)));
                let (tx, rx) = channel();
                let (worker, p) = (s.updates.worker(), progress.clone());
                std::thread::spawn(move || {
                    let r = worker.download(&u, &mut |done, total| *p.lock().unwrap_or_else(|e| e.into_inner()) = (done, total))
                        .and_then(|path| {
                            if let Ok(mut g) = p.lock() { g.0 = g.1.max(1); g.1 = g.1.max(1); }
                            worker.install(&path)
                        });
                    let _ = tx.send(r);
                });
                State::Installing { progress, rx }
            }
            Some(2) => {
                ctx.open_url(egui::OpenUrl::new_tab(&u.page_url));
                State::Idle
            }
            Some(_) => State::Idle,
            None if out.dismissed => State::Idle,
            None => State::Offer(u),
        }
    }
}

fn restart() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(std::env::args().skip(1)).spawn();
    }
}
