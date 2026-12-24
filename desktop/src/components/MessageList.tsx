import { useVirtualizer } from '@tanstack/react-virtual';
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type MouseEvent, type RefObject } from 'react';

import type { ColumnDto } from '../bindings/ColumnDto';
import type { ListDensity } from '../bindings/ListDensity';
import type { ExtensionListDto } from '../bindings/ExtensionListDto';
import type { ListMeta } from '../bindings/ListMeta';
import type { RowDto } from '../bindings/RowDto';
import type { SelectMode } from '../bindings/SelectMode';
import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import { startMessageDrag } from '../state/dragMessages';
import { BUTTON_SLOT, layoutColumns, type Layout } from '../state/layoutColumns';
import { LIST_SCOPE_ATTRIBUTE } from '../state/shortcuts';
import { useListRows } from '../state/useListRows';
import type { Point } from './ContextMenu';
import { Icon } from './Icon';
import { CELLS, type CellProps } from './ListCells';
import { ListHeader, type HeaderActions, type HeaderToggleProps } from './ListHeader';
import { SelectionBar } from './SelectionBar';

/** What a row can ask for; the keyboard goes through the action table. */
export interface RowActions extends Pick<CellProps, 'onSetSeen' | 'onSetFlagged' | 'onToggleThread'> {
  onSelect(id: number, mode: SelectMode): void;
  /** A double click on a row: the message in a window of its own. */
  onOpenWindow(id: number): void;
  /** A right-click on a row. */
  onOpenMenu(id: number, at: Point): void;
}

interface Props extends RowActions, HeaderActions, Pick<HeaderToggleProps, 'onToggle'> {
  /** A button of the selection bar: an action id. */
  onRunAction(id: string): void;
  list: ListMeta;
  showPreview: boolean;
  density: ListDensity;
  /** The application text size in pixels (Rust's appearance). */
  fontPx?: number;
}

/** A row's height in pixels. The sizes are for GNOME's 14-pixel text; a
 * larger or smaller application text size scales them, as a GTK row grows
 * with its text. */
export function rowHeight(showPreview: boolean, density: ListDensity, fontPx = 14): number {
  const twoLine = density === 'compact' ? 48 : 64;
  const oneLine = density === 'compact' ? 28 : 36;
  return Math.round(((showPreview ? twoLine : oneLine) * fontPx) / 14);
}

/** The width the rows have; unbounded until the list is laid out. */
function useWidth(element: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(Infinity);
  useLayoutEffect(() => {
    const target = element.current;
    if (!target || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => setWidth(target.clientWidth || Infinity));
    observer.observe(target);
    return () => observer.disconnect();
  }, [element]);
  return width;
}

/** The columns laid out, with a width being dragged shown before it is saved.
 * The drag's width is forgotten once Rust sends the columns again. */
function useColumnLayout(columns: ColumnDto[], width: number) {
  const [preview, setPreview] = useState<{ of: ColumnDto[]; column: string; width: number } | null>(null);
  const sized =
    preview?.of === columns
      ? columns.map((column) => (column.id === preview.column ? { ...column, width: preview.width } : column))
      : columns;
  const layout: Layout = layoutColumns(sized, width);
  const previewWidth = (column: string, dragged: number | null) =>
    setPreview(dragged === null ? null : { of: columns, column, width: dragged });
  return { layout, previewWidth };
}

/** The message list: only the rows on screen exist, and only they (plus a
 * margin) are fetched from Rust. */
// eslint-disable-next-line max-lines-per-function
export function MessageList({
  list,
  showPreview,
  density,
  fontPx = 14,
  onSort,
  onMoveColumn,
  onResizeColumn,
  onOpenColumnMenu,
  onToggle,
  onRunAction,
  ...actions
}: Props) {
  const ipc = useIpc();
  const scrollRef = useRef<HTMLDivElement>(null);
  const headerRef = useRef<HTMLDivElement>(null);
  const width = useWidth(scrollRef);
  const { layout, previewWidth } = useColumnLayout(list.columns, width);
  const height = rowHeight(showPreview, density, fontPx);
  // TanStack Virtual hands out fresh functions each render by design.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: list.total,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => height,
    overscan: 4,
  });
  // The virtualizer keeps each row's size once worked out and does not ask
  // `estimateSize` again, so a new density, preview setting or text size
  // must make it measure afresh.
  useLayoutEffect(() => virtualizer.measure(), [virtualizer, height]);
  const items = virtualizer.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items[items.length - 1]?.index ?? -1;
  const rows = useListRows(ipc, list, first, last);
  const focusIndex = list.selection.focus?.index;

  useEffect(() => {
    if (focusIndex !== undefined) virtualizer.scrollToIndex(focusIndex, { align: 'auto' });
  }, [focusIndex, virtualizer]);

  return (
    <div
      className="message-list"
      role="grid"
      aria-label={t('Messages')}
      aria-rowcount={list.total}
      aria-multiselectable
      {...{ [LIST_SCOPE_ATTRIBUTE]: true }}
      style={
        {
          '--list-columns': layout.template,
          '--button-slot': `${BUTTON_SLOT}px`,
          '--list-inset': `${layout.inset}px`,
        } as CSSProperties
      }
    >
      {list.selection.bar && <SelectionBar bar={list.selection.bar} onRun={onRunAction} />}
      <ListHeader
        columns={layout.columns}
        sort={list.sort}
        width={Number.isFinite(width) ? width : undefined}
        cellsRef={headerRef}
        onScrollSideways={(left) => scrollSideways(scrollRef.current, left)}
        onPreviewWidth={previewWidth}
        onSort={onSort}
        onMoveColumn={onMoveColumn}
        onResizeColumn={onResizeColumn}
        onOpenColumnMenu={onOpenColumnMenu}
        toggle={list.extension?.header_toggle}
        onToggle={onToggle}
      />
      {list.extension && list.total === 0 && <ExtensionEmpty list={list.extension} />}
      <div
        className="list-scroll"
        ref={scrollRef}
        tabIndex={0}
        data-testid="list-scroll"
        onScroll={(event) => scrollSideways(headerRef.current, event.currentTarget.scrollLeft)}
      >
        <div className="list-sizer" style={{ height: virtualizer.getTotalSize(), minWidth: layout.minWidth }}>
          {items.map((item) => {
            const row = rows.get(item.index);
            return (
              <div
                key={item.index}
                className="row-slot"
                style={{ height: item.size, transform: `translateY(${item.start}px)` }}
              >
                {row ? (
                  <Row row={row} index={item.index} layout={layout} showPreview={showPreview} {...actions} />
                ) : (
                  <div className="row placeholder" role="row" aria-rowindex={item.index + 1} />
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

/** The header and the rows scroll sideways together; each tells the other. */
function scrollSideways(element: HTMLElement | null, left: number) {
  if (element && element.scrollLeft !== left) element.scrollLeft = left;
}

/** Ctrl adds or removes one row, Shift takes everything up to it. */
function selectMode(event: MouseEvent): SelectMode {
  if (event.ctrlKey || event.metaKey) return 'toggle';
  return event.shiftKey ? 'range' : 'replace';
}

function Row({
  row,
  index,
  layout,
  showPreview,
  onSelect,
  onOpenWindow,
  onSetSeen,
  onSetFlagged,
  onToggleThread,
  onOpenMenu,
}: { row: RowDto; index: number; layout: Layout; showPreview: boolean } & RowActions) {
  const classes = [
    'row',
    row.seen ? 'seen' : 'unread',
    row.selected ? 'selected' : '',
    row.indent > 0 ? 'thread-child' : '',
    row.expanded ? 'thread-parent' : '',
  ].join(' ');
  return (
    <div
      className={classes}
      role="row"
      aria-rowindex={index + 1}
      aria-selected={row.selected}
      draggable
      onClick={(event) => onSelect(row.id, selectMode(event))}
      onDoubleClick={() => onOpenWindow(row.id)}
      onDragStart={(event) => startMessageDrag(event, row.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        onOpenMenu(row.id, { x: event.clientX, y: event.clientY });
      }}
    >
      <span className="cell gutter" title={t('Drag to a folder')}>
        <Icon name="dragHandle" />
      </span>
      {layout.columns.map((column) => {
        const Cell = CELLS[column.id];
        return Cell && <Cell key={column.id} {...{ row, showPreview, onSetSeen, onSetFlagged, onToggleThread }} />;
      })}
    </div>
  );
}

/** What an empty extension list says: a spinner while it fills, else its own words. */
function ExtensionEmpty({ list }: { list: ExtensionListDto }) {
  return (
    <div className="extension-empty" role="status">
      {list.loading ? (
        <p>{t('Loading…')}</p>
      ) : (
        <>
          <h3>{list.empty_title}</h3>
          {list.empty_description && <p>{list.empty_description}</p>}
        </>
      )}
    </div>
  );
}
