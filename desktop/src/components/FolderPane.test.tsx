import { createEvent, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { fakeDataTransfer } from '../test/fakeDataTransfer';
import { standardScreen } from '../test/screenFixture';
import { FolderPane } from './FolderPane';

const { snapshot } = standardScreen;

function renderPane(overrides: Partial<Parameters<typeof FolderPane>[0]> = {}) {
  const props = {
    accounts: snapshot.accounts,
    trees: snapshot.folder_trees,
    view: snapshot.view,
    width: 240,
    onSelect: vi.fn(),
    onToggleFolder: vi.fn(),
    onToggleAccount: vi.fn(),
    onDropMessage: vi.fn(),
    onOpenMenu: vi.fn(),
    onAddAccount: vi.fn(),
    onChooseAccount: vi.fn(),
    ...overrides,
  };
  render(<FolderPane {...props} />);
  return props;
}

describe('FolderPane', () => {
  it('shows every account with its folders and unread badges', () => {
    renderPane();
    for (const account of snapshot.accounts) {
      const section = screen.getByRole('region', { name: account.label });
      const tree = snapshot.folder_trees.find((t) => t.account === account.id);
      for (const node of tree?.nodes ?? []) {
        expect(within(section).getAllByText(node.name).length).toBeGreaterThan(0);
      }
      const unread = (tree?.nodes ?? []).filter((n) => n.unread > 0);
      for (const node of unread) {
        expect(within(section).getAllByLabelText(`${node.unread} unread`).length).toBeGreaterThan(0);
      }
    }
  });

  it('marks Everything as the current view', () => {
    renderPane();
    expect(screen.getByRole('button', { name: 'Everything' })).toHaveAttribute('aria-current', 'true');
  });

  it('selects a folder and toggles an account', async () => {
    const props = renderPane();
    const first = snapshot.accounts[0]!;
    const inbox = snapshot.folder_trees[0]!.nodes.find((n) => n.kind === 'inbox')!;
    const section = screen.getByRole('region', { name: first.label });
    await userEvent.click(within(section).getByRole('button', { name: new RegExp(`^${inbox.name}`) }));
    expect(props.onSelect).toHaveBeenCalledWith({ kind: 'folder', id: inbox.id });
    await userEvent.click(within(section).getByRole('button', { name: new RegExp(first.label) }));
    expect(props.onToggleAccount).toHaveBeenCalledWith(first.id);
  });

  it('takes a dragged message on a folder, as a copy when Ctrl is held', () => {
    const props = renderPane();
    const inbox = snapshot.folder_trees[0]!.nodes.find((n) => n.kind === 'inbox')!;
    const section = screen.getByRole('region', { name: snapshot.accounts[0]!.label });
    const folder = within(section).getByRole('button', { name: new RegExp(`^${inbox.name}`) }).closest('li')!;
    const dataTransfer = fakeDataTransfer({ 'application/x-alcedo-message': '7' });

    expect(fireEvent.dragOver(folder, { dataTransfer })).toBe(false);
    expect(folder).toHaveClass('drop-target');
    // jsdom has no DragEvent, so the modifier keys are set by hand.
    for (const ctrlKey of [false, true]) {
      const drop = createEvent.drop(folder, { dataTransfer });
      Object.defineProperties(drop, { ctrlKey: { value: ctrlKey }, metaKey: { value: false } });
      fireEvent(folder, drop);
    }

    expect(folder).not.toHaveClass('drop-target');
    expect(vi.mocked(props.onDropMessage).mock.calls).toEqual([
      [inbox.id, 7, false],
      [inbox.id, 7, true],
    ]);
  });

  it('ignores a drag that carries no message, and folders that cannot hold mail', () => {
    const tree = snapshot.folder_trees[0]!;
    const nodes = [{ ...tree.nodes[0]!, selectable: false, has_children: false, name: 'Group' }];
    const props = renderPane({ trees: [{ ...tree, nodes }], accounts: [snapshot.accounts[0]!] });
    const folder = screen.getByText('Group').closest('li')!;

    const message = fakeDataTransfer({ 'application/x-alcedo-message': '7' });
    expect(fireEvent.dragOver(folder, { dataTransfer: message })).toBe(true);
    fireEvent.drop(folder, { dataTransfer: message });
    const files = fakeDataTransfer({ Files: '' });
    expect(fireEvent.dragOver(folder, { dataTransfer: files })).toBe(true);

    expect(props.onDropMessage).not.toHaveBeenCalled();
  });

  it('hides the folders of a collapsed account', () => {
    const trees = snapshot.folder_trees.map((tree, index) => (index === 0 ? { ...tree, collapsed: true } : tree));
    renderPane({ trees });
    const section = screen.getByRole('region', { name: snapshot.accounts[0]!.label });
    expect(within(section).queryByRole('list')).toBeNull();
  });

  it('counts unread mail of folded subfolders on the parent', () => {
    const tree = snapshot.folder_trees[0]!;
    const parent = { ...tree.nodes[0]!, has_children: true, expanded: false, unread: 2, hidden_unread: 3, name: 'Parent' };
    renderPane({ trees: [{ ...tree, nodes: [parent] }], accounts: [snapshot.accounts[0]!] });
    expect(screen.getByLabelText('5 unread')).toBeInTheDocument();
  });

  it('asks for the menu of what was right-clicked', () => {
    const props = renderPane();
    const account = snapshot.accounts[0]!;
    const inbox = snapshot.folder_trees[0]!.nodes.find((n) => n.kind === 'inbox')!;
    const section = screen.getByRole('region', { name: account.label });
    const at = { clientX: 30, clientY: 40 };

    fireEvent.contextMenu(screen.getByRole('button', { name: 'Everything' }), at);
    fireEvent.contextMenu(within(section).getByRole('button', { name: new RegExp(account.label) }), at);
    fireEvent.contextMenu(within(section).getByRole('button', { name: new RegExp(`^${inbox.name}`) }), at);
    fireEvent.contextMenu(section.parentElement!, at);

    const point = { x: 30, y: 40 };
    expect(vi.mocked(props.onOpenMenu).mock.calls).toEqual([
      [{ kind: 'view', view: { kind: 'everything' } }, point],
      [{ kind: 'account', account: account.id }, point],
      [{ kind: 'view', view: { kind: 'folder', id: inbox.id } }, point],
      [{ kind: 'pane' }, point],
    ]);
  });

  it('opens the add-account dialog from the foot of the pane', async () => {
    const props = renderPane();
    await userEvent.click(screen.getByRole('button', { name: 'Add Account' }));
    expect(props.onAddAccount).toHaveBeenCalledOnce();
  });

  describe('with the account switcher (picker layout)', () => {
    const [alice, bob] = snapshot.accounts as [(typeof snapshot.accounts)[0], (typeof snapshot.accounts)[0]];
    const picker = { current: bob.id, caption: { text: '3 accounts', needs_attention: false } };
    const unread = [
      { account: alice.id, inbox: 4, total: 9 },
      { account: bob.id, inbox: 7, total: 9 },
    ];
    const switcherButton = () => screen.getByRole('button', { name: 'Switch account' });

    it("shows only the current account's folders, with no account headings and no footer", () => {
      renderPane({ picker, unread });
      const bobTree = snapshot.folder_trees.find((t) => t.account === bob.id)!;
      const aliceOnly = snapshot.folder_trees
        .find((t) => t.account === alice.id)!
        .nodes.filter((n) => !bobTree.nodes.some((b) => b.name === n.name));
      expect(screen.queryByRole('region')).toBeNull();
      expect(screen.getAllByRole('listitem')).toHaveLength(bobTree.nodes.length);
      for (const node of aliceOnly) expect(screen.queryByText(node.name)).toBeNull();
      // "Add Account" is in the popover only.
      expect(screen.queryByRole('button', { name: 'Add Account' })).toBeNull();
    });

    it('shows the current account, its caption and its Inbox count on the button', () => {
      renderPane({ picker, unread });
      const button = switcherButton();
      expect(within(button).getByText(bob.label)).toBeInTheDocument();
      expect(within(button).getByText('3 accounts')).toBeInTheDocument();
      expect(within(button).getByLabelText('7 unread')).toBeInTheDocument();
      expect(button).toHaveAttribute('title', bob.email);
    });

    it('draws a caption that needs attention, with the warning mark', () => {
      renderPane({
        picker: { current: bob.id, caption: { text: 'Sign-in required', needs_attention: true } },
        needsSignIn: [bob.id],
        unread,
      });
      const button = switcherButton();
      expect(within(button).getByText('Sign-in required')).toHaveClass('attention');
      expect(button).toHaveAttribute('title', 'Sign-in required');
    });

    it('lists every account in the popover with a check on the current one, and chooses one', async () => {
      const props = renderPane({ picker, unread, needsSignIn: [alice.id] });
      await userEvent.click(switcherButton());
      const rows = screen.getAllByRole('menuitemradio');
      expect(rows).toHaveLength(snapshot.accounts.length);
      expect(rows.map((row) => row.getAttribute('aria-checked'))).toEqual(
        snapshot.accounts.map((account) => String(account.id === bob.id)),
      );
      expect(within(rows[0]!).getByText('Sign-in required')).toBeInTheDocument();
      expect(within(rows[0]!).getByLabelText('4 unread')).toBeInTheDocument();
      await userEvent.click(rows[0]!);
      expect(props.onChooseAccount).toHaveBeenCalledExactlyOnceWith(alice.id);
      expect(screen.queryByRole('menu')).toBeNull();
    });

    it('opens Add Account from the popover, and Escape closes the popover and keeps the focus', async () => {
      const props = renderPane({ picker, unread });
      await userEvent.click(switcherButton());
      await userEvent.click(screen.getByRole('menuitem', { name: 'Add Account' }));
      expect(props.onAddAccount).toHaveBeenCalledOnce();

      await userEvent.click(switcherButton());
      expect(screen.getByRole('menu')).toBeInTheDocument();
      await userEvent.keyboard('{Escape}');
      expect(screen.queryByRole('menu')).toBeNull();
      expect(switcherButton()).toHaveFocus();
      expect(props.onChooseAccount).not.toHaveBeenCalled();
    });

    it('asks to choose an account when none is current', () => {
      renderPane({ picker: { current: null, caption: null } });
      expect(within(switcherButton()).getByText('Select account')).toBeInTheDocument();
      expect(screen.queryAllByRole('listitem')).toHaveLength(0);
    });

    it('does not fold the current account away', () => {
      const trees = snapshot.folder_trees.map((tree) => ({ ...tree, collapsed: true }));
      renderPane({ picker, trees });
      expect(screen.getAllByRole('listitem').length).toBeGreaterThan(0);
    });
  });
});
