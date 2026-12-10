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
}

export const CELLS: Partial<Record<string, (props: CellProps) => ReactNode>> = {
  unread: ({ row, onSetSeen }) => (
    <span className="cell col-unread">
      <CellButton label={row.seen ? t('Mark as Unread') : t('Mark as Read')} onClick={() => onSetSeen(row.id, !row.seen)}>
        {!row.seen && <span className="unread-dot" aria-label={t('Unread')} />}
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
  subject: ({ row, showPreview }) => (
    <span className="cell col-subject">
      <span className="subject-line">{row.subject}</span>
      {showPreview && <span className="preview">{row.preview}</span>}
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
