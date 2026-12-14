//! desktop notifications: notify-send (linux) | toast (windows, app id on the start menu shortcut)
//! + quire's chime (python `notify.play_chime`): pw-play | paplay | aplay; windows: the toast's own sound

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;

use crate::application::ports::{KeyValueStore, Notifier};

pub const WINDOWS_APP_ID: &str = "Quezka.Quire";
pub const CHIME_SETTING: &str = "ui.chime"; // "0" = off; on unless turned off (= python)
const CHIME: &[u8] = include_bytes!("../../assets/chime.wav");
const PLAYERS: [&[&str]; 3] = [&["pw-play"], &["paplay"], &["aplay", "-q"]]; // pipewire, pulse, alsa

pub struct SystemNotifier {
    pub settings: Rc<dyn KeyValueStore>,
}

fn chime_file() -> Option<PathBuf> {
    let path = std::env::temp_dir().join("quire-chime.wav");
    if std::fs::metadata(&path).map(|m| m.len() as usize) .ok() != Some(CHIME.len()) {
        std::fs::write(&path, CHIME).ok()?;
    }
    Some(path)
}

/// play without waiting (Settings "Play" too)
pub fn play_chime() {
    if cfg!(windows) {
        return;
    }
    let Some(file) = chime_file() else { return };
    for p in PLAYERS {
        if Command::new(p[0]).args(&p[1..]).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok() {
            return;
        }
    }
}

impl Notifier for SystemNotifier {
    fn notify(&self, title: &str, body: &str) {
        self.post(title, body, false);
    }

    fn alert(&self, title: &str, body: &str) {
        self.post(title, body, true);
    }
}

impl SystemNotifier {
    /// `urgent` = event reminder: windows reminder toast (stays up), linux critical (shown under do not disturb)
    fn post(&self, title: &str, body: &str, urgent: bool) {
        let sound = self.settings.get(CHIME_SETTING).as_deref() != Some("0");
        #[cfg(windows)]
        {
            let mut toast = tauri_winrt_notification::Toast::new(WINDOWS_APP_ID).title(title).text1(body);
            if !sound {
                toast = toast.sound(None);
            }
            if urgent {
                toast = toast.scenario(tauri_winrt_notification::Scenario::Reminder);
            }
            let _ = toast.show();
        }
        #[cfg(target_os = "android")]
        {
            let _ = (sound, urgent); // channel's own sound ; reminders = kotlin shell alarms
            quezka_kit::android::notify("Quire", title, body);
        }
        #[cfg(all(not(windows), not(target_os = "android")))]
        {
            let urgency = if urgent { "--urgency=critical" } else { "--urgency=normal" };
            let _ = Command::new("notify-send").args(["--app-name=Quire", "--icon=io.github.quezka.Quire", "--hint=boolean:suppress-sound:true", urgency, title, body])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
            if sound {
                play_chime();
            }
        }
    }
}

/// tests | screenshots: say nothing
pub struct Silent;

impl Notifier for Silent {
    fn notify(&self, _title: &str, _body: &str) {}
}
