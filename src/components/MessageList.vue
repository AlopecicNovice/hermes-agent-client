<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import MessageItem from "@/components/MessageItem.vue";
import ThinkingIndicator from "@/components/ThinkingIndicator.vue";
import type { Message } from "@/types/message";

const props = defineProps<{
  messages: Message[];
  thinking: boolean;
}>();

const scrollEl = ref<HTMLElement | null>(null);

watch(
  () => [props.messages.length, props.messages.at(-1)?.content, props.thinking],
  async () => {
    await nextTick();
    const el = scrollEl.value;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  },
);
</script>

<template>
  <div ref="scrollEl" class="message-list" aria-label="消息列表">
    <div v-if="messages.length === 0" class="conversation-empty">
      <h3>发送一条消息开始</h3>
    </div>
    <MessageItem v-for="message in messages" :key="message.id" :message="message" />
    <ThinkingIndicator v-if="thinking" />
  </div>
</template>
