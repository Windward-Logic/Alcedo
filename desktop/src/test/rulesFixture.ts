// A Rules dialog as Rust sends it, for page tests. German words, as Rust
// would give them with the catalogue loaded: a text the page drew itself
// would not match.
import type { RuleRowDto } from '../bindings/RuleRowDto';
import type { RulesDialogDto } from '../bindings/RulesDialogDto';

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
    can_add: false,
    can_edit: false,
    can_run: true,
  },
  question: null,
  toast: null,
  ...over,
});
