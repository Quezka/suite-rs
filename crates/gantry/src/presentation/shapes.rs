//! drawing primitives shared by screen + export (copied from ligature's scene ; todo: move into the kit)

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


/// font by pixel size (gantry python sizes are pixels)
pub const fn px(size: f32, bold: bool) -> Font {
    Font { px: size, bold, italic: false }
}
