// A Rules dialog as Rust sends it, for page tests. German words, as Rust
// would give them with the catalogue loaded: a text the page drew itself
// would not match.
import type { RuleRowDto } from '../bindings/RuleRowDto';
import type { RuleEditorDto } from '../bindings/RuleEditorDto';
import type { RulesDialogDto } from '../bindings/RulesDialogDto';
import type { ServerRulesDto } from '../bindings/ServerRulesDto';

export const ruleRow = (id: string, name: string, over: Partial<RuleRowDto> = {}): RuleRowDto => ({
  id,
  name,
  summary: `Betreff enthält ${name}`,
  enabled: true,
  switch_label: `${name} aktivieren`,
  can_move_up: true,
  can_move_down: true,
  ...over,
});

export const RULE_ROWS = [
  ruleRow('r1', 'Rechnungen', { can_move_up: false }),
  ruleRow('r2', 'Warnungen'),
  ruleRow('r3', 'Anhänge', { enabled: false, can_move_down: false }),
];

export const rulesDialog = (over: Partial<RulesDialogDto> = {}): RulesDialogDto => ({
  id: 4,
  account: 'alice',
  title: 'Nachrichtenregeln',
  close: 'Schließen',
  help: 'Hilfe',
  accounts: {
    title: 'Konto',
    options: [
      { id: 'alice', label: 'Alice Gmail' },
      { id: 'bob', label: 'Bob Outlook' },
    ],
  },
  banner: 'Diese Regeln laufen auf diesem Rechner.',
  use_server: null,
  server: null,
  none_here: null,
  list_label: 'Nachrichtenregeln',
  rows: RULE_ROWS,
  empty: null,
  toolbar: {
    add: 'Regel hinzufügen',
    edit: 'Regel bearbeiten',
    delete: 'Regel löschen',
    move_up: 'Nach oben',
    move_down: 'Nach unten',
    run: 'Regeln ausführen',
    reorder: 'Regel verschieben',
    show_add: true,
    can_add: true,
    can_edit: true,
    can_run: true,
  },
  question: null,
  toast: null,
  ...over,
});

/** The rule editor as Rust sends it, in German: Add Rule, nothing typed. */
export const ruleEditor = (over: Partial<RuleEditorDto> = {}): RuleEditorDto => ({
  id: 7,
  title: 'Neue Regel',
  cancel: 'Abbrechen',
  save: 'Speichern',
  can_save: false,
  problem: 'Geben Sie einen Namen ein.',
  account_title: 'Konto',
  account: 'alice@gmail.com',
  name_title: 'Regelname',
  name: '',
  match_title: 'Übereinstimmung',
  match_mode: 'all',
  match_options: [
    { value: 'all', label: 'Alle Bedingungen' },
    { value: 'any', label: 'Eine Bedingung' },
  ],
  conditions: [{ key: 1, field: 'from', op: 'contains', value: '', shows_value: true }],
  field_options: [
    { value: 'from', label: 'Von' },
    { value: 'to', label: 'An' },
    { value: 'cc', label: 'Kopie' },
    { value: 'recipient', label: 'Empfänger' },
    { value: 'subject', label: 'Betreff' },
    { value: 'has_attachment', label: 'Hat Anhang' },
  ],
  op_options: [
    { value: 'contains', label: 'enthält' },
    { value: 'not_contains', label: 'enthält nicht' },
    { value: 'is', label: 'ist' },
    { value: 'is_not', label: 'ist nicht' },
    { value: 'starts_with', label: 'beginnt mit' },
    { value: 'ends_with', label: 'endet mit' },
  ],
  actions: [{ key: 2, kind: 'move_to_folder', folder: 'Ordner wählen…' }],
  action_options: [
    { value: 'move_to_folder', label: 'In Ordner verschieben' },
    { value: 'copy_to_folder', label: 'In Ordner kopieren' },
    { value: 'mark_read', label: 'Als gelesen markieren' },
    { value: 'mark_unread', label: 'Als ungelesen markieren' },
    { value: 'star', label: 'Markieren' },
    { value: 'unstar', label: 'Markierung entfernen' },
    { value: 'move_to_trash', label: 'In den Papierkorb' },
  ],
  labels: {
    conditions: 'Bedingungen',
    add_condition: 'Bedingung hinzufügen',
    actions: 'Aktionen',
    add_action: 'Aktion hinzufügen',
    field: 'Feld',
    operator: 'Operator',
    value: 'Wert',
    action: 'Aktion',
    folder: 'Ordner',
    remove: 'Entfernen',
    stop_title: 'Nach dieser Regel anhalten',
    stop_detail: 'Spätere Regeln nicht auf dieselbe Nachricht anwenden',
    also_apply: 'Auch auf Nachrichten in diesem Ordner anwenden',
  },
  stop_after: false,
  also_apply: null,
  max_chars: 1000,
  toast: null,
  ...over,
});

/** "On the server" as Rust sends it for another program's script, in German. */
export const serverRules = (over: Partial<ServerRulesDto> = {}): ServerRulesDto => ({
  title: 'Auf dem Server',
  description: 'Läuft bereits für dieses Konto. Alcedo kann sie hier nicht bearbeiten.',
  list_label: 'Serverregeln',
  rows: [
    { name: 'Belege & <b>Quittungen</b>', summary: 'Betreff enthält Beleg → Projekte/Arbeit' },
    { name: 'Verteiler', summary: 'Von enthält lists. → Als gelesen markieren' },
  ],
  other: { title: 'Andere Serverfilter', detail: '2 weitere Filter, die Alcedo nicht anzeigen kann' },
  ...over,
});

/** GNOME's "Replace server filters?", in German. */
export const replaceQuestion = {
  id: 3,
  title: 'Serverfilter ersetzen?',
  body: 'Alcedo schaltet seine eigenen Serverregeln ein.',
  accept_label: 'Ersetzen',
  cancel_label: 'Abbrechen',
  other_label: null,
  date: null,
  detail: null,
  is_destructive: true,
};
