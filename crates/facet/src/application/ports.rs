//! what use cases need from outside (= python `application/ports.py`)

use super::errors::AppResult;
use crate::domain::mesh::Mesh;

pub trait MeshReader: Send + Sync {
    fn read(&self, path: &str) -> AppResult<Mesh>;
    fn size(&self, path: &str) -> u64;
    /// model files in the same folder, by name
    fn siblings(&self, path: &str) -> Vec<String>;
}

/// small persistent settings
pub trait KeyValueStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}
