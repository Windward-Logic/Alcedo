import type { ShortcutGroupDto } from '../bindings/ShortcutGroupDto';
import { describe, expect, it } from 'vitest';

import { draftComposer } from '../test/composerFixture';
import { contactsPane } from '../test/contactsFixture';
import { rulesDialog } from '../test/rulesFixture';
import { standardScreen } from '../test/screenFixture';
import { applyPatch, fromSnapshot, sameView } from './screen';

const screen = fromSnapshot(standardScreen.snapshot);

describe('applyPatch', () => {
  it('replaces the open message', () => {
    const result = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'Reader', reader: null } });
    expect(result.kind).toBe('applied');
    if (result.kind === 'applied') expect(result.screen.reader).toBeNull();
  });

  it('follows the list to its new view', () => {
    const list = { ...screen.list, view: { kind: 'folder' as const, id: 7 } };
    const result = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'ListChanged', list } });
    if (result.kind !== 'applied') throw new Error(result.kind);
    expect(result.screen.view).toEqual({ kind: 'folder', id: 7 });
  });

  it('keeps folder trees in account order when one is replaced', () => {
    const [first] = screen.folderTrees;
    const result = applyPatch(screen, {
      seq: screen.seq + 1,
      kind: { type: 'FolderTree', tree: { ...first!, collapsed: true } },
    });
    if (result.kind !== 'applied') throw new Error(result.kind);
    expect(result.screen.folderTrees.map((t) => t.account)).toEqual(screen.folderTrees.map((t) => t.account));
    expect(result.screen.folderTrees[0]!.collapsed).toBe(true);
  });

  it('opens and closes the Preferences window', () => {
    expect(screen.preferences).toBeNull();
    const preferences = {
      id: 1,
      labels: { title: 'Preferences', close: 'Close', back: 'Back', accounts: 'Accounts', accounts_detail: null, add_account: 'Add Account', help: 'Help', search: 'Search', no_results: 'No Results Found', no_results_detail: 'Try a different search' },
      tabs: [{ tab: 'accounts' as const, label: 'Accounts' }],
      tab: 'accounts' as const,
      groups: [],
      accounts: [],
      page: null,
      question: null,
      remove_question: null,
      toast: null,
      snippets: null,
      snippet_dialog: null,
      keyboard: null,
      search: null,
      reveal: null,
      extension_tabs: [],
      extension_groups: [],
      extension_tab: null,
      extension_focus: null,
    };
    const opened = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'Preferences', preferences } });
    if (opened.kind !== 'applied') throw new Error(opened.kind);
    expect(opened.screen.preferences).toEqual(preferences);
    const closed = applyPatch(opened.screen, { seq: screen.seq + 2, kind: { type: 'Preferences', preferences: null } });
    if (closed.kind !== 'applied') throw new Error(closed.kind);
    expect(closed.screen.preferences).toBeNull();
  });

  it('takes the Phase 5 areas from the snapshot and from their patches', () => {
    expect(screen.contacts).toEqual({ pane: null, sender: null, add_sender: null });
    expect(screen.rules).toEqual({ dialog: null, editor: null });
    expect(screen.shortcuts).toBeNull();
    expect(screen.about).toBeNull();
    expect(screen.accountPicker).toBeNull();
    const pane = contactsPane();
    const dialog = rulesDialog({ id: 2 });
    const about = {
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
    const kinds = [
      { type: 'Contacts', contacts: { pane, sender: null, add_sender: null } },
      { type: 'Rules', rules: { dialog, editor: null } },
      { type: 'Shortcuts', dialog: { title: 'Keyboard Shortcuts', close: 'Close', sections: [] as ShortcutGroupDto[] } },
      { type: 'About', dialog: about },
      { type: 'AccountPicker', picker: { current: 'a', caption: null } },
    ] as const;
    let next = screen;
    for (const kind of kinds) {
      const applied = applyPatch(next, { seq: next.seq + 1, kind });
      if (applied.kind !== 'applied') throw new Error(applied.kind);
      next = applied.screen;
    }
    expect(next.contacts.pane).toEqual(pane);
    expect(next.rules.dialog).toEqual(dialog);
    expect(next.shortcuts?.title).toBe('Keyboard Shortcuts');
    expect(next.about).toEqual(about);
    expect(next.accountPicker).toEqual({ current: 'a', caption: null });
  });

  it('reports a gap and a stale patch', () => {
    expect(applyPatch(screen, { seq: screen.seq + 2, kind: { type: 'Toasts', toasts: [] } }).kind).toBe('gap');
    expect(applyPatch(screen, { seq: screen.seq, kind: { type: 'Toasts', toasts: [] } }).kind).toBe('stale');
  });
});

describe('applyPatch: toasts and the question', () => {
  it('replaces the toasts and shows then drops the question', () => {
    const toast = { id: 1, text: 'Moved to Trash.', undo: true, undo_label: 'Undo', action_label: null, timeout_ms: 8000, window: null, message_window: null };
    const confirm = { id: 2, title: 't', body: 'b', accept_label: 'a', cancel_label: 'c', other_label: null, date: null, detail: null, is_destructive: true };
    const toasted = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'Toasts', toasts: [toast] } });
    if (toasted.kind !== 'applied') throw new Error(toasted.kind);
    const asked = applyPatch(toasted.screen, { seq: screen.seq + 2, kind: { type: 'Confirm', confirm } });
    if (asked.kind !== 'applied') throw new Error(asked.kind);
    expect([asked.screen.toasts, asked.screen.confirm]).toEqual([[toast], confirm]);
    const answered = applyPatch(asked.screen, { seq: screen.seq + 3, kind: { type: 'Confirm', confirm: null } });
    if (answered.kind !== 'applied') throw new Error(answered.kind);
    expect(answered.screen.confirm).toBeNull();
  });
});

describe('applyPatch: browser sign-in', () => {
  it('shows the sign-in of each place while it waits, then how it ended, then nothing', () => {
    expect(screen.signIns).toEqual([]);
    const banner = { place: 'banner' as const, account: 'b', state: { kind: 'waiting_for_browser' as const } };
    const adding = { place: 'add_account' as const, account: null, state: { kind: 'waiting_for_browser' as const } };
    const both = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'SignInProgress', sign_ins: [banner, adding] } });
    if (both.kind !== 'applied') throw new Error(both.kind);
    expect(both.screen.signIns).toEqual([banner, adding]);
    const failed = { ...adding, state: { kind: 'failed' as const, message: 'auth: oauth error: access_denied' } };
    const ended = applyPatch(both.screen, { seq: screen.seq + 2, kind: { type: 'SignInProgress', sign_ins: [banner, failed] } });
    if (ended.kind !== 'applied') throw new Error(ended.kind);
    expect(ended.screen.signIns).toEqual([banner, failed]);
    const away = applyPatch(ended.screen, { seq: screen.seq + 3, kind: { type: 'SignInProgress', sign_ins: [] } });
    if (away.kind !== 'applied') throw new Error(away.kind);
    expect(away.screen.signIns).toEqual([]);
  });
});

describe('applyPatch: composer windows', () => {
  const window = (at: typeof screen, id: number, composer: typeof draftComposer | null) => {
    const result = applyPatch(at, { seq: at.seq + 1, kind: { type: 'ComposerWindow', id, composer } });
    if (result.kind !== 'applied') throw new Error(result.kind);
    return result.screen;
  };

  it('adds, replaces and takes out a window, in id order, leaving the main composer', () => {
    const second = window(screen, 9, { ...draftComposer, id: 9 });
    const both = window(second, 4, { ...draftComposer, id: 4 });
    expect(both.windows.map((open) => open.id)).toEqual([4, 9]);
    const renamed = window(both, 9, { ...draftComposer, id: 9, subject: 'Lunch' });
    expect(renamed.windows.map((open) => [open.id, open.subject])).toEqual([
      [4, draftComposer.subject],
      [9, 'Lunch'],
    ]);
    const closed = window(renamed, 4, null);
    expect(closed.windows.map((open) => open.id)).toEqual([9]);
    expect(closed.composer).toBe(screen.composer);
  });
});

describe('extension views', () => {
  it('tells two extension lists apart', () => {
    expect(sameView({ kind: 'extension', id: 'a' }, { kind: 'extension', id: 'b' })).toBe(false);
    expect(sameView({ kind: 'extension', id: 'a' }, { kind: 'extension', id: 'a' })).toBe(true);
    expect(sameView({ kind: 'extension', id: 'a' }, { kind: 'folder', id: 1 })).toBe(false);
  });

  it('replaces the sidebar rows', () => {
    const rows = [{ id: 'r', extension: 'x', title: 'Related', icon: 'search', tooltip: '', unread: 2, section: null, reorderable: false }];
    const result = applyPatch(screen, { seq: screen.seq + 1, kind: { type: 'ExtensionRows', rows } });
    if (result.kind !== 'applied') throw new Error(result.kind);
    expect(result.screen.extensionRows).toEqual(rows);
  });
});
