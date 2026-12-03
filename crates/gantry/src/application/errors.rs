//! errors shown to user (translated) (= python `application/errors.py`)

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppError {
    General(String),
    NotFound(String),
    FileFormat(String),
    FileAccess(String),
    /// tasks would wait for each other
    Link(String),
}

impl AppError {
    pub fn message(&self) -> &str {
        match self {
            AppError::General(m) | AppError::NotFound(m) | AppError::FileFormat(m) | AppError::FileAccess(m) | AppError::Link(m) => m,
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

pub type AppResult<T = ()> = Result<T, AppError>;
