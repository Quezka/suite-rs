//! diagram rules: no io, no ui (= python `ligature/domain`)

pub mod model;
pub mod relational;

pub use model::*;
pub use relational::{to_sql, to_tables, Dialect, IssueKind};
