# Hermes Agent Desktop Client — 架构与实现 v1.0

> 基于 PRD v0.9，整合实施中沉淀的全部技术细节
> 2026-05-02

---

## 1. 项目概览

| 项目 | 说明 |
|------|------|
| 仓库 | github.com/AlopecicNovice/hermes-agent-client |
| 壳 | Tauri v2 (Rust + Windows WebView2) |
| 前端 | Vue 3.5 + TypeScript 5.7 + Vite 6 + Pinia + marked |
| 后端 | Rust, tokio, sqlx (SQLite), serde_json |
| Agent 通信 | ACP JSON-RPC via `wsl.exe hermes acp` stdin/stdout |
| 分支保护 | master 禁止直推，必须 PR + 1 approve |

---

## 2. 目录结构

```
hermes-agent-client/
├── src/                          # Vue 前端
│   ├── main.ts                   # 入口
│   ├── App.vue                   # 根组件（二栏布局 + DebugPanel）
│   ├── assets/main.css           # 全局样式（含自适应 breakpoint）
│   ├── components/
│   │   ├── ChatView.vue          # 聊天面板（欢迎页 + 消息列表 + 输入框）
│   │   ├── MessageList.vue       # 消息列表 + 自动滚底
│   │   ├── MessageItem.vue       # 单条消息（气泡 + Markdown 渲染）
│   │   ├── MessageInput.vue      # 输入框（Enter 发送 / Shift+Enter 换行）
│   │   ├── SessionList.vue       # 左侧会话列表（相对时间 + hover 删除）
│   │   ├── ThinkingIndicator.vue # 加载动画（三点跳动）
│   │   └── DebugPanel.vue        # 右下角浮动 Debug 日志面板
│   ├── composables/
│   │   └── useHermes.ts          # Tauri 事件监听注册/注销
│   ├── stores/
│   │   ├── chatStore.ts          # 消息状态、发送/接收/流式更新
│   │   ├── sessionStore.ts       # 会话 CRUD + 当前会话
│   │   └── debugStore.ts         # Debug 日志收集/导出（最多 500 条）
│   └── types/
│       ├── message.ts            # Message, MessageEventPayload 等
│       ├── session.ts            # SessionInfo, AgentStatus
│       └── debug.ts              # LogEntry
├── src-tauri/
│   ├── Cargo.toml                # Rust 依赖
│   ├── tauri.conf.json           # 窗口配置、devUrl
│   ├── build.rs                  # tauri_build
│   ├── capabilities/default.json # Tauri v2 权限
│   └── src/
│       ├── main.rs               # Tauri 入口（setup 初始化 DB + ACP）
│       ├── commands.rs           # Tauri commands（create/list/delete/send_message）
│       ├── acp_client.rs         # ACP 客户端（spawn wsl.exe + JSON-RPC）
│       ├── session_manager.rs    # SQLite CRUD + 自动标题
│       ├── events.rs             # Tauri 事件定义 + emit 函数
│       ├── framing.rs            # JSON-RPC 行解析 + 通知提取
│       ├── state.rs              # AppState 共享状态
│       └── error.rs              # AppError 枚举 + 前端友好格式化
└── docs/
    ├── desktop-client-prd-v0.9.md    # 当前 PRD
    ├── tech-design-v1.md ~ v3.md     # 设计迭代历史
    ├── design-interface-optimization.md
    └── archive/                      # PRD v0.1~v0.6 存档
```

---

## 3. ACP 架构背景

### 3.1 什么是 ACP

ACP（Agent Client Protocol）是 Hermes Agent 的标准化通信协议，基于 **JSON-RPC 2.0**，通过 stdin/stdout 传输。每个 JSON 对象占一行（换行分隔）。

```
┌──────────────┐    stdin (JSON-RPC)    ┌──────────────┐
│  Tauri App   │ ←──────────────────→ │  hermes acp   │
│ (ACP 客户端)  │    stdout (JSON-RPC)   │ (ACP 服务端)  │
└──────────────┘                       └──────────────┘
```

### 3.2 为什么选 ACP

| 方案 | 优点 | 缺点 |
|------|------|------|
| **ACP via stdin/stdout** ✅ | 零端口、零配置、进程级安全 | 单机限制 |
| HTTP API | Tauri 原生支持 | 需暴露端口、配 HTTPS、防攻击 |
| WebSocket | 双向通信 | 额外服务进程、重连逻辑 |
| 共享文件/DB | 最简单 | 实时性差、竞争条件 |

**选 ACP 的核心原因：** 本地桌面 App 不需要网络层，stdin/stdout 是最直接、最安全的进程间通信方式。

### 3.3 与 Hermes CLI 会话的区别

| | `hermes chat` | `hermes acp` |
|----|-------------|-------------|
| 交互方式 | 终端 TUI，逐轮对话 | 标准 JSON-RPC，程序调用 |
| 输出格式 | 人类可读的彩色文本 | 结构化 JSON |
| 通知机制 | 无（同步等待） | 流式通知（thought → chunk → done） |
| 工具调用 | 终端内确认 | 可配置自动批准 |
| 多会话 | 不支持 | 支持多个并行 session |
| 进程控制 | 用户手动 | 程序化 spawn/kill |
| 适用场景 | 人在终端用 | **程序集成** |

**关键差异：** `hermes chat` 是给人用的终端程序，`hermes acp` 是给程序用的协议接口。桌面客户端必须用 ACP——需要捕捉通知流做流式 UI、需要程序化创建/销毁会话。

### 3.4 桥接实现细节

```
Windows (Tauri)              WSL (Ubuntu)
     │                            │
     │  spawn wsl.exe             │
     │  -d Ubuntu                 │
     │  -u administrator          │
     │  hermes acp                │
     │                            │
     ├── stdin ───────────────→ hermes acp 读取 JSON-RPC 请求
     │                            │
     │                    hermes acp 处理
     │                      → DeepSeek API
     │                      → 工具调用
     │                      → state.db
     │                            │
     │←─ stdout ────────────── hermes acp 写入 JSON-RPC 响应/通知
     │                            │
     │←─ stderr ────────────── 日志/MCP 错误（可忽略）
```

**Rust 侧实现要点：**

```rust
// spawn wsl.exe 子进程
let mut child = Command::new("wsl.exe")
    .args(["-d", "Ubuntu", "-u", "administrator", "hermes", "acp"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true)  // Tauri 退出时自动清理
    .spawn()?;

// 通过 BufReader/BufWriter 读写
let stdin = BufWriter::new(child.stdin.take().unwrap());
let stdout = BufReader::new(child.stdout.take().unwrap());

// 后台 reader task 持续读取 stdout 行
// 每行是完整 JSON-RPC 消息（通知或响应）
tokio::spawn(async move {
    loop {
        let line = read_line(&mut stdout).await;
        match classify_line(&line) {
            Notification => dispatch to session channel,
            Response => resolve pending oneshot,
            Error => resolve with error,
        }
    }
});
```

**为什么用 wsl.exe 而不是 TCP：**

- `wsl.exe` 直接桥接 stdin/stdout，零配置
- 不需要在 WSL 内启动额外服务进程
- 进程生命周期绑定 Tauri（`kill_on_drop`）
- 安全性：通信不经过任何网络栈

---

## 4. ACP 协议格式

### 4.1 调用序列

```
1. initialize
   → {"protocolVersion": 1, "clientInfo": {...}, "capabilities": {}}
   ← {result: {agentInfo, protocolVersion: 1, ...}}

2. session/new
   → {"protocolVersion": 1, "cwd": "/home/administrator", "mcpServers": []}
   ← {result: {sessionId: "uuid", models: {...}}}

3. session/prompt
   → {"sessionId": "uuid", "prompt": [{"type": "text", "text": "..."}]}
   ← notification → notification → ... → {result: {stopReason, usage}}
```

### 4.2 通知格式（踩坑修正）

```
Hermes ACP 实际发送：
{"method": "session/update", "params": {
  "sessionId": "...",
  "update": {
    "sessionUpdate": "agent_thought_chunk",   ← 不是 notifications[0].type
    "content": {"text": "...", "type": "text"} ← 不是数组，是对象
  }
}}

通知类型：
  available_commands_update → 忽略
  agent_thought_chunk       → 思考过程
  agent_message_chunk       → 回复文本
```

### 4.3 踩坑记录

| 坑 | 错误 | 正确 |
|----|------|------|
| protocolVersion | `"0.11.0"` (string) | `1` (int) |
| mcpServers | `{}` (object) | `[]` (array) |
| 通知路径 | `params.notifications[0].type` | `params.update.sessionUpdate` |
| 通知内容 | `notification.content` (array) | `update.content` (object `{"text":"..."}`) |

---

## 5. 数据流

### 5.1 发送消息全流程

```
用户按 Enter
  → MessageInput emit("send", content)
  → chatStore.sendMessage(sessionId, content)
      ├── 生成 userId = crypto.randomUUID()
      ├── 生成 assistantId = crypto.randomUUID()
      ├── push 用户消息到本地 messagesBySession[]
      ├── invoke("send_message", { sessionId, content, userMsgId, assistantMsgId })
      │
      └── Rust commands::send_message()
          ├── insert_user_message(userMsgId, ...) → SQLite
          ├── insert_assistant_streaming(assistantMsgId, ...) → SQLite
          ├── emit("acp:reply_start", { sessionId, messageId: assistantMsgId })
          ├── acp.prompt(wsl_session_id, content)
          │   ├── write JSON-RPC line → wsl.exe stdin
          │   └── reader task 读取 stdout
          │       ├── 通知 → spawn_reader → parse_notification
          │       │   ├── agent_thought_chunk → emit("acp:thought")
          │       │   └── agent_message_chunk → emit("acp:reply_chunk")
          │       └── 响应 → emit("acp:reply_done", { usage })
          └── emit("session:updated") → 自动标题

前端接收事件：
  acp:reply_start → onReplyStart → push assistant 占位消息
  acp:thought     → thinkingBySession = true
  acp:reply_chunk → onReplyChunk → content += text（流式拼接）
  acp:reply_done  → onReplyDone → status="done", tokens
  acp:error       → onError → status="error"
  session:updated → upsertSession → 更新标题
```

### 5.2 Debug 事件

```
Rust 侧关键节点 emit("acp:debug")：
  - ACP connect / disconnect
  - session/new 发送 / 成功 / 失败
  - session/prompt 发送 / 收到响应
  - notification 到达
  - 错误发生

前端 useHermes.ts 监听 acp:debug → debugStore.addLog()
```

---

## 6. 数据库

```sql
CREATE TABLE sessions (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  wsl_session_id TEXT NOT NULL,
  created_at TEXT, updated_at TEXT
);

CREATE TABLE messages (
  id TEXT PRIMARY KEY,          -- 前端生成的 UUID
  session_id TEXT NOT NULL,      -- FK → sessions.id
  role TEXT CHECK ('user','assistant'),
  content TEXT,
  status TEXT DEFAULT 'done' CHECK ('done','streaming','error'),
  tokens INTEGER,
  error TEXT,
  created_at TEXT, updated_at TEXT,
  FOREIGN KEY (session_id) REFERENCES sessions(id) ON DELETE CASCADE
);
```

---

## 7. 样式规范

| 元素 | 规范 |
|------|------|
| 用户气泡 | 右对齐，蓝紫渐变背景 `#4f46e5→#8b5cf6`，白色文字 |
| Hermes 气泡 | 左对齐，灰白背景 `#f1f5f9`，深色文字 |
| 头像 | 36px 圆形，用户蓝紫 / Hermes 浅灰，单字母 "H" |
| 输入框 | Enter 发送，Shift+Enter 换行 |
| 自适应 | `@media (max-width: 899px)` 侧边栏 → 浮层 Drawer |

---

## 8. 代理配置

| 位置 | 值 |
|------|-----|
| 代理客户端 | Clash for Windows |
| HTTP 端口 | 172.29.128.1:7890 |
| WSL 环境变量 | `HTTP_PROXY` / `HTTPS_PROXY` |
| Cargo 代理 | `.cargo/config.toml` |
| Git 代理 | `git config http.proxy` |

> 全量替换：2026-05-02 将所有 6984（龙猫云）统一改为 7890（Clash）

---

## 9. 版本历史

| 版本 | 日期 | 变更 |
|------|------|------|
| v0.1~v0.6 | 04-28~05-01 | PRD 迭代设计 |
| v0.7 | 05-01 | PRD 定稿，ACP 全链路验证 |
| v0.8 | 05-02 | 现状校准，重分 Phase |
| v0.9 | 05-02 | 改为 What/Why/How，P3 优先 |
| **v1.0** | **05-02** | **架构沉淀：ACP 协议修正、数据流、DB Schema、踩坑记录** |

---

*Architecture & Implementation Notes v1.0*
