import { act, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import type { ConfirmDto } from './bindings/ConfirmDto';
import type { MessageWindowDto } from './bindings/MessageWindowDto';
import type { PatchKind } from './bindings/PatchKind';
import type { ToastDto } from './bindings/ToastDto';
import { IpcContext } from './ipc/context';
import { MessageWindowApp } from './MessageWindowApp';
import { fakeIpc } from './test/fakeIpc';
import { standardScreen } from './test/screenFixture';

const reader = standardScreen.snapshot.reader;
if (!reader) throw new Error('the standard screen has an open message');

const toolbar: MessageWindowDto['toolbar'] = [
  { action: { kind: 'compose' }, label: 'Compose', icon: 'newMessage', enabled: true },
  { action: { kind: 'reply', mode: 'sender' }, label: 'Reply', icon: 'reply', enabled: true },
  { action: { kind: 'forward' }, label: 'Forward', icon: 'forward', enabled: false },
];
const mine: MessageWindowDto = { id: reader.id, reader, source_viewer: null, confirm: null, toolbar };
const other: MessageWindowDto = { ...mine, id: reader.id + 1, toolbar: [] };

const toast = (id: number, text: string, messageWindow: number | null): ToastDto => ({
  id,
  text,
  undo: false,
  undo_label: '',
  action_label: null,
  timeout_ms: null,
  window: null,
  message_window: messageWindow,
});

const question: ConfirmDto = {
  id: 9,
  title: 'Unsubscribe from Northwind Deals?',
  body: 'b',
  accept_label: 'Unsubscribe',
  cancel_label: 'Cancel',
  other_label: null,
  date: null,
  detail: null,
  is_destructive: false,
};

async function renderWindow(windows: MessageWindowDto[] = [other, mine]) {
  const fake = fakeIpc({ ...standardScreen.snapshot, message_windows: windows });
  render(
    <IpcContext value={fake.ipc}>
      <MessageWindowApp message={mine.id} />
    </IpcContext>,
  );
  await screen.findByRole('toolbar', { name: 'Message' });
  let seq = standardScreen.snapshot.seq;
  const emit = (kind: PatchKind) => act(() => fake.emit({ seq: ++seq, kind }));
  fake.ipc.intent.mockClear();
  return { ipc: fake.ipc, emit };
}

describe('a mail in a window of its own', () => {
  it('shows its own toolbar and sends each button with its own message', async () => {
    const { ipc } = await renderWindow();
    expect(screen.getAllByRole('button').map((b) => b.textContent).slice(0, 3)).toEqual(['Compose', 'Reply', 'Forward']);
    expect(screen.getByRole('button', { name: 'Forward' })).toBeDisabled();

    await userEvent.click(screen.getByRole('button', { name: 'Reply' }));

    expect(ipc.intent).toHaveBeenCalledWith({
      type: 'Message',
      id: mine.id,
      action: { kind: 'reply', mode: 'sender' },
    });
  });

  it('shows only the toasts about its own message', async () => {
    const { emit } = await renderWindow();
    await emit({
      type: 'Toasts',
      toasts: [toast(1, 'In the main window', null), toast(2, 'Code copied', mine.id), toast(3, 'In another', other.id)],
    });
    expect(screen.getByText('Code copied')).toBeInTheDocument();
    expect(screen.queryByText('In the main window')).toBeNull();
    expect(screen.queryByText('In another')).toBeNull();
  });

  it('asks its own question and sends the answer', async () => {
    const { ipc, emit } = await renderWindow();
    await emit({ type: 'MessageWindow', id: mine.id, window: { ...mine, confirm: question } });

    await userEvent.click(await screen.findByRole('button', { name: 'Unsubscribe' }));

    expect(ipc.intent).toHaveBeenCalledWith({ type: 'AnswerConfirm', id: 9, accept: true, date: null, other: false });
  });

  it('shows nothing once its message has left', async () => {
    const { emit } = await renderWindow();
    await emit({ type: 'MessageWindow', id: mine.id, window: null });
    expect(screen.queryByRole('toolbar')).toBeNull();
  });
});
