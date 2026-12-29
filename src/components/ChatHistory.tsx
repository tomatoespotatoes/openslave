import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { FileText, Image as ImageIcon, RotateCcw } from "lucide-react";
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
  "Tap the orb, or just start typing.",
  "I can look at your screen and use your PC for you.",
  "Payments always ask me first.",
  "Try: “What's on my screen right now?”",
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
                              {a.kind === "text" ? <FileText size={13} /> : <ImageIcon size={13} />}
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
            const isStreamingEmpty = m.streaming && !m.content.trim();
            return (
              <div className="row row-agent" key={m.id}>
                <div className={`agent-card ${m.error ? "is-error" : ""}`}>
                  {m.activity && m.activity.length > 0 && !isStreamingEmpty && (
                    <div className="activity">
                      {m.activity.slice(-3).map((a, i) => (
                        <span className="activity-chip" key={i}>
                          {a.summary}
                        </span>
                      ))}
                    </div>
                  )}
                  {isStreamingEmpty ? (
                    <div className="typing" aria-label={`${agentName} is working`}>
                      {m.activity && m.activity.length > 0 ? m.activity[m.activity.length - 1].summary : "Thinking"}
                      <span className="dots">
                        <i />
                        <i />
                        <i />
                      </span>
                    </div>
                  ) : (
                    <MessageContent text={m.content} />
                  )}
                  {m.streaming && m.content && <span className="caret" aria-hidden="true" />}
                </div>
                {m.error && m.id === lastAssistantId && (
                  <button
                    type="button"
                    className="retry"
                    onClick={() => {
                      const lastUser = [...messages].reverse().find((x) => x.role === "user");
                      if (lastUser) onRetry(lastUser.content);
                    }}
                  >
                    <RotateCcw size={13} /> Try again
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
