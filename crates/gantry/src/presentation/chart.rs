//! the chart as shapes: time scale, rows, bars, arrows (= python `presentation/gantt.py` build_scene + paint_header)
//! chart coords: x = days from timeline origin * ppd, y = row * ROW ; header drawn separately (height HEADER)

use chrono::{Datelike, Duration, NaiveDate};

use super::i18n;
use super::shapes::{hex, p, px, r, Align, Measure, Rgba, Shape, Stroke, P, R};
use crate::application::records::{DepKind, ProjectRecord, TaskRecord};

pub const ROW: f32 = 38.0;
pub const HEADER: f32 = 52.0;
pub const BAR: f32 = 18.0;
pub const LABEL_PAD: f32 = 8.0;
pub const MIN_PPD: f32 = 1.0;
pub const MAX_PPD: f32 = 120.0;
pub const ZOOMS: [(&str, f32); 4] = [("day", 40.0), ("week", 16.0), ("month", 6.0), ("quarter", 2.4)];

/// tasks you can see: parents all unfolded
pub fn visible_rows(record: &ProjectRecord) -> Vec<&TaskRecord> {
    let mut folded: Vec<i64> = vec![];
    let mut rows = vec![];
    for t in &record.tasks {
        if t.parent.is_some_and(|p| folded.contains(&p)) {
            folded.push(t.id);
            continue;
        }
        rows.push(t);
        if t.summary && !t.expanded {
            folded.push(t.id);
        }
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    pub origin: NaiveDate,
    /// pixels per day
    pub ppd: f32,
    pub days: i64,
}

impl Timeline {
    pub fn x(&self, d: NaiveDate) -> f32 {
        (d - self.origin).num_days() as f32 * self.ppd
    }
    pub fn day_at(&self, x: f32) -> NaiveDate {
        self.origin + Duration::days((x / self.ppd).floor() as i64)
    }
    pub fn width(&self) -> f32 {
        self.days as f32 * self.ppd
    }
}

pub fn timeline_for(record: &ProjectRecord, ppd: f32, today: NaiveDate, min_days: i64) -> Timeline {
    let first = record.start.map_or(today, |s| s.min(today));
    let last = record.finish.map_or(today, |f| f.max(today));
    let origin = first - Duration::days(14 + first.weekday().num_days_from_monday() as i64);
    let days = min_days.max((last - origin).num_days() + 90);
    Timeline { origin, ppd, days }
}

/// colours the chart uses
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub surface: Rgba,
    pub raised: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub faint: Rgba,
    pub accent: Rgba,
    pub danger: Rgba,
    pub dark: bool,
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], (a * 255.0).round() as u8]
}

/// opaque blend: `t` = share of `b`
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), 255]
}

fn darker(c: Rgba) -> Rgba {
    // qt darker(130)
    [(c[0] as f32 / 1.3) as u8, (c[1] as f32 / 1.3) as u8, (c[2] as f32 / 1.3) as u8, c[3]]
}

fn colour(text: &str, pal: &Palette) -> Rgba {
    if text.len() == 7 && text.starts_with('#') { hex(text) } else { pal.accent }
}

/// bar geometry for one row
#[derive(Clone, Copy, Debug)]
pub struct Bar {
    pub id: i64,
    pub x0: f32,
    pub x1: f32,
    pub cy: f32,
    pub milestone: bool,
}

impl Bar {
    pub fn new(t: &TaskRecord, row: usize, tl: &Timeline) -> Bar {
        let x0 = tl.x(t.start);
        let x1 = if t.milestone { x0 } else { tl.x(t.end + Duration::days(1)) };
        Bar { id: t.id, x0, x1, cy: row as f32 * ROW + ROW / 2.0, milestone: t.milestone }
    }
    /// with drag offsets
    pub fn rect(&self, dx: f32, dw: f32) -> R {
        if self.milestone {
            return r(self.x0 + dx - BAR / 2.0, self.cy - BAR / 2.0, BAR, BAR);
        }
        let left = self.x0 + dx;
        let right = self.x1 + dx + dw;
        r(left, self.cy - BAR / 2.0, (right - left).max(6.0), BAR)
    }
    pub fn handle(&self, dx: f32, dw: f32) -> R {
        let b = self.rect(dx, dw);
        r(b.right() + 6.0, self.cy - 6.0, 12.0, 12.0)
    }
}

/// arrow from pred to succ as python `route`
pub fn route(kind: DepKind, pred: &Bar, succ: &Bar) -> (Vec<P>, Vec<P>) {
    let (sy, ty) = (pred.cy, succ.cy);
    let leaves_finish = matches!(kind, DepKind::FinishStart | DepKind::FinishFinish);
    let enters_start = matches!(kind, DepKind::FinishStart | DepKind::StartStart);
    let left_pred = if pred.milestone { BAR / 2.0 } else { 0.0 };
    let left_succ = if succ.milestone { BAR / 2.0 } else { 0.0 };
    let ax = if leaves_finish { pred.x1 + left_pred } else { pred.x0 - left_pred };
    let bx = if enters_start { succ.x0 - left_succ } else { succ.x1 + left_succ };
    let out = if leaves_finish { 9.0 } else { -9.0 };
    let entry = if enters_start { -9.0 } else { 9.0 };
    let (p1x, ex) = (ax + out, bx + entry);
    let mut pts = vec![p(ax, sy), p(p1x, sy)];
    let (direct, x) = if out > 0.0 && entry < 0.0 {
        (p1x <= ex, p1x)
    } else if out < 0.0 && entry > 0.0 {
        (p1x >= ex, p1x)
    } else if out > 0.0 {
        (true, p1x.max(ex))
    } else {
        (true, p1x.min(ex))
    };
    if direct {
        pts.extend([p(x, sy), p(x, ty), p(bx, ty)]);
    } else {
        let mid = if ty != sy { sy + if ty >= sy { ROW / 2.0 } else { -ROW / 2.0 } } else { sy + ROW / 2.0 };
        pts.extend([p(p1x, mid), p(ex, mid), p(ex, ty), p(bx, ty)]);
    }
    let sign = if entry < 0.0 { 1.0 } else { -1.0 };
    let head = vec![p(bx, ty), p(bx - 7.0 * sign, ty - 4.0), p(bx - 7.0 * sign, ty + 4.0)];
    (pts, head)
}

pub struct Drag {
    pub id: i64,
    pub dx: f32,
    pub dw: f32,
    pub complete: Option<i64>,
}

/// rows area: background, grid, bars, labels, arrows ; `view` = visible part (chart coords) to keep shapes few
#[allow(clippy::too_many_arguments)]
pub fn body(record: &ProjectRecord, rows: &[&TaskRecord], tl: &Timeline, pal: &Palette, today: NaiveDate, critical_on: bool, selected: &[i64],
            view: R, labels: bool, drag: Option<&Drag>, hover: Option<i64>, m: &dyn Measure) -> Vec<Shape> {
    let mut out = vec![];
    out.push(Shape::Rect { rect: view, radius: 0.0, fill: Some(pal.surface), stroke: None });
    let first = (view.left() / tl.ppd).floor().max(0.0) as i64;
    let last = ((view.right() / tl.ppd) as i64 + 1).min(tl.days);
    if tl.ppd >= 5.0 {
        let shade = alpha(pal.raised, 0.9);
        for i in first..last {
            let d = tl.origin + Duration::days(i);
            let off = record.off_weekdays.contains(&d.weekday().num_days_from_monday()) || record.holidays.contains(&d);
            if off {
                out.push(Shape::Rect { rect: r(i as f32 * tl.ppd, view.top(), tl.ppd, view.h), radius: 0.0, fill: Some(shade), stroke: None });
            }
        }
    }
    let line = Stroke { color: pal.border, width: 1.0, dashed: false };
    let row0 = (view.top() / ROW).floor().max(0.0) as i64;
    for k in row0..(view.bottom() / ROW) as i64 + 2 {
        let y = k as f32 * ROW + ROW - 0.5;
        out.push(Shape::Lines { points: vec![p(view.left(), y), p(view.right(), y)], stroke: line });
    }
    if tl.ppd >= 9.0 {
        let weekly = Stroke { color: alpha(pal.border, 0.55), width: 1.0, dashed: false };
        for i in first..last {
            let d = tl.origin + Duration::days(i);
            if tl.ppd >= 28.0 || d.weekday().num_days_from_monday() == 0 {
                let x = i as f32 * tl.ppd;
                out.push(Shape::Lines { points: vec![p(x, view.top()), p(x, view.bottom())], stroke: weekly });
            }
        }
    }
    let x = tl.x(today) + tl.ppd / 2.0;
    out.push(Shape::Lines { points: vec![p(x, view.top()), p(x, view.bottom())], stroke: Stroke { color: pal.accent, width: 1.5, dashed: false } });
    let bars: Vec<Bar> = rows.iter().enumerate().map(|(i, t)| Bar::new(t, i, tl)).collect();
    // arrows below bars
    for (i, t) in rows.iter().enumerate() {
        for dep in &t.deps {
            let Some(pi) = rows.iter().position(|x| x.id == dep.pred) else { continue };
            let crit = critical_on && rows[pi].critical && t.critical;
            let color = if crit { pal.danger } else { pal.faint };
            let (pts, head) = route(dep.kind, &bars[pi], &bars[i]);
            out.push(Shape::Lines { points: pts, stroke: Stroke { color, width: if crit { 1.6 } else { 1.2 }, dashed: false } });
            out.push(Shape::Poly { points: head, fill: Some(color), stroke: Some(Stroke { color, width: 1.0, dashed: false }) });
        }
    }
    for (i, t) in rows.iter().enumerate() {
        let b = &bars[i];
        if b.cy + ROW < view.top() || b.cy - ROW > view.bottom() {
            continue;
        }
        let (dx, dw, shown) = match drag {
            Some(d) if d.id == t.id => (d.dx, d.dw, d.complete.unwrap_or(t.complete)),
            _ => (0.0, 0.0, t.complete),
        };
        let rect = b.rect(dx, dw);
        let base = colour(&t.color, pal);
        let crit = critical_on && t.critical;
        if t.milestone {
            let c = rect.center();
            let poly = vec![p(c.x, rect.top()), p(rect.right(), c.y), p(c.x, rect.bottom()), p(rect.left(), c.y)];
            out.push(Shape::Poly { points: poly, fill: Some(if crit { pal.danger } else { base }),
                                   stroke: Some(Stroke { color: if crit { pal.danger } else { darker(base) }, width: 1.5, dashed: false }) });
        } else if t.summary {
            let h = 8.0;
            let body = r(rect.left(), b.cy - BAR / 2.0 + 2.0, rect.w, h);
            let color = if crit { pal.danger } else if !t.color.is_empty() { base } else { pal.muted };
            let pale = alpha(color, if t.complete > 0 { 0.45 } else { 1.0 });
            out.push(Shape::Rect { rect: body, radius: 2.0, fill: Some(pale), stroke: None });
            if t.complete > 0 {
                out.push(Shape::Rect { rect: r(body.x, body.y, body.w * t.complete as f32 / 100.0, h), radius: 2.0, fill: Some(color), stroke: None });
            }
            for (x, sign) in [(body.left(), 1.0), (body.right(), -1.0)] {
                out.push(Shape::Poly { points: vec![p(x, body.top()), p(x + sign * 7.0, body.top()), p(x, body.bottom() + 6.0)], fill: Some(color), stroke: None });
            }
        } else {
            // dark: opaque mix toward surface <- 45% alpha read muddy brown
            let fill = if pal.dark { mix(base, pal.surface, 0.55) } else { alpha(base, 0.38) };
            out.push(Shape::Rect { rect, radius: 6.0, fill: Some(fill), stroke: None });
            if shown > 0 {
                let w = rect.w * shown as f32 / 100.0;
                // clipped to the rounded bar: round left only when it covers the corner
                out.push(Shape::Rect { rect: r(rect.x, rect.y, w.max(6.0).min(rect.w), rect.h), radius: 6.0, fill: Some(base), stroke: None });
                if w < rect.w - 6.0 && w > 6.0 {
                    out.push(Shape::Rect { rect: r(rect.x + w - 6.0, rect.y, 6.0, rect.h), radius: 0.0, fill: Some(base), stroke: None });
                }
            }
            out.push(Shape::Rect { rect, radius: 6.0, fill: None,
                                   stroke: Some(Stroke { color: if crit { pal.danger } else { base }, width: if crit { 2.0 } else { 1.2 }, dashed: false }) });
        }
        if selected.contains(&t.id) {
            out.push(Shape::Rect { rect: rect.adjusted(-3.0, -3.0, 3.0, 3.0), radius: 8.0, fill: None, stroke: Some(Stroke { color: pal.accent, width: 2.0, dashed: true }) });
        }
        if t.late && !t.milestone {
            out.push(Shape::Circle { c: p(rect.left() + 7.0, rect.top() - 3.0), r: 3.0, fill: Some(pal.danger), stroke: None });
        }
        if hover == Some(t.id) && !t.summary && !t.milestone {
            let kx = rect.left() + rect.w * shown as f32 / 100.0;
            out.push(Shape::Poly { points: vec![p(kx - 4.0, rect.bottom() + 5.0), p(kx + 4.0, rect.bottom() + 5.0), p(kx, rect.bottom() - 1.0)],
                                   fill: Some(pal.surface), stroke: Some(Stroke { color: pal.text, width: 1.0, dashed: false }) });
        }
        if hover == Some(t.id) {
            let h = b.handle(dx, dw);
            out.push(Shape::Circle { c: h.center(), r: 4.0, fill: Some(pal.surface), stroke: Some(Stroke { color: pal.accent, width: 1.5, dashed: false }) });
        }
        if labels {
            let font = px(14.0, false);
            let w = m.width(font, &t.name) + 4.0;
            let after = b.x1.max(b.x0) + dx + dw + LABEL_PAD + if t.milestone { 14.0 } else { 22.0 };
            // past right edge -> label left of bar <- was clipped ("Te…")
            let before = b.x0.min(b.x1) + dx - LABEL_PAD - w - if t.milestone { 10.0 } else { 0.0 };
            let (lx, align) = if after + w > view.right() && before >= view.left() { (before, Align::Right) } else { (after, Align::Left) };
            out.push(Shape::Text { rect: r(lx, b.cy - 10.0, w, 20.0), text: t.name.clone(), font,
                                   color: if t.summary { pal.muted } else { pal.text }, align, underline: false });
        }
    }
    out
}

/// time scale: months (| years) above, days (| weeks | months) below ; `scroll` = chart x at the left edge
pub fn header(tl: &Timeline, rect: R, scroll: f32, pal: &Palette, today: NaiveDate, m: &dyn Measure, off_weekdays: &[u32]) -> Vec<Shape> {
    let mut out = vec![Shape::Rect { rect, radius: 0.0, fill: Some(pal.surface), stroke: None }];
    let half = rect.h / 2.0;
    let line = Stroke { color: pal.border, width: 1.0, dashed: false };
    out.push(Shape::Lines { points: vec![p(rect.left(), rect.bottom() - 0.5), p(rect.right(), rect.bottom() - 0.5)], stroke: line });
    out.push(Shape::Lines { points: vec![p(rect.left(), rect.top() + half), p(rect.right(), rect.top() + half)], stroke: line });
    let first = tl.day_at(scroll);
    let count = (rect.w / tl.ppd) as i64 + 3;
    let (top_font, low_font) = (px(14.0, true), px(13.0, false));
    let big = tl.ppd < 5.0;
    let mut prev: Option<(i32, u32)> = None;
    for i in -1..count {
        let d = first + Duration::days(i);
        let x = tl.x(d) - scroll + rect.left();
        let group = if big { (d.year(), 0) } else { (d.year(), d.month()) };
        if prev != Some(group) {
            prev = Some(group);
            out.push(Shape::Lines { points: vec![p(x, rect.top()), p(x, rect.top() + half)], stroke: line });
            let next = if big {
                NaiveDate::from_ymd_opt(d.year() + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(d.year() + (d.month() == 12) as i32, d.month() % 12 + 1, 1).unwrap()
            };
            let x_end = tl.x(next) - scroll + rect.left();
            let text = if big { d.year().to_string() } else { format!("{} {}", i18n::month_name(d), d.year()) };
            let x0 = x.max(rect.left() - 6.0);
            let w = m.width(top_font, &text);
            // a month cut off at the left edge: label only if it still fits
            if x_end - x0 - 6.0 >= w + 4.0 {
                out.push(Shape::Text { rect: r(x0 + 6.0, rect.top(), w + 4.0, half), text, font: top_font, color: pal.text, align: Align::Left, underline: false });
            }
        }
        let off = off_weekdays.contains(&d.weekday().num_days_from_monday());
        if tl.ppd >= 28.0 {
            let sub: String = i18n::weekday_short(d).chars().take(2).collect();
            let text = if tl.ppd >= 44.0 { format!("{sub} {}", d.day()) } else { d.day().to_string() };
            let color = if d == today { pal.accent } else if off { pal.faint } else { pal.muted };
            out.push(Shape::Text { rect: r(x, rect.top() + half, tl.ppd, half), text, font: low_font, color, align: Align::Center, underline: false });
        } else if tl.ppd >= 9.0 {
            if d.weekday().num_days_from_monday() == 0 {
                out.push(Shape::Lines { points: vec![p(x, rect.top() + half), p(x, rect.bottom())], stroke: line });
                out.push(Shape::Text { rect: r(x + 5.0, rect.top() + half, 7.0 * tl.ppd, half), text: d.day().to_string(), font: low_font, color: pal.muted,
                                       align: Align::Left, underline: false });
            }
        } else if d.day() == 1 {
            out.push(Shape::Lines { points: vec![p(x, rect.top() + half), p(x, rect.bottom())], stroke: line });
            let next = NaiveDate::from_ymd_opt(d.year() + (d.month() == 12) as i32, d.month() % 12 + 1, 1).unwrap();
            let width = tl.x(next) - tl.x(d);
            if width >= 24.0 {
                out.push(Shape::Text { rect: r(x + 4.0, rect.top() + half, width, half), text: i18n::month_short(d).to_string(), font: low_font,
                                       color: pal.muted, align: Align::Left, underline: false });
            }
        }
    }
    out
}

/// where on a bar: link handle | progress knob | right edge | body
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Link,
    Progress,
    Resize,
    Move,
}

pub fn where_on(bar: &Bar, t: &TaskRecord, q: P) -> Option<Where> {
    let rect = bar.rect(0.0, 0.0);
    if bar.handle(0.0, 0.0).adjusted(-3.0, -3.0, 3.0, 3.0).contains(q) {
        return Some(Where::Link);
    }
    if !rect.adjusted(-4.0, -3.0, 4.0, 8.0).contains(q) {
        return None;
    }
    if !t.summary && !t.milestone {
        let kx = rect.left() + rect.w * t.complete as f32 / 100.0;
        if rect.bottom() - 6.0 <= q.y && q.y <= rect.bottom() + 7.0 && (q.x - kx).abs() <= 6.0 {
            return Some(Where::Progress);
        }
        if q.x >= rect.right() - 6.0 {
            return Some(Where::Resize);
        }
    }
    Some(Where::Move)
}
