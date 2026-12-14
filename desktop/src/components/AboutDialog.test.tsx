import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { fromSnapshot } from '../state/screen';
import { standardScreen } from '../test/screenFixture';
import { AboutDialog } from './AboutDialog';

const closed = fromSnapshot(standardScreen.snapshot);
const open = {
  ...closed,
  about: {
    title: 'Info',
    name: 'Alcedo',
    version: '1.2.3',
    close: 'Schließen',
    legal: 'Rechtliches',
    back: 'Zurück',
    license: 'GPL-3.0-or-later',
    license_url: 'https://www.gnu.org/licenses/gpl-3.0.html',
    third_party: null,
  },
};
const withNotice = {
  ...open,
  about: {
    ...open.about,
    third_party: { title: 'Lizenzen von Drittanbietern', url: 'alcedo-mail://localhost/legal/third-party' },
  },
};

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

  it('opens the licence page, and its link goes out as OpenLink, not as a page change', () => {
    const send = vi.fn();
    render(<AboutDialog screen={open} send={send} />);
    fireEvent.click(screen.getByRole('button', { name: /Rechtliches/ }));
    const link = screen.getByRole('link', { name: 'GPL-3.0-or-later' });
    const allowed = fireEvent.click(link);
    expect(allowed).toBe(false);
    expect(send.mock.calls).toEqual([[{ type: 'OpenLink', url: 'https://www.gnu.org/licenses/gpl-3.0.html' }]]);
  });

  it('goes back from the licence page on Escape or Back, and closes from the first page on Escape', () => {
    const send = vi.fn();
    render(<AboutDialog screen={open} send={send} />);
    fireEvent.click(screen.getByRole('button', { name: /Rechtliches/ }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(screen.queryByRole('link')).toBeNull();
    expect(send).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /Rechtliches/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Zurück' }));
    expect(screen.queryByRole('link')).toBeNull();
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(send.mock.calls).toEqual([[{ type: 'CloseAbout' }]]);
  });

  it('has no notice row when the app ships no notice file', () => {
    render(<AboutDialog screen={open} send={vi.fn()} />);
    fireEvent.click(screen.getByRole('button', { name: /Rechtliches/ }));
    expect(screen.queryByRole('button', { name: /Lizenzen/ })).toBeNull();
  });

  it('shows the notice in a frame that can run nothing, and goes back one page at a time', () => {
    const send = vi.fn();
    render(<AboutDialog screen={withNotice} send={send} />);
    fireEvent.click(screen.getByRole('button', { name: /Rechtliches/ }));
    fireEvent.click(screen.getByRole('button', { name: /Lizenzen von Drittanbietern/ }));
    const frame = screen.getByTitle('Lizenzen von Drittanbietern');
    expect(frame).toHaveAttribute('src', 'alcedo-mail://localhost/legal/third-party');
    expect(frame).toHaveAttribute('sandbox', '');
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    expect(screen.queryByTitle('Lizenzen von Drittanbietern')).toBeNull();
    expect(screen.getByRole('link', { name: 'GPL-3.0-or-later' })).toBeInTheDocument();
    expect(send).not.toHaveBeenCalled();
  });
});
