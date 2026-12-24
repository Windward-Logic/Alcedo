// GNOME's passphrase dialogs for the OpenPGP key (88): "Choose a passphrase"
// (a field and its confirmation) and "Import OpenPGP key" (one field, blank
// when the key is not encrypted). What is typed lives in this component's own
// state only: it goes to Rust once, inside the Continue intent, and is gone
// when the dialog closes. It is never put in a ref outside the component, a
// log line or the page's state. Rust compares the two and says why Continue
// kept the dialog open.
import { type KeyboardEvent, type RefObject, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import type { PassphraseDialogDto } from '../bindings/PassphraseDialogDto';
import { Icon } from './Icon';

interface Props {
  /** The Preferences page the dialog stands over. */
  page: number;
  dialog: PassphraseDialogDto;
  /** "Show password", for the eye on each field. */
  peekLabel: string;
  /** Sends in order (the window's queue). */
  send(intent: Intent): void;
}

/** Give it the dialog's id as `key`, so a new dialog starts with empty fields. */
// eslint-disable-next-line max-lines-per-function
export function PassphraseDialog({ page, dialog, peekLabel, send }: Props) {
  const { id, kind } = dialog;
  const [passphrase, setPassphrase] = useState('');
  const [confirm, setConfirm] = useState('');
  const box = useRef<HTMLDivElement>(null);
  const first = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    first.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  const cancel = () => send({ type: 'Pgp', page, action: { kind: 'cancel_dialog', dialog: id } });
  const accept = () =>
    send({
      type: 'Pgp',
      page,
      action:
        kind === 'generate'
          ? { kind: 'generate', dialog: id, passphrase, confirm }
          : { kind: 'import', dialog: id, passphrase },
    });

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      cancel();
    } else if (event.key === 'Enter') {
      // Continue is the dialog's default.
      event.preventDefault();
      accept();
    } else if (event.key === 'Tab') {
      event.preventDefault();
      const stops = Array.from(box.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return createPortal(
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog passphrase-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="passphrase-title"
        aria-describedby="passphrase-body"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <h2 id="passphrase-title">{dialog.title}</h2>
        <p id="passphrase-body">{dialog.body}</p>
        <div className="passphrase-fields">
          <SecretField
            label={dialog.passphrase_label}
            value={passphrase}
            inputRef={first}
            peekLabel={peekLabel}
            invalid={dialog.error !== null}
            onChange={setPassphrase}
          />
          {dialog.confirm_label !== null && (
            <SecretField
              label={dialog.confirm_label}
              value={confirm}
              peekLabel={peekLabel}
              invalid={dialog.error !== null}
              onChange={setConfirm}
            />
          )}
        </div>
        {dialog.error && (
          <p className="passphrase-error" role="alert">
            {dialog.error}
          </p>
        )}
        <div className="dialog-buttons">
          <button type="button" onClick={cancel}>
            {dialog.cancel_label}
          </button>
          <button type="button" className="suggested" onClick={accept}>
            {dialog.accept_label}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

/** A password field with its "show" eye, the words as a placeholder (as
 * GNOME's `AdwPasswordEntryRow` shows its title). */
function SecretField({
  label,
  value,
  peekLabel,
  invalid,
  inputRef,
  onChange,
}: {
  label: string;
  value: string;
  peekLabel: string;
  invalid: boolean;
  inputRef?: RefObject<HTMLInputElement | null>;
  onChange(value: string): void;
}) {
  const [peek, setPeek] = useState(false);
  return (
    <div className={`passphrase-field${invalid ? ' error' : ''}`}>
      <input
        ref={inputRef}
        type={peek ? 'text' : 'password'}
        value={value}
        placeholder={label}
        aria-label={label}
        aria-invalid={invalid || undefined}
        autoComplete="off"
        spellCheck={false}
        onChange={(event) => onChange(event.target.value)}
      />
      <button type="button" className="row-button" aria-label={peekLabel} title={peekLabel} aria-pressed={peek} onClick={() => setPeek(!peek)}>
        <Icon name="peek" />
      </button>
    </div>
  );
}
