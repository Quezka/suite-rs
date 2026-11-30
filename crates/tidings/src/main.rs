#![cfg_attr(windows, windows_subsystem = "windows")]
//! tidings [--write-icon x.png|x.ico] [--demo] [--screenshot file.png [--dark] [--tab stories|blindspots|markets|sources] [--width W --height H]]

use std::sync::Arc;

use tidings::application::News;
use tidings::infrastructure::{demo, FileStore, WebFeeds};
use tidings::presentation::window::TidingsWindow;

const ICON: &[u8] = include_bytes!("../../../icons/apps/tidings.svg");

/// Packaging: the icon as PNG (Linux) or ICO (one 256 px PNG inside, Windows setup).
fn write_icon(path: &str) -> Result<(), String> {
    use image::ImageEncoder;
    let img = quezka_kit::icons::render_svg(ICON, 256).ok_or("the icon doesn't render")?;
    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(&rgba, 256, 256, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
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

struct Shown {
    window: TidingsWindow,
    dark: Option<bool>,
    intro: quezka_kit::intro::Intro,
}

impl quezka_kit::App for Shown {
    fn ui(&mut self, ui: &mut egui::Ui, th: &quezka_kit::Tokens) {
        self.window.ui(ui, th);
        self.intro.show(ui.ctx());
    }
    fn dark(&self) -> Option<bool> {
        self.dark
    }
}

fn main() -> Result<(), String> {
    quezka_kit::i18n::init("TIDINGS_LANG", "");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if let Some(path) = value("--write-icon") {
        return write_icon(&path);
    }
    let news = if flag("--demo") {
        News::new(Arc::new(demo::DemoFeeds), Box::new(demo::DemoStore::new()))
    } else {
        News::new(Arc::new(WebFeeds), Box::new(FileStore::new()))
    };
    let mut window = TidingsWindow::new(news, flag("--demo"));
    if let Some(tab) = value("--tab") {
        window.open(&tab);
    }
    let intro = quezka_kit::intro::Intro::new("Tidings", tidings::presentation::i18n::t("The same story from every side"),
        egui::Color32::from_rgb(0x93, 0x33, 0xEA), Some(("tidings-intro", ICON)),
        value("--screenshot").is_some());
    let mut shown = Shown { window, dark: flag("--dark").then_some(true), intro };
    if let Some(path) = value("--screenshot") {
        shown.window.settle();
        if shown.dark.is_none() {
            shown.dark = Some(false);
        }
        let w: f32 = value("--width").and_then(|v| v.parse().ok()).unwrap_or(960.0);
        let h: f32 = value("--height").and_then(|v| v.parse().ok()).unwrap_or(720.0);
        return quezka_kit::screenshot(&mut shown, [w, h], 1.0, 24, &path);
    }
    let icon = quezka_kit::icons::render_svg(ICON, 64)
        .map(|img| (img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect(), 64));
    let options = quezka_kit::Options {
        title: "Tidings".into(),
        app_id: "io.github.quezka.Tidings".into(),
        icon,
        ..Default::default()
    };
    quezka_kit::run_with(options, shown)
}
