import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';

import type { Intent } from '../bindings/Intent';
import type { MenuItemDto } from '../bindings/MenuItemDto';
import type { SearchDto } from '../bindings/SearchDto';
import type { SearchFilter } from '../bindings/SearchFilter';
import type { SearchScope } from '../bindings/SearchScope';
import type { ViewKey } from '../bindings/ViewKey';
import { t } from '../i18n/t';
import { SEARCH_SCOPE_ATTRIBUTE } from '../state/shortcuts';
import { useSearchField, type SearchField } from '../state/useSearchField';
import { useSearchSuggestions } from '../state/useSearchSuggestions';
import { ContextMenu, type Point } from './ContextMenu';
import { HelpButton } from './HelpButton';
import { Icon, type IconName } from './Icon';
import { SearchSuggestions, SUGGESTION_LIST_ID, suggestionId } from './SearchSuggestions';
import { CenteredTitleBar } from './TitleBar';
import './SearchBar.css';

interface Props {
  search: SearchDto | null;
  view: ViewKey;
  /** Grows when Rust asks for the keyboard in the field. */
  focusRequest: number;
  /** Select the field's text with it, rather than put the cursor at the end. */
  selectOnFocus: boolean;
  send(intent: Intent): void;
  /** Runs an item of the save menu. */
  onRun(action: string): void;
  /** The list's buttons left of the field, and right of it before the "?". */
  start?: ReactNode;
  end?: ReactNode;
}

/** The search field over the list and, while searching, its filters. Rust
 * reads the query; nothing here knows its operators. */
// eslint-disable-next-line max-lines-per-function
export function SearchBar({ search, view, focusRequest, selectOnFocus, send, onRun, start, end }: Props) {
  const field = useSearchField(search, view, send);
  const input = useRef<HTMLInputElement>(null);
  const [cursor, setCursor] = useState(0);
  const [isFocused, setFocused] = useState(false);
  // Where a picked suggestion wants the cursor, once its text is in the field.
  // A new object for every pick, so the same place twice still moves it there.
  const [picked, setPicked] = useState<{ cursor: number } | null>(null);
  const suggestions = useSearchSuggestions(field.text, cursor, isFocused, (suggestion) => {
    setPicked({ cursor: suggestion.cursor });
    setCursor(suggestion.cursor);
    field.type(suggestion.query);
  });
  const isOpen = suggestions.items.length > 0;

  useLayoutEffect(() => {
    if (picked) input.current?.setSelectionRange(picked.cursor, picked.cursor);
  }, [picked]);

  const readCursor = (element: HTMLInputElement) => setCursor(element.selectionEnd ?? element.value.length);

  useEffect(() => {
    const element = input.current;
    if (focusRequest === 0 || !element) return;
    element.focus();
    if (selectOnFocus) element.select();
    else element.setSelectionRange(element.value.length, element.value.length);
    // Once per request: the flag is only read along with it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusRequest]);

  const onKeyDown = (event: KeyboardEvent) => {
    if (suggestions.onKey(event)) return;
    if (event.key === 'Enter') field.submit();
    if (event.key === 'Escape') {
      event.preventDefault();
      field.submit({ text: '' });
    }
  };

  return (
    <div className="search" role="search">
      <CenteredTitleBar
        className="search-row"
        start={start}
        end={
          <>
            {end}
            <HelpButton topic="search" label={t('Help')} className="search-help" send={send} />
          </>
        }
      >
        <div className="search-field">
          <Icon name="search" />
          <input
            ref={input}
            type="text"
            {...{ [SEARCH_SCOPE_ATTRIBUTE]: true }}
            aria-label={t('Search')}
            placeholder={t('Search')}
            spellCheck={false}
            autoComplete="off"
            maxLength={1000}
            value={field.text}
            role="combobox"
            aria-autocomplete="list"
            aria-expanded={isOpen}
            aria-controls={isOpen ? SUGGESTION_LIST_ID : undefined}
            aria-activedescendant={suggestions.highlighted >= 0 && isOpen ? suggestionId(suggestions.highlighted) : undefined}
            onChange={(event) => {
              readCursor(event.target);
              field.type(event.target.value);
            }}
            onSelect={(event) => readCursor(event.currentTarget)}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            onKeyDown={onKeyDown}
          />
          {field.text && (
            <button
              type="button"
              className="search-clear"
              aria-label={t('Clear search')}
              onClick={() => {
                field.submit({ text: '' });
                input.current?.focus();
              }}
            >
              <Icon name="close" />
            </button>
          )}
          {isOpen && (
            <SearchSuggestions items={suggestions.items} highlighted={suggestions.highlighted} onPick={suggestions.pick} />
          )}
        </div>
      </CenteredTitleBar>
      {search && <Filters search={search} submit={field.submit} send={send} onRun={onRun} />}
    </div>
  );
}

const FILTERS: { filter: SearchFilter; icon: IconName; label: () => string }[] = [
  { filter: 'unread', icon: 'mail', label: () => t('Unread') },
  { filter: 'starred', icon: 'star', label: () => t('Starred') },
  { filter: 'attachment', icon: 'attachment', label: () => t('Has attachment') },
];

function Filters({
  search,
  submit,
  send,
  onRun,
}: {
  search: SearchDto;
  submit: SearchField['submit'];
  send(intent: Intent): void;
  onRun(action: string): void;
}) {
  const scopes: { scope: SearchScope; label: string; title: string }[] = [
    { scope: 'current', label: search.here_label, title: t('Search this folder') },
    { scope: 'all', label: t('All mail'), title: t('Search all folders') },
  ];
  return (
    <div className="search-filters" role="toolbar" aria-label={t('Search filters')}>
      <div className="search-group">
        {scopes.map(({ scope, label, title }) => (
          <button
            key={scope}
            type="button"
            className="search-scope"
            aria-pressed={search.scope === scope}
            disabled={search.folder_in_query}
            title={search.folder_in_query ? t('Folder is set in the search query') : title}
            onClick={() => submit({ scope })}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="search-group">
        {FILTERS.map(({ filter, icon, label }) => (
          <button
            key={filter}
            type="button"
            className="search-toggle"
            aria-label={label()}
            title={label()}
            aria-pressed={search[filter]}
            onClick={() => submit({ filter: { filter, on: !search[filter] } })}
          >
            <Icon name={icon} />
          </button>
        ))}
      </div>
      <HelpButton topic="search" label={t('Help')} className="search-help" send={send} />
      <SaveMenu items={search.save_items} onRun={onRun} />
    </div>
  );
}

/** GNOME's "Save" menu button: nothing until an extension offers to save the
 * search. Rust says what is in it. */
function SaveMenu({ items, onRun }: { items: MenuItemDto[]; onRun(action: string): void }) {
  const [at, setAt] = useState<Point | null>(null);
  if (items.length === 0) return null;
  return (
    <>
      <button
        type="button"
        className="search-scope search-save"
        title={t('Save search')}
        aria-haspopup="menu"
        aria-expanded={at !== null}
        onClick={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          setAt({ x: box.left, y: box.bottom });
        }}
      >
        {t('Save')}
      </button>
      {at && (
        // The open menu keeps its keys from the window's shortcuts.
        <div style={{ display: 'contents' }} onKeyDown={(event) => event.stopPropagation()}>
          <ContextMenu
            menu={{ anchor: 'pointer', back_label: t('Back'), sections: [{ title: null, style: 'list', items }] }}
            at={at}
            onRun={(action) => {
              setAt(null);
              onRun(action);
            }}
            onClose={() => setAt(null)}
          />
        </div>
      )}
    </>
  );
}
