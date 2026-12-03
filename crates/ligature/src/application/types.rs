//! enums + fixed choices for ui (= python `application/types.py`) ; ui never imports domain

pub use crate::domain::relational::{Column, ForeignKey, Issue, Table};
pub use crate::domain::{Attribute, ClassKind, Diagram, DiagramKind, Dialect, Entity, Generalisation, IssueKind, Link, LinkKind,
                        Mapping, Member, Notation, Participant, Relationship, UmlClass, Visibility, DEFAULT_TYPE, MULTIPLICITIES};

/// "(0,1)" "(1,1)" "(0,N)" "(1,N)"
pub fn cardinalities() -> Vec<String> {
    crate::domain::CARDINALITIES.iter().map(|c| c.to_string()).collect()
}

/// offered in attribute type box ; any other may be typed
pub const SQL_TYPES: [&str; 11] = ["INT", "VARCHAR(50)", "VARCHAR(100)", "CHAR(10)", "TEXT", "DATE", "TIME", "DATETIME",
                                   "DECIMAL(10,2)", "FLOAT", "BOOLEAN"];

/// "0, 2" -> "(0,2)" ; none if not one
pub fn normal_cardinality(text: &str) -> Option<String> {
    crate::domain::Cardinality::parse(text).ok().map(|c| c.to_string())
}

/// tables + problems + sql script (= python `SchemaRecord`)
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaRecord {
    pub tables: Vec<Table>,
    pub issues: Vec<Issue>,
    pub sql: String,
}
