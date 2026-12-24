import { type DragEvent, type MouseEvent, type ReactNode, useState } from 'react';

import type { AccountDto } from '../bindings/AccountDto';
import type { AccountPickerDto } from '../bindings/AccountPickerDto';
import type { ExtensionRowDto } from '../bindings/ExtensionRowDto';
import type { FolderNodeDto } from '../bindings/FolderNodeDto';
import type { FolderPaneDto } from '../bindings/FolderPaneDto';
import type { FolderTreeDto } from '../bindings/FolderTreeDto';
import type { HiddenAccountsDto } from '../bindings/HiddenAccountsDto';
import type { Intent } from '../bindings/Intent';
import type { MenuTarget } from '../bindings/MenuTarget';
import type { PersonalFoldersDto } from '../bindings/PersonalFoldersDto';
import type { UnreadDto } from '../bindings/UnreadDto';
import type { ViewKey } from '../bindings/ViewKey';
import { t } from '../i18n/t';
import { carriesMessage, draggedMessage, isCopyDrag } from '../state/dragMessages';
import { sameView } from '../state/screen';
import { useOpenOnDrag } from '../state/useOpenOnDrag';
import { AccountChip } from './AccountChip';
import { AccountSwitcher } from './AccountSwitcher';
import type { Point } from './ContextMenu';
import { FolderIcon } from './FolderIcon';
import { hasIcon, Icon } from './Icon';
import { PaneDivider } from './PaneDivider';
import { useWindowHandle } from './TitleBar';
import './FolderPane.css';

/** What an account heading carries while it is dragged onto another. */
const ACCOUNT_DRAG = 'application/x-alcedo-account';

/** What an extension's row carries while it is dragged. The extension is in
 * the type, because a row under the drag can read types but not data. The
 * browser lowercases types. */
const viewDrag = (extension: string) => `application/x-alcedo-view-${extension}`.toLowerCase();

/** An unread count; nothing when there is none. */
function Badge({ count }: { count: number }) {
  if (count <= 0) return null;
  return (
    <span className="badge" aria-label={t('{n} unread', { n: count })}>
      {count}
    </span>
  );
}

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
  /** The stacked layout's headings, the hidden accounts and the divider's
   * limits, as Rust decides them. */
  pane: FolderPaneDto;
  /** The extensions' lists: rows without a section after "Everything", the
   * others in their sections at the foot of the pane. */
  extensionRows?: ExtensionRowDto[];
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
  /** Sends an intent of the pane's own: the account order, hidden accounts,
   * the "Folders" group and the divider. */
  send(intent: Intent): void;
}

/** "Everything", then each account with its folder tree (stacked layout). */
// eslint-disable-next-line max-lines-per-function
export function FolderPane({
  accounts,
  needsSignIn = [],
  trees,
  picker = null,
  unread = [],
  pane,
  extensionRows = [],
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
  send,
}: Props) {
  // The divider's width while it is dragged, and after the drag until Rust
  // sends the width it kept (`from` is the width the drag started from).
  const [dragged, setDragged] = useState<{ from: number; width: number } | null>(null);
  const [dropOn, setDropOn] = useState<string | null>(null);
  const shownWidth = dragged && dragged.from === width ? dragged.width : width;
  const windowHandle = useWindowHandle();
  const treeOf = new Map(trees.map((tree) => [tree.account, tree]));
  const accountOf = new Map(accounts.map((account) => [account.id, account]));
  const everything: ViewKey = { kind: 'everything' };
  // The innermost row answers; the webview's own menu never shows.
  const menuFor = (target: MenuTarget) => (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    onOpenMenu(target, { x: event.clientX, y: event.clientY });
  };
  const folderRow = (tree: FolderTreeDto, node: FolderNodeDto, indent: number) => (
    <FolderRow
      key={node.id}
      node={node}
      indent={indent}
      selected={view.kind === 'folder' && view.id === node.id}
      onSelect={() => onSelect({ kind: 'folder', id: node.id })}
      onToggle={() => onToggleFolder(tree.account, node.path)}
      onDropMessage={(id, copy) => onDropMessage(node.id, id, copy)}
      onContextMenu={menuFor({ kind: 'view', view: { kind: 'folder', id: node.id } })}
    />
  );
  /** The system folders, then GNOME's "Folders" group and, while it is open,
   * the account's own folders one level deeper. */
  const rows = (tree: FolderTreeDto) => {
    const group = tree.personal;
    return (
      <>
        {tree.nodes.map((node) => folderRow(tree, node, 0))}
        {group && (
          <PersonalGroupRow
            group={group}
            onToggle={() => send({ type: 'TogglePersonalFolders', account: tree.account })}
          />
        )}
        {group?.expanded && group.nodes.map((node) => folderRow(tree, node, 1))}
      </>
    );
  };
  /** An account heading with its folders (stacked layout). Headings are
   * dragged onto each other to change the order. */
  const section = (id: string) => {
    const account = accountOf.get(id);
    const tree = treeOf.get(id);
    if (!account || !tree) return null;
    const takesDrag = (event: DragEvent) => event.dataTransfer.types.includes(ACCOUNT_DRAG);
    return (
      <AccountSection
        key={account.id}
        label={account.label}
        collapsed={tree.collapsed}
        onToggle={() => onToggleAccount(account.id)}
      >
        <button
          type="button"
          className={'account-header' + (dropOn === account.id ? ' drop-target' : '')}
          aria-expanded={!tree.collapsed}
          draggable
          onClick={() => onToggleAccount(account.id)}
          onContextMenu={menuFor({ kind: 'account', account: account.id })}
          onDragStart={(event) => {
            event.dataTransfer.setData(ACCOUNT_DRAG, account.id);
            event.dataTransfer.effectAllowed = 'move';
          }}
          onDragOver={(event) => {
            if (!takesDrag(event)) return;
            event.preventDefault();
            event.dataTransfer.dropEffect = 'move';
            setDropOn(account.id);
          }}
          onDragLeave={() => setDropOn((on) => (on === account.id ? null : on))}
          onDrop={(event) => {
            setDropOn(null);
            if (!takesDrag(event)) return;
            event.preventDefault();
            const moved = event.dataTransfer.getData(ACCOUNT_DRAG);
            if (moved && moved !== account.id) send({ type: 'ReorderAccount', account: moved, before: account.id });
          }}
          onDragEnd={() => setDropOn(null)}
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
      </AccountSection>
    );
  };
  return (
    <aside className="folder-pane" style={{ width: shownWidth }} aria-label={t('Folders')}>
      <header className="pane-title" {...windowHandle}>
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
        {extensionRows
          .filter((row) => row.section === null)
          .map((row) => (
            <ExtensionRow key={row.id} row={row} view={view} onSelect={onSelect} onContextMenu={menuFor({ kind: 'view', view: { kind: 'extension', id: row.id } })} send={send} />
          ))}
        {picker
          ? (() => {
              // One account's folders, with no heading and never folded away.
              const tree = picker.current ? treeOf.get(picker.current) : undefined;
              return tree ? <ul className="folder-tree picked">{rows(tree)}</ul> : null;
            })()
          : (
              <>
                {pane.shown.map(section)}
                {pane.hidden && (
                  <HiddenAccountsRow hidden={pane.hidden} onToggle={() => send({ type: 'ToggleHiddenAccounts' })} />
                )}
                {pane.hidden?.expanded && pane.hidden.accounts.map(section)}
              </>
            )}
        <ExtensionSections rows={extensionRows} view={view} onSelect={onSelect} menuFor={menuFor} send={send} />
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
      <PaneDivider
        width={shownWidth}
        min={pane.min_width}
        max={pane.max_width}
        onPreview={(next) => setDragged({ from: width, width: next })}
        onCommit={(next) => {
          setDragged({ from: width, width: next });
          send({ type: 'SetFolderPaneWidth', width: next });
        }}
        onCancel={() => setDragged(null)}
      />
    </aside>
  );
}

/** One account's heading and folders. Folded away, it opens under a dragged
 * message. */
function AccountSection({
  label,
  collapsed,
  onToggle,
  children,
}: {
  label: string;
  collapsed: boolean;
  onToggle(): void;
  children: ReactNode;
}) {
  const openOnDrag = useOpenOnDrag(collapsed, onToggle);
  return (
    <section className="account" aria-label={label} {...openOnDrag}>
      {children}
    </section>
  );
}

/** GNOME's "Folders" row, over the account's own folders. */
function PersonalGroupRow({ group, onToggle }: { group: PersonalFoldersDto; onToggle(): void }) {
  const openOnDrag = useOpenOnDrag(!group.expanded, onToggle);
  return (
    <li className="folder personal-group" title={group.tooltip} style={{ paddingLeft: 8 }} {...openOnDrag}>
      <button
        type="button"
        className="disclosure"
        aria-label={group.tooltip}
        aria-expanded={group.expanded}
        onClick={onToggle}
      >
        <Icon name={group.expanded ? 'chevronDown' : 'chevronRight'} />
      </button>
      <button type="button" className="folder-button kind-other" aria-expanded={group.expanded} onClick={onToggle}>
        <FolderIcon kind="other" />
        <span className="folder-name">{group.label}</span>
        {!group.expanded && <Badge count={group.unread} />}
      </button>
    </li>
  );
}

/** GNOME's "Hidden Accounts (n)" row: opens and closes the area under it. */
function HiddenAccountsRow({ hidden, onToggle }: { hidden: HiddenAccountsDto; onToggle(): void }) {
  const openOnDrag = useOpenOnDrag(!hidden.expanded, onToggle);
  return (
    <button
      type="button"
      className="hidden-accounts"
      title={hidden.tooltip}
      aria-expanded={hidden.expanded}
      onClick={onToggle}
      {...openOnDrag}
    >
      <Icon name={hidden.expanded ? 'chevronDown' : 'chevronRight'} />
      <Icon name="conceal" />
      <span className="folder-name">{hidden.label}</span>
      {!hidden.expanded && <Badge count={hidden.unread} />}
    </button>
  );
}

// eslint-disable-next-line max-lines-per-function
function FolderRow({
  node,
  indent,
  selected,
  onSelect,
  onToggle,
  onDropMessage,
  onContextMenu,
}: {
  node: FolderNodeDto;
  /** Levels added to the node's own depth (inside the "Folders" group). */
  indent: number;
  selected: boolean;
  onSelect(): void;
  onToggle(): void;
  onDropMessage(id: number, copy: boolean): void;
  onContextMenu(event: MouseEvent): void;
}) {
  const [isDropTarget, setDropTarget] = useState(false);
  const openOnDrag = useOpenOnDrag(node.has_children && !node.expanded, onToggle);
  // Unread mail in folded-away subfolders counts on the parent.
  const unread = node.unread + (node.expanded ? 0 : node.hidden_unread);
  return (
    <li
      className={'folder' + (selected ? ' selected' : '') + (isDropTarget ? ' drop-target' : '')}
      style={{ paddingLeft: 8 + (node.depth + indent) * 16 }}
      // On the row, not the button: a folder that cannot be opened has a menu
      // too, and its button takes no events.
      onContextMenu={onContextMenu}
      onDragEnter={openOnDrag.onDragEnter}
      onDragOver={(event) => {
        if (!node.selectable || !carriesMessage(event)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = isCopyDrag(event) ? 'copy' : 'move';
        setDropTarget(true);
      }}
      onDragLeave={(event) => {
        openOnDrag.onDragLeave(event);
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTarget(false);
      }}
      onDrop={(event) => {
        openOnDrag.onDrop();
        setDropTarget(false);
        const id = draggedMessage(event);
        if (!node.selectable || id === null) return;
        event.preventDefault();
        onDropMessage(id, isCopyDrag(event));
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
        <FolderIcon kind={node.kind} />
        <span className="folder-name">{node.name}</span>
        <Badge count={unread} />
      </button>
    </li>
  );
}

/** One of an extension's lists, drawn as the unified inbox is. */
function ExtensionRow({
  row,
  view,
  onSelect,
  onContextMenu,
  send,
}: {
  row: ExtensionRowDto;
  view: ViewKey;
  onSelect(view: ViewKey): void;
  onContextMenu(event: MouseEvent): void;
  send(intent: Intent): void;
}) {
  const [isDropTarget, setDropTarget] = useState(false);
  const target: ViewKey = { kind: 'extension', id: row.id };
  const selected = sameView(view, target);
  const dragType = viewDrag(row.extension);
  const takesDrag = (event: DragEvent) => event.dataTransfer.types.includes(dragType);
  return (
    <button
      type="button"
      className={'everything extension-row' + (selected ? ' selected' : '') + (isDropTarget ? ' drop-target' : '')}
      draggable={row.reorderable || undefined}
      onDragStart={(event) => {
        event.dataTransfer.setData(dragType, row.id);
        event.dataTransfer.effectAllowed = 'move';
      }}
      onDragOver={(event) => {
        if (!takesDrag(event)) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = 'move';
        setDropTarget(true);
      }}
      onDragLeave={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTarget(false);
      }}
      onDrop={(event) => {
        setDropTarget(false);
        if (!takesDrag(event)) return;
        event.preventDefault();
        const dragged = event.dataTransfer.getData(dragType);
        if (dragged && dragged !== row.id) send({ type: 'ExtensionViewsReordered', dragged, target: row.id });
      }}
      title={row.tooltip}
      aria-current={selected ? 'true' : undefined}
      onClick={() => onSelect(target)}
      onContextMenu={onContextMenu}
    >
      <Icon name={hasIcon(row.icon) ? row.icon : 'folder'} />
      <span>{row.title}</span>
      <Badge count={row.unread} />
    </button>
  );
}

/** The rows that have a section, grouped by section in the order given. A
 * titled section folds, as Rust says; an untitled one is a plain group after
 * a separator. */
function ExtensionSections({
  rows,
  view,
  onSelect,
  menuFor,
  send,
}: {
  rows: ExtensionRowDto[];
  view: ViewKey;
  onSelect(view: ViewKey): void;
  menuFor(target: MenuTarget): (event: MouseEvent) => void;
  send(intent: Intent): void;
}) {
  const groups: { title: string; collapsed: boolean; rows: ExtensionRowDto[] }[] = [];
  for (const row of rows) {
    if (row.section === null) continue;
    const last = groups[groups.length - 1];
    if (last && last.title === row.section.title) last.rows.push(row);
    else groups.push({ title: row.section.title, collapsed: row.section.collapsed, rows: [row] });
  }
  return (
    <>
      {groups.map((group) => (
        <ExtensionSection key={group.title} {...group} view={view} onSelect={onSelect} menuFor={menuFor} send={send} />
      ))}
    </>
  );
}

function ExtensionSection({
  title,
  collapsed,
  rows,
  view,
  onSelect,
  menuFor,
  send,
}: {
  title: string;
  collapsed: boolean;
  rows: ExtensionRowDto[];
  view: ViewKey;
  onSelect(view: ViewKey): void;
  menuFor(target: MenuTarget): (event: MouseEvent) => void;
  send(intent: Intent): void;
}) {
  return (
    <section className="account extension-section" aria-label={title === '' ? undefined : title}>
      {title !== '' && (
        <button
          type="button"
          className="account-header"
          aria-expanded={!collapsed}
          onClick={() => send({ type: 'ExtensionSectionToggled', title })}
        >
          <Icon name={collapsed ? 'chevronRight' : 'chevronDown'} />
          <span className="account-label">{title}</span>
        </button>
      )}
      {!collapsed &&
        rows.map((row) => (
          <ExtensionRow key={row.id} row={row} view={view} onSelect={onSelect} onContextMenu={menuFor({ kind: 'view', view: { kind: 'extension', id: row.id } })} send={send} />
        ))}
    </section>
  );
}
