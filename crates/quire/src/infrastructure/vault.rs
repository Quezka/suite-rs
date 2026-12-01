//! the vault on disk: scrypt (2^16, 8, 1) -> AES-256-GCM key, AAD "quire-vault"; `<db>.vault`, user-only, never synced
//! (= python `infrastructure/vault.py`, byte for byte)

use std::cell::RefCell;
use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};

use crate::application::errors::{AppError, AppResult};
use crate::application::vault::{VaultCrypto, VaultFile};

const NONCE: usize = 12;
const AAD: &[u8] = b"quire-vault";

pub struct ScryptAesGcm {
    pub log_n: u8,
}

impl Default for ScryptAesGcm {
    fn default() -> Self {
        Self { log_n: 16 } // 64 MB, ~0.2 s: slow for guessers, fine to unlock
    }
}

fn random_bytes(n: usize) -> Vec<u8> {
    let mut out = vec![0u8; n];
    getrandom::fill(&mut out).expect("OS random numbers");
    out
}

impl VaultCrypto for ScryptAesGcm {
    fn new_salt(&self, size: usize) -> Vec<u8> {
        random_bytes(size)
    }

    fn derive(&self, master: &str, salt: &[u8]) -> Vec<u8> {
        let params = scrypt::Params::new(self.log_n, 8, 1, 32).expect("scrypt params");
        let mut key = vec![0u8; 32];
        scrypt::scrypt(master.as_bytes(), salt, &params, &mut key).expect("scrypt");
        key
    }

    fn seal(&self, key: &[u8], plain: &[u8]) -> Vec<u8> {
        let cipher = Aes256Gcm::new_from_slice(key).expect("32-byte key");
        let nonce = random_bytes(NONCE);
        let mut out = nonce.clone();
        out.extend(cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: AAD }).expect("aes-gcm"));
        out
    }

    fn open(&self, key: &[u8], sealed: &[u8]) -> Result<Vec<u8>, ()> {
        if sealed.len() < NONCE {
            return Err(());
        }
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| ())?;
        cipher.decrypt(Nonce::from_slice(&sealed[..NONCE]), Payload { msg: &sealed[NONCE..], aad: AAD }).map_err(|_| ())
    }

    fn random_index(&self, n: usize) -> usize {
        // rejection sampling: no modulo bias
        let limit = u32::MAX - u32::MAX % n as u32;
        loop {
            let b = random_bytes(4);
            let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            if v < limit {
                return (v % n as u32) as usize;
            }
        }
    }
}

pub struct VaultFileOnDisk(pub PathBuf);

impl VaultFile for VaultFileOnDisk {
    fn read(&self) -> Option<Vec<u8>> {
        std::fs::read(&self.0).ok()
    }

    fn write(&self, data: &[u8]) -> AppResult {
        use std::io::Write;
        let io = |e: std::io::Error| AppError::Storage(e.to_string());
        if let Some(dir) = self.0.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let partial = self.0.with_extension("partial");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut f = options.open(&partial).map_err(io)?;
        f.write_all(data).map_err(io)?;
        f.sync_all().map_err(io)?;
        std::fs::rename(&partial, &self.0).map_err(io) // never half a vault
    }
}

/// tests + --demo: nothing on disk
#[derive(Default)]
pub struct MemoryVaultFile(pub RefCell<Option<Vec<u8>>>);

impl VaultFile for MemoryVaultFile {
    fn read(&self) -> Option<Vec<u8>> {
        self.0.borrow().clone()
    }

    fn write(&self, data: &[u8]) -> AppResult {
        *self.0.borrow_mut() = Some(data.to_vec());
        Ok(())
    }
}
