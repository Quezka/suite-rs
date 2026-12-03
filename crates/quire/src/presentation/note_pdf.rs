//! note -> A4 pdf, pictures included (= python `note_images.note_pdf`); manrope from the kit, margins 18 mm

use std::io::Cursor;
use std::path::Path;

use genpdf::elements::{Break, Image, PageBreak, Paragraph};
use genpdf::fonts::{FontData, FontFamily};
use genpdf::style::Style;
use genpdf::{Alignment, Element, Scale};

use crate::application::services::Services;
use crate::domain::model::image_uids;

const REGULAR: &[u8] = include_bytes!("../../../kit/assets/Manrope-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../../kit/assets/Manrope-Bold.ttf");
const PRINT_DPI: f64 = 150.0; // picture px -> mm; 2000 px ~ 34 cm => scaled to fit below
const CONTENT_MM: f64 = 210.0 - 2.0 * 18.0;

fn font(data: &[u8]) -> Result<FontData, String> {
    FontData::new(data.to_vec(), None).map_err(|e| e.to_string())
}

/// picture as rgb jpeg (pdf has no alpha here), scaled to the text width
fn picture(s: &Services, uid: &str) -> Option<Image> {
    let pic = s.notes.image(uid).ok()??;
    let rgb = image::load_from_memory(&pic.data).ok()?.to_rgb8();
    let width_mm = rgb.width() as f64 / PRINT_DPI * 25.4;
    let mut jpeg = Cursor::new(Vec::new());
    rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)).ok()?;
    jpeg.set_position(0);
    let scale = (CONTENT_MM / width_mm).min(1.0);
    Some(Image::from_reader(jpeg).ok()?.with_dpi(PRINT_DPI).with_scale(Scale::new(scale, scale)).with_alignment(Alignment::Center))
}

pub fn note_pdf(s: &Services, title: &str, body: &str, path: &Path) -> Result<(), String> {
    notes_pdf(s, title, &[body.to_string()], path)
}

/// several notes in one pdf, each from a new page (= python `notes_pdf`)
pub fn notes_pdf(s: &Services, title: &str, bodies: &[String], path: &Path) -> Result<(), String> {
    let family = FontFamily { regular: font(REGULAR)?, bold: font(BOLD)?, italic: font(REGULAR)?, bold_italic: font(BOLD)? };
    let mut doc = genpdf::Document::new(family);
    doc.set_title(title);
    doc.set_paper_size(genpdf::PaperSize::A4);
    let mut deco = genpdf::SimplePageDecorator::new();
    deco.set_margins(18);
    doc.set_page_decorator(deco);
    doc.set_font_size(11);
    for (i, body) in bodies.iter().enumerate() {
        if i > 0 {
            doc.push(PageBreak::new());
        }
        push_note(&mut doc, s, body);
    }
    doc.render_to_file(path).map_err(|e| e.to_string())
}

fn push_note(doc: &mut genpdf::Document, s: &Services, body: &str) {
    for line in body.lines() {
        let l = line.trim_end();
        if let Some(uid) = image_uids(l).first() {
            if let Some(img) = picture(s, uid) {
                doc.push(img);
                doc.push(Break::new(0.5));
            }
            continue;
        }
        let (text, style) = if let Some(x) = l.strip_prefix("# ") {
            (x.to_string(), Style::new().bold().with_font_size(20))
        } else if let Some(x) = l.strip_prefix("## ") {
            (x.to_string(), Style::new().bold().with_font_size(16))
        } else if let Some(x) = l.strip_prefix("### ") {
            (x.to_string(), Style::new().bold().with_font_size(13))
        } else if let Some(x) = l.strip_prefix("- [ ] ") {
            (format!("[ ]  {x}"), Style::new())
        } else if let Some(x) = l.strip_prefix("- [x] ").or_else(|| l.strip_prefix("- [X] ")) {
            (format!("[x]  {x}"), Style::new())
        } else if let Some(x) = l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")) {
            (format!("•  {x}"), Style::new())
        } else if let Some(x) = l.strip_prefix("> ") {
            (format!("|  {x}"), Style::new().italic())
        } else {
            (l.replace("**", "").replace('`', ""), Style::new())
        };
        if text.is_empty() {
            doc.push(Break::new(0.6));
        } else {
            doc.push(Paragraph::new(text).styled(style));
        }
    }
}

/// file name from the note title (no characters windows refuses)
pub fn file_name(title: &str) -> String {
    let name: String = title.chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    let name = name.trim();
    format!("{}.pdf", if name.is_empty() { "Note" } else { name })
}
