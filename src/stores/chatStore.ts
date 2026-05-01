import { computed, reactive } from "vue";
import { defineStore } from "pinia";
import { invoke } from "@tauri-apps/api/core";
import type {
  ErrorPayload,
  Message,
  MessageEventPayload,
  ReplyDonePayload,
} from "@/types/message";

export const useChatStore = defineStore("chat", () => {
  const messagesBySession = reactive<Record<string, Message[]>>({});
  const sendingBySession = reactive<Record<string, boolean>>({});
  const thinkingBySession = reactive<Record<string, boolean>>({});
  const errorsBySession = reactive<Record<string, string | null>>({});

  const globalBusy = computed(() =>
    Object.values(sendingBySession).some((sending) => sending),
  );

  async function loadMessages(sessionId: string) {
    messagesBySession[sessionId] = await invoke<Message[]>("get_session_messages", {
      args: { sessionId },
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

    messagesBySession[sessionId].push({
      id: crypto.randomUUID(),
      sessionId,
      role: "user",
      content: trimmed,
      status: "done",
      tokens: null,
      error: null,
      createdAt: new Date().toISOString(),
      updatedAt: new Date().toISOString(),
    });

    try {
      await invoke("send_message", { args: { sessionId, content: trimmed } });
    } catch (err) {
      const message = String(err);
      errorsBySession[sessionId] = friendlyError(message);
      sendingBySession[sessionId] = false;
      thinkingBySession[sessionId] = false;
    }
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
