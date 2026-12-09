import type { AccountDto } from '../bindings/AccountDto';
import type { FolderNodeDto } from '../bindings/FolderNodeDto';
import type { FolderTreeDto } from '../bindings/FolderTreeDto';
import type { ViewKey } from '../bindings/ViewKey';
import { t } from '../i18n/t';
import { sameView } from '../state/screen';
import { Icon } from './Icon';

interface Props {
  accounts: AccountDto[];
  trees: FolderTreeDto[];
  view: ViewKey;
  width: number;
  onSelect(view: ViewKey): void;
  onToggleFolder(account: string, path: string): void;
  onToggleAccount(account: string): void;
}

/** "Everything", then each account with its folder tree (stacked layout). */
export function FolderPane({ accounts, trees, view, width, onSelect, onToggleFolder, onToggleAccount }: Props) {
  const treeOf = new Map(trees.map((tree) => [tree.account, tree]));
  const everything: ViewKey = { kind: 'everything' };
  return (
    <aside className="folder-pane" style={{ width }} aria-label={t('Folders')}>
      <header className="pane-title">{t('Alcedo')}</header>
      <div className="folder-scroll">
        <button
          type="button"
          className={'everything' + (sameView(view, everything) ? ' selected' : '')}
          aria-current={sameView(view, everything) ? 'true' : undefined}
          onClick={() => onSelect(everything)}
        >
          <Icon name="everything" />
          <span>{t('Everything')}</span>
        </button>
        {accounts.map((account) => {
          const tree = treeOf.get(account.id);
          if (!tree) return null;
          return (
            <section key={account.id} className="account" aria-label={account.label}>
              <button
                type="button"
                className="account-header"
                aria-expanded={!tree.collapsed}
                onClick={() => onToggleAccount(account.id)}
              >
                <Icon name={tree.collapsed ? 'chevronRight' : 'chevronDown'} />
                <span className="avatar" style={{ background: account.accent }}>
                  {account.avatar_text}
                </span>
                <span className="account-label">{account.label}</span>
              </button>
              {!tree.collapsed && (
                <ul className="folder-tree">
                  {tree.nodes.map((node) => (
                    <FolderRow
                      key={node.id}
                      node={node}
                      selected={view.kind === 'folder' && view.id === node.id}
                      onSelect={() => onSelect({ kind: 'folder', id: node.id })}
                      onToggle={() => onToggleFolder(account.id, node.path)}
                    />
                  ))}
                </ul>
              )}
            </section>
          );
        })}
      </div>
      <footer className="pane-footer">
        <button type="button" className="add-account" disabled title={t('Coming soon')}>
          <Icon name="add" />
          <span>{t('Add Account')}</span>
        </button>
      </footer>
    </aside>
  );
}

function FolderRow({
  node,
  selected,
  onSelect,
  onToggle,
}: {
  node: FolderNodeDto;
  selected: boolean;
  onSelect(): void;
  onToggle(): void;
}) {
  // Unread mail in folded-away subfolders counts on the parent.
  const unread = node.unread + (node.expanded ? 0 : node.hidden_unread);
  return (
    <li className={'folder' + (selected ? ' selected' : '')} style={{ paddingLeft: 8 + node.depth * 16 }}>
      {node.has_children ? (
        <button
          type="button"
          className="disclosure"
          aria-label={node.expanded ? t('Collapse {name}', { name: node.name }) : t('Expand {name}', { name: node.name })}
          aria-expanded={node.expanded}
          onClick={onToggle}
        >
          <Icon name={node.expanded ? 'chevronDown' : 'chevronRight'} />
        </button>
      ) : (
        <span className="disclosure-space" />
      )}
      <button
        type="button"
        className={'folder-button kind-' + node.kind}
        disabled={!node.selectable}
        aria-current={selected ? 'true' : undefined}
        onClick={onSelect}
      >
        <Icon name={node.kind} />
        <span className="folder-name">{node.name}</span>
        {unread > 0 && (
          <span className="badge" aria-label={t('{n} unread', { n: unread })}>
            {unread}
          </span>
        )}
      </button>
    </li>
  );
}
