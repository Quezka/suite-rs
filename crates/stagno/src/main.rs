#![cfg_attr(windows, windows_subsystem = "windows")]
//! stagno [duck://name.duck/path ...] [--version]

use std::sync::Arc;

use stagno::application::fetcher::load;
use stagno::infrastructure::dns::DuckDns;
use stagno::infrastructure::duck::DuckCourier;
use stagno::infrastructure::settings::JsonSettings;

const ICON: &[u8] = include_bytes!("../../../icons/apps/stagno.svg");

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("stagno {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--write-icon") {
        let path = args.get(i + 1).ok_or("--write-icon needs a path")?;
        let tree = resvg::usvg::Tree::from_data(ICON, &resvg::usvg::Options::default()).map_err(|e| e.to_string())?;
        let mut pix = resvg::tiny_skia::Pixmap::new(256, 256).ok_or("pixmap")?;
        let s = 256.0 / tree.size().width();
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pix.as_mut());
        let png = pix.encode_png().map_err(|e| e.to_string())?;
        let bytes = if path.ends_with(".ico") {
            let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
            ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
            ico.extend_from_slice(&22u32.to_le_bytes());
            ico.extend_from_slice(&png);
            ico
        } else {
            png
        };
        return std::fs::write(path, bytes).map_err(|e| e.to_string());
    }
    let start: Vec<String> = args.into_iter().filter(|a| !a.starts_with("--")).collect();
    let fetch = Box::new(|url: &str, c: &stagno::application::fetcher::Config| {
        load(url, &DuckDns { server: c.dns_server.clone(), port: c.dns_port }, &DuckCourier, c.relay_port)
    });
    stagno::presentation::browser::run(Arc::new(JsonSettings::new(None)), fetch, start, ICON)
}
