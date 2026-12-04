//! competition manual (pdf) -> pack via poppler's `pdftotext` (= python `infrastructure/manuals.py`)
//! + pdf pages as pictures via `pdftoppm` (the source viewer) ; windows: both bundled beside the exe in `poppler/`

use std::path::{Path, PathBuf};
use std::process::Command;

use super::cybearly::parse_manual;
use super::packs::pack_from_value;
use crate::application::errors::{AppError, AppResult};
use crate::application::ports::ManualReader;
use crate::domain::model::Pack;

fn tool(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        let bundled = dir.join("poppler").join(&exe);
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(&exe)).find(|p| p.is_file())
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

pub fn pdf_text(path: &str) -> AppResult<String> {
    let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tool = tool("pdftotext").ok_or_else(|| AppError::access("Reading PDFs needs pdftotext (install the poppler-utils package).", &[]))?;
    let out = quiet(Command::new(tool).args(["-layout", "-enc", "UTF-8", path, "-"])).output()
        .map_err(|e| AppError::access("{name} couldn't be read: {reason}", &[("name", &name), ("reason", &e.to_string())]))?;
    if !out.status.success() {
        return Err(AppError::format("{name} isn't a readable PDF.", &[("name", &name)]));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// "Cybearly 2027" -> "cybearly-2027" => a newer copy of the same manual replaces the old
pub fn pack_id(pdf: &str) -> String {
    let name = Path::new(pdf).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let re = regex::Regex::new(r"cybearly\s*(\d{4})").unwrap();
    re.captures(&name).map(|m| format!("cybearly-{}", &m[1])).unwrap_or_else(|| "cybearly".into())
}

pub struct PdfManualReader;

impl ManualReader for PdfManualReader {
    fn read(&self, pdf: &str) -> AppResult<Pack> {
        let data = parse_manual(&pdf_text(pdf)?, &pack_id(pdf));
        if data["chapters"].as_array().is_none_or(|a| a.is_empty()) {
            return Err(AppError::format("Bivouac found no chapters in this PDF. It reads Cybearly \"Campo base\" manuals; for other material, make a pack and add your own cards.", &[]));
        }
        pack_from_value(&data, false)
    }
}

/// one pdf page (0-based) as png bytes, `dpi` wide ; none without pdftoppm
pub fn page_png(pdf: &str, page: u32, dpi: u32) -> Option<Vec<u8>> {
    let tool = tool("pdftoppm")?;
    let n = (page + 1).to_string();
    let out = quiet(Command::new(tool).args(["-png", "-r", &dpi.to_string(), "-f", &n, "-l", &n, pdf, "-"])).output().ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

/// page count via pdfinfo | 0
pub fn page_count(pdf: &str) -> u32 {
    let Some(tool) = tool("pdfinfo") else { return 0 };
    let Ok(out) = quiet(Command::new(tool).arg(pdf)).output() else { return 0 };
    String::from_utf8_lossy(&out.stdout).lines().find_map(|l| l.strip_prefix("Pages:").and_then(|v| v.trim().parse().ok())).unwrap_or(0)
}
