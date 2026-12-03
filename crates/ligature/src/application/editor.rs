//! open diagram + every edit, undo/redo (= python `application/editor.py`)

use std::path::Path;

use super::errors::{AppError, AppResult};
use super::inputs::{AttributeInput, ClassInput, EntityInput, GeneralisationInput, LinkInput, RelationshipInput};
use super::ports::{DiagramFiles, FileFormat};
use super::types::SchemaRecord;
use crate::domain::{unique_name, Attribute, Cardinality, Diagram, DiagramKind, Dialect, Entity, Generalisation, Item, Link, LinkKind,
                    Member, Notation, Participant, Point, Relationship, UmlClass};

/// undo steps kept
pub const HISTORY: usize = 200;

pub fn file_format(path: &str) -> FileFormat {
    match Path::new(path).extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref() {
        Some("png") => FileFormat::Png,
        Some("svg") => FileFormat::Svg,
        _ => FileFormat::Ligature,
    }
}

fn not_found(text: &str) -> AppError {
    AppError::NotFound(text.into())
}

fn random_id() -> String {
    // = python `uuid4().hex[:10]`
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())[..10].to_string()
}

pub struct Editor {
    files: Box<dyn DiagramFiles>,
    new_id: Box<dyn FnMut() -> String>,
    diagram: Diagram,
    /// state number ; `saved` = which one is on disk (python: identity of the saved diagram)
    state: u64,
    next_state: u64,
    saved: Option<u64>,
    path: Option<String>,
    undo: Vec<(Diagram, u64, Option<String>)>,
    redo: Vec<(Diagram, u64)>,
    open: bool,
    /// bumps on every change: ui redraws + caches
    pub revision: u64,
}

impl Editor {
    pub fn new(files: Box<dyn DiagramFiles>, new_id: Option<Box<dyn FnMut() -> String>>) -> Self {
        Editor { files, new_id: new_id.unwrap_or_else(|| Box::new(random_id)), diagram: Diagram::new(DiagramKind::Er), state: 0, next_state: 1,
                 saved: Some(0), path: None, undo: vec![], redo: vec![], open: false, revision: 0 }
    }

    fn fresh_state(&mut self) -> u64 {
        self.next_state += 1;
        self.next_state
    }

    // ---- document ----

    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }
    pub fn format(&self) -> Option<FileFormat> {
        self.path.as_deref().map(file_format)
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.state)
    }
    pub fn kind(&self) -> DiagramKind {
        self.diagram.kind
    }

    pub fn new_diagram(&mut self, kind: DiagramKind, title: &str) {
        let mut d = Diagram::new(kind);
        d.title = title.into();
        self.load(d, None, false);
    }

    pub fn open(&mut self, path: &str) -> AppResult {
        let d = self.files.read(path)?;
        self.load(d, Some(path.into()), true);
        Ok(())
    }

    /// picture (pasted) -> new unsaved document
    pub fn open_bytes(&mut self, data: &[u8], title: &str) -> AppResult {
        let mut d = self.files.decode(data)?;
        if d.title.is_empty() {
            d.title = title.into();
        }
        self.load(d, None, false);
        Ok(())
    }

    fn load(&mut self, diagram: Diagram, path: Option<String>, saved: bool) {
        let empty = diagram.empty();
        self.diagram = diagram;
        self.state = self.fresh_state();
        self.saved = if saved || empty { Some(self.state) } else { None };
        self.path = path;
        self.undo.clear();
        self.redo.clear();
        self.open = true;
        self.revision += 1;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.path = None;
        self.diagram = Diagram::new(DiagramKind::Er);
        self.state = self.fresh_state();
        self.saved = Some(self.state);
        self.undo.clear();
        self.redo.clear();
        self.revision += 1;
    }

    /// save @ `path` | where it came from ; png/svg need rendered `picture` (diagram goes inside)
    pub fn save(&mut self, path: Option<&str>, picture: Option<&[u8]>) -> AppResult {
        let path = path.map(String::from).or_else(|| self.path.clone()).unwrap_or_default();
        if path.is_empty() {
            return Err(not_found("Choose where to save the diagram."));
        }
        let data = self.encode(file_format(&path), picture)?;
        self.files.write(&path, &data)?;
        self.path = Some(path);
        self.saved = Some(self.state);
        self.revision += 1;
        Ok(())
    }

    /// diagram as file bytes (save | export | clipboard)
    pub fn encode(&self, format: FileFormat, picture: Option<&[u8]>) -> AppResult<Vec<u8>> {
        self.files.encode(&self.diagram, format, picture)
    }

    /// finished export (pdf) as is ; document same
    pub fn export(&self, path: &str, data: &[u8]) -> AppResult {
        self.files.write(path, data)
    }

    // ---- undo ----

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some((d, state, _)) = self.undo.pop() {
            let old = std::mem::replace(&mut self.diagram, d);
            self.redo.push((old, self.state));
            self.state = state;
            self.revision += 1;
        }
    }

    pub fn redo(&mut self) {
        if let Some((d, state)) = self.redo.pop() {
            let old = std::mem::replace(&mut self.diagram, d);
            self.undo.push((old, self.state, None));
            self.state = state;
            self.revision += 1;
        }
    }

    /// `diagram` current as one undo step ; same `group` in a row (typing a title) -> one step
    fn commit(&mut self, diagram: Diagram, group: Option<String>) {
        if diagram == self.diagram {
            return;
        }
        let merge = group.is_some() && self.undo.last().is_some_and(|(_, _, g)| *g == group);
        if !merge {
            let old = self.diagram.clone();
            self.undo.push((old, self.state, group));
            if self.undo.len() > HISTORY {
                let extra = self.undo.len() - HISTORY;
                self.undo.drain(..extra);
            }
        }
        self.redo.clear();
        self.diagram = diagram;
        self.state = self.fresh_state();
        self.revision += 1;
    }

    /// now = start: nothing to undo, nothing unsaved (samples, templates)
    pub fn settle(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.saved = Some(self.state);
        self.revision += 1;
    }

    /// next change = new undo step even if same group
    pub fn end_group(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.2 = None;
        }
    }

    // ---- reading ----

    pub fn diagram(&self) -> &Diagram {
        &self.diagram
    }

    pub fn schema(&self, dialect: Dialect) -> SchemaRecord {
        let schema = crate::domain::to_tables(&self.diagram);
        let sql = notes_comment(&self.diagram) + &crate::domain::to_sql(&schema, dialect);
        SchemaRecord { tables: schema.tables, issues: schema.issues, sql }
    }

    // ---- whole diagram ----

    pub fn set_title(&mut self, title: &str) {
        let d = Diagram { title: title.trim().into(), ..self.diagram.clone() };
        self.commit(d, Some("title".into()));
    }

    pub fn set_notes(&mut self, notes: &str) {
        let d = Diagram { notes: notes.trim_end().into(), ..self.diagram.clone() };
        self.commit(d, Some("notes".into()));
    }

    pub fn set_notation(&mut self, notation: Notation) {
        let d = Diagram { notation, ..self.diagram.clone() };
        self.commit(d, None);
    }

    pub fn move_to(&mut self, positions: &[(String, f64, f64)]) {
        let known = self.diagram.ids();
        let round1 = |v: f64| (v * 10.0).round_ties_even() / 10.0;
        let moves: Vec<(String, Point)> = positions.iter().filter(|(id, _, _)| known.contains(id))
            .map(|(id, x, y)| (id.clone(), Point::new(round1(*x), round1(*y)))).collect();
        let d = self.diagram.moved(&moves);
        self.commit(d, None);
    }

    pub fn delete(&mut self, ids: &[String]) {
        let d = self.diagram.without(ids);
        self.commit(d, None);
    }

    /// copies of entities | classes (+ what joins only them)
    pub fn duplicate(&mut self, ids: &[String], offset: f64) -> Vec<String> {
        let part = self.part(ids);
        self.insert(part, offset, offset)
    }

    /// selection as own diagram (clipboard)
    pub fn copy(&self, ids: &[String]) -> AppResult<Vec<u8>> {
        self.files.encode(&self.part(ids), FileFormat::Ligature, None)
    }

    /// copied items @ (x, y) if given, else a bit down-right of where they were
    pub fn paste(&mut self, data: &[u8], at: Option<(f64, f64)>) -> AppResult<Vec<String>> {
        let part = self.files.decode(data)?;
        if part.kind != self.diagram.kind {
            return Err(not_found("Those items belong in a different kind of diagram."));
        }
        let nodes: Vec<Point> = part.entities.iter().map(|e| e.pos).chain(part.relationships.iter().map(|r| r.pos))
            .chain(part.classes.iter().map(|c| c.pos)).collect();
        if nodes.is_empty() {
            return Ok(vec![]);
        }
        let (dx, dy) = match at {
            None => (30.0, 30.0),
            Some((x, y)) => {
                let n = nodes.len() as f64;
                (x - nodes.iter().map(|p| p.x).sum::<f64>() / n, y - nodes.iter().map(|p| p.y).sum::<f64>() / n)
            }
        };
        let snap = |v: f64| (v / 10.0).round_ties_even() * 10.0;
        Ok(self.insert(part, snap(dx), snap(dy)))
    }

    fn part(&self, ids: &[String]) -> Diagram {
        let d = &self.diagram;
        let has = |id: &str| ids.iter().any(|i| i == id);
        let entities: Vec<Entity> = d.entities.iter().filter(|e| has(&e.id)).cloned().collect();
        let kept = |id: &str| entities.iter().any(|e| e.id == id);
        let classes: Vec<UmlClass> = d.classes.iter().filter(|c| has(&c.id)).cloned().collect();
        let kept_class = |id: &str| classes.iter().any(|c| c.id == id);
        let mut part = Diagram::new(d.kind);
        part.notation = d.notation;
        part.relationships = d.relationships.iter()
            .filter(|r| !r.participants.is_empty() && r.participants.iter().all(|p| kept(&p.entity_id))).cloned().collect();
        part.links = d.links.iter().filter(|l| kept_class(&l.source) && kept_class(&l.target)).cloned().collect();
        part.generalisations = d.generalisations.iter().filter(|g| kept(&g.parent) && g.children.iter().any(|c| kept(c)))
            .map(|g| Generalisation { children: g.children.iter().filter(|c| kept(c)).cloned().collect(), ..g.clone() }).collect();
        part.entities = entities;
        part.classes = classes;
        part
    }

    /// part with new ids (+ names that don't clash), moved by (dx, dy)
    fn insert(&mut self, part: Diagram, dx: f64, dy: f64) -> Vec<String> {
        let mut d = self.diagram.clone();
        let mut new: Vec<(String, String)> = vec![];
        let moved = |p: Point| Point::new(p.x + dx, p.y + dy);
        let get = |new: &[(String, String)], old: &str| new.iter().find(|(o, _)| o == old).map(|(_, n)| n.clone()).unwrap_or_default();
        for e in &part.entities {
            let id = (self.new_id)();
            new.push((e.id.clone(), id.clone()));
            let taken: Vec<String> = d.entities.iter().map(|x| x.name.clone()).collect();
            d = d.put(Item::Entity(Entity { id, pos: moved(e.pos), name: unique_name(&e.name, &taken), ..e.clone() }));
        }
        for c in &part.classes {
            let id = (self.new_id)();
            new.push((c.id.clone(), id.clone()));
            let taken: Vec<String> = d.classes.iter().map(|x| x.name.clone()).collect();
            d = d.put(Item::Class(UmlClass { id, pos: moved(c.pos), name: unique_name(&c.name, &taken), ..c.clone() }));
        }
        for r in &part.relationships {
            let id = (self.new_id)();
            new.push((r.id.clone(), id.clone()));
            let participants = r.participants.iter().map(|p| Participant { entity_id: get(&new, &p.entity_id), ..p.clone() }).collect();
            d = d.put(Item::Relationship(Relationship { id, pos: moved(r.pos), participants, ..r.clone() }));
        }
        for l in &part.links {
            let id = (self.new_id)();
            new.push((l.id.clone(), id.clone()));
            d = d.put(Item::Link(Link { id, source: get(&new, &l.source), target: get(&new, &l.target), ..l.clone() }));
        }
        for g in &part.generalisations {
            let id = (self.new_id)();
            new.push((g.id.clone(), id.clone()));
            let children = g.children.iter().map(|c| get(&new, c)).collect();
            d = d.put(Item::Generalisation(Generalisation { id, parent: get(&new, &g.parent), children, ..g.clone() }));
        }
        self.commit(d, None);
        new.into_iter().map(|(_, n)| n).collect()
    }

    /// arrow keys: move selection a small step
    pub fn nudge(&mut self, ids: &[String], dx: f64, dy: f64) {
        let d = &self.diagram;
        let has = |id: &str| ids.iter().any(|i| i == id);
        let positions: Vec<(String, Point)> = d.entities.iter().map(|e| (&e.id, e.pos)).chain(d.relationships.iter().map(|r| (&r.id, r.pos)))
            .chain(d.classes.iter().map(|c| (&c.id, c.pos))).filter(|(id, _)| has(id))
            .map(|(id, p)| (id.clone(), Point::new(p.x + dx, p.y + dy))).collect();
        if !positions.is_empty() {
            let d = d.moved(&positions);
            self.commit(d, Some("nudge".into()));
        }
    }

    // ---- er ----

    pub fn add_entity(&mut self, x: f64, y: f64, name: &str) -> String {
        let id = (self.new_id)();
        let taken: Vec<String> = self.diagram.entities.iter().map(|e| e.name.clone()).collect();
        let e = Entity::new(&id, &unique_name(name, &taken), Point::new(x, y));
        let d = self.diagram.put(Item::Entity(e));
        self.commit(d, None);
        id
    }

    pub fn update_entity(&mut self, id: &str, data: &EntityInput) -> AppResult {
        let e = self.diagram.entity(id).ok_or_else(gone)?.clone();
        let name = if data.name.trim().is_empty() { e.name.clone() } else { data.name.trim().into() };
        let d = self.diagram.put(Item::Entity(Entity { name, weak: data.weak, notes: data.notes.trim_end().into(),
                                                       attributes: attributes(&data.attributes), ..e }));
        self.commit(d, Some(format!("edit:{id}")));
        Ok(())
    }

    pub fn add_relationship(&mut self, entity_ids: &[String], name: &str, at: Option<(f64, f64)>) -> AppResult<String> {
        let entities: Vec<Entity> = entity_ids.iter().map(|i| self.diagram.entity(i).cloned().ok_or_else(gone)).collect::<AppResult<_>>()?;
        let (x, y) = match at {
            Some(p) => p,
            None => {
                let n = entities.len().max(1) as f64;
                let mut x = entities.iter().map(|e| e.pos.x).sum::<f64>() / n;
                let y = entities.iter().map(|e| e.pos.y).sum::<f64>() / n;
                let mut distinct = entity_ids.to_vec();
                distinct.sort();
                distinct.dedup();
                if distinct.len() == 1 {
                    x += 190.0; // recursive: beside the entity
                }
                (x, y)
            }
        };
        let id = (self.new_id)();
        let taken: Vec<String> = self.diagram.relationships.iter().map(|r| r.name.clone()).collect();
        let participants = entities.iter().map(|e| Participant::new(&e.id, Cardinality::simple(0, true), "")).collect();
        let r = Relationship::new(&id, &unique_name(name, &taken), Point::new(x, y), participants);
        let d = self.diagram.put(Item::Relationship(r));
        self.commit(d, None);
        Ok(id)
    }

    pub fn update_relationship(&mut self, id: &str, data: &RelationshipInput) -> AppResult {
        let r = self.diagram.relationship(id).ok_or_else(gone)?.clone();
        let mut participants = vec![];
        for p in &data.participants {
            if self.diagram.entity(&p.entity_id).is_none() {
                return Err(not_found("That entity no longer exists."));
            }
            let cardinality = Cardinality::parse(&p.cardinality).map_err(AppError::NotFound)?;
            participants.push(Participant::new(&p.entity_id, cardinality, p.role.trim()));
        }
        let name = if data.name.trim().is_empty() { r.name.clone() } else { data.name.trim().into() };
        let d = self.diagram.put(Item::Relationship(Relationship { name, participants, attributes: attributes(&data.attributes),
                                                                   notes: data.notes.trim_end().into(), ..r }));
        self.commit(d, Some(format!("edit:{id}")));
        Ok(())
    }

    /// binary relationship: swap (min,max) of the two sides (each keeps its role)
    pub fn swap_cardinalities(&mut self, id: &str) -> AppResult {
        let r = self.diagram.relationship(id).ok_or_else(gone)?.clone();
        if r.participants.len() != 2 {
            return Err(not_found("Only a relationship between two entities can swap its cardinalities."));
        }
        let (a, b) = (&r.participants[0], &r.participants[1]);
        let participants = vec![Participant { cardinality: b.cardinality, ..a.clone() }, Participant { cardinality: a.cardinality, ..b.clone() }];
        let d = self.diagram.put(Item::Relationship(Relationship { participants, ..r }));
        self.commit(d, None);
        Ok(())
    }

    /// `child` isa `parent` ; joins parent's generalisation if any ; ret its id
    pub fn add_generalisation(&mut self, child: &str, parent: &str) -> AppResult<String> {
        self.diagram.entity(child).ok_or_else(gone)?;
        self.diagram.entity(parent).ok_or_else(gone)?;
        if child == parent {
            return Err(not_found("An entity can't be a specialisation of itself."));
        }
        if self.ancestors(parent).iter().any(|a| a == child) {
            return Err(not_found("That would make a circle of specialisations."));
        }
        if let Some(existing) = self.diagram.generalisations.iter().find(|g| g.parent == parent).cloned() {
            if !existing.children.iter().any(|c| c == child) {
                let mut children = existing.children.clone();
                children.push(child.into());
                let d = self.diagram.put(Item::Generalisation(Generalisation { children, ..existing.clone() }));
                self.commit(d, None);
            }
            return Ok(existing.id);
        }
        let id = (self.new_id)();
        let d = self.diagram.put(Item::Generalisation(Generalisation::new(&id, parent, vec![child.into()])));
        self.commit(d, None);
        Ok(id)
    }

    fn ancestors(&self, entity: &str) -> Vec<String> {
        let mut found: Vec<String> = vec![];
        let mut frontier = vec![entity.to_string()];
        while !frontier.is_empty() {
            let mut parents: Vec<String> = self.diagram.generalisations.iter()
                .filter(|g| g.children.iter().any(|c| frontier.contains(c))).map(|g| g.parent.clone())
                .filter(|p| !found.contains(p)).collect();
            parents.sort();
            parents.dedup();
            found.extend(parents.iter().cloned());
            frontier = parents;
        }
        found
    }

    pub fn update_generalisation(&mut self, id: &str, data: &GeneralisationInput) -> AppResult {
        let g = self.diagram.generalisation(id).ok_or_else(gone)?.clone();
        let children: Vec<String> = data.children.iter().filter(|c| self.diagram.entity(c).is_some() && **c != g.parent).cloned().collect();
        if children.is_empty() {
            let d = self.diagram.without(&[id.to_string()]);
            self.commit(d, None);
            return Ok(());
        }
        let d = self.diagram.put(Item::Generalisation(Generalisation { children, total: data.total, exclusive: data.exclusive,
                                                                       mapping: data.mapping, ..g }));
        self.commit(d, Some(format!("edit:{id}")));
        Ok(())
    }

    // ---- uml ----

    pub fn add_class(&mut self, x: f64, y: f64, name: &str) -> String {
        let id = (self.new_id)();
        let taken: Vec<String> = self.diagram.classes.iter().map(|c| c.name.clone()).collect();
        let d = self.diagram.put(Item::Class(UmlClass::new(&id, &unique_name(name, &taken), Point::new(x, y))));
        self.commit(d, None);
        id
    }

    pub fn update_class(&mut self, id: &str, data: &ClassInput) -> AppResult {
        let c = self.diagram.uml_class(id).ok_or_else(gone)?.clone();
        let name = if data.name.trim().is_empty() { c.name.clone() } else { data.name.trim().into() };
        let d = self.diagram.put(Item::Class(UmlClass { name, kind: data.kind, attributes: members(&data.attributes),
                                                        operations: members(&data.operations), notes: data.notes.trim_end().into(), ..c }));
        self.commit(d, Some(format!("edit:{id}")));
        Ok(())
    }

    pub fn add_link(&mut self, kind: LinkKind, source: &str, target: &str) -> AppResult<String> {
        self.diagram.uml_class(source).ok_or_else(gone)?;
        self.diagram.uml_class(target).ok_or_else(gone)?;
        let id = (self.new_id)();
        let d = self.diagram.put(Item::Link(Link::new(&id, kind, source, target)));
        self.commit(d, None);
        Ok(id)
    }

    pub fn update_link(&mut self, id: &str, data: &LinkInput) -> AppResult {
        let l = self.diagram.link(id).ok_or_else(gone)?.clone();
        let d = self.diagram.put(Item::Link(Link { kind: data.kind, source_multiplicity: data.source_multiplicity.trim().into(),
                                                   target_multiplicity: data.target_multiplicity.trim().into(), label: data.label.trim().into(), ..l }));
        self.commit(d, Some(format!("edit:{id}")));
        Ok(())
    }

    pub fn reverse_link(&mut self, id: &str) -> AppResult {
        let l = self.diagram.link(id).ok_or_else(gone)?.clone();
        let d = self.diagram.put(Item::Link(Link { source: l.target.clone(), target: l.source.clone(),
                                                   source_multiplicity: l.target_multiplicity.clone(),
                                                   target_multiplicity: l.source_multiplicity.clone(), ..l }));
        self.commit(d, None);
        Ok(())
    }
}

fn gone() -> AppError {
    not_found("That item is no longer in the diagram.")
}

fn attributes(items: &[AttributeInput]) -> Vec<Attribute> {
    items.iter().filter(|a| !a.name.trim().is_empty())
        .map(|a| Attribute::new(a.name.trim(), a.r#type.trim(), a.key, a.optional && !a.key)).collect()
}

fn members(text: &str) -> Vec<Member> {
    text.lines().filter_map(Member::parse).collect()
}

fn comment(text: &str) -> Vec<String> {
    text.trim().lines().map(|l| format!("-- {l}").trim_end().to_string()).collect()
}

/// diagram notes -> sql comments @ top
fn notes_comment(d: &Diagram) -> String {
    let mut lines = if d.notes.trim().is_empty() { vec![] } else { comment(&d.notes) };
    let items = d.entities.iter().map(|e| (&e.name, &e.notes)).chain(d.relationships.iter().map(|r| (&r.name, &r.notes)));
    for (name, notes) in items {
        if !notes.trim().is_empty() {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.extend(comment(&format!("{name}: {}", notes.trim())));
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut all = vec!["-- Notes".to_string()];
    all.extend(lines);
    all.join("\n") + "\n\n"
}
