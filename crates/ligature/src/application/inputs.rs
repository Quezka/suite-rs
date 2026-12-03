//! what ui sends on edit (= python `application/inputs.py`)

use crate::domain::{ClassKind, LinkKind, Mapping, DEFAULT_TYPE};

#[derive(Clone, Debug, PartialEq)]
pub struct AttributeInput {
    pub name: String,
    pub r#type: String,
    pub key: bool,
    pub optional: bool,
}

impl AttributeInput {
    pub fn new(name: &str) -> Self {
        AttributeInput { name: name.into(), r#type: DEFAULT_TYPE.into(), key: false, optional: false }
    }
    pub fn typed(name: &str, r#type: &str) -> Self {
        AttributeInput { r#type: r#type.into(), ..Self::new(name) }
    }
    pub fn key(mut self) -> Self {
        self.key = true;
        self
    }
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityInput {
    pub name: String,
    pub attributes: Vec<AttributeInput>,
    pub weak: bool,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticipantInput {
    pub entity_id: String,
    /// "(0,N)"
    pub cardinality: String,
    pub role: String,
}

impl ParticipantInput {
    pub fn new(entity_id: &str, cardinality: &str) -> Self {
        ParticipantInput { entity_id: entity_id.into(), cardinality: cardinality.into(), role: String::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelationshipInput {
    pub name: String,
    pub participants: Vec<ParticipantInput>,
    pub attributes: Vec<AttributeInput>,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClassInput {
    pub name: String,
    pub kind: ClassKind,
    /// one per line: "- nome: String"
    pub attributes: String,
    /// one per line: "+ getNome(): String"
    pub operations: String,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkInput {
    pub kind: LinkKind,
    pub source_multiplicity: String,
    pub target_multiplicity: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeneralisationInput {
    pub children: Vec<String>,
    pub total: bool,
    pub exclusive: bool,
    pub mapping: Mapping,
}
