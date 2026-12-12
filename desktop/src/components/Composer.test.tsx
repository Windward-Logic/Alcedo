import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ComposerDto } from '../bindings/ComposerDto';
import type { Intent } from '../bindings/Intent';
import { BODY_PAUSE_MS, Composer } from './Composer';

const draft: ComposerDto = {
  id: 1,
  is_shown: true,
  focus_request: 1,
  revision: 0,
  accounts: [{ id: 'a', label: 'Alice (alice@example.com)' }],
  account: 'a',
  from: 'alice@example.com',
  from_choices: ['alice@example.com', 'team@example.com'],
  to: '',
  cc: '',
  bcc: '',
  subject: '',
  body: '',
  format: 'plain',
};

function renderComposer(composer: ComposerDto = draft) {
  const sent: Intent[] = [];
  const submit = vi.fn(async (intent: Intent) => {
    sent.push(intent);
  });
  const view = render(<Composer composer={composer} fontPx={14} submit={submit} />);
  const update = (next: ComposerDto) => view.rerender(<Composer composer={next} fontPx={14} submit={submit} />);
  return { sent, update };
}

/** Let the pause end and the queued intents go out. */
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));
const bodyField = () => screen.getByRole('textbox', { name: 'Message body' });
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

describe('Composer', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('starts with the keyboard in To', () => {
    renderComposer();
    expect(screen.getByRole('textbox', { name: 'To' })).toHaveFocus();
  });

  it('sends each header change at once', async () => {
    const { sent } = renderComposer();
    type(screen.getByRole('textbox', { name: 'Subject' }), 'Lunch');
    await settle();
    expect(sent).toEqual([{ type: 'ComposerEdit', id: 1, change: { field: 'subject', value: 'Lunch' } }]);
  });

  it('sends the body only when typing pauses', async () => {
    const { sent } = renderComposer();
    type(bodyField(), 'Hel');
    await settle(BODY_PAUSE_MS - 1);
    type(bodyField(), 'Hello');
    await settle(BODY_PAUSE_MS - 1);
    expect(sent).toEqual([]);
    await settle(1);
    expect(sent).toEqual([{ type: 'ComposerBody', id: 1, body: 'Hello', format: 'plain' }]);
  });

  it('sends the unsent body before it asks to discard', async () => {
    const { sent } = renderComposer();
    type(bodyField(), 'Hello');
    fireEvent.click(screen.getByRole('button', { name: 'Discard Draft' }));
    await settle();
    expect(sent.map((intent) => intent.type)).toEqual(['ComposerBody', 'Discard']);
  });

  it('sends the unsent body when a mail covers it', async () => {
    const { sent, update } = renderComposer();
    type(bodyField(), 'Hello');
    update({ ...draft, is_shown: false });
    await settle();
    expect(sent.map((intent) => intent.type)).toEqual(['ComposerBody']);
  });

  it('takes From and To again when Rust rewrites them, and keeps the rest as typed', () => {
    const { update } = renderComposer();
    type(screen.getByRole('textbox', { name: 'Subject' }), 'Lunch');
    update({ ...draft, revision: 1, from: 'bob@example.com', to: 'pat@example.com' });
    expect(screen.getByRole('textbox', { name: 'From' })).toHaveValue('bob@example.com');
    expect(screen.getByRole('textbox', { name: 'To' })).toHaveValue('pat@example.com');
    expect(screen.getByRole('textbox', { name: 'Subject' })).toHaveValue('Lunch');
  });

  it('closes the From list on Escape before Escape discards', async () => {
    const { sent } = renderComposer();
    fireEvent.click(screen.getByRole('button', { name: 'Choose a From address' }));
    fireEvent.keyDown(screen.getByRole('button', { name: 'team@example.com' }), { key: 'Escape' });
    expect(screen.queryByRole('listbox')).toBeNull();
    await settle();
    expect(sent).toEqual([]);
    fireEvent.keyDown(bodyField(), { key: 'Escape' });
    await settle();
    expect(sent).toEqual([{ type: 'Discard', id: 1 }]);
  });
});
