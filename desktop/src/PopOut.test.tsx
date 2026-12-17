import { act, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import type { ComposerDto } from './bindings/ComposerDto';
import type { PatchKind } from './bindings/PatchKind';
import type { ComposerToolProps } from './extension';
import { extensionRegistry } from './extension/registry';
import { IpcContext } from './ipc/context';
import { PopOutApp } from './PopOut';
import { draftComposer } from './test/composerFixture';
import { fakeIpc } from './test/fakeIpc';
import { standardScreen } from './test/screenFixture';

const mine: ComposerDto = { ...draftComposer, id: 5, subject: 'Lunch' };
const other: ComposerDto = { ...draftComposer, id: 6, subject: 'Budget' };

const question = {
  id: 8,
  title: 'Discard draft?',
  body: 'b',
  accept_label: 'Discard',
  cancel_label: 'Keep Editing',
  other_label: null,
  date: null,
  detail: null,
  is_destructive: true,
};

async function renderPopOut() {
  const fake = fakeIpc({ ...standardScreen.snapshot, windows: [other, mine] });
  render(
    <IpcContext value={fake.ipc}>
      <PopOutApp composer={mine.id} />
    </IpcContext>,
  );
  await screen.findByRole('textbox', { name: 'Subject' });
  // The composer mounted when the snapshot arrived, outside act: let its
  // mount effects run now, or the first one can run at the test's first
  // keystroke and drop the body typed (seen with a cold cache after npm ci).
  await act(async () => {});
  let seq = standardScreen.snapshot.seq;
  const emit = (kind: PatchKind) => act(() => fake.emit({ seq: ++seq, kind }));
  fake.ipc.intent.mockClear();
  return { ipc: fake.ipc, emit };
}

describe('a message in a window of its own', () => {
  it('the_composer_tools_slot_mounts_in_a_popped_out_composer', async () => {
    const mounted: number[] = [];
    function Panel({ host, composerId }: ComposerToolProps) {
      mounted.push(composerId);
      return (
        <button type="button" onClick={() => host.runComposerTool(composerId, 'tool', { step: 2 })}>
          Panel step
        </button>
      );
    }
    extensionRegistry.install([{ name: 'echo', composerTools: Panel }], () => {
      throw new Error('a composer tool goes through its composer, after the body');
    });
    try {
      const { ipc } = await renderPopOut();
      expect(mounted).toContain(mine.id);
      expect(mounted).not.toContain(other.id);
      await userEvent.type(screen.getByRole('textbox', { name: 'Message body' }), 'Hi');
      await userEvent.click(screen.getByRole('button', { name: 'Panel step' }));
      await act(async () => {});
      expect(ipc.intent.mock.calls.slice(-2)).toEqual([
        [{ type: 'ComposerBody', id: mine.id, body: 'Hi', format: 'plain' }],
        [{ type: 'RunComposerTool', id: mine.id, tool: 'ext:echo:tool', payload: { step: 2 } }],
      ]);
    } finally {
      extensionRegistry.install([], () => {});
    }
  });

  it('shows its own message and none of the main window', async () => {
    await renderPopOut();
    expect(screen.getByRole('textbox', { name: 'Subject' })).toHaveValue('Lunch');
    expect(screen.queryByRole('grid')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Open in New Window' })).toBeNull();
  });

  it('shows only the toasts about its message', async () => {
    const { emit } = await renderPopOut();
    const toast = { undo: false, undo_label: '', action_label: null, timeout_ms: null, message_window: null };
    emit({
      type: 'Toasts',
      toasts: [
        { ...toast, id: 1, text: 'Add at least one recipient', window: mine.id, message_window: null },
        { ...toast, id: 2, text: 'Moved to Trash.', window: null, message_window: null },
        { ...toast, id: 3, text: 'Something else', window: other.id, message_window: null },
      ],
    });
    expect(screen.getByText('Add at least one recipient')).toBeInTheDocument();
    expect(screen.queryByText('Moved to Trash.')).toBeNull();
    expect(screen.queryByText('Something else')).toBeNull();
  });

  it('asks its own question and answers it', async () => {
    const { ipc, emit } = await renderPopOut();
    emit({ type: 'ComposerWindow', id: mine.id, composer: { ...mine, confirm: question } });
    await userEvent.click(screen.getByRole('button', { name: 'Discard' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'AnswerConfirm', id: 8, accept: true, date: null, other: false }]]);
  });

  it('is empty once its message is gone, while Rust closes it', async () => {
    const { emit } = await renderPopOut();
    emit({ type: 'ComposerWindow', id: mine.id, composer: null });
    expect(screen.queryByRole('textbox', { name: 'Subject' })).toBeNull();
  });
});

describe('typing just before an act in a window of its own', () => {
  const typeBody = (text: string) =>
    fireEvent.change(screen.getByRole('textbox', { name: 'Message body' }), { target: { value: text } });
  const body = (text: string) => ({ type: 'ComposerBody', id: mine.id, body: text, format: 'plain' });

  it('sends the body typed a moment ago before Send', async () => {
    const { ipc } = await renderPopOut();
    typeBody('Last words');
    fireEvent.click(screen.getByRole('button', { name: /^Send/ }));
    await act(async () => {});
    expect(ipc.intent.mock.calls).toEqual([[body('Last words')], [{ type: 'Send', id: mine.id }]]);
  });

  it('sends the body typed a moment ago before Discard', async () => {
    const { ipc } = await renderPopOut();
    typeBody('Last words');
    fireEvent.click(screen.getByRole('button', { name: 'Discard Draft' }));
    await act(async () => {});
    expect(ipc.intent.mock.calls).toEqual([[body('Last words')], [{ type: 'Discard', id: mine.id }]]);
  });

  it('sends the body typed a moment ago before the window closes', async () => {
    const { ipc, emit } = await renderPopOut();
    typeBody('Last words');
    emit({ type: 'ComposerWindow', id: mine.id, composer: { ...mine, close_request: mine.close_request + 1 } });
    await act(async () => {});
    expect(ipc.intent.mock.calls).toEqual([[body('Last words')], [{ type: 'Discard', id: mine.id }]]);
  });

  it('sends the body typed a moment ago before the answer to a question', async () => {
    // An answer may rewrite the body (another format), so Rust needs the text first.
    const { ipc, emit } = await renderPopOut();
    emit({ type: 'ComposerWindow', id: mine.id, composer: { ...mine, confirm: question } });
    typeBody('Last words');
    fireEvent.click(screen.getByRole('button', { name: 'Discard' }));
    await act(async () => {});
    expect(ipc.intent.mock.calls).toEqual([
      [body('Last words')],
      [{ type: 'AnswerConfirm', id: 8, accept: true, date: null, other: false }],
    ]);
  });

  it('sends the body typed a moment ago before an Undo from a toast', async () => {
    const { ipc, emit } = await renderPopOut();
    const toast = { undo: true, undo_label: 'Undo', action_label: null, timeout_ms: null, message_window: null };
    emit({ type: 'Toasts', toasts: [{ ...toast, id: 4, text: 'Sending…', window: mine.id, message_window: null }] });
    typeBody('Last words');
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    await act(async () => {});
    expect(ipc.intent.mock.calls).toEqual([[body('Last words')], [{ type: 'UndoToast', id: 4 }]]);
  });
});
