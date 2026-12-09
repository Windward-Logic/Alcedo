import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { standardScreen } from '../test/screenFixture';
import { FolderPane } from './FolderPane';

const { snapshot } = standardScreen;

function renderPane(overrides: Partial<Parameters<typeof FolderPane>[0]> = {}) {
  const props = {
    accounts: snapshot.accounts,
    trees: snapshot.folder_trees,
    view: snapshot.view,
    width: 240,
    onSelect: vi.fn(),
    onToggleFolder: vi.fn(),
    onToggleAccount: vi.fn(),
    ...overrides,
  };
  render(<FolderPane {...props} />);
  return props;
}

describe('FolderPane', () => {
  it('shows every account with its folders and unread badges', () => {
    renderPane();
    for (const account of snapshot.accounts) {
      const section = screen.getByRole('region', { name: account.label });
      const tree = snapshot.folder_trees.find((t) => t.account === account.id);
      for (const node of tree?.nodes ?? []) {
        expect(within(section).getAllByText(node.name).length).toBeGreaterThan(0);
      }
      const unread = (tree?.nodes ?? []).filter((n) => n.unread > 0);
      for (const node of unread) {
        expect(within(section).getAllByLabelText(`${node.unread} unread`).length).toBeGreaterThan(0);
      }
    }
  });

  it('marks Everything as the current view', () => {
    renderPane();
    expect(screen.getByRole('button', { name: 'Everything' })).toHaveAttribute('aria-current', 'true');
  });

  it('selects a folder and toggles an account', async () => {
    const props = renderPane();
    const first = snapshot.accounts[0]!;
    const inbox = snapshot.folder_trees[0]!.nodes.find((n) => n.kind === 'inbox')!;
    const section = screen.getByRole('region', { name: first.label });
    await userEvent.click(within(section).getByRole('button', { name: new RegExp(`^${inbox.name}`) }));
    expect(props.onSelect).toHaveBeenCalledWith({ kind: 'folder', id: inbox.id });
    await userEvent.click(within(section).getByRole('button', { name: new RegExp(first.label) }));
    expect(props.onToggleAccount).toHaveBeenCalledWith(first.id);
  });

  it('hides the folders of a collapsed account', () => {
    const trees = snapshot.folder_trees.map((tree, index) => (index === 0 ? { ...tree, collapsed: true } : tree));
    renderPane({ trees });
    const section = screen.getByRole('region', { name: snapshot.accounts[0]!.label });
    expect(within(section).queryByRole('list')).toBeNull();
  });

  it('counts unread mail of folded subfolders on the parent', () => {
    const tree = snapshot.folder_trees[0]!;
    const parent = { ...tree.nodes[0]!, has_children: true, expanded: false, unread: 2, hidden_unread: 3, name: 'Parent' };
    renderPane({ trees: [{ ...tree, nodes: [parent] }], accounts: [snapshot.accounts[0]!] });
    expect(screen.getByLabelText('5 unread')).toBeInTheDocument();
  });
});
