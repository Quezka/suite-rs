//! ligature (github.com/Quezka/ligature) as editor for diagram pictures (= python `infrastructure/ligature.py`)
//! finds `ligature` on PATH (windows: also next to the usual install folders)

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::DiagramEditor;

pub struct LigatureApp {
    pub folder: PathBuf,
}

fn find_ligature() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ligature.exe" } else { "ligature" };
    if let Some(found) = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(exe)).find(|f| f.is_file())) {
        return Some(found);
    }
    // windows installer folders (python reads App Paths; same places in practice)
    ["LOCALAPPDATA", "ProgramFiles"].iter().filter_map(std::env::var_os)
        .flat_map(|d| [PathBuf::from(&d).join("Programs").join("Ligature").join("Ligature.exe"), PathBuf::from(&d).join("Ligature").join("Ligature.exe")])
        .find(|f| f.is_file())
}

impl DiagramEditor for LigatureApp {
    fn available(&self) -> bool {
        find_ligature().is_some()
    }

    fn open(&self, name: &str, data: &[u8]) -> AppResult<PathBuf> {
        let fail = |_| AppError::Storage("Ligature couldn't be started.".into());
        std::fs::create_dir_all(&self.folder).map_err(fail)?;
        let path = self.folder.join(name);
        std::fs::write(&path, data).map_err(fail)?;
        let exe = find_ligature().ok_or_else(|| AppError::NotFound("Ligature is not installed".into()))?;
        Command::new(exe).arg(&path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(fail)?;
        Ok(path)
    }

    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
}
