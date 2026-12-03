//! what use cases need from outside (= python `application/ports.py`) ; adapters @ infrastructure

use super::errors::AppResult;
use crate::domain::Diagram;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFormat {
    /// json
    Ligature,
    /// picture + diagram inside
    Png,
    Svg,
}

pub trait DiagramFiles {
    /// `.ligature` | exported png/svg
    fn read(&self, path: &str) -> AppResult<Diagram>;
    /// json | `picture` + diagram inside
    fn encode(&self, diagram: &Diagram, format: FileFormat, picture: Option<&[u8]>) -> AppResult<Vec<u8>>;
    /// diagram inside bytes (clipboard picture)
    fn decode(&self, data: &[u8]) -> AppResult<Diagram>;
    /// whole file, never half
    fn write(&self, path: &str, data: &[u8]) -> AppResult;
}

/// small persistent settings
pub trait KeyValueStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}

/// system clipboard for pictures: png bytes kept as they are (the diagram rides inside)
pub trait PictureClipboard {
    /// png (+ plain picture for apps that re-encode) ; false = couldn't
    fn put_png(&self, png: &[u8]) -> bool;
    /// png on the clipboard, untouched
    fn get_png(&self) -> Option<Vec<u8>>;
}
