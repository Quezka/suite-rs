//! file dialogs + clipboard pictures: desktop = rfd/arboard ; android = no dialogs
//! android save -> `$QUIRE_EXPORT_DIR/<name>` (app's external files dir, set by `quire-android`) ; pick/paste = none yet

use std::path::PathBuf;

#[cfg(not(target_os = "android"))]
pub fn save_file(name: &str, filter: &str, extensions: &[&str]) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().set_file_name(name);
    if !extensions.is_empty() {
        d = d.add_filter(filter, extensions);
    }
    d.save_file()
}

#[cfg(target_os = "android")]
pub fn save_file(name: &str, _filter: &str, _extensions: &[&str]) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("QUIRE_EXPORT_DIR")?);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(name))
}

#[cfg(not(target_os = "android"))]
pub fn pick_picture() -> Option<PathBuf> {
    rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "webp", "bmp"]).pick_file()
}

#[cfg(target_os = "android")]
pub fn pick_picture() -> Option<PathBuf> {
    None // todo: android photo picker over jni
}

/// (width, height, rgba)
#[cfg(not(target_os = "android"))]
pub fn clipboard_picture() -> Option<(usize, usize, Vec<u8>)> {
    let img = arboard::Clipboard::new().ok()?.get_image().ok()?;
    Some((img.width, img.height, img.bytes.into_owned()))
}

#[cfg(target_os = "android")]
pub fn clipboard_picture() -> Option<(usize, usize, Vec<u8>)> {
    None
}
