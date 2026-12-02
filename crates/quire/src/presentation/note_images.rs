//! pictures in notes (= python `presentation/note_images.py`): file | clipboard -> bytes notes keep (<= 700 KB),
//! decoded textures for the preview (cached per uid)

use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

use image::{DynamicImage, ImageFormat};

use crate::domain::model::MAX_IMAGE_BYTES;

const LARGEST_SIDE: u32 = 2000; // photos scaled down to this first

fn mime_of(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn encode(img: &DynamicImage, format: ImageFormat, quality: u8) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let _ = match format {
        ImageFormat::Jpeg => img.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)),
        _ => img.write_to(&mut out, ImageFormat::Png),
    };
    out.into_inner()
}

/// png if it fits (screenshots, diagrams), else jpeg, scaled down until it fits
pub fn fit_picture(img: DynamicImage) -> (Vec<u8>, String) {
    let img = if img.width().max(img.height()) > LARGEST_SIDE { img.thumbnail(LARGEST_SIDE, LARGEST_SIDE) } else { img };
    let png = encode(&img, ImageFormat::Png, 0);
    if png.len() <= MAX_IMAGE_BYTES {
        return (png, "image/png".into());
    }
    let mut jpeg = Vec::new();
    for q in [85, 75, 60] {
        jpeg = encode(&img, ImageFormat::Jpeg, q);
        if jpeg.len() <= MAX_IMAGE_BYTES {
            return (jpeg, "image/jpeg".into());
        }
    }
    if img.width() * 2 / 3 > 200 {
        return fit_picture(img.thumbnail(img.width() * 2 / 3, img.height() * 2 / 3));
    }
    (jpeg, "image/jpeg".into())
}

/// file kept byte for byte if it fits (ligature png keeps its diagram), else re-encoded
pub fn picture_from_file(path: &Path) -> Option<(Vec<u8>, String)> {
    let data = std::fs::read(path).ok()?;
    if let Some(mime) = mime_of(path) {
        if data.len() <= MAX_IMAGE_BYTES {
            return Some((data, mime.into()));
        }
    }
    image::load_from_memory(&data).ok().map(fit_picture)
}

pub fn picture_from_clipboard() -> Option<(Vec<u8>, String)> {
    let img = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let rgba = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())?;
    Some(fit_picture(DynamicImage::ImageRgba8(rgba)))
}

pub fn pick_file() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "webp", "bmp"]).pick_file()
}

/// textures by uid; `None` = not on this device | undecodable
#[derive(Default)]
pub struct Pictures {
    cache: HashMap<String, Option<egui::TextureHandle>>,
}

impl Pictures {
    /// picture changed (diagram saved): decode again next time
    pub fn forget(&mut self, uid: &str) {
        self.cache.remove(uid);
    }

    pub fn get(&mut self, ctx: &egui::Context, s: &crate::application::services::Services, uid: &str) -> Option<egui::TextureHandle> {
        self.cache.entry(uid.to_string()).or_insert_with(|| {
            let pic = s.notes.image(uid).ok()??;
            let rgba = image::load_from_memory(&pic.data).ok()?.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            Some(ctx.load_texture(format!("note-image-{uid}"), color, egui::TextureOptions::LINEAR))
        }).clone()
    }
}
