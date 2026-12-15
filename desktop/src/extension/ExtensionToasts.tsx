import { useCallback, useEffect, useState } from 'react';

import type { ToastDto } from '../bindings/ToastDto';
import { Toasts } from '../components/Toasts';
import { extensionRegistry } from './registry';

const SHOWN_MS = 5000;
let lastId = 0;

/** The messages extensions ask for with `host.toast`. They live in this page
 * only (Rust's toasts are its own); their ids are negative so they never
 * meet Rust's. */
export function ExtensionToasts() {
  const [toasts, setToasts] = useState<ToastDto[]>([]);
  useEffect(
    () =>
      extensionRegistry.onToast((text) => {
        lastId -= 1;
        const toast: ToastDto = {
          id: lastId,
          text,
          undo: false,
          undo_label: '',
          action_label: null,
          timeout_ms: SHOWN_MS,
          window: null,
          message_window: null,
        };
        setToasts((shown) => [...shown, toast]);
      }),
    [],
  );
  const dismiss = useCallback((id: number) => setToasts((shown) => shown.filter((toast) => toast.id !== id)), []);
  if (toasts.length === 0) return null;
  return <Toasts toasts={toasts} onUndo={dismiss} onAction={dismiss} onDismiss={dismiss} />;
}
