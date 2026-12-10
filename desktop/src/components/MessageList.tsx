import { useVirtualizer } from '@tanstack/react-virtual';
import { useEffect, useRef, type MouseEvent, type ReactNode } from 'react';

import type { ListDensity } from '../bindings/ListDensity';
import type { ListMeta } from '../bindings/ListMeta';
import type { RowDto } from '../bindings/RowDto';
import type { SelectMode } from '../bindings/SelectMode';
import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import { rowDateLabel } from '../state/dates';
import { startMessageDrag } from '../state/dragMessages';
import { LIST_SCOPE_ATTRIBUTE } from '../state/shortcuts';
import { useListRows } from '../state/useListRows';
import { Icon } from './Icon';
import type { Point } from './ContextMenu';

/** What a row can ask for; the keyboard goes through the action table. */
export interface RowActions {
  onSelect(id: number, mode: SelectMode): void;
  /** A click on one row's dot or star; the selection stays as it is. */
  onSetSeen(id: number, seen: boolean): void;
  onSetFlagged(id: number, flagged: boolean): void;
  /** A right-click on a row. */
  onOpenMenu(id: number, at: Point): void;
}

interface Props extends RowActions {
  list: ListMeta;
  showPreview: boolean;
  density: ListDensity;
}

export function rowHeight(showPreview: boolean, density: ListDensity): number {
  const twoLine = density === 'compact' ? 48 : 64;
  const oneLine = density === 'compact' ? 28 : 36;
  return showPreview ? twoLine : oneLine;
}

/** The message list: only the rows on screen exist, and only they (plus a
 * margin) are fetched from Rust. */
export function MessageList({ list, showPreview, density, ...actions }: Props) {
  const ipc = useIpc();
  const scrollRef = useRef<HTMLDivElement>(null);
  const height = rowHeight(showPreview, density);
  // TanStack Virtual hands out fresh functions each render by design.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: list.total,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => height,
    overscan: 4,
  });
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
    >
      <div className="list-header" role="row">
        <span className="cell dot" />
        <span className="cell from" role="columnheader">{t('From')}</span>
        <span className="cell subject" role="columnheader">{t('Subject')}</span>
        <span className="cell att" role="columnheader" aria-label={t('Attachment')}>
          <Icon name="attachment" />
        </span>
        <span className="cell star" role="columnheader" aria-label={t('Starred')}>
          <Icon name="star" />
        </span>
        <span className="cell size" role="columnheader">{t('Size')}</span>
        <span className="cell date" role="columnheader">{t('Date')}</span>
      </div>
      <div className="list-scroll" ref={scrollRef} tabIndex={0} data-testid="list-scroll">
        <div className="list-sizer" style={{ height: virtualizer.getTotalSize() }}>
          {items.map((item) => {
            const row = rows.get(item.index);
            return (
              <div
                key={item.index}
                className="row-slot"
                style={{ height: item.size, transform: `translateY(${item.start}px)` }}
              >
                {row ? (
                  <Row row={row} index={item.index} showPreview={showPreview} {...actions} />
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

/** Ctrl adds or removes one row, Shift takes everything up to it. */
function selectMode(event: MouseEvent): SelectMode {
  if (event.ctrlKey || event.metaKey) return 'toggle';
  return event.shiftKey ? 'range' : 'replace';
}

function Row({
  row,
  index,
  showPreview,
  onSelect,
  onSetSeen,
  onSetFlagged,
  onOpenMenu,
}: { row: RowDto; index: number; showPreview: boolean } & RowActions) {
  const classes = ['row', row.seen ? 'seen' : 'unread', row.selected ? 'selected' : ''].join(' ');
  return (
    <div
      className={classes}
      role="row"
      aria-rowindex={index + 1}
      aria-selected={row.selected}
      draggable
      onClick={(event) => onSelect(row.id, selectMode(event))}
      onDragStart={(event) => startMessageDrag(event, row.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        onOpenMenu(row.id, { x: event.clientX, y: event.clientY });
      }}
    >
      <span className="cell dot">
        <CellButton label={row.seen ? t('Mark as Unread') : t('Mark as Read')} onClick={() => onSetSeen(row.id, !row.seen)}>
          {!row.seen && <span className="unread-dot" aria-label={t('Unread')} />}
        </CellButton>
      </span>
      <span className="cell from">{row.sender}</span>
      <span className="cell subject">
        <span className="subject-line">{row.subject}</span>
        {showPreview && <span className="preview">{row.preview}</span>}
      </span>
      <span className="cell att">{row.has_attachments && <Icon name="attachment" />}</span>
      <span className={'cell star' + (row.flagged ? ' flagged' : '')}>
        <CellButton label={row.flagged ? t('Unstar') : t('Star')} onClick={() => onSetFlagged(row.id, !row.flagged)}>
          <Icon name="star" filled={row.flagged} />
        </CellButton>
      </span>
      <span className="cell size">{row.size_label}</span>
      <span className="cell date">{rowDateLabel(row.date)}</span>
    </div>
  );
}

/** A clickable cell that neither selects the row nor takes the keyboard. */
function CellButton({ label, onClick, children }: { label: string; onClick(): void; children: ReactNode }) {
  return (
    <button
      type="button"
      className="cell-button"
      tabIndex={-1}
      aria-label={label}
      title={label}
      onMouseDown={(event) => event.preventDefault()}
      onClick={(event) => {
        event.stopPropagation();
        onClick();
      }}
    >
      {children}
    </button>
  );
}
