// "Add to To": the whole address book to tick from, for when typing a name is
// not what the user wants. Rust lists and filters it and gives it out a page at
// a time; this holds only the ticks, the tab and the search text. What is
// ticked goes to the field as the same intents a suggestion uses.
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { RecipientPickerItemDto } from '../bindings/RecipientPickerItemDto';
import type { RecipientPickerTab } from '../bindings/RecipientPickerTab';
import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import { Icon } from './Icon';

interface Props {
  /** "To", "Cc" or "Bcc": names the dialog. */
  field: string;
  /** What was ticked, or `null` when cancelled. */
  onAnswer(picked: RecipientPickerItemDto[] | null): void;
}

/** Rows asked for at a time. */
export const PAGE_SIZE = 50;

const TABS: { tab: RecipientPickerTab; label: () => string; hint: () => string }[] = [
  { tab: 'all', label: () => t('All'), hint: () => t('All addresses') },
  { tab: 'contacts', label: () => t('Contacts'), hint: () => t('Saved contacts and groups') },
  { tab: 'sent', label: () => t('Sent'), hint: () => t('Addresses from sent messages') },
];

/** What a row stands for; two rows with the same key are the same pick. */
const keyOf = (item: RecipientPickerItemDto) =>
  item.kind.type === 'group' ? `group:${item.kind.group}` : `person:${item.kind.text.toLowerCase()}`;

interface Page {
  /** The tab and search text the rows answer. */
  asked: string;
  items: RecipientPickerItemDto[];
  total: number;
}

const NOTHING: Page = { asked: '', items: [], total: 0 };

// eslint-disable-next-line max-lines-per-function
export function RecipientPickerDialog({ field, onAnswer }: Props) {
  const ipc = useIpc();
  const [tab, setTab] = useState<RecipientPickerTab>('all');
  const [query, setQuery] = useState('');
  const [page, setPage] = useState<Page>(NOTHING);
  const [ticked, setTicked] = useState<Map<string, RecipientPickerItemDto>>(new Map());
  const dialog = useRef<HTMLDivElement>(null);
  const filter = useRef<HTMLInputElement>(null);
  const asking = `${tab}\u0000${query}`;
  const isLoading = page.asked !== asking;

  useEffect(() => {
    const before = document.activeElement;
    filter.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  useEffect(() => {
    let isStale = false;
    void ipc.recipientPicker(tab, query, 0, PAGE_SIZE).then((answer) => {
      if (!isStale) setPage({ asked: asking, items: answer.items, total: answer.total });
    });
    return () => {
      isStale = true;
    };
  }, [ipc, tab, query, asking]);

  const loadMore = () => {
    const from = page.items.length;
    void ipc.recipientPicker(tab, query, from, PAGE_SIZE).then((answer) => {
      setPage((now) => (now.asked === asking && now.items.length === from ? { ...now, items: [...now.items, ...answer.items], total: answer.total } : now));
    });
  };

  const toggle = (item: RecipientPickerItemDto) => {
    setTicked((now) => {
      const next = new Map(now);
      const key = keyOf(item);
      if (!next.delete(key)) next.set(key, item);
      return next;
    });
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onAnswer(null);
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(dialog.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  const count = ticked.size;
  const empty = tab === 'sent' ? t('No addresses in Sent yet') : query.trim() !== '' ? t('No matching addresses') : t('No contacts yet. Add someone or send a message.');
  const title = t('Add to {field}', { field });

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div className="dialog picker" role="dialog" aria-modal="true" aria-labelledby="recipient-picker-title" ref={dialog} onKeyDown={onKeyDown}>
        <header className="picker-header">
          <button type="button" onClick={() => onAnswer(null)}>
            {t('Cancel')}
          </button>
          <h2 id="recipient-picker-title">{title}</h2>
          <button type="button" className="suggested" disabled={count === 0} onClick={() => onAnswer([...ticked.values()])}>
            {count > 0 ? t('Add ({n})', { n: count }) : t('Add')}
          </button>
        </header>
        <input
          ref={filter}
          type="search"
          className="picker-filter"
          aria-label={t('Search contacts and addresses')}
          placeholder={t('Search contacts and addresses')}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <div className="picker-tabs" role="tablist">
          {TABS.map((entry) => (
            <button
              key={entry.tab}
              type="button"
              role="tab"
              aria-selected={entry.tab === tab}
              title={entry.hint()}
              onClick={() => setTab(entry.tab)}
            >
              {entry.label()}
            </button>
          ))}
        </div>
        {!isLoading && page.items.length === 0 ? (
          <div className="picker-empty">
            <span>{empty}</span>
          </div>
        ) : (
          <ul className="picker-list" role="listbox" aria-multiselectable="true" aria-label={title}>
            {page.items.map((item) => (
              <li key={keyOf(item)} className="picker-row" role="option" aria-selected={ticked.has(keyOf(item))} onClick={() => toggle(item)}>
                <input type="checkbox" tabIndex={-1} aria-hidden checked={ticked.has(keyOf(item))} readOnly />
                <Icon name={item.kind.type === 'group' ? 'group' : 'person'} />
                <span className="picker-row-text">
                  <span className="folder-name">{item.title}</span>
                  <span className="picker-row-subtitle">{item.subtitle}</span>
                </span>
              </li>
            ))}
            {page.items.length < page.total && (
              <li className="picker-more" role="presentation">
                <button type="button" onClick={loadMore}>
                  {t('Show more')}
                </button>
              </li>
            )}
          </ul>
        )}
      </div>
    </div>
  );
}
