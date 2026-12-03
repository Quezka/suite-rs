//! errors shown to user (translated) (= python `application/errors.py`)

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppError {
    /// not a model facet opens
    FileFormat(String),
    /// missing, no permission
    FileAccess(String),
    NoModel(String),
    /// picked points don't make that measurement
    Measure(String),
}

impl AppError {
    pub fn message(&self) -> &str {
        match self {
            AppError::FileFormat(m) | AppError::FileAccess(m) | AppError::NoModel(m) | AppError::Measure(m) => m,
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

pub type AppResult<T = ()> = Result<T, AppError>;
