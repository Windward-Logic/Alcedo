// Dragging a row onto a folder, with the browser's own drag and drop. The drag
// carries one message id under our own type; Rust works out what moves.
import { type DragEvent, useEffect } from 'react';

const MESSAGE_TYPE = 'application/x-alcedo-message';
/** On the drag when it began with Ctrl (Cmd on a Mac) held. */
const COPY_TYPE = 'application/x-alcedo-copy';

function isCopyKeyHeld(event: DragEvent): boolean {
  return event.ctrlKey || event.metaKey;
}

export function startMessageDrag(event: DragEvent, id: number): void {
  event.dataTransfer.setData(MESSAGE_TYPE, String(id));
  if (isCopyKeyHeld(event)) event.dataTransfer.setData(COPY_TYPE, '1');
  event.dataTransfer.effectAllowed = 'copyMove';
}

/** Whether dropping now copies instead of moving: the key was held when the
 * drag began and still is. The event over the folder is not enough. WebKitGTK
 * fills its keys from the last key event, and the one for letting go of Ctrl
 * still says Ctrl, so a drag after Ctrl+click selecting would copy. */
export function isCopyDrag(event: DragEvent): boolean {
  return event.dataTransfer.types.includes(COPY_TYPE) && isCopyKeyHeld(event);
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
