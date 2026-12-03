//! quire-rs [--background] [--demo] [--page today|week|tasks|notes|school|settings|work|focus|meals|passwords|sleep|water|medicine|ideas] [--editor courses|jobs|routine|event|shift] [--screenshot f.png [--dark] [--width W --height H]] [--db path]
//! beside python quire until parity; same db file

use quire::bootstrap::{build_services, Overrides};
use quire::presentation::window::{Page, QuireWindow};

const ICON: &[u8] = include_bytes!("../../../icons/apps/quire.svg");

struct Shown {
    window: QuireWindow,
    dark: Option<bool>,
    tray: Option<quezka_kit::tray::Tray>,
    intro: quezka_kit::intro::Intro,
}

impl quezka_kit::App for Shown {
    fn ui(&mut self, ui: &mut egui::Ui, th: &quezka_kit::Tokens) {
        if let Some(tray) = &self.tray {
            for e in tray.events() {
                match e {
                    quezka_kit::tray::TrayEvent::Show => {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    quezka_kit::tray::TrayEvent::Action(_) => {
                        // "New idea…": window up on Ideas, cursor in the box (= python tray)
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                        self.window.new_idea();
                    }
                    quezka_kit::tray::TrayEvent::Quit => {
                        self.window.flush();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }
        self.window.ui(ui, th);
        self.intro.show(ui.ctx());
    }
    fn dark(&self) -> Option<bool> {
        // screenshots: forced; else settings (system = none)
        self.dark.or_else(|| match self.window.services.startup.theme().as_str() {
            "dark" => Some(true),
            "light" => Some(false),
            _ => None,
        })
    }
    fn high_contrast(&self) -> bool {
        self.window.services.startup.high_contrast()
    }
    fn ui_scale(&self) -> f32 {
        match self.window.services.startup.ui_scale() {
            0 => 1.0,
            p => p as f32 / 100.0,
        }
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().position(|a| a == name);
    let value = |name: &str| flag(name).and_then(|i| args.get(i + 1)).cloned();
    if flag("--version").is_some() {
        println!("quire-rs {}", quire::bootstrap::VERSION);
        return Ok(());
    }
    let chosen = std::env::var("QUIRE_LANG").unwrap_or_default();
    quezka_kit::i18n::init("QUIRE_LANG", &chosen);
    // demo = copy of python demo db (tests/fixtures) in tmp: never touches real data
    let db = if flag("--demo").is_some() {
        let path = std::env::temp_dir().join("quire-rs-demo.db");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.db"), &path).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(path.with_extension("vault")); // demo vault: fresh each run
        path
    } else {
        value("--db").map(Into::into).unwrap_or_else(|| quire::infrastructure::paths::data_dir().join("quire.db"))
    };
    let (services, _db) = build_services(&db, Overrides::default()).map_err(|e| e.to_string())?;
    // chosen in Settings (this device) unless QUIRE_LANG says otherwise
    if chosen.is_empty() {
        if let Some(lang) = quezka_kit::i18n::Lang::from_code(&services.startup.language()) {
            quezka_kit::i18n::set_language(lang);
        }
    }
    if flag("--demo").is_some() && value("--page").as_deref() == Some("passwords") {
        // screenshot: an open vault with two made-up logins
        let _ = services.vault.create("demo password", "demo password");
        for (title, user) in [("Bank", "mario@example.org"), ("Classeviva", "S1234567")] {
            let pw = services.vault.generate();
            let _ = services.vault.save(None, &quire::domain::vault::Login { title: title.into(), username: user.into(),
                password: pw, ..Default::default() });
        }
    }
    let mut window = QuireWindow::new(services);
    window.page = match value("--page").as_deref() {
        Some("ideas") => Page::Ideas,
        Some("week") => Page::Week,
        Some("tasks") => Page::Tasks,
        Some("focus") => Page::Focus,
        Some("work") => Page::Work,
        Some("school") => Page::School,
        Some("notes") => Page::Notes,
        Some("settings") => Page::Settings,
        Some("meals") => Page::Meals,
        Some("passwords") => Page::Passwords,
        Some("sleep" | "water" | "medicine" | "health") => Page::Health,
        _ => Page::Today,
    };
    window.health.part = match value("--page").as_deref() {
        Some("water") => quire::presentation::health::Part::Water,
        Some("medicine") => quire::presentation::health::Part::Medicine,
        _ => quire::presentation::health::Part::Sleep,
    };
    if let Some(which) = value("--editor") {
        window.page = Page::Week;
        window.week.open_editor(&window.services, &which); // disjoint fields: fine
    }
    let shot = value("--screenshot").is_some();
    window.alerts_on = !shot && flag("--demo").is_none(); // no real notifications from screenshots | demo
    // screenshots: light unless --dark (else they follow the build machine's theme)
    let background = flag("--background").is_some();
    let intro = quezka_kit::intro::Intro::new("Quire", quire::presentation::i18n::t("Notes, planner and timetable."),
        egui::Color32::from_rgb(0x4F, 0x46, 0xE5), Some(("quire-intro", ICON)), shot || background);
    let mut app = Shown { window, dark: if flag("--dark").is_some() { Some(true) } else if shot { Some(false) } else { None },
                          tray: None, intro };
    match value("--screenshot") {
        Some(path) => {
            let size = [value("--width").and_then(|v| v.parse().ok()).unwrap_or(1366.0), value("--height").and_then(|v| v.parse().ok()).unwrap_or(720.0)];
            quezka_kit::screenshot(&mut app, size, 1.0, 20, &path)
        }
        None => {
            let pixels = |side: u32| quezka_kit::icons::render_svg(ICON, side)
                .map(|img| (img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect::<Vec<u8>>(), side));
            let keep = app.window.services.startup.background_on_close();
            if keep {
                // linux tray takes the icon by name from the theme; windows needs pixels
                app.tray = quezka_kit::tray::spawn_with_actions("io.github.quezka.Quire", "Quire", if cfg!(windows) { pixels(32) } else { None },
                    &quire::presentation::i18n::t("Open Quire"), &quire::presentation::i18n::t("Quit Quire"), &[quire::presentation::i18n::t("New idea…")]);
            }
            let options = quezka_kit::Options { title: "Quire".into(), app_id: "io.github.quezka.Quire".into(), icon: pixels(64),
                start_hidden: background && app.tray.is_some(), close_hides: keep && app.tray.is_some() };
            let r = quezka_kit::run_with(options, app);
            r
        }
    }
}
