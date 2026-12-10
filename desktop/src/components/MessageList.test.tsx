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
  const actions = { onSelect: vi.fn(), onSetSeen: vi.fn(), onSetFlagged: vi.fn(), onOpenMenu: vi.fn() };
  render(
    <IpcContext.Provider value={fake.ipc}>
      <MessageList list={list} showPreview density="comfortable" {...actions} />
    </IpcContext.Provider>,
  );
  return { ...fake, ...actions };
}

const rowOf = async (subject: string) => (await screen.findByText(subject)).closest<HTMLElement>('.row')!;

describe('MessageList', () => {
  it('asks Rust only for the rows on screen plus a margin, even for a huge list', async () => {
    const nothing = { count: 0, focus: null, placeholder: null };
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
    const unread = window.rows.slice(0, 10).filter((row) => !row.seen).length;
    expect(screen.getAllByLabelText('Unread').length).toBeGreaterThanOrEqual(Math.min(unread, 1));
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
    const { id, subject } = standardScreen.window.rows[1]!;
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
    const row = standardScreen.window.rows[1]!;
    const element = within(await rowOf(row.subject));
    await userEvent.click(element.getByRole('button', { name: row.flagged ? 'Unstar' : 'Star' }));
    await userEvent.click(element.getByRole('button', { name: row.seen ? 'Mark as Unread' : 'Mark as Read' }));
    expect(onSetFlagged.mock.calls).toEqual([[row.id, !row.flagged]]);
    expect(onSetSeen.mock.calls).toEqual([[row.id, !row.seen]]);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('asks for the menu where a row is right-clicked, in place of the webview menu', async () => {
    const { onOpenMenu, onSelect } = renderList(standardScreen.snapshot.list);
    const { id, subject } = standardScreen.window.rows[1]!;

    const passedOn = fireEvent.contextMenu(await rowOf(subject), { clientX: 30, clientY: 40 });

    expect(passedOn).toBe(false);
    expect(onOpenMenu.mock.calls).toEqual([[id, { x: 30, y: 40 }]]);
    expect(onSelect).not.toHaveBeenCalled();
  });

  it('puts only the id of the dragged row into the drag', async () => {
    renderList(standardScreen.snapshot.list);
    const { id, subject } = standardScreen.window.rows[1]!;
    const dataTransfer = fakeDataTransfer();

    fireEvent.dragStart(await rowOf(subject), { dataTransfer });

    expect(dataTransfer.types).toEqual(['application/x-alcedo-message']);
    expect(dataTransfer.getData('application/x-alcedo-message')).toBe(String(id));
  });
});
