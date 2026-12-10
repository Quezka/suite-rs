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

/// android: opens the system picker ; the file arrives later through `take_picked`
#[cfg(target_os = "android")]
pub fn pick_picture() -> Option<PathBuf> {
    quezka_kit::android::start_activity("io.github.quezka.quirers.PickActivity");
    None
}

/// android hand-over dir: `QuireActivity` drops files in `<files>/inbox` (no jni polling <- it hung frames)
#[cfg(target_os = "android")]
fn inbox(prefix: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_DATA_HOME")?).join("inbox");
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix) && !n.ends_with(".part")))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// android: picture chosen in the picker (copied into the inbox ; caller removes it) ; desktop: never
pub fn take_picked() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    return inbox("picked-");
    #[cfg(not(target_os = "android"))]
    None
}

/// android: opens the picker + text reader (OcrActivity) ; text arrives later via `take_ocr`
pub fn read_text_from_photo() {
    #[cfg(target_os = "android")]
    quezka_kit::android::start_activity("io.github.quezka.quirers.OcrActivity");
}

/// android: text read from a photo ; desktop: never
pub fn take_ocr() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        let path = inbox("ocr-")?;
        let text = std::fs::read_to_string(&path).ok();
        let _ = std::fs::remove_file(&path);
        return text;
    }
    #[cfg(not(target_os = "android"))]
    None
}

/// android: text another app shared to Quire ; desktop: never
pub fn take_shared() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        let path = inbox("share-")?;
        let text = std::fs::read_to_string(&path).ok();
        let _ = std::fs::remove_file(&path);
        return text;
    }
    #[cfg(not(target_os = "android"))]
    None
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

/// android: `<files>/<name>` for the java side (alarms.json, bedside.json ; written whole via a temp file) ; desktop: nothing
pub fn write_android_file(name: &str, text: &str) {
    #[cfg(target_os = "android")]
    if let Some(files) = std::env::var_os("XDG_DATA_HOME") {
        let dir = PathBuf::from(files);
        let part = dir.join(format!("{name}.part"));
        if std::fs::write(&part, text).is_ok() {
            let _ = std::fs::rename(&part, dir.join(name));
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (name, text);
}
