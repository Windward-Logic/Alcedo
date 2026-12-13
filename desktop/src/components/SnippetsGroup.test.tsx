import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { Intent } from '../bindings/Intent';
import type { PreferencesDto } from '../bindings/PreferencesDto';
import type { SnippetDialogDto } from '../bindings/SnippetDialogDto';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { preferences } from '../test/preferencesFixture';
import { PreferencesDialog } from './PreferencesDialog';

// German, as Rust sends it in a German session: nothing here is drawn from
// words of the page's own.
const THANKS = '11111111-1111-1111-1111-111111111111';
const MEETING = '22222222-2222-2222-2222-222222222222';

const WITH_SNIPPETS: PreferencesDto = preferences({
  tabs: [
    { tab: 'composing', label: 'Verfassen' },
    { tab: 'accounts', label: 'Konten' },
  ],
  tab: 'composing',
  labels: { ...preferences().labels, help: 'Hilfe' },
  snippets: {
    title: 'Textbausteine',
    description: 'Aus der Werkzeugleiste einfügen.',
    help: 'snippets',
    add_label: 'Textbaustein hinzufügen',
    delete_label: 'Löschen',
    rows: [
      { snippet: THANKS, name: 'Danke', format_label: 'Nur Text' },
      { snippet: MEETING, name: 'Terminanfrage', format_label: 'HTML' },
    ],
  },
});

const EDITOR: SnippetDialogDto = {
  id: 5,
  name: 'Danke',
  format: 'plain',
  body: 'Vielen Dank.',
  error: null,
  labels: {
    title: 'Textbaustein bearbeiten',
    name: 'Name',
    format: 'Format',
    formats: [
      { format: 'plain', label: 'Nur Text' },
      { format: 'html', label: 'HTML' },
      { format: 'markdown', label: 'Markdown' },
    ],
    body: 'Text des Bausteins',
    cancel: 'Abbrechen',
    save: 'Speichern',
    close: 'Schließen',
  },
};

function draw(dto: PreferencesDto) {
  const sent: Intent[] = [];
  const submit = vi.fn((intent: Intent) => {
    sent.push(intent);
    return Promise.resolve();
  });
  const show = (next: PreferencesDto) => (
    <IpcContext.Provider value={fakeIpc().ipc}>
      <PreferencesDialog key={next.id} preferences={next} submit={submit} sendAfterBody={() => {}} fontPx={14} spellCheck={false} />
    </IpcContext.Provider>
  );
  const view = render(show(dto));
  return { sent, redraw: (next: PreferencesDto) => view.rerender(show(next)) };
}

const settle = () => act(() => Promise.resolve());
const action = (action: unknown) => ({ type: 'Preferences', id: 2, action });

describe('Snippets group', () => {
  it('lists the snippets Rust gives, with its words, and a “?”', () => {
    draw(WITH_SNIPPETS);
    expect(screen.getByRole('heading', { name: 'Textbausteine' })).toBeInTheDocument();
    expect(screen.getByText('Aus der Werkzeugleiste einfügen.')).toBeInTheDocument();
    const rows = screen.getAllByRole('button', { name: /^(Danke|Terminanfrage)/ });
    expect(rows.map((row) => row.textContent)).toEqual(['DankeNur Text', 'TerminanfrageHTML']);
    expect(screen.getByRole('button', { name: 'Textbaustein hinzufügen' })).toBeInTheDocument();
  });

  it('draws no group on a tab that has none', () => {
    draw({ ...WITH_SNIPPETS, snippets: null });
    expect(screen.queryByRole('heading', { name: 'Textbausteine' })).toBeNull();
  });

  it('asks Rust to open the editor for Add and for a row, and to delete from the trash button', async () => {
    const { sent } = draw(WITH_SNIPPETS);
    fireEvent.click(screen.getByRole('button', { name: 'Textbaustein hinzufügen' }));
    fireEvent.click(screen.getByRole('button', { name: /^Terminanfrage/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Löschen: Danke' }));
    fireEvent.click(screen.getByRole('button', { name: 'Hilfe' }));
    await settle();
    expect(sent).toEqual([
      action({ kind: 'open_snippet', snippet: null }),
      action({ kind: 'open_snippet', snippet: MEETING }),
      action({ kind: 'delete_snippet', snippet: THANKS }),
      { type: 'OpenHelp', topic: 'snippets' },
    ]);
  });
});

describe('Snippet editor', () => {
  // The window is on screen first, as it is when Add or a row is pressed.
  const open = (dialog: SnippetDialogDto = EDITOR) => {
    const drawn = draw(WITH_SNIPPETS);
    drawn.redraw({ ...WITH_SNIPPETS, snippet_dialog: dialog });
    return drawn;
  };
  const editor = () => within(screen.getByRole('dialog', { name: 'Textbaustein bearbeiten' }));

  it('starts with the snippet’s name, format and text, the name focused', () => {
    open();
    expect(editor().getByRole('textbox', { name: 'Name' })).toHaveValue('Danke');
    expect(editor().getByRole('textbox', { name: 'Name' })).toHaveFocus();
    expect(editor().getByRole('textbox', { name: 'Text des Bausteins' })).toHaveValue('Vielen Dank.');
    expect(editor().getByText('Nur Text')).toBeInTheDocument();
  });

  it('sends what is typed and the chosen format on Save', async () => {
    const { sent } = open();
    fireEvent.change(editor().getByRole('textbox', { name: 'Name' }), { target: { value: 'Vielen Dank' } });
    fireEvent.change(editor().getByRole('textbox', { name: 'Text des Bausteins' }), { target: { value: 'Danke sehr.' } });
    fireEvent.click(editor().getByRole('button', { name: /Format/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Markdown' }));
    fireEvent.click(editor().getByRole('button', { name: 'Speichern' }));
    await settle();
    expect(sent).toEqual([
      action({ kind: 'save_snippet', dialog: 5, name: 'Vielen Dank', format: 'markdown', body: 'Danke sehr.' }),
    ]);
  });

  it('closes with Cancel and with Escape, and Escape does not close the window as well', async () => {
    const { sent } = open();
    fireEvent.click(editor().getByRole('button', { name: 'Abbrechen' }));
    fireEvent.keyDown(editor().getByRole('textbox', { name: 'Name' }), { key: 'Escape' });
    await settle();
    expect(sent).toEqual([action({ kind: 'close_snippet', dialog: 5 }), action({ kind: 'close_snippet', dialog: 5 })]);
  });

  it('shows Rust’s refusal under the fields and keeps what was typed', () => {
    const { redraw } = open();
    fireEvent.change(editor().getByRole('textbox', { name: 'Name' }), { target: { value: 'Neu' } });
    redraw({ ...WITH_SNIPPETS, snippet_dialog: { ...EDITOR, error: 'Ein Textbaustein mit diesem Namen gibt es schon' } });
    expect(editor().getByRole('alert')).toHaveTextContent('Ein Textbaustein mit diesem Namen gibt es schon');
    expect(editor().getByRole('textbox', { name: 'Name' })).toHaveValue('Neu');
  });

  it('is gone when Rust sends no editor', () => {
    const { redraw } = open();
    redraw({ ...WITH_SNIPPETS, snippet_dialog: null });
    expect(screen.queryByRole('dialog', { name: 'Textbaustein bearbeiten' })).toBeNull();
  });
});
