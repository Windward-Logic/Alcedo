import { t } from '../i18n/t';
import { Icon } from './Icon';

interface Row {
  label: string;
  has_children: boolean;
  expanded: boolean;
  /** Server path; `null` for a row that is not a folder. */
  path: string | null;
}

/** The arrow that opens a folder's subfolders in a dialog's list, or the space
 * it would take. */
export function FolderDisclosure({ row, onToggle }: { row: Row; onToggle(path: string): void }) {
  const { path } = row;
  if (!row.has_children || path === null) return <span className="disclosure-space" />;
  return (
    <button
      type="button"
      className="disclosure"
      aria-label={
        row.expanded ? t('Collapse {name}', { name: row.label }) : t('Expand {name}', { name: row.label })
      }
      aria-expanded={row.expanded}
      onClick={(event) => {
        event.stopPropagation();
        onToggle(path);
      }}
      onDoubleClick={(event) => event.stopPropagation()}
    >
      <Icon name={row.expanded ? 'chevronDown' : 'chevronRight'} />
    </button>
  );
}
