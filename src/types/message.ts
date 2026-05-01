export type MessageRole = "user" | "assistant";
export type MessageStatus = "done" | "streaming" | "error";

export interface Message {
  id: string;
  sessionId: string;
  role: MessageRole;
  content: string;
  status: MessageStatus;
  tokens?: number | null;
  error?: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface MessageEventPayload {
  sessionId: string;
  messageId: string;
  text: string;
}

export interface ReplyDonePayload {
  sessionId: string;
  messageId: string;
  tokens?: number | null;
}

export interface ErrorPayload {
  sessionId: string;
  messageId: string;
  message: string;
}
