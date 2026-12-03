#![cfg_attr(windows, windows_subsystem = "windows")]
//! facet [model.stl|.obj|.ply|.3mf] [--demo] [--write-icon x.png|x.ico] [--svg-to-ico in.svg out.ico]
//!       [--screenshot f.png [--dark] [--page home|viewer|settings] [--sample 0|1] [--width W --height H]]

use std::sync::Arc;

use facet::application::models::ModelService;
use facet::infrastructure::mesh_files::MeshFiles;
use facet::infrastructure::settings::{config_dir, JsonSettings, MemorySettings};
use facet::presentation::window::{FacetWindow, Page};

const ICON: &[u8] = include_bytes!("../../../icons/apps/facet.svg");

struct Shown {
    window: FacetWindow,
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
}

fn write_icon(path: &str) -> Result<(), String> {
    write_svg_icon(ICON, path)
}

/// any svg -> png | single-image ico (the setup's file-type icons)
fn write_svg_icon(svg: &[u8], path: &str) -> Result<(), String> {
    use image::ImageEncoder;
    let img = quezka_kit::icons::render_svg(svg, 256).ok_or("the icon doesn't render")?;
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

/// python qt settings: `unit=`, `decimals=`, `folder=` in [General], once
fn migrate(settings: &dyn facet::application::ports::KeyValueStore) {
    if settings.get("unit").is_some() {
        return;
    }
    let Ok(conf) = std::fs::read_to_string(config_dir().join("Facet.conf")) else { return };
    let mut general = true;
    for line in conf.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            general = line == "[General]";
            continue;
        }
        if !general {
            continue;
        }
        for key in ["unit", "decimals", "folder"] {
            if let Some(v) = line.strip_prefix(&format!("{key}=")) {
                settings.set(key, Some(v.trim()));
            }
        }
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if flag("--version") {
        println!("facet {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(path) = value("--write-icon") {
        return write_icon(&path);
    }
    if let Some(i) = args.iter().position(|a| a == "--svg-to-ico") {
        let (Some(input), Some(output)) = (args.get(i + 1), args.get(i + 2)) else { return Err("--svg-to-ico <in.svg> <out.ico>".into()) };
        let svg = std::fs::read(input).map_err(|e| e.to_string())?;
        return write_svg_icon(&svg, output);
    }
    let shot = value("--screenshot");
    let settings: Box<dyn facet::application::ports::KeyValueStore> =
        if shot.is_some() { Box::new(MemorySettings::default()) } else { Box::new(JsonSettings::new(None)) };
    if shot.is_none() {
        migrate(&*settings);
    }
    let chosen = settings.get("ui.language").unwrap_or_default();
    quezka_kit::i18n::init("FACET_LANG", &chosen);
    let mut window = FacetWindow::new(ModelService::new(Arc::new(MeshFiles), settings));
    let skip_values = ["--screenshot", "--page", "--sample", "--width", "--height", "--write-icon"];
    let file = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && (*i == 0 || !skip_values.contains(&args[i - 1].as_str()))).map(|(_, a)| a.clone());
    let now = shot.is_some();
    if let Some(path) = file {
        window.open_file(&path, now);
    } else if flag("--demo") || value("--sample").is_some() {
        window.open_sample(value("--sample").and_then(|v| v.parse().ok()).unwrap_or(0).min(1), now);
    }
    match value("--page").as_deref() {
        Some("home") => window.page = Page::Home,
        Some("viewer") => window.page = Page::Viewer,
        Some("settings") => window.page = Page::Settings,
        _ => {}
    }
    let intro = quezka_kit::intro::Intro::new("Facet", facet::presentation::i18n::t("Look at 3D models, and measure the ones that need it."),
        egui::Color32::from_rgb(0xC2, 0x41, 0x0C), Some(("facet-intro", ICON)), shot.is_some());
    let mut app = Shown { window, dark: if flag("--dark") { Some(true) } else if shot.is_some() { Some(false) } else { None }, intro };
    match shot {
        Some(path) => {
            let size = [value("--width").and_then(|v| v.parse().ok()).unwrap_or(1366.0), value("--height").and_then(|v| v.parse().ok()).unwrap_or(768.0)];
            quezka_kit::screenshot(&mut app, size, 1.0, 20, &path)
        }
        None => {
            let pixels = quezka_kit::icons::render_svg(ICON, 64).map(|img| (img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect::<Vec<u8>>(), 64));
            let options = quezka_kit::Options { title: "Facet".into(), app_id: "io.github.quezka.Facet".into(), icon: pixels, start_hidden: false, close_hides: false };
            quezka_kit::run_with(options, app)
        }
    }
}
