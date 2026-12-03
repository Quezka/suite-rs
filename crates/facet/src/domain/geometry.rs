//! vectors + exact geometry behind picking + measuring (= python `domain/geometry.py`) ; model units

pub type Vec3 = [f64; 3];

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: Vec3, k: f64) -> Vec3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn length(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}
pub fn distance(a: Vec3, b: Vec3) -> f64 {
    length(sub(a, b))
}
pub fn normalized(a: Vec3) -> Vec3 {
    let n = length(a);
    if n > 0.0 { scale(a, 1.0 / n) } else { [0.0; 3] }
}
pub fn midpoint(a: Vec3, b: Vec3) -> Vec3 {
    scale(add(a, b), 0.5)
}

/// angle (degrees) @ `vertex` between directions to `a` + `b`
pub fn angle_at(vertex: Vec3, a: Vec3, b: Vec3) -> f64 {
    let (u, v) = (sub(a, vertex), sub(b, vertex));
    let (nu, nv) = (length(u), length(v));
    if nu == 0.0 || nv == 0.0 {
        return 0.0;
    }
    (dot(u, v) / (nu * nv)).clamp(-1.0, 1.0).acos().to_degrees()
}

/// centre + radius of circle through 3 points ; none = in a line
pub fn circle_through(a: Vec3, b: Vec3, c: Vec3) -> Option<(Vec3, f64)> {
    let (ab, ac) = (sub(b, a), sub(c, a));
    let n = cross(ab, ac);
    let n2 = dot(n, n);
    if n2 < 1e-18 {
        return None;
    }
    let t = scale(cross(n, ab), dot(ac, ac));
    let u = scale(cross(ac, n), dot(ab, ab));
    let offset = scale(add(t, u), 1.0 / (2.0 * n2));
    Some((add(a, offset), length(offset)))
}

/// möller–trumbore: distance along ray ; none = miss (either side hits)
pub fn ray_triangle(origin: Vec3, direction: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f64> {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let p = cross(direction, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-18 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(origin, a);
    let u = dot(s, p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(direction, q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = dot(e2, q) * inv;
    (t >= 0.0).then_some(t)
}

pub fn closest_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = sub(b, a);
    let denom = dot(ab, ab);
    if denom == 0.0 {
        return a;
    }
    let t = (dot(sub(p, a), ab) / denom).clamp(0.0, 1.0);
    add(a, scale(ab, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_and_angle() {
        let (c, r) = circle_through([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]).unwrap();
        assert!(length(c) < 1e-12 && (r - 1.0).abs() < 1e-12);
        assert!((angle_at([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]) - 90.0).abs() < 1e-9);
        assert!(circle_through([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]).is_none());
    }
}
