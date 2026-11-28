use serde::Serialize;

/// 统一错误类型：前端拿到 { code, message }。
#[derive(Debug, thiserror::Error)]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
}

impl AppError {
    pub fn new(code: &'static str, msg: impl Into<String>) -> Self {
        AppError { code, message: msg.into() }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::new("db", e.to_string())
    }
}
impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::new("io", e.to_string())
    }
}
impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::new("json", e.to_string())
    }
}
impl From<String> for AppError {
    fn from(e: String) -> Self {
        AppError::new("err", e)
    }
}
impl From<csv::Error> for AppError {
    fn from(e: csv::Error) -> Self {
        AppError::new("csv", e.to_string())
    }
}
impl<T> From<csv::IntoInnerError<T>> for AppError {
    fn from(e: csv::IntoInnerError<T>) -> Self {
        AppError::new("csv", e.to_string())
    }
}
impl From<image::ImageError> for AppError {
    fn from(e: image::ImageError) -> Self {
        AppError::new("image", e.to_string())
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(2))?;
        m.serialize_entry("code", self.code)?;
        m.serialize_entry("message", &self.message)?;
        m.end()
    }
}

pub type AppResult<T> = Result<T, AppError>;
