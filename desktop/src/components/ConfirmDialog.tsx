import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { ConfirmDto } from '../bindings/ConfirmDto';
import type { DateTimeChoice } from '../bindings/DateTimeChoice';

interface Props {
  confirm: ConfirmDto;
  /** `date` is the date field's value when the question has one. `other` is the
   * question's third answer; `accept` is false then. */
  onAnswer(accept: boolean, date: string | null, other?: boolean): void;
  /** The answer to a question for a date and time (its date field has a time).
   * Only the windows that can be asked one pass it. */
  onPickTime?(choice: DateTimeChoice): void;
  /** Both fields of such a question hold a value that changed: ask for the line
   * about it, which comes back in `confirm`. */
  onDescribeTime?(date: string, time: string): void;
}

/** A question before something that cannot be undone, or before a link that
 * does not go where its text says. As in GNOME, Cancel has the focus, so Enter and Escape both cancel. A question with no Cancel button (the saved drafts) puts the focus on
 * its suggested answer, and Escape still answers no. Give it the question's id as
 * `key`: the chosen date is held here. */
// eslint-disable-next-line max-lines-per-function
export function ConfirmDialog({ confirm, onAnswer, onPickTime, onDescribeTime }: Props) {
  const [date, setDate] = useState(confirm.date?.value ?? null);
  const when = confirm.date?.time;
  const [time, setTime] = useState(when?.value ?? '');
  // Such a question's body is only the reason the last answer was refused.
  const hasBody = !when || confirm.body !== '';
  // The line belongs to filled fields; a cleared one asks for no new line.
  const summary = date && time ? when?.summary : undefined;
  const change = (day: string, at: string) => {
    setDate(day);
    setTime(at);
    if (when && day && at) onDescribeTime?.(day, at);
  };
  const accept = () => {
    if (when) onPickTime?.({ kind: 'custom', date: date ?? '', time });
    else onAnswer(true, date);
  };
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
        aria-describedby={hasBody ? 'confirm-body' : undefined}
        ref={dialog}
        onKeyDown={onKeyDown}
      >
        <h2 id="confirm-title">{confirm.title}</h2>
        {hasBody && (
          <p id="confirm-body" className={when ? 'dialog-error' : undefined}>
            {confirm.body}
          </p>
        )}
        {confirm.detail && <p className="dialog-detail">{confirm.detail}</p>}
        {when && (
          <div className="dialog-buttons dialog-presets">
            {when.presets.map((label, index) => (
              <button type="button" key={index} onClick={() => onPickTime?.({ kind: 'preset', index })}>
                {label}
              </button>
            ))}
          </div>
        )}
        {confirm.date && (
          <input
            type="date"
            className="date-field"
            aria-label={confirm.date.label}
            value={date ?? ''}
            onChange={(event) => change(event.target.value, time)}
          />
        )}
        {when && (
          <input
            type="time"
            className="date-field"
            aria-label={when.label}
            value={time}
            onChange={(event) => change(date ?? '', event.target.value)}
          />
        )}
        {when?.chips && (
          <div className="dialog-chips">
            {when.chips.map((chip) => (
              <button type="button" key={chip.value} onClick={() => change(date ?? '', chip.value)}>
                {chip.label}
              </button>
            ))}
          </div>
        )}
        {when && (
          // Always there, so a screen reader hears what appears in it.
          <p className={`dialog-summary${summary?.is_refused ? ' dialog-error' : ''}`} aria-live="polite">
            {summary?.text}
          </p>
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
            disabled={confirm.date !== null && (!date || (when !== undefined && (!time || summary?.is_refused === true)))}
            onClick={accept}
          >
            {confirm.accept_label}
          </button>
        </div>
      </div>
    </div>
  );
}
