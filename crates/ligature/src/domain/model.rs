//! diagram = er (entities + relationships + generalisations) | uml (classes + links) (= python `domain/model.py`)
//! plain values ; edit -> new value ; pos = box centre in scene units

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagramKind {
    Er,
    Uml,
}

impl DiagramKind {
    pub fn value(self) -> &'static str {
        match self {
            DiagramKind::Er => "er",
            DiagramKind::Uml => "uml",
        }
    }
    pub fn parse(v: &str) -> Option<Self> {
        match v {
            "er" => Some(DiagramKind::Er),
            "uml" => Some(DiagramKind::Uml),
            _ => None,
        }
    }
}

/// er picture only ; model same
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notation {
    Chen,
    CrowsFoot,
}

impl Notation {
    pub fn value(self) -> &'static str {
        match self {
            Notation::Chen => "chen",
            Notation::CrowsFoot => "crows_foot",
        }
    }
    pub fn parse(v: &str) -> Option<Self> {
        match v {
            "chen" => Some(Notation::Chen),
            "crows_foot" => Some(Notation::CrowsFoot),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassKind {
    Class,
    Abstract,
    Interface,
    Enum,
}

impl ClassKind {
    pub const ALL: [ClassKind; 4] = [ClassKind::Class, ClassKind::Abstract, ClassKind::Interface, ClassKind::Enum];
    pub fn value(self) -> &'static str {
        match self {
            ClassKind::Class => "class",
            ClassKind::Abstract => "abstract",
            ClassKind::Interface => "interface",
            ClassKind::Enum => "enum",
        }
    }
    pub fn parse(v: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.value() == v)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Association,
    /// open arrow @ target
    Directed,
    /// hollow diamond @ source
    Aggregation,
    /// filled diamond @ source
    Composition,
    /// hollow triangle @ target
    Inheritance,
    /// dashed + hollow triangle @ target
    Realization,
    /// dashed + open arrow @ target
    Dependency,
}

impl LinkKind {
    pub const ALL: [LinkKind; 7] = [LinkKind::Association, LinkKind::Directed, LinkKind::Aggregation, LinkKind::Composition,
                                    LinkKind::Inheritance, LinkKind::Realization, LinkKind::Dependency];
    pub fn value(self) -> &'static str {
        match self {
            LinkKind::Association => "association",
            LinkKind::Directed => "directed",
            LinkKind::Aggregation => "aggregation",
            LinkKind::Composition => "composition",
            LinkKind::Inheritance => "inheritance",
            LinkKind::Realization => "realization",
            LinkKind::Dependency => "dependency",
        }
    }
    pub fn parse(v: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.value() == v)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
    Protected,
    Package,
    None,
}

impl Visibility {
    pub const ALL: [Visibility; 5] = [Visibility::Public, Visibility::Private, Visibility::Protected, Visibility::Package, Visibility::None];
    pub fn value(self) -> &'static str {
        match self {
            Visibility::Public => "+",
            Visibility::Private => "-",
            Visibility::Protected => "#",
            Visibility::Package => "~",
            Visibility::None => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

// ---- er ----

pub const DEFAULT_TYPE: &str = "VARCHAR(50)";

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub name: String,
    pub r#type: String,
    /// part of identifier (primary key)
    pub key: bool,
    /// (0,1) -> null column
    pub optional: bool,
}

impl Attribute {
    pub fn new(name: &str, r#type: &str, key: bool, optional: bool) -> Self {
        Attribute { name: name.into(), r#type: r#type.into(), key, optional }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub pos: Point,
    pub attributes: Vec<Attribute>,
    /// identified through a relationship too
    pub weak: bool,
    pub notes: String,
}

impl Entity {
    pub fn new(id: &str, name: &str, pos: Point) -> Self {
        Entity { id: id.into(), name: name.into(), pos, attributes: vec![], weak: false, notes: String::new() }
    }
    pub fn key(&self) -> Vec<&Attribute> {
        self.attributes.iter().filter(|a| a.key).collect()
    }
}

/// (min, max) ; max = N (many) | 1 | exact number > 1
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cardinality {
    pub min: u32,
    pub many: bool,
    /// exact max > 1 ; none: N if many else 1
    pub upper: Option<u32>,
}

impl Default for Cardinality {
    fn default() -> Self {
        Cardinality { min: 0, many: true, upper: None }
    }
}

impl Cardinality {
    /// = python `Cardinality(min, many, upper)` + `__post_init__` checks
    pub fn new(min: u32, many: bool, upper: Option<u32>) -> Result<Self, String> {
        match upper {
            Some(u) => {
                if u < 1 || u < min {
                    return Err(format!("max {u} is below min {min}"));
                }
                if u == 1 {
                    Ok(Cardinality { min, many: false, upper: None })
                } else {
                    Ok(Cardinality { min, many: true, upper: Some(u) })
                }
            }
            None => {
                if !many && min > 1 {
                    return Err(format!("max 1 is below min {min}"));
                }
                Ok(Cardinality { min, many, upper: None })
            }
        }
    }

    pub const fn simple(min: u32, many: bool) -> Self {
        Cardinality { min, many, upper: None }
    }

    pub fn max_text(&self) -> String {
        match self.upper {
            Some(u) => u.to_string(),
            None => if self.many { "N".into() } else { "1".into() },
        }
    }

    /// "(0,N)" "0,2" "( 1 , * )"
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || format!("not a cardinality: {text:?}");
        let mut t = text.trim();
        t = t.strip_prefix('(').unwrap_or(t).trim_start();
        t = t.strip_suffix(')').unwrap_or(t).trim_end();
        let (low, high) = t.split_once(',').ok_or_else(bad)?;
        let (low, high) = (low.trim(), high.trim());
        let digits = |s: &str| !s.is_empty() && s.len() <= 4 && s.chars().all(|c| c.is_ascii_digit());
        if !digits(low) {
            return Err(bad());
        }
        let low: u32 = low.parse().map_err(|_| bad())?;
        if matches!(high, "n" | "N" | "*") {
            return Cardinality::new(low, true, None);
        }
        if !digits(high) {
            return Err(bad());
        }
        let high: u32 = high.parse().map_err(|_| bad())?;
        Cardinality::new(low, high > 1, Some(high))
    }
}

impl fmt::Display for Cardinality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({},{})", self.min, self.max_text())
    }
}

pub const CARDINALITIES: [Cardinality; 4] = [Cardinality::simple(0, false), Cardinality::simple(1, false),
                                             Cardinality::simple(0, true), Cardinality::simple(1, true)];

#[derive(Clone, Debug, PartialEq)]
pub struct Participant {
    pub entity_id: String,
    pub cardinality: Cardinality,
    /// tells sides apart in a recursive relationship
    pub role: String,
}

impl Participant {
    pub fn new(entity_id: &str, cardinality: Cardinality, role: &str) -> Self {
        Participant { entity_id: entity_id.into(), cardinality, role: role.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Relationship {
    pub id: String,
    pub name: String,
    pub pos: Point,
    pub participants: Vec<Participant>,
    pub attributes: Vec<Attribute>,
    pub notes: String,
}

impl Relationship {
    pub fn new(id: &str, name: &str, pos: Point, participants: Vec<Participant>) -> Self {
        Relationship { id: id.into(), name: name.into(), pos, participants, attributes: vec![], notes: String::new() }
    }
    pub fn recursive(&self) -> bool {
        let mut ids: Vec<&str> = self.participants.iter().map(|p| p.entity_id.as_str()).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        ids.len() < n
    }
}

/// generalisation -> tables (3 school ways)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mapping {
    /// each entity keeps table ; children borrow parent key
    Separate,
    /// one table = parent + children attributes
    IntoParent,
    /// table per child + parent attributes
    IntoChildren,
}

impl Mapping {
    pub const ALL: [Mapping; 3] = [Mapping::Separate, Mapping::IntoParent, Mapping::IntoChildren];
    pub fn value(self) -> &'static str {
        match self {
            Mapping::Separate => "separate",
            Mapping::IntoParent => "into_parent",
            Mapping::IntoChildren => "into_children",
        }
    }
    pub fn parse(v: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.value() == v)
    }
}

/// parent + specialisations (isa) ; total = each parent is a child ; exclusive = <= 1 child
#[derive(Clone, Debug, PartialEq)]
pub struct Generalisation {
    pub id: String,
    pub parent: String,
    pub children: Vec<String>,
    pub total: bool,
    pub exclusive: bool,
    pub mapping: Mapping,
}

impl Generalisation {
    pub fn new(id: &str, parent: &str, children: Vec<String>) -> Self {
        Generalisation { id: id.into(), parent: parent.into(), children, total: false, exclusive: true, mapping: Mapping::Separate }
    }
    pub fn label(&self) -> String {
        format!("({},{})", if self.total { "t" } else { "p" }, if self.exclusive { "e" } else { "s" })
    }
}

// ---- uml ----

/// one class box line: attribute | operation + visibility
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub text: String,
    pub visibility: Visibility,
    /// underlined
    pub r#static: bool,
    /// italic
    pub r#abstract: bool,
}

fn strip_word(text: &str, word: &str) -> Option<usize> {
    // `(?i)(word|\{word\})\s+` @ start
    let lower = text.to_ascii_lowercase();
    let len = if lower.starts_with(word) {
        word.len()
    } else if lower.starts_with(&format!("{{{word}}}")) {
        word.len() + 2
    } else {
        return None;
    };
    let rest = &text[len..];
    let ws = rest.len() - rest.trim_start().len();
    if ws == 0 {
        None
    } else {
        Some(len + ws)
    }
}

impl Member {
    /// "- nome: String" | "+ static conta(): int" | "# abstract area(): double" ; blank -> none
    pub fn parse(line: &str) -> Option<Member> {
        let mut text = line.trim();
        if text.is_empty() {
            return None;
        }
        let mut visibility = Visibility::None;
        for v in Visibility::ALL {
            if !v.value().is_empty() && text.starts_with(v.value()) {
                visibility = v;
                text = text[1..].trim_start();
                break;
            }
        }
        let (mut is_static, mut is_abstract) = (false, false);
        loop {
            if let Some(n) = strip_word(text, "static") {
                is_static = true;
                text = &text[n..];
            } else if let Some(n) = strip_word(text, "abstract") {
                is_abstract = true;
                text = &text[n..];
            } else {
                break;
            }
        }
        if text.is_empty() {
            None
        } else {
            Some(Member { text: text.into(), visibility, r#static: is_static, r#abstract: is_abstract })
        }
    }
}

impl fmt::Display for Member {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut words: Vec<&str> = vec![];
        if self.r#static {
            words.push("static");
        }
        if self.r#abstract {
            words.push("abstract");
        }
        words.push(&self.text);
        let v = self.visibility.value();
        let prefix = if v.is_empty() { String::new() } else { format!("{v} ") };
        write!(f, "{prefix}{}", words.join(" "))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UmlClass {
    pub id: String,
    pub name: String,
    pub pos: Point,
    pub kind: ClassKind,
    pub attributes: Vec<Member>,
    pub operations: Vec<Member>,
    pub notes: String,
}

impl UmlClass {
    pub fn new(id: &str, name: &str, pos: Point) -> Self {
        UmlClass { id: id.into(), name: name.into(), pos, kind: ClassKind::Class, attributes: vec![], operations: vec![], notes: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub id: String,
    pub kind: LinkKind,
    pub source: String,
    pub target: String,
    pub source_multiplicity: String,
    pub target_multiplicity: String,
    pub label: String,
}

impl Link {
    pub fn new(id: &str, kind: LinkKind, source: &str, target: &str) -> Self {
        Link { id: id.into(), kind, source: source.into(), target: target.into(), source_multiplicity: String::new(),
               target_multiplicity: String::new(), label: String::new() }
    }
}

pub const MULTIPLICITIES: [&str; 5] = ["1", "0..1", "*", "0..*", "1..*"];

// ---- diagram ----

#[derive(Clone, Debug, PartialEq)]
pub struct Diagram {
    pub kind: DiagramKind,
    pub title: String,
    pub notation: Notation,
    pub entities: Vec<Entity>,
    pub relationships: Vec<Relationship>,
    pub classes: Vec<UmlClass>,
    pub links: Vec<Link>,
    pub generalisations: Vec<Generalisation>,
    /// whole database: dbms, naming rules, assumptions
    pub notes: String,
}

/// one item of a diagram (for `put`)
#[derive(Clone, Debug)]
pub enum Item {
    Entity(Entity),
    Relationship(Relationship),
    Class(UmlClass),
    Link(Link),
    Generalisation(Generalisation),
}

fn put_in<T: Clone>(items: &mut Vec<T>, item: T, id: impl Fn(&T) -> &str) {
    let key = id(&item).to_string();
    match items.iter_mut().find(|x| id(x) == key) {
        Some(slot) => *slot = item,
        None => items.push(item),
    }
}

impl Diagram {
    pub fn new(kind: DiagramKind) -> Self {
        Diagram { kind, title: String::new(), notation: Notation::Chen, entities: vec![], relationships: vec![], classes: vec![],
                  links: vec![], generalisations: vec![], notes: String::new() }
    }

    pub fn entity(&self, id: &str) -> Option<&Entity> {
        self.entities.iter().find(|x| x.id == id)
    }
    pub fn relationship(&self, id: &str) -> Option<&Relationship> {
        self.relationships.iter().find(|x| x.id == id)
    }
    pub fn uml_class(&self, id: &str) -> Option<&UmlClass> {
        self.classes.iter().find(|x| x.id == id)
    }
    pub fn link(&self, id: &str) -> Option<&Link> {
        self.links.iter().find(|x| x.id == id)
    }
    pub fn generalisation(&self, id: &str) -> Option<&Generalisation> {
        self.generalisations.iter().find(|x| x.id == id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.entities.iter().map(|x| x.id.clone())
            .chain(self.relationships.iter().map(|x| x.id.clone()))
            .chain(self.classes.iter().map(|x| x.id.clone()))
            .chain(self.links.iter().map(|x| x.id.clone()))
            .chain(self.generalisations.iter().map(|x| x.id.clone()))
            .collect()
    }

    pub fn empty(&self) -> bool {
        self.entities.is_empty() && self.relationships.is_empty() && self.classes.is_empty() && self.links.is_empty()
            && self.generalisations.is_empty()
    }

    /// add | replace same id
    pub fn put(&self, item: Item) -> Diagram {
        let mut d = self.clone();
        match item {
            Item::Entity(x) => put_in(&mut d.entities, x, |x| &x.id),
            Item::Relationship(x) => put_in(&mut d.relationships, x, |x| &x.id),
            Item::Class(x) => put_in(&mut d.classes, x, |x| &x.id),
            Item::Link(x) => put_in(&mut d.links, x, |x| &x.id),
            Item::Generalisation(x) => put_in(&mut d.generalisations, x, |x| &x.id),
        }
        d
    }

    pub fn moved(&self, positions: &[(String, Point)]) -> Diagram {
        let at = |id: &str| positions.iter().rev().find(|(i, _)| i == id).map(|(_, p)| *p);
        let mut d = self.clone();
        for e in &mut d.entities {
            if let Some(p) = at(&e.id) {
                e.pos = p;
            }
        }
        for r in &mut d.relationships {
            if let Some(p) = at(&r.id) {
                r.pos = p;
            }
        }
        for c in &mut d.classes {
            if let Some(p) = at(&c.id) {
                c.pos = p;
            }
        }
        d
    }

    /// rm items + what hangs off: entity places in relationships (< 2 left -> rm), class links
    pub fn without(&self, ids: &[String]) -> Diagram {
        let gone = |id: &str| ids.iter().any(|i| i == id);
        let entities: Vec<Entity> = self.entities.iter().filter(|e| !gone(&e.id)).cloned().collect();
        let kept = |id: &str| entities.iter().any(|e| e.id == id);
        let mut relationships = vec![];
        for r in &self.relationships {
            if gone(&r.id) {
                continue;
            }
            let participants: Vec<Participant> = r.participants.iter().filter(|p| kept(&p.entity_id)).cloned().collect();
            if participants.len() >= 2 || (!participants.is_empty() && participants.len() == r.participants.len()) {
                relationships.push(Relationship { participants, ..r.clone() });
            }
        }
        let classes: Vec<UmlClass> = self.classes.iter().filter(|c| !gone(&c.id)).cloned().collect();
        let kept_class = |id: &str| classes.iter().any(|c| c.id == id);
        let links = self.links.iter().filter(|l| !gone(&l.id) && kept_class(&l.source) && kept_class(&l.target)).cloned().collect();
        let mut generalisations = vec![];
        for g in &self.generalisations {
            let children: Vec<String> = g.children.iter().filter(|c| kept(c)).cloned().collect();
            if !gone(&g.id) && kept(&g.parent) && !children.is_empty() {
                generalisations.push(Generalisation { children, ..g.clone() });
            }
        }
        Diagram { entities, relationships, classes, links, generalisations, ..self.clone() }
    }
}

/// "Entity" | "Entity 2" | ... first free (case-insensitive)
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let taken: Vec<String> = taken.iter().map(|t| casefold(t)).collect();
    if !taken.contains(&casefold(base)) {
        return base.into();
    }
    let mut n = 2;
    while taken.contains(&casefold(&format!("{base} {n}"))) {
        n += 1;
    }
    format!("{base} {n}")
}

/// ~ python `str.casefold` (lowercase ; ß -> ss)
pub fn casefold(s: &str) -> String {
    s.to_lowercase().replace('ß', "ss")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cardinality_parses_like_python() {
        assert_eq!(Cardinality::parse("(0,N)").unwrap().to_string(), "(0,N)");
        assert_eq!(Cardinality::parse(" 0 , 2 ").unwrap().to_string(), "(0,2)");
        assert_eq!(Cardinality::parse("(1,1)").unwrap(), Cardinality::simple(1, false));
        assert_eq!(Cardinality::parse("1,*").unwrap(), Cardinality::simple(1, true));
        assert!(Cardinality::parse("(3,2)").is_err());
        assert!(Cardinality::parse("x").is_err());
    }

    #[test]
    fn members_parse_like_python() {
        let m = Member::parse("+ static conta(): int").unwrap();
        assert_eq!((m.visibility, m.r#static, m.text.as_str()), (Visibility::Public, true, "conta(): int"));
        assert_eq!(m.to_string(), "+ static conta(): int");
        let a = Member::parse("# {abstract} area(): double").unwrap();
        assert!(a.r#abstract);
        assert!(Member::parse("   ").is_none());
    }

    #[test]
    fn names_stay_unique() {
        let taken = vec!["Entity".to_string(), "entity 2".to_string()];
        assert_eq!(unique_name("Entity", &taken), "Entity 3");
        assert_eq!(unique_name("Other", &taken), "Other");
    }
}
