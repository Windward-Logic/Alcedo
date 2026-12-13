import { fireEvent, render, screen, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { RulesDialogDto } from "../bindings/RulesDialogDto";
import { fromSnapshot } from "../state/screen";
import { fakeDataTransfer } from "../test/fakeDataTransfer";
import {
  RULE_ROWS,
  replaceQuestion,
  ruleRow,
  rulesDialog as dialog,
  serverRules,
} from "../test/rulesFixture";
import { standardScreen } from "../test/screenFixture";
import { RulesDialog, rulesKeyScope } from "./RulesDialog";

const closed = fromSnapshot(standardScreen.snapshot);
const withDialog = (shown: RulesDialogDto) => ({
  ...closed,
  rules: { dialog: shown, editor: null },
});

function renderDialog(shown: RulesDialogDto = dialog()) {
  const send = vi.fn();
  const view = render(
    <RulesDialog
      screen={withDialog(shown)}
      send={send}
      sendAfterBody={vi.fn()}
      runAction={vi.fn()}
    />,
  );
  const rerender = (next: RulesDialogDto) =>
    view.rerender(
      <RulesDialog
        screen={withDialog(next)}
        send={send}
        sendAfterBody={vi.fn()}
        runAction={vi.fn()}
      />,
    );
  const actions = () =>
    send.mock.calls.map(([intent]) => intent.action ?? intent);
  return { send, actions, rerender };
}

const tool = (name: string) => screen.getByRole("button", { name });

describe("RulesDialog", () => {
  it("draws nothing while no dialog is open", () => {
    render(
      <RulesDialog
        screen={closed}
        send={vi.fn()}
        sendAfterBody={vi.fn()}
        runAction={vi.fn()}
      />,
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(rulesKeyScope(closed.rules)).toBe("none");
  });

  it("closes the dialog it names, by button and by Escape", () => {
    const { send } = renderDialog();
    expect(
      screen.getByRole("dialog", { name: "Nachrichtenregeln" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Schließen" }));
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    const close = { type: "Rules", action: { kind: "close", dialog: 4 } };
    expect(send.mock.calls).toEqual([[close], [close]]);
    expect(rulesKeyScope(withDialog(dialog()).rules)).toBe("all");
  });

  it("draws the rows Rust gives, a rule switched off dimmed", () => {
    renderDialog();
    const list = screen.getByRole("listbox", { name: "Nachrichtenregeln" });
    const options = within(list).getAllByRole("option");
    expect(options.map((option) => option.getAttribute("aria-label"))).toEqual([
      "Rechnungen",
      "Warnungen",
      "Anhänge",
    ]);
    expect(
      within(options[0]!).getByText("Betreff enthält Rechnungen"),
    ).toBeInTheDocument();
    expect(
      within(options[2]!).getByRole("switch", { name: "Anhänge aktivieren" }),
    ).toHaveAttribute("aria-checked", "false");
    expect(options[2]).toHaveClass("rule-off");
    expect(
      screen.getByText("Diese Regeln laufen auf diesem Rechner."),
    ).toBeInTheDocument();
  });

  it("a switch sends its rule and the new state", () => {
    const { actions } = renderDialog();
    fireEvent.click(screen.getByRole("switch", { name: "Anhänge aktivieren" }));
    fireEvent.click(
      screen.getByRole("switch", { name: "Rechnungen aktivieren" }),
    );
    expect(actions()).toEqual([
      { kind: "set_enabled", dialog: 4, rule: "r3", enabled: true },
      { kind: "set_enabled", dialog: 4, rule: "r1", enabled: false },
    ]);
  });

  it("the toolbar acts on the selected row as far as Rust allows", () => {
    const { actions } = renderDialog();
    for (const name of [
      "Regel bearbeiten",
      "Regel löschen",
      "Nach oben",
      "Nach unten",
    ]) {
      expect(tool(name)).toBeDisabled();
    }
    fireEvent.click(screen.getByText("Rechnungen"));
    expect(tool("Nach oben")).toBeDisabled();
    expect(tool("Nach unten")).toBeEnabled();
    expect(tool("Regel bearbeiten")).toBeEnabled();
    fireEvent.click(tool("Regel bearbeiten"));
    fireEvent.click(tool("Nach unten"));
    fireEvent.click(tool("Regel löschen"));
    fireEvent.click(tool("Regeln ausführen"));
    expect(actions()).toEqual([
      { kind: "edit", dialog: 4, rule: "r1" },
      { kind: "move_down", dialog: 4, rule: "r1" },
      { kind: "delete", dialog: 4, rule: "r1" },
      { kind: "run", dialog: 4 },
    ]);
  });

  it("the selection follows its rule to its new place", () => {
    const { rerender } = renderDialog();
    fireEvent.click(screen.getByText("Rechnungen"));
    rerender(
      dialog({
        rows: [
          ruleRow("r2", "Warnungen", { can_move_up: false }),
          ruleRow("r1", "Rechnungen"),
          RULE_ROWS[2]!,
        ],
      }),
    );
    const selected = screen.getByRole("option", { selected: true });
    expect(selected).toHaveAttribute("aria-label", "Rechnungen");
    expect(tool("Nach oben")).toBeEnabled();
  });

  it("another account starts with nothing selected, even when it shows the same rules", () => {
    const { rerender } = renderDialog();
    fireEvent.click(screen.getByText("Rechnungen"));
    rerender(dialog({ account: "bob" }));
    expect(screen.queryByRole("option", { selected: true })).toBeNull();
    expect(tool("Regel löschen")).toBeDisabled();
  });

  it("Tab stays inside the dialog", () => {
    renderDialog();
    const close = screen.getByRole("button", { name: "Schließen" });
    close.focus();
    fireEvent.keyDown(close, { key: "Tab", shiftKey: true });
    // Backwards from the first stop is the last one: Run, the last enabled tool.
    expect(document.activeElement).toBe(tool("Regeln ausführen"));
    fireEvent.keyDown(document.activeElement!, { key: "Tab" });
    expect(document.activeElement).toBe(close);
  });

  it("arrow keys move the selection in the list", () => {
    renderDialog();
    const list = screen.getByRole("listbox");
    fireEvent.keyDown(list, { key: "ArrowDown" });
    fireEvent.keyDown(list, { key: "ArrowDown" });
    expect(screen.getByRole("option", { selected: true })).toHaveAttribute(
      "aria-label",
      "Warnungen",
    );
    fireEvent.keyDown(list, { key: "ArrowUp" });
    expect(screen.getByRole("option", { selected: true })).toHaveAttribute(
      "aria-label",
      "Rechnungen",
    );
  });

  it("a rule dropped on another goes in front of it", () => {
    const { actions } = renderDialog();
    const handle = screen.getAllByLabelText("Regel verschieben")[2]!;
    const target = screen.getAllByRole("option")[0]!;
    const dataTransfer = fakeDataTransfer();
    fireEvent.dragStart(handle, { dataTransfer });
    fireEvent.dragOver(target, { dataTransfer });
    fireEvent.drop(target, { dataTransfer });
    expect(actions()).toEqual([
      { kind: "drop", dialog: 4, rule: "r3", before: "r1" },
    ]);
  });

  it("Add and Edit stay disabled while Rust says no", () => {
    renderDialog(
      dialog({
        toolbar: { ...dialog().toolbar, can_add: false, can_edit: false },
      }),
    );
    expect(tool("Regel hinzufügen")).toBeDisabled();
    fireEvent.click(screen.getByText("Warnungen"));
    expect(tool("Regel bearbeiten")).toBeDisabled();
  });

  it("Add opens a new rule; a double click and Enter edit a row", () => {
    const { actions } = renderDialog();
    fireEvent.click(tool("Regel hinzufügen"));
    fireEvent.click(screen.getByText("Warnungen"));
    fireEvent.doubleClick(screen.getByText("Warnungen"));
    const list = screen.getByRole("listbox", { name: "Nachrichtenregeln" });
    fireEvent.keyDown(list, { key: "Enter" });
    expect(actions()).toEqual([
      { kind: "add", dialog: 4 },
      { kind: "edit", dialog: 4, rule: "r2" },
      { kind: "edit", dialog: 4, rule: "r2" },
    ]);
  });

  it("the account row sends the account chosen", () => {
    const { actions } = renderDialog();
    fireEvent.click(screen.getByRole("button", { name: /Konto/ }));
    fireEvent.click(screen.getByRole("button", { name: "Bob Outlook" }));
    expect(actions()).toEqual([
      { kind: "choose_account", dialog: 4, account: "bob" },
    ]);
  });

  it("the help button opens help at Message Rules", () => {
    const { send } = renderDialog();
    fireEvent.click(screen.getByRole("button", { name: "Hilfe" }));
    expect(send).toHaveBeenCalledWith({ type: "OpenHelp", topic: "rules" });
  });

  it("the empty page offers to add an account when there is none", () => {
    const { send } = renderDialog(
      dialog({
        account: null,
        accounts: null,
        banner: "",
        rows: [],
        empty: {
          title: "Nachrichtenregeln",
          description: "Fügen Sie ein Konto hinzu.",
          button: "Konto hinzufügen",
          action: "add_account",
          enabled: true,
        },
        toolbar: { ...dialog().toolbar, show_add: false, can_run: false },
      }),
    );
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Regel hinzufügen" }),
    ).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Konto hinzufügen" }));
    expect(send).toHaveBeenCalledWith({ type: "OpenAddAccount" });
  });

  it("the question is answered with its number", () => {
    const { actions } = renderDialog(
      dialog({
        question: {
          id: 9,
          title: "Regel löschen?",
          body: "„Anhänge“ gilt nicht mehr.",
          accept_label: "Löschen",
          cancel_label: "Abbrechen",
          other_label: null,
          date: null,
          detail: null,
          is_destructive: true,
        },
      }),
    );
    expect(
      screen.getByRole("alertdialog", { name: "Regel löschen?" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Löschen" }));
    expect(actions()).toEqual([
      { kind: "answer_question", dialog: 4, question: 9, accept: true },
    ]);
  });

  it("Escape in the question cancels it and leaves the dialog open", () => {
    const { actions } = renderDialog(
      dialog({
        question: {
          id: 9,
          title: "Regel löschen?",
          body: "",
          accept_label: "Löschen",
          cancel_label: "Abbrechen",
          other_label: null,
          date: null,
          detail: null,
          is_destructive: true,
        },
      }),
    );
    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });
    expect(actions()).toEqual([
      { kind: "answer_question", dialog: 4, question: 9, accept: false },
    ]);
  });

  it("shows a refusal in the dialog toast", () => {
    renderDialog(
      dialog({ toast: { number: 1, text: "Bedingung hinzufügen." } }),
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "Bedingung hinzufügen.",
    );
  });

  describe("server rules", () => {
    const foreign = (over: Partial<RulesDialogDto> = {}) =>
      dialog({
        banner: "Dieses Konto hat bereits Serverfilter.",
        use_server: "Stattdessen den Server verwenden …",
        server: serverRules(),
        ...over,
      });

    it("shows the banner, Use server and the server's filters read-only", () => {
      const { actions } = renderDialog(foreign());
      expect(
        screen.getByText("Dieses Konto hat bereits Serverfilter."),
      ).toBeInTheDocument();
      expect(
        screen.getByRole("heading", { name: "Auf dem Server" }),
      ).toBeInTheDocument();
      const list = screen.getByRole("list", { name: "Serverregeln" });
      const items = within(list).getAllByRole("listitem");
      expect(items.map((item) => item.getAttribute("aria-label"))).toEqual([
        "Belege & <b>Quittungen</b>",
        "Verteiler",
        "Andere Serverfilter",
      ]);
      // A filter's name is text, never markup.
      expect(within(list).queryByText("Quittungen")).toBeNull();
      expect(
        within(list).getByText("2 weitere Filter, die Alcedo nicht anzeigen kann"),
      ).toBeInTheDocument();
      // Nothing in it can be switched, dragged or selected.
      expect(within(list).queryByRole("switch")).toBeNull();
      expect(within(list).queryByRole("option")).toBeNull();
      fireEvent.click(items[0]!);
      expect(actions()).toEqual([]);
      // The account's own rules are still listed below.
      expect(
        screen.getAllByRole("option").map((row) => row.getAttribute("aria-label")),
      ).toEqual(["Rechnungen", "Warnungen", "Anhänge"]);
    });

    it("Use server instead sends the action that asks first", () => {
      const { actions } = renderDialog(foreign());
      fireEvent.click(
        screen.getByRole("button", { name: "Stattdessen den Server verwenden …" }),
      );
      expect(actions()).toEqual([{ kind: "use_server", dialog: 4 }]);
    });

    it("no button and no group when Rust sends none", () => {
      renderDialog(dialog());
      expect(
        screen.queryByRole("button", { name: "Stattdessen den Server verwenden …" }),
      ).toBeNull();
      expect(screen.queryByRole("list", { name: "Serverregeln" })).toBeNull();
    });

    it("Replace server filters? has Cancel focused; Enter there cancels", () => {
      const { actions } = renderDialog(foreign({ question: replaceQuestion }));
      const question = screen.getByRole("alertdialog", {
        name: "Serverfilter ersetzen?",
      });
      const cancel = within(question).getByRole("button", { name: "Abbrechen" });
      expect(cancel).toHaveFocus();
      expect(
        within(question).getByRole("button", { name: "Ersetzen" }),
      ).toHaveClass("destructive");
      fireEvent.click(cancel);
      fireEvent.click(within(question).getByRole("button", { name: "Ersetzen" }));
      expect(actions()).toEqual([
        { kind: "answer_question", dialog: 4, question: 3, accept: false },
        { kind: "answer_question", dialog: 4, question: 3, accept: true },
      ]);
    });

    it("with no rule here, 'None on this computer' replaces the list and the empty page", () => {
      renderDialog(
        foreign({ rows: [], empty: null, none_here: "Keine auf diesem Computer" }),
      );
      expect(screen.getByText("Keine auf diesem Computer")).toBeInTheDocument();
      expect(
        screen.queryByRole("listbox", { name: "Nachrichtenregeln" }),
      ).toBeNull();
      expect(screen.queryByRole("heading", { level: 3, name: /Keine Nachrichtenregeln/ })).toBeNull();
    });
  });
});
