//! errors shown to user (translated) (= python `application/errors.py`)

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppError {
    NotFound(String),
    /// not a ligature diagram | picture without one
    FileFormat(String),
    /// missing, no permission, disk full
    FileAccess(String),
}

impl AppError {
    pub fn message(&self) -> &str {
        match self {
            AppError::NotFound(m) | AppError::FileFormat(m) | AppError::FileAccess(m) => m,
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

pub type AppResult<T = ()> = Result<T, AppError>;
