import type { FolderKind } from '../bindings/FolderKind';
import { Icon } from './Icon';

/** A folder's glyph in the colour GNOME gives its kind (`.folder-icon` in
 * styles.css), wherever a folder is named: the pane, the list and the pickers. */
export function FolderIcon({ kind }: { kind: FolderKind }) {
  return (
    <span className={`folder-icon tint-${kind}`}>
      <Icon name={kind} />
    </span>
  );
}
