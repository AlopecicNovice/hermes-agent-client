# Hermes Agent Desktop Client — PRD v0.9

> What / Why / How 模板
> 2026-05-02

---

## What — 做什么

一个 **Windows 原生桌面 App**，连接本地 WSL 中的 Hermes Agent，提供类 ChatGPT 的聊天体验。

每会话启动**独立的 Hermes Agent 进程**，上下文隔离，关闭不丢。

---

## Why — 为什么

**现状：** 通过微信与 Hermes 交互

| 痛点 | 影响 |
|------|------|
| 微信输入框限制 | 多行代码写不了 |
| 长消息被折叠 | Hermes 长回复看不到完整内容 |
| 无代码高亮 / Markdown 渲染 | 阅读体验差 |
| 无 Token 统计 | 不知道花多少钱 |
| ACP session 随进程销毁 | 关 App 上下文全丢，每次都是新对话 |

**不做桌面 App 的替代方案：**
- Web UI → 需要暴露端口、配 HTTPS、不安全
- CLI → 不够直观，聊天体验差
- 继续微信 → 痛点解决不了

---

## How — 怎么做

### 技术栈

| 层 | 方案 |
|----|------|
| 壳 | Tauri v2（Rust + WebView2） |
| 桥接 | `wsl.exe -d Ubuntu -u admin hermes acp` 子进程 |
| 进程模型 | 每会话独立 hermes acp |
| 前端 | Vue 3 + Pinia + marked |
| 存储 | SQLite |

### 架构

```
Tauri App
├── 会话 A ←→ AcpClient A ←→ wsl.exe hermes acp (进程 A)
├── 会话 B ←→ AcpClient B ←→ wsl.exe hermes acp (进程 B)
└── 会话 C ←→ AcpClient C ←→ wsl.exe hermes acp (进程 C)

会话生命周期：
  创建 → spawn wsl.exe → initialize → session/new
  发送 → session/prompt → 通知流 → 存 SQLite
  关闭 → 进程保留（可配超时 kill）
  重开 → 进程活着直接用 / 死了 spawn + resume
  删除 → kill 进程 + 清 SQLite
```

### 路线图

| Phase | 内容 | 状态 |
|-------|------|------|
| **P1** | 会话 CRUD、消息流式、Markdown、Debug | ✅ |
| **P2** | 设置页、Token 统计、会话重命名 | ⏸ |
| **P3** | 每会话独立 hermes 进程、session/resume | ← **当前** |
| **P4** | 代码高亮、复制按钮、时间戳 | ⏸ |
| **P5** | 托盘、模型切换、搜索 | ⏸ |

---

*PRD v0.9*
