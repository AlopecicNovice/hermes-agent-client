<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import ChatView from "@/components/ChatView.vue";
import DebugPanel from "@/components/DebugPanel.vue";
import SessionList from "@/components/SessionList.vue";
import { useHermes } from "@/composables/useHermes";
import { useChatStore } from "@/stores/chatStore";
import { useSessionStore } from "@/stores/sessionStore";

const sessionStore = useSessionStore();
const chatStore = useChatStore();
const hermes = useHermes();
const debugPanelOpen = ref(false);

const currentMessages = computed(() => {
  const sessionId = sessionStore.currentId;
  return sessionId ? (chatStore.messagesBySession[sessionId] ?? []) : [];
});
const currentSending = computed(() => {
  const sessionId = sessionStore.currentId;
  return sessionId ? Boolean(chatStore.sendingBySession[sessionId]) : false;
});
const currentThinking = computed(() => {
  const sessionId = sessionStore.currentId;
  return sessionId ? Boolean(chatStore.thinkingBySession[sessionId]) : false;
});
const currentError = computed(() => {
  const sessionId = sessionStore.currentId;
  return sessionId ? (chatStore.errorsBySession[sessionId] ?? null) : null;
});

onMounted(async () => {
  await hermes.start();
  await sessionStore.loadSessions();
});

onBeforeUnmount(() => {
  hermes.stop();
});

watch(
  () => sessionStore.currentId,
  async (sessionId) => {
    if (sessionId && !chatStore.messagesBySession[sessionId]) {
      await chatStore.loadMessages(sessionId);
    }
  },
);
</script>

<template>
  <main class="app-shell">
    <SessionList @open-debug="debugPanelOpen = true" />
    <ChatView
      :session="sessionStore.currentSession"
      :messages="currentMessages"
      :sending="currentSending"
      :thinking="currentThinking"
      :error="currentError"
    />
    <DebugPanel :open="debugPanelOpen" @close="debugPanelOpen = false" />
  </main>
</template>
