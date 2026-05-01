# Hermes Agent Desktop Client — PRD v0.8

> 现状校准 + 重新规划节奏
> 2026-05-02

---

## 当前进度 vs PRD v0.7

| Phase | 计划 | 实际 |
|-------|------|------|
| **P1 MVP** | 脚手架 + ACP + 三栏 + 收发 | ✅ 做完（二栏布局） |
| **P2 完善** | 会话管理 + SQLite + 思考动画 + 重连 | ⚠️ 重连跳过，其余 ✅ |
| **P3 提效** | 快捷键 + 复制 + 高亮 + Markdown | ⚠️ 只做了 Markdown |
| **P4 进阶** | 托盘 + 多 agent + 拖拽 | ❌ 没动 |
| **PRD 提及但未排期** | 设置页、Token 用量 | ❌ |
| **新增（未在 PRD）** | Debug 日志面板、消息 ID 统一 | ✅ |

---

## 重新规划

### Phase 1 — 核心体验（当前）✅

| 功能 | 状态 |
|------|------|
| 会话 CRUD + SQLite 持久化 | ✅ |
| 消息发送 / 流式回复 / 思考动画 | ✅ |
| Markdown 渲染 | ✅ |
| 自动标题 | ✅ |
| ACP 连接状态（在线/离线） | ✅ |
| Debug 日志面板 | ✅ |
| 消息 ID 前后端统一 | ✅ |

### Phase 2 — 设置与统计 ← 下一步

| 功能 | 说明 |
|------|------|
| **设置页** | WSL 发行版/用户名配置，窗口行为，主题切换 |
| **Token 用量面板** | 本次会话 / 累计用量，按模型统计 |
| **配置持久化** | 保存到 `config.toml`，重启不丢 |
| **会话重命名** | 双击标题编辑 |

### Phase 3 — 提效

| 功能 | 说明 |
|------|------|
| 快捷键 Cmd/Ctrl+Enter 发送 | 已完成 |
| 消息复制按钮 | 单条复制 |
| 代码块语法高亮 | highlight.js 或 shiki |
| 时间戳悬停 | 显示精确时间 |

### Phase 4 — 进阶（低优先级）

| 功能 | 说明 |
|------|------|
| 系统托盘 + 全局快捷键唤醒 | Windows 原生 |
| 模型切换 | 从 Hermes agent 暴露的模型列表选择 |
| 消息搜索 | 跨会话全文搜索 |

---

## 技术要点 — Phase 2

### 设置页

```
设置面板（右侧滑出或独立窗口）：
├── WSL 配置
│   ├── 发行版：Ubuntu（默认）
│   └── 用户名：administrator
├── 外观
│   └── 主题：跟随系统 / 浅色 / 深色
└── 关于
    └── 版本号
```

**Rust 侧：**
- `commands.rs` 新增 `get_settings` / `update_settings`
- 配置文件 `%APPDATA%/com.hermes-agent.desktop/config.toml`
- 读取应用在 setup 阶段，修改即时生效

**前端：**
- `stores/settingsStore.ts` — 响应式设置状态
- `components/SettingsPanel.vue` — 侧边栏底部入口

### Token 用量面板

```
┌─ Token 用量 ─────────────────┐
│ 本次会话：12,345 tokens        │
│ 本月累计：234,567 tokens       │
│                               │
│ 按模型：                       │
│ deepseek-v4-pro  180,234      │
│ deepseek-v4-flash 54,333      │
│                               │
│ 历史记录（按月）                │
│ 2026-05  ████████ 234,567    │
│ 2026-04  ██████   180,234    │
└───────────────────────────────┘
```

**Rust 侧：**
- 复用 `messages.tokens` 字段
- 新增 SQL 查询：按会话/按月聚合 token
- `commands.rs` 新增 `get_token_usage`

**前端：**
- `stores/usageStore.ts`
- `components/UsagePanel.vue`

---

## 文件结构

```
src-tauri/src/
├── commands.rs          # + get_settings, update_settings, get_token_usage
├── settings.rs          # 新增：配置读/写
└── ...

src/
├── components/
│   ├── SettingsPanel.vue     # 新增
│   └── UsagePanel.vue        # 新增
├── stores/
│   ├── settingsStore.ts      # 新增
│   └── usageStore.ts         # 新增
└── ...
```
