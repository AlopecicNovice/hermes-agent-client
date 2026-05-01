# Hermes Agent Desktop Client — PRD v0.5

> 架构调整：多 Agent 设计评审后改为 HTTP Proxy

## 架构变更

根据多 Agent 设计评审结果，将 WSL 桥接方式改为 FastAPI HTTP Proxy：

```
Tauri                        WSL
  │                            │
  │ HTTP POST 127.0.0.1:9876   │
  │ ←─────────────────────────→│ FastAPI Server (Python)
  │                            │  └── spawn hermes chat --quiet
  │                            │
```

## 评审发现

三个 Agent（架构师/安全/实现工程师）一致认可：
- HTTP Proxy 方案可行
- 需要进程清理机制
- WSL 路径硬编码问题待解决

## 其他

布局和功能同 v0.4

## 版本记录

v0.5 — 根据多 Agent 评审改为 HTTP Proxy 桥接
