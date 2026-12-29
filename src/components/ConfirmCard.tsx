import { ShieldCheck, X } from "lucide-react";
import type { PendingConfirm } from "../types";

interface ConfirmCardProps {
  confirm: PendingConfirm;
  onConfirm: (id: string, approve: boolean) => void;
}

/** The payment gate: the agent asks for an explicit Yes before moving money. */
export function ConfirmCard({ confirm, onConfirm }: ConfirmCardProps) {
  return (
    <div className="confirm" role="alertdialog" aria-label="Confirm payment">
      <div className="confirm-head">
        <ShieldCheck size={16} />
        <span>Confirm payment</span>
      </div>
      <div className="confirm-title">{confirm.title}</div>
      {(confirm.amount || confirm.recipient) && (
        <div className="confirm-meta">
          {confirm.amount && <span className="confirm-amount">{confirm.amount}</span>}
          {confirm.recipient && <span className="confirm-to">to {confirm.recipient}</span>}
        </div>
      )}
      {confirm.detail && <p className="confirm-detail">{confirm.detail}</p>}
      <div className="confirm-actions">
        <button type="button" className="confirm-no" onClick={() => onConfirm(confirm.id, false)}>
          <X size={14} /> No, cancel
        </button>
        <button type="button" className="confirm-yes" onClick={() => onConfirm(confirm.id, true)} autoFocus>
          Yes, pay
        </button>
      </div>
    </div>
  );
}
