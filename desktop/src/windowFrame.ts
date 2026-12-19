// The window's frame on Linux, where the page draws its own title bar: Rust
// says when the window floats freely (rounded) or fills an edge (square), and
// which window buttons the desktop wants. Elsewhere the system draws the bar.
import { createContext, useContext, useEffect, useMemo, useState } from 'react';

import type { Ipc, WindowAction, WindowFrame } from './ipc/types';

/** The window a page is in: its frame, and what its title bar can ask of it. */
export interface OwnWindow {
  frame: WindowFrame;
  act(action: WindowAction): void;
}

/** Null until Rust answers, and wherever no window is given (a lone component). */
export const OwnWindowContext = createContext<OwnWindow | null>(null);

export function useOwnWindow(): OwnWindow | null {
  return useContext(OwnWindowContext);
}

/** Marks `root` rounded or square; the stylesheet does the drawing. */
export function applyWindowFrame(frame: WindowFrame, root: HTMLElement = document.documentElement): void {
  root.dataset.frame = frame.rounded ? 'rounded' : 'square';
  root.style.setProperty('--window-radius', `${frame.radius_px}px`);
}

/** Calls `onFrame` with the window's frame now and after each change; returns
 * a function that stops it. */
export function watchWindowFrame(ipc: Ipc, onFrame: (frame: WindowFrame) => void): () => void {
  let stopped = false;
  let stopListening: (() => void) | undefined;
  const tell = (frame: WindowFrame) => {
    if (!stopped) onFrame(frame);
  };
  // Listen first, then ask, so a change in between is not lost.
  void ipc
    .onWindowFrame(tell)
    .then((stop) => {
      if (stopped) stop();
      else stopListening = stop;
      return ipc.windowFrame();
    })
    .then(tell)
    .catch((err: unknown) => console.warn('the window has no title bar of its own', err));
  return () => {
    stopped = true;
    stopListening?.();
  };
}

/** Keeps the root's corners in step with the window, and returns the window
 * for `OwnWindowContext`. */
export function useWatchedWindow(ipc: Ipc): OwnWindow | null {
  const [frame, setFrame] = useState<WindowFrame | null>(null);
  useEffect(
    () =>
      watchWindowFrame(ipc, (next) => {
        applyWindowFrame(next);
        setFrame(next);
      }),
    [ipc],
  );
  return useMemo(() => {
    if (!frame) return null;
    const act = (action: WindowAction) => {
      ipc.windowAction(action).catch((err: unknown) => console.warn('the window refused', action, err));
    };
    return { frame, act };
  }, [ipc, frame]);
}
