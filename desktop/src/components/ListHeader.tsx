import { useRef, type MouseEvent as ReactMouseEvent, type RefObject } from 'react';

import type { ColumnDto } from '../bindings/ColumnDto';
import type { HeaderToggleDto } from '../bindings/HeaderToggleDto';
import type { SortColumn } from '../bindings/SortColumn';
import type { SortDto } from '../bindings/SortDto';
import { t } from '../i18n/t';
import { carriesColumn, draggedColumn, dropPlace, startColumnDrag } from '../state/dragColumns';
import type { Point } from './ContextMenu';
import { Icon, type IconName } from './Icon';

/** The Trash-only column: it sits after Date and cannot be moved. */
const FIXED_COLUMN = 'deleted';

/** Columns whose header is an icon, as in GNOME. */
const HEADER_ICONS: Partial<Record<string, IconName>> = {
  unread: 'mail',
  attachments: 'attachment',
  star: 'star',
};

/** Columns too narrow for words, with no icon either. */
const BLANK_HEADERS = new Set(['account-chip']);

export interface HeaderActions {
  onSort(column: SortColumn): void;
  /** In front of `before`, or to the end with `null`. */
  onMoveColumn(column: string, before: string | null): void;
  onResizeColumn(column: string, width: number): void;
  /** A right-click on the header, or its Columns button. */
  onOpenColumnMenu(at: Point): void;
}

/** An extension view's own switch in the header (`ExtensionListDto.header_toggle`). */
export interface HeaderToggleProps {
  toggle?: HeaderToggleDto | null;
  onToggle?(active: boolean): void;
}

interface Props extends HeaderActions, HeaderToggleProps {
  columns: ColumnDto[];
  sort: SortDto;
  /** The width of the rows below, which a scroll bar makes narrower. */
  width: number | undefined;
  /** A width being dragged, before it is saved. */
  onPreviewWidth(column: string, width: number | null): void;
  /** The part that scrolls sideways with the rows; the button does not. */
  cellsRef: RefObject<HTMLDivElement | null>;
  onScrollSideways(left: number): void;
}

// eslint-disable-next-line max-lines-per-function
export function ListHeader({ columns, sort, width, onPreviewWidth, cellsRef, onScrollSideways, toggle, onToggle, ...actions }: Props) {
  // A resize ends in a click that must not sort, and must not start a drag.
  const resized = useRef(false);
  const movable = columns.map((column) => column.id).filter((id) => id !== FIXED_COLUMN);
  const expandAt = columns.findIndex((column) => column.expand);

  /** The handle sits on the side that faces the expanding column, which takes
   * up the difference. */
  const startResize = (event: ReactMouseEvent<HTMLElement>, column: ColumnDto, growsLeftwards: boolean) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    resized.current = true;
    const startX = event.clientX;
    const cell = event.currentTarget.parentElement;
    const startWidth = Math.round(cell?.getBoundingClientRect().width ?? column.width);
    const widthAt = (x: number) => {
      const moved = growsLeftwards ? startX - x : x - startX;
      return Math.max(column.min_width, Math.round(startWidth + moved));
    };
    const move = (e: MouseEvent) => onPreviewWidth(column.id, widthAt(e.clientX));
    const stop = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', finish);
      window.removeEventListener('blur', cancel);
    };
    const finish = (e: MouseEvent) => {
      stop();
      const width = widthAt(e.clientX);
      if (width !== startWidth) actions.onResizeColumn(column.id, width);
    };
    const cancel = () => {
      stop();
      onPreviewWidth(column.id, null);
    };
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', finish);
    // The button may be let go outside the window, with no mouseup here.
    window.addEventListener('blur', cancel);
  };

  return (
    <div
      className="list-head"
      role="row"
      style={{ width }}
      onContextMenu={(event) => {
        event.preventDefault();
        actions.onOpenColumnMenu({ x: event.clientX, y: event.clientY });
      }}
    >
      <div
        className="list-header"
        role="presentation"
        ref={cellsRef}
        // Tabbing to a header off to the side scrolls this part first.
        onScroll={(event) => onScrollSideways(event.currentTarget.scrollLeft)}
      >
        <span className="cell gutter" />
        {columns.map((column, index) => {
          const icon = HEADER_ICONS[column.id];
          const isSorted = sort.column === column.id;
          const isMovable = column.id !== FIXED_COLUMN;
          const growsLeftwards = index > expandAt;
          return (
            <span
              key={column.id}
              // GNOME ends Date's title only while nothing follows it.
              className={`cell col-${column.id}` + (column.id === 'date' && index === columns.length - 1 ? ' header-end' : '')}
              role="columnheader"
              aria-label={column.label}
              aria-sort={isSorted ? (sort.ascending ? 'ascending' : 'descending') : undefined}
              draggable={isMovable}
              onMouseDown={() => (resized.current = false)}
              onKeyDown={() => (resized.current = false)}
              onClick={() => {
                if (column.sort !== null && !resized.current) actions.onSort(column.sort);
              }}
              onDragStart={(event) => {
                if (resized.current) event.preventDefault();
                else startColumnDrag(event, column.id);
              }}
              onDragOver={(event) => {
                if (isMovable && carriesColumn(event)) event.preventDefault();
              }}
              onDrop={(event) => {
                const moved = draggedColumn(event);
                if (!isMovable || !moved) return;
                event.preventDefault();
                if (moved !== column.id) actions.onMoveColumn(moved, dropPlace(movable, moved, column.id));
              }}
            >
              <button type="button" className="header-button" aria-label={column.label} aria-disabled={column.sort === null}>
                {icon ? <Icon name={icon} /> : !BLANK_HEADERS.has(column.id) && <span>{column.label}</span>}
                {isSorted && <Icon name={sort.ascending ? 'chevronUp' : 'chevronDown'} />}
              </button>
              {column.resizable && !column.expand && (
                <span
                  className={'resize-handle ' + (growsLeftwards ? 'start' : 'end')}
                  role="separator"
                  aria-orientation="vertical"
                  draggable={false}
                  onMouseDown={(event) => startResize(event, column, growsLeftwards)}
                  onClick={(event) => event.stopPropagation()}
                />
              )}
            </span>
          );
        })}
      </div>
      {toggle && (
        <button
          type="button"
          className={'header-toggle' + (toggle.busy ? ' busy' : '')}
          aria-pressed={toggle.active}
          aria-label={toggle.tooltip}
          title={toggle.tooltip}
          onClick={() => onToggle?.(!toggle.active)}
        >
          <Icon name="refresh" />
        </button>
      )}
      <ColumnsButton onOpen={actions.onOpenColumnMenu} />
    </div>
  );
}

/** Opens the header's column menu, for those who do not think to right-click. */
function ColumnsButton({ onOpen }: { onOpen(at: Point): void }) {
  return (
    <span className="columns-slot" role="columnheader" aria-label={t('Columns')}>
      <button
        type="button"
        className="columns-button"
        aria-label={t('Columns')}
        aria-haspopup="menu"
        title={t('Columns')}
        onClick={(event) => {
          const box = event.currentTarget.getBoundingClientRect();
          onOpen({ x: box.right, y: box.bottom });
        }}
      >
        <Icon name="columns" />
      </button>
    </span>
  );
}
