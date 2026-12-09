//! stagno: the ducknet browser (rust port of the python app) ; web engine = system webview (wry)

pub mod application;
pub mod domain;
pub mod infrastructure;
#[cfg(feature = "ui")]
pub mod presentation;
