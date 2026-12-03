//! ligature's small settings file `~/.config/Ligature/settings.json` (= python `infrastructure/settings.py`)
//! + old qt `Ligature.conf` read once for recent files + folder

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
    base.join("Ligature")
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
pub struct MemorySettings(pub std::cell::RefCell<Vec<(String, String)>>);

impl KeyValueStore for MemorySettings {
    fn get(&self, key: &str) -> Option<String> {
        self.0.borrow().iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }
    fn set(&self, key: &str, value: Option<&str>) {
        let mut v = self.0.borrow_mut();
        v.retain(|(k, _)| k != key);
        if let Some(x) = value {
            v.push((key.into(), x.into()));
        }
    }
}

/// python qt `QSettings` ini: `recent=a, b, c` + `folder=...` (values with `,` quoted)
pub fn qt_recent(conf: &str) -> (Vec<String>, Option<String>) {
    let mut recent = vec![];
    let mut folder = None;
    let mut general = true;
    for line in conf.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            general = line == "[General]";
            continue;
        }
        if !general {
            continue;
        }
        if let Some(v) = line.strip_prefix("recent=") {
            recent = split_qt_list(v);
        } else if let Some(v) = line.strip_prefix("folder=") {
            folder = Some(unquote(v));
        }
    }
    (recent, folder)
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        v[1..v.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        v.into()
    }
}

fn split_qt_list(v: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = v.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if quoted => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            ',' if !quoted => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_qt_recent_list() {
        let conf = "[General]\nfolder=/home/a/D\nrecent=/home/a/D/x.ligature, \"/home/a/D/y, z.ligature\"\nui_scale=90\n\n[window]\ngeometry=@ByteArray(x)\n";
        let (recent, folder) = qt_recent(conf);
        assert_eq!(recent, vec!["/home/a/D/x.ligature", "/home/a/D/y, z.ligature"]);
        assert_eq!(folder.as_deref(), Some("/home/a/D"));
    }
}
