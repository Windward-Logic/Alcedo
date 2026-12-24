// GNOME's snippet editor (`open_snippet_editor`): Cancel and Save in the
// header, a Name row, a Format row and a text box. The page holds what is
// typed until Save; Rust checks it, and a refusal shows under the fields
// while the dialog stays. Give it the dialog's id as `key`.
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';

import type { BodyFormat } from '../bindings/BodyFormat';
import type { Intent } from '../bindings/Intent';
import type { SnippetDialogDto } from '../bindings/SnippetDialogDto';
import { Icon } from './Icon';
import { ChoiceRow, EntryRow } from './rows';
import './SnippetEditor.css';

interface Props {
  /** The Preferences window's number. */
  window: number;
  dialog: SnippetDialogDto;
  /** Sends in order (the window's queue). */
  send(intent: Intent): void;
}

// eslint-disable-next-line max-lines-per-function
export function SnippetEditor({ window: windowId, dialog, send }: Props) {
  const { id, labels } = dialog;
  const [name, setName] = useState(dialog.name);
  const [format, setFormat] = useState<BodyFormat>(dialog.format);
  const [body, setBody] = useState(dialog.body);
  const box = useRef<HTMLDivElement>(null);
  const nameField = useRef<HTMLInputElement>(null);

  useEffect(() => nameField.current?.focus(), []);

  const act = (action: Extract<Intent, { type: 'Preferences' }>['action']) => send({ type: 'Preferences', id: windowId, action });
  const close = () => act({ kind: 'close_snippet', dialog: id });
  const save = () => act({ kind: 'save_snippet', dialog: id, name, format, body });

  const onKeyDown = (event: KeyboardEvent) => {
    // An open Format list keeps its own Escape.
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Tab') {
      event.preventDefault();
      const stops = Array.from(box.current?.querySelectorAll<HTMLElement>('input, textarea, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return createPortal(
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog snippet-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="snippet-title"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <header className="dialog-header">
          <button type="button" className="pill" onClick={close}>
            {labels.cancel}
          </button>
          <h2 id="snippet-title">{labels.title}</h2>
          <button type="button" className="pill suggested" onClick={save}>
            {labels.save}
          </button>
          <button type="button" className="round-close" aria-label={labels.close} title={labels.close} onClick={close}>
            <Icon name="close" />
          </button>
        </header>
        <div className="snippet-page">
          <EntryRow title={labels.name} value={name} inputRef={nameField} error={dialog.error !== null && name.trim() === ''} onChange={setName} />
          <ChoiceRow<BodyFormat>
            title={labels.format}
            value={format}
            options={labels.formats.map((option) => ({ value: option.format, label: option.label }))}
            onChoose={setFormat}
          />
          <textarea
            className="snippet-body"
            aria-label={labels.body}
            spellCheck
            value={body}
            onChange={(event) => setBody(event.target.value)}
          />
          {dialog.error && (
            <p className="snippet-error" role="alert">
              {dialog.error}
            </p>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
