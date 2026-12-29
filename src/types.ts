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

export type Provider = "default" | "openai" | "anthropic";

export interface Settings {
  agentName: string;
  theme: "light" | "dark";
  autostart: boolean;
  provider: Provider;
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

export interface GpuInfo {
  name: string;
  vendor: string;
  vendorId: number;
  deviceId: number;
  /** MiB */
  vramMb: number;
  discrete: boolean;
  backend: string;
  /** true on the RX 9070 XT tuned-kernel path */
  tuned: boolean;
  device: string;
  arch: string;
}

export interface EngineStatus {
  state: "unavailable" | "download" | "downloading" | "loading" | "ready" | "error" | string;
  detail: string;
  gpu: GpuInfo | null;
  ramMb: number;
  requiredVramMb: number;
  modelDir: string;
  downloadedBytes: number;
  totalBytes: number;
  loops: number;
  ctx: number;
  loaded: boolean;
  error: string | null;
  chatTps: number | null;
  downloaded: boolean;
  missing: string[];
}

export interface StateSnapshot {
  settings: Settings;
  messages: Message[];
  status: Status;
  pendingConfirms: PendingConfirm[];
  info: Info;
  desktop: boolean;
  appVersion: string;
  engine: EngineStatus;
}

export type AppEvent =
  | { kind: "message_added"; payload: Message }
  | { kind: "message_updated"; payload: Message }
  | { kind: "message_delta"; payload: { id: string; delta: string } }
  | { kind: "messages_cleared"; payload: Record<string, never> }
  | { kind: "status"; payload: Status }
  | { kind: "settings"; payload: Settings }
  | { kind: "info"; payload: Info }
  | { kind: "engine"; payload: EngineStatus }
  | { kind: "confirm_request"; payload: PendingConfirm }
  | { kind: "confirm_resolved"; payload: { id: string; approved: boolean } }
  | { kind: "panel"; payload: { open: boolean } };

export interface ModelOption {
  id: string;
  label: string;
  group: "Default" | "Local" | "OpenAI" | "Anthropic" | "OpenRouter" | "Ollama" | "LM Studio" | "Custom";
  provider?: Provider;
  hint?: string;
}
