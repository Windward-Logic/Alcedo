import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { IpcContext } from '../ipc/context';
import type { WindowFrame } from '../ipc/types';
import { fakeIpc } from '../test/fakeIpc';
import { CenteredTitleBar, TitleBar, WindowFrameProvider } from './TitleBar';

const drawnByPage: WindowFrame = {
  rounded: true,
  radius_px: 15,
  maximized: false,
  buttons: { start: ['close'], end: ['minimize', 'maximize'] },
};

const bar = (
  <TitleBar className="bar">
    <span>Title</span>
    <button type="button">Help</button>
  </TitleBar>
);

async function renderBar(frame: WindowFrame, page = bar) {
  const { ipc } = fakeIpc();
  ipc.windowFrame.mockResolvedValue(frame);
  render(
    <IpcContext value={ipc}>
      <WindowFrameProvider>
        {page}
      </WindowFrameProvider>
    </IpcContext>,
  );
  if (frame.buttons) await screen.findByRole('button', { name: 'Close window' });
  return ipc;
}

const drag = (from: HTMLElement) => {
  fireEvent.mouseDown(from, { button: 0, clientX: 10, clientY: 10 });
  fireEvent.mouseMove(window, { clientX: 40, clientY: 10 });
};

describe('the title bar the page draws', () => {
  it('puts the window buttons at the ends the desktop asks for', async () => {
    await renderBar(drawnByPage);
    expect(screen.getAllByRole('button').map((button) => button.textContent || button.title)).toEqual([
      'Close window',
      'Help',
      'Minimize',
      'Maximize',
    ]);
  });

  it('asks Rust for what each window button does', async () => {
    const ipc = await renderBar({ ...drawnByPage, maximized: true });
    for (const name of ['Minimize', 'Restore', 'Close window']) fireEvent.click(screen.getByRole('button', { name }));
    expect(ipc.windowAction.mock.calls).toEqual([['minimize'], ['toggle_maximize'], ['close']]);
  });

  it('moves the window once the pointer is dragged, and not on a click', async () => {
    const ipc = await renderBar(drawnByPage);
    const title = screen.getByText('Title');
    fireEvent.mouseDown(title, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.mouseUp(window);
    fireEvent.mouseMove(window, { clientX: 90, clientY: 10 });
    expect(ipc.windowAction).not.toHaveBeenCalled();
    drag(title);
    expect(ipc.windowAction.mock.calls).toEqual([['drag']]);
  });

  it('maximizes on a double click, but not on one of its own controls', async () => {
    const ipc = await renderBar(drawnByPage);
    const help = screen.getByRole('button', { name: 'Help' });
    fireEvent.doubleClick(help);
    drag(help);
    expect(ipc.windowAction).not.toHaveBeenCalled();
    fireEvent.doubleClick(screen.getByText('Title'));
    expect(ipc.windowAction.mock.calls).toEqual([['toggle_maximize']]);
  });

  it('leaves the window alone under a popup one of its buttons opened', async () => {
    const ipc = await renderBar(
      drawnByPage,
      <TitleBar className="bar">
        <div data-popup>Outside the picker</div>
        <div role="menu">Menu edge</div>
      </TitleBar>,
    );
    for (const text of ['Outside the picker', 'Menu edge']) {
      drag(screen.getByText(text));
      fireEvent.doubleClick(screen.getByText(text));
    }
    expect(ipc.windowAction).not.toHaveBeenCalled();
  });

  it('moves the window by the empty room beside a centred field', async () => {
    const ipc = await renderBar(
      drawnByPage,
      <CenteredTitleBar className="bar" start={<button type="button">Sync</button>}>
        <input aria-label="Search" />
      </CenteredTitleBar>,
    );
    drag(screen.getByLabelText('Search'));
    expect(ipc.windowAction).not.toHaveBeenCalled();
    drag(screen.getByRole('button', { name: 'Sync' }).parentElement!);
    expect(ipc.windowAction.mock.calls).toEqual([['drag']]);
  });

  it('has no buttons and moves nothing where the system draws the bar', async () => {
    const ipc = await renderBar({ ...drawnByPage, buttons: null });
    expect(screen.getAllByRole('button')).toHaveLength(1);
    drag(screen.getByText('Title'));
    expect(ipc.windowAction).not.toHaveBeenCalled();
  });
});
