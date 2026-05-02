# Hermes Agent Desktop Client — PRD v0.9

> What / Why / How 模板
> 2026-05-02

---

## What — 做什么

一个 **跨平台 Hermes Agent 客户端**（Windows 优先，远期 Android），提供类 ChatGPT 的聊天体验。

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
| 壳 | Tauri v2（Rust + WebView2 / Android WebView） |
| 桥接（桌面） | `wsl.exe -d Ubuntu -u admin hermes acp` 子进程 |
| 桥接（移动） | HTTP/WebSocket → 远程 Hermes 服务器 |
| 进程模型 | 每会话独立 hermes acp |
| 前端 | Vue 3 + Pinia + marked |
| 存储 | SQLite |

### 架构

```
桌面端（Windows）：
Tauri App
├── 会话 A ←→ AcpClient A ←→ wsl.exe hermes acp (进程 A)
├── 会话 B ←→ AcpClient B ←→ wsl.exe hermes acp (进程 B)
└── 会话 C ←→ AcpClient C ←→ wsl.exe hermes acp (进程 C)

移动端（Android 远期）：
Tauri App
└── HTTP/WebSocket ←→ 远程 Hermes 服务器
```

会话生命周期：
  创建 → spawn wsl.exe → initialize → session/new
  发送 → session/prompt → 通知流 → 存 SQLite
  关闭 → 进程保留（可配超时 kill）
  重开 → 进程活着直接用 / 死了 spawn + resume
  删除 → kill 进程 + 清 SQLite

### 跨平台桥接方式

| 平台 | 桥接 | 状态 |
|------|------|------|
| Windows | `wsl.exe hermes acp` 子进程 | ✅ P1 |
| Android | HTTP/WebSocket → 远程 Hermes | 📌 远期 |

### 路线图

| Phase | 内容 | 状态 |
|-------|------|------|
| **P1** | 会话 CRUD、消息流式、Markdown、Debug | ✅ |
| **P2** | 设置页、Token 统计、会话重命名 | ⏸ |
| **P3** | 每会话独立 hermes 进程、session/resume | ← **当前** |
| **P4** | 代码高亮、复制按钮、时间戳、**自适应布局** | ⏸ |
| **P5** | 托盘、模型切换、搜索 | ⏸ |
| **远期** | Android 端、服务器部署 | 📌 |

---

## 自适应布局规划

前端从 P4 开始适配，降低远期移动端成本。

```
桌面（≥900px）：                  手机（< 900px）：
┌────────┬──────────────┐        ┌──────────────┐
│ 会话列表 │   对话区      │        │  ☰ 会话标题   │
│ 260px  │              │        │──────────────│
│        │  消息列表     │        │              │
│        │              │        │   消息列表    │
│        │  [输入框]     │        │              │
└────────┴──────────────┘        │  [输入框]     │
                                 └──────────────┘
                                 侧边栏 → 浮层 Drawer
```

**P4 实施要点：**
- CSS `@media (max-width: 899px)` 折叠侧边栏为浮层 Drawer
- 顶部加汉堡菜单按钮（☰）唤出侧边栏
- 消息气泡、输入框自适应宽度
- Pinia store 不改——纯 CSS + 组件 `v-if` 切换
- 不做移动端特有交互（手势滑动等），只做布局适配

---

*PRD v0.9*
