import { computed, reactive } from "vue";
import { defineStore } from "pinia";
import { invoke } from "@tauri-apps/api/core";
import { useDebugStore } from "@/stores/debugStore";
import type {
  ErrorPayload,
  Message,
  MessageEventPayload,
  ReplyDonePayload,
} from "@/types/message";

export const useChatStore = defineStore("chat", () => {
  const debugStore = useDebugStore();
  const messagesBySession = reactive<Record<string, Message[]>>({});
  const sendingBySession = reactive<Record<string, boolean>>({});
  const thinkingBySession = reactive<Record<string, boolean>>({});
  const errorsBySession = reactive<Record<string, string | null>>({});

  const globalBusy = computed(() =>
    Object.values(sendingBySession).some((sending) => sending),
  );

  async function loadMessages(sessionId: string) {
    debugLog("info", "get_session_messages sending", { sessionId });
    messagesBySession[sessionId] = await invoke<Message[]>("get_session_messages", {
      sessionId,
    });
    debugLog("info", "get_session_messages completed", {
      sessionId,
      count: messagesBySession[sessionId].length,
    });
  }

  async function sendMessage(sessionId: string, content: string) {
    const trimmed = content.trim();
    if (!trimmed || sendingBySession[sessionId]) {
      return;
    }

    ensureSession(sessionId);
    errorsBySession[sessionId] = null;
    sendingBySession[sessionId] = true;
    thinkingBySession[sessionId] = true;

    const userId = crypto.randomUUID();
    const assistantId = crypto.randomUUID();
    const userMessage: Message = {
      id: userId,
      sessionId,
      role: "user",
      content: trimmed,
      status: "done",
      tokens: null,
      error: null,
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
    };
    messagesBySession[sessionId].push(userMessage);

    try {
      debugLog("info", "send_message sending", { sessionId, userId, assistantId });
      await invoke("send_message", {
        sessionId,
        content: trimmed,
        userMsgId: userId,
        assistantMsgId: assistantId,
      });
      debugLog("info", "send_message completed", { sessionId, userId, assistantId });
    } catch (err) {
      const message = String(err);
      debugLog("error", "send_message failed", { sessionId, error: message });
      userMessage.status = "error";
      userMessage.error = friendlyError(message);
      userMessage.updatedAt = new Date().toISOString();
      errorsBySession[sessionId] = friendlyError(message);
      sendingBySession[sessionId] = false;
      thinkingBySession[sessionId] = false;
      return;
    }

    await loadMessages(sessionId).catch((err) => {
      errorsBySession[sessionId] = friendlyError(String(err));
    });
  }

  function onReplyStart(payload: MessageEventPayload) {
    ensureSession(payload.sessionId);
    sendingBySession[payload.sessionId] = true;
    thinkingBySession[payload.sessionId] = true;

    if (!findMessage(payload.sessionId, payload.messageId)) {
      messagesBySession[payload.sessionId].push({
        id: payload.messageId,
        sessionId: payload.sessionId,
        role: "assistant",
        content: "",
        status: "streaming",
        tokens: null,
        error: null,
        createdAt: new Date().toISOString(),
        updatedAt: new Date().toISOString(),
      });
    }
  }

  function onThought(payload: MessageEventPayload) {
    thinkingBySession[payload.sessionId] = true;
  }

  function onReplyChunk(payload: MessageEventPayload) {
    ensureSession(payload.sessionId);
    const message = findMessage(payload.sessionId, payload.messageId);
    if (message) {
      message.content += payload.text;
      message.updatedAt = new Date().toISOString();
    } else {
      onReplyStart(payload);
      const created = findMessage(payload.sessionId, payload.messageId);
      if (created) {
        created.content = payload.text;
      }
    }
    thinkingBySession[payload.sessionId] = false;
  }

  function onReplyDone(payload: ReplyDonePayload) {
    const message = findMessage(payload.sessionId, payload.messageId);
    if (message) {
      message.status = "done";
      message.tokens = payload.tokens ?? null;
      message.updatedAt = new Date().toISOString();
    }
    sendingBySession[payload.sessionId] = false;
    thinkingBySession[payload.sessionId] = false;
  }

  function onError(payload: ErrorPayload) {
    ensureSession(payload.sessionId);
    const message = findMessage(payload.sessionId, payload.messageId);
    if (message) {
      message.status = "error";
      message.error = friendlyError(payload.message);
      message.updatedAt = new Date().toISOString();
    }
    errorsBySession[payload.sessionId] = friendlyError(payload.message);
    sendingBySession[payload.sessionId] = false;
    thinkingBySession[payload.sessionId] = false;
  }

  function clearSession(sessionId: string) {
    delete messagesBySession[sessionId];
    delete sendingBySession[sessionId];
    delete thinkingBySession[sessionId];
    delete errorsBySession[sessionId];
  }

  function ensureSession(sessionId: string) {
    messagesBySession[sessionId] ??= [];
    sendingBySession[sessionId] ??= false;
    thinkingBySession[sessionId] ??= false;
    errorsBySession[sessionId] ??= null;
  }

  function findMessage(sessionId: string, messageId: string) {
    return messagesBySession[sessionId]?.find((message) => message.id === messageId);
  }

  function debugLog(
    level: "info" | "warn" | "error",
    message: string,
    detail?: unknown,
  ) {
    debugStore.addLog({
      level,
      category: "invoke",
      message,
      detail: detail === undefined ? undefined : JSON.stringify(detail),
    });
  }

  return {
    messagesBySession,
    sendingBySession,
    thinkingBySession,
    errorsBySession,
    globalBusy,
    loadMessages,
    sendMessage,
    onReplyStart,
    onThought,
    onReplyChunk,
    onReplyDone,
    onError,
    clearSession,
  };
});

function friendlyError(error: string) {
  if (error.startsWith("QueueBusy:")) {
    return "当前会话仍在回复中";
  }
  if (error.startsWith("WslNotInstalled:")) {
    return "未检测到 WSL，请先安装或配置 WSL";
  }
  if (error.startsWith("HermesNotFound:")) {
    return "未找到 Hermes Agent 命令";
  }
  if (error.startsWith("AcpDisconnected:")) {
    return "Hermes Agent 已离线";
  }
  const index = error.indexOf(":");
  return index >= 0 ? error.slice(index + 1) : error;
}
