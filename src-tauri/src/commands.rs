use tauri::{AppHandle, State};
use tokio::sync::mpsc;

use crate::acp_client::{AcpNotification, PromptResponse};
use crate::error::AppError;
use crate::events;
use crate::session_manager::{Message, SessionInfo, SessionSummary};
use crate::state::AppState;

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageArgs {
    pub session_id: String,
    pub content: String,
    pub user_msg_id: String,
    pub assistant_msg_id: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionIdArgs {
    pub session_id: String,
}

#[tauri::command]
pub async fn create_session(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<SessionInfo, AppError> {
    events::emit_debug(&app, "info", "acp", "ACP session/new sending");
    let wsl_session_id = {
        let mut acp = state.acp.lock().await;
        match acp.create_session().await {
            Ok(wsl_session_id) => wsl_session_id,
            Err(error) => {
                events::emit_debug(
                    &app,
                    "error",
                    "acp",
                    &format!("ACP session/new failed: {}", error.to_frontend()),
                );
                return Err(error);
            }
        }
    };
    let session = state.sessions.create_session(wsl_session_id).await?;
    events::emit_debug(&app, "info", "acp", "ACP session/new succeeded");
    Ok(session)
}

#[tauri::command]
pub async fn list_sessions(state: State<'_, AppState>) -> Result<Vec<SessionSummary>, AppError> {
    state.sessions.list_sessions().await
}

#[tauri::command]
pub async fn get_session_messages(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<Message>, AppError> {
    let args = SessionIdArgs { session_id };
    state.sessions.list_messages(&args.session_id).await
}

#[tauri::command]
pub async fn delete_session(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), AppError> {
    let args = SessionIdArgs { session_id };
    state.sessions.delete_session(&args.session_id).await
}

#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    app: AppHandle,
    session_id: String,
    content: String,
    user_msg_id: String,
    assistant_msg_id: String,
) -> Result<(), AppError> {
    let args = SendMessageArgs {
        session_id,
        content,
        user_msg_id,
        assistant_msg_id,
    };
    let content = args.content.trim().to_string();
    if content.is_empty() {
        return Err(AppError::InvalidInput(
            "message content is empty".to_string(),
        ));
    }

    let session = state.sessions.get_session(&args.session_id).await?;

    {
        let active = state.reader.active_sessions.lock().await;
        if active.contains_key(&session.wsl_session_id) {
            return Err(AppError::QueueBusy(args.session_id));
        }
    }

    state
        .sessions
        .insert_user_message(args.user_msg_id.clone(), &session.id, &content)
        .await?;
    let _ = events::emit_session_updated(&app, state.sessions.get_session(&session.id).await?);

    let assistant_message_id = args.assistant_msg_id.clone();
    state
        .sessions
        .insert_assistant_streaming(assistant_message_id.clone(), &session.id)
        .await?;
    events::emit_reply_start(&app, &session.id, &assistant_message_id)?;

    events::emit_debug(&app, "info", "acp", "ACP prompt sending");
    let (notif_rx, response_future) = {
        let mut acp = state.acp.lock().await;
        match acp.prompt(&session.wsl_session_id, &content).await {
            Ok(result) => {
                events::emit_debug(&app, "info", "acp", "ACP prompt sent, waiting");
                result
            }
            Err(error) => {
                let message = error.to_frontend();
                events::emit_debug(
                    &app,
                    "error",
                    "acp",
                    &format!("ACP prompt failed: {message}"),
                );
                let _ = state
                    .sessions
                    .update_message_error(&assistant_message_id, &message)
                    .await;
                let _ = events::emit_error(&app, &session.id, &assistant_message_id, &message);
                return Err(error);
            }
        }
    };

    let sessions = state.sessions.clone();
    let reader = state.reader.clone();
    let app_handle = app.clone();
    let local_session_id = session.id.clone();
    let wsl_session_id = session.wsl_session_id.clone();
    let message_id = assistant_message_id.clone();

    tauri::async_runtime::spawn(async move {
        run_prompt_task(
            sessions,
            reader,
            app_handle,
            local_session_id,
            wsl_session_id,
            message_id,
            notif_rx,
            response_future,
        )
        .await;
    });

    Ok(())
}

async fn run_prompt_task(
    sessions: crate::session_manager::SessionManager,
    reader: crate::state::AcpReaderState,
    app: AppHandle,
    local_session_id: String,
    wsl_session_id: String,
    message_id: String,
    mut notif_rx: mpsc::Receiver<AcpNotification>,
    mut response_future: std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<PromptResponse, AppError>> + Send>,
    >,
) {
    let mut reply = String::new();

    let response = loop {
        tokio::select! {
            notification = notif_rx.recv() => {
                if let Some(notification) = notification {
                    handle_notification(&app, &local_session_id, &message_id, notification, &mut reply);
                } else {
                    break Err(AppError::Cancelled("ACP notification channel closed".to_string()));
                }
            }
            response = &mut response_future => {
                match &response {
                    Ok(response) => {
                        events::emit_debug(
                            &app,
                            "info",
                            "acp",
                            &format!(
                                "response received: stop={}",
                                response.stop_reason.as_deref().unwrap_or("none")
                            ),
                        );
                    }
                    Err(error) => {
                        events::emit_debug(
                            &app,
                            "error",
                            "acp",
                            &format!("ACP prompt failed: {}", error.to_frontend()),
                        );
                    }
                }
                break response;
            }
        }
    };

    while let Ok(notification) = notif_rx.try_recv() {
        handle_notification(
            &app,
            &local_session_id,
            &message_id,
            notification,
            &mut reply,
        );
    }

    reader.active_sessions.lock().await.remove(&wsl_session_id);

    match response {
        Ok(response) => {
            let tokens = response.token_total();
            if let Err(error) = sessions
                .update_message_done(&message_id, &reply, tokens)
                .await
            {
                let message = error.to_frontend();
                let _ = events::emit_error(&app, &local_session_id, &message_id, &message);
                return;
            }

            let _ = events::emit_reply_done(
                &app,
                &local_session_id,
                &message_id,
                tokens,
                response.usage,
            );

            match sessions.auto_title(&local_session_id).await {
                Ok(session) => {
                    let _ = events::emit_session_updated(&app, session);
                }
                Err(error) => {
                    tracing::warn!("failed to auto title session: {}", error.to_frontend());
                }
            }
        }
        Err(error) => {
            let message = error.to_frontend();
            let _ = sessions.update_message_error(&message_id, &message).await;
            let _ = events::emit_error(&app, &local_session_id, &message_id, &message);
        }
    }
}

fn handle_notification(
    app: &AppHandle,
    session_id: &str,
    message_id: &str,
    notification: AcpNotification,
    reply: &mut String,
) {
    events::emit_debug(
        app,
        "info",
        "acp",
        &format!("notification: {}", notification_type(&notification)),
    );

    match notification {
        AcpNotification::Thought { text } => {
            if !text.is_empty() {
                let _ = events::emit_thought(app, session_id, message_id, &text);
            }
        }
        AcpNotification::ReplyChunk { text } => {
            if !text.is_empty() {
                reply.push_str(&text);
                let _ = events::emit_reply_chunk(app, session_id, message_id, &text);
            }
        }
        AcpNotification::Other { kind } => {
            tracing::debug!("ignored ACP notification: {kind}");
        }
    }
}

fn notification_type(notification: &AcpNotification) -> &str {
    match notification {
        AcpNotification::Thought { .. } => "thought",
        AcpNotification::ReplyChunk { .. } => "reply_chunk",
        AcpNotification::Other { .. } => "other",
    }
}
