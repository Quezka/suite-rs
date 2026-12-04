//! errors user can act on ; text = english key, ui translates (= python `application/errors.py`)

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    NotFound,
    NotOpen,
    FileFormat,
    FileAccess,
    Constraint,
    IncompleteRow,
    Design,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppError {
    pub kind: Kind,
    pub message: String,
}

impl AppError {
    pub fn new(kind: Kind, message: &str) -> Self {
        AppError { kind, message: message.into() }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub type AppResult<T = ()> = Result<T, AppError>;

pub fn design(m: &str) -> AppError {
    AppError::new(Kind::Design, m)
}
pub fn not_found(m: &str) -> AppError {
    AppError::new(Kind::NotFound, m)
}
pub fn not_open() -> AppError {
    AppError::new(Kind::NotOpen, "No database is open.")
}
pub fn file_format(m: &str) -> AppError {
    AppError::new(Kind::FileFormat, m)
}
pub fn file_access(m: &str) -> AppError {
    AppError::new(Kind::FileAccess, m)
}
pub fn constraint(m: &str) -> AppError {
    AppError::new(Kind::Constraint, m)
}
