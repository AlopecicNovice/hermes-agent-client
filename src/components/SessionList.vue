<script setup lang="ts">
import { computed } from "vue";
import { useChatStore } from "@/stores/chatStore";
import { useSessionStore } from "@/stores/sessionStore";
import type { SessionSummary } from "@/types/session";

const sessionStore = useSessionStore();
const chatStore = useChatStore();
const emit = defineEmits<{
  openDebug: [];
}>();

const statusText = computed(() => {
  if (sessionStore.agentStatus === "online") {
    return "在线";
  }
  if (sessionStore.agentStatus === "offline") {
    return "离线";
  }
  return "连接中";
});

async function createSession() {
  await sessionStore.createSession();
}

async function deleteSession(session: SessionSummary, event: MouseEvent) {
  event.stopPropagation();
  await sessionStore.deleteSession(session.id);
  chatStore.clearSession(session.id);
}

function formatTime(value: string) {
  const date = new Date(value);
  const timestamp = date.getTime();

  if (Number.isNaN(timestamp)) {
    return "";
  }

  const now = new Date();
  const diffMs = Math.max(0, now.getTime() - timestamp);
  const minuteMs = 60 * 1000;
  const hourMs = 60 * minuteMs;

  if (diffMs < minuteMs) {
    return "刚刚";
  }

  if (diffMs < hourMs) {
    return `${Math.floor(diffMs / minuteMs)}分钟前`;
  }

  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const messageDay = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  const dayDiff = Math.floor((today.getTime() - messageDay.getTime()) / (24 * hourMs));

  if (dayDiff === 0) {
    return `${Math.floor(diffMs / hourMs)}小时前`;
  }

  if (dayDiff === 1) {
    return "昨天";
  }

  return new Intl.DateTimeFormat("zh-CN", {
    month: "2-digit",
    day: "2-digit",
  }).format(date);
}
</script>

<template>
  <aside class="session-sidebar">
    <div class="sidebar-header">
      <div>
        <h1>Hermes Agent</h1>
        <span class="agent-status" :class="sessionStore.agentStatus">{{ statusText }}</span>
      </div>
      <button
        class="new-session-button"
        :disabled="sessionStore.loading || chatStore.globalBusy"
        @click="createSession"
      >
        新对话
      </button>
    </div>

    <p v-if="sessionStore.error" class="sidebar-error">{{ sessionStore.error }}</p>

    <nav class="session-list" aria-label="会话列表">
      <button
        v-for="session in sessionStore.sessions"
        :key="session.id"
        class="session-row"
        :class="{ active: session.id === sessionStore.currentId }"
        :title="session.title"
        @click="sessionStore.setCurrent(session.id)"
      >
        <span class="session-title">{{ session.title }}</span>
        <span class="session-meta">
          {{ formatTime(session.updatedAt) }}
          <span
            v-if="chatStore.sendingBySession[session.id]"
            class="session-live"
            aria-label="回复中"
          />
        </span>
        <span
          class="delete-session"
          role="button"
          tabindex="-1"
          :aria-label="`删除会话 ${session.title}`"
          @click="deleteSession(session, $event)"
        >
          删除
        </span>
      </button>
    </nav>

    <div class="sidebar-footer">
      <button class="debug-toggle-button" type="button" @click="emit('openDebug')">
        🔍 Debug
      </button>
    </div>
  </aside>
</template>
