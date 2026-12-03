//! main window: home | diagram | sql (+ settings) (= python `main_window.py` + `views/*`)

use std::path::{Path, PathBuf};

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Rect, Response, RichText, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::canvas::{Canvas, Event, Tool};
use super::export;
use super::i18n::{t, tf};
use super::painter::EguiMeasure;
use super::properties::{Panel, Request, LINK_KINDS};
use crate::application::editor::Editor;
use crate::application::ports::{FileFormat, KeyValueStore, PictureClipboard};
use crate::application::types::{DiagramKind, Dialect, IssueKind, LinkKind, SchemaRecord};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/Quezka/ligature";
const RECENT: usize = 12;
const GAP: f32 = 10.0;
const PANEL_WIDTH: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Diagram,
    Sql,
    Settings,
}

/// after "save changes?": what was asked
#[derive(Clone, Debug, PartialEq)]
enum After {
    New(DiagramKind),
    Open(Option<String>),
    Sample(&'static str),
    Clipboard,
    Quit,
}

pub struct LigatureWindow {
    pub editor: Editor,
    settings: Box<dyn KeyValueStore>,
    clipboard: Box<dyn PictureClipboard>,
    pub page: Page,
    pub canvas: Canvas,
    panel: Panel,
    panel_shown: bool,
    link_kind: LinkKind,
    dialect: Dialect,
    problem: Option<String>,
    asking: Option<After>,
    /// copied items (this app)
    items: Option<Vec<u8>>,
    menu: Option<(Vec<String>, f64, f64, egui::Pos2)>,
    shortcuts: bool,
    about: bool,
    /// close confirmed => runner may quit
    pub quit_now: bool,
    seen_revision: u64,
}

fn first_line(e: &crate::application::errors::AppError) -> String {
    t(e.message())
}

impl LigatureWindow {
    pub fn new(editor: Editor, settings: Box<dyn KeyValueStore>, clipboard: Box<dyn PictureClipboard>) -> Self {
        LigatureWindow { editor, settings, clipboard, page: Page::Home, canvas: Canvas::default(), panel: Panel::default(), panel_shown: true,
                         link_kind: LinkKind::Association, dialect: Dialect::Mysql, problem: None, asking: None, items: None, menu: None,
                         shortcuts: false, about: false, quit_now: false, seen_revision: u64::MAX }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.settings.get(key)
    }

    // ---- documents ----

    fn run(&mut self, result: crate::application::errors::AppResult) -> bool {
        match result {
            Ok(()) => true,
            Err(e) => {
                self.problem = Some(first_line(&e));
                false
            }
        }
    }

    /// true = go on now ; false = asked first (dialog), `after` runs on answer
    fn keep_changes(&mut self, after: After) -> bool {
        if self.editor.is_open() && self.editor.dirty() {
            self.asking = Some(after);
            return false;
        }
        true
    }

    fn act(&mut self, after: After) {
        match after {
            After::New(kind) => {
                self.editor.new_diagram(kind, "");
                self.canvas = Canvas::default();
                self.page = Page::Diagram;
            }
            After::Open(path) => self.open_file(path),
            After::Sample(name) => {
                let r = match name {
                    "school" => crate::demo::school_er(&mut self.editor),
                    "university" => crate::demo::university_er(&mut self.editor),
                    _ => crate::demo::shapes_uml(&mut self.editor),
                };
                if self.run(r) {
                    self.canvas = Canvas::fitted();
                    self.page = Page::Diagram;
                }
            }
            After::Clipboard => match self.clipboard.get_png() {
                None => self.problem = Some(t("Copy a Ligature picture first (e.g. from a note), then try again.")),
                Some(png) => {
                    let r = self.editor.open_bytes(&png, "");
                    if self.run(r) {
                        self.canvas = Canvas::fitted();
                        self.page = Page::Diagram;
                    }
                }
            },
            After::Quit => self.quit_now = true,
        }
    }

    fn ask(&mut self, after: After) {
        if self.keep_changes(after.clone()) {
            self.act(after);
        }
    }

    fn folder(&self) -> PathBuf {
        self.settings.get("folder").map(PathBuf::from).filter(|p| p.is_dir())
            .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)).unwrap_or_default()
    }

    pub fn recent(&self) -> Vec<String> {
        self.settings.get("recent").map(|v| v.lines().map(String::from).filter(|p| Path::new(p).exists()).take(RECENT).collect()).unwrap_or_default()
    }

    fn remember(&self, path: &str) {
        let path = std::fs::canonicalize(path).map(|p| p.display().to_string()).unwrap_or_else(|_| path.into());
        let mut paths = vec![path.clone()];
        paths.extend(self.recent().into_iter().filter(|p| *p != path));
        paths.truncate(RECENT);
        self.settings.set("recent", Some(&paths.join("\n")));
        if let Some(dir) = Path::new(&path).parent() {
            self.settings.set("folder", Some(&dir.display().to_string()));
        }
    }

    fn forget(&self, path: &str) {
        let paths: Vec<String> = self.recent().into_iter().filter(|p| p != path).collect();
        self.settings.set("recent", Some(&paths.join("\n")));
    }

    pub fn open_file(&mut self, path: Option<String>) {
        let path = match path {
            Some(p) => p,
            None => match rfd::FileDialog::new().set_title(t("Open a diagram")).set_directory(self.folder())
                .add_filter(t("Diagrams"), &["ligature", "png", "svg"]).add_filter(t("All files"), &["*"]).pick_file() {
                Some(p) => p.display().to_string(),
                None => return,
            },
        };
        let r = self.editor.open(&path);
        if self.run(r) {
            self.remember(&path);
            self.canvas = Canvas::fitted();
            self.page = Page::Diagram;
        } else {
            self.forget(&path);
        }
    }

    fn measure_svg(&self, ctx: &egui::Context, th: &Tokens) -> String {
        let style = super::canvas::style_for(&quezka_kit::theme::tokens(false, false));
        let _ = th;
        export::svg(self.editor.diagram(), &EguiMeasure(ctx), &style)
    }

    fn picture(&self, ctx: &egui::Context, th: &Tokens, format: FileFormat) -> Result<Option<Vec<u8>>, String> {
        let svg = self.measure_svg(ctx, th);
        match format {
            FileFormat::Ligature => Ok(None),
            FileFormat::Png => export::png(&svg, 2.0).map(Some),
            FileFormat::Svg => Ok(Some(svg.into_bytes())),
        }
    }

    /// true = saved
    pub fn save(&mut self, ctx: &egui::Context, th: &Tokens) -> bool {
        if !self.editor.is_open() {
            return false;
        }
        match self.editor.path().map(String::from) {
            None => self.save_as(ctx, th),
            Some(path) => self.save_to(ctx, th, &path),
        }
    }

    pub fn save_as(&mut self, ctx: &egui::Context, th: &Tokens) -> bool {
        if !self.editor.is_open() {
            return false;
        }
        let title = self.editor.diagram().title.clone();
        let name = format!("{}.ligature", if title.is_empty() { t("Diagram") } else { title });
        let Some(path) = rfd::FileDialog::new().set_title(t("Save the diagram")).set_directory(self.folder()).set_file_name(&name)
            .add_filter(t("Ligature diagram"), &["ligature"]).add_filter(t("Editable PNG picture"), &["png"])
            .add_filter(t("Editable SVG picture"), &["svg"]).save_file() else { return false };
        let mut path = path.display().to_string();
        if Path::new(&path).extension().is_none() {
            path.push_str(".ligature");
        }
        self.save_to(ctx, th, &path)
    }

    fn save_to(&mut self, ctx: &egui::Context, th: &Tokens, path: &str) -> bool {
        let format = crate::application::editor::file_format(path);
        let picture = match self.picture(ctx, th, format) {
            Ok(p) => p,
            Err(e) => {
                self.problem = Some(e);
                return false;
            }
        };
        let r = self.editor.save(Some(path), picture.as_deref());
        if self.run(r) {
            self.remember(path);
            return true;
        }
        false
    }

    fn export(&mut self, ctx: &egui::Context, th: &Tokens, kind: &str) {
        if !self.editor.is_open() {
            return;
        }
        let svg = self.measure_svg(ctx, th);
        if kind == "copy" {
            let png = export::png(&svg, 2.0).and_then(|p| self.editor.encode(FileFormat::Png, Some(&p)).map_err(|e| e.message().to_string()));
            match png {
                Ok(png) if self.clipboard.put_png(&png) => {}
                Ok(_) => self.problem = Some(t("Couldn't put the picture on the clipboard.")),
                Err(e) => self.problem = Some(e),
            }
            return;
        }
        let (label, ext) = match kind {
            "png" => (t("PNG picture"), "png"),
            "svg" => (t("SVG picture"), "svg"),
            _ => (t("PDF document"), "pdf"),
        };
        let d = self.editor.diagram();
        let stem = if !d.title.is_empty() {
            d.title.clone()
        } else {
            self.editor.path().and_then(|p| Path::new(p).file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| t("Diagram"))
        };
        let Some(path) = rfd::FileDialog::new().set_title(t("Export")).set_directory(self.folder()).set_file_name(format!("{stem}.{ext}"))
            .add_filter(label, &[ext]).save_file() else { return };
        let mut path = path.display().to_string();
        if !path.to_lowercase().ends_with(&format!(".{ext}")) {
            path.push_str(&format!(".{ext}"));
        }
        let data = match kind {
            "png" => export::png(&svg, 2.0).and_then(|p| self.editor.encode(FileFormat::Png, Some(&p)).map_err(|e| e.message().into())),
            "svg" => self.editor.encode(FileFormat::Svg, Some(svg.as_bytes())).map_err(|e| e.message().into()),
            _ => export::pdf(&svg, &d.title.clone()),
        };
        match data {
            Ok(bytes) => {
                let r = self.editor.export(&path, &bytes);
                self.run(r);
            }
            Err(e) => self.problem = Some(e),
        }
    }

    // ---- frame ----

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        self.keys(ui, th);
        self.drops(ui);
        if !self.editor.is_open() && matches!(self.page, Page::Diagram | Page::Sql) {
            self.page = Page::Home;
        }
        let ctx = ui.ctx().clone();
        let title = self.window_title();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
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
                    Page::Diagram => self.diagram_page(ui, th),
                    Page::Sql => self.sql_page(ui, th),
                    Page::Settings => self.settings_page(ui, th),
                });
            });
        });
        self.dialogs(&ctx, th);
        self.seen_revision = self.editor.revision;
    }

    fn window_title(&self) -> String {
        if !self.editor.is_open() {
            return "Ligature".into();
        }
        let d = self.editor.diagram();
        let title = self.heading();
        let _ = d;
        format!("{}{title} — Ligature", if self.editor.dirty() { "• " } else { "" })
    }

    fn heading(&self) -> String {
        let d = self.editor.diagram();
        if !d.title.is_empty() {
            return d.title.clone();
        }
        self.editor.path().and_then(|p| Path::new(p).file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| t("Untitled diagram"))
    }

    fn subtitle(&self) -> String {
        let kind = if self.editor.kind() == DiagramKind::Er { t("ER diagram") } else { t("UML class diagram") };
        let name = self.editor.path().and_then(|p| Path::new(p).file_name()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| t("Not saved yet"));
        let state = if self.editor.dirty() { t("unsaved changes") } else { t("saved") };
        if self.editor.path().is_some() { format!("{kind} · {name} · {state}") } else { format!("{kind} · {name}") }
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens, labels: bool) {
        if labels {
            ui.label(w::text("Ligature", 26.0, th.text, Weight::Bold));
            ui.add_space(GAP);
        }
        let open = self.editor.is_open();
        let er = !open || self.editor.kind() == DiagramKind::Er;
        let pages: Vec<(Page, &'static str, String)> = [(Page::Home, "home", t("Home")), (Page::Diagram, "entity", t("Diagram")), (Page::Sql, "database", t("SQL"))]
            .into_iter().filter(|(p, _, _)| *p != Page::Sql || er).collect();
        for (page, glyph, name) in pages {
            let enabled = page == Page::Home || open;
            ui.add_enabled_ui(enabled, |ui| {
                let tapped = if labels { w::sidebar_item(ui, th, glyph, &name, self.page == page) } else { w::nav_item(ui, th, glyph, &name, self.page == page) };
                if tapped && enabled {
                    self.page = page;
                }
            });
        }
        ui.add_space(GAP * 2.0);
        let tapped = if labels { w::sidebar_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) } else { w::nav_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) };
        if tapped {
            self.page = Page::Settings;
        }
        let more = icon_anchor(ui, th, "more", &t("More"));
        let ctx = ui.ctx().clone();
        f::menu(th, &more, |ui| self.more_menu(ui, th, &ctx));
    }

    fn more_menu(&mut self, ui: &mut Ui, th: &Tokens, ctx: &egui::Context) {
        let item = |ui: &mut Ui, label: &str, keys: &str| {
            let text = if keys.is_empty() { label.to_string() } else { format!("{label}    {keys}") };
            f::menu_item(ui, th, None, &text, false)
        };
        if item(ui, &t("New ER diagram"), "Ctrl+N") {
            self.ask(After::New(DiagramKind::Er));
        }
        if item(ui, &t("New UML class diagram"), "Ctrl+Shift+N") {
            self.ask(After::New(DiagramKind::Uml));
        }
        if item(ui, &t("Open…"), "Ctrl+O") {
            self.ask(After::Open(None));
        }
        if item(ui, &t("Open a picture from the clipboard"), "") {
            self.ask(After::Clipboard);
        }
        ui.separator();
        if item(ui, &t("Save"), "Ctrl+S") {
            self.save(ctx, th);
        }
        if item(ui, &t("Save as…"), "Ctrl+Shift+S") {
            self.save_as(ctx, th);
        }
        for (label, keys, kind) in [(t("Export as PNG…"), "Ctrl+E", "png"), (t("Export as SVG…"), "", "svg"), (t("Export as PDF…"), "Ctrl+P", "pdf"),
                                    (t("Copy as picture"), "Ctrl+Shift+C", "copy")] {
            if item(ui, &label, keys) {
                self.export(ctx, th, kind);
            }
        }
        ui.separator();
        if item(ui, &t("Keyboard shortcuts"), "") {
            self.shortcuts = true;
        }
        if item(ui, &t("About Ligature"), "") {
            self.about = true;
        }
        if item(ui, &t("Quit Ligature"), "Ctrl+Q") {
            self.ask(After::Quit);
        }
    }

    // ---- home ----

    fn home(&mut self, ui: &mut Ui, th: &Tokens) {
        page_title(ui, th, "Ligature", &t("ER and UML class diagrams for school, with the SQL they make."));
        ui.add_space(GAP);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, th, |ui| {
                ui.label(w::text(t("Start"), 18.0, th.text, Weight::SemiBold));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if start_tile(ui, th, "entity", &t("New ER diagram"), &t("Entities, relationships, keys → SQL")) {
                        self.ask(After::New(DiagramKind::Er));
                    }
                    if start_tile(ui, th, "class", &t("New UML class diagram"), &t("Classes, inheritance, associations")) {
                        self.ask(After::New(DiagramKind::Uml));
                    }
                    if start_tile(ui, th, "folder", &t("Open…"), &t("A .ligature file, or a picture Ligature made")) {
                        self.ask(After::Open(None));
                    }
                });
                ui.add_space(6.0);
                ui.label(w::text(t("Or look around a sample first:"), 14.0, th.muted, Weight::Regular));
                ui.horizontal_wrapped(|ui| {
                    for (name, text, glyph) in [("school", t("School register (ER)"), "database"), ("university", t("University, with a generalisation (ER)"), "inherit"),
                                                ("shapes", t("Geometric shapes (UML)"), "class")] {
                        if f::inline_button(ui, th, &text, Kind::Tonal) {
                            let _ = glyph;
                            self.ask(After::Sample(name));
                        }
                    }
                });
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Recent"), 18.0, th.text, Weight::SemiBold));
                let recent = self.recent();
                if recent.is_empty() {
                    ui.label(w::text(t("Diagrams you open or save show up here."), 14.0, th.muted, Weight::Regular));
                }
                for path in recent {
                    let p = Path::new(&path);
                    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let dir = p.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    if w::list_row(ui, th, "file-text", &name, &dir, true) {
                        self.ask(After::Open(Some(path.clone())));
                    }
                }
            });
        });
    }

    // ---- diagram ----

    fn set_tool(&mut self, tool: Tool) {
        self.canvas.set_tool(tool);
    }

    fn tool_hint(&self) -> String {
        if self.canvas.picking_second() {
            return match self.canvas.tool {
                Tool::Relationship => t("Now click the second entity (the same one again for a recursive relationship). Esc cancels."),
                Tool::Generalisation => t("Now click the parent entity. Esc cancels."),
                _ if matches!(self.link_kind, LinkKind::Inheritance | LinkKind::Realization) => t("Now click the parent class or interface. Esc cancels."),
                _ => t("Now click the second class. Esc cancels."),
            };
        }
        match self.canvas.tool {
            Tool::Select => String::new(),
            Tool::Entity => t("Click where the entity goes."),
            Tool::Class => t("Click where the class goes."),
            Tool::Relationship => t("Click the first entity."),
            Tool::Generalisation => t("Click the specialised entity (the child)."),
            Tool::Link => t("Click the first class."),
        }
    }

    fn diagram_page(&mut self, ui: &mut Ui, th: &Tokens) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.vertical(|ui| page_title(ui, th, &self.heading(), &self.subtitle()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Save"), Kind::Filled) {
                    self.save(&ctx, th);
                }
                let export = icon_anchor(ui, th, "download", &t("Export"));
                f::menu(th, &export, |ui| {
                    for (label, kind) in [(t("PNG picture (editable)…"), "png"), (t("SVG picture (editable)…"), "svg"), (t("PDF…"), "pdf"), (t("Copy as picture"), "copy")] {
                        if f::menu_item(ui, th, None, &label, false) {
                            self.export(&ctx, th, kind);
                        }
                    }
                });
                ui.add_enabled_ui(self.editor.can_redo(), |ui| {
                    if icon_anchor(ui, th, "redo", &t("Redo (Ctrl+Shift+Z)")).clicked() {
                        self.editor.redo();
                    }
                });
                ui.add_enabled_ui(self.editor.can_undo(), |ui| {
                    if icon_anchor(ui, th, "undo", &t("Undo (Ctrl+Z)")).clicked() {
                        self.editor.undo();
                    }
                });
            });
        });
        ui.add_space(GAP);
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let narrow = area.width() < 860.0;
        let panel_w = if self.panel_shown { PANEL_WIDTH.min(area.width() * 0.45) } else { 0.0 };
        let canvas_w = if self.panel_shown && !narrow { area.width() - panel_w - GAP } else { area.width() };
        let card_rect = Rect::from_min_size(area.min, Vec2::new(canvas_w, area.height()));
        ui.painter().rect_filled(card_rect, 20.0, th.surface);
        let tool_rect = Rect::from_min_size(card_rect.min, Vec2::new(canvas_w, 52.0));
        place(ui, tool_rect, |ui| self.toolbar(ui, th, canvas_w < 1040.0));
        ui.painter().hline(card_rect.x_range(), tool_rect.bottom(), egui::Stroke::new(1.0, th.border));
        let canvas_rect = Rect::from_min_max(egui::pos2(card_rect.left() + 1.0, tool_rect.bottom() + 1.0), card_rect.max - Vec2::new(1.0, 1.0));
        let d = self.editor.diagram().clone();
        let events = place(ui, canvas_rect, |ui| self.canvas.ui(ui, th, &d, true));
        self.handle(ui, th, events);
        if self.panel_shown && !narrow {
            let panel_rect = Rect::from_min_size(egui::pos2(card_rect.right() + GAP, area.top()), Vec2::new(panel_w, area.height()));
            ui.painter().rect_filled(panel_rect, 20.0, th.surface);
            place(ui, panel_rect.shrink(16.0), |ui| self.panel_ui(ui, th));
        }
        if self.panel_shown && narrow {
            // narrow window: panel floats over the canvas's right side
            let rect = Rect::from_min_size(egui::pos2(self.canvas.rect.right() - panel_w.max(300.0).min(self.canvas.rect.width()), self.canvas.rect.top()),
                                           Vec2::new(panel_w.max(300.0).min(self.canvas.rect.width()), self.canvas.rect.height()));
            egui::Area::new(egui::Id::new("ligature-floating-panel")).fixed_pos(rect.min).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                egui::Frame::new().fill(th.surface).corner_radius(16).inner_margin(egui::Margin::same(14)).stroke(egui::Stroke::new(1.0, th.border))
                    .show(ui, |ui| {
                        ui.set_width(rect.width() - 28.0);
                        ui.set_height(rect.height() - 28.0);
                        if icon_anchor(ui, th, "x", &t("Close the properties panel")).clicked() {
                            self.panel_shown = false;
                        }
                        self.panel_ui(ui, th);
                    });
            });
        }
        self.context_menu(ui, th);
    }

    fn panel_ui(&mut self, ui: &mut Ui, th: &Tokens) {
        let selected = self.canvas.selected.clone();
        if let Some(req) = self.panel.ui(ui, th, &mut self.editor, &selected) {
            match req {
                Request::Delete => self.delete_selection(),
                Request::Duplicate => self.duplicate_selection(),
            }
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, th: &Tokens, icons_only: bool) {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let er = self.editor.kind() == DiagramKind::Er;
                let link_label = LINK_KINDS.iter().find(|(k, _)| *k == self.link_kind).map(|(_, s)| t(s)).unwrap_or_default();
                let tools: Vec<(Tool, &'static str, String, &str)> = [
                    (Tool::Select, "pointer", t("Select and move"), "V"),
                    (Tool::Entity, "entity", t("Entity"), "E"),
                    (Tool::Relationship, "relationship", t("Relationship"), "R"),
                    (Tool::Generalisation, "inherit", t("Generalisation"), "G"),
                    (Tool::Class, "class", t("Class"), "C"),
                    (Tool::Link, "arrow-up-right", link_label, "L"),
                ].into_iter().filter(|(tool, ..)| match tool {
                    Tool::Entity | Tool::Relationship | Tool::Generalisation => er,
                    Tool::Class | Tool::Link => !er,
                    Tool::Select => true,
                }).collect();
                for (tool, glyph, text, key) in tools {
                    let r = tool_chip(ui, th, glyph, if icons_only { "" } else { &text }, self.canvas.tool == tool).on_hover_text(format!("{text}  ({key})"));
                    if r.clicked() {
                        self.set_tool(tool);
                    }
                    if tool == Tool::Link {
                        f::context_menu(th, &r, |ui| {
                            for (kind, label) in LINK_KINDS {
                                if f::menu_item(ui, th, None, &t(label), false) {
                                    self.link_kind = kind;
                                    self.set_tool(Tool::Link);
                                }
                            }
                        });
                        let pick = icon_anchor(ui, th, "chevron-down", &t("Link"));
                        f::menu(th, &pick, |ui| {
                            for (kind, label) in LINK_KINDS {
                                if f::menu_item(ui, th, None, &t(label), false) {
                                    self.link_kind = kind;
                                    self.set_tool(Tool::Link);
                                }
                            }
                        });
                    }
                }
                ui.add_space(8.0);
                ui.label(w::text(self.tool_hint(), 13.0, th.muted, Weight::Regular));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_anchor(ui, th, "side-panel", &t("Show or hide the properties panel")).clicked() {
                        self.panel_shown = !self.panel_shown;
                    }
                    let align = icon_anchor(ui, th, "align", &t("Line up the selected items"));
                    let picked = self.canvas.selected_nodes();
                    f::menu(th, &align, |ui| {
                        let hint = match picked {
                            0 | 1 => t("Select two or more items first (Ctrl+click, or drag a box around them)"),
                            2 => t("2 items selected · spacing evenly needs 3"),
                            n => tf("{n} items selected", &[("n", &n.to_string())]),
                        };
                        ui.label(w::text(hint, 13.0, th.muted, Weight::Regular));
                        for (label, mode) in [(t("Align left edges"), "left"), (t("Centre horizontally"), "hcenter"), (t("Align right edges"), "right"),
                                              (t("Align tops"), "top"), (t("Centre vertically"), "vcenter"), (t("Align bottoms"), "bottom"),
                                              (t("Space evenly across"), "hspace"), (t("Space evenly down"), "vspace")] {
                            let need = if mode.ends_with("space") { 3 } else { 2 };
                            ui.add_enabled_ui(picked >= need, |ui| {
                                if f::menu_item(ui, th, None, &label, false) {
                                    let moves = self.canvas.aligned(mode);
                                    if !moves.is_empty() {
                                        self.editor.move_to(&moves);
                                    }
                                }
                            });
                        }
                    });
                    if icon_anchor(ui, th, "fit", &t("Fit the diagram (Ctrl+0)")).clicked() {
                        self.canvas.fit();
                    }
                    if icon_anchor(ui, th, "zoom-in", &t("Zoom in (Ctrl+=, or Ctrl+scroll)")).clicked() {
                        self.canvas.set_zoom(self.canvas.zoom * 1.2);
                    }
                    ui.label(w::text(format!("{}%", (self.canvas.zoom * 100.0).round()), 14.0, th.text, Weight::Medium));
                    if icon_anchor(ui, th, "zoom-out", &t("Zoom out (Ctrl+-)")).clicked() {
                        self.canvas.set_zoom(self.canvas.zoom / 1.2);
                    }
                });
            });
        });
    }

    fn handle(&mut self, ui: &mut Ui, th: &Tokens, events: Vec<Event>) {
        let _ = th;
        for e in events {
            match e {
                Event::Moved(moves) => self.editor.move_to(&moves),
                Event::Add(tool, x, y) => {
                    let id = if tool == Tool::Entity { self.editor.add_entity(x, y, &t("Entity")) } else { self.editor.add_class(x, y, &t("Class")) };
                    self.set_tool(Tool::Select);
                    self.edit(id);
                }
                Event::Connect(a, b) => {
                    let result = match self.canvas.tool {
                        Tool::Relationship => self.editor.add_relationship(&[a, b], &t("Relationship"), None),
                        Tool::Generalisation => self.editor.add_generalisation(&a, &b),
                        _ => self.editor.add_link(self.link_kind, &a, &b),
                    };
                    self.set_tool(Tool::Select);
                    match result {
                        Ok(id) => self.edit(id),
                        Err(e) => self.problem = Some(first_line(&e)),
                    }
                }
                Event::Edit(id) => self.edit(id),
                Event::PickedFirst | Event::ToolDone => {}
                Event::Menu(ids, x, y) => {
                    let at = ui.input(|i| i.pointer.hover_pos()).unwrap_or_default();
                    self.menu = Some((ids, x, y, at));
                }
            }
        }
    }

    fn edit(&mut self, id: String) {
        self.panel_shown = true;
        self.canvas.select_only(vec![id]);
        self.panel.focus_name = true;
    }

    fn context_menu(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some((ids, x, y, at)) = self.menu.clone() else { return };
        let mut close = false;
        let area = egui::Area::new(egui::Id::new("ligature-canvas-menu")).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(th.surface).corner_radius(14).inner_margin(egui::Margin::same(6)).stroke(egui::Stroke::new(1.0, th.border)).show(ui, |ui| {
                ui.set_min_width(220.0);
                if ids.is_empty() {
                    let (label, tool) = if self.editor.kind() == DiagramKind::Er { (t("Add an entity here"), Tool::Entity) } else { (t("Add a class here"), Tool::Class) };
                    if f::menu_item(ui, th, Some("add"), &label, false) {
                        self.handle(ui, th, vec![Event::Add(tool, x, y)]);
                        close = true;
                    }
                    if f::menu_item(ui, th, None, &t("Paste"), false) {
                        self.paste(Some((x, y)));
                        close = true;
                    }
                    if f::menu_item(ui, th, Some("fit"), &t("Fit the diagram"), false) {
                        self.canvas.fit();
                        close = true;
                    }
                } else {
                    for (label, act) in [(t("Copy"), 0), (t("Cut"), 1), (t("Duplicate"), 2), (t("Delete"), 3)] {
                        if f::menu_item(ui, th, None, &label, act == 3) {
                            match act {
                                0 => self.copy_selection(),
                                1 => {
                                    self.copy_selection();
                                    self.delete_selection();
                                }
                                2 => self.duplicate_selection(),
                                _ => self.delete_selection(),
                            }
                            close = true;
                        }
                    }
                }
            });
        });
        let clicked_out = ui.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && self.menu.as_ref().is_some_and(|m| m.3 != ui.input(|i| i.pointer.press_origin()).unwrap_or_default());
        if close || clicked_out || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.menu = None;
        }
    }

    fn delete_selection(&mut self) {
        let ids = self.canvas.selected.clone();
        if !ids.is_empty() {
            self.editor.delete(&ids);
            self.canvas.selected.clear();
        }
    }

    fn duplicate_selection(&mut self) {
        let ids = self.canvas.selected.clone();
        if !ids.is_empty() {
            let new = self.editor.duplicate(&ids, 30.0);
            if !new.is_empty() {
                self.canvas.select_only(new);
            }
        }
    }

    fn copy_selection(&mut self) {
        let ids = self.canvas.selected.clone();
        if ids.is_empty() {
            return;
        }
        if let Ok(data) = self.editor.copy(&ids) {
            self.items = Some(data);
        }
    }

    /// items copied here | in another diagram ; else the diagram inside a ligature picture on the clipboard
    fn paste(&mut self, at: Option<(f64, f64)>) {
        let data = match self.items.clone() {
            Some(d) => d,
            None => match self.clipboard.get_png() {
                Some(p) => p,
                None => return,
            },
        };
        match self.editor.paste(&data, at) {
            Ok(new) if !new.is_empty() => self.canvas.select_only(new),
            Ok(_) => {}
            Err(e) => self.problem = Some(first_line(&e)),
        }
    }

    // ---- sql ----

    fn sql_page(&mut self, ui: &mut Ui, th: &Tokens) {
        let er = self.editor.is_open() && self.editor.kind() == DiagramKind::Er;
        let schema = er.then(|| self.editor.schema(self.dialect));
        ui.horizontal(|ui| {
            ui.vertical(|ui| page_title(ui, th, &t("SQL"), &t("The tables your ER diagram becomes, ready to paste into a database.")));
        });
        let Some(schema) = schema else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(w::text(t("SQL comes from ER diagrams. Open or start an ER diagram to see its tables here."), 15.0, th.muted, Weight::Regular)));
            return;
        };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new(440.0, 48.0), |ui| {
                ui.set_width(440.0);
                let names = [t("Standard"), "MySQL".into(), "PostgreSQL".into(), "SQLite".into()];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let chosen = Dialect::ALL.iter().position(|d| *d == self.dialect).unwrap_or(0);
                if let Some(i) = w::segmented(ui, th, &refs, chosen) {
                    self.dialect = Dialect::ALL[i];
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Save as .sql…"), Kind::Tonal) {
                    self.save_sql(&schema.sql);
                }
                if f::inline_button(ui, th, &t("Copy"), Kind::Tonal) {
                    ui.ctx().copy_text(schema.sql.clone());
                }
                let more = icon_anchor(ui, th, "download", &t("Export the logical schema"));
                f::menu(th, &more, |ui| {
                    if f::menu_item(ui, th, None, &t("Copy the logical schema"), false) {
                        ui.ctx().copy_text(logical_text(&schema));
                    }
                    for (label, kind) in [(t("Logical schema as PDF…"), "pdf"), (t("Logical schema as web page…"), "html"), (t("Logical schema as text…"), "txt")] {
                        if f::menu_item(ui, th, None, &label, false) {
                            self.save_logical(&schema, kind);
                        }
                    }
                });
            });
        });
        ui.add_space(GAP);
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let left_w = (area.width() - GAP) * 0.4;
        let left = Rect::from_min_size(area.min, Vec2::new(left_w, area.height()));
        let right = Rect::from_min_max(egui::pos2(left.right() + GAP, area.top()), area.max);
        for r in [left, right] {
            ui.painter().rect_filled(r, 20.0, th.surface);
        }
        place(ui, left.shrink(16.0), |ui| {
            ui.label(w::text(t("Logical schema"), 18.0, th.text, Weight::SemiBold));
            egui::ScrollArea::vertical().id_salt("logical").auto_shrink([false, false]).max_height(left.height() - 150.0).show(ui, |ui| {
                logical_view(ui, th, &schema);
            });
            ui.label(w::text(t("Underlined: primary key. Italics with *: foreign key. ? may be empty."), 13.0, th.muted, Weight::Regular));
            for i in &schema.issues {
                ui.label(RichText::new(format!("• {}", tf(issue_text(i.kind), &[("subject", &i.subject)]))).color(th.danger));
            }
        });
        place(ui, right.shrink(16.0), |ui| {
            ui.label(w::text(t("CREATE TABLE statements"), 18.0, th.text, Weight::SemiBold));
            egui::ScrollArea::both().id_salt("sql").auto_shrink([false, false]).show(ui, |ui| {
                ui.label(highlight(&schema.sql, th));
            });
        });
    }

    fn save_sql(&mut self, text: &str) {
        let stem = { let t = &self.editor.diagram().title; if t.is_empty() { "schema".to_string() } else { t.clone() } };
        if let Some(path) = rfd::FileDialog::new().set_title(t("Save the SQL")).set_directory(self.folder()).set_file_name(format!("{stem}.sql"))
            .add_filter(t("SQL script"), &["sql"]).save_file() {
            let r = self.editor.export(&path.display().to_string(), text.as_bytes());
            self.run(r);
        }
    }

    fn save_logical(&mut self, schema: &SchemaRecord, kind: &str) {
        let stem = { let t = &self.editor.diagram().title; if t.is_empty() { "schema".to_string() } else { t.clone() } };
        let title = tf("Logical schema: {name}", &[("name", &stem)]);
        let (label, ext) = match kind {
            "pdf" => (t("PDF document"), "pdf"),
            "html" => (t("Web page"), "html"),
            _ => (t("Text"), "txt"),
        };
        let Some(path) = rfd::FileDialog::new().set_title(t("Save the logical schema")).set_directory(self.folder())
            .set_file_name(format!("{stem} - {}.{ext}", t("logical schema"))).add_filter(label, &[ext]).save_file() else { return };
        let data = match kind {
            "txt" => Ok(logical_text(schema).into_bytes()),
            "html" => Ok(logical_document(schema, &title).into_bytes()),
            _ => export::pdf(&logical_svg(schema, &title), &title),
        };
        match data {
            Ok(bytes) => {
                let r = self.editor.export(&path.display().to_string(), &bytes);
                self.run(r);
            }
            Err(e) => self.problem = Some(e),
        }
    }

    // ---- settings ----

    fn settings_page(&mut self, ui: &mut Ui, th: &Tokens) {
        page_title(ui, th, &t("Settings"), &format!("Ligature {VERSION}"));
        ui.add_space(GAP);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(760.0);
            w::settings_card(ui, th, Some(&t("Appearance")), |ui| {
                let modes = ["system", "light", "dark"];
                let current = self.settings.get("ui.theme").unwrap_or_else(|| "system".into());
                let names = [t("System"), t("Light"), t("Dark")];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                ui.label(w::text(t("Exported pictures are always drawn on white."), 13.0, th.muted, Weight::Regular));
                if let Some(i) = w::segmented(ui, th, &refs, modes.iter().position(|m| *m == current).unwrap_or(0)) {
                    self.settings.set("ui.theme", Some(modes[i]));
                }
                let contrast = self.settings.get("ui.contrast").as_deref() == Some("1");
                if w::switch_row(ui, th, &t("High contrast (black and white, thick lines)"), contrast) {
                    self.settings.set("ui.contrast", Some(if contrast { "0" } else { "1" }));
                }
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Interface language")), |ui| {
                let codes = ["", "en", "it", "ru"];
                let names = [t("System default"), "English".into(), "Italiano".into(), "Русский".into()];
                let current = self.settings.get("ui.language").unwrap_or_default();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, codes.iter().position(|c| *c == current).unwrap_or(0)) {
                    self.settings.set("ui.language", Some(codes[i]));
                    let lang = quezka_kit::i18n::Lang::from_code(codes[i]).unwrap_or_else(|| quezka_kit::i18n::init("LIGATURE_LANG", ""));
                    quezka_kit::i18n::set_language(lang);
                }
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Interface size")), |ui| {
                let sizes = ["auto", "80", "90", "100", "115", "130", "150", "175", "200"];
                let current = self.settings.get("ui.scale").unwrap_or_else(|| "auto".into());
                ui.horizontal_wrapped(|ui| {
                    for s in sizes {
                        let label = if s == "auto" { t("Automatic") } else { format!("{s}%") };
                        if w::filter_chip(ui, th, &label, current == s) {
                            self.settings.set("ui.scale", Some(s));
                        }
                    }
                });
            });
        });
    }

    // ---- dialogs + keys ----

    fn dialogs(&mut self, ctx: &egui::Context, th: &Tokens) {
        if let Some(text) = self.problem.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("ligature-problem"), "Ligature", |ui| {
                ui.label(w::text(&text, 15.0, th.text, Weight::Regular));
                if f::dialog_buttons(ui, th, &[(&t("OK"), Kind::Filled)]).is_some() {
                    self.problem = None;
                }
            });
            if out.dismissed {
                self.problem = None;
            }
        }
        if let Some(after) = self.asking.clone() {
            let mut answer = None;
            let out = f::dialog(ctx, th, egui::Id::new("ligature-unsaved"), &t("Unsaved changes"), |ui| {
                ui.label(w::text(t("Save the changes to this diagram first?"), 15.0, th.text, Weight::Regular));
                answer = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Don't save"), Kind::Text), (&t("Save"), Kind::Filled)]);
            });
            if out.dismissed {
                answer = Some(0);
            }
            match answer {
                Some(1) => {
                    self.asking = None;
                    self.act(after);
                }
                Some(2) => {
                    self.asking = None;
                    if self.save(ctx, th) {
                        self.act(after);
                    }
                }
                Some(_) => self.asking = None,
                None => {}
            }
        }
        if self.shortcuts {
            let rows = [("Ctrl+1 / 2 / 3", format!("{} / {} / {}", t("Home"), t("Diagram"), t("SQL"))),
                        ("Ctrl+N / Ctrl+Shift+N", t("New ER / UML diagram")),
                        ("Ctrl+O, Ctrl+S, Ctrl+Shift+S", t("Open, save, save as")),
                        ("V, E, R, G, C, L", t("Tools: select, entity, relationship, generalisation, class, link")),
                        ("Ctrl+C / Ctrl+X / Ctrl+V", t("Copy, cut, paste (also into another diagram)")),
                        ("↑ ↓ ← →", t("Move the selection (with Shift, further)")),
                        ("Double-click", t("Add an entity or class, or edit the one clicked")),
                        ("Delete", t("Delete the selection")), ("Ctrl+D", t("Duplicate")),
                        ("Ctrl+Z / Ctrl+Shift+Z", t("Undo / redo")), ("Esc", t("Cancel the tool")),
                        ("Space + drag", t("Move around")), ("Ctrl+scroll, Ctrl+= / Ctrl+-", t("Zoom")), ("Ctrl+0", t("Fit the diagram")),
                        ("Ctrl+E, Ctrl+P", t("Export as PNG, PDF")), ("Ctrl+Shift+C", t("Copy as picture (paste it into notes)"))];
            let out = f::dialog(ctx, th, egui::Id::new("ligature-keys"), &t("Keyboard shortcuts"), |ui| {
                egui::Grid::new("keys").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
                    for (k, v) in &rows {
                        ui.label(w::text(*k, 14.0, th.text, Weight::Bold));
                        ui.label(w::text(v, 14.0, th.text, Weight::Regular));
                        ui.end_row();
                    }
                });
                if f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some() {
                    self.shortcuts = false;
                }
            });
            if out.dismissed {
                self.shortcuts = false;
            }
        }
        if self.about {
            let out = f::dialog(ctx, th, egui::Id::new("ligature-about"), &t("About Ligature"), |ui| {
                ui.label(w::text(format!("Ligature {VERSION}"), 20.0, th.text, Weight::Bold));
                ui.label(w::text(t("ER and UML class diagrams for school, with the SQL they make."), 15.0, th.text, Weight::Regular));
                ui.hyperlink(HOMEPAGE);
                ui.label(w::text(t("Free software under the GNU General Public License, version 3 or later."), 13.0, th.muted, Weight::Regular));
                if f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Filled)]).is_some() {
                    self.about = false;
                }
            });
            if out.dismissed {
                self.about = false;
            }
        }
    }

    fn drops(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.first() {
            self.ask(After::Open(Some(p.display().to_string())));
        }
    }

    fn keys(&mut self, ui: &mut Ui, th: &Tokens) {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx().clone();
        let cmd = Modifiers::COMMAND;
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(shift, Key::N) {
            self.ask(After::New(DiagramKind::Uml));
        } else if pressed(cmd, Key::N) {
            self.ask(After::New(DiagramKind::Er));
        }
        if pressed(cmd, Key::O) {
            self.ask(After::Open(None));
        }
        if pressed(shift, Key::S) {
            self.save_as(&ctx, th);
        } else if pressed(cmd, Key::S) {
            self.save(&ctx, th);
        }
        if pressed(shift, Key::C) {
            self.export(&ctx, th, "copy");
        }
        if pressed(cmd, Key::E) {
            self.export(&ctx, th, "png");
        }
        if pressed(cmd, Key::P) {
            self.export(&ctx, th, "pdf");
        }
        if pressed(cmd, Key::Q) {
            self.ask(After::Quit);
        }
        if pressed(cmd, Key::Comma) {
            self.page = Page::Settings;
        }
        for (k, page) in [(Key::Num1, Page::Home), (Key::Num2, Page::Diagram), (Key::Num3, Page::Sql)] {
            if pressed(cmd, k) && (page == Page::Home || self.editor.is_open()) {
                self.page = page;
            }
        }
        let typing = ctx.egui_wants_keyboard_input();
        if self.page != Page::Diagram || !self.editor.is_open() {
            return;
        }
        if !typing {
            if pressed(shift, Key::Z) || pressed(cmd, Key::Y) {
                self.editor.redo();
            } else if pressed(cmd, Key::Z) {
                self.editor.undo();
            }
        }
        if pressed(cmd, Key::Equals) || pressed(cmd, Key::Plus) {
            self.canvas.set_zoom(self.canvas.zoom * 1.2);
        }
        if pressed(cmd, Key::Minus) {
            self.canvas.set_zoom(self.canvas.zoom / 1.2);
        }
        if pressed(cmd, Key::Num0) {
            self.canvas.fit();
        }
        if typing {
            return;
        }
        // copy/cut/paste arrive as events, not keys
        let (copy, cut, paste) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, egui::Event::Copy)),
                                                 i.events.iter().any(|e| matches!(e, egui::Event::Cut)),
                                                 i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
        if copy {
            self.copy_selection();
        }
        if cut {
            self.copy_selection();
            self.delete_selection();
        }
        if paste {
            let at = self.canvas.pointer_scene(ui).map(|q| (q.x as f64, q.y as f64));
            self.paste(at);
        }
        if pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace) {
            self.delete_selection();
        }
        if pressed(cmd, Key::D) {
            self.duplicate_selection();
        }
        if pressed(cmd, Key::A) {
            self.canvas.select_only(self.canvas.all_ids());
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.canvas.cancel();
        }
        let er = self.editor.kind() == DiagramKind::Er;
        for (k, tool) in [(Key::V, Tool::Select), (Key::E, Tool::Entity), (Key::R, Tool::Relationship), (Key::G, Tool::Generalisation),
                          (Key::C, Tool::Class), (Key::L, Tool::Link)] {
            let fits = match tool {
                Tool::Entity | Tool::Relationship | Tool::Generalisation => er,
                Tool::Class | Tool::Link => !er,
                Tool::Select => true,
            };
            if fits && pressed(Modifiers::NONE, k) {
                self.set_tool(tool);
            }
        }
        for (k, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
            for (m, step) in [(Modifiers::NONE, 10.0), (Modifiers::SHIFT, 50.0)] {
                if pressed(m, k) {
                    let ids = self.canvas.selected.clone();
                    self.editor.nudge(&ids, dx * step, dy * step);
                }
            }
        }
    }

    /// window X: ask about unsaved changes first
    pub fn close_requested(&mut self) -> bool {
        if self.quit_now || !(self.editor.is_open() && self.editor.dirty()) {
            return true;
        }
        self.asking = Some(After::Quit);
        false
    }
}

// ---- small pieces ----

/// card with its rows top-down (kit card keeps the parent's layout)
fn card(ui: &mut Ui, th: &Tokens, add: impl FnOnce(&mut Ui)) {
    w::card(ui, th, |ui| {
        ui.vertical(add);
    });
}

fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), add).inner
}

fn page_title(ui: &mut Ui, th: &Tokens, title: &str, subtitle: &str) {
    ui.label(w::text(title, 26.0, th.text, Weight::Bold));
    if !subtitle.is_empty() {
        ui.label(w::text(subtitle, 15.0, th.muted, Weight::Medium));
    }
}

/// round icon button that can anchor a menu
fn icon_anchor(ui: &mut Ui, th: &Tokens, glyph: &'static str, tip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
    let enabled = ui.is_enabled();
    if response.hovered() && enabled {
        ui.painter().circle_filled(rect.center(), 19.0, th.hover);
    }
    let ink = if enabled { th.muted } else { th.muted.gamma_multiply(0.4) };
    quezka_kit::icons::icon(&ui.painter_at(rect), Rect::from_center_size(rect.center(), Vec2::splat(22.0)), glyph, false, ink);
    response.on_hover_text(tip)
}

fn tool_chip(ui: &mut Ui, th: &Tokens, glyph: &'static str, text: &str, chosen: bool) -> Response {
    let font = FontId::new(14.0, Weight::Medium.family());
    let ink = if chosen { th.on_accent_soft } else { th.muted };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, ink);
    let width = 40.0 + if text.is_empty() { 0.0 } else { galley.size().x + 8.0 };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click());
    let painter = ui.painter_at(rect);
    if chosen {
        painter.rect_filled(rect, 18.0, th.accent_soft);
    } else if response.hovered() {
        painter.rect_filled(rect, 18.0, th.hover);
    }
    quezka_kit::icons::icon(&painter, Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(20.0)), glyph, chosen, ink);
    if !text.is_empty() {
        painter.galley(egui::pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    response
}

fn start_tile(ui: &mut Ui, th: &Tokens, glyph: &'static str, text: &str, detail: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(230.0, 120.0), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 16.0, if response.hovered() { th.accent_soft } else { th.raised });
    painter.rect_stroke(rect, 16.0, egui::Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
    quezka_kit::icons::icon(&painter, Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 32.0), Vec2::splat(30.0)), glyph, false, th.accent);
    let title = painter.layout(text.to_string(), FontId::new(16.0, Weight::SemiBold.family()), th.text, rect.width() - 20.0);
    let sub = painter.layout(detail.to_string(), FontId::new(13.0, Weight::Regular.family()), th.muted, rect.width() - 20.0);
    let top = rect.top() + 56.0;
    let th_ = title.size().y;
    painter.galley(egui::pos2(rect.center().x - title.size().x / 2.0, top), title, th.text);
    painter.galley(egui::pos2(rect.center().x - sub.size().x / 2.0, top + th_ + 2.0), sub, th.muted);
    response.clicked()
}

pub fn issue_text(kind: IssueKind) -> &'static str {
    match kind {
        IssueKind::NoKey => "“{subject}” has no key, so an “id” column was added. Mark its identifier with the key icon.",
        IssueKind::WeakWithoutOwner => "“{subject}” is weak but no relationship identifies it: give it a (1,1) relationship to its owner.",
        IssueKind::KeyCycle => "“{subject}” is identified through a circle of weak entities.",
        IssueKind::TooFewParticipants => "“{subject}” joins fewer than two entities, so it was left out.",
        IssueKind::DuplicateTable => "Two tables are called “{subject}”; one was renamed.",
        IssueKind::DuplicateColumn => "“{subject}” appears twice; the second was left out.",
        IssueKind::ChildrenNeedTotal => "“{subject}”'s generalisation is partial, so it can't be merged into its children: it keeps separate tables.",
        IssueKind::ChildrenNeedNoRelationships => "“{subject}” takes part in relationships, so its generalisation can't be merged into its children: it keeps separate tables.",
    }
}

const KEYWORDS: [&str; 10] = ["CREATE TABLE", "PRIMARY KEY", "FOREIGN KEY", "REFERENCES", "NOT NULL", "UNIQUE", "ALTER TABLE", "ADD", "ENGINE", "PRAGMA"];

/// sql with keywords in accent bold, monospace
fn highlight(sql: &str, th: &Tokens) -> LayoutJob {
    let mono = FontId::monospace(14.0);
    let plain = TextFormat { font_id: mono.clone(), color: th.text, ..Default::default() };
    let key = TextFormat { font_id: mono, color: th.accent, ..Default::default() };
    let mut job = LayoutJob::default();
    let mut rest = sql;
    'outer: while !rest.is_empty() {
        for k in KEYWORDS {
            if rest.starts_with(k) && !rest[k.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                job.append(k, 0.0, key.clone());
                rest = &rest[k.len()..];
                continue 'outer;
            }
        }
        let next = rest.char_indices().skip(1).find(|(i, _)| KEYWORDS.iter().any(|k| rest[*i..].starts_with(k))
            && !rest[..*i].ends_with(|c: char| c.is_alphanumeric() || c == '_')).map(|(i, _)| i).unwrap_or(rest.len());
        job.append(&rest[..next], 0.0, plain.clone());
        rest = &rest[next..];
    }
    job
}

/// Studente(<u>matricola</u>, nome, <i>id_classe*</i>)
fn logical_view(ui: &mut Ui, th: &Tokens, schema: &SchemaRecord) {
    if schema.tables.is_empty() {
        ui.label(w::text(t("No entities yet."), 14.0, th.muted, Weight::Regular));
        return;
    }
    let font = FontId::new(15.0, Weight::Regular.family());
    for table in &schema.tables {
        let mut job = LayoutJob::default();
        job.wrap.max_width = ui.available_width();
        job.append(&table.name, 0.0, TextFormat { font_id: FontId::new(15.0, Weight::Bold.family()), color: th.text, ..Default::default() });
        job.append("(", 0.0, TextFormat { font_id: font.clone(), color: th.text, ..Default::default() });
        for (i, c) in table.columns.iter().enumerate() {
            if i > 0 {
                job.append(", ", 0.0, TextFormat { font_id: font.clone(), color: th.text, ..Default::default() });
            }
            let name = if c.foreign { format!("{}*", c.name) } else { c.name.clone() };
            job.append(&name, 0.0, TextFormat { font_id: font.clone(), color: th.text, italics: c.foreign,
                                                underline: if c.primary { egui::Stroke::new(1.0, th.text) } else { egui::Stroke::NONE }, ..Default::default() });
            if c.nullable {
                job.append("?", 0.0, TextFormat { font_id: font.clone(), color: th.text, ..Default::default() });
            }
        }
        job.append(")", 0.0, TextFormat { font_id: font.clone(), color: th.text, ..Default::default() });
        ui.label(job);
        ui.add_space(4.0);
    }
    let refs: Vec<String> = schema.tables.iter().flat_map(|t| t.foreign_keys.iter().map(move |r| {
        format!("{}.{} → {}.{}", t.name, r.columns.join(", "), r.table, r.references.join(", "))
    })).collect();
    if !refs.is_empty() {
        ui.add_space(10.0);
        for r in refs {
            ui.label(w::text(r, 13.0, th.muted, Weight::Regular));
        }
    }
}

/// plain: primary key in _underscores_, fk with *, ? = may be empty (= python `logical_text`)
pub fn logical_text(schema: &SchemaRecord) -> String {
    let mut lines = vec![];
    for table in &schema.tables {
        let columns: Vec<String> = table.columns.iter().map(|c| {
            let mut name = format!("{}{}", c.name, if c.foreign { "*" } else { "" });
            if c.primary {
                name = format!("_{name}_");
            }
            format!("{name}{}", if c.nullable { "?" } else { "" })
        }).collect();
        lines.push(format!("{}({})", table.name, columns.join(", ")));
    }
    let refs: Vec<String> = schema.tables.iter().flat_map(|t| t.foreign_keys.iter().map(move |r| {
        format!("{}.{} -> {}.{}", t.name, r.columns.join(", "), r.table, r.references.join(", "))
    })).collect();
    if !refs.is_empty() {
        lines.push(String::new());
        lines.extend(refs);
    }
    lines.join("\n") + "\n"
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}

fn logical_html(schema: &SchemaRecord) -> String {
    if schema.tables.is_empty() {
        return format!("<p style='color:#888888'>{}</p>", html_escape(&t("No entities yet.")));
    }
    let mut lines = vec![];
    for table in &schema.tables {
        let columns: Vec<String> = table.columns.iter().map(|c| {
            let mut name = html_escape(&c.name);
            if c.foreign {
                name = format!("<i>{name}*</i>");
            }
            if c.primary {
                name = format!("<u>{name}</u>");
            }
            if c.nullable {
                name.push('?');
            }
            name
        }).collect();
        lines.push(format!("<p style='margin:0 0 8px 0'><b>{}</b>({})</p>", html_escape(&table.name), columns.join(", ")));
    }
    let refs: Vec<String> = schema.tables.iter().flat_map(|t| t.foreign_keys.iter().map(move |r| {
        format!("{}.{} → {}.{}", html_escape(&t.name), html_escape(&r.columns.join(", ")), html_escape(&r.table), html_escape(&r.references.join(", ")))
    })).collect();
    if !refs.is_empty() {
        lines.push(format!("<p style='color:#555555;margin-top:14px'>{}</p>", refs.join("<br>")));
    }
    lines.join("")
}

/// whole page for .html (black on white)
pub fn logical_document(schema: &SchemaRecord, title: &str) -> String {
    let key = t("Underlined: primary key. Italics with *: foreign key. ? may be empty.");
    format!("<html><head><meta charset='utf-8'><title>{t}</title></head><body style='font-family: sans-serif; font-size: 13pt'><h2>{t}</h2>{body}\
             <p style='color:#555; font-size: 10pt'>{k}</p></body></html>", t = html_escape(title), body = logical_html(schema), k = html_escape(&key))
}

/// logical schema as svg (for the pdf): title, one line per table, references
fn logical_svg(schema: &SchemaRecord, title: &str) -> String {
    let esc = html_escape;
    let mut y = 40.0;
    let mut body = format!("<text x='24' y='{y}' font-size='22' font-weight='bold'>{}</text>\n", esc(title));
    y += 40.0;
    for table in &schema.tables {
        let mut spans = format!("<tspan font-weight='bold'>{}</tspan>(", esc(&table.name));
        for (i, c) in table.columns.iter().enumerate() {
            if i > 0 {
                spans.push_str(", ");
            }
            let name = if c.foreign { format!("{}*", c.name) } else { c.name.clone() };
            let deco = if c.primary { " text-decoration='underline'" } else { "" };
            spans.push_str(&format!("<tspan{deco}>{}</tspan>{}", esc(&name), if c.nullable { "?" } else { "" }));
        }
        spans.push(')');
        body.push_str(&format!("<text x='24' y='{y}' font-size='15'>{spans}</text>\n"));
        y += 26.0;
    }
    y += 14.0;
    for t_ in &schema.tables {
        for r in &t_.foreign_keys {
            body.push_str(&format!("<text x='24' y='{y}' font-size='13' fill='#555555'>{}.{} → {}.{}</text>\n", esc(&t_.name), esc(&r.columns.join(", ")),
                                   esc(&r.table), esc(&r.references.join(", "))));
            y += 20.0;
        }
    }
    y += 14.0;
    body.push_str(&format!("<text x='24' y='{y}' font-size='12' fill='#555555'>{}</text>\n",
                           esc(&t("Underlined: primary key. Italics with *: foreign key. ? may be empty."))));
    let width = 760.0;
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{h}' viewBox='0 0 {width} {h}' font-family='Manrope'>\
             <rect width='100%' height='100%' fill='#ffffff'/>{body}</svg>", h = y + 30.0)
}

#[allow(dead_code)]
fn faint(c: Color32) -> Color32 {
    c.gamma_multiply(0.6)
}
