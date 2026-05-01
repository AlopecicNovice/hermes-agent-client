export interface SessionInfo {
  id: string;
  title: string;
  wslSessionId: string;
  createdAt: string;
  updatedAt: string;
}

export type SessionSummary = SessionInfo;

export type AgentStatus = "online" | "offline" | "connecting";
