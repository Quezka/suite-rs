//! what use cases hand back: plain data, never domain types (= python `application/records.py`)

use std::sync::Arc;

pub type Point = [f64; 3];

#[derive(Clone, Debug, PartialEq)]
pub struct ModelRecord {
    /// tells a stale result from the current model
    pub token: u64,
    pub path: String,
    pub name: String,
    /// "STL" | "OBJ" …
    pub format: String,
    pub file_size: u64,
    pub triangles: usize,
    /// 9 per triangle
    pub positions: Arc<Vec<f32>>,
    /// 9 per triangle
    pub colors: Option<Arc<Vec<u8>>>,
    pub bounds_min: Point,
    pub bounds_max: Point,
    pub unit_hint: Option<String>,
}

impl ModelRecord {
    pub fn size(&self) -> Point {
        [self.bounds_max[0] - self.bounds_min[0], self.bounds_max[1] - self.bounds_min[1], self.bounds_max[2] - self.bounds_min[2]]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisRecord {
    pub token: u64,
    pub volume: f64,
    pub area: f64,
    pub centroid: Point,
    /// faces point inwards
    pub inside_out: bool,
    /// false = too big to check
    pub checked: bool,
    pub vertices: usize,
    pub shells: usize,
    pub open_edges: usize,
    pub non_manifold_edges: usize,
    pub degenerate: usize,
    pub watertight: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShadingRecord {
    pub token: u64,
    /// one per corner ; none = flat
    pub normals: Option<Arc<Vec<f32>>>,
    /// byte per triangle (see domain feature_edges)
    pub edge_codes: Option<Arc<Vec<u8>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    /// model units
    Length,
    /// degrees
    Angle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredValue {
    /// english ; ui translates
    pub label: &'static str,
    pub value: f64,
    pub kind: ValueKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureKind {
    Distance,
    Angle,
    Circle,
}

impl MeasureKind {
    /// points to click
    pub fn points(self) -> usize {
        if self == MeasureKind::Distance { 2 } else { 3 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeasurementRecord {
    pub kind: MeasureKind,
    pub points: Vec<Point>,
    pub values: Vec<MeasuredValue>,
    /// circle middle
    pub centre: Option<Point>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapKind {
    Corner,
    Edge,
    Surface,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapRecord {
    pub point: Point,
    pub kind: SnapKind,
}
