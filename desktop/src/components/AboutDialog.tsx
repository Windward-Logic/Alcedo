// GNOME's About dialog (`adw::AboutDialog`), over the main window: the app's
// icon, name and version and a "Legal" row, which opens a page with the
// licence and, when the app ships one, a row for the third-party licence
// notice. Rust gives every word and the addresses (the licence's, the notice's);
// the licence link is sent as `OpenLink`, so the one link policy decides, as
// for a link in a mail. The notice is a plain-text page the app serves, shown in
// a frame that can run nothing.
import { type KeyboardEvent, useState } from 'react';
import { createPortal } from 'react-dom';

import type { Intent } from '../bindings/Intent';
import appIcon from '../assets/alcedo.svg';
import type { Screen } from '../state/screen';
import { Icon } from './Icon';
import { SandboxedTextFrame } from './SandboxedTextFrame';
import './AboutDialog.css';

type Page = 'main' | 'legal' | 'notice';

interface Props {
  screen: Screen;
  send(intent: Intent): void;
}

/** Draws nothing while the dialog is closed. */
// eslint-disable-next-line max-lines-per-function
export function AboutDialog({ screen, send }: Props) {
  const about = screen.about;
  const [page, setPage] = useState<Page>('main');
  if (!about) return null;
  const close = () => {
    setPage('main');
    send({ type: 'CloseAbout' });
  };
  // As libadwaita's navigation view: Escape goes back first, then closes.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.key !== 'Escape') return;
    event.preventDefault();
    if (page === 'notice') setPage('legal');
    else if (page === 'legal') setPage('main');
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
        className={page === 'notice' ? 'dialog about-dialog about-notice' : 'dialog about-dialog'}
        role="dialog"
        aria-modal="true"
        aria-label={about.title}
        onKeyDown={onKeyDown}
      >
        {page !== 'main' ? (
          <>
            <header className="dialog-header">
              <button
                type="button"
                className="round-close"
                aria-label={about.back}
                title={about.back}
                onClick={() => setPage(page === 'notice' ? 'legal' : 'main')}
              >
                <Icon name="chevronLeft" />
              </button>
              <h2>{page === 'notice' && about.third_party ? about.third_party.title : about.legal}</h2>
              {closeButton}
            </header>
            {page === 'notice' && about.third_party ? (
              <SandboxedTextFrame title={about.third_party.title} src={about.third_party.url} />
            ) : (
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
                {about.third_party && (
                  <div className="boxed-list about-rows">
                    <button type="button" className="about-row" onClick={() => setPage('notice')}>
                      <span>{about.third_party.title}</span>
                      <Icon name="chevronRight" />
                    </button>
                  </div>
                )}
              </div>
            )}
          </>
        ) : (
          <div className="about-main">
            <div className="about-close">{closeButton}</div>
            <img className="about-icon" src={appIcon} alt="" width={128} height={128} draggable={false} />
            <h2 className="about-name">{about.name}</h2>
            <span className="about-version">{about.version}</span>
            <div className="boxed-list about-rows">
              <button type="button" className="about-row" onClick={() => setPage('legal')}>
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
