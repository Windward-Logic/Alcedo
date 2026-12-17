import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { AccountSettingsDto } from '../bindings/AccountSettingsDto';
import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import type { SignatureDialogDto } from '../bindings/SignatureDialogDto';
import { extensionRegistry } from '../extension/registry';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { CAROL, MASK, WORK, accountPage, preferences } from '../test/preferencesFixture';
import { PreferencesDialog } from './PreferencesDialog';

const identityDialog = (over: Partial<NonNullable<AccountSettingsDto['identity_dialog']>> = {}) => ({
  id: 1,
  is_edit: false,
  name: '',
  email: '',
  labels: { title: 'From address', name: 'Name', email: 'Email', cancel: 'Cancel', accept: 'Add', close: 'Close' },
  ...over,
});

const signatureDialog = (over: Partial<SignatureDialogDto> = {}): SignatureDialogDto => ({
  id: 7,
  editor_url: 'http://alcedo-mail.localhost/compose/7',
  revision: 0,
  html: '<p>carol</p>',
  preview: 'Hi,\n-- \ncarol',
  inline_request: 0,
  inline_images: [],
  max_pasted_image_bytes: 10485760,
  toast: null,
  labels: {
    title: 'Signature',
    cancel: 'Cancel',
    save: 'Save',
    close: 'Close',
    plain_text_mail: 'Plain text mail',
    preview: 'Plain text preview',
  },
  ...over,
});

function renderPrefs(dto: PreferencesDto) {
  const sent: Intent[] = [];
  /** What went through the main window's composer first. */
  const afterBody: Intent[] = [];
  const submit = vi.fn((intent: Intent) => {
    sent.push(intent);
    return Promise.resolve();
  });
  const sendAfterBody = (intent: Intent) => afterBody.push(intent);
  const show = (next: PreferencesDto) => (
    <IpcContext.Provider value={fakeIpc().ipc}>
      <PreferencesDialog
        key={next.id}
        preferences={next}
        submit={submit}
        sendAfterBody={sendAfterBody}
        fontPx={14}
        spellCheck={false}
      />
    </IpcContext.Provider>
  );
  const view = render(show(dto));
  const redraw = (next: PreferencesDto) => view.rerender(show(next));
  return { sent, afterBody, redraw, unmount: view.unmount };
}

const removeQuestion = {
  id: 3,
  title: 'Remove account?',
  body: 'Mail for carol@yahoo.com will be deleted from this computer. The mailbox on the server is not deleted.',
  accept_label: 'Remove',
  cancel_label: 'Cancel',
  other_label: null,
  date: null,
  detail: null,
  is_destructive: true,
};

/** Lets the window's queue of intents run. */
const settle = () => act(() => Promise.resolve());

describe('PreferencesDialog', () => {
  it('lists the accounts with no tab bar for its one page', async () => {
    const { sent } = renderPrefs(preferences());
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

  it("opens help at Accounts, with Rust's word for Help", async () => {
    const dto = preferences();
    const { sent } = renderPrefs({ ...dto, labels: { ...dto.labels, help: 'Hilfe' } });
    await userEvent.click(screen.getByRole('button', { name: 'Hilfe' }));
    await settle();
    expect(sent).toEqual([{ type: 'OpenHelp', topic: 'accounts' }]);
  });

  it('says when an account must sign in again', () => {
    const [carol] = preferences().accounts;
    renderPrefs(preferences({ accounts: [{ ...carol!, subtitle: 'Sign-in required', needs_sign_in: true }] }));
    expect(screen.getByRole('button', { name: /Sign-in required/ })).toBeInTheDocument();
  });

  it('closes with Escape on the list, and goes back with Escape on a page', async () => {
    const { sent, redraw } = renderPrefs(preferences());
    await userEvent.keyboard('{Escape}');
    redraw(preferences({ page: accountPage() }));
    await userEvent.click(screen.getByLabelText('Account name'));
    await userEvent.keyboard('{Escape}');
    await settle();
    expect(sent).toEqual([
      { type: 'ClosePreferences', id: 2 },
      { type: 'LeaveAccountPage', page: 4 },
    ]);
  });

  it('shows the window toast', () => {
    renderPrefs(preferences({ toast: { number: 1, text: 'Account saved' } }));
    expect(screen.getByRole('status')).toHaveTextContent('Account saved');
  });
});

describe('AccountSettingsPage', () => {
  it('shows the hero, the rows and the saved password as the placeholder', () => {
    renderPrefs(preferences({ page: accountPage() }));
    expect(screen.getByRole('heading', { name: 'Carol Yahoo' })).toBeInTheDocument();
    expect(screen.getByText('carol@yahoo.com', { selector: '.account-hero-email' })).toBeInTheDocument();
    expect(screen.getByLabelText('Account name')).toHaveValue('Carol Yahoo');
    expect(screen.getByLabelText('Password')).toHaveValue(MASK);
    expect(screen.getByLabelText('IMAP port')).toHaveValue('993');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: /Sign in again/ })).toBeNull();
  });

  it('gives the password the keyboard, its text selected, when the sign-in banner asks', async () => {
    const { redraw } = renderPrefs(preferences({ page: accountPage({ sign_in_focus: 1 }) }));
    const input = screen.getByLabelText<HTMLInputElement>('Password');
    expect(input).toHaveFocus();
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, MASK.length]);

    await userEvent.click(screen.getByLabelText('Account name'));
    redraw(preferences({ page: accountPage({ sign_in_focus: 1, revision: 1 }) }));
    expect(input).not.toHaveFocus();
    redraw(preferences({ page: accountPage({ sign_in_focus: 2, revision: 1 }) }));
    expect(input).toHaveFocus();
  });

  it('gives the keyboard back to where it was when the window opened at the password closes', () => {
    const opener = document.createElement('button');
    document.body.append(opener);
    opener.focus();
    const view = renderPrefs(preferences({ page: accountPage({ sign_in_focus: 1 }) }));
    expect(screen.getByLabelText('Password')).toHaveFocus();
    view.unmount();
    expect(opener).toHaveFocus();
    opener.remove();
  });

  it('leaves the keyboard where it is on a page the banner did not open', () => {
    renderPrefs(preferences({ page: accountPage() }));
    expect(screen.getByLabelText('Password')).not.toHaveFocus();
  });

  it('tells Rust each row as typed, and only whether the password changed', async () => {
    const { sent } = renderPrefs(preferences({ page: accountPage() }));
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

  it('counts an emptied password field as no change, as GNOME does', async () => {
    const { sent } = renderPrefs(preferences({ page: accountPage() }));
    const field = screen.getByLabelText('Password');
    await userEvent.clear(field);
    await settle();
    expect(sent).toEqual([]);
    await userEvent.type(field, 'x');
    await userEvent.clear(field);
    await settle();
    expect(sent).toEqual([
      { type: 'EditAccountSettings', page: 4, change: { field: 'password_changed', changed: true } },
      { type: 'EditAccountSettings', page: 4, change: { field: 'password_changed', changed: false } },
    ]);
  });

  it('sends the typed password with Save, only when it was changed', async () => {
    const { sent, redraw } = renderPrefs(preferences({ page: accountPage() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    redraw(preferences({ page: accountPage({ password_changed: true, can_save: true }) }));
    await userEvent.click(screen.getByRole('button', { name: 'Save' }));
    await settle();
    expect(sent.at(-1)).toEqual({
      type: 'SaveAccountSettings',
      page: 4,
      passwords: { password: 'pw', smtp_password: null },
    });
  });

  it('puts the placeholder back when Rust resets the page after a save', async () => {
    const { redraw } = renderPrefs(preferences({ page: accountPage() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    await userEvent.type(screen.getByLabelText('Account name'), ' B');
    redraw(preferences({ page: accountPage({ revision: 1, resets: 1, display_name: 'Carol Yahoo B' }) }));
    expect(screen.getByLabelText('Password')).toHaveValue(MASK);
    expect(screen.getByLabelText('Account name')).toHaveValue('Carol Yahoo B');
  });

  it('takes the chip as Rust cut it down at a new revision, keeping the password', async () => {
    const { redraw } = renderPrefs(preferences({ page: accountPage() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    await userEvent.type(screen.getByLabelText('Chip'), 'c-y');
    redraw(preferences({ page: accountPage({ revision: 1, chip: 'CY', password_changed: true }) }));
    expect(screen.getByLabelText('Chip')).toHaveValue('CY');
    expect(screen.getByLabelText('Password')).toHaveValue('pw');
  });

  it('chooses a chip colour from the palette or as typed', async () => {
    const { sent } = renderPrefs(preferences({ page: accountPage() }));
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
      preferences({
        page: accountPage({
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
    const google = accountPage({
      account: 'a',
      is_browser_sign_in: true,
      hosts_editable: false,
      labels: { ...accountPage().labels, authentication_detail: null },
    });
    const { sent, redraw } = renderPrefs(preferences({ page: google }));
    expect(screen.getByLabelText('IMAP host')).toBeDisabled();
    expect(screen.queryByLabelText('Password')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /Sign in again/ }));
    await settle();
    expect(sent).toEqual([{ type: 'SignInAgain', account: 'a' }]);
    redraw(preferences({ page: { ...google, signing_in: true } }));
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
    const { sent, redraw } = renderPrefs(preferences({ page: accountPage() }));
    await userEvent.clear(screen.getByLabelText('Password'));
    await userEvent.type(screen.getByLabelText('Password'), 'pw');
    redraw(preferences({ page: accountPage({ password_changed: true, can_save: true }), question }));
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

  describe('Remove Account', () => {
    it('is the last row, alone in its group after Save, and asks first', async () => {
      const { sent, afterBody } = renderPrefs(preferences({ page: accountPage() }));
      const remove = screen.getByRole('button', { name: 'Remove Account' });
      const groups = Array.from(document.querySelectorAll('.prefs-page > .prefs-group'));
      expect(groups.at(-1)).toBe(remove.closest('.prefs-group'));
      expect(groups.at(-1)?.querySelectorAll('button')).toHaveLength(1);
      expect(within(groups.at(-2) as HTMLElement).getByRole('button', { name: 'Save' })).toBeInTheDocument();
      expect(remove).toHaveClass('destructive');

      await userEvent.click(remove);
      await settle();
      expect(sent).toEqual([{ type: 'AskRemoveAccount', page: 4 }]);
      expect(afterBody).toEqual([]);
    });

    it('shows GNOME\'s question with Cancel first and a red Remove', () => {
      // The question comes over a page already on screen.
      const { redraw } = renderPrefs(preferences({ page: accountPage() }));
      redraw(preferences({ page: accountPage(), remove_question: removeQuestion }));
      const asked = screen.getByRole('alertdialog', { name: 'Remove account?' });
      expect(asked).toHaveTextContent(removeQuestion.body);
      expect(within(asked).getByRole('button', { name: 'Cancel' })).toHaveFocus();
      expect(within(asked).getByRole('button', { name: 'Remove' })).toHaveClass('destructive');
      expect(within(asked).queryByRole('button', { name: 'Discard' })).toBeNull();
    });

    it('sends Remove after the body being written, and Cancel in the window\'s own order', async () => {
      const { sent, afterBody, redraw } = renderPrefs(preferences({ page: accountPage(), remove_question: removeQuestion }));
      await userEvent.click(screen.getByRole('button', { name: 'Remove' }));
      await settle();
      expect(afterBody).toEqual([{ type: 'AnswerRemoveAccount', page: 4, answer: 'remove' }]);
      expect(sent).toEqual([]);

      redraw(preferences({ page: accountPage(), remove_question: { ...removeQuestion, id: 4 } }));
      await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      await settle();
      expect(sent).toEqual([{ type: 'AnswerRemoveAccount', page: 4, answer: 'cancel' }]);
    });

    it('Escape on the question is Cancel and leaves the page where it is', async () => {
      const { sent, afterBody, redraw } = renderPrefs(preferences({ page: accountPage() }));
      redraw(preferences({ page: accountPage(), remove_question: removeQuestion }));
      await userEvent.keyboard('{Escape}');
      await settle();
      expect(sent).toEqual([{ type: 'AnswerRemoveAccount', page: 4, answer: 'cancel' }]);
      expect(afterBody).toEqual([]);
    });
  });

  describe('From addresses and the signature', () => {
    it('opens help at From addresses (Phase 4 open item 9)', async () => {
      const dto = preferences({ page: accountPage() });
      const { sent } = renderPrefs({ ...dto, labels: { ...dto.labels, help: 'Hilfe' } });
      await userEvent.click(screen.getByRole('button', { name: 'Hilfe' }));
      await settle();
      expect(sent).toEqual([{ type: 'OpenHelp', topic: 'identities' }]);
    });

    it('opens, adds and deletes From addresses, asking nothing, as GNOME does', async () => {
      const { sent } = renderPrefs(preferences({ page: accountPage() }));
      await userEvent.click(screen.getByRole('button', { name: 'From address carol.work@yahoo.com' }));
      await userEvent.click(screen.getByRole('button', { name: 'Delete' }));
      await userEvent.click(screen.getByRole('button', { name: 'Add Address' }));
      await settle();
      expect(sent).toEqual([
        { type: 'OpenIdentityDialog', page: 4, identity: WORK },
        { type: 'DeleteIdentity', page: 4, identity: WORK },
        { type: 'OpenIdentityDialog', page: 4, identity: null },
      ]);
    });

    it('tells Rust the switch and the catch-all domains as typed', async () => {
      const { sent } = renderPrefs(preferences({ page: accountPage() }));
      await userEvent.click(screen.getByRole('switch', { name: 'Send from the saved address itself' }));
      await userEvent.type(screen.getByLabelText('Catch-all domains (comma separated)'), 'a');
      await settle();
      expect(sent).toEqual([
        { type: 'EditFromAddresses', page: 4, change: { field: 'same_domain_sender', on: false } },
        { type: 'EditFromAddresses', page: 4, change: { field: 'catch_all_domains', value: 'a' } },
      ]);
    });

    it('puts the keyboard in Email for a new address, and Enter adds it', async () => {
      const { sent, redraw } = renderPrefs(preferences({ page: accountPage() }));
      redraw(preferences({ page: accountPage({ identity_dialog: identityDialog() }) }));
      const asked = screen.getByRole('dialog', { name: 'From address' });
      expect(within(asked).getByLabelText('Email')).toHaveFocus();
      await userEvent.keyboard('carol.home@yahoo.com{Enter}');
      await settle();
      expect(sent).toEqual([
        { type: 'SaveIdentity', page: 4, dialog: 1, name: '', email: 'carol.home@yahoo.com' },
      ]);
    });

    it('puts the keyboard in Name for an address the account has, and Escape closes only the dialog', async () => {
      const editing = identityDialog({ is_edit: true, name: 'Carol at Work', email: 'carol.work@yahoo.com' });
      const { sent, redraw } = renderPrefs(preferences({ page: accountPage() }));
      redraw(preferences({ page: accountPage({ identity_dialog: editing }) }));
      expect(screen.getByLabelText('Name')).toHaveFocus();
      await userEvent.keyboard('{Escape}');
      await settle();
      expect(sent).toEqual([{ type: 'CloseIdentityDialog', page: 4 }]);
    });

    it('shows the signature and opens its dialog from the row or the pencil', async () => {
      const { sent } = renderPrefs(preferences({ page: accountPage({ signature: 'carol at home' }) }));
      expect(screen.getByText('carol at home')).toBeInTheDocument();
      await userEvent.click(screen.getByRole('button', { name: /^Signature/ }));
      await userEvent.click(screen.getByRole('button', { name: 'Edit' }));
      await settle();
      expect(sent).toEqual([
        { type: 'OpenSignatureDialog', page: 4 },
        { type: 'OpenSignatureDialog', page: 4 },
      ]);
    });

    it('shows the plain text preview Rust made, and Cancel sends nothing else', async () => {
      const { sent } = renderPrefs(preferences({ page: accountPage({ signature_dialog: signatureDialog() }) }));
      const asked = screen.getByRole('dialog', { name: 'Signature' });
      expect(within(asked).getByLabelText('Plain text preview').textContent).toBe('Hi,\n-- \ncarol');
      await userEvent.click(within(asked).getByRole('button', { name: 'Cancel' }));
      await settle();
      expect(sent).toEqual([{ type: 'CloseSignatureDialog', dialog: 7 }]);
    });
  });
});

describe('PreferencesDialog extension tabs', () => {
  const tab = { id: 'x:main', extension: 'x', page: 'main', title: 'Pro', icon: 'lock' };
  const shown = () => preferences({ tabs: [{ tab: 'general', label: 'General' }], tab: 'general', extension_tabs: [tab], extension_tab: 'x:main' });
  const open = (dto: PreferencesDto) =>
    render(
      <IpcContext.Provider value={fakeIpc().ipc}>
        <PreferencesDialog preferences={dto} submit={vi.fn(async () => {})} sendAfterBody={vi.fn()} fontPx={14} spellCheck={false} />
      </IpcContext.Provider>,
    );

  it('extension_tab_mounts_the_registered_component', async () => {
    const submit = vi.fn(async () => {});
    extensionRegistry.install([{ name: 'x', preferencesPages: { main: () => <p>Unlocked</p> } }], () => {});
    render(
      <IpcContext.Provider value={fakeIpc().ipc}>
        <PreferencesDialog preferences={shown()} submit={submit} sendAfterBody={vi.fn()} fontPx={14} spellCheck={false} />
      </IpcContext.Provider>,
    );
    expect(screen.getByText('Unlocked')).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Pro' })).toHaveAttribute('aria-selected', 'true');
    await userEvent.click(screen.getByRole('tab', { name: 'General' }));
    expect(submit).toHaveBeenCalledWith({ type: 'Preferences', id: 2, action: { kind: 'show_tab', tab: 'general' } });
  });

  it('an_unregistered_extension_tab_shows_nothing', () => {
    extensionRegistry.install([], () => {});
    open(shown());
    expect(document.querySelector('.extension-page')).toBeNull();
    expect(screen.getByRole('tab', { name: 'Pro' })).toBeInTheDocument();
  });

  it('asks Rust for an extension tab when it is pressed', async () => {
    const submit = vi.fn(async () => {});
    render(
      <IpcContext.Provider value={fakeIpc().ipc}>
        <PreferencesDialog
          preferences={{ ...shown(), extension_tab: null }}
          submit={submit}
          sendAfterBody={vi.fn()}
          fontPx={14}
          spellCheck={false}
        />
      </IpcContext.Provider>,
    );
    await userEvent.click(screen.getByRole('tab', { name: 'Pro' }));
    expect(submit).toHaveBeenCalledWith({ type: 'Preferences', id: 2, action: { kind: 'show_extension_tab', id: 'x:main' } });
  });
});

describe('PreferencesDialog extension groups', () => {
  const general = (groups: PreferencesDto['extension_groups']) =>
    preferences({ tabs: [{ tab: 'general', label: 'General' }], tab: 'general', extension_groups: groups });

  it('preferences_group_mounts_only_when_listed', () => {
    extensionRegistry.install(
      [{ name: 'x', preferencesGroups: { listed: () => <p>Listed group</p>, other: () => <p>Other group</p> } }],
      () => {},
    );
    const draw = (dto: PreferencesDto) => (
      <IpcContext.Provider value={fakeIpc().ipc}>
        <PreferencesDialog preferences={dto} submit={vi.fn(async () => {})} sendAfterBody={vi.fn()} fontPx={14} spellCheck={false} />
      </IpcContext.Provider>
    );
    const { rerender } = render(draw(general([])));
    expect(screen.queryByText('Listed group')).toBeNull();

    rerender(draw(general([{ id: 'x:listed', extension: 'x', group: 'listed' }])));
    expect(screen.getByText('Listed group')).toBeInTheDocument();
    expect(screen.queryByText('Other group')).toBeNull();
    extensionRegistry.install([], () => {});
  });

  it('extension_groups_mount_on_the_composing_tab', () => {
    extensionRegistry.install([{ name: 'x', preferencesGroups: { composing: () => <p>Composing group</p> } }], () => {});
    const composing = preferences({
      tabs: [{ tab: 'composing', label: 'Composing' }],
      tab: 'composing',
      extension_groups: [{ id: 'x:composing', extension: 'x', group: 'composing' }],
    });
    render(
      <IpcContext.Provider value={fakeIpc().ipc}>
        <PreferencesDialog preferences={composing} submit={vi.fn(async () => {})} sendAfterBody={vi.fn()} fontPx={14} spellCheck={false} />
      </IpcContext.Provider>,
    );
    expect(screen.getByText('Composing group')).toBeInTheDocument();
    extensionRegistry.install([], () => {});
  });
});
