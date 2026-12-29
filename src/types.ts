export interface Attachment {
  id: string;
  name: string;
  kind: "image" | "file" | "text" | string;
  mime: string;
  /** data URL (images / binary files) or plain text for text files */
  data: string;
  size?: number;
}

export interface ToolActivity {
  name: string;
  summary: string;
}

export interface Message {
  id: string;
  role: "user" | "assistant";
  content: string;
  attachments: Attachment[];
  createdAt: number;
  sentAt?: number | null;
  seenAt?: number | null;
  error?: boolean;
  streaming?: boolean;
  activity?: ToolActivity[];
}

export interface PendingConfirm {
  id: string;
  title: string;
  detail: string;
  amount?: string | null;
  recipient?: string | null;
  createdAt: number;
}

export interface Status {
  generating: boolean;
  activity: string | null;
  generatingId: string | null;
}

export interface Settings {
  agentName: string;
  theme: "light" | "dark";
  autostart: boolean;
  provider: "openai" | "anthropic";
  baseUrl: string;
  apiKey: string;
  model: string;
  systemPrompt: string;
  desktopControl: boolean;
  port: number;
}

export interface Info {
  tailscaleIp: string;
  port: number;
  url: string;
  version: string;
  platform: string;
}

export interface StateSnapshot {
  settings: Settings;
  messages: Message[];
  status: Status;
  pendingConfirms: PendingConfirm[];
  info: Info;
  desktop: boolean;
  appVersion: string;
}

export type AppEvent =
  | { kind: "message_added"; payload: Message }
  | { kind: "message_updated"; payload: Message }
  | { kind: "message_delta"; payload: { id: string; delta: string } }
  | { kind: "messages_cleared"; payload: Record<string, never> }
  | { kind: "status"; payload: Status }
  | { kind: "settings"; payload: Settings }
  | { kind: "info"; payload: Info }
  | { kind: "confirm_request"; payload: PendingConfirm }
  | { kind: "confirm_resolved"; payload: { id: string; approved: boolean } }
  | { kind: "panel"; payload: { open: boolean } };

export interface ModelOption {
  id: string;
  label: string;
  group: "Local" | "OpenAI" | "Anthropic" | "OpenRouter" | "Ollama" | "LM Studio" | "Custom";
  provider?: "openai" | "anthropic";
  hint?: string;
}
