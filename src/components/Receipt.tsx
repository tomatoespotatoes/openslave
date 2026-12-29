import { relativeTime } from "../lib/time";

interface ReceiptProps {
  /** ms timestamp when the message was sent. */
  sentAt: number;
  /** ms timestamp when the model produced its first token. */
  seenAt: number | null;
  /** ms timestamp when the model started generating the reply (its first token). */
  generatingStartedAt?: number | null;
  now: number;
}

/**
 * "Sent" fades out sliding up while "Seen · time" fades in sliding up from below.
 * Both labels stay mounted (stacked in one grid cell) so the swap can animate cleanly.
 */
export function Receipt({ sentAt, seenAt, generatingStartedAt, now }: ReceiptProps) {
  const seen = seenAt != null;
  const label = seen ? `Seen · ${relativeTime(generatingStartedAt ?? seenAt ?? sentAt, now)}` : "Sent";
  return (
    <div className={`receipt ${seen ? "is-seen" : "is-sent"}`} aria-live="polite">
      <span className="receipt-layer receipt-sent" aria-hidden={seen}>
        <span>Sent</span>
      </span>
      <span className="receipt-layer receipt-seen" aria-hidden={!seen}>
        <span>{seen ? label : ""}</span>
      </span>
    </div>
  );
}
