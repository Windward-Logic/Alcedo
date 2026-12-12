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
