// GNOME's keyboard shortcuts dialog (`adw::ShortcutsDialog`), over the main
// window. A stub until 5.7 draws one section per category from the action
// table; Rust gives every word.
import { type KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import type { Screen } from '../state/screen';
import { Icon } from './Icon';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
}

/** Draws nothing while the dialog is closed. */
export function ShortcutsDialog({ screen, send }: Props) {
  const dialog = screen.shortcuts;
  if (!dialog) return null;
  const close = () => send({ type: 'CloseShortcuts' });
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape') return;
    event.preventDefault();
    close();
  };
  return createPortal(
    <div className="dialog-backdrop">
      <div className="dialog shortcuts-dialog" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title" onKeyDown={onKeyDown}>
        <header className="dialog-header">
          <h2 id="shortcuts-title">{dialog.title}</h2>
          <button type="button" className="round-close" aria-label={dialog.close} title={dialog.close} onClick={close} autoFocus>
            <Icon name="close" />
          </button>
        </header>
      </div>
    </div>,
    document.body,
  );
}
