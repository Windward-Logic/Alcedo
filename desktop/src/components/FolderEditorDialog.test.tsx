import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import type { EditorRowDto } from '../bindings/EditorRowDto';
import type { FolderEditorDto } from '../bindings/FolderEditorDto';
import { FolderEditorDialog } from './FolderEditorDialog';

const row = (id: number | null, label: string, more: Partial<EditorRowDto> = {}): EditorRowDto => ({
  id,
  label,
  depth: 0,
  kind: id === null ? null : 'other',
  has_children: false,
  expanded: false,
  path: id === null ? null : label,
  ...more,
});

const editor: FolderEditorDto = {
  id: 1,
  title: 'New Folder',
  accept_label: 'Create',
  cancel_label: 'Cancel',
  name_label: 'Name',
  name: '',
  location_label: 'Location',
  rows: [row(null, 'Account root'), row(7, 'Inbox'), row(8, 'Projects', { has_children: true })],
  location: null,
  details: [],
  error: null,
};

function renderEditor(overrides: Partial<FolderEditorDto> = {}) {
  const props = { onToggle: vi.fn(), onAnswer: vi.fn() };
  render(<FolderEditorDialog editor={{ ...editor, ...overrides }} {...props} />);
  return props;
}

const create = () => screen.getByRole('button', { name: 'Create' });
const name = () => screen.getByRole('textbox', { name: 'Name' });

describe('FolderEditorDialog', () => {
  it('starts in the name and has nothing to create until one is typed', async () => {
    const props = renderEditor();
    expect(name()).toHaveFocus();
    expect(create()).toBeDisabled();
    await userEvent.keyboard('   {Enter}');
    expect(props.onAnswer).not.toHaveBeenCalled();
  });

  it('creates at the chosen place with Enter', async () => {
    const props = renderEditor();
    await userEvent.click(screen.getByRole('option', { name: 'Inbox' }));
    await userEvent.type(name(), 'Receipts{Enter}');
    expect(props.onAnswer).toHaveBeenCalledWith({ name: 'Receipts', parent: 7 });
  });

  it('chooses the place with the arrow keys', async () => {
    const props = renderEditor({ name: 'Receipts' });
    screen.getByRole('listbox', { name: 'Location' }).focus();
    await userEvent.keyboard('{ArrowDown}{ArrowDown}{Enter}');
    expect(props.onAnswer).toHaveBeenCalledWith({ name: 'Receipts', parent: 8 });
  });

  it('opens subfolders without choosing the folder', async () => {
    const props = renderEditor({ name: 'Receipts' });
    await userEvent.click(screen.getByRole('button', { name: 'Expand Projects' }));
    expect(props.onToggle).toHaveBeenCalledWith('Projects');
    await userEvent.click(create());
    expect(props.onAnswer).toHaveBeenCalledWith({ name: 'Receipts', parent: null });
  });

  it('cancels with Escape', async () => {
    const props = renderEditor();
    await userEvent.keyboard('{Escape}');
    expect(props.onAnswer).toHaveBeenCalledWith(null);
  });

  it('shows why a name was refused and the folder’s details', () => {
    renderEditor({
      error: 'A folder with this name already exists',
      details: [{ label: 'IMAP path', value: 'Receipts' }],
    });
    expect(screen.getByRole('alert')).toHaveTextContent('A folder with this name already exists');
    expect(screen.getByText('IMAP path')).toBeInTheDocument();
  });
});
