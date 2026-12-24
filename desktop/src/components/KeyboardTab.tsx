// GNOME's Keyboard page: a row per changeable key, by category, with the key
// in effect; a row opens "Set shortcut", which sends the next key pressed as
// the browser reported it (Rust decides what it means: Escape, Backspace, a
// key in use, a key to save); Restore Defaults asks first. Every word, key
// label and refusal comes from Rust.
import { type KeyboardEvent, useEffect, useRef } from 'react';

import type { Intent } from '../bindings/Intent';
import type { KeyboardTabDto } from '../bindings/KeyboardTabDto';
import type { ShortcutCaptureDto } from '../bindings/ShortcutCaptureDto';
import { keyPressOf } from '../state/shortcuts';
import { ConfirmDialog } from './ConfirmDialog';
import { GroupHelp } from './PreferencesTabs';
import './KeyboardTab.css';

interface Props {
  /** The Preferences window's id. */
  id: number;
  keyboard: KeyboardTabDto;
  helpLabel: string;
  send(intent: Intent): unknown;
}

/** The attribute a Keyboard row carries, so a search result can find it. */
export const SHORTCUT_ROW_ATTRIBUTE = 'data-shortcut-row';
/** The attribute of the Restore Defaults row. */
export const RESTORE_ROW_ATTRIBUTE = 'data-restore-shortcuts';

// eslint-disable-next-line max-lines-per-function
export function KeyboardTab({ id, keyboard, helpLabel, send }: Props) {
  const act = (action: Extract<Intent, { type: 'Preferences' }>['action']) => send({ type: 'Preferences', id, action });
  return (
    <div className="prefs-page">
      {keyboard.groups.map((group) => (
        <section key={group.title} className="prefs-group">
          <div className="prefs-group-header">
            <h3 className="prefs-group-title">{group.title}</h3>
            {group.help && <GroupHelp topic={group.help} label={helpLabel} send={send} />}
          </div>
          {group.description && <p className="prefs-group-detail">{group.description}</p>}
          <div className="boxed-list">
            {group.rows.map((row) => (
              <button
                key={row.action}
                type="button"
                className="action-row shortcut-row"
                {...{ [SHORTCUT_ROW_ATTRIBUTE]: row.action }}
                onClick={() => act({ kind: 'capture_shortcut', action: row.action })}
              >
                <span className="row-text">
                  <span className="row-title">{row.title}</span>
                  {row.subtitle && <span className="row-detail">{row.subtitle}</span>}
                </span>
                {row.keys.length > 0 && <span className="shortcut-label">{row.keys.join('+')}</span>}
              </button>
            ))}
          </div>
        </section>
      ))}
      <section className="prefs-group">
        <div className="boxed-list">
          <button
            type="button"
            className="button-row destructive-row"
            {...{ [RESTORE_ROW_ATTRIBUTE]: '' }}
            onClick={() => act({ kind: 'restore_shortcuts' })}
          >
            {keyboard.restore}
          </button>
        </div>
      </section>
      {keyboard.capture && (
        <CaptureDialog
          key={keyboard.capture.action}
          capture={keyboard.capture}
          onKey={(event) => act({ kind: 'captured_key', key: keyPressOf(event) })}
          onCancel={() => act({ kind: 'cancel_capture' })}
        />
      )}
      {keyboard.restore_question && (
        <ConfirmDialog
          key={keyboard.restore_question.id}
          confirm={keyboard.restore_question}
          onAnswer={(accept) =>
            keyboard.restore_question &&
            act({
              kind: 'answer_question',
              question: keyboard.restore_question.id,
              accept,
            })
          }
        />
      )}
    </div>
  );
}

/** "Set shortcut": every key pressed while it is open goes to Rust, Enter,
 * Space and Tab included (GNOME's capture-phase key controller), so none
 * presses Cancel or reaches the window. Only a click presses Cancel. */
export function CaptureDialog({
  capture,
  onKey,
  onCancel,
}: {
  capture: ShortcutCaptureDto;
  onKey(event: KeyboardEvent): void;
  onCancel(): void;
}) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    box.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  const onKeyDownCapture = (event: KeyboardEvent) => {
    event.preventDefault();
    event.stopPropagation();
    if (!event.repeat) onKey(event);
  };
  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog capture-dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="capture-title"
        aria-describedby="capture-body"
        tabIndex={-1}
        ref={box}
        onKeyDownCapture={onKeyDownCapture}
      >
        <h2 id="capture-title">{capture.title}</h2>
        <p id="capture-body">{capture.body}</p>
        {capture.conflict && (
          <p className="capture-conflict" role="alert">
            {capture.conflict}
          </p>
        )}
        <div className="dialog-buttons">
          <button type="button" tabIndex={-1} onClick={onCancel}>
            {capture.cancel}
          </button>
        </div>
      </div>
    </div>
  );
}
