# Hermes Agent Desktop Client — 技术设计文档 v2

> 基于 PRD v0.7 + Codex 架构评审共识
> 目标：Tauri v2 + Vue 3 + TypeScript + Rust ACP 客户端
> 变更记录：v1→v2 见文末

---

## 1. 项目结构

```
hermes-agent-client/
├── src/                              # Vue 前端
│   ├── main.ts
│   ├── App.vue
│   ├── types/
│   │   ├── session.ts                # 会话类型
│   │   └── message.ts                # 消息类型
│   ├── stores/
│   │   ├── sessionStore.ts           # Pinia 会话状态
│   │   └── chatStore.ts              # Pinia 聊天状态（per-session）
│   ├── components/
│   │   ├── SessionList.vue           # 左侧会话列表
│   │   ├── ChatView.vue              # 主对话框
│   │   ├── MessageList.vue           # 消息列表
│   │   ├── MessageItem.vue           # 单条消息
│   │   ├── MessageInput.vue          # 输入框 + 发送按钮
│   │   └── ThinkingIndicator.vue     # "正在思考..." 动画
│   ├── composables/
│   │   └── useHermes.ts              # Tauri invoke/listen 封装
│   └── assets/
│       └── main.css
├── src-tauri/
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── migrations/
│   │   └── 001_init.sql              # 初始 schema
│   ├── src/
│   │   ├── main.rs                   # Tauri 入口
│   │   ├── commands.rs               # tauri::command 定义（DTO 用 camelCase）
│   │   ├── acp_client.rs             # ACP 进程管理（spawn/drain/reconnect）
│   │   ├── framing.rs                # JSON-RPC 行协议（脱离 acp_client.rs）
│   │   ├── events.rs                 # 事件名 + payload + emit helper
│   │   ├── session_manager.rs        # SQLite 会话管理（含 migration）
│   │   ├── state.rs                  # AppState
│   │   └── error.rs                  # 错误类型（稳定 code prefix）
│   └── icons/
├── index.html
├── package.json
└── vite.config.ts
```

**v1→v2 变化：**
| 文件 | 变化 |
|------|------|
| +`events.rs` | 新增，统一管理事件定义和 emit 辅助函数 |
| +`framing.rs` | 新增，JSON-RPC 行协议独立封装，可单元测试 |
| +`migrations/` | 新增，显式 SQL 迁移脚本 |
| `acp_client.rs` | 重构，仅负责进程生命周期（spawn/drain/reconnect） |
| `error.rs` | 扩展，增加更多错误变体 + 稳定 code prefix |

---

## 2. Rust 后端详细设计

### 2.1 错误类型 (`error.rs`)

```rust
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppErrorPayload {
    pub message: String,          // 稳定 code prefix + 人类可读描述
}

#[derive(Debug)]
pub enum AppError {
    // 配置
    ConfigError(String),          // 配置读取/解析错误

    // WSL 启动前置条件
    WslNotInstalled,              // `wsl.exe` 不存在
    WslDistroNotFound(String),    // 发行版不存在
    WslUserNotFound(String),      // 用户不存在
    HermesNotFound(String),       // `hermes` 命令不在 WSL PATH 里

    // 进程管理
    ProcessSpawnFailed(String),   // spawn wsl.exe 失败
    ProcessExited(i32),           // 进程意外退出（exit code）
    IoError(String),              // stdin/stdout I/O 错误

    // ACP 协议
    JsonError(String),            // JSON 序列化/反序列化失败
    AcpProtocolError(String),     // 协议异常（method not found / invalid params）
    AcpRemoteError { code: i64, message: String },  // ACP 服务端返回的错误
    Timeout(String),              // 操作超时
    Cancelled(String),            // 操作被取消

    // 业务
    SessionNotFound(String),      // SQLite 中找不到该会话
    DatabaseError(String),        // SQLite 读写错误
    QueueBusy,                    // 全局单 prompt 锁已被占用
    InvalidInput(String),         // 输入参数校验失败
}

impl AppError {
    /// 返回给前端的消息，使用稳定 code prefix
    pub fn to_frontend(&self) -> String {
        match self {
            AppError::ConfigError(msg)    => format!("ConfigError: {}", msg),
            AppError::WslNotInstalled     => "WslNotInstalled: wsl.exe was not found".into(),
            AppError::WslDistroNotFound(_)=> "WslDistroNotFound: WSL distribution not found".into(),
            AppError::QueueBusy           => "QueueBusy: another prompt is running, please wait".into(),
            // ... 每个变体对应一个稳定 prefix
        }
    }
}

impl From<AppError> for tauri::ipc::InvokeError {
    fn from(e: AppError) -> Self {
        let payload = AppErrorPayload { message: e.to_frontend() };
        tauri::ipc::InvokeError::from(serde_json::to_value(payload))
    }
}
```

**设计原理：** 错误消息通过稳定 code prefix 区分类型，前端用 `startsWith("QueueBusy:")` 判断，不依赖中文/英文文本。既保持了 payload 轻量，又让前端能做分流（WslNotInstalled 引导安装，QueueBusy 提示等待）。

### 2.2 全局状态 (`state.rs`)

```rust
use std::sync::Arc;
use tokio::sync::{Mutex, MutexGuard};
use sqlx::SqlitePool;

pub struct AppState {
    pub acp: Arc<Mutex<AcpClient>>,         // 全局单 ACP 进程
    pub prompt_lock: Mutex<()>,              // 全局单 prompt 锁
    pub sessions: SessionManager,            // 直接持有 SqlitePool（无需 Arc<Mutex>）
}

// 便捷方法
impl AppState {
    /// 获取 prompt 锁（如果长期操作，外层再包一重 lock 保护分段释放）
    pub fn prompt_lock(&self) -> MutexGuard<()> {
        self.prompt_lock.blocking_lock()      // 同步等待
    }
}
```

**设计原理：**

- **`acp: Arc<Mutex<AcpClient>>`** — ACP 进程是单例资源，仅支持一个 stdout 读者。Arc 共享引用，Mutex 保证唯一访问。
- **`prompt_lock: Mutex<()>`** — 全局串行化所有 prompt 操作。即使 ACP 协议支持并发，单 stdout 读者模型也不允许。比 per-session HashMap 更直接，不容易漏释放。
- **`sessions: SessionManager`** — SqlitePool 本身是 Send+Sync+Clone，包一层 `Arc<Mutex>` 反而把所有 DB 操作串行化成瓶颈。直接持有即可，多个 task 可同时读。

### 2.3 框架层 (`framing.rs`)

```rust
/// JSON-RPC 行协议封装
/// 每行一个完整的 JSON 对象，\n 分隔

/// 生成自增 request id
pub struct RequestId(u64);

impl RequestId {
    pub fn next(&mut self) -> u64 {
        let id = self.0;
        self.0 += 1;
        id
    }
}

/// 构建请求
pub fn build_request(method: &str, params: Value, id: u64) -> String;

/// 判断 JSON 行是 response、notification 还是 error
pub fn classify_line(line: &str) -> LineType;

pub enum LineType {
    Response { id: u64, result: Value },
    Notification { method: String, params: Value },
    Error { id: u64, code: i64, message: String },
    Invalid(String),
}

/// 解析 ACP 通知（代理 agent_thought_chunk / agent_message_chunk）
pub fn parse_notification(method: &str, params: &Value) -> Option<AcpNotification>;

/// 读取一行（带超时）
pub async fn read_line(reader: &mut BufReader<...>, timeout: Duration) -> Result<String>;
```

**设计原理：** 把 JSON-RPC 协议解析从 `acp_client.rs` 拆出来。核心原因：

1. **单元可测** — 给一行 JSON 字符串，返回 `LineType`，不依赖子进程。测试不需要 mock 整个 ACP 进程。
2. **可替换** — 以后如果 `agent-client-protocol` crate 适配了 Hermes 的通知流，只需要替换 framing.rs，acp_client.rs 和 commands.rs 不动。
3. **读循环隔离** — stdout 读取的逻辑在 acp_client.rs 里，framing 只负责"拿到一行字符串 → 分类 → 提取数据"，职责清晰。

### 2.4 ACP 客户端 (`acp_client.rs`)

```rust
use tokio::process::{Child, ChildStdin, ChildStdout, ChildStderr};
use tokio::sync::mpsc;
use tokio::io::{BufWriter, BufReader};
use std::time::Duration;

pub struct WslConfig {
    pub distribution: String,     // 默认 "Ubuntu"
    pub user: String,             // 默认 "administrator"
    pub cwd: String,              // WSL 内工作目录
}

pub struct AcpClient {
    wsl_config: WslConfig,
    child: Option<Child>,
    stdin: Option<BufWriter<ChildStdin>>,
    stdout: Option<BufReader<ChildStdout>>,
    request_id: RequestId,
}

impl AcpClient {
    /// 启动 wsl.exe -d <distro> -u <user> hermes acp
    /// 启动后立即 spawn stderr drain task
    pub async fn connect(&mut self) -> Result<(), AppError>;

    /// 握手：发送 initialize → 等待 response
    pub async fn initialize(&mut self) -> Result<(), AppError>;

    /// 重建进程（连接断开/进程退出时调用）
    pub async fn reconnect(&mut self) -> Result<(), AppError>;

    /// 优雅关闭：关 stdin → 等待子进程退出 → kill
    pub async fn shutdown(&mut self) -> Result<(), AppError>;

    /// 创建 ACP 会话，返回 session_id
    pub async fn create_session(&mut self) -> Result<String, AppError>;

    /// 发送 prompt，返回 notification stream
    /// 读循环：持续读行 → classify → notification 走 tx → 匹配到当前 request 的 response 时停止
    pub async fn prompt(
        &mut self,
        content: &str,
    ) -> Result<(PromptResponse, Vec<AcpNotification>), AppError>;
}

// ACP 通知类型
pub enum AcpNotification {
    Thought { text: String },
    ReplyChunk { text: String },
    ToolCall { name: String, args: Value },
}
```

**prompt 读循环逻辑：**

```
写 request 行到 stdin → flush
循环：
  读一行（带超时 30s）
  classify_line()
    ├─ Notification → 解析 → 收集到 Vec<AcpNotification>（不 emit，等返回后统一处理）
    ├─ Response(id) → 和当前 request id 匹配？是 → 结束循环
    ├─ Error → 返回 AppError::AcpRemoteError
    └─ Invalid → 跳过或记录日志
```

**为什么不在读循环里直接 emit Tauri events？**
因为 acp_client 不知道事件系统，它只返回 `Vec<AcpNotification>`。由 commands 层遍历通知并 emit 事件。这样不把 acp_client 和 Tauri 耦合。

**设计原理：**

1. **stderr drain task** — `wsl.exe` / `hermes acp` 如果 stderr 输出满缓冲区无人读取，会阻塞子进程。后台 task 持续读取 stderr 并写入日志，防止阻塞。
2. **connect/reconnect/shutdown** — 三态生命周期。connect 创建子进程，reconnect 杀掉旧进程重建，shutdown 优雅关闭。
3. **整体读循环** — 不拆成多个并发 reader。stdout 只有一个读者，notifications 和 response 都在同一个循环里处理，不存在"通知被其他 task 抢读"的问题。
4. **请求 id 匹配** — 每发一个请求分配自增 id，读循环只匹配当前 id 的 response。不依赖"下一行就是 response"的假设。

### 2.5 事件系统 (`events.rs`)

```rust
use serde::Serialize;
use tauri::{AppHandle, Emitter};

// ─── 事件名 ───
pub const EVENT_STATUS: &str = "acp:status";
pub const EVENT_REPLY_START: &str = "acp:reply_start";
pub const EVENT_REPLY_CHUNK: &str = "acp:reply_chunk";
pub const EVENT_REPLY_DONE: &str = "acp:reply_done";
pub const EVENT_ERROR: &str = "acp:error";
pub const EVENT_SESSION_UPDATED: &str = "session:updated";

// ─── Payload ───
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusPayload {
    pub status: &'static str,     // "online" | "offline"
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyStartPayload {
    pub session_id: String,
    pub message_id: String,       // 前端用来创建占位消息
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyChunkPayload {
    pub session_id: String,
    pub message_id: String,       // 关联到 reply_start 的 message_id
    pub text: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyDonePayload {
    pub session_id: String,
    pub message_id: String,
    pub tokens_input: u64,
    pub tokens_output: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorPayload {
    pub session_id: String,
    pub message_id: Option<String>,  // 如果已知关联的 message
    pub message: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUpdatedPayload {
    pub session_id: String,
    pub title: String,
    pub preview: String,
    pub updated_at: String,
}

// ─── Emit helpers ───
pub fn emit_status(app: &AppHandle, status: &str) { ... }
pub fn emit_reply_start(app: &AppHandle, session_id: &str, message_id: &str) { ... }
pub fn emit_reply_chunk(app: &AppHandle, session_id: &str, message_id: &str, text: &str) { ... }
pub fn emit_reply_done(app: &AppHandle, session_id: &str, message_id: &str, input: u64, output: u64) { ... }
pub fn emit_error(app: &AppHandle, session_id: &str, message_id: Option<String>, msg: &str) { ... }
pub fn emit_session_updated(app: &AppHandle, session_id: &str, title: &str, preview: &str) { ... }
```

**设计原理：**

- **为什么每个 payload 带 message_id？** 没有 message_id，前端 chunk 拼接只能靠"找最后一条 assistant 消息"的隐式假设。用户切会话/重试/开多窗口时，chunk 可能追加到错误的会话或消息上。message_id 让 chunk 归属明确。
- **为什么 acp:status 只有 online/offline？** busy 状态由前端 `chatStore.sendingBySession` 推导，不需要 ACP 层表达。少了连接状态无法直接发送，信息完全够用。
- **emit helper 拆分** — 不让 command 层直接 `app.emit("xxx", raw_payload)`，减少拼写错误和字段不匹配。

### 2.6 会话管理 (`session_manager.rs`)

**SQLite 表结构：**

```sql
-- 001_init.sql
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL DEFAULT '新会话',
    acp_session_id TEXT,
    preview TEXT,                     -- 预留，MVP 不读取
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'done',   -- pending | streaming | done | error
    tokens_input INTEGER,
    tokens_output INTEGER,
    error TEXT,                            -- status=error 时的错误信息
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id, created_at);
```

**接口：**

```rust
use sqlx::SqlitePool;

pub struct SessionManager {
    pool: SqlitePool,
}

impl SessionManager {
    pub async fn new(db_path: &str) -> Result<Self>;

    // 迁移（建表）
    pub async fn migrate(&self) -> Result<()>;

    // 会话 CRUD
    pub async fn create(&self, acp_session_id: &str) -> Result<SessionInfo>;
    pub async fn list(&self) -> Result<Vec<SessionSummary>>;
    pub async fn delete(&self, id: &str) -> Result<()>;
    pub async fn get(&self, id: &str) -> Result<SessionInfo>;

    // 消息 CRUD
    pub async fn add_message(&self, msg: &NewMessage) -> Result<Message>;
    pub async fn update_message_content(
        &self, id: &str, content: &str, tokens_input: Option<u64>, tokens_output: Option<u64>
    ) -> Result<()>;
    pub async fn update_message_status(
        &self, id: &str, status: &str, error: Option<&str>
    ) -> Result<()>;
    pub async fn get_messages(&self, session_id: &str) -> Result<Vec<Message>>;

    // 更新会话
    pub async fn update_session_acp_id(&self, id: &str, acp_session_id: &str) -> Result<()>;
    pub async fn update_timestamp(&self, id: &str) -> Result<()>;

    // 自动标题（取第一条 user 消息的前 30 个字）
    pub async fn auto_title(&self, id: &str) -> Result<String>;

    // 获取最后一条消息用于列表 preview
    pub async fn last_message_preview(&self, session_id: &str) -> Result<String>;
}
```

**设计原理：**

- **`messages.status` 和流式持久化** — `reply_start` 时插入 `status='streaming'` 的空消息行。崩溃重启后能看到"有一条回复未完成"，不会出现 user 消息有回复但 assertant 消息凭空消失的情况。
- **`ON DELETE CASCADE`** — 删除会话时自动清理所有消息，不需要在代码里先查再删。
- **`PRAGMA foreign_keys = ON` 必须在每个连接上启用** — 通过 `SqliteConnectOptions::foreign_keys(true)` 或连接池初始化 SQL 确保，不能只在 migration 里执行一次。
- **`preview` 字段预留不读** — 列表 preview 从 `last_message_preview()` 查 messages 表最后一条计算。等性能瓶颈出现再启用 preview 缓写。
- **`update_message_content`** — 专用于流式持久化：done 时一次性写入最终 content 和 token 用量，不逐 chunk 写 DB。

### 2.7 Tauri Commands (`commands.rs`)

所有 command 使用 DTO 确保前后端参数名一致：

```rust
use serde::Deserialize;

// ─── DTO ───

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendMessageArgs {
    pub session_id: String,
    pub content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSessionArgs {
    pub session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetMessagesArgs {
    pub session_id: String,
}

// ─── Commands ───

#[tauri::command]
async fn create_session(state: State<'_, AppState>) -> Result<SessionInfo, AppError> {
    // 1. 获取 ACP 锁
    // 2. acp.create_session() → 得到 acp_session_id
    // 3. session.create(acp_session_id) → 存 SQLite
    // 4. 释放 ACP 锁
    // 5. emit session:updated
    // 6. 返回 SessionInfo
}

#[tauri::command]
async fn list_sessions(state: State<'_, AppState>) -> Result<Vec<SessionSummary>, AppError> {
    // 查 SQLite，含 preview（从最后一条 message 计算）
}

#[tauri::command]
async fn delete_session(
    state: State<'_, AppState>,
    args: DeleteSessionArgs,
) -> Result<(), AppError> {
    // 删除 SQLite（ON DELETE CASCADE 自动清理 messages）
    // emit session:updated
}

#[tauri::command]
async fn send_message(
    state: State<'_, AppState>,
    app: AppHandle,
    args: SendMessageArgs,
) -> Result<(), AppError> {
    // 1. 获取 prompt_lock（await，可能等待上一条完成）
    //    如果获取失败 → QueueBusy
    // 2. 检查 acp 是否 online
    // 3. 存 user message → SQLite（status='done'）
    // 4. emit session:updated
    // 5. 创建 message_id（UUID）
    // 6. emit reply_start { session_id, message_id }
    // 7. 插入 assistant row → SQLite（status='streaming', content=''）
    // 8. acp.prompt(content) → 得到 Vec<AcpNotification> + PromptResponse
    // 9. 遍历 notifications：
    //    - Thought → emit acp:thought（可用于前端计时）
    //    - ReplyChunk → emit acp:reply_chunk { session_id, message_id, text }
    // 10. 更新 assistant row → SQLite（content=拼接文本, status='done', tokens）
    // 11. emit reply_done { session_id, message_id, tokens }
    // 12. auto_title（如果是第一条消息）
    // 13. 释放 prompt_lock
    //
    // 任何错误路径：
    //   - 更新 assistant row → status='error', error=...
    //   - emit error { session_id, message_id, message }
    //   - 释放 prompt_lock
}

#[tauri::command]
async fn get_session_messages(
    state: State<'_, AppState>,
    args: GetMessagesArgs,
) -> Result<Vec<Message>, AppError> {
    // 查 SQLite，按 created_at 排序
}
```

**Command 参数命名约定：**

```
Rust 内部     → snake_case（consistent with Rust conventions）
前端 invoke   → camelCase（JSON convention）
DTO           → #[serde(rename_all = "camelCase")]
Tauri events  → camelCase（所有 payload 字段）
```

前端调用示例：
```typescript
await invoke('send_message', { sessionId: 'xxx', content: '你好' })
```

### 2.8 入口 (`main.rs`)

```rust
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())    // 需要？评估是否真的需要
        .setup(|app| {
            // 初始化 AppState（包含 ACP connect + initialize）
            // 初始化 SQLite + migration
            // 设置 tracing 日志
            // 监听应用退出事件 → shutdown
            Ok(())
        })
        .manage(AppState::new().await)          // 异步初始化
        .invoke_handler(tauri::generate_handler![
            create_session,
            list_sessions,
            delete_session,
            send_message,
            get_session_messages,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                // shutdown ACP 进程
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running application");
}
```

### 2.9 依赖 (`Cargo.toml`)

```toml
[dependencies]
tauri = { version = "2", features = [] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
sqlx = { version = "0.7", features = ["runtime-tokio-rustls", "sqlite"] }
chrono = { version = "0.4", features = ["serde"] }
uuid = { version = "1", features = ["v4"] }
thiserror = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter", "fmt"] }

[build-dependencies]
tauri-build = { version = "2", features = [] }
```

**v1→v2 依赖变化：**
| 变体 | v1 | v2 | 原因 |
|------|-----|-----|------|
| `anyhow` | ✅ | ❌ 移除 | 不需要，thiserror 够用 |
| `log` + `env_logger` | ✅ | ❌ 移除 | 替换为 tracing |
| `tracing` + `tracing-subscriber` | ❌ | ✅ 新增 | 结构化日志，支持级别过滤 |
| `tauri-plugin-shell` | ✅ | ⚠️ 评估 | 如果不需要 shell scope 可移除 |

---

## 3. Vue 前端详细设计

### 3.1 类型定义

```typescript
// types/session.ts
export interface SessionInfo {
  id: string
  title: string
  created_at: string
  updated_at: string
}

export interface SessionSummary {
  id: string
  title: string
  preview: string
  updated_at: string
}

// types/message.ts
export type MessageRole = 'user' | 'assistant'
export type MessageStatus = 'pending' | 'streaming' | 'done' | 'error'

export interface Message {
  id: string
  session_id: string
  role: MessageRole
  content: string
  status: MessageStatus
  tokens_input: number | null
  tokens_output: number | null
  error: string | null
  created_at: string
}

// Tauri event payloads
export interface AcpStatusPayload {
  status: 'online' | 'offline'
}

export interface AcpReplyStartPayload {
  sessionId: string
  messageId: string
}

export interface AcpReplyChunkPayload {
  sessionId: string
  messageId: string
  text: string
}

export interface AcpReplyDonePayload {
  sessionId: string
  messageId: string
  tokensInput: number
  tokensOutput: number
}

export interface AcpErrorPayload {
  sessionId: string
  messageId?: string
  message: string
}

export interface SessionUpdatedPayload {
  sessionId: string
  title: string
  preview: string
  updatedAt: string
}
```

### 3.2 Pinia Store

```typescript
// stores/sessionStore.ts
export const useSessionStore = defineStore('session', () => {
  const sessions = ref<SessionSummary[]>([])
  const currentId = ref<string | null>(null)
  const loading = ref(false)

  async function fetchSessions() { ... }
  async function createSession(): Promise<string> { ... }
  async function deleteSession(id: string) { ... }
  function updateSession(payload: SessionUpdatedPayload) {
    // 从 payload 更新 sessions 中的对应项
  }

  // 计算：是否有任何会话正在发送（用于全局禁用）
  const globalBusy = computed(() => {
    // 从 chatStore 读取
  })

  return { sessions, currentId, loading, globalBusy, fetchSessions, createSession, deleteSession, updateSession }
})

// stores/chatStore.ts
export const useChatStore = defineStore('chat', () => {
  // key = session_id
  const messages = ref<Record<string, Message[]>>({})
  // per-session 发送状态
  const sendingBySession = ref<Record<string, boolean>>({})
  const thinkingBySession = ref<Record<string, boolean>>({})

  async function loadMessages(sessionId: string) {
    // invoke('get_session_messages', { sessionId })
    // 按 created_at 排序
  }

  async function sendMessage(sessionId: string, content: string) {
    sendingBySession.value[sessionId] = true
    try {
      // 乐观插入 user message
      await invoke('send_message', { sessionId, content })
      // 注意：send_message 不返回值，回复通过 events 推送
    } catch (e) {
      // 处理错误（WSL 未安装 / QueueBusy / ACP error）
      // 更新 user message status = error
    }
  }

  // ─── event handlers（由 useHermes 调用）───

  function onReplyStart(sessionId: string, messageId: string) {
    thinkingBySession.value[sessionId] = true
    // 插入占位 assistant 消息
    messages.value[sessionId].push({
      id: messageId,
      session_id: sessionId,
      role: 'assistant',
      content: '',
      status: 'streaming',
      created_at: new Date().toISOString(),
    })
  }

  function onReplyChunk(sessionId: string, messageId: string, text: string) {
    // 按 messageId 找到对应消息，追加 content
    const msg = messages.value[sessionId]?.find(m => m.id === messageId)
    if (msg) msg.content += text
  }

  function onReplyDone(sessionId: string, messageId: string, tokensInput: number, tokensOutput: number) {
    thinkingBySession.value[sessionId] = false
    const msg = messages.value[sessionId]?.find(m => m.id === messageId)
    if (msg) {
      msg.status = 'done'
      msg.tokens_input = tokensInput
      msg.tokens_output = tokensOutput
    }
  }

  function onError(sessionId: string, messageId?: string, message: string) {
    thinkingBySession.value[sessionId] = false
    if (messageId) {
      const msg = messages.value[sessionId]?.find(m => m.id === messageId)
      if (msg) { msg.status = 'error'; msg.error = message }
    }
  }

  return {
    messages, sendingBySession, thinkingBySession,
    loadMessages, sendMessage,
    onReplyStart, onReplyChunk, onReplyDone, onError,
  }
})
```

**v1→v2 前端变化：**

| v1 | v2 | 原因 |
|----|----|------|
| `sending: boolean` | `sendingBySession: Record<string, boolean>` | 用户可能在 A 会话发消息时切到 B 会话，全局 boolean 显示 B 也在发送中 |
| `thinking: boolean` | `thinkingBySession: Record<string, boolean>` | 同上，per-session 归属 |
| `appendChunk()` | `onReplyChunk(sessionId, messageId, text)` | messageId 明确归属，不依赖"最后一条 assistant 消息"的隐式假设 |
| 无占位消息 | `onReplyStart` 插入 `status='streaming'` 的 assistant 消息 | 崩溃恢复 + UI 持续感 |
| 无错误处理 | `onError` 将消息标记为 `status='error'` | 用户能明确看到哪条消息发送失败 |

### 3.3 事件监听 (`useHermes.ts`)

```typescript
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export function useHermes() {
  const chatStore = useChatStore()
  const sessionStore = useSessionStore()
  const unlistens: UnlistenFn[] = []

  function setupAllListeners() {
    // 保存所有 unlisten 函数以便清理
    listen<AcpStatusPayload>('acp:status', (e) => {
      sessionStore.online = e.payload.status === 'online'
    }).then(fn => unlistens.push(fn))

    listen<AcpReplyStartPayload>('acp:reply_start', (e) => {
      chatStore.onReplyStart(e.payload.sessionId, e.payload.messageId)
    }).then(fn => unlistens.push(fn))

    listen<AcpReplyChunkPayload>('acp:reply_chunk', (e) => {
      chatStore.onReplyChunk(e.payload.sessionId, e.payload.messageId, e.payload.text)
    }).then(fn => unlistens.push(fn))

    listen<AcpReplyDonePayload>('acp:reply_done', (e) => {
      chatStore.onReplyDone(e.payload.sessionId, e.payload.messageId, e.payload.tokensInput, e.payload.tokensOutput)
    }).then(fn => unlistens.push(fn))

    listen<AcpErrorPayload>('acp:error', (e) => {
      chatStore.onError(e.payload.sessionId, e.payload.messageId, e.payload.message)
    }).then(fn => unlistens.push(fn))

    listen<SessionUpdatedPayload>('session:updated', (e) => {
      sessionStore.updateSession(e.payload)
    }).then(fn => unlistens.push(fn))
  }

  function cleanup() {
    unlistens.forEach(fn => fn())
    unlistens.length = 0
  }

  // 在 setup 时注册，onUnmounted 时清理
  return { setupAllListeners, cleanup }
}
```

**设计原理：** `listen()` 返回 `Promise<UnlistenFn>`，需要保存调用清理。否则热更新或组件重挂载后，同一个事件会触发多次 handler，chunk 重复追加。

### 3.4 组件树 + 交互流程

```
App.vue
├── SessionList.vue (260px)
│   ├── <button @click="createSession">+ 新会话</button>
│   └── <div v-for="s in sessions" @click="switchSession(s.id)">
│         {{ s.title }}
│         <span>{{ s.preview }}</span>        ← 列表预览
│       </div>
│
├── ChatView.vue (flex: 1)
│   ├── MessageList.vue                      ← 自动滚动到底部
│   │   └── MessageItem.vue × N
│   │       ├── <div v-if="m.role==='user'">你: {{ m.content }}</div>
│   │       ├── <div v-else>
│   │       │     Hermes: {{ m.content }}    ← Markdown 渲染
│   │       │     <span v-if="m.status==='streaming'">▌</span>  ← 闪烁光标
│   │       │     <span v-if="m.status==='error'">⚠️ 发送失败</span>
│   │       │   </div>
│   │       └── <div v-if="m.tokens_input">
│   │             {{ m.tokens_input }} / {{ m.tokens_output }} tokens
│   │           </div>
│   │
│   ├── ThinkingIndicator.vue                ← v-if="chatStore.thinkingBySession[sessionId]"
│   │   └── 🤔 正在思考...
│   │
│   └── MessageInput.vue
│       ├── <textarea
│       │     :disabled="globalBusy"          ← 任何会话正在发送都禁用
│       │     @keydown.enter.exact="send"
│       │   />
│       └── <button :disabled="globalBusy" @click="send">
│             {{ chatStore.sendingBySession[sessionId] ? '🤔 思考中...' : '发送' }}
│           </button>
```

---

## 4. 数据流

### 4.1 发送消息（完整流程）

```
用户输入 → 点击发送
  → sendMessage(sessionId, content)  [Vue]
  → 乐观插入 user message（status='pending' → 'sent'）
  → invoke('send_message', { sessionId, content })  [Tauri IPC]
  → command: send_message             [Rust]
      → 获取 prompt_lock（await）
        ├── 如果锁被占用 → return QueueBusy
      → 存 user message → SQLite
      → 生成 message_id
      → emit reply_start { sessionId, messageId }
      → 插 assistant row → SQLite（status='streaming', content=''）
      → acp.prompt(content) → 读循环
          → notification: agent_thought_chunk  → 收集到 Vec
          → notification: agent_message_chunk  → 收集到 Vec
          → PromptResponse → 结束读循环
      → 释放 prompt_lock
      → 遍历 Vec<AcpNotification>：
          - Thought → emit acp:thought（前端用于计时）
          - ReplyChunk → emit reply_chunk { sessionId, messageId, text }
      → 更新 assistant row → SQLite（content, status='done', tokens）
      → emit reply_done { sessionId, messageId, tokens }
      → auto_title（如果是第一条消息）
      → emit session:updated

  → listen acp:reply_start [Vue]
      → onReplyStart: 插占位 assistant 消息
  → listen acp:reply_chunk [Vue]
      → onReplyChunk: 按 messageId 追加 content
  → listen acp:reply_done [Vue]
      → onReplyDone: status='done', 显示 tokens
  → listen acp:error [Vue]
      → onError: status='error', 显示错误消息
```

### 4.2 错误路径

```
任何步骤出错 → Rust:
  → 更新 assistant row → status='error', error=...
  → emit error { sessionId, messageId?, message }
  → 释放 prompt_lock（重要！否则后续所有消息都发不出去）
```

### 4.3 创建会话

```
用户点击"新会话"
  → invoke('create_session')
  → ACP 锁获取 → session/new → 得到 acp_session_id
  → SQLite INSERT sessions
  → ACP 锁释放
  → emit session:updated
  → 返回 SessionInfo
  → 前端切换到新会话
```

### 4.4 恢复历史会话

```
用户选中旧会话
  → invoke('get_session_messages', { sessionId })
  → SQLite SELECT * FROM messages WHERE session_id ORDER BY created_at
  → 返回 Message[]
  → 前端渲染
  → 注意：旧会话中新发消息时，ACP 上下文不恢复
  → ACP 创建新 session（更新 acp_session_id），Agent 不知道旧历史
```

---

## 5. 数据存储

### 5.1 位置

```
%APPDATA%/com.hermes-agent.desktop/
└── data.db              # SQLite 数据库
```

identifier 统一为 `com.hermes-agent.desktop`（在 `tauri.conf.json` 中定义）。

### 5.2 SQLite 启用外键

```rust
// 连接池初始化
use sqlx::sqlite::SqliteConnectOptions;

let options = SqliteConnectOptions::new()
    .filename(db_path)
    .foreign_keys(true)     // 每个连接都启用外键
    .create_if_missing(true);
```

---

## 6. 并发模型

### 6.1 全局串行

```
prompt_lock: Mutex<()>     ← 全局，一次只有一个 prompt 能运行

命令时序：
  1. send_message(session_A) → 获取 prompt_lock ✅
  2. send_message(session_B) → 等待 prompt_lock... 
  3. send_message(session_A) → 等待 prompt_lock...（同一 session 也排队）
  4. send_message(session_A) 完成 → 释放锁
  5. send_message(session_B) → 获取锁 ✅（或 send_message(session_A) → 获取锁 ✅）
```

### 6.2 前端并发展示

```typescript
// 全局繁忙检测（用于禁用所有会话的输入框）
const globalBusy = computed(() =>
  Object.values(chatStore.sendingBySession).some(Boolean)
)

// 发送按钮文案
const buttonText = computed(() =>
  chatStore.sendingBySession[sessionStore.currentId]
    ? '🤔 思考中...'
    : '发送'
)
```

**设计原理：** 全局单 prompt 锁保证了底层不会并发写 ACP stdin，避免 stdout 读错乱。前端 per-session 状态只用于 UI 归属——A 会话发送时，B 会话的输入框是禁用的，避免用户点了发送但收到 QueueBusy 的体验。

---

## 7. ACP 进程生命周期

```
┌───────────┐
│  Created   │  AppState 创建，初始状态
└─────┬─────┘
      │ connect()
      ▼
┌───────────┐     initialize 失败
│ Connecting │ ──────────────────→ 重试或报错
└─────┬─────┘
      │ initialize 成功
      ▼
┌───────────┐
│  Online    │ ←────── 正常使用
└─────┬─────┘
      │ 进程退出 / I/O 错误 / 超时
      ▼
┌───────────┐
│  Offline   │ ─────→ 前端显示离线状态
└─────┬─────┘
      │ reconnect()
      ▼
┌───────────┐
│ Connecting │
└─────┬─────┘
      │ ...
      ▼
┌───────────┐
│  Online    │
└───────────┘

shutdown() 调用时：
  关 stdin → 等待子进程优雅退出（2s 超时）→ kill → drop
```

**锁保护：**

| 事件 | 行为 |
|------|------|
| Application startup | setup 中 connect + initialize |
| ACP 进程退出 | 标记 offline，emit acp:status |
| User sends message while offline | 返回 AppError::ProcessExited |
| User sends message → prompt 超时 | 释放 prompt_lock，标记离线，emit error |
| Application close | shutdown（优雅关闭 + kill_on_drop 兜底） |

---

## 8. 已知限制（设计内声明）

| 限制 | 说明 |
|------|------|
| **旧会话上下文不恢复** | ACP 新 session 没有旧历史。打开旧会话继续对话时，UI 上属于同一 session，但 Agent 不知道之前说过什么 |
| **无 UI cancel** | 用户不能主动取消正在进行的 prompt。应用关闭时 kill_on_drop 兜底 |
| **不支持跨会话并发** | 全局单 prompt 锁，一次只处理一条消息 |
| **chunk 无 seq** | `reply_chunk` 没有 seq number。chunk 只用于实时展示，不支持重放和去重。最终内容以 done 后的 SQLite 记录为准 |
| **崩溃可能丢失流式消息** | streaming 期间应用崩溃，assistant 消息 row 会残留（status='streaming', content=''）但不会丢失 user 消息 |

---

## 9. 日志与诊断

```rust
// 使用 tracing，不记录完整 prompt/content
tracing::info!("ACP connected: distro={}, user={}", config.distribution, config.user);
tracing::info!("Promise started: request_id={}", request_id);
tracing::debug!("ACP notification: method={}", method);
tracing::warn!("ACP response timeout: request_id={}", request_id);
tracing::error!("ACP process exited: code={}", code);
```

不默认记录用户输入内容或 AI 回复全文。日志级别控制：
- `ERROR` — 进程退出、协议异常
- `WARN` — 超时、重连、非致命错误
- `INFO` — 状态变更、请求开始/完成
- `DEBUG` — JSON-RPC 消息摘要（方法名、id）

---

## 附录：v1→v2 变更总览

| 编号 | 变更 | 位置 | 原理简述 |
|------|------|------|----------|
| 1 | +`events.rs` | 新增文件 | 统一事件定义 + payload + emit helper，防止松散命名和字段不匹配 |
| 2 | +`framing.rs` | 新增文件 | JSON-RPC 行协议独立封装，可单元测试，未来可替换为 crate |
| 3 | +`migrations/` | 新增目录 | 显式 SQL 迁移，不依赖代码注释建表 |
| 4 | 全局单 prompt 锁 | `state.rs` | 单 ACP 进程只支持一个 stdout 读者，per-session 锁假并发 |
| 5 | SessionManager 无 Arc<Mutex> | `state.rs` | SqlitePool 本身 Send+Sync，包锁反而串行化 |
| 6 | +`reply_start` 事件 | `events.rs` | 告诉前端创建 assistant 占位消息，避免"找最后一条"的隐式假设 |
| 7 | 所有事件 payload 带 `message_id` | `events.rs` | chunk 归属明确，切会话/重试不串 |
| 8 | `acp:status` 缩为 online/offline | `events.rs` | busy 由前端推导，ACP 层不需要知道 |
| 9 | prompt 读循环改为收集全部后 emit | `acp_client.rs` | 不把 Tauri 事件系统和 ACP 协议层耦合 |
| 10 | stderr drain task | `acp_client.rs` | 防止 stderr 满输出阻塞子进程 |
| 11 | stdin 写后 flush | `acp_client.rs` | 行协议需要 flush 才能到达对端 |
| 12 | connect/reconnect/shutdown 生命周期 | `acp_client.rs` | 三态管理，shutdown 优雅关闭 |
| 13 | request id 自增 + response 匹配 | `framing.rs` | 不假设"下一行就是 response" |
| 14 | SQLite 加 status/error/updated_at | `session_manager.rs` | status='streaming' 的崩溃恢复 |
| 15 | ON DELETE CASCADE | `session_manager.rs` | 删会话自动清理消息 |
| 16 | PRAGMA foreign_keys per connection | `session_manager.rs` | SQLite 默认可能不强制执行外键 |
| 17 | 前端 per-session sending/thinking | `chatStore.ts` | 用户切会话时 UI 状态不串 |
| 18 | reply_start 插占位 assistant 消息 | `chatStore.ts` | 崩溃后知道"有一条回复未完成" |
| 19 | 错误稳定 code prefix | `error.rs` | 前端 `startsWith()` 判断，不依赖文本 |
| 20 | 参数命名 DTO camelCase | `commands.rs` | Rust↔JSON 命名一致 |
| 21 | `anyhow` → `tracing` | `Cargo.toml` | 结构化日志，支持级别过滤 |
| 22 | identifier 统一 | `tauri.conf.json` | `com.hermes-agent.desktop` |

---

> 技术设计 v2 — 2026-05-02
> 基于 PRD v0.7 + Codex 架构评审 Round 2~4 共识
> 下一步：Codex 实现
