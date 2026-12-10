// What each column shows in a row. A new column is a new entry in `CELLS`.
import type { ReactNode } from 'react';

import type { RowDto } from '../bindings/RowDto';
import { t } from '../i18n/t';
import { rowDateLabel } from '../state/dates';
import { Icon } from './Icon';

export interface CellProps {
  row: RowDto;
  showPreview: boolean;
  /** A click on one row's dot or star; the selection stays as it is. */
  onSetSeen(id: number, seen: boolean): void;
  onSetFlagged(id: number, flagged: boolean): void;
  /** The expander on a conversation's first row. */
  onToggleThread(id: number): void;
}

export const CELLS: Partial<Record<string, (props: CellProps) => ReactNode>> = {
  unread: ({ row, onSetSeen }) => (
    <span className="cell col-unread">
      <CellButton label={row.seen ? t('Mark as Unread') : t('Mark as Read')} onClick={() => onSetSeen(row.id, !row.seen)}>
        {!row.seen && <span className="unread-dot" aria-label={t('Unread')} />}
        {row.unread_label !== null && (
          <span className="unread-count" aria-label={row.unread_label}>
            {row.unread_count}
          </span>
        )}
      </CellButton>
    </span>
  ),
  from: ({ row }) => <span className="cell col-from">{row.sender}</span>,
  folder: ({ row }) => (
    <span className="cell col-folder">
      <Icon name={row.folder_kind} />
      <span>{row.folder_label}</span>
    </span>
  ),
  account: ({ row }) => <span className="cell col-account">{row.account_label}</span>,
  'account-chip': ({ row }) => (
    <span className="cell col-account-chip">
      <span
        className="avatar"
        style={{ background: row.account_accent || 'var(--accent)' }}
        title={row.account_label}
        aria-label={row.account_label}
      >
        {row.account_chip}
      </span>
    </span>
  ),
  subject: ({ row, showPreview, onToggleThread }) => (
    <span className="cell col-subject">
      <ThreadSlot row={row} onToggle={onToggleThread} />
      <span className="subject-text">
        <span className="subject-line">{row.subject}</span>
        {showPreview && <span className="preview">{row.preview}</span>}
      </span>
    </span>
  ),
  attachments: ({ row }) => <span className="cell col-attachments">{row.has_attachments && <Icon name="attachment" />}</span>,
  star: ({ row, onSetFlagged }) => (
    <span className={'cell col-star' + (row.flagged ? ' flagged' : '')}>
      <CellButton label={row.flagged ? t('Unstar') : t('Star')} onClick={() => onSetFlagged(row.id, !row.flagged)}>
        <Icon name="star" filled={row.flagged} />
      </CellButton>
    </span>
  ),
  size: ({ row }) => <span className="cell col-size">{row.size_label}</span>,
  date: ({ row }) => <span className="cell col-date">{rowDateLabel(row.date)}</span>,
  deleted: ({ row }) => <span className="cell col-deleted">{row.deleted ? rowDateLabel(row.deleted) : '—'}</span>,
};

/** A conversation's expander, or the space a reply leaves where it would be.
 * Other rows have neither. */
function ThreadSlot({ row, onToggle }: { row: RowDto; onToggle(id: number): void }) {
  if (row.expanded === null) return row.indent > 0 ? <span className="thread-slot" /> : null;
  return (
    <span className="thread-slot">
      <CellButton
        label={row.expanded ? t('Collapse thread') : t('Expand thread')}
        expanded={row.expanded}
        onClick={() => onToggle(row.id)}
      >
        <Icon name={row.expanded ? 'chevronDown' : 'chevronRight'} />
      </CellButton>
    </span>
  );
}

interface CellButtonProps {
  label: string;
  /** Set on a button that opens and closes something. */
  expanded?: boolean;
  onClick(): void;
  children: ReactNode;
}

/** A clickable cell that neither selects the row nor takes the keyboard. */
function CellButton({ label, expanded, onClick, children }: CellButtonProps) {
  return (
    <button
      type="button"
      className="cell-button"
      tabIndex={-1}
      aria-label={label}
      aria-expanded={expanded}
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
