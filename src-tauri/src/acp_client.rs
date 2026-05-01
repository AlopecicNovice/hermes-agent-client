use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, BufWriter};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;

use crate::error::AppError;
use crate::framing::{build_request, classify_line, read_line_timeout, LineType, RequestId};
use crate::state::AcpReaderState;

#[derive(Debug, Clone)]
pub enum AcpNotification {
    Thought { text: String },
    ReplyChunk { text: String },
    Other { kind: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromptUsage {
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
}

impl PromptUsage {
    pub fn from_json(value: &Value) -> Option<Self> {
        let usage = value.get("usage")?;
        Some(Self {
            input_tokens: read_i64(usage, &["inputTokens", "input_tokens", "input"]),
            output_tokens: read_i64(usage, &["outputTokens", "output_tokens", "output"]),
            total_tokens: read_i64(usage, &["totalTokens", "total_tokens", "total"]),
        })
    }

    pub fn total(&self) -> Option<i64> {
        self.total_tokens.or_else(|| {
            Some(self.input_tokens.unwrap_or_default() + self.output_tokens.unwrap_or_default())
                .filter(|value| *value > 0)
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromptResponse {
    pub stop_reason: Option<String>,
    pub usage: Option<PromptUsage>,
}

impl PromptResponse {
    pub fn from_json(value: Value) -> Result<Self, AppError> {
        let stop_reason = value
            .get("stopReason")
            .or_else(|| value.get("stop_reason"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let usage = PromptUsage::from_json(&value);
        Ok(Self { stop_reason, usage })
    }

    pub fn token_total(&self) -> Option<i64> {
        self.usage.as_ref().and_then(PromptUsage::total)
    }
}

#[derive(Debug, Clone)]
pub struct WslConfig {
    pub executable: String,
    pub distribution: Option<String>,
    pub user: Option<String>,
    pub cwd: String,
    pub hermes_command: String,
}

impl WslConfig {
    pub fn from_env() -> Self {
        Self {
            executable: std::env::var("HERMES_WSL_EXE").unwrap_or_else(|_| "wsl.exe".to_string()),
            distribution: optional_env("HERMES_WSL_DISTRIBUTION"),
            user: optional_env("HERMES_WSL_USER"),
            cwd: std::env::var("HERMES_WSL_CWD").unwrap_or_else(|_| ".".to_string()),
            hermes_command: std::env::var("HERMES_ACP_COMMAND")
                .unwrap_or_else(|_| "hermes".to_string()),
        }
    }

    fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(distribution) = &self.distribution {
            args.push("-d".to_string());
            args.push(distribution.clone());
        }
        if let Some(user) = &self.user {
            args.push("-u".to_string());
            args.push(user.clone());
        }
        args.push(self.hermes_command.clone());
        args.push("acp".to_string());
        args
    }
}

pub struct AcpClient {
    pub wsl_config: WslConfig,
    child: Option<Child>,
    stdin: Option<Arc<Mutex<BufWriter<ChildStdin>>>>,
    reader_handle: Option<JoinHandle<()>>,
    stderr_handle: Option<JoinHandle<()>>,
    next_id: RequestId,
    state: Arc<AcpReaderState>,
    initialized: bool,
}

impl AcpClient {
    pub fn new(wsl_config: WslConfig, state: Arc<AcpReaderState>) -> Self {
        Self {
            wsl_config,
            child: None,
            stdin: None,
            reader_handle: None,
            stderr_handle: None,
            next_id: 1,
            state,
            initialized: false,
        }
    }

    pub async fn connect(&mut self) -> Result<(), AppError> {
        if self.stdin.is_some() && self.child.is_some() {
            return Ok(());
        }

        let mut command = Command::new(&self.wsl_config.executable);
        command
            .args(self.wsl_config.args())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = command.spawn().map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                AppError::WslNotInstalled(err.to_string())
            } else {
                AppError::Io(err)
            }
        })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AppError::AcpProtocolError("missing ACP stdin".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::AcpProtocolError("missing ACP stdout".to_string()))?;
        let stderr = child.stderr.take();

        self.stdin = Some(Arc::new(Mutex::new(BufWriter::new(stdin))));
        self.reader_handle = Some(spawn_reader(
            BufReader::new(stdout),
            Arc::clone(&self.state),
        ));
        self.stderr_handle = stderr.map(spawn_stderr_drain);
        self.child = Some(child);
        self.initialized = false;

        Ok(())
    }

    pub async fn initialize(&mut self) -> Result<(), AppError> {
        if self.initialized {
            return Ok(());
        }

        let response = self
            .send_request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientInfo": {
                        "name": "hermes-agent-desktop",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "capabilities": {}
                }),
            )
            .await?;

        if response.is_null() {
            return Err(AppError::AcpProtocolError(
                "initialize returned null".to_string(),
            ));
        }

        self.initialized = true;
        Ok(())
    }

    pub async fn ensure_connected(&mut self) -> Result<(), AppError> {
        self.connect().await?;
        self.initialize().await
    }

    pub async fn reconnect(&mut self) -> Result<(), AppError> {
        self.shutdown().await?;
        self.connect().await?;
        self.initialize().await
    }

    pub async fn shutdown(&mut self) -> Result<(), AppError> {
        self.initialized = false;
        self.stdin.take();

        if let Some(handle) = self.reader_handle.take() {
            handle.abort();
        }
        if let Some(handle) = self.stderr_handle.take() {
            handle.abort();
        }

        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }

        self.state.pending_responses.lock().await.clear();
        self.state.active_sessions.lock().await.clear();
        Ok(())
    }

    pub async fn create_session(&mut self) -> Result<String, AppError> {
        self.ensure_connected().await?;
        let response = self
            .send_request(
                "session/new",
                json!({
                    "protocolVersion": 1,
                    "cwd": self.wsl_config.cwd.clone(),
                    "mcpServers": []
                }),
            )
            .await?;

        response
            .get("sessionId")
            .or_else(|| response.get("session_id"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| AppError::AcpProtocolError("missing sessionId".to_string()))
    }

    pub async fn prompt(
        &mut self,
        session_id: &str,
        content: &str,
    ) -> Result<
        (
            mpsc::Receiver<AcpNotification>,
            std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<PromptResponse, AppError>> + Send>,
            >,
        ),
        AppError,
    > {
        self.ensure_connected().await?;

        {
            let active = self.state.active_sessions.lock().await;
            if active.contains_key(session_id) {
                return Err(AppError::QueueBusy(session_id.to_string()));
            }
        }

        let id = self.next_request_id();
        let (notif_tx, notif_rx) = mpsc::channel(256);
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();

        self.state
            .active_sessions
            .lock()
            .await
            .insert(session_id.to_string(), notif_tx);
        self.state
            .pending_responses
            .lock()
            .await
            .insert(id, resp_tx);

        let request = build_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [
                    { "type": "text", "text": content }
                ]
            }),
            id,
        );

        if let Err(error) = self.write_line(&request).await {
            self.state.pending_responses.lock().await.remove(&id);
            self.state.active_sessions.lock().await.remove(session_id);
            return Err(error);
        }

        let future = Box::pin(async move {
            let result = resp_rx
                .await
                .map_err(|_| AppError::Cancelled("prompt response channel closed".to_string()))??;
            PromptResponse::from_json(result)
        });

        Ok((notif_rx, future))
    }

    async fn send_request(&mut self, method: &str, params: Value) -> Result<Value, AppError> {
        self.connect().await?;
        let id = self.next_request_id();
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        self.state
            .pending_responses
            .lock()
            .await
            .insert(id, resp_tx);

        let request = build_request(method, params, id);
        if let Err(error) = self.write_line(&request).await {
            self.state.pending_responses.lock().await.remove(&id);
            return Err(error);
        }

        resp_rx
            .await
            .map_err(|_| AppError::Cancelled(format!("{method} response channel closed")))?
    }

    fn next_request_id(&mut self) -> RequestId {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    async fn write_line(&self, line: &str) -> Result<(), AppError> {
        let stdin = self.stdin.as_ref().ok_or(AppError::AcpDisconnected)?;
        let mut writer = stdin.lock().await;
        writer.write_all(line.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
        Ok(())
    }
}

pub fn spawn_reader(
    mut stdout: BufReader<ChildStdout>,
    state: Arc<AcpReaderState>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let line = match read_line_timeout(&mut stdout, Duration::from_secs(60)).await {
                Ok(line) => line,
                Err(AppError::Timeout(_)) => continue,
                Err(error) => {
                    tracing::error!("ACP reader error: {}", error.to_frontend());
                    break;
                }
            };

            match classify_line(&line) {
                LineType::Notification { method, params } => {
                    let session_id = params
                        .get("sessionId")
                        .or_else(|| params.get("session_id"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();

                    let Some(notification) = crate::framing::parse_notification(&method, &params)
                    else {
                        continue;
                    };

                    let tx = {
                        let sessions = state.active_sessions.lock().await;
                        sessions.get(&session_id).cloned()
                    };

                    if let Some(tx) = tx {
                        if tx.send(notification).await.is_err() {
                            state.active_sessions.lock().await.remove(&session_id);
                        }
                    }
                }
                LineType::Response { id, result } => {
                    let tx = state.pending_responses.lock().await.remove(&id);
                    if let Some(tx) = tx {
                        let _ = tx.send(Ok(result));
                    } else {
                        tracing::warn!("orphan ACP response id={id}");
                    }
                }
                LineType::Error { id, code, message } => {
                    let tx = state.pending_responses.lock().await.remove(&id);
                    if let Some(tx) = tx {
                        let _ = tx.send(Err(AppError::AcpRemoteError { code, message }));
                    } else {
                        tracing::warn!("orphan ACP error response id={id}");
                    }
                }
                LineType::Invalid(raw) => {
                    tracing::warn!("invalid ACP JSON-RPC line: {raw}");
                }
            }
        }

        let mut pending = state.pending_responses.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(Err(AppError::AcpProtocolError(
                "ACP reader exited".to_string(),
            )));
        }
        state.active_sessions.lock().await.clear();
    })
}

fn spawn_stderr_drain(stderr: ChildStderr) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stderr);
        let mut line = String::new();

        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) => break,
                Ok(_) => tracing::debug!("hermes stderr: {}", line.trim_end()),
                Err(error) => {
                    tracing::warn!("failed to read hermes stderr: {error}");
                    break;
                }
            }
        }
    })
}

fn optional_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn read_i64(value: &Value, names: &[&str]) -> Option<i64> {
    names
        .iter()
        .find_map(|name| value.get(name).and_then(Value::as_i64))
}
