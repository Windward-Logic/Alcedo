// GNOME's keyboard shortcuts dialog (`adw::ShortcutsDialog`), over the main
// window: a button per category that scrolls to its section, and a section
// per category with each command, where its key works and the keys to press.
// Rust lists every row from the action table, the user's own keys included.
import { type KeyboardEvent, useRef } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import type { Screen } from '../state/screen';
import { Icon } from './Icon';
import './KeyboardTab.css';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
}

/** Draws nothing while the dialog is closed. */
export function ShortcutsDialog({ screen, send }: Props) {
  const body = useRef<HTMLDivElement>(null);
  const dialog = screen.shortcuts;
  if (!dialog) return null;
  const close = () => send({ type: 'CloseShortcuts' });
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape') return;
    event.preventDefault();
    close();
  };
  const scrollTo = (at: number) => body.current?.querySelectorAll('.prefs-group')[at]?.scrollIntoView({ block: 'start' });
  return createPortal(
    <div className="dialog-backdrop">
      <div className="dialog shortcuts-dialog" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title" onKeyDown={onKeyDown}>
        <header className="dialog-header">
          <h2 id="shortcuts-title">{dialog.title}</h2>
          <button type="button" className="round-close" aria-label={dialog.close} title={dialog.close} onClick={close} autoFocus>
            <Icon name="close" />
          </button>
        </header>
        <nav className="shortcuts-pills">
          {dialog.sections.map((section, at) => (
            <button key={section.title} type="button" onClick={() => scrollTo(at)}>
              {section.title}
            </button>
          ))}
        </nav>
        <div className="shortcuts-body" ref={body}>
          {dialog.sections.map((section) => (
            <section key={section.title} className="prefs-group">
              <h3 className="prefs-group-title">{section.title}</h3>
              <div className="boxed-list">
                {section.rows.map((row) => (
                  <div key={row.action} className="plain-row shortcut-item">
                    <span className="row-text">
                      <span className="row-title">{row.title}</span>
                      {row.subtitle && <span className="row-detail">{row.subtitle}</span>}
                    </span>
                    <span className="keycaps">
                      {row.keys.map((key) => (
                        <kbd key={key} className="keycap">
                          {key}
                        </kbd>
                      ))}
                    </span>
                  </div>
                ))}
              </div>
            </section>
          ))}
        </div>
      </div>
    </div>,
    document.body,
  );
}
