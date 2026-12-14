//! main window: home | viewer | settings (= python `main_window.py` + `views/home.py` + `settings.py`)

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

use egui::{Rect, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::{t, tf};
use super::measures::{Measures, DECIMAL_CHOICES};
use super::viewer::Viewer;
use crate::application::errors::AppResult;
use crate::application::models::ModelService;
use crate::application::records::{AnalysisRecord, ShadingRecord};
use crate::application::models::Loaded as Mesh;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/Quezka/facet";
const GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Viewer,
    Settings,
}

enum Done {
    Opened(String, AppResult<Mesh>),
    Analysis(AnalysisRecord),
    Shading(ShadingRecord),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PictureAsk {
    Save,
    Copy,
}

pub struct FacetWindow {
    pub models: ModelService,
    pub viewer: Viewer,
    pub measures: Measures,
    pub page: Page,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    problem: Option<String>,
    picture: Option<PictureAsk>,
    about: bool,
    ctx: Option<egui::Context>,
    /// (path, models in its folder) <- dir listing once per model, not per frame
    siblings: (String, usize),
    /// narrow window: details float over view
    panel_open: bool,
}

impl FacetWindow {
    pub fn new(models: ModelService) -> Self {
        let s = models.settings();
        let measures = Measures::new(s.get("unit"), s.get("decimals").and_then(|d| d.parse().ok()));
        let (tx, rx) = channel();
        FacetWindow { models, viewer: Viewer::default(), measures, page: Page::Home, tx, rx, problem: None, picture: None, about: false, ctx: None,
                      siblings: (String::new(), 0), panel_open: false }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.models.settings().get(key)
    }

    fn folder(&self) -> PathBuf {
        self.setting("folder").map(PathBuf::from).filter(|p| p.is_dir())
            .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)).unwrap_or_default()
    }

    fn spawn<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static, wrap: fn(T) -> Done) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(wrap(job()));
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    /// read on a worker ; `now` = wait (screenshots, command line)
    pub fn open_file(&mut self, path: &str, now: bool) {
        self.viewer.loading = Some(Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        self.page = Page::Viewer;
        let job = self.models.open_job(path);
        if now {
            let (p, r) = job();
            self.opened(p, r, true);
        } else {
            let tx = self.tx.clone();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let (p, r) = job();
                let _ = tx.send(Done::Opened(p, r));
                if let Some(c) = ctx {
                    c.request_repaint();
                }
            });
        }
    }

    fn opened(&mut self, path: String, result: AppResult<Mesh>, now: bool) {
        match result {
            Err(e) => {
                self.viewer.loading = None;
                self.problem = Some(t(e.message()));
                self.models.forget(&path);
                if self.viewer.record.is_none() {
                    self.page = Page::Home;
                }
            }
            Ok(mesh) => {
                let record = self.models.adopt(&path, mesh);
                if let Some(u) = record.unit_hint.clone().filter(|u| *u != self.measures.unit) {
                    self.measures.set_unit(&u);
                }
                if let Some(dir) = Path::new(&path).parent() {
                    self.models.settings().set("folder", Some(&dir.display().to_string()));
                }
                self.viewer.show_model(record);
                if let (Ok(analyse), Ok(shade)) = (self.models.analyse_job(), self.models.shading_job(true, true)) {
                    if now {
                        self.viewer.set_analysis(analyse());
                        self.viewer.set_shading(shade());
                    } else {
                        self.spawn(analyse, Done::Analysis);
                        self.spawn(shade, Done::Shading);
                    }
                }
            }
        }
    }

    fn choose_file(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title(t("Open a model")).set_directory(self.folder())
            .add_filter(t("3D models"), &["stl", "obj", "ply", "3mf", "STL", "OBJ", "PLY", "3MF"]).add_filter(t("All files"), &["*"]).pick_file() {
            self.open_file(&p.display().to_string(), false);
        }
    }

    pub fn open_sample(&mut self, which: usize, now: bool) {
        let dir = std::env::temp_dir().join("facet-samples");
        match crate::demo::write_samples(&dir) {
            Ok(paths) => self.open_file(&paths[which].display().to_string(), now),
            Err(e) => self.problem = Some(e.to_string()),
        }
    }

    fn neighbour(&mut self, step: i64) {
        let Some(r) = &self.viewer.record else { return };
        let all = self.models.siblings(&r.path);
        let Some(i) = all.iter().position(|p| *p == r.path) else { return };
        let j = i as i64 + step;
        if j >= 0 && (j as usize) < all.len() {
            let p = all[j as usize].clone();
            self.open_file(&p, false);
        }
    }

    // ---- frame ----

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        if self.ctx.is_none() {
            self.ctx = Some(ui.ctx().clone());
        }
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Opened(p, r) => self.opened(p, r, false),
                Done::Analysis(a) => self.viewer.set_analysis(a),
                Done::Shading(s) => self.viewer.set_shading(s),
            }
        }
        self.keys(ui);
        self.drops(ui);
        self.pictures(ui);
        if self.measures.changed {
            self.measures.changed = false;
            let s = self.models.settings();
            s.set("unit", Some(&self.measures.unit));
            s.set("decimals", Some(&self.measures.decimals.to_string()));
        }
        let title = match &self.viewer.record {
            Some(r) if self.page == Page::Viewer => format!("{} — Facet", r.name),
            _ => "Facet".into(),
        };
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));
        egui::Frame::new().fill(th.bg).inner_margin(egui::Margin::same(GAP as i8)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let wide = ui.available_width() >= 900.0;
            let side = if wide { 200.0 } else { 72.0 };
            ui.horizontal_top(|ui| {
                ui.allocate_ui(Vec2::new(side, ui.available_height()), |ui| {
                    ui.set_width(side);
                    ui.vertical(|ui| self.sidebar(ui, th, wide));
                });
                ui.add_space(GAP);
                ui.vertical(|ui| match self.page {
                    Page::Home => self.home(ui, th),
                    Page::Viewer => self.viewer_page(ui, th),
                    Page::Settings => self.settings_page(ui, th),
                });
            });
        });
        self.dialogs(ui.ctx(), th);
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens, labels: bool) {
        if labels {
            ui.label(w::text("Facet", 26.0, th.text, Weight::Bold));
            ui.add_space(GAP);
        }
        let open = self.viewer.record.is_some() || self.viewer.loading.is_some();
        for (page, glyph, name) in [(Page::Home, "home", t("Home")), (Page::Viewer, "eye", t("Viewer"))] {
            ui.add_enabled_ui(page == Page::Home || open, |ui| {
                let tapped = if labels { w::sidebar_item(ui, th, glyph, &name, self.page == page) } else { w::nav_item(ui, th, glyph, &name, self.page == page) };
                if tapped && (page == Page::Home || open) {
                    self.page = page;
                }
            });
        }
        ui.add_space(GAP * 2.0);
        let tapped = if labels { w::sidebar_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) } else { w::nav_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) };
        if tapped {
            self.page = Page::Settings;
        }
        let more = w::more_anchor(ui, th, &t("More"));
        f::menu(th, &more, |ui| {
            if f::menu_item(ui, th, Some("folder"), &t("Open a model…"), false) {
                self.choose_file();
            }
            if f::menu_item(ui, th, Some("save"), &t("Save picture…"), false) && self.viewer.record.is_some() {
                self.picture = Some(PictureAsk::Save);
            }
            if f::menu_item(ui, th, None, &t("About Facet"), false) {
                self.about = true;
            }
            if f::menu_item(ui, th, None, &t("Quit Facet"), false) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn home(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.label(w::text("Facet", 26.0, th.text, Weight::Bold));
        ui.label(w::text(t("Look at 3D models, and measure the ones that need it."), 15.0, th.muted, Weight::Medium));
        ui.add_space(GAP);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, th, |ui| {
                ui.label(w::text(t("Start"), 18.0, th.text, Weight::SemiBold));
                ui.horizontal_wrapped(|ui| {
                    if tile(ui, th, "folder", &t("Open a model…"), &t("STL, OBJ, PLY or 3MF")) {
                        self.choose_file();
                    }
                    if tile(ui, th, "target", &t("Sample part"), &t("A plate with a hole, to try measuring")) {
                        self.open_sample(0, false);
                    }
                    if tile(ui, th, "drop", &t("Sample shape"), &t("A smooth vase, a curved model")) {
                        self.open_sample(1, false);
                    }
                });
                ui.label(w::text(t("Drag a file onto the window to open it. In the view: drag to turn, right-drag or Shift-drag to move, wheel to zoom."),
                                 15.0, th.muted, Weight::Regular));
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Recent"), 18.0, th.text, Weight::SemiBold));
                let recent = self.models.recent();
                if recent.is_empty() && w::empty_state(ui, th, "history", &t("Models you open show up here."), Some(&t("Open a model…"))) {
                    self.choose_file();
                }
                for path in recent {
                    let p = Path::new(&path);
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let dir = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    if w::list_row(ui, th, "file-text", &name, &dir, true) {
                        self.open_file(&path, false);
                    }
                }
            });
        });
    }

    fn viewer_page(&mut self, ui: &mut Ui, th: &Tokens) {
        self.viewer.keys(ui);
        let (title, subtitle) = match (&self.viewer.loading, &self.viewer.record) {
            (Some(name), _) => (name.clone(), t("Opening…")),
            (None, Some(r)) => {
                let s = r.size();
                (r.name.clone(), format!("{} {} · {} {}", self.measures.count(r.triangles), t("triangles"),
                                         [s[0], s[1], s[2]].map(|v| self.measures.number(v)).join(" × "), self.measures.unit))
            }
            _ => (t("Viewer"), t("No model open.")),
        };
        let narrow = ui.available_width() < 900.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(w::text(&title, 26.0, th.text, Weight::Bold));
                ui.label(w::text(&subtitle, 15.0, th.muted, Weight::Medium));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Open…"), Kind::Filled) {
                    self.choose_file();
                }
                let pic = w::tool_button(ui, th, Some("image"), &t("Picture"), false);
                f::menu(th, &pic, |ui| {
                    if f::menu_item(ui, th, Some("copy"), &t("Copy picture"), false) {
                        self.picture = Some(PictureAsk::Copy);
                    }
                    if f::menu_item(ui, th, Some("save"), &t("Save picture…"), false) {
                        self.picture = Some(PictureAsk::Save);
                    }
                });
                if narrow && w::tool_button(ui, th, Some("side-panel"), "", self.panel_open).on_hover_text(t("Details")).clicked() {
                    self.panel_open = !self.panel_open;
                }
                let others = self.sibling_count() > 1;
                ui.add_enabled_ui(others, |ui| {
                    if w::tool_button(ui, th, Some("chevron-right"), "", false).on_hover_text(t("Next model in the folder  (Alt+Right)")).clicked() {
                        self.neighbour(1);
                    }
                    if w::tool_button(ui, th, Some("chevron-left"), "", false).on_hover_text(t("Previous model in the folder  (Alt+Left)")).clicked() {
                        self.neighbour(-1);
                    }
                });
            });
        });
        ui.add_space(GAP);
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let panel_w = if narrow { 0.0 } else { 380f32.min(area.width() * 0.4) };
        let left = Rect::from_min_size(area.min, Vec2::new(area.width() - panel_w - if narrow { 0.0 } else { GAP }, area.height()));
        ui.painter().rect_filled(left, 20.0, th.surface);
        let bar = Rect::from_min_size(left.min, Vec2::new(left.width(), 110.0)).shrink2(Vec2::new(10.0, 6.0));
        let used = ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::top_down(egui::Align::Min)),
                                    |ui| self.viewer.toolbar(ui, th)).response.rect.height();
        let view = Rect::from_min_max(egui::pos2(left.left() + 8.0, bar.top() + used + 8.0), left.max - Vec2::new(8.0, 8.0));
        let models = &self.models;
        let measures = &self.measures;
        place(ui, view, |ui| self.viewer.view(ui, th, models, measures));
        if !narrow {
            let panel = Rect::from_min_max(egui::pos2(left.right() + GAP, area.top()), area.max);
            ui.painter().rect_filled(panel, 20.0, th.surface);
            let (models, measures) = (&self.models, &mut self.measures);
            place(ui, panel.shrink(16.0), |ui| self.viewer.inspector(ui, th, models, measures));
        } else if self.panel_open {
            // narrow: details float over view's right side (= ligature)
            let width = 340f32.min(view.width());
            let rect = Rect::from_min_size(egui::pos2(view.right() - width, view.top()), Vec2::new(width, view.height()));
            let (models, measures) = (&self.models, &mut self.measures);
            let viewer = &mut self.viewer;
            egui::Area::new(egui::Id::new("facet-floating-panel")).fixed_pos(rect.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                egui::Frame::new().fill(th.surface).corner_radius(16).inner_margin(egui::Margin::same(14)).stroke(egui::Stroke::new(1.0, th.border))
                    .show(ui, |ui| {
                        ui.set_width(rect.width() - 28.0);
                        ui.set_height(rect.height() - 28.0);
                        viewer.inspector(ui, th, models, measures);
                    });
            });
        }
    }

    fn sibling_count(&mut self) -> usize {
        let Some(r) = &self.viewer.record else { return 0 };
        if self.siblings.0 != r.path {
            self.siblings = (r.path.clone(), self.models.siblings(&r.path).len());
        }
        self.siblings.1
    }

    fn settings_page(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.label(w::text(t("Settings"), 26.0, th.text, Weight::Bold));
        ui.label(w::text(format!("Facet {VERSION}"), 15.0, th.muted, Weight::Medium));
        ui.add_space(GAP);
        let s = self.models.settings();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(900.0)); // bare val widens narrow window
            w::settings_card(ui, th, Some(&t("Appearance")), |ui| {
                let modes = ["system", "light", "dark"];
                let current = s.get("ui.theme").unwrap_or_else(|| "system".into());
                let names = [t("System"), t("Light"), t("Dark")];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, modes.iter().position(|m| *m == current).unwrap_or(0)) {
                    s.set("ui.theme", Some(modes[i]));
                }
                let contrast = s.get("ui.contrast").as_deref() == Some("1");
                if w::switch_row(ui, th, &t("High contrast (black and white, thick lines)"), contrast) {
                    s.set("ui.contrast", Some(if contrast { "0" } else { "1" }));
                }
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Numbers")), |ui| {
                ui.label(w::text(t("Decimal places in measurements"), 16.0, th.text, Weight::Medium));
                let labels: Vec<String> = DECIMAL_CHOICES.iter().map(|d| d.to_string()).collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let chosen = DECIMAL_CHOICES.iter().position(|d| *d == self.measures.decimals).unwrap_or(1);
                if let Some(i) = w::segmented(ui, th, &refs, chosen) {
                    self.measures.set_decimals(DECIMAL_CHOICES[i]);
                }
                ui.label(w::text(t("The units (mm, cm, m, inches) are chosen next to the model."), 15.0, th.muted, Weight::Regular));
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Interface language")), |ui| {
                let codes = ["", "en", "it", "ru"];
                let names = [t("System default"), "English".into(), "Italiano".into(), "Русский".into()];
                let current = s.get("ui.language").unwrap_or_default();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, codes.iter().position(|c| *c == current).unwrap_or(0)) {
                    s.set("ui.language", Some(codes[i]));
                    let lang = quezka_kit::i18n::Lang::from_code(codes[i]).unwrap_or_else(|| quezka_kit::i18n::init("FACET_LANG", ""));
                    quezka_kit::i18n::set_language(lang);
                }
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Interface size")), |ui| {
                let current = s.get("ui.scale").unwrap_or_else(|| "auto".into());
                ui.horizontal_wrapped(|ui| {
                    for v in ["auto", "80", "90", "100", "115", "130", "150", "175", "200"] {
                        let label = if v == "auto" { t("Automatic") } else { format!("{v}%") };
                        if w::filter_chip(ui, th, &label, current == v) {
                            s.set("ui.scale", Some(v));
                        }
                    }
                });
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context, th: &Tokens) {
        if let Some(text) = self.problem.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("facet-problem"), "Facet", |ui| {
                ui.label(w::text(&text, 15.0, th.text, Weight::Regular));
                if f::dialog_buttons(ui, th, &[("OK", Kind::Filled)]).is_some() {
                    self.problem = None;
                }
            });
            if out.dismissed {
                self.problem = None;
            }
        }
        if self.about {
            let out = f::dialog(ctx, th, egui::Id::new("facet-about"), &t("About Facet"), |ui| {
                ui.label(w::text(format!("Facet {VERSION}"), 20.0, th.text, Weight::Bold));
                ui.label(w::text(t("Look at 3D models, and measure the ones that need it."), 15.0, th.text, Weight::Regular));
                ui.hyperlink(HOMEPAGE);
                if f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some() {
                    self.about = false;
                }
            });
            if out.dismissed {
                self.about = false;
            }
        }
    }

    /// picture asked: capture next frame, then save | copy
    fn pictures(&mut self, ui: &Ui) {
        let Some(ask) = self.picture else { return };
        let captured = {
            let shared = self.viewer.shared();
            let mut frame = shared.lock().unwrap();
            match frame.captured.take() {
                Some(c) => Some(c),
                None => {
                    frame.capture = true;
                    None
                }
            }
        };
        ui.ctx().request_repaint();
        let Some((w_, h, rgba)) = captured else { return };
        self.picture = None;
        let Some(img) = image::RgbaImage::from_raw(w_, h, rgba) else { return };
        match ask {
            PictureAsk::Copy => {
                let data = arboard::ImageData { width: w_ as usize, height: h as usize, bytes: img.into_raw().into() };
                if arboard::Clipboard::new().and_then(|mut c| c.set_image(data)).is_err() {
                    self.problem = Some(t("Couldn't put the picture on the clipboard."));
                }
            }
            PictureAsk::Save => {
                let stem = self.viewer.record.as_ref().map(|r| Path::new(&r.name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
                    .unwrap_or_default();
                if let Some(path) = rfd::FileDialog::new().set_title(t("Save picture")).set_directory(self.folder()).set_file_name(format!("{stem}.png"))
                    .add_filter(t("PNG pictures"), &["png"]).save_file() {
                    let path = if path.extension().is_none() { path.with_extension("png") } else { path };
                    if let Err(e) = img.save(&path) {
                        self.problem = Some(e.to_string());
                    }
                }
            }
        }
    }

    fn drops(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.first() {
            self.open_file(&p.display().to_string(), false);
        }
    }

    fn keys(&mut self, ui: &Ui) {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx().clone();
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::O) {
            self.choose_file();
        }
        if pressed(Modifiers::COMMAND, Key::Q) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if pressed(Modifiers::COMMAND, Key::Comma) {
            self.page = Page::Settings;
        }
        if pressed(Modifiers::ALT, Key::ArrowRight) {
            self.neighbour(1);
        }
        if pressed(Modifiers::ALT, Key::ArrowLeft) {
            self.neighbour(-1);
        }
        if pressed(Modifiers::COMMAND, Key::Num1) {
            self.page = Page::Home;
        }
        if pressed(Modifiers::COMMAND, Key::Num2) && self.viewer.record.is_some() {
            self.page = Page::Viewer;
        }
    }
}

fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), add).inner
}

fn card(ui: &mut Ui, th: &Tokens, add: impl FnOnce(&mut Ui)) {
    w::card(ui, th, |ui| {
        ui.vertical(add);
    });
}

fn tile(ui: &mut Ui, th: &Tokens, glyph: &'static str, text: &str, detail: &str) -> bool {
    w::start_tile(ui, th, glyph, text, detail)
}

#[allow(dead_code)]
fn unused(_: &str) -> String {
    tf("", &[])
}
