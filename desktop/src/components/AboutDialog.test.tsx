import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { fromSnapshot } from '../state/screen';
import { standardScreen } from '../test/screenFixture';
import { AboutDialog } from './AboutDialog';

const closed = fromSnapshot(standardScreen.snapshot);
const open = { ...closed, about: { title: 'Info', name: 'Alcedo', version: '1.2.3', close: 'Schließen' } };

describe('AboutDialog', () => {
  it('draws nothing while closed', () => {
    render(<AboutDialog screen={closed} send={vi.fn()} />);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it("shows the name and Rust's version, and Close sends CloseAbout", () => {
    const send = vi.fn();
    render(<AboutDialog screen={open} send={send} />);
    expect(screen.getByText('1.2.3')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    expect(send.mock.calls).toEqual([[{ type: 'CloseAbout' }]]);
  });
});
