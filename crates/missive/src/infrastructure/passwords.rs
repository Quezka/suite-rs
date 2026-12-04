//! secrets in os keyring, never db (= python `infrastructure/passwords.py`: service `Missive`, user `account-<id>`)

use std::collections::HashMap;
use std::sync::Mutex;

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::PasswordStore;

pub const SERVICE: &str = "Missive";

pub struct KeyringPasswords;

fn user(id: i64) -> String {
    format!("account-{id}")
}

/// entries python wrote first, then rust's own
fn entries(id: i64) -> Vec<keyring::Entry> {
    let mut out = Vec::new();
    #[cfg(target_os = "linux")]
    {
        // python keyring: attributes {service, username} only, no `target`
        if let Ok(c) = keyring::secret_service::SsCredential::new_with_no_target(SERVICE, &user(id)) {
            out.push(keyring::Entry::new_with_credential(Box::new(c)));
        }
    }
    #[cfg(windows)]
    {
        // python wincred: target `account-N@Missive`, first account ever at target `Missive`
        if let Ok(e) = keyring::Entry::new_with_target(&format!("{}@{SERVICE}", user(id)), SERVICE, &user(id)) {
            out.push(e);
        }
    }
    if let Ok(e) = keyring::Entry::new(SERVICE, &user(id)) {
        out.push(e);
    }
    out
}

impl PasswordStore for KeyringPasswords {
    fn get(&self, id: i64) -> AppResult<String> {
        for e in entries(id) {
            if let Ok(p) = e.get_password() {
                return Ok(p);
            }
        }
        #[cfg(windows)]
        if id == 1 {
            if let Ok(p) = keyring::Entry::new_with_target(SERVICE, SERVICE, &user(id)).and_then(|e| e.get_password()) {
                return Ok(p);
            }
        }
        Err(AppError::Source("No password saved for this account.".into()))
    }
    fn set(&self, id: i64, password: &str) -> AppResult {
        let e = entries(id).into_iter().next().ok_or_else(|| AppError::Invalid("No system keyring here.".into()))?;
        e.set_password(password).map_err(|e| AppError::Invalid(e.to_string()))
    }
    fn delete(&self, id: i64) -> AppResult {
        for e in entries(id) {
            let _ = e.delete_credential();
        }
        Ok(())
    }
}

/// demo + tests: nothing saved anywhere
#[derive(Default)]
pub struct MemoryPasswords(pub Mutex<HashMap<i64, String>>);

impl PasswordStore for MemoryPasswords {
    fn get(&self, id: i64) -> AppResult<String> {
        self.0.lock().unwrap().get(&id).cloned().ok_or_else(|| AppError::Source("No password saved for this account.".into()))
    }
    fn set(&self, id: i64, password: &str) -> AppResult {
        self.0.lock().unwrap().insert(id, password.into());
        Ok(())
    }
    fn delete(&self, id: i64) -> AppResult {
        self.0.lock().unwrap().remove(&id);
        Ok(())
    }
}
