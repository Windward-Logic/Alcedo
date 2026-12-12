import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { AccountSettingsDto } from '../bindings/AccountSettingsDto';
import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import { PreferencesDialog } from './PreferencesDialog';

const CAROL = '33333333-3333-3333-3333-333333333333';
const MASK = '********';

function page(overrides: Partial<AccountSettingsDto> = {}): AccountSettingsDto {
  return {
    id: 4,
    account: CAROL,
    revision: 0,
    resets: 0,
    title: 'Carol Yahoo',
    labels: {
      identity: 'Identity',
      identity_detail: 'Account name is only a label inside Alcedo.',
      display_name: 'Account name',
      email: 'Email',
      sender_name: 'Your name',
      chip: 'Chip',
      background: 'Background',
      background_detail: 'Color behind the chip initials',
      chip_color: 'Chip color',
      custom_color: 'Custom color',
      photo: 'Photo',
      photo_detail: 'None',
      remove_photo: 'Remove photo',
      sign_in_method: 'Sign-in method',
      incoming: 'Incoming mail',
      imap_host: 'IMAP host',
      imap_port: 'IMAP port',
      outgoing: 'Outgoing mail',
      smtp_host: 'SMTP host',
      smtp_port: 'SMTP port',
      smtp_security: 'SMTP security',
      smtp_security_detail: 'SSL/TLS (port 465) or STARTTLS (port 587).',
      securities: [
        { security: 'implicit_tls', label: 'SSL/TLS' },
        { security: 'starttls', label: 'STARTTLS' },
      ],
      authentication: 'Authentication',
      authentication_detail: 'The saved password appears as dots. Replace the dots only to change it.',
      split: 'Different SMTP sign-in',
      split_detail: 'Use a separate username and password for outgoing mail.',
      username: 'Username',
      password: 'Password',
      smtp_username: 'SMTP username',
      smtp_password: 'SMTP password',
      show_password: 'Show Password',
      password_mask: MASK,
      sign_in_again: 'Sign in again',
      sign_in_again_detail: 'Opens the browser to refresh this account.',
      save: 'Save',
    },
    hero_name: 'Carol Yahoo',
    hero_email: 'carol@yahoo.com',
    hero_chip: { text: 'CY', accent: '#720e9e', photo_url: null },
    display_name: 'Carol Yahoo',
    email: 'carol@yahoo.com',
    sender_name: '',
    chip: '',
    accent: '#720e9e',
    has_photo: false,
    sign_in_method: 'Username and password (already saved)',
    is_browser_sign_in: false,
    hosts_editable: true,
    imap_host: 'imap.mail.yahoo.com',
    imap_port: 993,
    smtp_host: 'smtp.mail.yahoo.com',
    smtp_port: 465,
    smtp_security: 'implicit_tls',
    split_credentials: false,
    username: 'carol@yahoo.com',
    smtp_username: 'carol@yahoo.com',
    password_changed: false,
    smtp_password_changed: false,
    signing_in: false,
    can_save: false,
    error_field: null,
    ...overrides,
  };
}

function prefs(overrides: Partial<PreferencesDto> = {}): PreferencesDto {
  return {
    id: 2,
    labels: {
      title: 'Preferences',
      close: 'Close',
      back: 'Back',
      accounts: 'Accounts',
      accounts_detail: null,
      add_account: 'Add Account',
    },
    tabs: [{ tab: 'accounts', label: 'Accounts' }],
    tab: 'accounts',
    accounts: [
      {
        account: CAROL,
        title: 'Carol Yahoo',
        subtitle: 'carol@yahoo.com',
        needs_sign_in: false,
        chip: { text: 'CY', accent: '#720e9e', photo_url: null },
      },
    ],
    page: null,
    question: null,
    toast: null,
    ...overrides,
  };
}

function renderPrefs(dto: PreferencesDto) {
  const sent: Intent[] = [];
  const submit = vi.fn((intent: Intent) => {
    sent.push(intent);
    return Promise.resolve();
  });
  const view = render(<PreferencesDialog key={dto.id} preferences={dto} submit={submit} />);
  const redraw = (next: PreferencesDto) =>
    view.rerender(<PreferencesDialog key={next.id} preferences={next} submit={submit} />);
  return { sent, redraw };
}

/** Lets the window's queue of intents run. */
const settle = () => act(() => Promise.resolve());

describe('PreferencesDialog', () => {
  it('lists the accounts with no tab bar for its one page', async () => {
    const { sent } = renderPrefs(prefs());
    const dialog = screen.getByRole('dialog', { name: 'Preferences' });
    expect(within(dialog).queryByRole('tablist')).toBeNull();
    expect(screen.getByRole('heading', { name: 'Accounts' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: /Carol Yahoo/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Add Account' }));
    await settle();
    expect(sent).toEqual([
      { type: 'ShowAccountPage', id: 2, account: CAROL },
      { type: 'OpenAddAccount' },
    ]);
  });

  it('says when an account must sign in again', () => {
    const [carol] = prefs().accounts;
    renderPrefs(prefs({ accounts: [{ ...carol!, subtitle: 'Sign-in required', needs_sign_in: true }] }));
    expect(screen.getByRole('button', { name: /Sign-in required/ })).toBeInTheDocument();
  });

  it('closes with Escape on the list, and goes back with Escape on a page', async () => {
    const { sent, redraw } = renderPrefs(prefs());
    await userEvent.keyboard('{Escape}');
    redraw(prefs({ page: page() }));
    await userEvent.click(screen.getByLabelText('Account name'));
    await userEvent.keyboard('{Escape}');
    await settle();
    expect(sent).toEqual([
      { type: 'ClosePreferences', id: 2 },
      { type: 'LeaveAccountPage', page: 4 },
    ]);
  });

  it('shows the window toast', () => {
    renderPrefs(prefs({ toast: { number: 1, text: 'Account saved' } }));
    expect(screen.getByRole('status')).toHaveTextContent('Account saved');
  });
});

describe('AccountSettingsPage', () => {
  it('shows the hero, the rows and the saved password as the placeholder', () => {
    renderPrefs(prefs({ page: page() }));
    expect(screen.getByRole('heading', { name: 'Carol Yahoo' })).toBeInTheDocument();
    expect(screen.getByText('carol@yahoo.com', { selector: '.account-hero-email' })).toBeInTheDocument();
    expect(screen.getByLabelText('Account name')).toHaveValue('Carol Yahoo');
    expect(screen.getByLabelText('Password')).toHaveValue(MASK);
    expect(screen.getByLabelText('IMAP port')).toHaveValue('993');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: /Sign in again/ })).toBeNull();
  });

  it('tells Rust each row as typed, and only whether the password changed', async () => {
    const { sent } = renderPrefs(prefs({ page: page() }));
    const name = screen.getByLabelText('Account name');
    await userEvent.clear(name);
    await userEvent.type(name, 'C');
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'new');
    await settle();
    expect(sent).toEqual([
      { type: 'EditAccountSettings', page: 4, change: { field: 'display_name', value: '' } },
      { type: 'EditAccountSettings', page: 4, change: { field: 'display_name', value: 'C' } },
      { type: 'EditAccountSettings', page: 4, change: { field: 'password_changed', changed: true } },
    ]);
    expect(JSON.stringify(sent)).not.toContain('new');
  });

  it('sends the typed password with Save, only when it was changed', async () => {
    const { sent, redraw } = renderPrefs(prefs({ page: page() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    redraw(prefs({ page: page({ password_changed: true, can_save: true }) }));
    await userEvent.click(screen.getByRole('button', { name: 'Save' }));
    await settle();
    expect(sent.at(-1)).toEqual({
      type: 'SaveAccountSettings',
      page: 4,
      passwords: { password: 'pw', smtp_password: null },
    });
  });

  it('puts the placeholder back when Rust resets the page after a save', async () => {
    const { redraw } = renderPrefs(prefs({ page: page() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    await userEvent.type(screen.getByLabelText('Account name'), ' B');
    redraw(prefs({ page: page({ revision: 1, resets: 1, display_name: 'Carol Yahoo B' }) }));
    expect(screen.getByLabelText('Password')).toHaveValue(MASK);
    expect(screen.getByLabelText('Account name')).toHaveValue('Carol Yahoo B');
  });

  it('takes the chip as Rust cut it down at a new revision, keeping the password', async () => {
    const { redraw } = renderPrefs(prefs({ page: page() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    await userEvent.type(screen.getByLabelText('Chip'), 'c-y');
    redraw(prefs({ page: page({ revision: 1, chip: 'CY', password_changed: true }) }));
    expect(screen.getByLabelText('Chip')).toHaveValue('CY');
    expect(screen.getByLabelText('Password')).toHaveValue('pw');
  });

  it('chooses a chip colour from the palette or as typed', async () => {
    const { sent } = renderPrefs(prefs({ page: page() }));
    await userEvent.click(screen.getByRole('button', { name: 'Chip color' }));
    await userEvent.click(screen.getByRole('radio', { name: '#26a269' }));
    await userEvent.click(screen.getByRole('button', { name: 'Chip color' }));
    const custom = screen.getByLabelText('Custom color');
    await userEvent.clear(custom);
    await userEvent.type(custom, '#123456{Enter}');
    await settle();
    expect(sent).toEqual([
      { type: 'EditAccountSettings', page: 4, change: { field: 'accent', color: '#26a269' } },
      { type: 'EditAccountSettings', page: 4, change: { field: 'accent', color: '#123456' } },
    ]);
  });

  it('asks Rust for the photo dialog and removes a photo', async () => {
    const { sent } = renderPrefs(
      prefs({
        page: page({
          has_photo: true,
          hero_chip: { text: 'CY', accent: '#720e9e', photo_url: 'alcedo-mail://localhost/avatar/x/pending?v=1' },
        }),
      }),
    );
    expect(document.querySelector('.account-hero img')).toHaveAttribute(
      'src',
      'alcedo-mail://localhost/avatar/x/pending?v=1',
    );
    await userEvent.click(screen.getByRole('button', { name: /Photo/ }));
    await userEvent.click(screen.getByRole('button', { name: 'Remove photo' }));
    await settle();
    expect(sent).toEqual([
      { type: 'PickAvatar', page: 4 },
      { type: 'EditAccountSettings', page: 4, change: { field: 'clear_photo' } },
    ]);
  });

  it('offers Sign in again for a browser sign-in account, with its servers fixed', async () => {
    const google = page({
      account: 'a',
      is_browser_sign_in: true,
      hosts_editable: false,
      labels: { ...page().labels, authentication_detail: null },
    });
    const { sent, redraw } = renderPrefs(prefs({ page: google }));
    expect(screen.getByLabelText('IMAP host')).toBeDisabled();
    expect(screen.queryByLabelText('Password')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /Sign in again/ }));
    await settle();
    expect(sent).toEqual([{ type: 'SignInAgain', account: 'a' }]);
    redraw(prefs({ page: { ...google, signing_in: true } }));
    expect(screen.getByRole('button', { name: /Sign in again/ })).toBeDisabled();
    expect(screen.getByRole('progressbar')).toBeInTheDocument();
  });

  it('answers "Save changes?" with the typed password for Save', async () => {
    const question = {
      id: 9,
      title: 'Save Changes to Carol Yahoo?',
      body: 'Unsaved changes will be lost.',
      accept_label: 'Save',
      cancel_label: 'Cancel',
      other_label: 'Discard',
      date: null,
      detail: null,
      is_destructive: false,
    };
    const { sent, redraw } = renderPrefs(prefs({ page: page() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    redraw(prefs({ page: page({ password_changed: true, can_save: true }), question }));
    const asked = screen.getByRole('alertdialog', { name: question.title });
    await userEvent.click(within(asked).getByRole('button', { name: 'Save' }));
    await settle();
    expect(sent.at(-1)).toEqual({
      type: 'AnswerLeaveAccountPage',
      page: 4,
      answer: 'save',
      passwords: { password: 'pw', smtp_password: null },
    });
  });
});
