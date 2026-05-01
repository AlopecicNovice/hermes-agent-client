use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("WSL is not installed or wsl.exe is unavailable: {0}")]
    WslNotInstalled(String),
    #[error("Hermes Agent command failed: {0}")]
    HermesNotFound(String),
    #[error("ACP process is not connected")]
    AcpDisconnected,
    #[error("ACP protocol error: {0}")]
    AcpProtocolError(String),
    #[error("ACP remote error {code}: {message}")]
    AcpRemoteError { code: i64, message: String },
    #[error("Request timed out: {0}")]
    Timeout(String),
    #[error("Session is busy: {0}")]
    QueueBusy(String),
    #[error("Cancelled: {0}")]
    Cancelled(String),
    #[error("Database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Tauri error: {0}")]
    Tauri(#[from] tauri::Error),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Not found: {0}")]
    NotFound(String),
}

impl AppError {
    pub fn to_frontend(&self) -> String {
        match self {
            Self::WslNotInstalled(msg) => format!("WslNotInstalled:{msg}"),
            Self::HermesNotFound(msg) => format!("HermesNotFound:{msg}"),
            Self::AcpDisconnected => "AcpDisconnected:ACP process is not connected".to_string(),
            Self::AcpProtocolError(msg) => format!("AcpProtocolError:{msg}"),
            Self::AcpRemoteError { code, message } => {
                format!("AcpRemoteError:{code}:{message}")
            }
            Self::Timeout(msg) => format!("Timeout:{msg}"),
            Self::QueueBusy(msg) => format!("QueueBusy:{msg}"),
            Self::Cancelled(msg) => format!("Cancelled:{msg}"),
            Self::Database(err) => format!("Database:{err}"),
            Self::Io(err) => format!("Io:{err}"),
            Self::Json(err) => format!("Json:{err}"),
            Self::Tauri(err) => format!("Tauri:{err}"),
            Self::InvalidInput(msg) => format!("InvalidInput:{msg}"),
            Self::NotFound(msg) => format!("NotFound:{msg}"),
        }
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_frontend())
    }
}
