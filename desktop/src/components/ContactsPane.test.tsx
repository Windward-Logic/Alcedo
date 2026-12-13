import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { fromSnapshot } from '../state/screen';
import { standardScreen } from '../test/screenFixture';
import { ContactsPane, contactsKeyScope } from './ContactsPane';

const closed = fromSnapshot(standardScreen.snapshot);
const open = { ...closed, contacts: { pane: { id: 1, title: 'Kontakte', back: 'Zurück' } } };

describe('ContactsPane', () => {
  it('draws nothing while the pane is closed', () => {
    const { container } = render(<ContactsPane screen={closed} send={vi.fn()} sendAfterBody={vi.fn()} runAction={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
    expect(contactsKeyScope(closed.contacts)).toBe('none');
  });

  it("shows Rust's words and Back sends the pane's close", () => {
    const send = vi.fn();
    render(<ContactsPane screen={open} send={send} sendAfterBody={vi.fn()} runAction={vi.fn()} />);
    expect(screen.getByRole('heading', { name: 'Kontakte' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Zurück' }));
    expect(send.mock.calls).toEqual([[{ type: 'Contacts', action: { kind: 'close' } }]]);
    expect(contactsKeyScope(open.contacts)).toBe('app');
  });
});
