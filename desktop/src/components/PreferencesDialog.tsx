import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import { AccountChip } from './AccountChip';
import { AccountSettingsPage } from './AccountSettingsPage';
import { Icon } from './Icon';
import { PreferencesGroups, PreferencesTabBar } from './PreferencesTabs';
import { DialogToast, useInOrder } from './rows';
import { SnippetEditor } from './SnippetEditor';

interface Props {
  preferences: PreferencesDto;
  /** Sends one intent to Rust; the window keeps them in order itself. */
  submit(intent: Intent): Promise<void>;
  /** Sends after the body being written in the main window (the removal of
   * an account, which moves its message). */
  sendAfterBody(intent: Intent): void;
  /** The editor's text size and spell checking, for the signature editor. */
  fontPx: number;
  spellCheck: boolean;
}

/** GNOME's Preferences dialog: its tabs (the bar at its foot, as GNOME's
 * narrow dialog shows it), the rows Rust lists for the shown tab, the
 * Accounts list, and the account page pushed over it (which hides the bar,
 * as a libadwaita subpage covers it). Give it the window's id as `key`. */
export function PreferencesDialog({ preferences, submit, sendAfterBody, fontPx, spellCheck }: Props) {
  const send = useInOrder(submit);
  const box = useRef<HTMLDivElement>(null);
  const { id, labels, page, tab, tabs } = preferences;
  const close = () => send({ type: 'ClosePreferences', id });
  const back = () => page && send({ type: 'LeaveAccountPage', page: page.id });

  // Where the keyboard was before the window opened, read while it first
  // draws: a page opened with it may take the keyboard before this window's
  // own effect runs (the sign-in banner's password).
  const [before] = useState(() => document.activeElement);
  useEffect(() => {
    if (!box.current?.contains(document.activeElement)) {
      box.current?.querySelector<HTMLElement>('.prefs-body button, .prefs-body input')?.focus();
    }
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, [before]);

  const onKeyDown = (event: KeyboardEvent) => {
    // A question over the page, or an open list, handles its own keys.
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      if (page) back();
      else close();
    } else if (event.key === 'Tab') {
      // Tab stays inside the window.
      event.preventDefault();
      const stops = Array.from(box.current?.querySelectorAll<HTMLElement>('input:enabled, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog prefs-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="prefs-title"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <header className="prefs-header">
          {page && (
            <button type="button" className="flat-round" aria-label={labels.back} title={labels.back} onClick={back}>
              <Icon name="chevronLeft" />
            </button>
          )}
          <h2 id="prefs-title">{page ? page.title : labels.title}</h2>
          <button type="button" className="round-close" aria-label={labels.close} title={labels.close} onClick={close}>
            <Icon name="close" />
          </button>
        </header>
        <div className="prefs-body">
          {page ? (
            <AccountSettingsPage
              key={page.id}
              page={page}
              question={preferences.question}
              removeQuestion={preferences.remove_question}
              send={send}
              sendAfterBody={sendAfterBody}
              fontPx={fontPx}
              spellCheck={spellCheck}
            />
          ) : tab === 'accounts' ? (
            <AccountsTab preferences={preferences} send={send} />
          ) : (
            <PreferencesGroups key={tab} preferences={preferences} send={send} />
          )}
        </div>
        {!page && tabs.length > 1 && (
          <PreferencesTabBar
            tabs={tabs}
            current={tab}
            onShow={(shown) => void send({ type: 'Preferences', id, action: { kind: 'show_tab', tab: shown } })}
          />
        )}
        <DialogToast toast={preferences.toast} />
        {preferences.snippet_dialog && (
          <SnippetEditor key={preferences.snippet_dialog.id} window={id} dialog={preferences.snippet_dialog} send={send} />
        )}
      </div>
    </div>
  );
}

/** The list of accounts and "Add Account", as GNOME's Accounts page. */
function AccountsTab({ preferences, send }: { preferences: PreferencesDto; send(intent: Intent): unknown }) {
  const { id, labels, accounts } = preferences;
  return (
    <div className="prefs-page">
      <section className="prefs-group">
        <h3 className="prefs-group-title">{labels.accounts}</h3>
        {labels.accounts_detail && <p className="prefs-group-detail">{labels.accounts_detail}</p>}
        {accounts.length > 0 && (
          <div className="boxed-list">
            {accounts.map((row) => (
              <button
                key={row.account}
                type="button"
                className="action-row"
                onClick={() => send({ type: 'ShowAccountPage', id, account: row.account })}
              >
                <AccountChip chip={row.chip} size={32} />
                <span className="row-text">
                  <span className="row-title">{row.title}</span>
                  <span className="row-detail">{row.subtitle}</span>
                </span>
                {row.needs_sign_in && (
                  <span className="row-warning">
                    <Icon name="warning" />
                  </span>
                )}
                <Icon name="chevronRight" />
              </button>
            ))}
          </div>
        )}
      </section>
      <section className="prefs-group">
        <div className="boxed-list">
          <button type="button" className="action-row" onClick={() => send({ type: 'OpenAddAccount' })}>
            <Icon name="add" />
            <span className="row-title">{labels.add_account}</span>
          </button>
        </div>
      </section>
    </div>
  );
}
