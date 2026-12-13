import { useEffect } from 'react';

import type { ToastDto } from '../bindings/ToastDto';
import { t } from '../i18n/t';

interface Props {
  toasts: ToastDto[];
  /** The Undo button of toast `id`: Rust takes back what that toast is about. */
  onUndo(id: number): void;
  /** The second button of toast `id` ("Open inbox"): Rust knows what it does. */
  onAction(id: number): void;
  /** Must keep its identity, or every redraw restarts the toast's time. */
  onDismiss(id: number): void;
}

/** The short messages over the bottom of the window. Rust decides what they
 * say and for how long; this only keeps the time. */
export function Toasts({ toasts, onUndo, onAction, onDismiss }: Props) {
  return (
    <div className="toasts" role="status">
      {toasts.map((toast) => (
        <Toast key={toast.id} toast={toast} onUndo={onUndo} onAction={onAction} onDismiss={onDismiss} />
      ))}
    </div>
  );
}

function Toast({ toast, onUndo, onAction, onDismiss }: { toast: ToastDto } & Omit<Props, 'toasts'>) {
  const { id, timeout_ms: timeout } = toast;
  useEffect(() => {
    if (timeout === null) return;
    const timer = window.setTimeout(() => onDismiss(id), timeout);
    return () => window.clearTimeout(timer);
  }, [id, timeout, onDismiss]);
  return (
    <div className="toast">
      <span className="toast-text">{toast.text}</span>
      {toast.undo && (
        <button type="button" className="toast-button" onClick={() => onUndo(id)}>
          {toast.undo_label}
        </button>
      )}
      {toast.action_label !== null && (
        <button type="button" className="toast-button" onClick={() => onAction(id)}>
          {toast.action_label}
        </button>
      )}
      <button type="button" className="toast-close" aria-label={t('Close')} onClick={() => onDismiss(id)}>
        ×
      </button>
    </div>
  );
}
