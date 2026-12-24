import { type DragEvent, useEffect, useEffectEvent, useRef, useState } from 'react';

import { carriesMessage } from './dragMessages';

/** How long a dragged message rests on a closed row before it opens. Long
 * enough that dragging across a row on the way elsewhere leaves it closed. */
export const OPEN_ON_DRAG_MS = 600;

/** Opens a closed row while a message is held over it, so the folders inside
 * can be reached. Spread the handlers on the row; they take no drop.
 *
 * WebKitGTK sends nothing while the pointer rests, not even a dragover after
 * the dragenter, so entering starts the wait. It also names no related target
 * when an element is left; but the next element is entered first, so leaving
 * any element but the last one entered is a move inside the row. */
export function useOpenOnDrag(closed: boolean, open: () => void) {
  const [isOver, setOver] = useState(false);
  const lastEntered = useRef<EventTarget | null>(null);
  const openNow = useEffectEvent(open);
  // An open row is done waiting; closed again by hand, it must stay closed.
  if (isOver && !closed) setOver(false);
  // Asks once per hover: opening is a toggle, and asking again before Rust
  // answers would close the row.
  useEffect(() => {
    if (!isOver) return;
    const timer = window.setTimeout(() => openNow(), OPEN_ON_DRAG_MS);
    return () => window.clearTimeout(timer);
  }, [isOver]);
  return {
    onDragEnter: (event: DragEvent) => {
      if (!closed || !carriesMessage(event)) return;
      lastEntered.current = event.target;
      setOver(true);
    },
    onDragLeave: (event: DragEvent) => {
      if (event.target === lastEntered.current) setOver(false);
    },
    onDrop: () => setOver(false),
  };
}
