import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import type { ShortcutRowDto } from '../bindings/ShortcutRowDto';
import { fromSnapshot } from '../state/screen';
import { standardScreen } from '../test/screenFixture';
import { ShortcutsDialog } from './ShortcutsDialog';

const closed = fromSnapshot(standardScreen.snapshot);

describe('ShortcutsDialog', () => {
  it('draws nothing while closed, and closes by Escape when open', () => {
    const send = vi.fn();
    const { rerender } = render(<ShortcutsDialog screen={closed} send={send} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    const open = { ...closed, shortcuts: { title: 'Tastenkürzel', close: 'Schließen', sections: [] } };
    rerender(<ShortcutsDialog screen={open} send={send} />);
    fireEvent.keyDown(screen.getByRole('dialog', { name: 'Tastenkürzel' }), { key: 'Escape' });
    expect(send.mock.calls).toEqual([[{ type: 'CloseShortcuts' }]]);
  });

  it('draws a section per category with each command’s keys, and a pill scrolls to its section', () => {
    const scrolled = vi.fn();
    Element.prototype.scrollIntoView = scrolled;
    const section = (title: string, rows: ShortcutRowDto[]) => ({ title, description: null, help: null, rows });
    const open = {
      ...closed,
      shortcuts: {
        title: 'Tastenkürzel',
        close: 'Schließen',
        sections: [
          section('E-Mail', [{ action: 'list.win.mail-reply', title: 'Antworten', subtitle: 'Wenn die Liste fokussiert ist', keys: ['R'] }]),
          section('Ansicht', [{ action: 'app.quit', title: 'Beenden', subtitle: null, keys: ['Strg', 'Q'] }]),
        ],
      },
    };
    render(<ShortcutsDialog screen={open} send={vi.fn()} />);
    const dialog = screen.getByRole('dialog', { name: 'Tastenkürzel' });
    expect([...dialog.querySelectorAll('.shortcut-item')].map((row) => row.textContent)).toEqual([
      'AntwortenWenn die Liste fokussiert istR',
      'BeendenStrgQ',
    ]);
    expect([...dialog.querySelectorAll('kbd')].map((key) => key.textContent)).toEqual(['R', 'Strg', 'Q']);
    fireEvent.click(screen.getByRole('button', { name: 'Ansicht' }));
    expect(scrolled).toHaveBeenCalledTimes(1);
  });
});
