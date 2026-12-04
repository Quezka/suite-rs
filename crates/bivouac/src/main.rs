#![cfg_attr(windows, windows_subsystem = "windows")]
//! bivouac [manual.pdf|pack.json] [--write-icon x.png|x.ico] [--screenshot f.png [--dark] [--page NAME] [--pack fixture.json] [--width W --height H]]

use std::cell::RefCell;

use bivouac::application::library::LibraryService;
use bivouac::application::ports::{Clock, KeyValueStore, PackStore};
use bivouac::application::study::StudyService;
use bivouac::domain::srs::Rng;
use bivouac::infrastructure::manuals::{page_count, page_png, PdfManualReader};
use bivouac::infrastructure::packs::{data_dir, JsonPackStore};
use bivouac::infrastructure::progress::SqliteProgress;
use bivouac::infrastructure::settings::{JsonSettings, MemorySettings};
use bivouac::presentation::window::{BivouacWindow, Page, SCHOOL_BLUE};
use chrono::NaiveDate;

const ICON: &[u8] = include_bytes!("../../../icons/apps/bivouac.svg");

struct Today;
impl Clock for Today {
    fn today(&self) -> NaiveDate {
        chrono::Local::now().date_naive()
    }
}

struct Shown {
    window: BivouacWindow,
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
    fn brand(&self) -> Option<egui::Color32> {
        Some(SCHOOL_BLUE)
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
        println!("bivouac {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(path) = value("--write-icon") {
        return write_icon(&path);
    }
    let shot = value("--screenshot");
    // screenshots: a throwaway folder (never the real packs)
    let dir = if shot.is_some() { std::env::temp_dir().join(format!("bivouac-shot-{}", std::process::id())) } else { data_dir() };
    let settings = || -> Box<dyn KeyValueStore> { if shot.is_some() { Box::new(MemorySettings::default()) } else { Box::new(JsonSettings::new(None)) } };
    let progress = if shot.is_some() { SqliteProgress::memory() } else { SqliteProgress::open(&dir.join("progress.db")).map_err(|e| e.to_string())? };
    let packs = || JsonPackStore { dir: dir.join("packs") };
    if let Some(fixture) = value("--pack") {
        let p = packs().read_file(&fixture).map_err(|e| e.message())?;
        packs().save(&p, None).map_err(|e| e.message())?;
    }
    let chosen = settings().get("ui.language").unwrap_or_default();
    quezka_kit::i18n::init("BIVOUAC_LANG", &chosen);
    let study = StudyService { packs: Box::new(packs()), progress: Box::new(progress), clock: Box::new(Today), settings: settings(), rng: RefCell::new(Rng::seeded()) };
    let library = LibraryService { packs: Box::new(packs()), manuals: Box::new(PdfManualReader), new_id: Box::new(|| {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("{:012x}", n as u64 & 0xffff_ffff_ffff)
    }) };
    let mut window = BivouacWindow::new(study, library, settings(), Box::new(|pdf, page| page_png(pdf, page, 110)), Box::new(page_count));
    let skip = ["--screenshot", "--page", "--width", "--height", "--write-icon", "--pack"];
    if let Some(file) = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && (*i == 0 || !skip.contains(&args[i - 1].as_str()))).map(|(_, a)| a.clone()) {
        window.import(&file);
    }
    window.page = match value("--page").as_deref() {
        Some("chapters") => Page::Chapters,
        Some("digest") => Page::Digest,
        Some("practice") => Page::Practice,
        Some("glossary") => Page::Glossary,
        Some("cheatsheet") => Page::Cheatsheet,
        Some("manual") => Page::Manual,
        Some("settings") => Page::Settings,
        _ => Page::Overview,
    };
    let intro = quezka_kit::intro::Intro::new("Bivouac", bivouac::presentation::i18n::t("Base camp for CTF study"), SCHOOL_BLUE, Some(("bivouac-intro", ICON)),
                                              shot.is_some());
    let mut app = Shown { window, dark: if flag("--dark") { Some(true) } else if shot.is_some() { Some(false) } else { None }, intro };
    match shot {
        Some(path) => {
            let size = [value("--width").and_then(|v| v.parse().ok()).unwrap_or(1366.0), value("--height").and_then(|v| v.parse().ok()).unwrap_or(768.0)];
            let r = quezka_kit::screenshot(&mut app, size, 1.0, 20, &path);
            let _ = std::fs::remove_dir_all(&dir);
            r
        }
        None => {
            let pixels = quezka_kit::icons::render_svg(ICON, 64).map(|img| (img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect::<Vec<u8>>(), 64));
            let options = quezka_kit::Options { title: "Bivouac".into(), app_id: "io.github.quezka.Bivouac".into(), icon: pixels, start_hidden: false, close_hides: false };
            quezka_kit::run_with(options, app)
        }
    }
}
