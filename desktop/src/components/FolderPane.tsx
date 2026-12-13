import { type MouseEvent, type ReactNode, useState } from 'react';

import type { AccountDto } from '../bindings/AccountDto';
import type { AccountPickerDto } from '../bindings/AccountPickerDto';
import type { FolderNodeDto } from '../bindings/FolderNodeDto';
import type { FolderTreeDto } from '../bindings/FolderTreeDto';
import type { Intent } from '../bindings/Intent';
import type { MenuTarget } from '../bindings/MenuTarget';
import type { UnreadDto } from '../bindings/UnreadDto';
import type { ViewKey } from '../bindings/ViewKey';
import { t } from '../i18n/t';
import { carriesMessage, draggedMessage } from '../state/dragMessages';
import { sameView } from '../state/screen';
import { AccountChip } from './AccountChip';
import { AccountSwitcher } from './AccountSwitcher';
import type { Point } from './ContextMenu';
import { Icon } from './Icon';

interface Props {
  accounts: AccountDto[];
  /** The accounts that must sign in again; each is marked, as in GNOME. */
  needsSignIn?: string[];
  trees: FolderTreeDto[];
  /** The account switcher when Rust says the pane uses it (picker layout):
   * then only the current account's folders show. Null: stacked. */
  picker?: AccountPickerDto | null;
  /** Inbox counts, for the switcher. */
  unread?: UnreadDto[];
  view: ViewKey;
  width: number;
  onSelect(view: ViewKey): void;
  onToggleFolder(account: string, path: string): void;
  onToggleAccount(account: string): void;
  /** A message was dropped on a folder. */
  onDropMessage(folder: number, id: number, copy: boolean): void;
  /** A right-click in the pane. */
  onOpenMenu(target: MenuTarget, at: Point): void;
  /** The main menu button, at the head of the pane. */
  menuButton?: ReactNode;
  /** "Add Account" at the foot of the pane. */
  onAddAccount(): void;
  /** An account was chosen in the switcher. */
  onChooseAccount?(account: string): void;
  /** Sends an intent of the pane's own (the account picker, the account
   * order, hidden accounts, the "Folders" group, from 5.11a/b). */
  send?(intent: Intent): void;
}

/** "Everything", then each account with its folder tree (stacked layout). */
export function FolderPane({
  accounts,
  needsSignIn = [],
  trees,
  picker = null,
  unread = [],
  view,
  width,
  onSelect,
  onToggleFolder,
  onToggleAccount,
  onDropMessage,
  onOpenMenu,
  menuButton,
  onAddAccount,
  onChooseAccount,
}: Props) {
  const treeOf = new Map(trees.map((tree) => [tree.account, tree]));
  const everything: ViewKey = { kind: 'everything' };
  // The innermost row answers; the webview's own menu never shows.
  const menuFor = (target: MenuTarget) => (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    onOpenMenu(target, { x: event.clientX, y: event.clientY });
  };
  const rows = (tree: FolderTreeDto) =>
    tree.nodes.map((node) => (
      <FolderRow
        key={node.id}
        node={node}
        selected={view.kind === 'folder' && view.id === node.id}
        onSelect={() => onSelect({ kind: 'folder', id: node.id })}
        onToggle={() => onToggleFolder(tree.account, node.path)}
        onDropMessage={(id, copy) => onDropMessage(node.id, id, copy)}
        onContextMenu={menuFor({ kind: 'view', view: { kind: 'folder', id: node.id } })}
      />
    ));
  return (
    <aside className="folder-pane" style={{ width }} aria-label={t('Folders')}>
      <header className="pane-title">
        {menuButton}
        <span>{t('Alcedo')}</span>
      </header>
      {picker && (
        <AccountSwitcher
          picker={picker}
          accounts={accounts}
          unread={unread}
          needsSignIn={needsSignIn}
          onChoose={(account) => onChooseAccount?.(account)}
          onAddAccount={onAddAccount}
        />
      )}
      <div className="folder-scroll" onContextMenu={menuFor({ kind: 'pane' })}>
        <button
          type="button"
          className={'everything' + (sameView(view, everything) ? ' selected' : '')}
          aria-current={sameView(view, everything) ? 'true' : undefined}
          onClick={() => onSelect(everything)}
          onContextMenu={menuFor({ kind: 'view', view: everything })}
        >
          <Icon name="everything" />
          <span>{t('Everything')}</span>
        </button>
        {picker
          ? (() => {
              // One account's folders, with no heading and never folded away.
              const tree = picker.current ? treeOf.get(picker.current) : undefined;
              return tree ? <ul className="folder-tree picked">{rows(tree)}</ul> : null;
            })()
          : accounts.map((account) => {
              const tree = treeOf.get(account.id);
              if (!tree) return null;
              return (
                <section key={account.id} className="account" aria-label={account.label}>
                  <button
                    type="button"
                    className="account-header"
                    aria-expanded={!tree.collapsed}
                    onClick={() => onToggleAccount(account.id)}
                    onContextMenu={menuFor({ kind: 'account', account: account.id })}
                  >
                    <Icon name={tree.collapsed ? 'chevronRight' : 'chevronDown'} />
                    <AccountChip
                      chip={{ text: account.avatar_text, accent: account.accent, photo_url: account.photo_url }}
                      size={20}
                    />
                    <span className="account-label">{account.label}</span>
                    {needsSignIn.includes(account.id) && (
                      <span className="account-warning" title={t('Sign-in required')}>
                        <Icon name="warning" />
                      </span>
                    )}
                  </button>
                  {!tree.collapsed && <ul className="folder-tree">{rows(tree)}</ul>}
                </section>
              );
            })}
      </div>
      {/* In the picker layout "Add Account" is in the switcher's popover. */}
      {!picker && (
        <footer className="pane-footer">
          <button type="button" className="add-account" onClick={onAddAccount}>
            <Icon name="add" />
            <span>{t('Add Account')}</span>
          </button>
        </footer>
      )}
    </aside>
  );
}

function FolderRow({
  node,
  selected,
  onSelect,
  onToggle,
  onDropMessage,
  onContextMenu,
}: {
  node: FolderNodeDto;
  selected: boolean;
  onSelect(): void;
  onToggle(): void;
  onDropMessage(id: number, copy: boolean): void;
  onContextMenu(event: MouseEvent): void;
}) {
  const [isDropTarget, setDropTarget] = useState(false);
  // Unread mail in folded-away subfolders counts on the parent.
  const unread = node.unread + (node.expanded ? 0 : node.hidden_unread);
  return (
    <li
      className={'folder' + (selected ? ' selected' : '') + (isDropTarget ? ' drop-target' : '')}
      style={{ paddingLeft: 8 + node.depth * 16 }}
      // On the row, not the button: a folder that cannot be opened has a menu
      // too, and its button takes no events.
      onContextMenu={onContextMenu}
      onDragOver={(event) => {
        if (!node.selectable || !carriesMessage(event)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = event.ctrlKey || event.metaKey ? 'copy' : 'move';
        setDropTarget(true);
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTarget(false);
      }}
      onDrop={(event) => {
        setDropTarget(false);
        const id = draggedMessage(event);
        if (!node.selectable || id === null) return;
        event.preventDefault();
        onDropMessage(id, event.ctrlKey || event.metaKey);
      }}
    >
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
