// Dragging a column header onto another one to reorder the columns. The drag
// carries the column id under our own type, so no folder takes it.
import type { DragEvent } from 'react';

const COLUMN_TYPE = 'application/x-alcedo-column';

export function startColumnDrag(event: DragEvent, id: string): void {
  event.dataTransfer.setData(COLUMN_TYPE, id);
  event.dataTransfer.effectAllowed = 'move';
}

export function carriesColumn(event: DragEvent): boolean {
  return event.dataTransfer.types.includes(COLUMN_TYPE);
}

export function draggedColumn(event: DragEvent): string | null {
  return event.dataTransfer.getData(COLUMN_TYPE) || null;
}

/** The column `moved` goes in front of when dropped on `target`, `null` for the
 * end: dragged rightwards it lands after the target, leftwards before it. */
export function dropPlace(ids: string[], moved: string, target: string): string | null {
  const rightwards = ids.indexOf(moved) < ids.indexOf(target);
  return rightwards ? (ids[ids.indexOf(target) + 1] ?? null) : target;
}
