// GNOME's Rules dialog (640×620) and, later, the rule editor. A stub until
// 5.12 draws the rows, toolbar and server banner, and 5.13 the editor; Rust
// gives every word.
import { type KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import type { RulesDto } from '../bindings/RulesDto';
import type { Screen } from '../state/screen';
import { Icon } from './Icon';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
  /** Sends after the body being written, as the main window does. */
  sendAfterBody(intent: Intent): void;
  runAction(id: string): void;
}

/** How much of the keyboard the rules take: a dialog takes it all. */
export function rulesKeyScope(rules: RulesDto): 'all' | 'none' {
  return rules.dialog ? 'all' : 'none';
}

/** Draws nothing while no rules dialog is open. */
export function RulesDialog({ screen, send }: Props) {
  const dialog = screen.rules.dialog;
  if (!dialog) return null;
  const close = () => send({ type: 'Rules', action: { kind: 'close', dialog: dialog.id } });
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape') return;
    event.preventDefault();
    close();
  };
  return createPortal(
    <div className="dialog-backdrop">
      <div className="dialog rules-dialog" role="dialog" aria-modal="true" aria-labelledby="rules-title" onKeyDown={onKeyDown}>
        <header className="dialog-header">
          <h2 id="rules-title">{dialog.title}</h2>
          <button type="button" className="round-close" aria-label={dialog.close} title={dialog.close} onClick={close} autoFocus>
            <Icon name="close" />
          </button>
        </header>
      </div>
    </div>,
    document.body,
  );
}
