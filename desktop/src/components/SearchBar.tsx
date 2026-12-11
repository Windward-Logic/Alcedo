import { useEffect, useRef, type KeyboardEvent } from 'react';

import type { Intent } from '../bindings/Intent';
import type { SearchDto } from '../bindings/SearchDto';
import type { SearchFilter } from '../bindings/SearchFilter';
import type { SearchScope } from '../bindings/SearchScope';
import type { ViewKey } from '../bindings/ViewKey';
import { t } from '../i18n/t';
import { useSearchField, type SearchField } from '../state/useSearchField';
import { Icon, type IconName } from './Icon';

interface Props {
  search: SearchDto | null;
  view: ViewKey;
  /** Grows when Rust asks for the keyboard in the field. */
  focusRequest: number;
  send(intent: Intent): void;
}

/** The search field over the list and, while searching, its filters. Rust
 * reads the query; nothing here knows its operators. */
export function SearchBar({ search, view, focusRequest, send }: Props) {
  const field = useSearchField(search, view, send);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (focusRequest === 0) return;
    input.current?.focus();
    input.current?.select();
  }, [focusRequest]);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Enter') field.submit();
    if (event.key === 'Escape') {
      event.preventDefault();
      field.submit({ text: '' });
    }
  };

  return (
    <div className="search" role="search">
      <div className="search-field">
        <Icon name="search" />
        <input
          ref={input}
          type="text"
          aria-label={t('Search')}
          placeholder={t('Search')}
          spellCheck={false}
          autoComplete="off"
          maxLength={1000}
          value={field.text}
          onChange={(event) => field.type(event.target.value)}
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
      </div>
      {search && <Filters search={search} submit={field.submit} />}
    </div>
  );
}

const FILTERS: { filter: SearchFilter; icon: IconName; label: () => string }[] = [
  { filter: 'unread', icon: 'mail', label: () => t('Unread') },
  { filter: 'starred', icon: 'star', label: () => t('Starred') },
  { filter: 'attachment', icon: 'attachment', label: () => t('Has attachment') },
];

function Filters({ search, submit }: { search: SearchDto; submit: SearchField['submit'] }) {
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
    </div>
  );
}
