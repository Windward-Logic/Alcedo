import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { ContactsAction } from '../bindings/ContactsAction';
import type { ContactsPaneDto } from '../bindings/ContactsPaneDto';
import type { Intent } from '../bindings/Intent';
import { IpcContext } from '../ipc/context';
import { fromSnapshot } from '../state/screen';
import { addSender, contactEditor, contactsPane, groupEditor, senderPopover } from '../test/contactsFixture';
import { fakeIpc } from '../test/fakeIpc';
import { standardScreen } from '../test/screenFixture';
import { ContactsPane, contactsKeyScope } from './ContactsPane';

const closed = fromSnapshot(standardScreen.snapshot);

function show(pane: ContactsPaneDto | null) {
  const { ipc } = fakeIpc();
  const screenWith = (next: ContactsPaneDto | null) => ({
    ...closed,
    contacts: { pane: next, sender: null, add_sender: null },
  });
  const draw = (next: ContactsPaneDto | null) => (
    <IpcContext.Provider value={ipc}>
      <ContactsPane screen={screenWith(next)} send={vi.fn()} sendAfterBody={vi.fn()} runAction={vi.fn()} />
    </IpcContext.Provider>
  );
  const view = render(draw(pane));
  /** The contact actions sent, once they have gone out in order. */
  const sent = async (count: number): Promise<ContactsAction[]> => {
    await waitFor(() => expect(ipc.intent).toHaveBeenCalledTimes(count));
    return (ipc.intent.mock.calls as unknown as [Intent][]).map(([intent]) => {
      if (intent.type !== 'Contacts') throw new Error(intent.type);
      return intent.action;
    });
  };
  return { ipc, view, sent, redraw: (next: ContactsPaneDto | null) => view.rerender(draw(next)) };
}

describe('ContactsPane', () => {
  it('draws nothing while the pane is closed', () => {
    const { view } = show(null);
    expect(view.container).toBeEmptyDOMElement();
    expect(contactsKeyScope(closed.contacts)).toBe('none');
  });

  it("draws GNOME's list in Rust's words and Back sends the pane's close", async () => {
    const { sent } = show(contactsPane());
    expect(screen.getByRole('heading', { name: 'Kontakte', level: 2 })).toBeInTheDocument();
    const list = screen.getByRole('list', { name: 'Kontakte' });
    expect(within(list).getAllByRole('listitem').map((row) => row.textContent)).toEqual([
      'AAlicealice@example.com, Familie',
      'BBobUnbestätigt, bob@example.com',
    ]);
    expect(screen.getAllByText('1 Mitglied')).toHaveLength(2);
    expect(screen.getByRole('button', { name: /^Anzeigen\s*Alle/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Auswählen' })).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Zurück' }));
    expect(await sent(1)).toEqual([{ kind: 'close' }]);
  });

  it('sends the search as typed, a filter choice, and opens a row or a new contact', async () => {
    const { sent } = show(contactsPane());
    const search = screen.getByRole('textbox', { name: 'Kontakte durchsuchen' });
    expect(search).toHaveFocus();
    fireEvent.change(search, { target: { value: 'fam' } });
    fireEvent.click(screen.getByRole('button', { name: /^Anzeigen\s*Alle/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Familie' }));
    fireEvent.click(screen.getByRole('button', { name: /^Alice/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Kontakt hinzufügen' }));
    expect(await sent(4)).toEqual([
      { kind: 'search', query: 'fam' },
      { kind: 'filter', filter: { kind: 'group', group: 3 } },
      { kind: 'open_contact', contact: 2 },
      { kind: 'open_contact', contact: null },
    ]);
  });

  it("says why the list is empty, in Rust's words", () => {
    show(contactsPane({ rows: [], empty: 'Keine passenden Kontakte' }));
    expect(screen.getByText('Keine passenden Kontakte')).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Kontakte' })).toBeNull();
  });

  it('asks before a row is deleted and sends the answer', async () => {
    const { sent, redraw } = show(contactsPane());
    fireEvent.click(screen.getByRole('button', { name: 'Kontakt löschen: Bob' }));
    const question = {
      id: 12,
      title: 'Kontakt löschen?',
      body: 'Das kann nicht rückgängig gemacht werden.',
      accept_label: 'Löschen',
      cancel_label: 'Abbrechen',
      other_label: null,
      date: null,
      detail: null,
      is_destructive: true,
    };
    redraw(contactsPane({ question }));
    expect(contactsKeyScope({ pane: contactsPane({ question }), sender: null, add_sender: null })).toBe('all');
    const dialog = screen.getByRole('alertdialog', { name: 'Kontakt löschen?' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Löschen' }));
    expect(await sent(2)).toEqual([
      { kind: 'delete_contacts', contacts: [4] },
      { kind: 'answer_question', question: 12, accept: true },
    ]);
  });

  it('leaves the app-wide keys to the window, and takes them all under the popover or the add dialog', () => {
    const pane = contactsPane();
    expect(contactsKeyScope({ pane, sender: null, add_sender: null })).toBe('app');
    expect(contactsKeyScope({ pane: null, sender: senderPopover(), add_sender: null })).toBe('all');
    expect(contactsKeyScope({ pane: null, sender: null, add_sender: addSender() })).toBe('all');
  });
});

describe('ContactEditor', () => {
  it('starts from the stored values and sends each change, then Save, in order', async () => {
    const { sent, redraw } = show(contactsPane({ editor: contactEditor() }));
    const name = screen.getByRole('textbox', { name: 'Name' });
    expect(name).toHaveFocus();
    expect(screen.getByRole('button', { name: 'Speichern' })).toBeDisabled();
    fireEvent.change(screen.getByRole('textbox', { name: 'Spitzname' }), { target: { value: 'Al' } });
    redraw(contactsPane({ editor: contactEditor({ can_save: true }) }));
    // What was typed stays while Rust's answer redraws the editor.
    expect(screen.getByRole('textbox', { name: 'Spitzname' })).toHaveValue('Al');
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    expect(await sent(2)).toEqual([
      { kind: 'edit_contact', editor: 7, change: { field: 'nickname', value: 'Al' } },
      { kind: 'save_contact', editor: 7 },
    ]);
  });

  it("marks a bad address and shows Rust's refusal", () => {
    show(contactsPane({ editor: contactEditor({ email_error: true, message: 'Bereits in den Kontakten' }) }));
    expect(screen.getByRole('textbox', { name: 'E-Mail' })).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByRole('alert')).toHaveTextContent('Bereits in den Kontakten');
  });

  it('deletes the stored contact through the question, and a new one has no Delete', async () => {
    const { sent, redraw } = show(contactsPane({ editor: contactEditor() }));
    fireEvent.click(screen.getByRole('button', { name: 'Kontakt löschen' }));
    expect(await sent(1)).toEqual([{ kind: 'delete_contacts', contacts: [2] }]);
    redraw(contactsPane({ editor: contactEditor({ id: 8, contact: null }) }));
    expect(screen.queryByRole('button', { name: 'Kontakt löschen' })).toBeNull();
  });

  it('turns remote images on for the address typed, and Escape goes back to the list', async () => {
    const { sent } = show(contactsPane({ editor: contactEditor() }));
    fireEvent.click(screen.getByRole('switch', { name: 'Externe Bilder laden' }));
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Name' }), { key: 'Escape' });
    expect(await sent(2)).toEqual([
      { kind: 'set_sender_remote_images', email: 'alice@example.com', allow: true },
      { kind: 'close_contact', editor: 7 },
    ]);
  });
});

describe('Groups', () => {
  it('opens a group row, and Add group, without knowing which row is which', async () => {
    const { sent } = show(contactsPane());
    fireEvent.click(screen.getByRole('button', { name: /^Familie\s*1 Mitglied/ }));
    fireEvent.click(screen.getByRole('button', { name: /^Unbestätigt\s*1 Mitglied/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Gruppe hinzufügen' }));
    expect(await sent(3)).toEqual([
      { kind: 'open_group', group: 3 },
      { kind: 'open_group', group: 1 },
      { kind: 'open_group', group: null },
    ]);
  });

  it('draws the members to read, sends each typed name, then Save, and Delete group', async () => {
    const { sent, redraw } = show(contactsPane({ group_editor: groupEditor() }));
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveFocus();
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveValue('Familie');
    expect(screen.getByRole('heading', { name: 'Mitglieder' })).toBeInTheDocument();
    expect(screen.getAllByRole('listitem').map((item) => item.textContent)).toEqual(['Alice', 'Carol']);
    // Members are read-only: no field, no remove button for them.
    expect(screen.getAllByRole('textbox')).toHaveLength(1);
    fireEvent.change(screen.getByRole('textbox', { name: 'Name' }), { target: { value: 'Verwandte' } });
    redraw(contactsPane({ group_editor: groupEditor({ can_save: true }) }));
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveValue('Verwandte');
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    fireEvent.click(screen.getByRole('button', { name: 'Gruppe löschen' }));
    expect(await sent(3)).toEqual([
      { kind: 'edit_group_name', editor: 11, name: 'Verwandte' },
      { kind: 'save_group', editor: 11 },
      { kind: 'delete_group', group: 3 },
    ]);
  });

  it("shows Rust's reason for a refused name, with Save off, and a new group has no Delete", () => {
    show(
      contactsPane({
        group_editor: groupEditor({
          group: null,
          members: [],
          name: '',
          can_save: false,
          message: 'Der Name „Nicht zugelassen“ kann nicht verwendet werden',
        }),
      }),
    );
    expect(screen.getByRole('alert')).toHaveTextContent('Nicht zugelassen');
    expect(screen.getByRole('textbox', { name: 'Name' })).toHaveAttribute('aria-invalid', 'true');
    expect(screen.getByRole('button', { name: 'Speichern' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Gruppe löschen' })).toBeNull();
    expect(screen.queryByRole('heading', { name: 'Mitglieder' })).toBeNull();
  });

  it('Back and Escape close the group editor', async () => {
    const { sent } = show(contactsPane({ group_editor: groupEditor() }));
    fireEvent.keyDown(screen.getByRole('textbox', { name: 'Name' }), { key: 'Escape' });
    fireEvent.click(screen.getByRole('button', { name: 'Zurück' }));
    expect(await sent(2)).toEqual([
      { kind: 'close_group', editor: 11 },
      { kind: 'close_group', editor: 11 },
    ]);
  });
});

describe('Select mode', () => {
  const selecting = (selected: number[], extra: Partial<ContactsPaneDto> = {}) =>
    contactsPane({
      title: `${selected.length} ausgewählt`,
      selection: { can_delete: selected.length > 0, can_select_all: selected.length < 2 },
      selected,
      ...extra,
    });

  it('starts from Select, and the same button reads Cancel while selecting', async () => {
    const { sent, redraw } = show(contactsPane());
    fireEvent.click(screen.getByRole('button', { name: 'Auswählen' }));
    redraw(selecting([]));
    expect(screen.getByRole('heading', { name: '0 ausgewählt' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    expect(await sent(2)).toEqual([
      { kind: 'set_selecting', on: true },
      { kind: 'set_selecting', on: false },
    ]);
  });

  it('is off when no contact is shown', () => {
    show(contactsPane({ rows: [], empty: 'Keine passenden Kontakte', select_enabled: false }));
    expect(screen.getByRole('button', { name: 'Auswählen' })).toBeDisabled();
  });

  it('ticks a row instead of opening it, with no trash button, and shows what Rust says is ticked', async () => {
    const { sent } = show(selecting([4]));
    expect(screen.queryByRole('button', { name: /Kontakt löschen:/ })).toBeNull();
    const rows = screen.getAllByRole('checkbox');
    expect(rows.map((row) => row.getAttribute('aria-checked'))).toEqual(['false', 'true']);
    fireEvent.click(rows[0] as HTMLElement);
    fireEvent.click(rows[1] as HTMLElement);
    expect(await sent(2)).toEqual([
      { kind: 'toggle_selected', contact: 2 },
      { kind: 'toggle_selected', contact: 4 },
    ]);
  });

  it("draws the bar: Delete is off with nothing ticked, Select All off when all are, Escape leaves", async () => {
    const { sent, redraw } = show(selecting([]));
    expect(screen.getByRole('button', { name: 'Löschen' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Alle auswählen' }));
    redraw(selecting([2, 4]));
    expect(screen.getByRole('button', { name: 'Alle auswählen' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Löschen' }));
    fireEvent.keyDown(screen.getAllByRole('checkbox')[0] as HTMLElement, { key: 'Escape' });
    expect(await sent(3)).toEqual([
      { kind: 'select_all' },
      { kind: 'delete_selected' },
      { kind: 'set_selecting', on: false },
    ]);
  });

  it('lets a question take Escape before select mode does', async () => {
    const question = {
      id: 12,
      title: '2 Kontakte löschen?',
      body: 'Das kann nicht rückgängig gemacht werden.',
      accept_label: 'Löschen',
      cancel_label: 'Abbrechen',
      other_label: null,
      date: null,
      detail: null,
      is_destructive: true,
    };
    const { sent } = show(selecting([2, 4], { question }));
    fireEvent.keyDown(screen.getByRole('alertdialog'), { key: 'Escape' });
    expect(await sent(1)).toEqual([{ kind: 'answer_question', question: 12, accept: false }]);
  });
});

describe('Unapproved and Blocked', () => {
  it('offers Save to contacts only when Rust says so', async () => {
    const { sent, redraw } = show(contactsPane({ editor: contactEditor({ contact: 4, can_promote: true }) }));
    fireEvent.click(screen.getByRole('button', { name: 'In Kontakten speichern' }));
    expect(await sent(1)).toEqual([{ kind: 'promote_contact', contact: 4 }]);
    redraw(contactsPane({ editor: contactEditor({ contact: 4, can_promote: false }) }));
    expect(screen.queryByRole('button', { name: 'In Kontakten speichern' })).toBeNull();
  });
});
