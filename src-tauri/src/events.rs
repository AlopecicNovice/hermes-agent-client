use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::acp_client::PromptUsage;
use crate::session_manager::SessionSummary;

pub const ACP_THOUGHT: &str = "acp:thought";
pub const ACP_REPLY_START: &str = "acp:reply_start";
pub const ACP_REPLY_CHUNK: &str = "acp:reply_chunk";
pub const ACP_REPLY_DONE: &str = "acp:reply_done";
pub const ACP_ERROR: &str = "acp:error";
pub const ACP_CONNECTED: &str = "acp:connected";
pub const ACP_DEBUG: &str = "acp:debug";
pub const SESSION_UPDATED: &str = "session:updated";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageEventPayload {
    pub session_id: String,
    pub message_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyDonePayload {
    pub session_id: String,
    pub message_id: String,
    pub tokens: Option<i64>,
    pub usage: Option<PromptUsage>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub session_id: String,
    pub message_id: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedPayload {
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUpdatedPayload {
    pub session: SessionSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugPayload {
    pub timestamp: String,
    pub level: String,
    pub category: String,
    pub message: String,
    pub detail: Option<String>,
}

pub fn emit_reply_start(
    app: &AppHandle,
    session_id: &str,
    message_id: &str,
) -> Result<(), tauri::Error> {
    app.emit(
        ACP_REPLY_START,
        MessageEventPayload {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            text: String::new(),
        },
    )
}

pub fn emit_thought(
    app: &AppHandle,
    session_id: &str,
    message_id: &str,
    text: &str,
) -> Result<(), tauri::Error> {
    app.emit(
        ACP_THOUGHT,
        MessageEventPayload {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            text: text.to_string(),
        },
    )
}

pub fn emit_reply_chunk(
    app: &AppHandle,
    session_id: &str,
    message_id: &str,
    text: &str,
) -> Result<(), tauri::Error> {
    app.emit(
        ACP_REPLY_CHUNK,
        MessageEventPayload {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            text: text.to_string(),
        },
    )
}

pub fn emit_reply_done(
    app: &AppHandle,
    session_id: &str,
    message_id: &str,
    tokens: Option<i64>,
    usage: Option<PromptUsage>,
) -> Result<(), tauri::Error> {
    app.emit(
        ACP_REPLY_DONE,
        ReplyDonePayload {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            tokens,
            usage,
        },
    )
}

pub fn emit_error(
    app: &AppHandle,
    session_id: &str,
    message_id: &str,
    message: &str,
) -> Result<(), tauri::Error> {
    app.emit(
        ACP_ERROR,
        ErrorPayload {
            session_id: session_id.to_string(),
            message_id: message_id.to_string(),
            message: message.to_string(),
        },
    )
}

pub fn emit_connected(app: &AppHandle, status: &str) -> Result<(), tauri::Error> {
    app.emit(
        ACP_CONNECTED,
        ConnectedPayload {
            status: status.to_string(),
        },
    )
}

pub fn emit_session_updated(app: &AppHandle, session: SessionSummary) -> Result<(), tauri::Error> {
    app.emit(SESSION_UPDATED, SessionUpdatedPayload { session })
}

pub fn emit_debug(app: &AppHandle, level: &str, category: &str, message: &str) {
    let _ = app.emit(
        ACP_DEBUG,
        DebugPayload {
            timestamp: Utc::now().to_rfc3339(),
            level: level.to_string(),
            category: category.to_string(),
            message: message.to_string(),
            detail: None,
        },
    );
}
