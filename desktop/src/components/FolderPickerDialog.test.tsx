import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { FolderPickerDto } from '../bindings/FolderPickerDto';
import type { PickerRowDto } from '../bindings/PickerRowDto';
import { FolderPickerDialog } from './FolderPickerDialog';

const folder = (id: number, label: string, more: Partial<PickerRowDto> = {}): PickerRowDto => ({
  id,
  label,
  depth: 0,
  kind: 'other',
  enabled: true,
  has_children: false,
  expanded: false,
  path: label,
  ...more,
});

const picker: FolderPickerDto = {
  id: 1,
  title: 'Move to Folder',
  accept_label: 'Move',
  cancel_label: 'Cancel',
  filter_label: 'Filter folders',
  query: '',
  rows: [
    folder(1, 'Inbox', { enabled: false }),
    folder(2, 'Archive'),
    folder(3, 'Projects', { has_children: true, expanded: true }),
  ],
  empty_title: 'No folders',
  empty_detail: '',
};

function renderPicker(overrides: Partial<FolderPickerDto> = {}) {
  const props = { onFilter: vi.fn(), onToggle: vi.fn(), onAnswer: vi.fn() };
  render(<FolderPickerDialog picker={{ ...picker, ...overrides }} {...props} />);
  return props;
}

const move = () => screen.getByRole('button', { name: 'Move' });

describe('FolderPickerDialog', () => {
  it('starts in the filter with nothing to confirm', () => {
    renderPicker();
    expect(screen.getByRole('searchbox', { name: 'Filter folders' })).toHaveFocus();
    expect(move()).toBeDisabled();
  });

  it('highlights usable rows with the arrows and chooses with Enter', async () => {
    const { onAnswer } = renderPicker();
    await userEvent.keyboard('{ArrowDown}{ArrowDown}');
    expect(screen.getByRole('option', { name: /Projects/ })).toHaveAttribute('aria-selected', 'true');
    await userEvent.keyboard('{ArrowUp}{Enter}');
    expect(onAnswer.mock.calls).toEqual([[2]]);
  });

  it('will not choose the folder the mail is in', async () => {
    const { onAnswer } = renderPicker();
    await userEvent.dblClick(screen.getByRole('option', { name: 'Inbox' }));
    expect(onAnswer).not.toHaveBeenCalled();
    expect(move()).toBeDisabled();
  });

  it('chooses by a click and the button, or a double click', async () => {
    const { onAnswer } = renderPicker();
    await userEvent.click(screen.getByRole('option', { name: 'Archive' }));
    await userEvent.click(move());
    await userEvent.dblClick(screen.getByRole('option', { name: /Projects/ }));
    expect(onAnswer.mock.calls).toEqual([[2], [3]]);
  });

  it('sends the filter text and folds a folder without choosing it', async () => {
    const { onFilter, onToggle, onAnswer } = renderPicker();
    await userEvent.click(screen.getByRole('button', { name: 'Collapse Projects' }));
    await userEvent.type(screen.getByRole('searchbox'), 'ar');
    expect(onToggle.mock.calls).toEqual([['Projects']]);
    expect(onFilter.mock.calls).toEqual([['a'], ['ar']]);
    expect(onAnswer).not.toHaveBeenCalled();
  });

  it('cancels on Escape', async () => {
    const { onAnswer } = renderPicker();
    await userEvent.keyboard('{Escape}');
    expect(onAnswer.mock.calls).toEqual([[null]]);
  });

  it('says when there is nothing to show', () => {
    renderPicker({ rows: [], empty_title: 'No matching folders', empty_detail: 'Try a different folder name.' });
    expect(screen.getByText('No matching folders')).toBeInTheDocument();
    expect(screen.queryByRole('listbox')).toBeNull();
  });
});
