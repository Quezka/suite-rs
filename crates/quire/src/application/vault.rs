//! the password vault: an encrypted file on this device (never in the db -> never synced); unlocked = key + logins in
//! memory until `lock` or 5 idle minutes (= python `application/services/vault.py`, same file format)

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde_json::{json, Value};

use super::errors::{AppError, AppResult};
use super::ports::Clock;
use crate::domain::errors::ValidationError;
use crate::domain::vault::{check_master, generate_password, strength, Login};

pub const MAGIC: &[u8] = b"QVLT1"; // file = MAGIC + salt (16) + sealed JSON
pub const SALT: usize = 16;
pub const IDLE_LOCK_SECONDS: i64 = 5 * 60;

pub trait VaultFile {
    fn read(&self) -> Option<Vec<u8>>;
    fn write(&self, data: &[u8]) -> AppResult;
}

/// the old phone app's vault (kotlin `QVLTA`), read once with its master password ; Err = wrong password | damaged
pub trait LegacyVault {
    fn present(&self) -> bool;
    fn read(&self, master: &str) -> AppResult<Vec<Login>>;
}

/// key from the master password (slow on purpose) + authenticated encryption; `open` = Err on wrong key | tampering
pub trait VaultCrypto {
    fn new_salt(&self, size: usize) -> Vec<u8>;
    fn derive(&self, master: &str, salt: &[u8]) -> Vec<u8>;
    fn seal(&self, key: &[u8], plain: &[u8]) -> Vec<u8>;
    fn open(&self, key: &[u8], sealed: &[u8]) -> Result<Vec<u8>, ()>;
    fn random_index(&self, n: usize) -> usize;
}

pub struct VaultService {
    pub file: Rc<dyn VaultFile>,
    pub crypto: Rc<dyn VaultCrypto>,
    pub clock: Rc<dyn Clock>,
    key: RefCell<Option<Vec<u8>>>,
    salt: RefCell<Vec<u8>>,
    logins: RefCell<Vec<Login>>,
    touched: Cell<i64>,
    /// android: kotlin app's vault, brought over when the new vault is made
    pub legacy: Option<Rc<dyn LegacyVault>>,
}

fn invalid(m: &'static str) -> AppError {
    ValidationError(m).into()
}

impl VaultService {
    pub fn new(file: Rc<dyn VaultFile>, crypto: Rc<dyn VaultCrypto>, clock: Rc<dyn Clock>) -> Self {
        Self { file, crypto, clock, key: RefCell::default(), salt: RefCell::default(), logins: RefCell::default(), touched: Cell::new(0), legacy: None }
    }

    pub fn with_legacy(mut self, legacy: Option<Rc<dyn LegacyVault>>) -> Self {
        self.legacy = legacy;
        self
    }

    fn now(&self) -> i64 {
        self.clock.now().and_utc().timestamp()
    }

    pub fn exists(&self) -> bool {
        self.file.read().is_some()
    }

    /// an old phone vault waits to be brought over (asked for on the "make your vault" card)
    pub fn has_legacy(&self) -> bool {
        !self.exists() && self.legacy.as_ref().is_some_and(|l| l.present())
    }

    pub fn unlocked(&self) -> bool {
        self.key.borrow().is_some()
    }

    pub fn create(&self, master: &str, again: &str) -> AppResult {
        if self.exists() {
            return Err(invalid("There is already a vault on this device."));
        }
        if master != again {
            return Err(invalid("The two passwords are different."));
        }
        check_master(master)?;
        // old phone vault: same master opens it, its logins come over (wrong master -> no new vault yet)
        let carried = match self.legacy.as_ref().filter(|l| l.present()) {
            Some(l) => l.read(master).map_err(|_| invalid("That isn't the master password of your old vault."))?,
            None => Vec::new(),
        };
        let salt = self.crypto.new_salt(SALT);
        *self.key.borrow_mut() = Some(self.crypto.derive(master, &salt));
        *self.salt.borrow_mut() = salt;
        *self.logins.borrow_mut() = carried;
        self.save_file()?;
        self.touch();
        Ok(())
    }

    pub fn unlock(&self, master: &str) -> AppResult {
        let blob = self.file.read().ok_or_else(|| AppError::NotFound("No vault yet.".into()))?;
        if !blob.starts_with(MAGIC) || blob.len() < MAGIC.len() + SALT {
            return Err(invalid("The vault file is damaged."));
        }
        let salt = blob[MAGIC.len()..MAGIC.len() + SALT].to_vec();
        let key = self.crypto.derive(master, &salt);
        let plain = self.crypto.open(&key, &blob[MAGIC.len() + SALT..]).map_err(|_| invalid("Wrong master password."))?;
        let data: Value = serde_json::from_slice(&plain).map_err(|_| invalid("The vault file is damaged."))?;
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let logins = data.get("logins").and_then(Value::as_array).cloned().unwrap_or_default().iter().map(|v| Login {
            id: s(v, "id"), title: s(v, "title"), username: s(v, "username"), password: s(v, "password"), url: s(v, "url"),
            notes: s(v, "notes"), updated: s(v, "updated"),
        }).collect();
        *self.key.borrow_mut() = Some(key);
        *self.salt.borrow_mut() = salt;
        *self.logins.borrow_mut() = logins;
        self.touch();
        Ok(())
    }

    pub fn lock(&self) {
        if let Some(k) = self.key.borrow_mut().as_mut() {
            k.iter_mut().for_each(|b| *b = 0);
        }
        *self.key.borrow_mut() = None;
        self.logins.borrow_mut().clear();
    }

    pub fn touch(&self) {
        self.touched.set(self.now());
    }

    /// true = was open, locked itself now (nothing done for 5 min)
    pub fn lock_if_idle(&self) -> bool {
        if self.unlocked() && self.now() - self.touched.get() >= IDLE_LOCK_SECONDS {
            self.lock();
            return true;
        }
        false
    }

    pub fn change_master(&self, old: &str, new: &str, again: &str) -> AppResult {
        self.need_open()?;
        if new != again {
            return Err(invalid("The two passwords are different."));
        }
        check_master(new)?;
        if Some(self.crypto.derive(old, &self.salt.borrow())) != *self.key.borrow() {
            return Err(invalid("Wrong master password."));
        }
        let salt = self.crypto.new_salt(SALT);
        *self.key.borrow_mut() = Some(self.crypto.derive(new, &salt));
        *self.salt.borrow_mut() = salt;
        self.save_file()
    }

    pub fn generate(&self) -> String {
        let c = self.crypto.clone();
        generate_password(20, true, &mut |n| c.random_index(n))
    }

    pub fn strength(&self, password: &str) -> u8 {
        strength(password)
    }

    pub fn logins(&self, query: &str) -> AppResult<Vec<Login>> {
        self.need_open()?;
        self.touch();
        let mut out: Vec<Login> = self.logins.borrow().iter().filter(|l| l.matches(query)).cloned().collect();
        out.sort_by_key(|l| l.title.to_lowercase());
        Ok(out)
    }

    pub fn login(&self, id: &str) -> AppResult<Login> {
        self.need_open()?;
        self.logins.borrow().iter().find(|l| l.id == id).cloned().ok_or_else(|| AppError::NotFound("That login is gone.".into()))
    }

    pub fn save(&self, id: Option<&str>, data: &Login) -> AppResult<Login> {
        self.need_open()?;
        let id = id.map(String::from).unwrap_or_else(|| self.crypto.new_salt(8).iter().map(|b| format!("{b:02x}")).collect());
        let login = Login { id, title: data.title.trim().into(), username: data.username.trim().into(), url: data.url.trim().into(),
            updated: self.clock.now().format("%Y-%m-%dT%H:%M:%S").to_string(), ..data.clone() };
        login.validate()?;
        {
            let mut all = self.logins.borrow_mut();
            all.retain(|l| l.id != login.id);
            all.push(login.clone());
        }
        self.save_file()?;
        self.touch();
        Ok(login)
    }

    pub fn delete(&self, id: &str) -> AppResult {
        self.need_open()?;
        self.logins.borrow_mut().retain(|l| l.id != id);
        self.save_file()?;
        self.touch();
        Ok(())
    }

    pub fn restore(&self, login: &Login) -> AppResult {
        self.need_open()?;
        {
            let mut all = self.logins.borrow_mut();
            all.retain(|l| l.id != login.id);
            all.push(login.clone());
        }
        self.save_file()
    }

    fn need_open(&self) -> AppResult {
        if self.key.borrow().is_none() {
            return Err(invalid("The vault is locked."));
        }
        Ok(())
    }

    fn save_file(&self) -> AppResult {
        // same keys + order as python dataclasses.asdict(Login)
        let rows: Vec<Value> = self.logins.borrow().iter().map(|l| json!({"id": l.id, "title": l.title, "username": l.username,
            "password": l.password, "url": l.url, "notes": l.notes, "updated": l.updated})).collect();
        let plain = serde_json::to_vec(&json!({"logins": rows})).map_err(|e| AppError::Storage(e.to_string()))?;
        let key = self.key.borrow().clone().ok_or_else(|| invalid("The vault is locked."))?;
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&self.salt.borrow());
        out.extend_from_slice(&self.crypto.seal(&key, &plain));
        self.file.write(&out)
    }
}
