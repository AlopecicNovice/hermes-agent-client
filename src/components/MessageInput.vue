<script setup lang="ts">
import { computed, ref } from "vue";

const props = defineProps<{
  disabled: boolean;
  sending: boolean;
}>();

const emit = defineEmits<{
  send: [content: string];
}>();

const content = ref("");

const canSend = computed(() => content.value.trim().length > 0 && !props.disabled);

function submit() {
  if (!canSend.value) {
    return;
  }
  emit("send", content.value);
  content.value = "";
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
    event.preventDefault();
    submit();
  }
}
</script>

<template>
  <form class="message-input" @submit.prevent="submit">
    <textarea
      v-model="content"
      :disabled="disabled"
      rows="3"
      placeholder="输入消息，Enter 发送，Shift+Enter 换行"
      @keydown="handleKeydown"
    />
    <button type="submit" :disabled="!canSend">
      {{ sending ? "正在思考" : "发送" }}
    </button>
  </form>
</template>
