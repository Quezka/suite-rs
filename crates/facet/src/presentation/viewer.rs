//! viewer page: toolbar, 3d view, inspector (details, mesh check, measure, section, look) (= python `views/viewer.py` + `viewport.py` input/overlay)

use std::sync::{Arc, Mutex};

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::camera::{nice_step, Camera};
use super::i18n::{plural, t, tf};
use super::measures::Measures;
use super::render::{self, Frame, LineVertex, Shared, Uniforms};
use crate::application::models::ModelService;
use crate::application::records::{AnalysisRecord, MeasureKind, MeasurementRecord, ModelRecord, Point, ShadingRecord, SnapKind, ValueKind};
use crate::application::units::{MATERIALS, UNITS};

pub const SWATCHES: [(&str, &str); 7] = [("Clay", "#b9bdc9"), ("Indigo", "#7f80e8"), ("Amber", "#f5a524"), ("Mint", "#4cc79a"), ("Rose", "#e5738b"),
                                          ("Steel", "#9db1c8"), ("White", "#f2f2f2")];

fn hex(s: &str) -> Color32 {
    quezka_kit::forms::hex_color(s).unwrap_or(Color32::GRAY)
}

fn rgb(c: Color32) -> [f32; 4] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, c.a() as f32 / 255.0]
}

pub struct Viewer {
    pub record: Option<ModelRecord>,
    pub analysis: Option<AnalysisRecord>,
    pub shading: Option<ShadingRecord>,
    pub camera: Camera,
    /// 0 solid, 1 edges, 2 wire
    pub mode: u8,
    pub smooth: bool,
    pub use_colors: bool,
    pub base: usize,
    pub grid: bool,
    pub dimensions: bool,
    pub section_on: bool,
    pub section_axis: usize,
    pub section_t: f32,
    pub section_flip: bool,
    pub tool: Option<MeasureKind>,
    pub snapping: bool,
    pending: Vec<Point>,
    pub measured: Vec<MeasurementRecord>,
    pub chosen: Option<usize>,
    hover: Option<(Point, SnapKind)>,
    pub material: usize,
    pub status: String,
    shared: Shared,
    version: u64,
    uploaded: (u64, bool, bool, bool),
    view_rect: Rect,
    pub loading: Option<String>,
    /// inspector tab: 0 details, 1 measure, 2 section, 3 look <- tools were below fold @ 768 high
    pub tab: usize,
}

impl Default for Viewer {
    fn default() -> Self {
        Viewer { record: None, analysis: None, shading: None, camera: Camera::default(), mode: 0, smooth: true, use_colors: true, base: 0, grid: true,
                 dimensions: false, section_on: false, section_axis: 2, section_t: 0.5, section_flip: false, tool: None, snapping: true, pending: vec![],
                 measured: vec![], chosen: None, hover: None, material: 0, status: String::new(), shared: Arc::new(Mutex::new(Frame::default())),
                 version: 0, uploaded: (u64::MAX, false, false, false), view_rect: Rect::NOTHING, loading: None, tab: 0 }
    }
}

impl Viewer {
    pub fn shared(&self) -> Shared {
        self.shared.clone()
    }

    pub fn show_model(&mut self, record: ModelRecord) {
        self.camera = Camera { orthographic: self.camera.orthographic, ..Camera::default() };
        self.camera.frame(record.bounds_min, record.bounds_max);
        self.camera.look_from("iso");
        self.record = Some(record);
        self.analysis = None;
        self.shading = None;
        self.measured.clear();
        self.pending.clear();
        self.chosen = None;
        self.tool = None;
        self.hover = None;
        self.loading = None;
        self.version += 1;
    }

    pub fn set_shading(&mut self, s: ShadingRecord) {
        if self.record.as_ref().is_some_and(|r| r.token == s.token) {
            self.shading = Some(s);
            self.version += 1;
        }
    }

    pub fn set_analysis(&mut self, a: AnalysisRecord) {
        if self.record.as_ref().is_some_and(|r| r.token == a.token) {
            self.analysis = Some(a);
        }
    }

    fn section_plane(&self) -> Option<[f64; 4]> {
        let r = self.record.as_ref().filter(|_| self.section_on)?;
        let axis = self.section_axis;
        let (lo, hi) = (r.bounds_min[axis], r.bounds_max[axis]);
        let mut n = [0.0; 4];
        n[axis] = if self.section_flip { -1.0 } else { 1.0 };
        let offset = lo + self.section_t as f64 * (hi - lo);
        n[3] = if self.section_flip { -offset } else { offset };
        Some(n)
    }

    pub fn fit(&mut self) {
        if let Some(r) = &self.record {
            self.camera.frame(r.bounds_min, r.bounds_max);
        }
    }

    pub fn cancel(&mut self) {
        if !self.pending.is_empty() {
            self.pending.clear();
        } else {
            self.tool = None;
        }
    }

    fn hint(&self) -> String {
        let Some(tool) = self.tool else { return String::new() };
        let steps: &[&str] = match tool {
            MeasureKind::Distance => &["Click the first point", "Click the second point"],
            MeasureKind::Angle => &["Click a point on the first side", "Click the corner of the angle", "Click a point on the second side"],
            MeasureKind::Circle => &["Click a point on the hole or curve", "Click a second point on it", "Click a third point on it"],
        };
        t(steps[self.pending.len().min(steps.len() - 1)])
    }

    /// snap radius ~12 px in model units
    fn snap_at(&self, models: &ModelService, at: Pos2) -> Option<(Point, SnapKind)> {
        let r = self.view_rect;
        let (w, h) = (r.width() as f64, r.height() as f64);
        let (x, y) = ((at.x - r.left()) as f64, (at.y - r.top()) as f64);
        let (origin, dir) = self.camera.ray(x, y, w, h);
        let (tri, t) = models.pick(origin, dir, self.section_plane())?;
        let approx = if self.camera.orthographic {
            self.camera.visible_height() / h.max(1.0)
        } else {
            2.0 * t.max(1e-9) * (super::camera::FOV / 2.0).to_radians().tan() / h.max(1.0)
        };
        let s = models.snap(tri, origin, dir, approx * 12.0, self.snapping, self.snapping).ok()?;
        Some((s.point, s.kind))
    }

    /// 3d view + overlay ; returns true when a measurement was completed
    pub fn view(&mut self, ui: &mut Ui, th: &Tokens, models: &ModelService, m: &Measures) {
        let size = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        self.view_rect = rect;
        let Some(record) = self.record.clone() else {
            ui.painter().rect_filled(rect, 16.0, th.surface);
            return;
        };
        self.camera.aspect = (rect.width() / rect.height().max(1.0)) as f64;
        // ---- input ----
        if response.dragged() {
            let d = response.drag_delta();
            let pan = ui.input(|i| i.pointer.secondary_down() || i.pointer.middle_down() || i.modifiers.shift);
            if pan {
                self.camera.pan(d.x as f64, d.y as f64, rect.height() as f64);
            } else {
                self.camera.orbit(d.x as f64, d.y as f64);
            }
        }
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y + (i.zoom_delta() - 1.0) * 120.0);
            if scroll != 0.0 {
                if let Some(at) = ui.input(|i| i.pointer.hover_pos()) {
                    let before = self.plane_point(at);
                    self.camera.zoom(1.18f64.powf(scroll as f64 / 120.0));
                    let after = self.plane_point(at);
                    for k in 0..3 {
                        self.camera.centre[k] += before[k] - after[k];
                    }
                }
            }
        }
        if self.tool.is_some() {
            self.hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p)).and_then(|p| self.snap_at(models, p));
            if response.clicked() {
                if let Some((point, _)) = response.interact_pointer_pos().and_then(|p| self.snap_at(models, p)) {
                    self.pending.push(point);
                    let tool = self.tool.unwrap();
                    if self.pending.len() == tool.points() {
                        let points = std::mem::take(&mut self.pending);
                        self.hover = None;
                        match models.measure(tool, &points) {
                            Ok(rec) => {
                                self.measured.push(rec);
                                self.chosen = Some(self.measured.len() - 1);
                                self.status.clear();
                            }
                            Err(e) => self.status = t(e.message()),
                        }
                    }
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if response.double_clicked() {
            if let Some((point, _)) = response.interact_pointer_pos().and_then(|p| self.snap_at(models, p)) {
                self.camera.centre = point;
            }
        }
        // ---- gpu frame ----
        let ppp = ui.ctx().pixels_per_point();
        let px = [(rect.width() * ppp).round() as u32, (rect.height() * ppp).round() as u32];
        let bg = if th.high_contrast { th.surface } else if th.dark { hex("#101114") } else { hex("#e7e9ef") };
        let edge = if th.dark { hex("#e8e9ee") } else { hex("#1b1d24") };
        let plane = self.section_plane();
        let has_colors = record.colors.is_some() && self.use_colors;
        let normals = self.shading.as_ref().and_then(|s| s.normals.clone()).filter(|_| self.smooth);
        let codes = self.shading.as_ref().and_then(|s| s.edge_codes.clone());
        let key = (self.version, has_colors, normals.is_some(), codes.is_some());
        let mut frame = self.shared.lock().unwrap();
        if self.uploaded != key {
            frame.corners = Arc::new(render::corners(&record.positions, record.colors.as_deref().map(|v| v.as_slice()),
                                                     normals.as_deref().map(|v| v.as_slice()), codes.as_deref().map(|v| v.as_slice())));
            frame.version = frame.version.wrapping_add(1);
            self.uploaded = key;
        }
        let mvp = self.camera.mvp();
        frame.uniforms = Uniforms {
            mvp: mvp.to_f32(), view: self.camera.view_matrix().to_f32(), base: rgb(hex(SWATCHES[self.base].1)), edge: rgb(edge), back: [0.96, 0.62, 0.15, 1.0],
            section: plane.map(|p| p.map(|x| x as f32)).unwrap_or([0.0, 0.0, 1.0, 0.0]),
            flags: [plane.is_some() as u8 as f32, has_colors as u8 as f32, normals.is_some() as u8 as f32, self.camera.orthographic as u8 as f32],
            mode: [self.mode as f32, if self.mode == 2 || codes.is_none() { 1.0 } else { 0.0 }, 1.6 * ppp, 0.0],
        };
        frame.background = rgb(bg);
        frame.size = px;
        let mut grid_step = 0.0;
        frame.lines = if self.grid {
            let (lo, hi) = (record.bounds_min, record.bounds_max);
            let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9) * 1.6;
            let step = nice_step(extent);
            grid_step = step;
            let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
            let half = (extent / 2.0 / step).ceil() * step;
            let (x0, y0) = ((cx / step).round_ties_even() * step, (cy / step).round_ties_even() * step);
            let z = lo[2] as f32;
            // dark: 46 alpha ~ invisible on #101114
            let alpha = if th.dark { 90.0 } else { 46.0 } / 255.0;
            let c = rgb(th.text.gamma_multiply(alpha));
            let colour = [c[0], c[1], c[2], alpha];
            let n = (half / step) as i64;
            let mut v = vec![];
            for i in -n..=n {
                let x = (x0 + i as f64 * step) as f32;
                let y = (y0 + i as f64 * step) as f32;
                let (ya, yb) = ((y0 - half) as f32, (y0 + half) as f32);
                let (xa, xb) = ((x0 - half) as f32, (x0 + half) as f32);
                v.extend([LineVertex { pos: [x, ya, z], color: colour }, LineVertex { pos: [x, yb, z], color: colour },
                          LineVertex { pos: [xa, y, z], color: colour }, LineVertex { pos: [xb, y, z], color: colour }]);
            }
            v
        } else {
            vec![]
        };
        (frame.overlay_tris, frame.overlay_lines) = match plane {
            None => (vec![], vec![]),
            Some(_) => {
                let axis = self.section_axis;
                let (lo, hi) = (record.bounds_min, record.bounds_max);
                let value = lo[axis] + self.section_t as f64 * (hi[axis] - lo[axis]);
                let pad = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max) * 0.06;
                let others: Vec<usize> = (0..3).filter(|a| *a != axis).collect();
                let corners: Vec<[f32; 3]> = [(0, 0), (1, 0), (1, 1), (0, 1)].iter().map(|(u, v)| {
                    let mut q = [0.0f64; 3];
                    q[axis] = value;
                    q[others[0]] = if *u == 0 { lo[others[0]] - pad } else { hi[others[0]] + pad };
                    q[others[1]] = if *v == 0 { lo[others[1]] - pad } else { hi[others[1]] + pad };
                    q.map(|x| x as f32)
                }).collect();
                let a = rgb(th.accent);
                let soft = [a[0], a[1], a[2], 34.0 / 255.0];
                let strong = [a[0], a[1], a[2], 200.0 / 255.0];
                let tris = [0, 1, 2, 0, 2, 3].iter().map(|&i| LineVertex { pos: corners[i], color: soft }).collect();
                let lines = [0, 1, 1, 2, 2, 3, 3, 0].iter().map(|&i| LineVertex { pos: corners[i], color: strong }).collect();
                (tris, lines)
            }
        };
        drop(frame);
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(rect, render::Callback(self.shared.clone())));
        // ---- overlay ----
        self.overlay(ui, th, rect, &record, m, grid_step);
    }

    /// where a pixel lands on the plane through the view centre facing the camera
    fn plane_point(&self, at: Pos2) -> Point {
        let r = self.view_rect;
        let (o, d) = self.camera.ray((at.x - r.left()) as f64, (at.y - r.top()) as f64, r.width() as f64, r.height() as f64);
        let e = self.camera.eye();
        let c = self.camera.centre;
        let n = super::camera::norm([c[0] - e[0], c[1] - e[1], c[2] - e[2]]);
        let denom = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
        if denom.abs() < 1e-9 {
            return c;
        }
        let t = ((c[0] - o[0]) * n[0] + (c[1] - o[1]) * n[1] + (c[2] - o[2]) * n[2]) / denom;
        [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t]
    }

    fn screen(&self, p: Point) -> Option<Pos2> {
        let r = self.view_rect;
        let (x, y, z) = self.camera.project(p, r.width() as f64, r.height() as f64)?;
        (0.0..=1.0).contains(&z).then(|| Pos2::new(r.left() + x as f32, r.top() + y as f32))
    }

    fn label(&self, painter: &egui::Painter, th: &Tokens, at: Pos2, text: &str, accent: bool) {
        let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::new(14.0, Weight::Bold.family()), if accent { th.accent } else { th.text });
        let size = galley.size() + Vec2::new(16.0, 8.0);
        let r = self.view_rect;
        let x = (at.x - size.x / 2.0).clamp(r.left() + 4.0, r.right() - size.x - 4.0);
        let y = (at.y - size.y / 2.0).clamp(r.top() + 4.0, r.bottom() - size.y - 4.0);
        let rect = Rect::from_min_size(Pos2::new(x, y), size);
        painter.rect_filled(rect, 7.0, th.surface);
        painter.rect_stroke(rect, 7.0, Stroke::new(1.5, if accent { th.accent } else { th.text }), egui::StrokeKind::Middle);
        painter.galley(rect.min + Vec2::new(8.0, 4.0), galley, th.text);
    }

    fn dot(&self, painter: &egui::Painter, th: &Tokens, at: Pos2, text: &str) {
        painter.circle(at, 6.0, th.accent, Stroke::new(2.0, th.surface));
        if !text.is_empty() {
            painter.text(at + Vec2::new(9.0, -9.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::new(13.0, Weight::Bold.family()), th.accent);
        }
    }

    fn overlay(&self, ui: &Ui, th: &Tokens, rect: Rect, record: &ModelRecord, m: &Measures, grid_step: f64) {
        let painter = ui.painter_at(rect);
        if self.dimensions {
            let (lo, hi) = (record.bounds_min, record.bounds_max);
            let corners: Vec<Point> = [lo[2], hi[2]].iter().flat_map(|&z| [lo[1], hi[1]].map(|y| [lo[0], hi[0]].map(|x| [x, y, z]))).flatten().collect();
            let screen: Vec<Option<Pos2>> = corners.iter().map(|p| self.screen(*p)).collect();
            let stroke = Stroke::new(1.2, th.text);
            for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                if let (Some(p), Some(q)) = (screen[a], screen[b]) {
                    painter.extend(egui::Shape::dashed_line(&[p, q], stroke, 6.0, 4.0));
                }
            }
            for ((a, b), axis) in [((0, 1), 0), ((0, 2), 1), ((0, 4), 2)] {
                if let (Some(p), Some(q)) = (screen[a], screen[b]) {
                    self.label(&painter, th, p + (q - p) / 2.0, &format!("{} {}", ["X", "Y", "Z"][axis], m.length(hi[axis] - lo[axis])), false);
                }
            }
        }
        let accent = Stroke::new(2.2, th.accent);
        for (i, rec) in self.measured.iter().enumerate() {
            let text = headline(rec, m);
            let points: Vec<Option<Pos2>> = rec.points.iter().map(|p| self.screen(*p)).collect();
            if rec.kind == MeasureKind::Circle {
                if let Some(centre) = rec.centre {
                    let [a, b, c] = [rec.points[0], rec.points[1], rec.points[2]];
                    let sub = |p: Point, q: Point| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
                    let radius = { let d = sub(a, centre); (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() };
                    let u = super::camera::norm(sub(a, centre));
                    let ab = sub(b, a);
                    let ac = sub(c, a);
                    let n = super::camera::norm([ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2], ab[0] * ac[1] - ab[1] * ac[0]]);
                    let v = [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]];
                    let ring: Vec<Pos2> = (0..=96).filter_map(|k| {
                        let a = 2.0 * std::f64::consts::PI * k as f64 / 96.0;
                        let p = [0, 1, 2].map(|j| centre[j] + (u[j] * a.cos() + v[j] * a.sin()) * radius);
                        self.screen(p)
                    }).collect();
                    painter.add(egui::Shape::line(ring, accent));
                    if let Some(mid) = self.screen(centre) {
                        painter.line_segment([mid - Vec2::new(6.0, 0.0), mid + Vec2::new(6.0, 0.0)], accent);
                        painter.line_segment([mid - Vec2::new(0.0, 6.0), mid + Vec2::new(0.0, 6.0)], accent);
                        self.label(&painter, th, mid + Vec2::new(0.0, -26.0), &text, true);
                    }
                }
            } else if points.iter().all(|p| p.is_some()) {
                let pts: Vec<Pos2> = points.iter().flatten().copied().collect();
                painter.add(egui::Shape::line(pts.clone(), accent));
                let anchor = if rec.kind == MeasureKind::Distance { pts[0] + (pts[1] - pts[0]) / 2.0 } else { pts[1] };
                self.label(&painter, th, anchor + Vec2::new(0.0, -22.0), &text, true);
            }
            for p in points.iter().flatten() {
                self.dot(&painter, th, *p, "");
            }
            let _ = i;
        }
        for (i, p) in self.pending.iter().enumerate() {
            if let Some(at) = self.screen(*p) {
                self.dot(&painter, th, at, &(i + 1).to_string());
            }
        }
        if let (Some(_), Some((p, kind))) = (self.tool, self.hover) {
            if let Some(at) = self.screen(p) {
                let s = Stroke::new(2.5, th.accent);
                match kind {
                    SnapKind::Corner => {
                        painter.rect_stroke(Rect::from_center_size(at, Vec2::splat(14.0)), 0.0, s, egui::StrokeKind::Middle);
                    }
                    SnapKind::Edge => {
                        painter.circle_stroke(at, 7.0, s);
                    }
                    SnapKind::Surface => {
                        painter.line_segment([at - Vec2::new(6.0, 0.0), at + Vec2::new(6.0, 0.0)], s);
                        painter.line_segment([at - Vec2::new(0.0, 6.0), at + Vec2::new(0.0, 6.0)], s);
                    }
                }
            }
        }
        // axis gizmo
        let view = self.camera.view_matrix();
        let origin = Pos2::new(rect.left() + 46.0, rect.bottom() - 46.0);
        let mut axes: Vec<(f64, &str, [f64; 4], Color32)> = [("X", [1.0, 0.0, 0.0], "#e5484d"), ("Y", [0.0, 1.0, 0.0], "#30a46c"), ("Z", [0.0, 0.0, 1.0], "#3e63dd")]
            .iter().map(|(n, v, c)| {
                let m = view.apply([v[0], v[1], v[2], 0.0]);
                (m[2], *n, m, hex(c))
            }).collect();
        axes.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, name, m, colour) in axes {
            let dir = Vec2::new(m[0] as f32, -m[1] as f32);
            let tip = origin + dir * 30.0;
            painter.line_segment([origin, tip], Stroke::new(3.0, colour));
            painter.text(tip + dir * 9.0, egui::Align2::CENTER_CENTER, name, egui::FontId::new(15.0, Weight::Bold.family()), colour);
        }
        if grid_step > 0.0 {
            // pill under words <- read over model
            let words = painter.layout_no_wrap(tf("Grid: {step}", &[("step", &m.length(grid_step))]), egui::FontId::new(15.0, Weight::Medium.family()), th.text);
            let pill = Rect::from_min_size(rect.right_bottom() - Vec2::new(14.0, 12.0) - words.size() - Vec2::new(20.0, 8.0), words.size() + Vec2::new(20.0, 8.0));
            painter.rect_filled(pill, 14.0, th.surface);
            painter.galley(pill.min + Vec2::new(10.0, 4.0), words, th.text);
        }
    }

    // ---- inspector ----

    pub fn inspector(&mut self, ui: &mut Ui, th: &Tokens, models: &ModelService, m: &mut Measures) {
        let Some(record) = self.record.clone() else {
            ui.label(w::text(t("No model open."), 15.0, th.muted, Weight::Regular));
            return;
        };
        if self.tool.is_some() {
            self.tab = 1;
        }
        let names = [t("Details"), t("Measure"), t("Section"), t("Look")];
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        ui.allocate_ui(Vec2::new(ui.available_width(), 48.0), |ui| {
            if let Some(i) = w::segmented(ui, th, &refs, self.tab) {
                self.tab = i;
                if i != 1 {
                    self.tool = None;
                    self.pending.clear();
                }
            }
        });
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            match self.tab {
                1 => self.measure_tab(ui, th, m),
                2 => self.section_tab(ui, th, &record, m),
                3 => self.look_tab(ui, th, &record),
                _ => self.details_tab(ui, th, &record, models, m),
            }
        }));
    }

    fn details_tab(&mut self, ui: &mut Ui, th: &Tokens, record: &ModelRecord, models: &ModelService, m: &mut Measures) {
        {
            ui.horizontal(|ui| {
                heading(ui, th, &t("Details"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if f::inline_button(ui, th, &t("Copy"), Kind::Tonal) {
                        ui.ctx().copy_text(self.details_text(record, m, models));
                    }
                });
            });
            caption(ui, th, &t("The model's units"));
            ui.allocate_ui(Vec2::new(ui.available_width(), 48.0), |ui| {
                let chosen = UNITS.iter().position(|u| *u == m.unit).unwrap_or(0);
                if let Some(i) = w::segmented(ui, th, &UNITS, chosen) {
                    m.set_unit(UNITS[i]);
                }
            });
            let size = record.size();
            let rows: Vec<(String, String)> = vec![
                (t("Width (X)"), m.length(size[0])), (t("Depth (Y)"), m.length(size[1])), (t("Height (Z)"), m.length(size[2])),
                (t("Volume"), self.analysis.as_ref().map(|a| m.volume(a.volume.abs())).unwrap_or("…".into())),
                (t("Surface area"), self.analysis.as_ref().map(|a| m.area(a.area)).unwrap_or("…".into())),
                (t("Weight"), self.analysis.as_ref().map(|a| m.weight(models.weight(a.volume, &m.unit, MATERIALS[self.material].0))).unwrap_or("…".into())),
                (t("Centre of mass"), self.analysis.as_ref().map(|a| m.point(a.centroid)).unwrap_or("…".into())),
                (t("Triangles"), m.count(record.triangles)), (t("File"), format!("{} · {}", record.format, m.bytes(record.file_size))),
            ];
            egui::Grid::new("facts").num_columns(2).spacing([14.0, 6.0]).min_col_width(120.0).show(ui, |ui| {
                for (k, v) in rows {
                    ui.add(egui::Label::new(w::text(k, 15.0, th.muted, Weight::Regular)).wrap());
                    // wrap <- long volume "mm³ (cm³)" ran past the panel edge
                    ui.add(egui::Label::new(w::text(v, 16.0, th.text, Weight::SemiBold)).wrap());
                    ui.end_row();
                }
            });
            caption(ui, th, &t("Material"));
            let label = |i: usize| format!("{} · {} g/cm³", MATERIALS[i].0, MATERIALS[i].1);
            f::select(ui, th, "material", &(label(self.material)), -8.0, |ui| {
                for i in 0..MATERIALS.len() {
                    if f::select_item(ui, th, &(label(i)), self.material == i) { self.material = i; }
                }
            });
            ui.label(w::text(t("The weight is for a solid part; a printed one with infill weighs less."), 15.0, th.muted, Weight::Regular));
            ui.add_space(8.0);
            // mesh check
            heading(ui, th, &t("Mesh check"));
            match &self.analysis {
                None => {
                    ui.label(w::text(t("Checking the mesh…"), 15.0, th.muted, Weight::Regular));
                }
                Some(a) if !a.checked => {
                    ui.label(w::text(t("This model is too big to check its mesh."), 15.0, th.muted, Weight::Regular));
                }
                Some(a) => {
                    let good = |ui: &mut Ui, text: String| ui.label(w::text(format!("✔ {text}"), 15.0, th.success, Weight::Medium));
                    let bad = |ui: &mut Ui, text: String| ui.label(w::text(format!("⚠ {text}"), 15.0, th.danger, Weight::Medium));
                    if a.watertight {
                        good(ui, t("Watertight: a closed solid, ready to print."));
                    } else {
                        if a.open_edges > 0 {
                            bad(ui, tf("{edges} open edges: the surface has holes or gaps.", &[("edges", &m.count(a.open_edges))]));
                        }
                        if a.non_manifold_edges > 0 {
                            bad(ui, tf("{edges} edges shared by more than two faces.", &[("edges", &m.count(a.non_manifold_edges))]));
                        }
                    }
                    if a.inside_out {
                        bad(ui, t("The faces point inwards (inside out)."));
                    }
                    if a.degenerate > 0 {
                        bad(ui, tf("{n} triangles with no area.", &[("n", &m.count(a.degenerate))]));
                    }
                    ui.label(w::text(format!("{} · {}", plural(a.shells, "separate part", None), tf("{n} vertices", &[("n", &m.count(a.vertices))])),
                                     15.0, th.text, Weight::Regular));
                }
            }
        }
    }

    fn measure_tab(&mut self, ui: &mut Ui, th: &Tokens, m: &mut Measures) {
        {
            heading(ui, th, &t("Measure"));
            ui.allocate_ui(Vec2::new(ui.available_width(), 48.0), |ui| {
                let names = [t("Off"), t("Distance"), t("Angle"), t("Hole")];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                let tools = [None, Some(MeasureKind::Distance), Some(MeasureKind::Angle), Some(MeasureKind::Circle)];
                let chosen = tools.iter().position(|x| *x == self.tool).unwrap_or(0);
                if let Some(i) = w::segmented(ui, th, &refs, chosen) {
                    self.tool = tools[i];
                    self.pending.clear();
                }
            });
            if w::switch_row(ui, th, &t("Snap to corners and edges"), self.snapping) {
                self.snapping = !self.snapping;
            }
            let hint = if self.tool.is_some() { self.hint() } else { t("Pick a tool, then click points on the model. Angle: the corner is the second point. Hole: three points around it.") };
            ui.label(w::text(hint, 15.0, th.muted, Weight::Regular));
            for (i, rec) in self.measured.iter().enumerate() {
                let head = format!("{}. {}  {}", i + 1, t(rec.values[0].label), value_text(&rec.values[0], m));
                let rest: Vec<String> = rec.values[1..].iter().map(|v| format!("{} {}", t(v.label), value_text(v, m))).collect();
                if w::list_row_marked(ui, th, "target", &head, &rest.join("  ·  "), false, self.chosen == Some(i)) {
                    self.chosen = Some(i);
                }
            }
            if !self.measured.is_empty() {
                ui.horizontal(|ui| {
                    if let Some(i) = self.chosen.filter(|i| *i < self.measured.len()) {
                        if f::inline_button(ui, th, &t("Copy"), Kind::Text) {
                            let rec = &self.measured[i];
                            let text = rec.values.iter().map(|v| format!("{} {}", t(v.label), value_text(v, m))).collect::<Vec<_>>().join("  ");
                            ui.ctx().copy_text(text);
                        }
                        if f::inline_button(ui, th, &t("Remove"), Kind::Text) {
                            self.measured.remove(i);
                            self.chosen = None;
                        }
                    }
                    if f::inline_button(ui, th, &t("Clear"), Kind::Text) {
                        self.measured.clear();
                        self.chosen = None;
                    }
                });
            }
            if !self.status.is_empty() {
                ui.label(w::text(&self.status, 15.0, th.danger, Weight::Medium));
            }
        }
    }

    fn section_tab(&mut self, ui: &mut Ui, th: &Tokens, record: &ModelRecord, m: &mut Measures) {
        {
            heading(ui, th, &t("Section"));
            if w::switch_row(ui, th, &t("Cut the model with a plane"), self.section_on) {
                self.section_on = !self.section_on;
            }
            ui.add_enabled_ui(self.section_on, |ui| {
                ui.allocate_ui(Vec2::new(ui.available_width(), 48.0), |ui| {
                    if let Some(i) = w::segmented(ui, th, &["X", "Y", "Z"], self.section_axis) {
                        self.section_axis = i;
                    }
                });
                // wide slider, big handle <- stock egui slider tiny
                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = ui.available_width();
                    ui.spacing_mut().interact_size.y = 32.0;
                    ui.add(egui::Slider::new(&mut self.section_t, 0.0..=1.0).show_value(false).handle_shape(egui::style::HandleShape::Circle));
                });
                if w::switch_row(ui, th, &t("Keep the other side"), self.section_flip) {
                    self.section_flip = !self.section_flip;
                }
                if self.section_on {
                    let a = self.section_axis;
                    let v = record.bounds_min[a] + self.section_t as f64 * (record.bounds_max[a] - record.bounds_min[a]);
                    ui.label(w::text(format!("{} = {}", ["X", "Y", "Z"][a], m.length(v)), 16.0, th.text, Weight::Medium));
                }
            });
        }
    }

    fn look_tab(&mut self, ui: &mut Ui, th: &Tokens, record: &ModelRecord) {
        {
            heading(ui, th, &t("Look"));
            ui.horizontal_wrapped(|ui| {
                for (i, (name, c)) in SWATCHES.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(w::TOUCH), Sense::click());
                    ui.painter().circle_filled(rect.center(), 15.0, hex(c));
                    if self.base == i {
                        ui.painter().circle_stroke(rect.center(), 18.0, Stroke::new(3.0, th.accent));
                    }
                    if resp.on_hover_text(t(name)).clicked() {
                        self.base = i;
                        self.use_colors = false;
                    }
                }
            });
            ui.add_enabled_ui(self.shading.as_ref().is_some_and(|s| s.normals.is_some()), |ui| {
                if w::switch_row(ui, th, &t("Smooth shading"), self.smooth) {
                    self.smooth = !self.smooth;
                }
            });
            if record.colors.is_some() && w::switch_row(ui, th, &t("Use the colours stored in the file"), self.use_colors) {
                self.use_colors = !self.use_colors;
            }
        }
    }

    fn details_text(&self, r: &ModelRecord, m: &Measures, models: &ModelService) -> String {
        let s = r.size();
        let mut lines = vec![r.name.clone(), format!("{}: {}", t("Width (X)"), m.length(s[0])), format!("{}: {}", t("Depth (Y)"), m.length(s[1])),
                             format!("{}: {}", t("Height (Z)"), m.length(s[2]))];
        if let Some(a) = &self.analysis {
            lines.push(format!("{}: {}", t("Volume"), m.volume(a.volume.abs())));
            lines.push(format!("{}: {}", t("Surface area"), m.area(a.area)));
            lines.push(format!("{}: {} ({})", t("Weight"), m.weight(models.weight(a.volume, &m.unit, MATERIALS[self.material].0)), MATERIALS[self.material].0));
        }
        lines.push(format!("{}: {}", t("Triangles"), m.count(r.triangles)));
        lines.join("\n")
    }

    /// toolbar: display mode, toggles, views, fit
    pub fn toolbar(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.horizontal_wrapped(|ui| {
            ui.allocate_ui(Vec2::new(240.0, 48.0), |ui| {
                ui.set_width(240.0);
                let names = [t("Solid"), t("Edges"), t("Wire")];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, self.mode as usize) {
                    self.mode = i as u8;
                }
            });
            if w::filter_chip(ui, th, &t("Grid"), self.grid) {
                self.grid = !self.grid;
            }
            if w::filter_chip(ui, th, &t("Box size"), self.dimensions) {
                self.dimensions = !self.dimensions;
            }
            if w::filter_chip(ui, th, &t("Flat view"), self.camera.orthographic) {
                self.camera.orthographic = !self.camera.orthographic;
            }
            let views = w::tool_button(ui, th, Some("eye"), &t("View"), false);
            f::menu(th, &views, |ui| {
                for (key, name, k) in [("front", "Front", "1"), ("back", "Back", "2"), ("left", "Left", "3"), ("right", "Right", "4"), ("top", "Top", "5"),
                                       ("bottom", "Bottom", "6"), ("iso", "Isometric", "7")] {
                    if f::menu_item(ui, th, None, &format!("{}    {k}", t(name)), false) {
                        self.camera.look_from(key);
                    }
                }
            });
            if w::tool_button(ui, th, Some("fit"), &t("Fit"), false).on_hover_text(t("Fit the model to the window (F)")).clicked() {
                self.fit();
            }
        });
    }

    /// keys while the view is shown (no text field focused)
    pub fn keys(&mut self, ui: &Ui) {
        use egui::Key;
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let pressed = |k: Key| ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        for (k, name) in [(Key::Num1, "front"), (Key::Num2, "back"), (Key::Num3, "left"), (Key::Num4, "right"), (Key::Num5, "top"), (Key::Num6, "bottom"),
                          (Key::Num7, "iso")] {
            if pressed(k) {
                self.camera.look_from(name);
            }
        }
        if pressed(Key::F) || pressed(Key::Home) {
            self.fit();
        }
        if pressed(Key::Escape) {
            self.cancel();
        }
        if pressed(Key::O) {
            self.camera.orthographic = !self.camera.orthographic;
        }
        for (k, dx, dy) in [(Key::ArrowLeft, -20.0, 0.0), (Key::ArrowRight, 20.0, 0.0), (Key::ArrowUp, 0.0, -20.0), (Key::ArrowDown, 0.0, 20.0)] {
            if pressed(k) {
                self.camera.orbit(dx, dy);
            }
        }
        if pressed(Key::Plus) || pressed(Key::Equals) {
            self.camera.zoom(1.2);
        }
        if pressed(Key::Minus) {
            self.camera.zoom(1.0 / 1.2);
        }
    }
}

fn heading(ui: &mut Ui, th: &Tokens, text: &str) {
    ui.label(w::text(text, 18.0, th.text, Weight::SemiBold));
}

fn caption(ui: &mut Ui, th: &Tokens, text: &str) {
    ui.label(w::text(text, 15.0, th.text, Weight::SemiBold));
}

fn value_text(v: &crate::application::records::MeasuredValue, m: &Measures) -> String {
    if v.kind == ValueKind::Angle { m.angle(v.value) } else { m.length(v.value) }
}

fn headline(rec: &MeasurementRecord, m: &Measures) -> String {
    let text = value_text(&rec.values[0], m);
    if rec.kind == MeasureKind::Circle { format!("Ø {text}") } else { text }
}
