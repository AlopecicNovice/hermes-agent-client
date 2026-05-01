# Hermes Agent Desktop Client — 技术设计文档 v1

> 基于 PRD v0.7，供 Codex 实现的完整技术方案
> 目标：Tauri v2 + Vue 3 + TypeScript + Rust ACP 客户端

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
│   │   └── chatStore.ts              # Pinia 聊天状态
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
│   ├── src/
│   │   ├── main.rs                   # Tauri 入口
│   │   ├── commands.rs               # tauri::command 定义
│   │   ├── acp_client.rs             # ACP 客户端
│   │   ├── session_manager.rs        # SQLite 会话管理
│   │   ├── state.rs                  # AppState
│   │   └── error.rs                  # 错误类型
│   └── icons/
├── index.html
├── package.json
└── vite.config.ts
```

---

## 2. Rust 后端详细设计

### 2.1 错误类型 (`error.rs`)

```rust
use serde::Serialize;

#[derive(Debug, Serialize)]
pub enum AppError {
    AcpError(String),           // ACP 协议错误
    SessionNotFound(String),    // 会话不存在
    WslNotInstalled,            // WSL 未安装
    HermesNotFound(String),     // hermes 命令找不到
    DatabaseError(String),      // SQLite 错误
    QueueBusy(String),          // 队列被占用
}

// 实现 Into<tauri::InvokeError> 以便 command 返回 Result<T, AppError>
```

### 2.2 全局状态 (`state.rs`)

```rust
use std::sync::Arc;
use tokio::sync::Mutex;
use sqlx::SqlitePool;

pub struct AppState {
    pub acp: Arc<Mutex<AcpClient>>,
    pub sessions: Arc<Mutex<SessionManager>>,
    pub sender_queue: Arc<Mutex<HashMap<String, bool>>>,   // session_id → is_sending
}
```

### 2.3 ACP 客户端 (`acp_client.rs`)

**核心接口：**

```rust
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::mpsc;

pub struct AcpClient {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl AcpClient {
    /// 启动 wsl.exe -d Ubuntu -u <user> hermes acp
    pub async fn spawn(config: &WslConfig) -> Result<Self, AppError>;

    /// 握手：发送 initialize 请求
    pub async fn initialize(&mut self) -> Result<(), AppError>;

    /// 创建新 ACP 会话，返回 session_id
    pub async fn create_session(&mut self) -> Result<String, AppError>;

    /// 发送消息，通过 tx 推送通知，返回最终的 PromptResponse
    /// tx 用于向 Tauri 事件系统转发通知
    pub async fn prompt(
        &mut self,
        session_id: &str,
        content: &str,
        tx: mpsc::Sender<AcpNotification>,
    ) -> Result<PromptResponse, AppError>;
}

// 通知类型（映射 ACP notification）：
pub enum AcpNotification {
    Thought { text: String },
    ReplyChunk { text: String },
    Error { message: String },
}
```

**ACP JSON-RPC 辅助：**

```rust
// 内部辅助函数
fn build_initialize_request() -> serde_json::Value;
fn build_new_session_request() -> serde_json::Value;
fn build_prompt_request(session_id: &str, content: &str) -> serde_json::Value;

// 读取响应行（每行一个 JSON 对象）
async fn read_response(reader: &mut BufReader<ChildStdout>) -> Result<serde_json::Value>;

// 区分 response 和 notification
fn is_notification(msg: &serde_json::Value) -> bool;
fn is_response(msg: &serde_json::Value, id: u64) -> bool;

// 解析 message 类型
fn parse_notification(msg: &serde_json::Value) -> Option<AcpNotification>;
```

**注意**：ACP 协议每行一个 JSON 对象，方法名和参数用 camelCase（已验证）。

### 2.4 会话管理 (`session_manager.rs`)

**SQLite 表结构：**

```sql
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,           -- UUID
    title TEXT NOT NULL DEFAULT '新会话',
    acp_session_id TEXT,           -- ACP 侧的 session_id
    created_at TEXT NOT NULL,       -- ISO 8601
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id TEXT PRIMARY KEY,           -- UUID
    session_id TEXT NOT NULL REFERENCES sessions(id),
    role TEXT NOT NULL,            -- 'user' | 'assistant'
    content TEXT NOT NULL,
    tokens_input INTEGER,
    tokens_output INTEGER,
    created_at TEXT NOT NULL
);
```

**接口：**

```rust
pub struct SessionManager {
    pool: SqlitePool,
}

impl SessionManager {
    pub async fn new(db_path: &str) -> Result<Self>;

    // 会话 CRUD
    pub async fn create(&self, title: &str, acp_session_id: &str) -> Result<SessionInfo>;
    pub async fn list(&self) -> Result<Vec<SessionSummary>>;
    pub async fn delete(&self, id: &str) -> Result<()>;

    // 消息 CRUD
    pub async fn add_message(&self, msg: &NewMessage) -> Result<()>;
    pub async fn get_messages(&self, session_id: &str) -> Result<Vec<Message>>;

    // 更新会话标题（自动取第一条 user 消息做标题）
    pub async fn auto_title(&self, id: &str) -> Result<()>;
}
```

### 2.5 Tauri Commands (`commands.rs`)

```rust
#[tauri::command]
async fn create_session(state: State<'_, AppState>) -> Result<SessionInfo, AppError> {
    // 1. ACP 创建新会话
    // 2. SQLite 插入记录
    // 3. 返回 SessionInfo
}

#[tauri::command]
async fn list_sessions(state: State<'_, AppState>) -> Result<Vec<SessionSummary>, AppError> {
    // 从 SQLite 查所有会话，按 updated_at DESC
}

#[tauri::command]
async fn delete_session(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), AppError> {
    // 从 SQLite 删除会话及其消息
}

#[tauri::command]
async fn send_message(
    state: State<'_, AppState>,
    app: AppHandle,
    session_id: String,
    content: String,
) -> Result<(), AppError> {
    // 1. 检查发送队列（同一 session 不能并发）
    // 2. 存 user 消息到 SQLite
    // 3. ACP prompt
    // 4. 监听通知 → emit Tauri events
    // 5. 存 assistant 消息到 SQLite
    // 6. 释放队列锁
}

#[tauri::command]
async fn get_session_messages(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<Message>, AppError> {
    // 从 SQLite 查某会话的所有消息
}
```

### 2.6 Tauri Events（Rust → Vue）

事件通过 `AppHandle::emit` 推送：

```rust
// acp:thought — Agent 思考过程
app.emit("acp:thought", AcpThoughtEvent {
    session_id: session_id.clone(),
    text: thought_text,
});

// acp:reply_chunk — 回复片段（逐步拼接）
app.emit("acp:reply_chunk", AcpReplyChunkEvent {
    session_id: session_id.clone(),
    text: chunk_text,
});

// acp:reply_done — 回复完成
app.emit("acp:reply_done", AcpReplyDoneEvent {
    session_id: session_id.clone(),
    tokens_input: usage.input_tokens,
    tokens_output: usage.output_tokens,
});

// acp:error — 错误
app.emit("acp:error", AcpErrorEvent {
    session_id: session_id.clone(),
    message: error_msg,
});

// acp:connected — Agent 状态变更
app.emit("acp:connected", AcpConnectedEvent {
    status: "online" | "offline",
});
```

### 2.7 入口 (`main.rs`)

```rust
fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            create_session,
            list_sessions,
            delete_session,
            send_message,
            get_session_messages,
        ])
        .run(tauri::generate_context!())
        .expect("error while running application");
}
```

### 2.8 依赖 (`Cargo.toml`)

```toml
[dependencies]
tauri = { version = "2", features = [] }
tauri-plugin-shell = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
sqlx = { version = "0.7", features = ["runtime-tokio-rustls", "sqlite"] }
chrono = { version = "0.4", features = ["serde"] }
uuid = { version = "1", features = ["v4"] }
anyhow = "1"
thiserror = "1"
log = "0.4"
env_logger = "0.10"
```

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

// types/message.ts
export type MessageRole = 'user' | 'assistant'

export interface Message {
  id: string
  session_id: string
  role: MessageRole
  content: string
  tokens_input: number | null
  tokens_output: number | null
  created_at: string
}

// Tauri event payloads
export interface AcpThoughtEvent {
  session_id: string
  text: string
}

export interface AcpReplyChunkEvent {
  session_id: string
  text: string
}

export interface AcpReplyDoneEvent {
  session_id: string
  tokens_input: number
  tokens_output: number
}

export interface AcpErrorEvent {
  session_id: string
  message: string
}

export interface AcpConnectedEvent {
  status: 'online' | 'offline'
}
```

### 3.2 Pinia Store

```typescript
// stores/sessionStore.ts
export const useSessionStore = defineStore('session', () => {
  const sessions = ref<SessionSummary[]>([])
  const currentId = ref<string | null>(null)
  const loading = ref(false)

  async function fetchSessions() {
    sessions.value = await invoke('list_sessions')
  }

  async function createSession(): Promise<string> {
    const info = await invoke<SessionInfo>('create_session')
    sessions.value.unshift({ id: info.id, title: info.title, updated_at: info.updated_at })
    return info.id
  }

  async function deleteSession(id: string) { ... }

  return { sessions, currentId, loading, fetchSessions, createSession, deleteSession }
})

// stores/chatStore.ts
export const useChatStore = defineStore('chat', () => {
  const messages = ref<Record<string, Message[]>>({})
  const sending = ref(false)       // 当前会话正在发送
  const thinking = ref(false)      // Agent 正在思考

  async function loadMessages(sessionId: string) { ... }

  async function sendMessage(sessionId: string, content: string) {
    sending.value = true
    thinking.value = true
    try {
      await invoke('send_message', { sessionId, content })
    } finally {
      sending.value = false
      thinking.value = false
    }
  }

  function appendChunk(sessionId: string, text: string) {
    // 找到最后一条 assistant 消息，追加 text
  }

  return { messages, sending, thinking, loadMessages, sendMessage, appendChunk }
})
```

### 3.3 组件树

```
App.vue
├── SessionList.vue
│   ├── 新建会话按钮
│   └── 会话列表项（title + 时间）
│
├── ChatView.vue
│   ├── MessageList.vue
│   │   └── MessageItem.vue × N
│   │       ├── 头像/角色标记
│   │       └── 消息内容（纯文本 / Markdown）
│   │
│   ├── ThinkingIndicator.vue  ← 仅 thinking=true 时显示
│   │
│   └── MessageInput.vue
│       ├── textarea（发送中 disabled）
│       └── 发送按钮（发送中显示 "🤔 思考中..."）
```

### 3.4 事件监听 (`useHermes.ts`)

```typescript
// composables/useHermes.ts
import { listen } from '@tauri-apps/api/event'

export function useHermes() {
  const chatStore = useChatStore()

  function setupListeners() {
    listen<AcpThoughtEvent>('acp:thought', (event) => {
      chatStore.thinking = true
    })

    listen<AcpReplyChunkEvent>('acp:reply_chunk', (event) => {
      chatStore.appendChunk(event.payload.session_id, event.payload.text)
    })

    listen<AcpReplyDoneEvent>('acp:reply_done', (event) => {
      chatStore.thinking = false
    })

    listen<AcpErrorEvent>('acp:error', (event) => {
      chatStore.thinking = false
      // 显示错误
    })
  }

  return { setupListeners }
}
```

### 3.5 三栏布局

```
┌──────────────┬──────────────────────────────────┐
│ SessionList  │          ChatView                 │
│  (260px)     │                                    │
│              │  ┌──────────────────────────────┐  │
│  + 新会话     │  │        MessageList           │  │
│              │  │  ┌────────────────────────┐  │  │
│  会话 A      │  │  │  User: 帮我查个事       │  │  │
│  会话 B      │  │  └────────────────────────┘  │  │
│  会话 C      │  │  ┌────────────────────────┐  │  │
│              │  │  │  Assistant: 好的...     │  │  │
│              │  │  └────────────────────────┘  │  │
│              │  │  ┌─ 🤔 正在思考... ──────┐  │  │
│              │  │  └────────────────────────┘  │  │
│              │  └──────────────────────────────┘  │
│              │                                    │
│              │  ┌──────────────────────────────┐  │
│              │  │ [输入框...         ] [发送]   │  │
│              │  └──────────────────────────────┘  │
└──────────────┴──────────────────────────────────┘
```

---

## 4. 数据流

### 4.1 发送消息

```
用户输入 → 点击发送
  → sendMessage(sessionId, content)        [Vue]
  → invoke('send_message', { sessionId, content })  [Tauri IPC]
  → command: send_message                   [Rust]
      → 检查队列锁（同一 session 不能重叠）
      → 存 user 消息到 SQLite
      → 发 ACP prompt 请求
      → 循环读响应行：
          → 如果是 agent_thought_chunk
              → emit('acp:thought')
          → 如果是 agent_message_chunk
              → append 到 buffer
              → emit('acp:reply_chunk')
          → 如果是 PromptResponse
              → 存完整 assistant 消息到 SQLite
              → emit('acp:reply_done')
      → 释放队列锁
  → listen('acp:*')                         [Vue]
      → 更新 Pinia store
      → Vue 响应式渲染
```

### 4.2 创建会话

```
用户点击 "新会话"
  → invoke('create_session')
  → ACP session/new → 得到 acp_session_id
  → SQLite INSERT sessions
  → 返回 SessionInfo
  → 前端切换到新会话
```

### 4.3 恢复历史会话

```
用户选中旧会话
  → invoke('get_session_messages', { sessionId })
  → SQLite SELECT messages WHERE session_id
  → 返回 Message[]
  → 前端渲染历史消息
  → 注意：ACP 会话已过期，新消息会通过 ACP create_session 重新创建
```

---

## 5. 配置

### 5.1 WSL 配置

```rust
pub struct WslConfig {
    pub distribution: String,     // 默认 "Ubuntu"
    pub user: String,             // 默认 "administrator"
}
```

启动时检测 WSL 可用性：
1. 执行 `wsl.exe --status` 看是否安装
2. 执行 `wsl.exe -d <distro> -u <user> which hermes` 看 hermes 是否存在

### 5.2 Tauri 配置 (`tauri.conf.json`)

```json
{
  "productName": "Hermes Agent",
  "version": "0.1.0",
  "identifier": "com.hermes-agent.desktop",
  "build": {
    "frontendDist": "../dist",
    "devUrl": "http://localhost:1420",
    "beforeDevCommand": "npm run dev",
    "beforeBuildCommand": "npm run build"
  },
  "app": {
    "windows": [{
      "title": "Hermes Agent",
      "width": 1200,
      "height": 800,
      "resizable": true
    }]
  }
}
```

---

## 6. 实现顺序（给 Codex 的参考）

| 顺序 | 模块 | 说明 |
|------|------|------|
| 1 | 脚手架 | `npm create tauri-app` + 配置依赖 |
| 2 | `error.rs` + `state.rs` | 基础类型 |
| 3 | `acp_client.rs` | spawn + initialize + session/new |
| 4 | `session_manager.rs` | SQLite CRUD |
| 5 | `commands.rs` | 完整 command 实现 |
| 6 | `main.rs` | 组装 |
| 7 | Vue types + stores | 前端数据层 |
| 8 | Vue components | 三栏布局 + 对话框 |
| 9 | 事件监听 + 连接 | 端到端跑通 |

---

## 7. 边界情况

| 场景 | 处理方式 |
|------|----------|
| WSL 未安装 | 启动时检测，前端显示 "请安装 WSL" |
| hermes 命令找不到 | 提示 "请安装 Hermes Agent" |
| ACP 连接断开 | emit `acp:connected: offline`，前端显示离线状态 |
| 同一会话重复发送 | 队列锁阻止，返回 QueueBusy |
| SQLite 写入失败 | 返回 DatabaseError，前端提示 |
| 消息内容为空 | 前端校验，拦截发送 |
| 会话删除后有未读消息 | 级联删除 messages |
| ACP session 过期 | 自动重建（create_session 时获取新 acp_session_id） |

---

> 技术设计 v1 — 2026-05-02
> 基于 PRD v0.7
> 准备：Codex 实现
