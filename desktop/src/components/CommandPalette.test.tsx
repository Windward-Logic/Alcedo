import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { PaletteDto } from '../bindings/PaletteDto';
import type { PaletteRowDto } from '../bindings/PaletteRowDto';
import { CommandPalette } from './CommandPalette';

const row = (action: string, label: string, enabled = true): PaletteRowDto => ({
  action,
  label,
  subtitle: 'Mail',
  icon: 'mail',
  keys: [],
  enabled,
});

const palette: PaletteDto = {
  id: 1,
  query: '',
  title: 'Command palette',
  placeholder: 'Type a command',
  filter_label: 'Filter commands',
  empty_title: 'No matching commands',
  rows: [row('win.mail-reply', 'Reply', false), row('win.mail-archive', 'Archive'), row('win.mail-delete', 'Delete')],
  toggle_action: 'app.command-palette',
};

function draw() {
  const handlers = { onFilter: vi.fn(), onRun: vi.fn(), onClose: vi.fn() };
  render(<CommandPalette palette={palette} {...handlers} />);
  return handlers;
}

const option = (name: string) => screen.getByRole('option', { name: new RegExp(name) });

describe('CommandPalette', () => {
  it('starts on the first row that can be run and runs the one the arrows reach', async () => {
    const { onRun } = draw();
    expect(option('Archive')).toHaveAttribute('aria-selected', 'true');
    await userEvent.keyboard('{ArrowDown}{ArrowDown}');
    // Past the end it wraps to the first again, over the disabled row.
    expect(option('Archive')).toHaveAttribute('aria-selected', 'true');
    await userEvent.keyboard('{ArrowUp}{Enter}');
    expect(onRun.mock.calls).toEqual([['win.mail-delete']]);
  });

  it('runs a clicked row, but not a disabled one', async () => {
    const { onRun } = draw();
    await userEvent.click(option('Reply'));
    await userEvent.click(option('Delete'));
    expect(onRun.mock.calls).toEqual([['win.mail-delete']]);
  });

  it('sends what is typed and closes on Escape', async () => {
    const { onFilter, onClose } = draw();
    await userEvent.keyboard('ar{Escape}');
    expect(onFilter.mock.calls).toEqual([['a'], ['ar']]);
    expect(onClose).toHaveBeenCalledOnce();
  });
});
