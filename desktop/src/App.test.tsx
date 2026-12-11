import { act, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import type { PatchKind } from './bindings/PatchKind';
import { IpcContext } from './ipc/context';
import { fakeIpc } from './test/fakeIpc';
import { standardScreen } from './test/screenFixture';

const question = {
  id: 4,
  title: 'Delete permanently?',
  body: 'This cannot be undone.',
  accept_label: 'Delete Permanently',
  cancel_label: 'Cancel',
  date: null,
  detail: null,
  is_destructive: true,
};

async function renderApp() {
  const fake = fakeIpc();
  render(
    <IpcContext value={fake.ipc}>
      <App />
    </IpcContext>,
  );
  await screen.findByRole('grid');
  let seq = standardScreen.snapshot.seq;
  const emit = (kind: PatchKind) => act(() => fake.emit({ seq: ++seq, kind }));
  // The first draw sends the theme; only what follows is of interest.
  fake.ipc.intent.mockClear();
  return { ipc: fake.ipc, emit };
}

const pressDelete = () => fireEvent.keyDown(document.body, { key: 'Delete' });

describe('App', () => {
  it('runs the delete action from its key', async () => {
    const { ipc } = await renderApp();
    pressDelete();
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'win.mail-delete' }]]);
  });

  it('undoes from the toast and reports it closed', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Toasts', toasts: [{ id: 9, text: 'Moved to Trash.', undo: true, undo_label: 'Undo', timeout_ms: 8000 }] });
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }));
    await userEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'Undo' }], [{ type: 'DismissToast', id: 9 }]]);
  });

  it('asks with Cancel focused and lets no key delete meanwhile', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Confirm', confirm: question });
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    pressDelete();
    expect(ipc.intent).not.toHaveBeenCalled();
    await userEvent.keyboard('{Escape}');
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'AnswerConfirm', id: 4, accept: false, date: null }]]);
  });

  it('accepts only from the destructive button', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Confirm', confirm: question });
    await userEvent.keyboard('{Tab}');
    expect(screen.getByRole('button', { name: 'Delete Permanently' })).toHaveFocus();
    await userEvent.keyboard('{Enter}');
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'AnswerConfirm', id: 4, accept: true, date: null }]]);
    emit({ type: 'Confirm', confirm: null });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('shows the row menu, runs its items and lets no key act meanwhile', async () => {
    const { ipc, emit } = await renderApp();
    emit({
      type: 'Menu',
      menu: {
        sections: [
          [{ action: 'win.mail-reply', label: 'Reply', enabled: false, checked: null }],
          [
            { action: 'win.mail-archive', label: 'Archive', enabled: true, checked: null },
            { action: 'win.mail-delete', label: 'Delete', enabled: true, checked: null },
          ],
        ],
      },
    });
    expect(screen.getByRole('menuitem', { name: 'Reply' })).toBeDisabled();
    pressDelete();
    expect(ipc.intent).not.toHaveBeenCalled();
    await userEvent.keyboard('{ArrowDown}{ArrowDown}');
    expect(screen.getByRole('menuitem', { name: 'Delete' })).toHaveFocus();
    await userEvent.keyboard('{Enter}{Escape}');
    expect(ipc.intent.mock.calls).toEqual([
      [{ type: 'RunAction', id: 'win.mail-delete' }],
      [{ type: 'CloseMenu' }],
    ]);
  });

  it('lets typing a folder name act on no mail', async () => {
    const { ipc, emit } = await renderApp();
    emit({
      type: 'FolderEditor',
      editor: {
        id: 6,
        title: 'New Folder',
        accept_label: 'Create',
        cancel_label: 'Cancel',
        name_label: 'Name',
        name: '',
        location_label: 'Location',
        rows: [],
        location: null,
        details: [],
        error: null,
      },
    });
    // "v" moves and "e" archives when the list has the keys.
    await userEvent.keyboard('ve');
    pressDelete();
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveValue('ve');
    expect(ipc.intent).not.toHaveBeenCalled();
  });
});
