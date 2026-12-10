import { type KeyboardEvent, useEffect, useLayoutEffect, useRef } from 'react';

import type { MenuDto } from '../bindings/MenuDto';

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

/** The right-click menu of a message row or a folder. Rust says what is in it
 * and what can be chosen; this only places it and moves between the items. */
export function ContextMenu({ menu, at, onRun, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);

  // Keep the whole menu inside the window.
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const { width, height } = element.getBoundingClientRect();
    element.style.left = `${Math.max(EDGE, Math.min(at.x, window.innerWidth - width - EDGE))}px`;
    element.style.top = `${Math.max(EDGE, Math.min(at.y, window.innerHeight - height - EDGE))}px`;
  }, [at, menu]);

  useEffect(() => {
    const before = document.activeElement;
    ref.current?.focus();
    return () => {
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, []);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      onClose();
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
        {menu.sections.map((section, index) => (
          <div key={index} className="menu-section" role="group">
            {section.map((item) => (
              <button
                key={item.action}
                type="button"
                role={item.checked === null ? 'menuitem' : 'menuitemcheckbox'}
                aria-checked={item.checked ?? undefined}
                disabled={!item.enabled}
                onClick={() => onRun(item.action)}
              >
                {item.checked !== null && <span className="menu-check">{item.checked ? '✓' : ''}</span>}
                {item.label}
              </button>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}
