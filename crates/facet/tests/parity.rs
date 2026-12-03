//! rust answers = python facet answers (fixtures from `tools/facet_fixtures.py`)

use facet::application::models::ModelService;
use facet::application::ports::MeshReader;
use facet::application::records::SnapKind;
use facet::domain::mesh::{check_health, feature_edges, smooth_normals, solid_properties, weld};
use facet::infrastructure::mesh_files::MeshFiles;
use facet::infrastructure::settings::MemorySettings;
use serde_json::Value;
use std::sync::Arc;

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn answers() -> Value {
    serde_json::from_slice(&std::fs::read(dir().join("answers.json")).unwrap()).unwrap()
}

fn close(a: f64, b: f64, tol: f64, what: &str) {
    let scale = a.abs().max(b.abs()).max(1.0);
    assert!((a - b).abs() <= tol * scale, "{what}: rust {a} python {b}");
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn every_format_reads_like_python() {
    let all = answers();
    for (name, want) in all["files"].as_object().unwrap() {
        let path = dir().join(name);
        let mesh = MeshFiles.read(path.to_str().unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(mesh.triangle_count() as u64, want["triangles"].as_u64().unwrap(), "{name} triangles");
        for (i, v) in want["first"].as_array().unwrap().iter().enumerate() {
            close(mesh.positions[i] as f64, f(v), 1e-6, &format!("{name} first[{i}]"));
        }
        assert_eq!(mesh.unit_hint.as_deref(), want["unit_hint"].as_str(), "{name} unit");
        match want["colors"].as_array() {
            None => assert!(mesh.colors.is_none(), "{name} colours"),
            Some(c) => {
                let ours = mesh.colors.as_ref().unwrap_or_else(|| panic!("{name}: no colours"));
                assert_eq!(ours.len() as u64, want["color_count"].as_u64().unwrap(), "{name} colour count");
                let head: Vec<u64> = ours.iter().take(27).map(|&b| b as u64).collect();
                let python: Vec<u64> = c.iter().map(|v| v.as_u64().unwrap()).collect();
                assert_eq!(head, python, "{name} colours");
            }
        }
    }
}

#[test]
fn volume_health_shading_like_python() {
    let all = answers();
    for (name, want) in all["files"].as_object().unwrap() {
        let mesh = MeshFiles.read(dir().join(name).to_str().unwrap()).unwrap();
        let solid = solid_properties(&mesh);
        close(solid.volume, f(&want["volume"]), 1e-9, &format!("{name} volume"));
        close(solid.area, f(&want["area"]), 1e-9, &format!("{name} area"));
        for k in 0..3 {
            close(solid.centroid[k], f(&want["centroid"][k]), 1e-9, &format!("{name} centroid"));
        }
        let top = weld(&mesh);
        let h = check_health(&top);
        let hw = &want["health"];
        assert_eq!([h.vertices, h.shells, h.open_edges, h.non_manifold_edges, h.degenerate].map(|x| x as u64),
                   [0, 1, 2, 3, 4].map(|i| hw[i].as_u64().unwrap()), "{name} health");
        assert_eq!(h.watertight, hw[5].as_bool().unwrap(), "{name} watertight");
        let normals = smooth_normals(&mesh, &top, 50.0);
        for k in 0..3 {
            let sum: f64 = normals.iter().skip(k).step_by(3).map(|&x| x as f64).sum();
            close(sum, f(&want["normals_sum"][k]), 1e-4, &format!("{name} normals sum"));
        }
        for (i, v) in want["normals_head"].as_array().unwrap().iter().enumerate() {
            close(normals[i] as f64, f(v), 1e-5, &format!("{name} normal {i}"));
        }
        let edges = feature_edges(&mesh, &top, 30.0);
        let bits: u64 = edges.iter().map(|e| e.count_ones() as u64).sum();
        assert_eq!(bits, want["edge_bits"].as_u64().unwrap(), "{name} edge bits");
        if let Some(list) = want["edges"].as_array() {
            let python: Vec<u8> = list.iter().map(|v| v.as_u64().unwrap() as u8).collect();
            assert_eq!(edges, python, "{name} edges");
        }
    }
}

#[test]
fn snapping_like_python() {
    let all = answers();
    for (name, want) in all["files"].as_object().unwrap() {
        let mut service = ModelService::new(Arc::new(MeshFiles), Box::new(MemorySettings::default()));
        service.open(dir().join(name).to_str().unwrap()).unwrap();
        for s in want["snaps"].as_array().unwrap() {
            let v3 = |v: &Value| [f(&v[0]), f(&v[1]), f(&v[2])];
            let got = service.snap(s["triangle"].as_u64().unwrap() as usize, v3(&s["origin"]), v3(&s["direction"]), f(&s["radius"]), true, true).unwrap();
            let kind = match got.kind {
                SnapKind::Corner => "corner",
                SnapKind::Edge => "edge",
                SnapKind::Surface => "surface",
            };
            assert_eq!(kind, s["kind"].as_str().unwrap(), "{name} snap kind");
            for k in 0..3 {
                close(got.point[k], f(&s["point"][k]), 1e-7, &format!("{name} snap point"));
            }
        }
    }
}

#[test]
fn measurements_like_python() {
    let all = answers();
    let service = ModelService::new(Arc::new(MeshFiles), Box::new(MemorySettings::default()));
    let check = |got: facet::application::records::MeasurementRecord, want: &Value| {
        for (v, w) in got.values.iter().zip(want.as_array().unwrap()) {
            assert_eq!(v.label, w[0].as_str().unwrap());
            close(v.value, f(&w[1]), 1e-12, v.label);
        }
    };
    check(service.measure_distance([0.0, 0.0, 0.0], [3.0, -4.0, 12.0]), &all["measures"]["distance"]);
    check(service.measure_angle([1.0, 0.0, 0.0], [0.0; 3], [1.0, 1.0, 0.0]).unwrap(), &all["measures"]["angle"]);
    check(service.measure_circle([6.0, 0.0, 2.0], [0.0, 6.0, 2.0], [-6.0, 0.0, 2.0]).unwrap(), &all["measures"]["circle"]);
    close(service.weight(24000.0, "mm", "PETG"), f(&all["measures"]["weight"]), 1e-12, "weight");
}

#[test]
fn samples_are_the_same_stl_bytes() {
    let ours = facet::demo::stl_bytes(&facet::demo::bracket(), "Facet sample: plate, 60 x 40 x 8 mm, hole 12 mm");
    assert_eq!(ours, std::fs::read(dir().join("bracket.stl")).unwrap(), "bracket");
    let ours = facet::demo::stl_bytes(&facet::demo::vase(), "Facet sample: vase");
    assert_eq!(ours, std::fs::read(dir().join("vase.stl")).unwrap(), "vase");
}

#[test]
fn picking_finds_the_front_face() {
    let mut service = ModelService::new(Arc::new(MeshFiles), Box::new(MemorySettings::default()));
    service.open(dir().join("bracket.stl").to_str().unwrap()).unwrap();
    // straight down onto the plate, away from the hole: top face at z = 8
    let (tri, t) = service.pick([20.0, 10.0, 100.0], [0.0, 0.0, -1.0], None).unwrap();
    assert!((t - 92.0).abs() < 1e-4, "{t}");
    let [a, b, c] = service.corners(tri).unwrap();
    assert!([a, b, c].iter().all(|p| (p[2] - 8.0).abs() < 1e-6));
    // through the hole: the far wall, or nothing
    assert!(service.pick([0.0, 0.0, 100.0], [0.0, 0.0, -1.0], None).is_none());
    // section keeps z <= 4: the hit is the bottom face
    let (_, t) = service.pick([20.0, 10.0, 100.0], [0.0, 0.0, -1.0], Some([0.0, 0.0, 1.0, 4.0])).unwrap();
    assert!((t - 100.0).abs() < 1e-4, "{t}");
}
