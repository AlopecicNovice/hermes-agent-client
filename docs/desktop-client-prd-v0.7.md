# Hermes Agent Desktop Client — PRD v0.7

> 基于 Tauri v2 + Vue 3 的通用 Hermes Agent 桌面客户端
> 状态：设计阶段 — 已验证 ACP 协议全链路

---

## 1. 概述

### 1.1 产品定位

为本地 Hermes Agent 提供一个专用的、原生体验的桌面聊天客户端。聚焦于高频日常使用场景：聊天、查项目状态、快速执行命令。

### 1.2 设计原则

| 原则 | 说明 |
|------|------|
| **本地优先** | 所有 Agent 通信不走外网，纯本地 WSL 子进程 |
| **最小依赖** | Rust 端尽量薄，前端处理 UI 和状态 |
| **会话持久** | 所有会话存在本地，重启不丢 |
| **零审批打扰** | 工具调用自动放行（YOLO 模式），不弹确认框 |

---

## 2. 架构

### 2.1 整体架构

```
┌─────────────────────────────────────────────────┐
│                 Tauri v2 窗口                     │
│  ┌───────────────────────────────────────────┐  │
│  │           Vue 3 前端 (WebView)             │  │
│  │  ┌─────────┐ ┌─────────┐ ┌────────────┐  │  │
│  │  │ 会话列表  │ │ 对话     │ │ 状态/设置   │  │  │
│  │  │ (左侧栏) │ │ (主区域) │ │ (右侧栏)   │  │  │
│  │  └─────────┘ └─────────┘ └────────────┘  │  │
│  └───────────────────────────────────────────┘  │
│                         │                        │
│                    Tauri IPC                      │
│                    (invoke + events)              │
│                         │                        │
│  ┌───────────────────────────────────────────┐  │
│  │           Rust 后端 (tauri::State)         │  │
│  │  ┌──────────┐ ┌──────────┐ ┌──────────┐  │  │
│  │  │ 会话管理器 │ │ ACP 客户端 │ │ 状态管理  │  │  │
│  │  └──────────┘ └──────────┘ └──────────┘  │  │
│  └───────────────────────────────────────────┘  │
│                         │                        │
└─────────────────────────┼────────────────────────┘
                          │ ACP stdin/stdout
                          │ (JSON-RPC)
┌─────────────────────────┼────────────────────────┐
│                    WSL                           │
│  ┌───────────────────────────────────────────┐  │
│  │        wsl.exe -d Ubuntu hermes acp       │  │
│  │           (Hermes Agent)                   │  │
│  └───────────────────────────────────────────┘  │
└──────────────────────────────────────────────────┘
```

### 2.2 技术栈

| 层 | 技术 | 版本 |
|----|------|------|
| 桌面壳 | Tauri | v2 |
| 前端 | Vue 3 + TypeScript + Vite | 最新 |
| UI 库 | 待选（建议轻量，不引入 Naive UI 类重型框架） | — |
| Rust ACP | `agent-client-protocol` crate | v0.11+ |
| Agent | Hermes Agent（`%USERPROFILE%\.local\bin\hermes.exe` → WSL） | v0.11.0 |
| 桥接 | `wsl.exe -d Ubuntu` 子进程 | — |

### 2.3 ACP 通信（已验证 ✅）

| 步骤 | 方法 | 状态 |
|------|------|------|
| 握手 | `initialize` | ✅ v0.11.0 |
| 创建会话 | `session/new` | ✅ UUID |
| 发送消息 | `session/prompt` | ✅ 协议通 |
| 收通知 | `session/update` (notification) | ✅ 含 `agent_message_chunk` |
| 获取回复 | 从 `agent_message_chunk` 通知中提取 | ✅ |
| token 用量 | PromptResponse.usage | ✅ |
| 优雅关闭 | 关 stdin → agent 自动退出 | ✅ |
| 进程清理 | kill spawnee → 无残留 | ✅ |

**通知流（已验证）：**
```
session/prompt 发送后:
  ├── notification #1: availableCommands
  ├── notification #2: agent_thought_chunk  (思考中...)
  ├── notification #3: agent_message_chunk  (实际回复)
  └── PromptResponse: { stopReason: "end_turn", usage }
```

---

## 3. 功能规格

### 3.1 会话管理

| 功能 | 说明 |
|------|------|
| 创建会话 | 新对话自动创建 ACP session |
| 恢复会话 | 从本地索引恢复，ACP 内无持久化，消息从 SQLite 本地恢复 |
| 删除会话 | 从本地索引和 SQLite 移除 |
| 会话列表 | 按最近使用排序，显示标题/预览/时间 |

### 3.2 对话

| 功能 | 说明 |
|------|------|
| 发送消息 | 前端 invoke → Rust invoke ACP `session/prompt` |
| 回复展示 | 从 `agent_message_chunk` 通知中提取，逐段拼接 |
| 思考过程 | `agent_thought_chunk` 通知 → 前端显示 "🤔 思考中..." 动画 |
| 取消发送 | 关闭 ACP session/进程（下次重连创建新 session） |
| 消息历史 | 本地 SQLite 持久化，Vue Pinia 管理状态 |

### 3.3 状态与通知

| 功能 | 说明 |
|------|------|
| Agent 状态 | 在线/离线/忙碌（通过 ACP 心跳检测） |
| 消息队列 | 单会话串行：上一条完成才能发下一条（ACP 本身同步） |
| 排队提示 | 发送中 → 输入框 disabled + "🤔 正在思考..." 按钮 |

### 3.4 设置

| 设置项 | 说明 |
|--------|------|
| 默认 WSL 发行版 | Ubuntu |
| WSL 用户名 | 配置用户 |
| 窗口大小 | 1200×800（默认），可调整 |
| 主题 | 跟随系统 / 浅色 / 深色 |

---

## 4. Rust 后端设计

### 4.1 核心模块

```
src-tauri/src/
├── main.rs              # Tauri 入口
├── commands.rs          # tauri::command 暴露给前端
├── acp_client.rs        # ACP 客户端（spawn wsl.exe + 协议通信）
├── session_manager.rs   # 会话管理（本地 SQLite）
├── state.rs             # AppState（tauri::State）
└── events.rs            # 事件定义（前端 listen 的事件名）
```

### 4.2 ACP 客户端 (`acp_client.rs`)

```rust
use agent_client_protocol::{Client, Stdio};
use tokio::sync::Mutex;

pub struct AcpClient {
    client: Mutex<Client<Stdio>>,
    current_session: Mutex<Option<String>>,
}

impl AcpClient {
    /// 启动 wsl.exe hermes acp 并握手
    pub async fn spawn() -> Result<Self>;

    /// 创建新会话
    pub async fn new_session() -> Result<String>;

    /// 发送消息，通过 channel 返回通知流
    pub async fn prompt(
        &self,
        session_id: &str,
        msg: &str,
        tx: mpsc::Sender<AcpNotification>,
    ) -> Result<PromptResponse>;
}
```

### 4.3 会话管理 (`session_manager.rs`)

```rust
pub struct SessionManager {
    db: Pool<Sqlite>,
}

// 表结构：
// sessions(id, title, wsl_session_id, created_at, updated_at)
// messages(id, session_id, role, content, tokens, created_at)
```

### 4.4 Tauri Commands (`commands.rs`)

```rust
#[tauri::command]
async fn create_session(state: State<AppState>) -> Result<SessionInfo>;

#[tauri::command]
async fn list_sessions(state: State<AppState>) -> Result<Vec<SessionSummary>>;

#[tauri::command]
async fn send_message(
    state: State<AppState>,
    session_id: String,
    content: String,
    app: AppHandle,
) -> Result<()>;
// 注意：send_message 不直接返回结果
// 通过 app.emit("notification", ...) 推送 chunk

#[tauri::command]
async fn delete_session(
    state: State<AppState>,
    session_id: String,
) -> Result<()>;

#[tauri::command]
async fn get_session_messages(
    state: State<AppState>,
    session_id: String,
) -> Result<Vec<Message>>;
```

### 4.5 事件推送

| 事件名 | 方向 | 载荷 | 说明 |
|--------|------|------|------|
| `acp:thought` | Rust → Vue | `{ session_id, text }` | Agent 思考过程 |
| `acp:reply_chunk` | Rust → Vue | `{ session_id, text }` | 回复片段 |
| `acp:reply_done` | Rust → Vue | `{ session_id, usage }` | 回复完成 |
| `acp:error` | Rust → Vue | `{ session_id, msg }` | Agent 通信错误 |
| `acp:connected` | Rust → Vue | `{ status }` | Agent 在线状态 |

### 4.6 依赖清单 (Cargo.toml)

```toml
[dependencies]
tauri = { version = "2", features = ["tray-icon"] }
tauri-plugin-shell = "2"
agent-client-protocol = "0.11"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
tokio-tungstenite = "0.21"
sqlx = { version = "0.7", features = ["runtime-tokio", "sqlite"] }
chrono = { version = "0.4", features = ["serde"] }
anyhow = "1"
thiserror = "1"
```

---

## 5. 前端设计

### 5.1 页面结构（三栏布局）

```
┌──────────┬──────────────┬──────────────────┐
│ 会话列表  │ 会话导航     │   主对话区域      │
│ (260px)  │ (折叠菜单)   │                   │
│          │              │  消息列表         │
│ + 新会话 │ ├ 会话 A      │  ┌─────────────┐ │
│          │ ├ 会话 B      │  │ User: 帮我查  │ │
│ 会话 A   │ │ └ 子会话 B1 │  │ Agent: 好的..│ │
│ 会话 B   │ └ 会话 C      │  └─────────────┘ │
│ 会话 C   │              │                   │
│          │              │  [输入框] [发送]   │
└──────────┴──────────────┴──────────────────┘
```

### 5.2 状态管理 (Pinia)

```typescript
// stores/session.ts
interface SessionStore {
  sessions: SessionSummary[]
  currentId: string | null
  loading: boolean
}

// stores/chat.ts
interface ChatStore {
  messages: Record<string, Message[]>
  sending: boolean           // 正在发送中
  pending: boolean           // 排队等待
}
```

### 5.3 消息发送流程

```
用户点击发送
  → invoke('send_message', { session_id, content })
  → Rust 侧:
      → 检查队列（无其他消息在发送）
      → ACP session/prompt
      → 收到 agent_thought_chunk → emit('acp:thought')
      → 收到 agent_message_chunk → emit('acp:reply_chunk')
      → 收到 PromptResponse → emit('acp:reply_done')
      → 存入 SQLite
  → 前端 listen 事件 → 更新消息列表
```

### 5.4 等待状态

| 状态 | 输入框 | 发送按钮 | 消息区 |
|------|--------|----------|--------|
| 空闲 | 可用 | 可用 | 正常 |
| 发送中 | disabled | disabled，显示 "🤔 正在思考..." | 最后一条消息后显示 "🤔 Agent 正在思考..." |
| 排队 | disabled | disabled，显示 "⏳ 排队中..." | 显示 "⏳ 等待上一条完成..." |

---

## 6. 边界/桥接实现

### 6.1 WSL 桥接（已验证）

```rust
// Rust — spawn wsl.exe hermes acp
use std::process::Stdio;
use tokio::process::Command;

let child = Command::new("wsl.exe")
    .args(["-d", "Ubuntu", "-u", &config.wsl_user, "hermes", "acp"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true)  // Tauri 退出时自动清理
    .spawn()?;
```

**已验证：**
- ✅ `initialize` 握手返回 `hermes-agent v0.11.0`
- ✅ `session/new` 生成 UUID 格式会话 ID
- ✅ `session/prompt` 协议层通，4 秒返回
- ✅ 通知流（thought → reply）完整捕获
- ✅ 关 stdin → Agent 优雅退出
- ✅ kill 子进程后 WSL 内无残留
- ⚠️ 方法名：`session/new`、`session/prompt`（非 `new_session`）
- ⚠️ 参数：camelCase（`sessionId`、`mcpServers`）

### 6.2 进程生命周期

```
Tauri 启动
  → spawn wsl.exe hermes acp
  → ACP initialize 握手
  → 创建会话 → 对话 → 对话...
Tauri 退出
  → drop child（kill_on_drop）
  → wsl.exe 终止 → hermes 终止
```

### 6.3 错误处理

| 场景 | 行为 |
|------|------|
| WSL 未安装 | 启动时检测，提示用户安装 |
| `hermes` 命令未找到 | 提示安装 Hermes Agent |
| ACP 连接断开 | 前端显示离线状态，尝试重连 |
| prompt 超时 | 30 秒超时，前端显示错误 |
| 网络/API 错误 | 前端显示具体错误消息 |

---

## 7. 数据存储

### 7.1 本地 SQLite

位置：`%APPDATA%/com.echarts-graphite.desktop/data.db`

| 表 | 字段 | 说明 |
|----|------|------|
| `sessions` | id, title, created_at, updated_at | 会话索引 |
| `messages` | id, session_id, role, content, tokens, created_at | 消息记录 |

### 7.2 配置

位置：`%APPDATA%/com.echarts-graphite.desktop/config.toml`

```toml
[wsl]
distribution = "Ubuntu"
user = "administrator"

[window]
width = 1200
height = 800
theme = "system"  # system | light | dark
```

---

## 8. 非功能需求

### 8.1 性能

| 指标 | 目标 |
|------|------|
| 冷启动 | < 3 秒（至 UI 可交互） |
| 内存 | < 200MB |
| 包体积 | < 30MB（不含 Hermes 本身） |

### 8.2 隐私安全

| 要求 | 说明 |
|------|------|
| 数据不离开本地 | 所有 Agent 通信走 WSL 子进程，不经网络 |
| 不收集遥测 | 无分析埋点 |
| API Key 不存储 | Hermes 配置由 Hermes 自己管理 |

---

## 9. 路线图

### Phase 1 — MVP（当前）
- [x] ACP 协议全链路 Tech Spike
- [x] Tech Spike 验证通知流
- [ ] Tauri v2 项目脚手架
- [ ] Rust ACP 客户端封装
- [ ] Vue 前端三栏布局（会话列表 + 对话）
- [ ] 基础发送/接收/展示

### Phase 2 — 完善
- [ ] 会话管理（新建/删除/恢复）
- [ ] SQLite 本地持久化
- [ ] 输入框禁用 + 思考动画
- [ ] 重新连接 / 错误处理

### Phase 3 — 提效
- [ ] 快捷键（Cmd+Enter 发送）
- [ ] 消息复制
- [ ] 代码块语法高亮
- [ ] Markdown 渲染

### Phase 4 — 进阶
- [ ] 系统托盘 + 快捷键唤醒
- [ ] 多 agent 切换（Hermes / Claude Code / 自建）
- [ ] 文件拖拽上传

---

## 10. 附录

### 10.1 ACP 协议调用示例（已验证）

```json
// → initialize
{"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":"0.11.0","clientInfo":{"name":"echarts-graphite-desktop","version":"0.1.0"},"capabilities":{}},"id":1}

// → session/new
{"jsonrpc":"2.0","method":"session/new","params":{"protocolVersion":"0.11.0","cwd":"/home/administrator","mcpServers":{}},"id":2}

// ← notification (thinking)
{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"xxx","notification":{"type":"agent_thought_chunk","content":[{"type":"text","text":"(⊙_⊙) reflecting..."}]}}}

// ← notification (reply)
{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"xxx","notification":{"type":"agent_message_chunk","content":[{"type":"text","text":"回复内容..."}]}}}
```

### 10.2 依赖版本策略

- `agent-client-protocol` crate 锁定 v0.11.x 小版本
- Tauri v2 使用最新稳定版
- Vue 3 使用 Vue 3.4+ + Vite 5+

---

*PRD v0.7 — 2026-05-01*
*前序版本：v0.1~v0.6（迭代设计），v0.7 定稿*
*Tech Spike 验证日期：2026-04-30*
