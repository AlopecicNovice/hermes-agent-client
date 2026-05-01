export type LogLevel = "info" | "warn" | "error";
export type LogCategory = "acp" | "invoke" | "event" | "lifecycle";

export interface LogEntry {
  id: string;
  timestamp: string;
  level: LogLevel;
  category: LogCategory;
  message: string;
  detail?: string;
}
