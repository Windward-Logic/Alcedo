import { act, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { Intent } from '../bindings/Intent';
import type { KeyboardTabDto } from '../bindings/KeyboardTabDto';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import { extensionRegistry } from '../extension/registry';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { preferences } from '../test/preferencesFixture';
import { PreferencesDialog } from './PreferencesDialog';

// German words, as Rust sends them: nothing here may be English the page wrote.
const keyboard = (over: Partial<KeyboardTabDto> = {}): KeyboardTabDto => ({
  groups: [
    {
      title: 'E-Mail',
      description: 'Befehl wählen, um sein Tastenkürzel zu ändern.',
      help: 'keyboard',
      rows: [
        {
          action: 'win.mail-reply',
          title: 'Antworten',
          subtitle: null,
          keys: ['Strg', 'R'],
        },
        {
          action: 'list.win.mail-reply',
          title: 'Antworten',
          subtitle: 'Wenn die Nachrichtenliste fokussiert ist',
          keys: ['R'],
        },
      ],
    },
  ],
  restore: 'Standard wiederherstellen',
  capture: null,
  restore_question: null,
  ...over,
});

const capture = {
  action: 'win.mail-reply',
  title: 'Tastenkürzel festlegen',
  body: 'Neues Tastenkürzel für Antworten drücken.',
  cancel: 'Abbrechen',
  conflict: null,
};

function renderPrefs(dto: PreferencesDto) {
  const sent: Intent[] = [];
  const submit = vi.fn((intent: Intent) => {
    sent.push(intent);
    return Promise.resolve();
  });
  const show = (next: PreferencesDto) => (
    <IpcContext.Provider value={fakeIpc().ipc}>
      <PreferencesDialog
        key={next.id}
        preferences={next}
        submit={submit}
        sendAfterBody={() => {}}
        fontPx={14}
        spellCheck={false}
      />
    </IpcContext.Provider>
  );
  const view = render(show(dto));
  const redraw = (next: PreferencesDto) => view.rerender(show(next));
  /** The actions sent, settled. */
  const actions = async () => {
    await act(async () => {});
    return sent.flatMap((intent) => (intent.type === 'Preferences' ? [intent.action] : []));
  };
  return { sent, actions, redraw };
}

const onKeyboard = (over: Partial<KeyboardTabDto> = {}) =>
  preferences({
    tabs: [
      { tab: 'general', label: 'Allgemein' },
      { tab: 'keyboard', label: 'Tastatur' },
    ],
    tab: 'keyboard',
    keyboard: keyboard(over),
  });

describe('the Keyboard tab', () => {
  it('lists Rust’s rows with their keys, and a row asks for a new key', async () => {
    const { actions } = renderPrefs(onKeyboard());
    expect(screen.getByRole('heading', { name: 'E-Mail' })).toBeTruthy();
    const rows = screen.getAllByRole('button', { name: /Antworten/ });
    expect(rows.map((row) => row.textContent)).toEqual(['AntwortenStrg+R', 'AntwortenWenn die Nachrichtenliste fokussiert istR']);
    await userEvent.click(rows[1]!);
    expect(await actions()).toEqual([{ kind: 'capture_shortcut', action: 'list.win.mail-reply' }]);
  });

  it('sends every key pressed in "Set shortcut" to Rust as pressed, and nothing else acts on it', async () => {
    const { actions } = renderPrefs(onKeyboard({ capture }));
    const dialog = screen.getByRole('alertdialog', {
      name: 'Tastenkürzel festlegen',
    });
    for (const press of [
      { key: 'Enter' },
      { key: ' ' },
      { key: 'Tab' },
      { key: 'Escape', ctrlKey: true },
      { key: 'q', ctrlKey: true },
      { key: 'J', ctrlKey: true, shiftKey: true },
      { key: 'r', metaKey: true },
    ]) {
      fireEvent.keyDown(dialog, press);
    }
    fireEvent.keyDown(dialog, { key: 'j', repeat: true });
    const keys = (await actions()).map((action) => (action.kind === 'captured_key' ? action.key : action.kind));
    expect(keys).toEqual([
      { key: 'Enter', ctrl: false, shift: false, alt: false, meta: false },
      { key: ' ', ctrl: false, shift: false, alt: false, meta: false },
      { key: 'Tab', ctrl: false, shift: false, alt: false, meta: false },
      { key: 'Escape', ctrl: true, shift: false, alt: false, meta: false },
      { key: 'q', ctrl: true, shift: false, alt: false, meta: false },
      { key: 'J', ctrl: true, shift: true, alt: false, meta: false },
      { key: 'r', ctrl: false, shift: false, alt: false, meta: true },
    ]);
    // Enter did not press Cancel, and Escape did not close the window.
    expect(screen.getByRole('alertdialog')).toBeTruthy();
  });

  it('says why a key was refused, and Cancel closes the question', async () => {
    const { actions } = renderPrefs(
      onKeyboard({
        capture: {
          ...capture,
          conflict: 'Wird schon von Allen antworten verwendet.',
        },
      }),
    );
    expect(screen.getByRole('alert').textContent).toBe('Wird schon von Allen antworten verwendet.');
    await userEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    expect(await actions()).toEqual([{ kind: 'cancel_capture' }]);
  });

  it('asks before restoring the defaults, and sends the answer', async () => {
    const { actions, redraw } = renderPrefs(onKeyboard());
    await userEvent.click(screen.getByRole('button', { name: 'Standard wiederherstellen' }));
    expect(await actions()).toEqual([{ kind: 'restore_shortcuts' }]);
    redraw(
      onKeyboard({
        restore_question: {
          id: 4,
          title: 'Standardkürzel wiederherstellen?',
          body: 'Alle eigenen Tastenkürzel werden zurückgesetzt.',
          accept_label: 'Wiederherstellen',
          cancel_label: 'Abbrechen',
          other_label: null,
          date: null,
          detail: null,
          is_destructive: true,
        },
      }),
    );
    const question = within(
      screen.getByRole('alertdialog', {
        name: 'Standardkürzel wiederherstellen?',
      }),
    );
    await userEvent.click(question.getByRole('button', { name: 'Wiederherstellen' }));
    expect((await actions()).at(-1)).toEqual({
      kind: 'answer_question',
      question: 4,
      accept: true,
    });
  });
});

const searchLabels = {
  search: 'Suchen',
  no_results: 'Keine Ergebnisse gefunden',
  no_results_detail: 'Versuchen Sie eine andere Suche',
};

describe('the Preferences search', () => {
  const withLabels = (over: Partial<PreferencesDto> = {}) => {
    const base = preferences(over);
    return { ...base, labels: { ...base.labels, ...searchLabels } };
  };

  it('opens with its button or Ctrl+F, sends the text, and Escape ends it before closing the window', async () => {
    const { actions, sent } = renderPrefs(withLabels());
    await userEvent.click(screen.getByRole('button', { name: 'Suchen' }));
    const field = screen.getByRole('searchbox', { name: 'Suchen' });
    expect(document.activeElement).toBe(field);
    await userEvent.type(field, 'ab');
    expect(await actions()).toEqual([
      { kind: 'search', query: 'a' },
      { kind: 'search', query: 'ab' },
    ]);
    fireEvent.keyDown(field, { key: 'Escape' });
    expect(screen.queryByRole('searchbox')).toBeNull();
    expect((await actions()).at(-1)).toEqual({ kind: 'search', query: '' });
    expect(sent.some((intent) => intent.type === 'ClosePreferences')).toBe(false);

    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'f', ctrlKey: true });
    expect(document.activeElement).toBe(screen.getByRole('searchbox'));
  });

  it('shows Rust’s results in place of the tab and its bar, and opens one', async () => {
    const { actions } = renderPrefs(
      withLabels({
        tabs: [
          { tab: 'general', label: 'Allgemein' },
          { tab: 'accounts', label: 'Konten' },
        ],
        search: {
          query: 'bild',
          results: [
            {
              title: 'Typische eingebettete Bilder',
              path: 'Verfassen → Nachrichten',
            },
            {
              title: 'Externe Bilder laden',
              path: 'Datenschutz → Eingehende E-Mails',
            },
          ],
        },
      }),
    );
    expect(screen.queryByRole('tablist')).toBeNull();
    const second = screen.getByRole('button', { name: /Externe Bilder laden/ });
    expect(second.textContent).toBe('Externe Bilder ladenDatenschutz → Eingehende E-Mails');
    await userEvent.click(second);
    expect(await actions()).toEqual([{ kind: 'open_search_result', result: 1 }]);
  });

  it('says when nothing is found', () => {
    renderPrefs(withLabels({ search: { query: 'zzz', results: [] } }));
    const empty = screen.getByRole('status');
    expect(empty.textContent).toBe('Keine Ergebnisse gefundenVersuchen Sie eine andere Suche');
  });

  it('scrolls to the row a result opened and gives it the keyboard', () => {
    const scrolled = vi.fn();
    Element.prototype.scrollIntoView = scrolled;
    const { redraw } = renderPrefs(onKeyboard());
    redraw({
      ...onKeyboard(),
      reveal: {
        number: 1,
        target: { kind: 'shortcut', action: 'list.win.mail-reply' },
      },
    });
    const row = screen.getAllByRole('button', { name: /Antworten/ })[1];
    expect(document.activeElement).toBe(row);
    expect(scrolled).toHaveBeenCalledTimes(1);
    // The same reveal again does not move the keyboard.
    (document.activeElement as HTMLElement).blur();
    redraw({
      ...onKeyboard(),
      reveal: {
        number: 1,
        target: { kind: 'shortcut', action: 'list.win.mail-reply' },
      },
    });
    expect(scrolled).toHaveBeenCalledTimes(1);
  });

  it('scrolls to a snippet a result opened, in the Snippets group after the tab’s groups', () => {
    Element.prototype.scrollIntoView = vi.fn();
    const composing = preferences({
      tabs: [{ tab: 'composing', label: 'Verfassen' }],
      tab: 'composing',
      groups: [],
      snippets: {
        title: 'Textbausteine',
        description: 'Einfügen aus der Werkzeugleiste.',
        help: 'snippets',
        add_label: 'Textbaustein hinzufügen',
        delete_label: 'Löschen',
        rows: [
          { snippet: 's1', name: 'Danke', format_label: 'Klartext' },
          { snippet: 's2', name: 'Abwesend', format_label: 'Klartext' },
        ],
      },
    });
    const { redraw } = renderPrefs(composing);
    redraw({ ...composing, reveal: { number: 1, target: { kind: 'snippet', snippet: 's2' } } });
    expect(document.activeElement?.textContent).toBe('AbwesendKlartext');
    redraw({ ...composing, reveal: { number: 2, target: { kind: 'add_snippet' } } });
    expect(document.activeElement?.textContent).toContain('Textbaustein hinzufügen');
  });

  it('the_snippet_jump_finds_the_snippets_group_wherever_it_is', () => {
    Element.prototype.scrollIntoView = vi.fn();
    // An extension's group is drawn after the Snippets group, so the Snippets
    // group is not the page's last: the jump must still land in it.
    extensionRegistry.install([{ name: 'x', preferencesGroups: { g: () => <section className="prefs-group"><div className="boxed-list"><button type="button">Fremd</button></div></section> } }], () => {});
    const composing = preferences({
      tabs: [{ tab: 'composing', label: 'Verfassen' }],
      tab: 'composing',
      groups: [],
      extension_groups: [{ id: 'x:g', extension: 'x', group: 'g' }],
      snippets: {
        title: 'Textbausteine',
        description: 'Einfügen aus der Werkzeugleiste.',
        help: 'snippets',
        add_label: 'Textbaustein hinzufügen',
        delete_label: 'Löschen',
        rows: [{ snippet: 's1', name: 'Danke', format_label: 'Klartext' }],
      },
    });
    const { redraw } = renderPrefs(composing);
    expect(screen.getByText('Fremd')).toBeInTheDocument();
    redraw({ ...composing, reveal: { number: 1, target: { kind: 'snippet', snippet: 's1' } } });
    expect(document.activeElement?.textContent).toBe('DankeKlartext');
    redraw({ ...composing, reveal: { number: 2, target: { kind: 'add_snippet' } } });
    expect(document.activeElement?.textContent).toContain('Textbaustein hinzufügen');
    extensionRegistry.install([], () => {});
  });
});
