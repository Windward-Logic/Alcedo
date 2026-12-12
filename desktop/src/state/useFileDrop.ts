// Files dragged from the desktop onto the composer. The system gives Tauri the
// paths and the point of the drop; the page only decides whether the drop is on
// the composer and whether it is on the body, where pictures go inline. The
// paths go to Rust, which reads the files; the page never sees their contents.
import { type RefObject, useEffect, useEffectEvent, useState } from 'react';

import { useIpc } from '../ipc/context';

interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export function isInside(box: Box, x: number, y: number): boolean {
  return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
}

/** A drag position as page pixels. Tauri reports physical pixels, except on
 * Linux, where the toolkit's own (page) pixels come through unchanged. */
export function pagePoint(x: number, y: number, devicePixelRatio: number, isLinux: boolean): [number, number] {
  const scale = isLinux ? 1 : devicePixelRatio || 1;
  return [x / scale, y / scale];
}

/** Calls `onDrop` for files dropped on `area` (and says whether one is being
 * dragged over it). `overBody` is true when the drop landed on its
 * `.composer-body-area`. Listens only while `isActive`. */
export function useFileDrop(
  area: RefObject<HTMLElement | null>,
  isActive: boolean,
  onDrop: (paths: string[], overBody: boolean) => void,
): boolean {
  const ipc = useIpc();
  const [isOver, setOver] = useState(false);
  const dropped = useEffectEvent(onDrop);
  useEffect(() => {
    if (!isActive) return;
    let stop: (() => void) | undefined;
    let isStopped = false;
    const where = (x: number, y: number) => {
      const element = area.current;
      if (!element) return null;
      const [px, py] = pagePoint(x, y, window.devicePixelRatio, navigator.userAgent.includes('Linux'));
      if (!isInside(element.getBoundingClientRect(), px, py)) return null;
      const body = element.querySelector('.composer-body-area');
      return { overBody: body !== null && isInside(body.getBoundingClientRect(), px, py) };
    };
    ipc
      .onFileDrag((event) => {
        if (event.type === 'leave') return setOver(false);
        const spot = where(event.x, event.y);
        if (event.type === 'over') return setOver(spot !== null);
        setOver(false);
        if (spot !== null && event.paths.length > 0) dropped(event.paths, spot.overBody);
      })
      .then((unlisten) => {
        if (isStopped) unlisten();
        else stop = unlisten;
      })
      .catch((error: unknown) => console.debug('no file drops', error));
    return () => {
      isStopped = true;
      stop?.();
      setOver(false);
    };
  }, [ipc, isActive, area]);
  return isOver;
}
