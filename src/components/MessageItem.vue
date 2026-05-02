<script setup lang="ts">
import { computed } from "vue";
import { marked } from "marked";
import type { Message } from "@/types/message";

const props = defineProps<{
  message: Message;
}>();

const renderedMarkdown = computed(() =>
  marked.parse(props.message.content || "", { async: false }) as string,
);

const roleLabel = computed(() => (props.message.role === "user" ? "你" : "H"));
</script>

<template>
  <article class="message-item" :class="[message.role, message.status]" :aria-label="`${roleLabel}消息`">
    <div class="message-avatar">{{ roleLabel }}</div>
    <div class="message-body">
      <div v-if="message.role === 'assistant'" class="markdown-body" v-html="renderedMarkdown" />
      <p v-else class="plain-message">{{ message.content }}</p>
      <p v-if="message.status === 'error'" class="message-error">{{ message.error }}</p>
      <span v-if="message.status === 'streaming'" class="streaming-caret" />
      <span v-if="message.tokens" class="token-count">{{ message.tokens }} tokens</span>
    </div>
  </article>
</template>
