import { useVirtualizer } from '@tanstack/react-virtual';
import { useEffect, useRef, type KeyboardEvent } from 'react';

import type { ListDensity } from '../bindings/ListDensity';
import type { ListMeta } from '../bindings/ListMeta';
import type { RowDto } from '../bindings/RowDto';
import { t } from '../i18n/t';
import { useIpc } from '../ipc/context';
import { rowDateLabel } from '../state/dates';
import { useListRows } from '../state/useListRows';
import { Icon } from './Icon';

interface Props {
  list: ListMeta;
  showPreview: boolean;
  density: ListDensity;
  onOpen(id: number): void;
  /** Arrow keys: open the row `step` below (or above, when negative). */
  onStep(step: number): void;
}

export function rowHeight(showPreview: boolean, density: ListDensity): number {
  const twoLine = density === 'compact' ? 48 : 64;
  const oneLine = density === 'compact' ? 28 : 36;
  return showPreview ? twoLine : oneLine;
}

/** The message list: only the rows on screen exist, and only they (plus a
 * margin) are fetched from Rust. */
export function MessageList({ list, showPreview, density, onOpen, onStep }: Props) {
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
  const selectedIndex = list.selection?.index;
  const selectedId = list.selection?.id;

  useEffect(() => {
    if (selectedIndex !== undefined) virtualizer.scrollToIndex(selectedIndex, { align: 'auto' });
  }, [selectedIndex, virtualizer]);

  const onKeyDown = (event: KeyboardEvent) => {
    const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    onStep(step);
  };

  return (
    <div className="message-list" role="grid" aria-label={t('Messages')} aria-rowcount={list.total}>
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
      <div className="list-scroll" ref={scrollRef} tabIndex={0} onKeyDown={onKeyDown} data-testid="list-scroll">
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
                  <Row
                    row={row}
                    index={item.index}
                    selected={row.id === selectedId}
                    showPreview={showPreview}
                    onOpen={onOpen}
                  />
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

function Row({
  row,
  index,
  selected,
  showPreview,
  onOpen,
}: {
  row: RowDto;
  index: number;
  selected: boolean;
  showPreview: boolean;
  onOpen(id: number): void;
}) {
  const classes = ['row', row.seen ? 'seen' : 'unread', selected ? 'selected' : ''].join(' ');
  return (
    <div
      className={classes}
      role="row"
      aria-rowindex={index + 1}
      aria-selected={selected}
      onClick={() => onOpen(row.id)}
    >
      <span className="cell dot">{!row.seen && <span className="unread-dot" aria-label={t('Unread')} />}</span>
      <span className="cell from">{row.sender}</span>
      <span className="cell subject">
        <span className="subject-line">{row.subject}</span>
        {showPreview && <span className="preview">{row.preview}</span>}
      </span>
      <span className="cell att">{row.has_attachments && <Icon name="attachment" />}</span>
      <span className={'cell star' + (row.flagged ? ' flagged' : '')}>
        <Icon name="star" filled={row.flagged} />
      </span>
      <span className="cell size">{row.size_label}</span>
      <span className="cell date">{rowDateLabel(row.date)}</span>
    </div>
  );
}
