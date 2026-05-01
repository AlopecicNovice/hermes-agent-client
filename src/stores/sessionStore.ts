import { computed, ref } from "vue";
import { defineStore } from "pinia";
import { invoke } from "@tauri-apps/api/core";
import type { AgentStatus, SessionInfo, SessionSummary } from "@/types/session";

export const useSessionStore = defineStore("sessions", () => {
  const sessions = ref<SessionSummary[]>([]);
  const currentId = ref<string | null>(null);
  const loading = ref(false);
  const error = ref<string | null>(null);
  const agentStatus = ref<AgentStatus>("connecting");

  const currentSession = computed(() =>
    sessions.value.find((session) => session.id === currentId.value) ?? null,
  );

  async function loadSessions() {
    loading.value = true;
    error.value = null;
    try {
      sessions.value = await invoke<SessionSummary[]>("list_sessions");
      if (!currentId.value && sessions.value.length > 0) {
        currentId.value = sessions.value[0].id;
      }
    } catch (err) {
      error.value = String(err);
    } finally {
      loading.value = false;
    }
  }

  async function createSession() {
    loading.value = true;
    error.value = null;
    try {
      const session = await invoke<SessionInfo>("create_session");
      upsertSession(session);
      currentId.value = session.id;
      return session;
    } catch (err) {
      error.value = String(err);
      throw err;
    } finally {
      loading.value = false;
    }
  }

  async function deleteSession(sessionId: string) {
    await invoke("delete_session", { args: { sessionId } });
    sessions.value = sessions.value.filter((session) => session.id !== sessionId);
    if (currentId.value === sessionId) {
      currentId.value = sessions.value[0]?.id ?? null;
    }
  }

  function setCurrent(sessionId: string) {
    currentId.value = sessionId;
  }

  function upsertSession(session: SessionSummary) {
    const index = sessions.value.findIndex((item) => item.id === session.id);
    if (index >= 0) {
      sessions.value[index] = session;
    } else {
      sessions.value.unshift(session);
    }
    sessions.value.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
  }

  function setAgentStatus(status: AgentStatus) {
    agentStatus.value = status;
  }

  return {
    sessions,
    currentId,
    currentSession,
    loading,
    error,
    agentStatus,
    loadSessions,
    createSession,
    deleteSession,
    setCurrent,
    upsertSession,
    setAgentStatus,
  };
});
