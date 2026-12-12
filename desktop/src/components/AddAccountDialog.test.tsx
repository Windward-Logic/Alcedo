import { act, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { AddAccountDto } from '../bindings/AddAccountDto';
import type { Intent } from '../bindings/Intent';
import { AddAccountDialog } from './AddAccountDialog';

function dialog(overrides: Partial<AddAccountDto> = {}): AddAccountDto {
  return {
    id: 3,
    revision: 0,
    labels: {
      title: 'Add Account',
      cancel: 'Cancel',
      add: 'Add',
      close: 'Close',
      email: 'Email',
      name: 'Account name',
      provider: 'Provider',
      username: 'Username',
      password: 'Password',
      show_password: 'Show Password',
      split: 'Different SMTP sign-in',
      split_detail: 'Use a separate username and password for outgoing mail.',
      smtp_username: 'SMTP username',
      smtp_password: 'SMTP password',
      servers: 'Server Settings',
      servers_detail: 'Filled in from your email address when Alcedo recognizes it.',
      imap_host: 'IMAP host',
      imap_port: 'IMAP port',
      smtp_host: 'SMTP host',
      smtp_port: 'SMTP port',
      smtp_security: 'SMTP security',
      browser: 'Browser sign-in',
      browser_detail: 'Click Add to open your browser and complete sign-in.',
      waiting: 'Waiting for browser…',
    },
    provider: 'other',
    providers: [
      { provider: 'google', label: 'Google' },
      { provider: 'microsoft', label: 'Microsoft 365 / Outlook' },
      { provider: 'yahoo', label: 'Yahoo' },
      { provider: 'other', label: 'Other email' },
    ],
    is_browser_sign_in: false,
    split_credentials: false,
    servers_expanded: false,
    imap_host: '',
    imap_port: 993,
    smtp_host: '',
    smtp_port: 465,
    smtp_security: 'implicit_tls',
    securities: [
      { security: 'implicit_tls', label: 'SSL/TLS (recommended)' },
      { security: 'starttls', label: 'STARTTLS' },
    ],
    can_add: false,
    waiting_for_browser: false,
    error_field: null,
    toast: null,
    ...overrides,
  };
}

function renderDialog(dto: AddAccountDto) {
  const sent: Intent[] = [];
  const submit = vi.fn((intent: Intent) => {
    sent.push(intent);
    return Promise.resolve();
  });
  const view = render(<AddAccountDialog key={dto.id} dialog={dto} submit={submit} />);
  const redraw = (next: AddAccountDto) => view.rerender(<AddAccountDialog key={next.id} dialog={next} submit={submit} />);
  return { sent, redraw };
}

/** Lets the dialog's queue of intents run. */
const settle = () => act(() => Promise.resolve());

describe('AddAccountDialog', () => {
  it('shows GNOME rows for another provider, with Add off until Rust allows it', () => {
    renderDialog(dialog());
    for (const title of ['Email', 'Account name', 'Username', 'Password']) {
      expect(screen.getByLabelText(title)).toBeInTheDocument();
    }
    expect(screen.getByRole('button', { name: /Provider/ })).toHaveTextContent('Other email');
    expect(screen.getByRole('switch', { name: 'Different SMTP sign-in' })).toHaveAttribute('aria-checked', 'false');
    expect(screen.getByRole('button', { name: /Server Settings/ })).toHaveAttribute('aria-expanded', 'false');
    expect(screen.getByRole('button', { name: 'Add' })).toBeDisabled();
    expect(screen.getByLabelText('Email')).toHaveFocus();
  });

  it('tells Rust the address and only whether a password was typed', async () => {
    const { sent } = renderDialog(dialog());
    await userEvent.type(screen.getByLabelText('Email'), 'ab');
    await userEvent.type(screen.getByLabelText('Password'), 'secret');
    await settle();
    expect(sent).toEqual([
      { type: 'EditAddAccount', id: 3, change: { field: 'email', value: 'a' } },
      { type: 'EditAddAccount', id: 3, change: { field: 'email', value: 'ab' } },
      { type: 'EditAddAccount', id: 3, change: { field: 'password_filled', filled: true } },
    ]);
  });

  it('sends what was typed with Add, after the edits typed before it', async () => {
    const { sent, redraw } = renderDialog(dialog());
    await userEvent.type(screen.getByLabelText('Email'), 's@x.example');
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    redraw(dialog({ can_add: true, servers_expanded: true }));
    await userEvent.type(screen.getByLabelText('IMAP host'), 'i');
    await userEvent.type(screen.getByLabelText('SMTP host'), 's');
    await userEvent.click(screen.getByRole('button', { name: 'Add' }));
    await settle();
    const last = sent.at(-1);
    expect(sent.at(-2)).toEqual({ type: 'EditAddAccount', id: 3, change: { field: 'smtp_host', value: 's' } });
    expect(last).toEqual({
      type: 'AddAccount',
      id: 3,
      form: {
        email: 's@x.example',
        name: '',
        provider: 'other',
        username: '',
        password: 'pw',
        split_credentials: false,
        smtp_username: '',
        smtp_password: '',
        imap_host: 'i',
        imap_port: 993,
        smtp_host: 's',
        smtp_port: 465,
        smtp_security: 'implicit_tls',
      },
    });
  });

  it('takes the server rows Rust filled in at a new revision', async () => {
    const { redraw } = renderDialog(dialog({ servers_expanded: true }));
    await userEvent.type(screen.getByLabelText('IMAP host'), 'typed');
    redraw(dialog({ servers_expanded: true, revision: 1, imap_host: 'imap.mail.yahoo.com', smtp_port: 587 }));
    expect(screen.getByLabelText('IMAP host')).toHaveValue('imap.mail.yahoo.com');
    expect(screen.getByLabelText('SMTP port')).toHaveValue('587');
    redraw(dialog({ servers_expanded: true, revision: 1, imap_host: 'not taken' }));
    expect(screen.getByLabelText('IMAP host')).toHaveValue('imap.mail.yahoo.com');
  });

  it('picks the provider from its list', async () => {
    const { sent } = renderDialog(dialog());
    await userEvent.click(screen.getByRole('button', { name: /Provider/ }));
    const list = screen.getByRole('listbox', { name: 'Provider' });
    expect(within(list).getByRole('option', { selected: true })).toHaveTextContent('Other email');
    await userEvent.click(within(list).getByRole('button', { name: 'Microsoft 365 / Outlook' }));
    await settle();
    expect(sent).toEqual([{ type: 'EditAddAccount', id: 3, change: { field: 'provider', provider: 'microsoft' } }]);
    expect(screen.queryByRole('listbox')).toBeNull();
  });

  it('picks the provider with the keyboard alone', async () => {
    const { sent } = renderDialog(dialog());
    screen.getByRole('button', { name: /Provider/ }).focus();
    await userEvent.keyboard('{Enter}');
    const list = screen.getByRole('listbox', { name: 'Provider' });
    expect(within(list).getByRole('button', { name: 'Other email' })).toHaveFocus();
    await userEvent.keyboard('{ArrowDown}{ArrowDown}');
    expect(within(list).getByRole('button', { name: 'Microsoft 365 / Outlook' })).toHaveFocus();
    await userEvent.keyboard('{Tab}');
    expect(within(list).getByRole('button', { name: 'Yahoo' })).toHaveFocus();
    await userEvent.keyboard('{Shift>}{Tab}{/Shift}{Enter}');
    await settle();
    expect(sent).toEqual([{ type: 'EditAddAccount', id: 3, change: { field: 'provider', provider: 'microsoft' } }]);
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(screen.getByRole('button', { name: /Provider/ })).toHaveFocus();
  });

  it('closes only the list on Escape inside it', async () => {
    const { sent } = renderDialog(dialog());
    await userEvent.click(screen.getByRole('button', { name: /Provider/ }));
    await userEvent.keyboard('{Escape}');
    await settle();
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(sent).toEqual([]);
  });

  it('shows the browser sign-in row for Microsoft, and a spinner while it waits', () => {
    const { redraw } = renderDialog(dialog({ provider: 'microsoft', is_browser_sign_in: true }));
    expect(screen.queryByLabelText('Password')).toBeNull();
    expect(screen.queryByRole('button', { name: /Server Settings/ })).toBeNull();
    expect(screen.getByText('Click Add to open your browser and complete sign-in.')).toBeInTheDocument();
    expect(screen.queryByRole('progressbar')).toBeNull();
    redraw(dialog({ provider: 'microsoft', is_browser_sign_in: true, waiting_for_browser: true }));
    expect(screen.getByRole('progressbar', { name: 'Waiting for browser…' })).toBeInTheDocument();
  });

  it('marks the refused row and shows each refusal, the same words twice too', () => {
    vi.useFakeTimers();
    try {
      const { redraw } = renderDialog(dialog());
      redraw(dialog({ error_field: 'email', toast: { number: 1, text: 'Email must contain @' } }));
      expect(screen.getByLabelText('Email')).toHaveAttribute('aria-invalid', 'true');
      expect(screen.getByRole('status')).toHaveTextContent('Email must contain @');
      act(() => vi.advanceTimersByTime(5000));
      expect(screen.queryByRole('status')).toBeNull();
      redraw(dialog({ error_field: 'email', toast: { number: 2, text: 'Email must contain @' } }));
      expect(screen.getByRole('status')).toHaveTextContent('Email must contain @');
    } finally {
      vi.useRealTimers();
    }
  });

  it('closes with Escape, Cancel or the close button', async () => {
    const { sent } = renderDialog(dialog());
    fireEvent.keyDown(screen.getByLabelText('Email'), { key: 'Escape' });
    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await userEvent.click(screen.getByRole('button', { name: 'Close' }));
    await settle();
    expect(sent).toEqual(Array(3).fill({ type: 'CloseAddAccount', id: 3 }));
  });
});
