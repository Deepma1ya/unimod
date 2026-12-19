use thiserror::Error;

/// Every failure the core can produce. Nothing panics on a user-triggered path:
/// errors bubble to the Tauri command layer and are rendered as toasts.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("network: {0}")]
    Http(String),

    #[error("parse failure in {context}: {reason}")]
    Parse { context: String, reason: String },

    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("io: {0}")]
    Io(#[from] std::io::Error),

    #[error("json: {0}")]
    Json(#[from] serde_json::Error),

    #[error("toml: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("version: {0}")]
    Version(String),

    #[error("unknown source '{0}'")]
    UnknownSource(String),

    #[error("process '{0}' is not running")]
    ProcessNotFound(String),

    #[error("access denied for {0} — elevation may be required")]
    AccessDenied(String),

    #[error("invalid input: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, CoreError>;

impl CoreError {
    pub fn parse(context: impl Into<String>, reason: impl std::fmt::Display) -> Self {
        CoreError::Parse {
            context: context.into(),
            reason: reason.to_string(),
        }
    }
}

/// Serialised as a flat string so the frontend never has to know the enum shape —
/// a toast shows the message, nothing else.
impl serde::Serialize for CoreError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
