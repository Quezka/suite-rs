//! quire-rs [--demo] [--page today|week|tasks|notes|school|settings|work|focus|meals|passwords|sleep|water|medicine|ideas] [--editor courses|jobs|routine|event|shift] [--screenshot f.png [--dark] [--width W --height H]] [--db path]
//! beside python quire until parity; same db file

use quire::bootstrap::{build_services, Overrides};
use quire::presentation::window::{Page, QuireWindow};

struct Shown {
    window: QuireWindow,
    dark: Option<bool>,
}

impl quezka_kit::App for Shown {
    fn ui(&mut self, ui: &mut egui::Ui, th: &quezka_kit::Tokens) {
        self.window.ui(ui, th);
    }
    fn dark(&self) -> Option<bool> {
        self.dark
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
    // screenshots: light unless --dark (else they follow the build machine's theme)
    let mut app = Shown { window, dark: if flag("--dark").is_some() { Some(true) } else if shot { Some(false) } else { None } };
    match value("--screenshot") {
        Some(path) => {
            let size = [value("--width").and_then(|v| v.parse().ok()).unwrap_or(1366.0), value("--height").and_then(|v| v.parse().ok()).unwrap_or(720.0)];
            quezka_kit::screenshot(&mut app, size, 1.0, 20, &path)
        }
        None => {
            let r = quezka_kit::run("Quire", app);
            r
        }
    }
}
