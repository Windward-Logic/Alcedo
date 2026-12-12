import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ComposerDto } from '../bindings/ComposerDto';
import type { Intent } from '../bindings/Intent';
import type { RecipientDto } from '../bindings/RecipientDto';
import type { RecipientSuggestionDto } from '../bindings/RecipientSuggestionDto';
import { IpcContext } from '../ipc/context';
import { fakeDataTransfer } from '../test/fakeDataTransfer';
import { fakeIpc } from '../test/fakeIpc';
import { BODY_PAUSE_MS, Composer } from './Composer';

const draft: ComposerDto = {
  id: 1,
  is_shown: true,
  focus_request: 1,
  revision: 0,
  pending_revision: 0,
  accounts: [{ id: 'a', label: 'Alice (alice@example.com)' }],
  account: 'a',
  from: 'alice@example.com',
  from_choices: ['alice@example.com', 'team@example.com'],
  to: { chips: [], pending: '' },
  cc: { chips: [], pending: '' },
  bcc: { chips: [], pending: '' },
  subject: '',
  body: '',
  format: 'plain',
};

const chip = (text: string, over: Partial<RecipientDto> = {}): RecipientDto => ({
  text,
  label: text,
  tooltip: null,
  is_valid: true,
  ...over,
});

function renderComposer(composer: ComposerDto = draft, fake = fakeIpc()) {
  const sent: Intent[] = [];
  const submit = vi.fn(async (intent: Intent) => {
    sent.push(intent);
  });
  const show = (next: ComposerDto) => (
    <IpcContext.Provider value={fake.ipc}>
      <Composer composer={next} fontPx={14} submit={submit} />
    </IpcContext.Provider>
  );
  const view = render(show(composer));
  const update = (next: ComposerDto) => view.rerender(show(next));
  return { sent, update, fake };
}

/** Let the pause end and the queued intents go out. */
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));
const toBox = () => screen.getByRole('combobox', { name: 'To' });
const bodyField = () => screen.getByRole('textbox', { name: 'Message body' });
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

describe('Composer', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('starts with the keyboard in To', () => {
    renderComposer();
    expect(toBox()).toHaveFocus();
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

  it('takes From again when Rust rewrites it, and keeps the rest as typed', () => {
    const { update } = renderComposer();
    type(screen.getByRole('textbox', { name: 'Subject' }), 'Lunch');
    type(toBox(), 'pa');
    update({ ...draft, revision: 1, from: 'bob@example.com' });
    expect(screen.getByRole('textbox', { name: 'From' })).toHaveValue('bob@example.com');
    expect(toBox()).toHaveValue('pa');
    expect(screen.getByRole('textbox', { name: 'Subject' })).toHaveValue('Lunch');
  });

  it('takes what is typed in the recipient fields again when Rust rewrites it', () => {
    const { update } = renderComposer();
    type(toBox(), 'pa');
    update({ ...draft, pending_revision: 1, to: { chips: [], pending: 'Ada <ada@x.org>' } });
    expect(toBox()).toHaveValue('Ada <ada@x.org>');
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

  describe('recipients', () => {
    const withTo = (chips: RecipientDto[], pending = ''): ComposerDto => ({ ...draft, to: { chips, pending } });
    const kinds = (sent: Intent[]) => sent.map((intent) => intent.type);

    it('shows the chips Rust holds, and marks one that is not an address', () => {
      renderComposer(withTo([chip('ada@x.org'), chip('oops', { is_valid: false })]));
      expect(screen.getByRole('button', { name: 'ada@x.org, recipient' })).toBeInTheDocument();
      const bad = screen.getByRole('button', { name: 'oops, not a valid address' });
      expect(bad.closest('.recipient-chip')).toHaveClass('is-invalid');
    });

    it.each([
      ['a comma', { key: ',' }],
      ['a semicolon', { key: ';' }],
      ['Enter', { key: 'Enter' }],
    ])('makes the typed text a chip on %s', async (_name, key) => {
      const { sent } = renderComposer();
      type(toBox(), 'pat@example.com');
      fireEvent.keyDown(toBox(), key);
      await settle();
      expect(sent).toEqual([
        { type: 'ComposerEdit', id: 1, change: { field: 'to', value: 'pat@example.com' } },
        { type: 'RecipientCommit', id: 1, field: 'to' },
      ]);
      expect(toBox()).toHaveValue('');
    });

    it('lets a comma into a quoted name', async () => {
      const { sent } = renderComposer();
      type(toBox(), '"Doe');
      expect(fireEvent.keyDown(toBox(), { key: ',' })).toBe(true);
      await settle();
      expect(kinds(sent)).toEqual(['ComposerEdit']);
    });

    it('makes the typed text a chip when the keyboard leaves, and does nothing for an empty box', async () => {
      const { sent } = renderComposer();
      fireEvent.blur(toBox());
      await settle();
      expect(sent).toEqual([]);
      type(toBox(), 'pat@example.com');
      fireEvent.blur(toBox());
      await settle();
      expect(kinds(sent)).toEqual(['ComposerEdit', 'RecipientCommit']);
    });

    it('sends a pasted list whole, with the text already in the box', async () => {
      const { sent } = renderComposer();
      type(toBox(), 'x@y.org, ');
      fireEvent.paste(toBox(), { clipboardData: fakeDataTransfer({ text: 'a@x, "B" <b@y>; c@z' }) });
      await settle();
      expect(sent.at(-1)).toEqual({ type: 'RecipientAdd', id: 1, field: 'to', text: 'x@y.org, a@x, "B" <b@y>; c@z' });
      expect(toBox()).toHaveValue('');
    });

    it('leaves a single pasted address to the box', async () => {
      const { sent } = renderComposer();
      expect(fireEvent.paste(toBox(), { clipboardData: fakeDataTransfer({ text: 'a@x.org' }) })).toBe(true);
      await settle();
      expect(sent).toEqual([]);
    });

    it('removes a chip from its button, and the last one on Backspace in an empty box', async () => {
      const { sent } = renderComposer(withTo([chip('a@x.org'), chip('b@x.org')]));
      fireEvent.click(screen.getByRole('button', { name: 'Remove a@x.org' }));
      fireEvent.keyDown(toBox(), { key: 'Backspace' });
      await settle();
      expect(sent).toEqual([
        { type: 'RecipientRemove', id: 1, field: 'to', text: 'a@x.org' },
        { type: 'RecipientRemove', id: 1, field: 'to', text: 'b@x.org' },
      ]);
      expect(toBox()).toHaveFocus();
    });

    it('keeps Backspace for the text while there is some', async () => {
      const { sent } = renderComposer(withTo([chip('a@x.org')], 'ab'));
      fireEvent.keyDown(toBox(), { key: 'Backspace' });
      await settle();
      expect(sent).toEqual([]);
    });

    it('takes a chip back for editing on Enter or a double click', async () => {
      const { sent } = renderComposer(withTo([chip('a@x.org'), chip('b@x.org')]));
      fireEvent.keyDown(screen.getByRole('button', { name: 'a@x.org, recipient' }), { key: 'Enter' });
      fireEvent.doubleClick(screen.getByRole('button', { name: 'b@x.org, recipient' }));
      await settle();
      expect(sent).toEqual([
        { type: 'RecipientEdit', id: 1, field: 'to', text: 'a@x.org' },
        { type: 'RecipientEdit', id: 1, field: 'to', text: 'b@x.org' },
      ]);
    });

    it('moves along the chips with the arrows and removes one with Delete', async () => {
      const { sent } = renderComposer(withTo([chip('a@x.org'), chip('b@x.org')]));
      const first = screen.getByRole('button', { name: 'a@x.org, recipient' });
      const second = screen.getByRole('button', { name: 'b@x.org, recipient' });
      first.focus();
      fireEvent.keyDown(first, { key: 'ArrowRight' });
      expect(second).toHaveFocus();
      fireEvent.keyDown(second, { key: 'ArrowRight' });
      expect(toBox()).toHaveFocus();
      second.focus();
      fireEvent.keyDown(second, { key: 'ArrowLeft' });
      expect(first).toHaveFocus();
      fireEvent.keyDown(first, { key: 'Delete' });
      await settle();
      expect(sent).toEqual([{ type: 'RecipientRemove', id: 1, field: 'to', text: 'a@x.org' }]);
    });

    describe('the picker', () => {
      it('adds what is ticked as the same intents a suggestion uses', async () => {
        const fake = fakeIpc();
        fake.ipc.recipientPicker.mockResolvedValue({
          items: [
            { title: 'Sam Rivera', subtitle: 'sam@x.org', kind: { type: 'person', text: 'Sam Rivera <sam@x.org>' } },
            { title: 'Family', subtitle: '2 members', kind: { type: 'group', group: 3 } },
          ],
          total: 2,
        });
        const { sent } = renderComposer(draft, fake);
        fireEvent.click(screen.getAllByRole('button', { name: 'Choose recipients' })[0]!);
        await settle();
        const picker = screen.getByRole('dialog', { name: 'Add to To' });
        fireEvent.click(within(picker).getByRole('option', { name: /Sam Rivera/ }));
        fireEvent.click(within(picker).getByRole('option', { name: /Family/ }));
        fireEvent.click(within(picker).getByRole('button', { name: 'Add (2)' }));
        await settle();
        expect(screen.queryByRole('dialog')).toBeNull();
        expect(sent.filter((intent) => intent.type !== 'ComposerEdit')).toEqual([
          { type: 'RecipientAdd', id: 1, field: 'to', text: 'Sam Rivera <sam@x.org>' },
          { type: 'RecipientAddGroup', id: 1, field: 'to', group: 3 },
        ]);
      });

      it('leaves the draft alone when cancelled, and Escape does not discard it', async () => {
        const { sent } = renderComposer();
        fireEvent.click(screen.getAllByRole('button', { name: 'Choose recipients' })[0]!);
        await settle();
        fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
        await settle();
        expect(screen.queryByRole('dialog')).toBeNull();
        expect(sent.filter((intent) => intent.type !== 'ComposerEdit')).toEqual([]);
      });
    });

    describe('suggestions', () => {
      const person = (text: string, shown: string): RecipientSuggestionDto => ({
        label: [{ text: shown, matched: false }],
        subtitle: null,
        kind: { type: 'person', text },
      });
      const offered = [
        person('Sam Rivera <sam@x.org>', 'Sam Rivera <sam@x.org>'),
        {
          label: [{ text: 'Family', matched: false }],
          subtitle: '2 members',
          kind: { type: 'group', group: 3 },
        } satisfies RecipientSuggestionDto,
      ];
      const typeAndWait = async (value: string) => {
        type(toBox(), value);
        await settle();
        await settle();
      };
      const render2 = () => {
        const fake = fakeIpc();
        fake.ipc.recipientSuggestions.mockImplementation(async (text) => (text === 'sa' ? offered : []));
        return { ...renderComposer(draft, fake), fake };
      };

      it('asks Rust for what is typed and lists the answer', async () => {
        const { fake } = render2();
        toBox().focus();
        await typeAndWait('sa');
        expect(fake.ipc.recipientSuggestions).toHaveBeenLastCalledWith('sa');
        expect(within(screen.getByRole('listbox')).getAllByRole('option').map((option) => option.textContent)).toEqual([
          'Sam Rivera <sam@x.org>',
          'Family2 members',
        ]);
      });

      it('adds a person by a click, and a group by its own intent', async () => {
        const { sent } = render2();
        toBox().focus();
        await typeAndWait('sa');
        fireEvent.click(within(screen.getByRole('listbox')).getByRole('option', { name: /Sam Rivera/ }));
        await typeAndWait('sa');
        fireEvent.click(within(screen.getByRole('listbox')).getByRole('option', { name: /Family/ }));
        await settle();
        expect(sent.filter((intent) => intent.type !== 'ComposerEdit')).toEqual([
          { type: 'RecipientAdd', id: 1, field: 'to', text: 'Sam Rivera <sam@x.org>' },
          { type: 'RecipientAddGroup', id: 1, field: 'to', group: 3 },
        ]);
        expect(toBox()).toHaveValue('');
      });

      it('takes the marked one with the arrows and Enter; Enter alone commits the text', async () => {
        const { sent } = render2();
        toBox().focus();
        await typeAndWait('sa');
        fireEvent.keyDown(toBox(), { key: 'ArrowDown' });
        fireEvent.keyDown(toBox(), { key: 'ArrowDown' });
        fireEvent.keyDown(toBox(), { key: 'Enter' });
        await settle();
        expect(sent.at(-1)).toEqual({ type: 'RecipientAddGroup', id: 1, field: 'to', group: 3 });

        await typeAndWait('sa');
        fireEvent.keyDown(toBox(), { key: 'Enter' });
        await settle();
        expect(sent.at(-1)).toEqual({ type: 'RecipientCommit', id: 1, field: 'to' });
      });

      it('takes the marked one on Tab and lets Tab go on', async () => {
        const { sent } = render2();
        toBox().focus();
        await typeAndWait('sa');
        fireEvent.keyDown(toBox(), { key: 'ArrowDown' });
        expect(fireEvent.keyDown(toBox(), { key: 'Tab' })).toBe(true);
        await settle();
        expect(sent.at(-1)).toEqual({ type: 'RecipientAdd', id: 1, field: 'to', text: 'Sam Rivera <sam@x.org>' });
      });

      it('closes the list on Escape before Escape discards', async () => {
        const { sent } = render2();
        toBox().focus();
        await typeAndWait('sa');
        fireEvent.keyDown(toBox(), { key: 'Escape' });
        expect(screen.queryByRole('listbox')).toBeNull();
        await settle();
        expect(sent.map((intent) => intent.type)).toEqual(['ComposerEdit']);
        fireEvent.keyDown(toBox(), { key: 'Escape' });
        await settle();
        expect(sent.at(-1)).toEqual({ type: 'Discard', id: 1 });
      });

      it('offers nothing while the keyboard is elsewhere', async () => {
        const { fake } = render2();
        toBox().blur();
        await typeAndWait('sa');
        expect(fake.ipc.recipientSuggestions).not.toHaveBeenCalled();
        expect(screen.queryByRole('listbox')).toBeNull();
      });
    });
  });
});
