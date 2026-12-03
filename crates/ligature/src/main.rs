#![cfg_attr(windows, windows_subsystem = "windows")]
//! ligature [file.ligature|.png|.svg] [--demo] [--write-icon x.png|x.ico]
//!          [--screenshot f.png [--dark] [--page home|diagram|sql|settings] [--sample school|university|shapes] [--width W --height H]]
//! = python `ligature` command ; quire's "Edit in Ligature" runs `ligature <picture.png>` + save writes it back

use ligature::application::editor::Editor;
use ligature::application::ports::KeyValueStore;
use ligature::infrastructure::clipboard::SystemClipboard;
use ligature::infrastructure::files::JsonDiagramFiles;
use ligature::infrastructure::settings::{config_dir, qt_recent, JsonSettings, MemorySettings};
use ligature::presentation::window::{LigatureWindow, Page};

const ICON: &[u8] = include_bytes!("../../../icons/apps/ligature.svg");

struct Shown {
    window: LigatureWindow,
    dark: Option<bool>,
    intro: quezka_kit::intro::Intro,
}

impl quezka_kit::App for Shown {
    fn ui(&mut self, ui: &mut egui::Ui, th: &quezka_kit::Tokens) {
        self.window.ui(ui, th);
        if self.window.quit_now {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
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
        self.window.close_requested()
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
        println!("ligature {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(path) = value("--write-icon") {
        return write_icon(&path);
    }
    let shot = value("--screenshot");
    let settings: Box<dyn KeyValueStore> = if shot.is_some() { Box::new(MemorySettings::default()) } else { Box::new(JsonSettings::new(None)) };
    // python qt settings (recent files, last folder): once
    if shot.is_none() && settings.get("recent").is_none() {
        if let Ok(conf) = std::fs::read_to_string(config_dir().join("Ligature.conf")) {
            let (recent, folder) = qt_recent(&conf);
            settings.set("recent", Some(&recent.join("\n")));
            if let Some(f) = folder {
                settings.set("folder", Some(&f));
            }
        }
    }
    let chosen = settings.get("ui.language").unwrap_or_default();
    quezka_kit::i18n::init("LIGATURE_LANG", &chosen);
    let editor = Editor::new(Box::new(JsonDiagramFiles), None);
    let mut window = LigatureWindow::new(editor, settings, Box::new(SystemClipboard));
    // first non-flag arg = file to open
    let skip_values = ["--screenshot", "--page", "--sample", "--width", "--height", "--write-icon"];
    let file = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && (*i == 0 || !skip_values.contains(&args[i - 1].as_str()))).map(|(_, a)| a.clone());
    if let Some(path) = file {
        window.open_file(Some(path));
    } else if flag("--demo") || value("--sample").is_some() {
        let r = match value("--sample").as_deref() {
            Some("university") => ligature::demo::university_er(&mut window.editor),
            Some("shapes") => ligature::demo::shapes_uml(&mut window.editor),
            _ => ligature::demo::school_er(&mut window.editor),
        };
        r.map_err(|e| e.message().to_string())?;
        window.canvas.fit_next = true;
        window.page = Page::Diagram;
    }
    match value("--page").as_deref() {
        Some("home") => window.page = Page::Home,
        Some("diagram") => window.page = Page::Diagram,
        Some("sql") => window.page = Page::Sql,
        Some("settings") => window.page = Page::Settings,
        _ => {}
    }
    let intro = quezka_kit::intro::Intro::new("Ligature", ligature::presentation::i18n::t("ER and UML class diagrams for school, with the SQL they make."),
        egui::Color32::from_rgb(0x7C, 0x3A, 0xED), Some(("ligature-intro", ICON)), shot.is_some());
    let mut app = Shown { window, dark: if flag("--dark") { Some(true) } else if shot.is_some() { Some(false) } else { None }, intro };
    match shot {
        Some(path) => {
            let size = [value("--width").and_then(|v| v.parse().ok()).unwrap_or(1366.0), value("--height").and_then(|v| v.parse().ok()).unwrap_or(768.0)];
            quezka_kit::screenshot(&mut app, size, 1.0, 20, &path)
        }
        None => {
            let pixels = quezka_kit::icons::render_svg(ICON, 64).map(|img| (img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect::<Vec<u8>>(), 64));
            let options = quezka_kit::Options { title: "Ligature".into(), app_id: "io.github.quezka.Ligature".into(), icon: pixels,
                                                start_hidden: false, close_hides: false };
            quezka_kit::run_with(options, app)
        }
    }
}
