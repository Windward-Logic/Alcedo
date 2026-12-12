import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { ConfirmDto } from '../bindings/ConfirmDto';

interface Props {
  confirm: ConfirmDto;
  /** `date` is the date field's value when the question has one. `other` is the
   * question's third answer; `accept` is false then. */
  onAnswer(accept: boolean, date: string | null, other?: boolean): void;
}

/** A question before something that cannot be undone, or before a link that
 * does not go where its text says. As in GNOME, Cancel has the focus, so Enter and Escape both cancel. A question with no Cancel button (the saved drafts) puts the focus on
 * its suggested answer, and Escape still answers no. Give it the question's id as
 * `key`: the chosen date is held here. */
export function ConfirmDialog({ confirm, onAnswer }: Props) {
  const [date, setDate] = useState(confirm.date?.value ?? null);
  const dialog = useRef<HTMLDivElement>(null);
  const first = useRef<HTMLButtonElement>(null);
  const hasCancel = confirm.cancel_label !== '';
  useEffect(() => {
    const before = document.activeElement;
    first.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, [confirm.id]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onAnswer(false, null);
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(dialog.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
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
        ref={dialog}
        onKeyDown={onKeyDown}
      >
        <h2 id="confirm-title">{confirm.title}</h2>
        <p id="confirm-body">{confirm.body}</p>
        {confirm.detail && <p className="dialog-detail">{confirm.detail}</p>}
        {confirm.date && (
          <input
            type="date"
            className="date-field"
            aria-label={confirm.date.label}
            value={date ?? ''}
            onChange={(event) => setDate(event.target.value)}
          />
        )}
        <div className="dialog-buttons">
          {hasCancel && (
            <button type="button" ref={first} onClick={() => onAnswer(false, null)}>
              {confirm.cancel_label}
            </button>
          )}
          {confirm.other_label !== null && (
            <button type="button" className="destructive" onClick={() => onAnswer(false, null, true)}>
              {confirm.other_label}
            </button>
          )}
          <button
            type="button"
            ref={hasCancel ? undefined : first}
            className={confirm.is_destructive ? 'destructive' : 'suggested'}
            // A cleared date field has nothing to delete up to.
            disabled={confirm.date !== null && !date}
            onClick={() => onAnswer(true, date)}
          >
            {confirm.accept_label}
          </button>
        </div>
      </div>
    </div>
  );
}
