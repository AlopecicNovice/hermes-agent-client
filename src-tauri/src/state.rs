use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value as JsonValue;
use tokio::sync::{mpsc, oneshot, Mutex};

use crate::acp_client::{AcpClient, AcpNotification};
use crate::error::AppError;
use crate::session_manager::SessionManager;

pub type PendingResponse = oneshot::Sender<Result<JsonValue, AppError>>;

#[derive(Clone, Default)]
pub struct AcpReaderState {
    pub pending_responses: Arc<Mutex<HashMap<u64, PendingResponse>>>,
    pub active_sessions: Arc<Mutex<HashMap<String, mpsc::Sender<AcpNotification>>>>,
}

#[derive(Clone)]
pub struct AppState {
    pub acp: Arc<Mutex<AcpClient>>,
    pub reader: AcpReaderState,
    pub sessions: SessionManager,
}
