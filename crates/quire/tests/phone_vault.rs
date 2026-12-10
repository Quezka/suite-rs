//! old phone vault (kotlin `Vault.kt` format) opens with its master ; making the new vault brings its logins over

use std::cell::RefCell;
use std::rc::Rc;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use quire::application::errors::AppResult;
use quire::application::vault::{LegacyVault, VaultFile, VaultService};
use quire::domain::vault::Login;
use quire::infrastructure::clock::SystemClock;
use quire::infrastructure::phone_vault::open_blob;
use quire::infrastructure::vault::ScryptAesGcm;

fn kotlin_blob(master: &str, rounds: u32) -> Vec<u8> {
    let salt = [7u8; 16];
    let nonce = [9u8; 12];
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(master.as_bytes(), &salt, rounds, &mut key);
    let json = r#"{"logins":[{"id":"a1","title":"Bank","username":"mario","password":"s3cret!","url":"","notes":"","updated":"2026-12-01T10:00:00"}]}"#;
    let sealed = Aes256Gcm::new_from_slice(&key).unwrap()
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: json.as_bytes(), aad: b"quire-vault" }).unwrap();
    [b"QVLTA".as_slice(), &salt, &nonce, &sealed].concat()
}

#[test]
fn a_kotlin_vault_opens_with_its_master_only() {
    let blob = kotlin_blob("correct horse", 1000);
    let logins = open_blob(&blob, "correct horse", 1000).unwrap();
    assert_eq!(logins.len(), 1);
    assert_eq!(logins[0].title, "Bank");
    assert_eq!(logins[0].password, "s3cret!");
    assert!(open_blob(&blob, "wrong horse", 1000).is_err());
    assert!(open_blob(b"nope", "correct horse", 1000).is_err());
}

struct Mem(RefCell<Option<Vec<u8>>>);
impl VaultFile for Mem {
    fn read(&self) -> Option<Vec<u8>> { self.0.borrow().clone() }
    fn write(&self, data: &[u8]) -> AppResult { *self.0.borrow_mut() = Some(data.to_vec()); Ok(()) }
}

struct Old(Vec<u8>);
impl LegacyVault for Old {
    fn present(&self) -> bool { true }
    fn read(&self, master: &str) -> AppResult<Vec<Login>> {
        open_blob(&self.0, master, 1000).map_err(|_| quire::application::errors::AppError::Storage("wrong".into()))
    }
}

#[test]
fn making_the_vault_brings_the_old_logins_over() {
    let v = VaultService::new(Rc::new(Mem(RefCell::new(None))), Rc::new(ScryptAesGcm { log_n: 4 }), Rc::new(SystemClock))
        .with_legacy(Some(Rc::new(Old(kotlin_blob("correct horse", 1000)))));
    assert!(v.has_legacy());
    assert!(v.create("wrong horse", "wrong horse").is_err());
    assert!(!v.exists());
    v.create("correct horse", "correct horse").unwrap();
    assert_eq!(v.logins("").unwrap()[0].username, "mario");
    assert!(!v.has_legacy());
}
