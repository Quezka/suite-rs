//! notes: list grouped by class | notebook + topic, markdown editor + format bar, autosave (= python `views/notes.py`)
//! pictures: file picker, paste from clipboard, drop a file; shown in the preview
//! topic rename (= python menu on a group: tap the group head)
//! ligature diagrams: "Edit in Ligature" under a diagram picture, file polled each second, saves taken back
//! pdf export (`note_pdf.rs`)

use egui::text::{CCursor, CCursorRange};
use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::common::{page_title, Notice};
use super::i18n::{t, tf};
use crate::application::services::Services;

const AUTOSAVE_SECONDS: f64 = 1.5;
const EDITOR: &str = "quire-note-editor";

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Scope {
    #[default]
    All,
    Course(i64),
    Notebook(i64),
}

/// what the editor holds; saved when `dirty` + idle | note switch | page leave
#[derive(Clone, Default)]
struct Draft {
    id: Option<i64>,
    body: String,
    course_id: Option<i64>,
    notebook_id: Option<i64>,
    topic: String,
    pinned: bool,
}

#[derive(Default)]
pub struct NotesPage {
    search: String,
    scope: Scope,
    draft: Option<Draft>,
    dirty: bool,
    edited_at: f64,
    preview: bool,
    notice: Notice,
    deleted: Option<Draft>,
    new_notebook: Option<String>,
    started: bool,
    pictures: super::note_images::Pictures,
    /// Ctrl+F from anywhere
    pub focus_search: bool,
    /// notebook being edited: (id, name, colour, asking to delete)
    notebook_edit: Option<(i64, String, String, bool)>,
    /// (course, notebook, old topic, new name)
    renaming: Option<(Option<i64>, Option<i64>, String, String)>,
    /// diagrams open in ligature: (file, picture uid, last seen change)
    diagrams: Vec<(std::path::PathBuf, String, Option<std::time::SystemTime>)>,
    diagrams_checked: f64,
    /// phone: editor shown full page (list hidden) ; back -> list
    phone_editor: bool,
}

/// wrap selection in `mark` | prefix current lines with `prefix`
fn apply_format(body: &mut String, range: (usize, usize), wrap: Option<&str>, prefix: Option<&str>) -> (usize, usize) {
    let chars: Vec<char> = body.chars().collect();
    let (a, b) = (range.0.min(range.1).min(chars.len()), range.0.max(range.1).min(chars.len()));
    if let Some(m) = wrap {
        let n = m.chars().count();
        let mid: String = chars[a..b].iter().collect();
        let out: String = chars[..a].iter().collect::<String>() + m + &mid + m + &chars[b..].iter().collect::<String>();
        *body = out;
        return (a + n, b + n);
    }
    let p = prefix.unwrap_or_default();
    let start = chars[..a].iter().rposition(|c| *c == '\n').map(|i| i + 1).unwrap_or(0);
    let lines: Vec<String> = body.split('\n').map(String::from).collect();
    let (mut out, mut at, mut first_shift, mut added) = (Vec::new(), 0usize, 0i64, 0i64);
    for line in lines {
        let len = line.chars().count();
        if at >= start && at <= b {
            // heading levels replace each other
            let rest = if p.starts_with('#') { line.trim_start_matches('#').trim_start().to_string() } else { line.clone() };
            let delta = p.chars().count() as i64 - (len - rest.chars().count()) as i64;
            if at == start {
                first_shift = delta;
            }
            added += delta;
            out.push(format!("{p}{rest}"));
        } else {
            out.push(line);
        }
        at += len + 1;
    }
    *body = out.join("\n");
    ((a as i64 + first_shift).max(0) as usize, (b as i64 + added).max(0) as usize)
}

impl NotesPage {
    /// show this note (class notes from Today | Week)
    pub fn open(&mut self, s: &Services, id: i64) {
        self.phone_editor = true;
        self.flush(s);
        self.load(s, id);
        self.preview = false;
    }

    fn load(&mut self, s: &Services, id: i64) {
        if let Ok(n) = s.notes.note(id) {
            self.draft = Some(Draft { id: n.id, body: n.body, course_id: n.course_id, notebook_id: n.notebook_id, topic: n.topic, pinned: n.pinned });
            self.dirty = false;
        }
    }

    /// write the draft now (note switch, page leave, quit)
    pub fn flush(&mut self, s: &Services) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some(d) = self.draft.as_mut() else { return };
        let r = match d.id {
            Some(id) => s.notes.update(id, &d.body, d.course_id, d.pinned, &d.topic, d.notebook_id).map(|_| ()),
            None if d.body.trim().is_empty() => Ok(()),
            None => s.notes.create(&d.body, d.course_id, &d.topic, d.notebook_id).map(|n| d.id = n.id),
        };
        if let Err(e) = r {
            self.notice.fail(t(&e.to_string()));
        }
    }

    pub fn new_note(&mut self, s: &Services) {
        self.phone_editor = true;
        self.flush(s);
        let (course_id, notebook_id) = match self.scope {
            Scope::Course(c) => (Some(c), None),
            Scope::Notebook(n) => (None, Some(n)),
            Scope::All => (None, None),
        };
        self.draft = Some(Draft { course_id, notebook_id, ..Default::default() });
        self.preview = false;
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, _count: u64) {
        let now = ui.input(|i| i.time);
        self.rename_dialog(ui, th, s);
        self.notebook_dialog(ui, th, s);
        if !self.diagrams.is_empty() && now - self.diagrams_checked >= 1.0 {
            // ligature replaces the whole file on save: compare its time
            self.diagrams_checked = now;
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            for (path, uid, seen) in &mut self.diagrams {
                let modified = std::fs::metadata(&*path).and_then(|m| m.modified()).ok();
                if modified.is_some() && modified != *seen {
                    *seen = modified;
                    match s.notes.diagram_saved(uid, path, &*s.diagrams) {
                        Ok(true) => {
                            self.pictures.forget(uid);
                            self.notice.say(t("Diagram updated from Ligature."));
                        }
                        Ok(false) => {}
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
            }
        }
        if self.dirty {
            if now - self.edited_at > AUTOSAVE_SECONDS {
                self.flush(s);
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) {
            self.new_note(s);
        }
        let (course, notebook) = match self.scope {
            Scope::Course(c) => (Some(c), None),
            Scope::Notebook(n) => (None, Some(n)),
            Scope::All => (None, None),
        };
        let groups = s.notes.grouped(&self.search, course, notebook).unwrap_or_default();
        if !self.started {
            self.started = true;
            if let Some(first) = groups.first().and_then(|g| g.notes.first()) {
                self.load(s, first.id);
            }
        }
        let found: usize = groups.iter().map(|g| g.notes.len()).sum();
        super::common::header_row(ui, |ui| {
            let sub = if self.search.trim().is_empty() { String::new() } else { tf("{notes} found", &[("notes", &found.to_string())]) };
            ui.vertical(|ui| page_title(ui, th, &t("Notes"), &sub));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("New note"), Kind::Filled) {
                    self.new_note(s);
                }
            });
        });
        self.notice.ui(ui, th);
        ui.add_space(8.0);
        let wide = ui.available_width() > 760.0;
        if wide {
            ui.horizontal_top(|ui| {
                let h = ui.available_height();
                ui.allocate_ui_with_layout(egui::Vec2::new(320.0, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(320.0);
                    egui::ScrollArea::vertical().id_salt("notes-list").auto_shrink([false, false]).show(ui, |ui| self.list(ui, th, s, &groups));
                });
                ui.vertical(|ui| self.editor(ui, th, s, now));
            });
        } else if ui.available_width() < 600.0 {
            // phone: list | one note full page (= android notes apps)
            if self.phone_editor && self.draft.is_some() {
                if f::inline_button(ui, th, &format!("← {}", t("Notes")), Kind::Text) {
                    self.phone_editor = false;
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.editor(ui, th, s, now));
            } else {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.list(ui, th, s, &groups));
            }
        } else {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.editor(ui, th, s, now);
                self.list(ui, th, s, &groups);
            });
        }
    }

    fn list(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, groups: &[crate::application::notes::NoteGroup]) {
        let found: usize = groups.iter().map(|g| g.notes.len()).sum();
        w::card(ui, th, |ui| {
            let r = f::search(ui, th, &mut self.search, &t("Search notes"));
            if std::mem::take(&mut self.focus_search) {
                r.request_focus();
            }
            ui.add_space(6.0);
            // scope = one dropdown (was 2-3 wrapped rows of chips)
            let courses = s.timetable.courses().unwrap_or_default();
            let notebooks = s.notes.notebooks().unwrap_or_default();
            let current = match self.scope {
                Scope::All => t("All notes"),
                Scope::Course(id) => courses.iter().find(|c| c.id == Some(id)).map(|c| c.name.clone()).unwrap_or_else(|| t("All notes")),
                Scope::Notebook(id) => notebooks.iter().find(|(nb, _)| nb.id == Some(id)).map(|(nb, _)| nb.name.clone()).unwrap_or_else(|| t("All notes")),
            };
            // dropdown + notebook/pdf icons on one line
            ui.horizontal(|ui| {
            f::select(ui, th, "notes-scope", &current, -140.0, |ui| {
                if f::select_item(ui, th, &t("All notes"), self.scope == Scope::All) {
                    self.scope = Scope::All;
                }
                for c in &courses {
                    if let Some(id) = c.id {
                        if f::select_item(ui, th, &c.name, self.scope == Scope::Course(id)) {
                            self.scope = Scope::Course(id);
                        }
                    }
                }
                for (nb, n) in &notebooks {
                    if let Some(id) = nb.id {
                        if f::select_item(ui, th, &format!("{} ({n})", nb.name), self.scope == Scope::Notebook(id)) {
                            self.scope = Scope::Notebook(id);
                        }
                    }
                }
            });
                if let Scope::Notebook(id) = self.scope {
                    if w::icon_anchor(ui, th, "edit", &t("Edit notebook…")).clicked() {
                        if let Some((nb, _)) = s.notes.notebooks().unwrap_or_default().into_iter().find(|(nb, _)| nb.id == Some(id)) {
                            self.notebook_edit = Some((id, nb.name, nb.color, false));
                        }
                    }
                }
                if self.new_notebook.is_none() && w::icon_anchor(ui, th, "plus", &t("New notebook…")).clicked() {
                    self.new_notebook = Some(String::new());
                }
                // the notes shown (scope + search) in one pdf (python: selected notes)
                if found > 1 && w::icon_anchor(ui, th, "file-text", &tf("Export {notes} as one PDF…", &[("notes", &super::i18n::plural(found as i64, "note", None))])).clicked() {
                    self.flush(s);
                    let ids: Vec<i64> = groups.iter().flat_map(|g| g.notes.iter().map(|n| n.id)).collect();
                    let bodies: Vec<String> = ids.iter().filter_map(|id| s.notes.note(*id).ok().map(|n| n.body)).collect();
                    let name = format!("{}.pdf", t("Notes"));
                    if let Some(mut path) = super::files::save_file(&name, "PDF", &["pdf"]) {
                        if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("pdf")) {
                            path.set_extension("pdf");
                        }
                        match super::note_pdf::notes_pdf(s, &t("Notes"), &bodies, &path) {
                            Ok(()) => self.notice.say(tf("Saved {notes} to one PDF.", &[("notes", &super::i18n::plural(bodies.len() as i64, "note", None))])),
                            Err(_) => self.notice.fail(t("Couldn't save the file there.")),
                        }
                    }
                }
            });
            if let Some(name) = self.new_notebook.as_mut() {
                let mut done = None;
                ui.horizontal_wrapped(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(name).hint_text(t("Title")).desired_width((ui.available_width() - 80.0).max(80.0)));
                    if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || f::inline_button(ui, th, "OK", Kind::Tonal) {
                        done = Some(name.clone());
                    }
                });
                if let Some(name) = done {
                    self.new_notebook = None;
                    match s.notes.create_notebook(&name, "") {
                        Ok(nb) => self.scope = nb.id.map(Scope::Notebook).unwrap_or_default(),
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
            }
            ui.add_space(6.0);
            if groups.is_empty() {
                let line = if !self.search.trim().is_empty() { t("Nothing matches your search.") }
                    else if cfg!(target_os = "android") { t("No notes yet.") } else { t("No notes yet. Ctrl+N starts one.") };
                if w::empty_state(ui, th, "notes", &line, Some(&t("New note"))) {
                    self.new_note(s);
                }
            }
            let open = self.draft.as_ref().and_then(|d| d.id);
            for g in groups {
                let home = g.course.as_ref().map(|c| c.name.clone()).or_else(|| g.notebook.as_ref().map(|n| n.name.clone()))
                    .unwrap_or_else(|| t("Not filed"));
                let head = if g.topic.is_empty() { home } else { format!("{home} · {}", g.topic) };
                ui.add_space(4.0);
                let (course_id, notebook_id) = (g.course.as_ref().and_then(|c| c.id), g.notebook.as_ref().and_then(|n| n.id));
                ui.horizontal(|ui| {
                    let r = ui.add(egui::Label::new(w::text(&head, 14.0, th.text, Weight::Bold)).sense(egui::Sense::click()));
                    if !g.topic.is_empty() && r.on_hover_text(t("Rename topic…")).clicked() {
                        self.renaming = Some((course_id, notebook_id, g.topic.clone(), g.topic.clone()));
                    }
                    let tip = if !g.topic.is_empty() { t("New note in this topic") } else if notebook_id.is_some() { t("New note in this notebook") }
                        else { t("New note in this class") };
                    if (course_id.is_some() || notebook_id.is_some()) && w::icon_button(ui, th, "plus", th.muted) {
                        self.flush(s);
                        self.draft = Some(Draft { course_id, notebook_id, topic: g.topic.clone(), ..Default::default() });
                        self.phone_editor = true;
                        self.preview = false;
                        let _ = tip;
                    }
                });
                for n in &g.notes {
                    let glyph = if n.pinned { "pin" } else { "notes" };
                    if w::list_row_marked(ui, th, glyph, &n.title, &n.snippet, false, open == Some(n.id)) {
                        if open != Some(n.id) {
                            self.flush(s);
                            self.load(s, n.id);
                            self.preview = false;
                        }
                        // phone: list -> editor ; same note tapped again = reopen
                        self.phone_editor = true;
                    }
                }
            }
        });
    }

    fn notebook_dialog(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let Some((id, mut name, mut color, mut asking)) = self.notebook_edit.take() else { return };
        let mut pick = None;
        let count = s.notes.notebooks().unwrap_or_default().into_iter().find(|(nb, _)| nb.id == Some(id)).map_or(0, |(_, n)| n);
        let out = f::dialog(ui.ctx(), th, egui::Id::NULL.with("quire-notebook"), &t("Edit notebook"), |ui| {
            if asking {
                ui.label(w::text(tf("Delete the notebook “{name}”? Its {notes} stay, but aren't in any notebook.",
                    &[("name", &name), ("notes", &super::i18n::plural(count as i64, "note", None))]), 15.0, th.text, Weight::Regular));
                pick = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Delete notebook"), Kind::Filled)]).map(|i| i + 10);
                return;
            }
            f::field(ui, th, &t("Name"), &mut name, &t("e.g. Ideas, Trips, Project X"));
            ui.horizontal_wrapped(|ui| {
                for c in crate::domain::model::COURSE_COLORS {
                    let fill = egui::Color32::from_hex(c).unwrap_or(th.accent);
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
                    ui.painter().circle_filled(rect.center(), 13.0, fill);
                    if color.eq_ignore_ascii_case(c) {
                        ui.painter().circle_stroke(rect.center(), 15.5, egui::Stroke::new(2.0, th.text));
                    }
                    if r.clicked() {
                        color = c.to_string();
                    }
                }
            });
            pick = f::dialog_buttons(ui, th, &[(&t("Delete notebook"), Kind::Text), (&t("Cancel"), Kind::Text), (&t("Save"), Kind::Filled)]);
        });
        match pick {
            Some(0) => asking = true,
            Some(2) => {
                if let Err(e) = s.notes.update_notebook(id, &name, &color) {
                    self.notice.fail(t(&e.to_string()));
                    self.notebook_edit = Some((id, name, color, asking));
                }
                return;
            }
            Some(11) => {
                match s.notes.delete_notebook(id) {
                    Ok(()) => self.scope = Scope::All,
                    Err(e) => self.notice.fail(t(&e.to_string())),
                }
                return;
            }
            Some(10) => asking = false,
            Some(_) => return,
            None if out.dismissed => return,
            None => {}
        }
        self.notebook_edit = Some((id, name, color, asking));
    }

    fn rename_dialog(&mut self, ui: &mut Ui, th: &Tokens, s: &Services) {
        let Some((course, notebook, old, mut new)) = self.renaming.take() else { return };
        let mut pick = None;
        let out = f::dialog(ui.ctx(), th, egui::Id::NULL.with("quire-rename-topic"), &t("Rename topic"), |ui| {
            f::field(ui, th, &t("New name (use an existing name to merge):"), &mut new, &old);
            pick = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Save"), Kind::Filled)]);
        });
        match pick {
            Some(1) => {
                self.flush(s);
                if let Err(e) = s.notes.rename_topic(course, &old, &new, notebook) {
                    self.notice.fail(t(&e.to_string()));
                }
                if let Some(id) = self.draft.as_ref().and_then(|d| d.id) {
                    self.load(s, id);
                }
            }
            Some(_) => {}
            None if out.dismissed => {}
            None => self.renaming = Some((course, notebook, old, new)),
        }
    }

    fn editor(&mut self, ui: &mut Ui, th: &Tokens, s: &Services, now: f64) {
        let Some(mut d) = self.draft.clone() else {
            w::card(ui, th, |ui| {
                let line = if cfg!(target_os = "android") { t("Pick a note, or tap New note.") } else { t("Select a note, or press Ctrl+N to start one.") };
                ui.label(w::text(line, 15.0, th.muted, Weight::Regular));
            });
            return;
        };
        let before = (d.body.clone(), d.course_id, d.notebook_id, d.topic.clone(), d.pinned);
        let editor_id = egui::Id::NULL.with(EDITOR);
        w::card(ui, th, |ui| {
            // format bar
            let mut action: Option<(Option<&str>, Option<&str>)> = None;
            let mut picture: Option<Option<(Vec<u8>, String)>> = None;
            // a picture file dropped on the window
            if let Some(path) = ui.ctx().input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
                picture = Some(super::note_images::picture_from_file(&path));
            }
            // android: back from the photo picker
            if cfg!(target_os = "android") {
                if let Some(path) = super::files::take_picked() {
                    picture = Some(super::note_images::picture_from_file(&path));
                    let _ = std::fs::remove_file(&path);
                }
            }
            // one row: preview toggle + icon buttons (were 10 text chips in 2 rows)
            ui.horizontal_wrapped(|ui| {
                if f::inline_button(ui, th, &if self.preview { t("Edit") } else { t("Preview") }, Kind::Tonal) {
                    self.preview = !self.preview;
                }
                if !self.preview {
                    ui.add_space(6.0);
                    if w::tool_button(ui, th, None, "H1", false).on_hover_text(t("Heading")).clicked() {
                        action = Some((None, Some("# ")));
                    }
                    // narrow (phone): H1 bold list checklist in row, rest in menu <- 10 buttons = 2-3 rows
                    let narrow = ui.available_width() < 600.0;
                    if !narrow && w::tool_button(ui, th, None, "H2", false).on_hover_text(t("Subheading")).clicked() {
                        action = Some((None, Some("## ")));
                    }
                    const MARKS: [(&str, &str, Option<&str>, Option<&str>, bool); 6] = [("bold", "Bold", Some("**"), None, true),
                        ("italic", "Italic", Some("*"), None, false), ("code", "Code", Some("`"), None, false),
                        ("list", "Bulleted list", None, Some("- "), true), ("checklist", "Checklist", None, Some("- [ ] "), true),
                        ("quote", "Quote", None, Some("> "), false)];
                    for (glyph, label, wrap, prefix, main) in MARKS {
                        if (main || !narrow) && w::icon_anchor(ui, th, glyph, &t(label)).clicked() {
                            action = Some((wrap, prefix));
                        }
                    }
                    if narrow {
                        let more = w::more_anchor(ui, th, &t("More"));
                        f::menu(th, &more, |ui| {
                            if f::menu_item(ui, th, None, &t("Subheading"), false) {
                                action = Some((None, Some("## ")));
                            }
                            for (glyph, label, wrap, prefix, main) in MARKS {
                                if !main && f::menu_item(ui, th, Some(glyph), &t(label), false) {
                                    action = Some((wrap, prefix));
                                }
                            }
                            if !cfg!(target_os = "android") && f::menu_item(ui, th, Some("copy"), &t("Paste picture"), false) {
                                picture = Some(super::note_images::picture_from_clipboard());
                            }
                        });
                    }
                    ui.add_space(6.0);
                    if w::icon_anchor(ui, th, "image", &t("Picture…")).clicked() {
                        picture = super::note_images::pick_file().map(|p| super::note_images::picture_from_file(&p));
                    }
                    // short row: paste lone on 2nd row -> in menu (narrow) | dropped
                    if !narrow && ui.available_width() >= quezka_kit::widgets::TOUCH && w::icon_anchor(ui, th, "copy", &t("Paste picture")).clicked() {
                        picture = Some(super::note_images::picture_from_clipboard());
                    }
                    if cfg!(target_os = "android") && w::icon_anchor(ui, th, "file-text", &t("Text from a photo…")).clicked() {
                        super::files::read_text_from_photo();
                    }
                }
            });
            if let Some((wrap, prefix)) = action {
                let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
                let n = d.body.chars().count();
                let r = state.cursor.char_range().map(|r| (r.primary.index.0, r.secondary.index.0)).unwrap_or((n, n));
                let (a, b) = apply_format(&mut d.body, r, wrap, prefix);
                state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
                state.store(ui.ctx(), editor_id);
                ui.memory_mut(|m| m.request_focus(editor_id));
            }
            // android: text read from a photo (OcrActivity) -> at the cursor, as its own paragraph
            if cfg!(target_os = "android") {
                if let Some(text) = super::files::take_ocr() {
                    let state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
                    let n = d.body.chars().count();
                    let at = state.cursor.char_range().map(|r| r.primary.index.0).unwrap_or(n).min(n);
                    let byte = d.body.char_indices().nth(at).map(|(i, _)| i).unwrap_or(d.body.len());
                    let before = if byte == 0 || d.body[..byte].ends_with("\n\n") { "" } else if d.body[..byte].ends_with('\n') { "\n" } else { "\n\n" };
                    d.body.insert_str(byte, &format!("{before}{}\n", text.trim()));
                }
            }
            match picture {
                Some(Some((data, mime))) => match s.notes.add_image(&data, &mime, "") {
                    Ok(md) => {
                        // on its own line at the cursor
                        let state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
                        let n = d.body.chars().count();
                        let at = state.cursor.char_range().map(|r| r.primary.index.0).unwrap_or(n).min(n);
                        let byte = d.body.char_indices().nth(at).map(|(i, _)| i).unwrap_or(d.body.len());
                        let before = if byte == 0 || d.body[..byte].ends_with('\n') { "" } else { "\n" };
                        d.body.insert_str(byte, &format!("{before}{md}\n"));
                    }
                    Err(e) => self.notice.fail(t(&e.to_string())),
                },
                Some(None) => self.notice.fail(t("That isn't a picture Quire can open.")),
                None => {}
            }
            ui.add_space(4.0);
            if self.preview {
                if let Some(uid) = preview(ui, th, &d.body, s, &mut self.pictures) {
                    self.flush(s);
                    match s.notes.edit_diagram(&uid, &*s.diagrams) {
                        Ok(path) => {
                            let seen = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                            self.diagrams.retain(|(_, u, _)| *u != uid);
                            self.diagrams.push((path, uid, seen));
                            self.notice.say(t("Editing the diagram in Ligature: save there to update it here."));
                        }
                        Err(e) => self.notice.fail(t(&e.to_string())),
                    }
                }
            } else {
                let height = (ui.available_height() - 140.0).max(260.0); // 140 = real footer h
                // line the cursor is on: its marks show (as on the phone)
                let cursor_line = egui::TextEdit::load_state(ui.ctx(), editor_id).filter(|_| ui.memory(|m| m.has_focus(editor_id)))
                    .and_then(|st| st.cursor.char_range()).map(|r| d.body.chars().take(r.primary.index.0).filter(|c| *c == '\n').count());
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                    ui.ctx().fonts_mut(|f| f.layout_job(super::note_style::layout(th, buf.as_str(), wrap, cursor_line)))
                };
                egui::ScrollArea::vertical().id_salt("note-body").max_height(height).show(ui, |ui| {
                    ui.add(egui::TextEdit::multiline(&mut d.body).id(editor_id).desired_width(f32::INFINITY).layouter(&mut layouter)
                        .desired_rows(14).min_size(egui::Vec2::new(0.0, height)).font(egui::FontId::new(16.0, Weight::Regular.family())));
                });
            }
            ui.add_space(6.0);
            // filed in + topic: one line (was chip rows + a field)
            let courses = s.timetable.courses().unwrap_or_default();
            let notebooks = s.notes.notebooks().unwrap_or_default();
            let filed = courses.iter().find(|c| c.id.is_some() && d.course_id == c.id).map(|c| c.name.clone())
                .or_else(|| notebooks.iter().find(|(nb, _)| nb.id.is_some() && d.notebook_id == nb.id).map(|(nb, _)| nb.name.clone()))
                .unwrap_or_else(|| t("Not filed"));
            ui.horizontal(|ui| {
                ui.label(w::text(t("Filed in"), 14.0, th.muted, Weight::Medium));
                f::select(ui, th, "note-filed", &filed, 220.0, |ui| {
                    if f::select_item(ui, th, &t("Not filed"), d.course_id.is_none() && d.notebook_id.is_none()) {
                        d.course_id = None;
                        d.notebook_id = None;
                    }
                    for c in &courses {
                        if f::select_item(ui, th, &c.name, c.id.is_some() && d.course_id == c.id) {
                            d.course_id = c.id;
                            d.notebook_id = None;
                        }
                    }
                    for (nb, _) in &notebooks {
                        if f::select_item(ui, th, &nb.name, nb.id.is_some() && d.notebook_id == nb.id) {
                            d.notebook_id = nb.id;
                            d.course_id = None;
                        }
                    }
                });
                ui.add_space(8.0);
                f::field(ui, th, &t("Topic"), &mut d.topic, &t("Topic within the class or notebook, e.g. a chapter or unit"));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if f::checkbox(ui, th, d.pinned) {
                    d.pinned = !d.pinned;
                }
                ui.label(w::text(t("Pin to top"), 14.0, th.text, Weight::Medium));
                let words = d.body.split_whitespace().count();
                ui.label(w::text(format!("· {words} w"), 13.0, th.muted, Weight::Regular));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(id) = d.id {
                        if f::inline_button(ui, th, &t("Export as PDF…"), Kind::Text) {
                        self.flush(s);
                        let title = s.notes.note(d.id.unwrap_or_default()).map(|n| n.title()).unwrap_or_default();
                        let name = super::note_pdf::file_name(&title);
                        if let Some(mut path) = super::files::save_file(&name, "PDF", &["pdf"]) {
                            if path.extension().is_none_or(|e| !e.eq_ignore_ascii_case("pdf")) {
                                path.set_extension("pdf");
                            }
                            match super::note_pdf::note_pdf(s, &title, &d.body, &path) {
                                Ok(()) => self.notice.say(tf("Exported to {name}", &[("name", &path.file_name().unwrap_or_default().to_string_lossy())])),
                                Err(_) => self.notice.fail(t("Couldn't save the file there.")),
                            }
                        }
                    }
                    if f::inline_button(ui, th, &t("Delete note"), Kind::Text) {
                            match s.notes.delete(id) {
                                Ok(()) => {
                                    self.deleted = Some(Draft { id: None, ..d.clone() });
                                    self.draft = None;
                                    self.dirty = false;
                                    self.notice.say(t("Delete note"));
                                }
                                Err(e) => self.notice.fail(t(&e.to_string())),
                            }
                        }
                    }
                    if self.deleted.is_some() && f::inline_button(ui, th, &t("Undo"), Kind::Text) {
                        if let Some(old) = self.deleted.take() {
                            if let Ok(n) = s.notes.create(&old.body, old.course_id, &old.topic, old.notebook_id) {
                                if let Some(id) = n.id {
                                    self.load(s, id);
                                }
                            }
                        }
                    }
                    if !self.dirty && d.id.is_some() {
                        ui.label(w::text(t("Saved"), 13.0, th.muted, Weight::Regular));
                    }
                });
            });
        });
        if self.draft.is_none() {
            return; // deleted this frame
        }
        if before != (d.body.clone(), d.course_id, d.notebook_id, d.topic.clone(), d.pinned) {
            self.dirty = true;
            self.edited_at = now;
        }
        self.draft = Some(d);
    }
}

/// light markdown view: headings, lists, checklists, quotes, pictures -> diagram uid to edit in ligature
fn preview(ui: &mut Ui, th: &Tokens, body: &str, s: &Services, pictures: &mut super::note_images::Pictures) -> Option<String> {
    let mut edit = None;
    for line in body.lines() {
        let l = line.trim_end();
        if let Some(uid) = crate::domain::model::image_uids(l).first() {
            match pictures.get(ui.ctx(), s, uid) {
                Some(tex) => {
                    let size = tex.size_vec2();
                    let scale = (ui.available_width() / size.x).min(1.0);
                    ui.add(egui::Image::new(&tex).fit_to_exact_size(size * scale).corner_radius(12));
                    if s.notes.image(uid).ok().flatten().is_some_and(|i| i.diagram()) {
                        let label = if s.diagrams.available() { t("Edit in Ligature") } else { t("Edit in Ligature (install Ligature first)") };
                        if f::inline_button(ui, th, &label, Kind::Tonal) && s.diagrams.available() {
                            edit = Some(uid.clone());
                        }
                    }
                }
                None => { ui.label(w::text(format!("[{}]", t("Picture")), 14.0, th.muted, Weight::Medium)); }
            }
            continue;
        }
        let (text, size, weight, ink) = if let Some(x) = l.strip_prefix("# ") {
            (x.to_string(), 24.0, Weight::Bold, th.text)
        } else if let Some(x) = l.strip_prefix("## ") {
            (x.to_string(), 20.0, Weight::Bold, th.text)
        } else if let Some(x) = l.strip_prefix("### ") {
            (x.to_string(), 17.0, Weight::SemiBold, th.text)
        } else if let Some(x) = l.strip_prefix("- [ ] ") {
            (format!("☐ {x}"), 16.0, Weight::Regular, th.text)
        } else if let Some(x) = l.strip_prefix("- [x] ").or_else(|| l.strip_prefix("- [X] ")) {
            (format!("☑ {x}"), 16.0, Weight::Regular, th.muted)
        } else if let Some(x) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            (format!("•  {x}"), 16.0, Weight::Regular, th.text)
        } else if let Some(x) = l.strip_prefix("> ") {
            (format!("│ {x}"), 16.0, Weight::Regular, th.muted)
        } else if l.starts_with("![") {
            (format!("[{}]", t("Picture")), 14.0, Weight::Medium, th.muted)
        } else {
            (l.replace("**", "").replace('`', ""), 16.0, Weight::Regular, th.text)
        };
        if text.is_empty() {
            ui.add_space(8.0);
        } else {
            ui.label(w::text(text, size, ink, weight));
        }
    }
    edit
}

#[cfg(test)]
mod tests {
    use super::apply_format;

    #[test]
    fn formats() {
        let mut b = "hello world".to_string();
        assert_eq!(apply_format(&mut b, (6, 11), Some("**"), None), (8, 13));
        assert_eq!(b, "hello **world**");
        let mut b = "one\ntwo".to_string();
        apply_format(&mut b, (5, 5), None, Some("- "));
        assert_eq!(b, "one\n- two");
        let mut b = "# Title".to_string();
        apply_format(&mut b, (3, 3), None, Some("## "));
        assert_eq!(b, "## Title");
        let mut b = String::new();
        apply_format(&mut b, (0, 0), None, Some("# "));
        assert_eq!(b, "# ");
    }
}
