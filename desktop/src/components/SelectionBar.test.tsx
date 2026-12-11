import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { SelectionBarDto } from '../bindings/SelectionBarDto';
import { standardScreen } from '../test/screenFixture';
import { SelectionBar } from './SelectionBar';

/** What Rust sent for three selected rows, some read and none starred. */
const recorded = standardScreen.multi_select.snapshot.list.selection.bar!;

function renderBar(change: Partial<SelectionBarDto> = {}) {
  const onRun = vi.fn();
  render(<SelectionBar bar={{ ...recorded, ...change }} onRun={onRun} />);
  return onRun;
}

describe('SelectionBar', () => {
  it('says how many are selected, as Rust wrote it', () => {
    renderBar({ label: '50,000 selected' });
    expect(screen.getByText('50,000 selected')).toBeInTheDocument();
    expect(screen.getByRole('toolbar', { name: '50,000 selected' })).toBeInTheDocument();
  });

  it('runs the action of the button that is pressed', async () => {
    const onRun = renderBar();
    await userEvent.click(screen.getByRole('button', { name: recorded.read.button.label }));
    await userEvent.click(screen.getByRole('button', { name: recorded.star.button.label }));
    await userEvent.click(screen.getByRole('button', { name: recorded.archive.label }));
    await userEvent.click(screen.getByRole('button', { name: recorded.delete.label }));
    await userEvent.click(screen.getByRole('button', { name: recorded.select_all.label }));
    expect(onRun.mock.calls.map(([action]) => action)).toEqual([
      'win.mail-mark-read',
      'win.mail-star',
      'win.mail-archive',
      'win.mail-delete',
      'win.mail-select-all',
    ]);
  });

  it('shows a toggle as pressed, not pressed or half pressed', () => {
    const toggle = (state: 'off' | 'on' | 'mixed') => ({ ...recorded.read, state });
    const { unmount } = render(<SelectionBar bar={{ ...recorded, read: toggle('on') }} onRun={vi.fn()} />);
    expect(screen.getByRole('button', { pressed: true, name: recorded.read.button.label })).toBeInTheDocument();
    unmount();
    const { unmount: second } = render(<SelectionBar bar={{ ...recorded, read: toggle('off') }} onRun={vi.fn()} />);
    expect(screen.getByRole('button', { pressed: false, name: recorded.read.button.label })).toBeInTheDocument();
    second();
    render(<SelectionBar bar={{ ...recorded, read: toggle('mixed') }} onRun={vi.fn()} />);
    expect(screen.getByRole('button', { name: recorded.read.button.label })).toHaveAttribute('aria-pressed', 'mixed');
  });

  it('keeps a button Rust turned off from running', async () => {
    const onRun = renderBar({ select_all: { ...recorded.select_all, enabled: false } });
    const button = screen.getByRole('button', { name: recorded.select_all.label });
    expect(button).toBeDisabled();
    await userEvent.click(button);
    expect(onRun).not.toHaveBeenCalled();
  });

  it('uses the tooltip Rust wrote, with the key', () => {
    renderBar();
    expect(screen.getByRole('button', { name: 'Archive' })).toHaveAttribute('title', 'Archive (E)');
  });
});
