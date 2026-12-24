// The command palette. Rust ranks the rows and says what each runs; this keeps
// the field, the highlighted row and the keys that move it.
import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';

import type { PaletteDto } from '../bindings/PaletteDto';
import type { PaletteRowDto } from '../bindings/PaletteRowDto';
import { SEARCH_SCOPE_ATTRIBUTE } from '../state/shortcuts';
import { Icon } from './Icon';

interface Props {
  palette: PaletteDto;
  onFilter(query: string): void;
  onRun(action: string): void;
  onClose(): void;
}

/** The next row that can be chosen from `from`, going `step` and wrapping. */
function nextEnabled(rows: PaletteRowDto[], from: number, step: 1 | -1): number {
  for (let moved = 1; moved <= rows.length; moved += 1) {
    const index = (from + step * moved + rows.length * moved) % rows.length;
    if (rows[index]?.enabled) return index;
  }
  return from;
}

// eslint-disable-next-line max-lines-per-function
export function CommandPalette({ palette, onFilter, onRun, onClose }: Props) {
  const [query, setQuery] = useState(palette.query);
  const { rows } = palette;
  // The highlight belongs to one set of rows; new rows start at the first one
  // that can be chosen.
  const [picked, setPicked] = useState<{ rows: PaletteRowDto[]; index: number } | null>(null);
  const highlighted = picked?.rows === rows ? picked.index : nextEnabled(rows, -1, 1);
  const input = useRef<HTMLInputElement>(null);
  const listId = useId();
  const rowId = (index: number) => `${listId}-${index}`;

  useEffect(() => {
    const before = document.activeElement;
    input.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  useEffect(() => {
    document.getElementById(`${listId}-${highlighted}`)?.scrollIntoView?.({ block: 'nearest' });
  }, [highlighted, listId]);

  const run = (row: PaletteRowDto | undefined) => {
    if (row?.enabled) onRun(row.action);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onClose();
    } else if (event.key === 'Enter') {
      event.preventDefault();
      run(rows[highlighted]);
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      setPicked({ rows, index: nextEnabled(rows, highlighted, event.key === 'ArrowDown' ? 1 : -1) });
    } else if (event.key === 'Tab') {
      event.preventDefault();
    }
  };

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div className="palette" role="dialog" aria-modal="true" aria-label={palette.title}>
        <div className="palette-field">
          <Icon name="search" />
          <input
            ref={input}
            type="text"
            {...{ [SEARCH_SCOPE_ATTRIBUTE]: true }}
            role="combobox"
            aria-label={palette.filter_label}
            aria-expanded="true"
            aria-controls={listId}
            aria-activedescendant={rows[highlighted] ? rowId(highlighted) : undefined}
            placeholder={palette.placeholder}
            spellCheck={false}
            autoComplete="off"
            maxLength={200}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              onFilter(event.target.value);
            }}
            onKeyDown={onKeyDown}
          />
        </div>
        {rows.length === 0 && <p className="palette-empty">{palette.empty_title}</p>}
        <ul className="palette-rows" id={listId} role="listbox" aria-label={palette.title}>
          {rows.map((row, index) => (
            <li
              key={`${row.action}:${row.subtitle}:${index}`}
              id={rowId(index)}
              role="option"
              aria-selected={index === highlighted}
              aria-disabled={!row.enabled}
              onClick={() => run(row)}
              // Keeps the keyboard in the field.
              onMouseDown={(event) => event.preventDefault()}
            >
              <Icon name={row.icon} />
              <span className="palette-text">
                <span className="palette-label">{row.label}</span>
                <span className="palette-subtitle">{row.subtitle}</span>
              </span>
              <span className="palette-keys">
                {row.keys.map((key, part) => (
                  <kbd key={part}>{key}</kbd>
                ))}
              </span>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}
