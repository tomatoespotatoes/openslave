import { useEffect, useMemo, useRef, useState } from "react";
import QRCode from "qrcode";
import {
  Check,
  ChevronDown,
  Copy,
  KeyRound,
  Moon,
  Power,
  Search,
  Server,
  Smartphone,
  Sparkles,
  Sun,
  Terminal,
  Trash2,
  Type,
  X,
} from "lucide-react";
import type { Info, Settings } from "../types";
import { ENDPOINT_PRESETS, MODEL_CATALOG, MODEL_GROUPS, findModel } from "../lib/models";

interface SettingsPanelProps {
  settings: Settings;
  info: Info;
  desktop: boolean;
  onClose: () => void;
  onUpdate: (patch: Partial<Settings>) => void;
  onAutostart: (enabled: boolean) => void;
  onRename: (name: string) => void;
  onClear: () => void;
}

interface Anchor {
  x: number;
  y: number;
}

interface Props extends SettingsPanelProps {
  anchor: Anchor;
}

function highlight(text: string, query: string) {
  if (!query.trim()) return text;
  const q = query.trim().toLowerCase();
  const idx = text.toLowerCase().indexOf(q);
  if (idx < 0) return text;
  return (
    <>
      {text.slice(0, idx)}
      <mark>{text.slice(idx, idx + q.length)}</mark>
      {text.slice(idx + q.length)}
    </>
  );
}

/** Custom combobox: pick a catalog model, type anything, switch provider. */
function ModelCombobox({
  value,
  provider,
  onPick,
  query,
}: {
  value: string;
  provider: Settings["provider"];
  onPick: (id: string, provider?: Settings["provider"]) => void;
  query: string;
}) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const rootRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);

  useEffect(() => {
    const onDoc = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onDoc);
    return () => document.removeEventListener("mousedown", onDoc);
  }, []);

  // Escape closes the list first, before the panel's own Escape handler runs.
  useEffect(() => {
    const onKeyCapture = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !open) return;
      e.stopPropagation();
      setOpen(false);
      setQ("");
    };
    window.addEventListener("keydown", onKeyCapture, true);
    return () => window.removeEventListener("keydown", onKeyCapture, true);
  }, [open]);

  const filtered = useMemo(() => {
    const needle = q.trim().toLowerCase();
    return MODEL_CATALOG.filter(
      (m) => !needle || m.id.toLowerCase().includes(needle) || m.label.toLowerCase().includes(needle) || m.group.toLowerCase().includes(needle),
    );
  }, [q]);

  const grouped = useMemo(() => {
    const map = new Map<string, typeof MODEL_CATALOG>();
    for (const m of filtered) {
      const arr = map.get(m.group) ?? [];
      arr.push(m);
      map.set(m.group, arr);
    }
    return MODEL_GROUPS.filter((g) => map.has(g)).map((g) => ({ group: g, items: map.get(g)! }));
  }, [filtered]);

  const flat = grouped.flatMap((g) => g.items);
  const customValue = q.trim();
  const showCustom = customValue.length > 0 && !flat.some((m) => m.id === customValue);
  const totalRows = flat.length + (showCustom ? 1 : 0);

  const choose = (id: string, prov?: Settings["provider"]) => {
    onPick(id, prov);
    setOpen(false);
    setQ("");
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (!open) setOpen(true);
      setActive((a) => Math.min(totalRows - 1, a + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (!open) return;
      if (active < flat.length) choose(flat[active].id, flat[active].provider);
      else if (showCustom) choose(customValue, provider);
    } else if (e.key === "Escape") {
      e.stopPropagation();
      setOpen(false);
      setQ("");
    }
  };

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-idx="${active}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const current = findModel(value);
  const hi = (text: string) => highlight(text, q);

  let row = 0;
  return (
    <>
    <div className="combo" ref={rootRef}>
      <div className="combo-input-wrap">
        <input
          className="field combo-input"
          role="combobox"
          aria-expanded={open}
          aria-controls="model-listbox"
          aria-autocomplete="list"
          placeholder={value}
          value={q}
          onFocus={() => setOpen(true)}
          onChange={(e) => {
            setQ(e.target.value);
            setOpen(true);
            setActive(0);
          }}
          onKeyDown={onKeyDown}
        />
        <span className="combo-current" aria-hidden={open}>
          {open ? "" : value}
        </span>
        <ChevronDown size={16} className={`combo-chev ${open ? "is-open" : ""}`} />
      </div>
      <div className="combo-meta">
        <span className={`prov-badge prov-${provider}`}>{provider === "anthropic" ? "Anthropic format" : "OpenAI format"}</span>
        <span className="combo-hint">
          {current?.hint ?? (provider === "anthropic" ? "messages API" : "chat completions API")}
        </span>
      </div>
      <input type="hidden" value={query} readOnly />
    </div>
    {open && (
      <div className="combo-list" role="listbox" id="model-listbox" ref={listRef}>
        {grouped.map(({ group, items }) => (
          <div key={group} className="combo-group">
            <div className="combo-group-label">{group}</div>
            {items.map((m) => {
              const idx = row++;
              return (
                <button
                  type="button"
                  role="option"
                  aria-selected={m.id === value && m.provider === provider}
                  data-idx={idx}
                  key={`${group}-${m.id}`}
                  className={`combo-opt ${idx === active ? "is-active" : ""}`}
                  onMouseEnter={() => setActive(idx)}
                  onClick={() => choose(m.id, m.provider)}
                >
                  <span className="combo-opt-label">{hi(m.label)}</span>
                  {m.hint && <span className="combo-opt-hint">{hi(m.hint)}</span>}
                  {m.id === value && m.provider === provider && <Check size={14} />}
                </button>
              );
            })}
          </div>
        ))}
        {showCustom && (
          <button
            type="button"
            role="option"
            aria-selected={false}
            data-idx={row}
            className={`combo-opt combo-custom ${row === active ? "is-active" : ""}`}
            onMouseEnter={() => setActive(row)}
            onClick={() => choose(customValue, provider)}
          >
            <span className="combo-opt-label">Use “{customValue}”</span>
            <span className="combo-opt-hint">custom model id · {provider === "anthropic" ? "Anthropic format" : "OpenAI format"}</span>
          </button>
        )}
        {!grouped.length && !showCustom && <div className="combo-empty">No models match “{q}”.</div>}
      </div>
    )}
    </>
  );
}

export function SettingsPanel({
  settings,
  info,
  desktop,
  anchor,
  onClose,
  onUpdate,
  onAutostart,
  onRename,
  onClear,
}: Props) {
  const [query, setQuery] = useState("");
  const [qr, setQr] = useState<string>("");
  const [qrError, setQrError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [nameDraft, setNameDraft] = useState(settings.agentName);
  const [keyDraft, setKeyDraft] = useState(settings.apiKey);
  const [urlDraft, setUrlDraft] = useState(settings.baseUrl);
  const [promptDraft, setPromptDraft] = useState(settings.systemPrompt);
  const [confirmClear, setConfirmClear] = useState(false);
  const [showKey, setShowKey] = useState(false);
  const panelRef = useRef<HTMLDivElement>(null);

  // Geometry: the panel grows out of the gear press point.
  const vw = typeof window !== "undefined" ? window.innerWidth : 430;
  const vh = typeof window !== "undefined" ? window.innerHeight : 760;
  const W = Math.min(392, vw - 20);
  const H = Math.min(660, vh - 20);
  const left = Math.min(Math.max(anchor.x - W * 0.5, 10), vw - W - 10);
  const top = Math.min(Math.max(anchor.y - 14, 10), vh - H - 10);

  const url = `http://${info.tailscaleIp}:${info.port}`;

  useEffect(() => {
    setNameDraft(settings.agentName);
    setKeyDraft(settings.apiKey);
    setUrlDraft(settings.baseUrl);
    setPromptDraft(settings.systemPrompt);
  }, [settings.agentName, settings.apiKey, settings.baseUrl, settings.systemPrompt]);

  useEffect(() => {
    QRCode.toDataURL(url, { width: 148, margin: 1, errorCorrectionLevel: "M", color: { dark: "#000000", light: "#ffffff" } })
      .then(setQr)
      .catch((e) => setQrError(String(e)));
  }, [url]);

  // Escape closes (but lets an open model list swallow the first Escape, which
  // the combobox handles in its own capture-phase listener).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (document.querySelector(".combo-list")) return;
      onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const q = query.trim().toLowerCase();
  const match = (...texts: string[]) => !q || texts.some((t) => t.toLowerCase().includes(q));

  const showModel = match("model", "ai model", "provider", "openai", "anthropic", "base url", "endpoint", "api key", "combobox");
  const showTheme = match("theme", "dark", "light", "appearance", "mode");
  const showStartup = match("startup", "autostart", "auto start", "launch", "boot", "desktop start");
  const showName = match("name", "agent name", "kitkat", "identity");
  const showTools = match("desktop control", "tools", "computer", "control", "skydive", "payment", "permission");
  const showPrompt = match("system prompt", "instructions", "personality");
  const showServer = match("server", "port", "7452", "tailscale", "qr", "phone", "mobile", "remote");
  const showData = match("clear", "history", "data", "reset", "delete");
  const nothing = q && !(showModel || showTheme || showStartup || showName || showTools || showPrompt || showServer || showData);

  const copyUrl = async () => {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    } catch {
      /* clipboard blocked */
    }
  };

  const commitName = () => {
    if (nameDraft.trim() && nameDraft.trim() !== settings.agentName) onRename(nameDraft.trim());
    else setNameDraft(settings.agentName);
  };
  const commitKey = () => {
    if (keyDraft !== settings.apiKey) onUpdate({ apiKey: keyDraft });
  };
  const commitUrl = () => {
    const v = urlDraft.trim();
    if (v && v !== settings.baseUrl) onUpdate({ baseUrl: v });
  };
  const commitPrompt = () => {
    if (promptDraft !== settings.systemPrompt) onUpdate({ systemPrompt: promptDraft });
  };

  const originX = anchor.x - left;
  const originY = anchor.y - top;
  const panelScale = Math.max(0.32, Math.min(0.75, 64 / Math.max(W, H)));

  return (
    <div className="settings-layer" role="presentation" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        ref={panelRef}
        className="settings"
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        style={
          {
            left,
            top,
            width: W,
            height: H,
            "--ox": `${originX}px`,
            "--oy": `${originY}px`,
            "--ps": panelScale,
          } as React.CSSProperties
        }
      >
        <div className="settings-head">
          <div className="settings-title">
            <h2>Settings</h2>
            <span className="settings-sub">OpenSlave {info.version}</span>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close settings">
            <X size={18} />
          </button>
        </div>

        {!desktop && (
          <div className="remote-note" role="status">
            <Smartphone size={14} /> Viewing from your phone — settings can only be changed on the desktop.
          </div>
        )}

        <div className="search-wrap">
          <Search size={16} className="search-ico" />
          <input
            className="search-input"
            placeholder="Search settings…"
            value={query}
            autoFocus
            onChange={(e) => setQuery(e.target.value)}
            aria-label="Search settings"
          />
          {query && (
            <button type="button" className="search-clear" onClick={() => setQuery("")} aria-label="Clear search">
              <X size={13} />
            </button>
          )}
        </div>

        <div className="settings-body">
          {/* --- QR / phone --- */}
          {showServer && (
            <section className="set-section stagger" style={{ "--i": 0 } as React.CSSProperties}>
              <div className="qr-card">
                <div className="qr-box">
                  {qr ? <img src={qr} alt={`QR code for ${url}`} width={112} height={112} /> : <span className="qr-load">{qrError ?? "…"}</span>}
                </div>
                <div className="qr-text">
                  <div className="qr-kicker">
                    <Smartphone size={13} /> Open on your phone
                  </div>
                  <div className="qr-url">
                    {info.tailscaleIp}
                    <span>:{info.port}</span>
                  </div>
                  <p className="qr-help">Scan to open this exact card on your phone over Tailscale. It connects to your Tailscale IP, not the web.</p>
                  <div className="qr-actions">
                    <button type="button" className="mini-btn" onClick={() => void copyUrl()}>
                      {copied ? <Check size={13} /> : <Copy size={13} />} {copied ? "Copied" : "Copy link"}
                    </button>
                    <span className="qr-proto">{settings.provider === "anthropic" ? "Anthropic" : "OpenAI"} format</span>
                  </div>
                </div>
              </div>
            </section>
          )}

          {/* --- Model --- */}
          {showModel && (
            <section className="set-section stagger" style={{ "--i": 1 } as React.CSSProperties}>
              <div className="set-label">
                <Sparkles size={14} /> AI model
              </div>
              <div className="combo-anchor">
                <ModelCombobox
                  value={settings.model}
                  provider={settings.provider}
                  query={query}
                  onPick={(id, prov) => onUpdate(prov && prov !== settings.provider ? { model: id, provider: prov } : { model: id })}
                />
              </div>
              <div className="set-sub">Format</div>
              <div className="seg" role="radiogroup" aria-label="Model API format">
                <button
                  type="button"
                  role="radio"
                  aria-checked={settings.provider === "openai"}
                  className={`seg-btn ${settings.provider === "openai" ? "is-on" : ""}`}
                  onClick={() => onUpdate({ provider: "openai" })}
                >
                  OpenAI
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={settings.provider === "anthropic"}
                  className={`seg-btn ${settings.provider === "anthropic" ? "is-on" : ""}`}
                  onClick={() => onUpdate({ provider: "anthropic" })}
                >
                  Anthropic
                </button>
              </div>
              <label className="set-field">
                <span>
                  <Server size={13} /> Base URL
                </span>
                <input
                  className="field"
                  value={urlDraft}
                  onChange={(e) => setUrlDraft(e.target.value)}
                  onBlur={commitUrl}
                  onKeyDown={(e) => e.key === "Enter" && commitUrl()}
                  placeholder="http://localhost:8080"
                  spellCheck={false}
                />
              </label>
              <div className="preset-row">
                {ENDPOINT_PRESETS.map((p) => (
                  <button
                    type="button"
                    key={p.label}
                    className={`preset ${settings.baseUrl === p.baseUrl && settings.provider === p.provider ? "is-on" : ""}`}
                    onClick={() => {
                      setUrlDraft(p.baseUrl);
                      onUpdate({ baseUrl: p.baseUrl, provider: p.provider });
                    }}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
              <label className="set-field">
                <span>
                  <KeyRound size={13} /> API key <em>optional for local servers</em>
                </span>
                <div className="key-row">
                  <input
                    className="field"
                    type={showKey ? "text" : "password"}
                    value={keyDraft}
                    onChange={(e) => setKeyDraft(e.target.value)}
                    onBlur={commitKey}
                    onKeyDown={(e) => e.key === "Enter" && commitKey()}
                    placeholder="sk-…"
                    spellCheck={false}
                    autoComplete="off"
                  />
                  <button type="button" className="mini-btn" onClick={() => setShowKey((v) => !v)}>
                    {showKey ? "Hide" : "Show"}
                  </button>
                </div>
              </label>
            </section>
          )}

          {/* --- Theme --- */}
          {showTheme && (
            <section className="set-section stagger" style={{ "--i": 2 } as React.CSSProperties}>
              <div className="set-row">
                <div>
                  <div className="set-label">
                    {settings.theme === "dark" ? <Moon size={14} /> : <Sun size={14} />} Theme
                  </div>
                  <div className="set-help">Light by default. Dark flips every color and snaps — no fade.</div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.theme === "dark"}
                  aria-label="Dark mode"
                  className={`snap-toggle ${settings.theme === "dark" ? "is-dark" : ""}`}
                  onClick={() => onUpdate({ theme: settings.theme === "dark" ? "light" : "dark" })}
                >
                  <span className="snap-knob">{settings.theme === "dark" ? <Moon size={13} /> : <Sun size={13} />}</span>
                </button>
              </div>
            </section>
          )}

          {/* --- Startup --- */}
          {showStartup && (
            <section className="set-section stagger" style={{ "--i": 3 } as React.CSSProperties}>
              <div className="set-row">
                <div>
                  <div className="set-label">
                    <Power size={14} /> Start with desktop
                  </div>
                  <div className="set-help">OpenSlave lives in the tray and starts when Windows starts.</div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.autostart}
                  aria-label="Start OpenSlave when the desktop starts"
                  className={`switch ${settings.autostart ? "is-on" : ""}`}
                  onClick={() => onAutostart(!settings.autostart)}
                >
                  <span className="switch-knob" />
                </button>
              </div>
            </section>
          )}

          {/* --- Agent name --- */}
          {showName && (
            <section className="set-section stagger" style={{ "--i": 4 } as React.CSSProperties}>
              <label className="set-field">
                <span>
                  <Type size={13} /> Agent name
                </span>
                <input
                  className="field"
                  value={nameDraft}
                  maxLength={32}
                  onChange={(e) => setNameDraft(e.target.value)}
                  onBlur={commitName}
                  onKeyDown={(e) => e.key === "Enter" && commitName()}
                  placeholder="KitKat"
                />
              </label>
            </section>
          )}

          {/* --- Desktop control --- */}
          {showTools && (
            <section className="set-section stagger" style={{ "--i": 5 } as React.CSSProperties}>
              <div className="set-row">
                <div>
                  <div className="set-label">
                    <Terminal size={14} /> Desktop control
                  </div>
                  <div className="set-help">
                    openSkydive-style tools: screenshot, mouse, keyboard, clipboard, commands, files. Payments always ask first.
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.desktopControl}
                  aria-label="Allow desktop control tools"
                  className={`switch ${settings.desktopControl ? "is-on" : ""}`}
                  onClick={() => onUpdate({ desktopControl: !settings.desktopControl })}
                >
                  <span className="switch-knob" />
                </button>
              </div>
            </section>
          )}

          {/* --- System prompt --- */}
          {showPrompt && (
            <section className="set-section stagger" style={{ "--i": 6 } as React.CSSProperties}>
              <label className="set-field">
                <span>System prompt</span>
                <textarea
                  className="field prompt-field"
                  rows={4}
                  value={promptDraft}
                  onChange={(e) => setPromptDraft(e.target.value)}
                  onBlur={commitPrompt}
                />
              </label>
            </section>
          )}

          {/* --- Server info --- */}
          {showServer && (
            <section className="set-section stagger" style={{ "--i": 7 } as React.CSSProperties}>
              <div className="set-label">
                <Server size={14} /> Local server
              </div>
              <div className="server-row">
                <span>Port</span>
                <strong>{info.port}</strong>
              </div>
              <div className="server-row">
                <span>Tailscale IP</span>
                <strong>{info.tailscaleIp}</strong>
              </div>
              <div className="server-row">
                <span>This device</span>
                <strong>{desktop ? "Desktop window" : "Phone / browser"}</strong>
              </div>
              <div className="server-row">
                <span>Version</span>
                <strong>{info.version} · {info.platform}</strong>
              </div>
            </section>
          )}

          {/* --- Data --- */}
          {showData && (
            <section className="set-section stagger" style={{ "--i": 8 } as React.CSSProperties}>
              <div className="set-row">
                <div>
                  <div className="set-label">
                    <Trash2 size={14} /> Chat history
                  </div>
                  <div className="set-help">Delete every message on this device.</div>
                </div>
                <button
                  type="button"
                  className={`danger-btn ${confirmClear ? "is-armed" : ""}`}
                  onClick={() => {
                    if (confirmClear) {
                      onClear();
                      setConfirmClear(false);
                    } else {
                      setConfirmClear(true);
                      window.setTimeout(() => setConfirmClear(false), 3000);
                    }
                  }}
                >
                  {confirmClear ? "Tap again to clear" : "Clear"}
                </button>
              </div>
            </section>
          )}

          {nothing && (
            <div className="no-results">
              <p>No settings match “{query}”.</p>
              <button type="button" className="mini-btn" onClick={() => setQuery("")}>
                Clear search
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
