//! panel beside the drawing: edit what's selected | the diagram (= python `properties.py`)
//! edits go to the editor as you type ; a run of edits to one item = one undo step, ended when a field loses focus
//! while a field has focus the panel never reloads => typing keeps its place

use egui::{ComboBox, RichText, TextEdit, Ui};
use quezka_kit::fonts::Weight;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::{plural, t, tf};
use crate::application::editor::Editor;
use crate::application::errors::AppResult;
use crate::application::inputs::{AttributeInput, ClassInput, EntityInput, GeneralisationInput, LinkInput, ParticipantInput, RelationshipInput};
use crate::application::types::{cardinalities, normal_cardinality, ClassKind, Diagram, DiagramKind, LinkKind, Mapping, Notation, DEFAULT_TYPE,
                                 MULTIPLICITIES, SQL_TYPES};

pub const MAPPINGS: [(Mapping, &str); 3] = [
    (Mapping::Separate, "A table for each (children use the parent's key)"),
    (Mapping::IntoParent, "One table: children merged into the parent"),
    (Mapping::IntoChildren, "A table per child: parent merged into them"),
];
pub const CLASS_KINDS: [(ClassKind, &str); 4] =
    [(ClassKind::Class, "Class"), (ClassKind::Abstract, "Abstract class"), (ClassKind::Interface, "Interface"), (ClassKind::Enum, "Enumeration")];
pub const LINK_KINDS: [(LinkKind, &str); 7] = [
    (LinkKind::Association, "Association"),
    (LinkKind::Directed, "Directed association"),
    (LinkKind::Aggregation, "Aggregation"),
    (LinkKind::Composition, "Composition"),
    (LinkKind::Inheritance, "Inheritance (generalisation)"),
    (LinkKind::Realization, "Realisation (implements)"),
    (LinkKind::Dependency, "Dependency"),
];

#[derive(Clone, Debug, PartialEq)]
enum Form {
    Diagram { title: String, notes: String },
    Entity { id: String, data: EntityInput },
    Relationship { id: String, data: RelationshipInput, typed: Vec<String> },
    Generalisation { id: String, data: GeneralisationInput },
    Class { id: String, data: ClassInput },
    Link { id: String, data: LinkInput },
    Many(usize),
}

pub enum Request {
    Delete,
    Duplicate,
}

#[derive(Default)]
pub struct Panel {
    form: Option<Form>,
    shown_for: (Vec<String>, u64),
    error: String,
    /// a field had focus last frame
    editing: bool,
    pub focus_name: bool,
}

fn attr_inputs(attrs: &[crate::application::types::Attribute]) -> Vec<AttributeInput> {
    attrs.iter().map(|a| AttributeInput { name: a.name.clone(), r#type: a.r#type.clone(), key: a.key, optional: a.optional }).collect()
}

fn load(d: &Diagram, ids: &[String]) -> Form {
    if ids.len() > 1 {
        return Form::Many(ids.len());
    }
    let Some(id) = ids.first() else {
        return Form::Diagram { title: d.title.clone(), notes: d.notes.clone() };
    };
    if let Some(e) = d.entity(id) {
        return Form::Entity { id: id.clone(), data: EntityInput { name: e.name.clone(), attributes: attr_inputs(&e.attributes), weak: e.weak,
                                                                    notes: e.notes.clone() } };
    }
    if let Some(r) = d.relationship(id) {
        let participants: Vec<ParticipantInput> = r.participants.iter()
            .map(|p| ParticipantInput { entity_id: p.entity_id.clone(), cardinality: p.cardinality.to_string(), role: p.role.clone() }).collect();
        let typed = participants.iter().map(|p| p.cardinality.clone()).collect();
        return Form::Relationship { id: id.clone(), data: RelationshipInput { name: r.name.clone(), participants, attributes: attr_inputs(&r.attributes),
                                                                              notes: r.notes.clone() }, typed };
    }
    if let Some(g) = d.generalisation(id) {
        return Form::Generalisation { id: id.clone(), data: GeneralisationInput { children: g.children.clone(), total: g.total, exclusive: g.exclusive,
                                                                                  mapping: g.mapping } };
    }
    if let Some(c) = d.uml_class(id) {
        let lines = |m: &[crate::application::types::Member]| m.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("\n");
        return Form::Class { id: id.clone(), data: ClassInput { name: c.name.clone(), kind: c.kind, attributes: lines(&c.attributes),
                                                                operations: lines(&c.operations), notes: c.notes.clone() } };
    }
    if let Some(l) = d.link(id) {
        return Form::Link { id: id.clone(), data: LinkInput { kind: l.kind, source_multiplicity: l.source_multiplicity.clone(),
                                                              target_multiplicity: l.target_multiplicity.clone(), label: l.label.clone() } };
    }
    Form::Diagram { title: d.title.clone(), notes: d.notes.clone() }
}

fn caption(ui: &mut Ui, th: &Tokens, text: &str) {
    ui.add_space(6.0);
    ui.label(w::text(text, 13.0, th.muted, Weight::SemiBold));
}

fn hint(ui: &mut Ui, th: &Tokens, text: &str) {
    ui.label(w::text(text, 13.0, th.muted, Weight::Regular));
}

/// tracks focus: true = a field was edited ; `focused` set when any field has focus
struct Watch {
    changed: bool,
    finished: bool,
    focused: bool,
}

impl Watch {
    fn see(&mut self, r: &egui::Response) {
        self.changed |= r.changed();
        self.finished |= r.lost_focus();
        self.focused |= r.has_focus();
    }
    fn act(&mut self) {
        self.changed = true;
        self.finished = true;
    }
}

fn line(ui: &mut Ui, value: &mut String, placeholder: &str, big: bool) -> egui::Response {
    let font = if big { egui::FontId::new(18.0, Weight::SemiBold.family()) } else { egui::FontId::new(15.0, Weight::Regular.family()) };
    ui.add(TextEdit::singleline(value).hint_text(placeholder).font(font).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)))
}

fn notes(ui: &mut Ui, value: &mut String, placeholder: &str) -> egui::Response {
    ui.add(TextEdit::multiline(value).hint_text(placeholder).desired_rows(4).desired_width(f32::INFINITY)
        .font(egui::FontId::new(14.0, Weight::Regular.family())))
}

fn mono(ui: &mut Ui, value: &mut String, placeholder: &str) -> egui::Response {
    ui.add(TextEdit::multiline(value).hint_text(placeholder).desired_rows(5).desired_width(f32::INFINITY).code_editor())
}

impl Panel {
    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, editor: &mut Editor, selected: &[String]) -> Option<Request> {
        let key = (selected.to_vec(), editor.revision);
        let picked_other = self.shown_for.0 != key.0;
        if self.form.is_none() || picked_other || (self.shown_for.1 != key.1 && !self.editing) {
            if picked_other {
                self.error.clear();
            }
            self.form = Some(load(editor.diagram(), selected));
            self.shown_for = key;
        }
        let Some(mut form) = self.form.take() else { return None };
        let mut watch = Watch { changed: false, finished: false, focused: false };
        let mut request = None;
        let d = editor.diagram().clone();
        let focus_name = std::mem::take(&mut self.focus_name);
        let mut swap = false;
        let mut reverse = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            match &mut form {
                Form::Many(n) => {
                    ui.label(w::text(tf("{count} selected", &[("count", &n.to_string())]), 18.0, th.text, Weight::SemiBold));
                    ui.horizontal(|ui| {
                        if quezka_kit::forms::inline_button(ui, th, &t("Duplicate"), Kind::Tonal) {
                            request = Some(Request::Duplicate);
                        }
                        if quezka_kit::forms::inline_button(ui, th, &t("Delete"), Kind::Text) {
                            request = Some(Request::Delete);
                        }
                    });
                }
                Form::Diagram { title, notes: n } => {
                    caption(ui, th, &t("Title"));
                    let r = line(ui, title, &t("Untitled diagram"), true);
                    watch.see(&r);
                    if d.kind == DiagramKind::Er {
                        caption(ui, th, &t("Notation"));
                        let chosen = if d.notation == Notation::Chen { 0 } else { 1 };
                        if let Some(i) = w::segmented(ui, th, &[&t("Chen"), &t("Crow's foot")], chosen) {
                            if i != chosen {
                                editor.set_notation(if i == 0 { Notation::Chen } else { Notation::CrowsFoot });
                            }
                        }
                    }
                    caption(ui, th, &t("Notes"));
                    let r = notes(ui, n, &t("About the whole database: which DBMS, naming rules, business rules, assumptions, who owns the data…"));
                    watch.see(&r);
                    if d.kind == DiagramKind::Er {
                        w::body(ui, th, &format!("{}, {}", plural(d.entities.len(), "entity", Some("entities")), plural(d.relationships.len(), "relationship", None)));
                        hint(ui, th, &t("Double-click empty space to add an entity. To join entities, pick Relationship in the toolbar and click one entity, then the other (the same one twice for a recursive relationship). Drag to move; Delete removes."));
                    } else {
                        w::body(ui, th, &format!("{}, {}", plural(d.classes.len(), "class", Some("classes")), plural(d.links.len(), "link", None)));
                        hint(ui, th, &t("Double-click empty space to add a class. To link classes, pick a link type in the toolbar and click one class, then the other: for inheritance, click the child first, then the parent."));
                    }
                }
                Form::Entity { data, .. } => {
                    caption(ui, th, &t("Entity"));
                    let r = line(ui, &mut data.name, &t("Entity name"), true);
                    if focus_name {
                        r.request_focus();
                    }
                    watch.see(&r);
                    if ui.checkbox(&mut data.weak, t("Weak entity (identified through a relationship)")).changed() {
                        watch.act();
                    }
                    caption(ui, th, &t("Attributes"));
                    attributes(ui, th, &mut data.attributes, &mut watch);
                    hint(ui, th, &t("The key icon marks the identifier (the primary key). “0,1” marks an optional attribute."));
                    caption(ui, th, &t("Notes"));
                    let r = notes(ui, &mut data.notes, &t("What the database needs to know: expected volume, rules, constraints, formats, defaults, who may change it…"));
                    watch.see(&r);
                }
                Form::Relationship { data, typed, .. } => {
                    caption(ui, th, &t("Relationship"));
                    let r = line(ui, &mut data.name, &t("Relationship name"), true);
                    if focus_name {
                        r.request_focus();
                    }
                    watch.see(&r);
                    caption(ui, th, &t("Entities"));
                    let many = data.participants.len() > 2;
                    let mut remove = None;
                    for (i, part) in data.participants.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            let name = d.entity(&part.entity_id).map(|e| e.name.clone()).unwrap_or_default();
                            ComboBox::from_id_salt(("entity", i)).selected_text(name).width(130.0).show_ui(ui, |ui| {
                                for e in &d.entities {
                                    if ui.selectable_label(part.entity_id == e.id, &e.name).clicked() && part.entity_id != e.id {
                                        part.entity_id = e.id.clone();
                                        watch.act();
                                    }
                                }
                            });
                            let text = &mut typed[i];
                            let r = ui.add(TextEdit::singleline(text).desired_width(64.0))
                                .on_hover_text(t("How many times this entity takes part: (min,max). Type exact numbers too, like (0,2)."));
                            watch.focused |= r.has_focus();
                            if r.lost_focus() {
                                match normal_cardinality(text) {
                                    Some(c) => {
                                        *text = c.clone();
                                        part.cardinality = c;
                                        watch.act();
                                    }
                                    None => *text = part.cardinality.clone(),
                                }
                            }
                            ComboBox::from_id_salt(("card", i)).selected_text("").width(24.0).show_ui(ui, |ui| {
                                for c in cardinalities() {
                                    if ui.selectable_label(part.cardinality == c, &c).clicked() {
                                        part.cardinality = c.clone();
                                        *text = c;
                                        watch.act();
                                    }
                                }
                            });
                            let r = ui.add(TextEdit::singleline(&mut part.role).hint_text(t("role")).desired_width(84.0));
                            watch.see(&r);
                            if many && w::icon_button(ui, th, "x", th.muted) {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        data.participants.remove(i);
                        typed.remove(i);
                        watch.act();
                    }
                    ui.horizontal(|ui| {
                        if !d.entities.is_empty() && quezka_kit::forms::inline_button(ui, th, &t("Add an entity"), Kind::Text) {
                            let first = d.entities[0].id.clone();
                            data.participants.push(ParticipantInput::new(&first, "(0,N)"));
                            typed.push("(0,N)".into());
                            watch.act();
                        }
                        if data.participants.len() == 2 && quezka_kit::forms::inline_button(ui, th, &t("Swap cardinalities"), Kind::Text) {
                            swap = true;
                        }
                    });
                    hint(ui, th, &t("(min,max) is how many times each entity takes part: (1,1) exactly once, (0,N) any number of times. A role tells the two sides of a recursive relationship apart."));
                    caption(ui, th, &t("Attributes"));
                    attributes(ui, th, &mut data.attributes, &mut watch);
                    caption(ui, th, &t("Notes"));
                    let r = notes(ui, &mut data.notes, &t("Rules and constraints for this relationship…"));
                    watch.see(&r);
                }
                Form::Generalisation { id, data } => {
                    let parent = d.generalisation(id).and_then(|g| d.entity(&g.parent)).map(|e| e.name.clone()).unwrap_or_default();
                    caption(ui, th, &t("Generalisation"));
                    ui.label(w::text(tf("Specialisations of {parent}", &[("parent", &parent)]), 17.0, th.text, Weight::SemiBold));
                    let mut remove = None;
                    for (i, c) in data.children.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(w::text(d.entity(c).map(|e| e.name.clone()).unwrap_or_default(), 15.0, th.text, Weight::Medium));
                            if w::icon_button(ui, th, "x", th.muted) {
                                remove = Some(i);
                            }
                        });
                    }
                    if let Some(i) = remove {
                        data.children.remove(i);
                        watch.act();
                    }
                    if let Some(i) = w::segmented(ui, th, &[&t("Total"), &t("Partial")], if data.total { 0 } else { 1 }) {
                        if (i == 0) != data.total {
                            data.total = i == 0;
                            watch.act();
                        }
                    }
                    if let Some(i) = w::segmented(ui, th, &[&t("Exclusive"), &t("Overlapping")], if data.exclusive { 0 } else { 1 }) {
                        if (i == 0) != data.exclusive {
                            data.exclusive = i == 0;
                            watch.act();
                        }
                    }
                    hint(ui, th, &t("Total (t): every parent is also one of the children; partial (p): not necessarily. Exclusive (e): at most one child; overlapping (s): maybe several. To add a child, pick Generalisation in the toolbar and click the child, then the parent."));
                    caption(ui, th, &t("As tables"));
                    let current = MAPPINGS.iter().find(|(m, _)| *m == data.mapping).map(|(_, s)| t(s)).unwrap_or_default();
                    ComboBox::from_id_salt("mapping").selected_text(current).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                        for (m, text) in MAPPINGS {
                            if ui.selectable_label(data.mapping == m, t(text)).clicked() && data.mapping != m {
                                data.mapping = m;
                                watch.act();
                            }
                        }
                    });
                    hint(ui, th, &t("Merging into the children needs a total generalisation whose parent takes part in no relationship."));
                }
                Form::Class { data, .. } => {
                    caption(ui, th, &t("Class"));
                    let r = line(ui, &mut data.name, &t("Class name"), true);
                    if focus_name {
                        r.request_focus();
                    }
                    watch.see(&r);
                    let current = CLASS_KINDS.iter().find(|(k, _)| *k == data.kind).map(|(_, s)| t(s)).unwrap_or_default();
                    ComboBox::from_id_salt("class-kind").selected_text(current).width(200.0).show_ui(ui, |ui| {
                        for (k, text) in CLASS_KINDS {
                            if ui.selectable_label(data.kind == k, t(text)).clicked() && data.kind != k {
                                data.kind = k;
                                watch.act();
                            }
                        }
                    });
                    caption(ui, th, &t("Attributes"));
                    let r = mono(ui, &mut data.attributes, &t("- nome: String\n- eta: int"));
                    watch.see(&r);
                    caption(ui, th, &t("Operations"));
                    let r = mono(ui, &mut data.operations, &t("+ getNome(): String"));
                    watch.see(&r);
                    hint(ui, th, &t("One per line. Start with + public, - private, # protected or ~ package; write “static” or “abstract” before the name to underline it or put it in italics."));
                    caption(ui, th, &t("Notes"));
                    let r = notes(ui, &mut data.notes, &t("What the class is for, rules, constraints…"));
                    watch.see(&r);
                }
                Form::Link { id, data } => {
                    let names = d.link(id).map(|l| {
                        let n = |c: &str| d.uml_class(c).map(|x| x.name.clone()).unwrap_or_default();
                        format!("{} → {}", n(&l.source), n(&l.target))
                    }).unwrap_or_default();
                    ui.label(w::text(names, 17.0, th.text, Weight::SemiBold));
                    caption(ui, th, &t("Type"));
                    let current = LINK_KINDS.iter().find(|(k, _)| *k == data.kind).map(|(_, s)| t(s)).unwrap_or_default();
                    ComboBox::from_id_salt("link-kind").selected_text(current).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
                        for (k, text) in LINK_KINDS {
                            if ui.selectable_label(data.kind == k, t(text)).clicked() && data.kind != k {
                                data.kind = k;
                                watch.act();
                            }
                        }
                    });
                    for (label, value, salt) in [(t("Multiplicity at the start"), &mut data.source_multiplicity, "src"),
                                                 (t("Multiplicity at the end"), &mut data.target_multiplicity, "tgt")] {
                        caption(ui, th, &label);
                        ui.horizontal(|ui| {
                            let r = ui.add(TextEdit::singleline(value).desired_width(120.0));
                            watch.see(&r);
                            ComboBox::from_id_salt(salt).selected_text("").width(24.0).show_ui(ui, |ui| {
                                for m in std::iter::once("").chain(MULTIPLICITIES) {
                                    if ui.selectable_label(value == m, if m.is_empty() { "—" } else { m }).clicked() {
                                        *value = m.into();
                                        watch.act();
                                    }
                                }
                            });
                        });
                    }
                    caption(ui, th, &t("Label"));
                    let r = line(ui, &mut data.label, &t("e.g. contiene"), false);
                    watch.see(&r);
                    if quezka_kit::forms::inline_button(ui, th, &t("Reverse direction"), Kind::Text) {
                        reverse = true;
                    }
                }
            }
            if !self.error.is_empty() {
                ui.label(RichText::new(&self.error).color(th.danger));
            }
        }));
        if watch.changed {
            let result: AppResult = match &form {
                Form::Diagram { title, notes } => {
                    if title != &d.title {
                        editor.set_title(title);
                    }
                    if notes.trim_end() != d.notes {
                        editor.set_notes(notes);
                    }
                    Ok(())
                }
                Form::Entity { id, data } => editor.update_entity(id, data),
                Form::Relationship { id, data, .. } => editor.update_relationship(id, data),
                Form::Generalisation { id, data } => editor.update_generalisation(id, data),
                Form::Class { id, data } => editor.update_class(id, data),
                Form::Link { id, data } => editor.update_link(id, data),
                Form::Many(_) => Ok(()),
            };
            match result {
                Ok(()) => self.error.clear(),
                Err(e) => self.error = t(e.message()),
            }
            self.shown_for.1 = editor.revision;
        }
        if swap {
            if let Form::Relationship { id, .. } = &form {
                let _ = editor.swap_cardinalities(id);
            }
        }
        if reverse {
            if let Form::Link { id, .. } = &form {
                let _ = editor.reverse_link(id);
            }
        }
        if watch.finished {
            editor.end_group();
        }
        self.editing = watch.focused;
        self.form = Some(form);
        request
    }
}

/// rows: name, type, key, optional, remove (+ add) ; enter on last name adds a row
fn attributes(ui: &mut Ui, th: &Tokens, rows: &mut Vec<AttributeInput>, watch: &mut Watch) {
    if rows.is_empty() {
        hint(ui, th, &t("No attributes yet."));
    }
    let mut remove = None;
    let mut add_after = false;
    let count = rows.len();
    for (i, a) in rows.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let r = ui.add(TextEdit::singleline(&mut a.name).hint_text(t("name")).desired_width((ui.available_width() - 250.0).max(90.0)));
            watch.see(&r);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && i + 1 == count && !a.name.trim().is_empty() {
                add_after = true;
            }
            let r = ui.add(TextEdit::singleline(&mut a.r#type).desired_width(100.0)).on_hover_text(t("Column type in SQL"));
            watch.see(&r);
            ComboBox::from_id_salt(("type", i)).selected_text("").width(20.0).show_ui(ui, |ui| {
                for ty in SQL_TYPES {
                    if ui.selectable_label(a.r#type == ty, ty).clicked() {
                        a.r#type = ty.into();
                        watch.act();
                    }
                }
            });
            let key_ink = if a.key { th.accent } else { th.muted };
            if w::icon_button(ui, th, "key", key_ink) {
                a.key = !a.key;
                if a.key {
                    a.optional = false;
                }
                watch.act();
            }
            ui.add_enabled_ui(!a.key, |ui| {
                if ui.checkbox(&mut a.optional, "0,1").on_hover_text(t("Optional: may be left empty")).changed() {
                    watch.act();
                }
            });
            if w::icon_button(ui, th, "x", th.muted) {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        rows.remove(i);
        watch.act();
    }
    if add_after || quezka_kit::forms::inline_button(ui, th, &t("Add attribute"), Kind::Text) {
        // empty name => not sent until typed
        rows.push(AttributeInput { r#type: DEFAULT_TYPE.into(), ..AttributeInput::new("") });
    }
}
