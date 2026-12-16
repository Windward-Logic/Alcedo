import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { ConfirmDialog } from './ConfirmDialog';

const dated = {
  id: 3,
  title: 'Delete all from date?',
  body: 'This cannot be undone.',
  accept_label: 'Delete',
  cancel_label: 'Cancel',
  other_label: null,
  date: { label: 'On or before', value: '2026-09-09' },
  detail: null,
  is_destructive: true,
};

describe('ConfirmDialog before a link', () => {
  it('shows the whole address, with Cancel focused', () => {
    const link = { ...dated, date: null, detail: 'https://evil.example/in?a=1', is_destructive: false };
    render(<ConfirmDialog confirm={link} onAnswer={vi.fn()} />);
    expect(screen.getByText('https://evil.example/in?a=1')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Cancel' })).toHaveFocus();
  });
});

describe('ConfirmDialog with a date', () => {
  it('answers with the chosen day', async () => {
    const onAnswer = vi.fn();
    render(<ConfirmDialog confirm={dated} onAnswer={onAnswer} />);
    const field = screen.getByLabelText('On or before');
    expect(field).toHaveValue('2026-09-09');
    fireEvent.change(field, { target: { value: '2026-01-31' } });
    await userEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(onAnswer).toHaveBeenCalledWith(true, '2026-01-31');
  });

  it('offers nothing to delete once the date is cleared', () => {
    render(<ConfirmDialog confirm={dated} onAnswer={vi.fn()} />);
    fireEvent.change(screen.getByLabelText('On or before'), { target: { value: '' } });
    expect(screen.getByRole('button', { name: 'Delete' })).toBeDisabled();
  });
});

describe('ConfirmDialog for a date and time', () => {
  it('confirm_dialog_shows_presets_and_a_time_field_only_when_asked', async () => {
    const onAnswer = vi.fn();
    const onPickTime = vi.fn();
    const { rerender } = render(<ConfirmDialog confirm={dated} onAnswer={onAnswer} onPickTime={onPickTime} />);
    expect(screen.queryByLabelText('Time')).toBeNull();
    expect(screen.getAllByRole('button').map((button) => button.textContent)).toEqual(['Cancel', 'Delete']);

    const asked = {
      ...dated,
      id: 4,
      title: 'When?',
      body: 'Choose a later time',
      accept_label: 'Set',
      is_destructive: false,
      date: { label: 'Date', value: '2030-01-02', time: { label: 'Time', value: '08:00', presets: ['Tonight', 'Monday'] } },
    };
    rerender(<ConfirmDialog key={asked.id} confirm={asked} onAnswer={onAnswer} onPickTime={onPickTime} />);
    expect(screen.getByText('Choose a later time')).toBeVisible();
    await userEvent.click(screen.getByRole('button', { name: 'Monday' }));
    expect(onPickTime).toHaveBeenLastCalledWith({ kind: 'preset', index: 1 });

    fireEvent.change(screen.getByLabelText('Time'), { target: { value: '' } });
    expect(screen.getByRole('button', { name: 'Set' })).toBeDisabled();
    fireEvent.change(screen.getByLabelText('Time'), { target: { value: '17:30' } });
    await userEvent.click(screen.getByRole('button', { name: 'Set' }));
    expect(onPickTime).toHaveBeenLastCalledWith({ kind: 'custom', date: '2030-01-02', time: '17:30' });
    expect(onAnswer).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onAnswer).toHaveBeenCalledWith(false, null);
  });
});

describe('ConfirmDialog with a third answer', () => {
  const restore = { ...dated, date: null, cancel_label: '', other_label: 'Discard', accept_label: 'Restore', is_destructive: false };

  it('has no Cancel, focuses the suggested answer, and sends the third answer apart from no', async () => {
    const onAnswer = vi.fn();
    render(<ConfirmDialog confirm={restore} onAnswer={onAnswer} />);
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Restore' })).toHaveFocus();
    await userEvent.click(screen.getByRole('button', { name: 'Discard' }));
    expect(onAnswer).toHaveBeenLastCalledWith(false, null, true);
    await userEvent.click(screen.getByRole('button', { name: 'Restore' }));
    expect(onAnswer).toHaveBeenLastCalledWith(true, null);
  });

  it('answers no, not the third answer, on Escape', async () => {
    const onAnswer = vi.fn();
    render(<ConfirmDialog confirm={restore} onAnswer={onAnswer} />);
    await userEvent.keyboard('{Escape}');
    expect(onAnswer).toHaveBeenCalledWith(false, null);
  });
});
