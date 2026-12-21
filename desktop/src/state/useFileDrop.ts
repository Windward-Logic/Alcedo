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

function carriesFiles(data: DataTransfer | null): data is DataTransfer {
  return data !== null && (data.types.includes('Files') || data.types.includes('text/uri-list'));
}

/** A dragged link reaches Tauri as a "path" too: its address. */
function isAddress(path: string): boolean {
  return /^[a-z][a-z0-9+.-]+:/i.test(path);
}

/** Tells the system that the window takes a file dragged over it. The page
 * refuses every drag nobody takes (`useRefuseStrayDrops`), and on Linux a
 * refused drag is cancelled on release, so Tauri never hears of the drop.
 *
 * The whole window, not only the composer: on Wayland GTK passes on the page's
 * answer to a movement with the next movement, so a drag that came from a part
 * that refuses and stopped on the composer would still count as refused.
 * `useFileDrop` ignores a drop beside the composer.
 *
 * Not on Windows, where Tauri takes no drops and saying yes would promise what
 * cannot happen. */
function useAcceptFileDrag(isActive: boolean): void {
  useEffect(() => {
    if (!isActive || navigator.userAgent.includes('Windows')) return;
    const accept = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = 'copy';
    };
    // Captured, so it comes before the refusal, which skips a drag taken.
    window.addEventListener('dragenter', accept, true);
    window.addEventListener('dragover', accept, true);
    return () => {
      window.removeEventListener('dragenter', accept, true);
      window.removeEventListener('dragover', accept, true);
    };
  }, [isActive]);
}

/** Calls `onDrop` for files dropped on `area` (and says whether one is being
 * dragged over it). `overBody` is true when the drop landed on a body that
 * takes pictures (`data-takes-pictures`). Listens only while `isActive`. */
export function useFileDrop(
  area: RefObject<HTMLElement | null>,
  isActive: boolean,
  onDrop: (paths: string[], overBody: boolean) => void,
): boolean {
  const ipc = useIpc();
  const [isOver, setOver] = useState(false);
  const dropped = useEffectEvent(onDrop);
  useAcceptFileDrag(isActive);
  useEffect(() => {
    if (!isActive) return;
    let stop: (() => void) | undefined;
    let isStopped = false;
    const where = (x: number, y: number) => {
      const element = area.current;
      if (!element) return null;
      const [px, py] = pagePoint(x, y, window.devicePixelRatio, navigator.userAgent.includes('Linux'));
      if (!isInside(element.getBoundingClientRect(), px, py)) return null;
      const body = element.querySelector('[data-takes-pictures]');
      return { overBody: body !== null && isInside(body.getBoundingClientRect(), px, py) };
    };
    ipc
      .onFileDrag((event) => {
        if (event.type === 'leave') return setOver(false);
        const spot = where(event.x, event.y);
        if (event.type === 'over') return setOver(spot !== null);
        setOver(false);
        const files = event.paths.filter((path) => !isAddress(path));
        if (spot !== null && files.length > 0) dropped(files, spot.overBody);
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
