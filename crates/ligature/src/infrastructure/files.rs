//! diagram files (= python `infrastructure/files.py`)
//! `.ligature` = json ; exported png/svg carry same json (png `zTXt` chunk, svg `<metadata>`) => picture opens again

use std::io::{Read, Write};
use std::path::Path;

use base64::Engine;
use serde_json::{json, Map, Value};

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::{DiagramFiles, FileFormat};
use crate::domain::{Attribute, Cardinality, ClassKind, Diagram, DiagramKind, Entity, Generalisation, Link, LinkKind, Mapping, Member,
                    Notation, Participant, Point, Relationship, UmlClass};

pub const FORMAT: &str = "ligature";
pub const VERSION: i64 = 1;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const PNG_KEYWORD: &[u8] = b"ligature";
const SVG_OPEN: &[u8] = b"<metadata id=\"ligature-diagram\"";

fn damaged() -> AppError {
    AppError::FileFormat("This isn't a Ligature diagram, or it's damaged.".into())
}
fn no_diagram() -> AppError {
    AppError::FileFormat("This picture has no Ligature diagram inside it.".into())
}

pub struct JsonDiagramFiles;

impl DiagramFiles for JsonDiagramFiles {
    fn read(&self, path: &str) -> AppResult<Diagram> {
        let data = std::fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => AppError::FileAccess("That file doesn't exist any more.".into()),
            _ => AppError::FileAccess("Couldn't read the file.".into()),
        })?;
        self.decode(&data)
    }

    fn decode(&self, data: &[u8]) -> AppResult<Diagram> {
        let source = if data.starts_with(PNG_SIGNATURE) {
            png_source(data).ok_or_else(no_diagram)?
        } else if find(&data[..data.len().min(4096)], b"<svg").is_some() {
            svg_source(data).ok_or_else(no_diagram)?
        } else {
            data.to_vec()
        };
        let text = String::from_utf8(source).map_err(|_| damaged())?;
        let value: Value = serde_json::from_str(&text).map_err(|_| damaged())?;
        from_json(&value)
    }

    fn encode(&self, diagram: &Diagram, format: FileFormat, picture: Option<&[u8]>) -> AppResult<Vec<u8>> {
        let source = to_text(diagram).into_bytes();
        match format {
            FileFormat::Ligature => Ok(source),
            FileFormat::Png => png_with_source(picture.ok_or_else(damaged)?, &source).ok_or_else(damaged),
            FileFormat::Svg => svg_with_source(picture.ok_or_else(damaged)?, &source).ok_or_else(damaged),
        }
    }

    fn write(&self, path: &str, data: &[u8]) -> AppResult {
        write_atomic(Path::new(path), data).map_err(|_| AppError::FileAccess("Couldn't save the file there.".into()))
    }
}

/// temp file beside target -> rename
pub fn write_atomic(target: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let temp = dir.join(format!(".{name}.{}", std::process::id()));
    let result = (|| {
        let mut out = std::fs::File::create(&temp)?;
        out.write_all(data)?;
        out.sync_all()?;
        std::fs::rename(&temp, target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---- json ----

fn attributes_json(items: &[Attribute]) -> Value {
    Value::Array(items.iter().map(|a| json!({"name": a.name, "type": a.r#type, "key": a.key, "optional": a.optional})).collect())
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.into(), v);
    }
    Value::Object(m)
}

fn with_notes(mut pairs: Vec<(&'static str, Value)>, notes: &str) -> Value {
    if !notes.is_empty() {
        pairs.push(("notes", json!(notes)));
    }
    obj(pairs)
}

/// = python `to_json` (key order kept)
pub fn to_json(d: &Diagram) -> Value {
    let mut out = vec![("format", json!(FORMAT)), ("version", json!(VERSION)), ("kind", json!(d.kind.value())), ("title", json!(d.title))];
    if !d.notes.is_empty() {
        out.push(("notes", json!(d.notes)));
    }
    if d.kind == DiagramKind::Er {
        out.push(("notation", json!(d.notation.value())));
        out.push(("entities", Value::Array(d.entities.iter().map(|e| with_notes(vec![
            ("id", json!(e.id)), ("name", json!(e.name)), ("x", json!(e.pos.x)), ("y", json!(e.pos.y)), ("weak", json!(e.weak)),
            ("attributes", attributes_json(&e.attributes))], &e.notes)).collect())));
        out.push(("relationships", Value::Array(d.relationships.iter().map(|r| with_notes(vec![
            ("id", json!(r.id)), ("name", json!(r.name)), ("x", json!(r.pos.x)), ("y", json!(r.pos.y)),
            ("participants", Value::Array(r.participants.iter().map(|p| obj(vec![
                ("entity", json!(p.entity_id)), ("cardinality", json!(p.cardinality.to_string())), ("role", json!(p.role))])).collect())),
            ("attributes", attributes_json(&r.attributes))], &r.notes)).collect())));
        out.push(("generalisations", Value::Array(d.generalisations.iter().map(|g| obj(vec![
            ("id", json!(g.id)), ("parent", json!(g.parent)), ("children", json!(g.children)), ("total", json!(g.total)),
            ("exclusive", json!(g.exclusive)), ("mapping", json!(g.mapping.value()))])).collect())));
    } else {
        out.push(("classes", Value::Array(d.classes.iter().map(|c| with_notes(vec![
            ("id", json!(c.id)), ("name", json!(c.name)), ("x", json!(c.pos.x)), ("y", json!(c.pos.y)), ("kind", json!(c.kind.value())),
            ("attributes", json!(c.attributes.iter().map(|m| m.to_string()).collect::<Vec<_>>())),
            ("operations", json!(c.operations.iter().map(|m| m.to_string()).collect::<Vec<_>>()))], &c.notes)).collect())));
        out.push(("links", Value::Array(d.links.iter().map(|l| obj(vec![
            ("id", json!(l.id)), ("kind", json!(l.kind.value())), ("source", json!(l.source)), ("target", json!(l.target)),
            ("source_multiplicity", json!(l.source_multiplicity)), ("target_multiplicity", json!(l.target_multiplicity)),
            ("label", json!(l.label))])).collect())));
    }
    obj(out)
}

/// = python `json.dumps(to_json(d), ensure_ascii=False, indent=1)`
pub fn to_text(d: &Diagram) -> String {
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    serde::Serialize::serialize(&to_json(d), &mut ser).expect("json");
    String::from_utf8(buf).expect("utf-8")
}

fn s(v: &Value, key: &str) -> String {
    match v.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(t)) => t.clone(),
        Some(other) => other.to_string(),
    }
}
fn s_or(v: &Value, key: &str, default: &str) -> String {
    if v.get(key).is_none() { default.into() } else { s(v, key) }
}
fn b(v: &Value, key: &str) -> bool {
    match v.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(x)) => *x,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(t)) => !t.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}
fn f(v: &Value, key: &str) -> AppResult<f64> {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_f64().ok_or_else(damaged),
        Some(Value::String(t)) => t.trim().parse().map_err(|_| damaged()),
        _ => Err(damaged()),
    }
}
fn req<'a>(v: &'a Value, key: &str) -> AppResult<&'a Value> {
    v.get(key).ok_or_else(damaged)
}
fn list<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    v.get(key).and_then(|x| x.as_array()).map(|a| a.iter().collect()).unwrap_or_default()
}
fn point(v: &Value) -> AppResult<Point> {
    Ok(Point::new(f(v, "x")?, f(v, "y")?))
}
fn attributes(v: &Value) -> Vec<Attribute> {
    list(v, "attributes").into_iter().map(|a| Attribute::new(&s(a, "name"), &s(a, "type"), b(a, "key"), b(a, "optional"))).collect()
}
fn members(v: &Value, key: &str) -> Vec<Member> {
    list(v, key).into_iter().filter_map(|line| Member::parse(&match line { Value::String(t) => t.clone(), o => o.to_string() })).collect()
}

/// = python `from_json`
pub fn from_json(data: &Value) -> AppResult<Diagram> {
    if data.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(damaged());
    }
    let version = match data.get("version") {
        None => 1,
        Some(v) => v.as_i64().or_else(|| v.as_str().and_then(|t| t.trim().parse().ok())).ok_or_else(damaged)?,
    };
    if version > VERSION {
        return Err(AppError::FileFormat("This diagram was made with a newer Ligature. Update Ligature to open it.".into()));
    }
    let kind = DiagramKind::parse(req(data, "kind")?.as_str().unwrap_or("")).ok_or_else(damaged)?;
    let mut d = Diagram::new(kind);
    d.title = s(data, "title");
    d.notation = Notation::parse(&s_or(data, "notation", "chen")).ok_or_else(damaged)?;
    for e in list(data, "entities") {
        req(e, "id")?;
        req(e, "name")?;
        let mut entity = Entity::new(&s(e, "id"), &s(e, "name"), point(e)?);
        entity.attributes = attributes(e);
        entity.weak = b(e, "weak");
        entity.notes = s(e, "notes");
        d.entities.push(entity);
    }
    for r in list(data, "relationships") {
        req(r, "id")?;
        req(r, "name")?;
        let mut participants = vec![];
        for p in list(r, "participants") {
            req(p, "entity")?;
            let cardinality = Cardinality::parse(&s_or(p, "cardinality", "(0,N)")).map_err(|_| damaged())?;
            participants.push(Participant::new(&s(p, "entity"), cardinality, &s(p, "role")));
        }
        let mut rel = Relationship::new(&s(r, "id"), &s(r, "name"), point(r)?, participants);
        rel.attributes = attributes(r);
        rel.notes = s(r, "notes");
        d.relationships.push(rel);
    }
    for c in list(data, "classes") {
        req(c, "id")?;
        req(c, "name")?;
        let mut class = UmlClass::new(&s(c, "id"), &s(c, "name"), point(c)?);
        class.kind = ClassKind::parse(&s_or(c, "kind", "class")).ok_or_else(damaged)?;
        class.attributes = members(c, "attributes");
        class.operations = members(c, "operations");
        class.notes = s(c, "notes");
        d.classes.push(class);
    }
    for l in list(data, "links") {
        for k in ["id", "kind", "source", "target"] {
            req(l, k)?;
        }
        let mut link = Link::new(&s(l, "id"), LinkKind::parse(&s(l, "kind")).ok_or_else(damaged)?, &s(l, "source"), &s(l, "target"));
        link.source_multiplicity = s(l, "source_multiplicity");
        link.target_multiplicity = s(l, "target_multiplicity");
        link.label = s(l, "label");
        d.links.push(link);
    }
    for g in list(data, "generalisations") {
        req(g, "id")?;
        req(g, "parent")?;
        let children = req(g, "children")?.as_array().ok_or_else(damaged)?
            .iter().map(|c| match c { Value::String(t) => t.clone(), o => o.to_string() }).collect();
        let mut gen = Generalisation::new(&s(g, "id"), &s(g, "parent"), children);
        gen.total = b(g, "total");
        gen.exclusive = if g.get("exclusive").is_none() { true } else { b(g, "exclusive") };
        gen.mapping = Mapping::parse(&s_or(g, "mapping", "separate")).ok_or_else(damaged)?;
        d.generalisations.push(gen);
    }
    d.notes = s(data, "notes");
    Ok(d)
}

// ---- pictures with the diagram ----

/// (type, body, start, end) per png chunk
fn chunks(data: &[u8]) -> Vec<(&[u8], &[u8], usize, usize)> {
    let mut out = vec![];
    let mut pos = PNG_SIGNATURE.len();
    while pos + 8 <= data.len() {
        let length = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let end = pos + 12 + length;
        if end > data.len() {
            break;
        }
        out.push((&data[pos + 4..pos + 8], &data[pos + 8..pos + 8 + length], pos, end));
        pos = end;
    }
    out
}

fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    let mut h = crc32fast::Hasher::new();
    h.update(kind);
    h.update(body);
    out.extend_from_slice(&h.finalize().to_be_bytes());
    out
}

fn ours(body: &[u8]) -> bool {
    body.starts_with(PNG_KEYWORD) && body.get(PNG_KEYWORD.len()) == Some(&0)
}

/// png + diagram (replaces one already there)
pub fn png_with_source(png: &[u8], source: &[u8]) -> Option<Vec<u8>> {
    if !png.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(source).ok()?;
    let packed = z.finish().ok()?;
    let mut out = PNG_SIGNATURE.to_vec();
    for (kind, body, start, end) in chunks(png) {
        if kind == b"zTXt" && ours(body) {
            continue;
        }
        if kind == b"IEND" {
            let mut text = PNG_KEYWORD.to_vec();
            text.extend_from_slice(&[0, 0]);
            text.extend_from_slice(&packed);
            out.extend(chunk(b"zTXt", &text));
        }
        out.extend_from_slice(&png[start..end]);
    }
    Some(out)
}

pub fn png_source(png: &[u8]) -> Option<Vec<u8>> {
    for (kind, body, _, _) in chunks(png) {
        if kind == b"zTXt" && body.starts_with(PNG_KEYWORD) && body[PNG_KEYWORD.len()..].starts_with(&[0, 0]) {
            let mut out = vec![];
            flate2::read::ZlibDecoder::new(&body[PNG_KEYWORD.len() + 2..]).read_to_end(&mut out).ok()?;
            return Some(out);
        }
    }
    None
}

/// `<metadata id="ligature-diagram"...>BASE64</metadata>` -> (start, end, payload)
fn svg_metadata(svg: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let start = find(svg, SVG_OPEN)?;
    let open_end = start + find(&svg[start..], b">")? + 1;
    let close = open_end + find(&svg[open_end..], b"</metadata>")?;
    let payload: Vec<u8> = svg[open_end..close].iter().copied().filter(|c| !c.is_ascii_whitespace()).collect();
    if !payload.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')) {
        return None;
    }
    Some((start, close + b"</metadata>".len(), payload))
}

pub fn svg_source(svg: &[u8]) -> Option<Vec<u8>> {
    let (_, _, payload) = svg_metadata(svg)?;
    base64::engine::general_purpose::STANDARD.decode(payload).ok()
}

pub fn svg_with_source(svg: &[u8], source: &[u8]) -> Option<Vec<u8>> {
    let mut svg = svg.to_vec();
    while let Some((start, end, _)) = svg_metadata(&svg) {
        svg.drain(start..end);
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(source);
    let lines: Vec<&str> = encoded.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap()).collect();
    let element = format!("<metadata id=\"ligature-diagram\">\n{}\n</metadata>\n", lines.join("\n"));
    // first `<svg ...>` tag
    let at = (0..svg.len()).find(|&i| svg[i..].starts_with(b"<svg") && svg.get(i + 4).is_some_and(|c| !c.is_ascii_alphanumeric() && *c != b'_'))?;
    let end = at + find(&svg[at..], b">")? + 1;
    let mut out = svg[..end].to_vec();
    out.push(b'\n');
    out.extend_from_slice(element.as_bytes());
    out.extend_from_slice(&svg[end..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_round_trip() {
        let svg = b"<?xml version=\"1.0\"?>\n<svg width=\"10\"><rect/></svg>";
        let with = svg_with_source(svg, b"{\"a\": 1}").unwrap();
        assert_eq!(svg_source(&with).unwrap(), b"{\"a\": 1}");
        let again = svg_with_source(&with, b"{}").unwrap();
        assert_eq!(svg_source(&again).unwrap(), b"{}");
    }
}
