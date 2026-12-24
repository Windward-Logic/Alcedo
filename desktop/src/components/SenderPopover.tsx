// GNOME's popover on an address in the reader (`show_address_popover`):
// the name, the address with a copy button, Send message, the remote-images
// button, then "View contact" or "Add to Contacts"; and the "Add contact"
// dialog that button opens (`prompt_add_contact`). Rust decides what each
// button does and checks the address against the open message.
import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';

import type { AddSenderDto } from '../bindings/AddSenderDto';
import type { ContactsAction } from '../bindings/ContactsAction';
import type { Intent } from '../bindings/Intent';
import type { SenderPopoverDto } from '../bindings/SenderPopoverDto';
import { Icon } from './Icon';
import { EntryRow } from './rows';
import './SenderPopover.css';

/** Where a popover points: the chip's box in the window. */
export interface Anchor {
  left: number;
  top: number;
  bottom: number;
}

const contacts = (action: ContactsAction): Intent => ({ type: 'Contacts', action });

/** Tab and Shift+Tab go round the buttons and fields inside `box`. */
function cycleFocus(event: KeyboardEvent, box: HTMLElement | null) {
  event.preventDefault();
  const stops = Array.from(box?.querySelectorAll<HTMLElement>('input:not([readonly]), button:enabled') ?? []);
  const at = stops.indexOf(document.activeElement as HTMLElement);
  stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
}

// eslint-disable-next-line max-lines-per-function
export function SenderPopover({
  popover,
  anchor,
  send,
}: {
  popover: SenderPopoverDto;
  anchor: Anchor | null;
  send(intent: Intent): void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  const close = () => send(contacts({ kind: 'close_sender' }));
  // Under the chip, or above it when the window ends; never past an edge.
  useLayoutEffect(() => {
    const width = box.current?.offsetWidth ?? 0;
    const height = box.current?.offsetHeight ?? 0;
    const at = anchor ?? { left: 8, top: 8, bottom: 8 };
    const left = Math.max(4, Math.min(at.left, window.innerWidth - width - 4));
    const below = at.bottom + 6;
    setPlace({ left, top: below + height <= window.innerHeight ? below : Math.max(4, at.top - height - 6) });
  }, [anchor, popover.id]);
  useEffect(() => {
    const before = document.activeElement;
    box.current?.querySelector<HTMLElement>('.popover-button')?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, [popover.id]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Tab') {
      cycleFocus(event, box.current);
    }
  };
  return (
    <>
      <div className="popover-dismiss" onMouseDown={close} />
      <div
        className="sender-popover"
        role="dialog"
        aria-labelledby="sender-popover-heading"
        ref={box}
        style={place ?? { visibility: 'hidden' }}
        onKeyDown={onKeyDown}
      >
        <h3 id="sender-popover-heading">{popover.heading}</h3>
        <div className="sender-email">
          <span>{popover.email}</span>
          <button
            type="button"
            className="flat-round"
            aria-label={popover.copy}
            title={popover.copy}
            onClick={() => send(contacts({ kind: 'copy_sender_email' }))}
          >
            <Icon name="copy" />
          </button>
        </div>
        <button
          type="button"
          className="popover-button"
          onClick={() => {
            close();
            send({ type: 'ComposeNew', to: popover.email });
          }}
        >
          {popover.send}
        </button>
        <button
          type="button"
          className="popover-button"
          onClick={() =>
            send(contacts({ kind: 'set_sender_remote_images', email: popover.email, allow: popover.allow_remote_images }))
          }
        >
          {popover.remote_images}
        </button>
        <button
          type="button"
          className="popover-button"
          onClick={() =>
            send(
              contacts(
                popover.opens_contact
                  ? { kind: 'view_sender', email: popover.email }
                  : { kind: 'add_sender', email: popover.email },
              ),
            )
          }
        >
          {popover.contact}
        </button>
        {popover.extension_actions.map((item) => (
          <button
            key={item.action}
            type="button"
            className="popover-button"
            disabled={!item.enabled}
            // Rust closes the popover when it runs an address action.
            onClick={() => send({ type: 'RunAction', id: item.action })}
          >
            {item.label}
          </button>
        ))}
      </div>
    </>
  );
}

/** "Add contact": the name (as the message gives it) and the address, which
 * is shown, not edited. Give it the dialog's id as `key`. */
export function AddSenderDialog({ dialog, send }: { dialog: AddSenderDto; send(intent: Intent): void }) {
  const [name, setName] = useState(dialog.name);
  const box = useRef<HTMLFormElement>(null);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    field.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  const cancel = () => send(contacts({ kind: 'close_add_sender', dialog: dialog.id }));
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      cancel();
    } else if (event.key === 'Tab') {
      cycleFocus(event, box.current);
    }
  };
  return (
    // A press on the dimmed page would take the focus away from the dialog.
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <form
        className="dialog add-sender-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="add-sender-title"
        ref={box}
        onKeyDown={onKeyDown}
        onSubmit={(event) => {
          event.preventDefault();
          send(contacts({ kind: 'save_sender', dialog: dialog.id, name }));
        }}
      >
        <h2 id="add-sender-title">{dialog.title}</h2>
        <div className="boxed-list">
          <EntryRow title={dialog.name_label} value={name} inputRef={field} onChange={setName} />
          {/* GNOME's row is not editable, and not greyed out either. */}
          <div className="entry-row filled">
            <label>
              <span className="entry-title">{dialog.email_label}</span>
              <input type="text" value={dialog.email} readOnly spellCheck={false} />
            </label>
          </div>
        </div>
        <div className="dialog-buttons">
          <button type="button" onClick={cancel}>
            {dialog.cancel}
          </button>
          <button type="submit">
            {dialog.add}
          </button>
        </div>
      </form>
    </div>
  );
}
