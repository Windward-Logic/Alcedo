import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { ActivityDto } from '../bindings/ActivityDto';
import type { LogEntryDto } from '../bindings/LogEntryDto';
import { Icon, type IconName } from './Icon';

interface Props {
  activity: ActivityDto;
  onClose(): void;
  onClear(): void;
  onCopy(): void;
  onSave(): void;
  onFilter(kind: number, on: boolean): void;
}

const CATEGORY_ICON: Record<LogEntryDto['category'], IconName> = {
  mail: 'mail',
  sync: 'refresh',
  account: 'account',
  contacts: 'contacts',
  other: 'file',
};

/** What happened since the app started, as GNOME's Activity dialog: Close,
 * Copy, Save… and Clear above, the filters, then the entries. Rust words
 * every label and decides what is listed; this only draws it. */
// eslint-disable-next-line max-lines-per-function
export function ActivityDialog({ activity, onClose, onClear, onCopy, onSave, onFilter }: Props) {
  const dialog = useRef<HTMLDivElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const before = document.activeElement;
    close.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);
  // On the document, not the dialog: Clear disables itself once it has
  // emptied the log, and a disabled button leaves the focus on the page. A
  // question over this dialog has taken the key before it gets here.
  useEffect(() => {
    const onEscape = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      event.preventDefault();
      onClose();
    };
    document.addEventListener('keydown', onEscape);
    return () => document.removeEventListener('keydown', onEscape);
  }, [onClose]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Tab') {
      // Tab stays inside the dialog.
      event.preventDefault();
      const stops = Array.from(dialog.current?.querySelectorAll<HTMLElement>('input, button:enabled') ?? []);
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };
  return (
    // A press on the dimmed page would take the focus away from the dialog.
    <div className="dialog-backdrop" onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}>
      <div className="dialog activity" role="dialog" aria-modal="true" aria-label={activity.title} ref={dialog} onKeyDown={onKeyDown}>
        <header className="activity-header">
          <button type="button" className="activity-close suggested" ref={close} onClick={onClose}>
            {activity.close_label}
          </button>
          <h2>{activity.title}</h2>
          <button type="button" className="activity-copy" title={activity.copy_tip} disabled={!activity.has_entries} onClick={onCopy}>
            {activity.copy_label}
          </button>
          <button type="button" className="activity-save" title={activity.save_tip} disabled={!activity.has_entries} onClick={onSave}>
            {activity.save_label}
          </button>
          <button type="button" className="activity-clear" title={activity.clear_tip} disabled={!activity.has_entries} onClick={onClear}>
            {activity.clear_label}
          </button>
        </header>
        <div className="activity-filters" role="group" aria-label={activity.filters_label}>
          {activity.filters.map((filter) => (
            <label key={filter.kind} className="activity-filter">
              <input type="checkbox" checked={filter.on} onChange={(event) => onFilter(filter.kind, event.target.checked)} />
              {filter.label}
            </label>
          ))}
        </div>
        {activity.placeholder ? (
          <div className="activity-empty">
            <h3>{activity.placeholder.title}</h3>
            <p>{activity.placeholder.text}</p>
          </div>
        ) : (
          <ul className="activity-list" aria-label={activity.list_label}>
            {activity.entries.map((entry) => (
              <ActivityRow key={entry.id} entry={entry} />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

/** One entry. One with technical detail (`debug`) opens to show it, as
 * GNOME's expander rows do. */
function ActivityRow({ entry }: { entry: LogEntryDto }) {
  const [open, setOpen] = useState(false);
  const failed = entry.outcome === 'failure';
  const expandable = entry.debug !== '';
  const text = (
    <>
      <Icon name={failed ? 'about' : CATEGORY_ICON[entry.category]} />
      <span className="activity-row-text">
        <span className="activity-row-title">{entry.title}</span>
        {entry.detail && <span className="activity-row-detail">{entry.detail}</span>}
      </span>
      <span className="activity-row-time">{entry.time}</span>
    </>
  );
  return (
    <li className={'activity-row ' + entry.outcome} title={entry.detail || undefined}>
      {expandable ? (
        <button type="button" className="activity-row-head" aria-expanded={open} onClick={() => setOpen(!open)}>
          {text}
          <Icon name={open ? 'chevronUp' : 'chevronDown'} />
        </button>
      ) : (
        <div className="activity-row-head">{text}</div>
      )}
      {open && <pre className="activity-row-debug">{entry.debug}</pre>}
    </li>
  );
}
