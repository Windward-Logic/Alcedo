import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { fromSnapshot } from '../state/screen';
import { standardScreen } from '../test/screenFixture';
import { RulesDialog, rulesKeyScope } from './RulesDialog';

const closed = fromSnapshot(standardScreen.snapshot);
const dialog = { id: 4, account: null, title: 'Nachrichtenregeln', close: 'Schließen' };
const open = { ...closed, rules: { dialog } };

describe('RulesDialog', () => {
  it('draws nothing while no dialog is open', () => {
    render(<RulesDialog screen={closed} send={vi.fn()} sendAfterBody={vi.fn()} runAction={vi.fn()} />);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(rulesKeyScope(closed.rules)).toBe('none');
  });

  it('closes the dialog it names, by button and by Escape', () => {
    const send = vi.fn();
    render(<RulesDialog screen={open} send={send} sendAfterBody={vi.fn()} runAction={vi.fn()} />);
    expect(screen.getByRole('dialog', { name: 'Nachrichtenregeln' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Schließen' }));
    fireEvent.keyDown(screen.getByRole('dialog'), { key: 'Escape' });
    const close = { type: 'Rules', action: { kind: 'close', dialog: 4 } };
    expect(send.mock.calls).toEqual([[close], [close]]);
    expect(rulesKeyScope(open.rules)).toBe('all');
  });
});
