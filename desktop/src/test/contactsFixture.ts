// The Contacts pane, its editor and the sender popover as Rust sends them,
// in German, so a test fails if the page draws words of its own. The tests
// change what they need.
import type { AddSenderDto } from '../bindings/AddSenderDto';
import type { ContactEditorDto } from '../bindings/ContactEditorDto';
import type { ContactsPaneDto } from '../bindings/ContactsPaneDto';
import type { GroupEditorDto } from '../bindings/GroupEditorDto';
import type { SenderPopoverDto } from '../bindings/SenderPopoverDto';

export function contactsPane(overrides: Partial<ContactsPaneDto> = {}): ContactsPaneDto {
  return {
    id: 1,
    title: 'Kontakte',
    back: 'Zurück',
    labels: {
      help: 'Hilfe',
      select: 'Auswählen',
      select_tooltip: 'Kontakte auswählen',
      search: 'Kontakte durchsuchen',
      show: 'Anzeigen',
      contacts: 'Kontakte',
      groups: 'Gruppen',
      add: 'Hinzufügen',
      add_contact: 'Kontakt hinzufügen',
      add_group: 'Gruppe hinzufügen',
      delete_contact: 'Kontakt löschen',
      cancel_selection: 'Abbrechen',
      cancel_selection_tooltip: 'Auswahl abbrechen',
      select_all: 'Alle auswählen',
      delete_selected: 'Löschen',
    },
    query: '',
    filters: [
      { label: 'Alle', filter: { kind: 'all' } },
      { label: 'Bestätigt', filter: { kind: 'approved' } },
      { label: 'Unbestätigt', filter: { kind: 'unapproved' } },
      { label: 'Blockiert', filter: { kind: 'blocked' } },
      { label: 'Familie', filter: { kind: 'group', group: 3 } },
    ],
    filter: 0,
    rows: [
      { id: 2, title: 'Alice', subtitle: 'alice@example.com, Familie', initials: 'A', colour: 4 },
      { id: 4, title: 'Bob', subtitle: 'Unbestätigt, bob@example.com', initials: 'B', colour: 3 },
    ],
    empty: null,
    groups: [
      { id: 1, name: 'Unbestätigt', subtitle: '1 Mitglied' },
      { id: 3, name: 'Familie', subtitle: '1 Mitglied' },
    ],
    editor: null,
    group_editor: null,
    select_enabled: true,
    selection: null,
    selected: [],
    question: null,
    ...overrides,
  };
}

export function contactEditor(overrides: Partial<ContactEditorDto> = {}): ContactEditorDto {
  return {
    id: 7,
    revision: 0,
    labels: {
      name: 'Name',
      email: 'E-Mail',
      nickname: 'Spitzname',
      organization: 'Organisation',
      notes: 'Notizen',
      remote_images: 'Externe Bilder laden',
      remote_images_detail: 'HTML-Mails von dieser Adresse laden externe Bilder automatisch.',
      save: 'Speichern',
      delete: 'Kontakt löschen',
      promote: 'In Kontakten speichern',
    },
    values: { name: 'Alice', email: 'alice@example.com', nickname: '', organization: '', notes: '' },
    email_error: false,
    can_save: false,
    contact: 2,
    message: null,
    remote_images: false,
    remote_images_enabled: true,
    can_promote: false,
    ...overrides,
  };
}

export function senderPopover(overrides: Partial<SenderPopoverDto> = {}): SenderPopoverDto {
  return {
    id: 9,
    heading: 'Dora',
    email: 'dora@example.org',
    copy: 'E-Mail-Adresse kopieren',
    send: 'Nachricht senden',
    remote_images: 'Externe Bilder immer laden',
    allow_remote_images: true,
    contact: 'Zu Kontakten hinzufügen',
    opens_contact: false,
    extension_actions: [],
    ...overrides,
  };
}

export function addSender(overrides: Partial<AddSenderDto> = {}): AddSenderDto {
  return {
    id: 10,
    title: 'Kontakt hinzufügen',
    name_label: 'Name',
    email_label: 'E-Mail',
    name: 'Dora',
    email: 'dora@example.org',
    cancel: 'Abbrechen',
    add: 'Hinzufügen',
    ...overrides,
  };
}

export function groupEditor(overrides: Partial<GroupEditorDto> = {}): GroupEditorDto {
  return {
    id: 11,
    revision: 0,
    labels: { name: 'Name', members: 'Mitglieder', save: 'Speichern', delete: 'Gruppe löschen' },
    name: 'Familie',
    members: ['Alice', 'Carol'],
    can_save: true,
    group: 3,
    message: null,
    ...overrides,
  };
}
