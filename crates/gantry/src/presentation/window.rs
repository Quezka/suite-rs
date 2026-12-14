//! main window: home | plan | resources | project | settings (= python `main_window.py` + `views/*` + `dialogs.py`)

use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, NaiveDate};
use egui::{Pos2, Rect, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::chart::{self, Bar, Drag, Palette, Timeline, Where, HEADER, ROW};
use super::export;
use super::i18n::{day_text, plural, t, tf};
use super::painter::{paint, EguiMeasure, View};
use super::shapes::{p, r, Rgba, P};
use crate::application::editor::Editor;
use crate::application::inputs::{AssignInput, DepInput, DepKind, ProjectInfo, ResourceInput, TaskInput};
use crate::application::ports::KeyValueStore;
use crate::application::records::{ProjectRecord, TaskRecord};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/Quezka/gantry";
const GAP: f32 = 10.0;
const RECENT: usize = 12;
pub const SCHOOL_BLUE: egui::Color32 = egui::Color32::from_rgb(0x00, 0x66, 0xff);
const COLORS: [&str; 9] = ["", "#5b5bd6", "#3e63dd", "#30a46c", "#f5a524", "#e5484d", "#d6409f", "#8e4ec6", "#6b7280"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Plan,
    Resources,
    Project,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
enum After {
    New,
    Open(Option<String>),
    Sample,
    Quit,
}

/// task dialog fields
struct TaskForm {
    id: Option<i64>,
    input: TaskInput,
    summary: bool,
    error: String,
    add_dep: Option<i64>,
}

struct PersonForm {
    id: Option<i64>,
    input: ResourceInput,
    rate: String,
}

pub struct GantryWindow {
    pub editor: Editor,
    settings: Box<dyn KeyValueStore>,
    pub page: Page,
    selected: Vec<i64>,
    pub ppd: f32,
    scroll: Vec2,
    critical_on: bool,
    quick: String,
    drag: Option<(Drag, Where, P)>,
    link_to: Option<P>,
    hover: Option<i64>,
    form: Option<TaskForm>,
    person: Option<PersonForm>,
    asking: Option<After>,
    problem: Option<String>,
    pub quit_now: bool,
    pub jump_today: bool,
    role_name: String,
    holiday: NaiveDate,
    vacation: (Option<i64>, NaiveDate, NaiveDate),
}

fn rgba(c: egui::Color32) -> Rgba {
    [c.r(), c.g(), c.b(), 255]
}

fn palette(th: &Tokens) -> Palette {
    Palette { surface: rgba(th.surface), raised: rgba(th.raised), border: rgba(th.border), text: rgba(th.text), muted: rgba(th.muted),
              faint: rgba(th.muted.gamma_multiply(0.7)), accent: rgba(th.accent), danger: rgba(th.danger), dark: th.dark }
}

impl GantryWindow {
    pub fn new(editor: Editor, settings: Box<dyn KeyValueStore>) -> Self {
        let today = editor.today();
        GantryWindow { editor, settings, page: Page::Home, selected: vec![], ppd: 16.0, scroll: Vec2::ZERO, critical_on: false, quick: String::new(),
                       drag: None, link_to: None, hover: None, form: None, person: None, asking: None, problem: None, quit_now: false,
                       jump_today: true, role_name: String::new(), holiday: today, vacation: (None, today, today) }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.settings.get(key)
    }

    fn run(&mut self, r: crate::application::errors::AppResult) -> bool {
        match r {
            Ok(()) => true,
            Err(e) => {
                self.problem = Some(t(e.message()));
                false
            }
        }
    }

    // ---- documents ----

    fn ask(&mut self, after: After) {
        if self.editor.is_open() && self.editor.dirty() {
            self.asking = Some(after);
        } else {
            self.act(after);
        }
    }

    fn act(&mut self, after: After) {
        match after {
            After::New => {
                self.editor.new_project("");
                self.after_open();
                self.page = Page::Plan;
            }
            After::Open(path) => self.open_file(path),
            After::Sample => {
                let r = crate::demo::website(&mut self.editor);
                if self.run(r) {
                    self.after_open();
                    self.page = Page::Plan;
                }
            }
            After::Quit => self.quit_now = true,
        }
    }

    fn after_open(&mut self) {
        self.selected.clear();
        self.scroll = Vec2::ZERO;
        self.jump_today = true;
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

    pub fn open_file(&mut self, path: Option<String>) {
        let path = match path {
            Some(p) => p,
            None => match rfd::FileDialog::new().set_title(t("Open a project")).set_directory(self.folder())
                .add_filter(t("GanttProject files"), &["gan"]).add_filter(t("All files"), &["*"]).pick_file() {
                Some(p) => p.display().to_string(),
                None => return,
            },
        };
        let r = self.editor.open(&path);
        if self.run(r) {
            self.remember(&path);
            self.after_open();
            self.page = Page::Plan;
        }
    }

    pub fn save(&mut self) -> bool {
        if !self.editor.is_open() {
            return false;
        }
        match self.editor.path().map(String::from) {
            Some(p) => {
                let r = self.editor.save(Some(&p));
                self.run(r)
            }
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) -> bool {
        let name = { let n = self.editor.project().name; if n.is_empty() { t("Untitled project") } else { n } };
        let Some(path) = rfd::FileDialog::new().set_title(t("Save the project")).set_directory(self.folder()).set_file_name(format!("{name}.gan"))
            .add_filter(t("GanttProject file"), &["gan"]).save_file() else { return false };
        let path = if path.extension().is_none() { path.with_extension("gan") } else { path };
        let p = path.display().to_string();
        let r = self.editor.save(Some(&p));
        if self.run(r) {
            self.remember(&p);
            return true;
        }
        false
    }

    fn export(&mut self, ctx: &egui::Context, th: &Tokens, kind: &str) {
        let record = self.editor.project();
        let stem = if record.name.is_empty() { t("Untitled project") } else { record.name.clone() };
        let (label, ext) = match kind {
            "png" => (t("PNG picture"), "png"),
            "svg" => (t("SVG picture"), "svg"),
            "pdf" => (t("PDF document"), "pdf"),
            _ => (t("CSV table"), "csv"),
        };
        let Some(path) = rfd::FileDialog::new().set_title(t("Export")).set_directory(self.folder()).set_file_name(format!("{stem}.{ext}"))
            .add_filter(label, &[ext]).save_file() else { return };
        let path = if path.extension().is_none() { path.with_extension(ext) } else { path };
        let data = if ext == "csv" {
            Ok(self.editor.csv().into_bytes())
        } else {
            let svg = self.picture_svg(ctx, th, &record);
            match ext {
                "svg" => Ok(svg.into_bytes()),
                "png" => export::png(&svg, 2.0),
                _ => export::pdf(&svg, &stem),
            }
        };
        match data {
            Ok(bytes) => {
                let r = self.editor.export(&path.display().to_string(), &bytes);
                self.run(r);
            }
            Err(e) => self.problem = Some(e),
        }
    }

    /// table names + chart of the whole project on white (light colours)
    fn picture_svg(&self, ctx: &egui::Context, th: &Tokens, record: &ProjectRecord) -> String {
        let _ = th;
        let light = quezka_kit::theme::tokens(false, false);
        let mut pal = palette(&light);
        pal.surface = [255, 255, 255, 255];
        let m = EguiMeasure(ctx);
        let rows = chart::visible_rows(record);
        let today = self.editor.today();
        let tl = chart::timeline_for(record, self.ppd, today, 30);
        let first = record.start.map_or(0.0, |s| tl.x(s) - 2.0 * self.ppd.max(8.0));
        let last = record.finish.map_or(tl.width(), |f| tl.x(f) + 14.0 * self.ppd.max(8.0) + 160.0);
        let names_w = 260.0;
        let height = rows.len() as f32 * ROW;
        let view = r(first, 0.0, last - first, height);
        let mut shapes = vec![];
        // names column left of the chart
        for (i, row) in rows.iter().enumerate() {
            shapes.push(super::shapes::Shape::Text { rect: r(first - names_w + 10.0 + row.depth as f32 * 14.0, i as f32 * ROW, names_w - 20.0, ROW),
                                                     text: row.name.clone(), font: super::shapes::px(12.0, row.summary), color: pal.text,
                                                     align: super::shapes::Align::Left, underline: false });
        }
        for s in chart::header(&tl, r(first, -HEADER, last - first, HEADER), first, &pal, today, &m, &record.off_weekdays) {
            shapes.push(s);
        }
        shapes.extend(chart::body(record, &rows, &tl, &pal, today, self.critical_on, &[], view, true, None, None, &m));
        let title = if record.name.is_empty() { "Gantry".to_string() } else { record.name.clone() };
        export::svg(&shapes, r(first - names_w, -HEADER - 10.0, last - first + names_w + 10.0, height + HEADER + 20.0), pal.surface, &title)
    }

    // ---- frame ----

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        self.keys(ui, th);
        let dropped: Vec<PathBuf> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(p) = dropped.first() {
            self.ask(After::Open(Some(p.display().to_string())));
        }
        if !self.editor.is_open() && matches!(self.page, Page::Plan | Page::Resources | Page::Project) {
            self.page = Page::Home;
        }
        let title = if self.editor.is_open() {
            let n = self.editor.project().name;
            format!("{}{} — Gantry", if self.editor.dirty() { "• " } else { "" }, if n.is_empty() { t("Untitled project") } else { n })
        } else {
            "Gantry".into()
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
                    Page::Plan => self.plan(ui, th),
                    Page::Resources => self.resources(ui, th),
                    Page::Project => self.project_page(ui, th),
                    Page::Settings => self.settings_page(ui, th),
                });
            });
        });
        self.dialogs(ui.ctx(), th);
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens, labels: bool) {
        if labels {
            ui.label(w::text("Gantry", 26.0, th.text, Weight::Bold));
            ui.label(w::text("I.T.S. \"E. Alessandrini\"", 14.0, th.muted, Weight::Medium));
            ui.add_space(GAP);
        }
        let open = self.editor.is_open();
        for (page, glyph, name) in [(Page::Home, "home", t("Home")), (Page::Plan, "calendar", t("Plan")), (Page::Resources, "briefcase", t("Resources")),
                                    (Page::Project, "file-text", t("Project"))] {
            // no project -> hide pages (= folio) <- faint disabled items read as broken
            if !open && page != Page::Home {
                continue;
            }
            ui.add_enabled_ui(page == Page::Home || open, |ui| {
                let tapped = if labels { w::sidebar_item(ui, th, glyph, &name, self.page == page) } else { w::nav_item(ui, th, glyph, &name, self.page == page) };
                if tapped && (page == Page::Home || open) {
                    self.page = page;
                }
            });
        }
        ui.add_space(GAP * 2.0);
        let tapped = if labels { w::sidebar_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) }
                     else { w::nav_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) };
        if tapped {
            self.page = Page::Settings;
        }
        let more = w::more_anchor(ui, th, &t("More"));
        let ctx = ui.ctx().clone();
        f::menu(th, &more, |ui| {
            for (label, act) in [(t("New project"), 0), (t("Open…"), 1), (t("Save"), 2), (t("Save as…"), 3), (t("Export as PNG…"), 4), (t("Export as SVG…"), 5),
                                 (t("Export as PDF…"), 6), (t("Export as CSV…"), 7), (t("About Gantry"), 8), (t("Quit Gantry"), 9)] {
                if f::menu_item(ui, th, None, &label, false) {
                    match act {
                        0 => self.ask(After::New),
                        1 => self.ask(After::Open(None)),
                        2 => {
                            self.save();
                        }
                        3 => {
                            self.save_as();
                        }
                        4 => self.export(&ctx, th, "png"),
                        5 => self.export(&ctx, th, "svg"),
                        6 => self.export(&ctx, th, "pdf"),
                        7 => self.export(&ctx, th, "csv"),
                        8 => self.problem = Some(format!("Gantry {VERSION}\n{}\n{HOMEPAGE}", t("Plan projects as Gantt charts. Opens and saves GanttProject files."))),
                        _ => self.ask(After::Quit),
                    }
                }
            }
        });
    }

    fn home(&mut self, ui: &mut Ui, th: &Tokens) {
        title(ui, th, "Gantry", &t("Plan projects as Gantt charts. Opens and saves GanttProject files."));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, th, |ui| {
                ui.label(w::text(t("Start"), 18.0, th.text, Weight::SemiBold));
                ui.horizontal_wrapped(|ui| {
                    if tile(ui, th, "add", &t("New project"), &t("Tasks, dependencies, people")) {
                        self.ask(After::New);
                    }
                    if tile(ui, th, "folder", &t("Open…"), &t("A GanttProject .gan file")) {
                        self.ask(After::Open(None));
                    }
                    if tile(ui, th, "school", &t("Class website project"), &t("Or look around a sample first:").trim_end_matches(':').to_string().as_str()) {
                        self.ask(After::Sample);
                    }
                });
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Recent"), 18.0, th.text, Weight::SemiBold));
                let recent = self.recent();
                if recent.is_empty() && w::empty_state(ui, th, "history", &t("Projects you open or save show up here."), Some(&t("Open…"))) {
                    self.ask(After::Open(None));
                }
                for path in recent {
                    let pp = Path::new(&path);
                    let name = pp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let dir = pp.parent().map(|d| d.display().to_string()).unwrap_or_default();
                    if w::list_row(ui, th, "file-text", &name, &dir, true) {
                        self.ask(After::Open(Some(path.clone())));
                    }
                }
            });
        });
    }

    // ---- plan ----

    fn plan(&mut self, ui: &mut Ui, th: &Tokens) {
        let record = self.editor.project();
        let name = if record.name.is_empty() { t("Untitled project") } else { record.name.clone() };
        let sub = match (record.start, record.finish) {
            (Some(s), Some(e)) => format!("{} → {} · {} · {}%", day_text(s), day_text(e), plural(record.tasks.len(), "task", None), record.complete),
            _ => t("Nothing planned yet"),
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| title(ui, th, &name, &sub));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Save"), Kind::Filled) {
                    self.save();
                }
                ui.add_enabled_ui(self.editor.can_redo(), |ui| {
                    if icon_button(ui, th, "redo", &t("Undo / redo")).clicked() {
                        self.editor.redo();
                    }
                });
                ui.add_enabled_ui(self.editor.can_undo(), |ui| {
                    if icon_button(ui, th, "undo", &t("Undo / redo")).clicked() {
                        self.editor.undo();
                    }
                });
            });
        });
        ui.add_space(6.0);
        // toolbar
        ui.horizontal_wrapped(|ui| {
            if f::inline_button(ui, th, &t("Add task"), Kind::Tonal) {
                let after = self.selected.last().copied();
                if let Ok(id) = self.editor.add_task(None, after, None, &t("New task")) {
                    self.selected = vec![id];
                    self.open_form(Some(id));
                }
            }
            // field h = button h <- baseline off
            let quick = ui.add_sized([240.0, f::FIELD_HEIGHT - 4.0], egui::TextEdit::singleline(&mut self.quick).hint_text(t("Add a task… press Enter"))
                .font(egui::FontId::new(16.0, Weight::Regular.family())).margin(egui::Margin::symmetric(12, 11)));
            if quick.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.quick.trim().is_empty() {
                let after = self.selected.last().copied();
                if let Ok(id) = self.editor.add_task(None, after, None, self.quick.trim()) {
                    self.selected = vec![id];
                }
                self.quick.clear();
                quick.request_focus();
            }
            ui.separator();
            for (glyph, act) in [("outdent", 0), ("indent", 1), ("arrow-up", 2), ("arrow-down", 3), ("link", 4), ("trash", 5)] {
                let tip = [t("Indent, outdent"), t("Indent, outdent"), t("Move the task up or down"), t("Move the task up or down"),
                           t("Make the lower selected task wait for the upper"), t("Delete the selection")][act].clone();
                if icon_button(ui, th, glyph, &tip).clicked() {
                    self.tree_action(act);
                }
            }
            ui.separator();
            // today + critical before zoom <- zoom least used, wraps first
            if f::inline_button(ui, th, &t("Today"), Kind::Outlined) {
                self.jump_today = true;
            }
            if w::filter_chip(ui, th, &t("Critical path"), self.critical_on) {
                self.critical_on = !self.critical_on;
            }
            // zoom chips wrap as one group <- "Days" alone on row 1, rest on row 2
            let zooms = [("day", "Days"), ("week", "Weeks"), ("month", "Months"), ("quarter", "Quarters")];
            let font = egui::FontId::new(15.0, quezka_kit::fonts::Weight::Medium.family());
            let group_w: f32 = zooms.iter().map(|(_, l)| ui.painter().layout_no_wrap(t(l), font.clone(), th.text).size().x + 30.0 + ui.spacing().item_spacing.x).sum::<f32>() + 16.0;
            if ui.available_size_before_wrap().x < group_w {
                ui.end_row();
            }
            for (key, label) in zooms {
                let z = chart::ZOOMS.iter().find(|(k, _)| *k == key).unwrap().1;
                if w::filter_chip(ui, th, &t(label), (self.ppd - z).abs() < 0.01) {
                    self.set_ppd(z, None);
                }
            }
        });
        ui.add_space(6.0);
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        ui.painter().rect_filled(area, 20.0, th.surface);
        let table_w = (area.width() * 0.38).clamp(280.0, 460.0);
        let table = Rect::from_min_size(area.min, Vec2::new(table_w, area.height()));
        let chart_rect = Rect::from_min_max(egui::pos2(table.right() + 1.0, area.top()), area.max);
        ui.painter().vline(table.right(), area.y_range(), egui::Stroke::new(1.0, th.border));
        let rows: Vec<TaskRecord> = chart::visible_rows(&record).into_iter().cloned().collect();
        let today = self.editor.today();
        let tl = chart::timeline_for(&record, self.ppd, today, 120);
        if self.jump_today {
            self.jump_today = false;
            self.scroll.x = (tl.x(record.start.map_or(today, |s| s.min(today))) - 80.0).max(0.0);
        }
        let body_h = area.height() - HEADER;
        let max_y = (rows.len() as f32 * ROW - body_h + ROW).max(0.0);
        let max_x = (tl.width() - chart_rect.width()).max(0.0);
        self.scroll.y = self.scroll.y.clamp(0.0, max_y);
        self.scroll.x = self.scroll.x.clamp(0.0, max_x);
        self.table(ui, th, table, &rows);
        self.chart(ui, th, chart_rect, &record, &rows, &tl);
        if rows.is_empty() {
            let spot = Rect::from_center_size(area.center(), Vec2::new(area.width().min(420.0), 240.0));
            let add = ui.scope_builder(egui::UiBuilder::new().max_rect(spot).layout(egui::Layout::top_down(egui::Align::Min)),
                                       |ui| w::empty_state(ui, th, "add", &t("No tasks yet"), Some(&t("Add task")))).inner;
            if add {
                if let Ok(id) = self.editor.add_task(None, None, None, &t("New task")) {
                    self.selected = vec![id];
                    self.open_form(Some(id));
                }
            }
        }
        // wheel: rows up/down ; shift | sideways: time ; ctrl: zoom
        if ui.rect_contains_pointer(area) {
            let (scroll, zoom, shift) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.shift));
            if zoom != 1.0 {
                let at = ui.input(|i| i.pointer.hover_pos()).map(|q| q.x - chart_rect.left());
                self.set_ppd(self.ppd * zoom, at.map(|x| (x, &tl)));
            } else if shift || scroll.x.abs() > scroll.y.abs() {
                self.scroll.x -= if scroll.x != 0.0 { scroll.x } else { scroll.y };
            } else {
                self.scroll.y -= scroll.y;
            }
        }
    }

    fn set_ppd(&mut self, ppd: f32, anchor: Option<(f32, &Timeline)>) {
        let ppd = ppd.clamp(chart::MIN_PPD, chart::MAX_PPD);
        if let Some((x, tl)) = anchor {
            let days = (self.scroll.x + x) / tl.ppd;
            self.scroll.x = days * ppd - x;
        } else {
            self.scroll.x *= ppd / self.ppd;
        }
        self.ppd = ppd;
    }

    fn tree_action(&mut self, act: usize) {
        let Some(&id) = self.selected.last() else { return };
        match act {
            0 => self.editor.outdent(id),
            1 => self.editor.indent(id),
            2 => self.editor.move_up(id),
            3 => self.editor.move_down(id),
            4 => {
                // lower selected waits for upper
                let record = self.editor.project();
                let mut picked: Vec<(usize, i64)> = self.selected.iter().filter_map(|s| record.tasks.iter().position(|t| t.id == *s).map(|i| (i, *s))).collect();
                picked.sort();
                for pair in picked.windows(2) {
                    if let Err(e) = self.editor.link(pair[0].1, pair[1].1, DepKind::FinishStart, 0) {
                        self.problem = Some(t(e.message()));
                    }
                }
            }
            _ => {
                let ids = self.selected.clone();
                self.editor.delete_tasks(&ids);
                self.selected.clear();
            }
        }
    }

    fn select(&mut self, id: i64, add: bool) {
        if add {
            if let Some(i) = self.selected.iter().position(|s| *s == id) {
                self.selected.remove(i);
            } else {
                self.selected.push(id);
            }
        } else {
            self.selected = vec![id];
        }
    }

    fn table(&mut self, ui: &mut Ui, th: &Tokens, rect: Rect, rows: &[TaskRecord]) {
        let painter = ui.painter_at(rect);
        // name col wider <- names wrapped to 2 lines
        let cols = [(t("Task"), 0.0), (t("Start"), rect.width() - 200.0), (t("Days"), rect.width() - 112.0), (t("Done"), rect.width() - 64.0)];
        let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEADER));
        painter.hline(rect.x_range(), header.bottom() - 0.5, egui::Stroke::new(1.0, th.border));
        for (label, x) in &cols {
            painter.text(egui::pos2(rect.left() + 12.0 + x, header.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::new(15.0, Weight::SemiBold.family()), th.muted);
        }
        let body = Rect::from_min_max(egui::pos2(rect.left(), header.bottom()), rect.max);
        let painter = ui.painter_at(body);
        let ctrl = ui.input(|i| i.modifiers.command);
        for (i, row) in rows.iter().enumerate() {
            let y = body.top() + i as f32 * ROW - self.scroll.y;
            if y + ROW < body.top() || y > body.bottom() {
                continue;
            }
            let line = Rect::from_min_size(egui::pos2(body.left(), y), Vec2::new(body.width(), ROW));
            let resp = ui.interact(line.intersect(body), ui.scope_id().with(("row", row.id)), Sense::click());
            if self.selected.contains(&row.id) {
                painter.rect_filled(line, 0.0, th.accent_soft);
            } else if resp.hovered() {
                painter.rect_filled(line, 0.0, th.hover);
            }
            painter.hline(line.x_range(), line.bottom() - 0.5, egui::Stroke::new(1.0, th.border));
            let indent = 12.0 + row.depth as f32 * 16.0;
            if row.summary {
                let arrow = if row.expanded { "chevron-down" } else { "chevron-right" };
                let ar = Rect::from_min_size(egui::pos2(line.left() + indent - 4.0, line.center().y - 10.0), Vec2::splat(20.0));
                let fold = ui.interact(ar.intersect(body), ui.scope_id().with(("fold", row.id)), Sense::click());
                quezka_kit::icons::icon(&painter, ar, arrow, false, th.muted);
                if fold.clicked() {
                    self.editor.set_expanded(row.id, !row.expanded);
                    continue;
                }
            }
            let name_x = line.left() + indent + if row.summary { 18.0 } else { 4.0 };
            let ink = if row.late { th.danger } else { th.text };
            let weight = if row.summary { Weight::SemiBold } else { Weight::Regular };
            // 1 line + ellipsis ; full name on hover
            let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), egui::FontId::new(15.0, weight.family()), ink);
            job.wrap = egui::text::TextWrapping { max_width: (cols[1].1 - indent - 24.0).max(40.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let galley = painter.layout_job(job);
            let cut = galley.elided;
            painter.galley(egui::pos2(name_x, line.center().y - galley.size().y / 2.0), galley, ink);
            let resp = if cut { resp.on_hover_text(&row.name) } else { resp };
            let small = egui::FontId::new(15.0, Weight::Regular.family());
            painter.text(egui::pos2(line.left() + 12.0 + cols[1].1, line.center().y), egui::Align2::LEFT_CENTER,
                         format!("{} {}", row.start.day(), super::i18n::month_short(row.start)), small.clone(), th.muted);
            painter.text(egui::pos2(line.left() + 12.0 + cols[2].1, line.center().y), egui::Align2::LEFT_CENTER,
                         if row.milestone { "0".into() } else { row.duration.to_string() }, small.clone(), th.muted);
            painter.text(egui::pos2(line.left() + 12.0 + cols[3].1, line.center().y), egui::Align2::LEFT_CENTER, format!("{}%", row.complete), small, th.muted);
            if resp.double_clicked() {
                self.open_form(Some(row.id));
            } else if resp.clicked() {
                self.select(row.id, ctrl);
            }
            resp.context_menu(|ui| self.row_menu(ui, th, row.id));
        }
    }

    fn row_menu(&mut self, ui: &mut Ui, th: &Tokens, id: i64) {
        if !self.selected.contains(&id) {
            self.selected = vec![id];
        }
        for (label, act) in [(t("Edit"), 0), (t("Duplicate"), 1), (t("Mark done / not done"), 2), (t("Delete"), 3)] {
            if f::menu_item(ui, th, None, &label, act == 3) {
                match act {
                    0 => self.open_form(Some(id)),
                    1 => {
                        if let Some(n) = self.editor.duplicate(id) {
                            self.selected = vec![n];
                        }
                    }
                    2 => {
                        let done = self.editor.project().tasks.iter().find(|x| x.id == id).is_some_and(|x| x.complete == 100);
                        self.editor.set_complete(id, if done { 0 } else { 100 });
                    }
                    _ => {
                        self.editor.delete_tasks(&[id]);
                        self.selected.clear();
                    }
                }
                ui.close();
            }
        }
    }

    fn chart(&mut self, ui: &mut Ui, th: &Tokens, rect: Rect, record: &ProjectRecord, rows: &[TaskRecord], tl: &Timeline) {
        let ctx = ui.ctx().clone();
        let m = EguiMeasure(&ctx);
        let pal = palette(th);
        let today = self.editor.today();
        let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEADER));
        let body = Rect::from_min_max(egui::pos2(rect.left(), header.bottom()), rect.max);
        let hview = View { origin: header.min, zoom: 1.0 };
        let hshapes = chart::header(tl, r(0.0, 0.0, header.width(), HEADER), self.scroll.x, &pal, today, &m, &record.off_weekdays);
        paint(&ui.painter_at(header), &hview, &hshapes);
        let view = View { origin: body.min - self.scroll, zoom: 1.0 };
        let visible = r(self.scroll.x, self.scroll.y, body.width(), body.height());
        let refs: Vec<&TaskRecord> = rows.iter().collect();
        let response = ui.interact(body, ui.scope_id().with("chart"), Sense::click_and_drag());
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|q| body.contains(*q)).map(|q| view_to(&view, q));
        let bars: Vec<Bar> = rows.iter().enumerate().map(|(i, x)| Bar::new(x, i, tl)).collect();
        if self.drag.is_none() {
            self.hover = pointer.and_then(|q| rows.iter().zip(&bars).find(|(t_, b)| chart::where_on(b, t_, q).is_some()).map(|(t_, _)| t_.id));
        }
        // ---- drag ----
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(q) = ui.input(|i| i.pointer.press_origin()).map(|s| view_to(&view, s)) {
                if let Some((row, bar)) = rows.iter().zip(&bars).find(|(t_, b)| chart::where_on(b, t_, q).is_some()) {
                    let wh = chart::where_on(bar, row, q).unwrap();
                    self.select(row.id, false);
                    self.drag = Some((Drag { id: row.id, dx: 0.0, dw: 0.0, complete: None }, wh, q));
                }
            }
        }
        if let (Some((d, wh, start)), Some(q)) = (&mut self.drag, ui.input(|i| i.pointer.interact_pos()).map(|s| view_to(&view, s))) {
            let days = ((q.x - start.x) / tl.ppd).round();
            let row = rows.iter().find(|x| x.id == d.id);
            let bar = bars.iter().find(|b| b.id == d.id);
            match wh {
                Where::Move => d.dx = days * tl.ppd,
                Where::Resize => {
                    if let Some(b) = bar {
                        d.dw = (days * tl.ppd).max(-(b.x1 - b.x0) + tl.ppd);
                    }
                }
                Where::Progress => {
                    if let Some(b) = bar {
                        let pct = 100.0 * (q.x - b.x0) / (b.x1 - b.x0).max(1.0);
                        d.complete = Some(((pct / 5.0).round_ties_even() * 5.0).clamp(0.0, 100.0) as i64);
                    }
                }
                Where::Link => self.link_to = Some(q),
            }
            let _ = row;
        }
        if response.drag_stopped() {
            if let Some((d, wh, _)) = self.drag.take() {
                let row = rows.iter().find(|x| x.id == d.id).cloned();
                match (wh, row) {
                    (Where::Move, Some(_)) => {
                        let days = (d.dx / tl.ppd).round() as i64;
                        if days != 0 {
                            self.editor.move_task_by(d.id, days);
                        }
                    }
                    (Where::Resize, Some(rw)) => {
                        let days = (d.dw / tl.ppd).round() as i64;
                        if days != 0 {
                            self.editor.resize_task_to(d.id, rw.end + Duration::days(days));
                        }
                    }
                    (Where::Progress, Some(rw)) => {
                        if let Some(c) = d.complete.filter(|c| *c != rw.complete) {
                            self.editor.set_complete(d.id, c);
                        }
                    }
                    (Where::Link, _) => {
                        if let Some(q) = self.link_to.take() {
                            if let Some(target) = rows.iter().zip(&bars).find(|(_, b)| b.rect(0.0, 0.0).adjusted(-2.0, -6.0, 2.0, 6.0).contains(q)).map(|(x, _)| x.id) {
                                if target != d.id {
                                    if let Err(e) = self.editor.link(d.id, target, DepKind::FinishStart, 0) {
                                        self.problem = Some(t(e.message()));
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            self.link_to = None;
        }
        // empty space drag = pan
        if self.drag.is_none() && response.dragged() {
            self.scroll -= response.drag_delta();
        }
        if response.double_clicked() {
            if let Some(id) = self.hover {
                self.open_form(Some(id));
            }
        } else if response.clicked() && self.hover.is_none() {
            self.selected.clear();
        }
        let drag = self.drag.as_ref().map(|(d, _, _)| d);
        let shapes = chart::body(record, &refs, tl, &pal, today, self.critical_on, &self.selected, visible, true, drag, self.hover, &m);
        let painter = ui.painter_at(body);
        paint(&painter, &view, &shapes);
        if let (Some(q), Some((d, _, _))) = (self.link_to, &self.drag) {
            if let Some(b) = bars.iter().find(|b| b.id == d.id) {
                let a = view.to_screen(p(b.rect(0.0, 0.0).right() + 12.0, b.cy));
                painter.extend(egui::Shape::dashed_line(&[a, view.to_screen(q)], egui::Stroke::new(2.0, th.accent), 6.0, 4.0));
            }
        }
        if let Some((d, Where::Move, _)) = &self.drag {
            if let Some(rw) = rows.iter().find(|x| x.id == d.id) {
                let day = rw.start + Duration::days((d.dx / tl.ppd).round() as i64);
                egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), ui.scope_id().with("drag-tip"), egui::PopupAnchor::Pointer)
                    .show(|ui| ui.label(day_text(day)));
            }
        }
    }

    // ---- task dialog ----

    fn open_form(&mut self, id: Option<i64>) {
        let record = self.editor.project();
        let Some(task) = id.and_then(|i| record.tasks.iter().find(|x| x.id == i)) else { return };
        let input = TaskInput {
            name: task.name.clone(), start: task.start, duration: task.duration, complete: task.complete, color: task.color.clone(), milestone: task.milestone,
            notes: task.notes.clone(), web_link: task.web_link.clone(), cost: if task.cost_fixed { Some(task.cost) } else { None }, priority: task.priority,
            deps: task.deps.iter().map(|d| DepInput { pred: d.pred, kind: d.kind, lag: d.lag, strong: d.strong }).collect(),
            assignments: task.assignments.iter().map(|a| AssignInput { resource: a.resource, load: a.load, responsible: a.responsible }).collect(),
        };
        self.form = Some(TaskForm { id, input, summary: task.summary, error: String::new(), add_dep: None });
    }

    fn task_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut form) = self.form.take() else { return };
        let record = self.editor.project();
        let today = self.editor.today();
        let mut close = false;
        let mut save = false;
        let out = f::dialog(ctx, th, egui::Id::new("gantry-task"), &t("Edit task"), |ui| {
            let i = &mut form.input;
            f::field(ui, th, &t("Name"), &mut i.name, &t("What needs doing?"));
            ui.add_space(6.0);
            ui.label(w::text(t("Starts"), 13.0, th.muted, Weight::SemiBold));
            ui.add_enabled_ui(true, |ui| {
                pick_date(ui, th, egui::Id::new("gantry-start"), &mut i.start, today);
            });
            if !form.summary {
                ui.checkbox(&mut i.milestone, t("Milestone (a moment, not a stretch of work)"));
                if !i.milestone {
                    ui.horizontal(|ui| {
                        ui.label(w::text(t("Length"), 14.0, th.text, Weight::Medium));
                        ui.add(egui::DragValue::new(&mut i.duration).range(1..=3650).suffix(t(" days")));
                    });
                    let (first, last) = self.editor.preview(i.start, i.duration);
                    if first != i.start {
                        ui.label(w::text(tf("{day} is a day off, so it starts on {first}.", &[("day", &day_text(i.start)), ("first", &day_text(first))]),
                                         13.0, th.muted, Weight::Regular));
                    }
                    ui.label(w::text(format!("{}: {}", t("Ends"), day_text(last)), 13.0, th.muted, Weight::Regular));
                    ui.horizontal(|ui| {
                        ui.label(w::text(t("Done"), 14.0, th.text, Weight::Medium));
                        ui.add(egui::Slider::new(&mut i.complete, 0..=100).step_by(5.0).suffix("%"));
                    });
                }
            }
            ui.label(w::text(t("Colour"), 13.0, th.muted, Weight::SemiBold));
            ui.horizontal(|ui| {
                for c in COLORS {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    let fill = if c.is_empty() { th.accent } else { f::hex_color(c).unwrap_or(th.accent) };
                    ui.painter().circle_filled(rect.center(), 11.0, fill);
                    if i.color == c {
                        ui.painter().circle_stroke(rect.center(), 12.5, egui::Stroke::new(2.5, th.text));
                    }
                    if resp.on_hover_text(if c.is_empty() { t("Default") } else { c.to_string() }).clicked() {
                        i.color = c.into();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(w::text(t("Priority"), 14.0, th.text, Weight::Medium));
                ui.add(egui::Slider::new(&mut i.priority, 0..=4));
            });
            ui.label(w::text(t("Waits for"), 13.0, th.muted, Weight::SemiBold));
            let mut drop = None;
            for (k, d) in i.deps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let name = record.tasks.iter().find(|x| x.id == d.pred).map(|x| x.name.clone()).unwrap_or_default();
                    ui.label(w::text(name, 14.0, th.text, Weight::Regular));
                    ui.add(egui::DragValue::new(&mut d.lag).range(-365..=365).suffix(t(" d"))).on_hover_text(t("Extra working days between the two (negative = overlap)"));
                    if w::icon_anchor(ui, th, "x", &t("Delete")).clicked() {
                        drop = Some(k);
                    }
                });
            }
            if let Some(k) = drop {
                i.deps.remove(k);
            }
            let options: Vec<&TaskRecord> = record.tasks.iter().filter(|x| Some(x.id) != form.id && !i.deps.iter().any(|d| d.pred == x.id)).collect();
            f::select(ui, th, "gantry-dep", &(t("Add a task it waits for")), 280.0, |ui| {
                for o in options {
                    if f::select_item(ui, th, &(format!("{} {}", o.wbs, o.name)), false) {
                        form.add_dep = Some(o.id);
                    }
                }
            });
            if let Some(pred) = form.add_dep.take() {
                i.deps.push(DepInput::after(pred));
            }
            ui.label(w::text(t("People"), 13.0, th.muted, Weight::SemiBold));
            if record.resources.is_empty() {
                ui.label(w::text(t("Add people on the Resources page first."), 13.0, th.muted, Weight::Regular));
            }
            for res in &record.resources {
                let mut on = i.assignments.iter().any(|a| a.resource == res.id);
                if ui.checkbox(&mut on, &res.name).changed() {
                    if on {
                        i.assignments.push(AssignInput { resource: res.id, load: 100.0, responsible: false });
                    } else {
                        i.assignments.retain(|a| a.resource != res.id);
                    }
                }
            }
            let mut fixed = i.cost.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut fixed, t("Fixed cost")).changed() {
                    i.cost = if fixed { Some(0.0) } else { None };
                }
                if let Some(c) = &mut i.cost {
                    ui.add(egui::DragValue::new(c).range(0.0..=1e9));
                }
            });
            f::field(ui, th, &t("Link"), &mut i.web_link, "https://…");
            f::area(ui, th, &t("Notes"), &mut i.notes, "", 3);
            if !form.error.is_empty() {
                ui.label(w::text(&form.error, 13.0, th.danger, Weight::Medium));
            }
            match f::dialog_buttons(ui, th, &[(&t("Delete"), Kind::Text), (&t("Cancel"), Kind::Text), (&t("Save"), Kind::Filled)]) {
                Some(0) => {
                    if let Some(id) = form.id {
                        self.editor.delete_tasks(&[id]);
                        self.selected.clear();
                    }
                    close = true;
                }
                Some(1) => close = true,
                Some(_) => save = true,
                None => {}
            }
        });
        if save {
            if let Some(id) = form.id {
                match self.editor.update_task(id, &form.input) {
                    Ok(()) => close = true,
                    Err(e) => form.error = t(e.message()),
                }
            }
        }
        if !(close || out.dismissed) {
            self.form = Some(form);
        }
    }

    // ---- resources ----

    fn resources(&mut self, ui: &mut Ui, th: &Tokens) {
        let record = self.editor.project();
        ui.horizontal(|ui| {
            ui.vertical(|ui| title(ui, th, &t("People"), &t("The people on the project")));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Add person"), Kind::Filled) {
                    self.person = Some(PersonForm { id: None, input: ResourceInput::default(), rate: String::new() });
                }
            });
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, th, |ui| {
                for res in &record.resources {
                    let detail = {
                        let mut bits = vec![];
                        if !res.role_name.is_empty() {
                            bits.push(res.role_name.clone());
                        }
                        bits.push(format!("{} {}", t("Tasks"), res.tasks));
                        if let Some(rate) = res.rate {
                            bits.push(tf("{amount} per day", &[("amount", &format!("{rate:.2}"))]));
                        }
                        if res.overloaded {
                            bits.push(tf("over-booked ({percent}%)", &[("percent", &format!("{}", res.peak_load.round()))]));
                        }
                        bits.join(" · ")
                    };
                    if w::list_row(ui, th, "briefcase", &res.name, &detail, true) {
                        self.person = Some(PersonForm { id: Some(res.id), rate: res.rate.map(|r| r.to_string()).unwrap_or_default(),
                                                        input: ResourceInput { name: res.name.clone(), role: res.role.clone(), email: res.email.clone(),
                                                                               phone: res.phone.clone(), rate: res.rate } });
                    }
                }
                if record.resources.is_empty() {
                    ui.label(w::text(t("No details yet"), 14.0, th.muted, Weight::Regular));
                }
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Time off"), 18.0, th.text, Weight::SemiBold));
                for v in &record.vacations {
                    ui.horizontal(|ui| {
                        ui.label(w::text(format!("{} · {} → {}", v.resource_name, day_text(v.start), day_text(v.end)), 14.0, th.text, Weight::Regular));
                        if w::icon_anchor(ui, th, "x", &t("Remove the selected time off")).clicked() {
                            self.editor.remove_vacation(v.resource, v.start);
                        }
                    });
                }
                if !record.resources.is_empty() {
                    let today = self.editor.today();
                    let who = self.vacation.0.unwrap_or(record.resources[0].id);
                    f::select(ui, th, "vac-who", &(record.resources.iter().find(|r| r.id == who).map(|r| r.name.clone()).unwrap_or_default()), 0.0, |ui| {
                            for res in &record.resources {
                                if f::select_item(ui, th, &res.name, res.id == who) {
                                    self.vacation.0 = Some(res.id);
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        pick_date(ui, th, egui::Id::new("vac-from"), &mut self.vacation.1, today);
                        pick_date(ui, th, egui::Id::new("vac-to"), &mut self.vacation.2, today);
                    });
                    if f::inline_button(ui, th, &t("Add time off"), Kind::Tonal) {
                        self.editor.add_vacation(who, self.vacation.1, self.vacation.2);
                    }
                }
            });
        });
    }

    fn person_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut form) = self.person.take() else { return };
        let roles = self.editor.project().roles;
        let mut close = false;
        let out = f::dialog(ctx, th, egui::Id::new("gantry-person"), &if form.id.is_some() { t("Edit person") } else { t("New person") }, |ui| {
            f::field(ui, th, &t("Name"), &mut form.input.name, "");
            f::field(ui, th, &t("Email"), &mut form.input.email, "");
            f::field(ui, th, &t("Phone"), &mut form.input.phone, "");
            f::field(ui, th, &t("Charges by the day"), &mut form.rate, "");
            let current = roles.iter().find(|r| r.id == form.input.role).map(|r| r.name.clone()).unwrap_or_else(|| t("No role"));
            f::select(ui, th, "person-role", &current, 0.0, |ui| {
                if f::select_item(ui, th, &(t("No role")), form.input.role.is_empty()) {
                    form.input.role.clear();
                }
                for r in &roles {
                    if f::select_item(ui, th, &r.name, form.input.role == r.id) {
                        form.input.role = r.id.clone();
                    }
                }
            });
            let buttons: Vec<(String, Kind)> = if form.id.is_some() {
                vec![(t("Delete"), Kind::Text), (t("Cancel"), Kind::Text), (t("Save"), Kind::Filled)]
            } else {
                vec![(t("Cancel"), Kind::Text), (t("Save"), Kind::Filled)]
            };
            let refs: Vec<(&str, Kind)> = buttons.iter().map(|(a, k)| (a.as_str(), *k)).collect();
            if let Some(i) = f::dialog_buttons(ui, th, &refs) {
                let label = &buttons[i].0;
                form.input.rate = form.rate.trim().replace(',', ".").parse().ok();
                if *label == t("Delete") {
                    if let Some(id) = form.id {
                        self.editor.delete_resource(id);
                    }
                } else if *label == t("Save") {
                    match form.id {
                        Some(id) => {
                            let r = self.editor.update_resource(id, &form.input);
                            self.run(r);
                        }
                        None => {
                            self.editor.add_resource(&form.input);
                        }
                    }
                }
                close = true;
            }
        });
        if !(close || out.dismissed) {
            self.person = Some(form);
        }
    }

    // ---- project ----

    fn project_page(&mut self, ui: &mut Ui, th: &Tokens) {
        let record = self.editor.project();
        title(ui, th, &t("Project"), &t("Details, working week and days off"));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(900.0)); // bare val widens narrow window
            card(ui, th, |ui| {
                ui.label(w::text(t("About"), 18.0, th.text, Weight::SemiBold));
                let mut info = ProjectInfo { name: record.name.clone(), company: record.company.clone(), web_link: record.web_link.clone(),
                                             description: record.description.clone() };
                let mut changed = false;
                let mut finished = false;
                for (label, value, hint) in [(t("Project name"), &mut info.name, ""), (t("Company or class"), &mut info.company, ""), (t("Link"), &mut info.web_link, "https://…")] {
                    let r = f::field(ui, th, &label, value, hint);
                    changed |= r.changed();
                    finished |= r.lost_focus();
                }
                let r = f::area(ui, th, &t("Notes"), &mut info.description, &t("What is this project about?"), 3);
                changed |= r.changed();
                finished |= r.lost_focus();
                if changed {
                    self.editor.set_info(&info);
                }
                if finished {
                    self.editor.end_group();
                }
                ui.label(w::text(format!("{}: {} · {}: {} · {}: {}%", t("Starts"), record.start.map(day_text).unwrap_or_default(), t("Finishes"),
                                         record.finish.map(day_text).unwrap_or_default(), t("Done"), record.complete), 15.0, th.muted, Weight::Regular));
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Working week"), 18.0, th.text, Weight::SemiBold));
                ui.label(w::text(t("Days that count when a task is measured in days."), 15.0, th.muted, Weight::Regular));
                ui.horizontal_wrapped(|ui| {
                    let names = super::i18n::names();
                    for k in 0..7u32 {
                        let working = !record.off_weekdays.contains(&k);
                        if w::filter_chip(ui, th, names.weekdays_short[k as usize], working) {
                            let mut off: Vec<u32> = record.off_weekdays.clone();
                            if working { off.push(k) } else { off.retain(|d| *d != k) }
                            self.editor.set_weekdays_off(&off);
                        }
                    }
                });
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Days off"), 18.0, th.text, Weight::SemiBold));
                for h in &record.holidays {
                    ui.horizontal(|ui| {
                        ui.label(w::text(day_text(*h), 14.0, th.text, Weight::Regular));
                        if w::icon_anchor(ui, th, "x", &t("Remove the selected day off")).clicked() {
                            self.editor.remove_holiday(*h);
                        }
                    });
                }
                ui.horizontal(|ui| {
                    let today = self.editor.today();
                    pick_date(ui, th, egui::Id::new("holiday"), &mut self.holiday, today);
                    if f::inline_button(ui, th, &t("Add"), Kind::Tonal) {
                        self.editor.add_holiday(self.holiday);
                    }
                });
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Roles"), 18.0, th.text, Weight::SemiBold));
                for role in &record.roles {
                    ui.horizontal(|ui| {
                        ui.label(w::text(&role.name, 14.0, th.text, Weight::Regular));
                        if w::icon_anchor(ui, th, "x", &t("Remove the selected role")).clicked() {
                            self.editor.remove_role(&role.id);
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.role_name).hint_text(t("New role, e.g. Designer")).desired_width(240.0));
                    if f::inline_button(ui, th, &t("Add"), Kind::Tonal) && !self.role_name.trim().is_empty() {
                        let n = std::mem::take(&mut self.role_name);
                        self.editor.add_role(&n);
                    }
                });
            });
        });
    }

    fn settings_page(&mut self, ui: &mut Ui, th: &Tokens) {
        title(ui, th, &t("Settings"), &format!("Gantry {VERSION}"));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(760.0)); // bare val widens narrow window
            let s = &self.settings;
            w::settings_card(ui, th, Some("Look"), |ui| {
                let modes = ["system", "light", "dark"];
                let current = s.get("ui.theme").unwrap_or_else(|| "system".into());
                let names = ["System", "Light", "Dark"].map(t);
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
            w::settings_card(ui, th, Some("Language"), |ui| {
                let codes = ["", "en", "it", "ru"];
                let names = [t("Automatic"), "English".into(), "Italiano".into(), "Русский".into()];
                let current = s.get("ui.language").unwrap_or_default();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, codes.iter().position(|c| *c == current).unwrap_or(0)) {
                    s.set("ui.language", Some(codes[i]));
                    let lang = quezka_kit::i18n::Lang::from_code(codes[i]).unwrap_or_else(|| quezka_kit::i18n::init("GANTRY_LANG", ""));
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
        self.task_dialog(ctx, th);
        self.person_dialog(ctx, th);
        if let Some(text) = self.problem.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("gantry-problem"), "Gantry", |ui| {
                ui.label(w::text(&text, 15.0, th.text, Weight::Regular));
                if f::dialog_buttons(ui, th, &[("OK", Kind::Filled)]).is_some() {
                    self.problem = None;
                }
            });
            if out.dismissed {
                self.problem = None;
            }
        }
        if let Some(after) = self.asking.clone() {
            let mut answer = None;
            let out = f::dialog(ctx, th, egui::Id::new("gantry-unsaved"), &t("Unsaved changes"), |ui| {
                ui.label(w::text(t("Save the changes to this project first?"), 15.0, th.text, Weight::Regular));
                answer = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), ("Don't save", Kind::Text), (&t("Save"), Kind::Filled)]);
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
                    if self.save() {
                        self.act(after);
                    }
                }
                Some(_) => self.asking = None,
                None => {}
            }
        }
    }

    fn keys(&mut self, ui: &Ui, th: &Tokens) {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx().clone();
        let cmd = Modifiers::COMMAND;
        let shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(cmd, Key::N) {
            self.ask(After::New);
        }
        if pressed(cmd, Key::O) {
            self.ask(After::Open(None));
        }
        if pressed(shift, Key::S) {
            self.save_as();
        } else if pressed(cmd, Key::S) {
            self.save();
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
        if self.page != Page::Plan || ctx.egui_wants_keyboard_input() {
            return;
        }
        if pressed(shift, Key::Z) || pressed(cmd, Key::Y) {
            self.editor.redo();
        } else if pressed(cmd, Key::Z) {
            self.editor.undo();
        }
        if pressed(Modifiers::NONE, Key::Delete) {
            self.tree_action(5);
        }
        if pressed(cmd, Key::CloseBracket) {
            self.tree_action(1);
        }
        if pressed(cmd, Key::OpenBracket) {
            self.tree_action(0);
        }
        if pressed(Modifiers::ALT, Key::ArrowUp) {
            self.tree_action(2);
        }
        if pressed(Modifiers::ALT, Key::ArrowDown) {
            self.tree_action(3);
        }
        if pressed(cmd, Key::L) {
            self.tree_action(4);
        }
        if pressed(cmd, Key::D) {
            if let Some(&id) = self.selected.last() {
                if let Some(n) = self.editor.duplicate(id) {
                    self.selected = vec![n];
                }
            }
        }
        if pressed(Modifiers::NONE, Key::E) || pressed(Modifiers::NONE, Key::Enter) {
            let id = self.selected.last().copied();
            self.open_form(id);
        }
        if pressed(Modifiers::NONE, Key::Space) {
            if let Some(&id) = self.selected.last() {
                let done = self.editor.project().tasks.iter().find(|x| x.id == id).is_some_and(|x| x.complete == 100);
                self.editor.set_complete(id, if done { 0 } else { 100 });
            }
        }
        if pressed(cmd, Key::Equals) || pressed(cmd, Key::Plus) {
            self.set_ppd(self.ppd * 1.25, None);
        }
        if pressed(cmd, Key::Minus) {
            self.set_ppd(self.ppd / 1.25, None);
        }
        if pressed(cmd, Key::Num0) {
            self.jump_today = true;
        }
    }

    pub fn close_requested(&mut self) -> bool {
        if self.quit_now || !(self.editor.is_open() && self.editor.dirty()) {
            return true;
        }
        self.asking = Some(After::Quit);
        false
    }
}

/// round icon button with tooltip
fn icon_button(ui: &mut Ui, th: &Tokens, glyph: &'static str, tip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
    if response.hovered() && ui.is_enabled() {
        ui.painter().circle_filled(rect.center(), 18.0, th.hover);
    }
    let ink = if ui.is_enabled() { th.muted } else { th.muted.gamma_multiply(0.4) };
    quezka_kit::icons::icon(&ui.painter_at(rect), Rect::from_center_size(rect.center(), Vec2::splat(22.0)), glyph, false, ink);
    response.on_hover_text(tip)
}

fn pick_date(ui: &mut Ui, th: &Tokens, id: egui::Id, value: &mut NaiveDate, today: NaiveDate) -> bool {
    let n = super::i18n::names();
    let weekdays: [String; 7] = n.weekdays_short.map(String::from);
    f::date_picker(ui, th, id, value, today, &|m| n.months[(m as usize).saturating_sub(1).min(11)].to_string(), &weekdays)
}

fn view_to(view: &View, s: Pos2) -> P {
    view.to_scene(s)
}

fn title(ui: &mut Ui, th: &Tokens, text: &str, sub: &str) {
    ui.label(w::text(text, 26.0, th.text, Weight::Bold));
    if !sub.is_empty() {
        ui.label(w::text(sub, 15.0, th.muted, Weight::Medium));
    }
}

fn card(ui: &mut Ui, th: &Tokens, add: impl FnOnce(&mut Ui)) {
    w::card(ui, th, |ui| {
        ui.vertical(add);
    });
}

fn tile(ui: &mut Ui, th: &Tokens, glyph: &'static str, text: &str, detail: &str) -> bool {
    w::start_tile(ui, th, glyph, text, detail)
}
