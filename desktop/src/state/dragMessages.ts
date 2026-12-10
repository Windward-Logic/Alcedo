// Dragging a row onto a folder, with the browser's own drag and drop. The drag
// carries one message id under our own type; Rust works out what moves.
import { type DragEvent, useEffect } from 'react';

const MESSAGE_TYPE = 'application/x-alcedo-message';

export function startMessageDrag(event: DragEvent, id: number): void {
  event.dataTransfer.setData(MESSAGE_TYPE, String(id));
  event.dataTransfer.effectAllowed = 'copyMove';
}

export function carriesMessage(event: DragEvent): boolean {
  return event.dataTransfer.types.includes(MESSAGE_TYPE);
}

export function draggedMessage(event: DragEvent): number | null {
  const text = event.dataTransfer.getData(MESSAGE_TYPE);
  const id = Number(text);
  return text !== '' && Number.isSafeInteger(id) ? id : null;
}

/** Refuse every drop no folder has taken, so a file or link dragged in from
 * outside cannot open in the window. */
export function useRefuseStrayDrops(): void {
  useEffect(() => {
    const refuse = (event: globalThis.DragEvent) => {
      if (event.defaultPrevented) return;
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = 'none';
    };
    const swallow = (event: globalThis.DragEvent) => event.preventDefault();
    window.addEventListener('dragover', refuse);
    window.addEventListener('drop', swallow);
    return () => {
      window.removeEventListener('dragover', refuse);
      window.removeEventListener('drop', swallow);
    };
  }, []);
}
