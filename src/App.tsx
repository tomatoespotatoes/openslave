import { useCallback, useEffect, useRef, useState } from "react";
import { Settings as SettingsIcon, X } from "lucide-react";
import { api } from "./api";
import type { AppEvent, Attachment, EngineStatus, Info, Message, PendingConfirm, Settings, StateSnapshot, Status } from "./types";
import { Mascot } from "./components/Mascot";
import { ChatHistory } from "./components/ChatHistory";
import { Composer } from "./components/Composer";
import { SettingsPanel } from "./components/SettingsPanel";

const DEFAULT_SETTINGS: Settings = {
  agentName: "KitKat",
  theme: "light",
  autostart: true,
  provider: "default",
  baseUrl: "http://localhost:8080",
  apiKey: "",
  model: "dory2.0-4b",
  systemPrompt: "",
  desktopControl: true,
  port: 7452,
};
const DEFAULT_INFO: Info = { tailscaleIp: "100.64.0.1", port: 7452, url: "http://100.64.0.1:7452", version: "1.1.0", platform: "windows" };

type PanelState = "open" | "closing" | "closed";

export default function App() {
  const tauri = api.isTauri();
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [messages, setMessages] = useState<Message[]>([]);
  const [status, setStatus] = useState<Status>({ generating: false, activity: null, generatingId: null });
  const [pending, setPending] = useState<PendingConfirm[]>([]);
  const [info, setInfo] = useState<Info>(DEFAULT_INFO);
  const [engine, setEngine] = useState<EngineStatus | null>(null);
  const [desktop, setDesktop] = useState(tauri);
  const [panel, setPanel] = useState<PanelState>(tauri ? "closed" : "open");
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [gearAnchor, setGearAnchor] = useState({ x: 380, y: 60 });
  const [now, setNow] = useState(() => Date.now());
  const [toast, setToast] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  const closeTimer = useRef<number | null>(null);
  const toastTimer = useRef<number | null>(null);

  // Refs mirror state so the event handler always sees the latest values.
  const pendingRef = useRef<PendingConfirm[]>([]);
  const messagesRef = useRef<Message[]>([]);
  useEffect(() => {
    pendingRef.current = pending;
  }, [pending]);
  useEffect(() => {
    messagesRef.current = messages;
  }, [messages]);

  const applySnapshot = useCallback((snap: StateSnapshot) => {
    setSettings(snap.settings);
    // Anything that arrives by event before the snapshot lands must survive it.
    setMessages((ms) => {
      const ids = new Set(snap.messages.map((m) => m.id));
      const extra = ms.filter((m) => !ids.has(m.id) && !m.id.startsWith("local-"));
      return [...snap.messages, ...extra];
    });
    setStatus(snap.status);
    setPending((p) => {
      const ids = new Set(snap.pendingConfirms.map((c) => c.id));
      return [...snap.pendingConfirms, ...p.filter((c) => !ids.has(c.id))];
    });
    setInfo(snap.info);
    if (snap.engine) setEngine(snap.engine);
    setDesktop(snap.desktop || api.isTauri());
  }, []);

  // Initial load + live events
  useEffect(() => {
    let unsub: (() => void) | undefined;
    let alive = true;
    api
      .getState()
      .then((snap) => {
        if (!alive) return;
        applySnapshot(snap);
        setReady(true);
      })
      .catch(() => {
        if (alive) setReady(true);
      });
    api.subscribe(handleEvent).then((u) => {
      if (alive) unsub = u;
      else u();
    });
    return () => {
      alive = false;
      unsub?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function handleEvent(ev: AppEvent) {
    switch (ev.kind) {
      case "message_added":
        setMessages((ms) => {
          if (ms.some((m) => m.id === ev.payload.id)) return ms;
          // Replace the optimistic (local-…) user echo so the row animates only once.
          const localIdx = ev.payload.role === "user" ? ms.findIndex((m) => m.id.startsWith("local-")) : -1;
          if (localIdx >= 0) {
            const next = [...ms];
            next[localIdx] = ev.payload;
            return next;
          }
          return [...ms, ev.payload];
        });
        break;
      case "message_updated":
        setMessages((ms) => ms.map((m) => (m.id === ev.payload.id ? ev.payload : m)));
        break;
      case "message_delta":
        setMessages((ms) =>
          ms.map((m) => (m.id === ev.payload.id ? { ...m, content: m.content + ev.payload.delta } : m)),
        );
        break;
      case "messages_cleared":
        setMessages([]);
        break;
      case "status":
        setStatus(ev.payload);
        break;
      case "settings":
        setSettings(ev.payload);
        break;
      case "info":
        setInfo(ev.payload);
        break;
      case "engine":
        setEngine(ev.payload);
        break;
      case "confirm_request":
        setPending((p) => (p.some((c) => c.id === ev.payload.id) ? p : [...p, ev.payload]));
        break;
      case "confirm_resolved":
        setPending((p) => p.filter((c) => c.id !== ev.payload.id));
        break;
      case "panel":
        if (ev.payload.open) openPanel();
        else closePanel();
        break;
    }
  }

  // Tauri tray events (panel open/close from the Rust side)
  useEffect(() => {
    if (!tauri) return;
    let un1: (() => void) | undefined;
    let un2: (() => void) | undefined;
    api.onPanelOpen(() => openPanel()).then((u) => (un1 = u));
    api.onPanelClose(() => closePanel()).then((u) => (un2 = u));
    return () => {
      un1?.();
      un2?.();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tauri]);

  function openPanel() {
    if (closeTimer.current) window.clearTimeout(closeTimer.current);
    setPanel("open");
  }

  function closePanel() {
    if (settingsOpen) {
      setSettingsOpen(false);
      return;
    }
    setPanel("closing");
    if (closeTimer.current) window.clearTimeout(closeTimer.current);
    closeTimer.current = window.setTimeout(() => {
      setPanel("closed");
      if (tauri) void api.hidePanel();
    }, 380);
  }

  // Theme: applied as a data attribute; the snap class kills transitions for the flip.
  useEffect(() => {
    const root = document.documentElement;
    root.classList.add("snap");
    root.dataset.theme = settings.theme === "dark" ? "dark" : "light";
    try {
      localStorage.setItem("openslave-theme", settings.theme === "dark" ? "dark" : "light");
    } catch {
      /* ignore */
    }
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) meta.setAttribute("content", settings.theme === "dark" ? "#0b0b0c" : "#ffffff");
    // Remove the snap guard after a couple of frames so other motions stay enabled.
    const id = window.setTimeout(() => root.classList.remove("snap"), 60);
    return () => window.clearTimeout(id);
  }, [settings.theme]);

  // Tick for relative times
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), 15_000);
    return () => window.clearInterval(t);
  }, []);

  // Global shortcuts
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !settingsOpen && tauri) closePanel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settingsOpen, tauri]);

  const showToast = (text: string) => {
    setToast(text);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 2600);
  };

  const send = async (text: string, attachments: Attachment[]) => {
    // Optimistic: the server echoes the same message through events. Keep the
    // local copy until the echo arrives so the "pop" animation only plays once.
    const tempId = `local-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    const optimistic: Message = {
      id: tempId,
      role: "user",
      content: text,
      attachments,
      createdAt: Date.now(),
      sentAt: Date.now(),
      seenAt: null,
    };
    setMessages((ms) => [...ms, optimistic]);
    const res: { ok: boolean; id?: string; error?: string } = await api
      .send(text, attachments)
      .catch((e) => ({ ok: false, error: String(e) }));
    if (!res.ok) {
      setMessages((ms) => ms.filter((m) => m.id !== tempId));
      showToast(res.error || "Message not sent");
    } else if (res.id) {
      // The event may already have swapped the local row for the server's; otherwise align it now.
      setMessages((ms) => {
        if (ms.some((m) => m.id === res.id)) return ms;
        return ms.map((m) => (m.id === tempId ? { ...m, id: res.id! } : m));
      });
    }
  };

  const cancel = async () => {
    await api.cancel().catch(() => {});
  };

  const isRemote = !desktop && !tauri;
  const remoteWarn = () => showToast("Settings can only be changed on the desktop.");

  const updateSettings = async (patch: Partial<Settings>) => {
    if (isRemote) return remoteWarn();
    setSettings((s) => ({ ...s, ...patch }));
    const saved = await api.updateSettings(patch).catch(() => null);
    if (saved) setSettings(saved);
  };

  const toggleAutostart = async (enabled: boolean) => {
    if (isRemote) return remoteWarn();
    setSettings((s) => ({ ...s, autostart: enabled }));
    const res = await api.setAutostart(enabled).catch((e) => ({ ok: false, error: String(e) }));
    if (!res.ok) {
      setSettings((s) => ({ ...s, autostart: !enabled }));
      showToast(res.error || "Could not change startup setting");
    }
  };

  const rename = async (name: string) => {
    if (isRemote) return remoteWarn();
    const saved = await api.rename(name).catch(() => null);
    if (saved) setSettings(saved);
  };

  const confirm = async (id: string, approve: boolean) => {
    setPending((p) => p.filter((c) => c.id !== id));
    await api.confirm(id, approve).catch(() => {});
  };

  const clearHistory = async () => {
    if (isRemote) return remoteWarn();
    const res = await api.clear().catch((e) => ({ ok: false, error: String(e) }));
    if (!res.ok) showToast(res.error || "Could not clear history");
  };

  const engineAction = async (fn: () => Promise<{ ok: boolean; error?: string }>) => {
    if (isRemote) return remoteWarn();
    const res = await fn().catch((e) => ({ ok: false, error: String(e) }));
    if (!res.ok && res.error) showToast(res.error);
  };

  const openSettings = (e: React.MouseEvent<HTMLButtonElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    setGearAnchor({ x: r.left + r.width / 2, y: r.top + r.height / 2 });
    setSettingsOpen(true);
  };

  const panelClass = panel === "closed" ? "is-closed" : panel === "closing" ? "is-closing" : "is-open";

  return (
    <div className={`app ${tauri ? "is-tauri" : "is-web"} ${desktop ? "is-desktop" : "is-mobile"}`} data-ready={ready}>
      <div className={`backdrop ${panelClass}`} onClick={() => panel === "open" && closePanel()} aria-hidden="true" />
      <section
        className={`panel ${panelClass}`}
        role="dialog"
        aria-label="OpenSlave chat"
        aria-hidden={panel === "closed"}
      >
        <div className="panel-inner">
          <header className="topbar">
            <button
              type="button"
              className="icon-btn topbar-close"
              onClick={() => {
                if (tauri) void api.hidePanel();
                else closePanel();
              }}
              aria-label="Close panel"
              title="Close"
            >
              <X size={18} />
            </button>
            <div className="topbar-spacer" />
            <button
              type="button"
              className={`icon-btn gear ${settingsOpen ? "is-active" : ""}`}
              onClick={openSettings}
              aria-label="Settings"
              aria-haspopup="dialog"
              aria-expanded={settingsOpen}
              title="Settings"
            >
              <SettingsIcon size={19} />
            </button>
          </header>

          <div className="hero">
            <Mascot name={settings.agentName} thinking={status.generating} />
            <EditableName
              name={settings.agentName}
              onCommit={(v) => {
                if (v !== settings.agentName) void rename(v);
              }}
              editable={!isRemote}
            />
            <div className={`status-line ${status.generating ? "is-live" : ""}`} aria-live="polite">
              {status.generating ? (
                <>
                  <span className="status-dot" />
                  {status.activity || "Thinking"}…
                </>
              ) : (
                "Online"
              )}
            </div>
          </div>

          <ChatHistory
            messages={messages}
            generating={status.generating}
            pendingConfirms={pending}
            now={now}
            agentName={settings.agentName}
            onConfirm={(id, ok) => void confirm(id, ok)}
            onRetry={(text) => void send(text, [])}
          />

          <Composer generating={status.generating} onSend={(t, a) => void send(t, a)} onCancel={() => void cancel()} />
        </div>
      </section>

      {settingsOpen && (
        <SettingsPanel
          anchor={gearAnchor}
          settings={settings}
          info={info}
          engine={engine}
          desktop={desktop}
          onClose={() => setSettingsOpen(false)}
          onUpdate={(p) => void updateSettings(p)}
          onAutostart={(v) => void toggleAutostart(v)}
          onRename={(v) => void rename(v)}
          onClear={() => void clearHistory()}
          onEngineDownload={() => void engineAction(() => api.engineDownload())}
          onEngineCancel={() => void engineAction(() => api.engineCancel())}
          onEngineLoad={() => void engineAction(() => api.engineLoad())}
          onEngineUnload={() => void engineAction(() => api.engineUnload())}
        />
      )}

      {toast && (
        <div className="toast" role="status">
          {toast}
        </div>
      )}
    </div>
  );
}

/** Click-to-edit agent name. Underline appears on hover / while editing. */
function EditableName({ name, onCommit, editable }: { name: string; onCommit: (v: string) => void; editable: boolean }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(name);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!editing) setDraft(name);
  }, [name, editing]);

  useEffect(() => {
    if (editing) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [editing]);

  const commit = () => {
    setEditing(false);
    const v = draft.trim();
    if (v && v !== name) onCommit(v);
    else setDraft(name);
  };

  if (!editable) {
    return <span className="agent-name is-static">{name}</span>;
  }

  if (editing) {
    return (
      <input
        ref={inputRef}
        className="agent-name is-editing"
        value={draft}
        maxLength={32}
        aria-label="Agent name"
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
          if (e.key === "Escape") {
            setDraft(name);
            setEditing(false);
          }
        }}
        style={{ width: `${Math.max(4, draft.length + 1)}ch` }}
      />
    );
  }

  return (
    <button type="button" className="agent-name" onClick={() => setEditing(true)} title="Click to rename" aria-label={`Agent name ${name}. Click to edit.`}>
      {name}
    </button>
  );
}
