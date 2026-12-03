//! open, inspect, measure a model (= python `application/models.py` ModelService)
//! slow parts (read, weld, check, normals) = jobs: closures that run on a worker thread, results carry a `token`

use std::path::Path;
use std::sync::{Arc, Mutex};

use super::errors::{AppError, AppResult};
use super::ports::{KeyValueStore, MeshReader};
use super::records::{AnalysisRecord, MeasureKind, MeasuredValue, MeasurementRecord, ModelRecord, Point, ShadingRecord, SnapKind, SnapRecord,
                     ValueKind};
use super::units::{weight_grams, MATERIALS};
use crate::domain::geometry as g;
use crate::domain::mesh::{bounds, check_health, feature_edges, smooth_normals, solid_properties, weld, Mesh, Topology};

/// > this many triangles: no smooth shading
pub const SMOOTH_LIMIT: usize = 600_000;
/// > this: not welded or checked at all
pub const CHECK_LIMIT: usize = 2_000_000;
pub const RECENT_LIMIT: usize = 10;
const RECENT_KEY: &str = "recent";

type Welded = Arc<Mutex<Option<(u64, Arc<Topology>)>>>;

pub struct ModelService {
    reader: Arc<dyn MeshReader>,
    settings: Box<dyn KeyValueStore>,
    mesh: Option<Arc<Mesh>>,
    token: u64,
    /// one heavy computation at a time, per model ; (token, welded)
    welded: Welded,
}

/// a model read from disk, for the ui to hand back to `adopt`
pub type Loaded = Mesh;

/// read on a worker: (path, mesh | error)
pub type OpenJob = Box<dyn FnOnce() -> (String, AppResult<Mesh>) + Send>;

fn welded(mesh: &Mesh, token: u64, cache: &Welded) -> Option<Arc<Topology>> {
    if mesh.triangle_count() > CHECK_LIMIT {
        return None;
    }
    let mut slot = cache.lock().unwrap();
    if slot.as_ref().is_none_or(|(t, _)| *t != token) {
        *slot = Some((token, Arc::new(weld(mesh))));
    }
    slot.as_ref().map(|(_, top)| top.clone())
}

impl ModelService {
    pub fn new(reader: Arc<dyn MeshReader>, settings: Box<dyn KeyValueStore>) -> Self {
        ModelService { reader, settings, mesh: None, token: 0, welded: Arc::default() }
    }

    pub fn settings(&self) -> &dyn KeyValueStore {
        &*self.settings
    }

    // ---- opening ----

    /// slow for big models: run it off the ui thread, then `adopt`
    pub fn open_job(&self, path: &str) -> OpenJob {
        let reader = self.reader.clone();
        let path = path.to_string();
        Box::new(move || {
            let mesh = reader.read(&path);
            (path, mesh)
        })
    }

    /// read now (tests, command line)
    pub fn open(&mut self, path: &str) -> AppResult<ModelRecord> {
        let mesh = self.reader.read(path)?;
        Ok(self.adopt(path, mesh))
    }

    pub fn adopt(&mut self, path: &str, mesh: Mesh) -> ModelRecord {
        let (lo, hi) = bounds(&mesh);
        self.token += 1;
        let p = Path::new(path);
        let record = ModelRecord {
            token: self.token, path: path.into(),
            name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            format: p.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default(),
            file_size: self.reader.size(path), triangles: mesh.triangle_count(),
            positions: Arc::new(mesh.positions.clone()), colors: mesh.colors.clone().map(Arc::new), bounds_min: lo, bounds_max: hi,
            unit_hint: mesh.unit_hint.clone(),
        };
        self.mesh = Some(Arc::new(mesh));
        self.remember(path);
        record
    }

    pub fn close(&mut self) {
        self.mesh = None;
        *self.welded.lock().unwrap() = None;
        self.token += 1;
    }

    pub fn is_open(&self) -> bool {
        self.mesh.is_some()
    }

    pub fn token(&self) -> u64 {
        self.token
    }

    fn need(&self) -> AppResult<Arc<Mesh>> {
        self.mesh.clone().ok_or_else(|| AppError::NoModel("No model is open.".into()))
    }

    // ---- inspecting ----

    pub fn analyse_job(&self) -> AppResult<impl FnOnce() -> AnalysisRecord + Send + 'static> {
        let (mesh, token, cache) = (self.need()?, self.token, self.welded.clone());
        Ok(move || {
            let solid = solid_properties(&mesh);
            match welded(&mesh, token, &cache) {
                None => AnalysisRecord { token, volume: solid.volume, area: solid.area, centroid: solid.centroid, inside_out: solid.volume < 0.0,
                                         checked: false, vertices: 0, shells: 0, open_edges: 0, non_manifold_edges: 0, degenerate: 0,
                                         watertight: false },
                Some(top) => {
                    let h = check_health(&top);
                    AnalysisRecord { token, volume: solid.volume, area: solid.area, centroid: solid.centroid, inside_out: solid.volume < 0.0,
                                     checked: true, vertices: h.vertices, shells: h.shells, open_edges: h.open_edges,
                                     non_manifold_edges: h.non_manifold_edges, degenerate: h.degenerate, watertight: h.watertight }
                }
            }
        })
    }

    /// smooth normals + outline edges, for models small enough
    pub fn shading_job(&self, smooth: bool, edges: bool) -> AppResult<impl FnOnce() -> ShadingRecord + Send + 'static> {
        let (mesh, token, cache) = (self.need()?, self.token, self.welded.clone());
        Ok(move || {
            let (mut normals, mut codes) = (None, None);
            if let Some(top) = welded(&mesh, token, &cache) {
                if smooth && mesh.triangle_count() <= SMOOTH_LIMIT {
                    normals = Some(Arc::new(smooth_normals(&mesh, &top, 50.0)));
                }
                if edges {
                    codes = Some(Arc::new(feature_edges(&mesh, &top, 30.0)));
                }
            }
            ShadingRecord { token, normals, edge_codes: codes }
        })
    }

    pub fn weight(&self, volume: f64, unit: &str, material: &str) -> f64 {
        let density = MATERIALS.iter().find(|(n, _)| *n == material).map_or(MATERIALS[0].1, |(_, d)| *d);
        weight_grams(volume, unit, density)
    }

    // ---- picking + measuring ----

    pub fn corners(&self, triangle: usize) -> AppResult<[Point; 3]> {
        let mesh = self.need()?;
        if triangle >= mesh.triangle_count() {
            return Err(AppError::Measure("That point isn't on the model.".into()));
        }
        Ok(mesh.triangle(triangle))
    }

    /// nearest triangle along a ray (not beyond the section plane `n·p > w`) -> (index, distance)
    pub fn pick(&self, origin: Point, direction: Point, section: Option<[f64; 4]>) -> Option<(usize, f64)> {
        let mesh = self.mesh.as_ref()?;
        let mut best: Option<(usize, f64)> = None;
        for i in 0..mesh.triangle_count() {
            let [a, b, c] = mesh.triangle(i);
            if let Some(t) = g::ray_triangle(origin, direction, a, b, c) {
                if best.is_some_and(|(_, bt)| t >= bt) {
                    continue;
                }
                if let Some(s) = section {
                    let p = g::add(origin, g::scale(direction, t));
                    if g::dot(p, [s[0], s[1], s[2]]) > s[3] {
                        continue;
                    }
                }
                best = Some((i, t));
            }
        }
        best
    }

    /// what a click on this ray means: corner | spot on an edge within `radius` (model units), else the exact spot
    pub fn snap(&self, triangle: usize, origin: Point, direction: Point, radius: f64, corners: bool, edges: bool) -> AppResult<SnapRecord> {
        let [a, b, c] = self.corners(triangle)?;
        let t = match g::ray_triangle(origin, direction, a, b, c) {
            Some(t) => t,
            None => {
                // click on the very rim: use the triangle's plane
                let n = g::cross(g::sub(b, a), g::sub(c, a));
                let denom = g::dot(direction, n);
                if denom.abs() > 1e-18 { g::dot(g::sub(a, origin), n) / denom } else { 0.0 }
            }
        };
        let point = g::add(origin, g::scale(direction, t));
        if corners {
            let nearest = [a, b, c].into_iter().min_by(|u, v| g::distance(*u, point).total_cmp(&g::distance(*v, point))).unwrap();
            if g::distance(nearest, point) <= radius {
                return Ok(SnapRecord { point: nearest, kind: SnapKind::Corner });
            }
        }
        if edges {
            let best = [(a, b), (b, c), (c, a)].into_iter().map(|(u, v)| g::closest_on_segment(point, u, v))
                .min_by(|u, v| g::distance(*u, point).total_cmp(&g::distance(*v, point))).unwrap();
            if g::distance(best, point) <= radius * 0.6 {
                return Ok(SnapRecord { point: best, kind: SnapKind::Edge });
            }
        }
        Ok(SnapRecord { point, kind: SnapKind::Surface })
    }

    pub fn measure_distance(&self, a: Point, b: Point) -> MeasurementRecord {
        let d = g::sub(b, a);
        MeasurementRecord { kind: MeasureKind::Distance, points: vec![a, b], centre: None, values: vec![
            MeasuredValue { label: "Distance", value: g::length(d), kind: ValueKind::Length },
            MeasuredValue { label: "ΔX", value: d[0].abs(), kind: ValueKind::Length },
            MeasuredValue { label: "ΔY", value: d[1].abs(), kind: ValueKind::Length },
            MeasuredValue { label: "ΔZ", value: d[2].abs(), kind: ValueKind::Length },
        ] }
    }

    pub fn measure_angle(&self, a: Point, vertex: Point, b: Point) -> AppResult<MeasurementRecord> {
        if g::distance(a, vertex) == 0.0 || g::distance(b, vertex) == 0.0 {
            return Err(AppError::Measure("Pick three different points.".into()));
        }
        let angle = g::angle_at(vertex, a, b);
        Ok(MeasurementRecord { kind: MeasureKind::Angle, points: vec![a, vertex, b], centre: None, values: vec![
            MeasuredValue { label: "Angle", value: angle, kind: ValueKind::Angle },
            MeasuredValue { label: "Supplement", value: 180.0 - angle, kind: ValueKind::Angle },
        ] })
    }

    pub fn measure_circle(&self, a: Point, b: Point, c: Point) -> AppResult<MeasurementRecord> {
        let (centre, radius) = g::circle_through(a, b, c)
            .ok_or_else(|| AppError::Measure("The three points are in a line: pick points around the hole.".into()))?;
        Ok(MeasurementRecord { kind: MeasureKind::Circle, points: vec![a, b, c], centre: Some(centre), values: vec![
            MeasuredValue { label: "Diameter", value: radius * 2.0, kind: ValueKind::Length },
            MeasuredValue { label: "Radius", value: radius, kind: ValueKind::Length },
        ] })
    }

    pub fn measure(&self, kind: MeasureKind, p: &[Point]) -> AppResult<MeasurementRecord> {
        match kind {
            MeasureKind::Distance => Ok(self.measure_distance(p[0], p[1])),
            MeasureKind::Angle => self.measure_angle(p[0], p[1], p[2]),
            MeasureKind::Circle => self.measure_circle(p[0], p[1], p[2]),
        }
    }

    // ---- folder + recent ----

    pub fn siblings(&self, path: &str) -> Vec<String> {
        self.reader.siblings(path)
    }

    pub fn recent(&self) -> Vec<String> {
        self.settings.get(RECENT_KEY).unwrap_or_default().split('\n').filter(|p| !p.is_empty() && Path::new(p).is_file()).map(String::from).collect()
    }

    fn remember(&self, path: &str) {
        let mut paths = vec![path.to_string()];
        paths.extend(self.settings.get(RECENT_KEY).unwrap_or_default().split('\n').filter(|p| !p.is_empty() && *p != path).map(String::from));
        paths.truncate(RECENT_LIMIT);
        self.settings.set(RECENT_KEY, Some(&paths.join("\n")));
    }

    pub fn forget(&self, path: &str) {
        let paths: Vec<String> = self.settings.get(RECENT_KEY).unwrap_or_default().split('\n').filter(|p| *p != path).map(String::from).collect();
        let joined = paths.join("\n");
        self.settings.set(RECENT_KEY, if joined.is_empty() { None } else { Some(&joined) });
    }
}
