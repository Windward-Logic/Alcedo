// GNOME's "From address" dialog (`open_add_identity_dialog`): a name and an
// address, Cancel and Add (Save for an address the account has). Rust checks
// what is typed; a refusal shows in the Preferences window's toast and the
// dialog stays.
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import type { IdentityDialogDto } from '../bindings/IdentityDialogDto';
import type { Intent } from '../bindings/Intent';
import { Icon } from './Icon';
import { EntryRow } from './rows';

interface Props {
  page: number;
  dialog: IdentityDialogDto;
  /** Sends in order (the window's queue). */
  send(intent: Intent): void;
}

/** Give it the dialog's id as `key`. */
export function IdentityDialog({ page, dialog, send }: Props) {
  const { id, labels } = dialog;
  const [name, setName] = useState(dialog.name);
  const [email, setEmail] = useState(dialog.email);
  const box = useRef<HTMLDivElement>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const emailField = useRef<HTMLInputElement>(null);

  // GNOME puts the keyboard in Email for a new address, in Name for one the
  // account has.
  useEffect(() => {
    (dialog.is_edit ? nameField : emailField).current?.focus();
  }, [dialog.is_edit]);

  const close = () => send({ type: 'CloseIdentityDialog', page });
  const accept = () => send({ type: 'SaveIdentity', page, dialog: id, name, email });

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Enter') {
      // Add is the dialog's default button.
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
        className="dialog identity-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="identity-title"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <header className="dialog-header">
          <button type="button" className="pill" onClick={close}>
            {labels.cancel}
          </button>
          <h2 id="identity-title">{labels.title}</h2>
          <button type="button" className="pill suggested" onClick={accept}>
            {labels.accept}
          </button>
          <button type="button" className="round-close" aria-label={labels.close} title={labels.close} onClick={close}>
            <Icon name="close" />
          </button>
        </header>
        <div className="identity-page">
          <EntryRow title={labels.name} value={name} inputRef={nameField} onChange={setName} />
          <EntryRow title={labels.email} value={email} inputRef={emailField} onChange={setEmail} />
        </div>
      </div>
    </div>,
    document.body,
  );
}
