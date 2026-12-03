//! model files -> mesh: stl (binary + text), obj (+ mtl colours), ply (ascii + binary), 3mf (= python `infrastructure/mesh_files.py`)
//! only triangles + colours kept ; facet works normals out itself

use std::path::Path;

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::MeshReader;
use crate::domain::mesh::Mesh;

pub const MODEL_EXTENSIONS: [&str; 4] = ["stl", "obj", "ply", "3mf"];

fn bad(text: &str) -> AppError {
    AppError::FileFormat(text.into())
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

// ---- stl ----

pub fn read_stl(data: &[u8], name: &str) -> AppResult<Mesh> {
    let solid = data.len() >= 5 && data[..5].eq_ignore_ascii_case(b"solid");
    if data.len() >= 84 {
        let count = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        let need = 84usize.saturating_add(50usize.saturating_mul(count));
        if data.len() == need || (!solid && data.len() >= need) {
            return Ok(binary_stl(data, count, name));
        }
    }
    let head = &data[..data.len().min(4096)];
    if solid || head.windows(6).any(|w| w == b"vertex") {
        return ascii_stl(data, name);
    }
    Err(bad("This doesn't look like an STL file."))
}

fn binary_stl(data: &[u8], count: usize, name: &str) -> Mesh {
    let mut positions = Vec::with_capacity(count * 9);
    let (mut low, mut high) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for i in 0..count {
        let start = 84 + 50 * i + 12;
        for k in 0..9 {
            positions.push(f32::from_le_bytes(data[start + 4 * k..start + 4 * k + 4].try_into().unwrap()));
        }
        low.push(data[84 + 50 * i + 48]);
        high.push(data[84 + 50 * i + 49]);
    }
    let colors = if low.iter().any(|&b| b != 0) || high.iter().any(|&b| b != 0) { stl_colors(&low, &high) } else { None };
    Mesh { positions, colors, name: name.into(), unit_hint: None }
}

/// magics-style: bit 15 = colour given, then 5 bits each b g r
fn stl_colors(low: &[u8], high: &[u8]) -> Option<Vec<u8>> {
    let valid = high.iter().filter(|&&h| h & 0x80 != 0).count();
    if (valid as f64) < high.len() as f64 / 2.0 {
        return None;
    }
    let mut out = Vec::with_capacity(low.len() * 9);
    for (&lo, &hi) in low.iter().zip(high) {
        let value = lo as u32 | (hi as u32) << 8;
        let rgb = if value & 0x8000 != 0 {
            let (r, g, b) = ((value >> 10) & 31, (value >> 5) & 31, value & 31);
            [(r * 255 / 31) as u8, (g * 255 / 31) as u8, (b * 255 / 31) as u8]
        } else {
            [200, 200, 200]
        };
        for _ in 0..3 {
            out.extend_from_slice(&rgb);
        }
    }
    Some(out)
}

/// `[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?` at the start of `s` -> (value, length)
fn number(s: &str) -> Option<(f64, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > start
    };
    let int = digits(&mut i);
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let frac = digits(&mut i);
        if !int && !frac {
            return None;
        }
    } else if !int {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > start {
            i = j;
        }
    }
    s[..i].parse().ok().map(|v| (v, i))
}

fn ascii_stl(data: &[u8], name: &str) -> AppResult<Mesh> {
    let text = String::from_utf8_lossy(data);
    let lower = text.to_ascii_lowercase();
    let mut positions = vec![];
    let mut from = 0;
    while let Some(at) = lower[from..].find("vertex") {
        let start = from + at + 6;
        from = start;
        // `vertex\s+N\s+N\s+N`
        let mut rest = &text[start..];
        let mut triple = [0f32; 3];
        let mut ok = true;
        for slot in triple.iter_mut() {
            let trimmed = rest.trim_start();
            if trimmed.len() == rest.len() {
                ok = false;
                break;
            }
            match number(trimmed) {
                Some((v, n)) => {
                    *slot = v as f32;
                    rest = &trimmed[n..];
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            positions.extend_from_slice(&triple);
        }
    }
    if positions.is_empty() || positions.len() % 9 != 0 {
        return Err(bad("This STL file is damaged or empty."));
    }
    Ok(Mesh { positions, colors: None, name: name.into(), unit_hint: None })
}

// ---- obj ----

fn channel(c: &str) -> Option<u8> {
    let v: f64 = c.parse().ok()?;
    Some((v * 255.0).round_ties_even().clamp(0.0, 255.0) as u8)
}

pub fn read_obj(text: &str, mtl: &dyn Fn(&str) -> Option<String>, name: &str) -> AppResult<Mesh> {
    let materials = read_mtl(text, mtl);
    let mut vertices: Vec<[f32; 3]> = vec![];
    let mut vertex_colors: Vec<Option<[u8; 3]>> = vec![];
    let mut current: Option<[u8; 3]> = None;
    let mut positions = vec![];
    let mut colors = vec![];
    let mut any_color = false;
    let damaged = || bad("This OBJ file is damaged.");
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("v ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let f = |i: usize| parts.get(i).and_then(|p| p.parse::<f32>().ok());
            match (f(0), f(1), f(2)) {
                (Some(x), Some(y), Some(z)) => vertices.push([x, y, z]),
                _ => return Err(damaged()),
            }
            if parts.len() >= 6 {
                match (channel(parts[3]), channel(parts[4]), channel(parts[5])) {
                    (Some(r), Some(g), Some(b)) => {
                        vertex_colors.push(Some([r, g, b]));
                        any_color = true;
                    }
                    _ => vertex_colors.push(None),
                }
            } else {
                vertex_colors.push(None);
            }
        } else if line.starts_with("usemtl") {
            current = line.split_once(char::is_whitespace).and_then(|(_, n)| materials.iter().find(|(k, _)| k == n.trim()).map(|(_, c)| *c));
        } else if let Some(rest) = line.strip_prefix("f ") {
            let mut corners = vec![];
            for token in rest.split_whitespace() {
                let index: i64 = token.split('/').next().unwrap_or("").parse().map_err(|_| damaged())?;
                corners.push(if index > 0 { index - 1 } else { vertices.len() as i64 + index });
            }
            for k in 1..corners.len().saturating_sub(1) {
                for c in [corners[0], corners[k], corners[k + 1]] {
                    let v = usize::try_from(c).ok().and_then(|c| vertices.get(c)).ok_or_else(damaged)?;
                    positions.extend_from_slice(v);
                    let colour = vertex_colors[c as usize].or(current).unwrap_or([200, 200, 200]);
                    colors.extend_from_slice(&colour);
                    if current.is_some() {
                        any_color = true;
                    }
                }
            }
        }
    }
    if positions.is_empty() {
        return Err(bad("This OBJ file has no faces."));
    }
    Ok(Mesh { positions, colors: any_color.then_some(colors), name: name.into(), unit_hint: None })
}

/// diffuse colours of the materials the obj's `mtllib` lines name
fn read_mtl(obj: &str, load: &dyn Fn(&str) -> Option<String>) -> Vec<(String, [u8; 3])> {
    let mut found: Vec<(String, [u8; 3])> = vec![];
    for line in obj.lines() {
        if !line.starts_with("mtllib") {
            continue;
        }
        let name = line.split_once(char::is_whitespace).map(|(_, n)| n.trim()).unwrap_or("");
        let Some(text) = load(name) else { continue };
        let mut material: Option<String> = None;
        for row in text.lines() {
            let row = row.trim();
            if row.starts_with("newmtl") {
                material = row.split_once(char::is_whitespace).map(|(_, n)| n.trim().to_string());
            } else if let (Some(rest), Some(m)) = (row.strip_prefix("Kd"), &material) {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if let (Some(r), Some(g), Some(b)) = (parts.first().and_then(|c| channel(c)), parts.get(1).and_then(|c| channel(c)),
                                                      parts.get(2).and_then(|c| channel(c))) {
                    found.retain(|(k, _)| k != m);
                    found.push((m.clone(), [r, g, b]));
                }
            }
        }
    }
    found
}

// ---- ply ----

#[derive(Clone, Debug)]
enum Prop {
    Scalar { name: String, kind: String },
    List { name: String, count: String, item: String },
}

fn ply_size(kind: &str) -> Option<usize> {
    Some(match kind {
        "char" | "int8" | "uchar" | "uint8" => 1,
        "short" | "int16" | "ushort" | "uint16" => 2,
        "int" | "int32" | "uint" | "uint32" | "float" | "float32" => 4,
        "double" | "float64" => 8,
        _ => return None,
    })
}

struct PlyBody<'a> {
    ascii: Option<std::str::SplitAsciiWhitespace<'a>>,
    data: &'a [u8],
    cursor: usize,
    little: bool,
}

impl PlyBody<'_> {
    fn read(&mut self, kind: &str) -> Option<f64> {
        if let Some(tokens) = &mut self.ascii {
            return tokens.next()?.parse().ok();
        }
        let size = ply_size(kind)?;
        let raw = self.data.get(self.cursor..self.cursor + size)?;
        self.cursor += size;
        let mut b = [0u8; 8];
        b[..size].copy_from_slice(raw);
        if !self.little {
            b[..size].reverse();
        }
        Some(match kind {
            "char" | "int8" => b[0] as i8 as f64,
            "uchar" | "uint8" => b[0] as f64,
            "short" | "int16" => i16::from_le_bytes([b[0], b[1]]) as f64,
            "ushort" | "uint16" => u16::from_le_bytes([b[0], b[1]]) as f64,
            "int" | "int32" => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "uint" | "uint32" => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "float" | "float32" => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            _ => f64::from_le_bytes(b),
        })
    }
}

pub fn read_ply(data: &[u8], name: &str) -> AppResult<Mesh> {
    let end = data.windows(10).position(|w| w == b"end_header");
    let (true, Some(end)) = (data.starts_with(b"ply"), end) else { return Err(bad("This doesn't look like a PLY file.")) };
    let body_start = data[end..].iter().position(|&c| c == b'\n').map(|i| end + i + 1).unwrap_or(data.len());
    let header = String::from_utf8_lossy(&data[..end]);
    let mut format = "ascii".to_string();
    let mut elements: Vec<(String, usize, Vec<Prop>)> = vec![];
    for line in header.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts.as_slice() {
            ["format", f, ..] => format = f.to_string(),
            ["element", n, c, ..] => elements.push((n.to_string(), c.parse().unwrap_or(0), vec![])),
            ["property", "list", count, item, n, ..] => {
                if let Some(e) = elements.last_mut() {
                    e.2.push(Prop::List { name: n.to_string(), count: count.to_string(), item: item.to_string() });
                }
            }
            ["property", kind, n, ..] => {
                if let Some(e) = elements.last_mut() {
                    e.2.push(Prop::Scalar { name: n.to_string(), kind: kind.to_string() });
                }
            }
            _ => {}
        }
    }
    let text;
    let mut body = if format == "ascii" {
        text = String::from_utf8_lossy(&data[body_start..]).to_string();
        PlyBody { ascii: Some(text.split_ascii_whitespace()), data, cursor: 0, little: true }
    } else {
        PlyBody { ascii: None, data, cursor: body_start, little: format == "binary_little_endian" }
    };
    let damaged = || bad("This PLY file is damaged.");
    let mut vertices: Vec<[f32; 3]> = vec![];
    let mut colours: Vec<Option<[u8; 3]>> = vec![];
    let mut faces: Vec<Vec<i64>> = vec![];
    for (ename, count, props) in &elements {
        for _ in 0..*count {
            let mut scalars: Vec<(&str, f64)> = vec![];
            let mut lists: Vec<(&str, Vec<i64>)> = vec![];
            for prop in props {
                match prop {
                    Prop::Scalar { name, kind } => {
                        ply_size(kind).ok_or_else(damaged)?;
                        scalars.push((name, body.read(kind).ok_or_else(damaged)?));
                    }
                    Prop::List { name, count, item } => {
                        let n = body.read(count).ok_or_else(damaged)? as i64;
                        let mut items = vec![];
                        for _ in 0..n.max(0) {
                            items.push(body.read(item).ok_or_else(damaged)? as i64);
                        }
                        lists.push((name, items));
                    }
                }
            }
            let get = |k: &str| scalars.iter().find(|(n, _)| *n == k).map(|(_, v)| *v);
            if ename == "vertex" {
                let (Some(x), Some(y), Some(z)) = (get("x"), get("y"), get("z")) else { return Err(damaged()) };
                vertices.push([x as f32, y as f32, z as f32]);
                colours.push(match (get("red"), get("green"), get("blue")) {
                    (Some(r), Some(g), Some(b)) => Some([r as u8, g as u8, b as u8]),
                    _ => None,
                });
            } else if ename == "face" {
                let list = lists.iter().find(|(n, _)| *n == "vertex_indices").or_else(|| lists.iter().find(|(n, _)| *n == "vertex_index"));
                faces.push(list.map(|(_, l)| l.clone()).unwrap_or_default());
            }
        }
    }
    let any_color = colours.iter().any(|c| c.is_some());
    let mut positions = vec![];
    let mut colors = vec![];
    for face in &faces {
        for k in 1..face.len().saturating_sub(1) {
            for c in [face[0], face[k], face[k + 1]] {
                let v = usize::try_from(c).ok().and_then(|c| vertices.get(c)).ok_or_else(damaged)?;
                positions.extend_from_slice(v);
                colors.extend_from_slice(&colours[c as usize].unwrap_or([200, 200, 200]));
            }
        }
    }
    if positions.is_empty() {
        return Err(bad("This PLY file has no faces."));
    }
    Ok(Mesh { positions, colors: any_color.then_some(colors), name: name.into(), unit_hint: None })
}

// ---- 3mf ----

pub fn read_3mf(data: &[u8], name: &str) -> AppResult<Mesh> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| bad("This doesn't look like a 3MF file."))?;
    let model = (0..archive.len()).filter_map(|i| archive.name_for_index(i).map(String::from)).find(|n| n.to_lowercase().ends_with(".model"))
        .ok_or_else(|| bad("This 3MF file has no model in it."))?;
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(&model).map_err(|_| bad("This 3MF file is damaged."))?, &mut xml)
        .map_err(|_| bad("This 3MF file is damaged."))?;
    let doc = roxmltree::Document::parse(&xml).map_err(|_| bad("This 3MF file is damaged."))?;
    let root = doc.root_element();
    let unit = root.attribute("unit").unwrap_or("millimeter");
    let factor = if unit == "micron" { 0.001 } else { 1.0 };
    let unit_hint = match unit {
        "micron" | "millimeter" => Some("mm"),
        "centimeter" => Some("cm"),
        "meter" => Some("m"),
        "inch" => Some("in"),
        _ => None,
    };
    let objects: Vec<roxmltree::Node> = root.descendants().filter(|n| n.tag_name().name() == "object").collect();
    let build: Vec<roxmltree::Node> = root.descendants().filter(|n| n.tag_name().name() == "item").collect();
    fn find<'a, 'i>(objects: &[roxmltree::Node<'a, 'i>], id: Option<&str>) -> Option<roxmltree::Node<'a, 'i>> {
        objects.iter().rev().find(|o| o.attribute("id") == id).copied()
    }
    let damaged = || bad("This 3MF file is damaged.");
    type M = Option<[f64; 12]>;
    fn matrix(text: Option<&str>) -> Result<M, ()> {
        let Some(text) = text.filter(|t| !t.is_empty()) else { return Ok(None) };
        let v: Vec<f64> = text.split_whitespace().map(|x| x.parse().map_err(|_| ())).collect::<Result<_, _>>()?;
        Ok(v.try_into().ok())
    }
    fn apply(m: &M, p: [f64; 3]) -> [f64; 3] {
        let Some(m) = m else { return p };
        let [x, y, z] = p;
        [m[0] * x + m[3] * y + m[6] * z + m[9], m[1] * x + m[4] * y + m[7] * z + m[10], m[2] * x + m[5] * y + m[8] * z + m[11]]
    }
    let mut positions: Vec<f32> = vec![];
    fn emit<'a, 'i>(obj: roxmltree::Node<'a, 'i>, transforms: &[M], depth: usize, objects: &[roxmltree::Node<'a, 'i>],
                    out: &mut Vec<f32>) -> Result<(), ()> {
        if depth > 8 {
            return Ok(());
        }
        for child in obj.children().filter(|c| c.is_element()) {
            match child.tag_name().name() {
                "mesh" => {
                    let mut points = vec![];
                    let mut triangles = vec![];
                    for part in child.descendants() {
                        match part.tag_name().name() {
                            "vertex" => {
                                let f = |k: &str| part.attribute(k).ok_or(()).and_then(|v| v.trim().parse::<f64>().map_err(|_| ()));
                                points.push([f("x")?, f("y")?, f("z")?]);
                            }
                            "triangle" => {
                                let f = |k: &str| part.attribute(k).ok_or(()).and_then(|v| v.trim().parse::<usize>().map_err(|_| ()));
                                triangles.push([f("v1")?, f("v2")?, f("v3")?]);
                            }
                            _ => {}
                        }
                    }
                    for tri in triangles {
                        for index in tri {
                            let mut p = *points.get(index).ok_or(())?;
                            for m in transforms.iter().rev() {
                                p = apply(m, p);
                            }
                            out.extend([p[0] as f32, p[1] as f32, p[2] as f32]);
                        }
                    }
                }
                "components" => {
                    for comp in child.children().filter(|c| c.is_element()) {
                        if let Some(target) = find(objects, comp.attribute("objectid")) {
                            let mut more = transforms.to_vec();
                            more.push(matrix(comp.attribute("transform"))?);
                            emit(target, &more, depth + 1, objects, out)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    let result = if build.is_empty() {
        objects.iter().try_for_each(|o| emit(*o, &[], 0, &objects, &mut positions))
    } else {
        build.iter().try_for_each(|item| match find(&objects, item.attribute("objectid")) {
            Some(target) => emit(target, &[matrix(item.attribute("transform"))?], 0, &objects, &mut positions),
            None => Ok(()),
        })
    };
    result.map_err(|_| damaged())?;
    if positions.is_empty() {
        return Err(bad("This 3MF file has no mesh in it."));
    }
    if factor != 1.0 {
        for v in &mut positions {
            *v = (*v as f64 * factor) as f32;
        }
    }
    Ok(Mesh { positions, colors: None, name: name.into(), unit_hint: unit_hint.map(String::from) })
}

/// reads a model by its extension
pub struct MeshFiles;

impl MeshReader for MeshFiles {
    fn read(&self, path: &str) -> AppResult<Mesh> {
        let target = Path::new(path);
        let ext = target.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !MODEL_EXTENSIONS.contains(&ext.as_str()) {
            return Err(bad("Facet can't open this kind of file."));
        }
        let data = std::fs::read(target).map_err(|_| AppError::FileAccess("The file couldn't be read.".into()))?;
        let name = stem(target);
        let mesh = match ext.as_str() {
            "stl" => read_stl(&data, &name)?,
            "obj" => {
                let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
                read_obj(&String::from_utf8_lossy(&data), &|n| std::fs::read(dir.join(n)).ok().map(|b| String::from_utf8_lossy(&b).to_string()), &name)?
            }
            "ply" => read_ply(&data, &name)?,
            _ => read_3mf(&data, &name)?,
        };
        if mesh.triangle_count() == 0 {
            return Err(bad("This file has no triangles in it."));
        }
        Ok(mesh)
    }

    fn size(&self, path: &str) -> u64 {
        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }

    fn siblings(&self, path: &str) -> Vec<String> {
        let folder = Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default();
        let Ok(entries) = std::fs::read_dir(&folder) else { return vec![] };
        let mut names: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()
            && p.extension().is_some_and(|e| MODEL_EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))).collect();
        names.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
        names.into_iter().map(|p| p.display().to_string()).collect()
    }
}
