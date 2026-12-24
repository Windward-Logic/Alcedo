import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import type { PreferencesSearchDto } from '../bindings/PreferencesSearchDto';
import type { RevealDto } from '../bindings/RevealDto';
import { ExtensionGroups } from '../extension/ExtensionGroups';
import { ExtensionPage } from '../extension/ExtensionPage';
import { AccountChip } from './AccountChip';
import { AccountSettingsPage } from './AccountSettingsPage';
import { Icon } from './Icon';
import { KeyboardTab, RESTORE_ROW_ATTRIBUTE, SHORTCUT_ROW_ATTRIBUTE } from './KeyboardTab';
import { GroupHelp, PreferencesGroups, PreferencesTabBar } from './PreferencesTabs';
import { DialogToast, useInOrder } from './rows';
import { SnippetEditor } from './SnippetEditor';
import { SNIPPETS_GROUP_ATTRIBUTE } from './SnippetsGroup';

/** The attribute of an account's row and of "Add Account", for a search
 * result to find. */
const ACCOUNT_ROW_ATTRIBUTE = 'data-account-row';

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
// eslint-disable-next-line max-lines-per-function
export function PreferencesDialog({ preferences, submit, sendAfterBody, fontPx, spellCheck }: Props) {
  const send = useInOrder(submit);
  const box = useRef<HTMLDivElement>(null);
  const { id, labels, page, tab, tabs, search, reveal } = preferences;
  const extensionTabs = preferences.extension_tabs;
  const extensionTab = extensionTabs.find((each) => each.id === preferences.extension_tab) ?? null;
  const close = () => send({ type: 'ClosePreferences', id });
  const back = () => page && send({ type: 'LeaveAccountPage', page: page.id });
  // Whether the search field shows (libadwaita's search mode). What it finds
  // is Rust's.
  const [searching, setSearching] = useState(false);
  const [query, setQuery] = useState('');
  const searchField = useRef<HTMLInputElement>(null);
  const typeQuery = (text: string) => {
    setQuery(text);
    void send({ type: 'Preferences', id, action: { kind: 'search', query: text } });
  };
  const startSearch = () => {
    setSearching(true);
    searchField.current?.focus();
  };
  const stopSearch = () => {
    setSearching(false);
    if (query !== '') typeQuery('');
  };
  useEffect(() => {
    if (searching) searchField.current?.focus();
  }, [searching]);
  // A result opened: the search has ended in Rust; show its row.
  const revealed = useRef(reveal?.number ?? 0);
  useEffect(() => {
    if (!reveal || reveal.number === revealed.current) return;
    revealed.current = reveal.number;
    setSearching(false);
    setQuery('');
    revealRow(box.current, preferences, reveal);
  }, [reveal, preferences]);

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
    if (event.key === 'f' && event.ctrlKey && !event.altKey && !event.metaKey && !page) {
      event.preventDefault();
      startSearch();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      if (page) back();
      else if (searching) stopSearch();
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
          {page ? (
            <button type="button" className="flat-round" aria-label={labels.back} title={labels.back} onClick={back}>
              <Icon name="chevronLeft" />
            </button>
          ) : (
            <button
              type="button"
              className="flat-round prefs-search-toggle"
              aria-label={labels.search}
              title={labels.search}
              aria-pressed={searching}
              onClick={() => (searching ? stopSearch() : startSearch())}
            >
              <Icon name="search" />
            </button>
          )}
          {searching && !page ? (
            <label className="prefs-search-field">
              <Icon name="search" />
              <input ref={searchField} type="search" aria-label={labels.search} value={query} onChange={(event) => typeQuery(event.target.value)} />
            </label>
          ) : (
            <h2 id="prefs-title">{page ? page.title : labels.title}</h2>
          )}
          <button type="button" className="round-close" aria-label={labels.close} title={labels.close} onClick={close}>
            <Icon name="close" />
          </button>
        </header>
        <div className="prefs-body">
          {search && !page ? (
            <SearchResults search={search} labels={labels} onOpen={(result) => send({ type: 'Preferences', id, action: { kind: 'open_search_result', result } })} />
          ) : page ? (
            <AccountSettingsPage
              key={page.id}
              page={page}
              question={preferences.question}
              removeQuestion={preferences.remove_question}
              send={send}
              sendAfterBody={sendAfterBody}
              fontPx={fontPx}
              spellCheck={spellCheck}
              helpLabel={labels.help}
            />
          ) : extensionTab ? (
            <ExtensionPage
              key={extensionTab.id}
              extension={extensionTab.extension}
              page={extensionTab.page}
              focus={preferences.extension_focus}
            />
          ) : tab === 'accounts' ? (
            <AccountsTab preferences={preferences} send={send} />
          ) : tab === 'keyboard' && preferences.keyboard ? (
            <KeyboardTab id={id} keyboard={preferences.keyboard} helpLabel={labels.help} send={send} />
          ) : (
            <PreferencesGroups key={tab} preferences={preferences} send={send}>
              {/* Rust lists only the shown tab's groups, so no tab is named here. */}
              <ExtensionGroups groups={preferences.extension_groups} />
            </PreferencesGroups>
          )}
        </div>
        {!page && !search && tabs.length + extensionTabs.length > 1 && (
          <PreferencesTabBar
            tabs={tabs}
            current={tab}
            onShow={(shown) => void send({ type: 'Preferences', id, action: { kind: 'show_tab', tab: shown } })}
            extensionTabs={extensionTabs}
            currentExtension={extensionTab?.id ?? null}
            onShowExtension={(shown) => void send({ type: 'Preferences', id, action: { kind: 'show_extension_tab', id: shown } })}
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
        <div className="prefs-group-header">
          <h3 className="prefs-group-title">{labels.accounts}</h3>
          <GroupHelp topic="accounts" label={labels.help} send={send} />
        </div>
        {labels.accounts_detail && <p className="prefs-group-detail">{labels.accounts_detail}</p>}
        {accounts.length > 0 && (
          <div className="boxed-list">
            {accounts.map((row) => (
              <button
                key={row.account}
                type="button"
                className="action-row"
                {...{ [ACCOUNT_ROW_ATTRIBUTE]: row.account }}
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
          <button type="button" className="action-row" {...{ [ACCOUNT_ROW_ATTRIBUTE]: '' }} onClick={() => send({ type: 'OpenAddAccount' })}>
            <Icon name="add" />
            <span className="row-title">{labels.add_account}</span>
          </button>
        </div>
      </section>
    </div>
  );
}

/** libadwaita's search page: the rows found, each with where it is, or "No
 * Results Found". */
function SearchResults({ search, labels, onOpen }: { search: PreferencesSearchDto; labels: PreferencesDto['labels']; onOpen(result: number): void }) {
  if (search.results.length === 0) {
    return (
      <div className="prefs-search-empty" role="status">
        <Icon name="search" />
        <h3>{labels.no_results}</h3>
        <p>{labels.no_results_detail}</p>
      </div>
    );
  }
  return (
    <div className="prefs-page prefs-search-results">
      <div className="boxed-list">
        {search.results.map((result, at) => (
          <button key={at} type="button" className="action-row" onClick={() => onOpen(at)}>
            <span className="row-text">
              <span className="row-title">{result.title}</span>
              <span className="row-detail">{result.path}</span>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

/** Scroll to the row a search result opened and give it the keyboard. A
 * settings row is found by its place in Rust's groups (the tab draws the
 * groups in that order); the other rows carry an attribute. */
function revealRow(box: HTMLElement | null, preferences: PreferencesDto, reveal: RevealDto) {
  if (!box) return;
  const target = reveal.target;
  let row: Element | null | undefined;
  switch (target.kind) {
    case 'row': {
      const groups = preferences.groups;
      const group = groups.findIndex((each) => each.rows.some((r) => r.id === target.row));
      const at = group < 0 ? -1 : (groups[group]?.rows.findIndex((r) => r.id === target.row) ?? -1);
      row = box.querySelectorAll('.prefs-page > .prefs-group')[group]?.querySelector('.boxed-list')?.children[at];
      break;
    }
    case 'account':
      row = box.querySelector(`[${ACCOUNT_ROW_ATTRIBUTE}="${CSS.escape(target.account)}"]`);
      break;
    case 'add_account':
      row = box.querySelector(`[${ACCOUNT_ROW_ATTRIBUTE}=""]`);
      break;
    case 'shortcut':
      row = box.querySelector(`[${SHORTCUT_ROW_ATTRIBUTE}="${CSS.escape(target.action)}"]`);
      break;
    case 'restore_shortcuts':
      row = box.querySelector(`[${RESTORE_ROW_ATTRIBUTE}]`);
      break;
    // The Snippets group comes after the tab's other groups, and an
    // extension's groups may follow it; "Add Snippet" ends its list.
    case 'snippet':
    case 'add_snippet': {
      const list = box.querySelector(`[${SNIPPETS_GROUP_ATTRIBUTE}] .boxed-list`);
      const at = target.kind === 'snippet' ? (preferences.snippets?.rows.findIndex((r) => r.snippet === target.snippet) ?? -1) : -1;
      row = target.kind === 'snippet' ? list?.children[at] : list?.lastElementChild;
      break;
    }
    default: {
      const unknown: never = target;
      return unknown;
    }
  }
  if (!(row instanceof HTMLElement)) return;
  row.scrollIntoView({ block: 'center' });
  const focusable = row.matches('button, input') ? row : row.querySelector<HTMLElement>('button:enabled, input:enabled');
  focusable?.focus();
}
