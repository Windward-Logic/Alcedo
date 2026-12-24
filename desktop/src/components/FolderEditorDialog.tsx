import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { EditorRowDto } from '../bindings/EditorRowDto';
import type { FolderEditorDto } from '../bindings/FolderEditorDto';
import { FolderDisclosure } from './FolderDisclosure';
import { FolderIcon } from './FolderIcon';

interface Props {
  editor: FolderEditorDto;
  onToggle(path: string): void;
  /** Create or Save with the name and place, or `null` when cancelled. */
  onAnswer(answer: { name: string; parent: number | null } | null): void;
}

/** "New Folder" or "Edit Folder". Give it the dialog's id as `key`: the typed
 * name and the chosen place are held here while it is open. */
// eslint-disable-next-line max-lines-per-function
export function FolderEditorDialog({ editor, onToggle, onAnswer }: Props) {
  const [name, setName] = useState(editor.name);
  const [location, setLocation] = useState(editor.location);
  const dialog = useRef<HTMLDivElement>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const isNameBlank = name.trim() === '';

  useEffect(() => {
    const before = document.activeElement;
    nameField.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  useEffect(() => {
    dialog.current?.querySelector('[aria-selected="true"]')?.scrollIntoView?.({ block: 'nearest' });
  }, [location]);

  const submit = () => {
    if (!isNameBlank) onAnswer({ name, parent: location });
  };

  const step = (direction: 1 | -1) => {
    const at = editor.rows.findIndex((row) => row.id === location);
    const next = editor.rows[at < 0 ? 0 : at + direction];
    if (next) setLocation(next.id);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    const inList = (event.target as HTMLElement).getAttribute('role') === 'listbox';
    if (event.key === 'Escape') {
      event.preventDefault();
      onAnswer(null);
    } else if (inList && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      event.preventDefault();
      step(event.key === 'ArrowDown' ? 1 : -1);
    } else if (event.key === 'Enter' && (inList || event.target === nameField.current)) {
      event.preventDefault();
      submit();
    } else if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(
        dialog.current?.querySelectorAll<HTMLElement>('input, button:enabled, [role="listbox"]') ?? [],
      );
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return (
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div
        className="dialog picker folder-editor"
        role="dialog"
        aria-modal="true"
        aria-labelledby="folder-editor-title"
        ref={dialog}
        onKeyDown={onKeyDown}
      >
        <header className="picker-header">
          <button type="button" onClick={() => onAnswer(null)}>
            {editor.cancel_label}
          </button>
          <h2 id="folder-editor-title">{editor.title}</h2>
          <button type="button" className="suggested" disabled={isNameBlank} onClick={submit}>
            {editor.accept_label}
          </button>
        </header>
        <label className="name-field">
          <span>{editor.name_label}</span>
          <input ref={nameField} type="text" value={name} onChange={(event) => setName(event.target.value)} />
        </label>
        {editor.details.length > 0 && (
          <dl className="folder-details">
            {editor.details.map((detail) => (
              <div key={detail.label}>
                <dt>{detail.label}</dt>
                <dd>{detail.value}</dd>
              </div>
            ))}
          </dl>
        )}
        <div className="location-label">{editor.location_label}</div>
        <ul className="picker-list" role="listbox" aria-label={editor.location_label} tabIndex={0}>
          {editor.rows.map((row) => (
            <LocationRow
              key={row.id ?? 'root'}
              row={row}
              selected={row.id === location}
              onSelect={() => setLocation(row.id)}
              onToggle={onToggle}
            />
          ))}
        </ul>
        {editor.error && (
          <div className="dialog-error" role="alert">
            {editor.error}
          </div>
        )}
      </div>
    </div>
  );
}

function LocationRow({
  row,
  selected,
  onSelect,
  onToggle,
}: {
  row: EditorRowDto;
  selected: boolean;
  onSelect(): void;
  onToggle(path: string): void;
}) {
  return (
    <li
      className={'picker-row' + (row.id === null ? ' account-root' : '')}
      role="option"
      aria-selected={selected}
      style={{ paddingLeft: 8 + row.depth * 16 }}
      onClick={onSelect}
    >
      {row.id !== null && <FolderDisclosure row={row} onToggle={onToggle} />}
      {row.kind && <FolderIcon kind={row.kind} />}
      <span className="folder-name">{row.label}</span>
    </li>
  );
}
