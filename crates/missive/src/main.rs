#![cfg_attr(windows, windows_subsystem = "windows")]
//! missive [--demo] [--write-icon x.png|x.ico] [--screenshot f.png [--dark] [--page settings|reader|compose|account] [--width W --height H]]

use std::sync::Arc;

use missive::application::ports::{KeyValueStore, MailSender, MailSource, MessageStore, OAuthClient, PasswordStore};
use missive::application::services::MailService;
use missive::infrastructure::demo::{home, school, DemoSender, DemoSource};
use missive::infrastructure::imap::ImapSource;
use missive::infrastructure::oauth::{load_client_ids, OAuth};
use missive::infrastructure::passwords::{KeyringPasswords, MemoryPasswords};
use missive::infrastructure::pictures::HttpPictures;
use missive::infrastructure::settings::{JsonSettings, MemorySettings};
use missive::infrastructure::smtp::SmtpSender;
use missive::infrastructure::store::SqliteStore;
use missive::infrastructure::data_dir;
use missive::presentation::window::{MissiveWindow, Page};

const ICON: &[u8] = include_bytes!("../../../icons/apps/missive.svg");

struct Shown {
    window: MissiveWindow,
    dark: Option<bool>,
    intro: quezka_kit::intro::Intro,
}

impl quezka_kit::App for Shown {
    fn ui(&mut self, ui: &mut egui::Ui, th: &quezka_kit::Tokens) {
        self.window.ui(ui, th);
        self.intro.show(ui.ctx());
    }
    fn dark(&self) -> Option<bool> {
        self.dark.or_else(|| match self.window.setting("ui.theme").as_deref() {
            Some("dark") => Some(true),
            Some("light") => Some(false),
            _ => None,
        })
    }
    fn high_contrast(&self) -> bool {
        self.window.setting("ui.contrast").as_deref() == Some("1")
    }
    fn ui_scale(&self) -> f32 {
        self.window.setting("ui.scale").and_then(|s| s.parse::<f32>().ok()).map_or(1.0, |p| p / 100.0)
    }
    fn close_requested(&mut self) -> bool {
        self.window.close();
        true
    }
}

fn write_icon(path: &str) -> Result<(), String> {
    use image::ImageEncoder;
    let img = quezka_kit::icons::render_svg(ICON, 256).ok_or("the icon doesn't render")?;
    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(&rgba, 256, 256, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
    let bytes = if path.ends_with(".ico") {
        let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&png);
        ico
    } else {
        png
    };
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if flag("--version") {
        println!("missive {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(path) = value("--write-icon") {
        return write_icon(&path);
    }
    let shot = value("--screenshot");
    // screenshots always on the made-up mailbox: never a real account
    let demo = flag("--demo") || shot.is_some();
    let settings: Box<dyn KeyValueStore> = if shot.is_some() { Box::new(MemorySettings::default()) } else { Box::new(JsonSettings::new(None)) };
    quezka_kit::i18n::init("MISSIVE_LANG", &settings.get("ui.language").unwrap_or_default());
    let svc = if demo {
        let store: Arc<dyn MessageStore> = Arc::new(SqliteStore::memory());
        let source: Arc<dyn MailSource> = Arc::new(DemoSource::new(chrono::Local::now().naive_local()));
        for a in [school(), home()] {
            let _ = store.add_account(&a);
        }
        let svc = MailService::new(store, source, Some(Arc::new(MemoryPasswords::default())), None, Some(Arc::new(DemoSender::default())));
        let _ = svc.sync(None, |_, _, _| true);
        svc
    } else {
        let dir = data_dir();
        let store: Arc<dyn MessageStore> = Arc::new(SqliteStore::open(&dir.join("mail.db"))?);
        let env = |k: &str| std::env::var(k).ok();
        let oauth: Arc<dyn OAuthClient> = Arc::new(OAuth::new(load_client_ids(Some(&dir.join("oauth.json")), &env)));
        let passwords: Arc<dyn PasswordStore> = Arc::new(KeyringPasswords);
        let source: Arc<dyn MailSource> = Arc::new(ImapSource::new(passwords.clone(), Some(oauth.clone())));
        let sender: Arc<dyn MailSender> = Arc::new(SmtpSender { oauth: Some(oauth.clone()) });
        MailService::new(store, source, Some(passwords), Some(oauth), Some(sender))
    };
    let mut window = MissiveWindow::new(Arc::new(svc), settings, Arc::new(HttpPictures), !demo);
    window.demo = demo;
    match value("--page").as_deref() {
        Some("settings") => window.page = Page::Settings,
        Some("reader") => window.open_first(),
        Some("compose") => {
            window.open_first();
            window.compose_reply();
        }
        Some("account") => window.open_account_form(),
        _ => {}
    }
    let intro = quezka_kit::intro::Intro::new("Missive", missive::presentation::i18n::t("Gmail, Outlook, iCloud and any other IMAP mailbox"),
                                              egui::Color32::from_rgb(0x5b, 0x5b, 0xd6), Some(("missive-intro", ICON)), shot.is_some());
    let mut app = Shown { window, dark: if flag("--dark") { Some(true) } else if shot.is_some() { Some(false) } else { None }, intro };
    match shot {
        Some(path) => {
            let size = [value("--width").and_then(|v| v.parse().ok()).unwrap_or(1366.0), value("--height").and_then(|v| v.parse().ok()).unwrap_or(768.0)];
            quezka_kit::screenshot(&mut app, size, 1.0, 20, &path)
        }
        None => {
            let pixels = quezka_kit::icons::render_svg(ICON, 64).map(|img| (img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect::<Vec<u8>>(), 64));
            let options = quezka_kit::Options { title: "Missive".into(), app_id: "io.github.quezka.Missive".into(), icon: pixels, start_hidden: false, close_hides: false };
            quezka_kit::run_with(options, app)
        }
    }
}
