//! quire phone app (rust): same `QuireWindow` as desktop, compact layout by width
//! data: `<internal files>/Quire/quire.db` (XDG_DATA_HOME -> `paths::data_dir`) ; exports -> `<external files>/exports`
//! first start: kotlin `databases/quire.db` records imported (`phone_import`)
//! todo: notifications + widgets + bedside provider (kotlin shell), photo picker, kotlin vault/prefs import

use quire::presentation::window::QuireWindow;

pub struct Phone {
    pub window: QuireWindow,
}

impl quezka_kit::App for Phone {
    fn ui(&mut self, ui: &mut egui::Ui, th: &quezka_kit::Tokens) {
        self.window.ui(ui, th);
        // first frames can land before the surface is up (black screen when idle) => keep drawing ~3 s, then 1/s (clock, timers)
        let t = ui.input(|i| i.time);
        if t < 3.0 {
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
    fn dark(&self) -> Option<bool> {
        match self.window.services.startup.theme().as_str() {
            "dark" => Some(true),
            "light" => Some(false),
            _ => None,
        }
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

/// builds the app over `db` ; `kotlin` = old phone app's db, imported once if there
pub fn phone(db: &std::path::Path, kotlin: Option<&std::path::Path>) -> Result<Phone, String> {
    let (services, database) = quire::bootstrap::build_services(db, quire::bootstrap::Overrides::default()).map_err(|e| e.to_string())?;
    if let Some(old) = kotlin {
        match quire::infrastructure::phone_import::import_phone_records(&database.conn, old) {
            Ok(n) if n > 0 => quezka_kit::log(&format!("imported {n} records from the kotlin app")),
            Err(e) => quezka_kit::log(&format!("kotlin import failed: {e}")),
            _ => {}
        }
    }
    quezka_kit::i18n::init("QUIRE_LANG", "");
    if let Some(lang) = quezka_kit::i18n::Lang::from_code(&services.startup.language()) {
        quezka_kit::i18n::set_language(lang);
    }
    let mut window = QuireWindow::new(services);
    window.alerts_on = false; // todo: android notifications over jni
    Ok(Phone { window })
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let files = app.internal_data_path().unwrap_or_else(|| "/data/local/tmp".into());
    std::env::set_var("XDG_DATA_HOME", &files);
    if let Some(ext) = app.external_data_path() {
        std::env::set_var("QUIRE_EXPORT_DIR", ext.join("exports"));
    }
    let db = quire::infrastructure::paths::data_dir().join("quire.db");
    let kotlin = files.parent().map(|p| p.join("databases").join("quire.db"));
    let result = phone(&db, kotlin.as_deref()).and_then(|p| quezka_kit::run_android(app, "Quire", p));
    if let Err(e) = result {
        quezka_kit::log(&format!("stopped: {e}"));
    }
}
