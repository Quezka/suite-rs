//! saved logins for the password vault (this device only, never synced) + password rules (= python `domain/vault.py`)

use super::errors::{Checked, ValidationError};

pub const MIN_MASTER: usize = 8;
const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Login {
    pub id: String,
    pub title: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    /// ISO time of the last change
    pub updated: String,
}

impl Login {
    pub fn validate(&self) -> Checked {
        if self.title.trim().is_empty() {
            return Err(ValidationError("Give it a name."));
        }
        Ok(())
    }

    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        q.is_empty() || [&self.title, &self.username, &self.url, &self.notes].iter().any(|f| f.to_lowercase().contains(&q))
    }
}

pub fn check_master(master: &str) -> Checked {
    if master.chars().count() < MIN_MASTER {
        return Err(ValidationError("The master password needs at least 8 characters."));
    }
    Ok(())
}

/// random (`random` = uniform index source, e.g. from the OS), at least one of each kind used
pub fn generate_password(length: usize, symbols: bool, random: &mut dyn FnMut(usize) -> usize) -> String {
    let length = length.clamp(8, 128);
    let mut kinds = vec![LOWER, UPPER, DIGITS];
    if symbols {
        kinds.push(SYMBOLS);
    }
    let alphabet: Vec<char> = kinds.concat().chars().collect();
    loop {
        let out: String = (0..length).map(|_| alphabet[random(alphabet.len())]).collect();
        if kinds.iter().all(|k| out.chars().any(|c| k.contains(c))) {
            return out;
        }
    }
}

/// 0 (very weak) to 4 (strong), = python
pub fn strength(p: &str) -> u8 {
    if p.is_empty() {
        return 0;
    }
    let n = p.chars().count();
    let kinds = [LOWER, UPPER, DIGITS].iter().filter(|k| p.chars().any(|c| k.contains(c))).count()
        + usize::from(p.chars().any(|c| !c.is_alphanumeric()));
    let score = [n >= 8, n >= 12, n >= 16, kinds >= 3].iter().filter(|x| **x).count() as i32;
    let distinct = p.chars().collect::<std::collections::HashSet<_>>().len();
    (score - i32::from(distinct < 5)).clamp(0, 4) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        let mut seed = 7usize;
        let mut rnd = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
        let p = generate_password(24, true, &mut rnd);
        assert_eq!(p.chars().count(), 24);
        assert_eq!(strength(&p), 4);
        assert!(strength("abc") <= 1);
        assert_eq!(strength(""), 0);
        assert!(check_master("short").is_err());
    }
}
