import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { Intent } from '../bindings/Intent';
import type { ReaderOptionDto } from '../bindings/ReaderOptionDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';
import './ReaderOptionsMenu.css';

interface Props {
  options: ReaderOptionDto[];
  /** The message these belong to, for the intents they send. */
  message: number;
  send(intent: Intent): void;
}

/** The ⋮ "Message Options" menu (GNOME 90): View Source and Save to File…. Rust
 * lists the items and says which are on; choosing one sends its action. */
// eslint-disable-next-line max-lines-per-function
export function ReaderOptionsMenu({ options, message, send }: Props) {
  const [isOpen, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const label = t('Message Options');
  const items = () => Array.from(list.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? []);
  useEffect(() => {
    if (isOpen) items()[0]?.focus();
  }, [isOpen]);
  if (options.length === 0) return null;
  const close = () => {
    setOpen(false);
    opener.current?.focus();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (!isOpen) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const all = items();
      const at = all.indexOf(document.activeElement as HTMLElement);
      all[(at + (event.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length]?.focus();
    }
  };
  const choose = (option: ReaderOptionDto) => {
    setOpen(false);
    send({ type: 'Message', id: message, action: option.action });
  };
  return (
    <div
      className="reader-options"
      onKeyDown={onKeyDown}
      onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && setOpen(false)}
    >
      <button
        ref={opener}
        type="button"
        className="reader-options-button"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={isOpen}
        onClick={() => setOpen(!isOpen)}
      >
        <Icon name="more" />
      </button>
      {isOpen && (
        <ul ref={list} className="reader-options-list" role="menu" aria-label={label}>
          {options.map((option) => (
            <li key={option.label} role="none">
              <button type="button" role="menuitem" disabled={!option.is_enabled} onClick={() => choose(option)}>
                {option.label}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
