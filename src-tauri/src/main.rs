#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acp_client;
mod commands;
mod error;
mod events;
mod framing;
mod session_manager;
mod state;

use std::sync::Arc;

use acp_client::{AcpClient, WslConfig};
use session_manager::SessionManager;
use state::{AcpReaderState, AppState};
use tauri::Manager;
use tokio::sync::Mutex;
use tracing_subscriber::EnvFilter;

fn main() {
    init_tracing();

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("data.db");

            let sessions = tauri::async_runtime::block_on(SessionManager::new(&db_path))?;
            let reader = AcpReaderState::default();
            let acp = AcpClient::new(WslConfig::from_env(), Arc::new(reader.clone()));
            let state = AppState {
                acp: Arc::new(Mutex::new(acp)),
                reader,
                sessions,
            };

            app.manage(state.clone());

            let app_handle = app.handle().clone();
            let acp = state.acp.clone();
            tauri::async_runtime::spawn(async move {
                events::emit_debug(&app_handle, "info", "acp", "ACP connect starting");
                let status = {
                    let mut client = acp.lock().await;
                    match client.ensure_connected().await {
                        Ok(()) => {
                            events::emit_debug(&app_handle, "info", "acp", "ACP connected");
                            "online"
                        }
                        Err(error) => {
                            events::emit_debug(
                                &app_handle,
                                "error",
                                "acp",
                                &format!("ACP connect failed: {}", error.to_frontend()),
                            );
                            tracing::warn!(
                                "Hermes ACP startup connection failed: {}",
                                error.to_frontend()
                            );
                            "offline"
                        }
                    }
                };
                let _ = events::emit_connected(&app_handle, status);
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::create_session,
            commands::list_sessions,
            commands::get_session_messages,
            commands::delete_session,
            commands::send_message
        ])
        .run(tauri::generate_context!())
        .expect("error while running Hermes Agent");
}

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}
