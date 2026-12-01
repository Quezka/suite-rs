//! a vault written by the Python Quire (tests/fixtures/python.vault, master "correct horse battery") opens in Rust,
//! and one Rust writes opens again (same format both ways)

use std::rc::Rc;

use quire::application::vault::{VaultFile, VaultService};
use quire::infrastructure::clock::SystemClock;
use quire::infrastructure::vault::{MemoryVaultFile, ScryptAesGcm};

#[test]
fn opens_the_python_vault_and_writes_its_own() {
    let blob = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.vault")).unwrap();
    let file = Rc::new(MemoryVaultFile::default());
    file.write(&blob).unwrap();
    let v = VaultService::new(file.clone(), Rc::new(ScryptAesGcm::default()), Rc::new(SystemClock));
    assert!(v.unlock("wrong horse").is_err());
    v.unlock("correct horse battery").unwrap();
    let all = v.logins("").unwrap();
    assert_eq!(all.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(), ["Bank", "Classeviva"]);
    assert_eq!(all[0].password, "S3cret!pass");
    assert_eq!(all[1].password, "école-ünïcode");
    v.save(None, &quire::domain::vault::Login { title: "Steam".into(), password: "p".into(), ..Default::default() }).unwrap();
    v.lock();
    let again = VaultService::new(file, Rc::new(ScryptAesGcm::default()), Rc::new(SystemClock));
    again.unlock("correct horse battery").unwrap();
    assert_eq!(again.logins("steam").unwrap().len(), 1);
}
