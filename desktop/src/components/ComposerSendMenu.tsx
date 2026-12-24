import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { MenuItemDto } from '../bindings/MenuItemDto';
import { t } from '../i18n/t';
import { Icon } from './Icon';
import './ComposerSendMenu.css';

interface Props {
  /** The extensions' other ways to send, as Rust lists them; never empty. */
  items: MenuItemDto[];
  /** An item was chosen, by its action. */
  onChoose(action: string): void;
}

/** The arrow beside Send with the extensions' other ways to send, as GNOME's
 * split Send button offers an extension's menu. Rust decides what an item
 * does; the composer shows this only while there are items. */
// eslint-disable-next-line max-lines-per-function
export function ComposerSendMenu({ items, onChoose }: Props) {
  const [isOpen, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const label = t('More send options');
  const buttons = () => Array.from(list.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
  useEffect(() => {
    if (isOpen) buttons()[0]?.focus();
  }, [isOpen]);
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
      const all = buttons();
      const at = all.indexOf(document.activeElement as HTMLElement);
      all[(at + (event.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length]?.focus();
    }
  };
  const choose = (action: string) => {
    setOpen(false);
    onChoose(action);
  };
  return (
    <div
      className="composer-send-menu"
      onKeyDown={onKeyDown}
      onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && setOpen(false)}
    >
      <button
        ref={opener}
        type="button"
        className="composer-send-more"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={isOpen}
        onClick={() => setOpen(!isOpen)}
      >
        <Icon name="chevronDown" />
      </button>
      {isOpen && (
        <ul ref={list} className="composer-choices composer-send-choices" role="menu" aria-label={label}>
          {items.map((item) => (
            <li key={item.action} role="none">
              <button
                type="button"
                role="menuitem"
                disabled={!item.enabled}
                onClick={() => choose(item.action)}
              >
                {item.label}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
