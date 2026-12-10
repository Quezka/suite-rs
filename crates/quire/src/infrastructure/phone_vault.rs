//! old phone app's vault (kotlin `vault/Vault.kt`): "QVLTA" + salt 16 + nonce 12 + aes-256-gcm(json), aad "quire-vault"
//! key = pbkdf2-sha256, 310 000 rounds ; file `<app data>/no_backup/quire.vault` ; only read, never written

use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};

use crate::application::errors::{AppError, AppResult};
use crate::application::vault::LegacyVault;
use crate::domain::vault::Login;

const MAGIC: &[u8] = b"QVLTA";
const SALT: usize = 16;
const NONCE: usize = 12;
const ROUNDS: u32 = 310_000;

pub struct PhoneVault(pub PathBuf);

/// logins in a kotlin vault blob ; Err = wrong master | not a vault
pub fn open_blob(blob: &[u8], master: &str, rounds: u32) -> Result<Vec<Login>, ()> {
    if blob.len() < MAGIC.len() + SALT + NONCE || &blob[..MAGIC.len()] != MAGIC {
        return Err(());
    }
    let salt = &blob[MAGIC.len()..MAGIC.len() + SALT];
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(master.as_bytes(), salt, rounds, &mut key);
    let sealed = &blob[MAGIC.len() + SALT..];
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| ())?;
    let plain = cipher.decrypt(Nonce::from_slice(&sealed[..NONCE]), Payload { msg: &sealed[NONCE..], aad: b"quire-vault" }).map_err(|_| ())?;
    let v: serde_json::Value = serde_json::from_slice(&plain).map_err(|_| ())?;
    let s = |o: &serde_json::Value, k: &str| o.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
    Ok(v.get("logins").and_then(|l| l.as_array()).map(|rows| rows.iter().map(|o| Login {
        id: s(o, "id"), title: s(o, "title"), username: s(o, "username"), password: s(o, "password"),
        url: s(o, "url"), notes: s(o, "notes"), updated: s(o, "updated"),
    }).collect()).unwrap_or_default())
}

impl LegacyVault for PhoneVault {
    fn present(&self) -> bool {
        self.0.exists()
    }

    fn read(&self, master: &str) -> AppResult<Vec<Login>> {
        let blob = std::fs::read(&self.0).map_err(|e| AppError::Storage(e.to_string()))?;
        open_blob(&blob, master, ROUNDS).map_err(|_| AppError::Storage("wrong master password or damaged vault".into()))
    }
}
