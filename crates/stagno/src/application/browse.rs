//! what the window uses from the rules (screens never reach into the domain themselves)

pub use crate::domain::address::{parse, Address, HOME};
pub use crate::domain::i18n::{detect_language, language, set_language, t, tf};
pub use crate::domain::pages::{escape, query_value, render, scheme, set_scheme};
