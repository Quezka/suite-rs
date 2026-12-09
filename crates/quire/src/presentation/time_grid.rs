//! time grid: columns (days) x minutes, blocks coloured per item, hour lines, now line (= python `widgets.TimeGrid`)
//! click a block -> `Hit::Block(index)`; click empty -> `Hit::Empty(col, minute)` (rounded to 15 min)

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::Tokens;

use super::format::fmt_min;
use crate::application::planner::AgendaItem;

pub const HOUR_PX: f32 = 56.0;

thread_local! {
    /// Ctrl+= / Ctrl+- zoom on HOUR_PX; 0 = fit the whole day in view (Ctrl+0) (= python TimeGrid zoom)
    static ZOOM: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// +1 in | -1 out | 0 fit
pub fn zoom(step: i32) {
    ZOOM.with(|z| z.set(match step {
        0 => 0.0,
        s => ((if z.get() == 0.0 { 1.0 } else { z.get() }) * if s > 0 { 1.25 } else { 0.8 }).clamp(0.5, 3.0),
    }));
}

fn hour_px(view_height: f32) -> f32 {
    match ZOOM.with(|z| z.get()) {
        0.0 => (view_height / 24.0).max(14.0),
        z => HOUR_PX * z,
    }
}
pub const GUTTER: f32 = 64.0;

pub enum Hit {
    Block(usize),
    Empty(usize, i32),
}

/// whole day 0..24 (night shifts fit); the view opens scrolled to `morning_offset`
pub fn hours(_items: &[&AgendaItem]) -> (i32, i32) {
    (0, 24)
}

/// pixels to scroll so the day starts in view: first daytime item (>= 06:00) or 07:00, minus half an hour
pub fn morning_offset(items: &[&AgendaItem]) -> f32 {
    let first = items.iter().map(|i| i.time.start).filter(|m| *m >= 6 * 60).min().unwrap_or(7 * 60).min(8 * 60);
    let px = match ZOOM.with(|z| z.get()) { 0.0 => 0.0, z => HOUR_PX * z }; // fit: whole day shown, no scroll
    ((first - 30).max(0) as f32 / 60.0) * px
}

/// `items` = timed only (no all-day); `col_of` = which column each item sits in; `now` = (col, minute) for the red line
pub fn time_grid(ui: &mut Ui, th: &Tokens, cols: usize, items: &[&AgendaItem], col_of: &dyn Fn(&AgendaItem) -> usize,
                 now: Option<(usize, i32)>) -> Option<Hit> {
    let (first, last) = hours(items);
    let hp = hour_px(ui.clip_rect().height());
    let height = (last - first) as f32 * hp;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::click());
    let p = ui.painter_at(rect);
    let col_w = (rect.width() - GUTTER) / cols.max(1) as f32;
    let y_of = |minute: i32| rect.top() + (minute - first * 60) as f32 / 60.0 * hp;
    // gcal: faint hour lines + short tick into the gutter ; label centred on its line (none at 00)
    let line = Stroke::new(1.0, th.border.gamma_multiply(if th.high_contrast { 1.0 } else { 0.7 }));
    for h in first..=last {
        let y = y_of(h * 60);
        p.line_segment([Pos2::new(rect.left() + GUTTER - 8.0, y), Pos2::new(rect.right(), y)], line);
        if h > first && h < last {
            p.text(Pos2::new(rect.left() + GUTTER - 14.0, y), Align2::RIGHT_CENTER, format!("{h:02}:00"), Weight::Medium.font(13.0), th.muted);
        }
    }
    p.line_segment([Pos2::new(rect.left() + GUTTER, rect.top()), Pos2::new(rect.left() + GUTTER, rect.bottom())], line);
    for c in 1..cols {
        let x = rect.left() + GUTTER + c as f32 * col_w;
        p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], line);
    }
    let mut hit = None;
    let pointer = response.interact_pointer_pos();
    // overlapping items in one column share its width side by side
    for c in 0..cols {
        let mut here: Vec<(usize, &&AgendaItem)> = items.iter().enumerate().filter(|(_, i)| col_of(i) == c).collect();
        here.sort_by_key(|(_, i)| (i.time.start, -(i.time.end)));
        let mut lanes: Vec<i32> = Vec::new(); // end minute per lane
        let mut placed: Vec<(usize, usize)> = Vec::new();
        for (idx, item) in &here {
            let lane = lanes.iter().position(|end| *end <= item.time.start).unwrap_or_else(|| { lanes.push(0); lanes.len() - 1 });
            lanes[lane] = item.time.end.max(item.time.start + 15);
            placed.push((*idx, lane));
        }
        let n = lanes.len().max(1) as f32;
        for (idx, lane) in placed {
            let item = items[idx];
            // gcal: lanes overlap a little (later one on top, framed) instead of thin side-by-side slivers
            let lane_w = (col_w - 10.0) / n;
            let x0 = rect.left() + GUTTER + c as f32 * col_w + 2.0 + lane as f32 * lane_w;
            let width = if lane + 1 < n as usize { lane_w * 1.6 } else { col_w - 10.0 - lane as f32 * lane_w };
            let top = y_of(item.time.start);
            let bottom = y_of(item.time.end.max(item.time.start + 15)).max(top + 20.0);
            let block = Rect::from_min_max(Pos2::new(x0, top + 1.0), Pos2::new(x0 + width, bottom - 1.0));
            let color = f::hex_color(&item.color).unwrap_or(th.accent);
            let ink = on_color(color);
            let hovered = ui.ctx().pointer_hover_pos().is_some_and(|at| block.contains(at));
            let round = CornerRadius::same(6);
            // solid block like gcal ; surface ring => overlapping blocks stay apart
            p.rect_filled(block.expand(1.0), CornerRadius::same(7), th.surface);
            p.rect_filled(block, round, if hovered { color.gamma_multiply(0.85) } else { color });
            let inner = block.shrink2(Vec2::new(7.0, 3.0));
            let short = block.height() < 40.0;
            // gcal: title (… when cut), then time + room
            let when = format!("{}–{}", fmt_min(item.time.start), fmt_min(item.time.end));
            let width = inner.width().max(10.0);
            // room only when it fits beside the time (time never cut)
            let with_room = format!("{when} · {}", item.room);
            let fits = !item.room.is_empty()
                && ui.painter().layout_no_wrap(with_room.clone(), Weight::Medium.font(13.0), ink).size().x <= width;
            let detail = if fits { with_room } else { when };
            if short {
                let g = elide(ui, &format!("{}, {}", item.title, fmt_min(item.time.start)), Weight::SemiBold.font(13.5), ink, width, 1);
                p.with_clip_rect(inner).galley(Pos2::new(inner.left(), inner.center().y - g.size().y / 2.0), g, ink);
            } else {
                let rows = (((inner.height() - 17.0) / 18.0).floor() as usize).clamp(1, 3);
                let g = elide(ui, &item.title, Weight::SemiBold.font(14.5), ink, width, rows);
                let title_h = g.size().y;
                p.with_clip_rect(inner).galley(inner.min, g, ink);
                let d = elide(ui, &detail, Weight::Medium.font(13.0), ink, width, 1);
                p.with_clip_rect(inner).galley(Pos2::new(inner.left(), inner.top() + title_h + 1.0), d, ink.gamma_multiply(0.92));
            }
            if response.clicked() && pointer.is_some_and(|at| block.contains(at)) {
                hit = Some(Hit::Block(idx));
            }
            if response.hovered() && hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
    }
    if let Some((c, minute)) = now {
        if minute >= first * 60 && minute <= last * 60 && c < cols {
            let y = y_of(minute);
            let x0 = rect.left() + GUTTER + c as f32 * col_w;
            p.line_segment([Pos2::new(x0, y), Pos2::new(x0 + col_w, y)], Stroke::new(2.0, th.danger));
            p.circle_filled(Pos2::new(x0, y), 6.0, th.danger);
        }
    }
    if hit.is_none() && response.clicked() {
        if let Some(at) = pointer {
            if at.x > rect.left() + GUTTER {
                let c = (((at.x - rect.left() - GUTTER) / col_w) as usize).min(cols - 1);
                let minute = first * 60 + ((at.y - rect.top()) / hp * 60.0) as i32;
                hit = Some(Hit::Empty(c, (minute / 15) * 15));
            }
        }
    }
    hit
}

/// text cut to `rows` lines with … (event titles, month pills)
pub fn elide(ui: &Ui, text: &str, font: egui::FontId, ink: Color32, width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, ink));
    job.wrap = egui::text::TextWrapping { max_width: width, max_rows: rows, break_anywhere: rows == 1, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// white | near-black text on an event colour, whichever reads better (gcal: white on its saturated palette)
pub fn on_color(c: Color32) -> Color32 {
    let lin = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    let l = 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
    if l > 0.42 { Color32::from_rgb(0x1d, 0x1b, 0x20) } else { Color32::WHITE }
}
