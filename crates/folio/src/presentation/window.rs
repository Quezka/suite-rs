//! main window: home | tables | queries | forms | reports | relationships (= python `main_window.py` + `views/*`)

use std::collections::HashMap;

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::format::{edit_text, format_cell};
use super::i18n::{plural, t, tf};
use crate::application::errors::AppError;
use crate::application::ports::{KeyValueStore, RowQuery};
use crate::application::records::*;
use crate::application::workspace::{Workspace, PAGE};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/Quezka/folio";
const GAP: f32 = 10.0;
const ROW_H: f32 = 34.0;
/// row pick column ; >= tool_button 40 <- `+` stuck out of 36
const PICK_W: f32 = 44.0;
const OPEN_TYPES: [&str; 6] = ["folio", "db", "sqlite", "sqlite3", "accdb", "mdb"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Home,
    Tables,
    Queries,
    Forms,
    Reports,
    Relations,
    Settings,
}

const PAGES: [(Page, &str, &str); 6] = [(Page::Home, "home", "Home"), (Page::Tables, "database", "Tables"), (Page::Queries, "search", "Queries"),
                                        (Page::Forms, "file-text", "Forms"), (Page::Reports, "list", "Reports"), (Page::Relations, "relationship", "Relationships")];

fn type_name(t_: FieldType) -> String {
    t(match t_ {
        FieldType::Text => "Text",
        FieldType::LongText => "Long text",
        FieldType::Integer => "Whole number",
        FieldType::Number => "Number",
        FieldType::Currency => "Currency",
        FieldType::YesNo => "Yes/No",
        FieldType::Date => "Date",
        FieldType::DateTime => "Date and time",
    })
}

/// grid state for tables + query results
#[derive(Default)]
struct Sheet {
    source: Option<Source>,
    query: RowQuery,
    offset: i64,
    page: Option<PageRecord>,
    version: u64,
    selected: Vec<i64>,
    editing: Option<(i64, usize, String)>,
    new_row: Vec<String>,
    widths: Vec<f32>,
    /// widths measured from header + values <- fixed 200/130 cut "pages", wasted on `id`
    fitted: bool,
}

#[derive(Clone)]
struct Designer {
    original: Option<String>,
    design: TableDesign,
    error: String,
}

#[derive(Clone)]
struct QueryEdit {
    original: Option<String>,
    name: String,
    sql: String,
    design: QueryDesign,
    sql_mode: bool,
    error: String,
}

#[derive(Clone)]
struct FormEdit {
    original: Option<String>,
    name: String,
    def: FormDef,
    error: String,
}

#[derive(Clone)]
struct ReportEdit {
    original: Option<String>,
    name: String,
    def: ReportDef,
    error: String,
}

#[derive(Clone)]
struct CsvImport {
    path: String,
    preview: CsvPreview,
    table: String,
    has_header: bool,
    add_key: bool,
    keep: Vec<bool>,
    names: Vec<String>,
    types: Vec<FieldType>,
    append: bool,
    error: String,
}

pub struct FolioWindow {
    pub ws: Workspace,
    settings: Box<dyn KeyValueStore>,
    pub page: Page,
    table: Option<String>,
    sheet: Sheet,
    query: Option<String>,
    query_sheet: Sheet,
    form: Option<String>,
    record: i64,
    record_edit: Vec<String>,
    record_key: Option<(String, i64, i64)>,
    report: Option<String>,
    designer: Option<Designer>,
    query_edit: Option<QueryEdit>,
    form_edit: Option<FormEdit>,
    report_edit: Option<ReportEdit>,
    csv: Option<CsvImport>,
    confirm: Option<(String, String)>,
    problem: Option<String>,
    note: Option<String>,
    layout: HashMap<String, Pos2>,
    layout_dirty: bool,
}

fn msg(e: &AppError) -> String {
    t(&e.message)
}

impl FolioWindow {
    pub fn new(ws: Workspace, settings: Box<dyn KeyValueStore>) -> Self {
        FolioWindow { ws, settings, page: Page::Home, table: None, sheet: Sheet::default(), query: None, query_sheet: Sheet::default(), form: None, record: 0,
                      record_edit: vec![], record_key: None, report: None, designer: None, query_edit: None, form_edit: None, report_edit: None, csv: None,
                      confirm: None, problem: None, note: None, layout: HashMap::new(), layout_dirty: true }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.settings.get(key)
    }

    fn guard<T>(&mut self, r: Result<T, AppError>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.problem = Some(msg(&e));
                None
            }
        }
    }

    fn after_open(&mut self) {
        self.table = self.ws.table_names().ok().and_then(|n| n.first().cloned());
        self.sheet = Sheet::default();
        self.query_sheet = Sheet::default();
        self.query = None;
        self.form = None;
        self.report = None;
        self.layout_dirty = true;
        self.page = if self.table.is_some() { Page::Tables } else { Page::Home };
    }

    pub fn open_path(&mut self, path: &str) {
        match self.ws.open(path) {
            Ok(()) => self.after_open(),
            Err(e) => {
                self.ws.forget(path);
                self.problem = Some(msg(&e));
            }
        }
    }

    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title(t("Open")).add_filter(t("Databases"), &OPEN_TYPES).pick_file() {
            self.open_path(&p.display().to_string());
        }
    }

    fn new_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title(t("New database")).set_file_name("database.folio").add_filter(t("Folio databases"), &["folio"])
            .add_filter(t("Access databases"), &["accdb"]).save_file() {
            let mut path = p.display().to_string();
            if p.extension().is_none() {
                path.push_str(".folio");
            }
            if { let r = self.ws.create(&path); self.guard(r) }.is_some() {
                self.after_open();
                self.new_table();
            }
        }
    }

    pub fn open_sample(&mut self) {
        let target = std::env::temp_dir().join("folio-school-library.folio");
        let _ = std::fs::remove_file(&target);
        if { let r = self.ws.create(&target.display().to_string()); self.guard(r) }.is_some() {
            let r = crate::application::demo::build_library(&mut self.ws);
            self.guard(r);
            self.after_open();
            self.table = Some("Books".into());
        }
    }

    fn import_access(&mut self) {
        let Some(src) = rfd::FileDialog::new().set_title(t("Convert an Access file to Folio")).add_filter(t("Access databases"), &["accdb", "mdb"]).pick_file() else { return };
        let Some(target) = rfd::FileDialog::new().set_title(t("Save the converted database as")).set_file_name(format!("{}.folio", src.file_stem().unwrap_or_default().to_string_lossy()))
            .add_filter(t("Folio databases"), &["folio"]).save_file() else { return };
        let target = target.display().to_string();
        if { let r = self.ws.create(&target); self.guard(r) }.is_none() {
            return;
        }
        match self.ws.import_access(&src.display().to_string()) {
            Ok(done) => {
                let mut text = tf("{tables} brought in, {rows} in all.", &[("tables", &plural(done.tables.len(), "table", None)),
                                                                           ("rows", &plural(done.tables.iter().map(|r| r.rows).sum(), "row", None))]);
                let problems: usize = done.tables.iter().map(|r| r.problems).sum();
                if problems > 0 {
                    text += &format!(" {}", tf("{problems} values didn't fit and were left empty.", &[("problems", &problems.to_string())]));
                }
                if done.links_lost > 0 {
                    text += &format!(" {}", tf("{links} relationships couldn't be kept.", &[("links", &done.links_lost.to_string())]));
                }
                if done.skipped_columns > 0 {
                    text += &format!(" {}", tf("{columns} columns (pictures, attachments) were left out.", &[("columns", &done.skipped_columns.to_string())]));
                }
                self.after_open();
                self.note = Some(text);
            }
            Err(e) => {
                self.ws.close();
                let _ = std::fs::remove_file(&target);
                self.problem = Some(msg(&e));
            }
        }
    }

    fn export_access(&mut self) {
        if !self.ws.is_open() {
            return;
        }
        if self.ws.is_access() {
            self.note = Some(t("This already is an Access file."));
            return;
        }
        let Some(target) = rfd::FileDialog::new().set_title(t("Export to Access")).set_file_name(format!("{}.accdb", self.ws.name())).add_filter(t("Access databases"), &["accdb", "mdb"])
            .save_file() else { return };
        if let Some(done) = self.guard(self.ws.export_access(&target.display().to_string())) {
            self.note = Some(tf("{tables} brought in, {rows} in all.", &[("tables", &plural(done.tables, "table", None)), ("rows", &plural(done.rows, "row", None))]));
        }
    }

    // ---- frame ----

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        let dropped: Vec<String> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().display().to_string()).collect());
        if let Some(p) = dropped.first() {
            self.open_path(p);
        }
        self.keys(ui);
        egui::Frame::new().fill(th.bg).inner_margin(egui::Margin::same(GAP as i8)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let area = ui.available_rect_before_wrap();
            ui.allocate_rect(area, Sense::hover());
            let wide = area.width() >= 1000.0;
            let side_w = if wide { 210.0 } else { 72.0 };
            let side = Rect::from_min_size(area.min, Vec2::new(side_w, area.height()));
            let rest = Rect::from_min_max(egui::pos2(side.right() + GAP, area.top()), area.max);
            place(ui, side, |ui| self.sidebar(ui, th, wide));
            let open = self.ws.is_open();
            match self.page {
                Page::Settings => self.boxed(ui, th, rest, |s, ui| s.settings_page(ui, th)),
                // home on bare bg + cards (= gantry, ligature, facet)
                _ if !open || self.page == Page::Home => { place(ui, rest, |ui| self.home(ui, th)); }
                Page::Tables => self.list_and_detail(ui, th, rest, Page::Tables),
                Page::Queries => self.list_and_detail(ui, th, rest, Page::Queries),
                Page::Forms => self.list_and_detail(ui, th, rest, Page::Forms),
                Page::Reports => self.list_and_detail(ui, th, rest, Page::Reports),
                Page::Relations => self.boxed(ui, th, rest, |s, ui| s.relations(ui, th)),
                Page::Home => {}
            }
        });
        self.dialogs(ui.ctx(), th);
    }

    fn boxed(&mut self, ui: &mut Ui, th: &Tokens, r: Rect, add: impl FnOnce(&mut Self, &mut Ui)) {
        ui.painter().rect_filled(r, 20.0, th.surface);
        place(ui, r.shrink(18.0), |ui| add(self, ui));
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens, labels: bool) {
        if labels {
            ui.label(w::text("Folio", 26.0, th.text, Weight::Bold));
            ui.label(w::text(if self.ws.is_open() { self.ws.name() } else { t("No database open") }, 14.0, th.muted, Weight::Medium));
            ui.add_space(GAP);
        }
        for (page, glyph, name) in PAGES {
            if page != Page::Home && !self.ws.is_open() {
                continue;
            }
            let tapped = if labels { w::sidebar_item(ui, th, glyph, &t(name), self.page == page) } else { w::nav_item(ui, th, glyph, &t(name), self.page == page) };
            if tapped {
                self.page = page;
            }
        }
        ui.add_space(GAP);
        let tapped = if labels { w::sidebar_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) } else { w::nav_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) };
        if tapped {
            self.page = Page::Settings;
        }
        let more = w::more_anchor(ui, th, &t("More"));
        f::menu(th, &more, |ui| {
            if f::menu_item(ui, th, Some("add"), &t("New database…"), false) {
                self.new_dialog();
            }
            if f::menu_item(ui, th, Some("folder"), &t("Open…"), false) {
                self.open_dialog();
            }
            if f::menu_item(ui, th, Some("download"), &t("Convert an Access file to Folio…"), false) {
                self.import_access();
            }
            if self.ws.is_open() {
                if f::menu_item(ui, th, Some("upload"), &t("Export to Access…"), false) {
                    self.export_access();
                }
                if !self.ws.is_access() && f::menu_item(ui, th, Some("refresh"), &t("Compact the database"), false) {
                    let r = self.ws.compact();
                    self.guard(r);
                }
                if f::menu_item(ui, th, Some("x"), &t("Close the database"), false) {
                    self.ws.close();
                    self.page = Page::Home;
                }
            }
            if f::menu_item(ui, th, None, &tf("Quit {app}", &[("app", "Folio")]), false) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn home(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.label(w::text(t("Welcome to Folio"), 26.0, th.text, Weight::Bold));
        ui.label(w::text(t("Tables, queries, forms and reports in one plain file."), 15.0, th.muted, Weight::Medium));
        if let Some(n) = self.note.take() {
            ui.label(w::text(n, 15.0, th.accent, Weight::Medium));
        }
        ui.add_space(GAP);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            w::card(ui, th, |ui| {
                ui.vertical(|ui| {
                    ui.label(w::text(t("Start"), 18.0, th.text, Weight::SemiBold));
                    ui.horizontal_wrapped(|ui| {
                        if w::start_tile(ui, th, "add", &t("New database…"), &t("An empty .folio file")) {
                            self.new_dialog();
                        }
                        if w::start_tile(ui, th, "folder", &t("Open…"), &t("A Folio, SQLite or Access file")) {
                            self.open_dialog();
                        }
                        if w::start_tile(ui, th, "book", &t("Try the sample library"), &t("A school library to look around")) {
                            self.open_sample();
                        }
                        if w::start_tile(ui, th, "download", &t("Convert an Access file to Folio…"), &t(".accdb or .mdb")) {
                            self.import_access();
                        }
                    });
                });
            });
            ui.add_space(GAP);
            w::card(ui, th, |ui| {
                ui.vertical(|ui| {
                    ui.label(w::text(t("Recent"), 18.0, th.text, Weight::SemiBold));
                    let recent = self.ws.recent();
                    if recent.is_empty() && w::empty_state(ui, th, "history", &t("Databases you open or make show up here."), Some(&t("Open…"))) {
                        self.open_dialog();
                    }
                    for p in recent {
                        let name = std::path::Path::new(&p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                        if w::list_row(ui, th, "database", &name, &p, true) {
                            self.open_path(&p);
                        }
                    }
                });
            });
        });
    }

    fn list_and_detail(&mut self, ui: &mut Ui, th: &Tokens, area: Rect, page: Page) {
        let list_w = (area.width() * 0.22).clamp(200.0, 280.0);
        let left = Rect::from_min_size(area.min, Vec2::new(list_w, area.height()));
        let right = Rect::from_min_max(egui::pos2(left.right() + GAP, area.top()), area.max);
        for r in [left, right] {
            ui.painter().rect_filled(r, 20.0, th.surface);
        }
        place(ui, left.shrink(12.0), |ui| self.object_list(ui, th, page));
        place(ui, right.shrink(16.0), |ui| match page {
            Page::Tables => self.table_view(ui, th),
            Page::Queries => self.query_view(ui, th),
            Page::Forms => self.form_view(ui, th),
            _ => self.report_view(ui, th),
        });
    }

    fn object_list(&mut self, ui: &mut Ui, th: &Tokens, page: Page) {
        let (title, new, items, current): (String, String, Vec<(String, String)>, Option<String>) = match page {
            Page::Tables => (t("Tables"), t("New table"), self.ws.tables().unwrap_or_default().iter().map(|x| (x.name.clone(), plural(x.row_count as usize, "row", None))).collect(),
                             self.table.clone()),
            Page::Queries => (t("Queries"), t("New query"), self.ws.queries().unwrap_or_default().into_iter().map(|n| (n, String::new())).collect(), self.query.clone()),
            Page::Forms => (t("Forms"), t("New form"), self.ws.forms().unwrap_or_default().into_iter().map(|n| (n, String::new())).collect(), self.form.clone()),
            _ => (t("Reports"), t("New report"), self.ws.reports().unwrap_or_default().into_iter().map(|n| (n, String::new())).collect(), self.report.clone()),
        };
        ui.label(w::text(&title, 20.0, th.text, Weight::Bold));
        ui.horizontal_wrapped(|ui| {
            if f::inline_button(ui, th, &new, Kind::Filled) {
                match page {
                    Page::Tables => self.new_table(),
                    Page::Queries => self.new_query(),
                    Page::Forms => self.new_form(),
                    _ => self.new_report(),
                }
            }
            if page == Page::Tables && f::inline_button(ui, th, &t("Import CSV…"), Kind::Tonal) {
                self.start_csv();
            }
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt(("objects", page as u8)).auto_shrink([false, false]).show(ui, |ui| {
            let glyph = match page {
                Page::Tables => "database",
                Page::Queries => "search",
                Page::Forms => "file-text",
                _ => "list",
            };
            if items.is_empty() {
                // new button sits above => no action here
                w::empty_state(ui, th, glyph, &match page {
                    Page::Tables => t("No tables yet."),
                    Page::Queries => t("No queries yet."),
                    Page::Forms => t("No forms yet."),
                    _ => t("No reports yet."),
                }, None);
            }
            for (name, detail) in items {
                if w::list_row_marked(ui, th, glyph, &name, &detail, false, current.as_ref() == Some(&name)) {
                    match page {
                        Page::Tables => {
                            self.table = Some(name);
                            self.sheet = Sheet::default();
                        }
                        Page::Queries => {
                            self.query = Some(name);
                            self.query_sheet = Sheet::default();
                        }
                        Page::Forms => {
                            self.form = Some(name);
                            self.record = 0;
                            self.record_key = None;
                        }
                        _ => self.report = Some(name),
                    }
                }
            }
        });
    }

    // ---- tables ----

    fn new_table(&mut self) {
        self.designer = Some(Designer { original: None, error: String::new(), design: TableDesign { name: String::new(), fields: vec![
            FieldDesign { primary_key: true, autonumber: true, ..FieldDesign::new("id", FieldType::Integer) }, FieldDesign::new("name", FieldType::Text)] } });
        self.page = Page::Tables;
    }

    fn design_table(&mut self, name: &str) {
        if let Some(rec) = self.guard(self.ws.table(name)) {
            self.designer = Some(Designer { original: Some(name.into()), error: String::new(), design: TableDesign { name: name.into(), fields: rec.fields.iter().map(FieldDesign::from_record).collect() } });
        }
    }

    fn start_csv(&mut self) {
        let Some(p) = rfd::FileDialog::new().set_title(t("Import CSV")).add_filter(t("CSV files"), &["csv", "tsv", "txt"]).pick_file() else { return };
        let path = p.display().to_string();
        if let Some(preview) = self.guard(self.ws.preview_csv(&path, true)) {
            let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            self.csv = Some(CsvImport { keep: vec![true; preview.header.len()], names: preview.header.clone(), types: preview.types.clone(), path, table: stem, has_header: true,
                                        add_key: true, append: false, error: String::new(), preview });
        }
    }

    fn reload_sheet(ws: &Workspace, sheet: &mut Sheet, source: Source) -> Result<(), AppError> {
        if sheet.source.as_ref() != Some(&source) {
            *sheet = Sheet { source: Some(source.clone()), ..Default::default() };
        }
        if sheet.page.is_none() || sheet.version != ws.version {
            let p = ws.page(&source, &sheet.query, sheet.offset, PAGE)?;
            if sheet.widths.len() != p.columns.len() {
                sheet.widths = p.columns.iter().map(|c| match c.ftype {
                    Some(FieldType::Text) | Some(FieldType::LongText) | None => 200.0,
                    Some(FieldType::YesNo) => 90.0,
                    _ => 130.0,
                }).collect();
                sheet.fitted = false;
            }
            if sheet.new_row.len() != p.columns.len() {
                sheet.new_row = vec![String::new(); p.columns.len()];
            }
            sheet.page = Some(p);
            sheet.version = ws.version;
        }
        Ok(())
    }

    fn table_view(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some(name) = self.table.clone().filter(|n| self.ws.table_names().unwrap_or_default().contains(n)) else {
            if w::empty_state(ui, th, "database", &t("Create a table, or import a CSV file, to start filling it."), Some(&t("New table"))) {
                self.new_table();
            }
            return;
        };
        let rec = self.ws.table(&name).ok();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(w::text(&name, 22.0, th.text, Weight::Bold));
                ui.label(w::text(t("Your data, in rows and columns."), 15.0, th.muted, Weight::Medium));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if f::inline_button(ui, th, &t("Delete table"), Kind::Text) {
                    self.confirm = Some(("table".into(), name.clone()));
                }
                if f::inline_button(ui, th, &t("Export as CSV…"), Kind::Text) {
                    if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{name}.csv")).add_filter(t("CSV files"), &["csv"]).save_file() {
                        if let Some(n) = self.guard(self.ws.export_csv(&Source::table(&name), &p.display().to_string())) {
                            self.note = Some(tf("Saved {rows}.", &[("rows", &plural(n, "row", None))]));
                        }
                    }
                }
                if f::inline_button(ui, th, &t("Design"), Kind::Tonal) {
                    self.design_table(&name);
                }
            });
        });
        if let Some(n) = self.note.take() {
            ui.label(w::text(n, 15.0, th.accent, Weight::Medium));
        }
        let mut sheet = std::mem::take(&mut self.sheet);
        let r = Self::reload_sheet(&self.ws, &mut sheet, Source::table(&name));
        self.guard(r);
        self.sheet_toolbar(ui, th, &mut sheet, true);
        self.grid(ui, th, &mut sheet, Some(&name), rec.as_ref());
        self.sheet = sheet;
    }

    fn sheet_toolbar(&mut self, ui: &mut Ui, th: &Tokens, sheet: &mut Sheet, editable: bool) {
        ui.horizontal_wrapped(|ui| {
            let r = ui.allocate_ui(Vec2::new(260.0, f::FIELD_HEIGHT), |ui| {
                ui.set_width(260.0);
                f::search(ui, th, &mut sheet.query.search, &t("Search…"))
            }).inner;
            if r.changed() {
                sheet.offset = 0;
                sheet.page = None;
            }
            if !sheet.query.filters.is_empty() && f::inline_button(ui, th, &t("Clear filters"), Kind::Tonal) {
                sheet.query.filters.clear();
                sheet.page = None;
            }
            if editable {
                if ui.add_enabled_ui(self.ws.can_undo(), |ui| w::tool_button(ui, th, Some("undo"), &t("Undo"), false)).inner.on_hover_text(t("Undo (Ctrl+Z)")).clicked() {
                    let r = self.ws.undo();
                    self.guard(r);
                }
                if ui.add_enabled_ui(self.ws.can_redo(), |ui| w::tool_button(ui, th, Some("redo"), &t("Redo"), false)).inner.on_hover_text(t("Redo (Ctrl+Shift+Z)")).clicked() {
                    let r = self.ws.redo();
                    self.guard(r);
                }
                if !sheet.selected.is_empty() && w::tool_button(ui, th, Some("delete"), &t("Delete rows"), false).on_hover_text(t("Delete the selected rows (Delete)")).clicked() {
                    if let Some(Source { name, .. }) = sheet.source.clone() {
                        let ids = std::mem::take(&mut sheet.selected);
                        let r = self.ws.delete_rows(&name, &ids);
                        self.guard(r);
                    }
                }
            }
            if let Some(p) = sheet.page.clone() {
                let shown_to = (sheet.offset + p.rows.len() as i64).min(p.total);
                ui.label(w::text(format!("{}–{} / {}", if p.total == 0 { 0 } else { sheet.offset + 1 }, shown_to, p.total), 15.0, th.muted, Weight::Medium));
                if sheet.offset > 0 && w::icon_anchor(ui, th, "chevron-left", &t("Previous page")).clicked() {
                    sheet.offset = (sheet.offset - PAGE).max(0);
                    sheet.page = None;
                }
                if sheet.offset + PAGE < p.total && w::icon_anchor(ui, th, "chevron-right", &t("Next page")).clicked() {
                    sheet.offset += PAGE;
                    sheet.page = None;
                }
            }
        });
    }

    /// datasheet: header (click = sort), rows (click = edit), new row line
    fn grid(&mut self, ui: &mut Ui, th: &Tokens, sheet: &mut Sheet, table: Option<&str>, rec: Option<&TableRecord>) {
        let Some(page) = sheet.page.clone() else { return };
        if page.columns.is_empty() {
            return;
        }
        if !sheet.fitted {
            sheet.fitted = true;
            let painter = ui.painter();
            let measure = |text: String, weight: Weight| painter.layout_no_wrap(text, egui::FontId::new(15.0, weight.family()), th.text).size().x;
            for (i, c) in page.columns.iter().enumerate() {
                let head = measure(format!("{}{}", c.name, if c.required { " *" } else { "" }), Weight::SemiBold) + 20.0;
                let body = page.rows.iter().take(60).map(|r| measure(format_cell(&r.values[i], c.ftype, &c.currency), Weight::Regular)).fold(0.0, f32::max);
                let min = if c.ref_table.is_empty() { 60.0 } else { 140.0 };
                sheet.widths[i] = (head.max(body) + 16.0).clamp(min, 260.0);
            }
        }
        let total_w: f32 = sheet.widths.iter().sum::<f32>() + PICK_W;
        let lookups: HashMap<String, Vec<LookupOption>> = page.columns.iter().filter(|c| !c.ref_table.is_empty())
            .map(|c| (c.name.clone(), self.ws.lookup(&c.ref_table, rec.and_then(|r| r.field(&c.name)).map(|f| f.ref_field.as_str()).filter(|s| !s.is_empty())).unwrap_or_default()))
            .collect();
        let mut commit: Option<(i64, usize, String)> = None;
        let mut add_row = false;
        egui::ScrollArea::both().id_salt(("grid", table.unwrap_or("q"))).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_min_width(total_w);
            // header
            let (hr, _) = ui.allocate_exact_size(Vec2::new(total_w, ROW_H), Sense::hover());
            ui.painter().rect_filled(hr, 8.0, th.raised);
            let mut x = hr.left() + PICK_W;
            for (i, c) in page.columns.iter().enumerate() {
                let cell = Rect::from_min_size(egui::pos2(x, hr.top()), Vec2::new(sheet.widths[i], ROW_H));
                let resp = ui.interact(cell, ui.scope_id().with(("h", i)), Sense::click());
                let arrow = if sheet.query.order_by == c.name { if sheet.query.descending { " ↓" } else { " ↑" } } else { "" };
                let label = format!("{}{}{}", c.name, if c.required { " *" } else { "" }, arrow);
                let g = w::fit(ui, &label, 15.0, 12.0, Weight::SemiBold, th.text, cell.width() - 12.0);
                // numbers right-aligned -> header too
                let hx = if c.ftype.is_some_and(|t_| t_.is_numeric()) { cell.right() - 6.0 - g.size().x } else { cell.left() + 6.0 };
                ui.painter().galley(egui::pos2(hx, cell.center().y - g.size().y / 2.0), g, th.text);
                if resp.clicked() {
                    if sheet.query.order_by == c.name {
                        if sheet.query.descending {
                            sheet.query.order_by.clear();
                        }
                        sheet.query.descending = !sheet.query.descending;
                    } else {
                        sheet.query.order_by = c.name.clone();
                        sheet.query.descending = false;
                    }
                    sheet.page = None;
                }
                f::context_menu(th, &resp, |ui| {
                    if f::menu_item(ui, th, None, &tf("Show only empty {field}", &[("field", &c.name)]), false) {
                        sheet.query.filters.push((c.name.clone(), "null".into(), Val::Null));
                        sheet.page = None;
                    }
                    if f::menu_item(ui, th, None, &tf("Show only filled {field}", &[("field", &c.name)]), false) {
                        sheet.query.filters.push((c.name.clone(), "notnull".into(), Val::Null));
                        sheet.page = None;
                    }
                });
                x += sheet.widths[i];
            }
            if page.rows.is_empty() {
                ui.label(w::text(if table.is_some() { t("No rows match.") } else { t("This query has no rows.") }, 16.0, th.muted, Weight::Regular));
            }
            for (ri, row) in page.rows.iter().enumerate() {
                let (rr, _) = ui.allocate_exact_size(Vec2::new(total_w, ROW_H), Sense::hover());
                let key = row.key.unwrap_or(-1);
                let selected = sheet.selected.contains(&key);
                if selected {
                    ui.painter().rect_filled(rr, 6.0, th.accent_soft);
                } else if ri % 2 == 1 {
                    ui.painter().rect_filled(rr, 0.0, th.hover.gamma_multiply(0.4));
                }
                let pick = Rect::from_min_size(rr.min, Vec2::new(PICK_W, ROW_H));
                if table.is_some() {
                    let pr = ui.interact(pick, ui.scope_id().with(("pick", key)), Sense::click());
                    // checkbox look (20 px) <- 6 px ring too small
                    let bx = Rect::from_center_size(pick.center(), Vec2::splat(20.0));
                    if selected {
                        ui.painter().rect_filled(bx, 5.0, th.accent);
                        quezka_kit::icons::icon(&ui.painter_at(bx), bx.shrink(2.0), "check", false, th.on_accent);
                    } else {
                        ui.painter().rect_stroke(bx, 5.0, Stroke::new(2.0, th.muted), egui::StrokeKind::Inside);
                    }
                    if pr.clicked() {
                        if selected {
                            sheet.selected.retain(|k| *k != key);
                        } else {
                            sheet.selected.push(key);
                        }
                    }
                }
                let mut x = rr.left() + PICK_W;
                for (ci, c) in page.columns.iter().enumerate() {
                    let cell = Rect::from_min_size(egui::pos2(x, rr.top()), Vec2::new(sheet.widths[ci], ROW_H));
                    x += sheet.widths[ci];
                    let v = &row.values[ci];
                    let editing = sheet.editing.as_ref().is_some_and(|(k, i, _)| *k == key && *i == ci);
                    if editing {
                        let (_, _, text) = sheet.editing.as_mut().unwrap();
                        if let Some(opts) = lookups.get(&c.name) {
                            let mut chosen: Option<String> = None;
                            place(ui, cell.shrink(2.0), |ui| {
                                f::select(ui, th, ("lk", key, ci), &(opts.iter().find(|o| o.key.text() == *text).map(|o| o.label.clone()).unwrap_or_else(|| text.clone())), cell.width() - 8.0, |ui| {
                                        if f::select_item(ui, th, &(t("(none)")), text.is_empty()) {
                                            chosen = Some(String::new());
                                        }
                                        for o in opts {
                                            if f::select_item(ui, th, &o.label, o.key.text() == *text) {
                                                chosen = Some(o.key.text());
                                            }
                                        }
                                    });
                            });
                            if let Some(ch) = chosen {
                                commit = Some((key, ci, ch));
                            }
                        } else {
                            let r = place(ui, cell.shrink(2.0), |ui| ui.add_sized([cell.width() - 4.0, ROW_H - 4.0], egui::TextEdit::singleline(text)
                                .font(egui::FontId::new(15.0, Weight::Regular.family())).margin(egui::Margin::symmetric(6, 5))));
                            r.request_focus();
                            if ui.input(|i| i.key_pressed(egui::Key::Enter)) || r.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                commit = Some((key, ci, text.clone()));
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                sheet.editing = None;
                            }
                        }
                        continue;
                    }
                    let shown = match lookups.get(&c.name) {
                        Some(opts) => opts.iter().find(|o| crate::application::records::Val::Text(o.key.text()) == Val::Text(v.text())).map(|o| o.label.clone()).unwrap_or_else(|| v.text()),
                        None => format_cell(v, c.ftype, &c.currency),
                    };
                    let right = c.ftype.is_some_and(|t_| t_.is_numeric());
                    let g = w::fit(ui, &shown, 15.0, 12.0, Weight::Regular, th.text, cell.width() - 12.0);
                    let px = if right { cell.right() - 6.0 - g.size().x } else { cell.left() + 6.0 };
                    ui.painter().galley(egui::pos2(px, cell.center().y - g.size().y / 2.0), g, th.text);
                    if table.is_some() && c.editable {
                        let resp = ui.interact(cell, ui.scope_id().with(("c", key, ci)), Sense::click());
                        if resp.clicked() {
                            if c.ftype == Some(FieldType::YesNo) {
                                let on = v.as_f64().map(|x| x != 0.0).unwrap_or(false);
                                commit = Some((key, ci, if on { "no".into() } else { "yes".into() }));
                            } else {
                                sheet.editing = Some((key, ci, if lookups.contains_key(&c.name) { v.text() } else { edit_text(v, c.ftype) }));
                            }
                        }
                        f::context_menu(th, &resp, |ui| {
                            if f::menu_item(ui, th, None, &t("Show only this value"), false) {
                                sheet.query.filters.push((c.name.clone(), "=".into(), v.clone()));
                                sheet.page = None;
                            }
                            if f::menu_item(ui, th, None, &t("Hide this value"), false) {
                                sheet.query.filters.push((c.name.clone(), "<>".into(), v.clone()));
                                sheet.page = None;
                            }
                            if f::menu_item(ui, th, Some("copy"), &t("Copy"), false) {
                                ui.ctx().copy_text(shown.clone());
                            }
                            if f::menu_item(ui, th, Some("delete"), &t("Delete row"), true) {
                                sheet.selected = vec![key];
                            }
                        });
                    }
                }
            }
            // new row line
            if let (Some(_), Some(rec)) = (table, rec) {
                // row h fits field + `+` button <- edits stuck out below border
                let line_h = ROW_H + 12.0;
                ui.add_space(4.0);
                let (rr, _) = ui.allocate_exact_size(Vec2::new(total_w, line_h), Sense::hover());
                ui.painter().rect_stroke(rr.shrink(1.0), 8.0, Stroke::new(1.0, th.border), egui::StrokeKind::Inside);
                let mut x = rr.left() + PICK_W;
                let add = Rect::from_center_size(egui::pos2(rr.left() + PICK_W / 2.0, rr.center().y), Vec2::splat(w::TOUCH));
                if ui.scope_builder(egui::UiBuilder::new().max_rect(add), |ui| w::icon_anchor(ui, th, "add", &t("New row"))).inner.clicked() {
                    add_row = true;
                }
                for (ci, c) in page.columns.iter().enumerate() {
                    let cell = Rect::from_min_size(egui::pos2(x, rr.top() + 6.0), Vec2::new(sheet.widths[ci], ROW_H));
                    x += sheet.widths[ci];
                    if !c.editable {
                        continue;
                    }
                    let field = rec.field(&c.name);
                    let hint = if c.required { t("required") } else { field.map(|f| f.default.clone()).unwrap_or_default() };
                    let r = place(ui, cell.shrink2(Vec2::new(3.0, 0.0)), |ui| ui.add_sized([cell.width() - 6.0, ROW_H], egui::TextEdit::singleline(&mut sheet.new_row[ci])
                        .hint_text(hint).font(egui::FontId::new(15.0, Weight::Regular.family())).margin(egui::Margin::symmetric(6, 6))));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        add_row = true;
                    }
                }
            }
        });
        if let (Some((key, ci, text)), Some(tname)) = (commit, table) {
            sheet.editing = None;
            let col = page.columns[ci].name.clone();
            let r = self.ws.update_cell(tname, key, &col, &text);
            self.guard(r);
        }
        if let (true, Some(tname)) = (add_row, table) {
            let texts: Vec<(String, String)> = page.columns.iter().zip(&sheet.new_row).filter(|(c, v)| c.editable && !v.trim().is_empty()).map(|(c, v)| (c.name.clone(), v.clone())).collect();
            match self.ws.insert_row(tname, &texts) {
                Ok(_) => sheet.new_row = vec![String::new(); page.columns.len()],
                Err(e) => {
                    let missing: Vec<String> = rec.map(|r| r.fields.iter().filter(|f| f.required && f.default.is_empty() && !texts.iter().any(|(n, _)| *n == f.name)).map(|f| f.name.clone()).collect()).unwrap_or_default();
                    self.problem = Some(if missing.is_empty() { msg(&e) } else { tf("Fill in the required fields to add this row: {fields}", &[("fields", &missing.join(", "))]) });
                }
            }
        }
    }

    // ---- queries ----

    fn new_query(&mut self) {
        let first = self.ws.table_names().unwrap_or_default().first().cloned();
        let Some(first) = first else {
            self.problem = Some(t("Create a table first."));
            return;
        };
        self.query_edit = Some(QueryEdit { original: None, name: String::new(), sql: String::new(), sql_mode: false, error: String::new(),
                                           design: QueryDesign { tables: vec![first], ..Default::default() } });
    }

    fn edit_query(&mut self, name: &str) {
        if let Some(q) = self.guard(self.ws.query(name)) {
            let sql_mode = q.design.is_none();
            self.query_edit = Some(QueryEdit { original: Some(name.into()), name: name.into(), sql: q.sql.clone(), design: q.design.unwrap_or_default(), sql_mode, error: String::new() });
        }
    }

    fn query_view(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some(name) = self.query.clone().filter(|n| self.ws.queries().unwrap_or_default().contains(n)) else {
            if w::empty_state(ui, th, "search", &t("Create a query: pick tables, tick fields, add criteria."), Some(&t("New query"))) {
                self.new_query();
            }
            return;
        };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(w::text(&name, 22.0, th.text, Weight::Bold));
                ui.label(w::text(t("Ask your data a question."), 15.0, th.muted, Weight::Medium));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if f::inline_button(ui, th, &t("Delete query"), Kind::Text) {
                    self.confirm = Some(("query".into(), name.clone()));
                }
                if f::inline_button(ui, th, &t("Export as CSV…"), Kind::Text) {
                    if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{name}.csv")).add_filter(t("CSV files"), &["csv"]).save_file() {
                        if let Some(n) = self.guard(self.ws.export_csv(&Source::query(&name), &p.display().to_string())) {
                            self.note = Some(tf("Saved {rows}.", &[("rows", &plural(n, "row", None))]));
                        }
                    }
                }
                if f::inline_button(ui, th, &t("Design"), Kind::Tonal) {
                    self.edit_query(&name);
                }
            });
        });
        if let Some(n) = self.note.take() {
            ui.label(w::text(n, 15.0, th.accent, Weight::Medium));
        }
        let mut sheet = std::mem::take(&mut self.query_sheet);
        let r = Self::reload_sheet(&self.ws, &mut sheet, Source::query(&name));
        self.guard(r);
        self.sheet_toolbar(ui, th, &mut sheet, false);
        self.grid(ui, th, &mut sheet, None, None);
        self.query_sheet = sheet;
    }

    // ---- forms ----

    fn new_form(&mut self) {
        let Some(first) = self.ws.table_names().unwrap_or_default().first().cloned() else {
            self.problem = Some(t("Create a table first."));
            return;
        };
        if let Some(def) = self.guard(self.ws.default_form(&Source::table(&first))) {
            self.form_edit = Some(FormEdit { original: None, name: first, def, error: String::new() });
        }
    }

    fn form_view(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some(name) = self.form.clone().filter(|n| self.ws.forms().unwrap_or_default().contains(n)) else {
            if w::empty_state(ui, th, "file-text", &t("Create a form from a table or a query."), Some(&t("New form"))) {
                self.new_form();
            }
            return;
        };
        let Some(def) = self.guard(self.ws.form(&name)) else { return };
        let src = Source { kind: def.source_kind.clone(), name: def.source.clone() };
        let Some(page) = self.guard(self.ws.page(&src, &RowQuery::default(), self.record, 1)) else { return };
        let total = page.total;
        if self.record >= total && total > 0 {
            self.record = total - 1;
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(w::text(if def.title.is_empty() { &name } else { &def.title }, 22.0, th.text, Weight::Bold));
                ui.label(w::text(t("Look at and edit one record at a time."), 15.0, th.muted, Weight::Medium));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if f::inline_button(ui, th, &t("Delete form"), Kind::Text) {
                    self.confirm = Some(("form".into(), name.clone()));
                }
                if f::inline_button(ui, th, &t("Design"), Kind::Tonal) {
                    self.form_edit = Some(FormEdit { original: Some(name.clone()), name: name.clone(), def: def.clone(), error: String::new() });
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(self.record > 0, |ui| w::tool_button(ui, th, Some("chevron-left"), "", false)).inner.on_hover_text(t("Previous record")).clicked() {
                self.record -= 1;
                self.record_key = None;
            }
            ui.label(w::text(if total == 0 { t("No records") } else { tf("{n} of {total}", &[("n", &(self.record + 1).to_string()), ("total", &total.to_string())]) }, 15.0, th.text, Weight::Medium));
            if ui.add_enabled_ui(self.record + 1 < total, |ui| w::tool_button(ui, th, Some("chevron-right"), "", false)).inner.on_hover_text(t("Next record")).clicked() {
                self.record += 1;
                self.record_key = None;
            }
            if src.kind == "table" {
                if f::inline_button(ui, th, &t("New record"), Kind::Tonal) {
                    let r = self.ws.insert_row(&src.name, &[]);
                    if let Some(_id) = self.guard(r) {
                        self.record = total;
                        self.record_key = None;
                    }
                }
                if total > 0 && f::inline_button(ui, th, &t("Delete record"), Kind::Text) {
                    if let Some(k) = page.rows.first().and_then(|r| r.key) {
                        let r = self.ws.delete_rows(&src.name, &[k]);
                        self.guard(r);
                        self.record_key = None;
                    }
                }
            }
        });
        ui.add_space(8.0);
        let Some(row) = page.rows.first().cloned() else { return };
        let stamp = (name.clone(), self.record, self.ws.version as i64);
        if self.record_key.as_ref() != Some(&stamp) {
            self.record_edit = def.fields.iter().map(|fl| page.columns.iter().position(|c| c.name == fl.name).map(|i| edit_text(&row.values[i], page.columns[i].ftype)).unwrap_or_default()).collect();
            self.record_key = Some(stamp);
        }
        let cols = def.columns.clamp(1, 3) as usize;
        let mut commit: Option<(String, String)> = None;
        // box width fits cols in pane <- fixed 280 pushed 2nd column off the right edge
        let box_w = ((ui.available_width() - cols as f32 * (120.0 + 32.0)) / cols as f32).clamp(140.0, 280.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new(("form", &name)).num_columns(cols * 2).spacing([16.0, 12.0]).min_col_width(120.0).show(ui, |ui| {
                for (i, fl) in def.fields.iter().enumerate() {
                    let Some(ci) = page.columns.iter().position(|c| c.name == fl.name) else { continue };
                    let c = &page.columns[ci];
                    ui.label(w::text(if fl.label.is_empty() { &fl.name } else { &fl.label }, 15.0, th.muted, Weight::Medium));
                    let editable = src.kind == "table" && c.editable && !fl.read_only;
                    if !editable {
                        ui.label(w::text(format_cell(&row.values[ci], c.ftype, &c.currency), 16.0, th.text, Weight::Regular));
                    } else if c.ftype == Some(FieldType::YesNo) {
                        let on = row.values[ci].as_f64().map(|x| x != 0.0).unwrap_or(false);
                        if f::checkbox(ui, th, on) {
                            commit = Some((fl.name.clone(), if on { "no".into() } else { "yes".into() }));
                        }
                    } else {
                        // fixed size <- boxes shrank to value ("1", "16")
                        let r = ui.add_sized([box_w, 40.0], egui::TextEdit::singleline(&mut self.record_edit[i])
                            .font(egui::FontId::new(16.0, Weight::Regular.family())).margin(egui::Margin::symmetric(10, 8)));
                        if r.lost_focus() && self.record_edit[i] != edit_text(&row.values[ci], c.ftype) {
                            commit = Some((fl.name.clone(), self.record_edit[i].clone()));
                        }
                    }
                    if (i + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
        });
        if let (Some((field, text)), Some(key)) = (commit, row.key) {
            let r = self.ws.update_cell(&src.name, key, &field, &text);
            if self.guard(r).is_none() {
                self.record_key = None;
            }
        }
    }

    // ---- reports ----

    fn new_report(&mut self) {
        let Some(first) = self.ws.table_names().unwrap_or_default().first().cloned() else {
            self.problem = Some(t("Create a table first."));
            return;
        };
        if let Some(def) = self.guard(self.ws.default_report(&Source::table(&first))) {
            self.report_edit = Some(ReportEdit { original: None, name: first, def, error: String::new() });
        }
    }

    fn report_view(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some(name) = self.report.clone().filter(|n| self.ws.reports().unwrap_or_default().contains(n)) else {
            if w::empty_state(ui, th, "list", &t("Create a report from a table or a query."), Some(&t("New report"))) {
                self.new_report();
            }
            return;
        };
        let Some(def) = self.guard(self.ws.report(&name)) else { return };
        let Some(view) = self.guard(self.ws.build_report(&def)) else { return };
        let types: HashMap<String, (Option<FieldType>, String)> = self.ws.columns(&Source { kind: def.source_kind.clone(), name: def.source.clone() }).unwrap_or_default()
            .into_iter().map(|c| (c.name, (c.ftype, c.currency))).collect();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(w::text(if def.title.is_empty() { &name } else { &def.title }, 22.0, th.text, Weight::Bold));
                ui.label(w::text(t("Group, total and print your data."), 15.0, th.muted, Weight::Medium));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if f::inline_button(ui, th, &t("Delete report"), Kind::Text) {
                    self.confirm = Some(("report".into(), name.clone()));
                }
                if f::inline_button(ui, th, &t("Export PDF…"), Kind::Text) {
                    if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{name}.pdf")).add_filter("PDF", &["pdf"]).save_file() {
                        let title = if def.title.is_empty() { name.clone() } else { def.title.clone() };
                        if let Err(e) = super::report_pdf::write(&title, &view, &types, def.landscape, &p) {
                            self.problem = Some(e);
                        }
                    }
                }
                if f::inline_button(ui, th, &t("Design"), Kind::Tonal) {
                    self.report_edit = Some(ReportEdit { original: Some(name.clone()), name: name.clone(), def: def.clone(), error: String::new() });
                }
            });
        });
        ui.add_space(6.0);
        let fmt = |c: &str, v: &Val| {
            let (ft, cur) = types.get(c).cloned().unwrap_or((None, String::new()));
            format_cell(v, ft, &cur)
        };
        // one set of col widths for all groups <- per-group grids jumped
        let font = |weight: Weight| egui::FontId::new(16.0, weight.family());
        let measure = |text: &str, weight: Weight| ui.painter().layout_no_wrap(text.to_string(), font(weight), th.text).size().x;
        let mut widths: Vec<f32> = view.columns.iter().map(|c| measure(c, Weight::SemiBold)).collect();
        for g in &view.groups {
            for row in g.rows.iter().chain(std::iter::once(&g.sums)) {
                for (i, (c, v)) in view.columns.iter().zip(row).enumerate() {
                    widths[i] = widths[i].max(measure(&fmt(c, v), Weight::Bold));
                }
            }
        }
        let widths: Vec<f32> = widths.into_iter().map(|x| x.min(320.0) + 24.0).collect();
        let total_w: f32 = widths.iter().sum();
        let line = |ui: &mut Ui, cells: Vec<String>, ink: egui::Color32, weight: Weight, top_rule: bool| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 30.0), Sense::hover());
            if top_rule {
                ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, th.border));
            }
            let mut x = rect.left();
            for (i, text) in cells.into_iter().enumerate() {
                let g = w::fit(ui, &text, 16.0, 13.0, weight, ink, widths[i] - 24.0);
                ui.painter().galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, ink);
                x += widths[i];
            }
        };
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            for g in &view.groups {
                if !view.group_by.is_empty() {
                    ui.add_space(8.0);
                    ui.label(w::text(format!("{}: {}", view.group_by, fmt(&view.group_by, &g.key)), 17.0, th.accent, Weight::SemiBold));
                }
                line(ui, view.columns.clone(), th.muted, Weight::SemiBold, false);
                for row in &g.rows {
                    line(ui, view.columns.iter().zip(row).map(|(c, v)| fmt(c, v)).collect(), th.text, Weight::Regular, false);
                }
                if g.sums.iter().any(|s| !s.is_null()) && !view.group_by.is_empty() {
                    line(ui, view.columns.iter().zip(&g.sums).map(|(c, v)| fmt(c, v)).collect(), th.text, Weight::Bold, true);
                }
            }
            ui.add_space(10.0);
            if view.totals.iter().any(|s| !s.is_null()) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(w::text(t("Total"), 15.0, th.text, Weight::Bold));
                    for (c, v) in view.columns.iter().zip(&view.totals) {
                        if !v.is_null() {
                            ui.label(w::text(format!("{c}: {}", fmt(c, v)), 15.0, th.text, Weight::SemiBold));
                        }
                    }
                });
            }
            ui.label(w::text(plural(view.row_count, "row", None), 15.0, th.muted, Weight::Medium));
        });
    }

    // ---- relationships ----

    fn relations(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.label(w::text(t("Relationships"), 22.0, th.text, Weight::Bold));
        let tables = self.ws.tables().unwrap_or_default();
        if tables.is_empty() {
            ui.label(w::text(t("No tables yet."), 15.0, th.muted, Weight::Regular));
            return;
        }
        let area = ui.available_rect_before_wrap();
        if self.layout_dirty {
            // boxes per row from width <- fixed 4 cut "Members" @ right
            let per_row = ((area.width() - 40.0) / 240.0).floor().max(1.0) as usize;
            let saved = self.ws.layout().unwrap_or_default();
            self.layout.clear();
            for (i, t_) in tables.iter().enumerate() {
                let p = saved.get(&t_.name).and_then(|v| v.as_array()).and_then(|a| Some(Pos2::new(a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32)))
                    .unwrap_or(Pos2::new((i % per_row) as f32 * 240.0, (i / per_row) as f32 * 300.0));
                self.layout.insert(t_.name.clone(), p);
            }
            self.layout_dirty = false;
        }
        ui.allocate_rect(area, Sense::hover());
        let painter = ui.painter_at(area);
        let origin = area.min + Vec2::new(20.0, 20.0);
        let box_w = 200.0;
        let rect_of = |name: &str, n: usize, lay: &HashMap<String, Pos2>| {
            let p = lay.get(name).copied().unwrap_or_default();
            Rect::from_min_size(origin + p.to_vec2(), Vec2::new(box_w, 36.0 + n as f32 * 24.0))
        };
        for r in self.ws.relationships().unwrap_or_default() {
            let (Some(c), Some(p)) = (tables.iter().find(|x| x.name == r.child), tables.iter().find(|x| x.name == r.parent)) else { continue };
            let (cr, pr) = (rect_of(&c.name, c.fields.len(), &self.layout), rect_of(&p.name, p.fields.len(), &self.layout));
            let cy = cr.top() + 36.0 + c.fields.iter().position(|f| f.name == r.child_field).unwrap_or(0) as f32 * 24.0 + 12.0;
            let py = pr.top() + 36.0 + p.fields.iter().position(|f| f.name == r.parent_field).unwrap_or(0) as f32 * 24.0 + 12.0;
            let (a, b) = if cr.center().x < pr.center().x { (Pos2::new(cr.right(), cy), Pos2::new(pr.left(), py)) } else { (Pos2::new(cr.left(), cy), Pos2::new(pr.right(), py)) };
            painter.line_segment([a, b], Stroke::new(2.0, th.accent));
            painter.circle_filled(b, 4.0, th.accent);
        }
        for t_ in &tables {
            let r = rect_of(&t_.name, t_.fields.len(), &self.layout);
            let resp = ui.interact(r, ui.scope_id().with(("rel", &t_.name)), Sense::drag());
            if resp.dragged() {
                if let Some(p) = self.layout.get_mut(&t_.name) {
                    *p += resp.drag_delta();
                }
            }
            if resp.drag_stopped() {
                let pos: serde_json::Map<String, serde_json::Value> = self.layout.iter().map(|(k, p)| (k.clone(), serde_json::json!([p.x as f64, p.y as f64]))).collect();
                let r = self.ws.save_layout(&serde_json::Value::Object(pos));
                self.guard(r);
            }
            painter.rect_filled(r, 12.0, th.raised);
            painter.rect_stroke(r, 12.0, Stroke::new(1.5, th.border), egui::StrokeKind::Inside);
            painter.text(r.min + Vec2::new(12.0, 18.0), egui::Align2::LEFT_CENTER, &t_.name, Weight::Bold.font(15.0), th.text);
            for (i, fl) in t_.fields.iter().enumerate() {
                let y = r.top() + 36.0 + i as f32 * 24.0 + 12.0;
                let ink = if fl.primary_key { th.accent } else { th.text };
                painter.text(Pos2::new(r.left() + 12.0, y), egui::Align2::LEFT_CENTER, fl.name.clone(),
                             if fl.primary_key { Weight::Bold.font(15.0) } else { Weight::Regular.font(15.0) }, ink);
            }
        }
    }

    // ---- settings ----

    fn settings_page(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.label(w::text(t("Settings"), 26.0, th.text, Weight::Bold));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(900.0)); // bare val widens narrow window
            let s = &self.settings;
            w::settings_card(ui, th, Some(&t("Appearance")), |ui| {
                let modes = ["system", "light", "dark"];
                let current = s.get("ui.theme").unwrap_or_else(|| "system".into());
                let names = [t("Automatic"), t("Light"), t("Dark")];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, modes.iter().position(|m| *m == current).unwrap_or(0)) {
                    s.set("ui.theme", Some(modes[i]));
                }
                let contrast = s.get("ui.contrast").as_deref() == Some("1");
                if w::switch_row(ui, th, &t("High contrast (black and white, thick lines)"), contrast) {
                    s.set("ui.contrast", Some(if contrast { "0" } else { "1" }));
                }
                ui.add_space(6.0);
                ui.label(w::text(t("Interface size"), 15.0, th.text, Weight::Medium));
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
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Language")), |ui| {
                let codes = ["", "en", "it", "ru"];
                let names = [t("Automatic"), "English".into(), "Italiano".into(), "Русский".into()];
                let current = s.get("ui.language").unwrap_or_default();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, codes.iter().position(|c| *c == current).unwrap_or(0)) {
                    s.set("ui.language", Some(codes[i]));
                    let lang = quezka_kit::i18n::Lang::from_code(codes[i]).unwrap_or_else(|| quezka_kit::i18n::init("FOLIO_LANG", ""));
                    quezka_kit::i18n::set_language(lang);
                }
            });
            ui.add_space(GAP);
            ui.label(w::text(format!("Folio {VERSION}"), 13.0, th.muted, Weight::Medium));
            if ui.link(t("Open the project page")).clicked() {
                let _ = open::that(HOMEPAGE);
            }
        });
    }

    // ---- dialogs ----

    fn dialogs(&mut self, ctx: &egui::Context, th: &Tokens) {
        if let Some(text) = self.problem.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("folio-problem"), "Folio", |ui| {
                ui.label(w::text(&text, 15.0, th.text, Weight::Regular));
                if f::dialog_buttons(ui, th, &[("OK", Kind::Filled)]).is_some() {
                    self.problem = None;
                }
            });
            if out.dismissed {
                self.problem = None;
            }
        }
        if let Some((kind, name)) = self.confirm.clone() {
            let (head, body) = match kind.as_str() {
                "table" => (t("Delete table"), name.clone()),
                "query" => (t("Delete query"), name.clone()),
                "form" => (t("Delete form"), name.clone()),
                _ => (t("Delete report"), name.clone()),
            };
            let out = f::dialog(ctx, th, egui::Id::new("folio-confirm"), &head, |ui| {
                ui.label(w::text(&body, 16.0, th.text, Weight::SemiBold));
                if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Delete"), Kind::Danger)]) {
                    if i == 1 {
                        let r = match kind.as_str() {
                            "table" => self.ws.drop_table(&name),
                            "query" => self.ws.delete_query(&name),
                            "form" => self.ws.delete_form(&name),
                            _ => self.ws.delete_report(&name),
                        };
                        self.guard(r);
                        self.layout_dirty = true;
                    }
                    self.confirm = None;
                }
            });
            if out.dismissed {
                self.confirm = None;
            }
        }
        self.designer_dialog(ctx, th);
        self.query_dialog(ctx, th);
        self.form_dialog(ctx, th);
        self.report_dialog(ctx, th);
        self.csv_dialog(ctx, th);
    }

    fn designer_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut d) = self.designer.take() else { return };
        let mut keep = true;
        let tables: Vec<TableRecord> = self.ws.tables().unwrap_or_default();
        let title = if d.original.is_some() { t("Design") } else { t("New table") };
        let out = f::Dialog::new(egui::Id::new("folio-designer"), &title).max_width(1100.0).show(ctx, th, |ui| {
            f::field(ui, th, &t("Table name"), &mut d.design.name, "");
            let mut remove = None;
            let mut swap = None;
            // field list grows w/ window <- fixed 380 cut last row @ 800 high (bigger rows)
            let list_h = (ui.ctx().content_rect().height() - 340.0).max(240.0);
            egui::ScrollArea::both().max_height(list_h).show(ui, |ui| {
                egui::Grid::new("fields").num_columns(9).spacing([10.0, 6.0]).show(ui, |ui| {
                    for h in ["Field", "Type", "Key", "Auto", "Required", "Unique", "Default", "Links to", ""] {
                        ui.label(w::text(t(h), 15.0, th.muted, Weight::SemiBold));
                    }
                    ui.end_row();
                    let n = d.design.fields.len();
                    for (i, fd) in d.design.fields.iter_mut().enumerate() {
                        ui.add_sized([150.0, 36.0], egui::TextEdit::singleline(&mut fd.name).font(egui::FontId::new(16.0, Weight::Regular.family()))
                            .margin(egui::Margin::symmetric(8, 7)));
                        // currency next to type <- own col left gap on every other row
                        ui.horizontal(|ui| {
                            f::select(ui, th, ("ft", i), &(type_name(fd.ftype)), 130.0, |ui| {
                                for ft in FIELD_TYPES {
                                    if f::select_item(ui, th, &(type_name(ft)), fd.ftype == ft) { fd.ftype = ft; }
                                }
                            });
                            if fd.ftype == FieldType::Currency {
                                f::select(ui, th, ("cur", i), &(if fd.currency.is_empty() { DEFAULT_CURRENCY.to_string() } else { fd.currency.clone() }), 70.0, |ui| {
                                        for (code, _) in CURRENCIES {
                                            if f::select_item(ui, th, &(*code), fd.currency == code.to_string()) { fd.currency = code.to_string(); }
                                        }
                                    });
                            }
                        });
                        tick(ui, th, &mut fd.primary_key);
                        ui.add_enabled_ui(fd.ftype == FieldType::Integer, |ui| tick(ui, th, &mut fd.autonumber));
                        tick(ui, th, &mut fd.required);
                        tick(ui, th, &mut fd.unique);
                        ui.add_sized([110.0, 36.0], egui::TextEdit::singleline(&mut fd.default).font(egui::FontId::new(16.0, Weight::Regular.family()))
                            .margin(egui::Margin::symmetric(8, 7)));
                        let link = if fd.ref_table.is_empty() { t("(none)") } else { format!("{}.{}", fd.ref_table, fd.ref_field) };
                        f::select(ui, th, ("ln", i), &link, 170.0, |ui| {
                            if f::select_item(ui, th, &(t("(none)")), fd.ref_table.is_empty()) {
                                fd.ref_table.clear();
                                fd.ref_field.clear();
                            }
                            for tb in &tables {
                                for kf in tb.fields.iter().filter(|x| x.primary_key || x.unique) {
                                    if f::select_item(ui, th, &(format!("{}.{}", tb.name, kf.name)), fd.ref_table == tb.name && fd.ref_field == kf.name) {
                                        fd.ref_table = tb.name.clone();
                                        fd.ref_field = kf.name.clone();
                                    }
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if i > 0 && w::icon_anchor(ui, th, "arrow-up", &t("Move up")).clicked() {
                                swap = Some((i, i - 1));
                            }
                            if i + 1 < n && w::icon_anchor(ui, th, "arrow-down", &t("Move down")).clicked() {
                                swap = Some((i, i + 1));
                            }
                            if w::icon_anchor(ui, th, "x", &t("Remove field")).clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.end_row();
                    }
                });
            });
            if let Some((a, b)) = swap {
                d.design.fields.swap(a, b);
            }
            if let Some(i) = remove {
                d.design.fields.remove(i);
            }
            if f::inline_button(ui, th, &t("Add field"), Kind::Tonal) {
                d.design.fields.push(FieldDesign::new("", FieldType::Text));
            }
            if !d.error.is_empty() {
                ui.label(w::text(&d.error, 14.0, th.danger, Weight::SemiBold));
            }
            if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Save changes"), Kind::Filled)]) {
                if i == 1 {
                    match self.ws.save_table(d.original.as_deref(), &d.design) {
                        Ok(()) => {
                            self.table = Some(d.design.name.trim().to_string());
                            self.sheet = Sheet::default();
                            self.layout_dirty = true;
                            keep = false;
                        }
                        Err(e) => d.error = msg(&e),
                    }
                } else {
                    keep = false;
                }
            }
        });
        if keep && !out.dismissed {
            self.designer = Some(d);
        }
    }

    fn query_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut q) = self.query_edit.take() else { return };
        let mut keep = true;
        let tables = self.ws.tables().unwrap_or_default();
        let out = f::Dialog::new(egui::Id::new("folio-query"), &if q.original.is_some() { t("Design view") } else { t("New query") }).max_width(1000.0).show(ctx, th, |ui| {
            f::field(ui, th, &t("Query name"), &mut q.name, "");
            let names = [t("Designed"), t("SQL")];
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(i) = w::segmented(ui, th, &refs, usize::from(q.sql_mode)) {
                if i == 1 && !q.sql_mode {
                    if let Ok(s) = self.ws.build_sql(&q.design) {
                        q.sql = s;
                    }
                }
                q.sql_mode = i == 1;
            }
            if q.sql_mode {
                ui.add(egui::TextEdit::multiline(&mut q.sql).code_editor().desired_rows(10).desired_width(f32::INFINITY).hint_text(t("SELECT … FROM …")));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(w::text(t("Tables"), 14.0, th.muted, Weight::SemiBold));
                    let mut drop = None;
                    for (i, tn) in q.design.tables.iter().enumerate() {
                        if w::tool_button(ui, th, Some("x"), &tn, false).clicked() {
                            drop = Some(i);
                        }
                    }
                    if let Some(i) = drop {
                        let gone = q.design.tables.remove(i);
                        q.design.columns.retain(|c| c.table != gone);
                        q.design.joins.retain(|j| j.left_table != gone && j.right_table != gone);
                    }
                    f::select(ui, th, "addtable", &(t("Add table…")), 0.0, |ui| {
                        for tb in &tables {
                            if !q.design.tables.contains(&tb.name) && f::select_item(ui, th, &tb.name, false) {
                                q.design.tables.push(tb.name.clone());
                                q.design.joins = self.ws.suggest_joins(&q.design.tables, &q.design.joins).unwrap_or_default();
                            }
                        }
                    });
                    check(ui, th, &mut q.design.distinct, &t("Only different rows"));
                });
                if !q.design.joins.is_empty() {
                    ui.label(w::text(format!("{} {}", t("Joined by relationships:"), q.design.joins.iter().map(|j| format!("{}.{} = {}.{}", j.left_table, j.left_field, j.right_table, j.right_field))
                        .collect::<Vec<_>>().join(" · ")), 13.0, th.muted, Weight::Regular));
                }
                let mut remove = None;
                egui::ScrollArea::both().max_height(300.0).show(ui, |ui| {
                    egui::Grid::new("qcols").num_columns(8).spacing([10.0, 6.0]).show(ui, |ui| {
                        for h in ["Field", "Show", "Sort", "Total", "Criteria", "or", "Name", ""] {
                            ui.label(w::text(t(h), 15.0, th.muted, Weight::SemiBold));
                        }
                        ui.end_row();
                        for (i, c) in q.design.columns.iter_mut().enumerate() {
                            f::select(ui, th, ("qf", i), &(format!("{}.{}", c.table, c.field)), 180.0, |ui| {
                                for tb in tables.iter().filter(|x| q.design.tables.contains(&x.name)) {
                                    for fl in &tb.fields {
                                        if f::select_item(ui, th, &(format!("{}.{}", tb.name, fl.name)), c.table == tb.name && c.field == fl.name) {
                                            c.table = tb.name.clone();
                                            c.field = fl.name.clone();
                                        }
                                    }
                                }
                            });
                            tick(ui, th, &mut c.show);
                            let sorts = [("", t("(none)")), ("asc", t("Ascending")), ("desc", t("Descending"))];
                            f::select(ui, th, ("qs", i), &(sorts.iter().find(|s| s.0 == c.sort).map(|s| s.1.clone()).unwrap_or_default()), 110.0, |ui| {
                                    for (k, n) in &sorts {
                                        if f::select_item(ui, th, &n, c.sort == k.to_string()) { c.sort = k.to_string(); }
                                    }
                                });
                            let totals = [("", t("(none)")), ("group", t("Group by")), ("sum", t("Sum")), ("avg", t("Average")), ("min", t("Smallest")), ("max", t("Largest")), ("count", t("Count"))];
                            f::select(ui, th, ("qt", i), &(totals.iter().find(|s| s.0 == c.total).map(|s| s.1.clone()).unwrap_or_default()), 110.0, |ui| {
                                    for (k, n) in &totals {
                                        if f::select_item(ui, th, &n, c.total == k.to_string()) { c.total = k.to_string(); }
                                    }
                                });
                            ui.add(egui::TextEdit::singleline(&mut c.criteria).desired_width(120.0));
                            ui.add(egui::TextEdit::singleline(&mut c.or_criteria).desired_width(100.0));
                            ui.add(egui::TextEdit::singleline(&mut c.alias).desired_width(100.0));
                            if w::icon_anchor(ui, th, "x", &t("Remove field")).clicked() {
                                remove = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(i) = remove {
                    q.design.columns.remove(i);
                }
                if let Some(first) = tables.iter().find(|x| q.design.tables.contains(&x.name)).and_then(|tb| tb.fields.first().map(|f| (tb.name.clone(), f.name.clone()))) {
                    if f::inline_button(ui, th, &t("Add field"), Kind::Tonal) {
                        q.design.columns.push(QueryColumn::new(&first.0, &first.1));
                    }
                }
                if let Ok(s) = self.ws.build_sql(&q.design) {
                    ui.label(egui::RichText::new(s).monospace().size(12.0).color(th.muted));
                }
            }
            if !q.error.is_empty() {
                ui.label(w::text(&q.error, 14.0, th.danger, Weight::SemiBold));
            }
            if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Save"), Kind::Filled)]) {
                if i == 1 {
                    let r = if q.sql_mode {
                        self.ws.save_query(&q.name, q.original.as_deref(), &q.sql, None)
                    } else {
                        self.ws.build_sql(&q.design).and_then(|s| self.ws.save_query(&q.name, q.original.as_deref(), &s, Some(&q.design)))
                    };
                    match r {
                        Ok(()) => {
                            self.query = Some(q.name.trim().to_string());
                            self.query_sheet = Sheet::default();
                            keep = false;
                        }
                        Err(e) => q.error = msg(&e),
                    }
                } else {
                    keep = false;
                }
            }
        });
        if keep && !out.dismissed {
            self.query_edit = Some(q);
        }
    }

    fn sources(&self) -> Vec<Source> {
        let mut v: Vec<Source> = self.ws.table_names().unwrap_or_default().iter().map(|n| Source::table(n)).collect();
        v.extend(self.ws.queries().unwrap_or_default().iter().map(|n| Source::query(n)));
        v
    }

    fn source_label(s: &Source) -> String {
        if s.kind == "table" { tf("Table: {name}", &[("name", &s.name)]) } else { tf("Query: {name}", &[("name", &s.name)]) }
    }

    fn form_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut fe) = self.form_edit.take() else { return };
        let mut keep = true;
        let sources = self.sources();
        let columns = self.ws.columns(&Source { kind: fe.def.source_kind.clone(), name: fe.def.source.clone() }).unwrap_or_default();
        let out = f::Dialog::new(egui::Id::new("folio-form"), &if fe.original.is_some() { t("Design") } else { t("New form") }).max_width(640.0).show(ctx, th, |ui| {
            f::field(ui, th, &t("Name"), &mut fe.name, "");
            f::field(ui, th, &t("Form title"), &mut fe.def.title, "");
            let cur = Source { kind: fe.def.source_kind.clone(), name: fe.def.source.clone() };
            ui.label(w::text(t("Based on"), 13.0, th.muted, Weight::Medium));
            f::select(ui, th, "fsrc", &(Self::source_label(&cur)), 300.0, |ui| {
                for s in &sources {
                    if f::select_item(ui, th, &(Self::source_label(s)), *s == cur) {
                        if let Ok(d) = self.ws.default_form(s) {
                            fe.def = FormDef { title: fe.def.title.clone(), ..d };
                        }
                    }
                }
            });
            let names = [t("1 column"), t("2 columns"), t("3 columns")];
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(i) = w::segmented(ui, th, &refs, (fe.def.columns.clamp(1, 3) - 1) as usize) {
                fe.def.columns = i as i64 + 1;
            }
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for c in &columns {
                    let mut on = fe.def.fields.iter().any(|x| x.name == c.name);
                    ui.horizontal(|ui| {
                        if check(ui, th, &mut on, &c.name) {
                            if on {
                                fe.def.fields.push(FormField { name: c.name.clone(), label: c.name.clone(), read_only: !c.editable });
                            } else {
                                fe.def.fields.retain(|x| x.name != c.name);
                            }
                        }
                        if let Some(fl) = fe.def.fields.iter_mut().find(|x| x.name == c.name) {
                            ui.add(egui::TextEdit::singleline(&mut fl.label).desired_width(200.0).hint_text(t("Label")));
                        }
                    });
                }
            });
            if !fe.error.is_empty() {
                ui.label(w::text(&fe.error, 14.0, th.danger, Weight::SemiBold));
            }
            if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Save design"), Kind::Filled)]) {
                if i == 1 {
                    match self.ws.save_form(&fe.name, fe.original.as_deref(), &fe.def) {
                        Ok(()) => {
                            self.form = Some(fe.name.trim().to_string());
                            self.record = 0;
                            self.record_key = None;
                            keep = false;
                        }
                        Err(e) => fe.error = msg(&e),
                    }
                } else {
                    keep = false;
                }
            }
        });
        if keep && !out.dismissed {
            self.form_edit = Some(fe);
        }
    }

    fn report_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut re) = self.report_edit.take() else { return };
        let mut keep = true;
        let sources = self.sources();
        let columns: Vec<String> = self.ws.columns(&Source { kind: re.def.source_kind.clone(), name: re.def.source.clone() }).unwrap_or_default().into_iter().map(|c| c.name).collect();
        let out = f::Dialog::new(egui::Id::new("folio-report"), &if re.original.is_some() { t("Design") } else { t("New report") }).max_width(640.0).show(ctx, th, |ui| {
            f::field(ui, th, &t("Name"), &mut re.name, "");
            f::field(ui, th, &t("Report title"), &mut re.def.title, "");
            let cur = Source { kind: re.def.source_kind.clone(), name: re.def.source.clone() };
            ui.label(w::text(t("Based on"), 13.0, th.muted, Weight::Medium));
            f::select(ui, th, "rsrc", &(Self::source_label(&cur)), 300.0, |ui| {
                for s in &sources {
                    if f::select_item(ui, th, &(Self::source_label(s)), *s == cur) {
                        if let Ok(d) = self.ws.default_report(s) {
                            re.def = ReportDef { title: re.def.title.clone(), ..d };
                        }
                    }
                }
            });
            let pick = |ui: &mut Ui, id: &str, label: &str, value: &mut String| {
                ui.horizontal(|ui| {
                    ui.label(label);
                    f::select(ui, th, id, &(if value.is_empty() { t("(none)") } else { value.clone() }), 0.0, |ui| {
                        if f::select_item(ui, th, &(t("(none)")), value.is_empty()) {
                            value.clear();
                        }
                        for c in &columns {
                            if f::select_item(ui, th, &c, *value == c.clone()) { *value = c.clone(); }
                        }
                    });
                });
            };
            pick(ui, "rgroup", &t("Group by"), &mut re.def.group_by);
            pick(ui, "rsort", &t("Sort by"), &mut re.def.sort_by);
            check(ui, th, &mut re.def.descending, &t("Largest first"));
            check(ui, th, &mut re.def.landscape, &t("Wide page (landscape)"));
            egui::Grid::new("rcols").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                ui.label(w::text(t("Column"), 13.0, th.muted, Weight::SemiBold));
                ui.label(w::text(t("Show"), 13.0, th.muted, Weight::SemiBold));
                ui.label(w::text(t("Add up"), 13.0, th.muted, Weight::SemiBold));
                ui.end_row();
                for c in &columns {
                    ui.label(c);
                    let mut on = re.def.columns.contains(c);
                    if tick(ui, th, &mut on) {
                        if on { re.def.columns.push(c.clone()) } else { re.def.columns.retain(|x| x != c) }
                    }
                    let mut sum = re.def.sum_columns.contains(c);
                    if tick(ui, th, &mut sum) {
                        if sum { re.def.sum_columns.push(c.clone()) } else { re.def.sum_columns.retain(|x| x != c) }
                    }
                    ui.end_row();
                }
            });
            if !re.error.is_empty() {
                ui.label(w::text(&re.error, 14.0, th.danger, Weight::SemiBold));
            }
            if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Save design"), Kind::Filled)]) {
                if i == 1 {
                    match self.ws.save_report(&re.name, re.original.as_deref(), &re.def) {
                        Ok(()) => {
                            self.report = Some(re.name.trim().to_string());
                            keep = false;
                        }
                        Err(e) => re.error = msg(&e),
                    }
                } else {
                    keep = false;
                }
            }
        });
        if keep && !out.dismissed {
            self.report_edit = Some(re);
        }
    }

    fn csv_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut c) = self.csv.take() else { return };
        let mut keep = true;
        let tables = self.ws.table_names().unwrap_or_default();
        let out = f::Dialog::new(egui::Id::new("folio-csv"), &t("Import CSV")).max_width(720.0).show(ctx, th, |ui| {
            ui.label(w::text(tf("{rows} found in {file}.", &[("rows", &plural(c.preview.total_rows, "row", None)),
                                                             ("file", &std::path::Path::new(&c.path).file_name().unwrap_or_default().to_string_lossy())]), 14.0, th.muted, Weight::Regular));
            if check(ui, th, &mut c.has_header, &t("The first row has the column names")) {
                if let Ok(p) = self.ws.preview_csv(&c.path, c.has_header) {
                    c.keep = vec![true; p.header.len()];
                    c.names = p.header.clone();
                    c.types = p.types.clone();
                    c.preview = p;
                }
            }
            let names = [t("A new table"), t("Add to “{table}”").replace("{table}", &t("Into"))];
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(i) = w::segmented(ui, th, &refs, usize::from(c.append)) {
                c.append = i == 1;
            }
            if c.append {
                f::select(ui, th, "into", &c.table.clone(), 0.0, |ui| {
                    for n in &tables {
                        if f::select_item(ui, th, &n, c.table == n.clone()) { c.table = n.clone(); }
                    }
                });
            } else {
                f::field(ui, th, &t("Table name"), &mut c.table, "");
                check(ui, th, &mut c.add_key, &t("Add an “id” field that counts up by itself"));
            }
            egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                egui::Grid::new("csvcols").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                    for h in ["Keep", "Field", "Type", "Example"] {
                        ui.label(w::text(t(h), 15.0, th.muted, Weight::SemiBold));
                    }
                    ui.end_row();
                    for i in 0..c.names.len() {
                        tick(ui, th, &mut c.keep[i]);
                        ui.add(egui::TextEdit::singleline(&mut c.names[i]).desired_width(160.0));
                        f::select(ui, th, ("ct", i), &(type_name(c.types[i])), 0.0, |ui| {
                            for ft in FIELD_TYPES {
                                if f::select_item(ui, th, &(type_name(ft)), c.types[i] == ft) { c.types[i] = ft; }
                            }
                        });
                        ui.label(c.preview.rows.first().and_then(|r| r.get(i)).cloned().unwrap_or_default());
                        ui.end_row();
                    }
                });
            });
            if !c.error.is_empty() {
                ui.label(w::text(&c.error, 14.0, th.danger, Weight::SemiBold));
            }
            if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Import"), Kind::Filled)]) {
                if i == 1 {
                    let spec = ImportSpec { path: c.path.clone(), table: c.table.clone(), has_header: c.has_header, add_key: c.add_key, append: c.append,
                        fields: (0..c.names.len()).filter(|i| c.keep[*i]).map(|i| ImportField { name: c.names[i].clone(), ftype: c.types[i], column: i,
                            currency: c.preview.currencies.get(i).cloned().unwrap_or_default() }).collect() };
                    match self.ws.import_csv(&spec) {
                        Ok(r) => {
                            self.table = Some(r.table.clone());
                            self.sheet = Sheet::default();
                            self.layout_dirty = true;
                            self.note = Some(tf("Saved {rows}.", &[("rows", &plural(r.rows, "row", None))]));
                            keep = false;
                        }
                        Err(e) => c.error = msg(&e),
                    }
                } else {
                    keep = false;
                }
            }
        });
        if keep && !out.dismissed {
            self.csv = Some(c);
        }
    }

    fn keys(&mut self, ui: &Ui) {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx().clone();
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::O) {
            self.open_dialog();
        }
        if pressed(Modifiers::COMMAND, Key::N) {
            self.new_dialog();
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
            let r = self.ws.redo();
            self.guard(r);
        } else if pressed(Modifiers::COMMAND, Key::Z) {
            let r = self.ws.undo();
            self.guard(r);
        }
        if self.page == Page::Tables && pressed(Modifiers::NONE, Key::Delete) && !self.sheet.selected.is_empty() {
            if let Some(n) = self.table.clone() {
                let ids = std::mem::take(&mut self.sheet.selected);
                let r = self.ws.delete_rows(&n, &ids);
                self.guard(r);
            }
        }
        for (i, (page, _, _)) in PAGES.iter().enumerate() {
            let key = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6][i];
            if pressed(Modifiers::COMMAND, key) && (self.ws.is_open() || *page == Page::Home) {
                self.page = *page;
            }
        }
    }

    /// screenshots + cli: pick a page's first object
    pub fn pick_first(&mut self, page: Page) {
        self.page = page;
        match page {
            Page::Queries => self.query = self.ws.queries().ok().and_then(|v| v.first().cloned()),
            Page::Forms => self.form = self.ws.forms().ok().and_then(|v| v.first().cloned()),
            Page::Reports => self.report = self.ws.reports().ok().and_then(|v| v.first().cloned()),
            _ => {}
        }
    }

    pub fn open_designer(&mut self) {
        if let Some(n) = self.table.clone() {
            self.design_table(&n);
        }
    }
}

fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), add).inner
}

#[allow(dead_code)]
fn unused(_: Color32) {}

/// kit check box (22 px, 44 hit) ; true = flipped <- egui checkbox ~14 px
fn tick(ui: &mut Ui, th: &Tokens, on: &mut bool) -> bool {
    let tapped = f::checkbox(ui, th, *on);
    if tapped {
        *on = !*on;
    }
    tapped
}

/// `tick` + label (tap either)
fn check(ui: &mut Ui, th: &Tokens, on: &mut bool, label: &str) -> bool {
    ui.horizontal(|ui| {
        let mut tapped = f::checkbox(ui, th, *on);
        tapped |= ui.add(egui::Label::new(w::text(label, 16.0, th.text, Weight::Regular)).sense(Sense::click())).clicked();
        if tapped {
            *on = !*on;
        }
        tapped
    }).inner
}
