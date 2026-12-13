// GNOME's Rules dialog (`alcedo-ui` `rules.rs`, 640×620): the account
// picker, where the rules run, the rules with an on/off switch, and the
// toolbar (Add, Edit, Delete, Move Up/Down, Run). Rust gives every word, says
// what is enabled, and keeps the rules and their order; the page holds only
// which row is selected. The rule editor (`RuleEditor`) is drawn over it, or
// alone for "Create Rule…". While another mail program's filters run on the
// server, "Use server instead…" and the read-only "On the server" group show
// above the account's own rules.
import { type DragEvent, type KeyboardEvent, useRef, useState } from "react";

import type { Intent } from "../bindings/Intent";
import type { RuleRowDto } from "../bindings/RuleRowDto";
import type { RulesAction } from "../bindings/RulesAction";
import type { RulesDialogDto } from "../bindings/RulesDialogDto";
import type { RulesDto } from "../bindings/RulesDto";
import type { ServerRulesDto } from "../bindings/ServerRulesDto";
import type { Screen } from "../state/screen";
import { ConfirmDialog } from "./ConfirmDialog";
import { Icon } from "./Icon";
import { RuleEditor } from "./RuleEditor";
import { ChoiceRow, DialogToast } from "./rows";
import "./RulesDialog.css";

interface Props {
  screen: Screen;
  send(intent: Intent): void;
  /** Sends after the body being written, as the main window does. */
  sendAfterBody(intent: Intent): void;
  runAction(id: string): void;
}

/** The type a dragged rule travels as, so nothing else dropped on a row counts. */
const RULE_DRAG_TYPE = "application/x-alcedo-rule";

/** How much of the keyboard the rules take: the dialog or the editor takes
 * it all. */
export function rulesKeyScope(rules: RulesDto): "all" | "none" {
  return rules.dialog || rules.editor ? "all" : "none";
}

/** Draws nothing while neither the dialog nor the editor is open. */
export function RulesDialog({ screen, send }: Props) {
  const { dialog, editor } = screen.rules;
  return (
    <>
      {dialog && (
        <RulesDialogView key={dialog.id} dialog={dialog} send={send} />
      )}
      {editor && <RuleEditor key={editor.id} editor={editor} />}
    </>
  );
}

function RulesDialogView({
  dialog,
  send,
}: {
  dialog: RulesDialogDto;
  send(intent: Intent): void;
}) {
  // The selection belongs to the account it was made on: another account's
  // list starts with nothing selected.
  const [selection, setSelection] = useState<{
    account: string | null;
    rule: string;
  } | null>(null);
  const selected =
    selection?.account === dialog.account ? selection.rule : null;
  const setSelected = (rule: string | null) =>
    setSelection(rule === null ? null : { account: dialog.account, rule });
  const [dropOn, setDropOn] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const act = (action: RulesAction) => send({ type: "Rules", action });
  const id = dialog.id;
  const { rows, toolbar } = dialog;
  // A row that went (deleted, or another account) is no longer selected.
  const row = rows.find((candidate) => candidate.id === selected) ?? null;

  const close = () => act({ kind: "close", dialog: id });
  const edit = (rule: RuleRowDto) =>
    toolbar.can_edit && act({ kind: "edit", dialog: id, rule: rule.id });

  const onKeyDown = (event: KeyboardEvent) => {
    // The question, or the account list, handles its own keys.
    if (event.defaultPrevented) return;
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key === "Tab") {
      // Tab stays inside the dialog, as in Preferences.
      event.preventDefault();
      const stops = Array.from(
        box.current?.querySelectorAll<HTMLElement>(
          'button:enabled, [tabindex="0"]',
        ) ?? [],
      );
      const at = stops.indexOf(document.activeElement as HTMLElement);
      stops[
        (at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length
      ]?.focus();
    }
  };

  // Up and Down move the selection in the list, Enter edits, as in a GTK list.
  const onListKey = (event: KeyboardEvent) => {
    if (event.target !== list.current || rows.length === 0) return;
    const at = row ? rows.indexOf(row) : -1;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next =
        event.key === "ArrowDown"
          ? Math.min(at + 1, rows.length - 1)
          : Math.max(at - 1, 0);
      setSelected(rows[next]?.id ?? null);
    } else if (event.key === "Enter" && row) {
      event.preventDefault();
      edit(row);
    }
  };

  const dragOver = (event: DragEvent, target: RuleRowDto) => {
    if (!event.dataTransfer.types.includes(RULE_DRAG_TYPE)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    setDropOn(target.id);
  };
  const drop = (event: DragEvent, target: RuleRowDto) => {
    setDropOn(null);
    const dragged = event.dataTransfer.getData(RULE_DRAG_TYPE);
    if (!dragged || dragged === target.id) return;
    event.preventDefault();
    act({ kind: "drop", dialog: id, rule: dragged, before: target.id });
  };

  return (
    <div
      className="dialog-backdrop"
      onMouseDown={(event) =>
        event.target === event.currentTarget && event.preventDefault()
      }
    >
      <div
        className="dialog rules-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="rules-title"
        ref={box}
        onKeyDown={onKeyDown}
      >
        <header className="dialog-header">
          <button type="button" className="pill" onClick={close} autoFocus>
            {dialog.close}
          </button>
          <h2 id="rules-title">{dialog.title}</h2>
          <button
            type="button"
            className="flat-round rules-help"
            aria-label={dialog.help}
            title={dialog.help}
            onClick={() => send({ type: "OpenHelp", topic: "rules" })}
          >
            <Icon name="help" />
          </button>
        </header>
        <div className="rules-body">
          {dialog.accounts && (
            <div className="boxed-list rules-account">
              <ChoiceRow
                title={dialog.accounts.title}
                value={dialog.account ?? ""}
                options={dialog.accounts.options.map((option) => ({
                  value: option.id,
                  label: option.label,
                }))}
                onChoose={(account) =>
                  act({ kind: "choose_account", dialog: id, account })
                }
              />
            </div>
          )}
          {(dialog.banner || dialog.use_server) && (
            <div className="rules-banner-box">
              {dialog.banner && (
                <p className="rules-banner">{dialog.banner}</p>
              )}
              {dialog.use_server && (
                <button
                  type="button"
                  className="flat rules-use-server"
                  onClick={() => act({ kind: "use_server", dialog: id })}
                >
                  {dialog.use_server}
                </button>
              )}
            </div>
          )}
          {dialog.server && <ServerRules server={dialog.server} />}
          {dialog.none_here && (
            <p className="rules-none-here">{dialog.none_here}</p>
          )}
          {dialog.none_here ? null : dialog.empty ? (
            <div className="rules-empty">
              <span className="rules-empty-icon" aria-hidden="true">
                <Icon name="rules" />
              </span>
              <h3>{dialog.empty.title}</h3>
              <p>{dialog.empty.description}</p>
              <button
                type="button"
                className="pill suggested"
                disabled={!dialog.empty.enabled}
                onClick={() =>
                  dialog.empty?.action === "add_account"
                    ? send({ type: "OpenAddAccount" })
                    : act({ kind: "add", dialog: id })
                }
              >
                {dialog.empty.button}
              </button>
            </div>
          ) : (
            <div className="rules-scroll">
              <div
                className="boxed-list rules-list"
                role="listbox"
                aria-label={dialog.list_label}
                tabIndex={0}
                ref={list}
                onKeyDown={onListKey}
              >
                {rows.map((rule) => (
                  <div
                    key={rule.id}
                    className={
                      "rule-row" +
                      (rule.enabled ? "" : " rule-off") +
                      (rule.id === dropOn ? " drop-target" : "")
                    }
                    role="option"
                    aria-selected={rule.id === selected}
                    aria-label={rule.name}
                    onClick={() => setSelected(rule.id)}
                    onDoubleClick={() => edit(rule)}
                    onDragOver={(event) => dragOver(event, rule)}
                    onDragLeave={() => setDropOn(null)}
                    onDrop={(event) => drop(event, rule)}
                  >
                    <span
                      className="rule-handle"
                      draggable
                      title={toolbar.reorder}
                      aria-label={toolbar.reorder}
                      onDragStart={(event) => {
                        event.dataTransfer.setData(RULE_DRAG_TYPE, rule.id);
                        event.dataTransfer.effectAllowed = "move";
                        setSelected(rule.id);
                      }}
                      onDragEnd={() => setDropOn(null)}
                    >
                      <Icon name="dragHandle" />
                    </span>
                    <button
                      type="button"
                      className="switch"
                      role="switch"
                      aria-checked={rule.enabled}
                      aria-label={rule.switch_label}
                      onClick={(event) => {
                        event.stopPropagation();
                        act({
                          kind: "set_enabled",
                          dialog: id,
                          rule: rule.id,
                          enabled: !rule.enabled,
                        });
                      }}
                    >
                      <span className="switch-knob" />
                    </button>
                    <span className="row-text">
                      <span className="row-title">{rule.name}</span>
                      <span className="row-detail">{rule.summary}</span>
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}
          <div className="rules-toolbar">
            {toolbar.show_add ? (
              <ToolButton
                icon="add"
                label={toolbar.add}
                enabled={toolbar.can_add}
                onClick={() => act({ kind: "add", dialog: id })}
              />
            ) : null}
            <ToolButton
              icon="edit"
              label={toolbar.edit}
              enabled={toolbar.can_edit && row !== null}
              onClick={() => row && edit(row)}
            />
            <ToolButton
              icon="trash"
              label={toolbar.delete}
              enabled={row !== null}
              onClick={() =>
                row && act({ kind: "delete", dialog: id, rule: row.id })
              }
            />
            <span className="rules-toolbar-sep" />
            <ToolButton
              icon="chevronUp"
              label={toolbar.move_up}
              enabled={row?.can_move_up ?? false}
              onClick={() =>
                row && act({ kind: "move_up", dialog: id, rule: row.id })
              }
            />
            <ToolButton
              icon="chevronDown"
              label={toolbar.move_down}
              enabled={row?.can_move_down ?? false}
              onClick={() =>
                row && act({ kind: "move_down", dialog: id, rule: row.id })
              }
            />
            <ToolButton
              icon="rules"
              label={toolbar.run}
              enabled={toolbar.can_run}
              onClick={() => act({ kind: "run", dialog: id })}
            />
          </div>
        </div>
        <DialogToast toast={dialog.toast} />
      </div>
      {/* GNOME's "Delete rule?" and "Replace server filters?" are their own
          dialogs over the rules, with Cancel focused. */}
      {dialog.question && (
        <ConfirmDialog
          key={dialog.question.id}
          confirm={dialog.question}
          onAnswer={(accept) =>
            dialog.question &&
            act({
              kind: "answer_question",
              dialog: id,
              question: dialog.question.id,
              accept,
            })
          }
        />
      )}
    </div>
  );
}

/** GNOME's "On the server" group: the server's own filters, read-only (no
 * switch, no handle, nothing to select). Names are text, never markup. */
function ServerRules({ server }: { server: ServerRulesDto }) {
  return (
    <section className="rules-server" aria-labelledby="rules-server-title">
      <h3 className="prefs-group-title" id="rules-server-title">
        {server.title}
      </h3>
      <p className="prefs-group-detail">{server.description}</p>
      <div className="boxed-list" role="list" aria-label={server.list_label}>
        {server.rows.map((row, index) => (
          <div
            key={index}
            className="rule-row rule-row-server"
            role="listitem"
            aria-label={row.name}
          >
            <span className="row-text">
              <span className="row-title">{row.name}</span>
              <span className="row-detail">{row.summary}</span>
            </span>
          </div>
        ))}
        {server.other && (
          <div
            className="rule-row rule-row-server"
            role="listitem"
            aria-label={server.other.title}
          >
            <span className="row-text">
              <span className="row-title">{server.other.title}</span>
              <span className="row-detail">{server.other.detail}</span>
            </span>
            <span className="rules-server-info" aria-hidden="true">
              <Icon name="bulb" />
            </span>
          </div>
        )}
      </div>
    </section>
  );
}

function ToolButton({
  icon,
  label,
  enabled,
  onClick,
}: {
  icon: "add" | "edit" | "trash" | "chevronUp" | "chevronDown" | "rules";
  label: string;
  enabled: boolean;
  onClick(): void;
}) {
  return (
    <button
      type="button"
      className="rules-tool"
      aria-label={label}
      title={label}
      disabled={!enabled}
      onClick={onClick}
    >
      <Icon name={icon} />
    </button>
  );
}
