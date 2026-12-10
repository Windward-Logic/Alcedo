import type { ColumnDto } from '../bindings/ColumnDto';

/** The empty strip left of the columns, where GNOME has its drag handle; with
 * the selection bar's 3px it is GNOME's 48px. */
export const GUTTER = 45;
const SELECTION_BAR = 3;

export interface Layout {
  columns: ColumnDto[];
  /** `grid-template-columns` for the header and every row. */
  template: string;
  hasGutter: boolean;
}

function floor(columns: ColumnDto[]): number {
  return SELECTION_BAR + columns.reduce((sum, column) => sum + column.min_width, 0);
}

/** A grid track: the expanding column takes what is left over, a resizable one
 * keeps its width while there is room and shrinks to its minimum, the others
 * are fixed. */
function track(column: ColumnDto): string {
  if (column.expand) return `minmax(${column.min_width}px, 1fr)`;
  if (column.resizable) return `minmax(${column.min_width}px, ${column.width}px)`;
  return `${column.min_width}px`;
}

/** Which columns fit a list `width` pixels wide. The gutter goes first, then
 * columns by their drop rank, so the subject stays readable. GNOME instead
 * keeps every column and scrolls sideways. */
export function fitColumns(columns: ColumnDto[], width: number): Layout {
  const hasGutter = floor(columns) + GUTTER <= width;
  const room = width - (hasGutter ? GUTTER : 0);
  const droppable = columns
    .filter((column) => column.drop_rank !== null && !column.expand)
    .sort((a, b) => (a.drop_rank ?? 0) - (b.drop_rank ?? 0));
  let shown = columns;
  for (const column of droppable) {
    if (floor(shown) <= room) break;
    shown = shown.filter((other) => other !== column);
  }
  const tracks = shown.map(track);
  if (hasGutter) tracks.unshift(`${GUTTER}px`);
  return { columns: shown, template: tracks.join(' '), hasGutter };
}
