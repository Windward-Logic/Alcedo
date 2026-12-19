import { act, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useEffect } from 'react';
import { describe, expect, it } from 'vitest';

import { App } from './App';
import { extensionRegistry } from './extension/registry';
import type { MenuDto } from './bindings/MenuDto';
import type { MenuItemDto } from './bindings/MenuItemDto';
import type { MenuSectionDto } from './bindings/MenuSectionDto';
import type { PaletteDto } from './bindings/PaletteDto';
import type { PatchKind } from './bindings/PatchKind';
import { IpcContext } from './ipc/context';
import { draftComposer } from './test/composerFixture';
import { contactsPane } from './test/contactsFixture';
import { fakeIpc } from './test/fakeIpc';
import { accountPage, preferences } from './test/preferencesFixture';
import { rulesDialog } from './test/rulesFixture';
import { standardScreen } from './test/screenFixture';

const question = {
  id: 4,
  title: 'Delete permanently?',
  body: 'This cannot be undone.',
  accept_label: 'Delete Permanently',
  cancel_label: 'Cancel',
  other_label: null,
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

const item = (action: string, label: string, more: Partial<MenuItemDto> = {}): MenuItemDto => ({
  action,
  label,
  enabled: true,
  checked: null,
  shortcut: null,
  submenu: null,
  ...more,
});

const sections = (groups: MenuItemDto[][]): MenuSectionDto[] =>
  groups.map((items) => ({ title: null, style: 'list', items }));

const menuOf = (groups: MenuItemDto[][], anchor: MenuDto['anchor'] = 'pointer'): MenuDto => ({
  anchor,
  sections: sections(groups),
  back_label: 'Back',
});

const palette: PaletteDto = {
  id: 3,
  query: '',
  title: 'Command palette',
  placeholder: 'Type a command',
  filter_label: 'Filter commands',
  empty_title: 'No matching commands',
  rows: [],
  toggle_action: 'app.command-palette',
};

const fixtureSettings = standardScreen.snapshot.settings;

const pressDelete = () => fireEvent.keyDown(document.body, { key: 'Delete' });

const ABOUT = {
  title: 'About',
  name: 'Alcedo',
  version: '1.2.3',
  close: 'Close',
  legal: 'Legal',
  back: 'Back',
  license: 'GPL-3.0-or-later',
  license_url: 'https://www.gnu.org/licenses/gpl-3.0.html',
  third_party: null,
};

describe('App', () => {
  it('runs the delete action from its key', async () => {
    const { ipc } = await renderApp();
    pressDelete();
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'win.mail-delete' }]]);
  });

  it('undoes from the toast and reports it closed', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Toasts', toasts: [{ id: 9, text: 'Moved to Trash.', undo: true, undo_label: 'Undo', action_label: null, timeout_ms: 8000, window: null, message_window: null }] });
    await userEvent.click(screen.getByRole('button', { name: 'Undo' }));
    await userEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'UndoToast', id: 9 }], [{ type: 'DismissToast', id: 9 }]]);
  });

  it('leaves the toasts about a message in its own window to that window', async () => {
    const { emit } = await renderApp();
    emit({ type: 'Toasts', toasts: [{ id: 9, text: 'Add at least one recipient', undo: false, undo_label: '', action_label: null, timeout_ms: null, window: 3, message_window: null }] });
    expect(screen.queryByText('Add at least one recipient')).toBeNull();
  });

  it('asks with Cancel focused and lets no key delete meanwhile', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Confirm', confirm: question });
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
    pressDelete();
    expect(ipc.intent).not.toHaveBeenCalled();
    await userEvent.keyboard('{Escape}');
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'AnswerConfirm', id: 4, accept: false, date: null, other: false }]]);
  });

  it('accepts only from the destructive button', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Confirm', confirm: question });
    await userEvent.keyboard('{Tab}');
    expect(screen.getByRole('button', { name: 'Delete Permanently' })).toHaveFocus();
    await userEvent.keyboard('{Enter}');
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'AnswerConfirm', id: 4, accept: true, date: null, other: false }]]);
    emit({ type: 'Confirm', confirm: null });
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('shows the row menu, runs its items and lets no key act meanwhile', async () => {
    const { ipc, emit } = await renderApp();
    emit({
      type: 'Menu',
      menu: menuOf([
        [item('win.mail-reply', 'Reply', { enabled: false })],
        [item('win.mail-archive', 'Archive'), item('win.mail-delete', 'Delete')],
      ]),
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

describe('the activity log', () => {
  const activity = standardScreen.activity.snapshot.activity!;

  it('takes the keys while it is open and closes with Escape', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Activity', activity });
    expect(screen.getByRole('dialog', { name: 'Activity' })).toBeInTheDocument();
    pressDelete();
    expect(ipc.intent).not.toHaveBeenCalled();
    await userEvent.keyboard('{Escape}');
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'CloseActivityLog' }]]);
  });

  it('opens from the sync state in the status bar through the action table', async () => {
    const { ipc } = await renderApp();
    await userEvent.click(screen.getByRole('button', { name: /Ready|Mock data/ }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'win.activity-log' }]]);
  });
});

const draft = draftComposer;

describe('the composer', () => {
  it('opens from the rail', async () => {
    const { ipc } = await renderApp();
    const rail = within(screen.getByRole('navigation', { name: 'Sections' }));
    await userEvent.click(rail.getByRole('button', { name: 'Compose' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'app.compose' }]]);
  });

  it('takes the reader’s place, and a mail covering it keeps what was typed', async () => {
    const { emit } = await renderApp();
    const reader = () => screen.queryByRole('toolbar', { name: 'Message actions' });
    emit({ type: 'Composer', composer: draft });
    expect(reader()).toBeNull();
    await userEvent.type(screen.getByRole('textbox', { name: 'Subject' }), 'Plan');

    emit({ type: 'Composer', composer: { ...draft, is_shown: false } });
    expect(reader()).not.toBeNull();
    emit({ type: 'Composer', composer: draft });

    expect(screen.getByRole('textbox', { name: 'Subject' })).toHaveValue('Plan');
  });
});

describe('a folder click while writing', () => {
  it('sends the body just typed before the folder change, in that order', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Composer', composer: draft });
    ipc.intent.mockClear();

    // Typed within the pause, so nothing has gone to Rust yet.
    fireEvent.change(screen.getByRole('textbox', { name: 'Message body' }), { target: { value: 'Last words' } });
    fireEvent.click(screen.getByRole('button', { name: 'Everything' }));
    await act(async () => {});

    expect(ipc.intent.mock.calls).toEqual([
      [{ type: 'ComposerBody', id: draft.id, body: 'Last words', format: 'plain' }],
      [{ type: 'SelectView', view: { kind: 'everything' } }],
    ]);
  });

  it('sends the body just typed before an action that may move the message', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Composer', composer: draft });
    ipc.intent.mockClear();

    fireEvent.change(screen.getByRole('textbox', { name: 'Message body' }), { target: { value: 'Last words' } });
    const rail = within(screen.getByRole('navigation', { name: 'Sections' }));
    fireEvent.click(rail.getByRole('button', { name: 'Compose' }));
    await act(async () => {});

    expect(ipc.intent.mock.calls).toEqual([
      [{ type: 'ComposerBody', id: draft.id, body: 'Last words', format: 'plain' }],
      [{ type: 'RunAction', id: 'app.compose' }],
    ]);
  });

  it('sends the body just typed before the removal of an account, in that order', async () => {
    // The removal may move the message to another account and rewrite it.
    const { ipc, emit } = await renderApp();
    emit({ type: 'Composer', composer: draft });
    const asked = { ...question, id: 3, title: 'Remove account?', accept_label: 'Remove' };
    emit({ type: 'Preferences', preferences: preferences({ page: accountPage(), remove_question: asked }) });
    ipc.intent.mockClear();

    fireEvent.change(screen.getByRole('textbox', { name: 'Message body' }), { target: { value: 'Last words' } });
    fireEvent.click(within(screen.getByRole('alertdialog', { name: 'Remove account?' })).getByRole('button', { name: 'Remove' }));
    await act(async () => {});

    expect(ipc.intent.mock.calls).toEqual([
      [{ type: 'ComposerBody', id: draft.id, body: 'Last words', format: 'plain' }],
      [{ type: 'AnswerRemoveAccount', page: 4, answer: 'remove' }],
    ]);
  });

  it('changes the folder at once when nothing is being written', async () => {
    const { ipc } = await renderApp();
    fireEvent.click(screen.getByRole('button', { name: 'Everything' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'SelectView', view: { kind: 'everything' } }]]);
  });
});

describe('the header, the main menu and the palette', () => {
  it('runs the main menu button through the action table and shows Reply and Forward for the open mail', async () => {
    const { ipc } = await renderApp();
    const toolbar = within(screen.getByRole('toolbar', { name: 'Message actions' }));
    expect(toolbar.getByRole('button', { name: 'Compose' })).toBeEnabled();
    for (const name of ['Reply', 'Forward']) {
      expect(toolbar.getByRole('button', { name })).toBeEnabled();
    }
    await userEvent.click(screen.getByRole('button', { name: 'Main Menu' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'app.main-menu' }]]);
  });

  it('opens the menu beside Reply and beside Forward', async () => {
    const { ipc } = await renderApp();
    const toolbar = within(screen.getByRole('toolbar', { name: 'Message actions' }));
    await userEvent.click(toolbar.getByRole('button', { name: 'More reply options' }));
    await userEvent.click(toolbar.getByRole('button', { name: 'More forward options' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'OpenReplyMenu' }], [{ type: 'OpenForwardMenu' }]]);
  });

  it('opens a submenu in place and goes back from it', async () => {
    const { ipc, emit } = await renderApp();
    const view = [item('app.toggle-rail', 'Show App Rail', { checked: true, shortcut: 'F9' })];
    emit({
      type: 'Menu',
      menu: menuOf([[item('submenu.view', 'View', { submenu: sections([view]) })]], 'main_button'),
    });
    await userEvent.click(screen.getByRole('menuitem', { name: 'View' }));
    expect(screen.getByRole('menuitemcheckbox', { name: /Show App Rail/ })).toHaveTextContent('F9');
    await userEvent.keyboard('{ArrowLeft}');
    expect(screen.getByRole('menuitem', { name: 'View' })).toBeInTheDocument();
    expect(ipc.intent).not.toHaveBeenCalled();
  });

  it('keeps only the keys that work anywhere while the menu is open', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Menu', menu: menuOf([[item('win.mail-archive', 'Archive')]]) });
    pressDelete();
    fireEvent.keyDown(document.body, { key: 'F10' });
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'app.main-menu' }]]);
  });

  it('closes the palette with the keys that opened it, typed in its own field', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Palette', palette });
    const field = screen.getByRole('combobox', { name: 'Filter commands' });
    expect(field).toHaveFocus();
    await userEvent.keyboard('{Control>}k{/Control}');
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'app.command-palette' }]]);
  });

  it('takes the app rail away when it is switched off', async () => {
    const { emit } = await renderApp();
    expect(screen.getByRole('navigation', { name: 'Sections' })).toBeInTheDocument();
    emit({ type: 'Settings', settings: { ...fixtureSettings, rail_visible: false } });
    expect(screen.queryByRole('navigation', { name: 'Sections' })).toBeNull();
  });

  it('hides the folder pane and keeps the main menu in reach', async () => {
    const { ipc, emit } = await renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Hide Folders' }));
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'SetSetting', change: { key: 'folders_docked', value: false } }]]);
    emit({ type: 'Settings', settings: { ...fixtureSettings, folders_docked: false } });
    expect(screen.queryByRole('complementary', { name: 'Folders' })).toBeNull();
    expect(screen.getAllByRole('button', { name: 'Main Menu' })).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Show Folders' })).toBeInTheDocument();
  });

  it('runs each button around the search field and over the message', async () => {
    const { ipc } = await renderApp();
    const bar = within(screen.getByRole('region', { name: 'Message' })).getByRole('group', { name: 'Message' });
    const press = (button: HTMLElement) => userEvent.click(button);
    await press(screen.getByRole('button', { name: 'Sync Folder' }));
    await press(screen.getByRole('button', { name: 'View Options' }));
    for (const name of ['Archive', 'Star', 'Delete']) await press(within(bar).getByRole('button', { name }));
    const runs = (id: string) => [{ type: 'RunAction', id }];
    expect(ipc.intent.mock.calls).toEqual([
      runs('win.mail-sync-folder'),
      [{ type: 'OpenViewOptions' }],
      runs('win.mail-archive'),
      runs('win.mail-star'),
      runs('win.mail-delete'),
    ]);
  });
});

describe('the sign-in banner', () => {
  const banner = {
    title: 'Bob Outlook and Carol Yahoo are offline. Sign in again to reconnect.',
    button: { label: 'Sign in to Bob Outlook', is_waiting: false },
  };
  const bob = standardScreen.snapshot.accounts[1]!;
  const notice = { account: bob.id, account_label: bob.label, message: 'Sign in again' };

  it('names the accounts, and its button asks Rust to reconnect the one it names', async () => {
    const { ipc, emit } = await renderApp();
    expect(screen.queryByRole('alert')).toBeNull();
    emit({ type: 'AuthBanner', banner });

    const shown = screen.getByRole('alert');
    expect(shown).toHaveTextContent(banner.title);
    await userEvent.click(within(shown).getByRole('button', { name: 'Sign in to Bob Outlook' }));
    expect(ipc.intent).toHaveBeenCalledWith({ type: 'ReconnectAccount' });
  });

  it('waits while the browser sign-in runs, and goes when Rust takes it down', async () => {
    const { emit } = await renderApp();
    emit({ type: 'AuthBanner', banner: { ...banner, button: { label: 'Waiting for browser…', is_waiting: true } } });
    expect(screen.getByRole('button', { name: 'Waiting for browser…' })).toBeDisabled();

    emit({ type: 'AuthBanner', banner: null });
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('has no button when the keyring must be unlocked', async () => {
    const { emit } = await renderApp();
    emit({ type: 'AuthBanner', banner: { title: 'Bob Outlook is offline because the keyring is locked.', button: null } });
    expect(within(screen.getByRole('alert')).queryByRole('button')).toBeNull();
  });

  it('marks the account in the folder pane until it signs in', async () => {
    const { emit } = await renderApp();
    emit({ type: 'AuthRequired', notices: [notice] });
    const section = screen.getByRole('region', { name: bob.label });
    expect(within(section).getByTitle('Sign-in required')).toBeInTheDocument();

    emit({ type: 'AuthRequired', notices: [] });
    expect(within(section).queryByTitle('Sign-in required')).toBeNull();
  });
});

describe('the Phase 5 areas', () => {
  it('puts the Contacts pane in the mail’s place, keeps the mail behind it, and leaves only the app-wide keys', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Contacts', contacts: { pane: contactsPane(), sender: null, add_sender: null } });
    expect(screen.getByRole('heading', { name: 'Kontakte', level: 2 })).toBeInTheDocument();
    // GNOME's pane covers the folders too.
    expect(screen.getByRole('complementary', { name: 'Folders', hidden: true })).not.toBeVisible();
    // Still mounted (a message being written keeps its text), not shown.
    expect(screen.getByRole('grid', { hidden: true })).not.toBeVisible();
    pressDelete();
    fireEvent.keyDown(document.body, { key: 'F10' });
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'app.main-menu' }]]);

    emit({ type: 'Contacts', contacts: { pane: null, sender: null, add_sender: null } });
    expect(screen.getByRole('grid')).toBeVisible();
  });

  it('lets no key act while the Rules dialog is open', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Rules', rules: { dialog: rulesDialog({ id: 1, title: 'Message Rules' }), editor: null } });
    expect(screen.getByRole('dialog', { name: 'Message Rules' })).toBeInTheDocument();
    pressDelete();
    fireEvent.keyDown(document.body, { key: 'F10' });
    expect(ipc.intent).not.toHaveBeenCalled();
  });

  it('runs an action by the key Rust sends after it changed', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Actions', actions: [{ id: 'win.mail-delete', scope: 'app', keys: [{ key: 'j', ctrl: true, shift: false, alt: false }] }] });
    pressDelete();
    expect(ipc.intent).not.toHaveBeenCalled();
    fireEvent.keyDown(document.body, { key: 'j', ctrlKey: true });
    expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'win.mail-delete' }]]);
  });

  it('lets no key act while the shortcuts dialog or About is open', async () => {
    const { ipc, emit } = await renderApp();
    emit({ type: 'Shortcuts', dialog: { title: 'Keyboard Shortcuts', close: 'Close', sections: [] } });
    pressDelete();
    emit({ type: 'Shortcuts', dialog: null });
    emit({ type: 'About', dialog: ABOUT });
    pressDelete();
    expect(ipc.intent).not.toHaveBeenCalled();
  });
});

describe('App extensions', () => {
  it('a_space_mounts_only_while_shown', async () => {
    let mounts = 0;
    let unmounts = 0;
    function Space() {
      useEffect(() => {
        mounts += 1;
        return () => {
          unmounts += 1;
        };
      }, []);
      return <p>Inside the space</p>;
    }
    extensionRegistry.install([{ name: 'a', spaces: { s: Space } }], () => {});
    try {
      const { ipc, emit } = await renderApp();
      const rail = within(screen.getByRole('navigation', { name: 'Sections' }));
      const button = { action: 'space:a:s', extension: 'a', space: 's', title: 'Space A', icon: 'calendar' } as const;
      emit({ type: 'Spaces', spaces: { spaces: [button], shown: null } });
      // On the rail after Contacts, not pressed, and nothing mounted yet.
      const names = rail.getAllByRole('button').map((element) => element.getAttribute('aria-label'));
      expect(names).toEqual(['Compose', 'Mail', 'Contacts', 'Space A']);
      expect(rail.getByRole('button', { name: 'Space A' })).not.toHaveAttribute('aria-current');
      expect(mounts).toBe(0);
      await userEvent.click(rail.getByRole('button', { name: 'Space A' }));
      expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'space:a:s' }]]);
      ipc.intent.mockClear();

      emit({ type: 'Spaces', spaces: { spaces: [button], shown: 'space:a:s' } });
      const area = screen.getByRole('main', { name: 'Space A' });
      expect(within(area).getByText('Inside the space')).toBeInTheDocument();
      expect(mounts).toBe(1);
      expect(area).toContainElement(document.activeElement as HTMLElement);
      expect(rail.getByRole('button', { name: 'Space A' })).toHaveAttribute('aria-current', 'page');
      expect(rail.getByRole('button', { name: 'Mail' })).not.toHaveAttribute('aria-current');
      // The mail stays mounted behind it, hidden, folders and all.
      expect(screen.getByRole('grid', { hidden: true })).not.toBeVisible();
      expect(screen.getByRole('complementary', { name: 'Folders', hidden: true })).not.toBeVisible();
      // Keys that act on the list do nothing; Compose still works.
      pressDelete();
      expect(ipc.intent).not.toHaveBeenCalled();
      fireEvent.keyDown(document.body, { key: 'n', ctrlKey: true });
      expect(ipc.intent.mock.calls).toEqual([[{ type: 'RunAction', id: 'app.compose' }]]);

      emit({ type: 'Spaces', spaces: { spaces: [button], shown: null } });
      expect(screen.queryByText('Inside the space')).toBeNull();
      expect(unmounts).toBe(1);
      expect(screen.getByRole('grid')).toBeVisible();
      expect(rail.getByRole('button', { name: 'Mail' })).toHaveAttribute('aria-current', 'page');
    } finally {
      extensionRegistry.install([], () => {});
    }
  });

  it('a_space_has_its_extensions_picture_on_the_rail_or_else_the_line_icon', async () => {
    extensionRegistry.install([{ name: 'a', spaceArt: { drawn: '/drawn.png' } }], () => {});
    try {
      const { emit } = await renderApp();
      const space = (id: string) =>
        ({ action: `space:a:${id}`, extension: 'a', space: id, title: id, icon: 'calendar' }) as const;
      emit({ type: 'Spaces', spaces: { spaces: [space('drawn'), space('plain')], shown: null } });
      const drawn = screen.getByRole('button', { name: 'drawn' });
      expect(drawn.querySelector('img')).toHaveAttribute('src', '/drawn.png');
      expect(drawn.querySelector('svg')).toBeNull();
      const plain = screen.getByRole('button', { name: 'plain' });
      expect(plain.querySelector('svg')).not.toBeNull();
      expect(plain.querySelector('img')).toBeNull();
    } finally {
      extensionRegistry.install([], () => {});
    }
  });

  it('overlays_mount_once_per_extension_in_the_main_window', async () => {
    const overlay = (name: string) => () => <p data-testid="overlay">{name}</p>;
    extensionRegistry.install(
      [{ name: 'a', overlays: overlay('a') }, { name: 'b', overlays: overlay('b') }, { name: 'none' }],
      () => {},
    );
    try {
      const { emit } = await renderApp();
      emit({ type: 'FocusSearch', select_all: false });
      expect(screen.getAllByTestId('overlay').map((element) => element.textContent)).toEqual(['a', 'b']);
    } finally {
      extensionRegistry.install([], () => {});
    }
  });
});
