import type { AppEvent, Attachment, Settings, StateSnapshot } from "./types";

function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const mod = await import("@tauri-apps/api/core");
  return mod.invoke<T>(cmd, args);
}

/** Events arrive through a WebSocket to the local server: works identically in the
 *  desktop webview (where the page origin is not the server) and in phone browsers. */
async function listen(handler: (ev: AppEvent) => void): Promise<() => void> {
  const host = isTauri() ? "127.0.0.1:7452" : location.host;
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  const ws = new WebSocket(`${proto}//${host}/api/ws`);
  ws.onmessage = (m) => {
    try {
      handler(JSON.parse(m.data));
    } catch {
      /* ignore malformed frame */
    }
  };
  ws.onclose = () => {
    // Reconnect after a short pause (the server may have restarted on a port change).
    setTimeout(() => {
      listen(handler).then((u) => {
        cleanup = u;
      });
    }, 1500);
  };
  let cleanup = () => {
    try {
      ws.close();
    } catch {
      /* noop */
    }
  };
  return () => {
    const u = cleanup;
    cleanup = () => {};
    u();
  };
}

async function windowListen<T>(name: string, handler: (payload: T) => void): Promise<() => void> {
  const mod = await import("@tauri-apps/api/event");
  return mod.listen<T>(name, (e) => handler(e.payload));
}

export const api = {
  isTauri,

  async getState(): Promise<StateSnapshot> {
    if (isTauri()) {
      return invoke<StateSnapshot>("get_state");
    }
    const r = await fetch("/api/state", { cache: "no-store" });
    return r.json();
  },

  async subscribe(handler: (ev: AppEvent) => void): Promise<() => void> {
    return listen(handler);
  },

  async send(text: string, attachments: Attachment[]): Promise<{ ok: boolean; id?: string; error?: string }> {
    return postJson("/api/messages", { text, attachments });
  },

  async cancel(): Promise<void> {
    await postJson("/api/cancel", {});
  },

  async clear(): Promise<{ ok: boolean; error?: string }> {
    return deleteJson("/api/messages");
  },

  async updateSettings(patch: Partial<Settings>): Promise<Settings> {
    return postJson("/api/settings", patch);
  },

  async rename(name: string): Promise<Settings> {
    return postJson("/api/rename", { name });
  },

  async confirm(id: string, approve: boolean): Promise<void> {
    await postJson(`/api/confirm/${encodeURIComponent(id)}`, { approve });
  },

  async setAutostart(enabled: boolean): Promise<{ ok: boolean; error?: string }> {
    if (isTauri()) {
      return invoke("set_autostart", { enabled });
    }
    const r = await postJson<{ ok?: boolean; error?: string }>("/api/settings", { autostart: enabled });
    return { ok: r.ok !== false, error: r.error };
  },

  async engineDownload(): Promise<{ ok: boolean; error?: string }> {
    return postJson("/api/engine/download", {});
  },

  async engineCancel(): Promise<{ ok: boolean }> {
    return postJson("/api/engine/cancel", {});
  },

  async engineLoad(): Promise<{ ok: boolean; error?: string; loading?: boolean }> {
    return postJson("/api/engine/load", {});
  },

  async engineUnload(): Promise<{ ok: boolean; error?: string }> {
    return postJson("/api/engine/unload", {});
  },

  async hidePanel(): Promise<void> {
    if (isTauri()) await invoke("hide_panel_cmd");
  },

  async quit(): Promise<void> {
    if (isTauri()) await invoke("quit_app");
  },

  async onPanelOpen(handler: () => void): Promise<() => void> {
    if (!isTauri()) return () => {};
    return windowListen<null>("panel:open", handler);
  },

  async onPanelClose(handler: () => void): Promise<() => void> {
    if (!isTauri()) return () => {};
    return windowListen<null>("panel:close", handler);
  },
};

/** Base URL for REST calls. Inside Tauri the webview origin is not the server, so point at localhost. */
function baseUrl(): string {
  if (isTauri()) return "http://127.0.0.1:7452";
  return "";
}

async function postJson<T = unknown>(path: string, body: unknown): Promise<T> {
  const r = await fetch(baseUrl() + path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  return r.json();
}

async function deleteJson<T = unknown>(path: string): Promise<T> {
  const r = await fetch(baseUrl() + path, { method: "DELETE" });
  return r.json();
}
