//! main window: overview | chapters | digest | practice | glossary | cheatsheet | manual (= python `main_window.py` + `views/*` + `dialogs.py`)

use std::collections::{HashMap, HashSet};

use chrono::{Duration, NaiveDate, Timelike};
use egui::{Rect, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::{plural, t, tf};
use crate::application::errors::AppError;
use crate::application::library::LibraryService;
use crate::application::ports::KeyValueStore;
use crate::application::records::*;
use crate::application::study::StudyService;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/Quezka/bivouac";
pub const SCHOOL_BLUE: egui::Color32 = egui::Color32::from_rgb(0x00, 0x66, 0xff);
const GAP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    Chapters,
    Digest,
    Practice,
    Glossary,
    Cheatsheet,
    Manual,
    Settings,
}

const PAGES: [(Page, &str, &str); 7] = [(Page::Overview, "home", "Overview"), (Page::Chapters, "book-open", "Chapters"), (Page::Digest, "list", "Digest"),
                                        (Page::Practice, "checklist", "Practice"), (Page::Glossary, "file-text", "Glossary"),
                                        (Page::Cheatsheet, "code", "Cheatsheet"), (Page::Manual, "book", "Manual")];

const GRADES: [(Grade, &str, &str); 4] = [(Grade::Again, "Again", "Didn't know it: see it again in a moment"), (Grade::Hard, "Hard", "Got it, with effort"),
                                          (Grade::Good, "Good", "Knew it"), (Grade::Easy, "Easy", "Too easy: show it much later")];

fn kind_label(k: CardKind) -> String {
    t(match k {
        CardKind::Concept => "Key concept",
        CardKind::Term => "Glossary",
        CardKind::Question => "Self-check",
        CardKind::Custom => "My card",
    })
}

/// pdf page pictures (pdftoppm) ; supplied by main
pub type PageRenderer = Box<dyn Fn(&str, u32) -> Option<Vec<u8>>>;
pub type PageCounter = Box<dyn Fn(&str) -> u32>;

#[derive(Default)]
struct Practice {
    scope: String,
    cram: bool,
    choice_mode: bool,
    queue: Vec<CardRecord>,
    at: usize,
    shown: bool,
    done: usize,
    loaded: bool,
    choice: Option<ChoiceRecord>,
    picked: Option<usize>,
    right: usize,
    asked: usize,
}

pub struct BivouacWindow {
    pub study: StudyService,
    pub library: LibraryService,
    settings: Box<dyn KeyValueStore>,
    pub page: Page,
    pub pack: Option<String>,
    chapter: Option<String>,
    query: String,
    practice: Practice,
    problem: Option<String>,
    note: Option<String>,
    pack_form: Option<(Option<String>, PackInput, String)>,
    card_form: Option<CardInput>,
    confirm: Option<&'static str>,
    manual_page: u32,
    manual_pages: u32,
    pictures: HashMap<(String, u32), egui::TextureHandle>,
    /// chapter quiz answers shown: (chapter, question)
    answers: HashSet<(String, usize)>,
    render: PageRenderer,
    count: PageCounter,
}

fn message(e: &AppError) -> String {
    let mut s = t(&e.template);
    for (k, v) in &e.values {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

impl BivouacWindow {
    pub fn new(study: StudyService, library: LibraryService, settings: Box<dyn KeyValueStore>, render: PageRenderer, count: PageCounter) -> Self {
        let pack = library.active(&*settings).map(|p| p.id);
        BivouacWindow { study, library, settings, page: Page::Overview, pack, chapter: None, query: String::new(), practice: Practice::default(), problem: None,
                        note: None, pack_form: None, card_form: None, confirm: None, manual_page: 0, manual_pages: 0, pictures: HashMap::new(), answers: HashSet::new(), render, count }
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.settings.get(key)
    }

    fn fail(&mut self, e: AppError) {
        self.problem = Some(message(&e));
    }

    pub fn import(&mut self, path: &str) {
        match self.library.import_file(&*self.settings, path, true) {
            Ok(p) => {
                self.note = Some(format!("{}: {}", t("Pack ready"), p.title));
                self.pack = Some(p.id);
                self.practice = Practice::default();
                self.page = Page::Overview;
            }
            Err(e) => self.problem = Some(format!("{}\n{}", t("Couldn't import that"), message(&e))),
        }
    }

    fn choose_import(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title(t("Import a manual or a study pack")).add_filter(t("Manuals and packs"), &["pdf", "json"]).pick_file() {
            self.import(&p.display().to_string());
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        let dropped: Vec<String> = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().display().to_string()).collect());
        if let Some(p) = dropped.first() {
            self.import(p);
        }
        self.keys(ui);
        egui::Frame::new().fill(th.bg).inner_margin(egui::Margin::same(GAP as i8)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let wide = ui.available_width() >= 900.0;
            let side = if wide { 210.0 } else { 72.0 };
            ui.horizontal_top(|ui| {
                ui.allocate_ui(Vec2::new(side, ui.available_height()), |ui| {
                    ui.set_width(side);
                    ui.vertical(|ui| self.sidebar(ui, th, wide));
                });
                ui.add_space(GAP);
                ui.vertical(|ui| {
                    if self.pack.is_none() && self.page != Page::Settings {
                        self.welcome(ui, th);
                        return;
                    }
                    match self.page {
                        Page::Overview => self.overview(ui, th),
                        Page::Chapters => self.chapters(ui, th),
                        Page::Digest => self.digest(ui, th),
                        Page::Practice => self.practice(ui, th),
                        Page::Glossary => self.glossary(ui, th),
                        Page::Cheatsheet => self.cheatsheet(ui, th),
                        Page::Manual => self.manual(ui, th),
                        Page::Settings => self.settings_page(ui, th),
                    }
                });
            });
        });
        self.dialogs(ui.ctx(), th);
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens, labels: bool) {
        if labels {
            ui.label(w::text("Bivouac", 26.0, th.text, Weight::Bold));
            ui.label(w::text(self.library.branding(&*self.settings).school, 14.0, th.muted, Weight::Medium));
            ui.add_space(GAP);
        }
        let packs = self.library.packs();
        if packs.len() > 1 && labels {
            let current = packs.iter().find(|p| Some(&p.id) == self.pack.as_ref()).map(|p| p.title.clone()).unwrap_or_default();
            f::select(ui, th, "pack", &current, 190.0, |ui| {
                for p in &packs {
                    if f::select_item(ui, th, &p.title, Some(&p.id) == self.pack.as_ref()) {
                        let _ = self.library.set_active(&*self.settings, &p.id);
                        self.pack = Some(p.id.clone());
                        self.practice = Practice::default();
                    }
                }
            });
            ui.add_space(6.0);
        }
        for (page, glyph, name) in PAGES {
            let tapped = if labels { w::sidebar_item(ui, th, glyph, &t(name), self.page == page) } else { w::nav_item(ui, th, glyph, &t(name), self.page == page) };
            if tapped {
                self.page = page;
                self.query.clear();
            }
        }
        ui.add_space(GAP);
        let tapped = if labels { w::sidebar_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) } else { w::nav_item(ui, th, "settings", &t("Settings"), self.page == Page::Settings) };
        if tapped {
            self.page = Page::Settings;
        }
        let more = w::more_anchor(ui, th, &t("More"));
        f::menu(th, &more, |ui| {
            if f::menu_item(ui, th, Some("download"), &t("Import manual or pack…"), false) {
                self.choose_import();
            }
            if f::menu_item(ui, th, Some("add"), &t("New empty pack…"), false) {
                self.pack_form = Some((None, PackInput::default(), String::new()));
            }
            if let Some(id) = self.pack.clone() {
                if f::menu_item(ui, th, Some("edit"), &t("Edit pack details…"), false) {
                    if let Ok(o) = self.study.overview(&id) {
                        let p = o.pack;
                        self.pack_form = Some((Some(id.clone()), PackInput { title: p.title, event: p.event, event_date: p.event_date, subtitle: p.subtitle },
                                               p.event_date.map(|d| d.to_string()).unwrap_or_default()));
                    }
                }
                if f::menu_item(ui, th, Some("add"), &t("Add a card…"), false) {
                    self.card_form = Some(CardInput::default());
                }
                if f::menu_item(ui, th, Some("file-text"), &t("Attach original PDF…"), false) {
                    if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                        if let Err(e) = self.library.attach_source(&id, &p.display().to_string()) {
                            self.fail(e);
                        }
                    }
                }
                if f::menu_item(ui, th, Some("upload"), &t("Export pack…"), false) {
                    if let Some(p) = rfd::FileDialog::new().set_title(t("Export study pack")).set_file_name(format!("{id}.json")).add_filter("JSON", &["json"]).save_file() {
                        if let Err(e) = self.library.export(&id, &p.display().to_string()) {
                            self.fail(e);
                        }
                    }
                }
                if f::menu_item(ui, th, Some("reset"), &t("Reset progress…"), true) {
                    self.confirm = Some("reset");
                }
                if f::menu_item(ui, th, Some("delete"), &t("Delete pack…"), true) {
                    self.confirm = Some("delete");
                }
            }
            if f::menu_item(ui, th, None, &tf("Quit {app}", &[("app", "Bivouac")]), false) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }

    fn welcome(&mut self, ui: &mut Ui, th: &Tokens) {
        title(ui, th, &t("Pitch your first camp"), &t("Base camp for CTF study"));
        if w::empty_state(ui, th, "download", &t("Import a manual or a study pack"), Some(&t("Import manual or pack…"))) {
            self.choose_import();
        }
        ui.vertical_centered(|ui| {
            if f::inline_button(ui, th, &t("New empty pack…"), Kind::Text) {
                self.pack_form = Some((None, PackInput::default(), String::new()));
            }
        });
    }

    fn pack_id(&self) -> String {
        self.pack.clone().unwrap_or_default()
    }

    // ---- overview ----

    fn overview(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        let o = match self.study.overview(&id) {
            Ok(o) => o,
            Err(e) => {
                self.fail(e);
                self.pack = None;
                return;
            }
        };
        let hour = chrono::Local::now().hour();
        let greet = t(if hour < 12 { "Good morning" } else if hour < 18 { "Good afternoon" } else { "Good evening" });
        let sub = match (o.days_left, &o.pack.event_date) {
            (Some(d), Some(date)) if d < 0 => tf("{event} was {date}", &[("event", &o.pack.event), ("date", &date.to_string())]),
            (Some(d), _) => format!("{} · {}", o.pack.event, plural(d.max(0) as usize, "day", None)),
            _ => o.pack.title.clone(),
        };
        title(ui, th, &format!("{greet}!"), &sub);
        if let Some(n) = self.note.take() {
            ui.label(w::text(n, 16.0, th.accent, Weight::Medium));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, th, |ui| {
                ui.label(w::text(t("Flashcards"), 18.0, th.text, Weight::SemiBold));
                let line = if o.due + o.new == 0 { tf("All caught up · {answers} today", &[("answers", &o.reviewed_today.to_string())]) }
                           else { tf("{due} to review, {new} new", &[("due", &o.due.to_string()), ("new", &o.new.to_string())]) };
                ui.label(w::text(line, 22.0, th.text, Weight::Bold));
                ui.label(w::text(tf("{known} of {total} cards solid, {seen} seen", &[("known", &o.known.to_string()), ("total", &o.total.to_string()),
                                                                                    ("seen", &o.seen.to_string())]), 16.0, th.muted, Weight::Regular));
                if f::inline_button(ui, th, &t("Practice"), Kind::Filled) {
                    self.page = Page::Practice;
                    self.practice = Practice::default();
                }
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Last two weeks"), 18.0, th.text, Weight::SemiBold));
                // no answers -> empty state <- row of grey dashes read as broken chart
                if o.history.iter().all(|(_, n)| *n == 0) {
                    if w::empty_state(ui, th, "history", &t("No answers yet"), Some(&t("Practice"))) {
                        self.page = Page::Practice;
                        self.practice = Practice::default();
                    }
                    return;
                }
                let max = o.history.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 90.0), Sense::hover());
                let bw = rect.width() / o.history.len() as f32;
                for (i, (_, n)) in o.history.iter().enumerate() {
                    let h = (*n as f32 / max as f32) * 80.0;
                    let r = Rect::from_min_max(egui::pos2(rect.left() + i as f32 * bw + 3.0, rect.bottom() - h.max(2.0)), egui::pos2(rect.left() + (i + 1) as f32 * bw - 3.0, rect.bottom()));
                    ui.painter().rect_filled(r, 4.0, if *n > 0 { th.accent } else { th.border });
                }
                ui.label(w::text(format!("{} · {}", tf("{answers} in 14 days", &[("answers", &o.history.iter().map(|(_, n)| n).sum::<i64>().to_string())]),
                                         plural(o.streak as usize, "day", None)), 15.0, th.muted, Weight::Regular));
            });
            ui.add_space(GAP);
            card(ui, th, |ui| {
                ui.label(w::text(t("Chapters"), 18.0, th.text, Weight::SemiBold));
                ui.label(w::text(tf("{read} of {total} chapters read", &[("read", &o.chapters_read.to_string()), ("total", &o.chapters.len().to_string())]),
                                 16.0, th.muted, Weight::Regular));
                for c in &o.chapters {
                    let mut detail = tf("{known}/{cards} cards known", &[("known", &c.known.to_string()), ("cards", &c.cards.to_string())]);
                    if c.read {
                        detail = format!("{detail} · {}", t("read"));
                    }
                    if w::list_row(ui, th, if c.read { "check" } else { "book-open" }, &format!("{} · {}", c.id, c.title), &detail, true) {
                        self.chapter = Some(c.id.clone());
                        self.page = Page::Chapters;
                    }
                }
            });
        });
    }

    // ---- chapters ----

    fn chapters(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        let chapters = match self.study.chapters(&id) {
            Ok(c) => c,
            Err(e) => return self.fail(e),
        };
        title(ui, th, &t("Chapters"), "");
        if chapters.is_empty() {
            w::empty_state(ui, th, "book-open", &t("No chapters"), None);
            return;
        }
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let list_w = (area.width() * 0.34).clamp(240.0, 380.0);
        let left = Rect::from_min_size(area.min, Vec2::new(list_w, area.height()));
        let right = Rect::from_min_max(egui::pos2(left.right() + GAP, area.top()), area.max);
        for r in [left, right] {
            ui.painter().rect_filled(r, 20.0, th.surface);
            ui.painter().rect_stroke(r, 20.0, egui::Stroke::new(1.0, th.border.gamma_multiply(0.4)), egui::StrokeKind::Inside);
        }
        let chosen = self.chapter.clone().filter(|c| chapters.iter().any(|x| x.id == *c)).unwrap_or_else(|| chapters[0].id.clone());
        place(ui, left.shrink(16.0), |ui| {
            egui::ScrollArea::vertical().id_salt("chapter-list").auto_shrink([false, false]).show(ui, |ui| {
                for c in &chapters {
                    let detail = format!("{}{}", if c.part.is_empty() { String::new() } else { format!("{} · ", c.part) },
                                         tf("{seen} of {cards} cards seen, {known} known", &[("seen", &c.seen.to_string()), ("cards", &c.cards.to_string()),
                                                                                             ("known", &c.known.to_string())]));
                    if w::list_row_marked(ui, th, if c.read { "check" } else { "book-open" }, &format!("{} · {}", c.id, c.title), &detail, false, c.id == chosen) {
                        self.chapter = Some(c.id.clone());
                    }
                }
            });
        });
        let c = chapters.iter().find(|x| x.id == chosen).unwrap().clone();
        place(ui, right.shrink(16.0), |ui| {
            egui::ScrollArea::vertical().id_salt("chapter").auto_shrink([false, false]).show(ui, |ui| {
                ui.label(w::text(tf("Chapter {id}", &[("id", &c.id)]), 14.0, th.muted, Weight::SemiBold));
                ui.label(w::text(&c.title, 24.0, th.text, Weight::Bold));
                if !c.blurb.is_empty() {
                    ui.label(w::text(&c.blurb, 16.0, th.muted, Weight::Regular));
                }
                ui.horizontal_wrapped(|ui| {
                    if f::inline_button(ui, th, &if c.read { t("Mark as unread") } else { t("Mark as read") }, Kind::Tonal) {
                        if let Err(e) = self.study.set_read(&id, &c.id, !c.read) {
                            self.problem = Some(message(&e));
                        }
                    }
                    if c.cards > 0 && f::inline_button(ui, th, &t("Practise this chapter"), Kind::Filled) {
                        self.practice = Practice { scope: format!("{SCOPE_CHAPTER}{}", c.id), ..Default::default() };
                        self.page = Page::Practice;
                    }
                    if let Some(page) = c.page {
                        if self.library.source_path(&id).is_some() && f::inline_button(ui, th, &t("Open the manual at this chapter"), Kind::Text) {
                            self.manual_page = page;
                            self.page = Page::Manual;
                        }
                    }
                });
                if !c.summary.is_empty() {
                    heading(ui, th, &t("Digest"));
                    for s in &c.summary {
                        ui.label(w::text(format!("• {s}"), 16.0, th.text, Weight::Regular));
                    }
                }
                if !c.concepts.is_empty() {
                    heading(ui, th, &t("Key concepts"));
                    for k in &c.concepts {
                        ui.label(w::text(&k.term, 17.0, th.text, Weight::SemiBold));
                        ui.label(w::text(&k.meaning, 16.0, th.text, Weight::Regular));
                        if !k.example.is_empty() {
                            ui.label(w::text(tf("e.g. {example}", &[("example", &k.example)]), 15.0, th.muted, Weight::Regular));
                        }
                        ui.add_space(4.0);
                    }
                }
                if !c.quiz.is_empty() {
                    heading(ui, th, &t("Check yourself"));
                    for (i, q) in c.quiz.iter().enumerate() {
                        ui.label(w::text(format!("{}. {}", i + 1, q.question), 16.0, th.text, Weight::Medium));
                        let key = (c.id.clone(), i);
                        let open = self.answers.contains(&key);
                        if f::inline_button(ui, th, &if open { t("Hide answer") } else { t("Show answer") }, Kind::Tonal) {
                            if open {
                                self.answers.remove(&key);
                            } else {
                                self.answers.insert(key);
                            }
                        }
                        if open {
                            ui.label(w::text(&q.answer, 16.0, th.text, Weight::Regular));
                        }
                        ui.add_space(6.0);
                    }
                }
                if !c.sections.is_empty() {
                    heading(ui, th, &t("In the manual"));
                    for s in &c.sections {
                        ui.horizontal(|ui| {
                            ui.label(w::text(&s.title, 16.0, th.text, Weight::Regular));
                            if let (Some(p), true) = (s.page, self.library.source_path(&id).is_some()) {
                                if w::tool_button(ui, th, Some("file-text"), &tf("Page {number}", &[("number", &(p + 1).to_string())]), false).clicked() {
                                    self.manual_page = p;
                                    self.page = Page::Manual;
                                }
                            }
                        });
                    }
                }
                if !c.resources.is_empty() {
                    heading(ui, th, &t("Note"));
                    for r in &c.resources {
                        ui.label(w::text(format!("• {r}"), 16.0, th.muted, Weight::Regular));
                    }
                }
            });
        });
    }

    // ---- digest ----

    fn digest(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        title(ui, th, &t("Digest"), "");
        ui.set_max_width(ui.available_width().min(820.0));
        f::search(ui, th, &mut self.query, &t("Search the whole manual"));
        let d = match self.study.digest(&id, &self.query) {
            Ok(d) => d,
            Err(e) => return self.fail(e),
        };
        if !self.query.trim().is_empty() {
            ui.label(w::text(tf("{matching} of {total} chapters match · {terms}", &[("matching", &d.chapters.len().to_string()), ("total", &d.total_chapters.to_string()),
                                                                                  ("terms", &plural(d.chapters.iter().map(|c| c.concepts.len()).sum(), "term", None))]),
                             15.0, th.muted, Weight::Regular));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if d.chapters.is_empty() {
                let (glyph, line) = if self.query.trim().is_empty() { ("list", t("Nothing to skim")) } else { ("search", t("Nothing matches. Try fewer words.")) };
                w::empty_state(ui, th, glyph, &line, None);
            }
            for c in &d.chapters {
                card(ui, th, |ui| {
                    ui.label(w::text(format!("{} · {}", c.id, c.title), 17.0, th.text, Weight::SemiBold));
                    for s in &c.takeaways {
                        ui.label(w::text(format!("• {s}"), 16.0, th.text, Weight::Regular));
                    }
                    for k in &c.concepts {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.label(w::text(&k.term, 16.0, th.text, Weight::SemiBold));
                            ui.label(w::text(format!(" — {}", k.meaning), 16.0, th.text, Weight::Regular));
                        });
                    }
                });
            }
        });
    }

    // ---- practice ----

    fn practice(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        title(ui, th, &t("Practice"), &t("Flashcards come back just before you'd forget them"));
        ui.set_max_width(ui.available_width().min(820.0));
        let scopes = self.study.scopes(&id).unwrap_or_default();
        if self.practice.scope.is_empty() {
            self.practice.scope = SCOPE_ALL.into();
        }
        ui.horizontal_wrapped(|ui| {
            let current = scopes.iter().find(|s| s.key == self.practice.scope).map(|s| t(&s.label)).unwrap_or_else(|| t("Everything"));
            f::select(ui, th, "scope", &current, 300.0, |ui| {
                for s in &scopes {
                    let label = format!("{} · {}", t(&s.label), tf("{due} due", &[("due", &s.due.to_string())]));
                    if f::select_item(ui, th, &label, s.key == self.practice.scope) {
                        self.practice = Practice { scope: s.key.clone(), choice_mode: self.practice.choice_mode, ..Default::default() };
                    }
                }
            });
            // modes = segmented (one of two) ; cram stays chip (on/off)
            let modes = [t("Flashcards"), t("Multiple choice")];
            let refs: Vec<&str> = modes.iter().map(String::as_str).collect();
            ui.allocate_ui(Vec2::new(ui.available_width().min(380.0), 48.0), |ui| {
                if let Some(i) = w::segmented(ui, th, &refs, usize::from(self.practice.choice_mode)) {
                    if (i == 1) != self.practice.choice_mode {
                        self.practice = Practice { scope: self.practice.scope.clone(), choice_mode: i == 1, ..Default::default() };
                    }
                }
            });
            if !self.practice.choice_mode && w::filter_chip(ui, th, &t("Cram"), self.practice.cram) {
                self.practice = Practice { scope: self.practice.scope.clone(), cram: !self.practice.cram, ..Default::default() };
            }
        });
        ui.add_space(GAP);
        if self.practice.choice_mode {
            return self.drill(ui, th, &id);
        }
        if !self.practice.loaded {
            match self.study.queue(&id, &self.practice.scope, self.practice.cram) {
                Ok(q) => self.practice.queue = q,
                Err(e) => return self.fail(e),
            }
            self.practice.loaded = true;
            self.practice.at = 0;
        }
        let Some(cardr) = self.practice.queue.get(self.practice.at).cloned() else {
            card(ui, th, |ui| {
                ui.label(w::text(if self.practice.done > 0 { t("Nice work!") } else { t("All caught up") }, 22.0, th.text, Weight::Bold));
                if f::inline_button(ui, th, &t("Cram this set anyway"), Kind::Tonal) {
                    self.practice = Practice { scope: self.practice.scope.clone(), cram: true, ..Default::default() };
                }
            });
            return;
        };
        let left = self.practice.queue.len() - self.practice.at;
        ui.label(w::text(tf("{left} left · {done} done", &[("left", &left.to_string()), ("done", &self.practice.done.to_string())]), 15.0, th.muted, Weight::Medium));
        let fraction = self.practice.done as f32 / (left + self.practice.done).max(1) as f32;
        w::progress(ui, th, egui::Id::new("practice-progress"), fraction, th.accent, 8.0);
        ui.add_space(GAP);
        card(ui, th, |ui| {
            ui.label(w::text(format!("{}{}", kind_label(cardr.kind), if cardr.chapter_title.is_empty() { String::new() } else { format!(" · {}", cardr.chapter_title) }),
                             15.0, th.accent, Weight::SemiBold));
            ui.label(w::text(&cardr.front, 22.0, th.text, Weight::Bold));
            ui.add_space(8.0);
            if self.practice.shown {
                ui.separator();
                ui.label(w::text(&cardr.back, 17.0, th.text, Weight::Regular));
                if !cardr.detail.is_empty() {
                    ui.label(w::text(tf("e.g. {example}", &[("example", &cardr.detail)]), 16.0, th.muted, Weight::Regular));
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for (i, (g, label, tip)) in GRADES.iter().enumerate() {
                        let kind = if i == 0 { Kind::Danger } else if i == 2 { Kind::Filled } else { Kind::Tonal };
                        if f::inline_button(ui, th, &format!("{} ({})", t(label), i + 1), kind) {
                            self.grade(&id, &cardr.id, *g);
                        }
                        let _ = tip;
                    }
                });
            } else {
                ui.label(w::text(t("Answer in your head (or out loud) before you peek."), 16.0, th.muted, Weight::Regular));
                if f::inline_button(ui, th, &format!("{} (Space)", t("Answer")), Kind::Filled) {
                    self.practice.shown = true;
                }
            }
        });
    }

    fn grade(&mut self, id: &str, card: &str, g: Grade) {
        match self.study.grade(id, card, g) {
            Ok(_) => {
                if g == Grade::Again {
                    // see it again later in this round
                    let c = self.practice.queue[self.practice.at].clone();
                    self.practice.queue.push(c);
                }
                self.practice.at += 1;
                self.practice.done += 1;
                self.practice.shown = false;
            }
            Err(e) => self.fail(e),
        }
    }

    fn drill(&mut self, ui: &mut Ui, th: &Tokens, id: &str) {
        if self.practice.choice.is_none() {
            match self.study.choice(id, &self.practice.scope) {
                Ok(Some(c)) => self.practice.choice = Some(c),
                Ok(None) => {
                    w::empty_state(ui, th, "checklist", &t("Nothing to drill"), None);
                    return;
                }
                Err(e) => return self.fail(e),
            }
            self.practice.picked = None;
        }
        let q = self.practice.choice.clone().unwrap();
        ui.label(w::text(tf("{right} of {total} right this round", &[("right", &self.practice.right.to_string()), ("total", &self.practice.asked.to_string())]),
                         15.0, th.muted, Weight::Medium));
        card(ui, th, |ui| {
            ui.label(w::text(format!("{} · {}", t("Pick the term the definition describes"), q.chapter_title), 15.0, th.accent, Weight::SemiBold));
            ui.label(w::text(&q.prompt, 19.0, th.text, Weight::SemiBold));
            ui.add_space(8.0);
            for (i, opt) in q.options.iter().enumerate() {
                let kind = match self.practice.picked {
                    Some(_) if i == q.answer => Kind::Filled,
                    Some(p) if p == i => Kind::Danger,
                    _ => Kind::Tonal,
                };
                if f::inline_button(ui, th, &format!("{}. {opt}", i + 1), kind) && self.practice.picked.is_none() {
                    self.practice.picked = Some(i);
                    self.practice.asked += 1;
                    let right = i == q.answer;
                    if right {
                        self.practice.right += 1;
                    }
                    if let Err(e) = self.study.answer_choice(id, &q.card_id, right) {
                        self.problem = Some(message(&e));
                    }
                }
            }
            if let Some(p) = self.practice.picked {
                ui.label(w::text(if p == q.answer { t("Right!") } else { format!("{} → {}", t("Answer"), q.options[q.answer]) }, 16.0,
                                 if p == q.answer { th.success } else { th.danger }, Weight::SemiBold));
                if f::inline_button(ui, th, &t("Next question"), Kind::Filled) {
                    self.practice.choice = None;
                }
            }
        });
    }

    // ---- reference ----

    fn glossary(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        title(ui, th, &t("Glossary"), "");
        ui.set_max_width(ui.available_width().min(820.0));
        f::search(ui, th, &mut self.query, &t("Search terms and definitions"));
        let terms = self.study.glossary(&id, &self.query).unwrap_or_default();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if terms.is_empty() {
                // empty pack != no match
                if self.query.trim().is_empty() {
                    if w::empty_state(ui, th, "book", &t("No terms in this pack"), Some(&t("Add a card…"))) {
                        self.card_form = Some(CardInput::default());
                    }
                } else {
                    w::empty_state(ui, th, "search", &t("Nothing matches your search."), None);
                }
                return;
            }
            card(ui, th, |ui| {
                for term in &terms {
                    ui.label(w::text(&term.term, 17.0, th.text, Weight::SemiBold));
                    ui.label(w::text(&term.definition, 16.0, th.text, Weight::Regular));
                    ui.add_space(6.0);
                }
            });
        });
    }

    fn cheatsheet(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        title(ui, th, &t("Cheatsheet"), "");
        ui.set_max_width(ui.available_width().min(820.0));
        f::search(ui, th, &mut self.query, &t("Search commands, tools, flags"));
        let groups = self.study.cheatsheet(&id, &self.query).unwrap_or_default();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if groups.is_empty() {
                w::empty_state(ui, th, "search", &t("Nothing matches"), None);
            }
            let mut section = String::new();
            for g in &groups {
                if g.section != section {
                    section = g.section.clone();
                    heading(ui, th, &section);
                }
                card(ui, th, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(w::text(&g.title, 16.0, th.text, Weight::SemiBold));
                        if w::tool_button(ui, th, Some("copy"), &t("Copy all"), false).clicked() {
                            ui.ctx().copy_text(g.lines.join("\n"));
                        }
                    });
                    for l in &g.lines {
                        ui.label(egui::RichText::new(l).monospace().size(15.0).color(th.text));
                    }
                });
            }
        });
    }

    fn manual(&mut self, ui: &mut Ui, th: &Tokens) {
        let id = self.pack_id();
        let Some(pdf) = self.library.source_path(&id) else {
            title(ui, th, &t("Manual"), &t("No manual attached"));
            if f::inline_button(ui, th, &t("Attach original PDF…"), Kind::Tonal) {
                if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                    if let Err(e) = self.library.attach_source(&id, &p.display().to_string()) {
                        self.fail(e);
                    }
                }
            }
            return;
        };
        if self.manual_pages == 0 {
            self.manual_pages = (self.count)(&pdf);
        }
        let total = self.manual_pages.max(1);
        ui.horizontal(|ui| {
            ui.label(w::text(t("Manual"), 26.0, th.text, Weight::Bold));
            ui.add_space(20.0);
            if w::tool_button(ui, th, Some("chevron-left"), "", false).clicked() && self.manual_page > 0 {
                self.manual_page -= 1;
            }
            // page n of total as text ; chevrons + PageUp/Down move <- raw DragValue tiny
            ui.label(w::text(format!("{} {}", self.manual_page + 1, tf("of {total}", &[("total", &total.to_string())])), 16.0, th.text, Weight::Medium));
            if w::tool_button(ui, th, Some("chevron-right"), "", false).clicked() && self.manual_page + 1 < total {
                self.manual_page += 1;
            }
            if f::inline_button(ui, th, &t("Open in manual"), Kind::Text) {
                let _ = open::that(&pdf);
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::PageDown)) && self.manual_page + 1 < total {
            self.manual_page += 1;
        }
        if ui.input(|i| i.key_pressed(egui::Key::PageUp)) && self.manual_page > 0 {
            self.manual_page -= 1;
        }
        let key = (pdf.clone(), self.manual_page);
        if !self.pictures.contains_key(&key) {
            if let Some(png) = (self.render)(&pdf, self.manual_page) {
                if let Ok(img) = image::load_from_memory(&png) {
                    let rgba = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba);
                    let tex = ui.ctx().load_texture(format!("page-{}", self.manual_page), ci, Default::default());
                    if self.pictures.len() > 12 {
                        self.pictures.clear();
                    }
                    self.pictures.insert(key.clone(), tex);
                }
            }
        }
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| match self.pictures.get(&key) {
            Some(tex) => {
                let w_ = ui.available_width().min(1100.0);
                let size = tex.size_vec2();
                ui.image((tex.id(), Vec2::new(w_, w_ * size.y / size.x)));
            }
            None => {
                ui.label(w::text(t("Reading PDFs needs pdftotext (install the poppler-utils package)."), 16.0, th.muted, Weight::Regular));
            }
        });
    }

    // ---- settings + dialogs ----

    fn settings_page(&mut self, ui: &mut Ui, th: &Tokens) {
        title(ui, th, &t("Settings"), &format!("Bivouac {VERSION}"));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(760.0)); // bare val widens narrow window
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
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Flashcards")), |ui| {
                let n = self.study.new_per_day();
                ui.horizontal(|ui| {
                    ui.label(w::text(t("New cards a day"), 16.0, th.text, Weight::Medium));
                    ui.add_space(8.0);
                    if w::icon_button(ui, th, "minus", th.text) && n > 0 {
                        self.study.set_new_per_day(n.saturating_sub(5));
                    }
                    ui.label(w::text(n.to_string(), 17.0, th.text, Weight::SemiBold));
                    if w::icon_button(ui, th, "plus", th.text) && n < 500 {
                        self.study.set_new_per_day((n + 5).min(500));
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
                    let lang = quezka_kit::i18n::Lang::from_code(codes[i]).unwrap_or_else(|| quezka_kit::i18n::init("BIVOUAC_LANG", ""));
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
            ui.add_space(GAP);
            let b = self.library.branding(&**s);
            w::settings_card(ui, th, Some(&t("School")), |ui| {
                let (mut school, mut place) = (b.school.clone(), b.place.clone());
                let r1 = f::field(ui, th, &t("Name"), &mut school, "");
                let r2 = f::field(ui, th, &t("Competition"), &mut place, "");
                if r1.changed() || r2.changed() {
                    self.library.set_branding(&**s, &BrandingInput { school, place, logo: b.logo.clone() });
                }
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context, th: &Tokens) {
        if let Some(text) = self.problem.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("bivouac-problem"), &t("Something went wrong"), |ui| {
                ui.label(w::text(&text, 16.0, th.text, Weight::Regular));
                if f::dialog_buttons(ui, th, &[("OK", Kind::Filled)]).is_some() {
                    self.problem = None;
                }
            });
            if out.dismissed {
                self.problem = None;
            }
        }
        if let Some((pid, mut input, mut date)) = self.pack_form.take() {
            let mut keep = true;
            let out = f::dialog(ctx, th, egui::Id::new("bivouac-pack"), &if pid.is_some() { t("Edit pack") } else { t("New study pack") }, |ui| {
                f::field(ui, th, &t("Name"), &mut input.title, &t("Pack name, e.g. OliCyber 2027"));
                f::field(ui, th, &t("Competition"), &mut input.event, &t("Competition, e.g. Cybearly 2027 finals"));
                f::field(ui, th, &t("Competition day"), &mut date, "2027-03-14");
                ui.horizontal_wrapped(|ui| {
                    let today = chrono::Local::now().date_naive();
                    for (label, days) in [(t("In 2 weeks"), 14), (t("In a month"), 30), (t("In 3 months"), 91)] {
                        if w::filter_chip(ui, th, &label, date == (today + Duration::days(days)).to_string()) {
                            date = (today + Duration::days(days)).to_string();
                        }
                    }
                });
                if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Text), (&if pid.is_some() { t("Save") } else { t("Create") }, Kind::Filled)]) {
                    if i == 1 {
                        input.event_date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok();
                        let r = match &pid {
                            Some(p) => self.library.update(p, &input),
                            None => self.library.create(&*self.settings, &input),
                        };
                        match r {
                            Ok(rec) => {
                                self.pack = Some(rec.id);
                                keep = false;
                            }
                            Err(e) => self.problem = Some(message(&e)),
                        }
                    } else {
                        keep = false;
                    }
                }
            });
            if keep && !out.dismissed {
                self.pack_form = Some((pid, input, date));
            }
        }
        if let Some(mut input) = self.card_form.take() {
            let mut keep = true;
            let id = self.pack_id();
            let chapters = self.study.chapters(&id).unwrap_or_default();
            let out = f::dialog(ctx, th, egui::Id::new("bivouac-card"), &t("New card"), |ui| {
                f::field(ui, th, &t("New card"), &mut input.front, &t("Question or term, e.g. What does nmap -sS do?"));
                f::area(ui, th, &t("Answer"), &mut input.back, "", 3);
                let current = chapters.iter().find(|c| c.id == input.chapter_id).map(|c| c.title.clone()).unwrap_or_else(|| t("No chapter"));
                f::select(ui, th, "card-chapter", &current, 0.0, |ui| {
                    if f::select_item(ui, th, &(t("No chapter")), input.chapter_id.is_empty()) {
                        input.chapter_id.clear();
                    }
                    for c in &chapters {
                        if f::select_item(ui, th, &(format!("{} · {}", c.id, c.title)), input.chapter_id == c.id) {
                            input.chapter_id = c.id.clone();
                        }
                    }
                });
                if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Text), (&t("Add card"), Kind::Filled)]) {
                    if i == 1 {
                        match self.library.add_card(&id, &input) {
                            Ok(_) => keep = false,
                            Err(e) => self.problem = Some(message(&e)),
                        }
                    } else {
                        keep = false;
                    }
                }
            });
            if keep && !out.dismissed {
                self.card_form = Some(input);
            }
        }
        if let Some(what) = self.confirm {
            let id = self.pack_id();
            let (head, body) = if what == "reset" { (t("Reset progress"), t("Every answer for this pack is forgotten. Cards stay."))
                                 } else { (t("Delete pack"), t("The pack and its progress leave this computer. This can't be undone.")) };
            let out = f::dialog(ctx, th, egui::Id::new("bivouac-confirm"), &head, |ui| {
                ui.label(w::text(body, 16.0, th.text, Weight::Regular));
                if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Close"), Kind::Text), (&head, Kind::Danger)]) {
                    if i == 1 {
                        let r = if what == "reset" { self.study.reset_progress(&id) } else { self.library.delete(&*self.study.progress, &id) };
                        if let Err(e) = r {
                            self.problem = Some(message(&e));
                        }
                        if what == "delete" {
                            self.pack = self.library.active(&*self.settings).map(|p| p.id);
                        }
                        self.practice = Practice::default();
                    }
                    self.confirm = None;
                }
            });
            if out.dismissed {
                self.confirm = None;
            }
        }
    }

    fn keys(&mut self, ui: &Ui) {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx().clone();
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::O) {
            self.choose_import();
        }
        for (i, (page, _, _)) in PAGES.iter().enumerate() {
            let key = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7][i];
            if pressed(Modifiers::COMMAND, key) {
                self.page = *page;
            }
        }
        if self.page != Page::Practice || self.practice.choice_mode {
            return;
        }
        let id = self.pack_id();
        if !self.practice.shown {
            if pressed(Modifiers::NONE, Key::Space) || pressed(Modifiers::NONE, Key::Enter) {
                self.practice.shown = true;
            }
        } else if let Some(c) = self.practice.queue.get(self.practice.at).map(|c| c.id.clone()) {
            for (k, g) in [(Key::Num1, Grade::Again), (Key::Num2, Grade::Hard), (Key::Num3, Grade::Good), (Key::Num4, Grade::Easy)] {
                if pressed(Modifiers::NONE, k) {
                    self.grade(&id, &c, g);
                }
            }
        }
    }
}

fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), add).inner
}

fn title(ui: &mut Ui, th: &Tokens, text: &str, sub: &str) {
    ui.label(w::text(text, 26.0, th.text, Weight::Bold));
    if !sub.is_empty() {
        ui.label(w::text(sub, 15.0, th.muted, Weight::Medium));
    }
    ui.add_space(6.0);
}

fn heading(ui: &mut Ui, th: &Tokens, text: &str) {
    ui.add_space(10.0);
    ui.label(w::text(text, 18.0, th.text, Weight::SemiBold));
}

fn card(ui: &mut Ui, th: &Tokens, add: impl FnOnce(&mut Ui)) {
    w::card(ui, th, |ui| {
        ui.vertical(add);
    });
}
