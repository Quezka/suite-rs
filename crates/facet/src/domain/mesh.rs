//! triangle mesh + what follows from it: size, volume, health, shading data (= python `domain/mesh.py`)
//! positions = flat f32, 9 per triangle (3 corners x y z) => a million triangles go to the gpu as they are
//! units = whatever the file used

use std::collections::HashMap;

use super::geometry::Vec3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// 9 per triangle
    pub positions: Vec<f32>,
    /// 9 per triangle (r g b per corner)
    pub colors: Option<Vec<u8>>,
    pub name: String,
    /// "mm" | "cm" | "m" | "in" when the file says
    pub unit_hint: Option<String>,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.positions.len() / 9
    }
    pub fn triangle(&self, index: usize) -> [Vec3; 3] {
        let p = &self.positions[index * 9..index * 9 + 9];
        let v = |k: usize| [p[k] as f64, p[k + 1] as f64, p[k + 2] as f64];
        [v(0), v(3), v(6)]
    }
}

pub fn bounds(mesh: &Mesh) -> (Vec3, Vec3) {
    let p = &mesh.positions;
    if p.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for c in p.chunks_exact(3) {
        for k in 0..3 {
            lo[k] = lo[k].min(c[k] as f64);
            hi[k] = hi[k].max(c[k] as f64);
        }
    }
    (lo, hi)
}

/// what a closed surface encloses (still computed for open ones)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    /// < 0 when faces point inwards
    pub volume: f64,
    pub area: f64,
    /// centre of mass of the volume (of the surface if flat)
    pub centroid: Vec3,
}

pub fn solid_properties(mesh: &Mesh) -> Solid {
    let (lo, hi) = bounds(mesh);
    let (ox, oy, oz) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0);
    let (mut volume, mut area) = (0.0, 0.0);
    let (mut cx, mut cy, mut cz) = (0.0, 0.0, 0.0);
    let (mut sx, mut sy, mut sz) = (0.0, 0.0, 0.0);
    for t in mesh.positions.chunks_exact(9) {
        let f = |k: usize| t[k] as f64;
        let (ax, ay, az) = (f(0) - ox, f(1) - oy, f(2) - oz);
        let (bx, by, bz) = (f(3) - ox, f(4) - oy, f(5) - oz);
        let (qx, qy, qz) = (f(6) - ox, f(7) - oy, f(8) - oz);
        let nx = (by - ay) * (qz - az) - (bz - az) * (qy - ay);
        let ny = (bz - az) * (qx - ax) - (bx - ax) * (qz - az);
        let nz = (bx - ax) * (qy - ay) - (by - ay) * (qx - ax);
        let twice = (nx * nx + ny * ny + nz * nz).sqrt();
        area += twice / 2.0;
        let v = (ax * (by * qz - bz * qy) - ay * (bx * qz - bz * qx) + az * (bx * qy - by * qx)) / 6.0;
        volume += v;
        cx += v * (ax + bx + qx) / 4.0;
        cy += v * (ay + by + qy) / 4.0;
        cz += v * (az + bz + qz) / 4.0;
        sx += twice * (ax + bx + qx) / 6.0;
        sy += twice * (ay + by + qy) / 6.0;
        sz += twice * (az + bz + qz) / 6.0;
    }
    let centroid = if volume.abs() > 1e-12 * area.max(1.0) {
        [cx / volume + ox, cy / volume + oy, cz / volume + oz]
    } else if area > 0.0 {
        [sx / area + ox, sy / area + oy, sz / area + oz]
    } else {
        [ox, oy, oz]
    };
    Solid { volume, area, centroid }
}

/// which corners are the same point
#[derive(Clone, Debug, PartialEq)]
pub struct Topology {
    /// welded vertex id per corner (3 per triangle)
    pub corner_ids: Vec<u32>,
    pub vertex_count: usize,
}

impl Topology {
    pub fn triangle_count(&self) -> usize {
        self.corner_ids.len() / 3
    }
}

/// corners at the same place (to a millionth of the model) -> same vertex id
pub fn weld(mesh: &Mesh) -> Topology {
    let (lo, hi) = bounds(mesh);
    let diagonal = super::geometry::distance(lo, hi);
    let diagonal = if diagonal == 0.0 { 1.0 } else { diagonal };
    let inv = 1.0 / (diagonal * 1e-6);
    let mut ids: HashMap<(i64, i64, i64), u32> = HashMap::new();
    let mut out = Vec::with_capacity(mesh.positions.len() / 3);
    for c in mesh.positions.chunks_exact(3) {
        let key = ((c[0] as f64 * inv).round_ties_even() as i64, (c[1] as f64 * inv).round_ties_even() as i64,
                   (c[2] as f64 * inv).round_ties_even() as i64);
        let next = ids.len() as u32;
        out.push(*ids.entry(key).or_insert(next));
    }
    Topology { vertex_count: ids.len(), corner_ids: out }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    /// welded
    pub vertices: usize,
    /// separate connected pieces
    pub shells: usize,
    /// edges of one triangle only: holes
    pub open_edges: usize,
    /// edges shared by >= 3 triangles
    pub non_manifold_edges: usize,
    /// triangles with no area
    pub degenerate: usize,
    pub watertight: bool,
}

fn edge_key(u: u32, v: u32, n: u64) -> u64 {
    let (a, b) = if u < v { (u, v) } else { (v, u) };
    a as u64 * n + b as u64
}

pub fn check_health(topology: &Topology) -> Health {
    let ids = &topology.corner_ids;
    let n = topology.vertex_count;
    let mut counts: HashMap<u64, u32> = HashMap::new();
    let mut parent: Vec<u32> = (0..n as u32).collect();
    fn find(parent: &mut [u32], mut a: u32) -> u32 {
        while parent[a as usize] != a {
            parent[a as usize] = parent[parent[a as usize] as usize];
            a = parent[a as usize];
        }
        a
    }
    let mut degenerate = 0;
    for t in ids.chunks_exact(3) {
        let (a, b, c) = (t[0], t[1], t[2]);
        if a == b || b == c || a == c {
            degenerate += 1;
            continue;
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            *counts.entry(edge_key(u, v, n as u64)).or_insert(0) += 1;
        }
        let ra = find(&mut parent, a);
        let rb = find(&mut parent, b);
        parent[rb as usize] = ra;
        let rc = find(&mut parent, c);
        parent[rc as usize] = ra;
    }
    let mut used: Vec<u32> = ids.clone();
    used.sort_unstable();
    used.dedup();
    let mut roots: Vec<u32> = used.iter().map(|&i| find(&mut parent, i)).collect();
    roots.sort_unstable();
    roots.dedup();
    let open_edges = counts.values().filter(|&&c| c == 1).count();
    let odd = counts.values().filter(|&&c| c > 2).count();
    Health { vertices: n, shells: roots.len(), open_edges, non_manifold_edges: odd, degenerate, watertight: open_edges == 0 && odd == 0 }
}

/// unnormalised normals (length = 2 x area), one per triangle
fn face_normals(mesh: &Mesh) -> Vec<Vec3> {
    mesh.positions.chunks_exact(9).map(|t| {
        let f = |k: usize| t[k] as f64;
        let (ux, uy, uz) = (f(3) - f(0), f(4) - f(1), f(5) - f(2));
        let (vx, vy, vz) = (f(6) - f(0), f(7) - f(1), f(8) - f(2));
        [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx]
    }).collect()
}

/// normal per corner: average of neighbouring faces, never across an edge sharper than `crease_degrees`
pub fn smooth_normals(mesh: &Mesh, topology: &Topology, crease_degrees: f64) -> Vec<f32> {
    let ids = &topology.corner_ids;
    let faces = face_normals(mesh);
    let unit: Vec<Vec3> = faces.iter().map(|f| super::geometry::normalized(*f)).collect();
    let mut at_vertex: Vec<Vec<u32>> = vec![vec![]; topology.vertex_count];
    for (corner, &v) in ids.iter().enumerate() {
        at_vertex[v as usize].push((corner / 3) as u32);
    }
    let limit = crease_degrees.to_radians().cos();
    let mut out = vec![0f32; ids.len() * 3];
    for (corner, &v) in ids.iter().enumerate() {
        let u = unit[corner / 3];
        let mut s = [0.0f64; 3];
        for &g in &at_vertex[v as usize] {
            let gu = unit[g as usize];
            if u[0] * gu[0] + u[1] * gu[1] + u[2] * gu[2] >= limit {
                let nf = faces[g as usize];
                s = [s[0] + nf[0], s[1] + nf[1], s[2] + nf[2]];
            }
        }
        let n = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
        let r = if n > 0.0 { [s[0] / n, s[1] / n, s[2] / n] } else { u };
        out[corner * 3..corner * 3 + 3].copy_from_slice(&[r[0] as f32, r[1] as f32, r[2] as f32]);
    }
    out
}

/// byte per triangle: bit i = edge opposite corner i drawn as outline (boundary | fold sharper than `angle_degrees`)
pub fn feature_edges(mesh: &Mesh, topology: &Topology, angle_degrees: f64) -> Vec<u8> {
    let ids = &topology.corner_ids;
    let n = topology.vertex_count as u64;
    let faces = face_normals(mesh);
    let mut first: HashMap<u64, usize> = HashMap::new();
    let mut second: HashMap<u64, usize> = HashMap::new();
    let mut many: std::collections::HashSet<u64> = Default::default();
    let mut keys = Vec::with_capacity(topology.triangle_count());
    for (t, tri) in ids.chunks_exact(3).enumerate() {
        let (a, b, c) = (tri[0], tri[1], tri[2]);
        let mut row = [0u64; 3];
        for (i, (u, v)) in [(b, c), (c, a), (a, b)].into_iter().enumerate() {
            let key = edge_key(u, v, n);
            row[i] = key;
            if let std::collections::hash_map::Entry::Vacant(e) = first.entry(key) {
                e.insert(t);
            } else if let std::collections::hash_map::Entry::Vacant(e) = second.entry(key) {
                e.insert(t);
            } else {
                many.insert(key);
            }
        }
        keys.push(row);
    }
    let limit = angle_degrees.to_radians().cos();
    keys.iter().enumerate().map(|(t, row)| {
        let mut bits = 0u8;
        let f = faces[t];
        let fl = super::geometry::length(f);
        for (i, key) in row.iter().enumerate() {
            let Some(&other) = second.get(key) else {
                bits |= 1 << i;
                continue;
            };
            if many.contains(key) {
                bits |= 1 << i;
                continue;
            }
            let other = if first[key] != t { first[key] } else { other };
            let g = faces[other];
            let gl = super::geometry::length(g);
            if fl > 0.0 && gl > 0.0 && super::geometry::dot(f, g) / (fl * gl) < limit {
                bits |= 1 << i;
            }
        }
        bits
    }).collect()
}
