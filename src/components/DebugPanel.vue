<script setup lang="ts">
import { computed } from "vue";
import { storeToRefs } from "pinia";
import { useDebugStore } from "@/stores/debugStore";
import type { LogEntry } from "@/types/debug";

defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  close: [];
}>();

const debugStore = useDebugStore();
const { logs } = storeToRefs(debugStore);
const recentLogs = computed(() => logs.value.slice(0, 50));

function exportLogs() {
  const blob = new Blob([debugStore.exportLogs()], {
    type: "application/json;charset=utf-8",
  });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `hermes-debug-${new Date().toISOString()}.json`;
  link.click();
  URL.revokeObjectURL(url);
}

function levelIcon(level: LogEntry["level"]) {
  if (level === "error") {
    return "!";
  }
  if (level === "warn") {
    return "?";
  }
  return "i";
}

function formatTime(value: string) {
  return new Intl.DateTimeFormat("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(new Date(value));
}
</script>

<template>
  <section v-if="open" class="debug-panel" aria-label="Debug 日志">
    <header class="debug-panel-header">
      <h2>Debug</h2>
      <div class="debug-actions">
        <button type="button" @click="exportLogs">导出</button>
        <button type="button" @click="debugStore.clearLogs">清空</button>
        <button type="button" @click="emit('close')">关闭</button>
      </div>
    </header>

    <div class="debug-log-list">
      <p v-if="recentLogs.length === 0" class="debug-empty">暂无日志</p>
      <article
        v-for="log in recentLogs"
        :key="log.id"
        class="debug-log-row"
        :class="log.level"
      >
        <div class="debug-log-main">
          <time>{{ formatTime(log.timestamp) }}</time>
          <span class="debug-level" :aria-label="log.level">{{ levelIcon(log.level) }}</span>
          <span class="debug-category">{{ log.category }}</span>
          <span class="debug-message">{{ log.message }}</span>
        </div>
        <details v-if="log.detail" class="debug-detail">
          <summary>详情</summary>
          <pre>{{ log.detail }}</pre>
        </details>
      </article>
    </div>
  </section>
</template>

<style scoped>
.debug-panel {
  position: fixed;
  right: 18px;
  bottom: 18px;
  z-index: 20;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  width: min(620px, calc(100vw - 36px));
  height: min(520px, calc(100vh - 36px));
  border: 1px solid #d4cfc4;
  border-radius: 8px;
  background: #fffefa;
  box-shadow: 0 18px 44px rgb(46 42 34 / 18%);
}

.debug-panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px 14px;
  border-bottom: 1px solid #e4ded2;
}

.debug-panel-header h2 {
  margin: 0;
  font-size: 16px;
  letter-spacing: 0;
}

.debug-actions {
  display: inline-flex;
  gap: 8px;
}

.debug-actions button {
  height: 30px;
  padding: 0 10px;
  border: 1px solid #cbc4b7;
  border-radius: 7px;
  background: #f6f2e9;
  color: #2d2c28;
}

.debug-log-list {
  min-height: 0;
  overflow-y: auto;
  padding: 10px 12px;
}

.debug-empty {
  margin: 18px 4px;
  color: #777267;
  font-size: 13px;
}

.debug-log-row {
  padding: 8px 0;
  border-bottom: 1px solid #eee8dc;
  color: #2d2c28;
  font-size: 12px;
}

.debug-log-main {
  display: grid;
  grid-template-columns: 68px 22px 72px minmax(0, 1fr);
  gap: 8px;
  align-items: center;
}

.debug-log-main time {
  color: #777267;
}

.debug-level {
  display: grid;
  place-items: center;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: #e6efe3;
  color: #2f6d3d;
  font-size: 11px;
  font-weight: 800;
}

.debug-log-row.warn .debug-level {
  background: #fff0c2;
  color: #8a5a00;
}

.debug-log-row.error .debug-level {
  background: #fbe0dc;
  color: #b42318;
}

.debug-category {
  overflow: hidden;
  padding: 2px 6px;
  border: 1px solid #ded7cb;
  border-radius: 6px;
  color: #5d584e;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.debug-message {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.debug-detail {
  margin: 6px 0 0 98px;
  color: #5d584e;
}

.debug-detail summary {
  cursor: pointer;
}

.debug-detail pre {
  max-height: 140px;
  margin: 6px 0 0;
  overflow: auto;
  padding: 8px;
  border: 1px solid #e4ded2;
  border-radius: 7px;
  background: #f8f5ef;
  white-space: pre-wrap;
}
</style>
