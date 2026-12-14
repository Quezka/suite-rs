//! drawing you click, drag, pan + zoom (= python `canvas.py` DiagramScene + DiagramView behaviour)

use egui::{Color32, Rect, Sense, Ui, Vec2};
use quezka_kit::Tokens;

use super::painter::{color, paint, EguiMeasure, View};
use super::scene::{self, aligned_positions, draw, p, r, snap, NodeKind, Scene, Style, GRID, P, R};
use crate::application::types::{Diagram, DiagramKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Entity,
    Relationship,
    Generalisation,
    Class,
    Link,
}

/// what the page must do after a frame
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// {id: (x, y)} snapped
    Moved(Vec<(String, f64, f64)>),
    Add(Tool, f64, f64),
    Connect(String, String),
    Edit(String),
    PickedFirst,
    ToolDone,
    /// right click: item ids under pointer (empty = background) + scene pos
    Menu(Vec<String>, f64, f64),
}

struct Drag {
    start: P,
    ids: Vec<String>,
    delta: P,
    /// single node lined up: (x, y) it snaps to
    aligned: (Option<f32>, Option<f32>),
    guides: Vec<(P, P)>,
}

pub const MIN_ZOOM: f32 = 0.2;
pub const MAX_ZOOM: f32 = 4.0;
/// screen px per scene px @ zoom 100% ; scene fonts = python (13/12/11 px) -> too small on screen <- user low vision
/// export + file geometry same ; only screen bigger
pub const SCREEN_SCALE: f32 = 1.25;
/// fit = whole diagram in view (user expects it) ; floor only stops dot-size text
pub const FIT_MIN_ZOOM: f32 = 0.6;

pub struct Canvas {
    pub zoom: f32,
    /// scene point shown at the canvas centre
    pub centre: P,
    pub selected: Vec<String>,
    pub tool: Tool,
    first: Option<String>,
    drag: Option<Drag>,
    rubber: Option<(P, P)>,
    pan: bool,
    /// fit on next frame (open, sample)
    pub fit_next: bool,
    pub last_scene: Option<Scene>,
    pub rect: Rect,
    pub hover_pos: Option<P>,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas { zoom: 1.0, centre: p(300.0, 250.0), selected: vec![], tool: Tool::Select, first: None, drag: None, rubber: None, pan: false,
                 fit_next: false, last_scene: None, rect: Rect::NOTHING, hover_pos: None }
    }
}

pub fn style_for(th: &Tokens) -> Style {
    let c = |c: Color32| [c.r(), c.g(), c.b(), 255];
    if th.dark {
        scene::dark_style(c(th.bg), c(th.surface), c(th.text), c(th.muted), c(th.accent), c(th.accent_soft))
    } else {
        scene::export_style(c(th.accent), c(th.text), c(th.muted), c(th.accent_soft))
    }
}

impl Canvas {
    /// fresh view that fits the diagram on the next frame (open, sample)
    pub fn fitted() -> Self {
        Canvas { fit_next: true, ..Canvas::default() }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.first = None;
    }

    pub fn picking_second(&self) -> bool {
        self.first.is_some()
    }

    /// esc: drop half-made link, back to select
    pub fn cancel(&mut self) -> bool {
        self.first = None;
        if self.tool != Tool::Select {
            self.tool = Tool::Select;
            return true;
        }
        false
    }

    fn view(&self) -> View {
        let c = self.rect.center();
        let scale = self.scale();
        View { origin: c - Vec2::new(self.centre.x, self.centre.y) * scale, zoom: scale }
    }

    /// screen px per scene px
    fn scale(&self) -> f32 {
        self.zoom * SCREEN_SCALE
    }

    pub fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
    }

    pub fn fit(&mut self) {
        let Some(scene) = &self.last_scene else { return };
        match scene.content_rect() {
            None => {
                self.zoom = 1.0;
                self.centre = p(0.0, 0.0);
            }
            Some(c) => {
                let c = c.adjusted(-40.0, -40.0, 40.0, 40.0);
                let (w, h) = (self.rect.width().max(1.0), self.rect.height().max(1.0));
                self.set_zoom(((w / c.w).min(h / c.h) / SCREEN_SCALE).clamp(FIT_MIN_ZOOM, 1.5));
                self.centre = c.center();
            }
        }
    }

    /// nothing drawn yet (last frame)
    pub fn is_empty(&self) -> bool {
        self.last_scene.as_ref().is_some_and(|s| s.content_rect().is_none())
    }

    pub fn select_only(&mut self, ids: Vec<String>) {
        self.selected = ids;
    }

    /// moves to line up selection (one undo step)
    pub fn aligned(&self, mode: &str) -> Vec<(String, f64, f64)> {
        self.last_scene.as_ref().map(|s| aligned_positions(s, &self.selected, mode)).unwrap_or_default()
    }

    /// selected boxes (not lines)
    pub fn selected_nodes(&self) -> usize {
        self.last_scene.as_ref().map_or(0, |s| self.selected.iter().filter(|id| s.node(id).is_some()).count())
    }

    pub fn all_ids(&self) -> Vec<String> {
        self.last_scene.as_ref().map(|s| s.nodes.iter().map(|n| n.id.clone()).chain(s.edges.iter().filter(|e| e.selectable()).map(|e| e.id.clone())).collect())
            .unwrap_or_default()
    }

    /// scene point under pointer if it's over the canvas
    pub fn pointer_scene(&self, ui: &Ui) -> Option<P> {
        let pos = ui.input(|i| i.pointer.hover_pos())?;
        self.rect.contains(pos).then(|| self.view().to_scene(pos))
    }

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens, d: &Diagram, grid: bool) -> Vec<Event> {
        let mut events = vec![];
        let size = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        self.rect = rect;
        let ctx = ui.ctx().clone();
        let m = EguiMeasure(&ctx);
        let style = style_for(th);
        // live drag => positions offset
        let moving: Vec<(String, P)> = match &self.drag {
            Some(drag) => {
                let base = Scene::build(d, &m, &[]);
                drag.ids.iter().filter_map(|id| base.node(id).map(|n| {
                    let mut q = n.pos + drag.delta;
                    if drag.ids.len() == 1 {
                        if let Some(x) = drag.aligned.0 {
                            q.x = x;
                        }
                        if let Some(y) = drag.aligned.1 {
                            q.y = y;
                        }
                    }
                    (id.clone(), q)
                })).collect()
            }
            None => vec![],
        };
        let scene = Scene::build(d, &m, &moving);
        self.last_scene = Some(scene.clone());
        if self.fit_next {
            self.fit_next = false;
            self.fit();
        }
        let view = self.view();
        let painter = ui.painter_at(rect);
        // bottom corners round <- card r 20 ; square paper showed seams
        painter.rect_filled(rect, egui::CornerRadius { nw: 0, ne: 0, sw: 19, se: 19 }, color(style.paper));
        if grid {
            dots(&painter, &view, rect, color(style.grid));
        }
        let reach = 5.0 / self.scale();

        // ---- zoom + pan ----
        if response.hovered() {
            let (zoom_delta, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
            if zoom_delta != 1.0 {
                if let Some(at) = ui.input(|i| i.pointer.hover_pos()) {
                    let before = view.to_scene(at);
                    self.set_zoom(self.zoom * zoom_delta);
                    // keep point under pointer
                    let after = self.view().to_scene(at);
                    self.centre = self.centre + (before - after);
                }
            } else if scroll != Vec2::ZERO {
                self.centre = self.centre - p(scroll.x, scroll.y) * (1.0 / self.scale());
            }
        }
        let space = ui.input(|i| i.key_down(egui::Key::Space)) && !ui.ctx().egui_wants_keyboard_input();
        let middle = ui.input(|i| i.pointer.middle_down());
        if response.drag_started() && (middle || space) {
            self.pan = true;
        }
        if self.pan {
            let delta = response.drag_delta();
            self.centre = self.centre - p(delta.x, delta.y) * (1.0 / self.scale());
            if response.drag_stopped() || !(ui.input(|i| i.pointer.any_down())) {
                self.pan = false;
            }
        }

        // ---- clicks ----
        let pointer = ui.input(|i| i.pointer.interact_pos()).map(|s| view.to_scene(s));
        self.hover_pos = ui.input(|i| i.pointer.hover_pos()).filter(|q| rect.contains(*q)).map(|s| view.to_scene(s));
        let mods = ui.input(|i| i.modifiers);
        if !self.pan {
            if response.double_clicked() && self.tool == Tool::Select {
                if let Some(q) = pointer {
                    match scene.hit(q, reach) {
                        Some(id) => events.push(Event::Edit(id)),
                        None => {
                            let tool = if d.kind == DiagramKind::Er { Tool::Entity } else { Tool::Class };
                            events.push(Event::Add(tool, snap(q.x) as f64, snap(q.y) as f64));
                        }
                    }
                }
            } else if response.clicked() {
                if let Some(q) = pointer {
                    self.click(&scene, q, reach, mods.shift || mods.command, &mut events);
                }
            } else if response.secondary_clicked() {
                if let Some(q) = pointer {
                    let hit = scene.hit(q, reach);
                    if let Some(id) = &hit {
                        if !self.selected.contains(id) {
                            self.selected = vec![id.clone()];
                        }
                    }
                    events.push(Event::Menu(hit.map(|h| vec![h]).unwrap_or_default(), snap(q.x) as f64, snap(q.y) as f64));
                }
            }
            if response.drag_started_by(egui::PointerButton::Primary) && self.tool == Tool::Select && !space {
                if let Some(q) = ui.input(|i| i.pointer.press_origin()).map(|s| view.to_scene(s)) {
                    match scene.nodes.iter().rev().find(|n| n.hit(q)) {
                        Some(n) => {
                            if !self.selected.contains(&n.id) {
                                if mods.shift || mods.command {
                                    self.selected.push(n.id.clone());
                                } else {
                                    self.selected = vec![n.id.clone()];
                                }
                            }
                            let ids = self.selected.iter().filter(|id| scene.node(id).is_some()).cloned().collect();
                            self.drag = Some(Drag { start: q, ids, delta: p(0.0, 0.0), aligned: (None, None), guides: vec![] });
                        }
                        None => self.rubber = Some((q, q)),
                    }
                }
            }
        }
        if let Some(q) = pointer.filter(|_| response.dragged() && !self.pan) {
            let scale = self.scale();
            if let Some(drag) = &mut self.drag {
                drag.delta = q - drag.start;
                if drag.ids.len() == 1 {
                    let base = Scene::build(d, &m, &[]);
                    if let Some(n) = base.node(&drag.ids[0]) {
                        let (aligned, guides) = align(&base, n, n.pos + drag.delta, 7.0 / scale);
                        drag.aligned = aligned;
                        drag.guides = guides;
                    }
                }
            }
            if let Some((a, _)) = self.rubber {
                self.rubber = Some((a, q));
            }
        }
        if response.drag_stopped() || (!ui.input(|i| i.pointer.primary_down()) && (self.drag.is_some() || self.rubber.is_some())) {
            if let Some(drag) = self.drag.take() {
                if drag.delta != p(0.0, 0.0) {
                    let moved: Vec<(String, f64, f64)> = moving.iter().map(|(id, q)| {
                        let single = drag.ids.len() == 1;
                        let x = if single && drag.aligned.0.is_some() { q.x } else { snap(q.x) };
                        let y = if single && drag.aligned.1.is_some() { q.y } else { snap(q.y) };
                        (id.clone(), x as f64, y as f64)
                    }).collect();
                    if !moved.is_empty() {
                        events.push(Event::Moved(moved));
                    }
                }
            }
            if let Some((a, b)) = self.rubber.take() {
                let area = r(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs());
                let mut picked: Vec<String> = scene.nodes.iter().filter(|n| intersects(&area, &n.scene_body())).map(|n| n.id.clone()).collect();
                picked.extend(scene.edges.iter().filter(|e| e.selectable() && e.paths.iter().flatten().any(|q| area.contains(*q))).map(|e| e.id.clone()));
                if mods.shift || mods.command {
                    for id in picked {
                        if !self.selected.contains(&id) {
                            self.selected.push(id);
                        }
                    }
                } else {
                    self.selected = picked;
                }
            }
        }

        // ---- draw ----
        self.selected.retain(|id| scene.node(id).is_some() || scene.edges.iter().any(|e| e.id == *id));
        let shapes = draw(&scene, d, &m, &style, &self.selected, grid);
        paint(&painter, &view, &shapes);
        let dash = egui::Stroke::new(1.2, color(style.accent));
        if let Some(drag) = &self.drag {
            for (a, b) in &drag.guides {
                painter.extend(egui::Shape::dashed_line(&[view.to_screen(*a), view.to_screen(*b)], dash, 5.0, 4.0));
            }
        }
        if let Some((a, b)) = self.rubber {
            let r = Rect::from_two_pos(view.to_screen(a), view.to_screen(b));
            painter.rect_filled(r, 0.0, color(style.accent).gamma_multiply(0.12));
            painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, color(style.accent)), egui::StrokeKind::Middle);
        }
        if let (Some(first), Some(q)) = (&self.first, self.hover_pos) {
            if let Some(n) = scene.node(first) {
                painter.extend(egui::Shape::dashed_line(&[view.to_screen(n.pos), view.to_screen(q)], egui::Stroke::new(1.6, color(style.accent)), 5.0, 4.0));
                ui.ctx().request_repaint();
            }
        }
        if self.tool != Tool::Select && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if self.pan || (space && response.hovered()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        events
    }

    fn click(&mut self, scene: &Scene, q: P, reach: f32, extend: bool, events: &mut Vec<Event>) {
        match self.tool {
            Tool::Select => match scene.hit(q, reach) {
                Some(id) if extend => {
                    if let Some(i) = self.selected.iter().position(|s| *s == id) {
                        self.selected.remove(i);
                    } else {
                        self.selected.push(id);
                    }
                }
                Some(id) => self.selected = vec![id],
                None if !extend => self.selected.clear(),
                None => {}
            },
            Tool::Entity | Tool::Class => events.push(Event::Add(self.tool, snap(q.x) as f64, snap(q.y) as f64)),
            _ => {
                // pick 2 nodes ; relationships never
                let Some(n) = scene.nodes.iter().rev().find(|n| n.hit(q)) else { return };
                if matches!(n.kind, NodeKind::ChenRelationship { .. } | NodeKind::CrowRelationship { .. }) {
                    return;
                }
                match self.first.take() {
                    None => {
                        self.first = Some(n.id.clone());
                        events.push(Event::PickedFirst);
                    }
                    Some(first) => events.push(Event::Connect(first, n.id.clone())),
                }
            }
        }
    }
}

fn intersects(a: &R, b: &R) -> bool {
    a.left() <= b.right() && b.left() <= a.right() && a.top() <= b.bottom() && b.top() <= a.bottom()
}

fn dots(painter: &egui::Painter, view: &View, rect: Rect, ink: Color32) {
    let step = GRID * 2.0;
    let (a, b) = (view.to_scene(rect.min), view.to_scene(rect.max));
    let (x0, y0) = ((a.x / step).floor() * step, (a.y / step).floor() * step);
    let count = ((b.x - x0) / step) * ((b.y - y0) / step);
    if count > 40000.0 {
        return; // zoomed far out
    }
    let radius = (0.8 * view.zoom).max(0.5);
    let mut x = x0;
    while x < b.x {
        let mut y = y0;
        while y < b.y {
            painter.circle_filled(view.to_screen(p(x, y)), radius, ink);
            y += step;
        }
        x += step;
    }
}

/// one node dragged: snap centre | edges to others' centre lines + edges, else 45° lines ; (x, y) + guide lines
fn align(scene: &Scene, node: &scene::Node, pos: P, reach: f32) -> ((Option<f32>, Option<f32>), Vec<(P, P)>) {
    let own = node.body;
    let own_x = [0.0, own.left(), own.right()];
    let own_y = [0.0, own.top(), own.bottom()];
    let (mut best_x, mut best_y): (Option<f32>, Option<f32>) = (None, None);
    let (mut miss_x, mut miss_y) = (reach + 1.0, reach + 1.0);
    let others: Vec<&scene::Node> = scene.nodes.iter().filter(|o| o.id != node.id).collect();
    for o in &others {
        let (q, b) = (o.pos, o.body);
        for mine in own_x {
            for theirs in [0.0, b.left(), b.right()] {
                let delta = q.x + theirs - (pos.x + mine);
                if delta.abs() <= reach && delta.abs() < miss_x - 1e-6 {
                    miss_x = delta.abs();
                    best_x = Some(pos.x + delta);
                }
            }
        }
        for mine in own_y {
            for theirs in [0.0, b.top(), b.bottom()] {
                let delta = q.y + theirs - (pos.y + mine);
                if delta.abs() <= reach && delta.abs() < miss_y - 1e-6 {
                    miss_y = delta.abs();
                    best_y = Some(pos.y + delta);
                }
            }
        }
    }
    let mut lines_x = vec![];
    let mut lines_y = vec![];
    for o in &others {
        let (q, b) = (o.pos, o.body);
        if let Some(bx) = best_x {
            let shared = own_x.iter().flat_map(|mine| [0.0, b.left(), b.right()].map(|t| (mine, t)))
                .find(|(mine, theirs)| (q.x + theirs - (bx + *mine)).abs() < 1e-3).map(|(mine, _)| bx + mine);
            if let Some(gx) = shared {
                lines_x.push((q, gx));
            }
        }
        if let Some(by) = best_y {
            let shared = own_y.iter().flat_map(|mine| [0.0, b.top(), b.bottom()].map(|t| (mine, t)))
                .find(|(mine, theirs)| (q.y + theirs - (by + *mine)).abs() < 1e-3).map(|(mine, _)| by + mine);
            if let Some(gy) = shared {
                lines_y.push((q, gy));
            }
        }
    }
    let mut x = best_x.unwrap_or(pos.x);
    let mut y = best_y.unwrap_or(pos.y);
    if best_x.is_none() || best_y.is_none() {
        let mut found: Option<(f32, (f32, f32))> = None;
        for o in &others {
            let q = o.pos;
            for sign in [1.0, -1.0] {
                let cand = if best_x.is_none() && best_y.is_none() {
                    let gx = snap(pos.x);
                    (gx, q.y + sign * (gx - q.x))
                } else if best_x.is_some() {
                    (x, q.y + sign * (x - q.x))
                } else {
                    (q.x + sign * (y - q.y), y)
                };
                let miss = (cand.0 - pos.x).abs() + (cand.1 - pos.y).abs();
                if miss <= reach && found.is_none_or(|(f, _)| miss < f) {
                    found = Some((miss, cand));
                }
            }
        }
        if let Some((_, (fx, fy))) = found {
            x = fx;
            y = fy;
            best_x = best_x.or(Some(x));
            best_y = best_y.or(Some(y));
        }
    }
    let mut guides = vec![];
    for (q, gx) in lines_x {
        guides.push((p(gx, y.min(q.y) - 40.0), p(gx, y.max(q.y) + 40.0)));
    }
    for (q, gy) in lines_y {
        guides.push((p(x.min(q.x) - 70.0, gy), p(x.max(q.x) + 70.0, gy)));
    }
    for o in &others {
        let q = o.pos;
        let (dx, dy) = (x - q.x, y - q.y);
        if dx != 0.0 && (dx.abs() - dy.abs()).abs() < 1e-3 {
            let k = if dx > 0.0 { 60.0 } else { -60.0 };
            let j = if dy > 0.0 { k } else { -k };
            guides.push((p(q.x - k, q.y - j), p(x + k, y + j)));
        }
    }
    ((best_x, best_y), guides)
}
