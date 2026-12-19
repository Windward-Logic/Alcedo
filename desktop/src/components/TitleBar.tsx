// The window's own title bar, as GNOME's header bars: the top row of a page
// moves the window and ends in its buttons. Only where Rust says the page
// draws them (Linux); elsewhere the system's bar does it all.
import type { MouseEvent, ReactNode } from 'react';

import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import type { WindowAction, WindowButton } from '../ipc/types';
import { OwnWindowContext, useOwnWindow, useWatchedWindow } from '../windowFrame';
import './TitleBar.css';

/** How far the pointer goes before a press becomes a move of the window, so a
 * double click is still one (GTK's own drag threshold). */
const DRAG_THRESHOLD_PX = 8;

/** What takes its own clicks, with what the bar's buttons open over the page;
 * the rest of the bar is the window's handle. */
const CONTROLS = 'button, input, select, textarea, a, label, [role="button"], [role="menu"], [data-popup]';

/** Gives a window's page its frame. Around everything a window shows. */
export function WindowFrameProvider({ children }: { children: ReactNode }) {
  return <OwnWindowContext value={useWatchedWindow(useIpc())}>{children}</OwnWindowContext>;
}

/** Handlers that make an element the window's handle: drag to move it, double
 * click to maximize or restore it. None where the system draws the bar. */
export function useWindowHandle() {
  const own = useOwnWindow();
  if (!own?.frame.buttons) return {};
  const { act } = own;
  const isHandle = (event: MouseEvent) =>
    event.button === 0 && event.target instanceof Element && event.target.closest(CONTROLS) === null;
  return {
    onMouseDown: (event: MouseEvent) => {
      if (!isHandle(event)) return;
      const { clientX, clientY } = event;
      const stop = () => {
        window.removeEventListener('mousemove', move);
        window.removeEventListener('mouseup', stop);
      };
      const move = (to: globalThis.MouseEvent) => {
        if (Math.hypot(to.clientX - clientX, to.clientY - clientY) < DRAG_THRESHOLD_PX) return;
        // The desktop moves the window from here and keeps the button's release.
        stop();
        act('drag');
      };
      window.addEventListener('mousemove', move);
      window.addEventListener('mouseup', stop);
    },
    onDoubleClick: (event: MouseEvent) => {
      if (isHandle(event)) act('toggle_maximize');
    },
  };
}

/** A page's top row: the window's handle, with the window's buttons at the
 * ends the desktop puts them. */
export function TitleBar({ className, children }: { className: string; children?: ReactNode }) {
  const handle = useWindowHandle();
  const buttons = useOwnWindow()?.frame.buttons;
  return (
    <header className={`title-bar ${className}`} {...handle}>
      <WindowButtons buttons={buttons?.start} />
      {children}
      <WindowButtons buttons={buttons?.end} />
    </header>
  );
}

/** A top row with its middle centred in the window's part it stands over, as a
 * GNOME header bar's title: the two sides share the room that is left, and
 * their empty part moves the window. */
export function CenteredTitleBar({
  className,
  start,
  end,
  children,
}: {
  className: string;
  start?: ReactNode;
  end?: ReactNode;
  children: ReactNode;
}) {
  const handle = useWindowHandle();
  const buttons = useOwnWindow()?.frame.buttons;
  return (
    <header className={`title-bar ${className}`} {...handle}>
      <div className="title-bar-side">
        <WindowButtons buttons={buttons?.start} />
        {start}
      </div>
      {children}
      <div className="title-bar-side end">
        {end}
        <WindowButtons buttons={buttons?.end} />
      </div>
    </header>
  );
}

/** A title bar for a page with no top row of its own; nothing where the system
 * draws one. */
export function PlainTitleBar({ title }: { title?: string }) {
  if (!useOwnWindow()?.frame.buttons) return null;
  return <TitleBar className="plain-title-bar"><span className="plain-title">{title}</span></TitleBar>;
}

const GLYPHS = {
  minimize: 'M4 10.5h8',
  maximize: 'M4.5 4.5h7v7h-7z',
  restore: 'M4.5 6.5h5v5h-5zM6.5 6.5v-2h5v5h-2',
  close: 'M4.5 4.5l7 7M11.5 4.5l-7 7',
} as const;

function WindowButtons({ buttons = [] }: { buttons?: WindowButton[] }) {
  const own = useOwnWindow();
  if (!own || buttons.length === 0) return null;
  const looks: Record<WindowButton, { action: WindowAction; glyph: keyof typeof GLYPHS; label: string }> = {
    minimize: { action: 'minimize', glyph: 'minimize', label: t('Minimize') },
    maximize: own.frame.maximized
      ? { action: 'toggle_maximize', glyph: 'restore', label: t('Restore') }
      : { action: 'toggle_maximize', glyph: 'maximize', label: t('Maximize') },
    close: { action: 'close', glyph: 'close', label: t('Close window') },
  };
  return (
    <span className="window-buttons">
      {buttons.map((button) => {
        const { action, glyph, label } = looks[button];
        return (
          // Out of the Tab order, as GNOME's window buttons are.
          <button key={button} type="button" tabIndex={-1} aria-label={label} title={label} onClick={() => own.act(action)}>
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
              <path d={GLYPHS[glyph]} />
            </svg>
          </button>
        );
      })}
    </span>
  );
}
