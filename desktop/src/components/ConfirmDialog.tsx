import { type KeyboardEvent, useEffect, useRef } from 'react';

import type { ConfirmDto } from '../bindings/ConfirmDto';

/** A question before something that cannot be undone. As in GNOME, Cancel
 * has the focus, so Enter and Escape both cancel. */
export function ConfirmDialog({ confirm, onAnswer }: { confirm: ConfirmDto; onAnswer(accept: boolean): void }) {
  const cancel = useRef<HTMLButtonElement>(null);
  const accept = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    cancel.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, [confirm.id]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onAnswer(false);
    } else if (event.key === 'Tab') {
      // Two buttons: Tab stays between them.
      event.preventDefault();
      (document.activeElement === cancel.current ? accept : cancel).current?.focus();
    }
  };
  return (
    // A press on the dimmed page would take the focus away from the dialog.
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-title"
        aria-describedby="confirm-body"
        onKeyDown={onKeyDown}
      >
        <h2 id="confirm-title">{confirm.title}</h2>
        <p id="confirm-body">{confirm.body}</p>
        <div className="dialog-buttons">
          <button type="button" ref={cancel} onClick={() => onAnswer(false)}>
            {confirm.cancel_label}
          </button>
          <button type="button" ref={accept} className="destructive" onClick={() => onAnswer(true)}>
            {confirm.accept_label}
          </button>
        </div>
      </div>
    </div>
  );
}
