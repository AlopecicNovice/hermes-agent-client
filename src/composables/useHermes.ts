import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useChatStore } from "@/stores/chatStore";
import { useDebugStore } from "@/stores/debugStore";
import { useSessionStore } from "@/stores/sessionStore";
import type { LogCategory, LogLevel } from "@/types/debug";
import type {
  ErrorPayload,
  MessageEventPayload,
  ReplyDonePayload,
} from "@/types/message";
import type { AgentStatus, SessionSummary } from "@/types/session";

interface ConnectedPayload {
  status: AgentStatus;
}

interface SessionUpdatedPayload {
  session: SessionSummary;
}

interface DebugPayload {
  timestamp: string;
  level: string;
  category: string;
  message: string;
  detail?: string | null;
}

export function useHermes() {
  const chatStore = useChatStore();
  const debugStore = useDebugStore();
  const sessionStore = useSessionStore();
  const unlisteners: UnlistenFn[] = [];

  async function start() {
    unlisteners.push(
      await listen<MessageEventPayload>("acp:reply_start", (event) => {
        debugStore.addLog({
          level: "info",
          category: "event",
          message: "acp:reply_start",
          detail: JSON.stringify(event.payload),
        });
        chatStore.onReplyStart(event.payload);
      }),
    );
    unlisteners.push(
      await listen<MessageEventPayload>("acp:thought", (event) => {
        debugStore.addLog({
          level: "info",
          category: "event",
          message: "acp:thought",
          detail: JSON.stringify(event.payload),
        });
        chatStore.onThought(event.payload);
      }),
    );
    unlisteners.push(
      await listen<MessageEventPayload>("acp:reply_chunk", (event) => {
        debugStore.addLog({
          level: "info",
          category: "event",
          message: "acp:reply_chunk",
          detail: JSON.stringify(event.payload),
        });
        chatStore.onReplyChunk(event.payload);
      }),
    );
    unlisteners.push(
      await listen<ReplyDonePayload>("acp:reply_done", (event) => {
        debugStore.addLog({
          level: "info",
          category: "event",
          message: "acp:reply_done",
          detail: JSON.stringify(event.payload),
        });
        chatStore.onReplyDone(event.payload);
      }),
    );
    unlisteners.push(
      await listen<ErrorPayload>("acp:error", (event) => {
        debugStore.addLog({
          level: "error",
          category: "event",
          message: "acp:error",
          detail: JSON.stringify(event.payload),
        });
        chatStore.onError(event.payload);
      }),
    );
    unlisteners.push(
      await listen<ConnectedPayload>("acp:connected", (event) => {
        debugStore.addLog({
          level: "info",
          category: "event",
          message: "acp:connected",
          detail: JSON.stringify(event.payload),
        });
        sessionStore.setAgentStatus(event.payload.status);
      }),
    );
    unlisteners.push(
      await listen<DebugPayload>("acp:debug", (event) => {
        debugStore.addLog({
          level: normalizeLevel(event.payload.level),
          category: normalizeCategory(event.payload.category),
          message: event.payload.message,
          detail: event.payload.detail ?? undefined,
        });
      }),
    );
    unlisteners.push(
      await listen<SessionUpdatedPayload>("session:updated", (event) => {
        sessionStore.upsertSession(event.payload.session);
      }),
    );
  }

  function stop() {
    while (unlisteners.length > 0) {
      unlisteners.pop()?.();
    }
  }

  return { start, stop };
}

function normalizeLevel(level: string): LogLevel {
  if (level === "warn" || level === "error") {
    return level;
  }
  return "info";
}

function normalizeCategory(category: string): LogCategory {
  if (
    category === "acp" ||
    category === "invoke" ||
    category === "event" ||
    category === "lifecycle"
  ) {
    return category;
  }
  return "event";
}
