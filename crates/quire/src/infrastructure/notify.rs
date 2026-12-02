//! desktop notifications: notify-send (linux) | toast (windows, app id on the start menu shortcut)

use crate::application::ports::Notifier;

pub const WINDOWS_APP_ID: &str = "Quezka.Quire";

pub struct SystemNotifier;

impl Notifier for SystemNotifier {
    fn notify(&self, title: &str, body: &str) {
        #[cfg(windows)]
        {
            let _ = tauri_winrt_notification::Toast::new(WINDOWS_APP_ID).title(title).text1(body).show();
        }
        #[cfg(not(windows))]
        {
            use std::process::{Command, Stdio};
            let _ = Command::new("notify-send").args(["--app-name=Quire", "--icon=io.github.quezka.Quire", title, body])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        }
    }
}

/// tests | screenshots: say nothing
pub struct Silent;

impl Notifier for Silent {
    fn notify(&self, _title: &str, _body: &str) {}
}
