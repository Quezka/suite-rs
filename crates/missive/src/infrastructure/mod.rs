//! outside world: sqlite, imap, smtp, oauth, keyring, settings, demo

pub mod demo;
pub mod imap;
pub mod mime;
pub mod oauth;
pub mod passwords;
pub mod pictures;
pub mod settings;
pub mod smtp;
pub mod store;
pub mod tls;

pub fn data_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).unwrap_or_default();
    home.join(".local").join("share").join("Missive")
}
