import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Message, PendingConfirm } from "../types";
import { MessageContent } from "./MessageContent";
import { Receipt } from "./Receipt";
import { ConfirmCard } from "./ConfirmCard";

interface ChatHistoryProps {
  messages: Message[];
  generating: boolean;
  pendingConfirms: PendingConfirm[];
  now: number;
  agentName: string;
  onConfirm: (id: string, approve: boolean) => void;
  onRetry: (text: string) => void;
}

const EMPTY_LINES = [
  "Hi, I'm here.",
  "Tap the ball, or just start typing.",
  "I can look at your screen and use your PC for you.",
  "Payments always ask me first.",
  'Try: "What\'s on my screen right now?"',
];

function EmptyState({ agentName }: { agentName: string }) {
  const [idx, setIdx] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => setIdx((i) => (i + 1) % EMPTY_LINES.length), 4200);
    return () => window.clearInterval(t);
  }, []);
  return (
    <div className="empty" role="status">
      <div className="empty-orb" aria-hidden="true">
        <span className="empty-eye" />
        <span className="empty-eye" />
      </div>
      <p className="empty-title">Say something to {agentName}</p>
      <p className="empty-line" key={idx}>
        {EMPTY_LINES[idx]}
      </p>
    </div>
  );
}

/// Split an agent reply into separate chat bubbles. Code blocks and lists
/// stay intact; paragraphs split on blank lines and at sentence boundaries
/// so each bubble holds one self-contained thought.
export function splitReply(text: string): string[] {
  const out: string[] = [];
  const flush = (para: string) => {
    if (!para.trim()) return;
    const sentences = para.match(/[^.!?\n]+[.!?]+["')\]]*|[^.!?\n]+$/g) ?? [para];
    let cur = "";
    for (const s of sentences) {
      const piece = s.trim();
      if (!piece) continue;
      const next = cur ? `${cur} ${piece}` : piece;
      if (next.length > 180 && cur) {
        out.push(cur.trim());
        cur = piece;
      } else {
        cur = next;
      }
    }
    if (cur.trim()) out.push(cur.trim());
  };
  const paras = text.split(/\n\s*\n/).map((p) => p.trim()).filter(Boolean);
  for (const p of paras) {
    if (/^([-*+]|\d+\.)\s/.test(p) || p.startsWith("```")) {
      out.push(p);
      continue;
    }
    // A paragraph that contains a code block or list inside it.
    if (p.includes("```") || /\n\s*([-*+]|\d+\.)\s/.test(p)) {
      out.push(p);
      continue;
    }
    flush(p);
  }
  return out.length ? out : [text.trim()];
}

export function ChatHistory({ messages, generating, pendingConfirms, now, agentName, onConfirm, onRetry }: ChatHistoryProps) {
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);

  // Track whether the user is at the bottom before a new message lands.
  const onScroll = () => {
    const el = scroller.current;
    if (!el) return;
    stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
  };

  const lastCount = useRef(0);
  const lastContent = useRef(0);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const last = messages[messages.length - 1];
    const grew = messages.length !== lastCount.current || (last && last.content.length !== lastContent.current);
    if (grew && stick.current) {
      // smooth scroll on send; instant while tokens stream in
      const streaming = last?.streaming && messages.length === lastCount.current;
      el.scrollTo({ top: el.scrollHeight, behavior: streaming ? "auto" : "smooth" });
    }
    lastCount.current = messages.length;
    lastContent.current = last?.content.length ?? 0;
  }, [messages]);

  const lastUserIdx = (() => {
    for (let i = messages.length - 1; i >= 0; i--) if (messages[i].role === "user") return i;
    return -1;
  })();
  const lastUserId = lastUserIdx >= 0 ? messages[lastUserIdx].id : undefined;
  const lastAssistantId = [...messages].reverse().find((m) => m.role === "assistant")?.id;
  const lastAssistant = messages.find((m) => m.id === lastAssistantId);
  // A reply exists for the latest user message once an assistant message comes after it.
  const replyExists = !!lastAssistant && messages.indexOf(lastAssistant) > lastUserIdx;
  // Only the latest message shows a receipt, and only once the agent isn't typing.
  const showReceiptFor = replyExists && !generating && !lastAssistant?.streaming ? lastUserId : null;

  return (
    <div className="history-wrap">
      <div className="fade fade-top" aria-hidden="true" />
      <div className="fade fade-bottom" aria-hidden="true" />
      <div className="history" ref={scroller} onScroll={onScroll}>
        {messages.length === 0 && <EmptyState agentName={agentName} />}
        <div className="thread">
          {messages.map((m) => {
            if (m.role === "user") {
              return (
                <div className="row row-user" key={m.id}>
                  <div className="user-msg">
                    {m.attachments?.length > 0 && (
                      <div className="attachments">
                        {m.attachments.map((a) =>
                          a.kind === "image" ? (
                            <img key={a.id} src={a.data} alt={a.name} className="att-img" loading="lazy" />
                          ) : (
                            <span key={a.id} className="att-file">
                              {a.name}
                            </span>
                          ),
                        )}
                      </div>
                    )}
                    {m.content && <p className="user-text">{m.content}</p>}
                  </div>
                  {m.id === showReceiptFor && m.sentAt != null && (
                    <Receipt sentAt={m.sentAt} seenAt={m.seenAt ?? null} generatingStartedAt={m.seenAt ?? null} now={now} />
                  )}
                </div>
              );
            }
            // Agent replies never stream into bubbles: wait until the answer is
            // complete, then show it as one or more bubbles.
            if (m.streaming || !m.content.trim()) return null;
            const parts = splitReply(m.content);
            return (
              <div className="row row-agent" key={m.id}>
                {parts.map((part, i) => (
                  <div className={`agent-bubble ${m.error ? "is-error" : ""}`} key={`${m.id}-${i}`}>
                    <MessageContent text={part} />
                  </div>
                ))}
                {m.error && m.id === lastAssistantId && (
                  <button
                    type="button"
                    className="retry"
                    onClick={() => {
                      const lastUser = [...messages].reverse().find((x) => x.role === "user");
                      if (lastUser) onRetry(lastUser.content);
                    }}
                  >
                    Try again
                  </button>
                )}
              </div>
            );
          })}
          {pendingConfirms.map((c) => (
            <div className="row row-agent row-confirm" key={c.id}>
              <ConfirmCard confirm={c} onConfirm={onConfirm} />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
