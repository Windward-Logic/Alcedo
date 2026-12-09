import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { ListMeta } from '../bindings/ListMeta';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { standardScreen } from '../test/screenFixture';
import { MessageList, rowHeight } from './MessageList';

function renderList(list: ListMeta, onStep = vi.fn()) {
  const fake = fakeIpc();
  render(
    <IpcContext.Provider value={fake.ipc}>
      <MessageList list={list} showPreview density="comfortable" onOpen={vi.fn()} onStep={onStep} />
    </IpcContext.Provider>,
  );
  return { ...fake, onStep };
}

describe('MessageList', () => {
  it('asks Rust only for the rows on screen plus a margin, even for a huge list', async () => {
    const list: ListMeta = { ...standardScreen.snapshot.list, total: 50_000, selection: null };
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

  it('moves the selection with the arrow keys', async () => {
    const { onStep } = renderList(standardScreen.snapshot.list);
    await userEvent.click(screen.getByTestId('list-scroll'));
    await userEvent.keyboard('{ArrowDown}{ArrowUp}');
    expect(onStep.mock.calls).toEqual([[1], [-1]]);
  });
});
