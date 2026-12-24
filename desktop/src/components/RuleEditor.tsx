// GNOME's rule editor (720×640): Cancel, the
// title and Save; the account, the rule's name, Match; the conditions
// (field, operator, value) and the actions (type, and a folder for Move and
// Copy), each with + and −; "Stop after this rule" and, for a rule made from
// a message, "Also apply to messages in this folder". Rust gives every word,
// checks the rule (`validate_rule`) and says whether Save is on; the page
// keeps the name and the values as typed and sends each change, then Save in
// that order. Give it `editor.id` as `key`.
import { type KeyboardEvent, useCallback, useRef, useState } from 'react';

import type { Intent } from '../bindings/Intent';
import type { RuleActionChoice } from '../bindings/RuleActionChoice';
import type { RuleConditionRowDto } from '../bindings/RuleConditionRowDto';
import type { RuleEditorChange } from '../bindings/RuleEditorChange';
import type { RuleEditorDto } from '../bindings/RuleEditorDto';
import type { RuleFieldChoice } from '../bindings/RuleFieldChoice';
import type { RuleOpChoice } from '../bindings/RuleOpChoice';
import type { RulesAction } from '../bindings/RulesAction';
import { useIpc } from '../ipc/context';
import { Icon } from './Icon';
import { ChoiceRow, DialogToast, SwitchRow, useInOrder } from './rows';
import './RuleEditor.css';

// eslint-disable-next-line max-lines-per-function
export function RuleEditor({ editor }: { editor: RuleEditorDto }) {
  const ipc = useIpc();
  const submit = useCallback((intent: Intent) => ipc.intent(intent), [ipc]);
  // What was typed, then Save: in that order.
  const send = useInOrder(submit);
  const [name, setName] = useState(editor.name);
  const box = useRef<HTMLDivElement>(null);
  const { labels } = editor;
  const id = editor.id;
  const act = (action: RulesAction) => send({ type: 'Rules', action });
  const edit = (change: RuleEditorChange) => act({ kind: 'edit_rule', editor: id, change });
  const close = () => act({ kind: 'close_rule', editor: id });
  // Save, and Enter in a field: Rust checks the rule again and, when it is
  // not valid, shows why in the editor's toast.
  const save = () => act({ kind: 'save_rule', editor: id });

  const onKeyDown = (event: KeyboardEvent) => {
    // A Match list that is open handles its own keys.
    if (event.defaultPrevented) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'Tab') {
      // Tab stays inside the editor, as in the Rules dialog.
      event.preventDefault();
      const stops = Array.from(
        box.current?.querySelectorAll<HTMLElement>('button:enabled, input:enabled, select:enabled, [tabindex="0"]') ?? [],
      );
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[(at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length]?.focus();
    }
  };

  return (
    <div
      className="dialog-backdrop"
      onMouseDown={(event) => event.target === event.currentTarget && event.preventDefault()}
    >
      <div
        className="dialog rule-editor"
        role="dialog"
        aria-modal="true"
        aria-labelledby="rule-editor-title"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <header className="dialog-header">
          <button type="button" className="pill" onClick={close}>
            {editor.cancel}
          </button>
          <h2 id="rule-editor-title">{editor.title}</h2>
          <button
            type="button"
            className="pill suggested rule-save"
            disabled={!editor.can_save}
            title={editor.problem ?? undefined}
            aria-description={editor.problem ?? undefined}
            onClick={save}
          >
            {editor.save}
          </button>
        </header>
        <form
          className="rule-editor-body"
          onSubmit={(event) => {
            event.preventDefault();
            save();
          }}
        >
          <div className="boxed-list">
            {editor.account && (
              <div className="plain-row">
                <span className="row-text">
                  <span className="row-title">{editor.account_title}</span>
                  <span className="row-detail">{editor.account}</span>
                </span>
              </div>
            )}
            <NameRow
              title={editor.name_title}
              value={name}
              maxLength={editor.max_chars}
              onChange={(value) => {
                setName(value);
                edit({ change: 'name', value });
              }}
            />
          </div>
          <div className="boxed-list">
            <ChoiceRow
              title={editor.match_title}
              value={editor.match_mode}
              options={editor.match_options}
              onChoose={(mode) => edit({ change: 'match_mode', mode })}
            />
          </div>
          <section className="rule-clauses" aria-label={labels.conditions}>
            <ClauseHeader
              title={labels.conditions}
              add={labels.add_condition}
              onAdd={() => edit({ change: 'add_condition' })}
            />
            {editor.conditions.map((row, index) => (
              <ConditionRow key={row.key} editor={editor} row={row} index={index} edit={edit} />
            ))}
          </section>
          <section className="rule-clauses" aria-label={labels.actions}>
            <ClauseHeader title={labels.actions} add={labels.add_action} onAdd={() => edit({ change: 'add_action' })} />
            {editor.actions.map((row, index) => (
              <div className="rule-clause" key={row.key}>
                <select
                  className="rule-drop rule-action-kind"
                  aria-label={labels.action}
                  title={labels.action}
                  value={row.kind}
                  onChange={(event) =>
                    edit({ change: 'action_kind', index, kind: event.target.value as RuleActionChoice })
                  }
                >
                  {editor.action_options.map((option) => (
                    <option key={option.value} value={option.value}>
                      {option.label}
                    </option>
                  ))}
                </select>
                {row.folder !== null ? (
                  <button
                    type="button"
                    className="rule-folder"
                    title={labels.folder}
                    onClick={() => act({ kind: 'choose_rule_folder', editor: id, action: index })}
                  >
                    {row.folder}
                  </button>
                ) : (
                  <span className="rule-folder-slot" />
                )}
                <RemoveButton label={labels.remove} onClick={() => edit({ change: 'remove_action', index })} />
              </div>
            ))}
          </section>
          <div className="boxed-list">
            <SwitchRow
              title={labels.stop_title}
              detail={labels.stop_detail}
              on={editor.stop_after}
              onToggle={(on) => edit({ change: 'stop_after', on })}
            />
            {editor.also_apply !== null && (
              <SwitchRow
                title={labels.also_apply}
                detail=""
                on={editor.also_apply}
                onToggle={(on) => edit({ change: 'also_apply', on })}
              />
            )}
          </div>
          {/* Enter in a field saves, as a GTK dialog's default button. */}
          <button type="submit" hidden tabIndex={-1} />
        </form>
        <DialogToast toast={editor.toast} />
      </div>
    </div>
  );
}

/** GNOME's entry row, with the name field focused when the editor opens. */
function NameRow({
  title,
  value,
  maxLength,
  onChange,
}: {
  title: string;
  value: string;
  maxLength: number;
  onChange(value: string): void;
}) {
  return (
    <div className={'entry-row' + (value === '' ? '' : ' filled')}>
      <label>
        <span className="entry-title">{title}</span>
        <input
          type="text"
          value={value}
          maxLength={maxLength}
          spellCheck={false}
          autoComplete="off"
          autoFocus
          onChange={(event) => onChange(event.target.value)}
        />
      </label>
    </div>
  );
}

function ClauseHeader({ title, add, onAdd }: { title: string; add: string; onAdd(): void }) {
  return (
    <div className="rule-clauses-header">
      <h3>{title}</h3>
      <button type="button" className="flat-round" aria-label={add} title={add} onClick={onAdd}>
        <Icon name="add" />
      </button>
    </div>
  );
}

function RemoveButton({ label, onClick }: { label: string; onClick(): void }) {
  return (
    <button type="button" className="flat-round rule-remove" aria-label={label} title={label} onClick={onClick}>
      <Icon name="minus" />
    </button>
  );
}

/** A condition: its value is kept as typed here and sent at each change. */
// eslint-disable-next-line max-lines-per-function
function ConditionRow({
  editor,
  row,
  index,
  edit,
}: {
  editor: RuleEditorDto;
  row: RuleConditionRowDto;
  index: number;
  edit(change: RuleEditorChange): void;
}) {
  const [value, setValue] = useState(row.value);
  const { labels } = editor;
  return (
    <div className="rule-clause">
      <select
        className="rule-drop rule-field"
        aria-label={labels.field}
        title={labels.field}
        value={row.field}
        onChange={(event) => edit({ change: 'condition_field', index, field: event.target.value as RuleFieldChoice })}
      >
        {editor.field_options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      {row.shows_value ? (
        <>
          <select
            className="rule-drop rule-op"
            aria-label={labels.operator}
            title={labels.operator}
            value={row.op}
            onChange={(event) => edit({ change: 'condition_op', index, op: event.target.value as RuleOpChoice })}
          >
            {editor.op_options.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </select>
          <input
            className="rule-value"
            type="text"
            placeholder={labels.value}
            aria-label={labels.value}
            value={value}
            maxLength={editor.max_chars}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => {
              setValue(event.target.value);
              edit({ change: 'condition_value', index, value: event.target.value });
            }}
          />
        </>
      ) : (
        <span className="rule-folder-slot" />
      )}
      <RemoveButton label={labels.remove} onClick={() => edit({ change: 'remove_condition', index })} />
    </div>
  );
}
