//! stagno's settings: ~/.config/Stagno/settings.json ; first run copies python's qsettings (~/.config/quezka/stagno.conf)

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::application::ports::KeyValueStore;

pub fn config_dir() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Stagno")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".config")).join("Stagno")
    }
}

/// python qsettings ini: [General] key=value
pub fn read_qsettings(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut section = String::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') && l.ends_with(']') {
            section = l[1..l.len() - 1].to_string();
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let key = if section == "General" || section.is_empty() { k.trim().to_string() } else { format!("{section}/{}", k.trim()) };
            let v = v.trim();
            let v = if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') { &v[1..v.len() - 1] } else { v };
            out.insert(key, v.to_string());
        }
    }
    out
}

pub struct JsonSettings {
    path: PathBuf,
    data: Mutex<BTreeMap<String, String>>,
}

impl JsonSettings {
    pub fn new(path: Option<PathBuf>) -> Self {
        let path = path.unwrap_or_else(|| config_dir().join("settings.json"));
        let mut data: BTreeMap<String, String> = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        if data.is_empty() {
            let old = config_dir().parent().map(|p| p.join("quezka").join("stagno.conf"));
            if let Some(text) = old.and_then(|p| std::fs::read_to_string(p).ok()) {
                data = read_qsettings(&text);
            }
        }
        JsonSettings { path, data: Mutex::new(data) }
    }
}

impl KeyValueStore for JsonSettings {
    fn get(&self, key: &str) -> Option<String> {
        self.data.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: Option<&str>) {
        let mut d = self.data.lock().unwrap();
        match value {
            Some(v) => d.insert(key.into(), v.into()),
            None => d.remove(key),
        };
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.path, serde_json::to_string_pretty(&*d).unwrap_or_default());
    }
}

#[derive(Default)]
pub struct MemorySettings(pub Mutex<BTreeMap<String, String>>);

impl KeyValueStore for MemorySettings {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: Option<&str>) {
        let mut d = self.0.lock().unwrap();
        match value {
            Some(v) => d.insert(key.into(), v.into()),
            None => d.remove(key),
        };
    }
}
