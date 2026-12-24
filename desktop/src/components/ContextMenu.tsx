import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';

import type { MenuDto } from '../bindings/MenuDto';
import type { MenuItemDto } from '../bindings/MenuItemDto';
import type { MenuSectionDto } from '../bindings/MenuSectionDto';
import { MENU_BUTTON_ATTRIBUTE } from './HeaderButtons';
import { Icon } from './Icon';

/** Where the pointer was when the menu was asked for. */
export interface Point {
  x: number;
  y: number;
}

interface Props {
  menu: MenuDto;
  at: Point;
  onRun(action: string): void;
  onClose(): void;
}

const EDGE = 4;

/** The corner the menu hangs from: the pointer, or the main menu button. */
function originOf(menu: MenuDto, at: Point): Point {
  if (menu.anchor === 'pointer') return at;
  const button = document.querySelector(`[${MENU_BUTTON_ATTRIBUTE}]`)?.getBoundingClientRect();
  return button ? { x: button.left, y: button.bottom + EDGE } : at;
}

/** The main menu and the right-click menus. Rust says what is in them and what
 * can be chosen; this only places them and moves between the items. */
// eslint-disable-next-line max-lines-per-function
export function ContextMenu({ menu, at, onRun, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  /** The item whose submenu shows, in place of the menu itself. */
  const [openId, setOpenId] = useState<string | null>(null);
  const opened = menu.sections.flatMap((section) => section.items).find((item) => item.action === openId);
  const sections = opened?.submenu ?? menu.sections;

  // Keep the whole menu inside the window.
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const { width, height } = element.getBoundingClientRect();
    const origin = originOf(menu, at);
    element.style.left = `${Math.max(EDGE, Math.min(origin.x, window.innerWidth - width - EDGE))}px`;
    element.style.top = `${Math.max(EDGE, Math.min(origin.y, window.innerHeight - height - EDGE))}px`;
  }, [at, menu, openId]);

  useEffect(() => {
    const before = document.activeElement;
    ref.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  // The menu keeps the keyboard when its items are swapped.
  const show = (id: string | null) => {
    setOpenId(id);
    ref.current?.focus();
  };

  const choose = (item: MenuItemDto) => (item.submenu ? show(item.action) : onRun(item.action));

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      onClose();
      return;
    }
    if (event.key === 'ArrowLeft' && opened) {
      event.preventDefault();
      show(null);
      return;
    }
    if (event.key === 'ArrowRight') {
      const action = (document.activeElement as HTMLElement | null)?.dataset.submenu;
      if (action) {
        event.preventDefault();
        show(action);
      }
      return;
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    event.preventDefault();
    const items = Array.from(ref.current?.querySelectorAll<HTMLButtonElement>('button:enabled') ?? []);
    if (items.length === 0) return;
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    const step = event.key === 'ArrowDown' ? 1 : -1;
    const next = current < 0 ? (step > 0 ? 0 : items.length - 1) : (current + step + items.length) % items.length;
    items[next]?.focus();
  };

  return (
    <div
      className="menu-backdrop"
      onMouseDown={(event) => event.target === event.currentTarget && onClose()}
      onContextMenu={(event) => event.preventDefault()}
    >
      <div className="menu" role="menu" tabIndex={-1} ref={ref} onKeyDown={onKeyDown}>
        {opened && (
          <button type="button" role="menuitem" className="menu-back" aria-label={menu.back_label} onClick={() => show(null)}>
            <Icon name="chevronLeft" />
            <span>{opened.label}</span>
          </button>
        )}
        {sections.map((section, index) => (
          <Section key={`${openId}:${index}`} section={section} onChoose={choose} />
        ))}
      </div>
    </div>
  );
}

function Section({ section, onChoose }: { section: MenuSectionDto; onChoose(item: MenuItemDto): void }) {
  const isSegmented = section.style === 'segmented';
  return (
    <div
      className={'menu-section' + (isSegmented ? ' segmented' : '')}
      role="group"
      aria-label={section.title ?? undefined}
    >
      {section.title && <div className="menu-title">{section.title}</div>}
      {section.items.map((item) => (
        <button
          key={item.action}
          type="button"
          role={item.checked === null ? 'menuitem' : isSegmented ? 'menuitemradio' : 'menuitemcheckbox'}
          aria-checked={item.checked ?? undefined}
          aria-haspopup={item.submenu ? 'menu' : undefined}
          data-submenu={item.submenu ? item.action : undefined}
          disabled={!item.enabled}
          onClick={() => onChoose(item)}
        >
          {item.checked !== null && !isSegmented && <span className="menu-check">{item.checked ? '✓' : ''}</span>}
          <span className="menu-label">{item.label}</span>
          {item.shortcut && <span className="menu-shortcut">{item.shortcut}</span>}
          {item.submenu && <Icon name="chevronRight" />}
        </button>
      ))}
    </div>
  );
}
