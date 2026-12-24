import { type KeyboardEvent, useEffect, useRef, useState } from 'react';

import type { Intent } from '../bindings/Intent';
import { t } from '../i18n/t';
import { Icon } from './Icon';

interface Props {
  showCc: boolean;
  showBcc: boolean;
  onToggleCc(on: boolean): void;
  onToggleBcc(on: boolean): void;
  /** Absent in a window of its own, which has no "Open in New Window". */
  onPopOut?(): void;
  send(intent: Intent): unknown;
}

/** GNOME's "Compose Options" menu (`build_composer_overflow`, decision 23):
 * when the window is narrow the composer header drops its title, the Send
 * label and the Help, Cc, Bcc and Open in New Window buttons, and these four
 * move here. Cc and Bcc are switches; Help opens the Compose topic. */
// eslint-disable-next-line max-lines-per-function
export function ComposeOptionsMenu({ showCc, showBcc, onToggleCc, onToggleBcc, onPopOut, send }: Props) {
  const [isOpen, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const label = t('Compose Options');
  const items = () => Array.from(list.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? []);
  useEffect(() => {
    if (isOpen) items()[0]?.focus();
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
      const all = items();
      const at = all.indexOf(document.activeElement as HTMLElement);
      all[(at + (event.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length]?.focus();
    }
  };
  const run = (action: () => void) => () => {
    setOpen(false);
    action();
  };
  return (
    <div
      className="composer-options-menu"
      onKeyDown={onKeyDown}
      onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && setOpen(false)}
    >
      <button
        ref={opener}
        type="button"
        className="composer-button"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={isOpen}
        onClick={() => setOpen(!isOpen)}
      >
        <Icon name="more" />
      </button>
      {isOpen && (
        <ul ref={list} className="composer-choices composer-options-choices" role="menu" aria-label={label}>
          <li role="none">
            <button type="button" role="menuitemcheckbox" aria-checked={showCc} onClick={run(() => onToggleCc(!showCc))}>
              {t('Cc')}
            </button>
          </li>
          <li role="none">
            <button type="button" role="menuitemcheckbox" aria-checked={showBcc} onClick={run(() => onToggleBcc(!showBcc))}>
              {t('Bcc')}
            </button>
          </li>
          {onPopOut && (
            <li role="none">
              <button type="button" role="menuitem" onClick={run(onPopOut)}>
                {t('Open in New Window')}
              </button>
            </li>
          )}
          <li role="none">
            <button type="button" role="menuitem" onClick={run(() => void send({ type: 'OpenHelp', topic: 'compose' }))}>
              {t('Help')}
            </button>
          </li>
        </ul>
      )}
    </div>
  );
}
