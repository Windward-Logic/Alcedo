import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { ActivityDto } from '../bindings/ActivityDto';
import type { LogEntryDto } from '../bindings/LogEntryDto';
import { ActivityDialog } from './ActivityDialog';

const entry = (over: Partial<LogEntryDto>): LogEntryDto => ({
  id: 1,
  title: 'Moved to Trash.',
  detail: '',
  debug: '',
  time: '19:25:05',
  outcome: 'success',
  category: 'mail',
  ...over,
});

const activity: ActivityDto = {
  title: 'Activity',
  close_label: 'Close',
  clear_label: 'Clear',
  clear_tip: 'Clear activity log',
  copy_label: 'Copy',
  copy_tip: 'Copy activity log',
  save_label: 'Save…',
  save_tip: 'Save activity log to a file',
  filters_label: 'Activity filters',
  list_label: 'Activity entries',
  filters: [
    { kind: 1, label: 'Mail', on: true },
    { kind: 2, label: 'Sync', on: false },
  ],
  entries: [entry({}), entry({ id: 2, title: 'alice: imap failed', outcome: 'failure', category: 'sync', debug: 'host=mail.example' })],
  placeholder: null,
  has_entries: true,
};

function renderDialog(shown: ActivityDto = activity) {
  const props = { onClose: vi.fn(), onClear: vi.fn(), onCopy: vi.fn(), onSave: vi.fn(), onFilter: vi.fn() };
  render(<ActivityDialog activity={shown} {...props} />);
  return props;
}

describe('ActivityDialog', () => {
  it('has Close focused and shows the entries with their times', () => {
    renderDialog();
    expect(screen.getByRole('button', { name: 'Close' })).toHaveFocus();
    const list = screen.getByRole('list', { name: 'Activity entries' });
    expect(list).toHaveTextContent('Moved to Trash.');
    expect(list).toHaveTextContent('19:25:05');
  });

  it('closes with Escape', async () => {
    const { onClose } = renderDialog();
    await userEvent.keyboard('{Escape}');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('sends the filter that was switched, and which way', async () => {
    const { onFilter } = renderDialog();
    await userEvent.click(screen.getByRole('checkbox', { name: 'Sync' }));
    await userEvent.click(screen.getByRole('checkbox', { name: 'Mail' }));
    expect(onFilter.mock.calls).toEqual([
      [2, true],
      [1, false],
    ]);
  });

  it('sends Copy, Save and Clear', async () => {
    const { onCopy, onSave, onClear } = renderDialog();
    await userEvent.click(screen.getByRole('button', { name: 'Copy' }));
    await userEvent.click(screen.getByRole('button', { name: 'Save…' }));
    await userEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect([onCopy, onSave, onClear].map((fn) => fn.mock.calls.length)).toEqual([1, 1, 1]);
  });

  it('offers nothing to copy, save or clear while the log is empty', () => {
    renderDialog({
      ...activity,
      entries: [],
      has_entries: false,
      placeholder: { title: 'No activity yet', text: 'Actions you take in Alcedo show up here.' },
    });
    for (const name of ['Copy', 'Save…', 'Clear']) {
      expect(screen.getByRole('button', { name })).toBeDisabled();
    }
    expect(screen.getByText('No activity yet')).toBeVisible();
    expect(screen.queryByRole('list')).toBeNull();
  });

  it('keeps technical detail closed until the row is opened', async () => {
    renderDialog();
    expect(screen.queryByText('host=mail.example')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: /alice: imap failed/ }));
    expect(screen.getByText('host=mail.example')).toBeVisible();
  });

  it('keeps Tab inside the dialog', async () => {
    renderDialog();
    await userEvent.tab({ shift: true });
    expect(screen.getByRole('button', { name: /alice: imap failed/ })).toHaveFocus();
  });
});

describe('ActivityDialog after Clear', () => {
  it('still closes with Escape when the focus was left on the page', async () => {
    const { onClose } = renderDialog();
    (document.activeElement as HTMLElement).blur();
    expect(document.body).toHaveFocus();
    await userEvent.keyboard('{Escape}');
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
