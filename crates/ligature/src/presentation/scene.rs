//! diagram -> shapes (= python `presentation/canvas.py` nodes + edges, same sizes)
//! one list of plain shapes => screen (egui painter) + export (svg -> png/pdf) draw the same thing
//! units = scene px (python: font px = round(pt * 4/3))

use crate::application::types::{Attribute, ClassKind, Diagram, DiagramKind, Generalisation, Link, LinkKind, Member, Notation, Relationship};

pub const GRID: f32 = 10.0;
const STICK: f32 = 16.0;
const DOT: f32 = 4.5;

// ---- geometry ----

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

pub fn p(x: f32, y: f32) -> P {
    P { x, y }
}

impl std::ops::Add for P {
    type Output = P;
    fn add(self, o: P) -> P {
        p(self.x + o.x, self.y + o.y)
    }
}
impl std::ops::Sub for P {
    type Output = P;
    fn sub(self, o: P) -> P {
        p(self.x - o.x, self.y - o.y)
    }
}
impl std::ops::Mul<f32> for P {
    type Output = P;
    fn mul(self, k: f32) -> P {
        p(self.x * k, self.y * k)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}

impl R {
    pub fn left(&self) -> f32 {
        self.x
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn top(&self) -> f32 {
        self.y
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn center(&self) -> P {
        p(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    /// = qt `adjusted(dx1, dy1, dx2, dy2)`
    pub fn adjusted(&self, a: f32, b: f32, c: f32, d: f32) -> R {
        r(self.x + a, self.y + b, self.w - a + c, self.h - b + d)
    }
    pub fn moved(&self, by: P) -> R {
        r(self.x + by.x, self.y + by.y, self.w, self.h)
    }
    pub fn united(&self, o: &R) -> R {
        if self.w <= 0.0 && self.h <= 0.0 {
            return *o;
        }
        let (x0, y0) = (self.x.min(o.x), self.y.min(o.y));
        let (x1, y1) = (self.right().max(o.right()), self.bottom().max(o.bottom()));
        r(x0, y0, x1 - x0, y1 - y0)
    }
    pub fn contains(&self, q: P) -> bool {
        q.x >= self.x && q.x <= self.right() && q.y >= self.y && q.y <= self.bottom()
    }
    pub fn corners(&self) -> Vec<P> {
        vec![p(self.x, self.y), p(self.right(), self.y), p(self.right(), self.bottom()), p(self.x, self.bottom())]
    }
}

fn unit(a: P, b: P) -> P {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = (dx * dx + dy * dy).sqrt();
    let len = if len == 0.0 { 1.0 } else { len };
    p(dx / len, dy / len)
}

fn normal(u: P) -> P {
    p(-u.y, u.x)
}

fn seg_intersection(a: P, b: P, c: P, d: P) -> Option<P> {
    let r_ = b - a;
    let s = d - c;
    let denom = r_.x * s.y - r_.y * s.x;
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = ((c.x - a.x) * s.y - (c.y - a.y) * s.x) / denom;
    let u = ((c.x - a.x) * r_.y - (c.y - a.y) * r_.x) / denom;
    if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
        Some(a + r_ * t)
    } else {
        None
    }
}

/// where segment inside->outside crosses polygon edge (farthest crossing)
pub fn exit_point(polygon: &[P], inside: P, outside: P) -> P {
    let mut best: Option<(P, f32)> = None;
    for i in 0..polygon.len() {
        let (c, d) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        if let Some(q) = seg_intersection(inside, outside, c, d) {
            let t = ((q.x - inside.x).powi(2) + (q.y - inside.y).powi(2)).sqrt();
            if best.is_none_or(|(_, bt)| t > bt) {
                best = Some((q, t));
            }
        }
    }
    best.map(|(q, _)| q).unwrap_or(inside)
}

pub fn contains_point(polygon: &[P], q: P) -> bool {
    // even-odd
    let mut inside = false;
    let n = polygon.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[j]);
        if (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// convex polygons overlap (separating axis)
fn overlap(a: &[P], b: &[P]) -> bool {
    for poly in [a, b] {
        for i in 0..poly.len() {
            let e = poly[(i + 1) % poly.len()] - poly[i];
            let axis = p(-e.y, e.x);
            let proj = |pts: &[P]| {
                let v: Vec<f32> = pts.iter().map(|q| q.x * axis.x + q.y * axis.y).collect();
                (v.iter().cloned().fold(f32::MAX, f32::min), v.iter().cloned().fold(f32::MIN, f32::max))
            };
            let (a0, a1) = proj(a);
            let (b0, b1) = proj(b);
            if a1 < b0 || b1 < a0 {
                return false;
            }
        }
    }
    true
}

pub fn snap(v: f32) -> f32 {
    (v / GRID).round_ties_even() * GRID
}

// ---- style ----

pub type Rgba = [u8; 4];

pub fn hex(s: &str) -> Rgba {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub paper: Rgba,
    pub grid: Rgba,
    pub fill: Rgba,
    pub header: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub line: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub relationship: Rgba,
    pub amber: Rgba,
}

/// pictures always on white, light style
pub fn export_style(accent: Rgba, text: Rgba, muted: Rgba, accent_soft: Rgba) -> Style {
    Style { paper: hex("#ffffff"), grid: hex("#e4e6eb"), fill: hex("#ffffff"), header: hex("#eeeefc"), border: hex("#3a3f4a"), text, muted,
            line: hex("#3a3f4a"), accent, accent_soft, relationship: hex("#fff6e5"), amber: hex("#f5a524") }
}

pub fn dark_style(paper: Rgba, surface: Rgba, text: Rgba, muted: Rgba, accent: Rgba, accent_soft: Rgba) -> Style {
    Style { paper, grid: hex("#24262b"), fill: surface, header: hex("#23243a"), border: hex("#50535c"), text, muted, line: hex("#8a8f99"),
            accent, accent_soft, relationship: hex("#2b2a1f"), amber: hex("#f5a524") }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub px: f32,
    pub bold: bool,
    pub italic: bool,
}

pub const fn font(pt: f32, bold: bool, italic: bool) -> Font {
    // python: setPixelSize(round(pt * 4 / 3))
    let px = (pt * 4.0 / 3.0 + 0.5) as i32 as f32;
    Font { px, bold, italic }
}

pub const NAME_FONT: Font = font(10.0, true, false);
pub const TEXT_FONT: Font = font(9.0, false, false);
pub const SMALL_FONT: Font = font(8.5, false, false);

/// text sizes ; screen = egui fonts, tests = rough
pub trait Measure {
    fn width(&self, font: Font, text: &str) -> f32;
    fn height(&self, font: Font) -> f32;
}

/// no fonts (tests, headless): ~ manrope advance
pub struct Rough;

impl Measure for Rough {
    fn width(&self, font: Font, text: &str) -> f32 {
        text.chars().count() as f32 * font.px * if font.bold { 0.6 } else { 0.56 }
    }
    fn height(&self, font: Font) -> f32 {
        (font.px * 1.37).round()
    }
}

// ---- shapes ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub color: Rgba,
    pub width: f32,
    pub dashed: bool,
}

fn pen(color: Rgba, width: f32) -> Option<Stroke> {
    Some(Stroke { color, width, dashed: false })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect { rect: R, radius: f32, fill: Option<Rgba>, stroke: Option<Stroke> },
    Poly { points: Vec<P>, fill: Option<Rgba>, stroke: Option<Stroke> },
    Lines { points: Vec<P>, stroke: Stroke },
    Circle { c: P, r: f32, fill: Option<Rgba>, stroke: Option<Stroke> },
    /// vertically centred in `rect`
    Text { rect: R, text: String, font: Font, color: Rgba, align: Align, underline: bool },
}

// ---- nodes ----

#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    ChenEntity,
    ChenRelationship { half: (f32, f32) },
    TableEntity,
    CrowRelationship { nary: bool, diamond: R, label: R, lines: Vec<String> },
    ClassBox { stereotype: String, header_h: f32, attrs_h: f32 },
}

/// box you can drag: entity | relationship | class (local coords centred on 0,0)
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub pos: P,
    pub body: R,
    pub bounds: R,
    pub kind: NodeKind,
    /// lines leave top / bottom => chen attributes go elsewhere
    pub blocked: (bool, bool),
    /// something to fix => amber badge (screen only)
    pub warning: bool,
    index: usize,
}

impl Node {
    pub fn outline(&self) -> Vec<P> {
        match &self.kind {
            NodeKind::ChenRelationship { half: (w, h) } => vec![p(0.0, -h), p(*w, 0.0), p(0.0, *h), p(-w, 0.0)],
            NodeKind::CrowRelationship { nary: true, diamond: d, .. } => {
                vec![p(0.0, d.top()), p(d.right(), 0.0), p(0.0, d.bottom()), p(d.left(), 0.0)]
            }
            _ => self.body.corners(),
        }
    }
    pub fn scene_outline(&self) -> Vec<P> {
        self.outline().into_iter().map(|q| q + self.pos).collect()
    }
    /// = qt sceneBoundingRect (room for the badge)
    pub fn scene_bounds(&self) -> R {
        self.bounds.adjusted(-3.0, -11.0, 11.0, 3.0).moved(self.pos)
    }
    pub fn scene_body(&self) -> R {
        self.body.moved(self.pos)
    }
    /// click hit
    pub fn hit(&self, q: P) -> bool {
        match &self.kind {
            NodeKind::CrowRelationship { .. } => self.bounds.moved(self.pos).contains(q),
            _ => contains_point(&self.scene_outline(), q),
        }
    }
}

fn attribute_label(a: &Attribute) -> String {
    if a.optional { format!("{} (0,1)", a.name) } else { a.name.clone() }
}

fn row_spacing(m: &dyn Measure, row: &[Attribute]) -> f32 {
    38f32.max(row.iter().map(|a| m.width(SMALL_FONT, &attribute_label(a))).fold(0.0, f32::max) + 14.0)
}

/// attributes in the row above (rest below): all on the free side, else split when > 2
fn top_count(n: usize, blocked: (bool, bool)) -> usize {
    match blocked {
        (true, false) => 0,
        (false, true) => n,
        _ => if n > 2 { n.div_ceil(2) } else { n },
    }
}

fn rows_width(m: &dyn Measure, attributes: &[Attribute], blocked: (bool, bool)) -> f32 {
    let t = top_count(attributes.len(), blocked);
    [&attributes[..t], &attributes[t..]].iter().filter(|r| !r.is_empty())
        .map(|r| r.len() as f32 * row_spacing(m, r)).fold(0.0, f32::max)
}

fn lollipop_extent(m: &dyn Measure, attributes: &[Attribute], blocked: (bool, bool)) -> (f32, f32) {
    let reach = STICK + 2.0 * DOT + m.height(SMALL_FONT);
    let t = top_count(attributes.len(), blocked);
    (if t > 0 { reach } else { 0.0 }, if attributes.len() > t { reach } else { 0.0 })
}

fn member_text(m: &Member) -> String {
    let v = m.visibility.value();
    if v.is_empty() { m.text.clone() } else { format!("{v} {}", m.text) }
}

const TABLE_HEADER: f32 = 30.0;
const TABLE_ROW: f32 = 22.0;
const CLASS_LINE: f32 = 19.0;

fn table_rows(attributes: &[Attribute]) -> Vec<(bool, String, String)> {
    let mut sorted: Vec<&Attribute> = attributes.iter().collect();
    sorted.sort_by_key(|a| !a.key); // stable = python sorted
    sorted.iter().map(|a| (a.key, format!("{}{}", a.name, if a.optional { "?" } else { "" }), a.r#type.clone())).collect()
}

fn chen_entity(m: &dyn Measure, name: &str, attributes: &[Attribute], blocked: (bool, bool)) -> (R, R) {
    let rows = rows_width(m, attributes, blocked);
    let w = 110f32.max(m.width(NAME_FONT, name) + 36.0).max(rows + 12.0);
    let body = r(-w / 2.0, -24.0, w, 48.0);
    let (above, below) = lollipop_extent(m, attributes, blocked);
    let wide = w.max(rows);
    (body, r(-wide / 2.0, -24.0 - above, wide, 48.0 + above + below))
}

fn chen_relationship(m: &dyn Measure, rel: &Relationship, blocked: (bool, bool)) -> (R, R, (f32, f32)) {
    let rows = rows_width(m, &rel.attributes, blocked);
    let w = 104f32.max(m.width(NAME_FONT, &rel.name) * 1.5 + 30.0).max(rows * 1.4);
    let h = 56f32.max((w * 0.5).min(72.0));
    let body = r(-w / 2.0, -h / 2.0, w, h);
    let (above, below) = lollipop_extent(m, &rel.attributes, blocked);
    let wide = w.max(rows);
    (body, r(-wide / 2.0, -h / 2.0 - above, wide, h + above + below), (w / 2.0, h / 2.0))
}

fn table_entity(m: &dyn Measure, name: &str, attributes: &[Attribute]) -> R {
    let rows = table_rows(attributes);
    let mut w = 140f32.max(m.width(NAME_FONT, name) + 32.0);
    for (_, n, kind) in &rows {
        w = w.max(26.0 + m.width(TEXT_FONT, n) + 18.0 + m.width(SMALL_FONT, kind) + 12.0);
    }
    let h = TABLE_HEADER + rows.len().max(1) as f32 * TABLE_ROW + 6.0;
    r(-w / 2.0, -h / 2.0, w, h)
}

fn crow_relationship(m: &dyn Measure, rel: &Relationship) -> NodeKind {
    let lines: Vec<String> = rel.attributes.iter()
        .map(|a| format!("{}{}", a.name, if a.r#type.is_empty() { String::new() } else { format!(": {}", a.r#type) })).collect();
    let w = lines.iter().map(|l| m.width(SMALL_FONT, l)).fold(m.width(font(9.0, true, true), &rel.name), f32::max) + 16.0;
    let h = m.height(TEXT_FONT) + lines.len() as f32 * m.height(SMALL_FONT) + 8.0;
    let nary = rel.participants.len() > 2;
    if nary {
        let diamond = r(-18.0, -14.0, 36.0, 28.0);
        NodeKind::CrowRelationship { nary, diamond, label: r(22.0, -h / 2.0, w, h), lines }
    } else {
        NodeKind::CrowRelationship { nary, diamond: R::default(), label: r(-w / 2.0, -h / 2.0, w, h), lines }
    }
}

fn class_box(m: &dyn Measure, c: &crate::application::types::UmlClass) -> (R, NodeKind) {
    let stereotype = match c.kind {
        ClassKind::Interface => "«interface»",
        ClassKind::Enum => "«enumeration»",
        _ => "",
    };
    let header = 30.0 + if stereotype.is_empty() { 0.0 } else { 14.0 };
    let mut w = 150f32.max(m.width(NAME_FONT, &c.name) + 32.0);
    for t in c.attributes.iter().chain(&c.operations).map(member_text) {
        w = w.max(m.width(TEXT_FONT, &t) + 22.0);
    }
    let attrs = c.attributes.len().max(1) as f32 * CLASS_LINE + 8.0;
    let ops = c.operations.len().max(1) as f32 * CLASS_LINE + 8.0;
    let h = header + attrs + ops;
    (r(-w / 2.0, -h / 2.0, w, h), NodeKind::ClassBox { stereotype: stereotype.into(), header_h: header, attrs_h: attrs })
}

/// for each entity + relationship: does a line leave up, down?
fn blocked_sides(d: &Diagram) -> Vec<(String, (bool, bool))> {
    let mut where_: Vec<(String, (f64, f64))> = d.entities.iter().map(|e| (e.id.clone(), (e.pos.x, e.pos.y))).collect();
    where_.extend(d.relationships.iter().map(|r| (r.id.clone(), (r.pos.x, r.pos.y))));
    let at = |id: &str| where_.iter().find(|(i, _)| i == id).map(|(_, v)| *v);
    let mut sides: Vec<(String, (bool, bool))> = where_.iter().map(|(i, _)| (i.clone(), (false, false))).collect();
    let mut mark = |a: &str, b: &str| {
        let (Some((ax, ay)), Some((bx, by))) = (at(a), at(b)) else { return };
        let (dx, dy) = (bx - ax, by - ay);
        if dy.abs() > dx.abs() * 0.5 {
            if let Some((_, s)) = sides.iter_mut().find(|(i, _)| i == a) {
                if dy < 0.0 { s.0 = true } else { s.1 = true }
            }
        }
    };
    for rel in &d.relationships {
        for part in &rel.participants {
            if at(&part.entity_id).is_some() {
                mark(&rel.id, &part.entity_id);
                mark(&part.entity_id, &rel.id);
            }
        }
    }
    for g in &d.generalisations {
        for c in &g.children {
            if at(c).is_some() && at(&g.parent).is_some() {
                mark(c, &g.parent);
                mark(&g.parent, c);
            }
        }
    }
    sides
}

// ---- edges ----

#[derive(Clone, Debug, PartialEq)]
pub enum EdgeKind {
    /// relationship -> entity, (min,max) near entity
    Chen { label: String },
    /// entity end: crow foot | bar, circle | bar ; none -> n-ary label
    Crow { min: Option<u32>, many: Option<bool>, label: String },
    Link { link: Link, start_dir: P, end_dir: P },
    Generalisation { g: Generalisation, tip: P, junction: P, children: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    /// link | generalisation id (selectable) ; else empty
    pub id: String,
    /// polylines in scene coords
    pub paths: Vec<Vec<P>>,
    pub a: P,
    pub b: P,
    /// node indexes: relationship/source, entity/target
    pub ends: (usize, usize),
    pub kind: EdgeKind,
}

impl Edge {
    pub fn selectable(&self) -> bool {
        !self.id.is_empty()
    }
    /// near the line (10 px wide stroke)
    pub fn hit(&self, q: P, reach: f32) -> bool {
        self.paths.iter().any(|path| path.windows(2).any(|s| dist_to_segment(q, s[0], s[1]) <= reach))
    }
    pub fn bounds(&self) -> R {
        let pts: Vec<P> = self.paths.iter().flatten().copied().collect();
        if pts.is_empty() {
            return R::default();
        }
        let (x0, y0) = pts.iter().fold((f32::MAX, f32::MAX), |(x, y), q| (x.min(q.x), y.min(q.y)));
        let (x1, y1) = pts.iter().fold((f32::MIN, f32::MIN), |(x, y), q| (x.max(q.x), y.max(q.y)));
        r(x0, y0, x1 - x0, y1 - y0).adjusted(-40.0, -30.0, 40.0, 30.0)
    }
}

fn dist_to_segment(q: P, a: P, b: P) -> f32 {
    let ab = b - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    let t = if len2 == 0.0 { 0.0 } else { (((q.x - a.x) * ab.x + (q.y - a.y) * ab.y) / len2).clamp(0.0, 1.0) };
    let c = a + ab * t;
    ((q.x - c.x).powi(2) + (q.y - c.y).powi(2)).sqrt()
}

/// where a straight line between two nodes leaves each, moved sideways by `offset`
fn ends(a: &Node, b: &Node, offset: f32) -> (P, P) {
    let (mut ca, mut cb) = (a.pos, b.pos);
    if offset != 0.0 {
        let n = normal(unit(ca, cb));
        let (sa, sb) = (ca + n * offset, cb + n * offset);
        if contains_point(&a.scene_outline(), sa) && contains_point(&b.scene_outline(), sb) {
            ca = sa;
            cb = sb;
        }
    }
    (exit_point(&a.scene_outline(), ca, cb), exit_point(&b.scene_outline(), cb, ca))
}

// ---- the scene ----

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub kind: DiagramKind,
}

impl Scene {
    /// = python `DiagramScene.load` ; `moving` = live drag offsets
    pub fn build(d: &Diagram, m: &dyn Measure, moving: &[(String, P)]) -> Scene {
        let at = |id: &str, x: f64, y: f64| moving.iter().find(|(i, _)| i == id).map(|(_, q)| *q).unwrap_or(p(x as f32, y as f32));
        let mut nodes = vec![];
        let mut edges = vec![];
        if d.kind == DiagramKind::Er {
            let chen = d.notation == Notation::Chen;
            let blocked = if chen { blocked_sides(d) } else { vec![] };
            let side = |id: &str| blocked.iter().find(|(i, _)| i == id).map(|(_, s)| *s).unwrap_or((false, false));
            let specialised: Vec<&String> = d.generalisations.iter().flat_map(|g| &g.children).collect();
            for (i, e) in d.entities.iter().enumerate() {
                let (body, bounds, kind) = if chen {
                    let (body, bounds) = chen_entity(m, &e.name, &e.attributes, side(&e.id));
                    (body, bounds, NodeKind::ChenEntity)
                } else {
                    let body = table_entity(m, &e.name, &e.attributes);
                    (body, body, NodeKind::TableEntity)
                };
                let warning = !e.weak && !specialised.contains(&&e.id) && !e.attributes.iter().any(|a| a.key);
                nodes.push(Node { id: e.id.clone(), pos: at(&e.id, e.pos.x, e.pos.y), body, bounds, kind, blocked: side(&e.id), warning, index: i });
            }
            for (i, rel) in d.relationships.iter().enumerate() {
                let node = if chen {
                    let (body, bounds, half) = chen_relationship(m, rel, side(&rel.id));
                    Node { id: rel.id.clone(), pos: at(&rel.id, rel.pos.x, rel.pos.y), body, bounds, kind: NodeKind::ChenRelationship { half },
                           blocked: side(&rel.id), warning: false, index: i }
                } else {
                    let kind = crow_relationship(m, rel);
                    let (body, bounds) = match &kind {
                        NodeKind::CrowRelationship { nary: true, diamond, label, .. } => (*diamond, diamond.united(label)),
                        NodeKind::CrowRelationship { label, .. } => (*label, *label),
                        _ => unreachable!(),
                    };
                    Node { id: rel.id.clone(), pos: at(&rel.id, rel.pos.x, rel.pos.y), body, bounds, kind, blocked: (false, false), warning: false,
                           index: i }
                };
                nodes.push(node);
            }
            let find = |nodes: &[Node], id: &str, rel: bool| {
                nodes.iter().position(|n| n.id == id && matches!(n.kind, NodeKind::ChenRelationship { .. } | NodeKind::CrowRelationship { .. }) == rel)
            };
            for rel in &d.relationships {
                let ri = find(&nodes, &rel.id, true).unwrap();
                let parts: Vec<_> = rel.participants.iter().filter(|q| find(&nodes, &q.entity_id, false).is_some()).collect();
                let count = |id: &str| parts.iter().filter(|q| q.entity_id == id).count();
                let mut seen: Vec<(String, usize)> = vec![];
                let binary = parts.len() == 2;
                for (index, part) in parts.iter().enumerate() {
                    let ei = find(&nodes, &part.entity_id, false).unwrap();
                    let k = match seen.iter_mut().find(|(i, _)| *i == part.entity_id) {
                        Some(s) => {
                            s.1 += 1;
                            s.1 - 1
                        }
                        None => {
                            seen.push((part.entity_id.clone(), 1));
                            0
                        }
                    };
                    let c = count(&part.entity_id);
                    let offset = if c > 1 { (k as f32 - (c as f32 - 1.0) / 2.0) * 22.0 } else { 0.0 };
                    let label = format!("{}{}", part.cardinality, if part.role.is_empty() { String::new() } else { format!(" {}", part.role) });
                    let (a, b) = ends(&nodes[ri], &nodes[ei], offset);
                    let kind = if chen {
                        EdgeKind::Chen { label }
                    } else if binary {
                        let other = parts[1 - index];
                        EdgeKind::Crow { min: Some(other.cardinality.min), many: Some(other.cardinality.many), label: String::new() }
                    } else {
                        EdgeKind::Crow { min: None, many: None, label }
                    };
                    edges.push(Edge { id: String::new(), paths: vec![vec![a, b]], a, b, ends: (ri, ei), kind });
                }
            }
            for g in &d.generalisations {
                let children: Vec<usize> = g.children.iter().filter_map(|c| find(&nodes, c, false)).collect();
                let Some(pi) = find(&nodes, &g.parent, false) else { continue };
                if children.is_empty() {
                    continue;
                }
                edges.push(generalisation_edge(&nodes, g, pi, &children));
            }
        } else {
            for (i, c) in d.classes.iter().enumerate() {
                let (body, kind) = class_box(m, c);
                nodes.push(Node { id: c.id.clone(), pos: at(&c.id, c.pos.x, c.pos.y), body, bounds: body, kind, blocked: (false, false),
                                  warning: false, index: i });
            }
            let mut pairs: Vec<((String, String), usize)> = vec![];
            for link in &d.links {
                let (Some(si), Some(ti)) = (nodes.iter().position(|n| n.id == link.source), nodes.iter().position(|n| n.id == link.target)) else { continue };
                let key = if link.source <= link.target { (link.source.clone(), link.target.clone()) } else { (link.target.clone(), link.source.clone()) };
                let index = match pairs.iter_mut().find(|(k, _)| *k == key) {
                    Some(e) => {
                        e.1 += 1;
                        e.1 - 1
                    }
                    None => {
                        pairs.push((key, 1));
                        0
                    }
                };
                // several links between same 2 classes side by side
                let offset = if link.source == link.target {
                    index as f32 * 14.0
                } else {
                    ((index + 1) / 2) as f32 * 18.0 * if index % 2 == 1 { 1.0 } else { -1.0 }
                };
                edges.push(link_edge(&nodes, link, si, ti, offset));
            }
        }
        Scene { nodes, edges, kind: d.kind }
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// topmost node | selectable edge under `q`
    pub fn hit(&self, q: P, reach: f32) -> Option<String> {
        if let Some(n) = self.nodes.iter().rev().find(|n| n.hit(q)) {
            return Some(n.id.clone());
        }
        self.edges.iter().rev().find(|e| e.selectable() && e.hit(q, reach)).map(|e| e.id.clone())
    }

    pub fn content_rect(&self) -> Option<R> {
        let mut all = self.nodes.iter().map(|n| n.scene_bounds()).chain(self.edges.iter().map(|e| e.bounds()));
        let first = all.next()?;
        Some(all.fold(first, |acc, x| acc.united(&x)))
    }
}

fn generalisation_edge(nodes: &[Node], g: &Generalisation, pi: usize, children: &[usize]) -> Edge {
    let parent = &nodes[pi];
    let pp = parent.pos;
    let mut junction = if children.len() == 1 {
        nodes[children[0]].pos
    } else {
        let n = children.len() as f32;
        let cx = children.iter().map(|&c| nodes[c].pos.x).sum::<f32>() / n;
        let cy = children.iter().map(|&c| nodes[c].pos.y).sum::<f32>() / n;
        p(pp.x + (cx - pp.x) * 0.5, pp.y + (cy - pp.y) * 0.5)
    };
    let tip = exit_point(&parent.scene_outline(), pp, junction);
    if children.len() == 1 {
        junction = exit_point(&nodes[children[0]].scene_outline(), junction, pp);
    }
    let mut paths = vec![vec![junction, tip]];
    if children.len() > 1 {
        for &c in children {
            let start = exit_point(&nodes[c].scene_outline(), nodes[c].pos, junction);
            paths.push(vec![start, junction]);
        }
    }
    Edge { id: g.id.clone(), paths, a: junction, b: tip, ends: (pi, children[0]),
           kind: EdgeKind::Generalisation { g: g.clone(), tip, junction, children: children.len() } }
}

fn link_edge(nodes: &[Node], link: &Link, si: usize, ti: usize, offset: f32) -> Edge {
    if si == ti {
        let b = nodes[si].scene_bounds().adjusted(3.0, 3.0, -3.0, -3.0);
        let k = 26.0 + offset.abs();
        let a = p(b.right(), b.top() + 22.0);
        let end = p(b.right() - 30.0, b.top());
        let path = vec![a, p(b.right() + k, a.y), p(b.right() + k, b.top() - k), p(end.x, b.top() - k), end];
        return Edge { id: link.id.clone(), paths: vec![path], a, b: end, ends: (si, ti),
                      kind: EdgeKind::Link { link: link.clone(), start_dir: p(1.0, 0.0), end_dir: p(0.0, -1.0) } };
    }
    let (a, b) = ends(&nodes[si], &nodes[ti], offset);
    Edge { id: link.id.clone(), paths: vec![vec![a, b]], a, b, ends: (si, ti),
           kind: EdgeKind::Link { link: link.clone(), start_dir: unit(a, b), end_dir: unit(b, a) } }
}

// ---- drawing ----

/// what to draw for the scene ; `selected` ids drawn in accent ; `screen` = badges
pub fn draw(scene: &Scene, d: &Diagram, m: &dyn Measure, s: &Style, selected: &[String], screen: bool) -> Vec<Shape> {
    let mut out = vec![];
    let is_sel = |id: &str| selected.iter().any(|x| x == id);
    for e in &scene.edges {
        draw_edge(&mut out, scene, e, m, s, is_sel(&e.id));
    }
    for n in &scene.nodes {
        draw_node(&mut out, n, d, m, s, is_sel(&n.id), screen);
    }
    out
}

fn text_at(out: &mut Vec<Shape>, m: &dyn Measure, s: &Style, anchor: P, text: &str, f: Font, color: Option<Rgba>, background: bool) {
    let (w, h) = (m.width(f, text) + 6.0, m.height(f));
    let rect = r(anchor.x - w / 2.0, anchor.y - h / 2.0, w, h);
    if background {
        out.push(Shape::Rect { rect, radius: 0.0, fill: Some(s.paper), stroke: None });
    }
    out.push(Shape::Text { rect, text: text.into(), font: f, color: color.unwrap_or(s.text), align: Align::Center, underline: false });
}

fn border(s: &Style, selected: bool, width: f32) -> Option<Stroke> {
    if selected { pen(s.accent, 2.4) } else { pen(s.border, width) }
}

fn draw_node(out: &mut Vec<Shape>, n: &Node, d: &Diagram, m: &dyn Measure, s: &Style, selected: bool, screen: bool) {
    let b = n.scene_body();
    let o = n.pos;
    match &n.kind {
        NodeKind::ChenEntity => {
            let e = &d.entities[n.index];
            lollipops(out, n, &e.attributes, m, s, |_| n.body.top(), |_| n.body.bottom());
            out.push(Shape::Rect { rect: b, radius: 3.0, fill: Some(s.fill), stroke: border(s, selected, 1.4) });
            if e.weak {
                out.push(Shape::Rect { rect: b.adjusted(4.0, 4.0, -4.0, -4.0), radius: 2.0, fill: None, stroke: border(s, selected, 1.4) });
            }
            out.push(Shape::Text { rect: b, text: e.name.clone(), font: NAME_FONT, color: s.text, align: Align::Center, underline: false });
        }
        NodeKind::ChenRelationship { half: (w, h) } => {
            let rel = &d.relationships[n.index];
            let (w, h) = (*w, *h);
            let edge = move |x: f32| h * (1.0 - (x.abs() / w).min(1.0));
            lollipops(out, n, &rel.attributes, m, s, move |x| -edge(x), edge);
            out.push(Shape::Poly { points: n.scene_outline(), fill: Some(s.relationship), stroke: border(s, selected, 1.4) });
            out.push(Shape::Text { rect: b, text: rel.name.clone(), font: NAME_FONT, color: s.text, align: Align::Center, underline: false });
        }
        NodeKind::TableEntity => {
            let e = &d.entities[n.index];
            out.push(Shape::Rect { rect: b, radius: 6.0, fill: Some(s.fill), stroke: None });
            // header fill inside rounded top
            let header = r(b.x, b.y, b.w, TABLE_HEADER);
            out.push(Shape::Rect { rect: header.adjusted(0.6, 0.6, -0.6, 0.0), radius: 5.5, fill: Some(s.header), stroke: None });
            out.push(Shape::Rect { rect: r(b.x + 0.6, b.y + 8.0, b.w - 1.2, TABLE_HEADER - 8.0), radius: 0.0, fill: Some(s.header), stroke: None });
            out.push(Shape::Rect { rect: b, radius: 6.0, fill: None, stroke: border(s, selected, 1.4) });
            if e.weak {
                out.push(Shape::Rect { rect: b.adjusted(3.0, 3.0, -3.0, -3.0), radius: 4.0, fill: None, stroke: border(s, selected, 1.4) });
            }
            out.push(Shape::Lines { points: vec![p(b.left(), header.bottom()), p(b.right(), header.bottom())], stroke: Stroke { color: s.border, width: 1.0, dashed: false } });
            out.push(Shape::Text { rect: header, text: e.name.clone(), font: NAME_FONT, color: s.text, align: Align::Center, underline: false });
            let mut y = header.bottom() + 3.0;
            for (key, name, kind) in table_rows(&e.attributes) {
                let row = r(b.left() + 10.0, y, b.w - 20.0, TABLE_ROW);
                if key {
                    out.push(Shape::Text { rect: r(row.x, y, 22.0, TABLE_ROW), text: "PK".into(), font: font(7.5, true, false), color: s.accent,
                                           align: Align::Left, underline: false });
                }
                out.push(Shape::Text { rect: row.adjusted(22.0, 0.0, 0.0, 0.0), text: name, font: font(9.0, key, false), color: s.text, align: Align::Left,
                                       underline: key });
                out.push(Shape::Text { rect: row, text: kind, font: SMALL_FONT, color: s.muted, align: Align::Right, underline: false });
                y += TABLE_ROW;
            }
        }
        NodeKind::CrowRelationship { nary, label, lines, .. } => {
            let rel = &d.relationships[n.index];
            if *nary {
                out.push(Shape::Poly { points: n.scene_outline(), fill: Some(s.relationship), stroke: border(s, selected, 1.4) });
            }
            let label = label.moved(o);
            out.push(Shape::Rect { rect: label, radius: 6.0, fill: Some(s.paper), stroke: if selected { pen(s.accent, 1.6) } else { None } });
            let h = m.height(TEXT_FONT);
            out.push(Shape::Text { rect: r(label.x, label.y + 4.0, label.w, h), text: rel.name.clone(), font: font(9.0, true, true), color: s.text,
                                   align: Align::Center, underline: false });
            let mut y = label.y + 4.0 + h;
            for line in lines {
                out.push(Shape::Text { rect: r(label.x, y, label.w, m.height(SMALL_FONT)), text: line.clone(), font: SMALL_FONT, color: s.muted,
                                       align: Align::Center, underline: false });
                y += m.height(SMALL_FONT);
            }
        }
        NodeKind::ClassBox { stereotype, header_h, attrs_h } => {
            let c = &d.classes[n.index];
            out.push(Shape::Rect { rect: b, radius: 0.0, fill: Some(s.fill), stroke: border(s, selected, 1.4) });
            let head = r(b.x, b.y, b.w, *header_h);
            out.push(Shape::Rect { rect: head.adjusted(1.0, 1.0, -1.0, 0.0), radius: 0.0, fill: Some(s.header), stroke: None });
            let y1 = b.top() + header_h;
            let y2 = y1 + attrs_h;
            let thin = Stroke { color: s.border, width: 1.0, dashed: false };
            out.push(Shape::Lines { points: vec![p(b.left(), y1), p(b.right(), y1)], stroke: thin });
            out.push(Shape::Lines { points: vec![p(b.left(), y2), p(b.right(), y2)], stroke: thin });
            let name_rect = if stereotype.is_empty() {
                head
            } else {
                out.push(Shape::Text { rect: r(b.x, b.y + 5.0, b.w, 14.0), text: stereotype.clone(), font: SMALL_FONT, color: s.text, align: Align::Center,
                                       underline: false });
                r(b.x, b.y + 17.0, b.w, header_h - 17.0)
            };
            out.push(Shape::Text { rect: name_rect, text: c.name.clone(), font: font(10.0, true, c.kind == ClassKind::Abstract), color: s.text,
                                   align: Align::Center, underline: false });
            for (members, top) in [(&c.attributes, y1), (&c.operations, y2)] {
                let mut y = top + 4.0;
                for mem in members {
                    out.push(Shape::Text { rect: r(b.x + 10.0, y, b.w - 16.0, CLASS_LINE), text: member_text(mem), font: font(9.0, false, mem.r#abstract),
                                           color: s.text, align: Align::Left, underline: mem.r#static });
                    y += CLASS_LINE;
                }
            }
            // border again over header fill
            out.push(Shape::Rect { rect: b, radius: 0.0, fill: None, stroke: border(s, selected, 1.4) });
        }
    }
    if screen && n.warning {
        // amber "!" badge
        let c = p(b.right() - 2.0, b.top() + 2.0);
        out.push(Shape::Circle { c, r: 8.0, fill: Some(s.amber), stroke: None });
        out.push(Shape::Text { rect: r(c.x - 8.0, c.y - 8.0, 16.0, 16.0), text: "!".into(), font: font(9.0, true, false), color: hex("#ffffff"),
                               align: Align::Center, underline: false });
    }
}

/// chen attributes: stick + dot (filled = key) + name ; row above, more -> row below
fn lollipops(out: &mut Vec<Shape>, n: &Node, attributes: &[Attribute], m: &dyn Measure, s: &Style, top_edge: impl Fn(f32) -> f32,
             bottom_edge: impl Fn(f32) -> f32) {
    let t = top_count(attributes.len(), n.blocked);
    for (row, top) in [(&attributes[..t], true), (&attributes[t..], false)] {
        if row.is_empty() {
            continue;
        }
        let spacing = row_spacing(m, row);
        let start = -spacing * (row.len() as f32 - 1.0) / 2.0;
        for (i, a) in row.iter().enumerate() {
            let x = start + i as f32 * spacing;
            let edge_y = if top { top_edge(x) } else { bottom_edge(x) };
            let dir = if top { -1.0 } else { 1.0 };
            let end = edge_y + dir * STICK;
            out.push(Shape::Lines { points: vec![p(x, edge_y) + n.pos, p(x, end) + n.pos], stroke: Stroke { color: s.line, width: 1.2, dashed: false } });
            let c = p(x, end + dir * DOT) + n.pos;
            out.push(Shape::Circle { c, r: DOT, fill: Some(if a.key { s.text } else { s.fill }), stroke: pen(s.line, 1.2) });
            let label = attribute_label(a);
            let h = m.height(SMALL_FONT);
            let w = m.width(SMALL_FONT, &label) + 4.0;
            let y = if top { c.y - DOT - h } else { c.y + DOT };
            out.push(Shape::Text { rect: r(c.x - w / 2.0, y, w, h), text: label, font: SMALL_FONT, color: s.text, align: Align::Center, underline: a.key });
        }
    }
}

/// cardinality spot beside entity end: near entity, touching nothing ; crowded -> least crowded
fn label_spot(scene: &Scene, e: &Edge, m: &dyn Measure, text: &str, f: Font) -> P {
    let (a, b) = (e.a, e.b);
    let u = unit(b, a);
    let n = normal(u);
    let (w, h) = (m.width(f, text) + 6.0, m.height(f));
    let away = n.x.abs() * w / 2.0 + n.y.abs() * h / 2.0 + 3.0;
    let thin = vec![a + n, b + n, b - n, a - n];
    let avoid = [scene.nodes[e.ends.1].scene_outline(), scene.nodes[e.ends.0].scene_outline(), thin];
    let reach = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
    let above = if n.y <= 0.0 { 1.0 } else { -1.0 };
    let boxed = |at: P| r(at.x - w / 2.0 - 1.0, at.y - h / 2.0 - 1.0, w + 2.0, h + 2.0).corners();
    let mut best: Option<P> = None;
    let mut fewest = 99;
    for side in [above, -above] {
        let mut d = 12.0;
        while d <= reach.max(24.0) {
            let at = b + p(u.x * d + n.x * away * side, u.y * d + n.y * away * side);
            let bx = boxed(at);
            let hits = avoid.iter().filter(|shape| overlap(&bx, shape)).count();
            if hits == 0 {
                return at;
            }
            if hits < fewest {
                best = Some(at);
                fewest = hits;
            }
            d += 4.0;
        }
    }
    for radius in (24..=120).step_by(8) {
        for step in 0..16 {
            let angle = 2.0 * std::f32::consts::PI * step as f32 / 16.0 + u.y.atan2(u.x);
            let at = b + p(angle.cos() * radius as f32, angle.sin() * radius as f32);
            let bx = boxed(at);
            if avoid[..2].iter().all(|shape| !overlap(&bx, shape)) {
                return at;
            }
        }
    }
    best.unwrap_or(b)
}

fn point_at_half(path: &[P]) -> P {
    let lens: Vec<f32> = path.windows(2).map(|s| ((s[1].x - s[0].x).powi(2) + (s[1].y - s[0].y).powi(2)).sqrt()).collect();
    let mut left = lens.iter().sum::<f32>() / 2.0;
    for (s, l) in path.windows(2).zip(&lens) {
        if left <= *l && *l > 0.0 {
            return s[0] + (s[1] - s[0]) * (left / l);
        }
        left -= l;
    }
    path.last().copied().unwrap_or_default()
}

fn draw_edge(out: &mut Vec<Shape>, scene: &Scene, e: &Edge, m: &dyn Measure, s: &Style, selected: bool) {
    let at = |origin: P, u: P, d: f32, side: f32| {
        let n = normal(u);
        origin + p(u.x * d + n.x * side, u.y * d + n.y * side)
    };
    match &e.kind {
        EdgeKind::Chen { label } => {
            out.push(Shape::Lines { points: e.paths[0].clone(), stroke: Stroke { color: s.line, width: 1.4, dashed: false } });
            let spot = label_spot(scene, e, m, label, SMALL_FONT);
            text_at(out, m, s, spot, label, SMALL_FONT, None, false);
        }
        EdgeKind::Crow { min, many, label } => {
            let st = Stroke { color: s.line, width: 1.4, dashed: false };
            out.push(Shape::Lines { points: e.paths[0].clone(), stroke: st });
            let Some(many) = many else {
                if !label.is_empty() {
                    let spot = label_spot(scene, e, m, label, SMALL_FONT);
                    text_at(out, m, s, spot, label, SMALL_FONT, None, false);
                }
                return;
            };
            let tip = e.b;
            let u = unit(tip, e.a);
            let q = |d: f32, side: f32| at(tip, u, d, side);
            if *many {
                for side in [8.0, -8.0, 0.0] {
                    out.push(Shape::Lines { points: vec![q(13.0, 0.0), q(0.0, side)], stroke: st });
                }
            } else {
                out.push(Shape::Lines { points: vec![q(9.0, 7.0), q(9.0, -7.0)], stroke: st });
            }
            if *min == Some(0) {
                out.push(Shape::Circle { c: q(20.0, 0.0), r: 4.5, fill: Some(s.paper), stroke: Some(st) });
            } else {
                out.push(Shape::Lines { points: vec![q(19.0, 7.0), q(19.0, -7.0)], stroke: st });
            }
        }
        EdgeKind::Link { link, start_dir, end_dir } => {
            let color = if selected { s.accent } else { s.line };
            let width = if selected { 2.2 } else { 1.4 };
            let dashed = matches!(link.kind, LinkKind::Realization | LinkKind::Dependency);
            out.push(Shape::Lines { points: e.paths[0].clone(), stroke: Stroke { color, width, dashed } });
            let st = Stroke { color, width, dashed: false };
            let (tip, u) = (e.b, *end_dir);
            match link.kind {
                LinkKind::Inheritance | LinkKind::Realization => {
                    out.push(Shape::Poly { points: vec![tip, at(tip, u, 15.0, 9.0), at(tip, u, 15.0, -9.0)], fill: Some(s.paper), stroke: Some(st) });
                }
                LinkKind::Directed | LinkKind::Dependency => {
                    out.push(Shape::Lines { points: vec![tip, at(tip, u, 12.0, 7.0)], stroke: st });
                    out.push(Shape::Lines { points: vec![tip, at(tip, u, 12.0, -7.0)], stroke: st });
                }
                _ => {}
            }
            if matches!(link.kind, LinkKind::Aggregation | LinkKind::Composition) {
                let (start, v) = (e.a, *start_dir);
                let fill = if link.kind == LinkKind::Composition { color } else { s.paper };
                out.push(Shape::Poly { points: vec![start, at(start, v, 9.0, 6.0), at(start, v, 18.0, 0.0), at(start, v, 9.0, -6.0)], fill: Some(fill),
                                       stroke: Some(st) });
            }
            for (text, origin, v) in [(&link.source_multiplicity, e.a, *start_dir), (&link.target_multiplicity, e.b, *end_dir)] {
                if !text.is_empty() {
                    let n = normal(v);
                    let side = if n.y <= 0.0 { 11.0 } else { -11.0 };
                    text_at(out, m, s, at(origin, v, 26.0, side), text, SMALL_FONT, None, false);
                }
            }
            if !link.label.is_empty() {
                let mid = point_at_half(&e.paths[0]);
                text_at(out, m, s, mid + p(0.0, -10.0), &link.label, font(9.0, false, true), None, true);
            }
        }
        EdgeKind::Generalisation { g, tip, junction, children } => {
            let color = if selected { s.accent } else { s.line };
            let st = Stroke { color, width: if selected { 2.2 } else { 1.4 }, dashed: false };
            for path in &e.paths {
                out.push(Shape::Lines { points: path.clone(), stroke: st });
            }
            let u = unit(*tip, *junction);
            let n = normal(u);
            let base = *tip + u * 14.0;
            out.push(Shape::Poly { points: vec![*tip, base + n * 7.0, base - n * 7.0], fill: Some(if g.total { color } else { s.paper }), stroke: Some(st) });
            let spot = if *children > 1 { *junction + n * 22.0 } else { (*tip + *junction) * 0.5 + n * 22.0 };
            text_at(out, m, s, spot, &g.label(), SMALL_FONT, None, false);
        }
    }
}

/// where selected nodes go to line up: left|hcenter|right|top|vcenter|bottom|hspace|vspace (by drawn shapes)
pub fn aligned_positions(scene: &Scene, selected: &[String], mode: &str) -> Vec<(String, f64, f64)> {
    let picked: Vec<(&Node, R)> = selected.iter().filter_map(|id| scene.node(id)).map(|n| (n, n.scene_body())).collect();
    let spread = matches!(mode, "hspace" | "vspace");
    if picked.len() < 2 || (spread && picked.len() < 3) {
        return vec![];
    }
    let put = |n: &Node, dx: f32, dy: f32| (n.id.clone(), (n.pos.x + dx) as f64, (n.pos.y + dy) as f64);
    let min = |f: fn(&R) -> f32| picked.iter().map(|(_, r)| f(r)).fold(f32::MAX, f32::min);
    let max = |f: fn(&R) -> f32| picked.iter().map(|(_, r)| f(r)).fold(f32::MIN, f32::max);
    match mode {
        "left" => picked.iter().map(|(n, r)| put(n, min(R::left) - r.left(), 0.0)).collect(),
        "right" => picked.iter().map(|(n, r)| put(n, max(R::right) - r.right(), 0.0)).collect(),
        "hcenter" => {
            let t = (min(R::left) + max(R::right)) / 2.0;
            picked.iter().map(|(n, r)| put(n, t - r.center().x, 0.0)).collect()
        }
        "top" => picked.iter().map(|(n, r)| put(n, 0.0, min(R::top) - r.top())).collect(),
        "bottom" => picked.iter().map(|(n, r)| put(n, 0.0, max(R::bottom) - r.bottom())).collect(),
        "vcenter" => {
            let t = (min(R::top) + max(R::bottom)) / 2.0;
            picked.iter().map(|(n, r)| put(n, 0.0, t - r.center().y)).collect()
        }
        "hspace" => {
            let mut o = picked.clone();
            o.sort_by(|a, b| a.1.center().x.total_cmp(&b.1.center().x));
            let gap = (o.last().unwrap().1.right() - o[0].1.left() - o.iter().map(|(_, r)| r.w).sum::<f32>()) / (o.len() - 1) as f32;
            let mut x = o[0].1.left();
            o.iter().map(|(n, r)| {
                let m = put(n, x - r.left(), 0.0);
                x += r.w + gap;
                m
            }).collect()
        }
        "vspace" => {
            let mut o = picked.clone();
            o.sort_by(|a, b| a.1.center().y.total_cmp(&b.1.center().y));
            let gap = (o.last().unwrap().1.bottom() - o[0].1.top() - o.iter().map(|(_, r)| r.h).sum::<f32>()) / (o.len() - 1) as f32;
            let mut y = o[0].1.top();
            o.iter().map(|(n, r)| {
                let m = put(n, 0.0, y - r.top());
                y += r.h + gap;
                m
            }).collect()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_point_on_box_edge() {
        let square = r(-10.0, -10.0, 20.0, 20.0).corners();
        let q = exit_point(&square, p(0.0, 0.0), p(100.0, 0.0));
        assert!((q.x - 10.0).abs() < 1e-4 && q.y.abs() < 1e-4);
    }

    #[test]
    fn fonts_like_python() {
        assert_eq!(NAME_FONT.px, 13.0);
        assert_eq!(TEXT_FONT.px, 12.0);
        assert_eq!(SMALL_FONT.px, 11.0);
    }

    #[test]
    fn convex_overlap() {
        let a = r(0.0, 0.0, 10.0, 10.0).corners();
        assert!(overlap(&a, &r(5.0, 5.0, 10.0, 10.0).corners()));
        assert!(!overlap(&a, &r(11.0, 0.0, 10.0, 10.0).corners()));
    }
}
