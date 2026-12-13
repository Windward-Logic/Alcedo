// GNOME's About dialog (`adw::AboutDialog`), over the main window. A stub
// until 5.11a draws the icon and the licence text; Rust gives every word.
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
export function AboutDialog({ screen, send }: Props) {
  const about = screen.about;
  if (!about) return null;
  const close = () => send({ type: 'CloseAbout' });
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape') return;
    event.preventDefault();
    close();
  };
  return createPortal(
    <div className="dialog-backdrop">
      <div className="dialog about-dialog" role="dialog" aria-modal="true" aria-labelledby="about-title" onKeyDown={onKeyDown}>
        <header className="dialog-header">
          <h2 id="about-title">{about.title}</h2>
          <button type="button" className="round-close" aria-label={about.close} title={about.close} onClick={close} autoFocus>
            <Icon name="close" />
          </button>
        </header>
        <p className="about-name">{about.name}</p>
        <p className="about-version">{about.version}</p>
      </div>
    </div>,
    document.body,
  );
}
