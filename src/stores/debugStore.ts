import { ref } from "vue";
import { defineStore } from "pinia";
import type { LogEntry } from "@/types/debug";

export const useDebugStore = defineStore("debug", () => {
  const logs = ref<LogEntry[]>([]);
  const MAX_LOGS = 500;

  function addLog(entry: Omit<LogEntry, "id" | "timestamp">) {
    logs.value.unshift({
      ...entry,
      id: crypto.randomUUID(),
      timestamp: new Date().toISOString(),
    });
    if (logs.value.length > MAX_LOGS) {
      logs.value = logs.value.slice(0, MAX_LOGS);
    }
  }

  function exportLogs(): string {
    return JSON.stringify(logs.value, null, 2);
  }

  function clearLogs() {
    logs.value = [];
  }

  return { logs, addLog, exportLogs, clearLogs };
});
