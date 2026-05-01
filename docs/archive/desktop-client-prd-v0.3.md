# Hermes Agent Desktop Client — PRD v0.3

> 用户拍板：无流式、无编辑、无重试

## 决策

用户明确：
- ❌ 无流式输出
- ❌ 无消息编辑
- ❌ 无重试按钮
- ✅ 每次发消息 = `hermes chat --quiet --resume <id> -q "msg"` 子进程
- ✅ 行为与 CLI 一致（完整上下文恢复）
- ✅ 会话持久化，关机后 resume 可恢复

## 布局

三栏：
- 侧边栏 180px
- 中间栏 220px（仅对话模块显示）
- 主内容区

## 架构

同 v0.2：Tauri → HTTP Proxy (FastAPI, WSL) → Hermes CLI 子进程

## 会话管理

桌面端直读 Hermes 的 state.db 获取会话/消息，不做独立存储。

## 状态机

简化：
- 空闲 → 发送中 → 完成
- 无停止、无编辑状态

## 版本记录

v0.3 — 用户拍板无流式/无编辑/无重试，简化状态机
