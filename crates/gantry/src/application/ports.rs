//! what use cases need from outside (= python `application/ports.py`)

use super::errors::AppResult;
use crate::domain::model::Project;

pub trait ProjectFiles {
    /// load a .gan
    fn read(&self, path: &str) -> AppResult<Project>;
    fn decode(&self, data: &[u8]) -> AppResult<Project>;
    /// project as .gan bytes
    fn encode(&self, project: &Project) -> Vec<u8>;
    /// whole file, never half
    fn write(&self, path: &str, data: &[u8]) -> AppResult;
}

/// small persistent settings
pub trait KeyValueStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}
