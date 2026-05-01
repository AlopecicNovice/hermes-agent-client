# Hermes Agent Desktop Client — 技术设计文档 v3

> 基于 PRD v0.7 + Codex 架构评审共识
> v2→v3：全局单 prompt 锁 → 多路复用 ACP reader 实现并行发送
> 目标：Tauri v2 + Vue 3 + TypeScript + Rust ACP 客户端（支持多会话并发）

---

## 1. 项目结构

```
hermes-agent-client/
├── src/                              # Vue 前端
│   ├── main.ts
│   ├── App.vue
│   ├── types/
│   │   ├── session.ts
│   │   └── message.ts
│   ├── stores/
│   │   ├── sessionStore.ts
│   │   └── chatStore.ts              # per-session 状态
│   ├── components/
│   │   ├── SessionList.vue
│   │   ├── ChatView.vue
│   │   ├── MessageList.vue
│   │   ├── MessageItem.vue
│   │   ├── MessageInput.vue
│   │   └── ThinkingIndicator.vue
│   ├── composables/
│   │   └── useHermes.ts
│   └── assets/
│       └── main.css
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── migrations/
│   │   └── 001_init.sql
│   ├── src/
│   │   ├── main.rs                   # Tauri 入口
│   │   ├── commands.rs               # 5 个 command（DTO camelCase）
│   │   ├── acp_client.rs             # ACP 进程 + 多路复用 reader
│   │   ├── framing.rs                # JSON-RPC 行协议
│   │   ├── events.rs                 # 事件定义 + emit helper
│   │   ├── session_manager.rs        # SQLite
│   │   ├── state.rs                  # AppState
│   │   └── error.rs                  # 错误类型
│   └── icons/
├── index.html
├── package.json
└── vite.config.ts
```

---

## 2. 核心变动：多路复用 ACP Reader

### 2.1 架构

```
                         ┌──────────────────────────────────────┐
                         │           Background Reader Task      │
                         │            (tokio::spawn)             │
                         │                                      │
stdout ──→ 持续读行 ──→  │  classify_line()                    │
                         │    ├─ Notification { sessionId }     │
                         │    │   └─ 查 active_sessions[session]│
                         │    │       └─ mpsc::Sender<AcpNotif> │
                         │    │                                 │
                         │    └─ Response { id }                │
                         │        └─ 查 pending_responses[id]   │
                         │            └─ oneshot::Sender<Result>│
                         │                                      │
                         │  stderr ──→ drain task (tracing)     │
                         └──────────────────────────────────────┘

Session A ── prompt() ──→ 注册 id + channel → 等 oneshot → 得回复
Session B ── prompt() ──→ 注册 id + channel → 等 oneshot → 得回复
                                    ↑ 互不阻塞，并行等待
```

**原理：** ACP 协议使用 JSON-RPC，request_id（自增整数）唯一标识每个请求，`sessionId`（UUID）标识通知归属哪个会话。reader task 持续读 stdout，根据内容类型分发：notification 按 sessionId 走 mpsc channel，response 按 id 走 oneshot channel。

### 2.2 共享状态

```rust
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc, oneshot};

/// Reader task 共享状态
pub struct AcpReaderState {
    /// 系统通知（无对应 session 的 notification）或需要广播的消息
    pub pending_responses: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<JsonValue, AppError>>>>>,
    /// 活跃 prompt 的 notification channel（session_id → sender）
    pub active_sessions: Arc<Mutex<HashMap<String, mpsc::Sender<AcpNotification>>>>,
}

pub struct AppState {
    pub acp: Arc<Mutex<AcpClient>>,
    pub reader: AcpReaderState,
    pub sessions: SessionManager,
}
```

### 2.3 ACP 客户端 (`acp_client.rs`)

```rust
pub struct AcpClient {
    wsl_config: WslConfig,
    child: Option<Child>,
    stdin: Option<Mutex<BufWriter<ChildStdin>>>,
    reader_handle: Option<JoinHandle<()>>,
    next_id: u64,
    state: Arc<AcpReaderState>,
}

impl AcpClient {
    pub async fn connect(&mut self) -> Result<(), AppError>;
    pub async fn initialize(&mut self) -> Result<(), AppError>;
    pub async fn reconnect(&mut self) -> Result<(), AppError>;
    pub async fn shutdown(&mut self) -> Result<(), AppError>;
    pub async fn create_session(&mut self) -> Result<String, AppError>;

    /// 发送 prompt，返回 notification 流 + 最终 response
    /// 这是非阻塞的——reader task 用 oneshot 给结果
    pub async fn prompt(
        &self,
        session_id: &str,
        content: &str,
    ) -> Result<(
        mpsc::Receiver<AcpNotification>,        // 通知流
        impl Future<Output = Result<PromptResponse, AppError>>,  // 最终结果
    )> {
        let id = self.next_request_id();
        let (notif_tx, notif_rx) = mpsc::channel(256);
        let (resp_tx, resp_rx) = oneshot::channel();

        // 先注册再发送，避免竞态（response 先于注册到达）
        self.state.active_sessions.lock().await.insert(session_id.to_string(), notif_tx);
        self.state.pending_responses.lock().await.insert(id, resp_tx);

        // 发送 JSON-RPC 请求
        let request = build_request("session/prompt", json!({
            "sessionId": session_id,
            "prompt": [{"type": "text", "text": content}]
        }), id);
        self.write_line(&request).await?;

        Ok((notif_rx, async move {
            let result = resp_rx.await
                .map_err(|_| AppError::Cancelled("prompt cancelled".into()))??;
            // 从 JSON value 解析 PromptResponse
            PromptResponse::from_json(result)
        }))
    }

    fn next_request_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    async fn write_line(&self, line: &str) -> Result<(), AppError> {
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(line.as_bytes()).await?;
        stdin.write_all(b"\n").await?;
        stdin.flush().await?;
        Ok(())
    }
}
```

### 2.4 Reader Task

```rust
/// 启动后台 reader task（在 connect() 中调用）
fn spawn_reader(
    mut stdout: BufReader<ChildStdout>,
    state: Arc<AcpReaderState>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let line = read_line_timeout(&mut stdout, Duration::from_secs(60)).await;
            let line = match line {
                Ok(l) => l,
                Err(AppError::Timeout(_)) => continue,  // idle timeout，继续
                Err(e) => {
                    tracing::error!("Reader error: {}", e.to_frontend());
                    break;
                }
            };

            match classify_line(&line) {
                // ── Notification ──
                // 通知没有 id 字段，通过 sessionId 分发
                LineType::Notification { method, params } => {
                    let session_id = match params.get("sessionId") {
                        Some(v) => v.as_str().unwrap_or(""),
                        None => "",
                    };
                    let notification = parse_notification(&method, &params);
                    
                    if let Some(notification) = notification {
                        let mut sessions = state.active_sessions.lock().await;
                        if let Some(tx) = sessions.get(session_id) {
                            let _ = tx.send(notification).await;
                        }
                        // 如果没有对应 session（已关闭），静默丢弃
                    }
                }

                // ── Response ──
                // Response 通过 request id 匹配
                LineType::Response { id, result } => {
                    let mut pending = state.pending_responses.lock().await;
                    if let Some(tx) = pending.remove(&id) {
                        let _ = tx.send(Ok(result));
                    } else {
                        tracing::warn!("Orphan response: id={}", id);
                    }
                }

                // ── Error ──
                LineType::Error { id, code, message } => {
                    let mut pending = state.pending_responses.lock().await;
                    if let Some(tx) = pending.remove(&id) {
                        let _ = tx.send(Err(AppError::AcpRemoteError { code, message }));
                    }
                }

                // ── Invalid ──
                LineType::Invalid(raw) => {
                    tracing::warn!("Invalid JSON-RPC line: {}", raw);
                }
            }
        }

        // Reader 退出时：通知所有 pending 请求失败
        let mut pending = state.pending_responses.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(Err(AppError::AcpProtocolError("reader exited".into())));
        }
        let mut sessions = state.active_sessions.lock().await;
        sessions.clear();
    })
}
```

### 2.5 并行能力

```
会话 A  prompt("你好")  ───→  reader 注册 id=1, sessionId="A"
会话 B  prompt("查数据") ───→  reader 注册 id=2, sessionId="B"
                              ↑ 两行代码先后执行，都不阻塞

→ id=1 的请求发往 ACP stdin（flush 后立即到对端）
→ id=2 的请求发往 ACP stdin

reader 收到 agent_thought_chunk(sessionId="A")
  → 查 active_sessions["A"] → 发给 A 的 mpsc channel

reader 收到 agent_message_chunk(sessionId="A")
  → 同上

reader 收到 response(id=1, result)
  → 查 pending_responses[1] → oneshot 发给 A
  → A 的 prompt() 完成

reader 收到 agent_thought_chunk(sessionId="B")
  → 查 active_sessions["B"] → 发给 B 的 mpsc channel

reader 收到 response(id=2, result)
  → 查 pending_responses[2] → oneshot 发给 B
  → B 的 prompt() 完成
```

**关键：** 两个 prompt 共享同一个 stdout reader。A 回复长（1 分钟）时，reader 仍然在持续读行。B 的回复可能出现在 A 的 notification 之间——reader 只看 id/sessionId 分发，不关心顺序。A 和 B 的回复可以**交织**出现在 stdout 流中而不出错。

### 2.6 与 v2 的对比

| | v2（单 prompt 锁） | v3（多路复用 reader） |
|--|----|----|
| 并发发送 | ❌ 一次一条 | ✅ 任意数量 |
| 实现复杂度 | 低 | 中（多了一个 reader task） |
| 资源消耗 | 1 个 ACP 进程 | 1 个 ACP 进程（不变） |
| Reader 数量 | 1（prompt() 内临时读） | 1（常驻后台） |
| Notification 分发 | prompt() 函数内阻塞等 | reader task 主动分发 |
| 重启 reader | 不需要 | 进程退出时需重建 |

---

## 3. Commands 调整

`send_message` 不再需要获取 prompt_lock。改为：

```rust
#[tauri::command]
async fn send_message(
    state: State<'_, AppState>,
    app: AppHandle,
    args: SendMessageArgs,
) -> Result<(), AppError> {
    // 1. 检查 acp 是否 online
    // 2. 存 user message → SQLite
    // 3. emit session:updated
    // 4. 生成 message_id（UUID）
    // 5. 插入 assistant row → SQLite（status='streaming', content=''）
    // 6. emit reply_start { sessionId, messageId }
    // 7. acp.prompt(session_id, content)
    //    → 得到 (notif_rx, response_future)
    // 8. tokio::spawn 一个 local task：
    //      loop recv notif_rx:
    //        Thought      → emit acp:thought（前端用于计时）
    //        ReplyChunk   → emit reply_chunk { sessionId, messageId, text }
    //      done 时结束
    // 9. await response_future → 得到 PromptResponse
    // 10. 更新 assistant row（content, status='done', tokens）
    // 11. emit reply_done { sessionId, messageId, tokens }
    // 12. auto_title
    // 13. emit session:updated
    //
    // 任何错误路径：
    //   - 更新 assistant row → status='error', error=...
    //   - emit error { sessionId, messageId, message }
    //   - 清理 active_sessions（drop notif_rx 会自动触发 reader 清理）
}
```

**注意**：不需要手动清理 `active_sessions` 表项——当 `notif_rx` 被 drop 后，reader task 的 `tx.send()` 会失败（channel closed），reader 可以自行清理。但更稳妥的做法是在 done/error 后显式删除。

```rust
// 在 done/error 路径末尾：
state.reader.active_sessions.lock().await.remove(&args.session_id);
```

---

## 4. `state.rs` 更新

```rust
pub struct AppState {
    pub acp: Arc<Mutex<AcpClient>>,
    pub reader: AcpReaderState,
    pub sessions: SessionManager,
}

pub struct AcpReaderState {
    pub pending_responses: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<JsonValue, AppError>>>>>,
    pub active_sessions: Arc<Mutex<HashMap<String, mpsc::Sender<AcpNotification>>>>,
}
```

不再有 `prompt_lock`。AppState 变轻了。

---

## 5. 前端变化

**前端几乎没有变化。** 并行发送是后端行为，前端不需要改：

- 原来：点击发送后按钮 disabled（因为全局锁）
- 现在：A 会话发送后按钮 disabled（因为 `sendingBySession[A]` 是 true），但 B 会话的按钮仍然可用
- 如果用户切到 B 会话发送，B 的回复会在 reader 收到后通过 Tauri events 推过来

唯一需要想的是**全局 busy 的体验**：

```typescript
// 前端全局 busy = 任意会话正在发送
const globalBusy = computed(() =>
  Object.values(chatStore.sendingBySession).some(Boolean)
)

// 这个计算只影响新会话按钮等的体验
// 每个会话的输入框只受自身 sendingBySession 影响
```

---

## 6. 改动范围（v2→v3）

| 文件 | 变化 |
|------|------|
| `state.rs` | 移除 `prompt_lock`，加 `AcpReaderState`（pending_responses + active_sessions） |
| `acp_client.rs` | 重写：`prompt()` 非阻塞返回 (notif_rx, response_future)；`spawn_reader()` 后台常驻 |
| `commands.rs` | `send_message` 去掉锁获取，改为 spawn local task 消费 notif_rx + await response |
| `events.rs` | 不变 |
| `framing.rs` | 不变（已设计好分类能力） |
| `error.rs` | 不变（Timeout 等已在枚举中） |
| `session_manager.rs` | 不变 |
| 前端 | 基本不变 |

---

> 技术设计 v3 — 2026-05-02
> 基于 PRD v0.7 + Codex 评审 + 用户需求（并行发送）
> 核心改动：ACP 多路复用 reader 替代全局单 prompt 锁
