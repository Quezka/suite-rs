//! missive settings `~/.config/Missive/settings.json` (= python `infrastructure/settings.py`, same file)


use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::application::ports::KeyValueStore;

pub fn config_dir() -> PathBuf {
    let env = |v: &str| std::env::var_os(v).filter(|x| !x.is_empty()).map(PathBuf::from);
    let home = env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
    let base = if cfg!(windows) {
        env("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else {
        env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
    };
    base.join("Missive")
}

pub struct JsonSettings {
    path: PathBuf,
}

impl JsonSettings {
    pub fn new(path: Option<PathBuf>) -> Self {
        JsonSettings { path: path.unwrap_or_else(|| config_dir().join("settings.json")) }
    }

    fn read(&self) -> Map<String, Value> {
        std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned()).unwrap_or_default()
    }
}

impl KeyValueStore for JsonSettings {
    fn get(&self, key: &str) -> Option<String> {
        match self.read().get(key)? {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        }
    }

    fn set(&self, key: &str, value: Option<&str>) {
        let mut data = self.read();
        match value {
            None => {
                data.remove(key);
            }
            Some(v) => {
                data.insert(key.into(), Value::String(v.into()));
            }
        }
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut buf = Vec::new();
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, serde_json::ser::PrettyFormatter::with_indent(b" "));
        if serde::Serialize::serialize(&Value::Object(data), &mut ser).is_ok() {
            let _ = std::fs::write(&self.path, buf); // unsaved setting != worth stopping
        }
    }
}

/// tests
#[derive(Default)]
pub struct MemorySettings(pub std::sync::Mutex<Vec<(String, String)>>);

impl KeyValueStore for MemorySettings {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }
    fn set(&self, key: &str, value: Option<&str>) {
        let mut v = self.0.lock().unwrap();
        v.retain(|(k, _)| k != key);
        if let Some(x) = value {
            v.push((key.into(), x.into()));
        }
    }
}


