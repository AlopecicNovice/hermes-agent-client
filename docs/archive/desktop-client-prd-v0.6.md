# Hermes Agent Desktop Client — PRD v0.6

> ACP 协议集成，Tech Spike 验证通过

## 架构变更

放弃 HTTP Proxy，改用 ACP 协议直接通信：

```
Vue (Tauri IPC) → Rust (agent-client-protocol crate) → ACP stdin/stdout → WSL hermes acp
```

## Tech Spike 验证结果

| 测试项 | 结果 |
|--------|------|
| initialize | ✅ hermes-agent v0.11.0, 握手成功 |
| session/new | ✅ 生成 UUID 会话 |
| session/prompt | ✅ 协议层通，4s 返回 |
| 通知流 | ✅ 含 agent_thought_chunk + agent_message_chunk |
| 优雅退出 | ✅ 关 stdin → 自动退出 |
| 进程清理 | ✅ kill 后无残留 |

## 通知协议（已验证）

```
session/prompt 发送后:
  ├── notification: availableCommands
  ├── notification: agent_thought_chunk  (思考中...)
  ├── notification: agent_message_chunk  (实际回复)
  └── PromptResponse: { stopReason: "end_turn", usage }
```

方法名：`session/new`、`session/prompt`（非 camelCase）
参数格式：camelCase（`sessionId`、`mcpServers`）

## 版本记录

v0.6 — ACP 协议集成，Tech Spike 全链路验证通过
