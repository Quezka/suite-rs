//! png on the system clipboard, bytes untouched (python: `image/png` mime data)
//! linux: wl-copy/wl-paste (wayland) | xclip (x11) ; windows: arboard (re-encodes => diagram lost inside, picture ok)

use std::io::Write;
use std::process::{Command, Stdio};

use crate::application::ports::PictureClipboard;

pub struct SystemClipboard;

fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

fn pipe_in(cmd: &str, args: &[&str], data: &[u8]) -> bool {
    let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let wrote = child.stdin.take().is_some_and(|mut i| i.write_all(data).is_ok());
    // wl-copy forks + stays to serve; xclip too => no wait for exit
    wrote
}

fn pipe_out(cmd: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(cmd).args(args).stderr(Stdio::null()).output().ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

impl PictureClipboard for SystemClipboard {
    fn put_png(&self, png: &[u8]) -> bool {
        if cfg!(target_os = "linux") {
            if wayland() && pipe_in("wl-copy", &["--type", "image/png"], png) {
                return true;
            }
            if pipe_in("xclip", &["-selection", "clipboard", "-t", "image/png", "-i"], png) {
                return true;
            }
        }
        let Ok(img) = image::load_from_memory(png) else { return false };
        let rgba = img.to_rgba8();
        let data = arboard::ImageData { width: rgba.width() as usize, height: rgba.height() as usize, bytes: rgba.into_raw().into() };
        arboard::Clipboard::new().and_then(|mut c| c.set_image(data)).is_ok()
    }

    fn get_png(&self) -> Option<Vec<u8>> {
        if cfg!(target_os = "linux") {
            if wayland() {
                if let Some(b) = pipe_out("wl-paste", &["--no-newline", "--type", "image/png"]) {
                    return Some(b);
                }
            }
            if let Some(b) = pipe_out("xclip", &["-selection", "clipboard", "-t", "image/png", "-o"]) {
                return Some(b);
            }
        }
        None
    }
}
