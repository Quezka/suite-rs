//! 2 sample models as binary stl: a precise part + an organic shape (= python `demo.py`, same triangles)

pub type Tri = [[f64; 3]; 3];

pub fn stl_bytes(triangles: &[Tri], name: &str) -> Vec<u8> {
    let mut out: Vec<u8> = name.bytes().map(|b| if b.is_ascii() { b } else { b'?' }).take(80).collect();
    out.resize(80, b' ');
    out.extend((triangles.len() as u32).to_le_bytes());
    for [a, b, c] in triangles {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let len = if len == 0.0 { 1.0 } else { len };
        for x in n.iter().map(|x| x / len).chain(a.iter().copied()).chain(b.iter().copied()).chain(c.iter().copied()) {
            out.extend((x as f32).to_le_bytes());
        }
        out.extend([0, 0]);
    }
    out
}

/// plate with a round hole, to the millimetre: width x depth x thickness
pub fn bracket() -> Vec<Tri> {
    let (width, depth, thickness, hole, steps) = (60.0f64, 40.0f64, 8.0, 12.0, 96usize);
    let two_pi = 2.0 * std::f64::consts::PI;
    let corners: Vec<f64> = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].iter()
        .map(|(sx, sy)| (sy * depth / 2.0).atan2(sx * width / 2.0).rem_euclid(two_pi)).collect();
    let mut angles: Vec<f64> = (0..steps).map(|i| two_pi * i as f64 / steps as f64).chain(corners).collect();
    angles.sort_by(f64::total_cmp);
    let steps = angles.len();
    let (mut outer, mut inner) = (vec![], vec![]);
    for t in &angles {
        let (c, s) = (t.cos(), t.sin());
        let kx = if c.abs() > 1e-12 { width / 2.0 / c.abs() } else { f64::INFINITY };
        let ky = if s.abs() > 1e-12 { depth / 2.0 / s.abs() } else { f64::INFINITY };
        let k = kx.min(ky);
        outer.push((c * k, s * k));
        inner.push((c * hole / 2.0, s * hole / 2.0));
    }
    let (z0, z1) = (0.0, thickness);
    let mut tris = vec![];
    for i in 0..steps {
        let j = (i + 1) % steps;
        let (o0, o1, i0, i1) = (outer[i], outer[j], inner[i], inner[j]);
        let p = |q: (f64, f64), z: f64| [q.0, q.1, z];
        tris.extend([[p(o0, z1), p(o1, z1), p(i1, z1)], [p(o0, z1), p(i1, z1), p(i0, z1)],
                     [p(o0, z0), p(i1, z0), p(o1, z0)], [p(o0, z0), p(i0, z0), p(i1, z0)]]);
        tris.extend([[p(o0, z0), p(o1, z0), p(o1, z1)], [p(o0, z0), p(o1, z1), p(o0, z1)],
                     [p(i0, z0), p(i1, z1), p(i1, z0)], [p(i0, z0), p(i0, z1), p(i1, z1)]]);
    }
    tris
}

/// smooth closed vase (surface of revolution)
pub fn vase() -> Vec<Tri> {
    let (height, steps, rings) = (90.0f64, 72usize, 60usize);
    let pi = std::f64::consts::PI;
    let radius = |u: f64| 18.0 + 14.0 * (u * pi * 1.6 + 0.4).sin() * (1.0 - u * 0.4) + 10.0 * (u * pi).sin();
    let mut profile = vec![(0.0, 0.0)];
    profile.extend((0..=rings).map(|k| (radius(k as f64 / rings as f64).max(0.5), height * k as f64 / rings as f64)));
    profile.push((0.0, height));
    let mut tris = vec![];
    for a in 0..profile.len() - 1 {
        let ((r0, z0), (r1, z1)) = (profile[a], profile[a + 1]);
        for i in 0..steps {
            let (t0, t1) = (2.0 * pi * i as f64 / steps as f64, 2.0 * pi * (i + 1) as f64 / steps as f64);
            let p00 = [r0 * t0.cos(), r0 * t0.sin(), z0];
            let p01 = [r0 * t1.cos(), r0 * t1.sin(), z0];
            let p10 = [r1 * t0.cos(), r1 * t0.sin(), z1];
            let p11 = [r1 * t1.cos(), r1 * t1.sin(), z1];
            if r0 == 0.0 {
                tris.push(if z1 == z0 { [p00, p11, p10] } else { [p00, p01, p11] });
                continue;
            }
            if r1 == 0.0 {
                tris.push([p00, p01, p10]);
                continue;
            }
            tris.extend([[p00, p01, p11], [p00, p11, p10]]);
        }
    }
    tris
}

/// write both into `folder` -> paths
pub fn write_samples(folder: &std::path::Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    std::fs::create_dir_all(folder)?;
    let paths = vec![folder.join("bracket.stl"), folder.join("vase.stl")];
    std::fs::write(&paths[0], stl_bytes(&bracket(), "Facet sample: plate, 60 x 40 x 8 mm, hole 12 mm"))?;
    std::fs::write(&paths[1], stl_bytes(&vase(), "Facet sample: vase"))?;
    Ok(paths)
}
