//! errors shown to user (= python `application/errors.py`): english template + named values ; ui translates the template, then fills it

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    General,
    NotFound,
    FileFormat,
    FileAccess,
    InvalidInput,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppError {
    pub kind: Kind,
    pub template: String,
    pub values: Vec<(String, String)>,
}

impl AppError {
    pub fn new(kind: Kind, template: &str, values: &[(&str, &str)]) -> Self {
        AppError { kind, template: template.into(), values: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }
    pub fn not_found(template: &str, values: &[(&str, &str)]) -> Self {
        Self::new(Kind::NotFound, template, values)
    }
    pub fn format(template: &str, values: &[(&str, &str)]) -> Self {
        Self::new(Kind::FileFormat, template, values)
    }
    pub fn access(template: &str, values: &[(&str, &str)]) -> Self {
        Self::new(Kind::FileAccess, template, values)
    }
    pub fn invalid(template: &str) -> Self {
        Self::new(Kind::InvalidInput, template, &[])
    }
    /// english sentence
    pub fn message(&self) -> String {
        let mut s = self.template.clone();
        for (k, v) in &self.values {
            s = s.replace(&format!("{{{k}}}"), v);
        }
        s
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

pub type AppResult<T = ()> = Result<T, AppError>;
