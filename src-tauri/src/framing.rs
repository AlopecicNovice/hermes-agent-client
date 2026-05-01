use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt};
use tokio::time;

use crate::acp_client::AcpNotification;
use crate::error::AppError;

pub type RequestId = u64;

#[derive(Debug)]
pub enum LineType {
    Notification {
        method: String,
        params: Value,
    },
    Response {
        id: RequestId,
        result: Value,
    },
    Error {
        id: RequestId,
        code: i64,
        message: String,
    },
    Invalid(String),
}

pub fn build_request(method: &str, params: Value, id: RequestId) -> String {
    json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": params,
        "id": id
    })
    .to_string()
}

pub fn classify_line(line: &str) -> LineType {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => return LineType::Invalid(line.to_string()),
    };

    if let Some(method) = value.get("method").and_then(Value::as_str) {
        return LineType::Notification {
            method: method.to_string(),
            params: value.get("params").cloned().unwrap_or(Value::Null),
        };
    }

    let id = value.get("id").and_then(Value::as_u64).unwrap_or_default();

    if let Some(error) = value.get("error") {
        let code = error
            .get("code")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("ACP request failed")
            .to_string();
        return LineType::Error { id, code, message };
    }

    if value.get("result").is_some() {
        return LineType::Response {
            id,
            result: value.get("result").cloned().unwrap_or(Value::Null),
        };
    }

    LineType::Invalid(line.to_string())
}

pub fn parse_notification(method: &str, params: &Value) -> Option<AcpNotification> {
    if method != "session/update" {
        return None;
    }

    let update = params.get("update")?;
    let notification_type = update.get("sessionUpdate").and_then(Value::as_str)?;
    let content = update.get("content").unwrap_or(&Value::Null);
    let text = match content {
        Value::Object(_) => extract_text(&Value::Array(vec![content.clone()])),
        _ => extract_text(content),
    };

    match notification_type {
        "agent_thought_chunk" => Some(AcpNotification::Thought { text }),
        "agent_message_chunk" => Some(AcpNotification::ReplyChunk { text }),
        other => Some(AcpNotification::Other {
            kind: other.to_string(),
        }),
    }
}

fn extract_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

pub async fn read_line_timeout<R>(reader: &mut R, timeout: Duration) -> Result<String, AppError>
where
    R: AsyncBufRead + Unpin,
{
    let mut line = String::new();
    let bytes = time::timeout(timeout, reader.read_line(&mut line))
        .await
        .map_err(|_| AppError::Timeout("ACP reader idle".to_string()))??;

    if bytes == 0 {
        return Err(AppError::AcpProtocolError("ACP stdout closed".to_string()));
    }

    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}
