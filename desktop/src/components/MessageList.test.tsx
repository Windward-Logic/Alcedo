import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { ListMeta } from '../bindings/ListMeta';
import { IpcContext } from '../ipc/context';
import { fakeDataTransfer } from '../test/fakeDataTransfer';
import { fakeIpc } from '../test/fakeIpc';
import { standardScreen } from '../test/screenFixture';
import { MessageList, rowHeight } from './MessageList';

function renderList(list: ListMeta, rows = standardScreen.window.rows) {
  const fake = fakeIpc({ ...standardScreen.snapshot, list }, rows);
  const actions = {
    onSelect: vi.fn(),
    onOpenWindow: vi.fn(),
    onSetSeen: vi.fn(),
    onSetFlagged: vi.fn(),
    onToggleThread: vi.fn(),
    onOpenMenu: vi.fn(),
    onRunAction: vi.fn(),
    onSort: vi.fn(),
    onMoveColumn: vi.fn(),
    onResizeColumn: vi.fn(),
    onOpenColumnMenu: vi.fn(),
  };
  render(
    <IpcContext.Provider value={fake.ipc}>
      <MessageList list={list} showPreview density="comfortable" {...actions} />
    </IpcContext.Provider>,
  );
  return { ...fake, ...actions };
}

/** A row below the first whose subject no other row shares, to find it by. */
const plainRow = standardScreen.window.rows.find(
  (row, index, rows) => index > 0 && rows.filter((other) => other.subject === row.subject).length === 1,
)!;

const rowOf = async (subject: string) => (await screen.findByText(subject)).closest<HTMLElement>('.row')!;

describe('MessageList', () => {
  it('shows the selection bar while Rust sends one, and runs its buttons', async () => {
    const { onRunAction } = renderList(standardScreen.multi_select.snapshot.list);
    await userEvent.click(screen.getByRole('button', { name: 'Select All' }));
    expect(onRunAction).toHaveBeenCalledWith('win.mail-select-all');
  });

  it('has no selection bar for a single row', () => {
    renderList(standardScreen.snapshot.list);
    expect(screen.queryByRole('button', { name: 'Select All' })).toBeNull();
  });

  it("keeps GNOME's row heights at 14 pixels and scales them with the application text", () => {
    expect(rowHeight(true, 'comfortable')).toBe(64);
    expect(rowHeight(false, 'compact', 14)).toBe(28);
    expect(rowHeight(true, 'compact', 18)).toBe(62);
    expect(rowHeight(true, 'relaxed', 24)).toBe(110);
    expect(rowHeight(false, 'comfortable', 10)).toBe(26);
  });

  it('resizes the rows on screen when the density or the text size changes', async () => {
    const fake = fakeIpc(standardScreen.snapshot, standardScreen.window.rows);
    const none = vi.fn();
    const list = (density: 'comfortable' | 'compact', fontPx: number) => (
      <IpcContext.Provider value={fake.ipc}>
        <MessageList
          list={standardScreen.snapshot.list}
          showPreview
          density={density}
          fontPx={fontPx}
          onSelect={none}
          onOpenWindow={none}
          onSetSeen={none}
          onSetFlagged={none}
          onToggleThread={none}
          onOpenMenu={none}
          onRunAction={none}
          onSort={none}
          onMoveColumn={none}
          onResizeColumn={none}
          onOpenColumnMenu={none}
        />
      </IpcContext.Provider>
    );
    const { container, rerender } = render(list('comfortable', 14));
    const slotHeights = () => [...container.querySelectorAll<HTMLElement>('.row-slot')].map((slot) => slot.style.height);
    await waitFor(() => expect(slotHeights()[0]).toBe('64px'));

    rerender(list('compact', 14));
    await waitFor(() => expect(slotHeights()[0]).toBe('48px'));
    rerender(list('compact', 18));
    await waitFor(() => expect(new Set(slotHeights())).toEqual(new Set(['62px'])));
  });

  it('asks Rust only for the rows on screen plus a margin, even for a huge list', async () => {
    const nothing = { count: 0, focus: null, placeholder: null, bar: null };
    const list: ListMeta = { ...standardScreen.snapshot.list, total: 50_000, selection: nothing };
    const { ipc } = renderList(list);
    await waitFor(() => expect(ipc.listWindow).toHaveBeenCalled());
    const visible = Math.ceil(640 / rowHeight(true, 'comfortable'));
    for (const [, start, len] of ipc.listWindow.mock.calls) {
      expect(start).toBe(0);
      expect(len).toBeLessThanOrEqual(visible + 4 + 1 + 50);
    }
  });

  it('shows the fetched rows with unread ones marked', async () => {
    const { snapshot, window } = standardScreen;
    renderList(snapshot.list);
    const firstSubject = window.rows[0]!.subject;
    expect(await screen.findByText(firstSubject)).toBeInTheDocument();
    // Message rows only: the header of the unread column carries the same label.
    const rows = screen.getAllByRole('row').filter((row) => row.hasAttribute('aria-selected'));
    const dotted = rows.map((row) => within(row).queryByLabelText('Unread') !== null);
    expect(dotted).toContain(true);
    expect(dotted).toEqual(window.rows.slice(0, rows.length).map((row) => !row.seen));
  });

  it('marks every selected row', async () => {
    const { snapshot, window } = standardScreen.multi_select;
    renderList(snapshot.list, window.rows);
    await screen.findByText(window.rows[0]!.subject);
    const marked = screen.getAllByRole('row').filter((row) => row.getAttribute('aria-selected') === 'true');
    expect(marked.map((row) => row.getAttribute('aria-rowindex'))).toEqual(['1', '3', '4']);
  });

  it('asks to replace, toggle or extend the selection by the keys held at a click', async () => {
    const { onSelect } = renderList(standardScreen.snapshot.list);
    const { id, subject } = plainRow;
    const user = userEvent.setup();
    await user.click(await rowOf(subject));
    await user.keyboard('{Control>}');
    await user.click(await rowOf(subject));
    await user.keyboard('{/Control}{Shift>}');
    await user.click(await rowOf(subject));
    expect(onSelect.mock.calls).toEqual([
      [id, 'replace'],
      [id, 'toggle'],
      [id, 'range'],
    ]);
  });

  it('changes only that row from its star and dot, without selecting it', async () => {
    const { onSelect, onSetFlagged, onSetSeen } = renderList(standardScreen.snapshot.list);
    const row = plainRow;
    const element = within(await rowOf(row.subject));
    await userEvent.click(element.getByRole('button', { name: row.flagged ? 'Unstar' : 'Star' }));
    await userEvent.click(element.getByRole('button', { name: row.seen ? 'Mark as Unread' : 'Mark as Read' }));
    expect(onSetFlagged.mock.calls).toEqual([[row.id, !row.flagged]]);
    expect(onSetSeen.mock.calls).toEqual([[row.id, !row.seen]]);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('asks for the menu where a row is right-clicked, in place of the webview menu', async () => {
    const { onOpenMenu, onSelect } = renderList(standardScreen.snapshot.list);
    const { id, subject } = plainRow;

    const passedOn = fireEvent.contextMenu(await rowOf(subject), { clientX: 30, clientY: 40 });

    expect(passedOn).toBe(false);
    expect(onOpenMenu.mock.calls).toEqual([[id, { x: 30, y: 40 }]]);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('asks for the message in a window of its own where a row is double clicked', async () => {
    const { onOpenWindow } = renderList(standardScreen.snapshot.list);
    const { id, subject } = plainRow;

    fireEvent.doubleClick(await rowOf(subject));

    expect(onOpenWindow.mock.calls).toEqual([[id]]);
  });

  it('puts only the id of the dragged row into the drag', async () => {
    renderList(standardScreen.snapshot.list);
    const { id, subject } = plainRow;
    const dataTransfer = fakeDataTransfer();

    fireEvent.dragStart(await rowOf(subject), { dataTransfer });

    expect(dataTransfer.types).toEqual(['application/x-alcedo-message']);
    expect(dataTransfer.getData('application/x-alcedo-message')).toBe(String(id));
  });

  const header = (name: string) => screen.getByRole('columnheader', { name });

  it('heads the columns Rust sends, in their order, and marks the sorted one', () => {
    const { list } = standardScreen.snapshot;
    renderList({ ...list, sort: { column: 'from', ascending: true } });
    const names = screen.getAllByRole('columnheader').map((cell) => cell.getAttribute('aria-label'));
    // The Columns button ends the row.
    expect(names).toEqual([...list.columns.map((column) => column.label), 'Columns']);
    expect(header('From')).toHaveAttribute('aria-sort', 'ascending');
    expect(header('Date')).not.toHaveAttribute('aria-sort');
  });

  it('sorts by the header clicked, if its column sorts', async () => {
    const { onSort } = renderList(standardScreen.snapshot.list);
    await userEvent.click(header('From'));
    await userEvent.click(header('Starred'));
    expect(onSort.mock.calls).toEqual([['from']]);
  });

  it('asks for the column menu where the header is right-clicked', () => {
    const { onOpenColumnMenu, onOpenMenu } = renderList(standardScreen.snapshot.list);
    const passedOn = fireEvent.contextMenu(header('Subject'), { clientX: 50, clientY: 8 });
    expect(passedOn).toBe(false);
    expect(onOpenColumnMenu.mock.calls).toEqual([[{ x: 50, y: 8 }]]);
    expect(onOpenMenu).not.toHaveBeenCalled();
  });

  it('opens the same column menu from the Columns button', async () => {
    const { onOpenColumnMenu, onSort } = renderList(standardScreen.snapshot.list);
    await userEvent.click(screen.getByRole('button', { name: 'Columns' }));
    expect(onOpenColumnMenu).toHaveBeenCalledTimes(1);
    expect(onSort).not.toHaveBeenCalled();
  });

  it('scrolls the header and the rows sideways together', () => {
    renderList(standardScreen.snapshot.list);
    const rows = screen.getByTestId('list-scroll');
    const cells = header('From').parentElement!;

    rows.scrollLeft = 40;
    fireEvent.scroll(rows);
    expect(cells.scrollLeft).toBe(40);

    cells.scrollLeft = 12;
    fireEvent.scroll(cells);
    expect(rows.scrollLeft).toBe(12);
  });

  it('moves a header dropped on another one', () => {
    const { onMoveColumn } = renderList(standardScreen.snapshot.list);
    const drag = (from: string, to: string) => {
      const dataTransfer = fakeDataTransfer();
      fireEvent.dragStart(header(from), { dataTransfer });
      fireEvent.dragOver(header(to), { dataTransfer });
      fireEvent.drop(header(to), { dataTransfer });
    };
    drag('Date', 'From');
    drag('From', 'Subject');
    drag('From', 'Date');
    drag('From', 'From');
    expect(onMoveColumn.mock.calls).toEqual([
      ['date', 'from'],
      ['from', 'attachments'],
      ['from', null],
    ]);
  });

  it('sends a width once, when the handle is let go, and does not sort', async () => {
    const { onResizeColumn, onSort } = renderList(standardScreen.snapshot.list);
    const handle = within(header('From')).getByRole('separator');
    fireEvent.mouseDown(handle, { button: 0, clientX: 100 });
    fireEvent.mouseMove(window, { clientX: 150 });
    fireEvent.mouseMove(window, { clientX: 180 });
    expect(onResizeColumn).not.toHaveBeenCalled();
    fireEvent.mouseUp(window, { clientX: 180 });
    fireEvent.click(header('From'));
    // The drag adds what the pointer travelled to the width the header had.
    const start = header('From').getBoundingClientRect().width;
    expect(onResizeColumn.mock.calls).toEqual([['from', start + 80]]);
    expect(onSort).not.toHaveBeenCalled();
    // The keyboard sorts again straight away.
    within(header('From')).getByRole('button').focus();
    await userEvent.keyboard('{Enter}');
    expect(onSort.mock.calls).toEqual([['from']]);
  });

  it('fills each row cell for the columns on screen', async () => {
    const { list } = standardScreen.snapshot;
    const column = (id: string, label: string) => ({ ...list.columns[1]!, id, label, expand: false });
    renderList({ ...list, columns: [column('folder', 'Folder'), column('account-chip', 'Account chip'), column('deleted', 'Deleted')] });
    const row = standardScreen.window.rows[0]!;
    await waitFor(() => expect(screen.getAllByText(row.folder_label).length).toBeGreaterThan(0));
    expect(screen.getAllByLabelText(row.account_label).length).toBeGreaterThan(0);
    expect(screen.queryByText(row.subject)).not.toBeInTheDocument();
    expect(screen.getAllByText('—').length).toBeGreaterThan(0);
  });

  it('draws the account photo in the chip column', async () => {
    const { list } = standardScreen.snapshot;
    const row = standardScreen.window.rows[0]!;
    const withPhoto = { ...row, account_chip: { ...row.account_chip, photo_url: 'alcedo-mail://avatar/1' } };
    renderList({ ...list, columns: [{ ...list.columns[1]!, id: 'account-chip', label: 'Account chip' }], total: 1 }, [withPhoto]);
    const chip = await screen.findByLabelText(row.account_label);
    expect(chip.querySelector('img')).toHaveAttribute('src', 'alcedo-mail://avatar/1');
  });

  it('opens a conversation from its expander without selecting the row', async () => {
    const { snapshot, window } = standardScreen.conversations;
    const first = { ...window.rows.find((row) => row.expanded !== null)!, expanded: false };
    const { onToggleThread, onSelect } = renderList({ ...snapshot.list, total: 1 }, [first]);
    const row = await rowOf(first.subject);

    await userEvent.click(within(row).getByRole('button', { name: 'Expand thread' }));

    expect(onToggleThread).toHaveBeenCalledExactlyOnceWith(first.id);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('marks a reply as one and shows how many messages are unread', async () => {
    const { snapshot, window } = standardScreen.conversations;
    const first = window.rows.find((row) => row.expanded !== null)!;
    const reply = { ...first, id: 9001, subject: 'Re: reply', expanded: null, indent: 1, unread_label: null };
    const unread = { ...first, expanded: true, seen: false, unread_count: 2, unread_label: '2 unread' };
    renderList({ ...snapshot.list, total: 2 }, [unread, reply]);

    const open = await rowOf(unread.subject);
    expect(within(open).getByRole('button', { name: 'Collapse thread' })).toHaveAttribute('aria-expanded', 'true');
    expect(within(open).getByLabelText('2 unread')).toHaveTextContent('2');
    expect(await rowOf(reply.subject)).toHaveClass('thread-child');
  });
});
