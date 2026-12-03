//! how quire runs (port of `services/startup.py`): bg on window close (reminders + sync go on) + start at login

use std::rc::Rc;

use super::errors::{AppError, AppResult};
use super::ports::{KeyValueStore, LoginItem};

const BACKGROUND: &str = "startup.background";
pub const UI_SCALES: [u32; 8] = [80, 90, 100, 115, 130, 150, 175, 200];

pub struct StartupService {
    pub login_item: Rc<dyn LoginItem>,
    pub settings: Rc<dyn KeyValueStore>,
}

impl StartupService {
    pub fn background_on_close(&self) -> bool {
        self.settings.get(BACKGROUND).as_deref() != Some("0")
    }

    pub fn set_background_on_close(&self, on: bool) -> AppResult {
        self.settings.set(BACKGROUND, Some(if on { "1" } else { "0" }))
    }

    pub fn can_start_on_login(&self) -> bool {
        self.login_item.supported()
    }

    pub fn start_on_login(&self) -> bool {
        self.login_item.supported() && self.login_item.enabled()
    }

    pub fn set_start_on_login(&self, on: bool) -> AppResult {
        self.login_item.set_enabled(on)
            .map_err(|_| AppError::Startup("Couldn't change whether Quire starts when you log in.".into()))
    }

    /// "" = follow system | "en" | "it" | "ru" (this device)
    pub fn language(&self) -> String {
        self.settings.get("ui.language").unwrap_or_default()
    }

    pub fn set_language(&self, code: &str) -> AppResult {
        self.settings.set("ui.language", if code.is_empty() { None } else { Some(code) })
    }

    /// "system" | "light" | "dark" (this device)
    pub fn theme(&self) -> String {
        self.settings.get("ui.theme").filter(|v| ["light", "dark"].contains(&v.as_str())).unwrap_or_else(|| "system".into())
    }

    pub fn set_theme(&self, mode: &str) -> AppResult {
        self.settings.set("ui.theme", if mode == "system" { None } else { Some(mode) })
    }

    pub fn high_contrast(&self) -> bool {
        self.settings.get("ui.contrast").as_deref() == Some("1")
    }

    pub fn set_high_contrast(&self, on: bool) -> AppResult {
        self.settings.set("ui.contrast", if on { Some("1") } else { None })
    }

    /// percent on top of automatic; 0 = automatic (= python `uiscale` choices)
    pub fn ui_scale(&self) -> u32 {
        self.settings.get("ui.scale").and_then(|v| v.parse().ok()).filter(|p| UI_SCALES.contains(p)).unwrap_or(0)
    }

    pub fn set_ui_scale(&self, percent: u32) -> AppResult {
        let v = percent.to_string();
        self.settings.set("ui.scale", if UI_SCALES.contains(&percent) { Some(&v) } else { None })
    }

    /// "" = system default | "EUR" | ... (python `preferences.currency`)
    pub fn currency(&self) -> String {
        self.settings.get("ui.currency").unwrap_or_default()
    }

    pub fn set_currency(&self, code: &str) -> AppResult {
        self.settings.set("ui.currency", if code.is_empty() { None } else { Some(code) })
    }

    /// quire's chime with notifications (on unless turned off)
    pub fn chime(&self) -> bool {
        self.settings.get("ui.chime").as_deref() != Some("0")
    }

    pub fn set_chime(&self, on: bool) -> AppResult {
        self.settings.set("ui.chime", if on { None } else { Some("0") })
    }

    /// rewrite entry if on -> follows quire if moved | updated; err ignored <- never block start
    pub fn refresh_login_item(&self) {
        if self.start_on_login() {
            let _ = self.login_item.set_enabled(true);
        }
    }
}
