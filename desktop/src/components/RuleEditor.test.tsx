import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { Intent } from '../bindings/Intent';
import type { RuleEditorDto } from '../bindings/RuleEditorDto';
import type { RulesAction } from '../bindings/RulesAction';
import { IpcContext } from '../ipc/context';
import { fromSnapshot } from '../state/screen';
import { fakeIpc } from '../test/fakeIpc';
import { ruleEditor, rulesDialog } from '../test/rulesFixture';
import { standardScreen } from '../test/screenFixture';
import { RulesDialog, rulesKeyScope } from './RulesDialog';

const closed = fromSnapshot(standardScreen.snapshot);

function renderEditor(editor: RuleEditorDto = ruleEditor(), withDialog = false) {
  const { ipc } = fakeIpc();
  const dialogSend = vi.fn();
  const draw = (next: RuleEditorDto) => (
    <IpcContext.Provider value={ipc}>
      <RulesDialog
        screen={{ ...closed, rules: { dialog: withDialog ? rulesDialog() : null, editor: next } }}
        send={dialogSend}
        sendAfterBody={vi.fn()}
        runAction={vi.fn()}
      />
    </IpcContext.Provider>
  );
  const view = render(draw(editor));
  const sent = async (count: number): Promise<RulesAction[]> => {
    await waitFor(() => expect(ipc.intent).toHaveBeenCalledTimes(count));
    return (ipc.intent.mock.calls as unknown as [Intent][]).map(([intent]) => {
      if (intent.type !== 'Rules') throw new Error(intent.type);
      return intent.action;
    });
  };
  return { ipc, sent, redraw: (next: RuleEditorDto) => view.rerender(draw(next)) };
}

describe('RuleEditor', () => {
  it('draws Rust’s words: the account, the name, Match and one row of each', () => {
    renderEditor();
    const dialog = screen.getByRole('dialog', { name: 'Neue Regel' });
    expect(dialog).toBeInTheDocument();
    expect(screen.getByText('alice@gmail.com')).toBeInTheDocument();
    expect(screen.getByLabelText('Regelname')).toHaveFocus();
    expect(screen.getByRole('button', { name: /Übereinstimmung/ })).toHaveTextContent('Alle Bedingungen');
    expect(screen.getByRole('combobox', { name: 'Feld' })).toHaveValue('from');
    expect(screen.getByRole('combobox', { name: 'Operator' })).toHaveValue('contains');
    expect(screen.getByRole('textbox', { name: 'Wert' })).toHaveAttribute('placeholder', 'Wert');
    expect(screen.getByRole('combobox', { name: 'Aktion' })).toHaveValue('move_to_folder');
    expect(screen.getByRole('button', { name: 'Ordner wählen…' })).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: 'Nach dieser Regel anhalten' })).toHaveAttribute('aria-checked', 'false');
    // "Also apply" only for a rule made from a message.
    expect(screen.queryByRole('switch', { name: 'Auch auf Nachrichten in diesem Ordner anwenden' })).toBeNull();
    expect(rulesKeyScope({ dialog: null, editor: ruleEditor() })).toBe('all');
  });

  it('Save is off with Rust’s reason as its tooltip, and on when Rust says so', () => {
    const { redraw } = renderEditor();
    const save = screen.getByRole('button', { name: 'Speichern' });
    expect(save).toBeDisabled();
    expect(save).toHaveAttribute('title', 'Geben Sie einen Namen ein.');
    redraw(ruleEditor({ can_save: true, problem: null }));
    expect(save).toBeEnabled();
    expect(save).not.toHaveAttribute('title');
  });

  it('sends each change as it happens, and Save after them', async () => {
    const { sent } = renderEditor(ruleEditor({ can_save: true, problem: null }));
    fireEvent.change(screen.getByLabelText('Regelname'), { target: { value: 'Newsletter' } });
    fireEvent.change(screen.getByRole('combobox', { name: 'Feld' }), { target: { value: 'subject' } });
    fireEvent.change(screen.getByRole('combobox', { name: 'Operator' }), { target: { value: 'starts_with' } });
    fireEvent.change(screen.getByRole('textbox', { name: 'Wert' }), { target: { value: 'Woche' } });
    fireEvent.change(screen.getByRole('combobox', { name: 'Aktion' }), { target: { value: 'star' } });
    fireEvent.click(screen.getByRole('switch', { name: 'Nach dieser Regel anhalten' }));
    fireEvent.click(screen.getByRole('button', { name: 'Speichern' }));
    const edit = (change: object) => ({ kind: 'edit_rule', editor: 7, change });
    expect(await sent(7)).toEqual([
      edit({ change: 'name', value: 'Newsletter' }),
      edit({ change: 'condition_field', index: 0, field: 'subject' }),
      edit({ change: 'condition_op', index: 0, op: 'starts_with' }),
      edit({ change: 'condition_value', index: 0, value: 'Woche' }),
      edit({ change: 'action_kind', index: 0, kind: 'star' }),
      edit({ change: 'stop_after', on: true }),
      { kind: 'save_rule', editor: 7 },
    ]);
  });

  it('Enter in a field asks Rust to save even while Save is off, so the reason shows', async () => {
    const { sent, redraw } = renderEditor();
    fireEvent.submit(screen.getByLabelText('Regelname'));
    expect(await sent(1)).toEqual([{ kind: 'save_rule', editor: 7 }]);
    redraw(ruleEditor({ toast: { number: 1, text: 'Geben Sie einen Namen ein.' } }));
    expect(screen.getByRole('status')).toHaveTextContent('Geben Sie einen Namen ein.');
  });

  it('adds and removes rows by their place, and opens the folder picker for a row', async () => {
    const { sent } = renderEditor(
      ruleEditor({
        actions: [
          { key: 2, kind: 'star', folder: null },
          { key: 3, kind: 'copy_to_folder', folder: 'Arbeit' },
        ],
      }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Bedingung hinzufügen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Aktion hinzufügen' }));
    fireEvent.click(screen.getByRole('button', { name: 'Arbeit' }));
    const removes = screen.getAllByRole('button', { name: 'Entfernen' });
    fireEvent.click(removes[2]!);
    fireEvent.click(removes[0]!);
    const edit = (change: object) => ({ kind: 'edit_rule', editor: 7, change });
    expect(await sent(5)).toEqual([
      edit({ change: 'add_condition' }),
      edit({ change: 'add_action' }),
      { kind: 'choose_rule_folder', editor: 7, action: 1 },
      edit({ change: 'remove_action', index: 1 }),
      edit({ change: 'remove_condition', index: 0 }),
    ]);
  });

  it('"Has attachment" hides the operator and the value', () => {
    renderEditor(
      ruleEditor({ conditions: [{ key: 1, field: 'has_attachment', op: 'contains', value: 'x', shows_value: false }] }),
    );
    expect(screen.getByRole('combobox', { name: 'Feld' })).toHaveValue('has_attachment');
    expect(screen.queryByRole('combobox', { name: 'Operator' })).toBeNull();
    expect(screen.queryByRole('textbox', { name: 'Wert' })).toBeNull();
  });

  it('a rule from a message offers "also apply"', async () => {
    const { sent } = renderEditor(ruleEditor({ also_apply: false }));
    fireEvent.click(screen.getByRole('switch', { name: 'Auch auf Nachrichten in diesem Ordner anwenden' }));
    expect(await sent(1)).toEqual([{ kind: 'edit_rule', editor: 7, change: { change: 'also_apply', on: true } }]);
  });

  it('Cancel and Escape close the editor, not the dialog under it', async () => {
    const { sent } = renderEditor(ruleEditor(), true);
    fireEvent.click(screen.getByRole('button', { name: 'Abbrechen' }));
    fireEvent.keyDown(screen.getByRole('dialog', { name: 'Neue Regel' }), { key: 'Escape' });
    const close = { kind: 'close_rule', editor: 7 };
    expect(await sent(2)).toEqual([close, close]);
    expect(screen.getByRole('dialog', { name: 'Nachrichtenregeln' })).toBeInTheDocument();
  });

  it('keeps typed text while Rust redraws the editor', () => {
    const { redraw } = renderEditor();
    fireEvent.change(screen.getByLabelText('Regelname'), { target: { value: 'News' } });
    fireEvent.change(screen.getByRole('textbox', { name: 'Wert' }), { target: { value: 'a@b' } });
    redraw(ruleEditor({ problem: 'Wählen Sie einen Ordner.' }));
    expect(screen.getByLabelText('Regelname')).toHaveValue('News');
    expect(screen.getByRole('textbox', { name: 'Wert' })).toHaveValue('a@b');
  });
});
