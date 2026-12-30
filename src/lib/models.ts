import type { ModelOption } from "../types";

export const MODEL_CATALOG: ModelOption[] = [
  // Built-in local engine (Dory2.0-4B + SmolVLM-500M, both fully in VRAM)
  { id: "dory2.0-4b", label: "Dory2.0-4B · Default", group: "Default", provider: "default", hint: "Built-in engine · SmolVLM-500M vision · adaptive 1-4 loops · FP8 KV · 256k ctx · 16 GB VRAM" },

  // Local servers in OpenAI format
  { id: "default", label: "default", group: "Local", provider: "openai", hint: "http://localhost:8080, whatever model the server loads" },
  { id: "gpt-4o-mini", label: "gpt-4o-mini", group: "Local", provider: "openai", hint: "OpenAI-compatible" },
  { id: "llama3.1", label: "llama3.1", group: "Local", provider: "openai", hint: "Ollama" },
  { id: "qwen2.5", label: "qwen2.5", group: "Local", provider: "openai", hint: "Ollama / LM Studio" },
  { id: "gemma2", label: "gemma2", group: "Local", provider: "openai", hint: "Ollama" },

  // OpenAI
  { id: "gpt-4o", label: "gpt-4o", group: "OpenAI", provider: "openai", hint: "https://api.openai.com/v1" },
  { id: "gpt-4o-mini", label: "gpt-4o-mini", group: "OpenAI", provider: "openai", hint: "https://api.openai.com/v1" },
  { id: "gpt-4.1", label: "gpt-4.1", group: "OpenAI", provider: "openai", hint: "https://api.openai.com/v1" },
  { id: "gpt-4.1-mini", label: "gpt-4.1-mini", group: "OpenAI", provider: "openai", hint: "https://api.openai.com/v1" },
  { id: "o3", label: "o3", group: "OpenAI", provider: "openai", hint: "https://api.openai.com/v1" },
  { id: "o4-mini", label: "o4-mini", group: "OpenAI", provider: "openai", hint: "https://api.openai.com/v1" },

  // Anthropic (messages format)
  { id: "claude-opus-4-1", label: "claude-opus-4-1", group: "Anthropic", provider: "anthropic", hint: "https://api.anthropic.com" },
  { id: "claude-sonnet-4-5", label: "claude-sonnet-4-5", group: "Anthropic", provider: "anthropic", hint: "https://api.anthropic.com" },
  { id: "claude-haiku-4-5", label: "claude-haiku-4-5", group: "Anthropic", provider: "anthropic", hint: "https://api.anthropic.com" },
  { id: "claude-3-5-haiku", label: "claude-3-5-haiku", group: "Anthropic", provider: "anthropic", hint: "https://api.anthropic.com" },
  { id: "claude-3-7-sonnet", label: "claude-3-7-sonnet", group: "Anthropic", provider: "anthropic", hint: "https://api.anthropic.com" },

  // OpenRouter (OpenAI format)
  { id: "anthropic/claude-sonnet-4", label: "anthropic/claude-sonnet-4", group: "OpenRouter", provider: "openai", hint: "https://openrouter.ai/api/v1" },
  { id: "openai/gpt-4o", label: "openai/gpt-4o", group: "OpenRouter", provider: "openai", hint: "https://openrouter.ai/api/v1" },
  { id: "meta-llama/llama-3.3-70b-instruct", label: "meta-llama/llama-3.3-70b-instruct", group: "OpenRouter", provider: "openai", hint: "https://openrouter.ai/api/v1" },
  { id: "qwen/qwen-2.5-72b-instruct", label: "qwen/qwen-2.5-72b-instruct", group: "OpenRouter", provider: "openai", hint: "https://openrouter.ai/api/v1" },

  // Ollama direct
  { id: "llama3.2:latest", label: "llama3.2:latest", group: "Ollama", provider: "openai", hint: "http://localhost:11434/v1" },
  { id: "qwen2.5:14b", label: "qwen2.5:14b", group: "Ollama", provider: "openai", hint: "http://localhost:11434/v1" },
  { id: "llava:latest", label: "llava:latest", group: "Ollama", provider: "openai", hint: "http://localhost:11434/v1" },

  // LM Studio
  { id: "lmstudio-community/qwen2.5-7b-instruct", label: "qwen2.5-7b-instruct", group: "LM Studio", provider: "openai", hint: "http://localhost:1234/v1" },
  { id: "lmstudio-community/llama-3.2-3b-instruct", label: "llama-3.2-3b-instruct", group: "LM Studio", provider: "openai", hint: "http://localhost:1234/v1" },
];

export const MODEL_GROUPS = ["Default", "Local", "OpenAI", "Anthropic", "OpenRouter", "Ollama", "LM Studio"] as const;

/** Find a catalog entry matching the current model id (first match wins). */
export function findModel(id: string): ModelOption | undefined {
  return MODEL_CATALOG.find((m) => m.id === id);
}

/** Preset base URLs for quick-fill chips in settings. */
export const ENDPOINT_PRESETS: { label: string; provider: "openai" | "anthropic"; baseUrl: string }[] = [
  { label: "Local · localhost:8080", provider: "openai", baseUrl: "http://localhost:8080" },
  { label: "OpenAI", provider: "openai", baseUrl: "https://api.openai.com/v1" },
  { label: "Anthropic", provider: "anthropic", baseUrl: "https://api.anthropic.com" },
  { label: "Ollama", provider: "openai", baseUrl: "http://localhost:11434/v1" },
  { label: "LM Studio", provider: "openai", baseUrl: "http://localhost:1234/v1" },
  { label: "OpenRouter", provider: "openai", baseUrl: "https://openrouter.ai/api/v1" },
];
