//! er -> tables (logical model) -> `CREATE TABLE` (= python `domain/relational.py`, same school rules, same order)

use super::model::{casefold, Attribute, Cardinality, Diagram, Entity, Generalisation, Item, Mapping, Participant, Relationship};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// id prefix of relationships that stand for a generalisation
pub const ISA: &str = "isa:";
/// participant role: fk keeps key's own column names
pub const SAME_NAME: &str = "=";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Standard,
    Mysql,
    Postgresql,
    Sqlite,
}

impl Dialect {
    pub const ALL: [Dialect; 4] = [Dialect::Standard, Dialect::Mysql, Dialect::Postgresql, Dialect::Sqlite];
    pub fn value(self) -> &'static str {
        match self {
            Dialect::Standard => "standard",
            Dialect::Mysql => "mysql",
            Dialect::Postgresql => "postgresql",
            Dialect::Sqlite => "sqlite",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueKind {
    /// no identifier -> made-up `id`
    NoKey,
    WeakWithoutOwner,
    KeyCycle,
    TooFewParticipants,
    DuplicateTable,
    DuplicateColumn,
    /// into children need total + parent in no relationship ; else separate
    ChildrenNeedTotal,
    ChildrenNeedNoRelationships,
}

impl IssueKind {
    pub fn value(self) -> &'static str {
        match self {
            IssueKind::NoKey => "no_key",
            IssueKind::WeakWithoutOwner => "weak_without_owner",
            IssueKind::KeyCycle => "key_cycle",
            IssueKind::TooFewParticipants => "too_few_participants",
            IssueKind::DuplicateTable => "duplicate_table",
            IssueKind::DuplicateColumn => "duplicate_column",
            IssueKind::ChildrenNeedTotal => "children_need_total",
            IssueKind::ChildrenNeedNoRelationships => "children_need_no_relationships",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub kind: IssueKind,
    /// entity | relationship | table
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub r#type: String,
    pub primary: bool,
    pub nullable: bool,
    pub foreign: bool,
}

impl Column {
    fn new(name: &str, r#type: &str) -> Self {
        Column { name: name.into(), r#type: r#type.into(), primary: false, nullable: false, foreign: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignKey {
    pub columns: Vec<String>,
    pub table: String,
    pub references: Vec<String>,
    /// one-to-one
    pub unique: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub foreign_keys: Vec<ForeignKey>,
    /// id of entity | relationship
    pub source: String,
}

impl Table {
    pub fn primary_key(&self) -> Vec<String> {
        self.columns.iter().filter(|c| c.primary).map(|c| c.name.clone()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    pub tables: Vec<Table>,
    pub issues: Vec<Issue>,
}

// ---- names ----

/// safe sql name: accents dropped, spaces + punctuation -> `_`
pub fn identifier(name: &str) -> String {
    let text: String = name.nfkd().filter(|c| !is_combining_mark(*c)).collect();
    // python `re.sub(r"[^\w]+", "_", flags=ASCII)`
    let mut out = String::new();
    let mut in_run = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('_');
            in_run = true;
        }
    }
    let out = out.trim_matches('_');
    if out.is_empty() {
        return "unnamed".into();
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{out}")
    } else {
        out.into()
    }
}

fn type_or_default(t: &str) -> String {
    let t = t.trim();
    if t.is_empty() { "VARCHAR(50)".into() } else { t.into() }
}

// ---- er -> tables ----

struct Builder {
    name: String,
    source: String,
    columns: Vec<Column>,
    foreign_keys: Vec<ForeignKey>,
}

impl Builder {
    fn taken(&self) -> Vec<String> {
        self.columns.iter().map(|c| casefold(&c.name)).collect()
    }
    fn add(&mut self, column: Column, issues: &mut Vec<Issue>) {
        if self.taken().contains(&casefold(&column.name)) {
            issues.push(Issue { kind: IssueKind::DuplicateColumn, subject: format!("{}.{}", self.name, column.name) });
            return;
        }
        self.columns.push(column);
    }
    fn build(&self) -> Table {
        // key columns first
        let mut ordered: Vec<Column> = self.columns.iter().filter(|c| c.primary).cloned().collect();
        ordered.extend(self.columns.iter().filter(|c| !c.primary).cloned());
        Table { name: self.name.clone(), columns: ordered, foreign_keys: self.foreign_keys.clone(), source: self.source.clone() }
    }
}

fn fk_names(target: &str, key: &[Column], role: &str, taken: &mut Vec<String>) -> Vec<String> {
    let mut names = vec![];
    for column in key {
        let base = if role == SAME_NAME {
            column.name.clone()
        } else if !role.is_empty() {
            format!("{}_{}", column.name, identifier(role))
        } else if casefold(&column.name).contains(&casefold(target)) {
            column.name.clone() // "id_classe" stays
        } else {
            format!("{}_{}", column.name, target.to_lowercase())
        };
        let (mut name, mut n) = (base.clone(), 2);
        while taken.contains(&casefold(&name)) {
            name = format!("{base}_{n}");
            n += 1;
        }
        taken.push(casefold(&name));
        names.push(name);
    }
    names
}

/// other side of a binary relationship that identifies weak `e`
fn identifying<'a>(e: &Entity, r: &'a Relationship) -> Option<&'a Participant> {
    if !e.weak || r.participants.len() != 2 || r.recursive() {
        return None;
    }
    let mine = r.participants.iter().find(|p| p.entity_id == e.id)?;
    if mine.cardinality.min >= 1 && !mine.cardinality.many {
        return r.participants.iter().find(|p| p.entity_id != e.id);
    }
    None
}

struct Tables<'d> {
    diagram: &'d Diagram,
    builders: Vec<(String, Builder)>,
    keys: Vec<(String, Vec<Column>)>,
    handled: Vec<String>,
    visiting: Vec<String>,
    issues: Vec<Issue>,
}

impl<'d> Tables<'d> {
    fn builder(&mut self, id: &str) -> &mut Builder {
        &mut self.builders.iter_mut().find(|(i, _)| i == id).unwrap().1
    }
    fn table_name(&self, id: &str) -> String {
        self.builders.iter().find(|(i, _)| i == id).unwrap().1.name.clone()
    }

    fn key_of(&mut self, entity_id: &str) -> Vec<Column> {
        if let Some((_, k)) = self.keys.iter().find(|(i, _)| i == entity_id) {
            return k.clone();
        }
        let diagram: &'d Diagram = self.diagram;
        let e = diagram.entity(entity_id).unwrap();
        if self.visiting.iter().any(|v| v == entity_id) {
            self.issues.push(Issue { kind: IssueKind::KeyCycle, subject: e.name.clone() });
            return vec![];
        }
        self.visiting.push(entity_id.into());
        let own: Vec<Column> = e.key().iter().map(|a| Column { primary: true, ..Column::new(&identifier(&a.name), &type_or_default(&a.r#type)) }).collect();
        for c in &own {
            let mut issues = std::mem::take(&mut self.issues);
            self.builder(entity_id).add(c.clone(), &mut issues);
            self.issues = issues;
        }
        let mut borrowed = vec![];
        for r in &diagram.relationships {
            let Some(owner) = identifying(e, r) else { continue };
            let owner_key = self.key_of(&owner.entity_id);
            let target = self.table_name(&owner.entity_id);
            let mut taken = self.builder(entity_id).taken();
            let names = fk_names(&target, &owner_key, &owner.role, &mut taken);
            let mut issues = std::mem::take(&mut self.issues);
            for (name, column) in names.iter().zip(&owner_key) {
                let col = Column { primary: true, foreign: true, ..Column::new(name, &column.r#type) };
                self.builder(entity_id).add(col.clone(), &mut issues);
                borrowed.push(col);
            }
            let b = self.builder(entity_id);
            b.foreign_keys.push(ForeignKey { columns: names, table: target, references: owner_key.iter().map(|c| c.name.clone()).collect(),
                                             unique: false });
            add_attributes(b, r, false, &mut issues);
            self.issues = issues;
            self.handled.push(r.id.clone());
        }
        if e.weak && borrowed.is_empty() {
            self.issues.push(Issue { kind: IssueKind::WeakWithoutOwner, subject: e.name.clone() });
        }
        let mut key: Vec<Column> = own.into_iter().chain(borrowed).collect();
        if key.is_empty() {
            if !e.weak {
                self.issues.push(Issue { kind: IssueKind::NoKey, subject: e.name.clone() });
            }
            let taken = self.builder(entity_id).taken();
            let made_up = Column { primary: true, ..Column::new(&free_name("id", &taken), "INT") };
            let mut issues = std::mem::take(&mut self.issues);
            self.builder(entity_id).add(made_up.clone(), &mut issues);
            self.issues = issues;
            key = vec![made_up];
        }
        self.visiting.retain(|v| v != entity_id);
        self.keys.push((entity_id.into(), key.clone()));
        key
    }
}

pub fn to_tables(diagram: &Diagram) -> Schema {
    let mut issues = vec![];
    let diagram = without_generalisations(diagram, &mut issues);
    let mut names_used: Vec<String> = vec![];
    let mut new_builder = |name: &str, source: &str, issues: &mut Vec<Issue>| {
        let mut table = identifier(name);
        if names_used.contains(&casefold(&table)) {
            issues.push(Issue { kind: IssueKind::DuplicateTable, subject: table.clone() });
            let (base, mut n) = (table.clone(), 2);
            while names_used.contains(&casefold(&table)) {
                table = format!("{base}_{n}");
                n += 1;
            }
        }
        names_used.push(casefold(&table));
        Builder { name: table, source: source.into(), columns: vec![], foreign_keys: vec![] }
    };
    let mut builders = vec![];
    for e in &diagram.entities {
        builders.push((e.id.clone(), new_builder(&e.name, &e.id, &mut issues)));
    }
    let mut t = Tables { diagram: &diagram, builders, keys: vec![], handled: vec![], visiting: vec![], issues };
    for e in &diagram.entities {
        t.key_of(&e.id);
    }
    for e in &diagram.entities {
        let mut issues = std::mem::take(&mut t.issues);
        for a in &e.attributes {
            if !a.key {
                t.builder(&e.id).add(Column { nullable: a.optional, ..Column::new(&identifier(&a.name), &type_or_default(&a.r#type)) }, &mut issues);
            }
        }
        t.issues = issues;
    }
    let mut extra: Vec<Builder> = vec![];
    for r in &diagram.relationships {
        if t.handled.contains(&r.id) {
            continue;
        }
        let parts: Vec<&Participant> = r.participants.iter().filter(|p| diagram.entity(&p.entity_id).is_some()).collect();
        if parts.len() < 2 {
            t.issues.push(Issue { kind: IssueKind::TooFewParticipants, subject: r.name.clone() });
            continue;
        }
        if let Some(hi) = holder(&parts) {
            let holder_p = parts[hi];
            let other = parts[1 - hi];
            let target_key = t.keys.iter().find(|(i, _)| *i == other.entity_id).unwrap().1.clone();
            let target = t.table_name(&other.entity_id);
            let role = if r.recursive() && !other.role.is_empty() {
                other.role.clone()
            } else if r.recursive() {
                identifier(&r.name)
            } else {
                String::new()
            };
            let mut taken = t.builder(&holder_p.entity_id).taken();
            let names = fk_names(&target, &target_key, &role, &mut taken);
            let nullable = holder_p.cardinality.min == 0;
            let mut issues = std::mem::take(&mut t.issues);
            let b = t.builder(&holder_p.entity_id);
            for (name, column) in names.iter().zip(&target_key) {
                b.add(Column { nullable, foreign: true, ..Column::new(name, &column.r#type) }, &mut issues);
            }
            let one_to_one = !other.cardinality.many;
            b.foreign_keys.push(ForeignKey { columns: names, table: target, references: target_key.iter().map(|c| c.name.clone()).collect(),
                                             unique: one_to_one });
            add_attributes(b, r, nullable, &mut issues);
            t.issues = issues;
            continue;
        }
        // many-to-many | >= 3 entities: own table
        let mut issues = std::mem::take(&mut t.issues);
        let mut b = new_builder(&r.name, &r.id, &mut issues);
        for (index, p) in parts.iter().enumerate() {
            let target_key = t.keys.iter().find(|(i, _)| *i == p.entity_id).unwrap().1.clone();
            let target = t.table_name(&p.entity_id);
            let role = if !p.role.is_empty() { p.role.clone() } else if r.recursive() { (index + 1).to_string() } else { String::new() };
            let mut taken = b.taken();
            let names = fk_names(&target, &target_key, &role, &mut taken);
            for (name, column) in names.iter().zip(&target_key) {
                b.add(Column { primary: true, foreign: true, ..Column::new(name, &column.r#type) }, &mut issues);
            }
            b.foreign_keys.push(ForeignKey { columns: names, table: target, references: target_key.iter().map(|c| c.name.clone()).collect(),
                                             unique: false });
        }
        for a in &r.attributes {
            b.add(Column { primary: a.key, nullable: a.optional && !a.key, ..Column::new(&identifier(&a.name), &type_or_default(&a.r#type)) },
                  &mut issues);
        }
        t.issues = issues;
        extra.push(b);
    }
    let mut tables: Vec<Table> = diagram.entities.iter().map(|e| t.builders.iter().find(|(i, _)| *i == e.id).unwrap().1.build()).collect();
    tables.extend(extra.iter().map(|b| b.build()));
    Schema { tables, issues: t.issues }
}

/// side of a binary relationship that gets the fk ; none -> own table
fn holder(parts: &[&Participant]) -> Option<usize> {
    if parts.len() != 2 {
        return None;
    }
    let (a, b) = (parts[0].cardinality, parts[1].cardinality);
    if !a.many && b.many {
        return Some(0);
    }
    if !b.many && a.many {
        return Some(1);
    }
    if !a.many && !b.many {
        return Some(if b.min > a.min { 1 } else { 0 });
    }
    None
}

fn add_attributes(b: &mut Builder, r: &Relationship, nullable: bool, issues: &mut Vec<Issue>) {
    for a in &r.attributes {
        b.add(Column { nullable: nullable || a.optional, ..Column::new(&identifier(&a.name), &type_or_default(&a.r#type)) }, issues);
    }
}

fn free_name(base: &str, taken: &[String]) -> String {
    let (mut name, mut n) = (base.to_string(), 2);
    while taken.contains(&casefold(&name)) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

// ---- tables -> sql ----

const RESERVED: &[&str] = &[
    "add", "all", "alter", "and", "as", "asc", "between", "by", "case", "check", "column",
    "constraint", "create", "cross", "current_date", "database", "default", "delete", "desc",
    "distinct", "drop", "else", "end", "exists", "foreign", "from", "full", "group", "having",
    "in", "index", "inner", "insert", "into", "is", "join", "key", "left", "like", "limit",
    "not", "null", "on", "or", "order", "outer", "primary", "references", "right", "select",
    "set", "table", "then", "to", "union", "unique", "update", "user", "values", "when",
    "where", "with",
];

pub fn quote(name: &str, dialect: Dialect) -> String {
    let folded = casefold(name);
    if !RESERVED.contains(&folded.as_str()) {
        return name.into();
    }
    if dialect == Dialect::Mysql { format!("`{name}`") } else { format!("\"{name}\"") }
}

pub fn column_type(text: &str, dialect: Dialect) -> String {
    // python: `[\w\s(),]+` (unicode \w) -> collapse spaces + upper
    let simple = !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_' || c.is_whitespace() || matches!(c, '(' | ')' | ','));
    let text = if simple { text.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase() } else { text.to_string() };
    if dialect == Dialect::Postgresql {
        return match text.as_str() {
            "DATETIME" => "TIMESTAMP".into(),
            "DOUBLE" => "DOUBLE PRECISION".into(),
            "TINYINT" => "SMALLINT".into(),
            "TINYINT(1)" => "BOOLEAN".into(),
            _ => text,
        };
    }
    text
}

/// `CREATE TABLE` each after the tables it refers to ; fk cycles -> `ALTER TABLE` after
pub fn to_sql(schema: &Schema, dialect: Dialect) -> String {
    let q = |name: &str| quote(name, dialect);
    let known = |name: &str| schema.tables.iter().any(|t| t.name == name);
    let mut ordered: Vec<(&Table, Vec<&ForeignKey>)> = vec![];
    let mut deferred: Vec<(&Table, &ForeignKey)> = vec![];
    let mut placed: Vec<String> = vec![];
    let mut remaining: Vec<&Table> = schema.tables.iter().collect();
    while !remaining.is_empty() {
        let mut ready: Vec<&Table> = remaining.iter().copied()
            .filter(|t| t.foreign_keys.iter().all(|fk| placed.contains(&fk.table) || fk.table == t.name || !known(&fk.table)))
            .collect();
        if ready.is_empty() {
            ready = vec![remaining[0]]; // cycle: place first, forward keys later
        }
        for t in ready {
            let later: Vec<&ForeignKey> = t.foreign_keys.iter()
                .filter(|fk| !placed.contains(&fk.table) && fk.table != t.name && known(&fk.table)).collect();
            deferred.extend(later.iter().map(|fk| (t, *fk)));
            ordered.push((t, t.foreign_keys.iter().filter(|fk| !later.contains(fk)).collect()));
            placed.push(t.name.clone());
            remaining.retain(|r| !std::ptr::eq(*r, t));
        }
    }
    let joined = |names: &[String]| names.iter().map(|n| q(n)).collect::<Vec<_>>().join(", ");
    let fk_clause = |fk: &ForeignKey| format!("    FOREIGN KEY ({}) REFERENCES {} ({})", joined(&fk.columns), q(&fk.table), joined(&fk.references));
    let mut out = vec![];
    if dialect == Dialect::Sqlite {
        out.push("PRAGMA foreign_keys = ON;\n".to_string());
    }
    for (table, fks) in &ordered {
        let mut lines = vec![];
        for c in &table.columns {
            let null = if c.primary || !c.nullable { " NOT NULL" } else { "" };
            lines.push(format!("    {} {}{null}", q(&c.name), column_type(&c.r#type, dialect)));
        }
        let pk = table.primary_key();
        if !pk.is_empty() {
            lines.push(format!("    PRIMARY KEY ({})", joined(&pk)));
        }
        for fk in fks {
            if fk.unique && fk.columns != pk {
                lines.push(format!("    UNIQUE ({})", joined(&fk.columns)));
            }
            lines.push(fk_clause(fk));
        }
        let tail = if dialect == Dialect::Mysql { " ENGINE=InnoDB" } else { "" };
        out.push(format!("CREATE TABLE {} (\n{}\n){tail};\n", q(&table.name), lines.join(",\n")));
    }
    for (table, fk) in deferred {
        if fk.unique {
            out.push(format!("ALTER TABLE {} ADD UNIQUE ({});\n", q(&table.name), joined(&fk.columns)));
        }
        out.push(format!("ALTER TABLE {} ADD{};\n", q(&table.name), &fk_clause(fk)[3..]));
    }
    out.join("\n")
}

// ---- generalisations -> plain er ----

fn depth(g: &Generalisation, by_child: &[(String, Generalisation)]) -> usize {
    let (mut depth, mut parent, mut seen) = (0, g.parent.clone(), Vec::<String>::new());
    while let Some((_, up)) = by_child.iter().find(|(c, _)| *c == parent) {
        if seen.contains(&parent) {
            break;
        }
        seen.push(parent.clone());
        parent = up.parent.clone();
        depth += 1;
    }
    depth
}

fn distinct(name: &str, taken: &[String], prefix: &str) -> String {
    if !taken.contains(&casefold(name)) { name.into() } else { format!("{prefix}_{name}") }
}

/// each generalisation rewritten as it asks, deepest first => rest sees only entities + relationships
pub fn without_generalisations(diagram: &Diagram, issues: &mut Vec<Issue>) -> Diagram {
    if diagram.generalisations.is_empty() {
        return diagram.clone();
    }
    // python dict: later generalisation wins a child
    let mut by_child: Vec<(String, Generalisation)> = vec![];
    for g in &diagram.generalisations {
        for c in &g.children {
            by_child.retain(|(k, _)| k != c);
            by_child.push((c.clone(), g.clone()));
        }
    }
    let mut pending: Vec<&Generalisation> = diagram.generalisations.iter().collect();
    pending.sort_by_key(|g| std::cmp::Reverse(depth(g, &by_child))); // stable = python sorted
    let mut d = Diagram { generalisations: vec![], ..diagram.clone() };
    let mut renamed: Vec<(String, String)> = vec![]; // entity id -> entity it was merged into
    let lookup = |renamed: &[(String, String)], id: &str| renamed.iter().find(|(k, _)| k == id).map(|(_, v)| v.clone()).unwrap_or_else(|| id.into());
    for g in pending {
        let parent_id = lookup(&renamed, &g.parent);
        let children_ids: Vec<String> = g.children.iter().map(|c| lookup(&renamed, c)).collect();
        if d.entity(&parent_id).is_none() || !children_ids.iter().any(|c| d.entity(c).is_some()) {
            continue;
        }
        let parent = d.entity(&parent_id).unwrap().clone();
        let children: Vec<Entity> = children_ids.iter().filter(|c| **c != parent_id).filter_map(|c| d.entity(c).cloned()).collect();
        let mut mapping = g.mapping;
        if mapping == Mapping::IntoChildren {
            let takes_part = d.relationships.iter().any(|r| r.participants.iter().any(|p| p.entity_id == parent_id))
                || by_child.iter().any(|(c, _)| *c == parent_id);
            if !g.total {
                issues.push(Issue { kind: IssueKind::ChildrenNeedTotal, subject: parent.name.clone() });
                mapping = Mapping::Separate;
            } else if takes_part {
                issues.push(Issue { kind: IssueKind::ChildrenNeedNoRelationships, subject: parent.name.clone() });
                mapping = Mapping::Separate;
            }
        }
        match mapping {
            Mapping::Separate => d = separate(&d, g, &parent, &children),
            Mapping::IntoParent => {
                d = into_parent(&d, g, &parent, &children);
                let merged: Vec<String> = children.iter().map(|c| c.id.clone()).collect();
                for c in &children {
                    set(&mut renamed, &c.id, &parent.id);
                }
                for (_, v) in renamed.iter_mut() {
                    if merged.contains(v) {
                        *v = parent.id.clone();
                    }
                }
            }
            Mapping::IntoChildren => d = into_children(&d, &parent, &children),
        }
    }
    d
}

fn set(map: &mut Vec<(String, String)>, k: &str, v: &str) {
    match map.iter_mut().find(|(key, _)| key == k) {
        Some(slot) => slot.1 = v.into(),
        None => map.push((k.into(), v.into())),
    }
}

/// each child keeps its table, keyed by parent's key (fk too)
fn separate(d: &Diagram, g: &Generalisation, parent: &Entity, children: &[Entity]) -> Diagram {
    let mut d = d.clone();
    for child in children {
        let attributes = child.attributes.iter().map(|a| Attribute { key: false, ..a.clone() }).collect();
        d = d.put(Item::Entity(Entity { weak: true, attributes, ..child.clone() }));
        d = d.put(Item::Relationship(Relationship::new(
            &format!("{ISA}{}:{}", g.id, child.id), &format!("{} ISA {}", child.name, parent.name), child.pos,
            vec![Participant::new(&child.id, Cardinality::simple(1, false), ""),
                 Participant::new(&parent.id, Cardinality::simple(0, false), SAME_NAME)])));
    }
    d
}

/// one table = parent's + every child attribute (may be empty) + which child a row is
fn into_parent(d: &Diagram, g: &Generalisation, parent: &Entity, children: &[Entity]) -> Diagram {
    let mut attributes = parent.attributes.clone();
    let mut taken: Vec<String> = attributes.iter().map(|a| casefold(&a.name)).collect();
    for child in children {
        for a in &child.attributes {
            let name = distinct(&a.name, &taken, &child.name.to_lowercase());
            taken.push(casefold(&name));
            attributes.push(Attribute::new(&name, &a.r#type, false, true));
        }
    }
    if g.exclusive {
        let name = distinct("tipo", &taken, &parent.name.to_lowercase());
        attributes.push(Attribute::new(&name, "VARCHAR(30)", false, !g.total));
    } else {
        for child in children {
            let name = distinct(&format!("is_{}", child.name.to_lowercase()), &taken, &parent.name.to_lowercase());
            taken.push(casefold(&name));
            attributes.push(Attribute::new(&name, "BOOLEAN", false, false));
        }
    }
    let mut d = d.put(Item::Entity(Entity { attributes, ..parent.clone() }));
    let ids: Vec<&str> = children.iter().map(|c| c.id.as_str()).collect();
    for r in &mut d.relationships {
        for p in &mut r.participants {
            if ids.contains(&p.entity_id.as_str()) {
                p.entity_id = parent.id.clone();
                p.cardinality = Cardinality::simple(0, p.cardinality.many);
            }
        }
    }
    d.entities.retain(|e| !ids.contains(&e.id.as_str()));
    d
}

/// table per child, parent attributes (+ key) first
fn into_children(d: &Diagram, parent: &Entity, children: &[Entity]) -> Diagram {
    let mut d = d.clone();
    for child in children {
        let taken: Vec<String> = parent.attributes.iter().map(|a| casefold(&a.name)).collect();
        let own = child.attributes.iter().map(|a| {
            if taken.contains(&casefold(&a.name)) {
                Attribute { name: distinct(&a.name, &taken, &child.name.to_lowercase()), key: false, ..a.clone() }
            } else {
                Attribute { key: false, ..a.clone() }
            }
        });
        let attributes = parent.attributes.iter().cloned().chain(own).collect();
        d = d.put(Item::Entity(Entity { attributes, ..child.clone() }));
    }
    d.entities.retain(|e| e.id != parent.id);
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_like_python() {
        assert_eq!(identifier("Città d'arte"), "Citta_d_arte");
        assert_eq!(identifier("2 ruote"), "_2_ruote");
        assert_eq!(identifier("!!"), "unnamed");
    }

    #[test]
    fn reserved_words_quoted() {
        assert_eq!(quote("order", Dialect::Mysql), "`order`");
        assert_eq!(quote("Order", Dialect::Standard), "\"Order\"");
        assert_eq!(quote("nome", Dialect::Standard), "nome");
    }
}
