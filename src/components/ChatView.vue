<script setup lang="ts">
import MessageInput from "@/components/MessageInput.vue";
import MessageList from "@/components/MessageList.vue";
import { useChatStore } from "@/stores/chatStore";
import { useSessionStore } from "@/stores/sessionStore";
import type { Message } from "@/types/message";
import type { SessionSummary } from "@/types/session";

defineProps<{
  session: SessionSummary | null;
  messages: Message[];
  sending: boolean;
  thinking: boolean;
  error: string | null;
}>();

const sessionStore = useSessionStore();
const chatStore = useChatStore();
</script>

<template>
  <section class="chat-panel">
    <header class="chat-header">
      <div v-if="session" class="chat-title-block">
        <h2>{{ session.title }}</h2>
        <span>{{ session.id }}</span>
      </div>
      <div v-else class="chat-title-block">
        <h2>Hermes Agent</h2>
        <span>本地 ACP 桌面客户端</span>
      </div>
    </header>

    <MessageList v-if="session" :messages="messages" :thinking="thinking" />

    <div v-else class="empty-state">
      <h2>开始一个本地会话</h2>
      <button :disabled="sessionStore.loading" @click="sessionStore.createSession()">新对话</button>
    </div>

    <p v-if="error" class="chat-error">{{ error }}</p>

    <MessageInput
      v-if="session"
      :disabled="sending"
      :sending="sending"
      @send="(content) => session && chatStore.sendMessage(session.id, content)"
    />
  </section>
</template>
