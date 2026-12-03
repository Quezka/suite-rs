//! orbiting camera, z up like stl + 3d printing (= python `presentation/camera.py`) ; matrices for wgpu (depth 0..1)

pub type V3 = [f64; 3];

/// column-major 4x4
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [[f64; 4]; 4]);

impl Mat4 {
    pub fn identity() -> Self {
        let mut m = [[0.0; 4]; 4];
        for (i, row) in m.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        Mat4(m)
    }
    pub fn mul(&self, o: &Mat4) -> Mat4 {
        let mut r = [[0.0; 4]; 4];
        for c in 0..4 {
            for row in 0..4 {
                r[c][row] = (0..4).map(|k| self.0[k][row] * o.0[c][k]).sum();
            }
        }
        Mat4(r)
    }
    pub fn apply(&self, v: [f64; 4]) -> [f64; 4] {
        let mut r = [0.0; 4];
        for (row, out) in r.iter_mut().enumerate() {
            *out = (0..4).map(|k| self.0[k][row] * v[k]).sum();
        }
        r
    }
    pub fn to_f32(&self) -> [[f32; 4]; 4] {
        self.0.map(|c| c.map(|x| x as f32))
    }
    pub fn inverse(&self) -> Option<Mat4> {
        // gauss-jordan on row-major copy
        let mut a = [[0.0f64; 8]; 4];
        for r in 0..4 {
            for c in 0..4 {
                a[r][c] = self.0[c][r];
            }
            a[r][4 + r] = 1.0;
        }
        for col in 0..4 {
            let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
            if a[pivot][col].abs() < 1e-15 {
                return None;
            }
            a.swap(col, pivot);
            let p = a[col][col];
            for v in a[col].iter_mut() {
                *v /= p;
            }
            for r in 0..4 {
                if r != col {
                    let f = a[r][col];
                    for c in 0..8 {
                        a[r][c] -= f * a[col][c];
                    }
                }
            }
        }
        let mut m = [[0.0; 4]; 4];
        for r in 0..4 {
            for c in 0..4 {
                m[c][r] = a[r][4 + c];
            }
        }
        Some(Mat4(m))
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    if n > 0.0 { [a[0] / n, a[1] / n, a[2] / n] } else { a }
}

fn look_at(eye: V3, centre: V3, up: V3) -> Mat4 {
    let f = norm(sub(centre, eye));
    let s = norm(cross(f, up));
    let u = cross(s, f);
    Mat4([[s[0], u[0], -f[0], 0.0], [s[1], u[1], -f[1], 0.0], [s[2], u[2], -f[2], 0.0], [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0]])
}

fn perspective(fov_deg: f64, aspect: f64, near: f64, far: f64) -> Mat4 {
    let f = 1.0 / (fov_deg.to_radians() / 2.0).tan();
    Mat4([[f / aspect, 0.0, 0.0, 0.0], [0.0, f, 0.0, 0.0], [0.0, 0.0, far / (near - far), -1.0], [0.0, 0.0, near * far / (near - far), 0.0]])
}

fn ortho(l: f64, r: f64, b: f64, t: f64, n: f64, f: f64) -> Mat4 {
    Mat4([[2.0 / (r - l), 0.0, 0.0, 0.0], [0.0, 2.0 / (t - b), 0.0, 0.0], [0.0, 0.0, 1.0 / (n - f), 0.0],
          [-(r + l) / (r - l), -(t + b) / (t - b), n / (n - f), 1.0]])
}

/// name -> (yaw, pitch) degrees
pub const VIEWS: [(&str, f64, f64); 7] = [("front", 0.0, 0.0), ("back", 180.0, 0.0), ("left", 90.0, 0.0), ("right", -90.0, 0.0), ("top", 0.0, 89.9),
                                          ("bottom", 0.0, -89.9), ("iso", -35.0, 30.0)];

#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub centre: V3,
    /// half bounding diagonal
    pub radius: f64,
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub orthographic: bool,
    pub aspect: f64,
}

pub const FOV: f64 = 40.0;

impl Default for Camera {
    fn default() -> Self {
        Camera { centre: [0.0; 3], radius: 1.0, distance: 3.0, yaw: -35.0, pitch: 30.0, orthographic: false, aspect: 1.0 }
    }
}

impl Camera {
    pub fn frame(&mut self, lo: V3, hi: V3) {
        self.centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        self.radius = (dot(sub(hi, lo), sub(hi, lo)).sqrt() / 2.0).max(1e-6);
        self.distance = self.radius / (FOV / 2.0).to_radians().sin() * 1.05;
    }

    pub fn look_from(&mut self, name: &str) {
        if let Some((_, y, p)) = VIEWS.iter().find(|(n, _, _)| *n == name) {
            self.yaw = *y;
            self.pitch = *p;
        }
    }

    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw += dx * 0.4;
        self.pitch = (self.pitch + dy * 0.4).clamp(-89.9, 89.9);
    }

    pub fn eye(&self) -> V3 {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        let off = [-yaw.sin() * pitch.cos(), -yaw.cos() * pitch.cos(), pitch.sin()];
        [self.centre[0] + off[0] * self.distance, self.centre[1] + off[1] * self.distance, self.centre[2] + off[2] * self.distance]
    }

    pub fn view_matrix(&self) -> Mat4 {
        let mut up = [0.0, 0.0, 1.0];
        if self.pitch.abs() > 89.0 {
            let yaw = self.yaw.to_radians();
            let k = if self.pitch > 0.0 { 1.0 } else { -1.0 };
            up = [yaw.sin() * k, yaw.cos() * k, 0.0];
        }
        look_at(self.eye(), self.centre, up)
    }

    pub fn right_up(&self) -> (V3, V3) {
        let inv = self.view_matrix().inverse().unwrap_or(Mat4::identity());
        let r = inv.apply([1.0, 0.0, 0.0, 0.0]);
        let u = inv.apply([0.0, 1.0, 0.0, 0.0]);
        ([r[0], r[1], r[2]], [u[0], u[1], u[2]])
    }

    /// mouse drag => model follows cursor
    pub fn pan(&mut self, dx: f64, dy: f64, height_px: f64) {
        let (right, up) = self.right_up();
        let per_px = self.visible_height() / height_px.max(1.0);
        for k in 0..3 {
            self.centre[k] += -right[k] * dx * per_px + up[k] * dy * per_px;
        }
    }

    pub fn visible_height(&self) -> f64 {
        2.0 * self.distance * (FOV / 2.0).to_radians().tan()
    }

    pub fn zoom(&mut self, factor: f64) {
        self.distance = (self.distance / factor).clamp(self.radius * 0.02, self.radius * 200.0);
    }

    pub fn clip_planes(&self) -> (f64, f64) {
        let near = (self.distance - self.radius * 1.5).max(self.radius * 0.01);
        (near, self.distance + self.radius * 3.0)
    }

    pub fn projection_matrix(&self) -> Mat4 {
        let (near, far) = self.clip_planes();
        if self.orthographic {
            let h = self.visible_height() / 2.0;
            // python: ortho(-far, far); depth 0..1 here, same reach
            ortho(-h * self.aspect, h * self.aspect, -h, h, -far, far)
        } else {
            perspective(FOV, self.aspect, near, far)
        }
    }

    pub fn mvp(&self) -> Mat4 {
        self.projection_matrix().mul(&self.view_matrix())
    }

    /// pixel (x, y from top-left) + depth 0..1 of a model point ; none behind
    pub fn project(&self, p: V3, w: f64, h: f64) -> Option<(f64, f64, f64)> {
        let c = self.mvp().apply([p[0], p[1], p[2], 1.0]);
        if c[3] == 0.0 {
            return None;
        }
        let (x, y, z) = (c[0] / c[3], c[1] / c[3], c[2] / c[3]);
        Some(((x + 1.0) / 2.0 * w, (1.0 - y) / 2.0 * h, z))
    }

    /// line through a pixel: (origin, unit direction), model space
    pub fn ray(&self, px: f64, py: f64, w: f64, h: f64) -> (V3, V3) {
        let (x, y) = (px / w * 2.0 - 1.0, 1.0 - py / h * 2.0);
        let inv = self.mvp().inverse().unwrap_or(Mat4::identity());
        let n = inv.apply([x, y, 0.0, 1.0]);
        let f = inv.apply([x, y, 1.0, 1.0]);
        let n3 = [n[0] / n[3], n[1] / n[3], n[2] / n[3]];
        let f3 = [f[0] / f[3], f[1] / f[3], f[2] / f[3]];
        (n3, norm(sub(f3, n3)))
    }
}

/// round grid spacing (1|2|5 x 10^n) for ~8 cells
pub fn nice_step(extent: f64) -> f64 {
    let raw = extent / 8.0;
    if raw <= 0.0 {
        return 1.0;
    }
    let power = 10f64.powf(raw.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if raw <= m * power {
            return m * power;
        }
    }
    10.0 * power
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_and_ray_agree() {
        let mut c = Camera::default();
        c.frame([0.0; 3], [10.0, 10.0, 10.0]);
        c.aspect = 1.5;
        let (x, y, z) = c.project([5.0, 5.0, 5.0], 600.0, 400.0).unwrap();
        assert!((x - 300.0).abs() < 1e-6 && (y - 200.0).abs() < 1e-6 && (0.0..1.0).contains(&z));
        let (o, d) = c.ray(300.0, 200.0, 600.0, 400.0);
        let to_centre = norm(sub([5.0, 5.0, 5.0], o));
        assert!(dot(to_centre, d) > 0.999999);
        assert_eq!(nice_step(80.0), 10.0);
        assert_eq!(nice_step(120.0), 20.0);
    }
}
