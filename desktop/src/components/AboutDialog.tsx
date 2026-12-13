// GNOME's About dialog (`adw::AboutDialog`), over the main window: the app's
// icon, name and version and a "Legal" row, which opens a page with the
// licence. Rust gives every word and the one address (the licence's); the
// link is sent as `OpenLink`, so the one link policy decides, as for a link in
// a mail.
import { type KeyboardEvent, useState } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import appIcon from '../assets/alcedo.svg';
import type { Screen } from '../state/screen';
import { Icon } from './Icon';
import './AboutDialog.css';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
}

/** Draws nothing while the dialog is closed. */
export function AboutDialog({ screen, send }: Props) {
  const about = screen.about;
  const [legal, setLegal] = useState(false);
  if (!about) return null;
  const close = () => {
    setLegal(false);
    send({ type: 'CloseAbout' });
  };
  // As libadwaita's navigation view: Escape goes back first, then closes.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape') return;
    event.preventDefault();
    if (legal) setLegal(false);
    else close();
  };
  const closeButton = (
    <button type="button" className="round-close" aria-label={about.close} title={about.close} onClick={close}>
      <Icon name="close" />
    </button>
  );
  return createPortal(
    <div className="dialog-backdrop">
      <div
        className="dialog about-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={about.title}
        onKeyDown={onKeyDown}
      >
        {legal ? (
          <>
            <header className="dialog-header">
              <button
                type="button"
                className="round-close"
                aria-label={about.back}
                title={about.back}
                onClick={() => setLegal(false)}
              >
                <Icon name="chevronLeft" />
              </button>
              <h2>{about.legal}</h2>
              {closeButton}
            </header>
            <div className="about-legal">
              <a
                href={about.license_url}
                onClick={(event) => {
                  event.preventDefault();
                  send({ type: 'OpenLink', url: about.license_url });
                }}
              >
                {about.license}
              </a>
            </div>
          </>
        ) : (
          <div className="about-main">
            <div className="about-close">{closeButton}</div>
            <img className="about-icon" src={appIcon} alt="" width={128} height={128} draggable={false} />
            <h2 className="about-name">{about.name}</h2>
            <span className="about-version">{about.version}</span>
            <div className="boxed-list about-rows">
              <button type="button" className="about-row" onClick={() => setLegal(true)}>
                <span>{about.legal}</span>
                <Icon name="chevronRight" />
              </button>
            </div>
          </div>
        )}
      </div>
    </div>,
    document.body,
  );
}
