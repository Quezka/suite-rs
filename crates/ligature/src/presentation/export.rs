//! pictures of a diagram: svg (text), png (svg via resvg), pdf (png on a4) ; always light, on white
//! (= python `presentation/export.py`)

use super::scene::{draw, Align, Font, Measure, Rgba, Scene, Shape, Style, R};
use crate::application::types::Diagram;

pub const MARGIN: f32 = 24.0;
const REGULAR: &[u8] = include_bytes!("../../../kit/assets/Manrope-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../../kit/assets/Manrope-Bold.ttf");

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn rgb(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn frame(scene: &Scene) -> R {
    scene.content_rect().unwrap_or(R { x: 0.0, y: 0.0, w: 200.0, h: 120.0 }).adjusted(-MARGIN, -MARGIN, MARGIN, MARGIN)
}

/// svg text of the diagram (viewbox = content + margin)
pub fn svg(d: &Diagram, m: &dyn Measure, style: &Style) -> String {
    let scene = Scene::build(d, m, &[]);
    let area = frame(&scene);
    let shapes = draw(&scene, d, m, style, &[], false);
    let title = if d.title.is_empty() { "Ligature".to_string() } else { d.title.clone() };
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<svg width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" \
         xmlns=\"http://www.w3.org/2000/svg\" version=\"1.2\">\n<title>{t}</title>\n<rect x=\"0\" y=\"0\" width=\"{w}\" height=\"{h}\" fill=\"{p}\"/>\n\
         <g transform=\"translate({tx},{ty})\" font-family=\"Manrope\">\n",
        w = area.w.ceil(), h = area.h.ceil(), t = esc(&title), p = rgb(style.paper), tx = -area.x, ty = -area.y);
    let st = |s: &Option<super::scene::Stroke>| match s {
        Some(s) => format!(" stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"{}", rgb(s.color), s.width,
                           if s.dashed { format!(" stroke-dasharray=\"{} {}\"", 5.0 * s.width, 4.0 * s.width) } else { String::new() }),
        None => " stroke=\"none\"".into(),
    };
    let fill = |f: &Option<Rgba>| f.map(|c| format!(" fill=\"{}\"", rgb(c))).unwrap_or(" fill=\"none\"".into());
    let pts = |v: &[super::scene::P]| v.iter().map(|q| format!("{:.2},{:.2}", q.x, q.y)).collect::<Vec<_>>().join(" ");
    for s in &shapes {
        match s {
            Shape::Rect { rect, radius, fill: f, stroke } => out.push_str(&format!(
                "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{radius}\"{}{}/>\n", rect.x, rect.y, rect.w, rect.h, fill(f), st(stroke))),
            Shape::Poly { points, fill: f, stroke } => out.push_str(&format!("<polygon points=\"{}\"{}{}/>\n", pts(points), fill(f), st(stroke))),
            Shape::Lines { points, stroke } => out.push_str(&format!("<polyline points=\"{}\" fill=\"none\"{}/>\n", pts(points), st(&Some(*stroke)))),
            Shape::Circle { c, r, fill: f, stroke } => out.push_str(&format!("<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{r}\"{}{}/>\n", c.x, c.y, fill(f), st(stroke))),
            Shape::Text { rect, text, font, color, align, underline } => out.push_str(&text_element(rect, text, *font, *color, *align, *underline)),
        }
    }
    out.push_str("</g>\n</svg>\n");
    out
}

fn text_element(rect: &R, text: &str, f: Font, c: Rgba, align: Align, underline: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let (x, anchor) = match align {
        Align::Left => (rect.x, "start"),
        Align::Center => (rect.x + rect.w / 2.0, "middle"),
        Align::Right => (rect.right(), "end"),
    };
    // baseline ~ centre + 0.35 em (manrope)
    let y = rect.y + rect.h / 2.0 + f.px * 0.35;
    let slant = if f.italic { format!(" transform=\"translate({x:.2},{y:.2}) skewX(-12) translate({:.2},{:.2})\"", -x, -y) } else { String::new() };
    format!("<text x=\"{x:.2}\" y=\"{y:.2}\" font-size=\"{}\" font-weight=\"{}\" text-anchor=\"{anchor}\" fill=\"{}\"{}{slant}>{}</text>\n",
            f.px, if f.bold { "bold" } else { "normal" }, rgb(c), if underline { " text-decoration=\"underline\"" } else { "" }, esc(text))
}

/// png of the svg @ `scale` (python: 2.0)
pub fn png(svg_text: &str, scale: f32) -> Result<Vec<u8>, String> {
    let rgba = raster(svg_text, scale)?;
    let mut out = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut out).write_image(&rgba.2, rgba.0, rgba.1, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// (w, h, rgba)
fn raster(svg_text: &str, scale: f32) -> Result<(u32, u32, Vec<u8>), String> {
    use resvg::{tiny_skia, usvg};
    let mut options = usvg::Options { font_family: "Manrope".into(), ..Default::default() };
    options.fontdb_mut().load_font_data(REGULAR.to_vec());
    options.fontdb_mut().load_font_data(BOLD.to_vec());
    let tree = usvg::Tree::from_str(svg_text, &options).map_err(|e| e.to_string())?;
    let size = tree.size();
    let (w, h) = ((size.width() * scale).ceil() as u32, (size.height() * scale).ceil() as u32);
    let mut pixmap = tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("picture too big")?;
    pixmap.fill(tiny_skia::Color::WHITE);
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // white below => alpha 255 => premultiplied = straight
    Ok((w.max(1), h.max(1), pixmap.take()))
}

/// a4 page (turned to suit), diagram scaled to fit inside 12 mm margins, never bigger than 96 px/inch
pub fn pdf(svg_text: &str, title: &str) -> Result<Vec<u8>, String> {
    use genpdf::fonts::{FontData, FontFamily};
    let font = |b: &[u8]| FontData::new(b.to_vec(), None).map_err(|e| e.to_string());
    let family = FontFamily { regular: font(REGULAR)?, bold: font(BOLD)?, italic: font(REGULAR)?, bold_italic: font(BOLD)? };
    let scale = 3.0;
    let (w, h, rgba) = raster(svg_text, scale)?;
    let (sw, sh) = (w as f32 / scale, h as f32 / scale); // scene px
    let landscape = sw > sh;
    let (pw, ph) = if landscape { (297.0, 210.0) } else { (210.0, 297.0) };
    let (aw, ah) = ((pw - 24.0) / 25.4, (ph - 24.0) / 25.4); // inches
    let per_inch = 96f32.max(sw / aw).max(sh / ah); // scene px per inch
    let mut doc = genpdf::Document::new(family);
    doc.set_title(if title.is_empty() { "Ligature" } else { title });
    doc.set_paper_size(genpdf::Size::new(pw as f64, ph as f64));
    let mut decorator = genpdf::SimplePageDecorator::new();
    decorator.set_margins(12);
    doc.set_page_decorator(decorator);
    let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, rgba).ok_or("picture")?).to_rgb8();
    // genpdf has its own (older) image crate => hand it jpeg bytes
    let mut jpeg = std::io::Cursor::new(Vec::new());
    picture.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95)).map_err(|e| e.to_string())?;
    jpeg.set_position(0);
    let element = genpdf::elements::Image::from_reader(jpeg).map_err(|e| e.to_string())?.with_dpi((per_inch * scale) as f64);
    doc.push(element);
    let mut out = Vec::new();
    doc.render(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}
