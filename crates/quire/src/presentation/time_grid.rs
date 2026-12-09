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
const GUTTER: f32 = 54.0;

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
    for h in first..=last {
        let y = y_of(h * 60);
        p.line_segment([Pos2::new(rect.left() + GUTTER, y), Pos2::new(rect.right(), y)], Stroke::new(1.0, th.border.gamma_multiply(0.45)));
        if h < last {
            p.text(Pos2::new(rect.left() + GUTTER - 8.0, y), Align2::RIGHT_TOP, format!("{h:02}"), Weight::Medium.font(14.0), th.muted);
        }
    }
    for c in 1..cols {
        let x = rect.left() + GUTTER + c as f32 * col_w;
        p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(1.0, th.border.gamma_multiply(0.6)));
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
            let x0 = rect.left() + GUTTER + c as f32 * col_w + 2.0 + lane as f32 * (col_w - 4.0) / n;
            let top = y_of(item.time.start);
            let bottom = y_of(item.time.end.max(item.time.start + 15)).max(top + 18.0);
            let block = Rect::from_min_max(Pos2::new(x0, top + 1.0), Pos2::new(x0 + (col_w - 4.0) / n - 2.0, bottom - 1.0));
            let color = f::hex_color(&item.color).unwrap_or(th.accent);
            // surface first => grid lines no show through the tint
            p.rect_filled(block, CornerRadius::same(8), th.surface);
            p.rect_filled(block, CornerRadius::same(8), color.gamma_multiply(if th.dark { 0.35 } else { 0.22 }));
            p.rect_filled(Rect::from_min_size(block.min, Vec2::new(4.0, block.height())), CornerRadius::same(2), color);
            let inner = block.shrink2(Vec2::new(8.0, 3.0));
            let title = if item.room.is_empty() { item.title.clone() } else { format!("{} · {}", item.title, item.room) };
            // time line under the title only when there is room for both; title gets the rest (wraps, clipped)
            let with_time = block.height() > 56.0;
            let title_box = if with_time { Rect::from_min_max(inner.min, Pos2::new(inner.right(), inner.bottom() - 18.0)) } else { inner };
            let g = ui.painter().layout(title, Weight::SemiBold.font(15.0), th.text, inner.width().max(10.0));
            p.with_clip_rect(title_box).galley(inner.min, g, th.text);
            if with_time {
                p.with_clip_rect(inner).text(Pos2::new(inner.left(), inner.bottom()), Align2::LEFT_BOTTOM,
                    format!("{}–{}", fmt_min(item.time.start), fmt_min(item.time.end)), Weight::Medium.font(13.0), th.muted);
            }
            if response.clicked() && pointer.is_some_and(|at| block.contains(at)) {
                hit = Some(Hit::Block(idx));
            }
            if response.hovered() && ui.ctx().pointer_hover_pos().is_some_and(|at| block.contains(at)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
    }
    if let Some((c, minute)) = now {
        if minute >= first * 60 && minute <= last * 60 && c < cols {
            let y = y_of(minute);
            let x0 = rect.left() + GUTTER + c as f32 * col_w;
            p.line_segment([Pos2::new(x0, y), Pos2::new(x0 + col_w, y)], Stroke::new(2.0, th.danger));
            p.circle_filled(Pos2::new(x0, y), 4.0, th.danger);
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
    let _ = Color32::TRANSPARENT;
    hit
}
