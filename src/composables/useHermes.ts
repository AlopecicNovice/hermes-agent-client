import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useChatStore } from "@/stores/chatStore";
import { useSessionStore } from "@/stores/sessionStore";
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

export function useHermes() {
  const chatStore = useChatStore();
  const sessionStore = useSessionStore();
  const unlisteners: UnlistenFn[] = [];

  async function start() {
    unlisteners.push(
      await listen<MessageEventPayload>("acp:reply_start", (event) => {
        chatStore.onReplyStart(event.payload);
      }),
    );
    unlisteners.push(
      await listen<MessageEventPayload>("acp:thought", (event) => {
        chatStore.onThought(event.payload);
      }),
    );
    unlisteners.push(
      await listen<MessageEventPayload>("acp:reply_chunk", (event) => {
        chatStore.onReplyChunk(event.payload);
      }),
    );
    unlisteners.push(
      await listen<ReplyDonePayload>("acp:reply_done", (event) => {
        chatStore.onReplyDone(event.payload);
      }),
    );
    unlisteners.push(
      await listen<ErrorPayload>("acp:error", (event) => {
        chatStore.onError(event.payload);
      }),
    );
    unlisteners.push(
      await listen<ConnectedPayload>("acp:connected", (event) => {
        sessionStore.setAgentStatus(event.payload.status);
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
