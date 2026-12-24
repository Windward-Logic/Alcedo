import { act, cleanup, createEvent, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { DragEvent } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { startMessageDrag } from '../state/dragMessages';
import { OPEN_ON_DRAG_MS } from '../state/useOpenOnDrag';
import { fakeDataTransfer } from '../test/fakeDataTransfer';
import { standardScreen } from '../test/screenFixture';
import { FolderPane } from './FolderPane';

const { snapshot } = standardScreen;

function renderPane(overrides: Partial<Parameters<typeof FolderPane>[0]> = {}) {
  const props = {
    accounts: snapshot.accounts,
    trees: snapshot.folder_trees,
    pane: snapshot.folder_pane,
    view: snapshot.view,
    width: 240,
    send: vi.fn(),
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
      for (const node of [...(tree?.nodes ?? []), ...(tree?.personal?.nodes ?? [])]) {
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

  // WebKitGTK can report Ctrl as held on dragover and drop after it was let go
  // (Ctrl+click to select, release, drag), but is right when the drag starts.
  it.each([
    { startsWithCtrl: false, dropsWithCtrl: false, copy: false },
    { startsWithCtrl: true, dropsWithCtrl: true, copy: true },
    { startsWithCtrl: false, dropsWithCtrl: true, copy: false },
    { startsWithCtrl: true, dropsWithCtrl: false, copy: false },
  ])(
    'takes a dragged message: Ctrl at the start $startsWithCtrl, at the drop $dropsWithCtrl, copies $copy',
    ({ startsWithCtrl, dropsWithCtrl, copy }) => {
      const props = renderPane();
      const inbox = snapshot.folder_trees[0]!.nodes.find((n) => n.kind === 'inbox')!;
      const section = screen.getByRole('region', { name: snapshot.accounts[0]!.label });
      const folder = within(section).getByRole('button', { name: new RegExp(`^${inbox.name}`) }).closest('li')!;
      const dataTransfer = fakeDataTransfer();
      const start = { dataTransfer, ctrlKey: startsWithCtrl, metaKey: false };
      startMessageDrag(start as unknown as DragEvent, 7);
      // jsdom has no DragEvent, so the modifier keys are set by hand.
      const held = { ctrlKey: { value: dropsWithCtrl }, metaKey: { value: false } };

      const over = createEvent.dragOver(folder, { dataTransfer });
      Object.defineProperties(over, held);
      expect(fireEvent(folder, over)).toBe(false);
      expect(folder).toHaveClass('drop-target');
      expect(dataTransfer.dropEffect).toBe(copy ? 'copy' : 'move');
      const drop = createEvent.drop(folder, { dataTransfer });
      Object.defineProperties(drop, held);
      fireEvent(folder, drop);

      expect(folder).not.toHaveClass('drop-target');
      expect(vi.mocked(props.onDropMessage).mock.calls).toEqual([[inbox.id, 7, copy]]);
    },
  );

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

  describe('a message held over a closed row', () => {
    beforeEach(() => vi.useFakeTimers());
    afterEach(() => vi.useRealTimers());

    const account = snapshot.accounts[0]!;
    const tree = snapshot.folder_trees[0]!;
    const personal = snapshot.folder_trees.find((t) => t.personal)!.personal!;
    const parent = { ...tree.nodes[0]!, name: 'Parent', selectable: false, has_children: true, expanded: false };
    const hidden = { label: 'Hidden Accounts (1)', tooltip: '', accounts: [], expanded: false, unread: 0 };
    const message = () => fakeDataTransfer({ 'application/x-alcedo-message': '7' });
    const wait = (ms: number) => act(() => vi.advanceTimersByTime(ms));

    /** One account with a folder, the "Folders" group and the hidden accounts. */
    function renderFolding({ open = false } = {}) {
      const foldable = {
        ...tree,
        collapsed: false,
        nodes: [{ ...parent, expanded: open }],
        personal: { ...personal, label: 'Own folders', expanded: open, nodes: [] },
      };
      return renderPane({
        accounts: [account],
        trees: [foldable],
        pane: { ...snapshot.folder_pane, shown: [account.id], hidden: { ...hidden, expanded: open } },
      });
    }

    it('opens a folder that holds no mail itself, the "Folders" group and the hidden accounts', () => {
      const props = renderFolding();
      for (const name of ['Parent', 'Own folders', hidden.label]) {
        const row = screen.getByText(name);
        fireEvent.dragEnter(row, { dataTransfer: message() });
        wait(OPEN_ON_DRAG_MS);
        fireEvent.dragLeave(row);
      }
      expect(vi.mocked(props.onToggleFolder).mock.calls).toEqual([[account.id, parent.path]]);
      expect(vi.mocked(props.send).mock.calls).toEqual([
        [{ type: 'TogglePersonalFolders', account: account.id }],
        [{ type: 'ToggleHiddenAccounts' }],
      ]);
    });

    it('opens a collapsed account once, though the message moves about on its heading', () => {
      const props = renderPane({ accounts: [account], trees: [{ ...tree, collapsed: true }] });
      const label = screen.getByText(account.label);
      const heading = label.closest('button')!;
      // As WebKitGTK sends it: the next element is entered before the last is
      // left, and neither event names the other element.
      fireEvent.dragEnter(heading, { dataTransfer: message() });
      wait(OPEN_ON_DRAG_MS / 2);
      fireEvent.dragEnter(label, { dataTransfer: message() });
      fireEvent.dragLeave(heading, { dataTransfer: message() });
      wait(OPEN_ON_DRAG_MS / 2);
      expect(vi.mocked(props.onToggleAccount).mock.calls).toEqual([[account.id]]);
      wait(OPEN_ON_DRAG_MS * 3);
      expect(props.onToggleAccount).toHaveBeenCalledOnce();
    });

    it('leaves rows alone when they are open, passed over, dropped on, or under another drag', () => {
      const open = renderFolding({ open: true });
      for (const name of ['Parent', 'Own folders', hidden.label]) {
        fireEvent.dragEnter(screen.getByText(name), { dataTransfer: message() });
      }
      wait(OPEN_ON_DRAG_MS);
      expect(open.onToggleFolder).not.toHaveBeenCalled();
      expect(open.send).not.toHaveBeenCalled();
      cleanup();

      const shut = renderFolding();
      const row = screen.getByText('Parent');
      for (const end of [fireEvent.dragLeave, fireEvent.drop]) {
        fireEvent.dragEnter(row, { dataTransfer: message() });
        wait(OPEN_ON_DRAG_MS - 1);
        end(row, { dataTransfer: message() });
        wait(OPEN_ON_DRAG_MS);
      }
      fireEvent.dragEnter(row, { dataTransfer: fakeDataTransfer({ Files: '' }) });
      wait(OPEN_ON_DRAG_MS);
      expect(shut.onToggleFolder).not.toHaveBeenCalled();
    });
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

  describe('the stacked layout of 5.11b', () => {
    const [alice, bob, carol] = snapshot.accounts as [
      (typeof snapshot.accounts)[0],
      (typeof snapshot.accounts)[0],
      (typeof snapshot.accounts)[0],
    ];
    const aliceTree = () => snapshot.folder_trees.find((t) => t.account === alice.id)!;
    const rowNames = (section: HTMLElement) =>
      within(section)
        .getAllByRole('listitem')
        .map((item) => item.querySelector('.folder-name')?.textContent);

    it('draws the "Folders" group after the system folders, its folders one level deeper', async () => {
      const props = renderPane();
      const tree = aliceTree();
      const group = tree.personal!;
      const section = screen.getByRole('region', { name: alice.label });
      expect(rowNames(section)).toEqual([
        ...tree.nodes.map((n) => n.name),
        group.label,
        ...group.nodes.map((n) => n.name),
      ]);
      const first = within(section).getByRole('button', { name: new RegExp(`^${group.nodes[0]!.name}`) }).closest('li')!;
      expect(first.style.paddingLeft).toBe(`${8 + (group.nodes[0]!.depth + 1) * 16}px`);

      await userEvent.click(within(section).getByRole('button', { name: group.label }));
      expect(props.send).toHaveBeenCalledWith({ type: 'TogglePersonalFolders', account: alice.id });
    });

    it('hides a closed group\'s folders and counts their unread on it', () => {
      const tree = aliceTree();
      const closed = { ...tree, personal: { ...tree.personal!, expanded: false, unread: 6 } };
      renderPane({ trees: [closed], accounts: [alice] });
      const section = screen.getByRole('region', { name: alice.label });
      expect(rowNames(section)).toEqual([...tree.nodes.map((n) => n.name), tree.personal!.label]);
      expect(within(section).getByLabelText('6 unread')).toBeInTheDocument();
    });

    it('puts hidden accounts under their own row, opened on request', async () => {
      const hidden = {
        label: 'Hidden Accounts (1)',
        tooltip: 'Show hidden accounts',
        accounts: [bob.id],
        expanded: false,
        unread: 3,
      };
      const pane = { ...snapshot.folder_pane, shown: [carol.id, alice.id], hidden };
      const props = renderPane({ pane });
      expect(screen.getAllByRole('region').map((r) => r.getAttribute('aria-label'))).toEqual([carol.label, alice.label]);
      const row = screen.getByRole('button', { name: /Hidden Accounts \(1\)/ });
      expect(row).toHaveAttribute('aria-expanded', 'false');
      expect(within(row).getByLabelText('3 unread')).toBeInTheDocument();
      await userEvent.click(row);
      expect(props.send).toHaveBeenCalledWith({ type: 'ToggleHiddenAccounts' });
    });

    it('lists the hidden accounts under the open row', () => {
      const hidden = { label: 'Hidden Accounts (1)', tooltip: '', accounts: [bob.id], expanded: true, unread: 3 };
      renderPane({ pane: { ...snapshot.folder_pane, shown: [alice.id, carol.id], hidden } });
      expect(screen.getAllByRole('region').map((r) => r.getAttribute('aria-label'))).toEqual([
        alice.label,
        carol.label,
        bob.label,
      ]);
      const row = screen.getByRole('button', { name: /Hidden Accounts \(1\)/ });
      expect(row).toHaveAttribute('aria-expanded', 'true');
      expect(within(row).queryByLabelText('3 unread')).toBeNull();
    });

    it('takes an account heading dropped on another, and only that drag', () => {
      const props = renderPane();
      const heading = (account: typeof alice) =>
        within(screen.getByRole('region', { name: account.label })).getByRole('button', { name: new RegExp(account.label) });
      const dataTransfer = fakeDataTransfer({});
      fireEvent.dragStart(heading(carol), { dataTransfer });
      expect(fireEvent.dragOver(heading(alice), { dataTransfer })).toBe(false);
      expect(heading(alice)).toHaveClass('drop-target');
      fireEvent.drop(heading(alice), { dataTransfer });
      expect(props.send).toHaveBeenCalledExactlyOnceWith({ type: 'ReorderAccount', account: carol.id, before: alice.id });

      // A message is not an account; a heading is not a folder.
      const message = fakeDataTransfer({ 'application/x-alcedo-message': '7' });
      expect(fireEvent.dragOver(heading(bob), { dataTransfer: message })).toBe(true);
      const inbox = within(screen.getByRole('region', { name: bob.label }))
        .getByRole('button', { name: /^Inbox/ })
        .closest('li')!;
      expect(fireEvent.dragOver(inbox, { dataTransfer })).toBe(true);
    });

    it('drags the divider within its limits and sends one width when the drag ends', () => {
      const props = renderPane({ width: 300 });
      const aside = screen.getByRole('complementary', { name: 'Folders' });
      const divider = screen.getByRole('separator', { name: 'Folder pane width' });
      fireEvent.mouseDown(divider, { button: 0, clientX: 300 });
      fireEvent.mouseMove(window, { clientX: 400 });
      expect(aside.style.width).toBe('400px');
      fireEvent.mouseMove(window, { clientX: 2000 });
      expect(aside.style.width).toBe(`${snapshot.folder_pane.max_width}px`);
      expect(props.send).not.toHaveBeenCalled();
      fireEvent.mouseUp(window, { clientX: 2000 });
      expect(props.send).toHaveBeenCalledExactlyOnceWith({ type: 'SetFolderPaneWidth', width: snapshot.folder_pane.max_width });
      // The kept width shows until Rust sends it.
      expect(aside.style.width).toBe(`${snapshot.folder_pane.max_width}px`);
    });

    it('moves the divider with the arrow keys', async () => {
      const props = renderPane({ width: 300 });
      screen.getByRole('separator').focus();
      await userEvent.keyboard('{ArrowLeft}');
      expect(props.send).toHaveBeenCalledWith({ type: 'SetFolderPaneWidth', width: 284 });
    });
  });
});

describe('FolderPane extension rows', () => {
  const row = (id: string, title: string, unread: number, section: { title: string; collapsed: boolean } | null) => ({
    id,
    extension: 'x',
    title,
    icon: 'search',
    tooltip: `${title} tip`,
    unread,
    section,
    reorderable: false,
  });

  it('folder_pane_lists_extension_rows_with_unread', async () => {
    const props = renderPane({
      extensionRows: [row('1', 'Related', 3, null), row('2', 'Saved', 0, { title: 'Searches', collapsed: false })],
    });
    const related = screen.getByRole('button', { name: /Related/ });
    expect(within(related).getByLabelText('3 unread')).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Searches' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: /Saved/ }));
    expect(props.onSelect).toHaveBeenCalledWith({ kind: 'extension', id: '2' });
  });

  it('marks only the open extension list', () => {
    renderPane({ extensionRows: [row('1', 'Related', 0, null), row('2', 'Saved', 0, null)], view: { kind: 'extension', id: '2' } });
    expect(screen.getByRole('button', { name: /Saved/ })).toHaveAttribute('aria-current', 'true');
    expect(screen.getByRole('button', { name: /Related/ })).not.toHaveAttribute('aria-current');
  });
});

describe('FolderPane extension sections and reordering', () => {
  const row = (id: string, extension: string, collapsed = false) => ({
    id,
    extension,
    title: `Row ${id}`,
    icon: 'search',
    tooltip: '',
    unread: 0,
    section: { title: `Section ${extension}`, collapsed },
    reorderable: true,
  });

  it('section_header_sends_the_toggle_and_draws_rusts_fold', async () => {
    const props = renderPane({ extensionRows: [row('1', 'a'), row('2', 'b', true)] });
    const open = screen.getByRole('button', { name: 'Section a' });
    await userEvent.click(open);
    expect(props.send).toHaveBeenCalledExactlyOnceWith({ type: 'ExtensionSectionToggled', title: 'Section a' });
    // Rust has not answered yet, so nothing folds.
    expect(open).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('button', { name: 'Row 1' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Section b' })).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('button', { name: 'Row 2' })).toBeNull();
  });

  it('a_reorderable_row_dropped_on_a_sibling_sends_the_reorder', () => {
    const props = renderPane({ extensionRows: [row('1', 'a'), row('2', 'a'), row('3', 'b')] });
    const at = (id: string) => screen.getByRole('button', { name: `Row ${id}` });
    const dataTransfer = fakeDataTransfer({});
    fireEvent.dragStart(at('2'), { dataTransfer });

    // Another extension's row refuses the drag.
    expect(fireEvent.dragOver(at('3'), { dataTransfer })).toBe(true);
    fireEvent.drop(at('3'), { dataTransfer });
    expect(props.send).not.toHaveBeenCalled();

    expect(fireEvent.dragOver(at('1'), { dataTransfer })).toBe(false);
    fireEvent.drop(at('1'), { dataTransfer });
    expect(props.send).toHaveBeenCalledExactlyOnceWith({ type: 'ExtensionViewsReordered', dragged: '2', target: '1' });
  });
});
