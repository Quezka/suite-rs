//! Passwords in the operating system's keyring (GNOME Keyring / KWallet through Secret Service on Linux, Credential
//! Manager on Windows), under the same service and account as the Python app, so both find them.

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::{CredentialStore, Credentials};

pub const APP_ID: &str = "io.github.quezka.Quire";

pub struct KeyringCredentials {
    /// "classeviva" (the school register) or "sync".
    pub account: String,
}

#[cfg(not(target_os = "android"))]
impl KeyringCredentials {
    fn entry(&self) -> Option<keyring::Entry> {
        keyring::Entry::new(APP_ID, &self.account).ok()
    }
}

#[cfg(not(target_os = "android"))]
impl CredentialStore for KeyringCredentials {
    fn load(&self) -> Option<Credentials> {
        let raw = self.entry()?.get_password().ok()?;
        let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
        Some(Credentials { username: v.get("username")?.as_str()?.into(), password: v.get("password")?.as_str()?.into() })
    }

    fn save(&self, c: &Credentials) -> AppResult {
        let raw = serde_json::json!({"username": c.username, "password": c.password}).to_string();
        self.entry().and_then(|e| e.set_password(&raw).ok()).ok_or_else(|| AppError::Storage(
            "Couldn't save the password in your system keyring. On Linux, make sure GNOME Keyring or KWallet is running.".into()))
    }

    fn clear(&self) -> AppResult {
        if let Some(e) = self.entry() {
            let _ = e.delete_credential();
        }
        Ok(())
    }
}

// android: no keyring -> json file @ app-private data dir (sandboxed per app, mode 600)
#[cfg(target_os = "android")]
impl KeyringCredentials {
    fn path(&self) -> std::path::PathBuf {
        crate::infrastructure::paths::data_dir().join(format!("credentials-{}.json", self.account))
    }
}

#[cfg(target_os = "android")]
impl CredentialStore for KeyringCredentials {
    fn load(&self) -> Option<Credentials> {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(self.path()).ok()?).ok()?;
        Some(Credentials { username: v.get("username")?.as_str()?.into(), password: v.get("password")?.as_str()?.into() })
    }

    fn save(&self, c: &Credentials) -> AppResult {
        use std::os::unix::fs::OpenOptionsExt;
        use std::io::Write;
        let raw = serde_json::json!({"username": c.username, "password": c.password}).to_string();
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(self.path())
            .and_then(|mut f| f.write_all(raw.as_bytes()))
            .map_err(|e| AppError::Storage(format!("Couldn't save the password: {e}")))
    }

    fn clear(&self) -> AppResult {
        let _ = std::fs::remove_file(self.path());
        Ok(())
    }
}
