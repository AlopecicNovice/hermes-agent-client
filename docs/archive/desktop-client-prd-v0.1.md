# Hermes Agent Desktop Client — PRD v0.1

> 初始方案 — Tauri v2 + Vue 3 + Naive UI，HTTP Proxy 桥接

## 架构

```
Tauri (Windows) → HTTP Proxy (FastAPI, WSL) → Hermes CLI 子进程
```

## 技术栈

| 层 | 技术 |
|---|------|
| 桌面壳 | Tauri v2 |
| 前端 | Vue 3 + TypeScript + Vite |
| UI 库 | Naive UI |
| 后端 | Rust（Tauri native） |
| 桥接 | FastAPI HTTP Proxy（127.0.0.1:9876） |
| Agent | Hermes CLI（`--quiet --resume` 子进程） |

## 布局

三栏：
- 侧边栏 200px：会话列表
- 中间栏 260px：会话嵌套二级菜单
- 主内容区：对话框

## 通信

前端 → Rust：Tauri IPC（invoke/events）
Rust → Hermes：HTTP → FastAPI Proxy（127.0.0.1:9876）→ `hermes chat --quiet --resume`
消息发送：串行队列管理每个会话，无流式

## 版本记录

v0.1 — 初始方案，含 Naive UI 和 FastAPI Proxy
