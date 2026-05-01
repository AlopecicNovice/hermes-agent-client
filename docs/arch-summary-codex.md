# Hermes Agent Client 架构总结

## 1. 概览

Hermes Agent Client 的 MVP 架构围绕一个全局 ACP 子进程、一个统一的会话持久化层、以及一组面向前端的稳定事件展开。系统目标是用尽量小的并发面和清晰的状态边界，支撑单用户桌面端中的会话列表、消息流式展示、错误提示和历史记录持久化。

核心决策如下：

- 后端全局只维护一个 ACP 进程。
- 全局同一时间只允许一个 prompt 发送到 ACP。
- 会话数据落 SQLite，包含 `sessions` 和 `messages` 两张表。
- ACP 输出采用 JSON-RPC 行协议，由 `framing.rs` 封装。
- 前后端事件统一放在 `events.rs` 中定义，并通过 emit helper 发出。
- 前端使用 per-session sending 状态表达 UI 归属，但实际并发限制是全局的。
- 错误 message 使用稳定 code prefix，便于前端识别和展示。
- Rust command DTO 使用 camelCase 对外，Rust 内部继续使用 snake_case。

应用 identifier 统一为：

```text
com.hermes-agent.desktop
```

对应 APPDATA 路径也应与该 identifier 保持一致，避免不同构建或不同模块使用不一致的数据目录。

## 2. 文件结构

建议的后端文件职责如下。

```text
src-tauri/src/
  events.rs
  acp_client.rs
  framing.rs
  state.rs
  session_manager.rs
  error.rs
```

### `events.rs`

统一定义所有前端事件名称、payload 结构和 emit helper。

MVP 事件集：

```text
acp:status
acp:reply_start
acp:reply_chunk
acp:reply_done
acp:error
session:updated
```

该文件的目标是避免事件名和 payload shape 分散在多个模块中，降低前后端契约漂移的风险。

### `framing.rs`

封装 ACP JSON-RPC 行协议：

- 将 Rust 请求序列化为 JSON-RPC line。
- 从 ACP stdout 按行读取并反序列化。
- 隔离协议 framing 细节，避免 `acp_client.rs` 直接处理裸行协议。

`framing.rs` 不应持有业务状态，也不负责 session 持久化。

### `acp_client.rs`

负责 ACP 子进程生命周期和读循环：

- 启动 ACP 进程。
- 持有 stdin/stdout 相关句柄。
- 写入 JSON-RPC 请求。
- 后台读取 ACP 输出。
- 根据 JSON-RPC 响应或通知触发上层事件和状态更新。
- 记录进程状态、JSON-RPC id、错误摘要等 tracing 日志。

该模块是 ACP 进程通信的唯一入口。

### `state.rs`

承载 Tauri 全局状态：

- `prompt_lock: Mutex<()>`
- `SessionManager`
- `AcpClient`

其中 `SessionManager` 不再包 `Arc<Mutex<...>>`。会话管理本身通过数据库连接池或内部连接策略保证可用性，不用额外的全局互斥来包裹整个 manager。

`prompt_lock` 是全局并发控制的核心，保证同一时间只有一个 prompt 进入 ACP。

### `session_manager.rs`

负责 SQLite schema、会话 CRUD、消息 CRUD 和列表查询。

Schema 要点：

- `sessions` 表包含 `preview`、`status`、`error`、`updated_at` 等字段。
- `messages` 表包含 `status`、`error`、`updated_at` 等字段。
- 外键使用 `ON DELETE CASCADE`。
- 每个 SQLite connection 都必须启用 foreign keys。

外键启用应通过连接选项完成，例如：

```rust
SqliteConnectOptions::foreign_keys(true)
```

虽然 `sessions.preview` 字段保留，但 MVP 会话列表不读取该字段，而是从最后一条 message 计算 preview。

### `error.rs`

定义细粒度错误枚举，并保证用户可见 message 具有稳定 prefix。

稳定 prefix 示例：

```text
QueueBusy:
WslNotInstalled:
AcpError:
```

这些 prefix 是前端展示、分流和测试断言的重要契约。后续可以追加详细描述，但不应随意变更 prefix。

## 3. 数据模型

SQLite 使用两张核心表：`sessions` 和 `messages`。

### `sessions`

建议字段：

```text
id
title
preview
status
error
created_at
updated_at
```

说明：

- `preview` 字段保留，用于未来优化或缓存，但 MVP 列表 preview 从最后一条 message 计算。
- `status` 表示会话级状态，可用于 UI 汇总展示。
- `error` 保存会话级最近错误摘要。
- `updated_at` 用于会话列表排序和 `session:updated` 事件。

### `messages`

建议字段：

```text
id
session_id
role
content
status
error
created_at
updated_at
```

`messages.session_id` 外键指向 `sessions.id`，删除 session 时级联删除 messages：

```sql
ON DELETE CASCADE
```

`status` 取值：

```text
pending
streaming
done
error
```

典型含义：

- `pending`：消息已创建但尚未进入最终状态。
- `streaming`：assistant 回复正在生成。
- `done`：消息完整完成。
- `error`：消息生成失败，错误写入 `error` 字段。

## 4. 数据流

### 新建或继续一次用户提问

1. 前端调用 Rust command，参数使用 camelCase，例如 `sessionId`。
2. Rust command DTO 使用 `#[serde(rename_all = "camelCase")]` 接收参数。
3. Rust 内部统一使用 snake_case，例如 `session_id`。
4. 后端先获取全局 `prompt_lock`。
5. 若锁已被占用，返回 `QueueBusy:` 前缀错误。
6. 用户消息先写入 `messages` 表。
7. 后端向前端发送 `session:updated`，更新会话列表。
8. 后端通过 `AcpClient` 向全局 ACP 进程发送 JSON-RPC 请求。
9. ACP 开始回复时，后端插入 assistant message，状态为 `streaming`，content 为空。
10. 后端发送 `acp:reply_start`。
11. ACP chunk 到达时，后端发送 `acp:reply_chunk`，chunk 只进入前端内存。
12. ACP 完成时，后端一次性把完整 assistant content 写入数据库，并将状态更新为 `done`。
13. 后端发送 `acp:reply_done` 和 `session:updated`。
14. 释放全局 `prompt_lock`。

### 流式持久化策略

流式回复采用“前端实时展示，数据库最终落盘”的方式：

- `reply_start` 时插入 assistant row：

```text
status = "streaming"
content = ""
```

- `reply_chunk` 时：

```text
只发给前端内存，不逐 chunk 写数据库
```

- `reply_done` 时：

```text
一次性更新 content
status = "done"
```

- `error` 时：

```text
status = "error"
error = 错误 message
```

这个设计减少 SQLite 写入频率，也避免 chunk 级别持久化带来的去重、重放和顺序一致性问题。

## 5. 事件设计

MVP 事件全部由 `events.rs` 集中定义。

### `acp:status`

Payload：

```json
{
  "status": "online"
}
```

`status` 取值：

```text
online
offline
```

用于表示 ACP 子进程当前是否可用。

### `acp:reply_start`

Payload：

```json
{
  "session_id": "session-id",
  "message_id": "message-id"
}
```

表示 assistant 回复已经创建，前端可以开始在对应 session 下展示空的流式消息。

### `acp:reply_chunk`

Payload：

```json
{
  "session_id": "session-id",
  "message_id": "message-id",
  "text": "partial text"
}
```

用于传输流式文本增量。MVP 不包含 `seq`，因此不支持 chunk 重放、去重或乱序恢复。

### `acp:reply_done`

Payload：

```json
{
  "session_id": "session-id",
  "message_id": "message-id",
  "tokens_input": 123,
  "tokens_output": 456
}
```

表示 assistant 回复完成，数据库中的 assistant message 应已更新为完整 content 和 `done` 状态。

### `acp:error`

Payload：

```json
{
  "session_id": "session-id",
  "message_id": "message-id",
  "message": "AcpError: ..."
}
```

`message_id` 可选。若错误发生在 assistant message 创建之前，可以没有 `message_id`。

`message` 必须使用稳定 prefix，例如：

```text
QueueBusy:
WslNotInstalled:
AcpError:
```

### `session:updated`

Payload：

```json
{
  "session_id": "session-id",
  "title": "session title",
  "preview": "last message preview",
  "updated_at": "timestamp"
}
```

用于通知前端刷新会话列表中的标题、预览文本和排序时间。

## 6. 错误处理

错误处理分为后端类型、用户可见 message、事件通知和数据库状态四层。

### 后端错误类型

`error.rs` 使用细粒度枚举表达不同失败来源，例如：

- 全局 prompt 队列繁忙。
- WSL 未安装或不可用。
- ACP 进程启动失败。
- ACP JSON-RPC 请求失败。
- ACP 返回协议错误。
- SQLite 持久化失败。

### 稳定 message prefix

用户可见错误 message 必须带稳定 prefix：

```text
QueueBusy: another prompt is currently running
WslNotInstalled: WSL is not installed or unavailable
AcpError: failed to send request to ACP
```

prefix 是稳定契约，后续调整文案时应保留。

### prompt 级错误

若错误发生在用户消息持久化之后：

- 对应 assistant message 如果已创建，则更新为 `status="error"`。
- 写入 `messages.error`。
- 发送 `acp:error`。
- 发送 `session:updated`。

若错误发生在 assistant message 创建之前：

- 发送不含 `message_id` 的 `acp:error`。
- 可更新 session 级 `status` 和 `error`。

### ACP 进程状态错误

ACP 进程启动、退出或不可用时，后端应发送：

```text
acp:status { status: "offline" }
```

恢复可用后发送：

```text
acp:status { status: "online" }
```

### 日志

MVP 接入 `tracing`：

- 记录 ACP 进程启动、退出和重启相关状态。
- 记录 JSON-RPC id。
- 记录错误摘要。
- 默认不记录完整 prompt 或完整 content。

不默认记录完整 prompt/content 是隐私和日志体积上的保守选择。如未来需要调试，应通过显式 debug 开关控制。

## 7. 并发模型

系统采用全局串行 prompt 模型。

### 全局 ACP 进程

后端只启动并维护一个 ACP 子进程。所有会话的 prompt 都通过该进程发送。

### 全局 prompt 锁

`state.rs` 中维护：

```rust
prompt_lock: Mutex<()>
```

每次发送 prompt 前都必须尝试获取该锁。锁的含义是“当前是否已有一个 prompt 正在 ACP 中执行”，而不是“当前 session 是否忙”。

同一时间只允许一个 prompt：

```text
session A sending -> session B 不能发送
session A sending -> session A 也不能再次发送
```

### per-session sending 状态

per-session sending 只用于前端 UI：

- 标记哪个 session 正在发送。
- 在对应会话中显示 loading 或 streaming 状态。
- 提供更友好的错误提示和按钮状态。

它不是后端并发控制来源。

前端判断全局 busy 的方式：

```ts
Object.values(sendingBySession).some(Boolean)
```

### 锁释放

全局锁应覆盖从 prompt 开始到 ACP 回复完成或失败的完整生命周期：

- ACP 正常 done 后释放。
- ACP error 后释放。
- ACP 进程异常退出并完成错误处理后释放。
- 后端 timeout 或 drop 清理后释放。

## 8. 前后端参数命名

外部 API 使用前端习惯的 camelCase：

```json
{
  "sessionId": "..."
}
```

Rust command DTO 使用：

```rust
#[serde(rename_all = "camelCase")]
```

Rust 内部变量和数据库字段使用 snake_case：

```rust
session_id
```

这样可以同时保持前端调用一致性和 Rust 代码风格一致性。

## 9. SQLite 约束与连接策略

SQLite 外键必须在每个连接上启用。不能只依赖 schema 中声明 foreign key，因为 SQLite 默认可能不强制执行外键。

推荐通过连接配置启用：

```rust
SqliteConnectOptions::foreign_keys(true)
```

删除 session 时，messages 自动级联删除：

```sql
FOREIGN KEY(session_id) REFERENCES sessions(id) ON DELETE CASCADE
```

这可以避免删除会话后残留孤儿 message。

## 10. 已知限制

### 旧会话继续对话时 ACP 上下文不恢复

MVP 不会把历史消息重新注入 ACP。因此打开旧会话继续发送 prompt 时，UI 上属于同一个 session，但 ACP 进程侧不一定拥有该会话的完整上下文。

这意味着旧会话“继续对话”的语义在 MVP 中是弱语义，主要表现为本地消息归档，而不是模型上下文恢复。

### 无 UI cancel

MVP 不提供前端取消按钮。

后端依赖：

- `kill_on_drop`
- idle timeout

作为异常情况下的兜底清理机制。

### 不支持跨会话并发 prompt

由于全局只有一个 ACP 进程且全局只有一个 `prompt_lock`，不同 session 之间不能同时发送 prompt。

这是明确的产品和架构取舍，用更简单的并发模型换取更少的状态错乱风险。

### chunk 无 seq

`acp:reply_chunk` 不包含 sequence number。

因此 MVP 不支持：

- chunk 重放。
- chunk 去重。
- 乱序恢复。
- 前端断线后的流式恢复。

chunk 只适合当前在线 UI 的实时展示。最终可信内容以 `reply_done` 后数据库中的完整 assistant message 为准。

### `sessions.preview` 暂不作为列表来源

虽然 schema 保留 `sessions.preview`，但 MVP 会话列表 preview 从最后一条 message 计算。

该字段可以为后续性能优化或缓存策略保留。

## 11. 总结

该架构的核心是把复杂性压在少数稳定边界内：

- ACP 通信由 `acp_client.rs` 和 `framing.rs` 负责。
- 事件契约由 `events.rs` 统一维护。
- 持久化由 `session_manager.rs` 负责。
- 全局状态和并发限制由 `state.rs` 承载。
- 错误分类和稳定 message prefix 由 `error.rs` 管理。

MVP 有意选择全局串行 prompt、最终落盘式流式持久化、无 chunk seq、无 UI cancel。这些限制需要在产品体验中明确体现，但它们能显著降低第一版实现中的进程状态、数据库一致性和前后端同步复杂度。
