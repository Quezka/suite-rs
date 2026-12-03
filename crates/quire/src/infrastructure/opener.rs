//! downloaded files -> cache dir `school/` -> system viewer (xdg-open | explorer)

use std::process::{Command, Stdio};

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::FileOpener;

pub struct SystemOpener;

impl FileOpener for SystemOpener {
    fn open_bytes(&self, data: &[u8], file_name: &str) -> AppResult {
        let folder = std::env::temp_dir().join("quire-school");
        let fail = |_| AppError::Storage("Couldn't save the file there.".into());
        std::fs::create_dir_all(&folder).map_err(fail)?;
        let safe: String = file_name.chars().map(|c| if c.is_alphanumeric() || ".- _".contains(c) { c } else { '_' }).collect();
        let safe = if safe.trim().is_empty() { "document.pdf".to_string() } else { safe.trim().to_string() };
        let target = folder.join(safe);
        std::fs::write(&target, data).map_err(fail)?;
        let opener = if cfg!(windows) { "explorer" } else { "xdg-open" };
        Command::new(opener).arg(&target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(fail)?;
        Ok(())
    }
}
