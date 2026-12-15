import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { SenderPopoverDto } from '../bindings/SenderPopoverDto';
import { addSender, senderPopover } from '../test/contactsFixture';
import { standardScreen } from '../test/screenFixture';
import { Reader } from './Reader';
import { AddSenderDialog } from './SenderPopover';

const opened = standardScreen.snapshot.reader!;

function renderReader(popover: SenderPopoverDto | null) {
  const send = vi.fn();
  const draw = (next: SenderPopoverDto | null) => (
    <Reader reader={opened} onLoadRemoteImages={vi.fn()} onAlwaysLoadFrom={vi.fn()} senderPopover={next} send={send} />
  );
  const view = render(draw(popover));
  return { send, redraw: (next: SenderPopoverDto | null) => view.rerender(draw(next)) };
}

describe('the sender popover', () => {
  it('opens from an address of the reader', () => {
    const { send } = renderReader(null);
    const from = opened.from[0]!;
    fireEvent.click(screen.getByRole('button', { name: from.display }));
    expect(send.mock.calls).toEqual([[{ type: 'Contacts', action: { kind: 'open_sender', email: from.email } }]]);
  });

  it("shows Rust's words and sends what each button does", () => {
    const { send } = renderReader(senderPopover());
    const popover = screen.getByRole('dialog', { name: 'Dora' });
    expect(popover).toHaveTextContent('dora@example.org');
    expect(screen.getByRole('button', { name: 'Nachricht senden' })).toHaveFocus();
    fireEvent.click(screen.getByRole('button', { name: 'E-Mail-Adresse kopieren' }));
    fireEvent.click(screen.getByRole('button', { name: 'Externe Bilder immer laden' }));
    fireEvent.click(screen.getByRole('button', { name: 'Zu Kontakten hinzufügen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Nachricht senden' }));
    expect(send.mock.calls.map(([intent]) => intent)).toEqual([
      { type: 'Contacts', action: { kind: 'copy_sender_email' } },
      { type: 'Contacts', action: { kind: 'set_sender_remote_images', email: 'dora@example.org', allow: true } },
      { type: 'Contacts', action: { kind: 'add_sender', email: 'dora@example.org' } },
      { type: 'Contacts', action: { kind: 'close_sender' } },
      { type: 'ComposeNew', to: 'dora@example.org' },
    ]);
  });

  it("draws an extension's address actions and runs one by its id", () => {
    const item = { action: 'ext:x:find', label: 'Find all messages', enabled: true, checked: null, shortcut: null, submenu: null };
    const { send } = renderReader(senderPopover({ extension_actions: [item, { ...item, action: 'ext:x:off', label: 'Off', enabled: false }] }));
    expect(screen.getByRole('button', { name: 'Off' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Find all messages' }));
    expect(send.mock.calls).toEqual([[{ type: 'RunAction', id: 'ext:x:find' }]]);
  });

  it('views a stored contact instead of adding it, and Escape closes', () => {
    const { send } = renderReader(senderPopover({ contact: 'Kontakt anzeigen', opens_contact: true }));
    fireEvent.click(screen.getByRole('button', { name: 'Kontakt anzeigen' }));
    fireEvent.keyDown(screen.getByRole('dialog', { name: 'Dora' }), { key: 'Escape' });
    expect(send.mock.calls.map(([intent]) => intent)).toEqual([
      { type: 'Contacts', action: { kind: 'view_sender', email: 'dora@example.org' } },
      { type: 'Contacts', action: { kind: 'close_sender' } },
    ]);
  });
});

describe('the add dialog', () => {
  it('starts from the name the message gives, shows the address, and adds with the name typed', () => {
    const send = vi.fn();
    render(<AddSenderDialog dialog={addSender()} send={send} />);
    const name = screen.getByRole('textbox', { name: 'Name' });
    expect(name).toHaveFocus();
    expect(name).toHaveValue('Dora');
    expect(screen.getByRole('textbox', { name: 'E-Mail' })).toHaveAttribute('readonly');
    fireEvent.change(name, { target: { value: 'Dora Q.' } });
    fireEvent.click(screen.getByRole('button', { name: 'Hinzufügen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    expect(send.mock.calls.map(([intent]) => intent)).toEqual([
      { type: 'Contacts', action: { kind: 'save_sender', dialog: 10, name: 'Dora Q.' } },
      { type: 'Contacts', action: { kind: 'close_add_sender', dialog: 10 } },
    ]);
  });
});
