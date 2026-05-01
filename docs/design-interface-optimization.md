# 前后端接口优化 + Debug 日志系统

## 目标

1. **消息 ID 统一** — 消除前端/后端各自生成 UUID 导致的 ID 不一致
2. **Debug 日志** — 可收集、可查看、可保存的 ACP 事件日志
3. **接口收敛** — 简化 invoke 参数，去掉 `{ args: {...} }` 包装

## 改动范围

| 层 | 文件 | 改动 |
|----|------|------|
| Rust | `commands.rs` | send_message 改接口，加 debug 事件 |
| Rust | `events.rs` | 新增 `acp:debug` 事件 |
| Rust | `acp_client.rs` | prompt 返回增加 request_id |
| TS | `chatStore.ts` | 消息 ID 由前端生成传入后端，加 debugLog |
| TS | `types/message.ts` | Message 去掉 optimistic 字段（还原） |
| TS | `stores/debugStore.ts` | 新增 debug store |
| Vue | `components/DebugPanel.vue` | 新增 debug 面板 |
| Vue | `App.vue` | 接入 DebugPanel |

---

## 1. 消息 ID 契约

**现状问题：**
- 前端 `sendMessage` 用 `crypto.randomUUID()` 生成用户消息 ID
- Rust `send_message` 用 `Uuid::new_v4()` 生成自己的用户消息 ID
- 切换会话后 `loadMessages` 从 SQLite 加载，ID 不一致导致 Codex 加了 125 行合并逻辑

**方案：前端生成，后端遵从**

```
前端 flow:
  userId = crypto.randomUUID()        // 前端生成
  assistantId = crypto.randomUUID()   // 前端生成
  本地 push user 消息（userId）
  调用 invoke("send_message", { sessionId, content, userId, assistantId })

Rust flow:
  insert_user_message(userId, ...)    // 用前端 ID
  insert_assistant_streaming(assistantId, ...)
  emit reply_start(assistantId)
  // ... ACP prompt ...
```

**涉及改动：**
- `SendMessageArgs` 加 `user_msg_id: String, assistant_msg_id: String`
- `commands.rs` 用这些 ID 而非自己生成
- `chatStore.ts` 在 `sendMessage` 里预先生成两个 UUID，传给 invoke

---

## 2. Debug 日志系统

### 2.1 前端 debugStore

```ts
// stores/debugStore.ts
interface LogEntry {
  id: string
  timestamp: string          // ISO
  level: 'info' | 'warn' | 'error'
  category: 'acp' | 'invoke' | 'event' | 'lifecycle'
  message: string
  detail?: string            // JSON payload
}

// 方法
- addLog(entry)
- exportLogs(): string       // 导出为 JSON 文本
- saveToFile()               // 用 Tauri writeTextFile 保存到 app data dir
- clearLogs()
- logs: LogEntry[]           // 最多保留 500 条
```

### 2.2 Rust 侧 debug 事件

Rust 在关键节点 emit `acp:debug` 事件：

```rust
// events.rs 新增
pub fn emit_debug(app: &AppHandle, level: &str, category: &str, message: &str) {
    let _ = app.emit("acp:debug", DebugPayload {
        timestamp: now(),
        level: level.to_string(),
        category: category.to_string(),
        message: message.to_string(),
    });
}
```

**埋点位置：**
- ACP connect / disconnect
- session/new 成功/失败
- session/prompt 发送 / 收到 response
- notification 到达（thought / chunk）
- 错误发生

### 2.3 DebugPanel 组件

侧边栏底部或独立标签页，显示最近 50 条日志。带：
- 级别筛选（info/warn/error）
- 分类筛选（acp/invoke/event）
- "导出日志" 按钮
- "清空" 按钮
- 可折叠详情

---

## 3. 接口参数化

**现状：** `{ args: { sessionId, content } }` 包装

**改为：** 直接用字段名（Tauri v2 支持）

```ts
// Before
invoke("send_message", { args: { sessionId, content } })

// After
invoke("send_message", { sessionId, content, userId, assistantId })
```

Rust 侧不变，Tauri v2 自动从 invoke payload 反序列化到 struct。

但 `get_session_messages` 和 `delete_session` 使用 `SessionIdArgs` struct，需要保持一致。保持 `{ args: { sessionId } }` 或改为直接 `{ sessionId }`——建议统一为直接传参。

---

## 4. 改动优先级

| # | 改动 | 严重度 | 说明 |
|---|------|--------|------|
| 1 | 消息 ID 统一 | 🔴 critical | 消除 ID 不一致，撤销 Codex 的 125 行合并逻辑 |
| 2 | debugStore + DebugPanel | 🟡 high | 调试可见性 |
| 3 | Rust debug 埋点 | 🟡 high | 后端事件日志 |
| 4 | 参数去包装 | 🟢 low | 代码整洁 |

---

## 5. 文件结构

```
src/
├── stores/
│   ├── chatStore.ts        # 改：sendMessage 传 userId/assistantId
│   ├── sessionStore.ts     # 不改
│   └── debugStore.ts       # 新增
├── components/
│   ├── DebugPanel.vue       # 新增
│   └── ...
├── types/
│   └── message.ts           # 改：去掉 optimistic 字段
└── App.vue                  # 改：接入 DebugPanel

src-tauri/src/
├── commands.rs              # 改：SendMessageArgs 加两个 ID，加 debug 埋点
├── events.rs                # 改：新增 emit_debug, DebugPayload
└── acp_client.rs            # 不改
```
