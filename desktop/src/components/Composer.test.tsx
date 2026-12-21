import { act, fireEvent, render, renderHook, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ComposerDto } from '../bindings/ComposerDto';
import type { Intent } from '../bindings/Intent';
import type { RecipientDto } from '../bindings/RecipientDto';
import type { RecipientSuggestionDto } from '../bindings/RecipientSuggestionDto';
import { IpcContext } from '../ipc/context';
import { draftComposer } from '../test/composerFixture';
import { fakeDataTransfer } from '../test/fakeDataTransfer';
import { fakeIpc } from '../test/fakeIpc';
import { useRefuseStrayDrops } from '../state/dragMessages';
import { useShortcuts } from '../state/shortcuts';
import { BODY_PAUSE_MS, Composer } from './Composer';
import { MAIL_FRAME_SANDBOX } from './Reader';

const draft: ComposerDto = { ...draftComposer, from_choices: ['alice@example.com', 'team@example.com'] };

const chip = (text: string, over: Partial<RecipientDto> = {}): RecipientDto => ({
  text,
  label: text,
  tooltip: null,
  is_valid: true,
  ...over,
});

function renderComposer(composer: ComposerDto = draft, fake = fakeIpc(), place: 'inline' | 'window' = 'inline') {
  const sent: Intent[] = [];
  const submit = vi.fn(async (intent: Intent) => {
    sent.push(intent);
  });
  const show = (next: ComposerDto) => (
    <IpcContext.Provider value={fake.ipc}>
      <Composer composer={next} place={place} fontPx={14} submit={submit} />
    </IpcContext.Provider>
  );
  const view = render(show(composer));
  const update = (next: ComposerDto) => view.rerender(show(next));
  return { sent, update, fake, unmount: view.unmount };
}

/** Let the pause end and the queued intents go out. */
const settle = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));
const toBox = () => screen.getByRole('combobox', { name: 'To' });
const bodyField = () => screen.getByRole('textbox', { name: 'Message body' });
const type = (field: HTMLElement, value: string) => fireEvent.change(field, { target: { value } });

describe('Composer', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('shows the notice Rust gives while read receipts or tracking are on, and none otherwise', () => {
    const { update } = renderComposer();
    expect(screen.queryByText(/notified|tracking image/)).toBeNull();
    update({ ...draft, disclosure: 'Recipients may be notified when this is read.' });
    expect(screen.getByRole('status')).toHaveTextContent('Recipients may be notified when this is read.');
    update({ ...draft, disclosure: null });
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('shows where the message is saved under the title, and nothing while it is not', () => {
    const { update } = renderComposer();
    expect(screen.queryByRole('status')).toBeNull();
    update({ ...draft, status: 'Saved locally' });
    expect(screen.getByRole('status')).toHaveTextContent('Saved locally');
  });

  it('starts with the keyboard in To', () => {
    renderComposer();
    expect(toBox()).toHaveFocus();
  });

  it('puts the keyboard at the start of the body for a reply', () => {
    renderComposer({ ...draft, focus: 'body', body: '\n---\n\nOn a day, someone wrote:' });
    expect(bodyField()).toHaveFocus();
    expect((bodyField() as HTMLTextAreaElement).selectionStart).toBe(0);
    expect(toBox()).not.toHaveFocus();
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

  it('opens help at Compose', async () => {
    const { sent } = renderComposer();
    fireEvent.click(screen.getByRole('button', { name: 'Help' }));
    await settle();
    expect(sent).toEqual([{ type: 'OpenHelp', topic: 'compose' }]);
  });

  it('sends the unsent body before it asks to discard', async () => {
    const { sent } = renderComposer();
    type(bodyField(), 'Hello');
    fireEvent.click(screen.getByRole('button', { name: 'Discard Draft' }));
    await settle();
    expect(sent.map((intent) => intent.type)).toEqual(['ComposerBody', 'Discard']);
  });

  it('sends the unsent body, then moves to a window of its own', async () => {
    const { sent } = renderComposer();
    type(bodyField(), 'Hello');
    fireEvent.click(screen.getByRole('button', { name: 'Open in New Window' }));
    await settle();
    expect(sent).toEqual([
      { type: 'ComposerBody', id: 1, body: 'Hello', format: 'plain' },
      { type: 'PopOut', id: 1 },
    ]);
  });

  it('offers no new window in its own window', () => {
    renderComposer(draft, fakeIpc(), 'window');
    expect(screen.queryByRole('button', { name: 'Open in New Window' })).toBeNull();
  });

  it("does what Discard does when its window's close button asks", async () => {
    const { sent, update } = renderComposer(draft, fakeIpc(), 'window');
    type(bodyField(), 'Hello');
    update({ ...draft, close_request: 1 });
    await settle();
    expect(sent.map((intent) => intent.type)).toEqual(['ComposerBody', 'Discard']);
    update({ ...draft, close_request: 1, revision: 1 });
    await settle();
    expect(sent.filter((intent) => intent.type === 'Discard')).toHaveLength(1);
  });

  it('sends the unsent body, then Send', async () => {
    const { sent } = renderComposer();
    type(bodyField(), 'Hello');
    fireEvent.click(screen.getByRole('button', { name: 'Send' }));
    await settle();
    expect(sent).toEqual([
      { type: 'ComposerBody', id: 1, body: 'Hello', format: 'plain' },
      { type: 'Send', id: 1 },
    ]);
  });

  it('send_button_has_no_menu_without_items', async () => {
    const { update, sent } = renderComposer();
    expect(screen.queryByRole('button', { name: 'More send options' })).toBeNull();
    const later = { action: 'ext:echo:later', label: 'Echo later…', enabled: true, checked: null, shortcut: null, submenu: null };
    update({ ...draft, send_menu: [later] });
    type(bodyField(), 'Hello');
    fireEvent.click(screen.getByRole('button', { name: 'More send options' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Echo later…' }));
    await settle();
    expect(screen.queryByRole('menu')).toBeNull();
    expect(sent).toEqual([
      { type: 'ComposerBody', id: 1, body: 'Hello', format: 'plain' },
      { type: 'RunSendAction', id: 1, action: 'ext:echo:later' },
    ]);
    update({ ...draft, send_menu: [] });
    expect(screen.queryByRole('button', { name: 'More send options' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Send' })).toBeTruthy();
  });

  it('composer_has_no_tool_buttons_without_tools', async () => {
    const { update, sent } = renderComposer();
    const toolbar = () => screen.getByRole('toolbar', { name: 'Formatting toolbar' });
    const without = within(toolbar()).getAllByRole('button').map((button) => button.getAttribute('aria-label'));
    const separators = () => toolbar().querySelectorAll('[role="separator"]').length;
    const separatorsWithout = separators();
    expect(without).not.toContain('Echo tool');
    expect(document.querySelector('.composer-extension-tools')).toBeNull();

    const tool = { tool: 'ext:echo:tool', label: 'Echo tool', icon: 'preview' as const, shortcut: null };
    update({ ...draft, tools: [tool] });
    type(bodyField(), 'Hello');
    fireEvent.click(within(toolbar()).getByRole('button', { name: 'Echo tool' }));
    await settle();
    expect(sent).toEqual([
      { type: 'ComposerBody', id: 1, body: 'Hello', format: 'plain' },
      { type: 'RunComposerTool', id: 1, tool: 'ext:echo:tool', payload: null },
    ]);
    expect(separators()).toBe(separatorsWithout + 1);

    update({ ...draft, tools: [] });
    expect(within(toolbar()).getAllByRole('button').map((button) => button.getAttribute('aria-label'))).toEqual(without);
    expect(separators()).toBe(separatorsWithout);
  });

  it('a_tool_shortcut_wins_only_inside_the_composer', async () => {
    const ran: string[] = [];
    function ReplyAllKeys() {
      // The window's own keys, as the main window runs them from Rust's table.
      useShortcuts([{ id: 'win.mail-reply-all', scope: 'window', keys: [{ key: 'r', ctrl: true, shift: true, alt: false }] }], (id) =>
        ran.push(id),
      );
      return null;
    }
    render(<ReplyAllKeys />);
    const shortcut = { key: 'r', ctrl: true, shift: true, alt: false };
    const { sent } = renderComposer({ ...draft, tools: [{ tool: 'ext:x:shout', label: 'Shout', icon: 'replace', shortcut }] });
    const press = (target: Element) => fireEvent.keyDown(target, { key: 'R', ctrlKey: true, shiftKey: true });

    // In the composer's fields and body: the tool, not Reply All.
    press(screen.getByRole('textbox', { name: 'Subject' }));
    press(bodyField());
    await settle();
    expect(sent).toEqual([
      { type: 'RunComposerTool', id: 1, tool: 'ext:x:shout', payload: null },
      { type: 'RunComposerTool', id: 1, tool: 'ext:x:shout', payload: null },
    ]);
    expect(ran).toEqual([]);

    // Outside the composer the window's shortcut runs, and the tool does not.
    press(document.body);
    await settle();
    expect(ran).toEqual(['win.mail-reply-all']);
    expect(sent).toHaveLength(2);
  });

  it('shows the Sign and Encrypt switches only when Rust sent them, and sends a switch as a change of the message', async () => {
    const { update, sent } = renderComposer();
    expect(screen.queryByRole('button', { name: 'Sign this message' })).toBeNull();
    update({
      ...draft,
      pgp: { sign: false, encrypt: false, can_encrypt: true, sign_label: 'Sign this message', encrypt_label: 'Encrypt this message', note: null, disclosure: [] },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Sign this message' }));
    await settle();
    expect(sent).toEqual([{ type: 'ComposerEdit', id: draft.id, change: { field: 'sign', on: true } }]);
  });

  describe('at a narrow width', () => {
    const media = (matches: boolean) =>
      vi.stubGlobal('matchMedia', (query: string) => ({
        matches,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
      }));
    afterEach(() => vi.unstubAllGlobals());

    it('folds Help, Cc, Bcc and Open in New Window into "Compose Options" and drops the title', () => {
      media(true);
      renderComposer();
      expect(screen.getByRole('button', { name: 'Compose Options' })).toBeInTheDocument();
      expect(screen.queryByRole('heading', { name: 'Compose' })).toBeNull();
      expect(screen.queryByRole('button', { name: 'Open in New Window' })).toBeNull();
      expect(screen.getByRole('button', { name: 'Send' })).toBeInTheDocument();
    });

    it('keeps the full header in a window of its own, whatever its width', () => {
      media(true);
      renderComposer(draft, fakeIpc(), 'window');
      expect(screen.queryByRole('button', { name: 'Compose Options' })).toBeNull();
      expect(screen.getByRole('heading', { name: 'Compose' })).toBeInTheDocument();
    });

    it('keeps the full header at a wide width', () => {
      media(false);
      renderComposer();
      expect(screen.queryByRole('button', { name: 'Compose Options' })).toBeNull();
      expect(screen.getByRole('button', { name: 'Help' })).toBeInTheDocument();
    });
  });

  it('sends on Ctrl+Enter, as GNOME does, and not on Enter alone', async () => {
    const { sent } = renderComposer();
    fireEvent.keyDown(bodyField(), { key: 'Enter' });
    fireEvent.keyDown(bodyField(), { key: 'Enter', ctrlKey: true });
    await settle();
    expect(sent).toEqual([{ type: 'Send', id: 1 }]);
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

  describe('attachments and pictures', () => {
    const chips = [
      { id: 1, name: 'notes.txt', size_label: '5 B', is_risky: false },
      { id: 2, name: 'run.bat', size_label: '1 KB', is_risky: true },
    ];
    const png = (bytes = 8) => new File([new Uint8Array(bytes)], 'x.png', { type: 'image/png' });
    const paste = (field: HTMLElement, files: File[]) => fireEvent.paste(field, { clipboardData: { files } });

    it('asks Rust for the dialog; the tools carry no file contents', async () => {
      const { sent } = renderComposer();
      fireEvent.click(screen.getByRole('button', { name: 'Attach files' }));
      await settle();
      expect(sent).toEqual([{ type: 'AttachFiles', id: 1 }]);
    });

    it('shows each file by name and size, flags a risky one, and removes by id', async () => {
      const { sent } = renderComposer({ ...draft, attachments: chips });
      expect(screen.getByText('notes.txt')).toBeInTheDocument();
      expect(screen.getByText('5 B')).toBeInTheDocument();
      expect(screen.getByText('run.bat').closest('li')).toHaveClass('is-risky');
      expect(screen.getByText('notes.txt').closest('li')).not.toHaveClass('is-risky');
      fireEvent.click(screen.getByRole('button', { name: 'Remove run.bat' }));
      await settle();
      expect(sent).toEqual([{ type: 'RemoveAttachment', id: 1, attachment: 2 }]);
    });

    it('sends a pasted picture to Rust as raw bytes with the composer it is for', async () => {
      const { fake } = renderComposer();
      paste(bodyField(), [png(8)]);
      await settle();
      expect(fake.ipc.attachPasted).toHaveBeenCalledTimes(1);
      const [composer, bytes] = fake.ipc.attachPasted.mock.calls[0] ?? [];
      expect(composer).toBe(1);
      expect(bytes).toBeInstanceOf(Uint8Array);
      expect(bytes?.length).toBe(8);
    });

    it('tells Rust, and sends no bytes, when the picture is over the limit', async () => {
      const { sent, fake } = renderComposer({ ...draft, max_pasted_image_bytes: 4 });
      paste(bodyField(), [png(8)]);
      await settle();
      expect(fake.ipc.attachPasted).not.toHaveBeenCalled();
      expect(sent).toEqual([{ type: 'PastedImageTooLarge', id: 1 }]);
    });

    it('lets pasted text through', () => {
      const { fake } = renderComposer();
      const notPrevented = paste(bodyField(), []);
      expect(notPrevented).toBe(true);
      expect(fake.ipc.attachPasted).not.toHaveBeenCalled();
    });

    it('puts a Markdown link to each new picture at the caret, once per request', async () => {
      const sha = 'b'.repeat(64);
      const image = { content_id: `${sha}@alcedo.mail`, name: 'a.png', sha256: sha };
      const { update } = renderComposer({ ...draft, format: 'markdown', body: 'Hi' });
      update({ ...draft, format: 'markdown', body: 'Hi', inline_request: 1, inline_images: [image] });
      expect(bodyField()).toHaveValue(`![a.png](cid:${sha}@alcedo.mail)Hi`);
      update({ ...draft, format: 'markdown', body: 'Hi', inline_request: 1, inline_images: [image], revision: 1 });
      expect(bodyField()).toHaveValue(`![a.png](cid:${sha}@alcedo.mail)Hi`);
    });

    it('follows the files dragged over it and sends the paths of a drop, saying whether it was on the body', async () => {
      const { sent, fake } = renderComposer();
      const rect = (el: Element | null, box: [number, number, number, number]) =>
        vi.spyOn(el as Element, 'getBoundingClientRect').mockReturnValue({
          left: box[0], top: box[1], right: box[2], bottom: box[3], x: box[0], y: box[1], width: box[2] - box[0], height: box[3] - box[1], toJSON: () => ({}),
        });
      rect(document.querySelector('section.composer'), [0, 0, 500, 500]);
      rect(document.querySelector('.composer-body-area'), [0, 200, 500, 500]);
      await settle();
      act(() => fake.drag({ type: 'over', x: 10, y: 10 }));
      expect(document.querySelector('section.composer')).toHaveClass('is-dropping');
      act(() => fake.drag({ type: 'drop', x: 10, y: 300, paths: ['/home/a/p.png'] }));
      act(() => fake.drag({ type: 'drop', x: 900, y: 300, paths: ['/home/a/q.png'] }));
      // A link dragged from a browser is not a file.
      act(() => fake.drag({ type: 'drop', x: 10, y: 300, paths: ['https://example.com/r.png'] }));
      await settle();
      expect(document.querySelector('section.composer')).not.toHaveClass('is-dropping');
      expect(sent).toEqual([{ type: 'AttachPaths', id: 1, paths: ['/home/a/p.png'], over_body: true }]);
    });

    // The preview and the HTML source have no caret to put a picture at.
    it('attaches a picture dropped on the preview instead of losing it', async () => {
      const { sent, fake } = renderComposer({ ...draft, format: 'markdown', can_preview: true, preview_url: 'alcedo-mail://localhost/preview/1?k=ab' });
      for (const area of document.querySelectorAll('section.composer, .composer-body-area')) {
        vi.spyOn(area, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 500, 500));
      }
      await settle();
      act(() => fake.drag({ type: 'drop', x: 10, y: 300, paths: ['/home/a/p.png'] }));
      await settle();
      expect(sent).toEqual([{ type: 'AttachPaths', id: 1, paths: ['/home/a/p.png'], over_body: false }]);
    });

    // On Linux a drag the page refuses is cancelled on release, and the answer
    // that counts can be the one given just before the composer was reached.
    it('accepts a file dragged anywhere in the window while a message is open, though the page refuses stray drops', () => {
      renderHook(() => useRefuseStrayDrops());
      const { unmount } = renderComposer();
      const over = (target: Element, types: Record<string, string>) => {
        const dataTransfer = fakeDataTransfer(types);
        fireEvent.dragOver(target, { dataTransfer });
        return dataTransfer.dropEffect;
      };
      const files = { 'text/uri-list': 'file:///home/a/p.jpg' };
      for (const target of [bodyField(), toBox(), document.body]) {
        expect(over(target, files)).toBe('copy');
      }
      expect(over(document.body, { 'text/plain': 'words' })).toBe('none');
      unmount();
      expect(over(document.body, files)).toBe('none');
    });
  });

  describe('formats', () => {
    const as = (format: ComposerDto['format'], over: Partial<ComposerDto> = {}): ComposerDto => ({ ...draft, format, ...over });
    const tool = (name: string) => screen.queryByRole('button', { name });
    const formatBox = () => screen.getByRole('combobox', { name: 'Message format' });
    const select = (field: HTMLElement, start: number, end: number) => (field as HTMLTextAreaElement).setSelectionRange(start, end);

    it('shows GNOME’s tools for each format', () => {
      const { update } = renderComposer();
      expect(tool('Bold (Ctrl+B)')).toBeNull();
      expect(tool('Attach files')).not.toBeNull();
      expect(tool('Preview (Ctrl+Shift+P)')).toBeNull();
      update(as('markdown', { can_preview: true }));
      expect(tool('Bold (Ctrl+B)')).toBeEnabled();
      expect(tool('Underline (Ctrl+U)')).toBeDisabled();
      expect(tool('Preview (Ctrl+Shift+P)')).toBeEnabled();
      expect(tool('Insert table')).toBeNull();
      update(as('html'));
      expect(tool('Insert table')).toBeEnabled();
      expect(tool('HTML source (Ctrl+Shift+H)')).toBeEnabled();
      expect(screen.queryByRole('textbox', { name: 'Message body' })).toBeNull();
      expect(document.querySelector('iframe.editor-frame')?.getAttribute('src')).toBe(draft.editor_url);
    });

    it('offers plain text that looks like Markdown a preview only', () => {
      renderComposer(as('plain', { can_preview: true }));
      expect(tool('Preview (Ctrl+Shift+P)')).toHaveAttribute('title', 'Preview only. Switch the format dropdown to Markdown to send a formatted message.');
    });

    it('sends a format choice with the body as typed, and nothing after it', async () => {
      const { sent } = renderComposer();
      type(bodyField(), 'Hi there');
      fireEvent.change(formatBox(), { target: { value: 'markdown' } });
      await settle(BODY_PAUSE_MS);
      expect(sent).toEqual([{ type: 'ComposerFormat', id: 1, format: 'markdown', body: 'Hi there' }]);
    });

    it('takes the body when Rust rewrites it, and only then', () => {
      const { update } = renderComposer();
      type(bodyField(), 'typed');
      update(as('plain', { body: 'an echo' }));
      expect(bodyField()).toHaveValue('typed');
      update(as('markdown', { body: '**converted**', body_revision: 1 }));
      expect(bodyField()).toHaveValue('**converted**');
    });

    it('sends the body before another account, which may convert it', async () => {
      const { sent } = renderComposer({ ...draft, accounts: [...draft.accounts, { id: 'b', label: 'Bob' }] });
      type(bodyField(), 'Hello');
      fireEvent.change(screen.getByRole('combobox', { name: 'Account' }), { target: { value: 'b' } });
      await settle();
      expect(sent.map((intent) => intent.type)).toEqual(['ComposerBody', 'ComposerEdit']);
    });

    it('marks up the selected Markdown text with GNOME’s rule, in Rust', async () => {
      const { sent, fake } = renderComposer(as('markdown', { body: 'make this bold' }));
      select(bodyField(), 10, 14);
      fireEvent.click(tool('Bold (Ctrl+B)')!);
      await settle(BODY_PAUSE_MS);
      expect(fake.ipc.composeEdit).toHaveBeenCalledWith({ kind: 'bold' }, 'bold');
      expect(bodyField()).toHaveValue('make this bold(bold)');
      expect(sent).toEqual([{ type: 'ComposerBody', id: 1, body: 'make this bold(bold)', format: 'markdown' }]);
    });

    it('leaves Markdown alone when nothing is selected, as GNOME does', async () => {
      const { fake } = renderComposer(as('markdown', { body: 'words' }));
      select(bodyField(), 2, 2);
      fireEvent.keyDown(bodyField(), { key: 'b', ctrlKey: true });
      await settle();
      expect(fake.ipc.composeEdit).not.toHaveBeenCalled();
      expect(bodyField()).toHaveValue('words');
    });

    it('links the selected Markdown text to the address asked for', async () => {
      const { fake } = renderComposer(as('markdown', { body: 'see site' }));
      select(bodyField(), 4, 8);
      fireEvent.keyDown(bodyField(), { key: 'k', ctrlKey: true });
      const dialog = within(screen.getByRole('dialog', { name: 'Insert link' }));
      expect(dialog.getByRole('button', { name: 'Insert' })).toBeDisabled();
      type(dialog.getByRole('textbox', { name: 'Insert link' }), ' https://example.com ');
      fireEvent.click(dialog.getByRole('button', { name: 'Insert' }));
      await settle();
      expect(fake.ipc.composeEdit).toHaveBeenCalledWith({ kind: 'link', url: 'https://example.com' }, 'site');
      expect(bodyField()).toHaveValue('see link(site)');
    });

    it('sends the body, then asks for the preview, and shows it in a frame that runs nothing', async () => {
      const { sent, update } = renderComposer(as('markdown', { can_preview: true }));
      type(bodyField(), '**x**');
      fireEvent.keyDown(bodyField(), { key: 'P', ctrlKey: true, shiftKey: true });
      await settle();
      expect(sent).toEqual([
        { type: 'ComposerBody', id: 1, body: '**x**', format: 'markdown' },
        { type: 'ComposerPreview', id: 1, shown: true },
      ]);
      update(as('markdown', { can_preview: true, preview_url: 'alcedo-mail://localhost/preview/1?k=ab' }));
      const frame = document.querySelector('iframe.composer-preview')!;
      expect(frame.getAttribute('src')).toBe('alcedo-mail://localhost/preview/1?k=ab');
      expect(frame.getAttribute('sandbox')).toBe(MAIL_FRAME_SANDBOX);
      expect(tool('Bold (Ctrl+B)')).toBeDisabled();
      expect(screen.queryByRole('textbox', { name: 'Message body' })).toBeNull();
    });

    it('shows the HTML source as typed and sends what was written there when it is left', async () => {
      const { sent } = renderComposer(as('html', { body: '<p>a</p>' }));
      fireEvent.click(tool('HTML source (Ctrl+Shift+H)')!);
      const source = screen.getByRole('textbox', { name: 'HTML source' });
      expect(source).toHaveValue('<p>a</p>');
      expect(tool('Bold (Ctrl+B)')).toBeDisabled();
      type(source, '<p>b</p>');
      fireEvent.keyDown(source, { key: 'H', ctrlKey: true, shiftKey: true });
      await settle();
      expect(sent).toEqual([{ type: 'ComposerHtmlSource', id: 1, html: '<p>b</p>' }]);
      expect(screen.queryByRole('textbox', { name: 'HTML source' })).toBeNull();
    });

    it('switches format from the HTML source with what was written there', async () => {
      const { sent } = renderComposer(as('html', { body: '<p>a</p>' }));
      fireEvent.click(tool('HTML source (Ctrl+Shift+H)')!);
      type(screen.getByRole('textbox', { name: 'HTML source' }), '<p>b</p>');
      fireEvent.change(formatBox(), { target: { value: 'plain' } });
      await settle();
      expect(sent).toEqual([
        { type: 'ComposerHtmlSource', id: 1, html: '<p>b</p>' },
        { type: 'ComposerFormat', id: 1, format: 'plain', body: '<p>b</p>' },
      ]);
    });

    it('gives an open tool menu the keyboard, so Escape closes it and discards nothing', async () => {
      const { sent } = renderComposer(as('html'));
      fireEvent.click(tool('Heading')!);
      const first = screen.getByRole('menuitem', { name: 'Paragraph' });
      expect(first).toHaveFocus();
      fireEvent.keyDown(first, { key: 'ArrowDown' });
      expect(screen.getByRole('menuitem', { name: 'Heading 1' })).toHaveFocus();
      fireEvent.keyDown(screen.getByRole('menuitem', { name: 'Heading 1' }), { key: 'Escape' });
      expect(screen.queryByRole('menu')).toBeNull();
      expect(tool('Heading')).toHaveFocus();
      await settle();
      expect(sent).toEqual([]);
    });

    it('asks for a table GNOME’s size limits allow', async () => {
      renderComposer(as('html'));
      fireEvent.click(tool('Insert table')!);
      const dialog = within(screen.getByRole('dialog', { name: 'Insert table' }));
      const rows = dialog.getByRole('spinbutton', { name: 'Rows' });
      expect(rows).toHaveValue(3);
      fireEvent.change(rows, { target: { value: '40' } });
      expect(rows).toHaveValue(10);
      fireEvent.change(dialog.getByRole('spinbutton', { name: 'Columns' }), { target: { value: '0' } });
      expect(dialog.getByRole('spinbutton', { name: 'Columns' })).toHaveValue(1);
      fireEvent.keyDown(rows, { key: 'Escape' });
      expect(screen.queryByRole('dialog')).toBeNull();
    });
  });

  describe('signatures and snippets', () => {
    const snippets = (count: number) =>
      Array.from({ length: count }, (_, n) => ({ id: `s${n}`, name: n === 0 ? 'Thanks' : `Snippet ${n}` }));

    it('sends the body, then the switch the other way round, when Include signature is pressed', async () => {
      const { sent } = renderComposer();
      type(bodyField(), 'Hello');
      const toggle = screen.getByRole('button', { name: 'Include signature' });
      expect(toggle).toHaveAttribute('aria-pressed', 'true');
      fireEvent.click(toggle);
      await settle();
      expect(sent).toEqual([
        { type: 'ComposerBody', id: 1, body: 'Hello', format: 'plain' },
        { type: 'ComposerSignature', id: 1, include: false },
      ]);
    });

    it('greys the signature switch and the snippets while the preview is shown, as GNOME does', () => {
      renderComposer({ ...draft, preview_url: 'http://preview.test/1', snippets: snippets(2) });
      expect(screen.getByRole('button', { name: 'Include signature' })).toBeDisabled();
      expect(screen.getByRole('button', { name: 'Insert snippet' })).toBeDisabled();
    });

    it('shows the switch as Rust has it', () => {
      renderComposer({ ...draft, include_signature: false });
      expect(screen.getByRole('button', { name: 'Include signature' })).toHaveAttribute('aria-pressed', 'false');
    });

    it('lists the snippets Rust gives and asks for the one chosen', async () => {
      const { sent } = renderComposer({ ...draft, snippets: snippets(2) });
      fireEvent.click(screen.getByRole('button', { name: 'Insert snippet' }));
      fireEvent.click(screen.getByRole('menuitem', { name: 'Thanks' }));
      await settle();
      expect(sent).toEqual([{ type: 'InsertSnippet', id: 1, snippet: 's0' }]);
      expect(screen.queryByRole('menu')).toBeNull();
    });

    it.each(['inline', 'window'] as const)('sends ManageSnippets from the menu in the %s composer', async (place) => {
      const { sent } = renderComposer({ ...draft, snippets: snippets(2) }, fakeIpc(), place);
      fireEvent.click(screen.getByRole('button', { name: 'Insert snippet' }));
      fireEvent.click(screen.getByRole('menuitem', { name: 'Manage snippets…' }));
      await settle();
      // A message in its own window asks too: Rust brings the main window
      // forward at Preferences, which only that window can show.
      expect(sent).toEqual([{ type: 'ManageSnippets' }]);
      expect(screen.queryByRole('menu')).toBeNull();
    });

    it('says when there are no snippets', () => {
      renderComposer();
      fireEvent.click(screen.getByRole('button', { name: 'Insert snippet' }));
      expect(screen.getByText('No snippets yet')).toBeInTheDocument();
    });

    it('shows a search box only when Rust offers one, and narrows the list by name', () => {
      const { update } = renderComposer({ ...draft, snippets: snippets(3) });
      fireEvent.click(screen.getByRole('button', { name: 'Insert snippet' }));
      expect(screen.queryByRole('searchbox', { name: 'Search snippets' })).toBeNull();
      fireEvent.keyDown(screen.getByRole('menuitem', { name: 'Thanks' }), { key: 'Escape' });
      update({ ...draft, snippets: snippets(7), offers_snippet_search: true });
      fireEvent.click(screen.getByRole('button', { name: 'Insert snippet' }));
      const search = screen.getByRole('searchbox', { name: 'Search snippets' });
      expect(search).toHaveFocus();
      fireEvent.change(search, { target: { value: 'snippet 3' } });
      expect(screen.queryByRole('menuitem', { name: 'Thanks' })).toBeNull();
      expect(screen.getByRole('menuitem', { name: 'Snippet 3' })).toBeInTheDocument();
    });

    it('puts the text of a snippet in at the caret, once per request', () => {
      const { update } = renderComposer({ ...draft, body: 'Hi ' });
      bodyField().focus();
      (bodyField() as HTMLTextAreaElement).setSelectionRange(3, 3);
      update({ ...draft, body: 'Hi ', snippet_request: 1, snippet_text: 'Sam, thanks.' });
      expect(bodyField()).toHaveValue('Hi Sam, thanks.');
      update({ ...draft, body: 'Hi ', snippet_request: 1, snippet_text: 'Sam, thanks.', revision: 1 });
      expect(bodyField()).toHaveValue('Hi Sam, thanks.');
    });

    it('does not send a body typed before Rust changed the signature over the new one', async () => {
      const { sent, update } = renderComposer();
      type(bodyField(), 'old text');
      update({ ...draft, body: 'new body', body_revision: 1 });
      await settle(BODY_PAUSE_MS * 2);
      expect(bodyField()).toHaveValue('new body');
      expect(sent).toEqual([]);
    });
  });
});
