"""Writes crates/facet/tests/fixtures/* from the Python Facet (../facet): models in every format and what Facet says
about them (size, volume, mesh check, shading data, snapping, measurements). The Rust port must say the same.

    ../facet/.venv/bin/python tools/facet_fixtures.py        (from suite-rs; no Qt needed)
"""
import io
import json
import struct
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "facet"))

from facet import demo  # noqa: E402
from facet.application.models import ModelService  # noqa: E402
from facet.domain.mesh import check_health, feature_edges, smooth_normals, solid_properties, weld  # noqa: E402
from facet.infrastructure.mesh_files import MeshFiles  # noqa: E402
from facet.infrastructure.settings import MemorySettings  # noqa: E402

OUT = HERE / "crates" / "facet" / "tests" / "fixtures"


def small_files():
    """A unit tetra-ish shape in each format, with colours where the format has them."""
    (OUT / "cube.obj").write_text(
        "mtllib cube.mtl\n"
        "v 0 0 0\nv 10 0 0\nv 10 10 0\nv 0 10 0\nv 0 0 10\nv 10 0 10\nv 10 10 10 1 0 0\nv 0 10 10\n"
        "usemtl red\n"
        "f 1 3 2\nf 1 4 3\nf 5 6 7 8\n"
        "usemtl none\n"
        "f 1 2 6 5\nf 2 3 7 6\nf 3/1 4/1 8/1 7/1\nf -8 -4 -1 -5\n", encoding="utf-8")
    (OUT / "cube.mtl").write_text("newmtl red\nKd 0.8 0.1 0.1\n", encoding="utf-8")
    ply_vertices = [(0, 0, 0), (2, 0, 0), (0, 3, 0), (0, 0, 4)]
    faces = [(0, 2, 1), (0, 1, 3), (1, 2, 3), (0, 3, 2)]
    text = ("ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\n"
            "property uchar red\nproperty uchar green\nproperty uchar blue\nelement face 4\n"
            "property list uchar int vertex_indices\nend_header\n")
    text += "".join(f"{x} {y} {z} {i * 60} 100 200\n" for i, (x, y, z) in enumerate(ply_vertices))
    text += "".join(f"3 {a} {b} {c}\n" for a, b, c in faces)
    (OUT / "tetra_ascii.ply").write_text(text, encoding="ascii")
    head = ("ply\nformat binary_big_endian 1.0\nelement vertex 4\nproperty double x\nproperty double y\nproperty double z\n"
            "element face 4\nproperty list uchar uint vertex_index\nend_header\n").encode()
    body = b"".join(struct.pack(">ddd", *v) for v in ply_vertices)
    body += b"".join(struct.pack(">BIII", 3, *f) for f in faces)
    (OUT / "tetra_binary.ply").write_bytes(head + body)
    model = ('<?xml version="1.0" encoding="UTF-8"?>\n<model unit="centimeter" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">'
             '<resources><object id="1" type="model"><mesh><vertices>'
             + "".join(f'<vertex x="{x}" y="{y}" z="{z}"/>' for x, y, z in ply_vertices)
             + '</vertices><triangles>' + "".join(f'<triangle v1="{a}" v2="{b}" v3="{c}"/>' for a, b, c in faces)
             + '</triangles></mesh></object><object id="2" type="model"><components><component objectid="1" transform="1 0 0 0 1 0 0 0 1 5 0 0"/>'
             '</components></object></resources><build><item objectid="2" transform="2 0 0 0 2 0 0 0 2 0 0 1"/><item objectid="1"/></build></model>')
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as z:
        z.writestr("3D/3dmodel.model", model)
    (OUT / "tetra.3mf").write_bytes(buffer.getvalue())
    (OUT / "tetra_ascii.stl").write_text(
        "solid t\n" + "".join(
            "facet normal 0 0 0\n outer loop\n" + "".join(f"  vertex {ply_vertices[i][0]:.1f} {ply_vertices[i][1]}e0 {ply_vertices[i][2]}\n"
                                                         for i in f) + " endloop\nendfacet\n" for f in faces) + "endsolid t\n",
        encoding="ascii")
    # binary stl with magics colours on half the faces + 1
    out = bytearray(b"colour test".ljust(80, b" ")) + struct.pack("<I", len(faces))
    for k, f in enumerate(faces):
        colour = 0x8000 | (31 << 10) | (k * 5 << 5) | 3 if k < 3 else 0
        out += struct.pack("<12fH", 0, 0, 0, *[c for i in f for c in ply_vertices[i]], colour)
    (OUT / "tetra_colour.stl").write_bytes(bytes(out))


def describe(path: Path) -> dict:
    files = MeshFiles()
    mesh = files.read(str(path))
    service = ModelService(files, MemorySettings())
    record = service.open(str(path))
    solid = solid_properties(mesh)
    top = weld(mesh)
    health = check_health(mesh, top)
    normals = smooth_normals(mesh, top)
    edges = feature_edges(mesh, top)
    lo, hi = record.bounds_min, record.bounds_max
    centre = [(a + b) / 2 for a, b in zip(lo, hi)]
    snaps = []
    for k in range(0, mesh.triangle_count, max(1, mesh.triangle_count // 7)):
        a, b, c = mesh.triangle(k)
        target = [(a[i] * 0.6 + b[i] * 0.3 + c[i] * 0.1) for i in range(3)]
        origin = [centre[i] + (hi[i] - lo[i] + 1) * 2 for i in range(3)]
        direction = [target[i] - origin[i] for i in range(3)]
        n = sum(d * d for d in direction) ** 0.5
        direction = [d / n for d in direction]
        for radius in (0.0, 0.5, 5.0):
            s = service.snap(k, tuple(origin), tuple(direction), radius)
            snaps.append({"triangle": k, "origin": origin, "direction": direction, "radius": radius, "point": list(s.point), "kind": s.kind})
    return {
        "triangles": mesh.triangle_count, "colors": None if mesh.colors is None else list(mesh.colors[:27]),
        "color_count": 0 if mesh.colors is None else len(mesh.colors), "unit_hint": mesh.unit_hint,
        "first": list(mesh.positions[:9]), "bounds": [list(lo), list(hi)],
        "volume": solid.volume, "area": solid.area, "centroid": list(solid.centroid),
        "health": [health.vertices, health.shells, health.open_edges, health.non_manifold_edges, health.degenerate, health.watertight],
        "normals_sum": [sum(normals[i::3]) for i in range(3)], "normals_head": list(normals[:18]),
        "edges": list(edges) if len(edges) <= 2000 else None, "edge_bits": sum(bin(e).count("1") for e in edges),
        "snaps": snaps,
    }


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    demo.write_stl(OUT / "bracket.stl", demo.bracket(), "Facet sample: plate, 60 x 40 x 8 mm, hole 12 mm")
    demo.write_stl(OUT / "vase.stl", demo.vase(), "Facet sample: vase")
    small_files()
    answers = {p.name: describe(p) for p in sorted(OUT.iterdir()) if p.suffix in (".stl", ".obj", ".ply", ".3mf")}
    service = ModelService(MeshFiles(), MemorySettings())
    measures = {
        "distance": [[v.label, v.value] for v in service.measure_distance((0, 0, 0), (3, -4, 12)).values],
        "angle": [[v.label, v.value] for v in service.measure_angle((1, 0, 0), (0, 0, 0), (1, 1, 0)).values],
        "circle": [[v.label, v.value] for v in service.measure_circle((6, 0, 2), (0, 6, 2), (-6, 0, 2)).values],
        "weight": service.weight(24000.0, "mm", "PETG"),
    }
    (OUT / "answers.json").write_text(json.dumps({"files": answers, "measures": measures}, indent=1), encoding="utf-8")
    print(f"{len(answers)} models")


if __name__ == "__main__":
    main()
