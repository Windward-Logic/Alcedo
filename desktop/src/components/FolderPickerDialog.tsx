import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { FolderPickerDto } from '../bindings/FolderPickerDto';
import type { PickerRowDto } from '../bindings/PickerRowDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';

interface Props {
  picker: FolderPickerDto;
  onFilter(query: string): void;
  onToggle(path: string): void;
  /** The chosen folder, or `null` when cancelled. */
  onAnswer(folder: number | null): void;
}

/** The row highlighted: its place, and the folder it stood for then. */
interface Highlight {
  index: number;
  id: number;
}

const isUsable = (row: PickerRowDto | undefined) => row !== undefined && row.id !== null && row.enabled;

/** Where the highlight is now. A recent folder is listed twice, so the place
 * counts first and the folder only when the rows have moved. */
function highlightedIndex(rows: PickerRowDto[], highlight: Highlight | null): number {
  if (!highlight) return -1;
  const there = rows[highlight.index];
  if (there?.id === highlight.id && isUsable(there)) return highlight.index;
  return rows.findIndex((row) => row.id === highlight.id && isUsable(row));
}

/** "Move to Folder" or "Copy to Folder". Give it the picker's id as `key`: the
 * filter text is held here while it is open. */
export function FolderPickerDialog({ picker, onFilter, onToggle, onAnswer }: Props) {
  const [query, setQuery] = useState(picker.query);
  const [highlight, setHighlight] = useState<Highlight | null>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const filter = useRef<HTMLInputElement>(null);
  const highlighted = highlightedIndex(picker.rows, highlight);
  const chosen = picker.rows[highlighted]?.id ?? null;

  useEffect(() => {
    const before = document.activeElement;
    filter.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  useEffect(() => {
    dialog.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest' });
  }, [highlighted]);

  const choose = (index: number) => {
    const id = picker.rows[index]?.id;
    if (id !== undefined && id !== null && isUsable(picker.rows[index])) setHighlight({ index, id });
  };

  const step = (direction: 1 | -1) => {
    const usable = picker.rows.flatMap((row, index) => (isUsable(row) ? [index] : []));
    const at = usable.indexOf(highlighted);
    const next = at < 0 ? usable[direction > 0 ? 0 : usable.length - 1] : usable[at + direction];
    if (next !== undefined) choose(next);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onAnswer(null);
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      step(event.key === 'ArrowDown' ? 1 : -1);
    } else if (event.key === 'Enter' && event.target === filter.current) {
      event.preventDefault();
      if (chosen !== null) onAnswer(chosen);
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(dialog.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog picker"
        role="dialog"
        aria-modal="true"
        aria-labelledby="picker-title"
        ref={dialog}
        onKeyDown={onKeyDown}
      >
        <header className="picker-header">
          <button type="button" onClick={() => onAnswer(null)}>
            {picker.cancel_label}
          </button>
          <h2 id="picker-title">{picker.title}</h2>
          <button type="button" className="suggested" disabled={chosen === null} onClick={() => onAnswer(chosen)}>
            {picker.accept_label}
          </button>
        </header>
        <input
          ref={filter}
          type="search"
          className="picker-filter"
          aria-label={picker.filter_label}
          placeholder={picker.filter_label}
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            onFilter(event.target.value);
          }}
        />
        {picker.rows.length === 0 ? (
          <div className="picker-empty">
            <strong>{picker.empty_title}</strong>
            <span>{picker.empty_detail}</span>
          </div>
        ) : (
          <ul className="picker-list" role="listbox" aria-label={picker.title}>
            {picker.rows.map((row, index) =>
              row.id === null ? (
                <li key={index} className="picker-heading" role="presentation">
                  {row.label}
                </li>
              ) : (
                <li
                  key={index}
                  className="picker-row"
                  role="option"
                  aria-selected={index === highlighted}
                  aria-disabled={!row.enabled}
                  style={{ paddingLeft: 8 + row.depth * 16 }}
                  onClick={() => choose(index)}
                  onDoubleClick={() => isUsable(row) && onAnswer(row.id)}
                >
                  <Disclosure row={row} onToggle={onToggle} />
                  {row.kind && <Icon name={row.kind} />}
                  <span className="folder-name">{row.label}</span>
                </li>
              ),
            )}
          </ul>
        )}
      </div>
    </div>
  );
}

function Disclosure({ row, onToggle }: { row: PickerRowDto; onToggle(path: string): void }) {
  const { path } = row;
  if (!row.has_children || path === null) return <span className="disclosure-space" />;
  return (
    <button
      type="button"
      className="disclosure"
      aria-label={
        row.expanded ? t('Collapse {name}', { name: row.label }) : t('Expand {name}', { name: row.label })
      }
      aria-expanded={row.expanded}
      onClick={(event) => {
        event.stopPropagation();
        onToggle(path);
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <Icon name={row.expanded ? 'chevronDown' : 'chevronRight'} />
    </button>
  );
}
