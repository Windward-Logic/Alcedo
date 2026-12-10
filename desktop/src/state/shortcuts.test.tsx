import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { ActionDto } from '../bindings/ActionDto';
import { App } from '../App';
import { IpcContext } from '../ipc/context';
import { fakeIpc } from '../test/fakeIpc';
import { standardScreen } from '../test/screenFixture';
import { LIST_SCOPE_ATTRIBUTE, useShortcuts } from './shortcuts';

const { actions } = standardScreen.snapshot;

/** A list, something outside it and a text field, with `table` bound. */
function renderKeys(table: ActionDto[]) {
  const run = vi.fn();
  function Page() {
    useShortcuts(table, run);
    return (
      <>
        <div {...{ [LIST_SCOPE_ATTRIBUTE]: true }}>
          <div tabIndex={0} data-testid="list" />
        </div>
        <button type="button">folder</button>
        <input aria-label="search" />
      </>
    );
  }
  render(<Page />);
  return run;
}

const ran = (run: ReturnType<typeof vi.fn>) => run.mock.calls.map(([id]) => id);

describe('shortcuts', () => {
  it('runs the actions the table binds', async () => {
    const run = renderKeys(actions);
    await userEvent.click(screen.getByTestId('list'));
    await userEvent.keyboard('{ArrowDown}{Shift>}{ArrowDown}I{/Shift}su{Control>}a{/Control}');
    expect(ran(run)).toEqual([
      'win.mail-next-message',
      'win.mail-extend-next',
      'win.mail-mark-read',
      'win.mail-star',
      'win.mail-mark-unread',
      'win.mail-select-all',
    ]);
  });

  // shortcut_ignored_while_typing
  it('ignores keys while typing in a field, which keeps its own Ctrl+A', async () => {
    const run = renderKeys(actions);
    const field = screen.getByLabelText('search');
    await userEvent.click(field);
    await userEvent.keyboard('su{ArrowDown}{Escape}');
    expect(fireEvent.keyDown(field, { key: 'a', ctrlKey: true })).toBe(true);
    expect(run).not.toHaveBeenCalled();
    expect(field).toHaveValue('su');
  });

  it('keeps list keys to the list, while window keys work anywhere', async () => {
    const run = renderKeys(actions);
    await userEvent.click(screen.getByRole('button', { name: 'folder' }));
    await userEvent.keyboard('s{ArrowDown}{Control>}a{/Control}');
    expect(ran(run)).toEqual(['win.mail-select-all']);
  });

  // action_keys_come_only_from_the_table
  it('has no keys of its own: a rebound table changes what every key does', async () => {
    const selectAll = actions.find((action) => action.id === 'win.mail-select-all')!;
    const rebound = { ...selectAll, keys: [{ key: 'q', ctrl: false, shift: false, alt: false }] };
    const run = renderKeys([rebound]);
    await userEvent.keyboard('{ArrowDown}{ArrowUp}su{Escape}{Control>}a{/Control}');
    expect(run).not.toHaveBeenCalled();
    await userEvent.keyboard('q');
    expect(ran(run)).toEqual(['win.mail-select-all']);
  });

  it('sends the action to Rust, from the table in the snapshot', async () => {
    const { ipc } = fakeIpc();
    render(
      <IpcContext.Provider value={ipc}>
        <App />
      </IpcContext.Provider>,
    );
    await screen.findByTestId('list-scroll');
    await userEvent.keyboard('{ArrowDown}');
    await waitFor(() => expect(ipc.intent).toHaveBeenCalledWith({ type: 'RunAction', id: 'win.mail-next-message' }));
  });
});
