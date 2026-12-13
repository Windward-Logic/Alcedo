import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { fromSnapshot } from '../state/screen';
import { standardScreen } from '../test/screenFixture';
import { ShortcutsDialog } from './ShortcutsDialog';

const closed = fromSnapshot(standardScreen.snapshot);

describe('ShortcutsDialog', () => {
  it('draws nothing while closed, and closes by Escape when open', () => {
    const send = vi.fn();
    const { rerender } = render(<ShortcutsDialog screen={closed} send={send} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    const open = { ...closed, shortcuts: { title: 'Tastenkürzel', close: 'Schließen' } };
    rerender(<ShortcutsDialog screen={open} send={send} />);
    fireEvent.keyDown(screen.getByRole('dialog', { name: 'Tastenkürzel' }), { key: 'Escape' });
    expect(send.mock.calls).toEqual([[{ type: 'CloseShortcuts' }]]);
  });
});
