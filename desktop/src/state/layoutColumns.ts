import type { ColumnDto } from '../bindings/ColumnDto';

/** The strip left of the columns that holds the drag handle; with
 * the selection bar's 3px it is GNOME's 48px. */
export const GUTTER = 45;
/** The empty end of every row, under the header's Columns button. */
export const BUTTON_SLOT = 28;
const SELECTION_BAR = 3;
/** GNOME's room left of the rows, where their round corners show. */
export const INSET = 8;

export interface Layout {
  columns: ColumnDto[];
  /** `grid-template-columns` of the header's cells; a row adds the button slot. */
  template: string;
  /** In a list narrower than this the header and rows scroll sideways. */
  minWidth: number;
  /** The room left of the header and rows, in pixels. */
  inset: number;
}

/** The least room a column takes: the expanding one its minimum, a resizable
 * one the width the user set, the others are fixed. */
function width(column: ColumnDto): number {
  if (column.expand || !column.resizable) return column.min_width;
  return column.width;
}

/** A grid track. The expanding column also takes what is left over. */
function track(column: ColumnDto): string {
  return column.expand ? `minmax(${width(column)}px, 1fr)` : `${width(column)}px`;
}

/** How the columns lie in a list `available` pixels wide. Every column is
 * always there, and so is the drag handle's gutter, as in GNOME; only the inset
 * gives way before the list scrolls. */
export function layoutColumns(columns: ColumnDto[], available: number): Layout {
  const needed = SELECTION_BAR + GUTTER + BUTTON_SLOT + columns.reduce((sum, column) => sum + width(column), 0);
  const inset = needed + INSET <= available ? INSET : 0;
  const template = [`${GUTTER}px`, ...columns.map(track)].join(' ');
  return { columns, template, minWidth: needed + inset, inset };
}
