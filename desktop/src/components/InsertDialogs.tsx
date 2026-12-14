// GNOME's "Insert link" and "Insert table" questions from the compose
// toolbar. They only collect the answer; the composer makes the edit.
import { type FormEvent, type KeyboardEvent, type ReactNode, useEffect, useRef, useState } from 'react';

import { t } from '../i18n/t';

/** GNOME's spin button limits for a new table. */
export const TABLE_ROWS = { min: 1, max: 10, start: 3 };
export const TABLE_COLUMNS = { min: 1, max: 8, start: 3 };

export interface TableShape {
  rows: number;
  columns: number;
  header: boolean;
}

/** A small question with Cancel and Insert, the focus kept inside it. */
function InsertDialog({ title, canInsert, onCancel, onInsert, children }: { title: string; canInsert: boolean; onCancel(): void; onInsert(): void; children: ReactNode }) {
  const dialog = useRef<HTMLFormElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    dialog.current?.querySelector<HTMLElement>('input')?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      onCancel();
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(dialog.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };
  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (canInsert) onInsert();
  };
  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <form className="dialog insert-dialog" role="dialog" aria-modal="true" aria-labelledby="insert-title" ref={dialog} onKeyDown={onKeyDown} onSubmit={onSubmit}>
        <h2 id="insert-title">{title}</h2>
        {children}
        <div className="dialog-buttons">
          <button type="button" onClick={onCancel}>
            {t('Cancel')}
          </button>
          <button type="submit" className="suggested" disabled={!canInsert}>
            {t('Insert')}
          </button>
        </div>
      </form>
    </div>
  );
}

/** The address for a link; `onAnswer(null)` when cancelled. */
export function LinkDialog({ onAnswer }: { onAnswer(url: string | null): void }) {
  const [url, setUrl] = useState('');
  const trimmed = url.trim();
  return (
    <InsertDialog title={t('Insert link')} canInsert={trimmed !== ''} onCancel={() => onAnswer(null)} onInsert={() => onAnswer(trimmed)}>
      <input type="url" aria-label={t('Insert link')} placeholder={t('https://')} spellCheck={false} value={url} onChange={(event) => setUrl(event.target.value)} />
    </InsertDialog>
  );
}

const clamp = (value: number, { min, max }: { min: number; max: number }) => Math.min(max, Math.max(min, Math.round(value)));

/** How big a new table is; `onAnswer(null)` when cancelled. */
export function TableDialog({ onAnswer }: { onAnswer(shape: TableShape | null): void }) {
  const [rows, setRows] = useState(TABLE_ROWS.start);
  const [columns, setColumns] = useState(TABLE_COLUMNS.start);
  const [header, setHeader] = useState(true);
  const number = (label: string, value: number, limits: typeof TABLE_ROWS, set: (value: number) => void) => (
    <label className="insert-number">
      <span>{label}</span>
      <input
        type="number"
        min={limits.min}
        max={limits.max}
        value={value}
        onChange={(event) => {
          const typed = event.target.valueAsNumber;
          if (!Number.isNaN(typed)) set(clamp(typed, limits));
        }}
      />
    </label>
  );
  return (
    <InsertDialog title={t('Insert table')} canInsert onCancel={() => onAnswer(null)} onInsert={() => onAnswer({ rows, columns, header })}>
      {number(t('Rows'), rows, TABLE_ROWS, setRows)}
      {number(t('Columns'), columns, TABLE_COLUMNS, setColumns)}
      <label className="insert-check">
        <input type="checkbox" checked={header} onChange={(event) => setHeader(event.target.checked)} />
        <span>{t('Header row')}</span>
      </label>
    </InsertDialog>
  );
}
