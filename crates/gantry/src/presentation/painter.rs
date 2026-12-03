//! scene shapes -> egui painter (screen) ; text measured with egui's manrope

use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Painter, Pos2, Rect, Vec2};
use quezka_kit::fonts::Weight;

use super::shapes::{Align, Font, Measure, Rgba, Shape, P, R};

pub fn color(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn font_id(f: Font, scale: f32) -> FontId {
    FontId::new(f.px * scale, if f.bold { Weight::Bold.family() } else { Weight::Regular.family() })
}

fn job(text: &str, f: Font, scale: f32, ink: Color32, underline: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: font_id(f, scale), color: ink, italics: f.italic,
                                       underline: if underline { egui::Stroke::new((1.0 * scale).max(0.6), ink) } else { egui::Stroke::NONE },
                                       ..Default::default() });
    job
}

/// egui fonts (scene units = px @ zoom 1)
pub struct EguiMeasure<'a>(pub &'a egui::Context);

impl Measure for EguiMeasure<'_> {
    fn width(&self, f: Font, text: &str) -> f32 {
        self.0.fonts_mut(|fonts| fonts.layout_job(job(text, f, 1.0, Color32::WHITE, false)).size().x)
    }
    fn height(&self, f: Font) -> f32 {
        self.0.fonts_mut(|fonts| fonts.row_height(&font_id(f, 1.0))).round()
    }
}

/// scene -> screen: `origin` = screen pos of scene (0,0)
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub origin: Pos2,
    pub zoom: f32,
}

impl View {
    pub fn to_screen(&self, q: P) -> Pos2 {
        self.origin + Vec2::new(q.x, q.y) * self.zoom
    }
    pub fn to_scene(&self, s: Pos2) -> P {
        let v = (s - self.origin) / self.zoom;
        P { x: v.x, y: v.y }
    }
    pub fn rect(&self, r: R) -> Rect {
        Rect::from_min_size(self.to_screen(P { x: r.x, y: r.y }), Vec2::new(r.w, r.h) * self.zoom)
    }
}

fn stroke(s: &super::shapes::Stroke, zoom: f32) -> egui::Stroke {
    egui::Stroke::new(s.width * zoom, color(s.color))
}

fn polyline(painter: &Painter, pts: Vec<Pos2>, s: &super::shapes::Stroke, zoom: f32) {
    let st = stroke(s, zoom);
    if s.dashed {
        // qt dash [5, 4] in pen widths
        painter.extend(egui::Shape::dashed_line(&pts, st, 5.0 * s.width * zoom, 4.0 * s.width * zoom));
    } else {
        painter.add(egui::Shape::line(pts, st));
    }
}

pub fn paint(painter: &Painter, view: &View, shapes: &[Shape]) {
    let z = view.zoom;
    for shape in shapes {
        match shape {
            Shape::Rect { rect, radius, fill, stroke: st } => {
                let r = view.rect(*rect);
                let round = CornerRadius::same((radius * z).round().min(255.0) as u8);
                if let Some(f) = fill {
                    painter.rect_filled(r, round, color(*f));
                }
                if let Some(s) = st {
                    painter.rect_stroke(r, round, stroke(s, z), StrokeKind::Middle);
                }
            }
            Shape::Poly { points, fill, stroke: st } => {
                let pts: Vec<Pos2> = points.iter().map(|q| view.to_screen(*q)).collect();
                painter.add(egui::Shape::convex_polygon(pts, fill.map(color).unwrap_or(Color32::TRANSPARENT),
                                                        st.map(|s| stroke(&s, z)).unwrap_or(egui::Stroke::NONE)));
            }
            Shape::Lines { points, stroke: s } => polyline(painter, points.iter().map(|q| view.to_screen(*q)).collect(), s, z),
            Shape::Circle { c, r, fill, stroke: st } => {
                painter.circle(view.to_screen(*c), r * z, fill.map(color).unwrap_or(Color32::TRANSPARENT),
                               st.map(|s| stroke(&s, z)).unwrap_or(egui::Stroke::NONE));
            }
            Shape::Text { rect, text, font, color: c, align, underline } => {
                if text.is_empty() {
                    continue;
                }
                let ink = color(*c);
                let galley = painter.layout_job(job(text, *font, z, ink, *underline));
                let r = view.rect(*rect);
                let size = galley.size();
                let x = match align {
                    Align::Left => r.left(),
                    Align::Center => r.center().x - size.x / 2.0,
                    Align::Right => r.right() - size.x,
                };
                painter.galley(Pos2::new(x, r.center().y - size.y / 2.0), galley, ink);
            }
        }
    }
}
