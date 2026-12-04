//! what goes wrong, in user's words (= python `application/errors.py`)

#[derive(Clone, Debug, PartialEq)]
pub enum AppError {
    /// bad input | not possible
    Invalid(String),
    NotFound(String),
    /// server | network
    Source(String),
}

impl AppError {
    pub fn message(&self) -> &str {
        match self {
            AppError::Invalid(s) | AppError::NotFound(s) | AppError::Source(s) => s,
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl From<crate::domain::errors::ValidationError> for AppError {
    fn from(e: crate::domain::errors::ValidationError) -> Self {
        AppError::Invalid(e.0)
    }
}

pub type AppResult<T = ()> = Result<T, AppError>;

pub fn invalid(s: &str) -> AppError {
    AppError::Invalid(s.into())
}
